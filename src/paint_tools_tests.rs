//! Paint's text, grid and symmetry in the whole window: the Toolbox buttons that were greyed are live, typing into
//! text on the page doesn't pick tools, and the requesters open from their keys and right-clicks.

use super::paint_screen::{Hit, Slot};
use super::*;
use crate::paint::editor::Tool;
use crate::paint::page::Ink;
use crate::paint::raster::Pt;
use egui::{Event, Modifiers, PointerButton, Pos2};

fn frame(app: &mut Limoniter, ctx: &Context, events: Vec<Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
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

fn key(app: &mut Limoniter, ctx: &Context, key: egui::Key) {
    for pressed in [true, false] {
        frame(app, ctx, vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
    }
}

fn click(app: &mut Limoniter, ctx: &Context, at: Pos2, button: PointerButton) {
    frame(app, ctx, vec![Event::PointerMoved(at)]);
    frame(app, ctx, Vec::new());
    frame(app, ctx, vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button, pressed: true, modifiers: Modifiers::NONE }]);
    frame(app, ctx, vec![Event::PointerButton { pos: at, button, pressed: false, modifiers: Modifiers::NONE }]);
    frame(app, ctx, Vec::new());
}

fn on_page(app: &mut Limoniter, ctx: &Context, p: Pt, button: PointerButton) {
    let at = tab(app).screen_of(p);
    click(app, ctx, at, button);
}

fn centre(app: &mut Limoniter, hit: Hit) -> Pos2 {
    tab(app).rect_of(hit).unwrap_or_else(|| panic!("{hit:?} isn't on the screen")).center()
}

fn painted(app: &mut Limoniter) -> usize {
    let e = &tab(app).editor;
    let l = &e.page.layers[e.page.current];
    (0..e.page.width as i32).flat_map(|x| (0..e.page.height as i32).map(move |y| (x, y))).filter(|&(x, y)| l.ink_at(x, y).is_some_and(|i| matches!(i, Ink::Index(n) if n != 0))).count()
}

#[test]
fn the_text_grid_and_symmetry_buttons_are_live() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let a = centre(&mut app, Hit::Slot(Slot::Text));
    click(&mut app, &ctx, a, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::Text);
    let g = centre(&mut app, Hit::Slot(Slot::Grid));
    click(&mut app, &ctx, g, PointerButton::Primary);
    assert!(tab(&mut app).editor.aids.grid.on);
    click(&mut app, &ctx, g, PointerButton::Primary);
    assert!(!tab(&mut app).editor.aids.grid.on, "a second click turns it off");
    let s = centre(&mut app, Hit::Slot(Slot::Symmetry));
    click(&mut app, &ctx, s, PointerButton::Primary);
    assert!(tab(&mut app).editor.aids.symmetry.on);
    // Right-clicks open the requesters, which the same click closes again.
    for (hit, name) in [(Slot::Grid, "grid"), (Slot::Symmetry, "symmetry"), (Slot::Text, "font")] {
        let at = centre(&mut app, Hit::Slot(hit));
        click(&mut app, &ctx, at, PointerButton::Secondary);
        assert!(tab(&mut app).tool_box.is_some(), "{name} box");
        frame(&mut app, &ctx, Vec::new());
        assert!(tab(&mut app).box_rect.is_some(), "{name} box is drawn");
        click(&mut app, &ctx, at, PointerButton::Secondary);
        assert!(tab(&mut app).tool_box.is_none(), "{name} box closes");
    }
    // The keys do the same.
    text(&mut app, &ctx, "g");
    assert!(tab(&mut app).editor.aids.grid.on);
    text(&mut app, &ctx, "/");
    assert!(!tab(&mut app).editor.aids.symmetry.on);
    text(&mut app, &ctx, "T");
    assert!(tab(&mut app).tool_box.is_some());
    key(&mut app, &ctx, egui::Key::Escape);
    assert!(tab(&mut app).tool_box.is_none());
}

#[test]
fn keys_typed_into_text_do_not_pick_tools_and_escape_puts_the_text_down() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "t");
    assert_eq!(tab(&mut app).editor.tool, Tool::Text);
    on_page(&mut app, &ctx, (40, 40), PointerButton::Primary);
    assert!(tab(&mut app).editor.text_editing());
    // Letters that are Paint's tool keys, and a space and a new line, a backspace and a paste.
    text(&mut app, &ctx, "bgs");
    key(&mut app, &ctx, egui::Key::Space);
    text(&mut app, &ctx, "/d");
    key(&mut app, &ctx, egui::Key::Backspace);
    key(&mut app, &ctx, egui::Key::Enter);
    frame(&mut app, &ctx, vec![Event::Paste("zz\nq".into())]);
    let e = &mut tab(&mut app).editor;
    assert_eq!(e.tool, Tool::Text, "no tool key took effect");
    assert!(!e.aids.grid.on && !e.aids.symmetry.on);
    assert_eq!(e.aids.text.as_ref().unwrap().text, "bgs /\nzz\nq");
    assert_eq!(painted(&mut app), 0, "not pixels yet");
    key(&mut app, &ctx, egui::Key::Escape);
    assert!(!tab(&mut app).editor.text_editing());
    assert!(painted(&mut app) > 50, "Esc put it on the layer");
    assert_eq!(tab(&mut app).editor.page.undo_names(), ["Text"]);
    // With no text, the letters are tool keys again.
    text(&mut app, &ctx, "s");
    assert_eq!(tab(&mut app).editor.tool, Tool::Dotted);
}

#[test]
fn drawing_with_symmetry_through_the_window_makes_the_copies() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "/");
    {
        let e = &mut tab(&mut app).editor;
        e.aids.symmetry.order = 4;
        e.aids.symmetry.centre = (100, 100);
    }
    text(&mut app, &ctx, "s");
    on_page(&mut app, &ctx, (130, 100), PointerButton::Primary);
    assert_eq!(painted(&mut app), 4);
}

/// How many shapes the grid's lines add over one view of the page, drawn with a painter of their own.
fn grid_shapes(app: &mut Limoniter, ctx: &Context) -> usize {
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::unique("grid-lines"));
    let xf = paint_screen::Xf { clip: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)), origin: Pos2::ZERO, sx: 4.0, sy: 4.0 };
    let tab = tab(app);
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
    let mut count = 0;
    ctx.run_ui(input, |ui| {
        let painter = ui.ctx().layer_painter(layer);
        tab.paint_aids(&painter, &xf);
        count = ui.ctx().graphics(|g| g.get(layer).map_or(0, |l| l.all_entries().len()));
    }).textures_delta.clear();
    count
}

#[test]
fn the_grid_can_show_without_snapping_and_snap_once_turned_on() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    assert_eq!(grid_shapes(&mut app, &ctx), 0, "no grid, no lines");
    tab(&mut app).editor.toggle_grid_shown();
    let lines = grid_shapes(&mut app, &ctx);
    assert!(lines > 10, "shown, the lines are drawn");
    let g = tab(&mut app).editor.aids.grid;
    assert!(g.show && !g.on);
    assert_eq!(g.snap((13, 13)), (13, 13), "shown but not snapping, points are left alone");
    // Snapping on moves points, and turning it off keeps the lines.
    tab(&mut app).editor.toggle_grid();
    assert_eq!(tab(&mut app).editor.aids.grid.snap((13, 13)), (16, 16));
    tab(&mut app).editor.toggle_grid();
    assert!(tab(&mut app).editor.aids.grid.show && grid_shapes(&mut app, &ctx) == lines);
    // Turning snapping on shows the grid too.
    tab(&mut app).editor.toggle_grid_shown();
    assert_eq!(grid_shapes(&mut app, &ctx), 0);
    tab(&mut app).editor.toggle_grid();
    assert!(tab(&mut app).editor.aids.grid.show);
    // The square grid still snaps as it did, and the isometric one draws diagonals of its own.
    tab(&mut app).editor.aids.grid.kind = crate::paint::aids::GridKind::Isometric;
    let iso = grid_shapes(&mut app, &ctx);
    assert!(iso > 4 && iso != lines, "diagonal lines, not rows and columns");
    let (x, y) = tab(&mut app).editor.aids.grid.snap((13, 13));
    let (hx, hy) = tab(&mut app).editor.aids.grid.iso_steps();
    assert_eq!((x / hx + y / hy) % 2, 0);
}

#[test]
fn the_grid_box_has_both_switches_and_draws_with_each_kind() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    for kind in [crate::paint::aids::GridKind::Square, crate::paint::aids::GridKind::Isometric] {
        tab(&mut app).editor.aids.grid.kind = kind;
        let at = centre(&mut app, Hit::Slot(Slot::Grid));
        click(&mut app, &ctx, at, PointerButton::Secondary);
        frame(&mut app, &ctx, Vec::new());
        assert!(tab(&mut app).box_rect.is_some(), "{kind:?}: the box is drawn");
        click(&mut app, &ctx, at, PointerButton::Secondary);
        assert!(tab(&mut app).tool_box.is_none());
    }
}
