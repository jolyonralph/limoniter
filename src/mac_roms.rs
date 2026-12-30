//! The ROMs for the built-in Mac, which are Apple's and which Limoniter can't give away. The person chooses the ones they
//! have, once. Each starts with the sum of its own words, which is how Apple's engineers and everyone since have told them apart, so it's
//! known by that, and checked by it. They're kept in Limoniter's ROM folder, and what was chosen in `mac.txt` beside the
//! settings, with the model and its memory, its hard disk and the floppies last put in the Mac that has a tab of its own, and (in files of their own) the parameter RAM each
//! model's battery keeps.

use crate::mac_machine::Model;
use crate::mac_machine::v8::Monitor;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(test))]
use std::sync::RwLock;

/// A ROM Limoniter knows.
#[derive(Debug, PartialEq, Eq)]
pub struct Rom {
    /// The sum it starts with.
    pub sum: u32,
    pub name: &'static str,
    pub bytes: usize,
    pub models: &'static [Model],
}

/// Those known, the preferred first for each model.
pub const KNOWN: [Rom; 16] = [
    Rom { sum: 0x4D1F_8172, name: "Macintosh Plus, version 3", bytes: 0x2_0000, models: &[Model::Plus] },
    Rom { sum: 0x4D1E_EAE1, name: "Macintosh Plus, version 2", bytes: 0x2_0000, models: &[Model::Plus] },
    Rom { sum: 0x4D1E_EEE1, name: "Macintosh Plus, version 1", bytes: 0x2_0000, models: &[Model::Plus] },
    Rom { sum: 0xB2E3_62A8, name: "Macintosh SE", bytes: 0x4_0000, models: &[Model::Se] },
    Rom { sum: 0xB306_E171, name: "Macintosh SE FDHD", bytes: 0x4_0000, models: &[Model::Se] },
    Rom { sum: 0x9722_1136, name: "Macintosh SE/30", bytes: 0x4_0000, models: &[Model::Se30] },
    Rom { sum: 0x368C_ADFE, name: "Macintosh IIci", bytes: 0x8_0000, models: &[Model::Iici] },
    Rom { sum: 0xA49F_9914, name: "Macintosh Classic", bytes: 0x8_0000, models: &[Model::Classic] },
    Rom { sum: 0x350E_ACF0, name: "Macintosh LC", bytes: 0x8_0000, models: &[Model::Lc] },
    Rom { sum: 0x35C2_8F5F, name: "Macintosh LC II", bytes: 0x8_0000, models: &[Model::Lc2] },
    Rom { sum: 0x3193_670E, name: "Macintosh Classic II", bytes: 0x8_0000, models: &[Model::Classic2] },
    Rom { sum: 0xECD9_9DC0, name: "Macintosh Color Classic", bytes: 0x10_0000, models: &[Model::ColorClassic] },
    Rom { sum: 0xECBB_C41C, name: "Macintosh LC III", bytes: 0x10_0000, models: &[Model::Lc3] },
    Rom { sum: 0xEC90_4829, name: "Macintosh LC III, a later one", bytes: 0x10_0000, models: &[Model::Lc3] },
    Rom { sum: 0x28BA_4E50, name: "Macintosh 512K", bytes: 0x1_0000, models: &[Model::Mac512, Model::Mac128] },
    Rom { sum: 0x28BA_61CE, name: "Macintosh 128K", bytes: 0x1_0000, models: &[Model::Mac128, Model::Mac512] },
];

/// How much is read of what was chosen: nobody's folder of ROMs has this many.
const MOST_FILES: usize = 1000;

/// The words of a ROM after its first two, added up.
fn sum(image: &[u8]) -> u32 {
    image.as_chunks::<2>().0.iter().skip(2).fold(0, |sum, word| sum.wrapping_add(u32::from(u16::from_be_bytes(*word))))
}

/// Which ROM this is, if it's one that's known and whole.
pub fn identify(image: &[u8]) -> Option<&'static Rom> {
    let first = u32::from_be_bytes(*image.first_chunk()?);
    KNOWN.iter().find(|rom| rom.sum == first && rom.bytes == image.len()).filter(|rom| {
        // The second half of the Classic's, with the disk in it, isn't counted.
        let counted = if rom.models == [Model::Classic] { 0x4_0000 } else { image.len() };
        sum(&image[..counted]) == first
    })
}

fn could_be_a_rom(size: usize) -> bool {
    KNOWN.iter().any(|rom| rom.bytes == size)
}

/// Every ROM that's known among the files chosen, or in a folder and the folders in it, four deep, ZIP archives too.
pub fn find(paths: &[PathBuf]) -> Vec<(&'static Rom, Vec<u8>)> {
    let mut found: Vec<(&'static Rom, Vec<u8>)> = Vec::new();
    let mut take = |bytes: Vec<u8>| {
        if let Some(rom) = identify(&bytes)
            && !found.iter().any(|(had, _)| *had == rom)
        {
            found.push((rom, bytes));
        }
    };
    let mut left: Vec<(PathBuf, usize)> = paths.iter().map(|p| (p.clone(), 0)).collect();
    let mut read = 0;
    while let Some((path, depth)) = left.pop() {
        if path.is_dir() {
            if depth <= 4
                && let Ok(entries) = std::fs::read_dir(&path)
            {
                left.extend(entries.flatten().map(|e| (e.path(), depth + 1)));
            }
            continue;
        }
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        if read >= MOST_FILES {
            break;
        }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && size < 64 * 1024 * 1024 {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let Ok(archive) = crate::media::zip::Zip::open(Arc::new(bytes)) else { continue };
            for member in archive.file_names().into_iter().take(MOST_FILES) {
                if let Some(Ok(bytes)) = archive.read_path(&member) {
                    take(bytes);
                }
            }
            read += 1;
        } else if could_be_a_rom(size as usize) {
            read += 1;
            if let Ok(bytes) = std::fs::read(&path) {
                take(bytes);
            }
        }
    }
    found.sort_by_key(|(rom, _)| KNOWN.iter().position(|k| k == *rom));
    found
}

/// What's been chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub roms: BTreeMap<u32, PathBuf>,
    /// The ROM in use, by its sum; a model takes another if it can't use this one.
    pub using: Option<u32>,
    pub model: Option<Model>,
    /// The memory in K.
    pub kilobytes: Option<usize>,
    /// The screen of a Mac that has a choice of them.
    pub screen: Option<Monitor>,
    /// The hard disk that's in, if there's one: Limoniter's own, or an image of the person's.
    pub hard_disk: Option<PathBuf>,
    /// The floppies last put in the drives of the Mac that has a tab of its own.
    pub floppies: [Option<PathBuf>; 2],
    /// Those read already, or found only for this run.
    read: BTreeMap<u32, Arc<Vec<u8>>>,
}

impl Chosen {
    fn to_text(&self) -> String {
        let mut text: String = self.roms.iter().map(|(sum, path)| format!("{sum:08X}={}\n", path.display())).collect();
        if let Some(using) = self.using {
            text += &format!("using={using:08X}\n");
        }
        if let Some(model) = self.model {
            text += &format!("model={}\n", model.id());
        }
        if let Some(kilobytes) = self.kilobytes {
            text += &format!("kilobytes={kilobytes}\n");
        }
        if let Some(screen) = self.screen {
            text += &format!("screen={}\n", screen.id());
        }
        if let Some(disk) = &self.hard_disk {
            text += &format!("hard-disk={}\n", disk.display());
        }
        for (name, disk) in ["floppy", "second-floppy"].into_iter().zip(&self.floppies) {
            if let Some(disk) = disk {
                text += &format!("{name}={}\n", disk.display());
            }
        }
        text
    }

    fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        let known = |value: &str| u32::from_str_radix(value, 16).ok().filter(|sum| KNOWN.iter().any(|r| r.sum == *sum));
        for (name, value) in text.lines().filter_map(|l| l.split_once('=')).map(|(n, v)| (n.trim(), v.trim())) {
            match name {
                "using" => chosen.using = known(value),
                "model" => chosen.model = Model::ALL.into_iter().find(|m| m.id() == value),
                "kilobytes" => chosen.kilobytes = value.parse().ok(),
                "screen" => chosen.screen = Monitor::ALL.into_iter().find(|m| m.id() == value),
                "hard-disk" if !value.is_empty() => chosen.hard_disk = Some(value.into()),
                "floppy" if !value.is_empty() => chosen.floppies[0] = Some(value.into()),
                "second-floppy" if !value.is_empty() => chosen.floppies[1] = Some(value.into()),
                sum if !value.is_empty() => {
                    if let Some(sum) = known(sum) {
                        chosen.roms.insert(sum, value.into());
                    }
                }
                _ => {}
            }
        }
        chosen
    }

    /// The ROMs there are, in the order they're preferred in.
    pub fn there(&self) -> Vec<&'static Rom> {
        KNOWN.iter().filter(|rom| self.roms.contains_key(&rom.sum) || self.read.contains_key(&rom.sum)).collect()
    }

    /// The ROM a model has in: the one picked if it can use it, or else the one it prefers.
    pub fn rom_for(&self, model: Model) -> Option<&'static Rom> {
        let there: Vec<&Rom> = self.there().into_iter().filter(|rom| rom.models.contains(&model)).collect();
        // The 128K and the 512K each prefer their own, which come in opposite orders.
        there.iter().find(|r| Some(r.sum) == self.using).or_else(|| there.iter().min_by_key(|r| r.models.iter().position(|m| *m == model))).copied()
    }

    /// The models that can be run with the ROMs there are.
    pub fn models(&self) -> Vec<Model> {
        Model::ALL.into_iter().filter(|m| self.rom_for(*m).is_some()).collect()
    }

    /// The model to run: the one picked, or else the Plus if it can be.
    pub fn model(&self) -> Option<Model> {
        let models = self.models();
        let picked = self.model.filter(|m| models.contains(m));
        picked.or_else(|| models.iter().copied().find(|m| *m == Model::Plus)).or_else(|| models.last().copied())
    }

    /// The memory for a model: what was picked, if it can have that, or its usual.
    pub fn memory(&self, model: Model) -> usize {
        self.kilobytes.filter(|k| model.memory().contains(k)).unwrap_or(model.memory()[0])
    }
}

#[cfg(not(test))]
static CHOSEN: RwLock<Option<Chosen>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// What's been chosen in a test, which is that test's alone, and the file it has for a hard disk.
    static CHOSEN_HERE: std::cell::RefCell<Option<Chosen>> = const { std::cell::RefCell::new(None) };
    pub static TEST_HARD_DISK: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn known() -> Option<Chosen> {
    #[cfg(test)]
    return CHOSEN_HERE.with_borrow(Clone::clone);
    #[cfg(not(test))]
    CHOSEN.read().ok().and_then(|c| c.clone())
}

fn know(chosen: Chosen) {
    #[cfg(test)]
    CHOSEN_HERE.set(Some(chosen));
    #[cfg(not(test))]
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(chosen);
    }
}

/// For a test: a ROM of its own making, as if it had been chosen.
#[cfg(test)]
pub fn choose_for_test(sum: u32, image: Vec<u8>) {
    change(|c| drop(c.read.insert(sum, Arc::new(image))));
}

/// A file of Limoniter's own beside the settings; none in a test, which never reads or writes the person's.
fn own_file(name: &str) -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|dir| dir.join(name)) }
}

/// What's been chosen, read the first time it's asked for, with any ROMs in the folder `LIMONITER_MAC_ROMS` names (for
/// pictures and tests) found there and not kept.
pub fn chosen() -> Chosen {
    if let Some(known) = known() {
        return known;
    }
    let mut chosen = own_file("mac.txt").and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Chosen::from_text(&t)).unwrap_or_default();
    if let Some(folder) = std::env::var_os("LIMONITER_MAC_ROMS") {
        chosen.read.extend(find(&[folder.into()]).into_iter().map(|(rom, image)| (rom.sum, Arc::new(image))));
    }
    know(chosen.clone());
    chosen
}

/// Makes a change to what's chosen, and writes it down.
pub fn change(with: impl FnOnce(&mut Chosen)) {
    let mut now = chosen();
    with(&mut now);
    if let Some(file) = own_file("mac.txt") {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(&file, now.to_text());
    }
    know(now);
}

/// Keeps every ROM that's known among the files or folders chosen.
pub fn choose(paths: &[PathBuf]) -> Result<(), String> {
    let found = find(paths);
    if found.is_empty() {
        return Err(crate::i18n::tr("There isn't a ROM there that Limoniter knows as a Macintosh 128K's, 512K's, Plus's, SE's or Classic's. Each is one file, of 64K to 512K, and it has to be whole: its own checksum is checked.").into());
    }
    change(|chosen| {
        for (rom, image) in found {
            // Out of an archive, it has no file of its own until it's kept, so there's none to leave it in.
            let kept = crate::rom_store::keep("mac", Path::new(""), &format!("mac-{:08X}.rom", rom.sum), &image);
            if !kept.as_os_str().is_empty() {
                chosen.roms.insert(rom.sum, kept);
            }
            chosen.read.insert(rom.sum, Arc::new(image));
        }
    });
    Ok(())
}

/// A ROM's bytes, read if they haven't been; or what's wrong.
pub fn read(rom: &Rom) -> Result<Arc<Vec<u8>>, String> {
    let mut chosen = chosen();
    if let Some(image) = chosen.read.get(&rom.sum) {
        return Ok(image.clone());
    }
    let path = chosen.roms.get(&rom.sum).ok_or_else(|| crate::i18n::tf!("{} hasn't been chosen.", rom.name))?;
    let image = std::fs::read(path).map_err(|e| crate::i18n::tf!("The ROM chosen before, {}, can't be read: {e}", path.display()))?;
    if identify(&image) != Some(rom) {
        return Err(crate::i18n::tf!("The ROM chosen before, {}, isn't {} any more.", path.display(), rom.name));
    }
    let image = Arc::new(image);
    chosen.read.insert(rom.sum, image.clone());
    know(chosen);
    Ok(image)
}

/// The file for it: beside the settings, or in a saved machine's own folder.
fn battery_file(model: Model, folder: Option<&Path>) -> Option<PathBuf> {
    let name = format!("mac-pram-{}.bin", model.id());
    folder.map_or_else(|| own_file(&name), |folder| Some(folder.join(&name)))
}

/// What a model's battery has kept: nothing the first time, when its ROM puts the usual settings there.
pub fn battery(model: Model, folder: Option<&Path>) -> Option<[u8; 256]> {
    std::fs::read(battery_file(model, folder)?).ok()?.try_into().ok()
}

pub fn keep_battery(model: Model, folder: Option<&Path>, memory: &[u8; 256]) {
    if let Some(file) = battery_file(model, folder) {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(file, memory);
    }
}

/// Where Limoniter's own hard disk for it is.
pub fn own_hard_disk() -> Option<PathBuf> {
    #[cfg(test)]
    return TEST_HARD_DISK.with_borrow(Clone::clone);
    #[cfg(not(test))]
    own_file("mac-hard-disk.img")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_kept_as_text() {
        let mut chosen = Chosen { using: Some(0x28BA_61CE), model: Some(Model::Mac512), kilobytes: Some(512), hard_disk: Some("/a/b=c.img".into()), floppies: [None, Some("/a/d=e.dsk".into())], ..Chosen::default() };
        chosen.roms.insert(0x28BA_61CE, "/roms/a=b.rom".into());
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
        assert_eq!((chosen.models(), chosen.model()), (vec![Model::Mac128, Model::Mac512], Some(Model::Mac512)));
        chosen.roms.insert(0x4D1F_8172, "/roms/plus.rom".into());
        assert_eq!(chosen.rom_for(Model::Plus).unwrap().sum, 0x4D1F_8172, "one it can't use isn't in it");
        chosen.model = None;
        assert_eq!((chosen.model(), chosen.memory(Model::Plus)), (Some(Model::Plus), 1024));
        chosen.using = None;
        chosen.roms.insert(0x28BA_4E50, "/roms/512.rom".into());
        assert_eq!(chosen.rom_for(Model::Mac128).unwrap().sum, 0x28BA_61CE);
        assert_eq!(chosen.rom_for(Model::Mac512).unwrap().sum, 0x28BA_4E50);
        assert_eq!(Chosen::from_text("model=II\nnonsense=1\n28BA61CE=\nusing=12345678\n"), Chosen::default());
    }

    #[test]
    fn a_rom_is_known_by_its_own_sum() {
        // One made up, whose words come to a sum that's known but for how they're got to.
        let mut image = vec![0u8; 0x1_0000];
        image[..4].copy_from_slice(&0x28BA_61CEu32.to_be_bytes());
        assert_eq!(identify(&image), None, "its words don't come to that");
        let mut left = 0x28BA_61CEu32;
        for word in image.as_chunks_mut::<2>().0.iter_mut().skip(2) {
            let part = left.min(0xFFFF);
            *word = (part as u16).to_be_bytes();
            left -= part;
        }
        assert_eq!(identify(&image).map(|r| r.name), Some("Macintosh 128K"));
        image.push(0);
        assert_eq!(identify(&image), None);
        assert!(choose(&[]).is_err());
    }

    /// The person's own, from the folder `LIMONITER_MAC_ROMS` names.
    #[test]
    #[ignore = "needs a Mac's ROMs"]
    fn real_roms_are_known() {
        let Some(folder) = std::env::var_os("LIMONITER_MAC_ROMS") else { return };
        let found = find(&[folder.into()]);
        assert!(!found.is_empty());
        for (rom, image) in found {
            assert_eq!(identify(&image), Some(rom));
        }
    }
}
