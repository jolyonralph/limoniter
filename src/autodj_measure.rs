//! Auto DJ's ears: what a track's sound is like, measured as it's played through once. Loudness as EBU R128 and
//! ITU-R BS.1770-4 measure it (K-weighting worked out for any sample rate, 400 ms blocks, the absolute and relative
//! gates), the true peak (four times oversampled), where the sound starts and ends, whether it fades in, how it ends
//! (a fade-out, a natural decay, abruptly, or into silence), and a loudness curve for the later phases.
//!
//! The true-peak limiter that keeps Auto DJ's mix under its ceiling is here too, as it listens with the same
//! oversampling. Nothing here makes a sound or knows about files: it's given frames and gives numbers.

use std::collections::VecDeque;
use std::f64::consts::PI;

/// Below this (in dBFS, on the peaks of 10 ms pieces) a stretch counts as silence: the dead air at a track's ends.
pub const SILENT_DB: f64 = -60.0;
/// Where the loudness curve and the gates stop: anything quieter is taken as this.
pub const FLOOR_DB: f64 = -70.0;
/// How far an ending's fall is from the track's loudness before it counts as having begun.
const BODY_BELOW: f64 = 8.0;

/// A second-order filter in f64: the K-weighting's 38 Hz high-pass loses its way in f32.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Biquad {
    pub b: [f64; 3],
    /// a1 and a2 (a0 is 1).
    pub a: [f64; 2],
}

impl Biquad {
    /// One sample through, with its two values of state (transposed direct form II).
    fn run(&self, x: f64, s: &mut [f64; 2]) -> f64 {
        let y = self.b[0] * x + s[0];
        s[0] = self.b[1] * x - self.a[0] * y + s[1];
        s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// BS.1770's K-weighting for any sample rate: the shelf that stands for the head, then the high-pass. The standard
/// gives the coefficients only at 48 kHz; these come from the analogue filters those were made from (the constants
/// are libebur128's, MIT licensed), so they agree with the standard's at 48 kHz and hold at every other rate.
pub fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (f0, gain, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / rate).tan();
    let vh = 10f64.powf(gain / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad { b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let high = Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] };
    [shelf, high]
}

/// Loudness in LUFS from a mean square (summed over the channels, each weighted 1 as left and right are).
pub fn lufs(mean_square: f64) -> f64 {
    if mean_square <= 0.0 { f64::NEG_INFINITY } else { -0.691 + 10.0 * mean_square.log10() }
}

fn db(linear: f64) -> f64 {
    if linear <= 0.0 { f64::NEG_INFINITY } else { 20.0 * linear.log10() }
}

/// The modified Bessel function I0, for the Kaiser window.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / f64::from(k * k);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Taps of the oversampling filter, and how many samples ahead of the one being looked at it needs.
const TAPS: usize = 12;
const AHEAD: usize = TAPS / 2;

/// The three in-between points of four-times oversampling: a windowed sinc of twelve taps for each of a quarter, a
/// half and three quarters of the way from one sample to the next, each summing to one.
fn oversampling_taps() -> [[f32; TAPS]; 3] {
    let beta = 5.0;
    let half = TAPS as f64 / 2.0;
    let mut out = [[0.0f32; TAPS]; 3];
    for (phase, taps) in out.iter_mut().enumerate() {
        let f = (phase + 1) as f64 / 4.0;
        // The point is between taps AHEAD - 1 and AHEAD.
        let at = (AHEAD - 1) as f64 + f;
        let mut raw = [0.0f64; TAPS];
        for (j, r) in raw.iter_mut().enumerate() {
            let x = at - j as f64;
            let sinc = if x.abs() < 1e-12 { 1.0 } else { (PI * x).sin() / (PI * x) };
            let w = (1.0 - (x / half).powi(2)).max(0.0);
            *r = sinc * bessel_i0(beta * w.sqrt()) / bessel_i0(beta);
        }
        let sum: f64 = raw.iter().sum();
        for (t, r) in taps.iter_mut().zip(raw) {
            *t = (r / sum) as f32;
        }
    }
    out
}

/// One channel's true peak as it goes: for each sample pushed, the highest the sound reaches between the sample
/// `AHEAD` before it and the one after that (both ends and the three points between).
#[derive(Clone)]
struct PeakStream {
    taps: [[f32; TAPS]; 3],
    history: [f32; TAPS],
    pushed: usize,
}

impl PeakStream {
    fn new() -> PeakStream {
        PeakStream { taps: oversampling_taps(), history: [0.0; TAPS], pushed: 0 }
    }

    /// The peak of the stretch from sample `n - AHEAD` to `n - AHEAD + 1`, once `n` has been pushed; None until there's
    /// enough to say.
    fn push(&mut self, x: f32) -> Option<f32> {
        self.history.copy_within(1.., 0);
        self.history[TAPS - 1] = x;
        self.pushed += 1;
        if self.pushed < AHEAD + 1 {
            return None;
        }
        let h = &self.history;
        let mut peak = h[AHEAD - 1].abs().max(h[AHEAD].abs());
        for taps in &self.taps {
            let y: f32 = taps.iter().zip(h.iter()).map(|(t, v)| t * v).sum();
            peak = peak.max(y.abs());
        }
        Some(peak)
    }
}

/// The true peak of some frames (left and right one after the other), as a linear value.
#[cfg(test)]
pub fn true_peak(frames: &[f32]) -> f32 {
    let mut streams = [PeakStream::new(), PeakStream::new()];
    let mut peak = 0.0f32;
    for frame in frames.as_chunks::<2>().0.iter().copied().chain(std::iter::repeat_n([0.0, 0.0], AHEAD)) {
        for (s, v) in streams.iter_mut().zip(frame) {
            if let Some(p) = s.push(v) {
                peak = peak.max(p);
            }
        }
    }
    peak
}

/// How a track ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The level falls steadily for some seconds: a fade made in the studio (or by the player).
    FadeOut,
    /// A last sound dying away: a chord ringing out, a cymbal, a reverb's tail.
    Decay,
    /// Still loud at the very end of the file: cut off, or running on into the next track.
    Abrupt,
    /// The music stops and silence follows.
    Silence,
}

impl Ending {
    pub fn name(self) -> &'static str {
        match self {
            Ending::FadeOut => "fade-out",
            Ending::Decay => "decay",
            Ending::Abrupt => "abrupt",
            Ending::Silence => "silence",
        }
    }

    pub fn from_name(name: &str) -> Option<Ending> {
        [Ending::FadeOut, Ending::Decay, Ending::Abrupt, Ending::Silence].into_iter().find(|e| e.name() == name)
    }

    /// Whether the track ends by itself in a way a mix mustn't cut into.
    pub fn natural(self) -> bool {
        matches!(self, Ending::Decay | Ending::Silence)
    }
}

/// Everything measured of a track, each with a confidence from 0 to 100.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// How long it plays, in seconds.
    pub seconds: f64,
    /// Integrated loudness in LUFS (the floor for a silent track, with no confidence).
    pub integrated: (f64, u8),
    /// The number of 400 ms blocks the gates let through, which weighs the track in an album's loudness.
    pub blocks: usize,
    /// True peak in dBTP.
    pub true_peak: (f64, u8),
    /// Where the sound starts and ends, in seconds.
    pub start: (f64, u8),
    pub end: (f64, u8),
    /// How long it fades in for (0 for not at all).
    pub fade_in: (f64, u8),
    /// How it ends, where that ending begins, and how sure that is.
    pub ending: (Ending, f64, u8),
    /// Short-term loudness (3 s) every 100 ms, in LUFS.
    pub curve: Vec<f32>,
}

/// Listens to a track as it's pushed through, a block of frames at a time, and says what it heard at the end.
pub struct Meter {
    rate: f64,
    k: [Biquad; 2],
    /// Each channel's state in each of the two stages.
    state: [[[f64; 2]; 2]; 2],
    /// The mean square of each 100 ms, the channels summed.
    subs: Vec<f64>,
    sub_sum: f64,
    sub_count: u64,
    /// The peak and mean square of each 10 ms.
    env: Vec<(f32, f32)>,
    env_peak: f32,
    env_sum: f64,
    env_count: u64,
    frames: u64,
    peaks: [PeakStream; 2],
    peak: f32,
}

impl Meter {
    pub fn new(rate: u32) -> Meter {
        let rate = f64::from(rate.max(8000));
        Meter { rate, k: k_weighting(rate), state: [[[0.0; 2]; 2]; 2], subs: Vec::new(), sub_sum: 0.0, sub_count: 0, env: Vec::new(), env_peak: 0.0, env_sum: 0.0, env_count: 0, frames: 0, peaks: [PeakStream::new(), PeakStream::new()], peak: 0.0 }
    }

    /// Where the `n`th piece of `per_second` ends, in frames.
    fn boundary(&self, n: usize, per_second: f64) -> u64 {
        ((n as f64 + 1.0) * self.rate / per_second).round() as u64
    }

    /// Takes in frames, left and right one after the other.
    pub fn push(&mut self, frames: &[f32]) {
        for frame in frames.as_chunks::<2>().0 {
            let mut square = 0.0;
            for (c, &v) in frame.iter().enumerate() {
                let x = f64::from(v);
                let y = self.k[1].run(self.k[0].run(x, &mut self.state[c][0]), &mut self.state[c][1]);
                square += y * y;
                if let Some(p) = self.peaks[c].push(v) {
                    self.peak = self.peak.max(p);
                }
            }
            self.sub_sum += square;
            self.sub_count += 1;
            let raw = f64::from(frame[0]).powi(2) + f64::from(frame[1]).powi(2);
            self.env_sum += raw / 2.0;
            self.env_peak = self.env_peak.max(frame[0].abs()).max(frame[1].abs());
            self.env_count += 1;
            self.frames += 1;
            if self.frames >= self.boundary(self.subs.len(), 10.0) {
                self.subs.push(self.sub_sum / self.sub_count.max(1) as f64);
                self.sub_sum = 0.0;
                self.sub_count = 0;
            }
            if self.frames >= self.boundary(self.env.len(), 100.0) {
                self.env.push((self.env_peak, (self.env_sum / self.env_count.max(1) as f64) as f32));
                self.env_peak = 0.0;
                self.env_sum = 0.0;
                self.env_count = 0;
            }
        }
    }

    /// Seconds pushed so far.
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.rate
    }

    /// What was heard.
    pub fn finish(mut self) -> Measured {
        // The last few samples are looked at with silence after them, as a player stopping there would make it.
        for _ in 0..AHEAD {
            for c in 0..2 {
                if let Some(p) = self.peaks[c].push(0.0) {
                    self.peak = self.peak.max(p);
                }
            }
        }
        if self.env_count > 0 {
            self.env.push((self.env_peak, (self.env_sum / self.env_count as f64) as f32));
        }
        let seconds = self.seconds();
        let momentary = momentary(&self.subs);
        let (integrated, blocks) = gated(&momentary);
        let loud = integrated.is_finite();
        let integrated_pair = if loud { (integrated, if blocks >= 10 { 95 } else { 40 }) } else { (FLOOR_DB, 0) };
        let (start, end) = sound_bounds(&self.env, seconds);
        let reference = if loud { integrated } else { FLOOR_DB };
        let fade_in = if loud { fade_in(&self.env, &momentary, start.0, reference) } else { (0.0, 0) };
        let ending = if loud { ending(&self.env, &momentary, end.0, seconds, reference) } else { (Ending::Silence, 0.0, 0) };
        let curve = short_term(&self.subs);
        Measured { seconds, integrated: integrated_pair, blocks, true_peak: (db(f64::from(self.peak)).max(-200.0), 95), start, end, fade_in, ending, curve }
    }
}

/// The mean square of each 400 ms block, one every 100 ms (each made of four of the 100 ms pieces).
fn momentary(subs: &[f64]) -> Vec<f64> {
    if subs.len() < 4 {
        return Vec::new();
    }
    subs.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect()
}

/// Integrated loudness by BS.1770-4's two gates: blocks under -70 LUFS are left out, then those more than 10 LU under
/// the loudness of the rest. Gives the loudness (minus infinity when nothing is left) and how many blocks counted.
pub fn gated(blocks: &[f64]) -> (f64, usize) {
    let absolute: Vec<f64> = blocks.iter().copied().filter(|&z| lufs(z) > FLOOR_DB).collect();
    if absolute.is_empty() {
        return (f64::NEG_INFINITY, 0);
    }
    let first = absolute.iter().sum::<f64>() / absolute.len() as f64;
    let gate = lufs(first) - 10.0;
    let relative: Vec<f64> = absolute.into_iter().filter(|&z| lufs(z) > gate).collect();
    if relative.is_empty() {
        return (f64::NEG_INFINITY, 0);
    }
    (lufs(relative.iter().sum::<f64>() / relative.len() as f64), relative.len())
}

/// Short-term loudness (the last 3 s) at the end of every 100 ms, the first few over what there is so far.
fn short_term(subs: &[f64]) -> Vec<f32> {
    let mut out = Vec::with_capacity(subs.len());
    let mut sum = 0.0;
    for (i, &z) in subs.iter().enumerate() {
        sum += z;
        if i >= 30 {
            sum -= subs[i - 30];
        }
        let n = (i + 1).min(30) as f64;
        let value = lufs((sum / n).max(0.0)).max(FLOOR_DB);
        out.push(((value * 10.0).round() / 10.0) as f32);
    }
    out
}

/// The time (seconds) at the end of the `i`th momentary block.
fn block_end(i: usize) -> f64 {
    (i + 4) as f64 / 10.0
}

/// A 10 ms piece's level, on the same scale as the loudness (both channels counted), though not K-weighted.
fn env_db(env: &[(f32, f32)], i: usize) -> f64 {
    let ms = f64::from(env[i].1) * 2.0;
    if ms <= 1e-20 { -200.0 } else { -0.691 + 10.0 * ms.log10() }
}

/// Where the sound starts and ends (the silence before and after it trimmed), each with how sure that is: sure when
/// what's trimmed is well under the line, less so when it's noise close to it.
fn sound_bounds(env: &[(f32, f32)], seconds: f64) -> ((f64, u8), (f64, u8)) {
    let line = 10f64.powf(SILENT_DB / 20.0) as f32;
    let first = env.iter().position(|(p, _)| *p > line);
    let last = env.iter().rposition(|(p, _)| *p > line);
    let (Some(first), Some(last)) = (first, last) else { return ((0.0, 0), (seconds, 0)) };
    let sureness = |part: &[(f32, f32)]| -> u8 {
        let loudest = part.iter().fold(0.0f32, |a, (p, _)| a.max(*p));
        let level = db(f64::from(loudest));
        if part.is_empty() {
            90
        } else if level < -80.0 {
            95
        } else if level < -70.0 {
            85
        } else {
            65
        }
    };
    let start = (first as f64 / 100.0 - 0.01).max(0.0);
    let end = ((last + 1) as f64 / 100.0 + 0.01).min(seconds);
    ((start, sureness(&env[..first])), (end, sureness(&env[last + 1..])))
}

/// A straight line through some points: its slope, where it is at `x = 0`, and how well it fits (R², 0 to 1).
fn fit(points: &[(f64, f64)]) -> (f64, f64, f64) {
    let n = points.len() as f64;
    if points.len() < 2 {
        return (0.0, points.first().map_or(0.0, |p| p.1), 0.0);
    }
    let (sx, sy) = points.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (mx, my) = (sx / n, sy / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in points {
        sxx += (x - mx) * (x - mx);
        sxy += (x - mx) * (y - my);
        syy += (y - my) * (y - my);
    }
    if sxx <= 0.0 {
        return (0.0, my, 0.0);
    }
    let slope = sxy / sxx;
    let r2 = if syy <= 0.0 { 1.0 } else { (sxy * sxy / (sxx * syy)).clamp(0.0, 1.0) };
    (slope, my - slope * mx, r2)
}

/// The 10 ms levels (dB) from `from` to `to` seconds, above the silence line, as points to fit.
fn env_points(env: &[(f32, f32)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let (a, b) = ((from * 100.0).floor().max(0.0) as usize, ((to * 100.0).ceil() as usize).min(env.len()));
    (a..b).map(|i| ((i as f64 + 0.5) / 100.0, env_db(env, i))).filter(|(_, v)| *v > SILENT_DB - 6.0).collect()
}

/// Whether, and for how long, the track fades in: the level climbing steadily from well under the track's own to it
/// over two seconds or more.
fn fade_in(env: &[(f32, f32)], momentary: &[f64], start: f64, reference: f64) -> (f64, u8) {
    let Some(reached) = momentary.iter().enumerate().position(|(i, &z)| block_end(i) > start && lufs(z) >= reference - 3.0) else { return (0.0, 50) };
    let reached = block_end(reached);
    if reached - start < 2.0 {
        return (0.0, 85);
    }
    let points = env_points(env, start, reached);
    let (slope, at_zero, r2) = fit(&points);
    let level_at_start = at_zero + slope * start;
    if slope <= 0.0 || r2 < 0.6 || level_at_start > reference - 15.0 {
        // A quiet opening that isn't a steady climb: not taken as a fade-in, but not surely not one either.
        return (0.0, 60);
    }
    let full = ((reference - at_zero) / slope).clamp(start, reached + 2.0);
    (full - start, (50.0 + 45.0 * r2) as u8)
}

/// How the track ends: where its body's level last was, how long it took from there to fall silent, and the shape
/// of that fall (steady and long is a fade, short and smooth is a decay).
fn ending(env: &[(f32, f32)], momentary: &[f64], end: f64, seconds: f64, reference: f64) -> (Ending, f64, u8) {
    let last_loud = momentary.iter().enumerate().rev().find(|(i, z)| block_end(*i) <= end + 0.05 && lufs(**z) >= reference - BODY_BELOW).map(|(i, _)| block_end(i));
    let Some(last_loud) = last_loud else { return (Ending::Decay, end, 30) };
    let tail = end - last_loud;
    if tail < 0.5 {
        return if seconds - end < 1.0 { (Ending::Abrupt, end, 85) } else { (Ending::Silence, end, 85) };
    }
    let points = env_points(env, last_loud - 0.4, end);
    let (slope, at_zero, r2) = fit(&points);
    // Where the fall began: the line followed back up to the body's level.
    let began = if slope < 0.0 { ((reference - at_zero) / slope).clamp(last_loud - 4.0, last_loud) } else { last_loud };
    // Music still going on under a fade keeps its ups and downs; a dying sound falls smoothly.
    let spread = if points.len() > 2 { (points.iter().map(|(x, y)| (y - (at_zero + slope * x)).powi(2)).sum::<f64>() / points.len() as f64).sqrt() } else { 0.0 };
    let rhythmic = spread >= 1.5;
    if rhythmic && tail >= 2.0 {
        (Ending::FadeOut, began, if r2 >= 0.7 { 85 } else { 65 })
    } else if tail < 3.5 {
        (Ending::Decay, began, if rhythmic { 60 } else { 85 })
    } else if tail >= 6.0 {
        (Ending::FadeOut, began, 65)
    } else {
        (Ending::Decay, began, 60)
    }
}

/// A look-ahead limiter that keeps the true peak under a ceiling. The gain needed at each frame (from the
/// oversampled peaks) is the lowest over the next few milliseconds, recovers slowly, and is smoothed by an average
/// as long as the look-ahead, so it's already down when a peak arrives and never clicks. The sound comes out that
/// many frames later; under the ceiling it comes out exactly as it went in.
pub struct Limiter {
    rate: u32,
    ceiling: f32,
    look: usize,
    peaks: [PeakStream; 2],
    /// The peak of the stretch before the frame being worked out, to take with the one after it.
    last_stretch: f32,
    /// Frames waiting to come out.
    held: VecDeque<[f32; 2]>,
    /// The lowest gain wanted over the look-ahead, as a queue of (frame, gain) rising from front to back.
    mins: VecDeque<(u64, f32)>,
    recovering: f32,
    release: f32,
    smooth: VecDeque<f32>,
    smooth_sum: f64,
    /// How many gains in `smooth` are under one: with none, the gain is exactly one.
    under: usize,
    worked: u64,
    /// Silent frames pushed to empty it, which don't come out.
    padding: usize,
}

/// A little under the ceiling is aimed at, as the gain moving between samples can lift a peak between them a touch.
const AIM: f32 = 0.985;

impl Limiter {
    /// A limiter at `ceiling_db` dBTP, looking ahead 5 ms and recovering over about 200 ms.
    pub fn new(rate: u32, ceiling_db: f64) -> Limiter {
        let r = f64::from(rate.max(8000));
        let look = (r * 0.005).round().max(8.0) as usize;
        Limiter { rate, ceiling: 10f64.powf(ceiling_db / 20.0) as f32, look, peaks: [PeakStream::new(), PeakStream::new()], last_stretch: 0.0, held: VecDeque::new(), mins: VecDeque::new(), recovering: 1.0, release: (-1.0 / (0.2 * r)).exp() as f32, smooth: VecDeque::new(), smooth_sum: 0.0, under: 0, worked: 0, padding: 0 }
    }

    pub fn set_ceiling(&mut self, ceiling_db: f64) {
        self.ceiling = 10f64.powf(ceiling_db / 20.0) as f32;
    }

    /// Frames taken in that haven't come out yet.
    pub fn holding(&self) -> usize {
        self.held.len().saturating_sub(self.padding)
    }

    /// Forgets everything waiting (a skip or a seek).
    pub fn reset(&mut self) {
        let ceiling = self.ceiling;
        *self = Limiter::new(self.rate, 0.0);
        self.ceiling = ceiling;
    }

    /// Takes in frames and adds what's ready to `out`.
    pub fn process(&mut self, frames: &[[f32; 2]], out: &mut Vec<[f32; 2]>) {
        for &frame in frames {
            self.push(frame, out);
        }
    }

    /// Lets out everything still waiting, as if silence followed, and starts afresh.
    pub fn flush(&mut self, out: &mut Vec<[f32; 2]>) {
        let real = self.holding();
        let start = out.len();
        while out.len() - start < real {
            self.padding += 1;
            self.push([0.0, 0.0], out);
        }
        out.truncate(start + real);
        self.reset();
    }

    fn push(&mut self, frame: [f32; 2], out: &mut Vec<[f32; 2]>) {
        self.held.push_back(frame);
        let (Some(l), Some(r)) = (self.peaks[0].push(frame[0]), self.peaks[1].push(frame[1])) else { return };
        // The stretch from frame `worked` to the next is known: that frame's peak is the larger of it and the one
        // before it.
        let stretch = l.max(r);
        let peak = stretch.max(self.last_stretch);
        self.last_stretch = stretch;
        let aim = self.ceiling * AIM;
        let wanted = if peak > aim { aim / peak } else { 1.0 };
        let n = self.worked;
        self.worked += 1;
        while self.mins.back().is_some_and(|&(_, g)| g >= wanted) {
            self.mins.pop_back();
        }
        self.mins.push_back((n, wanted));
        while self.mins.front().is_some_and(|&(i, _)| i + (self.look as u64) <= n) {
            self.mins.pop_front();
        }
        let lowest = self.mins.front().map_or(1.0, |&(_, g)| g);
        let recovered = 1.0 - (1.0 - self.recovering) * self.release;
        self.recovering = if 1.0 - recovered < 1e-6 { lowest.min(1.0) } else { recovered.min(lowest) };
        self.smooth.push_back(self.recovering);
        self.smooth_sum += f64::from(self.recovering);
        if self.recovering < 1.0 {
            self.under += 1;
        }
        if self.smooth.len() > self.look {
            let gone = self.smooth.pop_front().unwrap_or(1.0);
            self.smooth_sum -= f64::from(gone);
            if gone < 1.0 {
                self.under -= 1;
            }
        }
        if self.smooth.len() < self.look {
            return;
        }
        let gain = if self.under == 0 {
            // Exactly one, and the running sum set straight, so that sound under the ceiling is untouched.
            self.smooth_sum = self.look as f64;
            1.0
        } else {
            (self.smooth_sum / self.look as f64) as f32
        };
        if let Some(x) = self.held.pop_front() {
            if self.padding > 0 && self.held.len() < self.padding {
                self.padding -= 1;
            }
            out.push([x[0] * gain, x[1] * gain]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f64, amplitude: f64, seconds: f64, phase: f64) -> Vec<f32> {
        let n = (seconds * f64::from(rate)) as usize;
        (0..n)
            .flat_map(|i| {
                let v = (amplitude * (2.0 * PI * hz * i as f64 / f64::from(rate) + phase).sin()) as f32;
                [v, v]
            })
            .collect()
    }

    fn silence(rate: u32, seconds: f64) -> Vec<f32> {
        vec![0.0; (seconds * f64::from(rate)) as usize * 2]
    }

    fn measure(rate: u32, frames: &[f32]) -> Measured {
        let mut meter = Meter::new(rate);
        for piece in frames.chunks(4096) {
            meter.push(piece);
        }
        meter.finish()
    }

    #[test]
    fn k_weighting_agrees_with_the_standard_at_48_khz() {
        let [shelf, high] = k_weighting(48_000.0);
        let want_shelf = [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585];
        let got_shelf = [shelf.b[0], shelf.b[1], shelf.b[2], shelf.a[0], shelf.a[1]];
        for (g, w) in got_shelf.iter().zip(want_shelf) {
            assert!((g - w).abs() < 1e-8, "{got_shelf:?}");
        }
        assert_eq!(high.b, [1.0, -2.0, 1.0]);
        assert!((high.a[0] + 1.99004745483398).abs() < 1e-8 && (high.a[1] - 0.99007225036621).abs() < 1e-8, "{high:?}");
    }

    #[test]
    fn a_1khz_sine_at_minus_20_dbfs_reads_minus_20_lufs_at_both_rates() {
        for rate in [44_100, 48_000] {
            let m = measure(rate, &sine(rate, 1000.0, 0.1, 20.0, 0.0));
            assert!((m.integrated.0 + 20.0).abs() < 0.1, "{rate}: {}", m.integrated.0);
            assert!(m.integrated.1 >= 90);
            // The curve is the same steady level once three seconds are in.
            assert!(m.curve.len() >= 199 && m.curve[100..].iter().all(|v| (v + 20.0).abs() < 0.15), "{:?}", &m.curve[100..110]);
        }
    }

    #[test]
    fn other_rates_measure_the_same() {
        for rate in [22_050, 32_000, 96_000] {
            let m = measure(rate, &sine(rate, 1000.0, 0.1, 10.0, 0.0));
            assert!((m.integrated.0 + 20.0).abs() < 0.15, "{rate}: {}", m.integrated.0);
        }
    }

    #[test]
    fn the_gates_leave_out_silence_and_much_quieter_passages() {
        let rate = 48_000;
        // Ten seconds at -20 and a minute of silence: the silence doesn't pull the loudness down.
        let mut frames = sine(rate, 1000.0, 0.1, 10.0, 0.0);
        frames.extend(silence(rate, 60.0));
        let m = measure(rate, &frames);
        assert!((m.integrated.0 + 20.0).abs() < 0.1, "absolute gate: {}", m.integrated.0);
        // Ten seconds at -20 and a minute 30 dB quieter: the relative gate leaves the quiet minute out too.
        let mut frames = sine(rate, 1000.0, 0.1, 10.0, 0.0);
        frames.extend(sine(rate, 1000.0, 0.1 * 10f64.powf(-30.0 / 20.0), 60.0, 0.0));
        let m = measure(rate, &frames);
        assert!((m.integrated.0 + 20.0).abs() < 0.1, "relative gate: {}", m.integrated.0);
        // But one only 5 dB quieter counts, and brings it down.
        let mut frames = sine(rate, 1000.0, 0.1, 10.0, 0.0);
        frames.extend(sine(rate, 1000.0, 0.1 * 10f64.powf(-5.0 / 20.0), 60.0, 0.0));
        assert!(measure(rate, &frames).integrated.0 < -23.0);
        // A silent track has no loudness, and says it isn't sure of one.
        let m = measure(rate, &silence(rate, 5.0));
        assert_eq!(m.integrated, (FLOOR_DB, 0));
    }

    #[test]
    fn the_true_peak_catches_a_peak_between_samples() {
        // A quarter of the rate at 45 degrees: every sample is at 0.707 of the wave's height, which is 1.
        let rate = 48_000;
        let frames = sine(rate, 12_000.0, 1.0, 1.0, PI / 4.0);
        let sample_peak = frames.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!((db(f64::from(sample_peak)) + 3.01).abs() < 0.05, "{sample_peak}");
        let m = measure(rate, &frames);
        assert!(m.true_peak.0.abs() < 0.3, "true peak {} dBTP", m.true_peak.0);
        // A slower wave's peak is its own height.
        let m = measure(rate, &sine(rate, 997.0, 0.5, 1.0, 0.0));
        assert!((m.true_peak.0 - db(0.5)).abs() < 0.05, "{}", m.true_peak.0);
    }

    #[test]
    fn the_silence_at_either_end_is_found() {
        let rate = 44_100;
        let mut frames = silence(rate, 2.0);
        frames.extend(sine(rate, 440.0, 0.5, 5.0, 0.0));
        frames.extend(silence(rate, 3.0));
        let m = measure(rate, &frames);
        assert!((m.start.0 - 2.0).abs() < 0.03 && m.start.1 >= 90, "{:?}", m.start);
        assert!((m.end.0 - 7.0).abs() < 0.03 && m.end.1 >= 90, "{:?}", m.end);
        assert!((m.seconds - 10.0).abs() < 0.01);
        // With none, the sound starts at the start.
        let m = measure(rate, &sine(rate, 440.0, 0.5, 3.0, 0.0));
        assert!(m.start.0 < 0.001 && m.start.1 >= 80, "{:?}", m.start);
    }

    /// A tone whose level (in dB under 0.5) follows `level` through time.
    fn shaped(rate: u32, seconds: f64, level: impl Fn(f64) -> f64) -> Vec<f32> {
        let n = (seconds * f64::from(rate)) as usize;
        (0..n)
            .flat_map(|i| {
                let t = i as f64 / f64::from(rate);
                let v = (0.5 * 10f64.powf(level(t) / 20.0) * (2.0 * PI * 330.0 * t).sin()) as f32;
                [v, v]
            })
            .collect()
    }

    /// Music with a beat: a tone that pulses twice a second.
    fn beat(t: f64) -> f64 {
        if (t * 2.0).fract() < 0.5 { 0.0 } else { -12.0 }
    }

    #[test]
    fn a_fade_in_is_found_and_a_straight_start_isnt_one() {
        let rate = 22_050;
        let m = measure(rate, &shaped(rate, 30.0, |t| if t < 6.0 { -66.0 + 11.0 * t } else { 0.0 }));
        assert!(m.fade_in.0 > 4.0 && m.fade_in.0 < 7.0 && m.fade_in.1 >= 60, "{:?} from {:?}", m.fade_in, m.start);
        let m = measure(rate, &shaped(rate, 30.0, |_| 0.0));
        assert!(m.fade_in.0 == 0.0 && m.fade_in.1 >= 80, "{:?}", m.fade_in);
    }

    #[test]
    fn each_kind_of_ending_is_found() {
        let rate = 22_050;
        // A fade-out of eight seconds over music with a beat, from 40 seconds in.
        let m = measure(rate, &shaped(rate, 50.0, |t| beat(t) + if t < 40.0 { 0.0 } else { -8.0 * (t - 40.0) }));
        assert_eq!(m.ending.0, Ending::FadeOut, "{m:?}");
        assert!((m.ending.1 - 40.0).abs() < 1.5 && m.ending.2 >= 60, "{:?}", m.ending);
        // A long smooth fade of a steady tone is a fade too.
        let m = measure(rate, &shaped(rate, 50.0, |t| if t < 38.0 { 0.0 } else { -6.0 * (t - 38.0) }));
        assert_eq!(m.ending.0, Ending::FadeOut, "{:?}", m.ending);
        // A last note dying away: a decay, where the note was struck.
        let m = measure(rate, &shaped(rate, 30.0, |t| if t < 25.0 { 0.0 } else { -8.686 * (t - 25.0) / 0.4 }));
        assert_eq!(m.ending.0, Ending::Decay, "{:?}", m.ending);
        assert!((m.ending.1 - 25.0).abs() < 0.6 && m.ending.2 >= 60, "{:?}", m.ending);
        assert!(m.ending.0.natural());
        // Loud to the very end of the file.
        let m = measure(rate, &shaped(rate, 20.0, beat));
        assert_eq!(m.ending.0, Ending::Abrupt, "{:?}", m.ending);
        assert!(!m.ending.0.natural());
        // Stopping, then four seconds of silence.
        let mut frames = shaped(rate, 20.0, beat);
        frames.extend(silence(rate, 4.0));
        let m = measure(rate, &frames);
        assert_eq!(m.ending.0, Ending::Silence, "{:?}", m.ending);
        assert!((m.ending.1 - 20.0).abs() < 0.05 && (m.end.0 - 20.0).abs() < 0.05, "{:?} {:?}", m.ending, m.end);
    }

    fn limit(limiter: &mut Limiter, frames: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        limiter.process(frames.as_chunks::<2>().0, &mut out);
        limiter.flush(&mut out);
        out.into_iter().flatten().collect()
    }

    #[test]
    fn the_limiter_lets_quiet_sound_through_untouched_and_all_of_it() {
        let rate = 44_100;
        let frames = sine(rate, 440.0, 0.5, 2.0, 0.3);
        let mut limiter = Limiter::new(rate, -1.0);
        let out = limit(&mut limiter, &frames);
        assert_eq!(out.len(), frames.len(), "nothing is lost or added");
        assert!(out == frames, "under the ceiling, the sound is exactly as it was");
    }

    #[test]
    fn the_limiter_keeps_the_true_peak_under_its_ceiling() {
        let rate = 48_000;
        // Loud, with peaks between the samples well over 0 dBTP, and a sudden jump.
        let mut frames = sine(rate, 12_000.0, 1.4, 1.0, PI / 4.0);
        frames.extend(sine(rate, 100.0, 0.3, 0.5, 0.0));
        frames.extend(sine(rate, 3_000.0, 1.6, 1.0, 0.1));
        let mut limiter = Limiter::new(rate, -1.0);
        let out = limit(&mut limiter, &frames);
        assert_eq!(out.len(), frames.len());
        let peak = db(f64::from(true_peak(&out)));
        assert!(peak <= -1.0 + 0.01, "{peak} dBTP");
        // And it lets go again: the quiet part in the middle comes back to its own level (0.3) over a few tenths.
        let middle = &out[(rate as usize * 14 / 10) * 2..(rate as usize * 3 / 2) * 2];
        let loudest = middle.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(loudest > 0.28 && loudest <= 0.3, "{loudest}");
    }

    #[test]
    fn the_limiter_moves_its_gain_without_a_click() {
        let rate = 48_000;
        let mut frames = sine(rate, 50.0, 0.2, 0.5, 0.0);
        frames.extend(sine(rate, 50.0, 2.0, 0.5, 0.0));
        let mut limiter = Limiter::new(rate, -1.0);
        let out = limit(&mut limiter, &frames);
        // A 50 Hz wave moves at most about 2π·50/48000 of its height in a sample; a click would move much more.
        let most = out.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        assert!(most < 0.02, "{most}");
    }
}
