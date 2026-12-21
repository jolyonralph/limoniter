//! The window's side of the Read a tape recording box: File, Open from audio, Tools, Retro, Read a tape recording and
//! the sound tab's Read as a tape all open it; it opens the recording, saves the tape image and its files, and opens
//! the image in the tape browser.

use super::*;
use crate::tape_in::{Asked, TapeReader};

const TITLE: &str = "Read a tape recording";

/// The sounds the box reads.
const SOUNDS: &[&str] = &["wav", "flac", "ogg", "mp3", "aif", "aiff"];

impl Limoniter {
    /// Opens the box. With `front`, the sound in front (a WAV tab, say) is brought in to be read.
    pub(super) fn open_tape_reader(&mut self, front: bool) {
        if self.tape_reader.is_some() {
            return;
        }
        let mut reader = TapeReader::default();
        if front && !self.no_file() {
            let doc = &self.docs[self.active];
            let name = doc.path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
            if SOUNDS.contains(&ending.as_str()) {
                let bytes = self.front_bytes();
                if let Err(problem) = reader.set_file(&name, &bytes) {
                    self.message(TITLE, problem);
                }
            }
        }
        self.tape_reader = Some(Box::new(reader));
    }

    /// The sound tab's Read as a tape button, for a recording that could be a tape's.
    pub(super) fn tape_read_button(&mut self, ui: &mut Ui) {
        let name = self.docs[self.active].name().to_ascii_lowercase();
        let ending = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        if SOUNDS.contains(&ending.as_str())
            && ui.button(crate::i18n::tr("Read as a tape\u{2026}")).on_hover_text(crate::i18n::tr("Read this recording of a cassette into a tape image: the machine is found by itself")).clicked()
            && !self.tape_reader.as_ref().is_some_and(|t| t.listening())
        {
            self.tape_reader = None;
            self.open_tape_reader(true);
        }
    }

    /// The window, while it floats. Docked, it's drawn with the side panels (`tape_reader_panel`).
    pub(super) fn tape_reader_window(&mut self, ctx: &Context) {
        if self.panels.dock_of("tape-reader-panel").is_empty() {
            self.tape_reader_frame(ctx, None);
        }
    }

    /// The window docked as a panel at a side, if it's open and docked.
    pub(super) fn tape_reader_panel(&mut self, ui: &mut Ui) {
        if self.tape_reader.is_some() && !self.panels.dock_of("tape-reader-panel").is_empty() {
            let ctx = ui.ctx().clone();
            self.tape_reader_frame(&ctx, Some(ui));
        }
    }

    fn tape_reader_frame(&mut self, ctx: &Context, panel: Option<&mut Ui>) {
        let Some(mut reader) = self.tape_reader.take() else {
            return;
        };
        let mut open = true;
        let mut asked = None;
        let mut dock = self.panels.dock_of("tape-reader-panel");
        let dialog = crate::fit::Dialog::new(crate::i18n::tr(TITLE)).resizable(true).default_pos([160.0, 80.0]).default_width(860.0);
        crate::docking::show(ctx, panel, dialog, "tape-reader-panel", crate::i18n::tr(TITLE), 560.0, &mut dock, &mut open, |ui| {
            asked = reader.draw(ui);
        });
        if self.panels.set_dock("tape-reader-panel", dock) {
            self.save_settings_if_changed();
        }
        if !open {
            return;
        }
        if let Some(asked) = asked
            && let Err(problem) = self.tape_reader_asked(&mut reader, asked)
        {
            self.message(TITLE, problem);
        }
        self.tape_reader = Some(reader);
    }

    fn tape_reader_asked(&mut self, reader: &mut TapeReader, asked: Asked) -> Result<(), String> {
        let write = |path: &Path, bytes: &[u8]| codec::write_file(path, bytes).map_err(|e| crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
        let stem = Path::new(&reader.name).file_stem().map_or_else(|| "tape".to_string(), |s| s.to_string_lossy().into_owned());
        match asked {
            Asked::Browse => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open a tape recording")).add_filter(crate::i18n::tr("Sound files"), SOUNDS).add_filter(crate::i18n::tr("Any file"), &["*"]).pick_file() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let bytes = std::fs::read(&path).map_err(|e| crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()))?;
                    reader.set_file(&name, &bytes)?;
                }
            }
            Asked::SaveImage => {
                let Some((ending, kind, bytes, notes)) = reader.image() else {
                    return Err(crate::i18n::tr("There's no tape on this recording to save.").to_string());
                };
                // Named after the entry it matches, when a catalogue knows the tape.
                let stem = self.catalogue_tape_name(&bytes, &format!("{stem}.{ending}")).unwrap_or(stem);
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the tape image")).set_file_name(format!("{stem}.{ending}")).add_filter(kind, &[ending]).save_file() {
                    write(&path, &bytes)?;
                    self.note_recent_file(&path);
                    if !notes.is_empty() {
                        return Err(notes.join("\n"));
                    }
                }
            }
            Asked::SaveFiles => {
                let files = reader.files();
                if files.is_empty() {
                    return Err(crate::i18n::tr("There are no files on this tape to save.").to_string());
                }
                if let Some(folder) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the files in a folder")).pick_folder() {
                    for (name, bytes, _) in &files {
                        write(&folder.join(name), bytes)?;
                    }
                    let bad = files.iter().filter(|f| !f.2).count();
                    if bad > 0 {
                        return Err(crate::i18n::tf!("Saved {} files; {bad} of them didn't read right, and have -bad in their names.", files.len()));
                    }
                }
            }
            Asked::OpenImage => {
                let Some((ending, _, bytes, _)) = reader.image() else {
                    return Err(crate::i18n::tr("There's no tape on this recording to open.").to_string());
                };
                let folder = std::env::temp_dir().join("limoniter-tape-reads");
                std::fs::create_dir_all(&folder).map_err(|e| crate::i18n::tf!("Couldn't make a place for the tape image.\n\n{e}"))?;
                let stem = self.catalogue_tape_name(&bytes, &format!("{stem}.{ending}")).unwrap_or(stem);
                let path = folder.join(format!("{stem}.{ending}"));
                write(&path, &bytes)?;
                self.open_path(&path);
            }
            Asked::Repair => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open another recording of the same tape")).add_filter(crate::i18n::tr("Sound files"), SOUNDS).add_filter(crate::i18n::tr("Any file"), &["*"]).pick_file() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let bytes = std::fs::read(&path).map_err(|e| crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()))?;
                    let said = reader.repair_with(&name, &bytes)?;
                    self.message(TITLE, said);
                }
            }
            Asked::SaveWav => {
                let Some(bytes) = reader.wav() else {
                    return Err(crate::i18n::tr("There's no recording to save.").to_string());
                };
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the recording")).set_file_name(format!("{stem}.wav")).add_filter(crate::i18n::tr("WAV sound"), &["wav"]).save_file() {
                    write(&path, &bytes)?;
                }
            }
        }
        Ok(())
    }
}
