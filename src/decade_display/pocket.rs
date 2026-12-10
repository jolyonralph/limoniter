//! 2010s, pocket player: the calm of a touch-screen music app. Frosted glass tinted by the album's cover, a hairline
//! white waveform with a soft reflection underneath, and a fixed playhead in the middle. What's just been heard
//! appears at the playhead and scrolls away to the left; the right is the part not yet heard, a faint dotted line.

use super::gradient;
use eframe::egui::{self, Color32, Painter, Rect, Stroke, pos2, vec2};
use std::collections::VecDeque;

/// Each column of the waveform is this long.
pub const COLUMN_SECONDS: f32 = 1.0 / 30.0;
/// The most columns kept: more than the widest strip shows.
pub const MOST_COLUMNS: usize = 600;
/// The columns are this far apart, in points.
pub const PITCH: f32 = 3.0;

/// The waveform's history: how loud each column was, the newest first.
#[derive(Debug, Default)]
pub struct Waveform {
    columns: VecDeque<f32>,
    /// Time played that hasn't made a whole column yet.
    owed: f32,
}

impl Waveform {
    /// Takes up the sound played in the last `dt` seconds, a column for each thirtieth of a second. Paused, nothing
    /// moves.
    pub fn advance(&mut self, samples: [&[f32]; 2], rate: u32, dt: f32, playing: bool) {
        if !playing {
            self.owed = 0.0;
            return;
        }
        self.owed += dt;
        let due = (self.owed / COLUMN_SECONDS).floor() as usize;
        self.owed -= due as f32 * COLUMN_SECONDS;
        let per = ((rate as f32 * COLUMN_SECONDS) as usize).max(1);
        let len = samples[0].len().min(samples[1].len());
        // Oldest first, each from its own stretch of the latest sound (the last stretch kept, if they go further back).
        for back in (0..due).rev() {
            let end = len.saturating_sub(back * per).max(per.min(len));
            let start = end.saturating_sub(per);
            let loudest = (start..end).map(|i| ((samples[0][i] + samples[1][i]) * 0.5).abs()).fold(0.0, f32::max);
            // A gentle curve, so quiet passages still show.
            self.push(loudest.min(1.0).powf(0.6));
        }
    }

    pub fn push(&mut self, level: f32) {
        self.columns.push_front(level.clamp(0.0, 1.0));
        self.columns.truncate(MOST_COLUMNS);
    }

    /// The columns that show to the left of the playhead at `centre` (as far as `left`), the newest first, each with
    /// where it's drawn: the newest at the playhead, each older one `PITCH` further left.
    pub fn placed(&self, centre: f32, left: f32) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.columns.iter().enumerate().map(move |(age, level)| (centre - age as f32 * PITCH, *level)).take_while(move |(x, _)| *x >= left)
    }
}

pub fn paint(painter: &Painter, rect: Rect, waveform: &Waveform, cover: Option<&egui::TextureHandle>) {
    let radius = (rect.height() * 0.22).min(14.0);
    // The glass: the cover's colours softly spread across it, or a dusk gradient without one; frosted over.
    match cover {
        Some(texture) => {
            painter.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), Rect::from_min_max(pos2(0.1, 0.1), pos2(0.9, 0.9))));
        }
        None => {
            painter.rect_filled(rect, radius, Color32::from_rgb(70, 82, 112));
            let mut mesh = egui::Mesh::default();
            let inner = rect.shrink2(vec2(radius, 0.0));
            let (a, b) = (Color32::from_rgba_unmultiplied(110, 92, 140, 255), Color32::from_rgba_unmultiplied(58, 96, 128, 255));
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(inner.left_top(), a);
            mesh.colored_vertex(inner.right_top(), b);
            mesh.colored_vertex(inner.right_bottom(), b);
            mesh.colored_vertex(inner.left_bottom(), a);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
            painter.add(mesh);
        }
    }
    painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(30, 30, 40, 92));
    painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(255, 255, 255, 26));
    let mut sheen = egui::Mesh::default();
    gradient(&mut sheen, Rect::from_min_max(rect.min + vec2(radius, 1.0), pos2(rect.right() - radius, rect.top() + rect.height() * 0.5)), Color32::from_rgba_unmultiplied(255, 255, 255, 26), Color32::from_rgba_unmultiplied(255, 255, 255, 0));
    painter.add(sheen);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)), egui::StrokeKind::Inside);
    // The waveform above its baseline, the reflection fainter and shorter below it.
    let centre = rect.center().x.round() + 0.5;
    let baseline = rect.top() + rect.height() * 0.62;
    let up = rect.height() * 0.46;
    let down = rect.height() * 0.2;
    let (left, right) = (rect.left() + radius * 0.6, rect.right() - radius * 0.6);
    let white = Color32::from_rgba_unmultiplied(255, 255, 255, 236);
    let reflection = Color32::from_rgba_unmultiplied(255, 255, 255, 70);
    let mut lines = egui::Mesh::default();
    for (x, level) in waveform.placed(centre, left) {
        // A column fades a little as it nears the left edge.
        let fade = ((x - left) / (rect.width() * 0.12)).clamp(0.0, 1.0);
        let tall = (level * up).max(0.8);
        lines.add_colored_rect(Rect::from_min_max(pos2(x - 0.5, baseline - tall), pos2(x + 0.5, baseline)), white.gamma_multiply(fade));
        lines.add_colored_rect(Rect::from_min_max(pos2(x - 0.5, baseline + 1.0), pos2(x + 0.5, baseline + 1.0 + (level * down).max(0.6))), reflection.gamma_multiply(fade));
    }
    // Not yet heard: a dotted baseline.
    let mut x = centre + PITCH * 2.0;
    while x < right {
        lines.add_colored_rect(Rect::from_min_max(pos2(x - 0.5, baseline - 0.5), pos2(x + 0.5, baseline + 0.5)), Color32::from_rgba_unmultiplied(255, 255, 255, 90));
        x += PITCH * 2.0;
    }
    painter.add(lines);
    // The playhead, with a soft glow and a bead at its top.
    let (top, bottom) = (rect.top() + rect.height() * 0.1, rect.bottom() - rect.height() * 0.1);
    painter.rect_filled(Rect::from_min_max(pos2(centre - 3.0, top), pos2(centre + 3.0, bottom)), 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    painter.line_segment([pos2(centre, top), pos2(centre, bottom)], Stroke::new(1.2, Color32::WHITE));
    painter.circle_filled(pos2(centre, top), 2.6, Color32::WHITE);
}
