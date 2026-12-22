//! What kind of floppy disk is in the drive, from a raw copy of a few of its tracks: the recording, how each track is
//! divided, and what the first sectors say. Then what to call the image of a disk once it's been read: the disk's own
//! label, or a program or folder there's only one of.

use crate::i18n::{tf, tr};
use crate::media::flux::{Family, Found};
use crate::media::{Volume, tidy_name};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The tracks read to tell: the first three, where most disks say what they are, and two in the middle, where the
/// Amiga and Commodore's 1581 do, and where a disk of 40 tracks and one of 80 are told apart.
pub const TRACKS: &str = "c=0-2,39-40:h=0-1";

#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    /// As `gw` names it, empty for a raw copy.
    pub format: &'static str,
    /// What to tell the person.
    pub said: String,
    /// A 40-track disk in an 80-track drive, whose heads are to move two steps at a time.
    pub double_step: bool,
    /// An Amiga disk with tracks AmigaDOS didn't write: a read of its sectors reads flux and makes an extended ADF.
    pub extended: bool,
    /// For an Amiga disk, what its boot block is (see `amiga_bootblock_id`), if the first two sectors read.
    pub boot: Option<crate::amiga_bootblock_id::Identity>,
}

/// What kind of disk a raw copy of `TRACKS` came from.
pub fn identify(copy: &Path) -> Result<Guess, String> {
    let (family, found) = crate::media::flux::glance(copy)?;
    Ok(match family {
        Some(family) => tell(family, &found),
        None => Guess { format: "", said: tr("Nothing on it is in a recording Limoniter knows: it may be blank, damaged, high-density in a drive that isn't, or from an unusual machine. A raw copy keeps whatever is there.").to_string(), double_step: false, extended: false, boot: None },
    })
}

type Sectors = [((u8, u8), Found)];

fn tell(family: Family, found: &Sectors) -> Guess {
    let good: Vec<(&(u8, u8), &Found)> = found.iter().filter(|(_, f)| f.data.is_some()).map(|(p, f)| (p, f)).collect();
    // The track each place's sectors say they're of, by what most of them say.
    let says = |cylinder: u8| -> Option<u8> {
        let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
        good.iter().filter(|((c, h), _)| *c == cylinder && *h == 0).for_each(|(_, f)| *counts.entry(f.cylinder).or_default() += 1);
        counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c)
    };
    // Commodore counts its tracks from 1.
    let first_track = u8::from(family == Family::Commodore);
    let double_step = says(2) == Some(1 + first_track) || says(40) == Some(20 + first_track);
    let sides = if good.iter().any(|((_, h), _)| *h == 1) { 2 } else { 1 };
    // Tracks that should be there and can't be read as the first can: something else is written on them.
    let odd = says(0).is_some() && says(2).is_none() && (says(1).is_none() || double_step);
    let (format, name): (&'static str, String) = match family {
        Family::Amiga => amiga(&good),
        Family::Commodore if good.iter().any(|((_, h), f)| *h == 1 && (36..=70).contains(&f.cylinder)) => ("commodore.1571", "Commodore 1571".into()),
        Family::Commodore => ("commodore.1541", "Commodore 1541".into()),
        Family::Apple => {
            // ProDOS's directory begins in its third block, which is in the ninth sector round.
            let prodos = sector(&good, 0, 0, 8).is_some_and(|d| d[..2] == [0, 0] && d[4] & 0xF0 == 0xF0 && d[4] & 15 > 0);
            if prodos { ("apple2.prodos.140", "Apple II ProDOS".into()) } else { ("apple2.appledos.140", "Apple II DOS 3.3".into()) }
        }
        Family::Apple13 => ("apple2.appledos.114", "Apple II DOS 3.2".into()),
        Family::Sony if sides == 2 => ("mac.800", "Macintosh 800K".into()),
        Family::Sony => ("mac.400", "Macintosh 400K".into()),
        Family::Ibm => ibm(&good, sides, double_step, says(40)),
    };
    // The boot block is the first two sectors of the first track.
    let boot = (family == Family::Amiga)
        .then(|| {
            let mut block = sector(&good, 0, 0, 0)?.to_vec();
            block.extend_from_slice(sector(&good, 0, 0, 1)?);
            (block.len() == crate::amiga_bootblock_id::BOOT_SIZE).then(|| crate::amiga_bootblock_id::identify(&block))
        })
        .flatten();
    // An Amiga track read with no AmigaDOS sectors of its own was written some other way: a game's own loader, or
    // copy protection. Its sectors are read as flux, and made into an extended ADF that keeps such tracks.
    if family == Family::Amiga {
        let read: BTreeSet<(u8, u8)> = crate::greaseweazle::places_in(TRACKS).into_iter().collect();
        let own = |place: &(u8, u8)| found.iter().any(|(p, f)| p == place && (f.cylinder, f.head) == *place);
        let odd: Vec<String> = read.iter().filter(|p| !own(p)).map(|(c, h)| tf!("track {c} side {h}")).collect();
        if !odd.is_empty() {
            return Guess { format, said: tf!("{name}, but some of its tracks aren't ordinary AmigaDOS tracks ({}), as a game's own loader or copy protection writes them. Reading its sectors reads its flux and makes an extended ADF, which keeps those tracks as they are: that's the one to make, and F9 runs it.", odd.join(", ")), double_step: false, extended: true, boot };
        }
    }
    if odd {
        return Guess { format: "", said: tf!("{name}, but some of its tracks aren't recorded in the usual way, so it may be copy protected. A raw copy keeps everything on it."), double_step, extended: false, boot: None };
    }
    let mut said = if format.is_empty() { tf!("{name}. gw has no format for it, so a raw copy is the one to make: Limoniter can open it.") } else { name };
    if double_step && !format.is_empty() {
        said += tr(" It's a 40-track disk in an 80-track drive, so the heads will move two tracks at a time.");
    }
    Guess { format, said, double_step: double_step && !format.is_empty(), extended: false, boot }
}

type Good<'a> = [(&'a (u8, u8), &'a Found)];

/// A sector's bytes, by where it was read.
fn sector<'a>(good: &Good<'a>, cylinder: u8, head: u8, id: u8) -> Option<&'a [u8]> {
    good.iter().find(|((c, h), f)| (*c, *h) == (cylinder, head) && f.id == id).and_then(|(_, f)| f.data.as_deref())
}

fn amiga(good: &Good) -> (&'static str, String) {
    let high = good.iter().any(|(_, f)| f.id >= 11);
    let format = if high { "amiga.amigados_hd" } else { "amiga.amigados" };
    // The block in the middle has the disk's name at its end.
    let root = sector(good, 40, 0, 0).filter(|d| d.len() == 512 && d[..4] == [0, 0, 0, 2] && d[508..] == [0, 0, 0, 1]);
    let name = root.map(|d| d[433..433 + usize::from(d[432]).min(30)].iter().map(|b| char::from(*b)).collect::<String>()).filter(|n| !n.trim().is_empty());
    (format, match name {
        Some(name) => {
            let name = tidy_name(&name);
            tf!("Amiga, named \u{201C}{name}\u{201D}")
        }
        None => tr("Amiga, with no files to list: probably a game or a demo that loads itself").to_string(),
    })
}

/// The disks that a PC's kind of controller writes, which is most of them.
fn ibm(good: &Good, sides: usize, double_step: bool, middle: Option<u8>) -> (&'static str, String) {
    let first: Vec<&Found> = good.iter().filter(|((c, h), _)| (*c, *h) == (0, 0)).map(|(_, f)| *f).collect();
    let size = first.iter().map(|f| f.size).max().unwrap_or(0);
    let ids: BTreeSet<u8> = first.iter().filter(|f| f.size == size).map(|f| f.id).collect();
    let (Some(lowest), Some(highest)) = (ids.first().copied(), ids.last().copied()) else { return ("", tr("A disk whose first track couldn't be read").to_string()) };
    // The longest track says how many sectors there are, in case one didn't read.
    let count = usize::from(highest - lowest) + 1;
    let eighty = !double_step && middle == Some(40);
    let at = |id: u8| sector(good, 0, 0, id).unwrap_or_default();
    match (size, lowest, count) {
        (512, 1, _) => {
            if let Some(fat) = fat(good, count) {
                return fat;
            }
            if at(3).starts_with(b"BD") || at(3).starts_with(&[0xD2, 0xD7]) {
                return ("ibm.1440", "Macintosh 1.4 MB".into());
            }
            // The 1581's directory header, on its 40th track.
            if good.iter().any(|((c, _), f)| *c == 39 && f.data.as_deref().is_some_and(|d| d.starts_with(&[40, 3, b'D']))) {
                return ("commodore.1581", "Commodore 1581".into());
            }
            match (count, eighty) {
                (9, false) => ("zx.3dos.ss40", "Spectrum +3 or Amstrad PCW, 180K".into()),
                (9, true) => ("zx.3dos.ds80", "Amstrad PCW or Spectrum +3, 720K".into()),
                (10, true) => ("zx.plusd.ds80", "SAM Coup\u{E9} or Spectrum +D".into()),
                _ => ("", unknown(count, size)),
            }
        }
        (512, 0x41, 9) => ("amstrad.cpc.system", "Amstrad CPC (system)".into()),
        (512, 0xC1, 9) => ("amstrad.cpc.data", "Amstrad CPC (data)".into()),
        (256, 0, 10) => {
            // How many sectors the catalogue says there are.
            let total = at(1).get(6..8).map_or(0, |b| usize::from(b[0] & 3) << 8 | usize::from(b[1]));
            match (sides, eighty || total == 800) {
                (2, true) => ("acorn.dfs.ds80", "BBC Micro DFS, two sides of 80 tracks".into()),
                (2, false) => ("acorn.dfs.ds", "BBC Micro DFS, two sides of 40 tracks".into()),
                (_, true) => ("acorn.dfs.ss80", "BBC Micro DFS, 80 tracks".into()),
                _ => ("acorn.dfs.ss", "BBC Micro DFS, 40 tracks".into()),
            }
        }
        // HP's drives put a small sector of their own after the sixteen. The other side was never formatted.
        (256, 0, 16) if sides == 1 && at(0).get(3..8) == Some(b"HP150") => ("hp.150", "HP 150, one side, 280K".into()),
        (256, 0, 16) if sides == 1 && first.iter().any(|f| (f.id, f.size) == (17, 128)) => ("hp.150", "HP, one side, 280K".into()),
        (256, 0, 16) => match at(0).get(0xFC..0xFF).map(|b| usize::from(b[0]) | usize::from(b[1]) << 8 | usize::from(b[2]) << 16) {
            Some(640) => ("acorn.adfs.160", "Acorn ADFS S, 160K".into()),
            Some(1280) => ("acorn.adfs.320", "Acorn ADFS M, 320K".into()),
            Some(2560) => ("acorn.adfs.640", "Acorn ADFS L, 640K".into()),
            _ => ("", unknown(count, size)),
        },
        (1024, 0, 5) => ("acorn.adfs.800", "Acorn Archimedes, 800K".into()),
        (1024, 0, 10) => ("acorn.adfs.1600", "Acorn Archimedes, 1.6 MB".into()),
        (256, 1, 16) if at(9).get(0xE7) == Some(&0x10) => ("zx.trdos.ds80", "Spectrum TR-DOS".into()),
        (256, 1, 18) if !eighty && sides == 1 => ("coco.decb", "Tandy Color Computer".into()),
        (128, 1, 18) => ("atari.90", "Atari 8-bit, 90K".into()),
        (128, 1, 26) if !eighty => ("atari.130", "Atari 8-bit, 130K".into()),
        _ => ("", unknown(count, size)),
    }
}

fn unknown(count: usize, size: usize) -> String {
    tf!("A disk of a kind not known by name, with {count} sectors of {size} bytes to a track")
}

/// The disks with the PC's file system: the PC's own, the Atari ST's and the MSX's. They're recorded alike, so it's
/// the boot sector and the files that say which.
fn fat(good: &Good, count: usize) -> Option<(&'static str, String)> {
    let boot = sector(good, 0, 0, 1)?;
    let word = |at: usize| usize::from(boot[at]) | usize::from(boot[at + 1]) << 8;
    let (cluster, reserved, copies, roots, total, long, per_track, heads) = (boot[13], word(14), usize::from(boot[16]), word(17), word(19), word(22), word(24), word(26));
    let sound = word(11) == 512 && cluster.is_power_of_two() && (1..=2).contains(&copies) && (1..=2).contains(&heads) && (1..=8).contains(&reserved) && per_track == count && (1..=40).contains(&long) && roots > 0 && total > 0;
    if !sound {
        return None;
    }
    if boot[3..8] == *b"HP150" && (per_track, heads) == (9, 2) {
        return Some(("hp.150ds", "HP 150, 693K".into()));
    }
    let cylinders = total / (per_track * heads);
    // The names in the root directory, as far as it was read.
    let start = reserved + copies * long;
    let (mut st, mut pc) = (0, 0);
    for block in start..start + roots.div_ceil(16) {
        let (track, id) = (block / per_track, (block % per_track) as u8 + 1);
        let Some(names) = sector(good, (track / heads) as u8, (track % heads) as u8, id) else { continue };
        for name in names.as_chunks::<32>().0.iter().filter(|n| n[0] > 32 && n[0] != 0xE5 && n[11] & 8 == 0) {
            match &name[8..11] {
                b"PRG" | b"TOS" | b"TTP" | b"ACC" | b"GTP" => st += 1,
                _ if &name[..11] == b"AUTO       " || &name[..11] == b"DESKTOP INF" => st += 1,
                b"EXE" | b"COM" | b"BAT" | b"SYS" => pc += 1,
                _ => {}
            }
        }
    }
    let adds_up = boot.as_chunks::<2>().0.iter().fold(0u16, |sum, b| sum.wrapping_add(u16::from_be_bytes(*b))) == 0x1234;
    let low = matches!(per_track, 9..=11) && cylinders > 45;
    let is_st = low && (adds_up || st > pc || st == pc && boot[510..] != [0x55, 0xAA] && boot[0] == 0x60);
    let is_msx = !is_st && boot[..3] == [0xEB, 0xFE, 0x90] && per_track == 9;
    let either = low && !is_st && !is_msx && pc == 0 && boot[510..] != [0x55, 0xAA];
    let size = tf!("{}K", total / 2);
    let found = if is_st {
        (match (per_track, heads) {
            (9, 1) => "atarist.360",
            (10, 1) => "atarist.400",
            (11, 1) => "atarist.440",
            (9, _) => "atarist.720",
            (10, _) => "atarist.800",
            _ => "atarist.880",
        }, format!("Atari ST, {size}"))
    } else if is_msx {
        (match (cylinders > 45, heads) {
            (false, 1) => "msx.1d",
            (true, 1) => "msx.1dd",
            (false, _) => "msx.2d",
            _ => "msx.2dd",
        }, format!("MSX, {size}"))
    } else {
        let format = match (per_track, heads, cylinders > 45) {
            (8, 1, false) => "ibm.160",
            (9, 1, false) => "ibm.180",
            (8, 2, false) => "ibm.320",
            (9, 2, false) => "ibm.360",
            (9, 1, true) => "atarist.360",
            (9, 2, true) => "ibm.720",
            (10, 2, true) => "ibm.800",
            (11, 2, true) => "atarist.880",
            (15, 2, true) => "ibm.1200",
            (18, 2, true) => "ibm.1440",
            (21, 2, true) => "ibm.1680",
            (36, 2, true) => "ibm.2880",
            _ => "",
        };
        (format, if either { tf!("PC or Atari ST, {size}. They're recorded alike, and nothing on this one says which") } else { format!("PC, {size}") })
    };
    Some(found)
}

// What to call it.

/// Names that say nothing of what's on a disk.
const EMPTY_WORDS: [&str; 18] = ["", "disk", "disc", "diskette", "floppy", "blank", "empty", "noname", "untitled", "unnamed", "newdisk", "newdisc", "nolabel", "notitle", "nodiskname", "volume", "data", "side"];
/// Folders and programs that many disks have.
const COMMON: [&str; 46] = [
    "auto", "autoexec", "command", "install", "setup", "start", "loader", "boot", "menu", "readme", "format", "config", "run", "c", "s", "l", "t", "libs", "devs", "fonts", "system", "prefs", "utilities", "expansion", "trashcan",
    "desktop folder", "system folder", "trash", "clipboards", "storage", "locale", "classes", "rexxc", "tools", "wbstartup", "help", "docs", "data", "bin", "lib", "src", "include", "hello", "!boot", "program", "demo",
];

/// A name fit for a file, if it says anything.
fn fit(name: &str) -> Option<String> {
    let words = tidy_name(name).replace('\u{A0}', " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = words.trim_matches(|c: char| matches!(c, '.' | ' ' | '_' | '-')).chars().take(60).collect();
    let name = name.trim_end_matches(['.', ' ']).to_string();
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let without_number = letters.trim_end_matches(|c: char| c.is_ascii_digit());
    // Mostly letters and figures, or it's a picture or a scramble.
    (letters.chars().count() >= 2 && letters.chars().count() * 2 >= name.chars().count() && !EMPTY_WORDS.contains(&without_number)).then(|| if reserved(&name) { format!("{name}_") } else { name })
}

/// The names Windows keeps for itself.
fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.ends_with(|c: char| c.is_ascii_digit())
}

/// What an image may be called, the likeliest first: the disk's label, then the one program or the one folder on it.
pub fn names_for(image: &Path) -> Vec<String> {
    crate::media::open_file(image).map(|volume| names(&*volume)).unwrap_or_default()
}

fn names(volume: &dyn Volume) -> Vec<String> {
    let mut out: Vec<String> = volume.label().and_then(|l| fit(&l)).into_iter().collect();
    let entries = volume.list(None).unwrap_or_default();
    let usual = |name: &str| COMMON.contains(&name.to_lowercase().as_str());
    let stem = |name: &str| name.rsplit_once('.').map_or(name.to_string(), |(stem, _)| stem.to_string());
    let programs: Vec<String> = entries
        .iter()
        .filter(|e| !e.is_dir && e.name.rsplit_once('.').is_some_and(|(_, end)| ["prg", "tos", "ttp", "app", "exe", "com"].contains(&end.to_lowercase().as_str())))
        .map(|e| stem(&e.name))
        .filter(|n| !usual(n))
        .collect();
    let folders: Vec<&str> = entries.iter().filter(|e| e.is_dir && !usual(&e.name)).map(|e| e.name.as_str()).collect();
    let files: Vec<String> = entries.iter().filter(|e| !e.is_dir).map(|e| stem(&e.name)).collect();
    // A Commodore disk's first program is the one LOAD"*" loads.
    let first = entries.iter().find(|e| !e.is_dir && e.kind.starts_with("PRG")).map(|e| e.name.clone());
    let only = |all: &[String]| if let [one] = all { Some(one.clone()) } else { None };
    for name in [only(&programs), if let [one] = folders[..] { Some(one.to_string()) } else { None }, first, only(&files).filter(|_| entries.len() == 1)].into_iter().flatten() {
        if let Some(name) = fit(&name)
            && !usual(&name)
            && !out.iter().any(|o| o.eq_ignore_ascii_case(&name))
        {
            out.push(name);
        }
    }
    out
}

/// The name an image has until it's known what to call it.
pub fn for_now() -> String {
    format!("{} {}", tr("Floppy"), chrono::Local::now().format("%Y-%m-%d %H.%M"))
}

/// A file of that name in the folder, with a number after it if there's one already: nothing's ever written over.
pub fn free_path(folder: &Path, name: &str, ending: &str) -> PathBuf {
    let plain = folder.join(format!("{name}.{ending}"));
    if !plain.exists() {
        return plain;
    }
    (2..).map(|n| folder.join(format!("{name} ({n}).{ending}"))).find(|p| !p.exists()).unwrap_or(plain)
}

/// Gives an image another name, and says where it is then. An empty name leaves it as it is.
pub fn rename(image: &Path, name: &str) -> Result<PathBuf, String> {
    let name = tidy_name(name);
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let ending = image.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.strip_suffix(&format!(".{ending}")).unwrap_or(name);
    if name.is_empty() || name == "_" || image.file_stem().is_some_and(|s| s.to_string_lossy() == name) {
        return Ok(image.to_path_buf());
    }
    let name = if reserved(name) { format!("{name}_") } else { name.to_string() };
    let to = free_path(image.parent().unwrap_or(Path::new("")), &name, &ending);
    std::fs::rename(image, &to).map_err(|e| tf!("{} couldn't be renamed: {e}", image.display()))?;
    // The list of sectors that couldn't be read goes with it, and the flux an extended ADF was made from, if kept.
    let side = crate::media::damage::side_file(image);
    if side.is_file() {
        let _ = std::fs::rename(&side, crate::media::damage::side_file(&to));
    }
    let flux = image.with_extension("scp");
    if ending.eq_ignore_ascii_case("adf") && flux.is_file() {
        let _ = std::fs::rename(&flux, to.with_extension("scp"));
    } else if ending.eq_ignore_ascii_case("adf")
        && let (Some(machine), Some(stem), Some(to_stem)) = (image.parent().and_then(Path::parent), image.file_stem(), to.file_stem())
    {
        // Curated: the flux an extended ADF was made from is in the flux folder beside the adf folder.
        let kept = machine.join("flux").join(stem).with_extension("scp");
        if kept.is_file() {
            let _ = std::fs::rename(&kept, free_path(&machine.join("flux"), &to_stem.to_string_lossy(), "scp"));
        }
    }
    Ok(to)
}

/// Where the images go until another folder's chosen: Downloads, or the person's own folder if there isn't one.
pub fn usual_folder() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    Some(home.join("Downloads")).filter(|d| d.is_dir()).unwrap_or(home)
}

#[cfg(test)]
#[path = "greaseweazle_identify_tests.rs"]
mod tests;
