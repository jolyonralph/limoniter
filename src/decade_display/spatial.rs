//! 2020s, spatial audio: a luminous, iridescent ribbon floating in smoked glass. Bass makes it billow, treble sends
//! fine ripples along its edges, and stereo pulls it into two strands, which merge as the sound nears mono. In the
//! corner, one label of great self-importance.

use super::{Inputs, ease, ribbon_strip};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, ecolor::Hsva, pos2, vec2};

/// The look's own label, part of the joke: kept in English capitals, never translated.
const LABEL: &str = "SPATIAL ENGINE";

/// How far apart the two channels are, from 0 (the same sound: mono, or silence) to 1 (wide stereo, or one channel
/// alone): the side's share of the sound (its difference) against the mid's (what they share), eased at both ends so
/// the strands part and merge smoothly.
pub fn separation(left: &[f32], right: &[f32]) -> f32 {
    let (mut mid, mut side) = (0.0f64, 0.0f64);
    for (l, r) in left.iter().zip(right) {
        let (m, s) = (f64::from(l + r) * 0.5, f64::from(l - r) * 0.5);
        mid += m * m;
        side += s * s;
    }
    if side <= 1e-12 || mid + side <= 1e-9 {
        return 0.0;
    }
    // One channel alone, or two unrelated, have as much side as mid: a ratio of about 0.7, which counts as wide.
    let ratio = ((side / (mid + side)).sqrt() / 0.55).min(1.0) as f32;
    ratio * ratio * (3.0 - 2.0 * ratio)
}

/// The bass (the lowest quarter of the bands) and the treble (the highest third), each 0 to 1, of both channels.
pub fn bass_and_treble(bands: [&[f32]; 2]) -> (f32, f32) {
    let mean = |from: f32, to: f32| {
        let mut sum = 0.0;
        let mut n = 0;
        for levels in bands {
            let len = levels.len();
            let (a, b) = ((from * len as f32) as usize, ((to * len as f32).ceil() as usize).min(len));
            sum += levels[a.min(b)..b].iter().sum::<f32>();
            n += b.saturating_sub(a);
        }
        if n == 0 { 0.0 } else { sum / n as f32 }
    };
    (mean(0.0, 0.25), mean(2.0 / 3.0, 1.0))
}

/// The ribbon's swells, eased towards what the sound asks for.
#[derive(Debug, Default)]
pub struct Ribbon {
    pub bass: f32,
    pub treble: f32,
    pub separation: f32,
    pub loudness: f32,
    targets: [f32; 4],
    /// Seconds of playing: what moves the ribbon along. It stands still when nothing plays.
    time: f32,
}

impl Ribbon {
    pub fn advance(&mut self, inputs: &Inputs, dt: f32) {
        self.targets = if inputs.playing {
            let (bass, treble) = bass_and_treble([&inputs.bands[0].levels, &inputs.bands[1].levels]);
            let all: Vec<f32> = inputs.bands.iter().flat_map(|b| b.levels.iter().copied()).collect();
            let loudness = if all.is_empty() { 0.0 } else { all.iter().sum::<f32>() / all.len() as f32 };
            let n = (inputs.rate as usize / 20).max(64);
            let tail = |s: &'_ [f32]| -> Vec<f32> { s[s.len().saturating_sub(n)..].to_vec() };
            [bass, treble, separation(&tail(inputs.samples[0]), &tail(inputs.samples[1])), loudness]
        } else {
            [0.0; 4]
        };
        // Swells come quickly and go slowly; the strands part and merge at an even pace.
        let swell = |value: &mut f32, to: f32| ease(value, to, if to > *value { 0.08 } else { 0.35 }, dt);
        swell(&mut self.bass, self.targets[0]);
        swell(&mut self.treble, self.targets[1]);
        swell(&mut self.loudness, self.targets[3]);
        ease(&mut self.separation, self.targets[2], 0.3, dt);
        if inputs.playing {
            self.time += dt;
        }
    }

    pub fn settling(&self) -> bool {
        [self.bass, self.treble, self.separation, self.loudness].iter().zip(self.targets).any(|(now, to)| (now - to).abs() > 0.003)
    }
}

pub fn paint(painter: &Painter, rect: Rect, ribbon: &Ribbon, playing: bool) {
    let radius = (rect.height() * 0.2).min(12.0);
    // Smoked glass: nearly black, a little lighter at the top, with a fine rim of light.
    painter.rect_filled(rect, radius, Color32::from_rgb(10, 11, 16));
    let mut haze = egui::Mesh::default();
    super::gradient(&mut haze, Rect::from_min_max(rect.min + vec2(radius, 1.0), pos2(rect.right() - radius, rect.center().y)), Color32::from_rgba_unmultiplied(120, 130, 170, 22), Color32::from_rgba_unmultiplied(120, 130, 170, 0));
    painter.add(haze);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 210, 255, 34)), egui::StrokeKind::Inside);
    let h = rect.height();
    let t = ribbon.time;
    let pad = radius + 4.0;
    let (x0, width) = (rect.left() + pad, (rect.width() - pad * 2.0).max(10.0));
    let middle = rect.center().y + h * 0.04;
    let samples = ((width / 5.0) as usize).clamp(40, 260);
    let mut glow = egui::Mesh::default();
    let mut core = egui::Mesh::default();
    // Two strands; with nothing between the channels they lie one on the other as a single ribbon.
    let together = 0.6 + 0.4 * (ribbon.separation * 3.0).min(1.0);
    for strand in [-1.0f32, 1.0] {
        let mut glow_edges = Vec::with_capacity(samples + 1);
        let mut core_edges = Vec::with_capacity(samples + 1);
        let mut feather_edges = Vec::with_capacity(samples * 2 + 2);
        for i in 0..=samples {
            let u = i as f32 / samples as f32;
            let x = x0 + u * width;
            // It tapers to nothing at either end, floating free of the glass.
            let taper = (u * std::f32::consts::PI).sin().max(0.0).powf(0.7);
            let tau = std::f32::consts::TAU;
            let billow = taper * h * ((0.06 + 0.26 * ribbon.bass) * (tau * 0.9 * u + 1.7 * t + strand * 0.5 * ribbon.separation).sin() + 0.05 * (tau * 2.2 * u - 0.9 * t).sin());
            let apart = strand * ribbon.separation * h * 0.2 * taper * (0.75 + 0.25 * (tau * 1.4 * u + 0.8 * t + strand).sin());
            let y = middle + billow + apart;
            // It twists as it goes, narrowing where it turns edge-on and catching the light where it faces out.
            let twist = (tau * (0.8 * u + strand * 0.13) + 0.6 * t).cos();
            let thick = taper * (h * 0.05 + h * 0.08 * ribbon.loudness) * (0.22 + 0.78 * twist.abs()) + 0.4;
            let ripple = |speed: f32, waves: f32, phase: f32| ribbon.treble * h * 0.05 * taper * (tau * waves * u - speed * t + phase).sin();
            let top = y - thick + ripple(7.0, 16.0, strand);
            let bottom = y + thick + ripple(9.0, 13.0, 2.0 * strand);
            let hue = (0.52 + 0.3 * u + 0.1 * twist + 0.04 * (0.4 * t).sin() + strand * 0.06 * ribbon.separation).rem_euclid(1.0);
            let shine = 1.0 - twist.abs();
            let edge = |hue: f32, alpha: f32| Color32::from(Hsva::new(hue.rem_euclid(1.0), 0.45 + 0.45 * shine, 1.0, alpha * together));
            core_edges.push((pos2(x, top), pos2(x, bottom), edge(hue, 0.95), edge(hue + 0.09, 0.82)));
            // A pixel's feather either side, so the edges are smooth rather than stepped.
            feather_edges.push((pos2(x, top - 1.0), pos2(x, top), edge(hue, 0.0), edge(hue, 0.95)));
            feather_edges.push((pos2(x, bottom), pos2(x, bottom + 1.0), edge(hue + 0.09, 0.82), edge(hue + 0.09, 0.0)));
            let spread = thick * 1.8 + h * 0.05;
            glow_edges.push((pos2(x, y - spread), pos2(x, y + spread), edge(hue, 0.0), edge(hue + 0.05, 0.0)));
            glow_edges.push((pos2(x, y), pos2(x, y), edge(hue + 0.02, 0.22), edge(hue + 0.02, 0.22)));
        }
        // The glow fades from the ribbon out to nothing, above and below.
        let above: Vec<(Pos2, Pos2, Color32, Color32)> = glow_edges.chunks(2).map(|p| (p[0].0, p[1].0, p[0].2, p[1].2)).collect();
        let below: Vec<(Pos2, Pos2, Color32, Color32)> = glow_edges.chunks(2).map(|p| (p[1].1, p[0].1, p[1].3, p[0].3)).collect();
        ribbon_strip(&mut glow, &above);
        ribbon_strip(&mut glow, &below);
        ribbon_strip(&mut core, &core_edges);
        let (over, under): (Vec<_>, Vec<_>) = feather_edges.chunks(2).map(|p| (p[0], p[1])).unzip();
        ribbon_strip(&mut core, &over);
        ribbon_strip(&mut core, &under);
    }
    painter.add(glow);
    painter.add(core);
    // The label, spaced out, with its dot lit while it plays.
    let font = egui::FontId::proportional((h * 0.13).clamp(7.0, 9.5));
    let mut at = pos2(rect.left() + radius + 10.0, rect.top() + h * 0.12 + 4.0);
    let dot = if playing { Color32::from_rgb(110, 230, 255) } else { Color32::from_rgb(90, 96, 110) };
    if playing {
        painter.circle_filled(at, 4.0, Color32::from_rgba_unmultiplied(110, 230, 255, 40));
    }
    painter.circle_filled(at, 1.8, dot);
    at.x += 8.0;
    for ch in LABEL.chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), Color32::from_rgba_unmultiplied(225, 230, 245, 150));
        let w = galley.size().x;
        painter.galley(pos2(at.x, at.y - galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
        at.x += w + font.size * 0.32;
    }
}
