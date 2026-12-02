//! The Picture menu's Crop, Resize and Canvas size in the window: the boxes, the one-step crops, undo.

use super::paint_host::PaintAct;
use super::*;
use crate::paint::page::{Ink, Page, Rect};
use crate::paint::select::Selection;

fn app_on(id: &str) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    app
}

fn page(app: &mut Limoniter) -> &mut Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

fn run_box(app: &mut Limoniter, ctx: &Context) {
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |ui| app.paint_resize_window(ui.ctx())).textures_delta.clear();
    }
}

#[test]
fn crop_to_selection_is_one_undo_step() {
    let mut app = app_on("modern-icon-16");
    let at = app.active;
    {
        let e = &mut app.docs[at].paint.as_deref_mut().unwrap().editor;
        e.selection = Some(Selection::rectangle(16, 16, (2, 2), (9, 5)));
    }
    app.paint_act(PaintAct::CropSelection);
    assert_eq!((page(&mut app).width, page(&mut app).height), (8, 4));
    assert!(app.docs[at].paint.as_deref().unwrap().editor.selection.is_none());
    app.docs[at].paint.as_deref_mut().unwrap().editor.undo();
    assert_eq!((page(&mut app).width, page(&mut app).height), (16, 16));
}

#[test]
fn crop_to_the_picture_trims_and_a_fixed_machine_is_refused() {
    let mut app = app_on("amiga-lores-pal");
    page(&mut app).stroke("dot", |p| {
        p.plot(10, 12, Ink::Index(3));
        p.plot(20, 30, Ink::Index(3));
    });
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap().editor.bg = 0;
    app.paint_act(PaintAct::CropPicture);
    // Widths go in steps of 16.
    assert_eq!((page(&mut app).width, page(&mut app).height), (16, 19));
    let mut app = app_on("zx-spectrum");
    app.paint_act(PaintAct::CropPicture);
    assert_eq!((page(&mut app).width, page(&mut app).height), (256, 192));
    assert!(matches!(app.dialog, Dialog::Message { .. }), "the refusal is said");
}

#[test]
fn the_resize_and_canvas_boxes_draw_and_apply() {
    let mut app = app_on("modern-icon-16");
    let ctx = Context::default();
    app.paint_act(PaintAct::Resize);
    run_box(&mut app, &ctx);
    let mut b = app.paint_resize.take().expect("the box is open");
    b.set_size(32, 32);
    app.paint_resize = Some(b);
    run_box(&mut app, &ctx);
    let b = app.paint_resize.take().unwrap();
    app.apply_paint_resize(&b);
    assert_eq!((page(&mut app).width, page(&mut app).height), (32, 32));
    app.paint_act(PaintAct::CanvasSize);
    run_box(&mut app, &ctx);
    let mut b = app.paint_resize.take().expect("the box is open");
    b.set_size(40, 36);
    app.apply_paint_resize(&b);
    assert_eq!((page(&mut app).width, page(&mut app).height), (40, 36));
    let names = page(&mut app).undo_names().join(",");
    assert!(names.contains("Canvas size") && names.contains("Resize"), "{names}");
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap().editor.undo();
    assert_eq!((page(&mut app).width, page(&mut app).height), (32, 32));
    let _ = Rect::empty();
}
