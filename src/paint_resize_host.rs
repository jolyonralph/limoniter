//! The window's side of Picture, Crop, Resize and Canvas size: the two boxes (one, in two modes) with a preview of the
//! result, and the crops that need no box. The sums are `paint::resize`'s.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::editor::Editor;
use crate::paint::page::{Ink, Page, WholeSnap};
use crate::paint::resize::{self, Method, ResizeOptions};
use crate::quantise::Dither;

/// What the preview was made from, to know when it is out of date.
#[derive(Clone, PartialEq)]
struct Key {
    size: (usize, usize),
    options: ResizeOptions,
    anchor: (u8, u8),
    fill: Option<Ink>,
}

pub(super) struct ResizeBox {
    /// The Paint tab, by its document's number.
    doc: u64,
    /// Canvas size rather than Resize.
    canvas: bool,
    /// The new size in pixels, and as a percentage of the old.
    width: usize,
    height: usize,
    percent: bool,
    pub(super) keep_shape: bool,
    options: ResizeOptions,
    anchor: (u8, u8),
    /// The new area is the background colour (otherwise clear).
    fill_background: bool,
    background: Ink,
    shown: Option<(Key, Result<WholeSnap, String>, egui::TextureHandle)>,
}

impl ResizeBox {
    pub(super) fn new(doc: u64, canvas: bool, page: &Page, background: Ink) -> ResizeBox {
        let options = ResizeOptions { dither: Dither::None, ..Default::default() };
        ResizeBox { doc, canvas, width: page.width, height: page.height, percent: false, keep_shape: true, options, anchor: (1, 1), fill_background: true, background, shown: None }
    }

    #[cfg(test)]
    pub(super) fn set_size(&mut self, width: usize, height: usize) {
        (self.width, self.height) = (width, height);
    }

    /// The size the box has now, for this page.
    fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn key(&self, page: &Page) -> Key {
        let (w, h) = resize::fit_size(page, self.width, self.height);
        Key { size: (w, h), options: self.options.clone(), anchor: self.anchor, fill: self.fill_background.then_some(self.background) }
    }

    fn made(&self, page: &Page) -> Result<WholeSnap, String> {
        let k = self.key(page);
        if self.canvas { resize::canvas(page, k.size, k.anchor, k.fill) } else { resize::resize(page, k.size, &k.options) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Stay,
    Apply,
    Cancel,
}

fn background_of(e: &Editor) -> Ink {
    if e.page.is_indexed() { Ink::Index(e.bg) } else { Ink::Rgb(e.bg_rgb.unwrap_or_else(|| e.page.palette.get(e.bg))) }
}

impl Limoniter {
    /// Picture, Resize (or Canvas size when `canvas`): opens the box, or says why the picture can't change size.
    pub(super) fn open_paint_resize(&mut self, canvas: bool) {
        let doc = self.docs[self.active].id;
        let Some(tab) = self.docs[self.active].paint.as_deref() else { return };
        if let Some(why) = resize::refusal(&tab.editor.page) {
            self.message("Limonite Paint", why);
            return;
        }
        let e = &tab.editor;
        self.paint_resize = Some(Box::new(ResizeBox::new(doc, canvas, &e.page, background_of(e))));
    }

    /// Picture, Crop to selection (or, not `selection`, Crop to the picture): no box, one step.
    pub(super) fn paint_crop(&mut self, selection: bool) {
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        let done = match resize::refusal(&e.page) {
            Some(why) => Err(why),
            None => {
                let area = if selection { e.selection.as_ref().map(|s| s.bounds) } else { resize::trim_rect(&e.page, background_of(e)) };
                match area {
                    Some(area) => resize::crop(&e.page, area, Some(background_of(e))),
                    None if selection => Err(tr("Select part of the picture first.").to_string()),
                    None => Err(tr("There is nothing but the background colour to keep.").to_string()),
                }
            }
        };
        match done {
            Ok(snap) => e.replace_whole(if selection { "Crop to selection" } else { "Crop to the picture" }, snap),
            Err(why) => self.message("Limonite Paint", why),
        }
    }

    pub(super) fn apply_paint_resize(&mut self, b: &ResizeBox) {
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref_mut() else { return };
        match b.made(&tab.editor.page) {
            Ok(snap) => tab.editor.replace_whole(if b.canvas { "Canvas size" } else { "Resize" }, snap),
            Err(why) => self.message("Limonite Paint", why),
        }
    }

    pub(super) fn paint_resize_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_resize.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let page = &tab.editor.page;
        let mut open = true;
        let mut reply = Reply::Stay;
        let title = if b.canvas { tr("Canvas size") } else { tr("Resize") };
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| reply = resize_ui(ui, &mut b, page));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        match reply {
            Reply::Stay => self.paint_resize = Some(b),
            Reply::Cancel => {}
            Reply::Apply => self.apply_paint_resize(&b),
        }
    }
}

/// The size boxes: pixels, or percentages of the old size, and the other follows when the shape is kept.
fn size_ui(ui: &mut egui::Ui, b: &mut ResizeBox, page: &Page) {
    let (ow, oh) = (page.width as f64, page.height as f64);
    let keep = b.keep_shape && !b.canvas;
    let (mut w, mut h) = (b.width, b.height);
    egui::Grid::new("paint-resize-size").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Width"));
        let changed = if b.percent {
            let mut v = w as f64 * 100.0 / ow;
            let c = ui.add(egui::DragValue::new(&mut v).range(1.0..=2000.0).suffix(" %").speed(1.0)).changed();
            w = ((v * ow / 100.0).round() as usize).max(1);
            c
        } else {
            ui.add(egui::DragValue::new(&mut w).range(1..=page.format.max_size.0.max(1))).changed()
        };
        if changed && keep {
            h = ((w as f64 * oh / ow).round() as usize).max(1);
        }
        ui.end_row();
        ui.label(tr("Height"));
        let changed = if b.percent {
            let mut v = h as f64 * 100.0 / oh;
            let c = ui.add(egui::DragValue::new(&mut v).range(1.0..=2000.0).suffix(" %").speed(1.0)).changed();
            h = ((v * oh / 100.0).round() as usize).max(1);
            c
        } else {
            ui.add(egui::DragValue::new(&mut h).range(1..=page.format.max_size.1.max(1))).changed()
        };
        if changed && keep {
            w = ((h as f64 * ow / oh).round() as usize).max(1);
        }
        ui.end_row();
    });
    (b.width, b.height) = (w, h);
}

fn resize_ui(ui: &mut egui::Ui, b: &mut ResizeBox, page: &Page) -> Reply {
    let mut reply = Reply::Stay;
    let (ow, oh) = (page.width, page.height);
    ui.label(tf!("Now {ow} \u{D7} {oh}"));
    if !b.canvas {
        ui.horizontal(|ui| {
            ui.radio_value(&mut b.percent, false, tr("Pixels"));
            ui.radio_value(&mut b.percent, true, tr("Percent"));
        });
    }
    size_ui(ui, b, page);
    if !b.canvas {
        ui.checkbox(&mut b.keep_shape, tr("Keep its shape")).on_hover_text(tr("The other side follows, so the picture looks the same shape"));
        egui::Grid::new("paint-resize-how").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tr("How"));
            egui::ComboBox::from_id_salt("paint-resize-method").selected_text(tr(b.options.method.name())).show_ui(ui, |ui| {
                for m in Method::ALL {
                    ui.selectable_value(&mut b.options.method, m, tr(m.name()));
                }
            });
            ui.end_row();
            if page.is_indexed() {
                ui.label(tr("Dither"));
                ui.add_enabled_ui(b.options.method != Method::Nearest, |ui| {
                    egui::ComboBox::from_id_salt("paint-resize-dither").selected_text(tr(b.options.dither.name())).show_ui(ui, |ui| {
                        for d in Dither::ALL {
                            ui.selectable_value(&mut b.options.dither, d, tr(d.name()));
                        }
                    });
                });
                ui.end_row();
            }
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(tr("The picture stays"));
            egui::Grid::new("paint-resize-anchor").spacing([2.0, 2.0]).show(ui, |ui| {
                for y in 0..3u8 {
                    for x in 0..3u8 {
                        if ui.selectable_label(b.anchor == (x, y), if b.anchor == (x, y) { "\u{25A0}" } else { "\u{25A1}" }).clicked() {
                            b.anchor = (x, y);
                        }
                    }
                    ui.end_row();
                }
            });
        });
        ui.checkbox(&mut b.fill_background, tr("Fill the new area with the background colour")).on_hover_text(tr("Otherwise it is left clear"));
    }
    if let Some(note) = resize::size_note(page, b.size()) {
        ui.label(egui::RichText::new(note).italics());
    }
    ui.add_space(6.0);
    let key = b.key(page);
    if b.shown.as_ref().is_none_or(|s| s.0 != key) {
        let made = b.made(page);
        let texture = match &made {
            Ok(snap) => {
                let pixels = resize::preview(page, snap).iter().map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).collect();
                let image = egui::ColorImage { size: [snap.width, snap.height], source_size: egui::vec2(snap.width as f32, snap.height as f32), pixels };
                ui.ctx().load_texture("paint-resize-preview", image, egui::TextureOptions::NEAREST)
            }
            Err(_) => ui.ctx().load_texture("paint-resize-preview", egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]), egui::TextureOptions::NEAREST),
        };
        b.shown = Some((key, made, texture));
    }
    let mut can_apply = false;
    if let Some((_, made, texture)) = &b.shown {
        match made {
            Ok(snap) => {
                can_apply = true;
                let (w, h) = (snap.width, snap.height);
                ui.label(tf!("New size {w} \u{D7} {h}"));
                let natural = egui::vec2(w as f32 * page.aspect, h as f32);
                let k = (480.0 / natural.x).min(300.0 / natural.y);
                let k = if k >= 1.0 { k.floor() } else { k };
                ui.add(egui::Image::new((texture.id(), natural * k)).sense(egui::Sense::hover()));
            }
            Err(why) => {
                ui.label(why.as_str());
            }
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(can_apply, egui::Button::new(tr("OK"))).clicked() {
            reply = Reply::Apply;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}
