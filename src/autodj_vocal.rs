//! Auto DJ's rough guess of where a track is being sung: a curve over the track, a value every 100 ms from 0 (no
//! singing) to 1 (singing), with a confidence, which the chooser uses so that two voices don't talk over each other.
//!
//! It is a guess made of what a voice does to a sound, not a singer found by a trained model (that waits for the
//! research in `wt/RESEARCH-autodj-models.md` and the person's choice of a crate):
//!
//! - **Harmonicity.** A voice, held on a note, is a stack of partials at whole-number multiples of one pitch, so the
//!   spectrum repeats itself at that spacing. Drums are a smear and don't.
//! - **Syllables.** Speech and song rise and fall in loudness four to eight times a second, which most pads and
//!   basses don't.
//! - **The centre.** A voice is usually mixed to the middle, so its energy is in the sum of the two channels and not in
//!   their difference.
//!
//! A track with no voice (or whose music does all three of those) will sometimes get it wrong; the confidence, which
//! is never high, says how decided the curve is.

use crate::autodj_store::Analysis;
use crate::limamp_vis::fft;

/// This analyser's version, kept with its part of the data file: a better one redoes only this part.
pub const VERSION: u32 = 1;
/// Seconds between the curve's values.
pub const STEP: f64 = 0.1;
/// The voice band, in hertz.
const VOICE_LOW: f64 = 250.0;
const VOICE_HIGH: f64 = 3400.0;
/// The curve is believed (by `vocal_at`) from this confidence up.
pub const BELIEVED: u8 = 25;
/// It is never surer than this: it's a rough guess.
const MOST_SURE: u8 = 70;
/// How many 10 ms frames of loudness the syllable rate is looked for in (a second and a half).
const SYLLABLES: usize = 150;
/// The longest part of a track listened to (the same as the beats').
const MOST_SECONDS: f64 = 1200.0;

/// What was heard of one track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vocals {
    /// A value every `STEP` seconds.
    pub values: Vec<f32>,
    /// How sure the curve is, from 0 to 100.
    pub confidence: u8,
}

/// Listens to a track as it's pushed through, a block of frames (left and right one after the other) at a time.
pub struct VocalMeter {
    rate: f64,
    size: usize,
    hop: usize,
    window: Vec<f32>,
    /// Sound waiting to be looked at: the sum and the difference of the two channels.
    mid: Vec<f32>,
    side: Vec<f32>,
    /// The longer window of the sum, for the harmonics.
    long_size: usize,
    long_window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// Per 10 ms frame: the voice band's energy in the sum and in the difference, and all the sum's.
    voice_mid: Vec<f32>,
    voice_side: Vec<f32>,
    all_mid: Vec<f32>,
    /// The scores so far, a value for each 100 ms.
    raw: Vec<f32>,
    frames: usize,
    /// Where in `mid` the next frame starts.
    next: usize,
    seconds: f64,
}

impl VocalMeter {
    pub fn new(rate: u32) -> VocalMeter {
        let rate = f64::from(rate.max(8000));
        let size = ((rate * 0.023) as usize).next_power_of_two().clamp(256, 4096);
        let long_size = ((rate * 0.09) as usize).next_power_of_two().clamp(1024, 16_384);
        let hann = |n: usize| (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect::<Vec<f32>>();
        VocalMeter {
            rate,
            size,
            hop: (rate / 100.0).round() as usize,
            window: hann(size),
            mid: Vec::new(),
            side: Vec::new(),
            long_size,
            long_window: hann(long_size),
            re: vec![0.0; long_size.max(size)],
            im: vec![0.0; long_size.max(size)],
            voice_mid: Vec::new(),
            voice_side: Vec::new(),
            all_mid: Vec::new(),
            raw: Vec::new(),
            frames: 0,
            next: 0,
            seconds: 0.0,
        }
    }

    pub fn push(&mut self, frames: &[f32]) {
        if self.seconds >= MOST_SECONDS {
            return;
        }
        self.seconds += (frames.len() / 2) as f64 / self.rate;
        for f in frames.as_chunks::<2>().0 {
            self.mid.push((f[0] + f[1]) * 0.5);
            self.side.push((f[0] - f[1]) * 0.5);
        }
        while self.next + self.size <= self.mid.len() {
            let at = self.next;
            self.frame(at);
            self.next += self.hop;
            self.frames += 1;
            if self.frames.is_multiple_of(10) {
                self.score(at + self.size);
            }
        }
        // Let go of what has been looked at, keeping what the long window still reaches back to.
        let drop = self.next.min(self.mid.len().saturating_sub(self.long_size));
        self.mid.drain(..drop);
        self.side.drain(..drop);
        self.next -= drop;
    }

    /// One 10 ms frame of the sum and the difference (a single complex transform, the sum as its real part and the
    /// difference as its imaginary).
    fn frame(&mut self, at: usize) {
        let n = self.size;
        for i in 0..n {
            self.re[i] = self.mid[at + i] * self.window[i];
            self.im[i] = self.side[at + i] * self.window[i];
        }
        fft(&mut self.re[..n], &mut self.im[..n]);
        let bin = self.rate / n as f64;
        let (lo, hi) = (((VOICE_LOW / bin).round() as usize).max(1), ((VOICE_HIGH / bin).round() as usize).min(n / 2));
        let (mut vm, mut vs, mut all) = (0.0f32, 0.0f32, 0.0f32);
        for k in 1..n / 2 {
            let j = n - k;
            // The sum's and the difference's spectra from the one transform.
            let (mr, mi) = ((self.re[k] + self.re[j]) * 0.5, (self.im[k] - self.im[j]) * 0.5);
            let (sr, si) = ((self.im[k] + self.im[j]) * 0.5, (self.re[j] - self.re[k]) * 0.5);
            let m = mr * mr + mi * mi;
            all += m;
            if k >= lo && k < hi {
                vm += m;
                vs += sr * sr + si * si;
            }
        }
        let scale = 4.0 / (n as f32 * n as f32);
        self.voice_mid.push(vm * scale);
        self.voice_side.push(vs * scale);
        self.all_mid.push(all * scale);
    }

    /// A score for the last 100 ms, `end` being where the frame ended in `mid`.
    fn score(&mut self, end: usize) {
        let n = self.voice_mid.len();
        let tenth = 10.min(n);
        let sum = |v: &[f32]| v[v.len() - tenth..].iter().sum::<f32>() / tenth as f32;
        let loud = sum(&self.all_mid);
        // Under about -55 dB (full scale) there is nothing to hear.
        if loud < 3e-6 {
            self.raw.push(0.0);
            return;
        }
        // The centre: the voice band's share that is in the sum, over half a second.
        let half = 50.min(n);
        let (m, s) = (self.voice_mid[n - half..].iter().sum::<f32>(), self.voice_side[n - half..].iter().sum::<f32>());
        let centre = (((m / (m + s + 1e-12)) - 0.5) / 0.45).clamp(0.0, 1.0);
        let syllable = self.syllable_rate();
        let harmonic = self.harmonicity(end);
        let raw = 0.45 * harmonic + 0.4 * syllable + 0.15 * centre;
        // Between a pad's score and a voice's, a clear step.
        let t = ((raw - 0.45) / 0.25).clamp(0.0, 1.0);
        self.raw.push(t * t * (3.0 - 2.0 * t));
    }

    /// How much of the voice band's changes in loudness are at four to eight times a second (0 to 1).
    fn syllable_rate(&self) -> f32 {
        let n = self.voice_mid.len();
        let len = SYLLABLES.min(n);
        if len < 60 {
            return 0.0;
        }
        let env: Vec<f32> = self.voice_mid[n - len..].iter().map(|v| (1e-9 + v).ln()).collect();
        let mean = env.iter().sum::<f32>() / len as f32;
        let hz = |f: f32| -> f32 {
            // One frequency's strength in the (Hann-windowed) loudness curve.
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, e) in env.iter().enumerate() {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
                let ph = std::f32::consts::TAU * f * i as f32 / 100.0;
                re += (e - mean) * w * ph.cos();
                im += (e - mean) * w * ph.sin();
            }
            re * re + im * im
        };
        let (mut band, mut all) = (0.0f32, 1e-9f32);
        let mut f = 0.5f32;
        while f <= 16.0 {
            let p = hz(f);
            all += p;
            if (4.5..=8.5).contains(&f) {
                band += p;
            }
            f += 0.5;
        }
        // A quarter of the movement in the syllable band is a good deal (it's a quarter of the spectrum's width).
        // Movement spread evenly over the spectrum puts a third of it there; only more than that is syllables.
        (((band / all) - 0.33) / 0.4).clamp(0.0, 1.0)
    }

    /// How much the sum's spectrum repeats at the spacing of a voice's partials (0 to 1), from the longer window that
    /// ends at `end`.
    fn harmonicity(&mut self, end: usize) -> f32 {
        let n = self.long_size;
        if end < n || self.mid.len() < end {
            return 0.0;
        }
        for i in 0..n {
            self.re[i] = self.mid[end - n + i] * self.long_window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re[..n], &mut self.im[..n]);
        let bin = self.rate / n as f64;
        let (lo, hi) = (((120.0 / bin) as usize).max(2), ((2200.0 / bin) as usize).min(n / 2 - 1));
        if hi <= lo + 8 {
            return 0.0;
        }
        // The spectrum's own shape taken away, leaving the ripples a stack of partials makes.
        let level: Vec<f32> = (lo..hi).map(|k| (1e-7 + (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt()).ln()).collect();
        let span = ((600.0 / bin) as usize).max(3);
        let ripple: Vec<f32> = (0..level.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(span), (i + span + 1).min(level.len()));
                level[i] - level[a..b].iter().sum::<f32>() / (b - a) as f32
            })
            .collect();
        let energy: f32 = ripple.iter().map(|r| r * r).sum();
        if energy < 1e-6 {
            return 0.0;
        }
        // The spacing of partials of a voice from 90 to 500 Hz.
        let (first, last) = (((90.0 / bin) as usize).max(3), ((500.0 / bin) as usize).min(ripple.len() / 3));
        let mut best = 0.0f32;
        for lag in first..=last.max(first) {
            if lag + 2 >= ripple.len() {
                break;
            }
            let c: f32 = ripple.iter().zip(&ripple[lag..]).map(|(a, b)| a * b).sum();
            // A peak, not the shoulder of the zero lag: it must be more than the lags either side.
            best = best.max(c / energy);
        }
        // A ripple of a fifth of the energy at its own spacing is a good stack of partials.
        ((best - 0.1) * 3.5).clamp(0.0, 1.0)
    }

    /// What was heard: the curve, smoothed over half a second, and how sure it is.
    pub fn finish(self) -> Vocals {
        let raw = self.raw;
        if raw.len() < 50 {
            return Vocals { values: raw, confidence: 0 };
        }
        let values: Vec<f32> = (0..raw.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(2), (i + 3).min(raw.len()));
                (raw[a..b].iter().sum::<f32>() / (b - a) as f32 * 100.0).round() / 100.0
            })
            .collect();
        // Decided frames, the near-0 and near-1 ones, are most of the track in a track the guess is any good for.
        let decided = values.iter().filter(|v| **v < 0.15 || **v > 0.85).count() as f32 / values.len() as f32;
        let confidence = ((decided - 0.5).max(0.0) * 2.0 * f32::from(MOST_SURE)).round() as u8;
        Vocals { values, confidence: confidence.min(MOST_SURE) }
    }
}

/// How likely it is that a track is being sung at a time (seconds into it): from 0 to 1, or None when that isn't
/// known (not analysed yet, an older analyser's curve, a curve the analysis wasn't sure of, or a time past it).
/// This is the one function the chooser calls.
#[allow(dead_code)] // the chooser (phase 3) is its caller
pub fn vocal_at(a: &Analysis, seconds: f64) -> Option<f32> {
    let curve = &a.later.vocals;
    if curve.version < VERSION || curve.values.is_empty() || a.later.vocal_confidence < BELIEVED || !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let step = if curve.step > 0.0 { curve.step } else { STEP };
    let at = seconds / step;
    if at > curve.values.len() as f64 {
        return None;
    }
    let i = (at.floor() as usize).min(curve.values.len() - 1);
    let (x, y) = (curve.values[i], curve.values[(i + 1).min(curve.values.len() - 1)]);
    let f = (at - i as f64).clamp(0.0, 1.0) as f32;
    Some((x + (y - x) * f).clamp(0.0, 1.0))
}

#[cfg(test)]
#[path = "autodj_vocal_tests.rs"]
mod tests;
