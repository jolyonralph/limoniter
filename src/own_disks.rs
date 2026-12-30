//! Which floppy images were made here. A machine may write to those; any other is write-protected, as a disk that came
//! from somewhere else ought to be.
//!
//! Each is kept with when its file was made, so that another put in its place under the same name isn't taken for it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// One thing at a time with the list, which more than one window of ours may be saving a disk to.
static LIST: Mutex<()> = Mutex::new(());

fn list() -> Option<PathBuf> {
    crate::settings::data_folder().map(|folder| folder.join("own-disks.txt"))
}

/// A path as it's kept, and when its file was made if the system says.
fn line_for(path: &Path) -> Option<(String, String)> {
    let whole = std::fs::canonicalize(path).ok()?;
    let made = whole.metadata().ok()?.created().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis());
    Some((made.to_string(), whole.display().to_string()))
}

fn has(text: &str, (made, path): &(String, String)) -> bool {
    text.lines().filter_map(|line| line.split_once('\t')).any(|(at, of)| of == path && at == made)
}

/// Whether it was made here.
pub fn is_ours(path: &Path) -> bool {
    let Some(line) = line_for(path) else { return false };
    let _one = LIST.lock().unwrap_or_else(PoisonError::into_inner);
    list().and_then(|file| std::fs::read_to_string(file).ok()).is_some_and(|text| has(&text, &line))
}

/// Remembers one that's just been made, or saved again by us. If that can't be kept, it's protected like any other.
pub fn add(path: &Path) {
    let (Some(line), Some(file)) = (line_for(path), list()) else { return };
    let _one = LIST.lock().unwrap_or_else(PoisonError::into_inner);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    if has(&text, &line) {
        return;
    }
    let mut kept: String = text.lines().filter(|old| old.split_once('\t').is_some_and(|(_, of)| of != line.1)).map(|old| format!("{old}\n")).collect();
    kept.push_str(&format!("{}\t{}\n", line.0, line.1));
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(file, kept);
}

/// Whether a path could be one of these, before anything's asked of the disk about it.
pub fn is_image(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ["adf", "img", "ima", "dsk"].iter().any(|one| ending.eq_ignore_ascii_case(one)))
}

/// What a machine has written on one, put in its file as it stands, so that it stays the file it was.
pub fn write(path: &Path, image: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
    file.write_all(image)?;
    file.set_len(image.len() as u64)?;
    file.sync_data()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_made_here_is_ours_until_another_takes_its_place() {
        let folder = std::env::temp_dir().join(format!("limoniter-own-disks-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (one, other) = (folder.join("one.adf"), folder.join("other.adf"));
        std::fs::write(&one, b"1").unwrap();
        std::fs::write(&other, b"2").unwrap();
        add(&one);
        assert!(is_ours(&one) && !is_ours(&other));
        write(&one, b"changed").unwrap();
        assert!(is_ours(&one) && std::fs::read(&one).unwrap() == b"changed");
        // Saved again by us, by way of another file, it's still ours.
        crate::codec::write_file(&one, b"again").unwrap();
        assert!(is_ours(&one));
        crate::codec::write_file(&other, b"again").unwrap();
        assert!(!is_ours(&other));
        std::fs::remove_file(&one).unwrap();
        assert!(!is_ours(&one));
        assert!(!has("5\tC:\\one.adf\n", &("6".into(), "C:\\one.adf".into())), "a later file of the same name");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
