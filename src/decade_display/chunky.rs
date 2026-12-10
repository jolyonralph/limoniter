//! 1990s, a media player of the time: each channel a tiny spectrum analyser in a black well, enlarged to big chunky
//! pixels. The bars climb from green through yellow into red, each with a one-pixel peak that hangs above it before
//! dropping. A click swaps the analysers for oscilloscopes (the preview remembers which).

use super::{Inputs, mix, regroup};
use eframe::egui::{self, Color32, Painter, Rect, Stroke, pos2, vec2};

/// The analyser's height in its own pixels, and its bars: three pixels wide with a gap, as the players had.
pub const ROWS: usize = 16;
pub const BARS: usize = 19;
const COLUMNS: usize = BARS * 4;

/// The colour of a row of the analyser, 0 at the bottom: green, through yellow, to red at the top.
pub fn row_colour(row: usize) -> Color32 {
    let t = row as f32 / (ROWS - 1) as f32;
    let (green, yellow, red) = (Color32::from_rgb(40, 200, 40), Color32::from_rgb(236, 224, 40), Color32::from_rgb(232, 44, 24));
    if t < 0.55 { mix(green, yellow, t / 0.55) } else { mix(yellow, red, (t - 0.55) / 0.45) }
}

/// The scope's colour by how far a point is from the middle (0 to 1): pale yellow near it, orange then red away.
fn scope_colour(away: f32) -> Color32 {
    if away < 0.5 { mix(Color32::from_rgb(255, 246, 170), Color32::from_rgb(250, 168, 40), away / 0.5) } else { mix(Color32::from_rgb(250, 168, 40), Color32::from_rgb(220, 50, 30), (away - 0.5) / 0.5) }
}

/// How many rows a level (0 to 1) fills.
pub fn bar_rows(level: f32) -> usize {
    (level.clamp(0.0, 1.0) * ROWS as f32).round() as usize
}

pub fn paint(painter: &Painter, rect: Rect, inputs: &Inputs, scope: bool) {
    // The player's own panel: a cool grey, bevelled.
    painter.rect_filled(rect, 2.0, Color32::from_rgb(44, 48, 60));
    painter.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, Color32::from_rgb(96, 102, 120)));
    painter.line_segment([rect.left_top(), rect.left_bottom()], Stroke::new(1.0, Color32::from_rgb(96, 102, 120)));
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, Color32::from_rgb(18, 20, 26)));
    painter.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, Color32::from_rgb(18, 20, 26)));
    let half = rect.width() / 2.0;
    // As big a pixel as lets each well fit its half, at least one screen pixel.
    let pixel = ((rect.height() - 10.0) / ROWS as f32).min((half - 14.0) / COLUMNS as f32).max(1.0);
    let mut mesh = egui::Mesh::default();
    for c in 0..2 {
        let area = Rect::from_min_size(pos2(rect.left() + half * c as f32, rect.top()), vec2(half, rect.height()));
        let well = Rect::from_center_size(area.center(), vec2(pixel * COLUMNS as f32, pixel * ROWS as f32));
        // A sunken well, with grip lines beside it on the panel.
        painter.rect_filled(well.expand(2.0), 0.0, Color32::from_rgb(20, 22, 28));
        painter.line_segment([well.expand(2.0).left_bottom(), well.expand(2.0).right_bottom()], Stroke::new(1.0, Color32::from_rgb(110, 116, 136)));
        painter.line_segment([well.expand(2.0).right_top(), well.expand(2.0).right_bottom()], Stroke::new(1.0, Color32::from_rgb(110, 116, 136)));
        painter.rect_filled(well, 0.0, Color32::BLACK);
        grips(painter, area, well);
        let cell = |x: usize, row: usize| {
            // Row 0 is at the bottom. A hair of gap between pixels shows them as pixels.
            let gap = (pixel * 0.14).min(1.0);
            Rect::from_min_size(pos2(well.left() + x as f32 * pixel, well.bottom() - (row + 1) as f32 * pixel), vec2(pixel - gap, pixel - gap))
        };
        // The well's faint grid of dots, every other pixel.
        for row in (0..ROWS).step_by(2) {
            for x in (0..COLUMNS).step_by(2) {
                mesh.add_colored_rect(cell(x, row), Color32::from_rgb(16, 36, 30));
            }
        }
        if scope {
            scope_pixels(&mut mesh, &cell, inputs.samples[c]);
        } else {
            let levels = regroup(&inputs.bands[c].levels, BARS);
            let peaks = regroup(&inputs.bands[c].peaks, BARS);
            for b in 0..BARS {
                let height = bar_rows(levels[b]);
                for row in 0..height {
                    for x in 0..3 {
                        mesh.add_colored_rect(cell(b * 4 + x, row), row_colour(row));
                    }
                }
                // Quiet, a dim row at the foot of every bar, so the well isn't empty.
                if height == 0 {
                    for x in 0..3 {
                        mesh.add_colored_rect(cell(b * 4 + x, 0), Color32::from_rgb(18, 70, 24));
                    }
                }
                let top = bar_rows(peaks[b]);
                if top > height && top > 0 {
                    for x in 0..3 {
                        mesh.add_colored_rect(cell(b * 4 + x, top - 1), Color32::from_rgb(200, 200, 208));
                    }
                }
            }
        }
    }
    painter.add(mesh);
}

/// Two short rows of raised grip lines either side of a well, where there's room.
fn grips(painter: &Painter, area: Rect, well: Rect) {
    let room = (well.left() - area.left() - 10.0).min(40.0);
    if room < 8.0 {
        return;
    }
    for side in [(area.left() + 6.0, area.left() + 6.0 + room), (area.right() - 6.0 - room, area.right() - 6.0)] {
        for k in 0..3 {
            let y = area.center().y - 4.0 + k as f32 * 4.0;
            painter.line_segment([pos2(side.0, y), pos2(side.1, y)], Stroke::new(1.0, Color32::from_rgb(24, 26, 34)));
            painter.line_segment([pos2(side.0, y + 1.0), pos2(side.1, y + 1.0)], Stroke::new(1.0, Color32::from_rgb(84, 90, 108)));
        }
    }
}

/// The scope's rows for a channel's latest sound: one point a column, held steady by starting where the wave rises
/// through zero, with each point joined to the next by a run of pixels.
pub fn scope_rows(samples: &[f32]) -> Vec<usize> {
    let step = 6;
    let span = COLUMNS * step;
    let room = samples.len().saturating_sub(span);
    let start = samples.windows(2).take(room).position(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap_or(room);
    (0..COLUMNS)
        .map(|x| {
            let v = samples.get(start + x * step).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            ((1.0 - v) * 0.5 * (ROWS - 1) as f32).round() as usize
        })
        .collect()
}

fn scope_pixels(mesh: &mut egui::Mesh, cell: &dyn Fn(usize, usize) -> Rect, samples: &[f32]) {
    let rows = scope_rows(samples);
    let middle = (ROWS - 1) as f32 / 2.0;
    let mut before = rows.first().copied().unwrap_or(ROWS / 2);
    for (x, &row) in rows.iter().enumerate() {
        let (low, high) = (row.min(before), row.max(before));
        for r in low..=high {
            let away = ((r as f32 - middle).abs() / middle).min(1.0);
            // Rows are counted from the top here and from the bottom in `cell`.
            mesh.add_colored_rect(cell(x, ROWS - 1 - r), scope_colour(away));
        }
        before = row;
    }
}
