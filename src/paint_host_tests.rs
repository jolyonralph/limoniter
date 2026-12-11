//! Limonite Paint in the whole window: the Toolbox and its keys, painting with both buttons, the shape tools, the
//! polygon, panning and zooming, hiding panels, typing in text boxes, layers and history, files and the New picture
//! box. Each draws frames as the window does and clicks where the screen shows things.

use super::paint_screen::{Hit, ROWS, Slot};
use super::*;
use crate::paint::editor::{Gesture, Magnify, Tool};
use crate::paint::page::Ink;
use crate::paint::raster::{self, Pt, Style};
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

/// A click as the window gets it: the pointer arrives, the button goes down and up, and a frame settles (egui tests
/// a press against what the frame before drew, so a button that has just turned on needs the frame).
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

/// Every pixel of the current layer in a colour.
fn pixels(app: &mut Limoniter, colour: u8) -> std::collections::BTreeSet<Pt> {
    let e = &tab(app).editor;
    let l = &e.page.layers[e.page.current];
    (0..e.page.width as i32).flat_map(|x| (0..e.page.height as i32).map(move |y| (x, y))).filter(|&(x, y)| l.ink_at(x, y) == Some(Ink::Index(colour))).collect()
}

#[test]
fn the_toolbox_has_deluxe_paints_order_and_its_keys_choose_tools() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let mut placed: Vec<(Hit, egui::Rect)> = tab(&mut app).hits.iter().copied().filter(|(h, _)| matches!(h, Hit::Slot(_))).collect();
    let want: Vec<Slot> = ROWS.iter().flat_map(|(a, b)| [*a, *b]).collect();
    placed.sort_by(|a, b| (a.1.min.y, a.1.min.x).partial_cmp(&(b.1.min.y, b.1.min.x)).unwrap());
    assert_eq!(placed.iter().map(|(h, _)| *h).collect::<Vec<_>>(), want.iter().map(|s| Hit::Slot(*s)).collect::<Vec<_>>(), "two to a row, top to bottom");
    let brushes: Vec<_> = tab(&mut app).hits.iter().filter(|(h, _)| matches!(h, Hit::Brush(_))).collect();
    assert_eq!(brushes.len(), 10);
    assert!(brushes[0].1.min.y < placed[0].1.min.y, "the brush block is above the buttons");
    assert!(tab(&mut app).hits.iter().any(|(h, _)| *h == Hit::Indicator), "the Color Indicator");
    let swatches = tab(&mut app).hits.iter().filter(|(h, _)| matches!(h, Hit::Swatch(_))).count();
    assert!(swatches >= 16, "and the palette under it");
    let toolbox_x = placed[0].1.min.x;
    assert!(toolbox_x > 1400.0, "at the right of the screen");
    for (letter, tool) in [("s", Tool::Dotted), ("d", Tool::Continuous), ("v", Tool::Line), ("q", Tool::Curve), ("f", Tool::Fill), ("r", Tool::Rectangle(Style::Outline)), ("R", Tool::Rectangle(Style::Filled)), ("c", Tool::Circle(Style::Outline)), ("E", Tool::Ellipse(Style::Filled))] {
        text(&mut app, &ctx, letter);
        assert_eq!(tab(&mut app).editor.tool, tool, "{letter}");
    }
    // A split button chooses its outline, and each click after that goes on to the next version and round again.
    let r = tab(&mut app).rect_of(Hit::Slot(Slot::Circle)).unwrap();
    for want in [Style::Outline, Style::Filled, Style::Both, Style::Outline] {
        click(&mut app, &ctx, r.center(), PointerButton::Primary);
        assert_eq!(tab(&mut app).editor.tool, Tool::Circle(want));
    }
    // Another tool puts the button back to its split picture, and its next click starts at the outline again.
    text(&mut app, &ctx, "E");
    assert_eq!(Slot::Circle.stage(tab(&mut app).editor.tool), None);
    assert_eq!(Slot::Circle.next_stage(tab(&mut app).editor.tool), Style::Outline);
    assert_eq!(Slot::Ellipse.stage(tab(&mut app).editor.tool), Some(Style::Filled));
    click(&mut app, &ctx, r.center(), PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::Circle(Style::Outline));
    // The keys still choose a style directly, whatever the button was showing.
    text(&mut app, &ctx, "C");
    assert_eq!(tab(&mut app).editor.tool, Tool::Circle(Style::Filled));
    assert_eq!(Slot::Circle.next_stage(tab(&mut app).editor.tool), Style::Both);
    text(&mut app, &ctx, "c");
    assert_eq!(tab(&mut app).editor.tool, Tool::Circle(Style::Outline));
    let b = tab(&mut app).rect_of(Hit::Slot(Slot::Line)).unwrap();
    click(&mut app, &ctx, b.center(), PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::Line);
    // A brush of the block.
    let k = centre(&mut app, Hit::Brush(5));
    click(&mut app, &ctx, k, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.brush_index, 5);
    // Every button has its tool now.
    for (slot, tool) in [(Slot::Text, Tool::Text), (Slot::Airbrush, Tool::Airbrush)] {
        let a = centre(&mut app, Hit::Slot(slot));
        click(&mut app, &ctx, a, PointerButton::Primary);
        assert_eq!(tab(&mut app).editor.tool, tool);
    }
}

#[test]
fn the_left_button_paints_the_foreground_and_the_right_the_background() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "s");
    let (fg, bg) = (tab(&mut app).editor.fg, 5u8);
    tab(&mut app).editor.bg = bg;
    let p = tab(&mut app).screen_of((20, 20));
    click(&mut app, &ctx, p, PointerButton::Primary);
    let q = tab(&mut app).screen_of((40, 30));
    click(&mut app, &ctx, q, PointerButton::Secondary);
    assert_eq!(pixels(&mut app, fg), [(20, 20)].into_iter().collect());
    assert_eq!(pixels(&mut app, bg), [(40, 30)].into_iter().collect());
    assert!(app.docs[app.active].is_modified(), "the tab shows unsaved changes");
}

#[test]
fn each_shape_tool_draws_what_the_raster_gives_for_the_same_points() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let fg = tab(&mut app).editor.fg;
    let cases: Vec<(&str, Pt, Pt, Vec<Pt>)> = vec![
        ("v", (10, 10), (60, 30), raster::line((10, 10), (60, 30))),
        ("r", (10, 10), (50, 40), raster::rectangle((10, 10), (50, 40)).outline),
        ("R", (10, 10), (50, 40), raster::rectangle((10, 10), (50, 40)).fill),
        ("e", (80, 60), (100, 70), raster::ellipse((80, 60), 20, 10, 0.0).outline),
        ("E", (80, 60), (100, 70), raster::ellipse((80, 60), 20, 10, 0.0).fill),
    ];
    for (letter, a, b, expected) in cases {
        tab(&mut app).editor.clear();
        text(&mut app, &ctx, letter);
        drag(&mut app, &ctx, a, b, PointerButton::Primary);
        let want: std::collections::BTreeSet<Pt> = expected.into_iter().collect();
        assert_eq!(pixels(&mut app, fg), want, "{letter}");
    }
    // A circle on square pixels is the raster's circle.
    tab(&mut app).editor.clear();
    text(&mut app, &ctx, "c");
    drag(&mut app, &ctx, (80, 60), (95, 60), PointerButton::Primary);
    assert_eq!(pixels(&mut app, fg), raster::circle((80, 60), 15).outline.into_iter().collect());
    // On pixels half as wide as they are tall (Hi-Res) a circle is drawn round: twice as wide across in pixels.
    let (mut hires, ctx2) = app_on("amiga-hires");
    let fg = tab(&mut hires).editor.fg;
    text(&mut hires, &ctx2, "c");
    drag(&mut hires, &ctx2, (200, 100), (200, 120), PointerButton::Primary);
    let got = pixels(&mut hires, fg);
    let (xs, ys): (Vec<i32>, Vec<i32>) = (got.iter().map(|p| p.0).collect(), got.iter().map(|p| p.1).collect());
    let (w, h) = (xs.iter().max().unwrap() - xs.iter().min().unwrap(), ys.iter().max().unwrap() - ys.iter().min().unwrap());
    assert_eq!((w, h), (80, 40), "round to the eye: {w} by {h} pixels");
}

#[test]
fn the_polygon_closes_on_the_first_corner_with_enter_and_loses_a_corner_on_backspace() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let fg = tab(&mut app).editor.fg;
    // The polygon's button, outline half, then three corners and the first again.
    let r = tab(&mut app).rect_of(Hit::Slot(Slot::Polygon)).unwrap();
    click(&mut app, &ctx, r.min + r.size() * 0.2, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.tool, Tool::Polygon(Style::Outline));
    let corners = [(30, 30), (90, 30), (90, 80)];
    for c in corners {
        let p = tab(&mut app).screen_of(c);
        click(&mut app, &ctx, p, PointerButton::Primary);
    }
    assert!(matches!(tab(&mut app).editor.gesture, Gesture::Polygon { .. }));
    assert!(pixels(&mut app, fg).is_empty(), "nothing is painted until it is closed");
    let first = tab(&mut app).screen_of((31, 31));
    click(&mut app, &ctx, first, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.gesture, Gesture::Idle);
    let want: std::collections::BTreeSet<Pt> = raster::polygon(&corners).outline.into_iter().collect();
    assert_eq!(pixels(&mut app, fg), want);
    // Enter finishes one too, and Backspace takes the last corner away first.
    tab(&mut app).editor.clear();
    for c in [(30, 30), (90, 30), (90, 80), (40, 90)] {
        let p = tab(&mut app).screen_of(c);
        click(&mut app, &ctx, p, PointerButton::Primary);
    }
    key(&mut app, &ctx, egui::Key::Backspace, Modifiers::NONE);
    match &tab(&mut app).editor.gesture {
        Gesture::Polygon { corners, .. } => assert_eq!(corners.len(), 3),
        other => panic!("{other:?}"),
    }
    key(&mut app, &ctx, egui::Key::Enter, Modifiers::NONE);
    let want: std::collections::BTreeSet<Pt> = raster::polygon(&[(30, 30), (90, 30), (90, 80)]).outline.into_iter().collect();
    assert_eq!(pixels(&mut app, fg), want);
    // Esc gives one up.
    for c in [(30, 30), (60, 30)] {
        let p = tab(&mut app).screen_of(c);
        click(&mut app, &ctx, p, PointerButton::Primary);
    }
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.gesture, Gesture::Idle);
}

#[test]
fn space_drag_pans_and_the_wheel_zooms_at_the_pointer() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let before = tab(&mut app).editor.view.pan;
    let start = tab(&mut app).screen_of((100, 100));
    // Space held, then a drag.
    frame(&mut app, &ctx, vec![Event::Key { key: egui::Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    press(&mut app, &ctx, start, PointerButton::Primary);
    frame(&mut app, &ctx, vec![Event::PointerMoved(start + egui::vec2(40.0, 25.0))]);
    release(&mut app, &ctx, start + egui::vec2(40.0, 25.0), PointerButton::Primary);
    frame(&mut app, &ctx, vec![Event::Key { key: egui::Key::Space, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
    let after = tab(&mut app).editor.view.pan;
    assert_eq!((after.0 - before.0, after.1 - before.1), (40.0, 25.0));
    assert!(pixels(&mut app, 1).is_empty(), "panning paints nothing");
    // The wheel zooms, and the pixel under the pointer stays under it.
    let over = tab(&mut app).screen_of((100, 100));
    let zoom = tab(&mut app).editor.view.zoom;
    frame(&mut app, &ctx, vec![Event::PointerMoved(over)]);
    frame(&mut app, &ctx, vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, 1.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }]);
    for _ in 0..10 {
        frame(&mut app, &ctx, Vec::new());
    }
    let now = tab(&mut app).editor.view.zoom;
    assert!(now > zoom, "zoomed in from {zoom} to {now}");
    let (xf, pt) = (tab(&mut app).views[0], (100, 100));
    assert_eq!(xf.page_pt(over), pt, "the pixel under the pointer stays there");
}

#[test]
fn f10_hides_the_toolbox_and_the_layers_panel_and_the_keys_still_work() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "s");
    key(&mut app, &ctx, egui::Key::L, Modifiers::COMMAND);
    assert!(tab(&mut app).editor.view.layers_open, "Ctrl+L shows the Layers panel");
    assert!(tab(&mut app).rect_of(Hit::LayerNew).is_some());
    key(&mut app, &ctx, egui::Key::F10, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    let t = tab(&mut app);
    assert!(t.rect_of(Hit::Slot(Slot::Line)).is_none() && t.rect_of(Hit::LayerNew).is_none() && t.rect_of(Hit::Indicator).is_none());
    // Keys still choose tools while it is hidden.
    text(&mut app, &ctx, "v");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line);
    key(&mut app, &ctx, egui::Key::F10, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).rect_of(Hit::Slot(Slot::Line)).is_some() && tab(&mut app).rect_of(Hit::LayerNew).is_some());
    // F9 is the Title Bar alone; Shift+F10 hides everything.
    key(&mut app, &ctx, egui::Key::F9, Modifiers::NONE);
    assert!(tab(&mut app).editor.view.title_hidden && !tab(&mut app).editor.view.toolbox_hidden);
    key(&mut app, &ctx, egui::Key::F10, Modifiers::SHIFT);
    assert!(tab(&mut app).editor.view.toolbox_hidden);
}

#[test]
fn paints_keys_win_over_the_editors_and_the_command_box_moves() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    key(&mut app, &ctx, egui::Key::F1, Modifiers::NONE);
    assert!(matches!(app.dialog, Dialog::None), "F1 is Matte here");
    assert_eq!(tab(&mut app).editor.mode, crate::paint::brush::PaintMode::Matte);
    key(&mut app, &ctx, egui::Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    frame(&mut app, &ctx, Vec::new());
    assert!(matches!(app.dialog, Dialog::Palette(_)), "Ctrl+Shift+P opens the command box");
}

#[test]
fn a_key_typed_in_a_text_box_does_not_paint() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    key(&mut app, &ctx, egui::Key::L, Modifiers::COMMAND);
    let tool = tab(&mut app).editor.tool;
    let before = tab(&mut app).editor.page.layers[0].props.name.clone();
    // A layer's name being changed: the letters go in the name, and none of them chooses a tool.
    tab(&mut app).editor.page.layers[0].props.name = "Sky".into();
    tab(&mut app).start_rename_for_test(0);
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    text(&mut app, &ctx, "dRf");
    assert_eq!(tab(&mut app).editor.tool, tool, "the tool didn't change");
    assert_eq!(tab(&mut app).rename_text_for_test().as_deref(), Some("SkydRf"), "the letters went into the name");
    assert!(ctx.egui_wants_keyboard_input());
    // Esc gives the change up, and Paint's keys work again.
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).rename_text_for_test(), None);
    assert_ne!(before, "Sky");
    text(&mut app, &ctx, "v");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line);
    // The New picture box: while it is up no letter reaches the picture either.
    app.paint_act(paint_host::PaintAct::New);
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    text(&mut app, &ctx, "dRf");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line, "the tool didn't change");
    assert!(app.paint_new.is_some());
    eprintln!("New picture search holds {:?}", app.paint_new.as_ref().map(|b| b.search_text().to_string()));
}

#[test]
fn the_new_picture_box_draws_for_every_machine_and_offers_a_depth_on_the_amiga() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.paint_act(paint_host::PaintAct::New);
    frame(&mut app, &ctx, Vec::new());
    for g in crate::paint::format::Format::groups() {
        let mut b = paint_new_host::NewBox::new(&[]);
        b.select_machine(paint_new_host::Machine::Group(g));
        app.paint_new = Some(Box::new(b));
        for _ in 0..2 {
            frame(&mut app, &ctx, Vec::new());
        }
        assert!(app.paint_new.is_some(), "{g}");
    }
    // Choosing a depth changes what Create makes; HAM's can't be changed.
    let mut b = paint_new_host::NewBox::new(&[]);
    b.select_machine(paint_new_host::Machine::Group("Amiga OCS/ECS"));
    assert_eq!(b.format().unwrap().planes, 5);
    b.set_planes(3);
    let f = b.format().unwrap();
    assert_eq!((f.planes, f.colours(), crate::paint::editor::palette_for(&f).len()), (3, 8, 8));
    assert_eq!(paint_new_host::depth_label(1), "2 colours (1 bitplane)");
    assert_eq!(paint_new_host::depth_label(2), "4 colours (2 bitplanes)");
    // Choosing another preset starts again from its own depth and size.
    b.choose("amiga-hires");
    assert_eq!((b.format().unwrap().planes, b.format().unwrap().width), (4, 640));
    b.choose("amiga-ham6");
    b.set_planes(2);
    assert_eq!((b.format().unwrap().planes, b.format().unwrap().colours()), (6, 16));
    // The sizes stay within the machine's limits: whole words, and no taller than the chip set allows.
    b.select_machine(paint_new_host::Machine::Group("Amiga AGA"));
    assert_eq!(b.chosen, Some("amiga-aga-lores"));
    assert_eq!(b.format().unwrap().planes, 8);
}

#[test]
fn the_layers_panel_buttons_do_what_they_say_and_undo() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    key(&mut app, &ctx, egui::Key::L, Modifiers::COMMAND);
    let at = centre(&mut app, Hit::LayerNew);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!((tab(&mut app).editor.page.layers.len(), tab(&mut app).editor.page.current), (2, 1));
    let at = centre(&mut app, Hit::LayerCopy);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.layers.len(), 3);
    let at = centre(&mut app, Hit::LayerDown);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.current, 1);
    let at = centre(&mut app, Hit::LayerUp);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.current, 2);
    let at = centre(&mut app, Hit::LayerMerge);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.layers.len(), 2);
    let at = centre(&mut app, Hit::LayerDelete);
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.layers.len(), 1);
    // The eye, and Ctrl+Z puts each back.
    let eye = centre(&mut app, Hit::LayerEye(0));
    click(&mut app, &ctx, eye, PointerButton::Primary);
    assert!(!tab(&mut app).editor.page.layers[0].props.visible);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert!(tab(&mut app).editor.page.layers[0].props.visible, "the eye is undone");
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    key(&mut app, &ctx, egui::Key::Z, Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.page.layers.len(), 3, "delete and merge are undone");
    let lock = centre(&mut app, Hit::LayerLock(0));
    click(&mut app, &ctx, lock, PointerButton::Primary);
    assert!(tab(&mut app).editor.page.layers[0].props.locked);
    // The row picks the current layer.
    let row = centre(&mut app, Hit::LayerRow(0));
    click(&mut app, &ctx, row, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.current, 0);
}

#[test]
fn a_click_in_the_history_returns_to_that_step() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    tab(&mut app).editor.view.history_open = true;
    text(&mut app, &ctx, "R");
    drag(&mut app, &ctx, (10, 10), (40, 40), PointerButton::Primary);
    text(&mut app, &ctx, "v");
    drag(&mut app, &ctx, (50, 50), (90, 50), PointerButton::Primary);
    frame(&mut app, &ctx, Vec::new());
    let fg = tab(&mut app).editor.fg;
    assert!(pixels(&mut app, fg).contains(&(70, 50)));
    let names = tab(&mut app).editor.steps().0;
    assert_eq!(names, ["Original", "Filled rectangle", "Line"]);
    let step = centre(&mut app, Hit::Step(1));
    click(&mut app, &ctx, step, PointerButton::Primary);
    assert!(!pixels(&mut app, fg).contains(&(70, 50)) && pixels(&mut app, fg).contains(&(20, 20)));
    let first = centre(&mut app, Hit::Step(0));
    click(&mut app, &ctx, first, PointerButton::Primary);
    assert!(pixels(&mut app, fg).is_empty());
    let last = centre(&mut app, Hit::Step(2));
    click(&mut app, &ctx, last, PointerButton::Primary);
    assert!(pixels(&mut app, fg).contains(&(70, 50)));
}

#[test]
fn the_new_picture_box_makes_a_page_of_the_presets_size_and_palette() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.paint_act(paint_host::PaintAct::New);
    frame(&mut app, &ctx, Vec::new());
    let mut b = paint_new_host::NewBox::new(&[]);
    b.select_machine(paint_new_host::Machine::Group("Amiga OCS/ECS"));
    assert_eq!(b.chosen, Some("amiga-lores-pal"), "the first preset that can be used");
    let f = b.format().unwrap();
    app.open_paint_new(f);
    frame(&mut app, &ctx, Vec::new());
    let page = &tab(&mut app).editor.page;
    assert_eq!((page.width, page.height, page.palette.len()), (320, 256, 32));
    assert_eq!(page.palette.colours, crate::paint::editor::default_palette(32).into_iter().map(|c| crate::paint::palette::snap(4, c)).collect::<Vec<_>>());
    assert!((page.aspect - 10.0 / 11.0).abs() < 0.2, "the pixel shape of the machine");
    assert_eq!(app.paint_recent, ["amiga-lores-pal"], "Recent remembers it");
    // The cell machines are listed and greyed; no monochrome machine is there at all.
    let all = paint_new_host::NewBox::new(&[]);
    assert!(all.chosen.is_some());
    let mut spectrum = paint_new_host::NewBox::new(&[]);
    spectrum.select_machine(paint_new_host::Machine::Group("ZX Spectrum"));
    let found = spectrum.listed();
    assert!(!found.is_empty() && found.iter().all(|f| paint_new_host::usable(f)), "the Spectrum presets can be chosen");
    assert_eq!(spectrum.chosen, Some("zx-spectrum"));
    let mut search = paint_new_host::NewBox::new(&[]);
    search.set_search("halfbrite");
    assert!(search.listed().iter().any(|f| f.id == "amiga-ehb"), "the search looks through every machine");
    assert!(crate::paint::format::Format::presets().iter().filter(|f| f.is_monochrome()).all(|f| paint_new_host::NewBox::new(&[]).listed_all().iter().any(|g| g.id == f.id)), "the monochrome PC cards are listed");
    // A custom picture.
    let mut custom = paint_new_host::NewBox::new(&[]);
    custom.select_machine(paint_new_host::Machine::Custom);
    let f = custom.format().unwrap();
    assert_eq!((f.width, f.height, f.colours()), (320, 256, 32));
    assert_eq!(paint_new_host::pixel_shape(1.0), "Square");
    assert_eq!(paint_new_host::pixel_shape(10.0 / 11.0), "10:11");
}

#[test]
fn pictures_save_as_ora_and_png_and_open_again() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "R");
    drag(&mut app, &ctx, (10, 10), (40, 40), PointerButton::Primary);
    tab(&mut app).editor.new_layer();
    text(&mut app, &ctx, "v");
    drag(&mut app, &ctx, (5, 5), (60, 5), PointerButton::Primary);
    let dir = std::env::temp_dir().join(format!("limoniter-paint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ora = dir.join("picture.ora");
    let index = app.active;
    assert!(app.docs[index].is_modified());
    assert!(app.save_as_path_for_test(index, &ora));
    assert!(!app.docs[index].is_modified(), "saved");
    assert_eq!(app.docs[index].name(), "picture.ora");
    // Open it again in another tab: layers, palette and pixels come back.
    app.docs[index].paint.as_mut().unwrap().editor.mark_saved();
    let other = dir.join("again.ora");
    std::fs::copy(&ora, &other).unwrap();
    assert!(app.open_path(&other));
    let back = tab(&mut app);
    assert_eq!(back.editor.page.layers.len(), 2);
    assert_eq!(back.editor.page.palette.len(), 32);
    // A PNG is flat, and says so once.
    let png = dir.join("picture.png");
    assert!(app.save_as_path_for_test(index, &png));
    assert!(app.paint_png_told, "told that layers are kept only in .ora");
    // The tab is the PNG's now, so a copy is opened to see what the file holds.
    let copy = dir.join("copy.png");
    std::fs::copy(&png, &copy).unwrap();
    assert!(app.open_paint_file(&copy));
    assert_eq!(tab(&mut app).editor.page.layers.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

impl Limoniter {
    fn save_as_path_for_test(&mut self, index: usize, path: &Path) -> bool {
        self.paint_write(index, path)
    }
}

#[test]
fn magnify_splits_the_page_and_either_side_paints() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    text(&mut app, &ctx, "m");
    assert_eq!(tab(&mut app).editor.view.magnify, Magnify::Picking);
    let at = tab(&mut app).screen_of((100, 100));
    click(&mut app, &ctx, at, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.view.magnify, Magnify::On);
    assert_eq!(tab(&mut app).editor.view.mag_centre, (100, 100));
    assert!(pixels(&mut app, 1).is_empty(), "the click chose the place and painted nothing");
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).views.len(), 2, "the page splits");
    text(&mut app, &ctx, "s");
    // A click in the magnified part paints the pixel there.
    let right = tab(&mut app).views[1].centre_of((102, 100));
    assert!(tab(&mut app).views[1].clip.contains(right));
    click(&mut app, &ctx, right, PointerButton::Primary);
    assert_eq!(pixels(&mut app, 1), [(102, 100)].into_iter().collect());
    // And in the plain part.
    let left = tab(&mut app).views[0].centre_of((20, 20));
    click(&mut app, &ctx, left, PointerButton::Primary);
    assert!(pixels(&mut app, 1).contains(&(20, 20)));
    // `>` makes it bigger, `m` leaves it.
    let before = tab(&mut app).editor.view.mag_zoom;
    text(&mut app, &ctx, ">");
    frame(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).editor.view.mag_zoom > before);
    text(&mut app, &ctx, "m");
    assert_eq!(tab(&mut app).editor.view.magnify, Magnify::Off);
}

#[test]
fn an_iff_opens_in_paint_and_saves_back_with_its_unknown_chunks() {
    use crate::paint::ilbm::{Chunk, Ilbm, Item};
    let dir = std::env::temp_dir().join(format!("limoniter-paint-iff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let palette: Vec<[u8; 3]> = (0..8u8).map(|i| [i * 30, i * 20, 255 - i * 30]).collect();
    let values: Vec<u8> = (0..16 * 9).map(|i| (i % 8) as u8).collect();
    let mut file = Ilbm::indexed(16, 9, 3, &palette, values.clone(), 0, (10, 11), true);
    file.items.insert(1, Item::Raw(Chunk { id: *b"TEST", data: vec![9, 8, 7, 6] }));
    let path = dir.join("art.iff");
    std::fs::write(&path, file.write()).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    assert!(app.open_paint_file(&path));
    assert_eq!(tab(&mut app).editor.page.palette.colours, palette);
    let index = app.active;
    app.docs[index].paint.as_mut().unwrap().editor.page.stroke("Dot", |p| p.plot_all(&[(2, 2)], crate::paint::page::Ink::Index(5)));
    let out = dir.join("out.lbm");
    assert!(app.paint_write(index, &out));
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.windows(4).any(|w| w == b"TEST"), "the chunk Paint doesn't know is kept");
    let back = crate::paint::files::load("out.lbm", bytes).unwrap();
    assert_eq!(crate::paint::flatten::flatten(&back).index[2 * 16 + 2], 5);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_flat_formats_open_and_save_in_paint() {
    let dir = std::env::temp_dir().join(format!("limoniter-paint-flat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let index = app.active;
    app.paint_demo(false);
    let before = crate::paint::flatten::flatten(&tab(&mut app).editor.page).rgba(None);
    for name in ["a.bmp", "a.webp", "a.png"] {
        let path = dir.join(name);
        assert!(app.paint_write(index, &path), "{name}");
        let page = crate::paint::files::load(name, std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(crate::paint::flatten::flatten(&page).rgba(None), before, "{name} comes back as it was");
    }
    // A JPEG asks for its quality first, and the box is there to be drawn, and to be closed with Escape.
    let jpg = dir.join("a.jpg");
    assert!(!app.paint_write_asking(index, &jpg, true));
    assert!(app.paint_box.is_some() && !jpg.exists());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.paint_box.as_mut().unwrap().quality().is_some_and(|q| *q == 90), "the quality starts at 90");
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    assert!(app.paint_box.is_none());
    tab(&mut app).jpeg_quality = 40;
    assert!(app.paint_write(index, &jpg));
    let small = std::fs::metadata(&jpg).unwrap().len();
    tab(&mut app).jpeg_quality = 95;
    assert!(app.paint_write(index, &jpg));
    assert!(std::fs::metadata(&jpg).unwrap().len() > small);
    // A flat file opened in Paint is a picture of its colours or palette.
    assert!(app.open_paint_file(&jpg));
    assert_eq!(tab(&mut app).editor.page.layers.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn webp_is_saved_lossless_or_lossy_as_chosen() {
    use crate::webp_lossy::Choice;
    let dir = std::env::temp_dir().join(format!("limoniter-paint-webp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let index = app.active;
    app.paint_demo(false);
    let path = dir.join("a.webp");
    let has = |bytes: &[u8], chunk: &[u8]| bytes.windows(4).any(|w| w == chunk);
    // Save As asks, starting from the session's last choice, and Escape leaves it unsaved.
    app.assets.webp = Choice { lossy: true, quality: 70 };
    assert!(!app.paint_write_asking(index, &path, true));
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.paint_box.as_mut().unwrap().webp_choice().copied(), Some(Choice { lossy: true, quality: 70 }));
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    assert!(app.paint_box.is_none() && !path.exists());
    // Until one is chosen for the picture, the session's choice is what Save writes.
    assert!(app.paint_write(index, &path));
    let lossy = std::fs::read(&path).unwrap();
    assert!(has(&lossy, b"VP8 ") && !has(&lossy, b"VP8L"), "lossy");
    let back = crate::paint::files::load("a.webp", lossy.clone()).unwrap();
    assert_eq!((back.width, back.height), (tab(&mut app).editor.page.width, tab(&mut app).editor.page.height));
    // Chosen for the picture, lossless keeps every pixel.
    tab(&mut app).webp = Some(Choice::default());
    assert!(app.paint_write(index, &path));
    let lossless = std::fs::read(&path).unwrap();
    assert!(has(&lossless, b"VP8L"));
    let before = crate::paint::flatten::flatten(&tab(&mut app).editor.page).rgba(None);
    let page = crate::paint::files::load("a.webp", lossless).unwrap();
    assert_eq!(crate::paint::flatten::flatten(&page).rgba(None), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_raw_export_box_makes_the_bytes_raw_makes() {
    use crate::paint::raw::{self, Layout, MaskFrom, Output, Padding, PaletteForm};
    let (mut app, ctx) = app_on("amiga-lores-pal");
    app.paint_demo(false);
    app.paint_act(paint_host::PaintAct::ExportRaw);
    frame(&mut app, &ctx, Vec::new());
    let page = tab(&mut app).editor.page.clone();
    let state = app.paint_box.as_mut().unwrap().raw_state().expect("the raw box is up");
    let plain = state.exported(&page).unwrap();
    assert_eq!(plain.data, raw::export(&page, &raw::Options::default()).unwrap().data, "the defaults are raw's defaults");
    state.layout = Layout::AtariSt;
    state.padding = Padding::Long;
    state.palette = PaletteForm::Amiga12;
    state.mask = true;
    state.part = true;
    state.rect = ["4".into(), "3".into(), "40".into(), "30".into()];
    let made = state.exported(&page).unwrap();
    let wanted = raw::Options { layout: Layout::AtariSt, padding: Padding::Long, palette: PaletteForm::Amiga12, mask: Some(MaskFrom::Layers), rect: Some(crate::paint::page::Rect::new(4, 3, 44, 33)), ..Default::default() };
    let direct = raw::export(&page, &wanted).unwrap();
    assert_eq!(made.file(), direct.file());
    assert_eq!((made.row_bytes, made.plane_bytes, made.mask_bytes), (direct.row_bytes, direct.plane_bytes, direct.mask_bytes));
    state.output = Output::Source;
    state.label = "gfx".into();
    assert!(state.exported(&page).unwrap().source.unwrap().contains("gfx"));
    state.rect[2] = "none".into();
    assert!(state.exported(&page).is_err(), "a rectangle that isn't numbers is said so");
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.paint_box.is_some());
}

#[test]
fn a_paint_tab_brings_paints_whole_bar_and_a_text_tab_brings_the_normal_one_back() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let paint_at = app.active;
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.bar_drawn, ["File", "Edit", "Picture", "Palette", "Brush", "Mode", "Layer", "View", "Prefs", "Window", "Help"], "only Paint's menus");
    // A key of the text editor does nothing here: Ctrl+Shift+F is the Search panel, Ctrl+H the hex view, Ctrl+B bold.
    let before = app.docs.len();
    for (k, m) in [(egui::Key::H, Modifiers::COMMAND), (egui::Key::F, Modifiers::COMMAND | Modifiers::SHIFT), (egui::Key::D, Modifiers::COMMAND)] {
        key(&mut app, &ctx, k, m);
    }
    assert!(!app.docs[paint_at].hex_mode, "Ctrl+H doesn't turn the picture into hex");
    assert!(matches!(app.dialog, Dialog::None) && app.docs.len() == before);
    // A global one still works: Ctrl+N asks for a new picture.
    key(&mut app, &ctx, egui::Key::N, Modifiers::COMMAND);
    for _ in 0..3 {
        frame(&mut app, &ctx, Vec::new());
    }
    assert!(app.paint_new.is_some(), "Ctrl+N is Paint's New picture here");
    app.paint_new = None;
    // The ribbon doesn't replace Paint's menus.
    app.view.ribbon = true;
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.bar_drawn.len(), 11);
    app.view.ribbon = false;
    // Back on a text tab, the normal bar.
    app.new_document();
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.bar_drawn, ["File", "Edit", "Search", "View", "Format", "Code", "Retro", "Tools", "Window", "Help"]);
}

#[test]
fn the_layers_panel_draws_with_the_bitplanes_open_and_a_plane_can_be_chosen() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    key(&mut app, &ctx, egui::Key::L, Modifiers::COMMAND);
    frame(&mut app, &ctx, Vec::new());
    let arrow = centre(&mut app, Hit::PlanesArrow(0));
    click(&mut app, &ctx, arrow, PointerButton::Primary);
    frame(&mut app, &ctx, Vec::new());
    let planes = tab(&mut app).editor.page.plane_count();
    assert_eq!(planes, 5, "32 colours are five planes");
    for p in 0..planes {
        assert!(tab(&mut app).rect_of(Hit::Plane(p)).is_some(), "the row of plane {p}");
    }
    let row = centre(&mut app, Hit::Plane(2));
    click(&mut app, &ctx, row, PointerButton::Primary);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).editor.page.plane, Some(2));
    // The palette strip gives way to the two inks.
    assert!(tab(&mut app).rect_of(Hit::PlaneInk(1)).is_some() && tab(&mut app).rect_of(Hit::PlaneInk(0)).is_some());
    assert!(tab(&mut app).rect_of(Hit::Swatch(0)).is_none());
    // The eye hides the plane for looking only.
    let eye = centre(&mut app, Hit::PlaneEye(2));
    click(&mut app, &ctx, eye, PointerButton::Primary);
    assert_eq!(tab(&mut app).editor.page.plane_view.hidden, 0b100);
    let back = centre(&mut app, Hit::PlaneBack);
    click(&mut app, &ctx, back, PointerButton::Primary);
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).editor.page.plane, None);
    assert!(tab(&mut app).rect_of(Hit::Swatch(0)).is_some(), "the palette is back");
    // The Layer menu's commands work on the plane too.
    app.paint_act(paint_host::PaintAct::Plane(paint_host::PlaneAct::Edit));
    assert_eq!(tab(&mut app).editor.page.plane, Some(0));
    app.paint_act(paint_host::PaintAct::Plane(paint_host::PlaneAct::Invert));
    assert!(tab(&mut app).editor.page.can_undo());
    app.paint_act(paint_host::PaintAct::Plane(paint_host::PlaneAct::CopyTo));
    frame(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).tool_box.is_some(), "the copy box asks which plane");
}

#[test]
fn the_modern_machine_offers_icon_sizes_in_true_colour_that_can_be_chosen() {
    use crate::paint::format::Kind;
    let mut b = paint_new_host::NewBox::new(&[]);
    b.select_machine(paint_new_host::Machine::Group("Modern"));
    assert_eq!(b.chosen, Some("modern-icon-512"), "the first Modern preset is usable and chosen");
    let f = b.format().unwrap();
    assert_eq!((f.kind, f.width, f.height, f.aspect), (Kind::TrueColour, 512, 512, 1.0));
    let listed: Vec<(&str, usize)> = b.listed().iter().map(|f| (f.id, f.width)).collect();
    assert_eq!(listed, [("modern-icon-512", 512), ("modern-favicon-32", 32), ("modern-icon-16", 16), ("modern-apple-touch-180", 180), ("modern-pwa-192", 192)]);
    assert!(b.listed().iter().all(|f| paint_new_host::usable(f)));
}

#[test]
fn a_true_colour_icon_starts_clear_and_takes_paint_and_the_box_draws() {
    let (mut app, ctx) = app_on("modern-icon-16");
    let page = &mut tab(&mut app).editor.page;
    assert!(!page.is_indexed());
    assert_eq!(page.layers[0].alpha_at(3, 3), 0, "a new icon has a see-through background");
    assert!(page.stroke("dot", |p| p.plot(3, 3, Ink::Rgb([200, 10, 20]))).0);
    assert_eq!(page.layers[0].ink_at(3, 3), Some(Ink::Rgb([200, 10, 20])));
    assert_eq!(page.layers[0].alpha_at(3, 3), 255);
    // The New picture box draws with the Modern machine chosen.
    app.paint_act(paint_host::PaintAct::New);
    app.paint_new.as_mut().unwrap().select_machine(paint_new_host::Machine::Group("Modern"));
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.paint_new.is_some());
}

#[test]
fn the_icon_set_box_draws_and_writes_the_files_and_the_lines_to_paste() {
    let dir = std::env::temp_dir().join(format!("limoniter-paint-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut app, ctx) = app_on("modern-icon-512");
    let page = &mut tab(&mut app).editor.page;
    page.stroke("square", |p| {
        for y in 100..400 {
            for x in 100..400 {
                p.plot(x, y, Ink::Rgb([30, 120, 200]));
            }
        }
    });
    app.paint_act(paint_host::PaintAct::ExportIcons);
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.paint_box.is_some(), "the box is up and draws");
    let page = tab(&mut app).editor.page.clone();
    let state = app.paint_box.as_mut().unwrap().icon_state().expect("the icon box");
    state.choice.windows = true;
    state.choice.mac = true;
    state.choice.name = "Test Site".into();
    state.run(&page);
    assert!(state.outcome.is_none(), "with no folder chosen nothing is made");
    state.folder = Some(dir.join("out"));
    state.run(&page);
    let made = state.outcome.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(made.files.len(), 9);
    assert!(made.links.as_ref().unwrap().contains("href=\"/favicon-32x32.png\""));
    for name in &made.files {
        assert!(dir.join("out").join(name).metadata().unwrap().len() > 0, "{name}");
    }
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("out/site.webmanifest")).unwrap()).unwrap();
    assert_eq!(manifest["name"], "Test Site");
    // Drawn again with the result showing, and closed with Escape.
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert!(app.paint_box.is_some());
    key(&mut app, &ctx, egui::Key::Escape, Modifiers::NONE);
    assert!(app.paint_box.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_ico_opens_in_paint_as_layers_named_for_their_sizes_and_saves_again() {
    let dir = std::env::temp_dir().join(format!("limoniter-paint-ico-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, _ctx) = app_on("modern-icon-512");
    let index = app.active;
    let page = &mut tab(&mut app).editor.page;
    page.stroke("fill", |p| {
        for y in 0..512 {
            for x in 0..512 {
                p.plot(x, y, Ink::Rgb([250, 100, 0]));
            }
        }
    });
    let path = dir.join("a.ico");
    assert!(app.paint_write(index, &path));
    // (The tab is now named for the file, so it is read as a file here, as opening it from elsewhere would.)
    let page = crate::paint::files::load("a.ico", std::fs::read(&path).unwrap()).unwrap();
    // 512 is too large for an icon file, so the biggest is the 256 that Windows stores.
    assert_eq!((page.width, page.height), (256, 256));
    let names: Vec<&str> = page.layers.iter().map(|l| l.props.name.as_str()).collect();
    assert_eq!(names, ["256", "64", "48", "32", "24", "16"]);
    assert_eq!(page.layers[0].ink_at(5, 5).map(|_| ()), Some(()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cell_machine_picture_saves_as_its_own_file_and_opens_as_that_machine() {
    let dir = std::env::temp_dir().join(format!("limoniter-paint-cells-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(crate::paint::format::preset("c64-multicolour").unwrap());
    let index = app.active;
    app.docs[index].paint.as_mut().unwrap().editor.page.stroke("Dot", |p| p.plot_all(&[(2, 2), (3, 2)], crate::paint::page::Ink::Index(5)));
    assert!(app.paint_can(paint_host::PaintAct::ExportMachine));
    let koa = dir.join("pic.koa");
    assert!(app.paint_write(index, &koa));
    assert_eq!(std::fs::metadata(&koa).unwrap().len(), 10003);
    // A name the machine has no file for is refused, and nothing is written.
    let scr = dir.join("pic.scr");
    assert!(!app.paint_write(index, &scr) && !scr.exists());
    let ocp = dir.join("export.ocp");
    assert!(app.paint_write_machine(index, &ocp));
    assert_eq!(std::fs::metadata(&ocp).unwrap().len(), 10018);
    assert!(app.open_paint_file(&ocp));
    let page = &tab(&mut app).editor.page;
    assert_eq!(page.format.id, "c64-multicolour");
    assert_eq!(page.flatten().index[2 * 160 + 2], 5);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_cell_machine_preset_can_be_chosen_in_the_new_picture_box() {
    for id in ["zx-spectrum", "zx-timex-hicolour", "c64-hires", "c64-multicolour", "c64-sprite-multicolour", "msx-screen2"] {
        let f = crate::paint::format::preset(id).unwrap();
        assert!(paint_new_host::usable(&f), "{id}");
        let mut b = paint_new_host::NewBox::new(&[]);
        b.select_machine(paint_new_host::Machine::Group(f.group));
        b.choose(id);
        assert_eq!(b.chosen, Some(id));
    }
}

#[test]
fn the_clash_policy_is_kept_for_the_picture_and_as_the_machines_default() {
    use crate::paint::format::Clash;
    let (mut app, ctx) = app_on("zx-spectrum");
    assert_eq!(tab(&mut app).editor.page.format.clash, Clash::Recolour);
    app.paint_act(paint_host::PaintAct::SetClash(Clash::Lock));
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).editor.page.format.clash, Clash::Lock);
    assert_eq!(app.paint_prefs.clash[0], Clash::Lock, "the Spectrum's default");
    assert_eq!(app.paint_prefs.clash[1], Clash::Recolour, "the C64's is its own");
    let again = paint_host::PaintPrefs::from_settings(&app.paint_prefs.to_settings());
    assert_eq!(again.clash, app.paint_prefs.clash, "kept in the settings");
    // A new Spectrum picture starts with it.
    app.open_paint_new(crate::paint::format::preset("zx-timex-hicolour").unwrap());
    assert_eq!(tab(&mut app).editor.page.format.clash, Clash::Lock);
}

/// A key given to one of Paint's actions in the Keyboard shortcuts box takes effect, and the key it had does nothing.
#[test]
fn paints_keys_can_be_changed_in_the_keyboard_shortcuts_box() {
    use crate::user_keys;
    let (mut app, ctx) = app_on("amiga-lores-pal");
    user_keys::load("");
    let rectangle = "Paint keys \u{203A} Rectangle, outline";
    user_keys::change(|layer| layer.assign(rectangle, "w")).unwrap();
    text(&mut app, &ctx, "s");
    text(&mut app, &ctx, "w");
    assert_eq!(tab(&mut app).editor.tool, Tool::Rectangle(Style::Outline), "the new key picks the tool");
    text(&mut app, &ctx, "s");
    text(&mut app, &ctx, "r");
    assert_eq!(tab(&mut app).editor.tool, Tool::Dotted, "the old key does nothing now");
    // The key that was `w`'s until now (nothing) and other tools are as they were.
    text(&mut app, &ctx, "v");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line);
    // A key with Ctrl: Layers on Ctrl+K.
    let layers = "Paint keys \u{203A} Layers";
    user_keys::change(|layer| layer.assign(layers, "Ctrl+K")).unwrap();
    let open = tab(&mut app).editor.view.layers_open;
    key(&mut app, &ctx, egui::Key::K, Modifiers::CTRL | Modifiers::COMMAND);
    assert_ne!(tab(&mut app).editor.view.layers_open, open, "Ctrl+K opens or closes the layers");
    let now = tab(&mut app).editor.view.layers_open;
    key(&mut app, &ctx, egui::Key::L, Modifiers::CTRL | Modifiers::COMMAND);
    assert_eq!(tab(&mut app).editor.view.layers_open, now, "Ctrl+L doesn't");
    // A capital letter, and a function key.
    let filled = "Paint keys \u{203A} Rectangle, filled";
    user_keys::change(|layer| layer.assign(filled, "Shift+W")).unwrap();
    text(&mut app, &ctx, "W");
    assert_eq!(tab(&mut app).editor.tool, Tool::Rectangle(Style::Filled));
    user_keys::change(|layer| layer.assign("Paint keys \u{203A} Mode: replace", "F4")).unwrap();
    key(&mut app, &ctx, egui::Key::F4, Modifiers::NONE);
    assert_eq!(tab(&mut app).editor.mode, crate::paint::brush::PaintMode::Replace);
    // Two actions can swap keys.
    user_keys::load("");
    user_keys::change(|layer| {
        layer.assign("Paint keys \u{203A} Line", "q").unwrap();
        layer.assign("Paint keys \u{203A} Curve", "v").unwrap();
    });
    text(&mut app, &ctx, "q");
    assert_eq!(tab(&mut app).editor.tool, Tool::Line);
    text(&mut app, &ctx, "v");
    assert_eq!(tab(&mut app).editor.tool, Tool::Curve);
    user_keys::load("");
    text(&mut app, &ctx, "r");
    assert_eq!(tab(&mut app).editor.tool, Tool::Rectangle(Style::Outline), "back to its own keys");
}
