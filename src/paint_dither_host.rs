//! Dither painting on screen: the row of buttons in the Toolbox (the on and invert switches and a bar showing the
//! pattern), the Dither box where the pattern is chosen or drawn, and Fill Type, which mixes two colours. The pattern
//! and what it does to a stroke are `paint::dither` and the editor's.

use super::paint_screen::PaintTab;
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::dither::{Choice, MOST_SIDE, Pattern};
use crate::paint::editor::Button as Pen;
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

/// The pattern drawn as small squares of two colours, `cell` pixels each, over `width` by `height` pixels of room.
fn pattern_image(ui: &egui::Ui, rect: Rect, p: &Pattern, invert: bool, fg: Color32, bg: Color32, cell: f32) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, bg);
    let (cols, rows) = ((rect.width() / cell).ceil() as i32, (rect.height() / cell).ceil() as i32);
    for y in 0..rows {
        for x in 0..cols {
            if p.at(x, y) != invert {
                painter.rect_filled(Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell)), 0.0, fg);
            }
        }
    }
}

impl PaintTab {
    /// The Dither row of the Toolbox: D (on or off; right-click for the box), I (invert) and the pattern bar. Gives how
    /// tall it was.
    pub(super) fn dither_row(&mut self, ui: &mut egui::Ui, x0: f32, y: f32, width: f32) -> f32 {
        let d = self.editor.dither.clone();
        let (fg, bg) = (self.colour_of_ink(Pen::Left), self.colour_of_ink(Pen::Right));
        let half = 18.0;
        let button = |ui: &mut egui::Ui, rect: Rect, label: &str, on: bool| {
            let r = ui.interact(rect, ui.scope_id().with(("paint-dither-button", label.to_string())), Sense::click());
            Self::face(ui, rect, on, r.hovered(), true);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), if on { Color32::WHITE } else { Color32::BLACK });
            r
        };
        let rd = button(ui, Rect::from_min_size(pos2(x0, y), vec2(half, half)), "D", d.on);
        if rd.clicked() {
            self.editor.dither.on = !d.on;
        }
        if rd.secondary_clicked() {
            self.dither_box = true;
        }
        rd.on_hover_text(tr("Dither: paint the foreground and background colours mixed in a pattern (i); right-click to choose the pattern"));
        let ri = button(ui, Rect::from_min_size(pos2(x0 + half + 2.0, y), vec2(half, half)), "I", d.invert);
        if ri.clicked() {
            self.editor.dither.invert = !d.invert;
        }
        ri.on_hover_text(tr("Invert the pattern: the foreground colour goes where the background was (Shift+I)"));
        let bar = Rect::from_min_max(pos2(x0 + 2.0 * half + 5.0, y), pos2(x0 + width, y + half));
        let r = ui.interact(bar, ui.scope_id().with("paint-dither-bar"), Sense::click());
        pattern_image(ui, bar, &d.pattern(), d.invert, fg, bg, 2.0);
        ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0, if d.on { Color32::WHITE } else { Color32::BLACK }), StrokeKind::Inside);
        if r.clicked() {
            self.dither_box = !self.dither_box;
        }
        r.on_hover_text(tr("The dither pattern; click to choose another or draw your own"));
        half + 3.0
    }

    fn colour_of_ink(&self, button: Pen) -> Color32 {
        self.colour_of(self.editor.ink(button))
    }

    /// The Dither box and the Fill Type box, while they are open.
    pub(super) fn dither_boxes(&mut self, ctx: &egui::Context) {
        use crate::fit::Dialog;
        if self.dither_box {
            let (mut open, mut done) = (true, false);
            let (fg, bg) = (self.colour_of_ink(Pen::Left), self.colour_of_ink(Pen::Right));
            Dialog::new(tr("Dither")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                let d = &mut self.editor.dither;
                ui.label(tr("Where the pattern is set, a stroke takes the foreground colour; elsewhere the background colour. The pattern belongs to the page, so strokes side by side join without a seam."));
                ui.checkbox(&mut d.on, tr("Dither is on (i)"));
                ui.checkbox(&mut d.invert, tr("Invert the pattern (Shift+I)"));
                ui.checkbox(&mut d.leave_gaps, tr("Leave the gaps")).on_hover_text(tr("Where the pattern isn't set, paint nothing instead of the background colour"));
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for kind in Choice::KINDS.into_iter().chain([Choice::Custom]) {
                        let same = match (d.choice, kind) {
                            (Choice::Bayer(a, _), Choice::Bayer(b, _)) => a == b,
                            (a, b) => a == b,
                        };
                        let shown = if same { d.choice } else { kind };
                        let probe = crate::paint::dither::Dither { choice: shown, custom: d.custom.clone(), ..d.clone() };
                        let (rect, r) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
                        pattern_image(ui, rect, &probe.pattern(), false, fg, bg, 4.0);
                        ui.painter().rect_stroke(rect, 0.0, Stroke::new(if same { 2.5 } else { 1.0 }, if same { Color32::from_rgb(255, 210, 0) } else { Color32::BLACK }), StrokeKind::Inside);
                        if r.clicked() {
                            d.choice = kind;
                        }
                        r.on_hover_text(tr(kind.name()));
                    }
                });
                if let Choice::Bayer(n, mut level) = d.choice {
                    let top = d.choice.levels() as u8;
                    ui.horizontal(|ui| {
                        ui.label(tr("Level"));
                        ui.add(egui::Slider::new(&mut level, 1..=top));
                        let percent = u32::from(level) * 100 / (u32::from(top) + 1);
                        ui.label(tf!("{percent}% foreground"));
                    });
                    d.choice = Choice::Bayer(n, level);
                }
                ui.separator();
                ui.label(tr("Your own pattern: click the squares."));
                ui.horizontal(|ui| {
                    let (mut w, mut h) = (d.custom.width, d.custom.height);
                    ui.label(tr("Width"));
                    ui.add(egui::DragValue::new(&mut w).range(1..=MOST_SIDE));
                    ui.label(tr("Height"));
                    ui.add(egui::DragValue::new(&mut h).range(1..=MOST_SIDE));
                    if (w, h) != (d.custom.width, d.custom.height) {
                        d.custom = d.custom.resized(w, h);
                    }
                });
                let cell = 14.0;
                let (rect, response) = ui.allocate_exact_size(vec2(d.custom.width as f32 * cell, d.custom.height as f32 * cell), Sense::click());
                for y in 0..d.custom.height {
                    for x in 0..d.custom.width {
                        let r = Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
                        ui.painter().rect_filled(r, 0.0, if d.custom.bits[y * d.custom.width + x] { fg } else { bg });
                        ui.painter().rect_stroke(r, 0.0, Stroke::new(0.5, Color32::from_gray(60)), StrokeKind::Inside);
                    }
                }
                if response.clicked()
                    && let Some(p) = response.interact_pointer_pos()
                {
                    let (x, y) = (((p.x - rect.min.x) / cell) as usize, ((p.y - rect.min.y) / cell) as usize);
                    d.custom.toggle(x, y);
                    d.choice = Choice::Custom;
                }
                let (set, all) = d.custom.coverage();
                ui.label(tf!("{set} of {all} squares set"));
                if ui.button(tr("Close")).clicked() {
                    done = true;
                }
            });
            self.dither_box = open && !done;
        }
        if self.fill_box {
            let (mut open, mut done) = (true, false);
            Dialog::new(tr("Fill Type")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                let d = &mut self.editor.dither;
                ui.radio_value(&mut d.fill_mixed, false, tr("Plain: one colour (or the dither pattern, when it is on)"));
                ui.radio_value(&mut d.fill_mixed, true, tr("Dithered: the foreground and background mixed"));
                ui.add_enabled_ui(d.fill_mixed, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Foreground"));
                        ui.add(egui::Slider::new(&mut d.mix, 0..=16).suffix("/16"));
                    });
                });
                ui.separator();
                ui.checkbox(&mut self.editor.fill_seen, tr("A fill takes what is seen, not just this layer"));
                if ui.button(tr("Close")).clicked() {
                    done = true;
                }
            });
            self.fill_box = open && !done;
        }
    }
}
