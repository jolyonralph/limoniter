//! 1970s, tape deck: two amber-lit VU meters set in a brushed aluminium panel between walnut cheeks. The dials are
//! cropped so the needles' pivots sit just below the panel and only the upper arcs show. The needles move as a VU
//! meter's do: a damped swing that takes about 300 ms to reach a steady reading, overshooting it by a little.

use super::{Inputs, gradient, hash, mix};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

/// The needle's damping and natural speed, for a step to reach 99% in 300 ms and overshoot by about 1.3% (a VU
/// meter's standard asks for 300 ms, and an overshoot of 1 to 1.5%).
pub const DAMPING: f32 = 0.81;
pub const SPEED: f32 = 13.42;
/// The sound's RMS (of full scale) that reads 0 VU: loud music sits around it and kicks into the red.
pub const REFERENCE: f32 = 0.2;
/// The needle's swing, from the left peg (0) to +3 VU (1); a little past that it meets the right peg.
const RIGHT_PEG: f32 = 1.06;
/// The needle's swing either side of upright, in degrees.
const SWING: f32 = 49.0;
/// How much of the sound one reading looks at, in seconds.
const WINDOW: f32 = 0.025;

/// Where on the scale a VU reading sits: VU meters read voltage, so -20 VU is a tenth of the way to 0 VU.
pub fn deflection_of_vu(vu: f32) -> f32 {
    10f32.powf((vu - 3.0) / 20.0)
}

/// Where the needle is heading for a sound this loud (its RMS, of full scale).
pub fn deflection_of_rms(rms: f32) -> f32 {
    (rms / REFERENCE * deflection_of_vu(0.0)).min(RIGHT_PEG + 0.2)
}

/// A needle with weight: it accelerates towards its reading and is damped as it gets there.
#[derive(Clone, Copy, Debug, Default)]
pub struct Needle {
    pub at: f32,
    pub speed: f32,
}

impl Needle {
    pub fn step(&mut self, target: f32, dt: f32) {
        // Small steps, so the swing is the same whatever the frame rate.
        let steps = (dt / 0.001).ceil().max(1.0) as usize;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let pull = SPEED * SPEED * (target - self.at) - 2.0 * DAMPING * SPEED * self.speed;
            self.speed += pull * h;
            self.at += self.speed * h;
            if self.at < 0.0 {
                self.at = 0.0;
                self.speed = self.speed.max(0.0);
            } else if self.at > RIGHT_PEG {
                self.at = RIGHT_PEG;
                self.speed = self.speed.min(0.0);
            }
        }
    }

    fn resting(&self, target: f32) -> bool {
        (self.at - target.min(RIGHT_PEG)).abs() < 1e-3 && self.speed.abs() < 1e-2
    }
}

/// The two meters, and their peak lamps.
#[derive(Debug, Default)]
pub struct Meters {
    pub needles: [Needle; 2],
    targets: [f32; 2],
    /// How brightly each peak lamp is lit, fading after a peak.
    lamps: [f32; 2],
}

impl Meters {
    pub fn advance(&mut self, inputs: &Inputs, dt: f32) {
        let n = ((inputs.rate as f32 * WINDOW) as usize).max(1);
        for c in 0..2 {
            let samples = inputs.samples[c];
            self.targets[c] = if inputs.playing { deflection_of_rms(super::rms(samples, n)) } else { 0.0 };
            self.needles[c].step(self.targets[c], dt);
            self.lamps[c] = if inputs.playing && super::peak(samples, n) > 0.89 { 1.0 } else { (self.lamps[c] - dt * 4.0).max(0.0) };
        }
    }

    pub fn settling(&self) -> bool {
        self.needles.iter().zip(self.targets).any(|(n, t)| !n.resting(t)) || self.lamps.iter().any(|l| *l > 0.0)
    }

    /// How brightly a channel's peak lamp is lit.
    pub fn lamp(&self, channel: usize) -> f32 {
        self.lamps[channel.min(1)]
    }
}

const AMBER_EDGE: Color32 = Color32::from_rgb(196, 118, 34);
const AMBER_GLOW: Color32 = Color32::from_rgb(255, 216, 146);
const INK: Color32 = Color32::from_rgb(28, 18, 10);
const RED: Color32 = Color32::from_rgb(196, 30, 22);

pub fn paint(painter: &Painter, rect: Rect, meters: &Meters) {
    let h = rect.height();
    let cheek = (h * 0.3).clamp(8.0, 22.0);
    let left_wood = Rect::from_min_max(rect.min, pos2(rect.left() + cheek, rect.bottom()));
    let right_wood = Rect::from_min_max(pos2(rect.right() - cheek, rect.top()), rect.max);
    let panel = Rect::from_min_max(pos2(left_wood.right(), rect.top()), pos2(right_wood.left(), rect.bottom()));
    wood(painter, left_wood, 0);
    wood(painter, right_wood, 7);
    aluminium(painter, panel);
    let half = panel.width() / 2.0;
    let window_h = (h - 10.0).max(12.0);
    for c in 0..2 {
        let area = Rect::from_min_size(pos2(panel.left() + half * c as f32, panel.top()), vec2(half, h));
        let width = (window_h * 3.3).min(area.width() - 30.0).max((area.width() - 8.0).min(window_h * 1.2));
        let window = Rect::from_center_size(area.center(), vec2(width, window_h));
        meter(painter, window, meters.needles[c].at, if c == 0 { crate::i18n::tr("Left") } else { crate::i18n::tr("Right") });
        // The peak lamp, labelled as a lamp: it lights by itself and isn't something to press.
        let lamp = pos2(window.right() + 12.0, window.top() + 8.0);
        if lamp.x + 9.0 < area.right() {
            led(painter, lamp, meters.lamps[c]);
            painter.text(lamp + vec2(0.0, 6.0), egui::Align2::CENTER_TOP, crate::i18n::tr("Peak"), egui::FontId::proportional(7.5), Color32::from_rgb(96, 98, 104));
        }
    }
}

/// A walnut end cheek: warm brown with a darker grain.
fn wood(painter: &Painter, rect: Rect, seed: u32) {
    let mut mesh = egui::Mesh::default();
    gradient(&mut mesh, rect, Color32::from_rgb(112, 68, 38), Color32::from_rgb(74, 42, 22));
    painter.add(mesh);
    let lines = 5;
    for i in 0..lines {
        let x0 = rect.left() + rect.width() * (i as f32 + 0.5) / lines as f32;
        let wobble = (hash(seed + i) % 100) as f32 / 100.0;
        let points: Vec<Pos2> = (0..=8)
            .map(|k| {
                let y = rect.top() + rect.height() * k as f32 / 8.0;
                pos2(x0 + (k as f32 * 0.9 + wobble * 6.0).sin() * rect.width() * 0.08, y)
            })
            .collect();
        painter.line(points, Stroke::new(0.8, Color32::from_rgba_unmultiplied(48, 26, 12, 120)));
    }
    painter.line_segment([rect.left_top(), rect.left_bottom()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 90)));
    painter.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 90)));
}

/// Brushed aluminium: a soft gradient crossed by fine lines.
pub(super) fn aluminium(painter: &Painter, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    gradient(&mut mesh, rect, Color32::from_rgb(220, 221, 224), Color32::from_rgb(166, 169, 175));
    painter.add(mesh);
    let mut y = rect.top() + 1.0;
    let mut i = 0;
    while y < rect.bottom() {
        let h = hash(i + 101);
        let alpha = 8 + (h % 14) as u8;
        let colour = if h & 0x100 == 0 { Color32::from_rgba_unmultiplied(255, 255, 255, alpha) } else { Color32::from_rgba_unmultiplied(0, 0, 0, alpha / 2) };
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(0.6, colour));
        y += 1.5;
        i += 1;
    }
    painter.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 150)));
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 80)));
}

/// A peak lamp, lit by `on` (0 to 1).
pub(super) fn led(painter: &Painter, at: Pos2, on: f32) {
    if on > 0.0 {
        painter.circle_filled(at, 6.0, Color32::from_rgba_unmultiplied(255, 60, 30, (on * 70.0) as u8));
    }
    painter.circle_filled(at, 2.4, mix(Color32::from_rgb(92, 24, 18), Color32::from_rgb(255, 72, 40), on));
}

/// One meter: its bezel, its lit face, the scale, the needle, and the glass over them.
pub(super) fn meter(painter: &Painter, window: Rect, at: f32, side: &str) {
    painter.rect_filled(window.expand(2.0), 2.0, Color32::from_rgb(30, 24, 20));
    let face = painter.with_clip_rect(window.intersect(painter.clip_rect()));
    let wh = window.height();
    // The lamp behind the face is low in the middle, so the face is brightest there and amber at its edges.
    let lamp = pos2(window.center().x, window.bottom() + wh * 0.15);
    let reach = window.width().max(wh) * 0.62;
    let mut mesh = egui::Mesh::default();
    let (nx, ny) = (12, 5);
    for j in 0..=ny {
        for i in 0..=nx {
            let p = pos2(window.left() + window.width() * i as f32 / nx as f32, window.top() + wh * j as f32 / ny as f32);
            let glow = (1.0 - p.distance(lamp) / reach).clamp(0.0, 1.0).powf(1.2);
            mesh.colored_vertex(p, mix(AMBER_EDGE, AMBER_GLOW, glow));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = (j * (nx + 1) + i) as u32;
            let b = a + (nx + 1) as u32;
            mesh.add_triangle(a, a + 1, b);
            mesh.add_triangle(a + 1, b + 1, b);
        }
    }
    face.add(mesh);
    // The dial: its pivot is below the window, so only the top of the arc shows.
    let pivot = pos2(window.center().x, window.bottom() + wh * 0.9);
    let r = wh * 1.55;
    let angle = |f: f32| (-SWING + f * 2.0 * SWING).to_radians();
    let on_arc = |f: f32, radius: f32| {
        let a = angle(f);
        pos2(pivot.x + radius * a.sin(), pivot.y - radius * a.cos())
    };
    let red_from = deflection_of_vu(0.0);
    let arc = |from: f32, to: f32, radius: f32| -> Vec<Pos2> { (0..=24).map(|k| on_arc(from + (to - from) * k as f32 / 24.0, radius)).collect() };
    face.line(arc(0.0, red_from, r), Stroke::new(1.0, INK));
    face.line(arc(red_from, 1.0, r + 1.2), Stroke::new(3.0, RED));
    face.line(arc(red_from, 1.0, r), Stroke::new(1.0, INK));
    let font = egui::FontId::proportional((wh * 0.17).clamp(7.0, 10.0));
    for (vu, label) in [(-20.0, Some("20")), (-10.0, Some("10")), (-7.0, Some("7")), (-5.0, Some("5")), (-3.0, Some("3")), (-2.0, None), (-1.0, None), (0.0, Some("0")), (1.0, None), (2.0, None), (3.0, Some("3"))] {
        let f = deflection_of_vu(vu);
        let colour = if vu > 0.0 { RED } else { INK };
        let long = if label.is_some() { 5.0 } else { 3.0 };
        face.line_segment([on_arc(f, r), on_arc(f, r + long)], Stroke::new(if label.is_some() { 1.1 } else { 0.8 }, colour));
        if let Some(text) = label {
            face.text(on_arc(f, r + long + 4.0), egui::Align2::CENTER_CENTER, text, font.clone(), colour);
        }
    }
    // Finer marks between -20 and -10, and the signs at either end.
    for vu in [-15.0, -12.0] {
        let f = deflection_of_vu(vu);
        face.line_segment([on_arc(f, r), on_arc(f, r + 2.5)], Stroke::new(0.7, INK));
    }
    face.text(on_arc(deflection_of_vu(-20.0) - 0.05, r + 9.0), egui::Align2::CENTER_CENTER, "\u{2212}", font.clone(), INK);
    face.text(on_arc(1.05, r + 9.0), egui::Align2::CENTER_CENTER, "+", font.clone(), RED);
    face.text(pos2(pivot.x, window.bottom() - wh * 0.3), egui::Align2::CENTER_CENTER, crate::i18n::tr("VU"), egui::FontId::proportional((wh * 0.24).clamp(9.0, 14.0)), Color32::from_rgb(70, 40, 16));
    face.text(pos2(window.left() + 5.0, window.top() + 3.0), egui::Align2::LEFT_TOP, side, egui::FontId::proportional((wh * 0.15).clamp(7.0, 9.5)), Color32::from_rgb(98, 58, 22));
    // The needle, tapering to its tip, with a soft shadow on the face below it.
    let tip_f = at.clamp(0.0, RIGHT_PEG);
    let (tip, base_dir) = (on_arc(tip_f, r + 4.0), angle(tip_f));
    let across = vec2(base_dir.cos(), base_dir.sin());
    let needle = |offset: egui::Vec2, colour: Color32| egui::Shape::convex_polygon(vec![pivot + across * 1.3 + offset, tip + across * 0.35 + offset, tip - across * 0.35 + offset, pivot - across * 1.3 + offset], colour, Stroke::NONE);
    face.add(needle(vec2(2.0, 1.5), Color32::from_rgba_unmultiplied(60, 30, 0, 60)));
    face.add(needle(egui::Vec2::ZERO, Color32::from_rgb(22, 16, 12)));
    // The glass: a glare across the top, and the bezel's shadow just inside it.
    let mut glare = egui::Mesh::default();
    gradient(&mut glare, Rect::from_min_max(window.min, pos2(window.right(), window.top() + wh * 0.45)), Color32::from_rgba_unmultiplied(255, 255, 255, 46), Color32::from_rgba_unmultiplied(255, 255, 255, 0));
    face.add(glare);
    face.line_segment([window.left_top() + vec2(0.0, 0.5), window.right_top() + vec2(0.0, 0.5)], Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 90)));
}
