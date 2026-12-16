//! Pitch for the sound editor, all written here: finding the pitch of a sound (the YIN method: a difference function
//! made independent of loudness, the first dip under a threshold, and a parabola through it), naming it as a note and
//! cents, and moving it: resampling (the pitch and the length change together), and WSOLA time-stretching (the
//! length changes and the pitch stays), which with resampling changes the pitch and keeps the length.

use crate::audio_out::resample;

/// A pitch found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pitch {
    pub hz: f64,
    /// 0 to 1: how clearly periodic the sound was (1 is a clean tone).
    pub clarity: f32,
}

/// The names of the twelve notes.
const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// A pitch as the nearest note and how far off it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// MIDI's number: 69 is A4, 440 Hz.
    pub midi: i32,
    /// -50 to 50.
    pub cents: f32,
    /// The exact (fractional) MIDI number.
    pub exact: f64,
}

impl Note {
    pub fn of(hz: f64) -> Note {
        let exact = 69.0 + 12.0 * (hz / 440.0).log2();
        let midi = exact.round() as i32;
        Note { midi, cents: ((exact - f64::from(midi)) * 100.0) as f32, exact }
    }

    pub fn name(&self) -> String {
        format!("{}{}", NAMES[self.midi.rem_euclid(12) as usize], self.midi.div_euclid(12) - 1)
    }

    /// The nearest note's own frequency.
    pub fn hz(&self) -> f64 {
        440.0 * 2f64.powf(f64::from(self.midi - 69) / 12.0)
    }
}

/// A note's name and how far a pitch is off it, from the exact MIDI number: "A4", "C#3 +12 cents".
pub fn describe(exact: f64) -> String {
    let n = Note::of(440.0 * 2f64.powf((exact - 69.0) / 12.0));
    let cents = (exact - f64::from(n.midi)) * 100.0;
    if cents.abs() < 0.5 { n.name() } else { format!("{} {:+.0} {}", n.name(), cents, crate::i18n::tr("cents")) }
}

/// The name of a note by its MIDI number alone: 60 is "C4".
pub fn midi_name(midi: i32) -> String {
    format!("{}{}", NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

/// The names of the twelve notes, C first.
pub fn note_names() -> &'static [&'static str; 12] {
    &NAMES
}

/// The note of a given class (0 is C, 11 is B) nearest to a pitch, in any octave.
pub fn nearest_of_class(exact: f64, class: i32) -> i32 {
    let base = (exact / 12.0).round() as i32 * 12 + class.rem_euclid(12);
    [base - 12, base, base + 12].into_iter().min_by(|a, b| (f64::from(*a) - exact).abs().total_cmp(&(f64::from(*b) - exact).abs())).unwrap_or(base)
}

/// The semitones to move a sound found at `found` (an exact MIDI number) so that it is `target`.
pub fn semitones_to(found: f64, target: f64) -> f64 {
    target - found
}

/// A tracker sample's relative note and finetune (in 128ths of a semitone) for a shift of `semitones`.
pub fn tuning_of(semitones: f64) -> (i8, i8) {
    let total = (semitones * 128.0).round();
    let relative = (total / 128.0).round().clamp(-96.0, 95.0);
    (relative as i8, (total - relative * 128.0).clamp(-128.0, 127.0) as i8)
}

/// One YIN estimate over a frame: the period in samples and the dip's depth (0 is perfect).
fn yin_frame(x: &[f32], tau_min: usize, tau_max: usize, window: usize) -> Option<(f64, f32)> {
    let mut diff = vec![0.0f64; tau_max + 1];
    for (tau, d) in diff.iter_mut().enumerate().skip(1) {
        let mut sum = 0.0f64;
        for j in 0..window {
            let e = f64::from(x[j] - x[j + tau]);
            sum += e * e;
        }
        *d = sum;
    }
    // The cumulative mean normalised difference.
    let mut cmnd = vec![1.0f64; tau_max + 1];
    let mut running = 0.0;
    for tau in 1..=tau_max {
        running += diff[tau];
        cmnd[tau] = if running > 0.0 { diff[tau] * tau as f64 / running } else { 1.0 };
    }
    const THRESHOLD: f64 = 0.15;
    let mut tau = tau_min.max(2);
    let mut found = None;
    while tau < tau_max {
        if cmnd[tau] < THRESHOLD {
            while tau + 1 < tau_max && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            found = Some(tau);
            break;
        }
        tau += 1;
    }
    // With no dip under the threshold, the lowest point, if it's a fairly good one.
    let tau = found.or_else(|| {
        let best = (tau_min.max(2)..tau_max).min_by(|&a, &b| cmnd[a].total_cmp(&cmnd[b]))?;
        (cmnd[best] < 0.3).then_some(best)
    })?;
    let depth = cmnd[tau];
    // A parabola through the dip and its neighbours.
    let (a, b, c) = (cmnd[tau - 1], cmnd[tau], cmnd[(tau + 1).min(tau_max)]);
    let denom = a - 2.0 * b + c;
    let shift = if denom.abs() > 1e-12 { 0.5 * (a - c) / denom } else { 0.0 };
    Some((tau as f64 + shift.clamp(-1.0, 1.0), depth as f32))
}

/// The pitch of a sound (one channel), from about 50 Hz to 2 kHz: the middle value of the estimates from frames
/// spread along it, leaving out the quiet ones and the unclear.
pub fn detect(x: &[f32], rate: f64) -> Option<Pitch> {
    if x.len() < 64 || rate < 1000.0 {
        return None;
    }
    let tau_min = (rate / 2000.0).floor().max(2.0) as usize;
    let tau_max = ((rate / 50.0) as usize).min(x.len() / 2).max(tau_min + 2);
    if x.len() < tau_max * 2 {
        return None;
    }
    let window = tau_max.clamp(512, 4096).min(x.len() - tau_max);
    let frame = window + tau_max;
    let frames = ((x.len() - frame) / (window / 2).max(1) + 1).clamp(1, 24);
    let mut found: Vec<(f64, f32)> = Vec::new();
    for k in 0..frames {
        let start = if frames == 1 { 0 } else { (x.len() - frame) * k / (frames - 1) };
        let part = &x[start..start + frame];
        let rms = (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt();
        if rms < 0.003 {
            continue;
        }
        if let Some((tau, depth)) = yin_frame(part, tau_min, tau_max, window)
            && depth < 0.3
        {
            found.push((rate / tau, depth));
        }
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (hz, _) = found[found.len() / 2];
    let clarity = 1.0 - found.iter().map(|f| f.1).sum::<f32>() / found.len() as f32;
    Some(Pitch { hz, clarity })
}

/// The stretching of sound as a stream, by the same waveform-similarity overlap-add as `stretch`: sound is pushed in
/// as it comes and stretched sound pulled out, and the ratio may be changed at any moment, so a tempo can be eased
/// from one value to another while it plays. Frames are interleaved, `channels` to a frame.
///
/// Each frame of the output is taken from near where it belongs in the input and shifted to where it fits best on
/// what was laid down before it, and the input is advanced by `hop / ratio` for each output hop, so the ratio of the
/// moment sets how fast the input is used. At a ratio of exactly one the search is skipped and the sound passes as it
/// was, at no cost.
pub struct Stretcher {
    channels: usize,
    size: usize,
    hop: usize,
    tol: usize,
    step: usize,
    window: Vec<f32>,
    /// The input kept, from frame `base` of the whole stream.
    input: Vec<Vec<f32>>,
    base: usize,
    /// No more input will come: what's past its end is silence.
    finished: bool,
    /// Where the next frame belongs in the input (a fraction of a frame), and where the last was taken from.
    ideal: f64,
    chosen: usize,
    frames_made: usize,
    acc: Vec<Vec<f32>>,
    ready: std::collections::VecDeque<f32>,
    ratio: f64,
    /// Where in the input the end of what's ready is.
    end_position: f64,
    /// Frames brought out so far, and where in the input each hop of output not yet all brought out was taken from
    /// (from hop number `log_first`), so that `position` can say where the sound being given is from.
    pulled: usize,
    log: std::collections::VecDeque<usize>,
    log_first: usize,
}

impl Stretcher {
    pub fn new(channels: usize, rate: f64) -> Stretcher {
        let channels = channels.max(1);
        let size = (((rate * 0.04) as usize) & !1).clamp(128, 4096);
        let window = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos()).collect();
        Stretcher { channels, size, hop: size / 2, tol: size / 4, step: ((rate / 8000.0) as usize).clamp(1, 8), window, input: vec![Vec::new(); channels], base: 0, finished: false, ideal: 0.0, chosen: 0, frames_made: 0, acc: vec![vec![0.0; size]; channels], ready: std::collections::VecDeque::new(), ratio: 1.0, end_position: 0.0, pulled: 0, log: std::collections::VecDeque::new(), log_first: 0 }
    }

    /// How long the output is for the input: 2 is twice as long (half as fast), 0.5 half as long. It may be changed
    /// whenever; it takes effect from the next frame.
    pub fn set_ratio(&mut self, ratio: f64) {
        self.ratio = if ratio.is_finite() { ratio.clamp(0.25, 4.0) } else { 1.0 };
    }

    /// The same, as a speed: 1.05 plays 5% faster.
    pub fn set_speed(&mut self, speed: f64) {
        self.set_ratio(1.0 / speed);
    }

    /// Starts again from nothing, with the input's next frame as its first.
    pub fn reset(&mut self) {
        self.input.iter_mut().for_each(Vec::clear);
        self.base = 0;
        self.finished = false;
        self.ideal = 0.0;
        self.chosen = 0;
        self.frames_made = 0;
        self.acc.iter_mut().for_each(|a| a.fill(0.0));
        self.ready.clear();
        self.end_position = 0.0;
        self.pulled = 0;
        self.log.clear();
        self.log_first = 0;
    }

    /// Takes in frames of the input.
    pub fn push(&mut self, frames: &[f32]) {
        for chunk in frames.chunks_exact(self.channels) {
            for (c, v) in chunk.iter().enumerate() {
                self.input[c].push(*v);
            }
        }
    }

    /// Says the input has ended: what comes after it is silence, so the last of it is all brought out.
    pub fn finish_input(&mut self) {
        self.finished = true;
    }

    /// How many frames of the input have been given, counted from the start (or the last reset).
    pub fn given(&self) -> usize {
        self.base + self.input[0].len()
    }

    /// Where in the input (in frames, a fraction) the next frame to be pulled is from: each hop of the output is a
    /// copy of a stretch of the input, so this is as true as the copy is.
    pub fn position(&self) -> f64 {
        let hop_number = self.pulled / self.hop;
        match hop_number.checked_sub(self.log_first).and_then(|i| self.log.get(i)) {
            Some(&from) => (from + self.pulled - hop_number * self.hop) as f64,
            None => self.end_position,
        }
    }

    /// Whether everything has been brought out: the input is finished and used up.
    pub fn done(&self) -> bool {
        self.ready.is_empty() && self.finished && self.ideal >= self.given() as f64
    }

    fn at(&self, channel: usize, frame: usize) -> f32 {
        frame.checked_sub(self.base).and_then(|i| self.input[channel].get(i)).copied().unwrap_or(0.0)
    }

    fn mono(&self, frame: usize) -> f32 {
        (0..self.channels).map(|c| self.at(c, frame)).sum::<f32>() / self.channels as f32
    }

    /// Makes one more frame if the input has enough for it; false when it hasn't (or all is done).
    fn make_frame(&mut self) -> bool {
        let (size, hop, tol) = (self.size, self.hop, self.tol);
        let k = self.frames_made;
        let given = self.given();
        if self.finished && self.ideal >= given as f64 {
            return false;
        }
        // The farthest the frame could reach into the input.
        let reach = if k == 0 { size } else { ((self.ideal.round() as usize) + tol + size).max(self.chosen + 2 * hop) };
        if given < reach && !self.finished {
            return false;
        }
        let start = if k == 0 {
            0
        } else if (self.ratio - 1.0).abs() < 1e-12 {
            // Nothing to stretch: the sound goes on from where it was.
            self.chosen + hop
        } else {
            self.best_start()
        };
        for c in 0..self.channels {
            for j in 0..size {
                // The first frame's rising half is left whole, so the sound starts at full level.
                let w = if k == 0 && j < hop { 1.0 } else { self.window[j] };
                self.acc[c][j] += self.at(c, start + j) * w;
            }
        }
        for j in 0..hop {
            for c in 0..self.channels {
                self.ready.push_back(self.acc[c][j]);
            }
        }
        for a in &mut self.acc {
            a.copy_within(hop.., 0);
            a[hop..].fill(0.0);
        }
        self.chosen = start;
        self.log.push_back(start);
        self.frames_made += 1;
        self.ideal += hop as f64 / self.ratio;
        self.end_position = (start + hop) as f64;
        // What can no longer be wanted is let go: nothing before this frame's continuation, or the earliest the
        // next frame could be taken from.
        let keep = (self.ideal.round() as usize).saturating_sub(tol + 1).min(start + hop);
        if keep > self.base + 4096 {
            let drop = (keep - self.base).min(self.input[0].len());
            for v in &mut self.input {
                v.drain(..drop);
            }
            self.base += drop;
        }
        true
    }

    /// Where the next frame is best taken from: near its ideal place, where it follows on from the last one most
    /// closely (the correlation of what follows the last frame in the input with the candidate's start).
    fn best_start(&self) -> usize {
        let (hop, tol, step) = (self.hop, self.tol, self.step);
        let ideal = self.ideal.round() as usize;
        let want = self.chosen + hop;
        let (lo, hi) = (ideal.saturating_sub(tol), ideal + tol);
        let span = hop;
        let score = |cand: usize, stride: usize| -> f32 {
            let mut dot = 0.0f32;
            let mut norm = 1e-9f32;
            let mut i = 0;
            while i < span {
                let (a, b) = (self.mono(want + i), self.mono(cand + i));
                dot += a * b;
                norm += b * b;
                i += stride;
            }
            dot / norm.sqrt()
        };
        let mut best = lo;
        let mut best_score = f32::MIN;
        let mut cand = lo;
        while cand <= hi {
            let s = score(cand, step.max(2));
            if s > best_score {
                (best, best_score) = (cand, s);
            }
            cand += step;
        }
        // Refined at the full rate.
        let (from, to) = (best.saturating_sub(step).max(lo), (best + step).min(hi));
        let mut fine = best;
        let mut fine_score = f32::MIN;
        for cand in from..=to.max(from) {
            let s = score(cand, 1);
            if s > fine_score {
                (fine, fine_score) = (cand, s);
            }
        }
        fine
    }

    /// Brings out up to `out.len() / channels` frames, as many as the input given so far allows. Returns how many.
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        let want = out.len() / self.channels;
        while self.ready.len() < want * self.channels && self.make_frame() {}
        let n = want.min(self.ready.len() / self.channels);
        for (o, v) in out.iter_mut().zip(self.ready.drain(..n * self.channels)) {
            *o = v;
        }
        self.pulled += n;
        while (self.log_first + 1) * self.hop <= self.pulled && !self.log.is_empty() {
            self.log.pop_front();
            self.log_first += 1;
        }
        n
    }
}

/// `x` stretched to `ratio` times its length with its pitch kept (waveform-similarity overlap-add): frames of the
/// input, each taken from near where it should be and shifted to the place where it fits best on what was laid down.
pub fn stretch(chans: &[Vec<f32>], ratio: f64, rate: f64) -> Vec<Vec<f32>> {
    let n_in = chans.first().map_or(0, Vec::len);
    let n_out = (n_in as f64 * ratio).round() as usize;
    if n_in == 0 || n_out == 0 {
        return chans.iter().map(|_| Vec::new()).collect();
    }
    if (ratio - 1.0).abs() < 1e-9 {
        return chans.to_vec();
    }
    let mut s = Stretcher::new(chans.len(), rate);
    s.set_ratio(ratio);
    let interleaved: Vec<f32> = (0..n_in).flat_map(|i| chans.iter().map(move |c| c[i])).collect();
    s.push(&interleaved);
    s.finish_input();
    let mut out: Vec<Vec<f32>> = chans.iter().map(|_| Vec::with_capacity(n_out)).collect();
    let mut block = vec![0.0f32; 4096 * chans.len()];
    while out[0].len() < n_out {
        let n = s.pull(&mut block);
        if n == 0 {
            break;
        }
        for frame in block.chunks_exact(chans.len()).take(n) {
            for (o, v) in out.iter_mut().zip(frame) {
                o.push(*v);
            }
        }
    }
    for o in &mut out {
        o.resize(n_out, 0.0);
    }
    out
}

/// Semitones as a frequency ratio.
pub fn ratio_of(semitones: f64) -> f64 {
    2f64.powf(semitones / 12.0)
}

/// The sound with its pitch moved by `semitones`, its length changing to match (played faster or slower).
pub fn shift_resampling(chans: &[Vec<f32>], semitones: f64, rate: f64) -> Vec<Vec<f32>> {
    let f = ratio_of(semitones);
    chans.iter().map(|c| resample(c, rate * f, rate)).collect()
}

/// The sound with its pitch moved by `semitones` and its length kept.
pub fn shift_keeping_length(chans: &[Vec<f32>], semitones: f64, rate: f64) -> Vec<Vec<f32>> {
    let n = chans.first().map_or(0, Vec::len);
    let f = ratio_of(semitones);
    let stretched = stretch(chans, f, rate);
    stretched
        .iter()
        .map(|c| {
            let mut v = resample(c, rate * f, rate);
            v.resize(n, 0.0);
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: f64, seconds: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32 * 0.7).collect()
    }

    #[test]
    fn a_sine_wave_s_pitch_is_found_as_a_note() {
        let p = detect(&sine(440.0, 44_100.0, 0.5), 44_100.0).unwrap();
        assert!((p.hz - 440.0).abs() < 1.0, "{}", p.hz);
        let n = Note::of(p.hz);
        assert_eq!((n.name().as_str(), n.midi), ("A4", 69));
        assert!(n.cents.abs() < 5.0);
        // A flat C.
        let p = detect(&sine(255.0, 22_050.0, 0.5), 22_050.0).unwrap();
        let n = Note::of(p.hz);
        assert_eq!(n.name(), "C4");
        assert!(n.cents < -40.0 && n.cents > -50.0, "{}", n.cents);
    }

    #[test]
    fn noise_and_silence_have_no_pitch() {
        assert!(detect(&vec![0.0; 8000], 8000.0).is_none());
        let mut seed = 12345u32;
        let noise: Vec<f32> = (0..8000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / 8_388_608.0 - 1.0
            })
            .collect();
        assert!(detect(&noise, 8000.0).is_none_or(|p| p.clarity < 0.75));
    }

    #[test]
    fn a_low_note_in_a_short_sample_at_a_low_rate_is_found() {
        let p = detect(&sine(110.0, 8363.0, 0.6), 8363.0).unwrap();
        assert!((p.hz - 110.0).abs() < 1.0, "{}", p.hz);
    }

    #[test]
    fn stretching_changes_the_length_and_keeps_the_pitch() {
        let x = sine(330.0, 22_050.0, 1.0);
        for ratio in [0.6, 1.5, 2.0] {
            let y = stretch(std::slice::from_ref(&x), ratio, 22_050.0);
            assert_eq!(y[0].len(), (x.len() as f64 * ratio).round() as usize);
            let p = detect(&y[0], 22_050.0).unwrap();
            assert!((p.hz - 330.0).abs() < 3.0, "ratio {ratio}: {}", p.hz);
            let rms = (y[0][2000..y[0].len() - 2000].iter().map(|v| v * v).sum::<f32>() / (y[0].len() - 4000) as f32).sqrt();
            assert!(rms > 0.4 && rms < 0.6, "ratio {ratio}: rms {rms}");
        }
    }

    #[test]
    fn the_pitch_moves_with_the_length_kept_or_changed() {
        let x = sine(220.0, 22_050.0, 1.0);
        let up = shift_keeping_length(std::slice::from_ref(&x), 12.0, 22_050.0);
        assert_eq!(up[0].len(), x.len());
        let p = detect(&up[0], 22_050.0).unwrap();
        assert!((p.hz - 440.0).abs() < 4.0, "{}", p.hz);
        let down = shift_resampling(std::slice::from_ref(&x), -12.0, 22_050.0);
        assert!((down[0].len() as f64 - x.len() as f64 * 2.0).abs() < 4.0);
        let p = detect(&down[0], 22_050.0).unwrap();
        assert!((p.hz - 110.0).abs() < 1.5, "{}", p.hz);
    }

    /// All of `x` (one channel) through a stretcher at a ratio, pushed and pulled in blocks of the sizes given.
    fn streamed(x: &[f32], ratio: f64, push: usize, pull: usize) -> Vec<f32> {
        let mut s = Stretcher::new(1, 22_050.0);
        s.set_ratio(ratio);
        let mut out = Vec::new();
        let mut block = vec![0.0f32; pull];
        for chunk in x.chunks(push) {
            s.push(chunk);
            loop {
                let n = s.pull(&mut block);
                out.extend_from_slice(&block[..n]);
                if n < pull {
                    break;
                }
            }
        }
        s.finish_input();
        while !s.done() {
            let n = s.pull(&mut block);
            out.extend_from_slice(&block[..n]);
            if n == 0 {
                break;
            }
        }
        out
    }

    #[test]
    fn the_streaming_stretcher_gives_the_same_sound_whatever_the_sizes_of_the_blocks() {
        let x = sine(330.0, 22_050.0, 2.0);
        let whole = streamed(&x, 1.3, x.len(), 4096);
        for (push, pull) in [(1000, 64), (333, 1024), (4096, 7)] {
            assert!(streamed(&x, 1.3, push, pull) == whole, "push {push}, pull {pull}");
        }
        // And it's the length it should be, give or take a frame.
        assert!((whole.len() as f64 - x.len() as f64 * 1.3).abs() < 1000.0, "{}", whole.len());
    }

    #[test]
    fn at_a_ratio_of_one_the_sound_passes_as_it_was() {
        let x = sine(440.0, 22_050.0, 1.0);
        let y = streamed(&x, 1.0, 512, 300);
        assert!(y.len() >= x.len());
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn the_ratio_can_change_as_it_goes_with_the_pitch_kept_and_the_place_followed() {
        let rate = 22_050.0;
        let x = sine(262.0, rate, 12.0);
        let mut s = Stretcher::new(1, rate);
        s.push(&x);
        s.finish_input();
        let mut out = Vec::new();
        let mut block = vec![0.0f32; 1000];
        // Four seconds slower (ratio 1.25), then four seconds faster (0.8), by the heard clock.
        let mut heard = 0.0;
        while heard < 8.0 {
            s.set_ratio(if heard < 4.0 { 1.25 } else { 0.8 });
            let n = s.pull(&mut block);
            assert_eq!(n, 1000);
            out.extend_from_slice(&block);
            heard += 1000.0 / rate;
        }
        // The input used is 4/1.25 + 4/0.8 = 8.2 seconds.
        let at = s.position() / rate;
        assert!((at - 8.2).abs() < 0.05, "{at}");
        for (from, to) in [(1.0, 3.0), (5.0, 7.0)] {
            let part = &out[(from * rate) as usize..(to * rate) as usize];
            let pitch = detect(part, rate).unwrap();
            assert!((pitch.hz - 262.0).abs() < 3.0, "{} Hz at {from} s", pitch.hz);
        }
        let steepest = 0.7 * std::f32::consts::TAU * 262.0 / rate as f32;
        let worst = out.windows(2).skip(500).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(worst < steepest * 2.0, "no click: {worst} against {steepest}");
    }
}
