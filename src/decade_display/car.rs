//! 2000s, car stereo: a detachable faceplate in glossy black, a volume knob, preset buttons, and an electric-blue
//! dot-matrix display where the spectrum is a city skyline at night. Every so often, for reasons known only to the
//! maker, a tiny pixel dolphin leaps across it.

use super::{Inputs, gradient, hash};
use eframe::egui::{self, Color32, Painter, Rect, Stroke, pos2, vec2};

/// How long the dolphin is in the air, in seconds.
pub const LEAP_SECONDS: f32 = 2.6;
/// The shortest and longest wait between leaps, in seconds of playing.
pub const SOONEST: f32 = 20.0;
pub const LATEST: f32 = 60.0;

/// When the dolphin leaps: at random, from a seeded generator, every 20 to 60 seconds of playing.
#[derive(Clone, Debug)]
pub struct Dolphin {
    seed: u64,
    /// Seconds of playing until the next leap.
    pub until_next: f32,
    /// Seconds into the leap under way.
    pub leap: Option<f32>,
}

impl Dolphin {
    pub fn new(seed: u64) -> Dolphin {
        let mut dolphin = Dolphin { seed: (seed ^ 0x9E37_79B9_7F4A_7C15).max(1), until_next: 0.0, leap: None };
        dolphin.until_next = dolphin.wait();
        dolphin
    }

    /// The next number from the generator (xorshift*), as a fraction from 0 to 1.
    fn unit(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn wait(&mut self) -> f32 {
        SOONEST + (LATEST - SOONEST) * self.unit()
    }

    /// Moves on by `dt` seconds. The wait only counts down while playing; a leap under way finishes either way (a
    /// dolphin doesn't stop in mid-air). Says whether a leap began.
    pub fn advance(&mut self, dt: f32, playing: bool) -> bool {
        if let Some(t) = &mut self.leap {
            *t += dt;
            if *t >= LEAP_SECONDS {
                self.leap = None;
            }
        }
        if !playing {
            return false;
        }
        self.until_next -= dt;
        if self.until_next > 0.0 {
            return false;
        }
        self.leap = Some(-self.until_next);
        self.until_next += self.wait();
        true
    }

    pub fn leaping(&self) -> bool {
        self.leap.is_some()
    }

    pub fn leap_now(&mut self) {
        self.leap = Some(0.0);
    }
}

/// A building of the skyline, in the display's dots: where it starts, how wide and how tall it is, and how high its
/// peak light hangs (0 for none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Building {
    pub x: usize,
    pub width: usize,
    pub height: usize,
    pub light: usize,
}

/// The skyline for some bands across `columns` dots and `rows` high, low notes at the left. Each building stands on
/// the band under its middle: as many rows as that band's level of the whole height, but never lower than its own
/// few floors, so the city is still there in the quiet. Its peak shows as a light hanging above it.
pub fn skyline(levels: &[f32], peaks: &[f32], columns: usize, rows: usize, seed: u32) -> Vec<Building> {
    let mut out = Vec::new();
    let mut x = 0;
    let mut i = 0;
    while x + 2 <= columns {
        let h = hash(seed.wrapping_add(i));
        let width = (2 + (h % 3) as usize).min(columns - x);
        let floors = (1 + (h >> 8) % 3) as usize;
        let middle = (x as f32 + width as f32 / 2.0) / columns as f32;
        let band = ((middle * levels.len() as f32) as usize).min(levels.len().saturating_sub(1));
        let level = levels.get(band).copied().unwrap_or(0.0);
        let height = (level.clamp(0.0, 1.0) * rows as f32).round().max(floors.min(rows) as f32) as usize;
        let peak = (peaks.get(band).copied().unwrap_or(0.0).clamp(0.0, 1.0) * rows as f32).round() as usize;
        out.push(Building { x, width, height, light: if peak > height { peak } else { 0 } });
        x += width + 1;
        i += 1;
    }
    out
}

/// The dolphin, facing right, as the display's dots: the dorsal fin, the body and beak, the tail's flukes at the
/// left and a flipper beneath.
const DOLPHIN: [&str; 5] = ["......#.....", "....####....", "#.#########.", ".###########", "#....##....."];

/// The dolphin's dots, tilted nose up as it rises and nose down as it falls (`tilt` from -1 to 1), as (column, row
/// from the top).
fn dolphin_dots(tilt: f32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for (r, line) in DOLPHIN.iter().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            if ch == '#' {
                let lift = ((c as f32 - 5.5) * 0.35 * tilt).round() as i32;
                out.push((c as i32, r as i32 - lift));
            }
        }
    }
    out
}

const BLUE: Color32 = Color32::from_rgb(64, 186, 255);
const BLUE_DIM: Color32 = Color32::from_rgb(28, 112, 206);
const LIGHT: Color32 = Color32::from_rgb(200, 240, 255);

pub fn paint(painter: &Painter, rect: Rect, inputs: &Inputs, dolphin: &Dolphin) {
    let h = rect.height();
    // The glossy black bezel, and the detachable faceplate set in it.
    painter.rect_filled(rect, h * 0.18, Color32::from_rgb(8, 9, 12));
    let plate = rect.shrink(3.0);
    painter.rect(plate, h * 0.15, Color32::from_rgb(18, 20, 25), Stroke::new(1.0, Color32::from_rgb(46, 50, 60)), egui::StrokeKind::Inside);
    let mut gloss = egui::Mesh::default();
    gradient(&mut gloss, Rect::from_min_max(plate.min + vec2(h * 0.15, 1.0), pos2(plate.right() - h * 0.15, plate.center().y)), Color32::from_rgba_unmultiplied(255, 255, 255, 30), Color32::from_rgba_unmultiplied(255, 255, 255, 0));
    painter.add(gloss);
    // The volume knob at the left.
    let knob_r = (h * 0.32).max(6.0);
    let knob = pos2(plate.left() + knob_r + h * 0.16, plate.center().y);
    painter.circle(knob, knob_r, Color32::from_rgb(34, 37, 44), Stroke::new(1.2, Color32::from_rgb(70, 76, 90)));
    painter.circle_filled(knob, knob_r * 0.72, Color32::from_rgb(24, 26, 31));
    let dial = (-135f32).to_radians();
    painter.circle_filled(knob + vec2(dial.sin(), -dial.cos()) * knob_r * 0.5, 1.6, BLUE);
    painter.line(
        (0..=10).map(|k| knob + vec2((-2.2 + k as f32 * 0.14).cos(), (-2.2 + k as f32 * 0.14).sin()) * (knob_r - 1.5)).collect(),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 50)),
    );
    // The release button and the presets at the right, if there's room.
    let presets_w = if rect.width() > 420.0 { h * 1.25 } else { 0.0 };
    let release = Rect::from_min_size(pos2(plate.right() - h * 0.16 - h * 0.34, plate.top() + h * 0.14), vec2(h * 0.34, h * 0.2));
    painter.rect_filled(release, 2.0, Color32::from_rgb(40, 44, 52));
    let mark = release.center();
    let s = release.height() * 0.28;
    painter.add(egui::Shape::convex_polygon(vec![mark + vec2(0.0, -s), mark + vec2(s * 1.2, s * 0.4), mark + vec2(-s * 1.2, s * 0.4)], Color32::from_rgb(150, 160, 178), Stroke::NONE));
    if presets_w > 0.0 {
        let size = vec2(presets_w / 3.0 - 3.0, h * 0.2);
        for n in 0..6 {
            let at = pos2(release.left() - presets_w - 8.0 + (n % 3) as f32 * (size.x + 3.0), plate.top() + h * 0.22 + (n / 3) as f32 * (size.y + h * 0.12));
            let button = Rect::from_min_size(at, size);
            painter.rect(button, 2.0, Color32::from_rgb(30, 33, 40), Stroke::new(0.8, Color32::from_rgba_unmultiplied(64, 160, 255, 60)), egui::StrokeKind::Inside);
            painter.text(button.center(), egui::Align2::CENTER_CENTER, format!("{}", n + 1), egui::FontId::proportional((h * 0.13).clamp(7.0, 9.0)), Color32::from_rgb(130, 146, 168));
        }
    }
    let right_end = if presets_w > 0.0 { release.left() - presets_w - 16.0 } else { release.left() - 8.0 };
    let display = Rect::from_min_max(pos2(knob.x + knob_r + h * 0.2, plate.top() + h * 0.16), pos2(right_end, plate.bottom() - h * 0.16));
    if display.width() < 20.0 {
        return;
    }
    dot_matrix(painter, display, inputs, dolphin);
}

/// The display: dark navy behind a grid of unlit dots, the skyline lit in blue over it, and the dolphin if it's leaping.
fn dot_matrix(painter: &Painter, display: Rect, inputs: &Inputs, dolphin: &Dolphin) {
    let background = Color32::from_rgb(2, 9, 20);
    painter.rect(display, 3.0, background, Stroke::new(1.0, Color32::from_rgb(14, 44, 76)), egui::StrokeKind::Outside);
    let pitch = (display.height() / 14.0).max(2.0);
    let rows = ((display.height() - 2.0) / pitch).floor().max(4.0) as usize;
    let columns = ((display.width() - 2.0) / pitch).floor().max(8.0) as usize;
    let origin = pos2(display.center().x - columns as f32 * pitch / 2.0, display.center().y + rows as f32 * pitch / 2.0);
    // The unlit dots: the dots' colour across the whole, crossed by lines of the background between them.
    let grid = Rect::from_min_max(pos2(origin.x, origin.y - rows as f32 * pitch), pos2(origin.x + columns as f32 * pitch, origin.y));
    painter.rect_filled(grid, 0.0, Color32::from_rgb(9, 28, 48));
    let gap = (pitch * 0.25).max(0.6);
    for c in 0..=columns {
        let x = origin.x + c as f32 * pitch - gap / 2.0;
        painter.line_segment([pos2(x, grid.top()), pos2(x, grid.bottom())], Stroke::new(gap, background));
    }
    for r in 0..=rows {
        let y = origin.y - r as f32 * pitch - gap / 2.0;
        painter.line_segment([pos2(grid.left(), y), pos2(grid.right(), y)], Stroke::new(gap, background));
    }
    let dot = |c: i32, r: i32| Rect::from_min_size(pos2(origin.x + c as f32 * pitch + gap / 2.0, origin.y - (r + 1) as f32 * pitch + gap / 2.0), vec2(pitch - gap, pitch - gap));
    // The left channel's city, a gap, and the right's.
    let half = columns / 2;
    let mut glow = egui::Mesh::default();
    let mut lit = egui::Mesh::default();
    for (c, from, width) in [(0, 0, half.saturating_sub(1)), (1, half + 1, columns - half - 1)] {
        let band = inputs.bands[c];
        for b in skyline(&band.levels, &band.peaks, width, rows - 1, c as u32 * 7919) {
            let x0 = (from + b.x) as i32;
            glow.add_colored_rect(Rect::from_min_max(dot(x0, b.height as i32 - 1).min, dot(x0 + b.width as i32 - 1, 0).max).expand(pitch * 0.7), Color32::from_rgba_unmultiplied(40, 140, 255, 22));
            for y in 0..b.height {
                for x in 0..b.width {
                    let edge = x == 0 || x + 1 == b.width || y + 1 == b.height;
                    let window = y % 2 == 1 && (x + y / 2 + b.x) % 2 == 1;
                    if edge {
                        lit.add_colored_rect(dot(x0 + x as i32, y as i32), BLUE);
                    } else if window {
                        lit.add_colored_rect(dot(x0 + x as i32, y as i32), BLUE_DIM);
                    }
                }
            }
            if b.light > 0 {
                lit.add_colored_rect(dot(x0 + (b.width / 2) as i32, b.light as i32 - 1), LIGHT);
            }
        }
    }
    painter.add(glow);
    painter.add(lit);
    if let Some(t) = dolphin.leap {
        let progress = (t / LEAP_SECONDS).clamp(0.0, 1.0);
        let x = -12.0 + progress * (columns as f32 + 12.0);
        // Up from below the skyline and back into it, its fin just under the top at the height of the leap.
        let height = 4.0 * progress * (1.0 - progress) * (rows as f32 - 4.0) - 3.0;
        let tilt = ((0.5 - progress) * 2.6).clamp(-1.0, 1.0);
        let mut sprite = egui::Mesh::default();
        let mut put = |col: i32, row: i32, colour: Color32| {
            if col >= 0 && (col as usize) < columns && row >= 0 && (row as usize) < rows {
                sprite.add_colored_rect(dot(col, row).expand(gap * 0.3), colour);
            }
        };
        for (c, r) in dolphin_dots(tilt) {
            put(x.round() as i32 + c, height.round() as i32 + 4 - r, Color32::from_rgb(230, 250, 255));
        }
        // A splash where it leaves the city and where it comes back down: drops thrown up, then gone.
        let x_at = |p: f32| -12.0 + p * (columns as f32 + 12.0) + 6.0;
        for at in [0.12f32, 0.88] {
            let near = 1.0 - (progress - at).abs() / 0.1;
            if near > 0.0 {
                let (x0, rise) = (x_at(at).round() as i32, (near * 2.0).round() as i32);
                for (dx, dy) in [(-3, 0), (-2, 1), (0, 2), (2, 1), (3, 0)] {
                    put(x0 + dx, dy * rise / 2, Color32::from_rgb(170, 225, 255));
                }
            }
        }
        painter.add(sprite);
    }
    // A sheen across the display's glass.
    let mut sheen = egui::Mesh::default();
    gradient(&mut sheen, Rect::from_min_max(display.min, pos2(display.right(), display.top() + display.height() * 0.4)), Color32::from_rgba_unmultiplied(160, 210, 255, 18), Color32::from_rgba_unmultiplied(160, 210, 255, 0));
    painter.add(sheen);
}
