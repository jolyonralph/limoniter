//! The window's side of the Mode 7 teletext editor: its window, kept open beside the text; the file in front
//! taken in if it's a page; files opened and saved by their endings; and the page shown on the built-in BBC Micro.

use super::*;
use crate::mode7_editor::{Asked, Editor};

const TITLE: &str = "Mode 7 teletext editor";

/// Whether a name is one a Mode 7 page goes by: a `.tti` page, or a screen saved from memory.
pub(super) fn is_page_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["tti", "m7", "mode7"].iter().any(|n| e.eq_ignore_ascii_case(n)))
}

/// What to save the page as, by the ending of where it goes.
fn ending_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

impl Limoniter {
    /// Opens the editor, with the file in front on its page if it's a Mode 7 page of some kind.
    pub(super) fn open_mode7(&mut self) {
        if self.mode7.is_some() {
            return;
        }
        let mut editor = Editor::default();
        if !self.no_file() {
            let path = self.docs[self.active].path_or_name();
            let bytes = self.document_bytes();
            let suits = crate::mode7_page::Tti::looks_like(&bytes) || is_page_name(&path) || (matches!(bytes.len(), 1000 | 1024) && self.docs[self.active].hex_mode) || std::str::from_utf8(&bytes).is_ok_and(crate::mode7_page::looks_like_basic);
            if suits {
                match editor.load(&bytes) {
                    Ok(()) => {
                        editor.path = self.docs[self.active].path.clone().filter(|p| is_page_name(p));
                        editor.note = crate::i18n::tf!("Opened {}.", path.display());
                    }
                    Err(problem) => self.message(TITLE, problem),
                }
            }
        }
        self.mode7 = Some(Box::new(editor));
    }

    pub(super) fn mode7_window(&mut self, ctx: &Context) {
        let Some(mut editor) = self.mode7.take() else {
            return;
        };
        let mut open = true;
        let mut asked = None;
        crate::fit::Dialog::new(crate::i18n::tr(TITLE)).open(&mut open).resizable(false).default_pos([60.0, 40.0]).show(ctx, |ui| {
            asked = editor.draw(ui);
        });
        if !open || asked == Some(Asked::Close) {
            return;
        }
        if let Some(asked) = asked
            && let Err(problem) = self.mode7_asked(&mut editor, asked)
        {
            self.message(TITLE, problem);
        }
        self.mode7 = Some(editor);
    }

    /// F9 with the page in front: the page is shown on the BBC rather than the text file being run.
    pub(super) fn mode7_run_on_f9(&mut self) -> bool {
        let Some(editor) = self.mode7.take() else {
            return false;
        };
        if !editor.focused {
            self.mode7 = Some(editor);
            return false;
        }
        if let Err(problem) = self.mode7_show(&editor) {
            self.message(TITLE, problem);
        }
        self.mode7 = Some(editor);
        true
    }

    /// Puts the page on the built-in BBC Micro: a BASIC program that writes it into screen memory is run.
    pub(super) fn mode7_show(&mut self, editor: &Editor) -> Result<(), String> {
        let lines = crate::mode7_page::to_basic(&editor.page);
        let run = crate::running::Runnable::from_listing(&lines, basic::Machine::Bbc, "mode7")?;
        self.run_on(run_host::Target::Acorn(acorn_host::Model::BbcB), run);
        Ok(())
    }

    fn mode7_asked(&mut self, editor: &mut Editor, asked: Asked) -> Result<(), String> {
        match asked {
            Asked::Run => self.mode7_show(editor)?,
            Asked::Open => {
                if let Some(path) = crate::sys_dialogs::file_dialog()
                    .set_title(crate::i18n::tr("Open a Mode 7 page"))
                    .add_filter(crate::i18n::tr("Mode 7 pages (.tti, a screen or a BASIC program)"), &["tti", "m7", "mode7", "bin", "bas"])
                    .add_filter(crate::i18n::tr("Any file"), &["*"])
                    .pick_file()
                {
                    let bytes = std::fs::read(&path).map_err(|e| crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()))?;
                    editor.load(&bytes).map_err(|problem| crate::i18n::tf!("Couldn't open {}.\n\n{problem}", path.display()))?;
                    editor.path = Some(path.clone());
                    editor.note = crate::i18n::tf!("Opened {}.", path.display());
                }
            }
            Asked::Save if editor.path.is_some() => {
                let path = editor.path.clone().unwrap_or_default();
                save_page(editor, &path)?;
            }
            Asked::Save | Asked::SaveAs => {
                if let Some(path) = crate::sys_dialogs::file_dialog()
                    .set_title(crate::i18n::tr("Save the Mode 7 page"))
                    .set_file_name("page.tti")
                    .add_filter(crate::i18n::tr("Teletext page (.tti)"), &["tti"])
                    .add_filter(crate::i18n::tr("Screen memory"), &["m7", "bin"])
                    .add_filter(crate::i18n::tr("BBC BASIC program that shows it"), &["bas"])
                    .save_file()
                {
                    save_page(editor, &path)?;
                }
            }
            Asked::Close => {}
        }
        Ok(())
    }
}

/// The page saved by the ending of where it goes.
pub(super) fn save_page(editor: &mut Editor, path: &Path) -> Result<(), String> {
    let bytes = editor.bytes_for(&ending_of(path));
    codec::write_file(path, &bytes).map_err(|e| crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()))?;
    editor.path = Some(path.to_path_buf());
    editor.mark_saved();
    editor.note = crate::i18n::tf!("Saved {}.", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    #[test]
    fn the_window_opens_and_draws() {
        let (mut app, ctx) = app_with("");
        app.open_mode7();
        assert!(app.mode7.is_some());
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| app.mode7_window(ui.ctx())).textures_delta.clear();
        }
        assert!(app.mode7.is_some());
    }

    #[test]
    fn files_are_saved_and_opened_by_their_endings() {
        let folder = std::env::temp_dir().join(format!("limoniter-mode7-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut editor = Editor::default();
        for (i, b) in [0x81u8, b'H', b'i', 0x97, 0x7F, 0x8D, 0xFF].iter().enumerate() {
            editor.page.set(2, i, *b);
        }
        editor.page.set(24, 39, 0x41);
        for name in ["page.tti", "screen.m7", "show.bas"] {
            let path = folder.join(name);
            save_page(&mut editor, &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let mut back = Editor::default();
            back.load(&bytes).unwrap();
            // A .tti keeps 7 bits; the others keep every byte.
            let same = if name.ends_with(".tti") { editor.page.bytes().iter().map(|b| b & 0x7F).collect::<Vec<_>>() } else { editor.page.bytes().to_vec() };
            assert_eq!(back.page.bytes(), same, "{name}");
            // And written again it's the same file.
            assert_eq!(back.bytes_for(&ending_of(&path)), bytes, "{name}");
        }
        editor.whole = true;
        save_page(&mut editor, &folder.join("whole.m7")).unwrap();
        assert_eq!(std::fs::metadata(folder.join("whole.m7")).unwrap().len(), 1024);
        // The page file in front opens in the editor.
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&folder.join("page.tti")));
        app.open_mode7();
        assert_eq!(app.mode7.as_ref().unwrap().page.get(2, 1), b'H');
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn showing_the_page_runs_a_program_on_the_built_in_bbc() {
        let (mut app, _ctx) = app_with("");
        let editor = Editor::default();
        // Without the ROMs chosen the machine waits for them, but the program is made and handed over.
        app.mode7_show(&editor).unwrap();
        assert!(app.running.sessions.iter().any(|s| matches!(s.kind, run_host::SessionKind::Acorn { .. })));
        app.stop_all_sessions();
    }
}
