//! File, Reopen closed tab (Ctrl+Shift+T) and Recently closed: the last ten tabs closed that had a file come back
//! where they were: the same place in the file (caret and scroll) and the same view (text, hex, preview). Each press
//! of the key reopens the one before. Tabs with no file aren't kept, and neither are pictures, comparisons and the
//! like, which aren't a file's text. The list lasts as long as the program runs: Limoniter's session recovery keeps
//! only unsaved edits, and a file of its own for this would be one more thing to keep.

use super::*;

/// The most closed tabs kept.
pub(super) const MOST: usize = 10;

/// A closed tab: its file and what was showing of it.
pub(super) struct ClosedTab {
    pub path: PathBuf,
    /// The caret as a line and a character in it, and the line at the top of the view.
    caret: (usize, usize),
    top: usize,
    /// For a tab that was showing hex: the byte the caret was on, and the row at the top.
    hex_mode: bool,
    hex_caret: usize,
    hex_top: usize,
    preview_view: settings::PreviewView,
}

impl ClosedTab {
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(|| self.path.display().to_string(), |name| name.to_string_lossy().into_owned())
    }
}

impl Limoniter {
    /// Keeps a tab about to be closed, if it had a file of its own.
    pub(super) fn remember_closed(&mut self, index: usize) {
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return;
        };
        if doc.placeholder || doc.paint.is_some() || doc.tracker.is_some() || doc.chip.is_some() || doc.gamekit.is_some() || doc.synth.is_some() || doc.roll.is_some() || doc.catalogue.is_some() || doc.autodj.is_some() || doc.mac_tab || doc.compare.is_some() || doc.merge.is_some() || doc.game.is_some() || doc.browser.is_some() || doc.live.is_some() || doc.remote.is_some() {
            return;
        }
        let closed = ClosedTab {
            path,
            caret: doc.text.caret_char_position(),
            top: doc.text_state.top(),
            hex_mode: doc.hex_mode,
            hex_caret: doc.hex.caret,
            hex_top: doc.hex_state.top(),
            preview_view: doc.preview_view,
        };
        // A file closed twice is listed once, as the latest.
        self.closed_tabs.retain(|other| !same_path(&other.path, &closed.path));
        self.closed_tabs.push(closed);
        if self.closed_tabs.len() > MOST {
            self.closed_tabs.remove(0);
        }
    }

    /// Brings a closed tab back: the latest with 0, or the one chosen from the list (0 being the latest). With the
    /// latest, one that's gone from the disk, or is open again already, is skipped and the one before is tried.
    pub(super) fn reopen_closed(&mut self, which: usize) {
        let mut said = Vec::new();
        let mut reopened = None;
        while which < self.closed_tabs.len() {
            let tab = self.closed_tabs.remove(self.closed_tabs.len() - 1 - which);
            let name = tab.name();
            if which == 0 && self.docs.iter().any(|doc| doc.path.as_deref().is_some_and(|open| same_path(open, &tab.path))) {
                continue;
            }
            if !tab.path.exists() {
                said.push(crate::i18n::tf!("{name} is gone, so it was skipped."));
                if which == 0 {
                    continue;
                }
                break;
            }
            if self.open_path(&tab.path) {
                self.put_back(&tab);
                reopened = Some(name);
            }
            break;
        }
        let first = match reopened {
            Some(name) => crate::i18n::tf!("Reopened {name}."),
            None if said.is_empty() => crate::i18n::tr("No closed tab to reopen.").to_string(),
            None => crate::i18n::tr("No other closed tab to reopen.").to_string(),
        };
        said.push(first);
        self.print_status = said.join(" ");
    }

    /// Puts a reopened file's caret, scroll and view back as they were, if it's the tab now in front.
    fn put_back(&mut self, tab: &ClosedTab) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        if !doc.path.as_deref().is_some_and(|open| same_path(open, &tab.path)) {
            return;
        }
        if tab.hex_mode != doc.hex_mode && doc.narrow.is_none() && !doc.text.is_disk_backed() {
            self.toggle_hex();
        }
        let doc = self.doc();
        doc.preview_view = tab.preview_view;
        if doc.hex_mode {
            doc.hex.move_caret(tab.hex_caret, false);
            doc.hex_state.set_top(tab.hex_top);
        } else {
            doc.text.move_caret_to_char(tab.caret.0, tab.caret.1);
            // The scroll is put back as it was, not moved to bring the caret into sight.
            doc.text.reveal = false;
            doc.text_state.set_top(tab.top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::save_all_host::tests::{app, folder, frame, press};
    use super::super::tests::command;
    use super::*;

    fn open_in_front(app: &Limoniter) -> Option<String> {
        app.docs.get(app.active).filter(|doc| doc.path.is_some()).map(Document::name)
    }

    #[test]
    fn closed_tabs_come_back_latest_first_at_their_place() {
        let (mut app, ctx) = app();
        let text: String = (0..200).map(|i| format!("line {i}\n")).collect();
        let dir = folder("reopen", &[("a.txt", &text), ("b.txt", &text), ("c.txt", &text)]);
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert!(app.open_path(&dir.join(name)));
        }
        // a: caret on line 40, scrolled to line 30. b: caret on line 7 at column 3. c is closed with no change.
        app.docs[0].text.move_caret_to_char(40, 2);
        app.docs[0].text_state.set_top(30);
        app.docs[1].text.move_caret_to_char(7, 3);
        for _ in 0..3 {
            command(&mut app, &ctx, Command::CloseTab);
        }
        assert_eq!(app.closed_tabs.len(), 3);
        assert!(app.can(Command::ReopenClosed));
        command(&mut app, &ctx, Command::ReopenClosed);
        // c was in front and closed first, then b, then a: a is the latest and comes back first.
        assert_eq!(open_in_front(&app).as_deref(), Some("a.txt"));
        assert_eq!(app.docs[app.active].text.caret_char_position(), (40, 2));
        assert_eq!(app.docs[app.active].text_state.top(), 30);
        assert_eq!(app.print_status, "Reopened a.txt.");
        command(&mut app, &ctx, Command::ReopenClosed);
        assert_eq!(open_in_front(&app).as_deref(), Some("b.txt"));
        assert_eq!(app.docs[app.active].text.caret_char_position(), (7, 3));
        command(&mut app, &ctx, Command::ReopenClosed);
        assert_eq!(open_in_front(&app).as_deref(), Some("c.txt"));
        assert!(!app.can(Command::ReopenClosed));
        command(&mut app, &ctx, Command::ReopenClosed);
        assert_eq!(app.print_status, "No closed tab to reopen.");
        let _ = frame;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_view_comes_back_and_a_file_that_has_gone_is_skipped() {
        let (mut app, ctx) = app();
        let dir = folder("view", &[("keep.txt", "one\ntwo\n"), ("hexed.bin", "abcdefgh"), ("gone.txt", "bye\n")]);
        for name in ["keep.txt", "hexed.bin", "gone.txt"] {
            assert!(app.open_path(&dir.join(name)));
        }
        // Close them from the front: gone, then hexed (in hex, caret on byte 5), then keep (preview and split).
        command(&mut app, &ctx, Command::CloseTab);
        app.toggle_hex();
        app.doc().hex.move_caret(5, false);
        command(&mut app, &ctx, Command::CloseTab);
        app.doc().preview_view = settings::PreviewView::Split;
        command(&mut app, &ctx, Command::CloseTab);
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
        command(&mut app, &ctx, Command::ReopenClosed);
        assert_eq!(open_in_front(&app).as_deref(), Some("keep.txt"));
        assert_eq!(app.docs[app.active].preview_view, settings::PreviewView::Split);
        command(&mut app, &ctx, Command::ReopenClosed);
        assert_eq!(open_in_front(&app).as_deref(), Some("hexed.bin"));
        assert!(app.docs[app.active].hex_mode, "in hex again");
        assert_eq!(app.docs[app.active].hex.caret, 5);
        // The one that's gone is skipped, with a word, and there's nothing before it.
        command(&mut app, &ctx, Command::ReopenClosed);
        assert!(app.print_status.contains("gone.txt is gone, so it was skipped."), "{}", app.print_status);
        assert_eq!(open_in_front(&app).as_deref(), Some("hexed.bin"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn untitled_tabs_arent_kept_and_only_ten_are_listed_and_one_can_be_picked() {
        let (mut app, ctx) = app();
        app.doc().text.type_text("scratch");
        // Closing an untitled tab with changes asks; the box isn't opened by a test, so it's removed directly.
        app.remember_closed(app.active);
        assert!(app.closed_tabs.is_empty(), "nothing for a tab with no file");
        let files: Vec<(String, String)> = (0..12).map(|i| (format!("f{i}.txt"), format!("{i}\n"))).collect();
        let listed: Vec<(&str, &str)> = files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let dir = folder("ten", &listed);
        for (name, _) in &files {
            assert!(app.open_path(&dir.join(name)));
            command(&mut app, &ctx, Command::CloseTab);
        }
        assert_eq!(app.closed_tabs.len(), MOST);
        assert_eq!(app.closed_tabs.last().unwrap().name(), "f11.txt");
        assert_eq!(app.closed_tabs.first().unwrap().name(), "f2.txt");
        // The third from the latest, picked from the list, and the list shrinks by it.
        command(&mut app, &ctx, Command::ReopenClosedAt(2));
        assert_eq!(open_in_front(&app).as_deref(), Some("f9.txt"));
        assert_eq!(app.closed_tabs.len(), MOST - 1);
        assert!(app.can(Command::ReopenClosedAt(8)) && !app.can(Command::ReopenClosedAt(9)));
        // A file closed twice is listed once.
        command(&mut app, &ctx, Command::CloseTab);
        assert_eq!(app.closed_tabs.iter().filter(|tab| tab.name() == "f9.txt").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_shift_t_reopens_the_last_closed_tab() {
        let (mut app, ctx) = app();
        let dir = folder("key", &[("k.txt", "k\n")]);
        assert!(app.open_path(&dir.join("k.txt")));
        command(&mut app, &ctx, Command::CloseTab);
        assert_eq!(open_in_front(&app), None);
        frame(&mut app, &ctx, vec![press(Key::T, Modifiers::CTRL | Modifiers::SHIFT)]);
        assert_eq!(open_in_front(&app).as_deref(), Some("k.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
