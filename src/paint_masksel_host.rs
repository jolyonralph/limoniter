//! Paint's layer masks and the selection commands in the window: the Layer menu's Mask commands and the Layers
//! panel's mask thumbnail and Mask menu, the Edit menu's new ways to select, the mask's tint over the picture, the
//! lasso's points and the arrow keys that nudge.

use super::paint_host::PaintAct;
use super::paint_screen::{Hit, PaintTab};
use super::*;
use crate::i18n::tr;
use crate::paint::page::{MaskStart, Rect as PRect};
use crate::paint::raster::Pt;
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, vec2};

/// The Layer menu's Mask commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MaskAct {
    Add(MaskStart),
    AddFromSelection,
    /// Paint the mask (true) or the layer.
    Edit(bool),
    /// Tint what the mask hides.
    Show,
    /// Turn the mask on (true) or off.
    On(bool),
    Apply,
    Delete,
    /// Paint the mask in the colours' brightness rather than white and black.
    Brightness,
}

/// The Edit menu's new selection commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectAct {
    NotInPalette,
    SeeThrough,
    LayerPixels,
    /// Copy (false) or cut (true) the selected pixels to a new layer.
    ToLayer(bool),
}

/// An arrow key's nudge: one pixel, or ten with Shift.
pub(super) fn arrow_step(key: egui::Key, shift: bool) -> (i32, i32) {
    let n = if shift { 10 } else { 1 };
    match key {
        egui::Key::ArrowLeft => (-n, 0),
        egui::Key::ArrowRight => (n, 0),
        egui::Key::ArrowUp => (0, -n),
        _ => (0, n),
    }
}

/// With "Show the mask" on, what the current layer's mask hides is tinted red over these pixels of the page (those
/// of rectangle `r`, row by row), the more the more it hides.
pub(super) fn tint(page: &crate::paint::page::Page, r: PRect, pixels: &mut [Color32]) {
    if !page.masking.show {
        return;
    }
    let Some(layer) = page.layers.get(page.current).filter(|l| l.grey.is_some()) else { return };
    let w = r.width().max(0) as usize;
    for (k, px) in pixels.iter_mut().enumerate() {
        let (x, y) = (r.x0 + (k % w.max(1)) as i32, r.y0 + (k / w.max(1)) as i32);
        let hidden = 255 - layer.mask_at(x, y).unwrap_or(255);
        if hidden == 0 {
            continue;
        }
        let t = f32::from(hidden) / 255.0 * 0.6;
        let mix = |v: u8, to: f32| (f32::from(v) * (1.0 - t) + to * t).round() as u8;
        *px = Color32::from_rgb(mix(px.r(), 230.0), mix(px.g(), 40.0), mix(px.b(), 40.0));
    }
}

/// The lasso's points as handles, while they can be dragged.
pub(super) fn draw_lasso_points(points: &[Pt], painter: &egui::Painter, to_screen: &dyn Fn(f32, f32) -> Pos2) {
    for p in points {
        let r = Rect::from_center_size(to_screen(p.0 as f32, p.1 as f32), vec2(6.0, 6.0));
        painter.rect_filled(r, 0.0, Color32::WHITE);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
    }
}

impl PaintTab {
    pub(super) fn mask_can(&self, act: MaskAct) -> bool {
        let page = &self.editor.page;
        let grey = page.layers.get(page.current).and_then(|l| l.grey.as_ref());
        match act {
            MaskAct::Add(_) => grey.is_none(),
            MaskAct::AddFromSelection => grey.is_none() && self.editor.selection.is_some(),
            MaskAct::Edit(on) => grey.is_some() && page.masking.edit != on,
            MaskAct::On(on) => grey.is_some_and(|g| g.on != on),
            MaskAct::Show | MaskAct::Brightness => true,
            MaskAct::Apply | MaskAct::Delete => grey.is_some(),
        }
    }

    pub(super) fn mask_act(&mut self, act: MaskAct) {
        let e = &mut self.editor;
        match act {
            MaskAct::Add(start) => {
                e.add_mask(start);
            }
            MaskAct::AddFromSelection => {
                e.add_mask_from_selection();
            }
            MaskAct::Edit(on) => e.edit_mask(on),
            MaskAct::Show => e.toggle_show_mask(),
            MaskAct::On(on) => {
                e.set_mask_on(on);
            }
            MaskAct::Apply => {
                e.apply_mask();
            }
            MaskAct::Delete => {
                e.delete_mask();
            }
            MaskAct::Brightness => e.select_aids.mask_brightness = !e.select_aids.mask_brightness,
        }
    }

    pub(super) fn select_can(&self, act: SelectAct) -> bool {
        match act {
            SelectAct::NotInPalette => !self.editor.page.is_indexed(),
            SelectAct::SeeThrough | SelectAct::LayerPixels => true,
            SelectAct::ToLayer(_) => self.editor.selection.is_some(),
        }
    }

    pub(super) fn select_act(&mut self, act: SelectAct) {
        let e = &mut self.editor;
        match act {
            SelectAct::NotInPalette => {
                e.select_not_in_palette();
            }
            SelectAct::SeeThrough => {
                e.select_see_through();
            }
            SelectAct::LayerPixels => {
                e.select_layer_pixels();
            }
            SelectAct::ToLayer(cut) => {
                e.selection_to_layer(cut);
            }
        }
    }

    /// In a layer's row of the Layers panel, when it has a mask: the layer's thumbnail and the mask's beside it, a
    /// click on either choosing which is painted. Gives how much further along the row the name starts.
    pub(super) fn mask_thumbnails(&mut self, ui: &egui::Ui, at: usize, thumb: Rect) -> f32 {
        let Some(g) = self.editor.page.layers[at].grey.as_ref() else { return 0.0 };
        let layer = &self.editor.page.layers[at];
        let mask = Rect::from_min_size(thumb.right_top() + vec2(4.0, 0.0), thumb.size());
        let painter = ui.painter();
        painter.rect_filled(mask, 0.0, Color32::from_gray(70));
        let (cols, rows) = (13usize, 9usize);
        let (cw, ch) = (mask.width() / cols as f32, mask.height() / rows as f32);
        for j in 0..rows {
            for i in 0..cols {
                let (x, y) = (i * layer.width / cols, j * layer.height / rows);
                let v = g.grey.get(y * layer.width + x).copied().unwrap_or(255);
                painter.rect_filled(Rect::from_min_size(mask.min + vec2(i as f32 * cw, j as f32 * ch), vec2(cw.ceil(), ch.ceil())), 0.0, Color32::from_gray(v));
            }
        }
        if !g.on {
            // A mask turned off is crossed through.
            painter.line_segment([mask.left_bottom(), mask.right_top()], Stroke::new(1.5, Color32::from_rgb(220, 40, 40)));
        }
        let editing = self.editor.page.current == at && self.editor.page.masking.edit;
        if self.editor.page.current == at {
            let chosen = if editing { mask } else { thumb };
            painter.rect_stroke(chosen.expand(1.0), 0.0, Stroke::new(2.0, ui.visuals().selection.stroke.color), StrokeKind::Outside);
        }
        self.hits.push((Hit::MaskThumb(at), mask));
        let mr = ui.interact(mask, ui.scope_id().with(("layer-mask", at)), Sense::click());
        if mr.clicked() {
            self.editor.select_layer(at);
            self.editor.edit_mask(true);
        }
        mr.on_hover_text(tr("This layer's mask: click to paint it (white shows, black hides)"));
        let lr = ui.interact(thumb, ui.scope_id().with(("layer-thumb", at)), Sense::click());
        if lr.clicked() {
            self.editor.select_layer(at);
            self.editor.edit_mask(false);
        }
        lr.on_hover_text(tr("Click to paint the layer rather than its mask"));
        mask.width() + 4.0
    }

    /// The Layers panel's Mask menu, for the current layer.
    pub(super) fn mask_panel_menu(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        crate::fit::menu_button(ui, tr("Mask"), |ui| {
            for entry in menus::PAINT_MASK {
                match entry {
                    menus::Entry::Item(label, Command::Paint(PaintAct::Mask(act))) => {
                        if ui.add_enabled(self.mask_can(*act), egui::Button::new(tr(label))).clicked() {
                            chosen = Some(*act);
                            ui.close();
                        }
                    }
                    _ => {
                        ui.separator();
                    }
                }
            }
        });
        if let Some(act) = chosen {
            self.mask_act(act);
        }
    }
}

impl Limoniter {
    /// For a screenshot: the current layer given a mask that fades it out from left to right, tinted, with the
    /// Layers panel open.
    pub(super) fn paint_mask_demo(&mut self) {
        let Some(tab) = self.paint_tab() else { return };
        let e = &mut tab.editor;
        e.add_mask(MaskStart::ShowAll);
        let (w, h) = (e.page.width as i32, e.page.height as i32);
        e.page.stroke("mask", |p| {
            for x in 0..w {
                let g = (255 - x * 255 / w.max(1)) as u8;
                for y in 0..h {
                    p.plot(x, y, crate::paint::page::Ink::Rgb([g; 3]));
                }
            }
        });
        e.page.masking.show = true;
        e.view.layers_open = true;
        e.refresh_all();
    }
}
