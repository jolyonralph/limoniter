//! A cell machine's picture in the window: the Mode and View menus' ticks follow the Paint cell colours tool and the
//! views, choosing the tool again puts it down, the Layers panel's eyes are the same switches, and normalising says
//! how many cells changed.

use super::paint_host::PaintAct;
use super::paint_screen::Hit;
use super::*;
use crate::paint::editor::Tool;
use egui::{Event, Pos2};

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

/// A click at the middle of what the screen drew for `hit`.
fn click(app: &mut Limoniter, ctx: &Context, hit: Hit) {
    let rect = tab(app).hits.iter().find(|(h, _)| *h == hit).map(|(_, r)| *r).expect("drawn");
    let p = rect.center();
    frame(app, ctx, vec![Event::PointerMoved(p)]);
    frame(app, ctx, vec![Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
    frame(app, ctx, vec![Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
}

#[test]
fn the_cell_tool_is_ticked_while_in_hand_and_choosing_it_again_puts_it_down() {
    let (mut app, ctx) = app_on("zx-spectrum");
    tab(&mut app).editor.select_tool(Tool::Fill);
    assert_eq!(app.paint_ticked(PaintAct::CellTool), Some(false));
    app.paint_act(PaintAct::CellTool);
    assert_eq!(app.paint_ticked(PaintAct::CellTool), Some(true));
    assert_eq!(tab(&mut app).editor.tool, Tool::CellColours);
    app.paint_act(PaintAct::CellTool);
    assert_eq!(tab(&mut app).editor.tool, Tool::Fill, "back to the tool used before");
    assert_eq!(app.paint_ticked(PaintAct::CellTool), Some(false));
    // Picking any other tool puts it down too.
    app.paint_act(PaintAct::CellTool);
    tab(&mut app).editor.select_tool(Tool::Line);
    assert_eq!(app.paint_ticked(PaintAct::CellTool), Some(false));
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn the_views_ticks_and_the_layers_panels_eyes_are_the_same_switches() {
    let (mut app, ctx) = app_on("zx-spectrum");
    tab(&mut app).editor.view.layers_open = true;
    frame(&mut app, &ctx, Vec::new());
    frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.paint_ticked(PaintAct::CellColours), Some(true));
    assert_eq!(app.paint_ticked(PaintAct::AttrsOnly), Some(false));
    assert_eq!(app.paint_ticked(PaintAct::CellGrid), Some(false));
    click(&mut app, &ctx, Hit::CellColoursEye);
    assert!(tab(&mut app).editor.page.colours_hidden, "the eye hid the colours");
    assert_eq!(app.paint_ticked(PaintAct::CellColours), Some(false));
    app.paint_act(PaintAct::AttrsOnly);
    assert_eq!(app.paint_ticked(PaintAct::AttrsOnly), Some(true));
    assert_eq!(app.paint_ticked(PaintAct::CellColours), Some(true), "hiding the bitmap shows the colours");
    frame(&mut app, &ctx, Vec::new());
    click(&mut app, &ctx, Hit::BitmapEye);
    assert!(!tab(&mut app).editor.page.attrs_only);
    app.paint_act(PaintAct::CellGrid);
    assert_eq!(app.paint_ticked(PaintAct::CellGrid), Some(true));
    // A picture without cells has none of these.
    app.open_paint_new(crate::paint::format::preset("amiga-ocs-lores").unwrap_or_else(|| crate::paint::format::Format::custom(320, 256, 32)));
    assert!(!app.paint_can(PaintAct::CellColours) && !app.paint_can(PaintAct::NormaliseCells));
}

#[test]
fn normalising_says_how_many_cells_changed() {
    let (mut app, ctx) = app_on("zx-spectrum");
    let e = &mut tab(&mut app).editor;
    e.page.stroke("block", |p| p.plot_all(&crate::paint::raster::rectangle((0, 0), (15, 7)).fill, crate::paint::page::Ink::Index(7)));
    e.page.stroke("block", |p| p.plot_all(&crate::paint::raster::rectangle((0, 0), (1, 7)).fill, crate::paint::page::Ink::Index(2)));
    app.paint_act(PaintAct::NormaliseCells);
    match &app.dialog {
        Dialog::Message { body, .. } => assert!(body.starts_with('2'), "{body}"),
        _ => panic!("a note says what was done"),
    }
    app.dialog = Dialog::None;
    app.paint_act(PaintAct::NormaliseCells);
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("already")));
    frame(&mut app, &ctx, Vec::new());
}

#[test]
fn the_invert_and_swap_commands_work_on_the_cells_selected_or_the_whole_screen() {
    let (mut app, _ctx) = app_on("zx-spectrum");
    assert!(app.paint_can(PaintAct::InvertCells), "nothing selected: the whole screen");
    tab(&mut app).editor.selection = Some(crate::paint::select::Selection::rectangle(256, 192, (0, 0), (9, 9)));
    assert!(app.paint_can(PaintAct::InvertCells) && app.paint_can(PaintAct::SwapCells));
    let (mut app, _ctx) = app_on("c64-multicolour");
    tab(&mut app).editor.selection = Some(crate::paint::select::Selection::rectangle(160, 200, (0, 0), (9, 9)));
    assert!(app.paint_can(PaintAct::InvertCells) && !app.paint_can(PaintAct::SwapCells), "multicolour's background can't be swapped");
}
