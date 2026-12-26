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

/// How many drives a core makes from a set's list at the most: PUAE's multidrive fills DF0 to DF3 from the first four
/// disks. The other cores take the list in one drive (VICE keeps its multidrive off, and Hatari, Fuse and DOSBox Pure
/// change the disk in their first drive), so a set there has one drive in the panel.
pub fn most_drives(kind: &str) -> usize {
    if kind == "amiga" { 4 } else { 1 }
}

/// The drives the panel shows for a set of `disks` disks: a drive for each disk, up to the most the core makes.
pub fn drive_count(kind: &str, disks: usize) -> usize {
    most_drives(kind).min(disks).max(1)
}

/// What the machine calls its drive number `k` (from 0).
pub fn drive_label(kind: &str, k: usize) -> String {
    match kind {
        "amiga" => format!("DF{k}:"),
        "c64" => crate::i18n::tf!("Drive {}", k + 8),
        "st" => format!("{}:", char::from(b'A' + k.min(25) as u8)),
        _ => crate::i18n::tf!("Drive {}", k + 1),
    }
}

/// How a set is started: from which file (a disk of it, a list or a ZIP), which disk of the set goes in each drive
/// (`order`, empty for the set's own order), and the files added to the set while it ran, after its own disks.
#[derive(Clone, Debug, PartialEq)]
pub struct SetStart {
    pub source: PathBuf,
    pub inside: Option<String>,
    pub order: Vec<Option<usize>>,
    pub extra: Vec<PathBuf>,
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

/// What goes into a drive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Empty,
    Disk(usize),
}

/// What putting something in a drive takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The helper is asked to put the core's disk `index` in the first drive.
    Swap(u32),
    /// The helper is asked to take the disk out of the first drive.
    Eject,
    /// The machine starts again with the disks in these drives: the helper can't do it, or it's not the first drive.
    Restart(Vec<Option<usize>>),
    /// It's so already, or there's nothing to do.
    Nothing,
}

/// The disks of the set a machine is running, which is in each drive, and a change asked for until the helper answers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disks {
    /// The kind of machine (as `kind` gives it), which names the drives.
    pub kind: String,
    pub disks: Vec<Disk>,
    /// The disk in each drive, or none. The first is the drive the helper's disk control changes.
    pub drives: Vec<Option<usize>>,
    /// The command sent and the disk it puts in the first drive (none: it takes the disk out).
    pub pending: Option<(u64, Option<usize>)>,
    /// Disks being added to the core's list (from Drive A, or a file chosen): the command and the disk it's for.
    pub adding: Vec<(u64, usize)>,
}

impl Disks {
    /// A set as `prepare_set` laid it out: `order[k]` is the set's disk in the core's place k, and `drives` which are
    /// in the drives. A disk left out of the core's list has no place.
    pub fn from_launch(kind: &str, names: &[PathBuf], copies: &[PathBuf], order: &[usize], drives: &[Option<usize>]) -> Disks {
        let mut disks: Vec<Disk> = names.iter().map(|n| Disk { name: name_of(n), path: PathBuf::new(), index: None }).collect();
        for (place, &disk) in order.iter().enumerate() {
            if let (Some(d), Some(copy)) = (disks.get_mut(disk), copies.get(place)) {
                d.path = copy.clone();
                d.index = Some(place as u32);
            }
        }
        Disks { kind: kind.to_string(), disks, drives: drives.to_vec(), pending: None, adding: Vec::new() }
    }

    /// The disk in the first drive, if any.
    #[cfg(test)]
    pub fn at(&self) -> Option<usize> {
        self.drives.first().copied().flatten()
    }

    /// The drive disk `n` is in, if it's in one.
    pub fn drive_of(&self, n: usize) -> Option<usize> {
        self.drives.iter().position(|d| *d == Some(n))
    }

    /// What a drive is called, as its machine calls it.
    pub fn label(&self, drive: usize) -> String {
        drive_label(&self.kind, drive)
    }

    /// What puts `target` in `drive`: a swap or an eject if the helper can (`can_swap`, the helper's and the core's say)
    /// and it's the first drive, else a restart with the new layout. A disk that's in another drive changes places
    /// with the one in this drive, which is always a restart.
    pub fn change(&self, drive: usize, target: Target, can_swap: bool) -> Change {
        if drive >= self.drives.len() {
            return Change::Nothing;
        }
        let mut layout = self.drives.clone();
        match target {
            Target::Empty => {
                if layout[drive].is_none() {
                    return Change::Nothing;
                }
                if drive == 0 && can_swap {
                    return Change::Eject;
                }
                layout[drive] = None;
            }
            Target::Disk(n) => {
                if n >= self.disks.len() || layout[drive] == Some(n) {
                    return Change::Nothing;
                }
                match self.drive_of(n) {
                    Some(other) => layout.swap(drive, other),
                    None => match self.disks[n].index {
                        Some(index) if drive == 0 && can_swap => return Change::Swap(index),
                        _ => layout[drive] = Some(n),
                    },
                }
            }
        }
        Change::Restart(layout)
    }

    /// Whether changing `drive` while the machine runs is possible: only the first drive, and only with a helper that can.
    pub fn live(&self, drive: usize, can_swap: bool) -> bool {
        drive == 0 && can_swap
    }

    /// Takes in the helper's answer to a swap or an eject: the change is made, or the words of why not.
    pub fn answered(&mut self, id: u64, reply: Result<serde_json::Value, String>) -> Option<Result<String, String>> {
        let (sent, disk) = self.pending?;
        if sent != id {
            return None;
        }
        self.pending = None;
        Some(match reply {
            Ok(value) => {
                let label = self.label(0);
                // The core says which is in now, which is believed over what was asked.
                let now = disk.map(|asked| value["index"].as_u64().and_then(|index| self.disks.iter().position(|d| d.index == Some(index as u32))).unwrap_or(asked));
                if let Some(slot) = self.drives.first_mut() {
                    *slot = now;
                }
                match now {
                    Some(n) => Ok(crate::i18n::tf!("{label} holds {}", self.disks[n].name)),
                    None => Ok(crate::i18n::tf!("{label} is empty")),
                }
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
            if value["index"].as_u64().is_some_and(|i| Some(i as u32) == d.index)
                && let Some(slot) = self.drives.first_mut()
            {
                *slot = Some(disk);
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

    fn tunes() -> Disks {
        let names: Vec<PathBuf> = (1..=4).map(|n| PathBuf::from(format!("Tunes (Disk {n} of 4).adf"))).collect();
        let copies: Vec<PathBuf> = (1..=4).map(|n| PathBuf::from(format!("set-{n}.adf"))).collect();
        // Four disks, but only three drives given a disk: the fourth is in the core's list for DF0 to change to.
        Disks::from_launch("amiga", &names, &copies, &[0, 1, 2, 3], &[Some(0), Some(1), Some(2), Some(3)])
    }

    #[test]
    fn the_first_drive_is_swapped_live_and_the_others_restart_with_a_new_layout() {
        let mut disks = tunes();
        disks.drives = vec![Some(0), Some(1), Some(2)];
        assert_eq!((disks.label(0).as_str(), disks.label(2).as_str()), ("DF0:", "DF2:"));
        assert_eq!(disks.change(0, Target::Disk(3), true), Change::Swap(3), "not in a drive: the helper puts it in DF0");
        assert_eq!(disks.change(0, Target::Disk(3), false), Change::Restart(vec![Some(3), Some(1), Some(2)]), "an old helper");
        assert_eq!(disks.change(1, Target::Disk(3), true), Change::Restart(vec![Some(0), Some(3), Some(2)]), "DF1 only by starting again");
        assert_eq!(disks.change(1, Target::Disk(1), true), Change::Nothing, "it's in already");
        // A disk that's in another drive changes places with this drive's, always by a restart.
        assert_eq!(disks.change(0, Target::Disk(2), true), Change::Restart(vec![Some(2), Some(1), Some(0)]));
        assert_eq!(disks.change(2, Target::Disk(1), true), Change::Restart(vec![Some(0), Some(2), Some(1)]));
        // Taking a disk out.
        assert_eq!(disks.change(0, Target::Empty, true), Change::Eject);
        assert_eq!(disks.change(1, Target::Empty, true), Change::Restart(vec![Some(0), None, Some(2)]));
        assert_eq!(disks.change(0, Target::Empty, false), Change::Restart(vec![None, Some(1), Some(2)]));
        disks.drives[1] = None;
        assert_eq!(disks.change(1, Target::Empty, true), Change::Nothing);
        assert_eq!(disks.change(9, Target::Empty, true), Change::Nothing, "no such drive");
    }

    #[test]
    fn the_answers_to_a_swap_an_eject_and_an_added_disk_are_taken_into_the_table() {
        let mut disks = tunes();
        disks.pending = Some((7, Some(3)));
        assert_eq!(disks.answered(6, Ok(serde_json::json!({}))), None, "another command's reply");
        let said = disks.answered(7, Ok(serde_json::json!({"index": 3}))).unwrap().unwrap();
        assert_eq!(disks.at(), Some(3));
        assert!(said.contains("DF0:") && said.contains("Disk 4 of 4"), "{said}");
        assert_eq!(disks.drive_of(1), Some(1));
        disks.pending = Some((8, None));
        assert!(disks.answered(8, Ok(serde_json::json!({"ejected": true}))).unwrap().unwrap().contains("empty"));
        assert_eq!((disks.at(), disks.drives.len()), (None, 4));
        disks.pending = Some((9, Some(1)));
        assert!(disks.answered(9, Err("no".into())).unwrap().is_err());
        assert_eq!(disks.at(), None, "a refusal changes nothing");
        // A disk added from Drive A or a chosen file learns its place, and is in DF0 if the core says so.
        disks.disks.push(Disk { name: "Extra".into(), path: "extra.adf".into(), index: None });
        disks.adding.push((9, 4));
        assert!(disks.added(9, &Ok(serde_json::json!({"added": 4, "index": 4}))));
        assert_eq!((disks.disks[4].index, disks.at()), (Some(4), Some(4)));
        // Other kinds name their drives their own way.
        assert_eq!((drive_label("c64", 0).as_str(), drive_label("st", 1).as_str(), drive_label("spectrum", 0).as_str()), ("Drive 8", "B:", "Drive 1"));
        assert_eq!((drive_count("amiga", 6), drive_count("amiga", 2), drive_count("c64", 3)), (4, 2, 1));
    }
}
