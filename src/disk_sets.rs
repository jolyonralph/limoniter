//! Programs on several disks, run as a set: which machines take one, finding the set from any of its disks (by
//! number or letter in the name, an `.m3u` list, or a ZIP holding several disks), and, while it runs, which disk is in
//! and how another is put in. The disks go to the core as a playlist (see `machine_launch::prepare_set`); changing
//! them is done by the helper through libretro's disk control interface, or, with a helper from before 0.1.4 or a
//! core without that interface, by starting the machine again with the disk asked for first.

use crate::running::{Machine, Runnable};
use std::path::{Path, PathBuf};

/// A set has at least this many disks; one alone runs as it always has.
const LEAST: usize = 2;
/// The most disks taken from one ZIP.
const MOST: usize = 16;

/// The kind of machine a set runs on, as `machine_launch` names kinds, for machines whose core takes a list of disks
/// and can change them: PUAE's Amiga, VICE's C64, Hatari's ST, Fuse's Spectrums and DOSBox Pure's PC.
pub fn kind(machine: Machine) -> Option<&'static str> {
    match machine {
        Machine::Amiga => Some("amiga"),
        Machine::C64 => Some("c64"),
        Machine::AtariSt => Some("st"),
        Machine::Spectrum48 | Machine::Spectrum128 | Machine::SpectrumPlus3 => Some("spectrum"),
        Machine::Pc => Some("pc"),
        _ => None,
    }
}

/// The endings of the disk (or tape) images a kind of machine changes, lower case.
pub fn endings(kind: &str) -> &'static [&'static str] {
    match kind {
        "amiga" => &["adf", "adz", "dms", "ipf"],
        "c64" => &["d64", "d71", "d81", "g64", "x64"],
        "st" => &["st", "msa", "stx", "dim"],
        "spectrum" => &["dsk", "trd", "scl", "tzx", "tap"],
        "pc" => &["img", "ima", "vfd"],
        _ => &[],
    }
}

/// Whether the core for a kind of machine reads a label after `|` on each line of an `.m3u`, as PUAE's and VICE's
/// do. Fuse and Hatari would take the label for part of the file's name.
pub fn labels_in_list(kind: &str) -> bool {
    matches!(kind, "amiga" | "c64")
}

fn ending_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn is_zip(path: &Path) -> bool {
    ending_of(&path.to_string_lossy()) == "zip"
}

fn is_list(path: &Path) -> bool {
    matches!(ending_of(&path.to_string_lossy()).as_str(), "m3u" | "m3u8")
}

/// Names put in order as people number disks: the numbers in them compared as numbers, so 2 comes before 10.
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut chars = name.chars().peekable();
    while let Some(&c) = chars.peek() {
        let mut run = String::new();
        let digits = c.is_ascii_digit();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() != digits {
                break;
            }
            run.push(c.to_ascii_lowercase());
            chars.next();
        }
        key.push(if digits { (0, run.parse().unwrap_or(u64::MAX), String::new()) } else { (1, 0, run) });
    }
    key
}

/// The disk images in a ZIP that fit a kind of machine, by their paths inside it, in disk order, with their bytes.
pub fn zip_disks(zip: Vec<u8>, kind: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let volume = crate::media::open(std::sync::Arc::new(zip), "set.zip")?;
    let wanted = endings(kind);
    let mut found = Vec::new();
    // The top level and one folder down, as a set is usually packed.
    let top = volume.list(None)?;
    let mut entries: Vec<(String, crate::media::Entry)> = Vec::new();
    for entry in top {
        if entry.is_dir {
            for inner in volume.list(Some(&entry)).unwrap_or_default() {
                entries.push((format!("{}/{}", entry.name, inner.name), inner));
            }
        } else {
            entries.push((entry.name.clone(), entry));
        }
    }
    for (name, entry) in entries {
        if !entry.is_dir && wanted.contains(&ending_of(&name).as_str()) && found.len() < MOST {
            found.push((name, volume.read(&entry)?));
        }
    }
    found.sort_by_key(|(name, _)| natural_key(name));
    Ok(found)
}

/// The set a file belongs to, for a kind of machine, and the place in it of the disk chosen (`inside`, a disk picked
/// in a ZIP's list, by name). A ZIP's disks are unpacked into `unpack_to`. `None` when it isn't a set of two or more.
pub fn find(kind: &str, source: &Path, inside: Option<&str>, unpack_to: &Path) -> Option<(Vec<PathBuf>, usize)> {
    if is_zip(source) {
        let disks = zip_disks(std::fs::read(source).ok()?, kind).ok()?;
        if disks.len() < LEAST {
            return None;
        }
        std::fs::create_dir_all(unpack_to).ok()?;
        let mut paths = Vec::new();
        let mut at = 0;
        for (n, (name, bytes)) in disks.iter().enumerate() {
            let file = Path::new(name).file_name()?.to_string_lossy().into_owned();
            // Numbered, so two disks of the same name in different folders don't meet.
            let path = unpack_to.join(format!("{:02} {file}", n + 1));
            std::fs::write(&path, bytes).ok()?;
            if inside.is_some_and(|i| i == name || i == file) {
                at = n;
            }
            paths.push(path);
        }
        return Some((paths, at));
    }
    let (set, at) = crate::machine_launch::disk_set(source);
    let wanted = endings(kind);
    let fits = set.iter().all(|p| wanted.contains(&ending_of(&p.to_string_lossy()).as_str()));
    (set.len() >= LEAST && fits).then_some((set, at))
}

/// What F9 runs for a file that's a whole set rather than one disk (an `.m3u`, or a ZIP with nothing picked in it):
/// its first disk, which says which machine it's for. The set itself is found again when the machine starts.
pub fn first_disk(source: &Path) -> Option<Runnable> {
    if is_list(source) {
        let (set, _) = crate::machine_launch::disk_set(source);
        let first = set.first().filter(|_| set.len() >= LEAST)?;
        let name = first.file_name()?.to_string_lossy().into_owned();
        return Runnable::from_file(&name, std::fs::read(first).ok()?);
    }
    if is_zip(source) {
        let bytes = std::fs::read(source).ok()?;
        for kind in ["amiga", "c64", "st", "spectrum", "pc"] {
            let disks = zip_disks(bytes.clone(), kind).ok()?;
            if disks.len() >= LEAST {
                let (name, bytes) = disks.into_iter().next()?;
                let name = Path::new(&name).file_name()?.to_string_lossy().into_owned();
                return Runnable::from_file(&name, bytes);
            }
        }
    }
    None
}

/// How a set is started: from which file (a disk of it, a list or a ZIP), which disk in it was chosen, and which
/// disk goes first (in DF0 on an Amiga), which is the first disk unless a restart puts another there.
#[derive(Clone, Debug, PartialEq)]
pub struct SetStart {
    pub source: PathBuf,
    pub inside: Option<String>,
    pub first: usize,
}

/// One disk of the set a machine is running.
#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    /// What it's called, from the original file's name.
    pub name: String,
    /// The copy the core reads.
    pub path: PathBuf,
    /// Its place in the core's list, once known.
    pub index: Option<u32>,
}

/// What a click on a disk does.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The helper is asked to put the core's disk `index` in.
    Swap(u32),
    /// The helper can't change disks: the machine starts again with this disk of the set first.
    Restart(usize),
    /// It's in already, or there's nothing to do.
    Nothing,
}

/// The disks of the set a machine is running, which is in, and a change asked for until the helper answers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disks {
    pub disks: Vec<Disk>,
    pub at: usize,
    /// The command sent and the disk it puts in.
    pub pending: Option<(u64, usize)>,
    /// Disks being added to the core's list (from Drive A): the command and the disk it's for.
    pub adding: Vec<(u64, usize)>,
}

impl Disks {
    /// A set as `prepare_set` laid it out: `order[k]` is the set's disk in the core's place k.
    pub fn from_launch(names: &[PathBuf], copies: &[PathBuf], order: &[usize]) -> Disks {
        let mut disks: Vec<Disk> = names.iter().map(|n| Disk { name: name_of(n), path: PathBuf::new(), index: None }).collect();
        for (place, &disk) in order.iter().enumerate() {
            if let (Some(d), Some(copy)) = (disks.get_mut(disk), copies.get(place)) {
                d.path = copy.clone();
                d.index = Some(place as u32);
            }
        }
        Disks { disks, at: order.first().copied().unwrap_or(0), pending: None, adding: Vec::new() }
    }

    /// What putting disk `n` in takes: a swap if the helper can (`can_swap`, the helper's and the core's say), or a
    /// restart with it first.
    pub fn change(&self, n: usize, can_swap: bool) -> Change {
        if n >= self.disks.len() || (n == self.at && self.pending.is_none()) {
            return Change::Nothing;
        }
        match self.disks[n].index {
            Some(index) if can_swap => Change::Swap(index),
            _ => Change::Restart(n),
        }
    }

    /// The disk after the one in, round to the first.
    pub fn next(&self) -> usize {
        if self.disks.is_empty() { 0 } else { (self.at + 1) % self.disks.len() }
    }

    /// Takes in the helper's answer to a swap: the disk is in, or the words of why not.
    pub fn answered(&mut self, id: u64, reply: Result<serde_json::Value, String>) -> Option<Result<String, String>> {
        let (sent, disk) = self.pending?;
        if sent != id {
            return None;
        }
        self.pending = None;
        Some(match reply {
            Ok(value) => {
                // The core says which is in now, which is believed over what was asked.
                if let Some(index) = value["index"].as_u64() {
                    self.at = self.disks.iter().position(|d| d.index == Some(index as u32)).unwrap_or(disk);
                } else {
                    self.at = disk;
                }
                Ok(crate::i18n::tf!("Disk {} of {} is in: {}", self.at + 1, self.disks.len(), self.disks[self.at].name))
            }
            Err(problem) => Err(problem),
        })
    }

    /// Takes in the answer to a disk added to the core's list: where it went.
    pub fn added(&mut self, id: u64, reply: &Result<serde_json::Value, String>) -> bool {
        let Some(place) = self.adding.iter().position(|(sent, _)| *sent == id) else { return false };
        let (_, disk) = self.adding.remove(place);
        if let (Ok(value), Some(d)) = (reply, self.disks.get_mut(disk)) {
            d.index = value["added"].as_u64().map(|i| i as u32);
            if value["index"].as_u64().is_some_and(|i| Some(i as u32) == d.index) {
                self.at = disk;
            }
        }
        true
    }
}

/// A disk's name for the panel: its file's, without the ending.
pub fn name_of(path: &Path) -> String {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // A ZIP's disks were numbered when unpacked: the number isn't part of the name.
    match name.split_once(' ') {
        Some((n, rest)) if n.len() == 2 && n.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => rest.to_string(),
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-disksets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn adf(n: u8) -> Vec<u8> {
        let mut bytes = vec![n; 901_120];
        bytes[..4].copy_from_slice(b"DOS\0");
        bytes
    }

    #[test]
    fn a_zip_of_several_disks_is_a_set_in_disk_order() {
        let dir = scratch("zip");
        let zip = crate::limamp_skin::tests::stored_zip(&[("readme.txt", b"hi".to_vec()), ("Tunes/Tunes-10.adf", adf(10)), ("Tunes/Tunes-2.adf", adf(2)), ("Tunes/Tunes-1.adf", adf(1))]);
        let source = dir.join("Amazing Tunes II.zip");
        std::fs::write(&source, &zip).unwrap();
        let (set, at) = find("amiga", &source, Some("Tunes/Tunes-2.adf"), &dir.join("unpacked")).unwrap();
        assert_eq!(set.len(), 3, "the readme isn't a disk");
        assert_eq!(at, 1, "the disk picked in the ZIP's list");
        assert_eq!(std::fs::read(&set[0]).unwrap()[4], 1);
        assert_eq!(std::fs::read(&set[2]).unwrap()[4], 10, "10 comes after 2");
        assert_eq!(name_of(&set[2]), "Tunes-10");
        // F9 on the ZIP itself, with nothing picked, runs the first disk, on the Amiga.
        let first = first_disk(&source).unwrap();
        assert_eq!((first.machine, first.bytes[4]), (Machine::Amiga, 1));
        // A ZIP with one disk is no set; nor are disks for another machine.
        let lone = dir.join("lone.zip");
        std::fs::write(&lone, crate::limamp_skin::tests::stored_zip(&[("a.adf", adf(1))])).unwrap();
        assert!(find("amiga", &lone, None, &dir.join("u2")).is_none());
        assert!(find("c64", &source, None, &dir.join("u3")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_list_or_named_disks_are_a_set_and_one_alone_isnt() {
        let dir = scratch("named");
        for n in 1..=3 {
            std::fs::write(dir.join(format!("Game (Disk {n} of 3).adf")), adf(n)).unwrap();
        }
        std::fs::write(dir.join("Solo.adf"), adf(9)).unwrap();
        let (set, at) = find("amiga", &dir.join("Game (Disk 3 of 3).adf"), None, &dir.join("u")).unwrap();
        assert_eq!((set.len(), at), (3, 2));
        assert!(find("amiga", &dir.join("Solo.adf"), None, &dir.join("u")).is_none());
        std::fs::write(dir.join("game.m3u"), "Game (Disk 2 of 3).adf\nGame (Disk 1 of 3).adf\n").unwrap();
        assert_eq!(first_disk(&dir.join("game.m3u")).unwrap().bytes[4], 2, "a list's own order");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disk_is_swapped_when_the_helper_can_and_restarted_first_when_it_cant() {
        let names: Vec<PathBuf> = (1..=3).map(|n| PathBuf::from(format!("Tunes (Disk {n} of 3).adf"))).collect();
        let copies: Vec<PathBuf> = (1..=3).map(|n| PathBuf::from(format!("set-{n}.adf"))).collect();
        let mut disks = Disks::from_launch(&names, &copies, &[0, 1, 2]);
        assert_eq!((disks.at, disks.next()), (0, 1));
        assert_eq!(disks.change(2, true), Change::Swap(2));
        assert_eq!(disks.change(2, false), Change::Restart(2));
        assert_eq!(disks.change(0, true), Change::Nothing, "it's in already");
        disks.pending = Some((7, 2));
        assert_eq!(disks.answered(6, Ok(serde_json::json!({}))), None, "another command's reply");
        let said = disks.answered(7, Ok(serde_json::json!({"index": 2}))).unwrap().unwrap();
        assert_eq!(disks.at, 2);
        assert!(said.contains("Disk 3 of 3"), "{said}");
        assert_eq!(disks.next(), 0, "round to the first");
        // Started again with disk 3 first, the core's places are in that order.
        let restarted = Disks::from_launch(&names, &copies, &[2, 0, 1]);
        assert_eq!((restarted.at, restarted.disks[0].index, restarted.disks[2].index), (2, Some(1), Some(0)));
        // A disk added from Drive A learns its place, and is in if the core says so.
        let mut more = disks.clone();
        more.disks.push(Disk { name: "Extra".into(), path: "extra.adf".into(), index: None });
        more.adding.push((9, 3));
        assert!(more.added(9, &Ok(serde_json::json!({"added": 3, "index": 3}))));
        assert_eq!((more.disks[3].index, more.at), (Some(3), 3));
    }
}
