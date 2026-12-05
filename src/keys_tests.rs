//! Shortcuts that go VS Code's way where Limoniter's clashed with it.

use super::*;

fn app_with_text(lines: &[&str]) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.doc().text.set_content(lines.iter().map(|line| line.to_string()).collect());
    let ctx = Context::default();
    // Two frames, so the editor has the focus.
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

fn title(app: &Limoniter) -> String {
    match &app.dialog {
        Dialog::Message { title, .. } => title.clone(),
        _ => String::new(),
    }
}

#[test]
fn ctrl_shift_b_builds_and_does_not_select_inside_brackets() {
    let (mut app, ctx) = app_with_text(&["call(one)"]);
    app.doc().text.move_caret(0, 6, false);
    frame(&mut app, &ctx, vec![press(Key::B, CTRL | SHIFT)]);
    assert_eq!(title(&app), "Build", "the build task was asked for");
    assert!(!app.docs[app.active].text.has_selection());
    // The old key, with Alt too.
    app.dialog = Dialog::None;
    frame(&mut app, &ctx, vec![press(Key::B, CTRL | SHIFT | ALT)]);
    assert_eq!(app.docs[app.active].text.selection_text(), "one");
}

#[test]
fn ctrl_semicolon_a_tests_and_ctrl_shift_g_opens_source_control() {
    let (mut app, ctx) = app_with_text(&["word"]);
    // Ctrl+Shift+T is Reopen closed tab now, and says nothing in a box.
    frame(&mut app, &ctx, vec![press(Key::T, CTRL | SHIFT)]);
    assert_eq!(title(&app), "");
    frame(&mut app, &ctx, vec![press(Key::Semicolon, CTRL)]);
    frame(&mut app, &ctx, vec![press(Key::A, Modifiers::NONE)]);
    assert_eq!(title(&app), "Tests");
    app.dialog = Dialog::None;
    assert!(!app.git.open);
    frame(&mut app, &ctx, vec![press(Key::G, CTRL | SHIFT)]);
    assert!(app.git.open);
    assert!(!app.docs[app.active].text.has_selection());
}

#[test]
fn ctrl_shift_p_opens_the_command_box_and_the_macro_plays_on_ctrl_shift_alt_p() {
    let (mut app, ctx) = app_with_text(&["x"]);
    frame(&mut app, &ctx, vec![press(Key::P, CTRL | SHIFT)]);
    assert!(matches!(app.dialog, Dialog::Palette(_)));
    app.dialog = Dialog::None;
    frame(&mut app, &ctx, vec![press(Key::P, CTRL | SHIFT | ALT)]);
    assert!(!matches!(app.dialog, Dialog::Palette(_)), "that's Play now");
    // F1 still opens it.
    frame(&mut app, &ctx, vec![press(Key::F1, Modifiers::NONE)]);
    assert!(matches!(app.dialog, Dialog::Palette(_)));
}

#[test]
fn ctrl_p_goes_to_a_file_and_ctrl_h_replaces() {
    let (mut app, ctx) = app_with_text(&["one"]);
    frame(&mut app, &ctx, vec![press(Key::H, CTRL)]);
    assert!(app.find.open && app.find.tab == FindTab::Replace);
    assert!(!app.docs[app.active].hex_mode);
    frame(&mut app, &ctx, vec![press(Key::H, CTRL | SHIFT | ALT)]);
    assert!(app.docs[app.active].hex_mode, "hex is Ctrl+Shift+Alt+H");
}

#[test]
fn ctrl_shift_h_opens_the_search_panel_ready_to_replace() {
    let (mut app, ctx) = app_with_text(&["one"]);
    assert!(!app.search.open);
    frame(&mut app, &ctx, vec![press(Key::H, CTRL | SHIFT)]);
    assert!(app.search.open && app.search.show_replace);
}

#[test]
fn ctrl_shift_v_toggles_the_preview() {
    let (mut app, ctx) = app_with_text(&["# one"]);
    let before = app.docs[app.active].preview_view;
    frame(&mut app, &ctx, vec![press(Key::V, CTRL | SHIFT)]);
    assert_ne!(app.docs[app.active].preview_view, before);
}

#[test]
fn shift_alt_down_duplicates_and_up_keeps_the_cursor_on_the_upper_copy() {
    let (mut app, ctx) = app_with_text(&["a", "b"]);
    app.doc().text.move_caret(0, 0, false);
    frame(&mut app, &ctx, vec![press(Key::ArrowDown, SHIFT | ALT)]);
    assert_eq!(lines(&app), ["a", "a", "b"]);
    assert_eq!(app.docs[app.active].text.caret_line, 1, "down: on the lower copy");
    assert!(!app.docs[app.active].text.is_block());
    frame(&mut app, &ctx, vec![press(Key::ArrowUp, SHIFT | ALT)]);
    assert_eq!(lines(&app), ["a", "a", "a", "b"]);
    assert_eq!(app.docs[app.active].text.caret_line, 1, "up: stays on the upper copy");
    // Ctrl+Shift+D does nothing, and doesn't add the next copy either.
    frame(&mut app, &ctx, vec![press(Key::D, CTRL | SHIFT)]);
    assert_eq!(lines(&app), ["a", "a", "a", "b"]);
    assert!(!app.docs[app.active].text.has_multi());
}

#[test]
fn ctrl_shift_alt_down_starts_a_column_block() {
    let (mut app, ctx) = app_with_text(&["abc", "def"]);
    // Column selection and word wrap don't go together.
    app.view.word_wrap = false;
    frame(&mut app, &ctx, Vec::new());
    app.doc().text.move_caret(0, 1, false);
    frame(&mut app, &ctx, vec![press(Key::ArrowDown, CTRL | SHIFT | ALT)]);
    assert!(app.docs[app.active].text.is_block());
    assert_eq!(lines(&app), ["abc", "def"], "and it's not a duplicate or a cursor below");
    assert!(!app.docs[app.active].text.has_multi());
}

#[test]
fn f2_renames_and_bookmarks_have_ctrl_alt_keys() {
    let (mut app, ctx) = app_with_text(&["a", "b", "c"]);
    app.doc().text.move_caret(0, 0, false);
    frame(&mut app, &ctx, vec![press(Key::F2, Modifiers::NONE)]);
    assert_eq!(title(&app), "Rename");
    app.dialog = Dialog::None;
    assert!(app.docs[app.active].text.bookmarks().is_empty());
    frame(&mut app, &ctx, vec![press(Key::K, CTRL | ALT)]);
    assert_eq!(app.docs[app.active].text.bookmarks(), [0], "Ctrl+Alt+K sets one");
    assert!(matches!(app.dialog, Dialog::None), "and doesn't open the colour picker");
    app.doc().text.move_caret(2, 0, false);
    frame(&mut app, &ctx, vec![press(Key::K, CTRL | ALT)]);
    app.doc().text.move_caret(1, 0, false);
    frame(&mut app, &ctx, vec![press(Key::L, CTRL | ALT)]);
    assert_eq!(app.docs[app.active].text.caret_line, 2, "Ctrl+Alt+L goes to the next");
    frame(&mut app, &ctx, vec![press(Key::J, CTRL | ALT)]);
    assert_eq!(app.docs[app.active].text.caret_line, 0, "Ctrl+Alt+J to the one before");
}

#[test]
fn ctrl_f2_selects_every_copy_and_shift_f2_does_nothing() {
    let (mut app, ctx) = app_with_text(&["ab ab ab"]);
    app.doc().text.select_chars((0, 0), (0, 2));
    frame(&mut app, &ctx, vec![press(Key::F2, SHIFT)]);
    assert!(matches!(app.dialog, Dialog::None), "Shift+F2 isn't Rename");
    frame(&mut app, &ctx, vec![press(Key::F2, CTRL)]);
    assert!(app.docs[app.active].text.has_multi());
    assert!(app.docs[app.active].text.bookmarks().is_empty());
}

#[test]
fn f5_debugs_and_ctrl_f5_runs_a_command() {
    let (mut app, ctx) = app_with_text(&["print(1)"]);
    frame(&mut app, &ctx, vec![press(Key::F5, Modifiers::NONE)]);
    assert_eq!(title(&app), "Debug", "an unsaved file can't be debugged");
    app.dialog = Dialog::None;
    frame(&mut app, &ctx, vec![press(Key::F5, CTRL)]);
    assert!(matches!(app.dialog, Dialog::RunTool { .. }));
}

#[test]
fn altgr_and_a_letter_types_it_instead_of_firing_a_shortcut() {
    let (mut app, ctx) = app_with_text(&["a", "b"]);
    app.doc().text.move_caret(0, 0, false);
    // On Windows AltGr+L arrives as Ctrl+Alt+L, along with the character it types.
    frame(&mut app, &ctx, vec![press(Key::L, CTRL | ALT), egui::Event::Text("\u{142}".into())]);
    assert_eq!(app.docs[app.active].text.caret_line, 0, "no jump to a bookmark");
    assert!(app.docs[app.active].text.bookmarks().is_empty());
    frame(&mut app, &ctx, vec![press(Key::K, CTRL | ALT), egui::Event::Text("\u{138}".into())]);
    assert!(app.docs[app.active].text.bookmarks().is_empty(), "no bookmark either");
    frame(&mut app, &ctx, vec![press(Key::P, CTRL | ALT), egui::Event::Text("p".into())]);
    assert!(matches!(app.dialog, Dialog::None), "nor Print");
    frame(&mut app, &ctx, vec![press(Key::H, CTRL | ALT), egui::Event::Text("h".into())]);
    assert!(app.region.is_none(), "nor History of this part");
}
