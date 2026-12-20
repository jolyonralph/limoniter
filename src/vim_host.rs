//! The Vim keymap at work: the keys of the text are read before the editor sees them, handed to `vim`, and what it
//! answers is done to the text. It is on only when Vim is the keymap chosen (Settings, Keyboard shortcuts, Keys
//! from Vim). In insert mode the editor does the typing itself, and Esc always gets back to normal mode.

use super::*;
use crate::user_keys;
use crate::vim::{Effect, Input, Mode, Text};

/// The text the engine reads, line by line.
struct Lines<'a>(&'a TextBuffer);

impl Text for Lines<'_> {
    fn line_count(&self) -> usize {
        self.0.line_count()
    }
    fn line(&self, index: usize) -> String {
        self.0.line(index).to_string()
    }
}

/// A key as the engine knows it, or None for one it leaves to the editor.
fn input_of(key: Key, modifiers: egui::Modifiers) -> Option<Input> {
    if modifiers.alt {
        return None;
    }
    if modifiers.command {
        return match key {
            Key::R if !modifiers.shift => Some(Input::Ctrl('r')),
            Key::OpenBracket if !modifiers.shift => Some(Input::Ctrl('[')),
            _ => None,
        };
    }
    if modifiers.shift {
        return None;
    }
    match key {
        Key::Escape => Some(Input::Esc),
        Key::Enter => Some(Input::Enter),
        Key::Backspace => Some(Input::Backspace),
        Key::ArrowLeft => Some(Input::Left),
        Key::ArrowRight => Some(Input::Right),
        Key::ArrowUp => Some(Input::Up),
        Key::ArrowDown => Some(Input::Down),
        _ => None,
    }
}

impl Limoniter {
    /// Whether the keys of the text are Vim's.
    pub(super) fn vim_on(&self) -> bool {
        user_keys::with(|layer| layer.is_vim())
    }

    /// Whether the text in front is one Vim's keys work on: plain text, with nothing else drawn in its place.
    fn vim_text_in_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|doc| !doc.placeholder && !doc.hex_mode && doc.table.is_none() && doc.notebook.is_none() && doc.paint.is_none() && doc.compare.is_none() && doc.tracker.is_none() && doc.sound.is_none() && doc.chip.is_none() && doc.gamekit.is_none() && doc.synth.is_none() && doc.roll.is_none() && doc.data.is_none() && !doc.text.is_disk_backed())
    }

    /// What the status bar says of the mode, if the keys are Vim's and the text in front is theirs.
    pub(super) fn vim_status_words(&self) -> Option<String> {
        (self.vim_on() && self.vim_text_in_front()).then(|| self.vim.status())
    }

    /// The keys of the text, taken before the editor can: normal and visual modes take them all, insert mode only
    /// Esc (the editor types the rest, which is noted so it can be typed again).
    pub(super) fn vim_keys(&mut self, ui: &Ui, ctx: &Context) {
        if !self.vim_on() {
            self.vim.back_to_normal();
            return;
        }
        let in_editor = !self.full_preview_shown && self.script.is_none() && matches!(self.dialog, Dialog::None) && self.pending.is_none() && !self.docs[self.active].is_busy() && ctx.memory(|m| m.focused().is_none_or(views::is_editor_id)) && self.vim_text_in_front();
        if !in_editor {
            return;
        }
        // Another file, or the same one come back to: start in normal mode.
        let id = self.docs[self.active].id;
        if self.vim_doc != id {
            self.vim_doc = id;
            self.vim.back_to_normal();
        }
        if ctx.input(|i| i.events.is_empty()) {
            return;
        }
        let events = ctx.input_mut(|i| std::mem::take(&mut i.events));
        let mut keep: Vec<egui::Event> = Vec::with_capacity(events.len());
        for event in events {
            let inserting = self.vim.mode() == Mode::Insert;
            match &event {
                egui::Event::Text(text) if !inserting => {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        self.vim_press(ui, Input::Char(c), false);
                    }
                }
                egui::Event::Text(text) => {
                    // The editor types it; the engine only keeps what was typed.
                    for c in text.chars().filter(|c| !c.is_control()) {
                        self.vim_press(ui, Input::Char(c), false);
                    }
                    keep.push(event);
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => match input_of(*key, *modifiers) {
                    Some(Input::Esc | Input::Ctrl('[')) => {
                        let idle = self.vim.mode() == Mode::Normal && self.vim.status().starts_with("--") && !self.vim.status().contains("  ");
                        let completing = inserting && self.docs[self.active].text_state.completion.is_some();
                        if idle || completing {
                            // Nothing of Vim's to let go of: Esc is the editor's, as it always was.
                            keep.push(event);
                            continue;
                        }
                        // What was typed in this frame goes in before the cursor steps back.
                        if inserting {
                            let mut typed = String::new();
                            while let Some(egui::Event::Text(text)) = keep.last() {
                                typed.insert_str(0, text);
                                keep.pop();
                            }
                            if !typed.is_empty() {
                                self.docs[self.active].text.type_text(&typed);
                            }
                        }
                        self.vim_press(ui, Input::Esc, false);
                    }
                    Some(input) if inserting => {
                        if matches!(input, Input::Ctrl('r')) {
                            keep.push(event);
                        } else {
                            self.vim_press(ui, input, false);
                            keep.push(event);
                        }
                    }
                    Some(input) => self.vim_press(ui, input, false),
                    // Keys that only type a letter or a sign come with their text: the editor mustn't act on them.
                    None if !inserting && !modifiers.command && !modifiers.alt && (key.name().chars().count() == 1 || *key == Key::Space) => {}
                    None => keep.push(event),
                },
                _ => keep.push(event),
            }
        }
        ctx.input_mut(|i| {
            let later = std::mem::take(&mut i.events);
            i.events = keep;
            i.events.extend(later);
        });
    }

    /// One key to the engine, and what it says done. `typing` is for keys sent again (the dot): the editor isn't
    /// there to type them, so they are typed here.
    fn vim_press(&mut self, ui: &Ui, input: Input, typing: bool) {
        let index = self.active;
        if typing && self.vim.mode() == Mode::Insert {
            let text = &mut self.docs[index].text;
            match input {
                Input::Char(c) => text.type_text(&c.to_string()),
                Input::Enter => text.new_line(),
                Input::Backspace => text.backspace(),
                _ => {}
            }
        }
        let caret = self.docs[index].text.caret_char_position();
        let effects = self.vim.press(&Lines(&self.docs[index].text), caret, input);
        for effect in effects {
            self.vim_apply(ui, effect);
        }
    }

    fn vim_apply(&mut self, ui: &Ui, effect: Effect) {
        let index = self.active;
        match effect {
            Effect::Replace { from, to, text } => {
                self.docs[index].text.replace_text_span(from, to, &text);
            }
            Effect::Caret(place) => self.docs[index].text.move_caret_to_char(place.0, place.1),
            Effect::Select { from, to } => self.docs[index].text.select_chars(from, to),
            Effect::Undo => self.docs[index].text.undo(),
            Effect::Redo => self.docs[index].text.redo(),
            Effect::GroupBegin => self.docs[index].text.begin_undo_group(false),
            Effect::GroupEnd => {
                self.docs[index].text.end_undo_group();
            }
            Effect::Replay(keys) => {
                self.vim.replaying = true;
                for key in keys {
                    self.vim_press(ui, key, true);
                }
                self.vim.replaying = false;
            }
            Effect::Write => self.run(Command::Save, ui),
            Effect::Quit { .. } => self.run(Command::CloseTab, ui),
            Effect::WriteQuit => {
                self.run(Command::Save, ui);
                self.run(Command::CloseTab, ui);
            }
            Effect::Edit(name) => {
                let path = PathBuf::from(&name);
                let path = if path.is_absolute() { path } else { self.docs[index].path.as_deref().and_then(Path::parent).map_or(path.clone(), |dir| dir.join(&path)) };
                self.open_path(&path);
            }
            Effect::Message(words) => self.print_status = words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_keys;

    fn app_with_text(lines: &[&str]) -> (Limoniter, Context) {
        user_keys::load("@preset = vim\n");
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        app.doc().text.set_content(lines.iter().map(|line| line.to_string()).collect());
        let ctx = Context::default();
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        (app, ctx)
    }

    fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<egui::Event>) {
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
        let mut output = ctx.run_ui(raw, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
    }

    fn typed(text: &str) -> Vec<egui::Event> {
        text.chars().map(|c| egui::Event::Text(c.to_string())).collect()
    }

    fn press(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: if modifiers.ctrl { modifiers | Modifiers::COMMAND } else { modifiers } }
    }

    fn lines(app: &Limoniter) -> Vec<String> {
        app.docs[app.active].text.all_lines().iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn normal_mode_takes_the_keys_and_esc_comes_back_from_insert_mode() {
        let (mut app, ctx) = app_with_text(&["one two", "three"]);
        app.doc().text.move_caret(0, 0, false);
        frame(&mut app, &ctx, typed("dw"));
        assert_eq!(lines(&app), ["two", "three"]);
        assert_eq!(app.vim_status_words().as_deref(), Some("-- NORMAL --"));
        frame(&mut app, &ctx, typed("i"));
        assert_eq!(app.vim_status_words().as_deref(), Some("-- INSERT --"));
        frame(&mut app, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
        assert_eq!(app.vim_status_words().as_deref(), Some("-- NORMAL --"));
        // A letter in normal mode is a command, not text.
        frame(&mut app, &ctx, typed("z"));
        assert_eq!(lines(&app), ["two", "three"]);
        user_keys::load("");
    }

    #[test]
    fn a_visual_selection_is_the_editors_and_colon_commands_edit_and_undo() {
        let (mut app, ctx) = app_with_text(&["one two", "three"]);
        app.doc().text.move_caret(0, 0, false);
        frame(&mut app, &ctx, typed("vl"));
        assert_eq!(app.docs[app.active].text.selection_text(), "on");
        frame(&mut app, &ctx, typed("d"));
        assert_eq!(lines(&app), ["e two", "three"]);
        frame(&mut app, &ctx, typed(":s/two/2/"));
        assert_eq!(app.vim_status_words().as_deref(), Some(":s/two/2/"));
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        assert_eq!(lines(&app), ["e 2", "three"]);
        frame(&mut app, &ctx, typed("u"));
        assert_eq!(lines(&app), ["e two", "three"]);
        frame(&mut app, &ctx, vec![press(Key::R, Modifiers::CTRL)]);
        assert_eq!(lines(&app), ["e 2", "three"]);
        user_keys::load("");
    }

    #[test]
    fn the_dot_types_a_change_again() {
        let (mut app, ctx) = app_with_text(&["a b c d", "x"]);
        app.doc().text.move_caret(0, 0, false);
        frame(&mut app, &ctx, typed("cwZ"));
        frame(&mut app, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
        frame(&mut app, &ctx, typed("w."));
        assert_eq!(lines(&app)[0], "Z Z c d");
        // One undo takes the repeat back.
        frame(&mut app, &ctx, typed("u"));
        assert_eq!(lines(&app)[0], "Z b c d");
        user_keys::load("");
    }

    #[test]
    fn with_another_keymap_the_keys_are_left_alone() {
        user_keys::load("");
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        app.doc().text.set_content(vec!["one two".to_string()]);
        let ctx = Context::default();
        frame(&mut app, &ctx, Vec::new());
        // The letters are typed, as in any other keymap.
        frame(&mut app, &ctx, typed("dw"));
        assert_eq!(lines(&app), ["dwone two"]);
        assert_eq!(app.vim_status_words(), None);
    }

    #[test]
    fn colon_w_saves_and_the_other_files_are_not_touched() {
        let (mut app, ctx) = app_with_text(&["one"]);
        frame(&mut app, &ctx, typed(":nothing"));
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(app.print_status.contains("nothing"));
        user_keys::load("");
    }
}
