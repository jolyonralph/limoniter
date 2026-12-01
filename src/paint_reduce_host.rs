//! The window's side of Picture, Reduce colours: its box, with a live preview of the reduced picture.

use super::paint_reduce::{self, By, Choose, NewColours, ReduceOptions, Reduced};
use super::*;
use crate::i18n::tr;
use crate::paint::page::Page;
use crate::quantise::Dither;

pub(super) struct ReduceBox {
    /// The Paint tab, by its document's number.
    doc: u64,
    pub(super) options: ReduceOptions,
    shown: Option<(ReduceOptions, Reduced, egui::TextureHandle)>,
}

/// What the person chose in a frame of the box.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Stay,
    Apply,
    Cancel,
}

impl ReduceBox {
    pub(super) fn new(doc: u64, page: &Page) -> ReduceBox {
        ReduceBox { doc, options: ReduceOptions::for_page(page), shown: None }
    }
}

impl Limoniter {
    pub(super) fn open_paint_reduce(&mut self) {
        let doc = self.docs[self.active].id;
        if let Some(tab) = self.docs[self.active].paint.as_deref()
            && paint_reduce::can_reduce(&tab.editor.page)
        {
            self.paint_reduce = Some(Box::new(ReduceBox::new(doc, &tab.editor.page)));
        }
    }

    /// Reduces the picture as the box has chosen, as one step.
    pub(super) fn apply_paint_reduce(&mut self, b: &ReduceBox) {
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref_mut() else { return };
        let made = paint_reduce::reduce(&tab.editor.page, &b.options);
        tab.editor.reduce_to(made.palette, made.surfaces);
    }

    pub(super) fn paint_reduce_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_reduce.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let page = &tab.editor.page;
        let mut open = true;
        let mut reply = Reply::Stay;
        crate::fit::Dialog::new(tr("Reduce colours")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| reply = reduce_ui(ui, &mut b, page));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        match reply {
            Reply::Stay => self.paint_reduce = Some(b),
            Reply::Cancel => {}
            Reply::Apply => self.apply_paint_reduce(&b),
        }
    }
}

fn reduce_ui(ui: &mut egui::Ui, b: &mut ReduceBox, page: &Page) -> Reply {
    let mut reply = Reply::Stay;
    let o = &mut b.options;
    let most = page.palette.len();
    egui::Grid::new("paint-reduce-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Reduce by"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut o.by, By::Colours, tr("Number of colours"));
                ui.radio_value(&mut o.by, By::Bitplanes, tr("Number of bitplanes"));
            });
            match o.by {
                By::Colours => {
                    ui.add(egui::Slider::new(&mut o.colours, 2..=most.max(2)));
                }
                By::Bitplanes => {
                    let top = page.plane_count().max(1);
                    egui::ComboBox::from_id_salt("paint-reduce-planes").selected_text(paint_new_host::depth_label(o.planes.clamp(1, top))).show_ui(ui, |ui| {
                        for p in 1..=top {
                            ui.selectable_value(&mut o.planes, p, paint_new_host::depth_label(p));
                        }
                    });
                }
            }
        });
        ui.end_row();
        ui.label(tr("Dither"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("paint-reduce-dither").selected_text(tr(o.dither.name())).show_ui(ui, |ui| {
                for d in Dither::ALL {
                    ui.selectable_value(&mut o.dither, d, tr(d.name()));
                }
            });
            ui.add_enabled(o.dither != Dither::None, egui::Slider::new(&mut o.strength, 0.0..=1.0).text(tr("Strength")));
        });
        ui.end_row();
        ui.label(tr("Palette"));
        ui.vertical(|ui| {
            ui.radio_value(&mut o.choose, Choose::Best, tr("Best palette for the fewer colours")).on_hover_text(tr("Colours are found from the picture, in the levels the machine has"));
            ui.radio_value(&mut o.choose, Choose::First, tr("Keep the first colours of the palette")).on_hover_text(tr("The palette keeps its first colours as they are, and the rest go"));
        });
        ui.end_row();
        ui.label(tr("Apply to"));
        ui.vertical(|ui| {
            ui.radio_value(&mut o.whole, true, tr("The whole picture")).on_hover_text(tr("Every layer is reduced, and the palette is cut to the colours kept"));
            ui.radio_value(&mut o.whole, false, tr("The current layer only")).on_hover_text(tr("The other layers are left alone, so the palette keeps its length, but its first colours change for them too"));
        });
        ui.end_row();
    });
    ui.add_space(6.0);
    if b.shown.as_ref().is_none_or(|s| s.0 != b.options) {
        let made = paint_reduce::reduce(page, &b.options);
        // The picture as it will be seen: the layers with their new pixels, in a page of their own.
        let mut seen = Page::new(page.format.clone());
        seen.palette = made.palette.clone();
        seen.layers = page.layers.clone();
        for (at, surface) in &made.surfaces {
            seen.layers[*at].surface = surface.clone();
        }
        let flat = seen.flatten();
        let pixels = flat.rgb.iter().map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).collect();
        let image = egui::ColorImage { size: [page.width, page.height], source_size: egui::vec2(page.width as f32, page.height as f32), pixels };
        let texture = ui.ctx().load_texture("paint-reduce-preview", image, egui::TextureOptions::NEAREST);
        b.shown = Some((b.options.clone(), made, texture));
    }
    if let Some((_, _, texture)) = &b.shown {
        let natural = egui::vec2(page.width as f32 * page.aspect, page.height as f32);
        let k = (480.0 / natural.x).min(300.0 / natural.y);
        let k = if k >= 1.0 { k.floor() } else { k };
        let shown = ui.add(egui::Image::new((texture.id(), natural * k)).sense(egui::Sense::hover()));
        crate::loupe::over(ui, &shown, texture.id(), [page.width, page.height], shown.rect);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tr("OK")).clicked() {
            reply = Reply::Apply;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}

/// Picture, Increase colours: more palette places, by colours or bitplanes, with the pixels left as they are.
pub(super) struct IncreaseBox {
    doc: u64,
    pub(super) by: By,
    pub(super) colours: usize,
    pub(super) planes: u8,
    pub(super) fill: NewColours,
}

impl IncreaseBox {
    pub(super) fn new(doc: u64, page: &Page) -> IncreaseBox {
        let most = paint_reduce::most_colours(page);
        let planes = (page.plane_count() + 1).min(8);
        IncreaseBox { doc, by: By::Bitplanes, colours: (page.palette.len() * 2).min(most), planes, fill: NewColours::Starting }
    }

    /// How many colours the picture will have.
    pub(super) fn target(&self, page: &Page) -> usize {
        let n = match self.by {
            By::Colours => self.colours,
            By::Bitplanes => 1usize << self.planes.min(8),
        };
        n.clamp(page.palette.len(), paint_reduce::most_colours(page))
    }
}

impl Limoniter {
    pub(super) fn open_paint_increase(&mut self) {
        let doc = self.docs[self.active].id;
        if let Some(tab) = self.docs[self.active].paint.as_deref()
            && paint_reduce::can_increase(&tab.editor.page)
        {
            self.paint_increase = Some(Box::new(IncreaseBox::new(doc, &tab.editor.page)));
        }
    }

    pub(super) fn apply_paint_increase(&mut self, b: &IncreaseBox) {
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref_mut() else { return };
        let palette = paint_reduce::increased(&tab.editor.page, b.target(&tab.editor.page), b.fill);
        tab.editor.increase_to(palette);
    }

    pub(super) fn paint_increase_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_increase.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let page = &tab.editor.page;
        let mut open = true;
        let mut reply = Reply::Stay;
        crate::fit::Dialog::new(tr("Increase colours")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| reply = increase_ui(ui, &mut b, page));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        match reply {
            Reply::Stay => self.paint_increase = Some(b),
            Reply::Cancel => {}
            Reply::Apply => self.apply_paint_increase(&b),
        }
    }
}

fn increase_ui(ui: &mut egui::Ui, b: &mut IncreaseBox, page: &Page) -> Reply {
    let mut reply = Reply::Stay;
    let had = page.palette.len();
    let most = paint_reduce::most_colours(page);
    ui.label(crate::i18n::tf!("The picture has {had} colours, and this screen mode can show up to {most}."));
    ui.add_space(4.0);
    egui::Grid::new("paint-increase-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Increase to"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.by, By::Colours, tr("Number of colours"));
                ui.radio_value(&mut b.by, By::Bitplanes, tr("Number of bitplanes"));
            });
            match b.by {
                By::Colours => {
                    ui.add(egui::Slider::new(&mut b.colours, had..=most.max(had)));
                }
                By::Bitplanes => {
                    let low = page.plane_count().max(1);
                    let top = (usize::BITS - (most.max(2) - 1).leading_zeros()) as u8;
                    egui::ComboBox::from_id_salt("paint-increase-planes").selected_text(paint_new_host::depth_label(b.planes.clamp(low, top.max(low)))).show_ui(ui, |ui| {
                        for p in low..=top.max(low) {
                            ui.selectable_value(&mut b.planes, p, paint_new_host::depth_label(p));
                        }
                    });
                }
            }
        });
        ui.end_row();
        ui.label(tr("New colours"));
        ui.vertical(|ui| {
            ui.radio_value(&mut b.fill, NewColours::Starting, tr("The colours a new picture starts with"));
            ui.radio_value(&mut b.fill, NewColours::Copies, tr("Copies of the picture's colours"));
            ui.radio_value(&mut b.fill, NewColours::Black, tr("Black"));
        });
        ui.end_row();
    });
    ui.add_space(4.0);
    let n = b.target(page);
    // The palette as it will be, in small swatches.
    let palette = paint_reduce::increased(page, n, b.fill);
    let size = if n > 64 { 10.0 } else { 16.0 };
    let per_row = (ui.available_width().max(200.0) / (size + 2.0)).floor().max(1.0) as usize;
    for row in palette.colours.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for c in row {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                ui.painter().rect_filled(rect, 1.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
            }
        });
    }
    ui.label(crate::i18n::tf!("{had} colours become {n}. The picture looks the same."));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(n > had, egui::Button::new(tr("OK"))).clicked() {
            reply = Reply::Apply;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}
