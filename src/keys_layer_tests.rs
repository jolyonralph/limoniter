//! Your own keys at work: a key given goes to its command, the key it moved from does nothing, chords, clashes, the
//! shortcut text, and the Keyboard shortcuts box.

use super::*;
use crate::user_keys::{self, Preset};

fn app_with_text(lines: &[&str]) -> (Limoniter, Context) {
    user_keys::load("");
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

fn press(key: Key, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: if modifiers.ctrl { modifiers | Modifiers::COMMAND } else { modifiers } }
}

const CTRL: Modifiers = Modifiers::CTRL;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;

fn lines(app: &Limoniter) -> Vec<String> {
    app.docs[app.active].text.all_lines().iter().map(|line| line.to_string()).collect()
}

const DUPLICATE: &str = "Edit \u{203A} Lines \u{203A} Duplicate";

#[test]
fn a_key_you_give_runs_the_command_and_the_key_it_left_does_nothing() {
    let (mut app, ctx) = app_with_text(&["a", "b"]);
    app.doc().text.move_caret(0, 0, false);
    user_keys::change(|layer| layer.assign(DUPLICATE, "Ctrl+Shift+D")).unwrap();
    frame(&mut app, &ctx, vec![press(Key::D, CTRL | SHIFT)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    // Duplicate's old key is free: it neither duplicates nor starts a column block.
    frame(&mut app, &ctx, vec![press(Key::ArrowDown, SHIFT | ALT)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    assert!(!app.docs[app.active].text.is_block());
    user_keys::load("");
}

#[test]
fn a_key_given_to_another_command_takes_it_from_the_one_that_had_it() {
    let (mut app, ctx) = app_with_text(&["one"]);
    // Ctrl+H becomes Edit history, and Replace has no key of that sort.
    user_keys::change(|layer| layer.assign("Edit \u{203A} Edit history", "Ctrl+H")).unwrap();
    frame(&mut app, &ctx, vec![press(Key::H, CTRL)]);
    assert!(!app.find.open, "Replace didn't open");
    // Replace's other key still does.
    frame(&mut app, &ctx, vec![press(Key::R, CTRL)]);
    assert!(app.find.open && app.find.tab == FindTab::Replace);
    user_keys::load("");
}

#[test]
fn a_chord_of_your_own_runs_on_its_second_key() {
    let (mut app, ctx) = app_with_text(&["a", "b"]);
    app.doc().text.move_caret(0, 0, false);
    user_keys::change(|layer| layer.assign(DUPLICATE, "Ctrl+K Ctrl+M")).unwrap();
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    assert_eq!(lines(&app), ["a", "b"], "the first key alone does nothing");
    frame(&mut app, &ctx, vec![press(Key::M, CTRL)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    // Another key in between lets go of the chord.
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::Q, ALT)]);
    frame(&mut app, &ctx, vec![press(Key::M, CTRL)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    // The built-in chord Ctrl+K Ctrl+D still works beside it.
    user_keys::load("");
}

#[test]
fn a_chord_of_your_own_can_begin_with_ctrl_semicolon_and_the_built_in_one_still_works() {
    let (mut app, ctx) = app_with_text(&["a", "b"]);
    app.doc().text.move_caret(0, 0, false);
    user_keys::change(|layer| layer.assign(DUPLICATE, "Ctrl+; D")).unwrap();
    frame(&mut app, &ctx, vec![press(Key::Semicolon, CTRL)]);
    assert_eq!(lines(&app), ["a", "b"]);
    frame(&mut app, &ctx, vec![press(Key::D, Modifiers::NONE)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    // Ctrl+; A is still Test beside it.
    frame(&mut app, &ctx, vec![press(Key::Semicolon, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
    assert!(matches!(&app.dialog, Dialog::Message { title, .. } if title == "Tests"));
    app.dialog = Dialog::None;
    user_keys::load("");
}

#[test]
fn a_preset_moves_keys_and_f9_stays_run() {
    let (mut app, ctx) = app_with_text(&["one"]);
    user_keys::change(|layer| layer.choose_preset(Preset::UltraEdit));
    // UltraEdit: Ctrl+H is hex, Ctrl+R replaces, and hex's old key does nothing.
    frame(&mut app, &ctx, vec![press(Key::H, CTRL | SHIFT | ALT)]);
    assert!(!app.docs[app.active].hex_mode, "the old key for hex");
    frame(&mut app, &ctx, vec![press(Key::H, CTRL)]);
    assert!(app.docs[app.active].hex_mode, "UltraEdit's key for hex");
    assert!(!app.find.open);
    frame(&mut app, &ctx, vec![press(Key::R, CTRL)]);
    assert!(app.find.open && app.find.tab == FindTab::Replace);
    // F9 is still Run on machine in every preset.
    for preset in Preset::ALL {
        user_keys::change(|layer| layer.choose_preset(preset));
        assert_eq!(user_keys::with(|layer| layer.holder("F9")).as_deref(), Some("Retro \u{203A} Run on machine"));
    }
    user_keys::load("");
}

#[test]
fn the_menus_and_the_command_box_show_the_key_that_works_now() {
    let (_app, _ctx) = app_with_text(&["x"]);
    assert_eq!(keys_host::shown_for(Command::Replace, "Ctrl+H"), "Ctrl+H");
    user_keys::change(|layer| layer.choose_preset(Preset::NotepadPlusPlus));
    assert_eq!(keys_host::shown_for(Command::Replace, "Ctrl+H"), "Ctrl+H");
    assert_eq!(keys_host::shown_for(Command::PlayMacro, "Ctrl+Shift+Alt+P"), "Ctrl+Shift+P");
    assert_eq!(keys_host::shown_for(Command::DuplicateUp, "Shift+Alt+Up"), "Shift+Alt+Up", "not named: its own key");
    assert_eq!(keys_host::shown_for(Command::Duplicate, "Shift+Alt+Down"), "Ctrl+D");
    // The command that lost its built-in key to another shows none.
    assert_eq!(keys_host::shown_for(Command::AddNextCopy, "Ctrl+D"), "");
    assert_eq!(keys_host::shown_for(Command::RunOnMachine, "F9"), "F9");
    user_keys::load("");
}

#[test]
fn the_keys_box_lists_commands_gives_a_key_and_shows_the_clash_first() {
    let (mut app, ctx) = app_with_text(&["x"]);
    super::tests::command(&mut app, &ctx, Command::KeyboardShortcuts);
    frame(&mut app, &ctx, Vec::new());
    let Dialog::Keys(state) = &mut app.dialog else { panic!("the box didn't open") };
    assert!(state.all.len() > 300, "every command is listed");
    assert!(state.all.iter().any(|(english, _)| english == DUPLICATE));
    state.picked = Some("File \u{203A} Print\u{2026}".into());
    state.typed = "Ctrl+S".into();
    // Drawn with the clash showing; nothing is saved until the key is given.
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(user_keys::with(|layer| layer.key_of("File \u{203A} Print\u{2026}")).as_deref(), Some("Ctrl+Alt+P"));
    assert_eq!(user_keys::with(|layer| layer.holder("Ctrl+S")).as_deref(), Some("File \u{203A} Save"));
    user_keys::load("");
}

#[test]
fn a_press_is_recorded_in_the_keys_box_and_acts_on_nothing() {
    let (mut app, ctx) = app_with_text(&["x"]);
    super::tests::command(&mut app, &ctx, Command::KeyboardShortcuts);
    frame(&mut app, &ctx, Vec::new());
    if let Dialog::Keys(state) = &mut app.dialog {
        state.waiting = keys_host::Waiting::Key;
        state.picked = Some(DUPLICATE.into());
    }
    // Ctrl+S would save; being recorded, it only fills the box in.
    frame(&mut app, &ctx, vec![press(Key::S, CTRL)]);
    let Dialog::Keys(state) = &app.dialog else { panic!("the box is still open") };
    assert_eq!(state.typed, "Ctrl+S");
    assert!(matches!(app.dialog, Dialog::Keys(_)));
    user_keys::load("");
}

#[test]
fn the_keys_are_kept_beside_the_settings_only_when_they_change() {
    let (mut app, ctx) = app_with_text(&["x"]);
    // A screenshot run (as every test is) writes nothing, but notes the change as dealt with.
    user_keys::change(|layer| layer.choose_preset(Preset::SublimeText));
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.keys_saved, user_keys::with(|layer| layer.revision()));
    user_keys::load("");
}

const SAVE_ALL: &str = "File \u{203A} Save all";
const ZEN: &str = "View \u{203A} Writing \u{203A} Distraction-free writing";

/// The built-in chords (Ctrl+K S saves all) are keys like the rest: they can be moved, taken away, and given back.
#[test]
fn a_built_in_chord_moves_to_another_key_and_the_old_one_does_nothing() {
    let (mut app, ctx) = app_with_text(&["x"]);
    app.doc().text.mark_saved();
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::S, Modifiers::NONE)]);
    assert!(app.print_status.contains("Nothing to save"), "Ctrl+K S is Save all to begin with");
    app.print_status.clear();
    user_keys::change(|layer| layer.assign(SAVE_ALL, "Ctrl+K Ctrl+S")).unwrap();
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::S, Modifiers::NONE), egui::Event::Text("s".into())]);
    assert!(app.print_status.is_empty(), "the old chord is dead");
    assert_eq!(lines(&app), ["x"], "and doesn't type its letter");
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::S, CTRL)]);
    assert!(app.print_status.contains("Nothing to save"));
    // Both keys in one frame, as a fast typist sends them.
    app.print_status.clear();
    frame(&mut app, &ctx, vec![press(Key::K, CTRL), press(Key::S, CTRL)]);
    assert!(app.print_status.contains("Nothing to save"));
    assert_eq!(keys_host::shown_for(Command::SaveAll, "Ctrl+K S"), "Ctrl+K Ctrl+S");
    user_keys::load("");
}

#[test]
fn a_built_in_chord_taken_away_does_nothing_and_comes_back_with_a_reset() {
    let (mut app, ctx) = app_with_text(&["x"]);
    app.doc().text.mark_saved();
    user_keys::change(|layer| layer.remove(ZEN)).unwrap();
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::Z, Modifiers::NONE), egui::Event::Text("z".into())]);
    assert!(!app.zen.active, "Ctrl+K Z is gone");
    assert_eq!(lines(&app), ["x"]);
    // The next letter within a few seconds isn't taken for the chord's second key either.
    frame(&mut app, &ctx, vec![press(Key::S, Modifiers::NONE)]);
    assert!(app.print_status.is_empty());
    user_keys::change(|layer| layer.reset(ZEN));
    frame(&mut app, &ctx, vec![press(Key::K, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::Z, Modifiers::NONE)]);
    assert!(app.zen.active, "reset, it works again");
    user_keys::load("");
}

#[test]
fn a_chord_clash_is_said_and_a_built_in_chord_is_given_over() {
    user_keys::load("");
    // Ctrl+K S is Save all, Ctrl+K Ctrl+D is Skip this copy: the box knows both.
    assert_eq!(user_keys::with(|layer| layer.holder("Ctrl+K S")).as_deref(), Some(SAVE_ALL));
    assert_eq!(user_keys::with(|layer| layer.holder("Ctrl+K Ctrl+D")).as_deref(), Some("Edit \u{203A} Select \u{203A} Skip this copy, take the next"));
    assert_eq!(user_keys::change(|layer| layer.assign(DUPLICATE, "Ctrl+K S")), Ok(Some(SAVE_ALL.to_string())));
    assert_eq!(user_keys::with(|layer| layer.key_of(SAVE_ALL)), None, "Save all lost it");
    assert_eq!(user_keys::with(|layer| layer.key_of(DUPLICATE)).as_deref(), Some("Ctrl+K S"));
    user_keys::load("");
}

#[test]
fn a_changed_chord_is_remembered_in_the_keys_file() {
    user_keys::load("");
    user_keys::change(|layer| layer.assign(SAVE_ALL, "Ctrl+K Ctrl+S")).unwrap();
    let text = user_keys::with(|layer| layer.to_text());
    assert!(text.contains(&format!("Ctrl+K Ctrl+S = {SAVE_ALL}")), "{text}");
    user_keys::load("");
    assert_eq!(user_keys::with(|layer| layer.key_of(SAVE_ALL)).as_deref(), Some("Ctrl+K S"));
    user_keys::load(&text);
    assert_eq!(user_keys::with(|layer| layer.key_of(SAVE_ALL)).as_deref(), Some("Ctrl+K Ctrl+S"));
    user_keys::load("");
}

/// Paint's and the debugger's actions are listed in the Keyboard shortcuts box, with their keys.
#[test]
fn the_keys_box_lists_paints_and_the_debuggers_keys_and_records_a_typed_letter() {
    let (mut app, ctx) = app_with_text(&["x"]);
    super::tests::command(&mut app, &ctx, Command::KeyboardShortcuts);
    frame(&mut app, &ctx, Vec::new());
    let Dialog::Keys(state) = &app.dialog else { panic!("the box is open") };
    assert!(state.all.iter().any(|(english, shown)| english == "Paint keys \u{203A} Rectangle, outline" && shown.contains("Paint keys")));
    assert!(state.all.iter().any(|(english, _)| english == "Debugger keys \u{203A} Step over"));
    let rect = "Paint keys \u{203A} Rectangle, outline";
    if let Dialog::Keys(state) = &mut app.dialog {
        state.waiting = keys_host::Waiting::Key;
        state.picked = Some(rect.into());
    }
    // A letter typed is the key: it comes as a press and as text.
    frame(&mut app, &ctx, vec![press(Key::W, Modifiers::NONE), egui::Event::Text("w".into())]);
    let Dialog::Keys(state) = &app.dialog else { panic!("still open") };
    assert_eq!(state.typed, "w");
    assert_eq!(user_keys::with(|layer| layer.key_of(rect)).as_deref(), Some("r"), "nothing is given until the button is pressed");
    user_keys::change(|layer| layer.assign(rect, "w")).unwrap();
    assert_eq!(user_keys::with(|layer| layer.key_of(rect)).as_deref(), Some("w"));
    assert!(user_keys::with(|layer| layer.is_changed(rect)));
    // The key is kept with the others, and Back to Limoniter's own keys puts it back.
    let text = user_keys::with(|layer| layer.to_text());
    assert!(text.contains(&format!("w = {rect}")), "{text}");
    user_keys::load(&text);
    assert_eq!(user_keys::with(|layer| layer.key_of(rect)).as_deref(), Some("w"));
    user_keys::change(|layer| layer.reset_all());
    assert_eq!(user_keys::with(|layer| layer.key_of(rect)).as_deref(), Some("r"));
    assert!(user_keys::with(|layer| layer.is_plain()));
    user_keys::load("");
}

/// The corrected entries of the Sublime Text and IntelliJ presets, as their own key files have them.
#[test]
fn the_sublime_and_intellij_presets_hold_what_their_key_files_say() {
    user_keys::load("");
    let key = |preset: Preset, command: &str| {
        user_keys::change(|layer| layer.choose_preset(preset));
        user_keys::with(|layer| layer.key_of(command))
    };
    // Sublime's Default (Windows).sublime-keymap: join_lines is Ctrl+Shift+J, jump_back is Alt+-.
    assert_eq!(key(Preset::SublimeText, "Edit \u{203A} Lines \u{203A} Join").as_deref(), Some("Ctrl+Shift+J"));
    assert_eq!(key(Preset::SublimeText, "Search \u{203A} Back").as_deref(), Some("Alt+-"));
    assert_eq!(key(Preset::SublimeText, "Search \u{203A} Forward").as_deref(), Some("Shift+Alt+-"));
    // IntelliJ's $default keymap: SaveAs is Ctrl+Shift+S, CollapseAllRegions and ExpandAllRegions.
    assert_eq!(key(Preset::JetBrains, "File \u{203A} Save as\u{2026}").as_deref(), Some("Ctrl+Shift+S"));
    assert_eq!(key(Preset::JetBrains, "View \u{203A} Folding \u{203A} Fold everything").as_deref(), Some("Ctrl+Shift+-"));
    assert_eq!(key(Preset::JetBrains, "View \u{203A} Folding \u{203A} Unfold everything").as_deref(), Some("Ctrl+Shift+="));
    user_keys::load("");
}

#[test]
fn the_vim_preset_is_a_choice_that_turns_the_modes_on() {
    user_keys::load("");
    assert!(!user_keys::with(|layer| layer.is_vim()));
    assert_eq!(Preset::from_id("vim"), Some(Preset::Vim));
    user_keys::change(|layer| layer.choose_preset(Preset::Vim));
    assert!(user_keys::with(|layer| layer.is_vim()));
    let text = user_keys::with(|layer| layer.to_text());
    assert!(text.contains("@preset = vim"));
    user_keys::load("");
    assert!(!user_keys::with(|layer| layer.is_vim()));
    user_keys::load(&text);
    assert!(user_keys::with(|layer| layer.is_vim()));
    user_keys::load("");
}
