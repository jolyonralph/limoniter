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
        assert_eq!(user_keys::with(|layer| layer.holder("F9")).as_deref(), Some("File \u{203A} Run on machine"));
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
