//! Your own keys at work: the key handling's first look at the keys (before the built-in tables in `shortcuts`),
//! the shortcut text the menus, the command box, the ribbon and the toolbar show, the side file the keys are kept
//! in, and the Keyboard shortcuts box (Settings, or Find a command).
//!
//! The layer itself, and the presets, are in `user_keys`.

use super::*;
use crate::user_keys::{self, Stroke};

/// Where the keys are kept: beside the settings, as the encodings are.
fn keys_path() -> Option<PathBuf> {
    settings_path().map(|path| path.with_file_name(format!("{}.keys", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))))
}

/// What a key is called when it's shown: the Mac's signs there.
fn shown_chord(chord: &str) -> String {
    chord.split(' ').map(menus::shown_shortcut).collect::<Vec<_>>().join(" ")
}

/// The commands that work wherever the keyboard is, as the built-in table of those keys has them. The rest take
/// the keys only in the text.
fn works_anywhere(command: Command) -> bool {
    matches!(
        command,
        Command::Settings
            | Command::Quit
            | Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::SaveAll
            | Command::ReopenClosed
            | Command::ReopenClosedAt(_)
            | Command::CloseTab
            | Command::Find
            | Command::Replace
            | Command::GoTo
            | Command::GoToFile
            | Command::GoToSymbol(_)
            | Command::CommandPalette
            | Command::ToggleTerminal
            | Command::BuildTask
            | Command::TestTask
            | Command::RunOnMachine
            | Command::RunTool
            | Command::StartDebugging
            | Command::SourceControl
            | Command::SearchPanel
            | Command::Snippets
            | Command::NavBack
            | Command::NavForward
            | Command::FoldRibbon
            | Command::UsedFileBack
            | Command::UsedFileForward
            | Command::FindNext
            | Command::FindPrevious
            | Command::KeyboardShortcuts
            | Command::PreviousTab
            | Command::NextTab
            | Command::ProjectNext
            | Command::Print
    )
}

/// The key to show for a command: the one it has now, which isn't always the one in the menus' table.
pub(super) fn shown_for(command: Command, built_in: &str) -> String {
    if user_keys::with(|layer| layer.is_plain()) {
        return built_in.to_string();
    }
    match toolbar_host::key_of(command) {
        Some(path) => user_keys::shown(&path, built_in),
        None => built_in.to_string(),
    }
}

/// Whether the key is down in this frame's events, as a shortcut would match it.
fn pressed(ctx: &Context, stroke: Stroke) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == stroke.key && modifiers.matches_logically(stroke.modifiers()))))
}

/// Takes the key, if it's down. A Ctrl+Alt key isn't taken if the press typed a character (AltGr).
fn take(ctx: &Context, stroke: Stroke) -> bool {
    if stroke.ctrl && stroke.alt {
        return consume_ctrl_alt(ctx, stroke.modifiers(), stroke.key);
    }
    let taken = ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(stroke.modifiers(), stroke.key)));
    // A letter or sign pressed with no Ctrl or Alt (the second key of Ctrl+K S) would be typed as well.
    let name = stroke.text();
    if taken && !stroke.ctrl && !stroke.alt && name.chars().count() == 1 {
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case(&name))));
    }
    taken
}

/// What the keys box is waiting for a press for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Waiting {
    No,
    /// A key for the command picked.
    Key,
    /// The second key of a chord that began with this one.
    Second(Stroke),
    /// A key to look the commands up by.
    Search,
}

/// The Keyboard shortcuts box.
pub(super) struct KeysBox {
    pub(super) filter: String,
    /// Look for the commands that have this key.
    pub(super) by_key: Option<String>,
    /// Every command that can have a key: its place in English, and as it reads in the language chosen.
    pub(super) all: Vec<(String, String)>,
    pub(super) picked: Option<String>,
    pub(super) typed: String,
    pub(super) waiting: Waiting,
    pub(super) note: String,
}

impl Limoniter {
    pub(super) fn open_keys_box(&mut self) {
        let shown = menus::every_command();
        let mut all: Vec<(String, String)> = toolbar_host::catalogue().iter().zip(shown).filter(|(english, _)| user_keys::canonical(&english.path).as_deref() == Some(english.path.as_str())).map(|(english, shown)| (english.path.clone(), shown.path)).collect();
        // The parts that read the keyboard themselves, Paint and the debugger, follow the commands.
        all.extend(crate::section_keys::all_paths().into_iter().map(|path| {
            let shown = crate::section_keys::shown_name(&path);
            (path, shown)
        }));
        self.dialog = Dialog::Keys(Box::new(KeysBox { filter: String::new(), by_key: None, all, picked: None, typed: String::new(), waiting: Waiting::No, note: String::new() }));
    }

    /// Reads the keys kept beside the settings, at start.
    pub(super) fn read_keys(&mut self) {
        if self.screenshot.is_some() {
            return;
        }
        if let Some(text) = keys_path().and_then(|path| std::fs::read_to_string(path).ok()) {
            user_keys::load(&text);
        }
        self.keys_saved = user_keys::with(|layer| layer.revision());
    }

    /// Keeps the keys beside the settings once they've changed. A failure is ignored, as the settings' is.
    pub(super) fn save_keys_if_changed(&mut self) {
        let revision = user_keys::with(|layer| layer.revision());
        if revision == self.keys_saved {
            return;
        }
        self.keys_saved = revision;
        if self.screenshot.is_some() {
            return;
        }
        if let Some(path) = keys_path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let (plain, text) = user_keys::with(|layer| (layer.is_plain(), layer.to_text()));
            if plain {
                let _ = std::fs::remove_file(path);
            } else {
                let _ = std::fs::write(path, text);
            }
        }
    }

    /// While the keys box waits for a press, it takes every key before anything else can act on it.
    pub(super) fn keys_capture(&mut self, ctx: &Context) {
        let Dialog::Keys(state) = &mut self.dialog else {
            return;
        };
        if state.waiting == Waiting::No {
            return;
        }
        let pressed = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }));
        // Paint reads most of its keys as characters typed, so a key for its actions is recorded as the character.
        let in_a_part = state.picked.as_deref().is_some_and(|picked| crate::section_keys::find(picked).is_some());
        let character = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Text(t) = e { t.chars().next().filter(|c| !c.is_control()) } else { None }));
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))));
        let Some((key, modifiers)) = pressed else {
            return;
        };
        if key == Key::Escape && !modifiers.any() {
            state.waiting = Waiting::No;
            return;
        }
        let stroke = Stroke { ctrl: modifiers.command, shift: modifiers.shift, alt: modifiers.alt, key };
        match state.waiting {
            Waiting::Search => {
                state.by_key = Some(stroke.text());
                state.waiting = Waiting::No;
            }
            // Ctrl+K and Ctrl+; begin chords: wait for the second key.
            Waiting::Key if in_a_part => {
                state.typed = match character {
                    Some(c) if !stroke.ctrl && !stroke.alt => crate::section_keys::Key::Char(c).text(),
                    _ => stroke.text(),
                };
                state.waiting = Waiting::No;
            }
            Waiting::Key if stroke.ctrl && !stroke.shift && !stroke.alt && matches!(stroke.key, Key::K | Key::Semicolon) => {
                state.typed = stroke.text();
                state.waiting = Waiting::Second(stroke);
            }
            Waiting::Second(first) => {
                state.typed = format!("{} {}", first.text(), stroke.text());
                state.waiting = Waiting::No;
            }
            _ => {
                state.typed = stroke.text();
                state.waiting = Waiting::No;
            }
        }
    }

    /// The keys the person gave come first: a key given to a command goes to it, and a built-in key that moved does
    /// nothing. With nothing changed there's nothing to do.
    ///
    /// It is done in two goes: the keys of two strokes (`chords`) before the built-in chords (Ctrl+K S, Ctrl+K Z...)
    /// can look at the second key, which a chord of your own, or one that moved away, may be taking; the single keys
    /// after.
    pub(super) fn user_keys_pass(&mut self, ui: &Ui, ctx: &Context, in_editor: bool, chords: bool) {
        let plan = user_keys::plan();
        if plan.items.is_empty() {
            if chords {
                self.user_chord = None;
            }
            return;
        }
        let now = ctx.input(|i| i.time);
        let run = |app: &mut Self, path: &str| {
            if let Some(command) = toolbar_host::command_of(path)
                && (in_editor || works_anywhere(command))
            {
                app.run(command, ui);
            }
        };
        // The second key of a chord begun in the last few seconds.
        let waiting = if chords { self.user_chord } else { None };
        if let Some((first, started)) = waiting {
            if now - started >= 3.0 {
                self.user_chord = None;
            } else {
                for item in plan.items.iter().filter(|item| item.strokes.len() == 2 && item.strokes[0] == first) {
                    if take(ctx, item.strokes[1]) {
                        self.user_chord = None;
                        // Whatever it was the built-in chords were waiting for, they aren't any more.
                        self.chord_started = None;
                        self.semi_started = None;
                        if let Some(path) = &item.command {
                            run(self, path);
                        }
                        return;
                    }
                }
                if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) {
                    self.user_chord = None;
                }
            }
        }
        for item in &plan.items {
            match item.strokes.as_slice() {
                [only] if !chords => {
                    if take(ctx, *only)
                        && let Some(path) = &item.command
                    {
                        run(self, path);
                    }
                }
                [first, second] if chords => {
                    // A chord begins only where its keys could do something: in the text, or for commands that work anywhere.
                    if !in_editor && !item.command.as_deref().and_then(toolbar_host::command_of).is_some_and(works_anywhere) {
                        continue;
                    }
                    // Ctrl+K and Ctrl+; are left for the built-in chords too, which begin with them.
                    let begun = if first.ctrl && !first.shift && !first.alt && matches!(first.key, Key::K | Key::Semicolon) { pressed(ctx, *first) } else { take(ctx, *first) };
                    if begun {
                        // Both keys in one frame, as a test or a fast typist sends them.
                        if take(ctx, *second) {
                            self.chord_started = None;
                            self.semi_started = None;
                            if let Some(path) = &item.command {
                                run(self, path);
                            }
                        } else {
                            self.user_chord = Some((*first, now));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn keys_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::Keys(state) = &mut self.dialog else {
            return false;
        };
        let (mut close, mut reset_all) = (ctx.input(|i| i.key_pressed(Key::Escape)) && state.waiting == Waiting::No, false);
        let mut chosen_preset = None;
        crate::fit::Dialog::new(crate::i18n::tr("Keyboard shortcuts")).collapsible(false).resizable(true).default_size([720.0, 560.0]).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            let current = user_keys::with(|layer| layer.preset());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Keys from"));
                egui::ComboBox::from_id_salt("keys-preset").selected_text(crate::i18n::tr(current.name())).show_ui(ui, |ui| {
                    for preset in user_keys::Preset::ALL {
                        if ui.selectable_label(preset == current, crate::i18n::tr(preset.name())).clicked() && preset != current {
                            chosen_preset = Some(preset);
                        }
                    }
                });
                ui.label(RichText::new(crate::i18n::tr("Choosing one starts again from it. F9 stays Run on machine.")).color(theme::text_faint()).size(12.0));
            });
            if current == user_keys::Preset::Vim {
                ui.label(RichText::new(crate::i18n::tr("The text is edited with Vim's modes (the status bar shows which). Esc always gets back to normal mode.")).color(theme::text_faint()).size(12.0));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.filter).hint_text(crate::i18n::tr("Type a command's name")).desired_width(260.0));
                let searching = state.waiting == Waiting::Search;
                if ui.selectable_label(searching, crate::i18n::tr("Find by pressing a key")).on_hover_text(crate::i18n::tr("Click, then press the key: the commands that have it are listed")).clicked() {
                    state.waiting = if searching { Waiting::No } else { Waiting::Search };
                }
                if searching {
                    ui.label(RichText::new(crate::i18n::tr("Press a key\u{2026}")).color(theme::accent()));
                }
                if let Some(chord) = state.by_key.clone() {
                    ui.label(shown_chord(&chord));
                    if ui.small_button(crate::i18n::tr("Show all")).clicked() {
                        state.by_key = None;
                    }
                }
            });
            ui.add_space(4.0);
            let words: Vec<String> = state.filter.split_whitespace().map(str::to_lowercase).collect();
            egui::ScrollArea::vertical().id_salt("keys-all").max_height(ui.available_height() - 150.0).auto_shrink([false, false]).show(ui, |ui| {
                for (english, shown) in &state.all {
                    let key = user_keys::with(|layer| layer.key_of(english)).unwrap_or_default();
                    if !words.iter().all(|word| shown.to_lowercase().contains(word.as_str())) || state.by_key.as_ref().is_some_and(|wanted| *wanted != key) {
                        continue;
                    }
                    let here = state.picked.as_deref() == Some(english.as_str());
                    let changed = user_keys::with(|layer| layer.is_changed(english));
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                    if here || response.hovered() {
                        ui.painter().rect_filled(rect, 4.0, if here { theme::selected() } else { theme::hover() });
                    }
                    let (place, name) = shown.rsplit_once(" \u{203A} ").unwrap_or(("", shown.as_str()));
                    let galley = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(14.0), theme::text());
                    let name_width = galley.size().x;
                    ui.painter().galley(egui::pos2(rect.min.x + 8.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
                    ui.painter().text(egui::pos2(rect.min.x + 16.0 + name_width, rect.center().y), egui::Align2::LEFT_CENTER, place.replace(" \u{203A} ", " / "), egui::FontId::proportional(12.0), theme::text_faint());
                    let right = if changed { format!("{} *", shown_chord(&key)) } else { shown_chord(&key) };
                    ui.painter().text(egui::pos2(rect.max.x - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, right, egui::FontId::proportional(13.0), if changed { theme::accent() } else { theme::text_faint() });
                    if response.clicked() {
                        state.picked = Some(english.clone());
                        state.typed = key;
                        state.note.clear();
                        state.waiting = Waiting::No;
                    }
                }
            });
            ui.separator();
            match state.picked.clone() {
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Click a command to give it a key. A * marks a key you have changed.")).color(theme::text_faint()));
                }
                Some(picked) => {
                    let name = state.all.iter().find(|(english, _)| *english == picked).map_or_else(|| picked.clone(), |(_, shown)| shown.clone());
                    ui.label(RichText::new(name).strong());
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Key"));
                        ui.add(egui::TextEdit::singleline(&mut state.typed).hint_text(crate::i18n::tr("such as Ctrl+Shift+D, or Ctrl+K Ctrl+C")).desired_width(240.0));
                        let recording = state.waiting == Waiting::Key || matches!(state.waiting, Waiting::Second(_));
                        if ui.selectable_label(recording, crate::i18n::tr("Record")).on_hover_text(crate::i18n::tr("Click, then press the key you want (Esc to stop)")).clicked() {
                            state.waiting = if recording { Waiting::No } else { Waiting::Key };
                        }
                        if recording {
                            ui.label(RichText::new(if matches!(state.waiting, Waiting::Second(_)) { crate::i18n::tr("Press the second key\u{2026}") } else { crate::i18n::tr("Press the key\u{2026}") }).color(theme::accent()));
                        }
                    });
                    // Clashes, before anything is saved.
                    let typed = state.typed.trim().to_string();
                    let current = user_keys::with(|layer| layer.key_of(&picked)).unwrap_or_default();
                    let clash = if typed.is_empty() { None } else { user_keys::with(|layer| layer.holder_for(&picked, &typed)).filter(|holder| *holder != picked) };
                    let in_a_part = crate::section_keys::find(&picked).is_some();
                    let unreadable = !typed.is_empty() && if in_a_part { crate::section_keys::Key::parse(&typed).is_none() } else { user_keys::normalise(&typed).is_none() };
                    if unreadable {
                        ui.label(RichText::new(crate::i18n::tf!("Limoniter can't read {typed} as a key")).color(theme::accent()));
                    } else if let Some(holder) = &clash {
                        let theirs = state.all.iter().find(|(english, _)| english == holder).map_or_else(|| holder.clone(), |(_, shown)| shown.clone());
                        ui.label(RichText::new(crate::i18n::tf!("{typed} is {theirs} now. Giving it here takes it from there.")).color(theme::accent()));
                    }
                    // A key for the debugger that a command has in the text: it works for the debugger while one runs.
                    if !unreadable
                        && clash.is_none()
                        && picked.starts_with(crate::section_keys::SECTIONS[1].title)
                        && let Some(other) = user_keys::with(|layer| layer.holder(&typed))
                    {
                        let theirs = state.all.iter().find(|(english, _)| *english == other).map_or_else(|| other.clone(), |(_, shown)| shown.clone());
                        ui.label(RichText::new(crate::i18n::tf!("{typed} is {theirs} in the text. While a program is being debugged, it will be the debugger's.")).color(theme::accent()));
                    }
                    ui.horizontal(|ui| {
                        let same = if in_a_part { crate::section_keys::Key::parse(&typed).map(crate::section_keys::Key::text).as_deref() == Some(current.as_str()) } else { user_keys::normalise(&typed).as_deref() == Some(current.as_str()) };
                        if ui.add_enabled(!typed.is_empty() && !unreadable && !same, egui::Button::new(crate::i18n::tr("Give this key"))).clicked() {
                            match user_keys::change(|layer| layer.assign(&picked, &typed)) {
                                Ok(_) => {
                                    state.typed = if in_a_part { crate::section_keys::Key::parse(&typed).map(crate::section_keys::Key::text).unwrap_or(typed.clone()) } else { user_keys::normalise(&typed).unwrap_or(typed.clone()) };
                                    state.note = crate::i18n::tr("Done").to_string();
                                }
                                Err(why) => state.note = why,
                            }
                        }
                        if ui.add_enabled(!current.is_empty(), egui::Button::new(crate::i18n::tr("Remove the key"))).clicked() {
                            match user_keys::change(|layer| layer.remove(&picked)) {
                                Ok(()) => state.typed.clear(),
                                Err(why) => state.note = why,
                            }
                        }
                        if ui.add_enabled(user_keys::with(|layer| layer.is_changed(&picked)), egui::Button::new(crate::i18n::tr("Reset this one"))).clicked() {
                            user_keys::change(|layer| layer.reset(&picked));
                            state.typed = user_keys::with(|layer| layer.key_of(&picked)).unwrap_or_default();
                        }
                        if !state.note.is_empty() {
                            ui.label(RichText::new(state.note.clone()).color(theme::text_faint()));
                        }
                    });
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                close = ui.button(crate::i18n::tr("Close")).clicked() || close;
                reset_all = ui.button(crate::i18n::tr("Back to Limoniter's own keys")).clicked();
            });
        });
        if let Some(preset) = chosen_preset {
            user_keys::change(|layer| layer.choose_preset(preset));
            state.note.clear();
        }
        if reset_all {
            user_keys::change(|layer| layer.reset_all());
            state.note.clear();
        }
        if close {
            self.close_dialog();
        }
        true
    }
}
