//! Layer masks and the new selection commands in the window: the menus' commands, what they are offered for, the
//! mask's tint and the arrow keys' steps.

use super::paint_host::PaintAct;
use super::paint_masksel_host::{self, MaskAct, SelectAct};
use super::*;
use crate::paint::page::{Ink, MaskStart, Page, Rect as PRect};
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

#[test]
fn the_layer_menus_mask_commands_are_offered_when_they_make_sense() {
    let mut app = app_on("modern-icon-16");
    let can = |app: &Limoniter, a: MaskAct| app.paint_can(PaintAct::Mask(a));
    assert!(can(&app, MaskAct::Add(MaskStart::HideAll)));
    assert!(!can(&app, MaskAct::Apply) && !can(&app, MaskAct::Delete) && !can(&app, MaskAct::On(false)));
    assert!(!can(&app, MaskAct::AddFromSelection), "nothing is selected");
    app.paint_act(PaintAct::Mask(MaskAct::Add(MaskStart::HideAll)));
    assert!(page(&mut app).layers[0].grey.is_some());
    assert!(!can(&app, MaskAct::Add(MaskStart::ShowAll)));
    assert!(can(&app, MaskAct::Edit(false)) && !can(&app, MaskAct::Edit(true)));
    app.paint_act(PaintAct::Mask(MaskAct::On(false)));
    assert!(!page(&mut app).layers[0].grey.as_ref().unwrap().on);
    assert!(can(&app, MaskAct::On(true)));
    app.paint_act(PaintAct::Mask(MaskAct::Delete));
    assert!(page(&mut app).layers[0].grey.is_none());
    // The Layer menu holds them in its Mask submenu.
    assert!(menus::PAINT_LAYER.iter().any(|e| matches!(e, menus::Entry::Sub("Mask", _))));
}

#[test]
fn the_edit_menus_selection_commands_work_on_the_picture_in_front() {
    let mut app = app_on("modern-icon-16");
    page(&mut app).stroke("dots", |p| p.plot_all(&[(1, 1), (2, 1)], Ink::Rgb([1, 2, 3])));
    assert!(app.paint_can(PaintAct::Select(SelectAct::NotInPalette)));
    assert!(!app.paint_can(PaintAct::Select(SelectAct::ToLayer(false))));
    app.paint_act(PaintAct::Select(SelectAct::LayerPixels));
    let at = app.active;
    assert_eq!(app.docs[at].paint.as_deref().unwrap().editor.selection.as_ref().map(Selection::count), Some(2));
    app.paint_act(PaintAct::Select(SelectAct::ToLayer(true)));
    assert_eq!(page(&mut app).layers.len(), 2);
    assert_eq!(page(&mut app).layers[1].alpha_at(1, 1), 255);
    app.paint_act(PaintAct::Select(SelectAct::SeeThrough));
    assert!(app.docs[at].paint.as_deref().unwrap().editor.selection.is_some());
    let amiga = app_on("amiga-lores-pal");
    assert!(!amiga.paint_can(PaintAct::Select(SelectAct::NotInPalette)), "a palette picture's colours are all in it");
}

#[test]
fn show_the_mask_tints_what_it_hides() {
    let mut app = app_on("modern-icon-16");
    app.paint_act(PaintAct::Mask(MaskAct::Add(MaskStart::ShowAll)));
    let p = page(&mut app);
    p.stroke("hide", |p| p.plot(0, 0, Ink::Rgb([0, 0, 0])));
    let r = PRect::new(0, 0, 2, 1);
    let mut pixels = vec![egui::Color32::from_gray(100); 2];
    paint_masksel_host::tint(p, r, &mut pixels);
    assert_eq!(pixels[0], egui::Color32::from_gray(100), "not shown until asked");
    p.masking.show = true;
    paint_masksel_host::tint(p, r, &mut pixels);
    assert!(pixels[0].r() > 150 && pixels[0].g() < 100, "hidden: tinted red");
    assert_eq!(pixels[1], egui::Color32::from_gray(100), "shown: as it is");
}

#[test]
fn the_arrows_step_one_pixel_or_ten_with_shift() {
    assert_eq!(paint_masksel_host::arrow_step(egui::Key::ArrowLeft, false), (-1, 0));
    assert_eq!(paint_masksel_host::arrow_step(egui::Key::ArrowDown, true), (0, 10));
    let mut app = app_on("amiga-lores-pal");
    let at = app.active;
    let e = &mut app.docs[at].paint.as_deref_mut().unwrap().editor;
    e.new_layer();
    assert!(e.nudge(0, 10, true));
    assert_eq!(e.page.layers[1].props.offset, (0, 10));
}
