//! LimAmp's Auto DJ, phase 2: hearing the beat. Onsets (spectral flux), the tempo, a beat grid that follows tempo
//! changes (every beat's own time, so a live drummer's drift is kept), the downbeats where they can be told, and
//! each with a confidence. All written here, no models.
//!
//! The rule over everything is Auto DJ's own: a good automatic DJ knows when to leave a song alone. Whatever isn't
//! sure says so (a low confidence, or no bars at all), and the planner then fades instead of beatmatching.
//!
//! Hearing is `BeatMeter`, which is given the sound a block at a time as the track is played through. Using the
//! result is `Grid` (see below), which also applies what the person has corrected by hand.

use crate::autodj_key::Chromagram;
use crate::autodj_store::{Analysis, Sure};
use crate::limamp_vis::fft;

/// The part's analyser version, kept in the data file: bump it when the listening gets better, and only this part is
/// redone for files already analysed.
pub const VERSION: u32 = 3;
/// Only the first stretch of a track is listened to for beats: a longer one (a whole DJ set) has a grid for this much.
pub const MOST_SECONDS: f64 = 20.0 * 60.0;
/// The tempos looked for, in beats a minute, and the one most music is nearest to (which settles half and double).
const SLOWEST: f64 = 55.0;
const FASTEST: f64 = 200.0;
const PREFERRED: f64 = 120.0;
/// How wide (in octaves) the liking for the preferred tempo is.
const PREFERENCE_WIDTH: f64 = 0.8;
/// A grid is trusted for beatmatching from this confidence.
pub const SURE: u8 = 60;
/// How much the beat tracker's chain may bend from the local tempo (bigger holds the beat steadier).
const TIGHTNESS: f32 = 100.0;
/// Bars of four beats (the only time signature the bars are told for).
const PER_BAR: usize = 4;

/// What was heard of a track's rhythm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beats {
    /// Every beat's time, in seconds, and how sure they are as a whole.
    pub beats: Vec<f64>,
    pub confidence: u8,
    /// The first beat of every bar, and how sure that is; empty when it couldn't be told.
    pub bars: Vec<f64>,
    pub bars_confidence: u8,
    /// The tempo in beats a minute and how sure it is.
    pub bpm: Sure,
    /// When half or double the tempo is nearly as likely, that other tempo and how nearly (0 to 100).
    pub doubt: Option<Sure>,
    /// Where the tempo changes: the time, the tempo from there on, and how sure.
    pub sections: Vec<(f64, f64, u8)>,
}

/// Listens to a track as it's pushed through, a block of frames (left and right one after the other) at a time.
pub struct BeatMeter {
    rate: f64,
    size: usize,
    hop: usize,
    window: Vec<f32>,
    /// Mono sound waiting to be looked at.
    pending: Vec<f32>,
    /// The bins each band spans, and how many of the first are low (kick drum) bands.
    bands: Vec<(usize, usize)>,
    low_bands: usize,
    last: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// What each frame had that was new, over every band and over the low ones alone (in the ear's logarithmic
    /// loudness), and how strong the frame's sound was, over every band and over the low ones (as it is, which shows
    /// how hard a beat was hit).
    flux: Vec<f32>,
    power: Vec<f32>,
    low_power: Vec<f32>,
    /// The loudness (logarithmic) in each band of each frame, one frame after another, and what was new in the middle
    /// bands (where a snare is heard): these let the bar finder hear where the sound changes.
    spectrum: Vec<f32>,
    mid_flux: Vec<f32>,
    low_flux: Vec<f32>,
    mid_bands: (usize, usize),
    /// The notes, to hear where the harmony changes.
    notes: Chromagram,
    seconds: f64,
}

impl BeatMeter {
    pub fn new(rate: u32) -> BeatMeter {
        let rate = f64::from(rate.max(8000));
        let size = ((rate * 0.023) as usize).next_power_of_two().clamp(256, 4096);
        let hop = (rate / 100.0).round() as usize;
        let window = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos()).collect();
        // Bands a third of an octave wide from 40 Hz up, each at least one bin.
        let bin_hz = rate / size as f64;
        let top = (rate * 0.45).min(14_000.0);
        let mut bands = Vec::new();
        let mut from = ((40.0 / bin_hz).round() as usize).max(1);
        let mut hz = 40.0;
        let mut low_bands = 0;
        let mut mid_bands = (usize::MAX, 0);
        while hz < top {
            hz *= 2f64.powf(1.0 / 3.0);
            let to = ((hz / bin_hz).round() as usize).max(from + 1).min(size / 2);
            if to > from {
                if hz > 1000.0 && hz <= 6000.0 {
                    mid_bands = (mid_bands.0.min(bands.len()), bands.len() + 1);
                }
                bands.push((from, to));
                if hz <= 160.0 {
                    low_bands += 1;
                }
                from = to;
            }
            if from >= size / 2 {
                break;
            }
        }
        let n = bands.len();
        BeatMeter { rate, size, hop, window, pending: Vec::new(), bands, low_bands: low_bands.max(1), last: vec![0.0; n], re: vec![0.0; size], im: vec![0.0; size], flux: Vec::new(), power: Vec::new(), low_power: Vec::new(), spectrum: Vec::new(), mid_flux: Vec::new(), low_flux: Vec::new(), mid_bands: if mid_bands.0 < mid_bands.1 { mid_bands } else { (0, 0) }, notes: Chromagram::new(rate as u32), seconds: 0.0 }
    }

    /// Takes in frames, left and right one after the other.
    pub fn push(&mut self, frames: &[f32]) {
        if self.seconds >= MOST_SECONDS {
            return;
        }
        self.seconds += (frames.len() / 2) as f64 / self.rate;
        let from = self.pending.len();
        self.pending.extend(frames.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5));
        self.notes.push(&self.pending[from..]);
        let mut at = 0;
        while at + self.size <= self.pending.len() {
            self.frame(at);
            at += self.hop;
        }
        self.pending.drain(..at.min(self.pending.len()));
    }

    fn frame(&mut self, at: usize) {
        for i in 0..self.size {
            self.re[i] = self.pending[at + i] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let scale = 2.0 / self.size as f32;
        let (mut total, mut power, mut low_power, mut mid, mut low_rise) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for (b, &(from, to)) in self.bands.iter().enumerate() {
            let mut sum = 0.0;
            for k in from..to {
                sum += (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt();
            }
            // Loudness as the ear takes it: what's new is the rise in the logarithm.
            let level = scale * sum / (to - from) as f32;
            power += level;
            if b < self.low_bands {
                low_power += level;
            }
            let now = (1.0 + 100.0 * level).ln();
            let rise = (now - self.last[b]).max(0.0);
            self.last[b] = now;
            total += rise;
            self.spectrum.push(now);
            if b < self.low_bands {
                low_rise += rise;
            }
            if b >= self.mid_bands.0 && b < self.mid_bands.1 {
                mid += rise;
            }
        }
        self.mid_flux.push(mid / (self.mid_bands.1 - self.mid_bands.0).max(1) as f32);
        self.low_flux.push(low_rise / self.low_bands as f32);
        self.flux.push(total / self.bands.len() as f32);
        self.power.push(power / self.bands.len() as f32);
        self.low_power.push(low_power / self.low_bands as f32);
    }

    /// What was heard.
    pub fn finish(self) -> Beats {
        let fps = self.rate / self.hop as f64;
        // A frame's flux is the change as the window slid on: the onset in it is about this far into the window.
        let lag = self.size as f64 * ONSET_AT / self.rate;
        let features = Features { flux: &self.flux, power: &self.power, low_power: &self.low_power, spectrum: &self.spectrum, bands: self.bands.len(), mid_flux: &self.mid_flux, low_flux: &self.low_flux, chroma: &self.notes.frames, chroma_lag: self.notes.lag() };
        track(&features, fps, lag)
    }
}

/// Where in the window (as a fraction of its length) a drum's onset is when the flux peaks: found by listening to
/// made drums (the tests), so that the beats of a track of kicks fall where the kicks do.
const ONSET_AT: f64 = 0.465;

/// What was heard of a track, frame by frame.
pub struct Features<'a> {
    pub flux: &'a [f32],
    pub power: &'a [f32],
    pub low_power: &'a [f32],
    /// The loudness in each band of each frame (`bands` of them for each), what was new in the middle bands and in the low ones, and the
    /// notes (a frame every `autodj_key::STEP` seconds, each describing the sound `chroma_lag` seconds after its start).
    pub spectrum: &'a [f32],
    pub bands: usize,
    pub mid_flux: &'a [f32],
    pub low_flux: &'a [f32],
    pub chroma: &'a [[f32; 12]],
    pub chroma_lag: f64,
}

/// The moving mean of `x` over `2 * reach + 1` values, with the edges as far as there are values.
fn moving_mean(x: &[f32], reach: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(x.len() + 1);
    let mut s = 0.0f64;
    sums.push(0.0);
    for &v in x {
        s += f64::from(v);
        sums.push(s);
    }
    (0..x.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(reach), (i + reach + 1).min(x.len()));
            ((sums[b] - sums[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// The onset strength: the flux over what it has been lately, in units of its own typical size.
fn envelope(flux: &[f32]) -> Vec<f32> {
    let around = moving_mean(flux, 40);
    let mut o: Vec<f32> = flux.iter().zip(&around).map(|(f, m)| (f - m).max(0.0)).collect();
    let nonzero: Vec<f32> = o.iter().copied().filter(|v| *v > 0.0).collect();
    let mean = if nonzero.is_empty() { 0.0 } else { nonzero.iter().sum::<f32>() / nonzero.len() as f32 };
    if mean > 0.0 {
        for v in &mut o {
            *v /= mean;
        }
    }
    o
}

/// The autocorrelation of `x[from..to]` at the lags `lo..=hi` (each over how many pairs there are), and at lag 0.
fn autocorrelation(x: &[f32], lo: usize, hi: usize) -> (Vec<f32>, f32) {
    // The mean taken out, or a steady level would look like a rhythm.
    let n = x.len();
    let mean = x.iter().sum::<f32>() / n.max(1) as f32;
    let x: Vec<f32> = x.iter().map(|v| v - mean).collect();
    let zero = x.iter().map(|v| v * v).sum::<f32>().max(1e-9);
    let mut out = vec![0.0; hi + 1];
    for (lag, o) in out.iter_mut().enumerate().take(hi + 1).skip(lo) {
        if lag >= n {
            break;
        }
        let mut s = 0.0f32;
        for i in 0..n - lag {
            s += x[i] * x[i + lag];
        }
        *o = s;
    }
    (out, zero)
}

/// Parabola through a peak and its neighbours: the peak's place to a fraction of a step.
fn refine(prev: f32, peak: f32, next: f32) -> f64 {
    let d = prev - 2.0 * peak + next;
    if d.abs() < 1e-9 { 0.0 } else { f64::from((0.5 * (prev - next) / d).clamp(-1.0, 1.0)) }
}

/// Lag (in frames) to beats a minute.
fn bpm_of(lag: f64, fps: f64) -> f64 {
    60.0 * fps / lag
}

/// How much the ear likes a tempo, from 0 to 1, among the usual: the preferred one is 1.
fn liking(bpm: f64) -> f64 {
    let octaves = (bpm / PREFERRED).log2() / PREFERENCE_WIDTH;
    (-0.5 * octaves * octaves).exp()
}

/// The beat period of the whole track in frames (fractional), the clarity of that period (about 0 to 1), and the
/// period of the other octave if it's nearly as likely, with how nearly.
fn global_period(o: &[f32], fps: f64) -> Option<(f64, f32, Option<(f64, f32)>)> {
    let lo = (60.0 * fps / FASTEST).floor() as usize;
    let hi = (60.0 * fps / SLOWEST).ceil() as usize * 2;
    if o.len() < hi * 3 {
        return None;
    }
    let (ac, zero) = autocorrelation(o, lo, hi + 1);
    let norm = |lag: usize| ac[lag] / zero * o.len() as f32 / (o.len() - lag) as f32;
    // Each lag's strength with its multiples added (a steady beat repeats at two and four times its period), and
    // the ear's liking for the tempo it makes.
    let strength = |lag: usize| -> f32 { norm(lag) + 0.5 * if lag * 2 <= hi { norm(lag * 2) } else { 0.0 } + 0.25 * if lag * 4 <= hi { norm(lag * 4) } else { 0.0 } };
    let range = lo.max(2)..=(60.0 * fps / SLOWEST) as usize;
    let mut best: Option<(usize, f32)> = None;
    let mut scores = vec![0.0f32; hi + 2];
    for lag in range.clone() {
        let score = strength(lag) * liking(bpm_of(lag as f64, fps)) as f32;
        scores[lag] = score;
    }
    for lag in range.clone() {
        // Peaks only.
        if lag > *range.start() && lag < *range.end() && scores[lag] >= scores[lag - 1] && scores[lag] > scores[lag + 1] && best.is_none_or(|(_, s)| scores[lag] > s) {
            best = Some((lag, scores[lag]));
        }
    }
    let (lag, score) = best?;
    let shift = refine(norm(lag - 1), norm(lag), norm(lag + 1));
    let period = lag as f64 + shift;
    let clarity = norm(lag);
    // The other octave, when it's about as likely.
    let mut doubt = None;
    for other in [lag / 2, lag * 2] {
        if other > *range.start() && other < *range.end() && scores[other] > 0.0 && scores[other - 1] <= scores[other] && scores[other] >= scores[other + 1] {
            let near = scores[other] / score.max(1e-9);
            if near > 0.5 && doubt.is_none_or(|(_, n)| near > n) {
                doubt = Some((other as f64, near));
            }
        }
    }
    Some((period, clarity, doubt))
}

/// The beat period (frames) at each frame, followed through the track: each stretch of a few seconds looks again at
/// the autocorrelation near the last period, so a drummer's drift or a step in the tempo is followed.
fn local_periods(o: &[f32], fps: f64, global: f64) -> (Vec<f64>, f32) {
    let window = (fps * 8.0) as usize;
    let step = (fps * 1.0) as usize;
    let mut centres = Vec::new();
    let mut periods = Vec::new();
    let mut clarities = Vec::new();
    let mut last = global;
    let mut start = 0usize;
    while start < o.len() {
        let end = (start + window).min(o.len());
        let part = &o[start..end];
        let (lo, hi) = ((last / 1.25).floor() as usize, (last * 1.25).ceil() as usize);
        if part.len() > hi * 2 + 4 && lo >= 2 {
            let (ac, zero) = autocorrelation(part, lo.saturating_sub(1), hi + 1);
            let n = part.len();
            let norm = |lag: usize| ac[lag] / zero * n as f32 / (n - lag) as f32;
            // The strength with its double (the next beat after), weighed towards the last period.
            let score = |lag: usize| -> f32 {
                let close = ((lag as f64 / last).ln() / 0.08).powi(2);
                (norm(lag) + 0.5 * if lag * 2 < n { autocorr_at(part, lag * 2) } else { 0.0 }) * (-0.5 * close as f32).exp()
            };
            let mut best = (lo.max(2), f32::MIN);
            for lag in lo.max(2)..=hi {
                let s = score(lag);
                if s > best.1 {
                    best = (lag, s);
                }
            }
            let shift = if best.0 > lo.max(2) && best.0 < hi { refine(norm(best.0 - 1), norm(best.0), norm(best.0 + 1)) } else { 0.0 };
            let energy = zero / part.len() as f32;
            if energy > 0.05 {
                last = best.0 as f64 + shift;
                clarities.push(norm(best.0));
            }
        }
        centres.push((start + end) as f64 / 2.0);
        periods.push(last);
        start += step;
        if end == o.len() {
            break;
        }
    }
    // Smoothed a little, then laid out frame by frame.
    let smooth: Vec<f64> = (0..periods.len()).map(|i| {
        let (a, b) = (i.saturating_sub(1), (i + 2).min(periods.len()));
        let mut v: Vec<f64> = periods[a..b].to_vec();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }).collect();
    let mut out = Vec::with_capacity(o.len());
    let mut k = 0;
    for t in 0..o.len() {
        let t = t as f64;
        while k + 1 < centres.len() && centres[k + 1] <= t {
            k += 1;
        }
        let p = if k + 1 >= centres.len() || t <= centres[0] {
            smooth[k.min(smooth.len() - 1)]
        } else {
            let f = ((t - centres[k]) / (centres[k + 1] - centres[k])).clamp(0.0, 1.0);
            smooth[k] * (1.0 - f) + smooth[k + 1] * f
        };
        out.push(p);
    }
    clarities.sort_by(f32::total_cmp);
    let clarity = if clarities.is_empty() { 0.0 } else { clarities[clarities.len() / 2] };
    (out, clarity)
}

/// The normalised autocorrelation at one lag.
fn autocorr_at(x: &[f32], lag: usize) -> f32 {
    let n = x.len();
    if lag >= n {
        return 0.0;
    }
    let mean = x.iter().sum::<f32>() / n as f32;
    let x: Vec<f32> = x.iter().map(|v| v - mean).collect();
    let zero = x.iter().map(|v| v * v).sum::<f32>().max(1e-9);
    let s: f32 = (0..n - lag).map(|i| x[i] * x[i + lag]).sum();
    s / zero * n as f32 / (n - lag) as f32
}

/// The beats' frames: the chain of onsets that fits the local tempo best (the dynamic programming of Ellis's beat
/// tracker, with the tempo allowed to move).
fn chain(o: &[f32], periods: &[f64]) -> Vec<usize> {
    let n = o.len();
    let mut score = vec![0.0f32; n];
    let mut back = vec![usize::MAX; n];
    for t in 0..n {
        let p = periods[t];
        let (lo, hi) = ((p * 0.75).floor() as usize, (p * 1.33).ceil() as usize);
        let mut best = (0.0f32, usize::MAX);
        for tau in lo.max(1)..=hi {
            if tau > t {
                break;
            }
            let ln = (tau as f64 / p).ln() as f32;
            let s = score[t - tau] - TIGHTNESS * ln * ln;
            if s > best.0 {
                best = (s, t - tau);
            }
        }
        score[t] = o[t] + best.0;
        back[t] = best.1;
    }
    // The last beat: the best chain among the final stretch.
    let tail = periods.last().copied().unwrap_or(50.0).ceil() as usize;
    let from = n.saturating_sub(tail + 1);
    let Some(mut at) = (from..n).max_by(|a, b| score[*a].total_cmp(&score[*b])) else { return Vec::new() };
    let mut frames = vec![at];
    while back[at] != usize::MAX {
        at = back[at];
        frames.push(at);
    }
    frames.reverse();
    frames
}

/// A frame's place to a fraction of a frame: the strongest flux within two frames of it, with a parabola through it.
fn snap(flux: &[f32], frame: usize) -> (f64, f32) {
    let (a, b) = (frame.saturating_sub(2), (frame + 2).min(flux.len() - 1));
    let at = (a..=b).max_by(|x, y| flux[*x].total_cmp(&flux[*y])).unwrap_or(frame);
    let shift = if at > 0 && at + 1 < flux.len() { refine(flux[at - 1], flux[at], flux[at + 1]) } else { 0.0 };
    (at as f64 + shift, flux[at])
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Works out a track's rhythm from its flux (and the kick's own) at `fps` frames a second.
pub fn track(features: &Features, fps: f64, lag: f64) -> Beats {
    let flux = features.flux;
    let none = Beats::default();
    if flux.len() < (fps * 6.0) as usize || flux.iter().fold(0.0f32, |m, v| m.max(*v)) < 0.02 {
        return none;
    }
    // Too little new in the sound, for the most part, for there to be a rhythm in it (a held chord, or silence): the
    // rise in the flux at the 97th percentile of the frames, so that the one start of a held sound doesn't count.
    let around = moving_mean(flux, 40);
    let mut rises: Vec<f32> = flux.iter().zip(&around).map(|(f, m)| (f - m).max(0.0)).collect();
    rises.sort_by(f32::total_cmp);
    if rises[rises.len() * 97 / 100] < 0.003 {
        return none;
    }
    let o = envelope(flux);
    let Some((global, clarity, doubt)) = global_period(&o, fps) else { return none };
    let (periods, local_clarity) = local_periods(&o, fps, global);
    let frames = chain(&o, &periods);
    if frames.len() < 8 {
        return none;
    }
    // Each beat's time and strength, the flux's own peak near the chosen frame.
    let mut beats: Vec<(f64, f32, f32)> = Vec::new();
    for &f in &frames {
        let (at, _) = snap(flux, f);
        // How hard it was hit, over the frames after the onset where its sound is at its height.
        let (a, b) = (f.saturating_sub(1), (f + 9).min(features.power.len()));
        let hit = |v: &[f32]| v[a..b.max(a)].iter().copied().fold(0.0f32, f32::max);
        let t = at / fps + lag;
        if beats.last().is_none_or(|b| t > b.0 + 0.1) {
            beats.push((t.max(0.0), hit(features.low_power), hit(features.power)));
        }
    }
    // The ends: a beat in a stretch with nothing in it isn't one.
    let mut strengths: Vec<f32> = beats.iter().map(|b| b.2).collect();
    strengths.sort_by(f32::total_cmp);
    let typical = strengths[strengths.len() / 2];
    let weak = |b: &(f64, f32, f32)| b.2 < typical * 0.2;
    while beats.len() > 8 && weak(&beats[0]) {
        beats.remove(0);
    }
    while beats.len() > 8 && weak(&beats[beats.len() - 1]) {
        beats.pop();
    }
    let mut times: Vec<f64> = beats.iter().map(|b| b.0).collect();
    let gaps: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    let typical_gap = median(&mut gaps.clone());
    // How steady the beats are: the share of gaps within a tenth of their neighbours' middle one.
    let steady = {
        let mut ok = 0;
        for i in 0..gaps.len() {
            let (a, b) = (i.saturating_sub(4), (i + 5).min(gaps.len()));
            let mid = median(&mut gaps[a..b].to_vec());
            if (gaps[i] - mid).abs() <= mid * 0.1 {
                ok += 1;
            }
        }
        ok as f32 / gaps.len().max(1) as f32
    };
    // How many of the beats have an onset on them.
    let hits = beats.iter().filter(|b| b.2 >= typical * 0.3).count() as f32 / beats.len() as f32;
    let clear = ((local_clarity.max(clarity) - 0.05) / 0.25).clamp(0.0, 1.0);
    let confidence = (100.0 * clear * steady.powi(2) * hits).round().clamp(0.0, 100.0) as u8;
    // The tempo is the beats' own: the middle gap.
    // (Over stretches of sixteen beats, so that a beat found a frame early or late hardly moves it.)
    let span = 16.min(times.len() - 1);
    let mut lengths: Vec<f64> = (0..times.len() - span).map(|i| (times[i + span] - times[i]) / span as f64).collect();
    let mut bpm = if typical_gap > 0.0 { 60.0 / median(&mut lengths) } else { 0.0 };
    // How nearly the other octave is as likely, which lowers how sure of the tempo (not the beats) we are.
    let mut doubt = doubt.map(|(lag, near)| Sure::new((bpm_of(lag, fps) * 100.0).round() / 100.0, (near * 100.0).round().clamp(0.0, 100.0) as u8));
    // A slow song counted at double its speed, which its drums give away: every second beat is the real one.
    let slower = doubt.filter(|d| d.value < bpm && bpm / 2.0 >= SLOWEST);
    if let Some(d) = slower
        && let Some(first) = counted_double(&beats, features, fps, lag)
    {
        beats = beats.into_iter().skip(first).step_by(2).collect();
        times = beats.iter().map(|b| b.0).collect();
        doubt = Some(Sure::new((bpm * 100.0).round() / 100.0, d.confidence));
        bpm /= 2.0;
    }
    let tempo_conf = doubt.map_or(confidence, |d| (f32::from(confidence) * (1.0 - 0.5 * f32::from(d.confidence) / 100.0)).round() as u8);
    let (bars, bars_confidence) = downbeats(&beats, features, fps, lag);
    let sections = tempo_sections(&times, confidence);
    Beats { beats: times, confidence, bars, bars_confidence, bpm: Sure::new((bpm * 100.0).round() / 100.0, tempo_conf), doubt, sections }
}

/// Whether the beats are a slow song's counted at double its speed, and if so which of the first two is a real one.
/// A song's kick is on the first beat of its bar and its snare on the second, so counted double the kick is on one beat
/// in four, the snare on the one two after it, and there's little on the two between. (A song that really is that
/// fast has its snare on every second beat.)
fn counted_double(beats: &[(f64, f32, f32)], features: &Features, fps: f64, lag: f64) -> Option<usize> {
    if beats.len() < PER_BAR * 8 {
        return None;
    }
    let low: Vec<f32> = beats.iter().map(|b| b.1).collect();
    let snare: Vec<f32> = beats.iter().map(|b| snare_at(features, (((b.0 - lag) * fps).round().max(0.0)) as usize)).collect();
    let places = |v: &[f32]| -> [f32; PER_BAR] {
        let v = against_neighbours(v);
        std::array::from_fn(|p| v.iter().skip(p).step_by(PER_BAR).sum::<f32>() / v.iter().skip(p).step_by(PER_BAR).count().max(1) as f32)
    };
    let (kick, snare) = (places(&low), places(&snare));
    let one = argmax4(&kick);
    let (two, between) = ((one + 2) % PER_BAR, [(one + 1) % PER_BAR, (one + 3) % PER_BAR]);
    let double = kick[one] > kick[two] * 1.15 && snare[two] > snare[one] * 1.15 && between.iter().all(|b| kick[*b] < kick[one] * 0.85 && snare[*b] < snare[two] * 0.75);
    double.then_some(one % 2)
}

/// How sharply the middle (snare) bands rose at the beat on a frame.
fn snare_at(features: &Features, frame: usize) -> f32 {
    (frame.saturating_sub(2)..(frame + 6).min(features.mid_flux.len())).map(|j| features.mid_flux[j]).fold(0.0, f32::max)
}

/// Each beat's strength against the beats around it, so that a louder verse does not look like a downbeat.
fn against_neighbours(v: &[f32]) -> Vec<f32> {
    let m = moving_mean(v, 8);
    v.iter().zip(&m).map(|(x, m)| x / m.max(1e-9)).collect()
}

/// What each beat sounded like, for finding which of every four is the first of a bar.
struct BeatCues {
    /// How hard the low drums were hit, how sharply the low bands rose, and how sharply the middle (snare) bands rose,
    /// each against the beats around it.
    kick: Vec<f32>,
    attack: Vec<f32>,
    snare: Vec<f32>,
    /// How much the spectrum, and the notes, differ between the four beats before each beat and the four after it.
    timbre_change: Vec<f32>,
    notes_change: Vec<f32>,
}

/// The cues that speak for themselves, in the order their strengths are kept, and how big a lead counts as a clear one
/// for each. (The backbeat, which says only which beats are odd and which even, is counted with them but cannot
/// carry the decision.)
const CUES: usize = 4;
const CLEAR: [f32; CUES] = [0.3, 0.3, 0.2, 0.15];
/// The smallest level a cue's lead is measured against: the drums' are ratios (about one), the others are distances.
const FLOOR: [f32; CUES] = [0.05; CUES];

impl BeatCues {
    fn series(&self, cue: usize) -> &[f32] {
        [&self.kick, &self.attack, &self.notes_change, &self.timbre_change][cue]
    }

    /// Each cue's score for each of the four places a bar could start, over beats `from..to`, and the backbeat's.
    fn scores(&self, from: usize, to: usize) -> ([[f32; PER_BAR]; CUES], [f32; PER_BAR]) {
        let mean_at = |v: &[f32]| {
            let mut sum = [0.0f32; PER_BAR];
            let mut count = [0usize; PER_BAR];
            for (i, x) in v.iter().enumerate().take(to).skip(from) {
                sum[i % PER_BAR] += x;
                count[i % PER_BAR] += 1;
            }
            let mut out = [0.0f32; PER_BAR];
            for p in 0..PER_BAR {
                out[p] = sum[p] / count[p].max(1) as f32;
            }
            out
        };
        let snare = mean_at(&self.snare);
        // A bar that starts here has its snare on the second and fourth beats.
        let mut back = [0.0f32; PER_BAR];
        for p in 0..PER_BAR {
            back[p] = (snare[(p + 1) % PER_BAR] + snare[(p + 3) % PER_BAR] - snare[p] - snare[(p + 2) % PER_BAR]) / 2.0;
        }
        (std::array::from_fn(|c| mean_at(self.series(c))), back)
    }

    /// How clearly each cue speaks over beats `from..to`: its lead in size, held back by how likely it is to be chance.
    fn strengths(&self, from: usize, to: usize) -> [f32; CUES] {
        let (scores, _) = self.scores(from, to);
        std::array::from_fn(|c| {
            let sure = ((significance(self.series(c), from, to) - 1.0) / 3.0).clamp(0.0, 1.0);
            (lead_of(&scores[c], FLOOR[c]) / CLEAR[c]).clamp(0.0, 1.0).min(sure)
        })
    }

    /// The place the cues, weighed by `strength`, favour over beats `from..to`; each cue's own favourite; the scores.
    fn weigh(&self, from: usize, to: usize, strength: &[f32; CUES]) -> (usize, [usize; CUES], [f32; PER_BAR]) {
        let (scores, back) = self.scores(from, to);
        let mut total = [0.0f32; PER_BAR];
        for c in 0..CUES {
            let z = spread_of(&scores[c]);
            for p in 0..PER_BAR {
                total[p] += strength[c] * z[p];
            }
        }
        // The backbeat counts for less, and only where something else is clear too.
        let z = spread_of(&back);
        let loudest = strength.iter().copied().fold(0.0f32, f32::max);
        for p in 0..PER_BAR {
            total[p] += 0.3 * loudest * z[p];
        }
        (argmax4(&total), std::array::from_fn(|c| argmax4(&scores[c])), total)
    }
}

/// How many standard errors the best place's mean is above the other places' (over beats `from..to`): a cue whose
/// scores differ between places only by chance has this near zero, one that really marks a place has it large.
fn significance(v: &[f32], from: usize, to: usize) -> f32 {
    let mut sum = [0.0f64; PER_BAR];
    let mut square = [0.0f64; PER_BAR];
    let mut count = [0usize; PER_BAR];
    for (i, x) in v.iter().enumerate().take(to).skip(from) {
        sum[i % PER_BAR] += f64::from(*x);
        square[i % PER_BAR] += f64::from(*x) * f64::from(*x);
        count[i % PER_BAR] += 1;
    }
    let mean: Vec<f64> = (0..PER_BAR).map(|p| sum[p] / count[p].max(1) as f64).collect();
    let error = |p: usize| (square[p] / count[p].max(1) as f64 - mean[p] * mean[p]).max(0.0) / count[p].max(1) as f64;
    let best = (0..PER_BAR).max_by(|a, b| mean[*a].total_cmp(&mean[*b])).unwrap_or(0);
    let others: Vec<usize> = (0..PER_BAR).filter(|p| *p != best).collect();
    let lead = mean[best] - others.iter().map(|p| mean[*p]).sum::<f64>() / others.len() as f64;
    let spread = (error(best) + others.iter().map(|p| error(*p)).sum::<f64>() / (others.len() * others.len()) as f64).sqrt();
    (lead / spread.max(1e-12)) as f32
}

/// Four scores as how many spreads each is from their mean.
fn spread_of(v: &[f32; PER_BAR]) -> [f32; PER_BAR] {
    let mean = v.iter().sum::<f32>() / PER_BAR as f32;
    let sd = (v.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / PER_BAR as f32).sqrt();
    if sd < 1e-9 { [0.0; PER_BAR] } else { v.map(|x| (x - mean) / sd) }
}

fn argmax4(v: &[f32; PER_BAR]) -> usize {
    (0..PER_BAR).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(0)
}

/// How strongly one cue picks one place: the winner's lead over the others as a share of the cue's own level (at
/// least `floor`, so that a cue with next to nothing in it, whose scores differ only by rounding, does not look strong).
fn lead_of(v: &[f32; PER_BAR], floor: f32) -> f32 {
    let best = argmax4(v);
    let others = (0..PER_BAR).filter(|p| *p != best).map(|p| v[p]).sum::<f32>() / (PER_BAR - 1) as f32;
    (v[best] - others) / (v.iter().sum::<f32>() / PER_BAR as f32).abs().max(floor)
}

/// The first beat of every bar. Real music marks it in several ways at once, none of them always: the kick drum falls
/// there, the snare on the second and fourth beats, the chords change, the sound of the band changes. Each cue is
/// worked over the whole track for which of the four places in a bar it favours, and the places are scored with all
/// the cues weighed by how clearly each speaks. The confidence is how clear the cues are, how far the winner leads, how
/// well the cues agree with one another, and how steadily one place wins through the track (in stretches of eight bars).
/// Each beat is (time, low strength, strength).
fn downbeats(beats: &[(f64, f32, f32)], features: &Features, fps: f64, lag: f64) -> (Vec<f64>, u8) {
    /// How many beats make a stretch for judging how steadily one place wins.
    const STRETCH: usize = 32;
    let n = beats.len();
    if n < PER_BAR * 3 {
        return (Vec::new(), 0);
    }
    let frame_of = |t: f64| (((t - lag) * fps).round().max(0.0)) as usize;
    let frames: Vec<usize> = beats.iter().map(|b| frame_of(b.0)).collect();
    let bands = features.bands.max(1);
    let spectrum_frames = features.spectrum.len() / bands;
    // What was heard in each beat: the snare's rise, the mean spectrum and the mean notes until the next beat.
    let mut snare = vec![0.0f32; n];
    let mut attack = vec![0.0f32; n];
    let mut spectra = vec![vec![0.0f32; bands]; n];
    let mut notes = vec![[0.0f32; 12]; n];
    for i in 0..n {
        let f = frames[i];
        let next = if i + 1 < n { frames[i + 1] } else { f + (fps * 0.5) as usize };
        let end = next.clamp(f + 1, spectrum_frames.max(f + 1));
        attack[i] = (f.saturating_sub(2)..(f + 3).min(features.low_flux.len())).map(|j| features.low_flux[j]).fold(0.0, f32::max);
        snare[i] = snare_at(features, f);
        let counted = end.min(spectrum_frames).saturating_sub(f.min(spectrum_frames));
        if counted > 0 {
            for j in f..end.min(spectrum_frames) {
                for (b, s) in spectra[i].iter_mut().enumerate() {
                    *s += features.spectrum[j * bands + b] / counted as f32;
                }
            }
        }
        let step = crate::autodj_key::STEP;
        let (a, e) = (((beats[i].0 - features.chroma_lag) / step).round().max(0.0) as usize, ((beats.get(i + 1).map_or(beats[i].0 + 0.5, |b| b.0) - features.chroma_lag) / step).round().max(0.0) as usize);
        let e = e.max(a + 1).min(features.chroma.len());
        if a < e {
            for frame in &features.chroma[a..e] {
                for (k, v) in frame.iter().enumerate() {
                    notes[i][k] += v / (e - a) as f32;
                }
            }
        }
    }
    let low: Vec<f32> = beats.iter().map(|b| b.1).collect();
    let kick = against_neighbours(&low);
    let snare = against_neighbours(&snare);
    let attack = against_neighbours(&attack);
    // The distance between the sound before a beat and the sound after it, with the track's usual sound taken out.
    let change = |vectors: &[Vec<f32>]| -> Vec<f32> {
        let width = vectors[0].len();
        let over = |range: std::ops::Range<usize>| -> Vec<f32> {
            let mut sum = vec![0.0f32; width];
            for v in &vectors[range] {
                for (s, x) in sum.iter_mut().zip(v) {
                    *s += x;
                }
            }
            sum
        };
        let mut out = vec![0.0f32; n];
        for (i, slot) in out.iter_mut().enumerate().take(n.saturating_sub(PER_BAR)).skip(PER_BAR) {
            let (before, after) = (over(i - PER_BAR..i), over(i..i + PER_BAR));
            let dot: f32 = before.iter().zip(&after).map(|(a, b)| a * b).sum();
            let (la, lb) = (before.iter().map(|x| x * x).sum::<f32>().sqrt(), after.iter().map(|x| x * x).sum::<f32>().sqrt());
            *slot = 1.0 - dot / (la * lb).max(1e-9);
        }
        out
    };
    let note_vectors: Vec<Vec<f32>> = notes.iter().map(|v| v.to_vec()).collect();
    let cues = BeatCues { kick, attack, snare, timbre_change: change(&spectra), notes_change: change(&note_vectors) };
    let strength = cues.strengths(0, n);
    let (best, votes, total) = cues.weigh(0, n, &strength);
    let weight: f32 = strength.iter().sum();
    // How clearly the cues speak at all, how well they agree, how far ahead the winner is, how steady it is.
    let clear = weight.clamp(0.0, 1.0);
    let agreeing: f32 = (0..CUES).filter(|c| votes[*c] == best).map(|c| strength[c]).sum::<f32>() / weight.max(1e-9);
    let mut sorted = total;
    sorted.sort_by(f32::total_cmp);
    let lead = ((sorted[PER_BAR - 1] - sorted[PER_BAR - 2]) / weight.max(1e-9)).clamp(0.0, 1.0);
    let (mut held, mut stretches) = (0, 0);
    let mut from = 0;
    while from + STRETCH <= n {
        stretches += 1;
        held += usize::from(cues.weigh(from, from + STRETCH, &strength).0 == best);
        from += STRETCH;
    }
    let steady = if stretches == 0 { 1.0 } else { held as f32 / stretches as f32 };
    let confidence = (100.0 * clear * agreeing * lead * ((steady - 0.25) / 0.5).clamp(0.0, 1.0)).round() as u8;
    if confidence < 40 {
        return (Vec::new(), confidence);
    }
    let bars: Vec<f64> = (best..n).step_by(PER_BAR).map(|i| beats[i].0).collect();
    (bars, confidence)
}

/// Where the tempo changes: from the first beat, and again wherever the gaps settle at a tempo more than 2.5% from
/// the section's, for eight beats.
fn tempo_sections(times: &[f64], confidence: u8) -> Vec<(f64, f64, u8)> {
    if times.len() < 16 {
        return Vec::new();
    }
    let local: Vec<f64> = (0..times.len() - 1)
        .map(|i| {
            let (a, b) = (i.saturating_sub(3), (i + 4).min(times.len() - 1));
            let mut g: Vec<f64> = (a..b).map(|j| times[j + 1] - times[j]).collect();
            60.0 / median(&mut g)
        })
        .collect();
    let mut sections = vec![(times[0], local[0], confidence)];
    let mut i = 0;
    while i + 8 <= local.len() {
        let current = sections.last().map_or(local[0], |s| s.1);
        let differs = |j: usize| (local[j] - current).abs() > current * 0.025;
        if (i..i + 8).all(differs) {
            let mut v: Vec<f64> = local[i..i + 8].to_vec();
            sections.push((times[i], median(&mut v), confidence));
            i += 8;
        } else {
            i += 1;
        }
    }
    for s in &mut sections {
        s.1 = (s.1 * 100.0).round() / 100.0;
    }
    sections
}

/// A track's beats as the planner and the decks use them: the analysis, with the person's corrections laid over it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub beats: Vec<f64>,
    /// The first beat of each bar; empty when bars aren't known.
    pub bars: Vec<f64>,
    pub confidence: u8,
    pub bars_confidence: u8,
    /// The tempo of the whole track in beats a minute, and how sure; and the other octave if it's in doubt.
    pub bpm: f64,
    pub bpm_confidence: u8,
    pub doubt: Option<Sure>,
    /// A person set the tempo or the downbeat: it's sure.
    pub by_hand: bool,
}

impl Grid {
    /// The grid of an analysis (None when it has no beats).
    pub fn of(a: &Analysis) -> Option<Grid> {
        let later = &a.later;
        let hand_tempo = a.tempo_by_hand();
        let hand_downbeat = a.downbeat_by_hand();
        let analysed = !later.beats.at.is_empty();
        if !analysed && hand_tempo.is_none() {
            return None;
        }
        let mut grid = Grid { beats: later.beats.at.clone(), bars: later.bars.at.clone(), confidence: later.beats.confidence, bars_confidence: later.bars.confidence, bpm: 0.0, bpm_confidence: later.rhythm.bpm.confidence, doubt: later.rhythm.doubt, by_hand: false };
        if let Some(bpm) = hand_tempo {
            // A tempo by hand is a steady grid of its own: from the downbeat the person gave, or else the beat the
            // analysis found first.
            let period = 60.0 / bpm;
            let length = a.silence.length.max(later.beats.at.last().copied().unwrap_or(0.0));
            let anchor = hand_downbeat.or_else(|| later.beats.at.first().copied()).unwrap_or(0.0);
            let mut t = anchor - (anchor / period).floor() * period;
            let mut beats = Vec::new();
            while t <= length {
                beats.push(t);
                t += period;
            }
            let bars = match hand_downbeat {
                // Every fourth beat, counted from the beat nearest the downbeat the person gave.
                Some(d) => {
                    let nearest = (0..beats.len()).min_by(|x, y| (beats[*x] - d).abs().total_cmp(&(beats[*y] - d).abs())).unwrap_or(0);
                    beats.iter().skip(nearest % PER_BAR).step_by(PER_BAR).copied().collect()
                }
                None => Vec::new(),
            };
            grid = Grid { beats, bars, confidence: 100, bars_confidence: if hand_downbeat.is_some() { 100 } else { 0 }, bpm, bpm_confidence: 100, doubt: None, by_hand: true };
        } else if let Some(d) = hand_downbeat {
            // Only the downbeat: the bars are the analysed beats counted from the beat nearest to it.
            if let Some(i) = (0..grid.beats.len()).min_by(|x, y| (grid.beats[*x] - d).abs().total_cmp(&(grid.beats[*y] - d).abs())) {
                grid.bars = grid.beats.iter().skip(i % PER_BAR).step_by(PER_BAR).copied().collect();
                grid.bars_confidence = 100;
                grid.by_hand = true;
            }
        }
        if grid.bpm == 0.0 {
            // The tempo over stretches of sixteen beats, so one beat a little off hardly moves it.
            let span = 16.min(grid.beats.len().saturating_sub(1)).max(1);
            let mut lengths: Vec<f64> = (0..grid.beats.len().saturating_sub(span)).map(|i| (grid.beats[i + span] - grid.beats[i]) / span as f64).collect();
            let m = median(&mut lengths);
            grid.bpm = if m > 0.0 { 60.0 / m } else { 0.0 };
        }
        (grid.beats.len() >= 8 && grid.bpm > 0.0).then_some(grid)
    }

    /// The beat's fractional number at a time: whole numbers on the beats, a straight line between them, and beyond
    /// the ends at the tempo of the first or last gap.
    pub fn beat_at(&self, t: f64) -> f64 {
        let n = self.beats.len();
        if n < 2 {
            return 0.0;
        }
        let i = self.beats.partition_point(|b| *b <= t);
        let (a, b) = if i == 0 {
            (0, 1)
        } else if i >= n {
            (n - 2, n - 1)
        } else {
            (i - 1, i)
        };
        let gap = (self.beats[b] - self.beats[a]).max(1e-6);
        a as f64 + (t - self.beats[a]) / gap
    }

    /// The time of a fractional beat number (the inverse of `beat_at`).
    #[cfg(test)]
    pub fn time_of(&self, beat: f64) -> f64 {
        let n = self.beats.len();
        if n < 2 {
            return 0.0;
        }
        let a = (beat.floor().max(0.0) as usize).min(n - 2);
        self.beats[a] + (beat - a as f64) * (self.beats[a + 1] - self.beats[a])
    }

    /// The length of a beat at a time, in seconds.
    pub fn period_at(&self, t: f64) -> f64 {
        let n = self.beats.len();
        if n < 2 {
            return 0.0;
        }
        let i = self.beats.partition_point(|b| *b <= t).clamp(1, n - 1);
        // The gaps around it, so one beat a little off doesn't jerk the tempo.
        let (a, b) = (i.saturating_sub(2), (i + 2).min(n - 1));
        (self.beats[b] - self.beats[a]) / (b - a) as f64
    }

    /// The tempo at a time, in beats a minute.
    pub fn bpm_at(&self, t: f64) -> f64 {
        let p = self.period_at(t);
        if p > 0.0 { 60.0 / p } else { 0.0 }
    }

    /// Whether the grid covers a time (it isn't made up beyond its first and last beat).
    pub fn covers(&self, t: f64) -> bool {
        match (self.beats.first(), self.beats.last()) {
            (Some(a), Some(b)) => t >= *a - 0.05 && t <= *b + 0.05,
            _ => false,
        }
    }

    /// The first bar start at or after a time, or (when bars aren't known) the first beat.
    pub fn first_start_from(&self, t: f64) -> Option<f64> {
        let list = if self.bars.is_empty() { &self.beats } else { &self.bars };
        list.iter().copied().find(|b| *b >= t - 1e-6)
    }

    /// The last bar start (or beat, without bars) at or before a time.
    pub fn last_start_to(&self, t: f64) -> Option<f64> {
        let list = if self.bars.is_empty() { &self.beats } else { &self.bars };
        list.iter().copied().rev().find(|b| *b <= t + 1e-6)
    }

    /// The same grid read at half or double the tempo: with `2.0` every beat is two (the second halfway), with `0.5`
    /// every second beat is one, starting from the first bar start (or the first beat). Bars are kept when half the
    /// beats are, and dropped otherwise.
    pub fn scaled(&self, factor: f64) -> Grid {
        let mut g = self.clone();
        if (factor - 1.0).abs() < 1e-9 {
            return g;
        }
        if factor > 1.5 {
            g.beats = self.beats.windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain(self.beats.last().copied()).collect();
            g.bpm = self.bpm * 2.0;
            g.bars = self.bars.clone();
        } else {
            let first = self.bars.first().and_then(|b| self.beats.iter().position(|x| (x - b).abs() < 1e-9)).unwrap_or(0);
            g.beats = self.beats.iter().skip(first % 2).step_by(2).copied().collect();
            g.bpm = self.bpm / 2.0;
        }
        g
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const RATE: u32 = 44_100;

    /// A tiny noise generator.
    pub(crate) struct Noise(pub u32);
    impl Noise {
        pub(crate) fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
        }
    }

    /// One drum hit at a time into a mono sound: a kick (a falling low tone) or a click of noise.
    pub(crate) fn kick(x: &mut [f32], at: f64, level: f32) {
        let start = (at * f64::from(RATE)) as usize;
        for i in 0..(0.12 * f64::from(RATE)) as usize {
            if start + i >= x.len() {
                break;
            }
            let t = i as f64 / f64::from(RATE);
            let hz = 50.0 + 90.0 * (-t * 40.0).exp();
            x[start + i] += (level as f64 * (-t * 25.0).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32;
        }
    }

    pub(crate) fn hat(x: &mut [f32], at: f64, level: f32, noise: &mut Noise) {
        let start = (at * f64::from(RATE)) as usize;
        for i in 0..(0.03 * f64::from(RATE)) as usize {
            if start + i >= x.len() {
                break;
            }
            let t = i as f64 / f64::from(RATE);
            x[start + i] += level * noise.next() * (-t * 150.0).exp() as f32;
        }
    }

    /// A kick on each of `times`, with every fourth louder when `accent` is set and a hat between.
    pub(crate) fn pattern(times: &[f64], seconds: f64, accent: bool, offbeat_hat: bool) -> Vec<f32> {
        let mut x = vec![0.0f32; (seconds * f64::from(RATE)) as usize];
        let mut noise = Noise(7);
        for (i, t) in times.iter().enumerate() {
            let level = if accent && i % 4 == 0 { 0.9 } else if accent { 0.45 } else { 0.7 };
            kick(&mut x, *t, level);
            if offbeat_hat && i + 1 < times.len() {
                hat(&mut x, (t + times[i + 1]) / 2.0, 0.2, &mut noise);
            }
        }
        x
    }

    pub(crate) fn steady(bpm: f64, first: f64, seconds: f64) -> Vec<f64> {
        let period = 60.0 / bpm;
        (0..).map(|i| first + i as f64 * period).take_while(|t| *t < seconds - 0.2).collect()
    }

    pub(crate) fn stereo(x: &[f32]) -> Vec<f32> {
        x.iter().flat_map(|v| [*v, *v]).collect()
    }

    pub(crate) fn hear(x: &[f32]) -> Beats {
        let mut meter = BeatMeter::new(RATE);
        for block in stereo(x).chunks(4096) {
            meter.push(block);
        }
        meter.finish()
    }

    /// How many of the true beats have a found beat within 20 ms, and how many found beats are extra.
    pub(crate) fn within(found: &[f64], truth: &[f64], ms: f64) -> (usize, usize) {
        let hit = truth.iter().filter(|t| found.iter().any(|f| (f - **t).abs() <= ms / 1000.0)).count();
        let extra = found.iter().filter(|f| !truth.iter().any(|t| (*f - t).abs() <= ms / 1000.0)).count();
        (hit, extra)
    }

    /// One line of the figures NOTES.md quotes (seen with `--nocapture`).
    fn report(name: &str, found: &[f64], truth: &[f64], b: &Beats) {
        let (hit, extra) = within(found, truth, 20.0);
        let (hit10, _) = within(found, truth, 10.0);
        println!("BEATFIGURES {name}: {hit} of {} within 20 ms ({hit10} within 10 ms), {extra} extra, bias {:.1} ms; bpm {:.2} (confidence {}), beat confidence {}, {} bars (confidence {})", truth.len(), bias(found, truth), b.bpm.value, b.bpm.confidence, b.confidence, b.bars.len(), b.bars_confidence);
    }

    /// The mean offset of the found beats from the true ones nearest, in milliseconds.
    fn bias(found: &[f64], truth: &[f64]) -> f64 {
        let mut sum = 0.0;
        for f in found {
            let t = truth.iter().copied().min_by(|a, b| (a - f).abs().total_cmp(&(b - f).abs())).unwrap_or(*f);
            sum += f - t;
        }
        1000.0 * sum / found.len().max(1) as f64
    }

    #[test]
    fn a_click_track_s_beats_are_found_to_within_twenty_milliseconds() {
        for (bpm, first) in [(120.0, 0.5), (90.0, 0.31), (128.0, 1.2), (170.0, 0.0)] {
            let truth = steady(bpm, first, 60.0);
            let b = hear(&pattern(&truth, 60.0, false, false));
            report(&format!("clicks at {bpm}"), &b.beats, &truth, &b);
            let (hit, extra) = within(&b.beats, &truth, 20.0);
            assert!(hit as f64 >= truth.len() as f64 * 0.95, "{bpm}: {hit} of {} within 20 ms ({extra} extra), bias {:.1} ms", truth.len(), bias(&b.beats, &truth));
            assert!(extra <= 2, "{bpm}: {extra} extra");
            assert!((b.bpm.value - bpm).abs() < 0.3, "{bpm}: heard {}", b.bpm.value);
            assert!(b.confidence >= 80 && b.bpm.confidence >= 60, "{bpm}: confidence {} / {}", b.confidence, b.bpm.confidence);
        }
    }

    #[test]
    fn a_drummer_who_drifts_has_every_beat_followed() {
        // 118 BPM speeding up to 126 over a minute and a half, with a little human wobble.
        let mut times = Vec::new();
        let mut t = 0.4;
        let mut noise = Noise(3);
        while t < 90.0 {
            times.push(t + f64::from(noise.next()) * 0.004);
            let bpm = 118.0 + 8.0 * t / 90.0;
            t += 60.0 / bpm;
        }
        let b = hear(&pattern(&times, 90.0, false, false));
        let truth: Vec<f64> = times.iter().copied().filter(|t| *t < 89.5).collect();
        report("a drummer drifting 118 to 126", &b.beats, &truth, &b);
        let (hit, extra) = within(&b.beats, &truth, 20.0);
        assert!(hit as f64 >= truth.len() as f64 * 0.95, "{hit} of {} within 20 ms ({extra} extra)", truth.len());
        assert!(b.confidence >= 70, "confidence {}", b.confidence);
    }

    #[test]
    fn a_tempo_that_steps_is_followed_and_its_sections_told() {
        let mut times = steady(110.0, 0.3, 40.0);
        let step = times.last().copied().unwrap_or(0.0) + 60.0 / 120.0;
        times.extend(steady(120.0, step, step + 40.0));
        let seconds = times.last().copied().unwrap_or(0.0) + 0.5;
        let b = hear(&pattern(&times, seconds, false, false));
        report("a step from 110 to 120", &b.beats, &times, &b);
        let (hit, extra) = within(&b.beats, &times, 20.0);
        assert!(hit as f64 >= times.len() as f64 * 0.93, "{hit} of {} ({extra} extra)", times.len());
        assert!(b.sections.len() >= 2, "{:?}", b.sections);
        let (first, last) = (b.sections[0], b.sections[b.sections.len() - 1]);
        assert!((first.1 - 110.0).abs() < 2.0 && (last.1 - 120.0).abs() < 2.0, "{:?}", b.sections);
        assert!(last.0 > 36.0 && last.0 < 46.0, "step found at {}", last.0);
    }

    #[test]
    fn a_swung_pattern_and_a_syncopated_one_still_give_the_beat() {
        // Kicks on the beat, with swung off-beat hats late by a third of the beat.
        let truth = steady(100.0, 0.4, 60.0);
        let mut x = pattern(&truth, 60.0, true, false);
        let mut noise = Noise(9);
        for w in truth.windows(2) {
            hat(&mut x, w[0] + (w[1] - w[0]) * 0.66, 0.35, &mut noise);
            hat(&mut x, w[0] + (w[1] - w[0]) * 0.33, 0.15, &mut noise);
        }
        let b = hear(&x);
        report("swung hats at 100", &b.beats, &truth, &b);
        let (hit, extra) = within(&b.beats, &truth, 20.0);
        assert!(hit as f64 >= truth.len() as f64 * 0.9, "swung: {hit} of {} ({extra} extra)", truth.len());
        assert!(b.confidence >= 60, "swung: confidence {}", b.confidence);
        // A syncopated one: the kick on the beat and on the "and" of two, with a snare-like click on two and four.
        let mut x = vec![0.0f32; 60 * RATE as usize];
        let mut noise = Noise(5);
        for (i, t) in truth.iter().enumerate() {
            kick(&mut x, *t, 0.7);
            if i % 4 == 1 {
                kick(&mut x, t + 0.3, 0.5);
            }
            if i % 2 == 1 {
                hat(&mut x, *t, 0.6, &mut noise);
            }
        }
        let b = hear(&x);
        report("syncopated at 100", &b.beats, &truth, &b);
        let (hit, extra) = within(&b.beats, &truth, 20.0);
        assert!(hit as f64 >= truth.len() as f64 * 0.9, "syncopated: {hit} of {} ({extra} extra)", truth.len());
        assert!(b.confidence >= 55, "syncopated: confidence {}", b.confidence);
    }

    #[test]
    fn a_track_with_no_beat_has_no_confidence() {
        let mut noise = Noise(11);
        // Steady noise, a slow pad, silence and a rhythm-less random scatter of sounds.
        let hiss: Vec<f32> = (0..45 * RATE as usize).map(|_| noise.next() * 0.2).collect();
        let pad: Vec<f32> = (0..45 * RATE as usize).map(|i| (i as f32 * 0.03).sin() * 0.3 + (i as f32 * 0.0471).sin() * 0.2).collect();
        let silence = vec![0.0f32; 45 * RATE as usize];
        let mut scatter = vec![0.0f32; 60 * RATE as usize];
        let mut at = 0.3;
        let mut n2 = Noise(21);
        while at < 59.0 {
            kick(&mut scatter, at, 0.6);
            at += 0.2 + f64::from(n2.next().abs()) * 1.3;
        }
        for (name, x) in [("hiss", hiss), ("pad", pad), ("silence", silence), ("scatter", scatter)] {
            let b = hear(&x);
            println!("BEATFIGURES no beat ({name}): confidence {}, bars {}", b.confidence, b.bars.len());
            assert!(b.confidence < 40, "{name}: confidence {} (bpm {})", b.confidence, b.bpm.value);
            assert!(b.bars.is_empty(), "{name}");
        }
    }

    #[test]
    fn the_first_beat_of_each_bar_is_found_where_it_is_accented() {
        let truth = steady(124.0, 0.6, 64.0);
        // Make the accent fall on the third beat counted from the first found, so a fixed guess would be wrong.
        let shifted: Vec<f64> = truth.clone();
        let mut x = vec![0.0f32; 64 * RATE as usize];
        for (i, t) in shifted.iter().enumerate() {
            kick(&mut x, *t, if (i + 2) % 4 == 0 { 0.95 } else { 0.5 });
        }
        let b = hear(&x);
        println!("BEATFIGURES accented bars: confidence {}, {} bars", b.bars_confidence, b.bars.len());
        assert!(b.bars_confidence >= 60, "bars confidence {}", b.bars_confidence);
        assert!(!b.bars.is_empty());
        let wanted: Vec<f64> = shifted.iter().copied().enumerate().filter(|(i, _)| (i + 2) % 4 == 0).map(|(_, t)| t).collect();
        let (hit, _) = within(&b.bars, &wanted, 25.0);
        assert!(hit as f64 >= b.bars.len() as f64 * 0.95, "{hit} of {} bars", b.bars.len());
        // With no accent anywhere, the bars aren't told.
        let b = hear(&pattern(&truth, 64.0, false, false));
        assert!(b.bars.is_empty() || b.bars_confidence < 60, "uniform: bars confidence {}", b.bars_confidence);
    }

    #[test]
    fn the_bar_is_found_from_the_chords_and_the_backbeat_when_the_kick_does_not_say() {
        use crate::autodj_made::{self as made, Timbre};
        // Every kick equally hard, the snare on the second and fourth beats, a new chord at the start of each bar: the
        // way real pop marks its bars. The kick says nothing here; the chords and the snare must.
        let period = 60.0 / 120.0;
        let truth = steady(120.0, 0.3, 64.0);
        let mut x = vec![0.0f32; 64 * RATE as usize];
        let mut noise = Noise(11);
        for (i, t) in truth.iter().enumerate() {
            kick(&mut x, *t, 0.6);
            // The first beat counted is the third of its bar, so that a fixed guess would be wrong.
            if (i + 2) % 4 == 1 || (i + 2) % 4 == 3 {
                for _ in 0..4 {
                    hat(&mut x, *t + 0.002, 0.5, &mut noise);
                }
            }
            if (i + 2) % 4 == 0 {
                let chord: [f64; 3] = if (i + 2) / 4 % 2 == 0 { [60.0, 64.0, 67.0] } else { [62.0, 65.0, 69.0] };
                for midi in chord {
                    made::note(&mut x, *t, period * 4.0, midi, 0.1, Timbre::Soft);
                }
            }
        }
        let b = hear(&x);
        let wanted: Vec<f64> = truth.iter().copied().enumerate().filter(|(i, _)| (i + 2) % 4 == 0).map(|(_, t)| t).collect();
        println!("BEATFIGURES chords and snare: bars confidence {}, {} bars", b.bars_confidence, b.bars.len());
        assert!(b.bars_confidence >= 60, "bars confidence {}", b.bars_confidence);
        let (hit, _) = within(&b.bars, &wanted, 25.0);
        assert!(hit as f64 >= b.bars.len() as f64 * 0.95, "{hit} of {} bars", b.bars.len());
    }

    #[test]
    fn half_and_double_time_are_told_apart_as_well_as_can_be_and_the_doubt_is_kept() {
        // Kicks on every beat at 140, hats between: 140 is chosen over 70, with 70 not seen as likely.
        let truth = steady(140.0, 0.3, 60.0);
        let b = hear(&pattern(&truth, 60.0, true, true));
        assert!((b.bpm.value - 140.0).abs() < 0.5, "{}", b.bpm.value);
        // Kicks only every second beat of a 150 grid (a 75 BPM pulse): both are possible, the likelier is the one
        // nearer to 120, and the other is recorded.
        let pulse = steady(75.0, 0.3, 60.0);
        let b = hear(&pattern(&pulse, 60.0, false, true));
        assert!(b.bpm.value > 60.0, "{}", b.bpm.value);
        let in_doubt = b.doubt.is_some_and(|d| (d.value - 150.0).abs() < 2.0 || (d.value - 37.5).abs() < 1.0) || (b.bpm.value - 150.0).abs() < 2.0;
        assert!(in_doubt, "bpm {:?}, doubt {:?}", b.bpm, b.doubt);
    }

    #[test]
    fn a_slow_song_with_busy_hats_is_not_counted_double() {
        // 75 BPM: a kick on one, a snare on two, a kick on three, a snare on four, and hats and a pulsing bass on
        // them and between them all. The same drums with the snare on every second beat at 150 stay at 150.
        let song = |bpm: f64, slow: bool| {
            let seconds = 60.0;
            let mut x = vec![0.0f32; (seconds * f64::from(RATE)) as usize];
            let (mut noise, mut crack) = (Noise(7), Noise(9));
            for (i, t) in steady(bpm, 0.3, seconds).iter().enumerate() {
                let (kicks, snares) = if slow { (i % 4 == 0, i % 4 == 2) } else { (i % 2 == 0, i % 2 == 1) };
                if kicks {
                    kick(&mut x, *t, 0.9);
                }
                if snares {
                    hat(&mut x, *t, 0.8, &mut crack);
                }
                hat(&mut x, *t, 0.3, &mut noise);
                kick(&mut x, *t, 0.3);
            }
            hear(&x)
        };
        let b = song(150.0, true);
        assert!((b.bpm.value - 75.0).abs() < 0.5, "{:?} {:?}", b.bpm, b.doubt);
        let truth = steady(75.0, 0.3, 60.0);
        let (found, all) = within(&b.beats, &truth, 25.0);
        assert!(found * 100 >= all * 95, "{found} of {all}");
        let b = song(150.0, false);
        assert!((b.bpm.value - 150.0).abs() < 0.8, "{:?} {:?}", b.bpm, b.doubt);
    }

    #[test]
    fn the_bias_of_the_found_beats_is_small() {
        let truth = steady(120.0, 0.5, 40.0);
        let b = hear(&pattern(&truth, 40.0, false, false));
        let bias = bias(&b.beats, &truth);
        assert!(bias.abs() < 6.0, "bias {bias} ms");
    }

    #[test]
    fn a_grid_walks_between_beat_numbers_and_times() {
        let times = steady(120.0, 1.0, 20.0);
        let g = Grid { beats: times.clone(), bars: Vec::new(), confidence: 90, bpm: 120.0, bpm_confidence: 90, ..Grid::default() };
        assert!((g.beat_at(1.25) - 0.5).abs() < 1e-9);
        assert!((g.time_of(3.5) - 2.75).abs() < 1e-9);
        assert!((g.period_at(5.0) - 0.5).abs() < 1e-9);
        assert!((g.bpm_at(5.0) - 120.0).abs() < 1e-6);
        assert!(g.covers(5.0) && !g.covers(0.2) && !g.covers(40.0));
        assert_eq!(g.first_start_from(1.3), Some(1.5));
        assert_eq!(g.last_start_to(1.3), Some(1.0));
        let half = g.scaled(0.5);
        assert!((half.bpm - 60.0).abs() < 1e-9 && (half.beats[1] - half.beats[0] - 1.0).abs() < 1e-9);
        let double = g.scaled(2.0);
        assert!((double.beats[1] - double.beats[0] - 0.25).abs() < 1e-9);
    }
}
