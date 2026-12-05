//! File, Save all (Ctrl+K S), and the two chords that begin with a key of their own: Ctrl+K S and Ctrl+; A (Test).
//!
//! Save all saves every document with unsaved changes the way Save does, each through its own save path (a local
//! file, a huge file kept on disk, hex, a notebook, a picture in Paint). A document with no name yet asks for one,
//! one after another as VS Code does; cancelling one leaves it unsaved and the rest are still saved. One that
//! can't be saved says why, and the others are still saved.

use super::*;

impl Limoniter {
    /// The second keys of Ctrl+K S (Save all) and Ctrl+; A (Test): called from `shortcuts`, before the keys of the
    /// Ctrl+K Ctrl+D chord are looked at. Ctrl+K itself is noticed at the end of `shortcuts`, with the other chords.
    pub(super) fn chord_keys(&mut self, ctx: &Context, in_editor: bool, ui: &Ui) {
        let now = ctx.input(|i| i.time);
        if in_editor && self.chord_started.is_some_and(|started| now - started < 3.0) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::S)) {
            // The letter itself would be typed otherwise.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("s"))));
            self.chord_started = None;
            self.run(Command::SaveAll, ui);
            return;
        }
        // Ctrl+; is only looked at, not taken, so that a chord of your own beginning with it still works. Shift may
        // be held too: on keyboards where ; needs it, Shift is part of the key.
        let began = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Semicolon, pressed: true, modifiers, .. } if modifiers.command && !modifiers.alt)));
        if began {
            self.semi_started = Some(now);
        }
        let Some(started) = self.semi_started else {
            return;
        };
        if now - started >= 3.0 {
            self.semi_started = None;
        } else if matches!(self.dialog, Dialog::None) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::A)) {
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("a"))));
            self.semi_started = None;
            self.run(Command::TestTask, ui);
        } else if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, key, .. } if *key != Key::Semicolon))) {
            // Any other key lets go of the first.
            self.semi_started = None;
        }
    }

    /// Where a file is to be saved to, asked with the system's box. Tests are given their answers instead.
    #[cfg(not(test))]
    pub(super) fn ask_save_path(name: String) -> Option<PathBuf> {
        crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save As")).set_file_name(name).save_file()
    }

    /// In a test no box is ever opened: the answers the test queued are given, and a name with none is cancelled.
    #[cfg(test)]
    pub(super) fn ask_save_path(name: String) -> Option<PathBuf> {
        tests::SAVE_AS.with(|asked| {
            let mut asked = asked.borrow_mut();
            asked.names.push(name);
            asked.answers.pop_front().flatten()
        })
    }

    /// Saves every document that has unsaved changes, each as Save does, and says in the status bar how many.
    pub(super) fn save_all(&mut self) {
        let in_front = self.active;
        let ids: Vec<u64> = self.docs.iter().filter(|doc| !doc.placeholder && doc.is_modified()).map(|doc| doc.id).collect();
        if ids.is_empty() {
            self.print_status = crate::i18n::tr("Nothing to save: no file has unsaved changes.").to_string();
            return;
        }
        let was_clear = matches!(self.dialog, Dialog::None);
        let (mut saved, mut not_saved, mut reasons) = (0usize, Vec::new(), Vec::new());
        let mut stopped_at = None;
        for id in &ids {
            let Some(index) = self.docs.iter().position(|doc| doc.id == *id) else {
                continue;
            };
            let name = self.docs[index].name();
            // One with no name yet asks for it, and is shown while it does.
            if self.docs[index].path.is_none() {
                self.active = index;
            }
            self.save_with_hooks(index);
            let doc = &self.docs[index];
            // Saved, or on its way: a big file's write runs on in the background, and an add-on's function may
            // be what saves it, when its turn comes.
            if !doc.is_modified() || doc.saving.is_some() || self.addon_queue.iter().any(|queued| queued.doc_id == *id) {
                saved += 1;
            } else {
                not_saved.push(name.clone());
            }
            if was_clear {
                match std::mem::replace(&mut self.dialog, Dialog::None) {
                    Dialog::None => {}
                    // What Save had to say about this one is kept, to be said at the end with the others.
                    Dialog::Message { body, .. } => reasons.push(crate::i18n::tf!("{}: {}", name, body)),
                    // A question that needs answering (characters the encoding can't hold) can only be answered by itself.
                    other => {
                        self.dialog = other;
                        stopped_at = Some(name);
                        break;
                    }
                }
            }
        }
        if self.docs.len() > in_front && stopped_at.is_none() {
            self.active = in_front;
        }
        let total = ids.len();
        self.print_status = match (&stopped_at, not_saved.is_empty()) {
            (Some(name), _) => crate::i18n::tf!("Saved {saved} of {total}. {name} needs an answer first: then press Save all again for the rest."),
            (None, true) if saved == 1 => crate::i18n::tr("Saved 1 file.").to_string(),
            (None, true) => crate::i18n::tf!("Saved {saved} files."),
            (None, false) => crate::i18n::tf!("Saved {saved} of {total}. Not saved: {}.", not_saved.join(", ")),
        };
        if !reasons.is_empty() && was_clear && stopped_at.is_none() {
            self.message("Save all", reasons.join("\n\n"));
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::command;
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    /// What a test's Save As boxes were asked for, and what they answer (None cancels).
    #[derive(Default)]
    pub(in super::super) struct Asked {
        pub names: Vec<String>,
        pub answers: VecDeque<Option<PathBuf>>,
    }

    thread_local! {
        pub(in super::super) static SAVE_AS: RefCell<Asked> = RefCell::new(Asked::default());
    }

    pub(in super::super) fn app() -> (Limoniter, Context) {
        crate::user_keys::load("");
        SAVE_AS.with(|asked| *asked.borrow_mut() = Asked::default());
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        let ctx = Context::default();
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        (app, ctx)
    }

    pub(in super::super) fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<egui::Event>) {
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
        let mut output = ctx.run_ui(raw, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
    }

    pub(in super::super) fn press(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: if modifiers.ctrl { modifiers | Modifiers::COMMAND } else { modifiers } }
    }

    /// A new folder of the test's own, with the files named in it.
    pub(in super::super) fn folder(tag: &str, files: &[(&str, &str)]) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("limoniter-saveall-{tag}-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        dir
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// Whether Test said there's no test task (it was reached), taking the box away.
    fn test_ran(app: &mut Limoniter) -> bool {
        let ran = matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("no test task"));
        app.dialog = Dialog::None;
        ran
    }

    #[test]
    fn save_all_saves_every_changed_file_and_leaves_the_others() {
        let (mut app, ctx) = app();
        let dir = folder("changed", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")]);
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert!(app.open_path(&dir.join(name)));
        }
        // a and c are changed, b isn't; the one in front is c.
        app.docs[0].text.type_text("1");
        app.docs[2].text.type_text("3");
        assert!(app.can(Command::SaveAll));
        command(&mut app, &ctx, Command::SaveAll);
        assert_eq!(read(&dir.join("a.txt")), "1a\n");
        assert_eq!(read(&dir.join("b.txt")), "b\n");
        assert_eq!(read(&dir.join("c.txt")), "3c\n");
        assert!(app.docs.iter().all(|doc| !doc.is_modified()));
        assert_eq!(app.print_status, "Saved 2 files.");
        assert_eq!(app.docs[app.active].name(), "c.txt", "the tab in front stays in front");
        assert!(!app.can(Command::SaveAll), "nothing left to save");
        command(&mut app, &ctx, Command::SaveAll);
        assert_eq!(app.print_status, "Nothing to save: no file has unsaved changes.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_all_asks_untitled_ones_in_turn_and_a_cancel_leaves_the_rest_saving() {
        let (mut app, ctx) = app();
        let dir = folder("untitled", &[("named.txt", "n\n")]);
        assert!(app.open_path(&dir.join("named.txt")));
        app.docs[app.active].text.type_text("x");
        for text in ["first", "second", "third"] {
            app.new_document();
            app.doc().text.type_text(text);
        }
        let (first, third) = (dir.join("one.txt"), dir.join("three.txt"));
        // The first is given a name, the second cancelled, the third given a name.
        SAVE_AS.with(|asked| asked.borrow_mut().answers.extend([Some(first.clone()), None, Some(third.clone())]));
        command(&mut app, &ctx, Command::SaveAll);
        assert_eq!(SAVE_AS.with(|asked| asked.borrow().names.len()), 3, "each asked, none by a real box");
        assert_eq!(read(&dir.join("named.txt")), "xn\n");
        assert_eq!(read(&first), "first");
        assert_eq!(read(&third), "third");
        let left = app.docs.iter().filter(|doc| doc.is_modified()).count();
        assert_eq!(left, 1, "only the cancelled one is unsaved");
        assert!(app.print_status.starts_with("Saved 3 of 4. Not saved: "), "{}", app.print_status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cant_be_saved_is_reported_and_the_others_are_still_saved() {
        let (mut app, ctx) = app();
        let dir = folder("unsaveable", &[("good.txt", "g\n"), ("bad.txt", "b\n")]);
        assert!(app.open_path(&dir.join("bad.txt")));
        assert!(app.open_path(&dir.join("good.txt")));
        app.docs[0].text.type_text("1");
        app.docs[1].text.type_text("2");
        // The first can't be written: its name has become a folder.
        std::fs::remove_file(dir.join("bad.txt")).unwrap();
        std::fs::create_dir(dir.join("bad.txt")).unwrap();
        command(&mut app, &ctx, Command::SaveAll);
        assert_eq!(read(&dir.join("good.txt")), "2g\n");
        assert!(app.docs[0].is_modified() && !app.docs[1].is_modified());
        assert!(app.print_status.starts_with("Saved 1 of 2. Not saved: bad.txt"), "{}", app.print_status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_k_then_s_saves_all_without_typing_the_letter() {
        let (mut app, ctx) = app();
        let dir = folder("chordsave", &[("a.txt", "a\n")]);
        assert!(app.open_path(&dir.join("a.txt")));
        app.docs[app.active].text.type_text("1");
        frame(&mut app, &ctx, vec![press(Key::K, Modifiers::CTRL)]);
        frame(&mut app, &ctx, vec![press(Key::S, Modifiers::NONE), egui::Event::Text("s".into())]);
        assert_eq!(read(&dir.join("a.txt")), "1a\n");
        assert!(!app.docs[app.active].is_modified(), "saved, and no s typed after it");
        // Ctrl+K and a key that isn't S saves nothing, and S after that is just S.
        app.docs[app.active].text.type_text("2");
        frame(&mut app, &ctx, vec![press(Key::K, Modifiers::CTRL)]);
        frame(&mut app, &ctx, vec![press(Key::X, Modifiers::NONE)]);
        frame(&mut app, &ctx, vec![press(Key::S, Modifiers::NONE)]);
        assert_eq!(read(&dir.join("a.txt")), "1a\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_semicolon_then_a_runs_test_and_ctrl_shift_t_no_longer_does() {
        let (mut app, ctx) = app();
        frame(&mut app, &ctx, vec![press(Key::T, Modifiers::CTRL | Modifiers::SHIFT)]);
        assert!(!test_ran(&mut app), "Ctrl+Shift+T is Reopen closed tab now");
        frame(&mut app, &ctx, vec![press(Key::Semicolon, Modifiers::CTRL)]);
        assert!(app.semi_started.is_some());
        frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
        assert!(app.semi_started.is_none());
        assert!(test_ran(&mut app), "Test ran");
        // Both keys in one frame, as a fast typist sends them.
        frame(&mut app, &ctx, vec![press(Key::Semicolon, Modifiers::CTRL), press(Key::A, Modifiers::NONE)]);
        assert!(test_ran(&mut app));
        // Another key between lets go of the first.
        frame(&mut app, &ctx, vec![press(Key::Semicolon, Modifiers::CTRL)]);
        frame(&mut app, &ctx, vec![press(Key::B, Modifiers::NONE)]);
        frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
        assert!(!test_ran(&mut app));
        // Where ; needs Shift (some keyboards), the chord is the same.
        frame(&mut app, &ctx, vec![press(Key::Semicolon, Modifiers::CTRL | Modifiers::SHIFT)]);
        frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
        assert!(test_ran(&mut app));
        // A alone is just a letter.
        frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
        assert!(!test_ran(&mut app));
    }
}
