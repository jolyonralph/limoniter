//! What's sounding, as a wave and as a spectrum.

use super::super::SynthTab;
use crate::i18n::tr;
use crate::limamp_vis::fft;
use crate::theme;
use eframe::egui::{Align2, FontId, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

const TAKEN: usize = 4096;
/// The samples across the wave's picture: about 20 thousandths of a second.
const ACROSS: usize = 1024;
/// The spectrum's bars, from the first pitch to the last, and how far down it goes, in decibels.
const BARS: usize = 96;
const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 16_000.0;
const DEPTH: f32 = 80.0;
/// The engine's rate, or near enough for a picture with no figures on it.
const RATE: f32 = 48_000.0;

#[derive(Default)]
pub struct Pictures {
    sound: Vec<f32>,
    bars: Vec<f32>,
}

/// Where to begin so that a steady wave stands still: the steepest way up through nothing.
fn begin(sound: &[f32]) -> usize {
    let most = sound.len().saturating_sub(ACROSS);
    let smooth = |i: usize| sound[i..(i + 8).min(sound.len())].iter().sum::<f32>();
    (1..most).filter(|i| smooth(i - 1) < 0.0 && smooth(*i) >= 0.0).max_by(|a, b| {
        let rise = |i: usize| sound[i..(i + 48).min(sound.len())].iter().sum::<f32>();
        // The first of those as good as each other.
        rise(*a).total_cmp(&(rise(*b) * 0.999)).then(b.cmp(a))
    }).unwrap_or(0)
}

/// How high each bar is, from 0 to 1.
fn spectrum(sound: &[f32]) -> Vec<f32> {
    let n = sound.len();
    let mut re: Vec<f32> = sound.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let edge = |bar: usize| LOWEST * (HIGHEST / LOWEST).powf(bar as f32 / BARS as f32) / RATE * n as f32;
    (0..BARS)
        .map(|bar| {
            let (from, to) = (edge(bar), edge(bar + 1));
            let height = |i: usize| re.get(i).zip(im.get(i)).map_or(0.0, |(a, b)| a.hypot(*b) * 4.0 / n as f32);
            // The low bars are narrower than the steps between frequencies, so they're drawn between two.
            let much = if to - from < 1.0 {
                let at = (from + to) / 2.0;
                height(at as usize) * (1.0 - at.fract()) + height(at as usize + 1) * at.fract()
            } else {
                (from.ceil() as usize..to.ceil() as usize).map(height).fold(0.0, f32::max)
            };
            (1.0 + 20.0 * much.max(1e-9).log10() / DEPTH).clamp(0.0, 1.0)
        })
        .collect()
}

impl SynthTab {
    /// Takes what's sounding for both pictures, once a frame.
    pub(super) fn look_at_sound(&mut self) {
        let pictures = &mut self.ui.pictures;
        pictures.sound.resize(TAKEN, 0.0);
        pictures.bars.resize(BARS, 0.0);
        let sounds = self.playing.lately(&mut pictures.sound);
        let now = if sounds { spectrum(&pictures.sound) } else { vec![0.0; BARS] };
        for (bar, now) in pictures.bars.iter_mut().zip(now) {
            // Up at once and down slowly.
            *bar = now.max(*bar - 0.04);
        }
        if !sounds {
            pictures.sound.fill(0.0);
        }
    }

    pub(super) fn still_falling(&self) -> bool {
        self.ui.pictures.bars.iter().any(|b| *b > 0.0)
    }

    /// The two side by side.
    pub(super) fn pictures(&mut self, ui: &mut Ui, height: f32) {
        let width = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let back = |ui: &mut Ui, words: &str| {
                let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 5.0, theme::field());
                painter.text(rect.min + vec2(7.0, 4.0), Align2::LEFT_TOP, words, FontId::proportional(10.5), theme::text_faint());
                (rect.shrink2(vec2(8.0, 6.0)), painter)
            };
            let (r, painter) = back(ui, tr("Wave"));
            let sound = &self.ui.pictures.sound;
            let from = begin(sound);
            let loud = sound.iter().fold(0.0f32, |most, s| most.max(s.abs()));
            // Quiet ones are made bigger, but not so much that they look as loud.
            let scale = if loud > 0.0 { loud.powf(-0.6).min(12.0) * 0.9 } else { 0.0 };
            let steps = (r.width() as usize).clamp(2, ACROSS);
            let points = (0..=steps).map(|i| {
                let at = from + i * (ACROSS - 1) / steps;
                let y = sound.get(at).copied().unwrap_or(0.0) * scale;
                pos2(r.left() + r.width() * i as f32 / steps as f32, r.center().y - y.clamp(-1.0, 1.0) * r.height() / 2.0)
            });
            painter.add(Shape::line(points.collect(), Stroke::new(1.6, theme::accent())));

            let (r, painter) = back(ui, tr("Spectrum"));
            let wide = r.width() / BARS as f32;
            for (i, bar) in self.ui.pictures.bars.iter().enumerate() {
                let x = r.left() + wide * i as f32;
                let rect = Rect::from_min_max(pos2(x, r.bottom() - (r.height() * bar).max(1.0)), pos2(x + (wide - 1.0).max(1.0), r.bottom()));
                painter.rect_filled(rect, 0.0, theme::mix(theme::field(), theme::accent(), 0.35 + 0.55 * bar));
            }
            for (hertz, words) in [(100.0f32, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
                let x = r.left() + r.width() * (hertz / LOWEST).ln() / (HIGHEST / LOWEST).ln();
                painter.line_segment([pos2(x, r.top() + 14.0), pos2(x, r.bottom())], Stroke::new(1.0, theme::mix(theme::field(), theme::text_faint(), 0.3)));
                if x < r.left() + 74.0 {
                    continue;
                }
                painter.text(pos2(x, r.top() - 2.0), Align2::CENTER_TOP, words, FontId::proportional(10.0), theme::text_faint());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_stands_still_and_is_one_peak() {
        let tone = |from: usize| -> Vec<f32> { (from..from + TAKEN).map(|i| (i as f32 * std::f32::consts::TAU * 440.0 / RATE).sin() * 0.3).collect() };
        for from in [0, 17, 333, 1000] {
            let sound = tone(from);
            let at = begin(&sound);
            assert!(sound[at].abs() < 0.05 + 0.3 * 8.0 * 440.0 / RATE * std::f32::consts::TAU && sound[at + 20] > 0.2, "{from}: {}", sound[at]);
        }
        let bars = spectrum(&tone(0));
        let top = (0..BARS).max_by(|a, b| bars[*a].total_cmp(&bars[*b])).unwrap();
        let hertz = LOWEST * (HIGHEST / LOWEST).powf((top as f32 + 0.5) / BARS as f32);
        assert!((hertz / 440.0 - 1.0).abs() < 0.05, "{hertz}");
        assert!(bars[top] > 0.8 && bars[BARS - 1] < 0.1);
        assert_eq!(begin(&[0.0; TAKEN]), 0);
    }
}
