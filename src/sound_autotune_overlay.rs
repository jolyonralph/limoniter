//! The open Correct to a key box drawn on the editor's own wave: faint lines at the notes of the scale with their names
//! at the side, the pitch found as a line (a gap where the sound isn't voiced), the note it will be pulled to as steps,
//! and the pitch as corrected. Nothing here is drawn unless the box is open.

use super::{Dlg, SoundTab};
use crate::sound_pitch::midi_name;
use crate::theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Stroke, pos2};

const GOLD: Color32 = Color32::from_rgb(240, 180, 40);
const GREEN: Color32 = Color32::from_rgb(110, 220, 130);

impl SoundTab {
    /// True while the Correct to a key box is open.
    pub fn autotune_box_open(&self) -> bool {
        matches!(self.dialog, Some(Dlg::Autotune(_)))
    }

    /// The pitch view over the selection (or the whole sound).
    pub fn autotune_paint(&mut self, painter: &Painter, rect: Rect) {
        if !self.autotune_box_open() {
            return;
        }
        let Some(Dlg::Autotune(mut ab)) = self.dialog.take() else { return };
        self.autotune_draw(painter, rect, &mut ab);
        self.dialog = Some(Dlg::Autotune(ab));
    }

    fn autotune_draw(&self, painter: &Painter, rect: Rect, ab: &mut crate::sound_autotune_ui::AutotuneBox) {
        let (a, b) = self.range();
        let (xa, xb) = (self.x_of(rect, a as f64).max(rect.min.x), self.x_of(rect, b as f64).min(rect.max.x));
        if xb <= xa {
            return;
        }
        let params = ab.params;
        let hop = ab.track.hop;
        let frames = ab.plan().to_vec();
        // The pitch range shown: what was found, a little beyond, and at least an octave.
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for f in frames.iter().flatten() {
            lo = lo.min(f.found.min(f64::from(f.target)));
            hi = hi.max(f.found.max(f64::from(f.target)));
        }
        if lo > hi {
            painter.rect_filled(Rect::from_min_max(pos2(xa, rect.min.y), pos2(xb, rect.max.y)), 0.0, Color32::from_black_alpha(90));
            painter.text(pos2((xa + xb) * 0.5, rect.center().y), Align2::CENTER_CENTER, crate::i18n::tr("No pitch found in this sound."), FontId::proportional(13.0), theme::text_dim());
            return;
        }
        let mid = (lo + hi) * 0.5;
        let half = ((hi - lo) * 0.5 + 2.0).max(6.0);
        let (lo, hi) = (mid - half, mid + half);
        let y_of = |m: f64| rect.max.y - 6.0 - ((m - lo) / (hi - lo)) as f32 * (rect.height() - 12.0);
        painter.rect_filled(Rect::from_min_max(pos2(xa, rect.min.y), pos2(xb, rect.max.y)), 0.0, Color32::from_black_alpha(90));
        for n in params.notes_between(lo, hi) {
            let y = y_of(f64::from(n));
            if y < rect.min.y + 4.0 || y > rect.max.y - 4.0 {
                continue;
            }
            let tonic = (n - i32::from(params.key)).rem_euclid(12) == 0;
            painter.line_segment([pos2(xa, y), pos2(xb, y)], Stroke::new(1.0, GOLD.gamma_multiply(if tonic { 0.35 } else { 0.18 })));
            painter.text(pos2(xa + 3.0, y - 1.0), Align2::LEFT_BOTTOM, midi_name(n), FontId::proportional(10.0), GOLD.gamma_multiply(0.8));
        }
        // Frames a pixel or more apart.
        let px = (self.spp / hop as f64).max(1.0) as usize;
        let at = |k: usize| self.x_of(rect, (a + k * hop) as f64);
        let first = ((self.frame_at(rect, xa).max(a as f64) - a as f64) / hop as f64).floor() as usize;
        let last = (((self.frame_at(rect, xb).min(b as f64) - a as f64) / hop as f64).ceil() as usize + 1).min(frames.len());
        let lines: [(Color32, f32, fn(&crate::sound_autotune::Frame) -> f64); 3] =
            [(GOLD, 2.0, |f| f64::from(f.target)), (theme::accent(), 1.5, |f| f.found), (GREEN, 1.0, |f| f.found + f.shift)];
        for (colour, width, value) in lines {
            let mut prev: Option<(f32, f32)> = None;
            let mut k = first - first % px;
            while k < last {
                match frames[k] {
                    Some(f) => {
                        let p = (at(k).clamp(xa, xb), y_of(value(&f)));
                        if let Some(q) = prev {
                            painter.line_segment([pos2(q.0, q.1), pos2(p.0, p.1)], Stroke::new(width, colour));
                        }
                        prev = Some(p);
                    }
                    None => prev = None,
                }
                k += px;
            }
        }
    }
}
