//! Brushes, selections and free transform in the whole window: the Brush Selector's button and its keys, picking up
//! with the mouse, the modes' keys, the Edit keys (Ctrl+C, X, V, A, D, T) and the raw export box's "The brush".
//! Each draws frames as the window does and clicks where the screen shows things.

use super::paint_screen::{Hit, Slot};
use super::*;
use crate::paint::brush::PaintMode;
use crate::paint::editor::{BrushOp, SelectShape, Tool};
use crate::paint::page::Ink;
use crate::paint::raster::Pt;
use egui::{Event, Modifiers, PointerButton, Pos2};

fn sized(events: Vec<Event>) -> egui::RawInput {
    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() }
}

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let mut output = ctx.run_ui(sized(events), |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn app_on(id: &str) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    (app, ctx)
}

fn tab(app: &mut Limoniter) -> &mut paint_screen::PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

fn text(app: &mut Limoniter, ctx: &Context, s: &str) {
    frame(app, ctx, vec![Event::Text(s.to_string())]);
}

fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key, modifiers: Modifiers) {
    frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
    frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }]);
}

fn press(app: &mut Limoniter, ctx: &Context, at: Pos2, button: PointerButton) {
    frame(app, ctx, vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button, pressed: true, modifiers: Modifiers::NONE }]);
}

fn release(app: &mut Limoniter, ctx: &Context, at: Pos2, button: PointerButton) {
    frame(app, ctx, vec![Event::PointerButton { pos: at, button, pressed: false, modifiers: Modifiers::NONE }]);
}

fn click(app: &mut Limoniter, ctx: &Context, at: Pos2, button: PointerButton) {
    frame(app, ctx, vec![Event::PointerMoved(at)]);
    frame(app, ctx, Vec::new());
    press(app, ctx, at, button);
    release(app, ctx, at, button);
    frame(app, ctx, Vec::new());
}

fn drag(app: &mut Limoniter, ctx: &Context, a: Pt, b: Pt, button: PointerButton) {
    let (pa, pb) = (tab(app).screen_of(a), tab(app).screen_of(b));
    press(app, ctx, pa, button);
    frame(app, ctx, vec![Event::PointerMoved(pb)]);
    release(app, ctx, pb, button);
}

fn centre(app: &mut Limoniter, hit: Hit) -> Pos2 {
    tab(app).rect_of(hit).unwrap_or_else(|| panic!("{hit:?} isn't on the screen")).center()
}

fn at(app: &mut Limoniter, x: i32, y: i32) -> Option<Ink> {
    let e = &tab(app).editor;
    e.page.layers[e.page.current].ink_at(x, y)
}

/// A little figure drawn straight onto the picture, in colours 2, 3 and 4.
fn draw_figure(app: &mut Limoniter) {
    let e = &mut tab(app).editor;
    e.page.stroke("figure", |p| {
        p.plot_all(&[(10, 10), (11, 10), (12, 10), (10, 11), (12, 11)], Ink::Index(2));
        p.plot_all(&[(11, 11)], Ink::Index(3));
        p.plot_all(&[(10, 12), (11, 12), (12, 12)], Ink::Index(4));
    });
    e.refresh_all();
}

#[test]
fn the_brush_selectors_button_picks_the_tool_and_a_second_click_the_polygon() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let b = centre(&mut app, Hit::Slot(Slot::BrushSelector));
    click(&mut app, &ctx, b, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::PickBrush(false));
    click(&mut app, &ctx, b, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::PickBrush(true), "the second click is the polygon");
    text(&mut app, &ctx, "s");
    text(&mut app, &ctx, "b");
    assert_eq!(tab(&mut app).editor.tool, Tool::PickBrush(false));
    let a = centre(&mut app, Hit::Slot(Slot::Airbrush));
    click(&mut app, &ctx, a, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::Airbrush);
    assert!(!tab(&mut app).airbrush_box);
    click(&mut app, &ctx, a, PointerButton::Secondary);
    assert!(tab(&mut app).airbrush_box, "the right-click opens the size and flow box");
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn dragging_with_the_brush_selector_picks_a_brush_that_stamps_and_the_right_button_cuts() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    frame(&mut app, &ctx, Vec::new());
    text(&mut app, &ctx, "b");
    drag(&mut app, &ctx, (10, 10), (12, 12), PointerButton::Primary);
    assert!(tab(&mut app).editor.custom.is_some(), "left copies");
    assert_eq!(tab(&mut app).editor.mode, PaintMode::Matte);
    assert_eq!(tab(&mut app).editor.tool, Tool::Dotted);
    assert_eq!(at(&mut app, 11, 11), Some(Ink::Index(3)));
    // Click elsewhere: the brush is stamped with its handle (the middle) on the click.
    let p = tab(&mut app).screen_of((30, 20));
    press(&mut app, &ctx, p, PointerButton::Primary);
    release(&mut app, &ctx, p, PointerButton::Primary);
    assert_eq!(at(&mut app, 30, 20), Some(Ink::Index(3)));
    assert_eq!(at(&mut app, 29, 19), Some(Ink::Index(2)));
    // The right button cuts: what was there is the background colour.
    text(&mut app, &ctx, "b");
    tab(&mut app).editor.bg = 5;
    drag(&mut app, &ctx, (10, 10), (12, 12), PointerButton::Secondary);
    assert_eq!(at(&mut app, 11, 11), Some(Ink::Index(5)));
    assert_eq!(at(&mut app, 10, 10), Some(Ink::Index(5)));
}

#[test]
fn the_function_keys_choose_matte_color_and_replace() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    key(&mut app, &ctx, egui::Key::F3, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.mode, PaintMode::Replace);
    key(&mut app, &ctx, egui::Key::F1, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.mode, PaintMode::Matte);
    key(&mut app, &ctx, egui::Key::F2, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.mode, PaintMode::Color);
}

#[test]
fn the_brush_keys_and_alt_keys_work_on_the_brush_in_hand() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    assert!(tab(&mut app).editor.pick_up(crate::paint::page::Rect::new(10, 10, 13, 13), None, false, false));
    let before = tab(&mut app).editor.custom.clone().unwrap();
    text(&mut app, &ctx, "x");
    text(&mut app, &ctx, "x");
    assert_eq!(tab(&mut app).editor.custom.as_ref(), Some(&before), "flipped twice");
    text(&mut app, &ctx, "H");
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| b.width), Some(6));
    text(&mut app, &ctx, "B");
    assert_eq!(tab(&mut app).editor.custom.as_ref(), Some(&before), "B restores");
    key(&mut app, &ctx, egui::Key::S, Modifiers::ALT);
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| b.handle), Some((1, 1)));
    key(&mut app, &ctx, egui::Key::X, Modifiers::ALT);
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| b.handle), Some((0, 0)));
    key(&mut app, &ctx, egui::Key::N, Modifiers::ALT);
    assert!(tab(&mut app).editor.spare.is_some());
    // A built-in brush puts the custom one away.
    let k = centre(&mut app, Hit::Brush(3));
    click(&mut app, &ctx, k, PointerButton::Primary);
    assert!(tab(&mut app).editor.custom.is_none());
}

#[test]
fn edit_keys_select_copy_paste_clear_and_deselect() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    key(&mut app, &ctx, egui::Key::A, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.selection.as_ref().map(|s| s.count()), Some(320 * 256));
    key(&mut app, &ctx, egui::Key::D, Modifiers::COMMAND);
    assert!(tab(&mut app).editor.selection.is_none());
    tab(&mut app).editor.select_tool(Tool::Select(SelectShape::Rectangle));
    drag(&mut app, &ctx, (10, 10), (12, 12), PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.selection.as_ref().map(|s| s.count()), Some(9));
    key(&mut app, &ctx, egui::Key::I, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(tab(&mut app).editor.selection.as_ref().map(|s| s.count()), Some(320 * 256 - 9));
    key(&mut app, &ctx, egui::Key::I, Modifiers::COMMAND | Modifiers::SHIFT);
    // Ctrl+C makes the selection the brush; Ctrl+V takes the brush back from the clipboard.
    key(&mut app, &ctx, egui::Key::C, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| (b.width, b.height)), Some((3, 3)));
    tab(&mut app).editor.select_brush(0);
    assert!(tab(&mut app).editor.custom.is_none());
    key(&mut app, &ctx, egui::Key::V, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| (b.width, b.height)), Some((3, 3)));
    // Delete clears the selection to the background; Ctrl+X cuts.
    tab(&mut app).editor.bg = 6;
    key(&mut app, &ctx, egui::Key::Delete, Modifiers::NONE);
    assert_eq!(at(&mut app, 11, 11), Some(Ink::Index(6)));
    assert!(!tab(&mut app).editor.view.arrow_cursor, "Delete cleared the selection rather than toggling the cursor");
    // Painting stays inside a selection.
    tab(&mut app).editor.select_brush(0);
    tab(&mut app).editor.select_tool(Tool::Line);
    tab(&mut app).editor.fg = 1;
    drag(&mut app, &ctx, (5, 11), (20, 11), PointerButton::Primary);
    assert_eq!(at(&mut app, 11, 11), Some(Ink::Index(1)));
    assert_ne!(at(&mut app, 5, 11), Some(Ink::Index(1)), "outside the selection stays as it was");
    key(&mut app, &ctx, egui::Key::D, Modifiers::COMMAND);
    assert!(tab(&mut app).editor.selection.is_none());
}

#[test]
fn ctrl_t_lifts_a_selection_and_enter_places_it() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    tab(&mut app).editor.select_shape(SelectShape::Rectangle, (10, 10), (12, 12), crate::paint::select::Join::Replace);
    key(&mut app, &ctx, egui::Key::T, Modifiers::COMMAND);
    assert!(tab(&mut app).editor.float.is_some());
    frame(&mut app, &ctx, Vec::new());
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    assert!(tab(&mut app).editor.float.is_none(), "Esc gives it up");
    assert_eq!(at(&mut app, 11, 11), Some(Ink::Index(3)), "and the pixels are back");
    key(&mut app, &ctx, egui::Key::T, Modifiers::COMMAND);
    tab(&mut app).editor.float.as_mut().unwrap().nudge(10, 0);
    key(&mut app, &ctx, egui::Key::Enter, Modifiers::NONE);
    assert!(tab(&mut app).editor.float.is_none());
    assert_eq!(at(&mut app, 21, 11), Some(Ink::Index(3)), "placed ten pixels along");
    assert_ne!(at(&mut app, 11, 11), Some(Ink::Index(3)));
}

#[test]
fn the_brush_menu_and_edit_menu_acts_do_their_work() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    assert!(!app.paint_can(paint_host::PaintAct::Brush(BrushOp::FlipX)), "nothing to flip yet");
    assert!(tab(&mut app).editor.pick_up(crate::paint::page::Rect::new(10, 10, 14, 13), None, false, false));
    assert!(app.paint_can(paint_host::PaintAct::Brush(BrushOp::FlipX)));
    app.paint_act(paint_host::PaintAct::Brush(BrushOp::Rotate90));
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| (b.width, b.height)), Some((3, 4)));
    app.paint_act(paint_host::PaintAct::SetMode(PaintMode::Replace));
    assert_eq!(tab(&mut app).editor.mode, PaintMode::Replace);
    app.paint_act(paint_host::PaintAct::AutoTransp);
    assert!(tab(&mut app).editor.auto_transp);
    app.paint_act(paint_host::PaintAct::SpacingBox);
    assert!(tab(&mut app).spacing_box);
    frame(&mut app, &ctx, Vec::new());
    app.paint_act(paint_host::PaintAct::SelectAll);
    assert!(tab(&mut app).editor.selection.is_some());
    app.paint_act(paint_host::PaintAct::Deselect);
    assert!(tab(&mut app).editor.selection.is_none());
    app.paint_act(paint_host::PaintAct::Brush(BrushOp::Restore));
    assert_eq!(tab(&mut app).editor.custom.as_ref().map(|b| (b.width, b.height)), Some((4, 3)));
}

#[test]
fn the_raw_export_box_offers_the_brush_as_a_part_of_the_picture() {
    let (mut app, _ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    assert!(tab(&mut app).editor.pick_up(crate::paint::page::Rect::new(10, 10, 13, 13), None, false, false));
    app.paint_act(paint_host::PaintAct::ExportRaw);
    let page = tab(&mut app).editor.page.clone();
    let boxed = app.paint_box.as_mut().expect("the export box is open");
    let r = boxed.raw_state().unwrap();
    assert!(r.brush.is_some(), "the brush is on offer");
    let all = r.exported(&page).unwrap();
    assert_eq!((all.width, all.height), (320, 256));
    r.use_brush = true;
    let part = r.exported(&page).unwrap();
    assert_eq!((part.width, part.height), (3, 3), "the brush's own size");
    assert!(part.data.len() < all.data.len());
}

#[test]
fn a_middle_click_picks_the_colour_under_it_and_changes_nothing_else() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    draw_figure(&mut app);
    frame(&mut app, &ctx, Vec::new());
    text(&mut app, &ctx, "v");
    let before = tab(&mut app).editor.page.layers[0].clone();
    let p = tab(&mut app).screen_of((11, 11));
    frame(&mut app, &ctx, vec![Event::PointerMoved(p)]);
    press(&mut app, &ctx, p, PointerButton::Middle);
    release(&mut app, &ctx, p, PointerButton::Middle);
    assert_eq!(tab(&mut app).editor.fg, 3, "the foreground is that pixel's colour");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line, "the tool stays");
    assert_eq!(tab(&mut app).editor.page.layers[0], before, "nothing is drawn");
    // Ctrl picks the background.
    let q = tab(&mut app).screen_of((10, 10));
    frame(&mut app, &ctx, vec![Event::PointerMoved(q)]);
    let m = Modifiers::COMMAND;
    frame(&mut app, &ctx, vec![Event::ModifiersChanged(m)]);
    for pressed in [true, false] {
        frame(&mut app, &ctx, vec![Event::PointerButton { pos: q, button: PointerButton::Middle, pressed, modifiers: m }]);
    }
    frame(&mut app, &ctx, vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert_eq!(tab(&mut app).editor.bg, 2);
    assert_eq!(tab(&mut app).editor.fg, 3);
}
