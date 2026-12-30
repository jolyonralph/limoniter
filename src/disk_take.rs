//! Hard disk images a person already has: whether one suits a machine, the copy of it that's made for a saved machine
//! (or to run in place of the original), and which images F9 has been told a machine may write to.

use crate::i18n::{tf, tr};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// An image's first sixteen blocks, or as many as it has, and its length.
fn head_of(path: &Path) -> Result<(Vec<u8>, u64), String> {
    use std::io::Read;
    let failed = |e: std::io::Error| tf!("{} couldn't be read: {e}", path.display());
    let file = std::fs::File::open(path).map_err(failed)?;
    let length = file.metadata().map_err(failed)?.len();
    let mut head = Vec::new();
    file.take(16 * 512).read_to_end(&mut head).map_err(failed)?;
    Ok((head, length))
}

/// Whether an image is a hard disk a kind of saved machine ("pc", "amiga" or "mac") can have; if not, why not. A blank one,
/// for the machine itself to partition and format, is.
pub fn suits(kind: &str, path: &Path) -> Result<(), String> {
    let (head, length) = head_of(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if length < 512 * 1024 || !length.is_multiple_of(512) {
        return Err(tf!("{name} isn't a whole hard disk image: those are at least half a megabyte, in blocks of 512 bytes."));
    }
    let blank = head.iter().all(|b| *b == 0);
    if kind == "mac" {
        // A volume by itself, as Mini vMac has them, is given what a whole disk has before it (see `before`).
        return if blank || crate::classic_mac::is_hard_disk(&head) || crate::classic_mac::is_volume(&head) { Ok(()) } else { Err(tf!("{name} isn't a Macintosh's hard disk: it has neither a Mac's driver and partitions nor an HFS volume at its start.")) };
    }
    let amiga = head.starts_with(b"DOS") || head.chunks(512).any(|block| block.starts_with(b"RDSK"));
    if kind == "pc" {
        let table = !amiga && head.get(510..512) == Some(&[0x55, 0xAA][..]);
        if length > MOST_PC {
            return Err(tf!("{name} is too large: the PC's hard disk adapter reaches the first {} MB of a disk.", MOST_PC >> 20));
        }
        let heads = if table { partitions(&head).map(|p| u16::from(p[5]) + 1).max().unwrap_or(1) } else { 1 };
        if heads > HEADS {
            return Err(tf!("{name} is laid out with {heads} heads, and the PC's hard disk adapter knows only {HEADS}. A disk partitioned for an old PC, with 16, would do."));
        }
        return if table || blank { Ok(()) } else { Err(tf!("{name} isn't a PC's hard disk: it has no partition table. The image must be a plain one, not a VHD, VDI or QCOW2 that grows.")) };
    }
    if amiga || blank { Ok(()) } else { Err(tf!("{name} isn't an Amiga's hard disk: it has neither the Amiga's partition table (RDB) nor AmigaDOS's own mark.")) }
}

/// What goes before a copy of it to make it a whole hard disk: nothing, but for a Mac's volume by itself.
pub fn before(kind: &str, path: &Path) -> Result<Vec<u8>, String> {
    if kind != "mac" {
        return Ok(Vec::new());
    }
    let (head, length) = head_of(path)?;
    Ok(if crate::classic_mac::is_volume(&head) { crate::mac_drive::before(length) } else { Vec::new() })
}

/// The adapter's own limits: 1024 cylinders of 32 heads and 63 sectors.
const HEADS: u16 = 32;
const MOST_PC: u64 = 1024 * 32 * 63 * 512;

/// The partitions in a PC disk's first block that are used.
fn partitions(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    head.get(446..510).unwrap_or_default().chunks(16).filter(|p| p[4] != 0)
}

/// Whether F9 on this file is to start a PC with it as its hard disk: it has a partition table that makes sense, with
/// one of DOS's partitions, whatever the file's called. A floppy's first block has other things there.
pub fn is_pc_disk(path: &Path) -> bool {
    let Ok((head, length)) = head_of(path) else { return false };
    if length < 3 << 20 || !length.is_multiple_of(512) || head.get(510..512) != Some(&[0x55, 0xAA][..]) || head.chunks(512).any(|block| block.starts_with(b"RDSK")) {
        return false;
    }
    let first = |p: &[u8]| u64::from(u32::from_le_bytes([p[8], p[9], p[10], p[11]]));
    let sound = partitions(&head).all(|p| p[0] & 0x7F == 0 && first(p) > 0 && first(p) < length / 512);
    sound && partitions(&head).any(|p| matches!(p[4], 0x01 | 0x04 | 0x05 | 0x06 | 0x0B | 0x0C | 0x0E | 0x0F))
}

/// Whether a PC can start from it; if not, why not.
pub fn pc_starts(path: &Path) -> Result<(), String> {
    suits("pc", path)?;
    let (head, _) = head_of(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if partitions(&head).any(|p| p[0] == 0x80) { Ok(()) } else { Err(tf!("{name} has no partition marked as the one to start from. Give it to a saved machine (Retro, Machines) and start that from a DOS floppy, whose FDISK can mark one.")) }
}

/// Whether F9 on this file is to start an Amiga with it as its hard disk. An `.hdf` of another machine's isn't one.
pub fn is_amiga_disk(path: &Path) -> bool {
    let named = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hdf"));
    named && head_of(path).is_ok_and(|(head, length)| length > 0 && (head.iter().all(|b| *b == 0) || head.starts_with(b"DOS") || head.chunks(512).any(|block| block.starts_with(b"RDSK"))))
}

/// A name like "Work copy.hdf" beside a file that nothing has yet.
pub fn free_copy_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let first = path.with_file_name(format!("{stem} copy{ending}"));
    std::iter::once(first).chain((2..).map(|n| path.with_file_name(format!("{stem} copy {n}{ending}")))).find(|to| !to.exists()).expect("there's always another number")
}

/// A copy being made on a thread of its own: a hard disk can take a while.
pub struct Taking {
    done: Receiver<Result<(), String>>,
    pub from: PathBuf,
    pub to: PathBuf,
}

impl Taking {
    /// Starts it. What's there is never written over, and the file has its name only once it's whole.
    pub fn start(from: PathBuf, to: PathBuf) -> Taking {
        Taking::start_after(Vec::new(), from, to)
    }

    /// The same, with these bytes before it.
    pub fn start_after(before: Vec<u8>, from: PathBuf, to: PathBuf) -> Taking {
        let (tell, done) = channel();
        let (source, target) = (from.clone(), to.clone());
        std::thread::spawn(move || {
            let part = target.with_file_name(format!("{}.part", target.file_name().unwrap_or_default().to_string_lossy()));
            let copied = || -> std::io::Result<()> {
                if target.exists() {
                    return Err(std::io::ErrorKind::AlreadyExists.into());
                }
                let copy = || {
                    if before.is_empty() {
                        return std::fs::copy(&source, &part);
                    }
                    let mut file = std::fs::File::create(&part)?;
                    std::io::Write::write_all(&mut file, &before)?;
                    std::io::copy(&mut std::fs::File::open(&source)?, &mut file)
                };
                let outcome = copy().and_then(|_| {
                    // A copy of a file that couldn't be written to can be.
                    let mut may = std::fs::metadata(&part)?.permissions();
                    if may.readonly() {
                        #[allow(clippy::permissions_set_readonly_false)]
                        may.set_readonly(false);
                        std::fs::set_permissions(&part, may)?;
                    }
                    std::fs::rename(&part, &target)
                });
                if outcome.is_err() {
                    let _ = std::fs::remove_file(&part);
                }
                outcome
            };
            let _ = tell.send(copied().map_err(|e| tf!("{} couldn't be copied: {e}", source.display())));
        });
        Taking { done, from, to }
    }

    /// How it went, once it's over.
    pub fn poll(&self) -> Option<Result<(), String>> {
        match self.done.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(tr("The copy stopped.").into())),
        }
    }

    /// Bytes copied so far and in all, for what's said while it goes on.
    pub fn progress(&self) -> (u64, u64) {
        let length = |path: &Path| std::fs::metadata(path).map_or(0, |m| m.len());
        let part = self.to.with_file_name(format!("{}.part", self.to.file_name().unwrap_or_default().to_string_lossy()));
        (length(&part), length(&self.from))
    }
}

/// The hard disks machines here have open. Two writing to one would ruin it.
static CLAIMED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Held while a machine has a disk.
pub struct Claim(PathBuf);

impl Claim {
    pub fn on(path: &Path) -> Result<Claim, String> {
        let whole = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // One that's just been stopped lets go of its disk a moment later.
        for _ in 0..100 {
            let mut claimed = CLAIMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !claimed.contains(&whole) {
                claimed.push(whole.clone());
                return Ok(Claim(whole));
            }
            drop(claimed);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err(tf!("{} is the hard disk of another machine that's running: stop that one first.", path.display()))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        CLAIMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|path| *path != self.0);
    }
}

/// The hard disks F9 needn't ask about again, a path to a line.
fn allowed_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|folder| folder.join("hard-disks.txt"))
}

fn known(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string()
}

pub fn is_allowed(path: &Path) -> bool {
    let path = known(path);
    allowed_file().and_then(|file| std::fs::read_to_string(file).ok()).is_some_and(|text| text.lines().any(|line| line == path))
}

/// Remembers that a machine may write to this one. If that can't be kept, it's asked about again another time.
pub fn allow(path: &Path) {
    if is_allowed(path) {
        return;
    }
    let Some(file) = allowed_file() else { return };
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(&known(path));
    text.push('\n');
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(file, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(taking: &Taking) -> Result<(), String> {
        loop {
            if let Some(outcome) = taking.poll() {
                return outcome;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn a_disk_is_known_by_what_is_on_it_and_copied_without_being_changed() {
        let dir = std::env::temp_dir().join(format!("limoniter-disk-take-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (amiga, pc, blank, zx) = (dir.join("work.hdf"), dir.join("dos.img"), dir.join("blank.hdf"), dir.join("zx.hdf"));
        crate::hard_disk::make_hdf(&amiga, 1, true, "DH0").unwrap();
        crate::hard_disk::make_pc(&pc, 5, crate::hard_disk::PcDisk::Dos2, "").unwrap();
        std::fs::write(&blank, vec![0; 1 << 20]).unwrap();
        std::fs::write(&zx, [b"RS-IDE".to_vec(), vec![1; (1 << 20) - 6]].concat()).unwrap();
        for (path, for_amiga, for_pc) in [(&amiga, true, false), (&pc, false, true), (&blank, true, true), (&zx, false, false)] {
            assert_eq!((suits("amiga", path).is_ok(), suits("pc", path).is_ok()), (for_amiga, for_pc), "{}", path.display());
        }
        assert!(is_amiga_disk(&amiga) && is_amiga_disk(&blank) && !is_amiga_disk(&zx) && !is_amiga_disk(&pc));
        let before = std::fs::read(&amiga).unwrap();
        let to = free_copy_name(&amiga);
        assert_eq!(to, dir.join("work copy.hdf"));
        wait(&Taking::start(amiga.clone(), to.clone())).unwrap();
        assert!(std::fs::read(&to).unwrap() == before && std::fs::read(&amiga).unwrap() == before);
        assert_eq!(free_copy_name(&amiga), dir.join("work copy 2.hdf"));
        assert!(wait(&Taking::start(pc, to.clone())).is_err(), "nothing's written over");
        assert!(std::fs::read(&to).unwrap() == before);
        // A Mac's volume by itself is made a whole disk as it's copied.
        let volume = dir.join("mini.dsk");
        let bare = crate::media::write::mac_format(4000, "Mini");
        std::fs::write(&volume, &bare).unwrap();
        suits("mac", &volume).unwrap();
        let whole = dir.join("hd0.img");
        wait(&Taking::start_after(super::before("mac", &volume).unwrap(), volume.clone(), whole.clone())).unwrap();
        let image = std::fs::read(&whole).unwrap();
        assert!(crate::classic_mac::is_hard_disk(&image) && image.ends_with(&bare));
        assert!(super::before("mac", &whole).unwrap().is_empty() && suits("mac", &whole).is_ok());
        assert!(!is_allowed(&amiga));
        allow(&amiga);
        assert!(is_allowed(&amiga) && !is_allowed(&to));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
