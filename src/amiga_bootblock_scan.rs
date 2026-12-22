//! Looking through a folder of Amiga disk images for what's in their boot blocks, mostly to find the viruses: .adf
//! files, gzipped .adz ones and .dms archives, in the folder and every folder in it. The window's side is in
//! `amiga_bootblock_host`.

use crate::amiga_bootblock_id::{BOOT_SIZE, Brain, Identity, Kind, identify_with};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How deep folders are followed, so a loop of links or an absurd tree can't keep the scan busy for ever.
const DEEPEST: usize = 40;

/// The most of a packed disk's file read: a floppy of 880K or 1.76MB packs to less than this.
const MOST_PACKED: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// What the boot block is, or None when the disk couldn't be read, with the reason in `problem`.
    pub identity: Option<Identity>,
    pub problem: String,
}

impl Row {
    /// The order the table shows: viruses, then damaged ones, then the unknown, then the rest, and last those that
    /// couldn't be read.
    fn rank(&self) -> u8 {
        match self.identity.as_ref().map(|i| i.kind) {
            Some(Kind::Virus) => 0,
            Some(Kind::Damaged) => 1,
            Some(Kind::Unknown) => 2,
            Some(Kind::Loader | Kind::Intro | Kind::Utility) => 3,
            Some(Kind::NotDos) => 4,
            Some(Kind::Standard | Kind::Empty) => 5,
            None => 6,
        }
    }
}

/// Whether a file is one of the kinds of disk image this reads, going by its ending.
pub fn is_disk(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "adf" | "adz" | "dms"))
}

/// The first 1024 bytes of a disk image: its boot block.
pub fn boot_block_of(path: &Path) -> Result<Vec<u8>, String> {
    let ending = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let mut take = |limit: u64| -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        file.by_ref().take(limit).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    };
    let image = match ending.as_str() {
        "adf" => take(BOOT_SIZE as u64)?,
        "adz" if size <= MOST_PACKED => crate::media::gunzip_bytes(&take(MOST_PACKED)?)?,
        "dms" if size <= MOST_PACKED => crate::media::undms(&take(MOST_PACKED)?)?,
        _ => return Err(crate::i18n::tr("Not a disk image this reads, or too big to be a floppy.").into()),
    };
    if image.len() < BOOT_SIZE {
        return Err(crate::i18n::tr("Too short to hold a boot block.").into());
    }
    Ok(image[..BOOT_SIZE].to_vec())
}

/// The disk images in a folder and the folders in it, in name order.
pub fn disks_in(folder: &Path, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut todo = vec![(folder.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        // Pushed in reverse so the folders come off in name order.
        for entry in entries.iter().rev() {
            // file_type doesn't follow links, so a link back up the tree can't loop.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < DEEPEST {
                todo.push((entry.path(), depth + 1));
            }
        }
        found.extend(entries.iter().filter(|e| e.file_type().is_ok_and(|k| k.is_file())).map(|e| e.path()).filter(|p| is_disk(p)));
    }
    found
}

/// Looks at one disk.
pub fn look_at(path: &Path, brain: Option<&Brain>) -> Row {
    match boot_block_of(path) {
        Ok(boot) => Row { path: path.to_path_buf(), identity: Some(identify_with(&boot, brain)), problem: String::new() },
        Err(problem) => Row { path: path.to_path_buf(), identity: None, problem },
    }
}

/// Puts the rows in the order the table shows.
pub fn sort(rows: &mut [Row]) {
    rows.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| a.path.cmp(&b.path)));
}

/// Looks at every disk in a folder, telling `progress` how many are done of how many, with the one just looked at,
/// and stopping early if `cancel` is set. The rows come back in table order.
pub fn scan(folder: &Path, brain: Option<&Brain>, cancel: &AtomicBool, progress: &mut dyn FnMut(usize, usize, &Path)) -> Vec<Row> {
    let disks = disks_in(folder, cancel);
    let total = disks.len();
    let mut rows = Vec::new();
    for (done, disk) in disks.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        rows.push(look_at(disk, brain));
        progress(done + 1, total, disk);
    }
    sort(&mut rows);
    rows
}
