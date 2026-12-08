//! The sound editor's fade box: the fade's length, its envelope (a shape or points dragged on a graph), the levels at
//! its quiet and loud ends, and hearing it before it's applied. The sums are plain functions, so they're tested
//! without a window.

use crate::i18n::{tf, tr};
use crate::sound_edit::{Curve, Envelope, FadeSpec};
use crate::theme;
use eframe::egui::{self, Color32, Sense, Stroke, Ui, pos2, vec2};
use std::sync::Mutex;

/// How many bars of the selection's wave the graph keeps behind the envelope.
const BARS: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FadeKind {
    In,
    Out,
    Both,
}

/// What the last fade used, offered again for the next (in memory, for the session).
#[derive(Clone, PartialEq, Debug)]
pub struct FadeLast {
    pub envelope: Envelope,
    pub quiet: f32,
    pub loud: f32,
    pub seconds: bool,
}

impl Default for FadeLast {
    fn default() -> Self {
        FadeLast { envelope: Envelope::Preset(Curve::Smooth), quiet: 0.0, loud: 1.0, seconds: false }
    }
}

static LAST: Mutex<Option<FadeLast>> = Mutex::new(None);

pub fn last_used() -> FadeLast {
    LAST.lock().ok().and_then(|l| l.clone()).unwrap_or_default()
}

pub fn remember(last: FadeLast) {
    if let Ok(mut l) = LAST.lock() {
        *l = Some(last);
    }
}

pub struct FadeBox {
    pub kind: FadeKind,
    /// The selection's length in frames.
    pub total: usize,
    pub rate: f64,
    pub in_frames: usize,
    pub out_frames: usize,
    pub quiet: f32,
    pub loud: f32,
    pub envelope: Envelope,
    /// Lengths shown in seconds, not milliseconds.
    pub seconds: bool,
    /// The selection's wave, as the loudest of each of a few hundred stretches.
    pub bars: Vec<f32>,
    drag: Option<usize>,
}

/// What the box asks of the screen.
#[derive(Default)]
pub struct FadeAct {
    pub hear: bool,
}

impl FadeBox {
    pub fn new(kind: FadeKind, total: usize, rate: f64, mono: &[f32], last: &FadeLast) -> FadeBox {
        let (in_frames, out_frames) = match kind {
            FadeKind::In => (total, 0),
            FadeKind::Out => (0, total),
            FadeKind::Both => (total / 2, total - total / 2),
        };
        let step = (mono.len() / BARS).max(1);
        let bars = mono.chunks(step).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect();
        FadeBox { kind, total, rate, in_frames, out_frames, quiet: last.quiet, loud: last.loud, envelope: last.envelope.clone(), seconds: last.seconds, bars, drag: None }
    }

    /// Sets the fade in's length; the fade out gives way so they never overlap.
    pub fn set_in(&mut self, frames: usize) {
        self.in_frames = frames.clamp(1, self.total.max(1));
        if self.kind == FadeKind::Both {
            self.out_frames = self.out_frames.min(self.total - self.in_frames);
        }
    }

    /// Sets the fade out's length; the fade in gives way.
    pub fn set_out(&mut self, frames: usize) {
        self.out_frames = frames.clamp(1, self.total.max(1));
        if self.kind == FadeKind::Both {
            self.in_frames = self.in_frames.min(self.total - self.out_frames);
        }
    }

    /// The fade's inner end dragged to `frame` of the selection (counted from its start).
    pub fn drag_length(&mut self, out: bool, frame: usize) {
        if out {
            self.set_out(self.total.saturating_sub(frame));
        } else {
            self.set_in(frame);
        }
    }

    /// The middle of the curve dragged to a gain: the envelope becomes Custom, bent that way (still rising).
    pub fn bend(&mut self, gain: f32) {
        let span = self.loud - self.quiet;
        if span.abs() < 1e-4 || matches!(self.envelope, Envelope::Custom(_)) {
            return;
        }
        let y = ((gain - self.quiet) / span).clamp(0.0, 1.0);
        let mut p = self.envelope.points();
        p[2].1 = y;
        p[1].1 = p[1].1.min(y);
        p[3].1 = p[3].1.max(y);
        self.envelope = Envelope::Custom(p);
    }

    /// The fade's parts as stretches of the selection (from, to, turned round for the fade out).
    pub fn parts(&self) -> Vec<(usize, usize, bool)> {
        let fin = self.in_frames.min(self.total);
        let fout = self.out_frames.min(self.total - fin);
        let mut v = Vec::new();
        if fin > 0 {
            v.push((0, fin, false));
        }
        if fout > 0 {
            v.push((self.total - fout, self.total, true));
        }
        v
    }

    pub fn spec(&self) -> FadeSpec {
        FadeSpec { in_frames: self.in_frames, out_frames: self.out_frames, quiet: self.quiet, loud: self.loud, envelope: self.envelope.clone() }
    }

    pub fn last(&self) -> FadeLast {
        FadeLast { envelope: self.envelope.clone(), quiet: self.quiet, loud: self.loud, seconds: self.seconds }
    }

    /// The stretches the fade covers, as frames from the selection's start.
    #[cfg(test)]
    pub fn covered(&self) -> Vec<(usize, usize)> {
        self.parts().into_iter().map(|(a, b, _)| (a, b)).collect()
    }

    pub fn show(&mut self, ui: &mut Ui) -> FadeAct {
        let mut act = FadeAct::default();
        if self.kind != FadeKind::Out {
            let mut f = self.in_frames;
            if self.length_row(ui, tr("Fade in length"), &mut f) {
                self.set_in(f);
            }
        }
        if self.kind != FadeKind::In {
            let mut f = self.out_frames;
            if self.length_row(ui, tr("Fade out length"), &mut f) {
                self.set_out(f);
            }
        }
        ui.separator();
        let mut curve = match &self.envelope {
            Envelope::Preset(c) => Some(*c),
            Envelope::Custom(_) => None,
        };
        let custom_points = self.envelope.points();
        egui::ComboBox::from_label(tr("Envelope")).selected_text(self.envelope_label()).show_ui(ui, |ui| {
            for c in Curve::ALL {
                if shape_row(ui, &Envelope::Preset(c), curve == Some(c), &c.label()) {
                    self.envelope = Envelope::Preset(c);
                    curve = Some(c);
                }
            }
            if shape_row(ui, &Envelope::Custom(custom_points.clone()), curve.is_none(), tr("Custom")) && curve.is_some() {
                self.envelope = Envelope::Custom(custom_points);
            }
        });
        self.graph(ui);
        if matches!(self.envelope, Envelope::Custom(_)) {
            ui.label(egui::RichText::new(tr("Drag a point; double click to add one; right click a point to take it away.")).small().weak());
        }
        ui.separator();
        let mut quiet = f64::from(self.quiet) * 100.0;
        let mut loud = f64::from(self.loud) * 100.0;
        ui.horizontal(|ui| {
            ui.label(tr("Level at the quiet end"));
            ui.add(egui::DragValue::new(&mut quiet).range(0.0..=100.0).suffix(" %"));
            ui.label(tr("at the loud end"));
            ui.add(egui::DragValue::new(&mut loud).range(0.0..=100.0).suffix(" %"));
        });
        self.quiet = (quiet / 100.0) as f32;
        self.loud = (loud / 100.0) as f32;
        if ui.button(tr("Hear it")).on_hover_text(tr("Plays the selection with the fade as set, before it is applied")).clicked() {
            act.hear = true;
        }
        act
    }

    fn envelope_label(&self) -> String {
        match &self.envelope {
            Envelope::Preset(c) => c.label(),
            Envelope::Custom(_) => tr("Custom").to_string(),
        }
    }

    /// A length as a number in milliseconds or seconds, a slider, and the frames; true if it changed.
    fn length_row(&mut self, ui: &mut Ui, label: &str, frames: &mut usize) -> bool {
        let unit = if self.seconds { 1.0 } else { 1000.0 };
        let max = (self.total as f64 / self.rate.max(1.0)) * unit;
        let mut v = *frames as f64 / self.rate.max(1.0) * unit;
        let before = *frames;
        ui.horizontal(|ui| {
            ui.label(label);
            ui.add(egui::DragValue::new(&mut v).range(0.0..=max).speed(max / 400.0).suffix(if self.seconds { " s" } else { " ms" }));
            ui.add(egui::Slider::new(&mut v, 0.0..=max).show_value(false));
            if ui.selectable_label(!self.seconds, tr("ms")).clicked() {
                self.seconds = false;
            }
            if ui.selectable_label(self.seconds, tr("s")).clicked() {
                self.seconds = true;
            }
        });
        ui.label(egui::RichText::new(tf!("{} frames", *frames)).small().weak());
        let new = (v / unit * self.rate).round() as usize;
        // Only a change the person made moves it (the units' round trip may differ by a frame).
        if (v - before as f64 / self.rate.max(1.0) * unit).abs() > 1e-9 && new != before {
            *frames = new;
            return true;
        }
        false
    }

    /// The envelope drawn over the faint wave of the stretch it covers; points are moved, added and taken away here.
    fn graph(&mut self, ui: &mut Ui) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(300.0), 140.0), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let inner = rect.shrink(6.0);
        let to_screen = |x: f32, y: f32| pos2(inner.min.x + x * inner.width(), inner.max.y - y * inner.height());
        let grid = Stroke::new(1.0, Color32::from_gray(90).gamma_multiply(0.4));
        for q in 0..=4 {
            let f = q as f32 / 4.0;
            painter.line_segment([to_screen(0.0, f), to_screen(1.0, f)], grid);
            painter.line_segment([to_screen(f, 0.0), to_screen(f, 1.0)], grid);
        }
        // The wave of the first part (or, for a fade out, the last, turned round).
        if !self.bars.is_empty() {
            let per = self.total.max(1) as f32 / self.bars.len() as f32;
            let len = if self.kind == FadeKind::Out { self.out_frames } else { self.in_frames }.clamp(1, self.total.max(1));
            let from = if self.kind == FadeKind::Out { self.total - len } else { 0 };
            let cols = (inner.width() as usize).max(1);
            for c in 0..cols {
                let t = c as f32 / cols as f32;
                let t = if self.kind == FadeKind::Out { 1.0 - t } else { t };
                let frame = from as f32 + t * len as f32;
                let bar = ((frame / per) as usize).min(self.bars.len() - 1);
                let h = self.bars[bar].min(1.0) * inner.height() * 0.5;
                let x = inner.min.x + c as f32;
                painter.line_segment([pos2(x, inner.center().y - h), pos2(x, inner.center().y + h)], Stroke::new(1.0, theme::accent().gamma_multiply(0.25)));
            }
        }
        let spec = self.spec();
        let lines: Vec<egui::Pos2> = (0..=120).map(|i| {
            let t = i as f32 / 120.0;
            to_screen(t, spec.gain(t).min(1.0))
        }).collect();
        painter.add(egui::Shape::line(lines, Stroke::new(2.0, Color32::from_rgb(240, 180, 40))));
        painter.text(inner.left_bottom() + vec2(2.0, -2.0), egui::Align2::LEFT_BOTTOM, tr("quiet end"), egui::FontId::proportional(10.0), theme::text_dim());
        painter.text(inner.right_bottom() + vec2(-2.0, -2.0), egui::Align2::RIGHT_BOTTOM, tr("loud end"), egui::FontId::proportional(10.0), theme::text_dim());

        let Envelope::Custom(points) = &mut self.envelope else { return };
        let from_screen = |p: egui::Pos2| (((p.x - inner.min.x) / inner.width()).clamp(0.0, 1.0), ((inner.max.y - p.y) / inner.height()).clamp(0.0, 1.0));
        let near = |points: &[(f32, f32)], p: egui::Pos2| points.iter().position(|q| to_screen(q.0, q.1).distance(p) <= 8.0);
        if let Some(p) = resp.interact_pointer_pos() {
            if resp.drag_started() {
                self.drag = near(points, p);
            }
            if resp.dragged() && let Some(i) = self.drag {
                let (x, y) = from_screen(p);
                custom_move(points, i, x, y);
            }
            if resp.double_clicked() && near(points, p).is_none() {
                let (x, y) = from_screen(p);
                custom_add(points, x, y);
            }
            if resp.secondary_clicked() && let Some(i) = near(points, p) {
                custom_remove(points, i);
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        for q in points.iter() {
            let c = to_screen(q.0, q.1);
            painter.circle_filled(c, 5.0, Color32::from_rgb(240, 180, 40));
            painter.circle_stroke(c, 5.0, Stroke::new(1.0, Color32::BLACK));
        }
    }
}

/// A row of the shape picker: the shape drawn small, then its name; true if it was clicked.
fn shape_row(ui: &mut Ui, env: &Envelope, selected: bool, label: &str) -> bool {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 2.0, ui.visuals().extreme_bg_color);
        let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
            let t = i as f32 / 20.0;
            pos2(r.min.x + 2.0 + t * (r.width() - 4.0), r.max.y - 2.0 - env.at(t) * (r.height() - 4.0))
        }).collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.5, Color32::from_rgb(240, 180, 40))));
        ui.selectable_label(selected, label).clicked()
    })
    .inner
}

/// Moves point `i`, keeping it between its neighbours in time; the first and last stay at 0 and 1.
pub fn custom_move(points: &mut [(f32, f32)], i: usize, x: f32, y: f32) {
    let Some(last) = points.len().checked_sub(1) else { return };
    if i > last {
        return;
    }
    let x = if i == 0 {
        0.0
    } else if i == last {
        1.0
    } else {
        x.clamp(points[i - 1].0 + 0.005, points[i + 1].0 - 0.005)
    };
    points[i] = (x, y.clamp(0.0, 1.0));
}

/// Adds a point in time order; false if one is already that close.
pub fn custom_add(points: &mut Vec<(f32, f32)>, x: f32, y: f32) -> bool {
    let x = x.clamp(0.0, 1.0);
    if points.iter().any(|p| (p.0 - x).abs() < 0.005) {
        return false;
    }
    let at = points.partition_point(|p| p.0 < x);
    points.insert(at, (x, y.clamp(0.0, 1.0)));
    true
}

/// Takes a point away; the ends stay, and so do two points at least.
pub fn custom_remove(points: &mut Vec<(f32, f32)>, i: usize) -> bool {
    if i == 0 || i + 1 >= points.len() {
        return false;
    }
    points.remove(i);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_edit::{Sound, Wave};

    fn ones(n: usize) -> Sound {
        let mut w = Wave::new(1000.0, 1, n);
        w.chans[0].iter_mut().for_each(|v| *v = 1.0);
        Sound::new(w)
    }

    fn spec(i: usize, o: usize, q: f32, l: f32, e: Envelope) -> FadeSpec {
        FadeSpec { in_frames: i, out_frames: o, quiet: q, loud: l, envelope: e }
    }

    #[test]
    fn a_short_fade_in_touches_only_its_stretch() {
        let mut s = ones(1000);
        s.fade_with(100, 900, &spec(200, 0, 0.0, 1.0, Envelope::Preset(Curve::Linear)));
        let c = &s.wave.chans[0];
        assert!(c[..100].iter().all(|v| *v == 1.0), "before the selection");
        assert_eq!(c[100], 0.0);
        assert!(c[150] > 0.0 && c[150] < 1.0);
        assert!((c[299] - 1.0).abs() < 1e-6);
        assert!(c[300..].iter().all(|v| *v == 1.0), "after the fade");
    }

    #[test]
    fn a_fade_out_ends_at_the_selection_s_end() {
        let mut s = ones(1000);
        s.fade_with(100, 900, &spec(0, 300, 0.0, 1.0, Envelope::Preset(Curve::Linear)));
        let c = &s.wave.chans[0];
        assert_eq!(c[899], 0.0);
        assert!(c[600] == 1.0 && c[601] < 1.0);
        assert_eq!(c[900], 1.0, "past the selection");
    }

    #[test]
    fn in_and_out_never_overlap() {
        let mut f = FadeBox::new(FadeKind::Both, 1000, 1000.0, &[], &FadeLast::default());
        assert_eq!((f.in_frames, f.out_frames), (500, 500));
        f.set_in(800);
        assert_eq!((f.in_frames, f.out_frames), (800, 200));
        f.set_out(700);
        assert_eq!((f.in_frames, f.out_frames), (300, 700));
        f.set_in(5000);
        assert!(f.in_frames + f.out_frames <= 1000);
        f.set_out(700);
        f.set_in(300);
        let c = f.covered();
        assert!(c.len() == 2 && c[0].1 <= c[1].0, "{c:?}");
        // Even forced past each other, the fade in keeps its stretch and the out gives way.
        let mut v = vec![1.0f32; 100];
        spec(80, 80, 0.0, 1.0, Envelope::Preset(Curve::Linear)).apply(&mut v);
        assert!(v[..80].windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn a_dip_to_thirty_percent_leaves_thirty_percent() {
        let mut s = ones(1000);
        s.fade_with(0, 1000, &spec(1000, 0, 0.3, 1.0, Envelope::Preset(Curve::Smooth)));
        let c = &s.wave.chans[0];
        assert!((c[0] - 0.3).abs() < 1e-6);
        assert!((c[999] - 1.0).abs() < 1e-6);
        assert!(c.iter().all(|v| *v >= 0.3 - 1e-6));
        let mut s = ones(1000);
        s.fade_with(0, 1000, &spec(0, 1000, 0.3, 1.0, Envelope::Preset(Curve::Linear)));
        assert!((s.wave.chans[0][999] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn logarithmic_is_even_in_decibels() {
        let f = spec(0, 0, 0.0, 1.0, Envelope::Preset(Curve::Log));
        assert_eq!(f.gain(0.0), 0.0);
        let db = |t: f32| 20.0 * f.gain(t).log10();
        let steps: Vec<f32> = (1..=4).map(|i| db(i as f32 / 4.0)).collect();
        for w in steps.windows(2) {
            assert!((w[1] - w[0] - 15.0).abs() < 1e-3, "{steps:?}");
        }
        assert!((f.gain(1.0) - 1.0).abs() < 1e-6);
        // With a quiet level it is even between the two.
        let g = spec(0, 0, 0.1, 1.0, Envelope::Preset(Curve::Log));
        assert!((g.gain(0.5) - 0.1f32.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn a_custom_envelope_passes_through_its_points_and_does_not_overshoot() {
        let pts = vec![(0.0, 0.0), (0.2, 0.9), (0.5, 0.92), (0.8, 0.1), (1.0, 1.0)];
        let e = Envelope::Custom(pts.clone());
        for p in &pts {
            assert!((e.at(p.0) - p.1).abs() < 1e-5, "{p:?}");
        }
        for w in pts.windows(2) {
            let (lo, hi) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
            for i in 0..=50 {
                let x = w[0].0 + (w[1].0 - w[0].0) * i as f32 / 50.0;
                let y = e.at(x);
                assert!(y >= lo - 1e-5 && y <= hi + 1e-5, "{x} {y}");
            }
        }
        // The points are edited with their ends held in time.
        let mut p = pts;
        custom_move(&mut p, 0, 0.4, 0.2);
        custom_move(&mut p, 4, 0.3, 0.7);
        assert_eq!((p[0], p[4]), ((0.0, 0.2), (1.0, 0.7)));
        custom_move(&mut p, 2, 0.95, 0.5);
        assert!(p[2].0 < p[3].0);
        assert!(custom_add(&mut p, 0.1, 0.5) && p.len() == 6 && p[1].0 == 0.1);
        assert!(!custom_remove(&mut p, 0) && !custom_remove(&mut p, 5));
        assert!(custom_remove(&mut p, 1) && p.len() == 5);
    }

    #[test]
    fn the_last_settings_come_back_and_custom_starts_from_the_shape() {
        let mut f = FadeBox::new(FadeKind::In, 100, 1000.0, &[0.5; 100], &FadeLast::default());
        f.quiet = 0.2;
        f.envelope = Envelope::Custom(f.envelope.points());
        let g = FadeBox::new(FadeKind::Out, 100, 1000.0, &[], &f.last());
        assert_eq!((g.quiet, g.envelope.clone()), (0.2, f.envelope.clone()));
        assert_eq!(Envelope::Preset(Curve::Linear).points().len(), 5);
    }
}
