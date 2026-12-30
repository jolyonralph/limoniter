//! The built-in Amiga's saved states: everything in it at one moment, kept in a file, to go back to. Its ROMs and its
//! hard disk aren't in the file, so it only goes back into an Amiga set up the same way with the same ones; its floppies
//! are. See FORMATS.md for the file.

use super::{AmigaRun, Ask, CdFrom, Floppy};
use crate::amiga_machine as amiga;
use crate::i18n::{tf, tr};
use limoniter_kept::Kept;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const MAGIC: &[u8; 16] = b"Limoniter Amiga\x01";
pub(super) const ENDING: &str = "amigastate";
/// More than the largest machine there is, so that a file that says it's more isn't believed.
const LARGEST: usize = 256 << 20;

#[derive(Kept, Clone, Debug, PartialEq)]
struct Disk {
    name: String,
    /// Its file, or nothing if it was never one.
    path: String,
    ours: bool,
    bytes: Vec<u8>,
}

/// A hard disk's file as it was: how long, and when it was last written to, in seconds from 1970.
#[derive(Kept, Clone, Debug, Default, PartialEq)]
struct HardDisk {
    path: String,
    length: u64,
    written: u64,
}

impl HardDisk {
    fn of(path: &str) -> HardDisk {
        let about = std::fs::metadata(path).ok();
        let written = about.as_ref().and_then(|about| about.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |time| time.as_nanos() as u64);
        HardDisk { path: path.into(), length: about.map_or(0, |about| about.len()), written }
    }
}

/// The settings that make another machine of it, in words that can be shown.
#[derive(Kept, Clone, Debug, PartialEq)]
struct About {
    model: String,
    ntsc: bool,
    accelerator: String,
    /// Chip RAM and slow RAM in KB, and fast RAM in MB.
    memory: [usize; 3],
    /// The Kickstart's name, and a checksum of all its ROMs.
    kickstart: String,
    roms: u32,
    hard_disk: HardDisk,
    /// Each drive that's there: whether it's a high-density one, and its disk.
    drives: [Option<(bool, Option<Disk>)>; 4],
    /// The CD image in its CD-ROM drive.
    cd: String,
}

pub(super) struct State {
    about: About,
    machine: Vec<u8>,
}

impl State {
    fn write(&self, path: &Path) -> Result<(), String> {
        let mut body = Vec::with_capacity(self.machine.len() + (1 << 20));
        self.about.keep(&mut body);
        body.extend_from_slice(&self.machine);
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&About::SHAPE.to_le_bytes());
        file.extend(miniz_oxide::deflate::compress_to_vec(&body, 1));
        crate::codec::write_file(path, &file).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()))
    }

    pub(super) fn read(path: &Path) -> Result<State, String> {
        let file = std::fs::read(path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
        let rest = file.strip_prefix(MAGIC).ok_or_else(|| tf!("{} isn't an Amiga's saved state.", path.display()))?;
        let broken = || tf!("{} is damaged: some of the state is missing.", path.display());
        let (shape, rest) = rest.split_first_chunk().ok_or_else(broken)?;
        if u64::from_le_bytes(*shape) != About::SHAPE {
            return Err(other_version());
        }
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(rest, LARGEST).map_err(|_| broken())?;
        let mut from = &body[..];
        let about = About::read(&mut from).ok_or_else(broken)?;
        Ok(State { about, machine: from.to_vec() })
    }
}

fn other_version() -> String {
    tr("That state was saved by another version of Limoniter, whose Amiga isn't quite the same inside. States only go back into the version that saved them.").into()
}

/// Where states go that weren't given a file.
fn folder() -> Option<PathBuf> {
    crate::settings::data_folder().map(|folder| folder.join("amiga-states"))
}

/// Those that are there, the newest first, by what they're called.
pub(super) fn all() -> Vec<(String, PathBuf)> {
    let files = folder().and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut files: Vec<_> = files.filter(|path| path.extension().is_some_and(|ending| ending == ENDING)).filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path))).collect();
    files.sort_by(|a, b| b.cmp(a));
    files.into_iter().map(|(_, path)| (path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path)).collect()
}

pub(super) fn show_folder() -> Result<(), String> {
    let folder = folder().ok_or_else(|| tr("There's nowhere to keep states."))?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    crate::platform::open_folder(&folder)
}

/// What going back came to.
#[derive(Debug, PartialEq)]
pub(super) enum Went {
    Back,
    /// The hard disk's been written to since, so it's to be asked first.
    DiskWritten(String),
}

impl AmigaRun {
    fn about(&self) -> About {
        let chosen = self.settings();
        let memory = chosen.memory(self.model);
        let disk = |disk: &Floppy| {
            // One that's written to is as its file is, which has just been brought up to date.
            let disk = if disk.ours { disk.again() } else { disk.clone() };
            Disk { name: disk.name, path: disk.path.map(|path| path.display().to_string()).unwrap_or_default(), ours: disk.ours, bytes: disk.bytes.to_vec() }
        };
        About {
            model: self.model.id().into(),
            ntsc: chosen.ntsc,
            accelerator: amiga::accelerator_id(chosen.accelerator),
            memory: [memory.chip, memory.slow, memory.fast],
            kickstart: self.kickstart.clone(),
            roms: self.roms,
            hard_disk: if self.has_disk { HardDisk::of(&chosen.hard_disk) } else { HardDisk::default() },
            drives: std::array::from_fn(|n| self.drives.all.get(n)?.as_ref().map(|drive| (drive.kind == 1, drive.disk.as_ref().map(disk)))),
            cd: if let Some(CdFrom::Image(path)) = &self.cd.holds { path.display().to_string() } else { String::new() },
        }
    }

    /// Its state now, in a file.
    pub(super) fn keep_state(&self, path: &Path) -> Result<(), String> {
        let amiga = self.amiga.as_ref().ok_or_else(|| tr("The Amiga isn't on."))?;
        // This puts what's been written on its floppies in their files too.
        let machine = amiga.keep().ok_or_else(|| tr("The Amiga isn't on."))?;
        State { about: self.about(), machine }.write(path)
    }

    /// Its state now, in a file among the others, named after what it's running and the time.
    pub(super) fn keep_state_here(&self, running: &str) -> Result<PathBuf, String> {
        let folder = folder().ok_or_else(|| tr("There's nowhere to keep states."))?;
        std::fs::create_dir_all(&folder).map_err(|e| tf!("Couldn't make {}: {e}", folder.display()))?;
        let running: String = running.chars().filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c)).take(60).collect();
        let name = format!("{}, {}, {}", running.trim(), self.model.id(), chrono::Local::now().format("%Y-%m-%d %H.%M.%S"));
        let mut path = folder.join(format!("{name}.{ENDING}"));
        // Two in a second.
        for n in 2.. {
            if !path.exists() {
                break;
            }
            path = folder.join(format!("{name} ({n}).{ENDING}"));
        }
        self.keep_state(&path).map(|()| path)
    }

    /// What's unlike the Amiga a state's of, for people to put right.
    fn unlike(&self, then: &About) -> Option<String> {
        let now = self.about();
        let mut unlike = Vec::new();
        if then.model != now.model {
            let was = amiga::Model::from_id(&then.model).map_or_else(|| then.model.clone(), |model| model.name().to_string());
            unlike.push(tf!("It was an {was}."));
        }
        if then.ntsc != now.ntsc {
            unlike.push(tr(if then.ntsc { "NTSC was ticked." } else { "NTSC wasn't ticked." }).into());
        }
        if then.accelerator != now.accelerator {
            let card = if then.accelerator.is_empty() { tr("none").into() } else { then.accelerator.clone() };
            unlike.push(tf!("Its accelerator was: {card}."));
        }
        if then.memory != now.memory && then.model == now.model {
            let [chip, slow, fast] = then.memory;
            unlike.push(tf!("It had {chip} KB of chip RAM, {slow} KB of slow RAM and {fast} MB of fast RAM."));
        }
        if unlike.is_empty() && then.roms != now.roms {
            unlike.push(tf!("Its Kickstart was {}, and what's in the ROM now isn't the same.", then.kickstart));
        }
        if then.hard_disk.path != now.hard_disk.path {
            let disk = if then.hard_disk.path.is_empty() { tr("none").into() } else { then.hard_disk.path.clone() };
            unlike.push(tf!("Its hard disk was: {disk}."));
        }
        (!unlike.is_empty()).then(|| tf!("That state is of an Amiga set up another way. {} Set this one up so, and load the state again.", unlike.join(" ")))
    }

    /// Goes back to a state. If its hard disk has been written to since, it only does if that's been `agreed`.
    pub(super) fn back_to_state(&mut self, path: &Path, agreed: bool) -> Result<Went, String> {
        let State { about, machine } = State::read(path)?;
        if let Some(unlike) = self.unlike(&about) {
            return Err(unlike);
        }
        let amiga = self.amiga.as_ref().ok_or_else(|| tr("The Amiga isn't on."))?;
        if !agreed && about.hard_disk != HardDisk::of(&about.hard_disk.path) && !about.hard_disk.path.is_empty() {
            return Ok(Went::DiskWritten(about.hard_disk.path));
        }
        // A disk goes on being its file's only if that's still what it was then: what's been written since isn't lost.
        let mut parted = Vec::new();
        let mut files: [Option<PathBuf>; 4] = Default::default();
        let mut drives = self.drives.clone();
        for (n, drive) in about.drives.into_iter().enumerate() {
            let last = drives.all.get(n).and_then(|drive| drive.as_ref()?.last.clone());
            let drive = drive.map(|(high, disk)| {
                let disk = disk.map(|disk| {
                    let path = Some(PathBuf::from(&disk.path)).filter(|path| !path.as_os_str().is_empty());
                    let same = path.as_ref().is_some_and(|path| std::fs::read(path).is_ok_and(|now| now == disk.bytes));
                    // It has to be one of ours still: a state's file could say anything.
                    let ours = disk.ours && same && path.as_ref().is_some_and(|path| crate::own_disks::is_ours(path));
                    if ours {
                        files[n].clone_from(&path);
                    } else if disk.ours {
                        parted.push(disk.name.clone());
                    }
                    Floppy { name: disk.name, path: path.filter(|_| same), bytes: Arc::new(disk.bytes), ours }
                });
                super::Drive { kind: usize::from(high), disk, last }
            });
            if let Some(place) = drives.all.get_mut(n) {
                *place = drive;
            }
        }
        amiga.back(machine, files).map_err(|wrong| match wrong {
            amiga::Wrong::Other => other_version(),
            amiga::Wrong::Broken => tf!("{} is damaged: some of the state is missing.", path.display()),
        })?;
        drives.added = false;
        self.drives = drives;
        // What's set for its drives is as it is now, and the disc's as it was then.
        let chosen = self.settings();
        self.ask(Ask::FastDisks(chosen.fast_disks));
        self.ask(Ask::FastCd(chosen.fast_cd));
        let holds = if let Some(CdFrom::Image(path)) = &self.cd.holds { path.display().to_string() } else { String::new() };
        let mut trouble = Vec::new();
        if holds != about.cd {
            if about.cd.is_empty() {
                self.eject_cd();
            } else if let Err(why) = self.put_cd(CdFrom::Image(PathBuf::from(&about.cd))) {
                trouble.push(why);
            }
        }
        if !parted.is_empty() {
            trouble.push(tf!("{} has changed since that state was saved. The Amiga has it as it was then, write-protected, and its file is left as it is.", parted.join(", ")));
        }
        self.trouble = (!trouble.is_empty()).then(|| trouble.join("\n"));
        Ok(Went::Back)
    }
}

#[cfg(test)]
#[path = "amiga_state_tests.rs"]
mod tests;
