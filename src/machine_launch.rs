//! Giving a core a saved machine's disks. The program F9 runs goes in on a floppy made for the run, in the run's own
//! folder: it never goes on the hard disk, which only the machine itself writes. With hard disks the core is given a
//! playlist (`.m3u`) of the floppy and then the disks, as DOSBox Pure and PUAE both take one; with none, the floppy
//! alone, as a fresh system gets it.

#![allow(dead_code, reason = "starting a whole disk set from the window isn't wired up yet")]

use crate::machine_store::Saved;
use crate::media::write::{Addition, Blank, writer};
use crate::running::{Format, Machine, Runnable};
use std::path::{Path, PathBuf};

/// What a run is started with.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The file the core is given.
    pub game: PathBuf,
    /// The core's options for this machine, put over those kept for the core.
    pub options: Vec<(String, String)>,
    /// The floppy in drive A (DF0), a copy in the run's folder, if there is one.
    pub floppy: Option<PathBuf>,
}

/// A DOS 8.3 name for a program: its letters and digits, upper case, cut to fit.
pub fn dos_name(name: &str) -> String {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let clean = |text: &str, most: usize| -> String { text.chars().filter(char::is_ascii_alphanumeric).take(most).collect::<String>().to_ascii_uppercase() };
    let (stem, ending) = (clean(stem, 8), clean(ending, 3));
    let stem = if stem.is_empty() { "PROGRAM".to_string() } else { stem };
    if ending.is_empty() { stem } else { format!("{stem}.{ending}") }
}

/// The floppy a program runs from, as image bytes and the file's extension: a disk image is its own floppy, and any
/// other program is put on a new one.
pub fn program_floppy(machine: Machine, run: &Runnable) -> Result<(Vec<u8>, &'static str), String> {
    let put_on = |blank: Vec<u8>, name: &str, ending: &'static str| -> Result<(Vec<u8>, &'static str), String> {
        let mut volume = writer(&format!("blank.{ending}"), blank)?;
        volume.add(None, &Addition { name: name.to_string(), bytes: run.bytes.to_vec(), ..Default::default() })?;
        Ok((volume.bytes().to_vec(), ending))
    };
    match (machine, run.format) {
        (Machine::Pc, Format::Img) => Ok((run.bytes.to_vec(), "img")),
        (Machine::Amiga, Format::Adf) => Ok((run.bytes.to_vec(), "adf")),
        (Machine::Pc, _) => put_on(Blank::PcFloppy1440.make("F9"), &dos_name(&run.name), "img"),
        (Machine::Amiga, _) => put_on(Blank::AmigaDdFfs.make("F9"), &crate::amiga_run::amiga_name(&run.name), "adf"),
        _ => Err(crate::i18n::tf!("{} can't be saved as a machine yet.", machine.name())),
    }
}

/// The options a saved machine's settings give the core. Settings named `option.KEY` go to the core as they are.
pub fn core_options(saved: &Saved) -> Vec<(String, String)> {
    let mut options = Vec::new();
    for (key, value) in &saved.settings {
        if let Some(core_key) = key.strip_prefix("option.") {
            options.push((core_key.to_string(), value.clone()));
        } else if saved.kind == "amiga" && key == "model" && !value.is_empty() {
            options.push(("puae_model".to_string(), value.clone()));
        }
    }
    options
}

/// PUAE's memory options for sizes in kilobytes: chip memory in 512K steps, slow (trapdoor) in 256K steps and fast in
/// megabytes, as its option lists count them. The values are those of PUAE's menus and not yet tried against a core.
pub fn amiga_memory_options(chip_kb: u32, slow_kb: u32, fast_mb: u32) -> Vec<(String, String)> {
    vec![
        ("puae_chipmem_size".to_string(), (chip_kb / 512).max(1).to_string()),
        ("puae_slowmem_size".to_string(), (slow_kb / 256).to_string()),
        ("puae_fastmem_size".to_string(), fast_mb.to_string()),
    ]
}

/// The options a disk set needs on an Amiga: a drive for each disk (DF0 to DF3, all in at once), and at least the
/// memory the set asks for (`min_chip_kb`, 1024 for a set that uses 1 MB), which a saved machine's own larger settings
/// override because they're put over these.
pub fn amiga_set_options(disks: usize, min_chip_kb: u32) -> Vec<(String, String)> {
    let mut options = vec![("puae_floppy_multidrive".to_string(), if disks > 1 { "enabled" } else { "disabled" }.to_string())];
    options.extend(amiga_memory_options(min_chip_kb, 0, 0).into_iter().take(1));
    options
}

/// Makes a run of a disk set in `folder`: copies of every disk (up to four on an Amiga, so none is written over) as a
/// playlist the core takes into DF0 to DF3, with the machine's disks after them. A saved machine's own options win
/// over the set's.
pub fn prepare_set(saved: &Saved, set: &[PathBuf], min_chip_kb: u32, folder: &Path) -> Result<Launch, String> {
    if set.is_empty() {
        return Err(crate::i18n::tr("There are no disks in the set.").into());
    }
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let most = if saved.kind == "amiga" { 4 } else { 2 };
    let mut copies = Vec::new();
    for (i, disk) in set.iter().take(most).enumerate() {
        let ending = disk.extension().map_or_else(|| "img".to_string(), |e| e.to_string_lossy().to_lowercase());
        let copy = folder.join(format!("set-{}.{ending}", i + 1));
        std::fs::copy(disk, &copy).map_err(|e| crate::i18n::tf!("{} couldn't be copied: {e}", disk.display()))?;
        copies.push(copy);
    }
    let disks: Vec<PathBuf> = saved.disk_paths().into_iter().filter(|p| p.is_file()).collect();
    let mut options = if saved.kind == "amiga" { amiga_set_options(copies.len(), min_chip_kb) } else { Vec::new() };
    for (key, value) in core_options(saved) {
        options.retain(|(k, _)| *k != key);
        options.push((key, value));
    }
    let game = if copies.len() == 1 && disks.is_empty() { copies[0].clone() } else { playlist_all(folder, &copies, &disks)? };
    Ok(Launch { game, options, floppy: copies.first().cloned() })
}

fn playlist_all(folder: &Path, floppies: &[PathBuf], disks: &[PathBuf]) -> Result<PathBuf, String> {
    let text: String = floppies.iter().chain(disks).map(|p| format!("{}\n", p.display())).collect();
    let path = folder.join("machine.m3u");
    std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))?;
    Ok(path)
}

/// The playlist the core is given for a floppy and the machine's disks.
pub fn playlist(folder: &Path, floppy: Option<&Path>, disks: &[PathBuf]) -> Result<PathBuf, String> {
    let mut text = String::new();
    for path in floppy.into_iter().chain(disks.iter().map(PathBuf::as_path)) {
        text.push_str(&format!("{}\n", path.display()));
    }
    let path = folder.join("machine.m3u");
    std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))?;
    Ok(path)
}

/// What the core is given with a floppy (or none) and the machine's disks that are there.
fn content(saved: &Saved, folder: &Path, floppy: Option<&Path>) -> Result<PathBuf, String> {
    let disks: Vec<PathBuf> = saved.disk_paths().into_iter().filter(|p| p.is_file()).collect();
    match (floppy, disks.len()) {
        (Some(floppy), 0) => Ok(floppy.to_path_buf()),
        (None, 1) => Ok(disks[0].clone()),
        (None, 0) => Err(crate::i18n::tf!("{} has no disks yet: add a hard disk to it in Retro, Machines, or run a program from a floppy.", saved.name)),
        _ => playlist(folder, floppy, &disks),
    }
}

/// Makes what a run of a program on a saved machine needs in `folder`.
pub fn prepare(saved: &Saved, run: &Runnable, folder: &Path) -> Result<Launch, String> {
    let machine = match saved.kind.as_str() {
        "pc" => Machine::Pc,
        "amiga" => Machine::Amiga,
        other => return Err(crate::i18n::tf!("Limoniter can't run a {other} machine.")),
    };
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let (bytes, ending) = program_floppy(machine, run)?;
    let floppy = folder.join(format!("drive-a.{ending}"));
    std::fs::write(&floppy, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", floppy.display()))?;
    let game = content(saved, folder, Some(&floppy))?;
    Ok(Launch { game, options: core_options(saved), floppy: Some(floppy) })
}

/// Makes the same run with another floppy in drive A: a copy of the image, so the machine never writes to the
/// original. Gives the new content for the core.
pub fn with_floppy(saved: &Saved, folder: &Path, image: &Path, number: u32) -> Result<Launch, String> {
    let ending = image.extension().map_or_else(|| "img".to_string(), |e| e.to_string_lossy().to_lowercase());
    let floppy = folder.join(format!("drive-a-{number}.{ending}"));
    std::fs::copy(image, &floppy).map_err(|e| crate::i18n::tf!("{} couldn't be copied: {e}", image.display()))?;
    let game = content(saved, folder, Some(&floppy))?;
    Ok(Launch { game, options: core_options(saved), floppy: Some(floppy) })
}

/// A disk's place in a set at the start of `text`: a number of one or two digits, or one letter on its own, and how
/// many bytes it took. Letters count from A as 1, as numbers do.
fn set_token(text: &str) -> Option<(usize, usize)> {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    if (1..=2).contains(&digits) && !text[digits..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return text[..digits].parse().ok().map(|n| (n, digits));
    }
    let mut chars = text.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() && !chars.next().is_some_and(|c| c.is_ascii_alphanumeric())).then(|| (usize::from(first.to_ascii_uppercase() as u8 - b'A') + 1, 1))
}

/// The disks of a set a floppy belongs to, in order, with the place of this one: `Name (Disk 1 of 3).adf`,
/// `Name-1.adf`, `Name_2.adf` or `Name 3.adf` with its brothers beside it, or an `.m3u` list. A lone disk is a set of one.
pub fn disk_set(path: &Path) -> (Vec<PathBuf>, usize) {
    let alone = || (vec![path.to_path_buf()], 0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".m3u") || lower.ends_with(".m3u8") {
        let base = path.parent().unwrap_or(Path::new(""));
        let list: Vec<PathBuf> = std::fs::read_to_string(path).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| base.join(l)).filter(|p| p.is_file()).collect();
        return if list.is_empty() { alone() } else { (list, 0) };
    }
    let Some((stem, ending)) = name.rsplit_once('.') else { return alone() };
    // The number or letter in the name and what's before and after it: after "Disk ", or ending the stem after a
    // separator.
    let lowered = stem.to_ascii_lowercase();
    let (before, after, this) = if let Some(at) = lowered.rfind("disk ") {
        let rest = &stem[at + 5..];
        let Some((key, n)) = set_token(rest) else { return alone() };
        (&stem[..at + 5], &rest[n..], key)
    } else {
        let Some(cut) = (0..stem.len()).rev().find(|c| stem.is_char_boundary(*c) && stem[..*c].ends_with(['-', '_', ' ']) && set_token(&stem[*c..]).is_some_and(|(_, n)| *c + n == stem.len())) else { return alone() };
        (&stem[..cut], "", set_token(&stem[cut..]).map_or(0, |(k, _)| k))
    };
    let folder = path.parent().unwrap_or(Path::new(""));
    let mut found: Vec<(usize, PathBuf)> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let other = e.file_name().to_string_lossy().into_owned();
        let (ostem, oending) = other.rsplit_once('.')?;
        let rest = ostem.strip_prefix(before)?;
        let (key, n) = set_token(rest)?;
        (oending.eq_ignore_ascii_case(ending) && &rest[n..] == after).then(|| (key, e.path()))
    }).collect();
    found.sort();
    if found.len() < 2 {
        return alone();
    }
    let at = found.iter().position(|(n, _)| *n == this).unwrap_or(0);
    (found.into_iter().map(|(_, p)| p).collect(), at)
}

/// Whether a file can be a floppy for a kind of machine, by its name and size.
pub fn is_floppy_for(kind: &str, name: &str, length: u64) -> bool {
    let lower = name.to_ascii_lowercase();
    match kind {
        "pc" => (lower.ends_with(".img") || lower.ends_with(".ima") || lower.ends_with(".dsk") || lower.ends_with(".vfd")) && [163_840, 184_320, 327_680, 368_640, 737_280, 1_228_800, 1_474_560, 2_949_120].contains(&length),
        "amiga" => lower.ends_with(".adf") && (length == 901_120 || length == 1_802_240),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-launch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn com(bytes: &[u8]) -> Runnable {
        Runnable { machine: Machine::Pc, format: Format::Com, name: "My Hello.com".into(), bytes: Arc::new(bytes.to_vec()) }
    }

    #[test]
    fn a_program_gets_a_dos_name() {
        assert_eq!(dos_name("My Hello.com"), "MYHELLO.COM");
        assert_eq!(dos_name("averyverylongname.comfile"), "AVERYVER.COM");
        assert_eq!(dos_name("..."), "PROGRAM");
    }

    #[test]
    fn an_f9_program_goes_on_a_floppy_and_never_on_the_hard_disk() {
        let dir = scratch("pc");
        let machine_dir = dir.join("machines").join("XT");
        let mut saved = Saved { name: "XT".into(), kind: "pc".into(), folder: machine_dir.clone(), disks: vec!["hd0.img".into()], ..Saved::default() };
        std::fs::create_dir_all(&machine_dir).unwrap();
        crate::hard_disk::make_pc(&machine_dir.join("hd0.img"), 10, crate::hard_disk::PcDisk::Dos331, "").unwrap();
        let before = std::fs::read(machine_dir.join("hd0.img")).unwrap();
        saved.set_setting("option.dosbox_pure_cpu_type", "8086");
        let run_dir = dir.join("run");
        let launch = prepare(&saved, &com(&[0xB4, 0x4C, 0xCD, 0x21]), &run_dir).unwrap();
        // The core is given a playlist of the floppy, then the disk.
        let list = std::fs::read_to_string(&launch.game).unwrap();
        let lines: Vec<&str> = list.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("drive-a.img") && lines[1].ends_with("hd0.img"), "{lines:?}");
        // The floppy holds the program, as Limoniter's FAT code reads it back.
        let floppy = std::fs::read(launch.floppy.as_ref().unwrap()).unwrap();
        let volume = crate::media::open(Arc::new(floppy), "drive-a.img").unwrap();
        let names: Vec<String> = volume.list(None).unwrap().into_iter().map(|e| e.name).collect();
        assert!(names.iter().any(|n| n == "MYHELLO.COM"), "{names:?}");
        assert_eq!(launch.options, [("dosbox_pure_cpu_type".to_string(), "8086".to_string())]);
        assert_eq!(std::fs::read(machine_dir.join("hd0.img")).unwrap(), before, "the hard disk wasn't touched");
        // A machine with no disks yet is given the floppy alone.
        let bare = Saved { disks: vec![], ..saved.clone() };
        assert_eq!(prepare(&bare, &com(&[0xC3]), &run_dir).unwrap().game, run_dir.join("drive-a.img"));
        // Another floppy in drive A is a copy, and the original is left alone.
        let other = dir.join("other.img");
        std::fs::write(&other, vec![0u8; 1_474_560]).unwrap();
        let swapped = with_floppy(&saved, &run_dir, &other, 2).unwrap();
        assert!(swapped.floppy.as_ref().unwrap().ends_with("drive-a-2.img"));
        assert!(std::fs::read_to_string(&swapped.game).unwrap().lines().next().unwrap().ends_with("drive-a-2.img"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_floppy_image_runs_as_the_floppy_itself() {
        let image = Runnable { machine: Machine::Pc, format: Format::Img, name: "game.img".into(), bytes: Arc::new(vec![7u8; 1_474_560]) };
        let (bytes, ending) = program_floppy(Machine::Pc, &image).unwrap();
        assert_eq!((bytes.len(), ending), (1_474_560, "img"));
    }

    #[test]
    fn an_amiga_program_goes_on_an_adf_and_the_model_sets_puae() {
        let dir = scratch("amiga");
        let machine_dir = dir.join("A1200");
        std::fs::create_dir_all(&machine_dir).unwrap();
        crate::hard_disk::make_hdf(&machine_dir.join("dh0.hdf"), 16, true, "DH0").unwrap();
        let mut saved = Saved { name: "A1200".into(), kind: "amiga".into(), folder: machine_dir, disks: vec!["dh0.hdf".into()], ..Saved::default() };
        saved.set_setting("model", "A1200");
        let hunk = Runnable { machine: Machine::Amiga, format: Format::Hunk, name: "demo".into(), bytes: Arc::new(vec![0, 0, 3, 0xF3, 0, 0, 0, 0]) };
        let launch = prepare(&saved, &hunk, &dir.join("run")).unwrap();
        assert_eq!(launch.options, [("puae_model".to_string(), "A1200".to_string())]);
        let adf = std::fs::read(launch.floppy.unwrap()).unwrap();
        assert_eq!(adf.len(), 901_120);
        let volume = crate::media::open(Arc::new(adf), "drive-a.adf").unwrap();
        assert!(volume.list(None).unwrap().iter().any(|e| e.name == "demo"));
        let list = std::fs::read_to_string(&launch.game).unwrap();
        assert!(list.lines().nth(1).unwrap().ends_with("dh0.hdf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disks_of_a_set_are_found_in_order() {
        let dir = scratch("sets");
        for n in ["Amazing Tunes II (Disk 1 of 3).adf", "Amazing Tunes II (Disk 2 of 3).adf", "Amazing Tunes II (Disk 3 of 3).adf", "Other-1.adf", "Other-2.adf", "Lone.adf", "Game_10.adf", "Game_2.adf", "Mixed (Disk 1 of 2).adf"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let (set, at) = disk_set(&dir.join("Amazing Tunes II (Disk 2 of 3).adf"));
        assert_eq!((set.len(), at), (3, 1));
        assert!(set[0].ends_with("Amazing Tunes II (Disk 1 of 3).adf") && set[2].ends_with("Amazing Tunes II (Disk 3 of 3).adf"));
        assert_eq!(disk_set(&dir.join("Other-1.adf")).0.len(), 2);
        assert_eq!(disk_set(&dir.join("Lone.adf")), (vec![dir.join("Lone.adf")], 0));
        // Numbers are compared as numbers: 2 comes before 10.
        let (game, at) = disk_set(&dir.join("Game_10.adf"));
        assert!(game[0].ends_with("Game_2.adf") && at == 1);
        // Letters name disks too, and a lone letter-named file is no set.
        for n in ["Mega-A.adf", "Mega-B.adf", "Mega-C.adf", "Intro_B.adf", "Intro_A.adf", "Solo-Z.adf", "Pic (Disk B).adf", "Pic (Disk A).adf"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let (letters, at) = disk_set(&dir.join("Mega-B.adf"));
        assert_eq!((letters.len(), at), (3, 1));
        assert!(letters[0].ends_with("Mega-A.adf") && letters[2].ends_with("Mega-C.adf"));
        let (intro, at) = disk_set(&dir.join("Intro_B.adf"));
        assert!(intro[0].ends_with("Intro_A.adf") && at == 1);
        assert_eq!(disk_set(&dir.join("Solo-Z.adf")).0.len(), 1);
        let (pic, at) = disk_set(&dir.join("Pic (Disk A).adf"));
        assert!(pic.len() == 2 && at == 0 && pic[1].ends_with("Pic (Disk B).adf"));
        // A list names the disks, in its own order, and skips what isn't there.
        std::fs::write(dir.join("set.m3u"), "# disks\nOther-2.adf\nOther-1.adf\nmissing.adf\n").unwrap();
        let (list, at) = disk_set(&dir.join("set.m3u"));
        assert!(list.len() == 2 && list[0].ends_with("Other-2.adf") && at == 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_three_disk_set_gets_three_drives_and_a_megabyte() {
        let dir = scratch("set3");
        let disks: Vec<PathBuf> = (1..=3).map(|n| {
            let p = dir.join(format!("Tunes (Disk {n} of 3).adf"));
            std::fs::write(&p, vec![n as u8; 901_120]).unwrap();
            p
        }).collect();
        let mut saved = Saved { name: "A500".into(), kind: "amiga".into(), folder: dir.join("m"), ..Saved::default() };
        let launch = prepare_set(&saved, &disks, 1024, &dir.join("run")).unwrap();
        let list = std::fs::read_to_string(&launch.game).unwrap();
        assert_eq!(list.lines().count(), 3);
        assert!(list.lines().enumerate().all(|(i, l)| l.ends_with(&format!("set-{}.adf", i + 1))));
        let get = |key: &str| launch.options.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        assert_eq!(get("puae_floppy_multidrive").as_deref(), Some("enabled"));
        assert_eq!(get("puae_chipmem_size").as_deref(), Some("2"), "1 MB of chip memory");
        // The copies are the disks, and the originals are left alone.
        assert_eq!(std::fs::read(dir.join("run/set-2.adf")).unwrap()[0], 2);
        // A machine that sets its own memory wins; a fifth disk has no drive.
        saved.set_setting("option.puae_chipmem_size", "4");
        let more: Vec<PathBuf> = disks.iter().cloned().cycle().take(5).collect();
        let launch = prepare_set(&saved, &more, 1024, &dir.join("run2")).unwrap();
        assert_eq!(launch.options.iter().find(|(k, _)| k == "puae_chipmem_size").map(|(_, v)| v.as_str()), Some("4"));
        assert_eq!(std::fs::read_to_string(&launch.game).unwrap().lines().count(), 4);
        assert_eq!(amiga_memory_options(1024, 512, 2), [("puae_chipmem_size".to_string(), "2".to_string()), ("puae_slowmem_size".to_string(), "2".to_string()), ("puae_fastmem_size".to_string(), "2".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_floppy_is_known_by_its_name_and_size() {
        assert!(is_floppy_for("pc", "DOS.IMG", 1_474_560));
        assert!(!is_floppy_for("pc", "hd.img", 10_000_000));
        assert!(is_floppy_for("amiga", "wb.adf", 901_120));
        assert!(!is_floppy_for("amiga", "wb.img", 901_120));
        assert!(!is_floppy_for("c64", "x.d64", 174_848));
    }
}
