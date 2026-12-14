//! Where ROMs chosen by hand are kept: a folder of Limoniter's own (`roms` in its data folder), a folder for each
//! machine. A ROM chosen from wherever it was (Downloads, the desktop, a USB stick, inside a zip) is copied there and
//! the copy is what's remembered, so tidying Downloads doesn't leave a machine without its ROM. One already in
//! Limoniter's own folders (Get BIOS files puts the Acorn ROMs there) is left where it is.

use std::path::{Path, PathBuf};

/// Whether a path is inside Limoniter's own data folder already.
fn ours(path: &Path, data: &Path) -> bool {
    if path.starts_with(data) {
        return true;
    }
    // Both made whole the same way, or not at all: on Windows one alone would gain a \\?\ in front.
    match (std::fs::canonicalize(path), std::fs::canonicalize(data)) {
        (Ok(path), Ok(data)) => path.starts_with(data),
        _ => false,
    }
}

/// A file name that's safe to keep: the last part of the name, with nothing that could leave the folder.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = last.chars().map(|c| if c.is_control() || ":*?\"<>|".contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() { "rom.bin".into() } else { cleaned }
}

/// Keeps a ROM's bytes, read from `from`, as `machine/name` under `roms` in `data`, and gives the copy's place; or
/// `from` itself when it's already in `data`, or when the copy can't be written (so a choice is never lost).
pub fn keep_in(data: &Path, machine: &str, from: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    if ours(from, data) {
        return from.to_path_buf();
    }
    let folder = data.join("roms").join(machine);
    let to = folder.join(safe_name(name));
    if std::fs::read(&to).is_ok_and(|kept| kept == bytes) {
        return to;
    }
    let written = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&to, bytes));
    if written.is_ok() { to } else { from.to_path_buf() }
}

/// Keeps a ROM chosen from `from` (its bytes already read) in Limoniter's ROM folder; where it is now. In tests,
/// which never write into the person's folders, it stays where it is.
pub fn keep(machine: &str, from: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    match crate::settings::data_folder() {
        Some(data) if !cfg!(test) => keep_in(&data, machine, from, name, bytes),
        _ => from.to_path_buf(),
    }
}

/// Keeps a ROM file chosen by hand, read from where it is; the file itself if it can't be read.
pub fn keep_file(machine: &str, from: &Path) -> PathBuf {
    let name = from.file_name().map_or_else(|| "rom.bin".to_string(), |n| n.to_string_lossy().into_owned());
    match std::fs::read(from) {
        Ok(bytes) => keep(machine, from, &name, &bytes),
        Err(_) => from.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("limoniter-rom-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_rom_from_downloads_is_copied_into_limoniters_folder_and_one_already_there_stays() {
        let top = scratch("keep");
        let (data, downloads) = (top.join("Limoniter"), top.join("Downloads"));
        std::fs::create_dir_all(&downloads).unwrap();
        let from = downloads.join("ace.rom");
        std::fs::write(&from, b"the ROM").unwrap();
        let kept = keep_in(&data, "ace", &from, "ace.rom", b"the ROM");
        assert_eq!(kept, data.join("roms").join("ace").join("ace.rom"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"the ROM");
        // Downloads tidied: the copy is still there.
        std::fs::remove_file(&from).unwrap();
        assert!(kept.is_file());
        // Chosen again from the copy itself, or from anything in Limoniter's folder: left where it is.
        assert_eq!(keep_in(&data, "ace", &kept, "ace.rom", b"the ROM"), kept);
        let downloaded = data.join("emulators").join("acorn-roms").join("os12.rom");
        assert_eq!(keep_in(&data, "acorn", &downloaded, "os12.rom", b"x"), downloaded);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_member_of_a_zip_is_kept_under_its_own_name_and_nothing_leaves_the_folder() {
        assert_eq!(safe_name("bbcm.zip#mos320.ic24"), "bbcm.zip#mos320.ic24");
        assert_eq!(safe_name("electron64/os_300.rom"), "os_300.rom");
        assert_eq!(safe_name("..\\..\\evil.rom"), "evil.rom");
        assert_eq!(safe_name(".."), "rom.bin");
        assert_eq!(safe_name("a:b?.rom"), "a_b_.rom");
    }
}
