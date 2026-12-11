//! The Find box taking more than one line: text pasted with a new line in it is kept and found.

use super::*;

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<egui::Event>) {
    // Standing in for a click in the box: it asks for the focus again each frame, so the editor doesn't take it back.
    app.find.focus_box = true;
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn key(key: Key, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn app_with(lines: &[&str]) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.doc().text.set_content(lines.iter().map(|line| line.to_string()).collect());
    let ctx = Context::default();
    app.open_find(FindTab::Find);
    // The first frame gives the box the focus; the next has it.
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    (app, ctx)
}

#[test]
fn text_pasted_into_the_find_box_keeps_its_new_line_and_is_found() {
    let (mut app, ctx) = app_with(&["alpha", "one", "two", "three"]);
    // A Windows program's CR LF arrives as a plain new line.
    frame(&mut app, &ctx, vec![egui::Event::Paste("one\r\ntwo".into())]);
    assert_eq!(app.find.find, "one\ntwo");
    // Enter in the box is Find Next, not a new line.
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.find.find, "one\ntwo", "Enter doesn't add a line");
    let text = &app.docs[app.active].text;
    assert_eq!((text.anchor_line, text.caret_line), (1, 2), "the match runs from line 2 to line 3");
    assert_eq!(text.selection_text().replace("\r\n", "\n"), "one\ntwo");
}

#[test]
fn shift_enter_adds_a_line_to_the_find_box() {
    let (mut app, ctx) = app_with(&["x"]);
    app.doc().text.set_content(vec!["first".into(), "second".into()]);
    frame(&mut app, &ctx, vec![egui::Event::Text("first".into())]);
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::SHIFT)]);
    frame(&mut app, &ctx, vec![egui::Event::Text("second".into())]);
    assert_eq!(app.find.find, "first\nsecond");
    app.run_find(false);
    let text = &app.docs[app.active].text;
    assert_eq!((text.anchor_line, text.caret_line), (0, 1));
}

#[test]
fn a_one_line_find_still_works_as_it_did() {
    let (mut app, ctx) = app_with(&["one", "two"]);
    frame(&mut app, &ctx, vec![egui::Event::Text("two".into())]);
    frame(&mut app, &ctx, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.find.find, "two");
    assert_eq!(app.docs[app.active].text.selection_text(), "two");
}
