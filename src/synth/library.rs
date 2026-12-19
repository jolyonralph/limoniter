//! The person's own sounds: the `.limfm` files of one folder that they can see, and of the folders in it.

use super::file::ENDING;
use std::path::{Path, PathBuf};

/// Far more than anyone has, so that a folder that's chosen by mistake doesn't hold things up.
const MOST: usize = 5000;
const MOST_FOLDERS: usize = 500;

#[derive(Debug, Default)]
pub struct Group {
    /// The folder's name, or nothing for those in the sounds' own folder.
    pub name: String,
    /// What each is called, by its file, and where it is.
    pub sounds: Vec<(String, PathBuf)>,
}

#[derive(Default)]
pub struct Library {
    pub groups: Vec<Group>,
    /// It's been read since it was last wanted afresh.
    looked: bool,
}

impl Library {
    /// Has the folder looked at again the next time the list is shown.
    pub fn look_again(&mut self) {
        self.looked = false;
    }

    pub fn look(&mut self) {
        if !std::mem::replace(&mut self.looked, true) {
            self.groups = read(&folder());
        }
    }
}

/// The sounds in a folder, those in it first, in the order of their names.
pub fn read(folder: &Path) -> Vec<Group> {
    let mut left = MOST;
    let mut top = sounds_in(folder, &mut left);
    let mut folders = std::mem::take(&mut top.1);
    folders.truncate(MOST_FOLDERS);
    let mut groups = vec![Group { name: String::new(), sounds: top.0 }];
    groups.extend(folders.into_iter().map(|path| Group { name: named(&path, false), sounds: sounds_in(&path, &mut left).0 }));
    groups.retain(|g| !g.sounds.is_empty());
    groups
}

fn named(path: &Path, file: bool) -> String {
    if file { path.file_stem() } else { path.file_name() }.map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

type Found = (Vec<(String, PathBuf)>, Vec<PathBuf>);

fn sounds_in(folder: &Path, left: &mut usize) -> Found {
    let (mut sounds, mut folders) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ENDING)) {
            if *left == 0 {
                break;
            }
            *left -= 1;
            sounds.push((named(&path, true), path));
        } else if entry.file_type().is_ok_and(|t| t.is_dir()) {
            folders.push(path);
        }
    }
    sounds.sort_by_cached_key(|(name, _)| name.to_lowercase());
    folders.sort_by_cached_key(|path| named(path, false).to_lowercase());
    (sounds, folders)
}

/// The file that says where the folder is, if it's been moved.
fn chosen() -> Option<PathBuf> {
    crate::settings::data_folder().map(|f| f.join("synth-sounds.txt"))
}

/// Where the sounds are kept. It's made when the first is saved.
pub fn folder() -> PathBuf {
    if let Some(path) = chosen().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| PathBuf::from(t.trim())).filter(|p| !p.as_os_str().is_empty()) {
        return path;
    }
    if cfg!(test) {
        return crate::settings::data_folder().unwrap_or_default().join("sounds");
    }
    let (documents, home) = crate::instrument_library::documents_and_home();
    documents.filter(|d| d.is_dir()).or(home).unwrap_or_default().join("Limoniter Synth Sounds")
}

pub fn choose_folder(path: &Path) -> std::io::Result<()> {
    let Some(file) = chosen() else { return Ok(()) };
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, path.to_string_lossy().as_bytes())
}

/// A name that any system can have a file by.
pub fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).take(80).collect();
    let safe = safe.trim_matches(|c: char| c == '.' || c.is_whitespace());
    // Windows keeps a few names for itself, whatever the ending.
    let kept = |n: &str| matches!(n, "con" | "prn" | "aux" | "nul") || n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt")) && n.ends_with(|c: char| c.is_ascii_digit());
    match safe {
        "" => "Sound".into(),
        _ if kept(&safe.to_lowercase()) => format!("{safe} sound"),
        _ => safe.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_and_the_ones_in_it_are_listed() {
        let top = std::env::temp_dir().join(format!("limoniter-synth-library-{}", std::process::id()));
        let bank = top.join("A bank");
        std::fs::create_dir_all(&bank).unwrap();
        std::fs::create_dir_all(top.join("Nothing here")).unwrap();
        for path in [top.join("zither.limfm"), top.join("Bell.LIMFM"), top.join("notes.txt"), bank.join("One.limfm")] {
            std::fs::write(path, "").unwrap();
        }
        let groups = read(&top);
        let shown: Vec<(&str, Vec<&str>)> = groups.iter().map(|g| (g.name.as_str(), g.sounds.iter().map(|(n, _)| n.as_str()).collect())).collect();
        assert_eq!(shown, [("", vec!["Bell", "zither"]), ("A bank", vec!["One"])]);
        assert!(read(&top.join("not there")).is_empty());
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn any_name_makes_a_file() {
        for (name, file) in [("E.PIANO 1", "E.PIANO 1"), ("a/b:c", "a-b-c"), ("  ..", "Sound"), ("", "Sound"), ("Con", "Con sound"), ("com1", "com1 sound"), ("Caf\u{e9}", "Caf\u{e9}")] {
            assert_eq!(file_name(name), file);
        }
    }
}
