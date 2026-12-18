//! RISC OS for the built-in Archimedes, which Limoniter can't give away: it's still sold, and the old versions are
//! under their owners' copyright. The person chooses the ROMs they have once, and each is told by its chips' CRC-32
//! as MAME lists them (`mame -listroms aa310`): four chips, which each hold every fourth byte, eight half the size,
//! or the whole ROM as one file, loose or in a ZIP archive. It's kept whole in Limoniter's ROM folder, and what was
//! chosen in `archimedes.txt` beside the settings. What the machine's battery keeps (its settings, in the clock
//! chip's memory) has a file of its own for each version, as they don't all read each other's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// A version of RISC OS, or of Arthur before it.
#[derive(Debug, PartialEq, Eq)]
pub struct Os {
    /// What it's kept under.
    pub id: &'static str,
    pub name: &'static str,
    /// Its four chips, from the one with the first byte.
    chips: [u32; 4],
    chip_size: usize,
}

const fn os(id: &'static str, name: &'static str, chip_size: usize, chips: [u32; 4]) -> Os {
    Os { id, name, chips, chip_size }
}

/// Those known, the newest first, which is the order they're preferred in.
pub const KNOWN: [Os; 8] = [
    os("319", "RISC OS 3.19", 0x8_0000, [0x3760_F686, 0xBF45_BBB7, 0xE6FE_37FB, 0x6111_2615]),
    os("311", "RISC OS 3.11", 0x8_0000, [0x8418_5879, 0xC758_4553, 0xFF5A_CF17, 0xE2A3_480E]),
    os("310", "RISC OS 3.10", 0x8_0000, [0xB749_9EF8, 0xD55A_854C, 0x19BC_549A, 0xBF86_F497]),
    os("300", "RISC OS 3.00", 0x8_0000, [0x0231_15A9, 0x6DB0_1129, 0xD749_A9F2, 0x5B13_C523]),
    os("201", "RISC OS 2.01", 0x2_0000, [0x29E2_890B, 0xDD1E_4893, 0x985A_8703, 0xF23E_4C8D]),
    os("200", "RISC OS 2.00", 0x2_0000, [0x2429_1EBF, 0x44A1_34F1, 0x997F_42B6, 0x6335_DBA2]),
    os("120", "Arthur 1.20", 0x2_0000, [0x03BF_E550, 0x89EC_E77C, 0x2302_DB86, 0x1546_A0DA]),
    os("030", "Arthur 0.30", 0x2_0000, [0xE686_2D4C, 0xA9AE_B4CF, 0x7A17_5186, 0x7A88_11B8]),
];

/// How much is read of what was chosen: a ROM is 2MB at most, and nobody's folder of them has this many.
const MOST_FILES: usize = 400;

/// A file that could be a ROM: where it was, and its bytes.
pub type File = (PathBuf, Vec<u8>);

fn crc(bytes: &[u8]) -> u32 {
    crate::z80_micro::crc32(bytes)
}

/// Every fourth byte, as one of the four chips has them.
fn chip(image: &[u8], n: usize) -> Vec<u8> {
    image.iter().skip(n).step_by(4).copied().collect()
}

/// Which version a whole ROM is.
pub fn identify(image: &[u8]) -> Option<&'static Os> {
    KNOWN.iter().filter(|os| os.chip_size * 4 == image.len()).find(|os| (0..4).all(|n| crc(&chip(image, n)) == os.chips[n]))
}

/// The whole ROM four chips make.
fn interleave(chips: [&[u8]; 4]) -> Vec<u8> {
    (0..chips[0].len()).flat_map(|at| chips.map(|c| c[at])).collect()
}

/// Every version that's whole among some files.
fn whole_ones(files: &[File]) -> Vec<(&'static Os, Vec<u8>)> {
    let mut found: BTreeMap<&str, (&'static Os, Vec<u8>)> = BTreeMap::new();
    for (_, bytes) in files {
        if let Some(os) = identify(bytes) {
            found.entry(os.id).or_insert_with(|| (os, bytes.clone()));
        }
    }
    // The chips there are, by their CRCs; and two of half the size, one after the other, which are one.
    let sizes = [0x2_0000, 0x8_0000];
    let mut chips: BTreeMap<u32, Vec<u8>> = files.iter().filter(|(_, b)| sizes.contains(&b.len())).map(|(_, b)| (crc(b), b.clone())).collect();
    for size in sizes {
        let halves: Vec<&Vec<u8>> = files.iter().map(|(_, b)| b).filter(|b| b.len() * 2 == size).take(16).collect();
        for (a, first) in halves.iter().enumerate() {
            for second in halves.iter().enumerate().filter(|(b, _)| *b != a).map(|(_, half)| half) {
                let both = [first.as_slice(), second.as_slice()].concat();
                let crc = crc(&both);
                if KNOWN.iter().any(|os| os.chip_size == size && os.chips.contains(&crc)) {
                    chips.insert(crc, both);
                }
            }
        }
    }
    for os in &KNOWN {
        if let [Some(a), Some(b), Some(c), Some(d)] = os.chips.map(|crc| chips.get(&crc)) {
            found.entry(os.id).or_insert_with(|| (os, interleave([a, b, c, d])));
        }
    }
    let mut found: Vec<_> = found.into_values().collect();
    found.sort_by_key(|(os, _)| KNOWN.iter().position(|k| k == *os));
    found
}

fn could_be_a_rom(size: usize) -> bool {
    matches!(size, 0x1_0000 | 0x2_0000 | 0x4_0000 | 0x8_0000 | 0x20_0000)
}

/// A file's bytes if it could be a ROM, or those of everything in it that could if it's a ZIP archive.
fn read_into(path: &Path, files: &mut Vec<File>) {
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && size < 64 * 1024 * 1024 {
        let Ok(bytes) = std::fs::read(path) else { return };
        let Ok(archive) = crate::media::zip::Zip::open(Arc::new(bytes)) else { return };
        for member in archive.file_names() {
            if files.len() < MOST_FILES
                && let Some(Ok(bytes)) = archive.read_path(&member)
                && could_be_a_rom(bytes.len())
            {
                files.push((PathBuf::from(format!("{}#{member}", path.display())), bytes));
            }
        }
    } else if files.len() < MOST_FILES
        && could_be_a_rom(size as usize)
        && let Ok(bytes) = std::fs::read(path)
    {
        files.push((path.to_path_buf(), bytes));
    }
}

/// Every version that's whole among the files chosen, or in a folder and the folders in it, four deep.
pub fn find(paths: &[PathBuf]) -> Vec<(&'static Os, Vec<u8>)> {
    let mut files = Vec::new();
    let mut left: Vec<(PathBuf, usize)> = paths.iter().map(|p| (p.clone(), 0)).collect();
    while let Some((path, depth)) = left.pop() {
        if !path.is_dir() {
            read_into(&path, &mut files);
        } else if depth <= 4
            && let Ok(entries) = std::fs::read_dir(&path)
        {
            left.extend(entries.flatten().map(|e| (e.path(), depth + 1)));
        }
    }
    whole_ones(&files)
}

/// What's been chosen: where each version's ROM is kept, the one the machine has in, and its memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub roms: BTreeMap<String, PathBuf>,
    pub using: Option<String>,
    /// Its RAM in megabytes: 1 or 4.
    pub megabytes: Option<u8>,
    /// Those read already, or found only for this run.
    read: BTreeMap<String, Arc<Vec<u8>>>,
}

impl Chosen {
    fn to_text(&self) -> String {
        let mut text: String = self.roms.iter().map(|(id, path)| format!("{id}={}\n", path.display())).collect();
        if let Some(using) = &self.using {
            text += &format!("using={using}\n");
        }
        if let Some(megabytes) = self.megabytes {
            text += &format!("megabytes={megabytes}\n");
        }
        text
    }

    fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        for (name, value) in text.lines().filter_map(|l| l.split_once('=')).map(|(n, v)| (n.trim(), v.trim())) {
            match name {
                "using" => chosen.using = Some(value.into()),
                "megabytes" => chosen.megabytes = value.parse().ok().filter(|m| matches!(m, 1 | 4)),
                id if KNOWN.iter().any(|os| os.id == id) && !value.is_empty() => _ = chosen.roms.insert(id.into(), value.into()),
                _ => {}
            }
        }
        chosen
    }

    /// The versions there are, the newest first.
    pub fn versions(&self) -> Vec<&'static Os> {
        KNOWN.iter().filter(|os| self.roms.contains_key(os.id) || self.read.contains_key(os.id)).collect()
    }

    /// The version the machine has in: the one picked, or else the newest there is.
    pub fn version(&self) -> Option<&'static Os> {
        let versions = self.versions();
        versions.iter().find(|os| self.using.as_deref() == Some(os.id)).or(versions.first()).copied()
    }
}

static CHOSEN: RwLock<Option<Chosen>> = RwLock::new(None);

/// A file of Limoniter's own beside the settings; none in a test, which never reads or writes the person's.
fn own_file(name: &str) -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|dir| dir.join(name)) }
}

/// What's been chosen, read the first time it's asked for, with any ROMs in the folder `LIMONITER_ARCHIMEDES_ROMS`
/// names (for pictures and tests) found there and not kept.
pub fn chosen() -> Chosen {
    if let Some(known) = CHOSEN.read().ok().and_then(|c| c.clone()) {
        return known;
    }
    let mut chosen = own_file("archimedes.txt").and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Chosen::from_text(&t)).unwrap_or_default();
    if let Some(folder) = std::env::var_os("LIMONITER_ARCHIMEDES_ROMS") {
        chosen.read.extend(find(&[folder.into()]).into_iter().map(|(os, image)| (os.id.to_string(), Arc::new(image))));
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(chosen.clone());
    }
    chosen
}

/// Makes a change to what's chosen, and writes it down.
pub fn change(with: impl FnOnce(&mut Chosen)) {
    let mut now = chosen();
    with(&mut now);
    if let Some(file) = own_file("archimedes.txt") {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(&file, now.to_text());
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(now);
    }
}

/// Keeps every version that's whole among the files or folders chosen, and puts the newest of them in; what they are.
pub fn choose(paths: &[PathBuf]) -> Result<Vec<&'static str>, String> {
    let found = find(paths);
    let Some((newest, _)) = found.first() else {
        return Err(crate::i18n::tr("There isn't a whole RISC OS Limoniter knows there. It can be one file of 512K or 2MB, or all four of its chips (or eight of half the size).").into());
    };
    let using = newest.id.to_string();
    let names = found.iter().map(|(os, _)| os.name).collect();
    change(|chosen| {
        for (os, image) in found {
            // Made whole from its chips, it has no file of its own until it's kept, so there's none to leave it in.
            let kept = crate::rom_store::keep("archimedes", Path::new(""), &format!("riscos-{}.rom", os.id), &image);
            if !kept.as_os_str().is_empty() {
                chosen.roms.insert(os.id.into(), kept);
            }
            chosen.read.insert(os.id.into(), Arc::new(image));
        }
        chosen.using = Some(using);
    });
    Ok(names)
}

/// A version's ROM, read if it hasn't been; or what's wrong with it.
pub fn rom(os: &Os) -> Result<Arc<Vec<u8>>, String> {
    let chosen = chosen();
    if let Some(image) = chosen.read.get(os.id) {
        return Ok(image.clone());
    }
    let path = chosen.roms.get(os.id).ok_or_else(|| crate::i18n::tf!("{} hasn't been chosen.", os.name))?;
    let image = std::fs::read(path).map_err(|e| crate::i18n::tf!("The ROM chosen before, {}, can't be read: {e}", path.display()))?;
    if identify(&image) != Some(os) {
        return Err(crate::i18n::tf!("The ROM chosen before, {}, isn't {} any more.", path.display(), os.name));
    }
    let image = Arc::new(image);
    if let Ok(mut kept) = CHOSEN.write()
        && let Some(kept) = kept.as_mut()
    {
        kept.read.insert(os.id.into(), image.clone());
    }
    Ok(image)
}

fn battery_file(os: &Os) -> Option<PathBuf> {
    own_file(&format!("archimedes-cmos-{}.bin", os.id))
}

/// What the battery has kept for a version: nothing the first time, when RISC OS puts its own usual settings there.
pub fn battery(os: &Os) -> Option<[u8; 256]> {
    std::fs::read(battery_file(os)?).ok()?.try_into().ok()
}

pub fn keep_battery(os: &Os, memory: &[u8; 256]) {
    if let Some(file) = battery_file(os) {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(file, memory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_kept_as_text() {
        let mut chosen = Chosen { using: Some("200".into()), megabytes: Some(1), ..Chosen::default() };
        chosen.roms.insert("200".into(), "/roms/a=b.rom".into());
        chosen.roms.insert("310".into(), "/roms/riscos-310.rom".into());
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
        assert_eq!(chosen.version().unwrap().id, "200");
        assert_eq!(chosen.versions().iter().map(|os| os.id).collect::<Vec<_>>(), ["310", "200"]);
        chosen.using = Some("311".into());
        assert_eq!(chosen.version().unwrap().id, "310", "one that isn't there can't be in");
        assert_eq!(Chosen::from_text("megabytes=3\nnonsense=1\n310=\n"), Chosen::default());
    }

    #[test]
    fn chips_go_together_a_byte_from_each() {
        let image = interleave([&[0, 4], &[1, 5], &[2, 6], &[3, 7]]);
        assert_eq!(image, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(chip(&image, 2), [2, 6]);
        assert_eq!(identify(&vec![0; 0x8_0000]), None);
        assert_eq!(identify(&image), None);
        assert!(choose(&[]).is_err());
    }

    /// The person's own ROM as one file (`LIMONITER_RISCOS_ROM`), and taken apart: into its four chips, and into
    /// eight, in a folder with other things.
    #[test]
    #[ignore = "needs a RISC OS ROM"]
    fn a_real_rom_is_known_whole_and_in_pieces() {
        let Some(path) = std::env::var_os("LIMONITER_RISCOS_ROM") else { return };
        let image = std::fs::read(path).unwrap();
        let os = identify(&image).expect("one that's known");
        let four: Vec<File> = (0..4).rev().map(|n| (PathBuf::from(format!("{n}")), chip(&image, n))).collect();
        let mut eight: Vec<File> = four.iter().flat_map(|(p, b)| b.chunks(b.len() / 2).map(|half| (p.clone(), half.to_vec())).collect::<Vec<_>>()).collect();
        eight.reverse();
        eight.push((PathBuf::from("other"), vec![7; 0x4_0000]));
        for files in [&four, &eight] {
            let found = whole_ones(files);
            assert_eq!(found.len(), 1);
            assert!(found[0].0 == os && found[0].1 == image);
        }
        assert!(whole_ones(&four[1..]).is_empty(), "not with a chip missing");
    }
}
