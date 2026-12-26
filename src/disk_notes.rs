//! Notes kept with a file, most often a disk image read with a Greaseweazle: a serial number, where the disk came
//! from, what's wrong with it. They live in a small plain text file beside the image, named after it with `.notes`
//! added (`game.adf` has `game.adf.notes`), as `game.adf.missing` already sits beside an image with unreadable
//! sectors. Any file at all can have one. The first line may be `Serial: ...`, which the Greaseweazle window fills
//! from its own Serial number field.

use eframe::egui::{self, RichText, Ui};
use std::path::{Path, PathBuf};

const ENDING: &str = ".notes";
const SERIAL: &str = "Serial: ";

/// The notes file beside a file.
pub fn side_file(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(ENDING);
    PathBuf::from(name)
}

/// The notes kept for a file, if it has any.
pub fn read(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(side_file(file)).ok()?;
    Some(text.trim_end().to_string()).filter(|t| !t.trim().is_empty())
}

/// Keeps notes beside a file; empty notes take the notes file away instead.
pub fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let side = side_file(file);
    if text.trim().is_empty() {
        return match std::fs::remove_file(&side) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::write(side, format!("{}\n", text.trim_end()))
}

/// A serial number and the rest of the notes, made into the text kept in the file.
pub fn join(serial: &str, notes: &str) -> String {
    let (serial, notes) = (serial.trim(), notes.trim_end());
    match (serial.is_empty(), notes.trim().is_empty()) {
        (true, _) => notes.to_string(),
        (false, true) => format!("{SERIAL}{serial}"),
        (false, false) => format!("{SERIAL}{serial}\n{notes}"),
    }
}

/// The serial number on the first line of some notes, and the rest.
#[cfg(test)]
pub fn split(text: &str) -> (String, String) {
    match text.strip_prefix(SERIAL) {
        Some(rest) => {
            let (serial, notes) = rest.split_once('\n').unwrap_or((rest, ""));
            (serial.trim().to_string(), notes.to_string())
        }
        None => (String::new(), text.to_string()),
    }
}

/// The files kept beside a file that go where it goes: its list of unreadable sectors and its notes.
pub fn companions(file: &Path) -> Vec<PathBuf> {
    [crate::media::damage::side_file(file), side_file(file)].into_iter().filter(|p| p.is_file()).collect()
}

/// After a file has been renamed or moved: the files beside it follow, to the new name. A file already called
/// that is never written over.
pub fn follow(from: &Path, to: &Path) {
    for (old, new) in [(crate::media::damage::side_file(from), crate::media::damage::side_file(to)), (side_file(from), side_file(to))] {
        if old.is_file() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
}

/// After a file has been copied: the files beside it are copied too, unless the copy has some of its own.
#[cfg(test)]
pub fn copied(from: &Path, to: &Path) {
    for (old, new) in [(crate::media::damage::side_file(from), crate::media::damage::side_file(to)), (side_file(from), side_file(to))] {
        if old.is_file() && !new.exists() {
            let _ = std::fs::copy(&old, &new);
        }
    }
}

/// What to add to the question before a file goes to the Recycle Bin: the files that go with it, named.
pub fn bin_question(file: &Path) -> String {
    let names: Vec<String> = companions(file).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
    if names.is_empty() { String::new() } else { crate::i18n::tf!("\n\nThe files kept with it go too: {}.", names.join(", ")) }
}

/// Moves the files kept beside a file to the Recycle Bin, after the file itself.
pub fn bin_companions(file: &Path) {
    for side in companions(file) {
        let _ = crate::trash::move_to_bin(&side);
    }
}

/// Whether a path is itself a notes file, so it isn't offered notes of its own.
pub fn is_notes_file(path: &Path) -> bool {
    path.to_string_lossy().ends_with(ENDING)
}

/// Files whose notes have these letters in them, from a list of every file with the name each is shown by. The
/// names a search found already aren't repeated. Needs three letters, so a short search doesn't read every notes file.
pub fn found_in_notes<'a>(query: &str, files: &[(&'a Path, String)], already: &[&Path]) -> Vec<(&'a Path, String, Vec<usize>)> {
    let query = query.trim().to_lowercase();
    if query.chars().count() < 3 {
        return Vec::new();
    }
    // The notes files are among the listed files, so no other file is looked at.
    let mut found = Vec::new();
    for (path, _) in files.iter().filter(|(p, _)| is_notes_file(p)) {
        let image = PathBuf::from(path.to_string_lossy().trim_end_matches(ENDING));
        let Some((listed, shown)) = files.iter().find(|(p, _)| **p == *image) else { continue };
        if !already.contains(listed) && std::fs::read_to_string(path).is_ok_and(|notes| notes.to_lowercase().contains(&query)) {
            found.push((*listed, shown.clone(), Vec::new()));
        }
    }
    found
}

/// File properties' Notes section: the notes shown in a box, kept when Save is pressed.
#[derive(Default)]
pub struct Editor {
    file: Option<PathBuf>,
    text: String,
    /// What's in the notes file now, to tell whether the box has been changed.
    kept: String,
    said: Option<String>,
}

impl Editor {
    /// Reads the notes again when the file in front is another one.
    pub fn show(&mut self, file: &Path) {
        if self.file.as_deref() != Some(file) {
            self.file = Some(file.to_path_buf());
            self.kept = read(file).unwrap_or_default();
            self.text = self.kept.clone();
            self.said = None;
        }
    }

    /// Saves the box, or takes the notes file away if the box is empty.
    pub fn save(&mut self) -> Result<(), String> {
        let Some(file) = self.file.clone() else { return Ok(()) };
        write(&file, &self.text).map_err(|e| crate::i18n::tf!("The notes couldn't be saved: {e}"))?;
        self.kept = self.text.trim_end().to_string();
        self.text = self.kept.clone();
        Ok(())
    }
}

/// The Notes section's content: an editable box and its Save button.
pub fn draw(ui: &mut Ui, editor: &mut Editor, file: &Path) {
    editor.show(file);
    let changed = editor.text.trim_end() != editor.kept;
    ui.add(egui::TextEdit::multiline(&mut editor.text).id_salt("file-notes").desired_rows(3).desired_width(f32::INFINITY).hint_text(crate::i18n::tr("A serial number, where it came from, what's wrong with it\u{2026}")));
    ui.horizontal(|ui| {
        if ui.add_enabled(changed, egui::Button::new(crate::i18n::tr("Save notes"))).on_hover_text(crate::i18n::tf!("Kept in {} beside the file; empty notes take that file away", side_file(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).clicked() {
            editor.said = Some(match editor.save() {
                Ok(()) => crate::i18n::tr("Saved.").to_string(),
                Err(problem) => problem,
            });
        }
        if let Some(said) = &editor.said {
            ui.label(RichText::new(said).color(crate::theme::text_faint()).size(12.0));
        }
    });
}

#[cfg(test)]
#[path = "disk_notes_tests.rs"]
mod tests;
