//! The open fade box drawn on the editor's own wave: the envelope as a bright line, what's outside it shaded, the
//! wave as it will be after the fade (the original faint behind it), and handles to choose the fade there: the fade's
//! length, its levels, the bend of its curve and, for a custom envelope, its points. Nothing here is drawn or
//! touched unless the fade box is open.

use super::{Dlg, SoundTab};
use crate::i18n::tr;
use crate::sound_edit::Envelope;
use crate::sound_fade_ui::{FadeBox, custom_add, custom_move, custom_remove};
use crate::theme;
use eframe::egui::{self, Color32, CursorIcon, Painter, Rect, Sense, Stroke, Ui, pos2, vec2};

const GOLD: Color32 = Color32::from_rgb(240, 180, 40);

/// What a handle's drag changed.
enum Edit {
    Length { out: bool, frame: usize },
    Quiet(f32),
    Loud(f32),
    Bend(f32),
    Move { point: usize, t: f32, y: f32 },
    Add { t: f32, y: f32 },
    Remove(usize),
}

impl SoundTab {
    /// True while the fade box is open.
    pub fn fade_box_open(&self) -> bool {
        matches!(self.dialog, Some(Dlg::Fade(_)))
    }

    fn with_fade<R>(&mut self, f: impl FnOnce(&mut Self, &mut FadeBox) -> R) -> Option<R> {
        if !self.fade_box_open() {
            return None;
        }
        let Some(Dlg::Fade(mut fb)) = self.dialog.take() else { return None };
        let r = f(self, &mut fb);
        self.dialog = Some(Dlg::Fade(fb));
        Some(r)
    }

    /// The tint, the faded wave and the envelope over the selection.
    pub fn fade_paint(&mut self, painter: &Painter, rect: Rect, bg: Color32) {
        self.with_fade(|tab, fb| {
            let a = tab.range().0;
            let spec = fb.spec();
            for (from, to, rev) in fb.parts() {
                let (from, to) = (a + from, a + to);
                let (xa, xb) = (tab.x_of(rect, from as f64).max(rect.min.x), tab.x_of(rect, to as f64).min(rect.max.x));
                if xb <= xa {
                    continue;
                }
                painter.rect_filled(Rect::from_min_max(pos2(xa, rect.min.y), pos2(xb, rect.max.y)), 0.0, GOLD.gamma_multiply(0.10));
                for ch in 0..tab.sound.wave.channels() {
                    let lane = tab.lane(rect, ch);
                    let part = Rect::from_min_max(pos2(xa, lane.min.y), pos2(xb, lane.max.y));
                    painter.rect_filled(part, 0.0, bg.gamma_multiply(0.7));
                    let data = &tab.sound.wave.chans[ch];
                    let gain = |frame: f64| {
                        let t = ((frame - from as f64) / (to - from).max(1) as f64).clamp(0.0, 1.0) as f32;
                        spec.gain(if rev { 1.0 - t } else { t })
                    };
                    let stroke = Stroke::new(1.0, theme::accent());
                    let mut x = xa.floor();
                    while x < xb {
                        let f0 = tab.frame_at(rect, x).max(from as f64);
                        let f1 = tab.frame_at(rect, x + 1.0).min(to as f64);
                        let (i0, i1) = (f0.floor() as usize, (f1.ceil() as usize).max(f0.floor() as usize + 1).min(data.len()));
                        if i0 < i1 {
                            let step = ((i1 - i0) / 64).max(1);
                            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                            for v in data[i0..i1].iter().step_by(step) {
                                lo = lo.min(*v);
                                hi = hi.max(*v);
                            }
                            let g = gain((f0 + f1) * 0.5);
                            let xx = x + 0.5;
                            painter.line_segment([pos2(xx, SoundTab::y_of(lane, hi * g)), pos2(xx, SoundTab::y_of(lane, lo * g))], stroke);
                        }
                        x += 1.0;
                    }
                    // The envelope, the shade outside it, and its mirror.
                    let top = |x: f32| SoundTab::y_of(lane, gain(tab.frame_at(rect, x)));
                    let mut x = xa;
                    while x < xb {
                        let x2 = (x + 4.0).min(xb);
                        let y = top(x);
                        let ym = SoundTab::y_of(lane, -gain(tab.frame_at(rect, x)));
                        painter.rect_filled(Rect::from_min_max(pos2(x, lane.min.y), pos2(x2, y.min(lane.center().y))), 0.0, Color32::from_black_alpha(45));
                        painter.rect_filled(Rect::from_min_max(pos2(x, ym.max(lane.center().y)), pos2(x2, lane.max.y)), 0.0, Color32::from_black_alpha(45));
                        x = x2;
                    }
                    let line: Vec<_> = std::iter::successors(Some(xa), |x| (*x < xb).then(|| (x + 3.0).min(xb))).map(|x| pos2(x, top(x))).collect();
                    let mirror: Vec<_> = line.iter().map(|p| pos2(p.x, 2.0 * lane.center().y - p.y)).collect();
                    painter.add(egui::Shape::line(line, Stroke::new(2.0, GOLD)));
                    painter.add(egui::Shape::line(mirror, Stroke::new(1.0, GOLD.gamma_multiply(0.5))));
                }
            }
        });
    }

    /// The handles, made after the wave's own response so they take the mouse first. Returns nothing; the fade box
    /// follows what's dragged.
    pub fn fade_handles(&mut self, ui: &mut Ui, rect: Rect, painter: &Painter) {
        let edits = self.with_fade(|tab, fb| tab.handle_edits(ui, rect, painter, fb)).unwrap_or_default();
        if edits.is_empty() {
            return;
        }
        let a = self.range().0;
        self.with_fade(|_, fb| {
            for e in edits {
                match e {
                    Edit::Length { out, frame } => fb.drag_length(out, frame.saturating_sub(a)),
                    Edit::Quiet(v) => fb.quiet = v,
                    Edit::Loud(v) => fb.loud = v,
                    Edit::Bend(g) => fb.bend(g),
                    Edit::Move { point, t, y, .. } => {
                        if let Envelope::Custom(p) = &mut fb.envelope {
                            custom_move(p, point, t, y);
                        }
                    }
                    Edit::Add { t, y, .. } => {
                        if let Envelope::Custom(p) = &mut fb.envelope {
                            custom_add(p, t, y);
                        }
                    }
                    Edit::Remove(point) => {
                        if let Envelope::Custom(p) = &mut fb.envelope {
                            custom_remove(p, point);
                        }
                    }
                }
            }
        });
    }

    fn handle_edits(&self, ui: &mut Ui, rect: Rect, painter: &Painter, fb: &FadeBox) -> Vec<Edit> {
        let mut edits = Vec::new();
        let a = self.range().0;
        let lane = self.lane(rect, 0);
        let spec = fb.spec();
        let span = (fb.loud - fb.quiet).max(1e-4);
        let custom = if let Envelope::Custom(p) = &fb.envelope { Some(p.clone()) } else { None };
        let square = |painter: &Painter, c: egui::Pos2| {
            let r = Rect::from_center_size(c, vec2(9.0, 9.0));
            painter.rect_filled(r, 1.0, GOLD);
            painter.rect_stroke(r, 1.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
        };
        let hit = |ui: &mut Ui, id: egui::Id, c: egui::Pos2, size: egui::Vec2, tip: String, cursor: CursorIcon| {
            ui.interact(Rect::from_center_size(c, size + vec2(6.0, 6.0)), id, Sense::click_and_drag()).on_hover_cursor(cursor).on_hover_text(tip)
        };
        let pointer = ui.input(|i| i.pointer.hover_pos());
        for (pi, (from, to, rev)) in fb.parts().into_iter().enumerate() {
            let (xf, xt) = (self.x_of(rect, (a + from) as f64), self.x_of(rect, (a + to) as f64));
            if xt < rect.min.x || xf > rect.max.x {
                continue;
            }
            let (x_quiet, x_inner) = if rev { (xt, xf) } else { (xf, xt) };
            let base = ui.scope_id();
            let id = |k: &str, n: usize| base.with(("fade-handle", pi, k, n));
            // The fade's length: a square at the inner end, along the bottom of the wave.
            let c = pos2(x_inner, lane.max.y - 9.0);
            let r = hit(ui, id("length", 0), c, vec2(9.0, 9.0), tr("Fade length").to_string(), CursorIcon::ResizeHorizontal);
            square(painter, c);
            if r.dragged() && let Some(p) = r.interact_pointer_pos() {
                edits.push(Edit::Length { out: rev, frame: self.frame_at(rect, p.x).round().max(0.0) as usize });
            }
            // The levels: a bar at the quiet end and one at the loud end.
            for (k, x, level) in [("quiet", x_quiet, fb.quiet), ("loud", x_inner, fb.loud)] {
                let c = pos2(x, Self::y_of(lane, level));
                let tip = if k == "quiet" { tr("Quiet level") } else { tr("Loud level") };
                let r = hit(ui, id(k, 0), c, vec2(14.0, 5.0), tip.to_string(), CursorIcon::ResizeVertical);
                let bar = Rect::from_center_size(c, vec2(14.0, 5.0));
                painter.rect_filled(bar, 1.0, GOLD);
                painter.rect_stroke(bar, 1.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
                if r.dragged() && let Some(p) = r.interact_pointer_pos() {
                    let v = Self::value_at(lane, p.y).clamp(0.0, 1.0);
                    edits.push(if k == "quiet" { Edit::Quiet(v) } else { Edit::Loud(v) });
                }
            }
            let at_screen = |t: f32| {
                let tt = if rev { 1.0 - t } else { t };
                pos2(xf + (xt - xf) * tt, Self::y_of(lane, spec.gain(t)))
            };
            let to_t_y = |p: egui::Pos2| {
                let frame = self.frame_at(rect, p.x) - (a + from) as f64;
                let t = (frame / (to - from).max(1) as f64).clamp(0.0, 1.0) as f32;
                let t = if rev { 1.0 - t } else { t };
                (t, ((Self::value_at(lane, p.y) - fb.quiet) / span).clamp(0.0, 1.0))
            };
            match &custom {
                None => {
                    // The bend: the middle of the curve, dragged up or down.
                    let c = at_screen(0.5);
                    let r = hit(ui, id("bend", 0), c, vec2(10.0, 10.0), tr("Bend the curve").to_string(), CursorIcon::ResizeVertical);
                    painter.circle_filled(c, 5.0, GOLD);
                    painter.circle_stroke(c, 5.0, Stroke::new(1.0, Color32::BLACK));
                    if r.dragged() && let Some(p) = r.interact_pointer_pos() {
                        edits.push(Edit::Bend(Self::value_at(lane, p.y).clamp(0.0, 1.0)));
                    }
                }
                Some(points) => {
                    let mut near_one = false;
                    for (k, q) in points.iter().enumerate() {
                        if k == 0 || k + 1 == points.len() {
                            continue;
                        }
                        let c = at_screen(q.0);
                        near_one |= pointer.is_some_and(|p| p.distance(c) < 12.0);
                        let r = hit(ui, id("point", k), c, vec2(10.0, 10.0), tr("Drag to bend; right click to remove").to_string(), CursorIcon::Grab);
                        painter.circle_filled(c, 5.0, GOLD);
                        painter.circle_stroke(c, 5.0, Stroke::new(1.0, Color32::BLACK));
                        if r.dragged() && let Some(p) = r.interact_pointer_pos() {
                            let (t, y) = to_t_y(p);
                            edits.push(Edit::Move { point: k, t, y });
                        }
                        if r.secondary_clicked() {
                            edits.push(Edit::Remove(k));
                        }
                    }
                    // A ghost point under the pointer on the curve: a double click on it adds a point.
                    if !near_one && let Some(p) = pointer.filter(|p| p.x >= xf && p.x <= xt) {
                        let (t, _) = to_t_y(p);
                        let c = at_screen(t);
                        if (c.y - p.y).abs() < 8.0 {
                            let r = hit(ui, id("ghost", 0), c, vec2(10.0, 10.0), tr("Double click to add a point").to_string(), CursorIcon::Crosshair);
                            painter.circle_stroke(c, 4.0, Stroke::new(1.5, GOLD));
                            if r.double_clicked() {
                                let (t, y) = to_t_y(c);
                                edits.push(Edit::Add { t, y });
                            }
                        }
                    }
                }
            }
        }
        edits
    }
}
