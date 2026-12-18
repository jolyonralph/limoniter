//! LimAmp's Auto DJ, phase 3: hearing the key. The track is listened to for its pitch classes (a chroma: how much of
//! each of the twelve notes is sounding, found with the visualiser's own FFT), the Krumhansl-Schmuckler profiles of
//! major and minor keys are compared with it, and where the best key changes for long enough there is a new **key
//! section**, each with how sure it is. Keys are written in the data file as Camelot names (8A, 11B) because that is
//! what DJs mix by and what `Camelot::parse` reads.
//!
//! The same pass notes how much the sound changes from one tenth of a second to the next (`Heard::change`), which
//! `autodj_phrase` uses to tell where a song's busy parts begin and end.
//!
//! The rule over everything is Auto DJ's own: a good automatic DJ knows when to leave a song alone. Noise, drums and
//! other sound with no notes in it give a low confidence, and a key that isn't sure is never used to choose.
//!
//! Does tempo change move the key? No. The stretcher (`sound_stretch::Stretcher`) keeps the pitch while it changes the
//! speed (unless the person has chosen Turntable for a join), so a track played 6% faster is in the key it was written in (a test below checks this on a chord).

use crate::autodj_order::Camelot;
use crate::autodj_store::{Analysis, Mark};
use crate::limamp_vis::fft;

/// The part's analyser version, kept in the data file.
pub const VERSION: u32 = 2;
/// How much of a track is listened to for its key.
const MOST_SECONDS: f64 = 20.0 * 60.0;
/// Frames are this far apart, in seconds.
pub const STEP: f64 = 0.1;
/// The notes counted lie between these pitches, in hertz.
const LOWEST: f32 = 110.0;
const HIGHEST: f32 = 4000.0;
/// How much of a note's sound is found again a fifth above it (its third overtone) and a major third above (its fifth
/// overtone), as a share of the note's own, in the peaks the notes are counted from. Found by making chords in all
/// twenty-four keys with the overtones of a plain wave, and checked on real music, where tracks in D no longer showed A.
const THIRD_OVERTONE: f32 = 0.4;
const FIFTH_OVERTONE: f32 = 0.15;
/// The part of the sound the change is measured over, in hertz.
const CHANGE_FROM: f32 = 100.0;
const CHANGE_TO: f32 = 8000.0;
/// A key section is worked out over chunks this many frames long, each looked at together with the one on either side.
const CHUNK: usize = 40;
/// How much better (in correlation, summed over chunks) a new key must be to take over from the one before.
const SWITCH_COST: f32 = 0.9;
/// Keys are written (and used) from this confidence.
pub const SURE: u8 = 50;

/// Krumhansl and Kessler's profiles: how much each note, counted from the key's own, belongs to a major or a minor key.
const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

impl Camelot {
    /// The key whose tonic is the note `pitch` (0 is C, 1 is C sharp...), major or minor.
    pub fn from_pitch(pitch: usize, minor: bool) -> Camelot {
        let fifths = (pitch % 12 * 7) % 12;
        let number = if minor { (7 + fifths + 12 - 3) % 12 + 1 } else { (7 + fifths) % 12 + 1 };
        Camelot { number: number as u8, minor }
    }

    /// The note the key is named after (0 is C).
    pub fn tonic(self) -> usize {
        let fifths = (usize::from(self.number) + 12 - 8) % 12;
        let major = (fifths * 7) % 12;
        if self.minor { (major + 9) % 12 } else { major }
    }

    /// How a musician says it: "A minor", "Eb major".
    pub fn words(self) -> String {
        const NOTES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
        let note = NOTES[self.tonic()];
        if self.minor { crate::i18n::tf!("{note} minor") } else { crate::i18n::tf!("{note} major") }
    }

    /// All 24 keys, major keys first, each counted from C.
    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = Camelot> {
        (0..24).map(|i| Camelot::from_pitch(i % 12, i >= 12))
    }
}

/// The way a spectrum is turned into the twelve notes: the peaks of the spectrum, each shared between the two nearest
/// semitones, and then what the overtones add is taken away. Every note sounds its own overtones, and the third one is a
/// fifth above (and the fifth one a major third), so a plain count of the peaks leans toward the fifth above the key:
/// a track in D shows a good deal of A. Each note's share of the note a fifth and a major third below it is taken off.
pub struct Harmonics {
    /// The bins the notes are counted in, and the width of a bin in hertz.
    bins: (usize, usize),
    bin_hz: f32,
}

impl Harmonics {
    pub fn new(rate: f32, size: usize) -> Harmonics {
        let bin_hz = rate / size as f32;
        let bin = |hz: f32| ((hz / bin_hz).round() as usize).clamp(2, size / 2 - 2);
        Harmonics { bins: (bin(LOWEST), bin(HIGHEST)), bin_hz }
    }

    /// The twelve notes of a frame's spectrum (magnitudes as amplitudes), all zero for a silent frame.
    pub fn chroma(&self, mag: &[f32]) -> [f32; 12] {
        let (from, to) = self.bins;
        let top = mag[from..to].iter().copied().fold(0.0f32, f32::max);
        let mut chroma = [0.0f32; 12];
        if top <= 1e-4 {
            return chroma;
        }
        for k in from..to {
            if mag[k] < top * 0.05 || mag[k] < mag[k - 1] || mag[k] < mag[k + 1] {
                continue;
            }
            // The peak's true place, between the bins, from the three around it.
            let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
            let denominator = a - 2.0 * b + c;
            let shift = if denominator.abs() > 1e-12 { (0.5 * (a - c) / denominator).clamp(-0.5, 0.5) } else { 0.0 };
            let hz = (k as f32 + shift) * self.bin_hz;
            let midi = 69.0 + 12.0 * (hz / 440.0).log2();
            let low = midi.floor();
            let part = midi - low;
            let weight = mag[k].sqrt();
            let note = (low as i32).rem_euclid(12) as usize;
            chroma[note] += weight * (1.0 - part);
            chroma[(note + 1) % 12] += weight * part;
        }
        let heard = chroma;
        for (n, c) in chroma.iter_mut().enumerate() {
            *c = (heard[n] - THIRD_OVERTONE * heard[(n + 5) % 12] - FIFTH_OVERTONE * heard[(n + 8) % 12]).max(0.0);
        }
        chroma
    }
}

/// The notes of a track heard on their own, a frame every `STEP` seconds: for the bar finder, which looks for where the
/// harmony changes.
pub struct Chromagram {
    rate: f64,
    size: usize,
    hop: usize,
    window: Vec<f32>,
    pending: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    harmonics: Harmonics,
    pub frames: Vec<[f32; 12]>,
}

impl Chromagram {
    pub fn new(rate: u32) -> Chromagram {
        let rate = rate.max(8000);
        let size = ((f64::from(rate) * 0.25) as usize).next_power_of_two().clamp(2048, 16384) / 2;
        let size = size.clamp(2048, 16384);
        let window = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos()).collect();
        Chromagram { rate: f64::from(rate), size, hop: (f64::from(rate) * STEP).round() as usize, window, pending: Vec::new(), re: vec![0.0; size], im: vec![0.0; size], harmonics: Harmonics::new(rate as f32, size), frames: Vec::new() }
    }

    /// How far into a frame's window the sound it describes is centred, in seconds.
    pub fn lag(&self) -> f64 {
        self.size as f64 / 2.0 / self.rate
    }

    /// Takes in mono sound.
    pub fn push(&mut self, mono: &[f32]) {
        self.pending.extend_from_slice(mono);
        let mut at = 0;
        while at + self.size <= self.pending.len() {
            for i in 0..self.size {
                self.re[i] = self.pending[at + i] * self.window[i];
                self.im[i] = 0.0;
            }
            fft(&mut self.re, &mut self.im);
            let scale = 2.0 / self.size as f32;
            let mag: Vec<f32> = (0..self.size / 2).map(|k| scale * (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt()).collect();
            self.frames.push(self.harmonics.chroma(&mag));
            at += self.hop;
        }
        self.pending.drain(..at.min(self.pending.len()));
    }
}

/// What was heard of a track's tonality.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// Where each key section starts, its key and how sure it is (0 to 100). Empty when no key could be told.
    pub sections: Vec<(f64, Camelot, u8)>,
    /// The key of the track as a whole and how sure.
    pub overall: Option<(Camelot, u8)>,
    /// How much the sound changed in each frame, `STEP` seconds apart (the rise of the spectrum over what came before).
    pub change: Vec<f32>,
}

/// Listens to a track as it's pushed through, a block of frames (left and right one after the other) at a time.
pub struct KeyMeter {
    rate: f64,
    size: usize,
    hop: usize,
    window: Vec<f32>,
    pending: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    last: Vec<f32>,
    /// The notes, found by adding up each pitch's overtones.
    harmonics: Harmonics,
    /// The bins the change is measured over.
    changes: (usize, usize),
    chroma: Vec<[f32; 12]>,
    change: Vec<f32>,
    seconds: f64,
}

impl KeyMeter {
    pub fn new(rate: u32) -> KeyMeter {
        let rate = f64::from(rate.max(8000));
        let size = ((rate * 0.25) as usize).next_power_of_two() / 2;
        let size = size.clamp(2048, 16384);
        let hop = (rate * STEP).round() as usize;
        let window = (0..size).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos()).collect();
        let bin_hz = rate as f32 / size as f32;
        let bin = |hz: f32, top: usize| ((hz / bin_hz).round() as usize).clamp(2, top);
        let half = size / 2 - 1;
        KeyMeter {
            rate,
            size,
            hop,
            window,
            pending: Vec::new(),
            re: vec![0.0; size],
            im: vec![0.0; size],
            last: vec![0.0; size / 2],
            harmonics: Harmonics::new(rate as f32, size),
            changes: (bin(CHANGE_FROM, half), bin(CHANGE_TO, half)),
            chroma: Vec::new(),
            change: Vec::new(),
            seconds: 0.0,
        }
    }

    /// Takes in frames, left and right one after the other.
    pub fn push(&mut self, frames: &[f32]) {
        if self.seconds >= MOST_SECONDS {
            return;
        }
        self.seconds += (frames.len() / 2) as f64 / self.rate;
        self.pending.extend(frames.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5));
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
        let mag: Vec<f32> = (0..self.size / 2).map(|k| scale * (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt()).collect();
        // What's new: the rise of the logarithm of each bin since the frame before, averaged.
        let (from, to) = self.changes;
        let mut rise = 0.0;
        for k in from..to {
            let now = (1.0 + 100.0 * mag[k]).ln();
            rise += (now - self.last[k]).max(0.0);
            self.last[k] = now;
        }
        self.change.push(rise / (to - from).max(1) as f32);
        let chroma = self.harmonics.chroma(&mag);
        self.chroma.push(chroma);
    }

    /// What was heard.
    pub fn finish(self) -> Heard {
        let (sections, overall) = keys_of(&self.chroma);
        Heard { sections, overall, change: self.change }
    }
}

/// The correlation of a chroma with each of the 24 keys (major keys first, then minor, each from C).
fn correlations(chroma: &[f32; 12]) -> [f32; 24] {
    let mean = chroma.iter().sum::<f32>() / 12.0;
    let spread = chroma.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>().sqrt();
    let mut out = [0.0; 24];
    if spread < 1e-9 {
        return out;
    }
    for (i, slot) in out.iter_mut().enumerate() {
        let profile = if i < 12 { &MAJOR } else { &MINOR };
        let tonic = i % 12;
        let p_mean = profile.iter().sum::<f32>() / 12.0;
        let p_spread = profile.iter().map(|v| (v - p_mean) * (v - p_mean)).sum::<f32>().sqrt();
        let mut sum = 0.0;
        for n in 0..12 {
            sum += (chroma[(tonic + n) % 12] - mean) * (profile[n] - p_mean);
        }
        *slot = sum / (spread * p_spread);
    }
    out
}

/// The key of a 0..24 index (major keys first, each from C).
fn key_of(index: usize) -> Camelot {
    Camelot::from_pitch(index % 12, index >= 12)
}

/// The best key of a chroma, with how sure.
fn best_of(chroma: &[f32; 12]) -> Option<(usize, u8)> {
    let r = correlations(chroma);
    let (best, _) = r.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some((best, confidence(best, &r)))
}

/// How sure a key is: how well it fits, how far ahead it is of the best key that would not mix with it, and, less
/// strictly, how far ahead of the keys that would (the relative major or minor and the two neighbours on the wheel).
/// A near tie with those costs only half, since the two mix with the same tracks, but it is not a clear call either.
fn confidence(best: usize, r: &[f32; 24]) -> u8 {
    let key = key_of(best);
    let runner = (0..24).filter(|k| key_of(*k).distance(key) > 0.1 + 1e-9).map(|k| r[k]).fold(f32::MIN, f32::max);
    let near = (0..24).filter(|k| *k != best && key_of(*k).distance(key) <= 0.1 + 1e-9).map(|k| r[k]).fold(f32::MIN, f32::max);
    let ahead = ((r[best] - runner) / 0.08).clamp(0.0, 1.0);
    let clear = (0.5 + 0.5 * ((r[best] - near) / 0.06)).clamp(0.5, 1.0);
    let fit = ((r[best] - 0.45) / 0.25).clamp(0.0, 1.0);
    (100.0 * ahead * clear * fit).round() as u8
}

/// The key sections and the overall key from a track's chroma.
fn keys_of(frames: &[[f32; 12]]) -> (Vec<(f64, Camelot, u8)>, Option<(Camelot, u8)>) {
    // Each frame counts the same however loud it is; silent frames count for nothing.
    let normal: Vec<Option<[f32; 12]>> = frames
        .iter()
        .map(|f| {
            let sum: f32 = f.iter().sum();
            (sum > 1e-4).then(|| f.map(|v| v / sum))
        })
        .collect();
    let counted = normal.iter().flatten().count();
    if counted < 20 {
        return (Vec::new(), None);
    }
    let add = |range: std::ops::Range<usize>| {
        let mut sum = [0.0f32; 12];
        let mut n = 0;
        for f in normal[range].iter().flatten() {
            n += 1;
            for (s, v) in sum.iter_mut().zip(f) {
                *s += v;
            }
        }
        (sum, n)
    };
    let (total, _) = add(0..normal.len());
    let overall = best_of(&total).map(|(k, c)| (key_of(k), c));
    // The correlation of each chunk (with its neighbours) with each key.
    let chunks = normal.len().div_ceil(CHUNK);
    let mut r: Vec<Option<[f32; 24]>> = Vec::new();
    for j in 0..chunks {
        let (sum, n) = add((j * CHUNK).saturating_sub(CHUNK)..((j + 2) * CHUNK).min(normal.len()));
        r.push((n >= 10).then(|| correlations(&sum)));
    }
    // The best path through the keys, paying for each change.
    let mut score = [0.0f32; 24];
    let mut back: Vec<[u8; 24]> = Vec::with_capacity(chunks);
    for chunk in &r {
        let (best_k, best_v) = score.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        let mut next = [0.0f32; 24];
        let mut from = [0u8; 24];
        for k in 0..24 {
            let (stay, switch) = (score[k], best_v - SWITCH_COST);
            let (carried, source) = if stay >= switch { (stay, k) } else { (switch, best_k) };
            next[k] = carried + chunk.as_ref().map_or(0.0, |c| c[k]);
            from[k] = source as u8;
        }
        back.push(from);
        score = next;
    }
    let mut at = score.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(k, _)| k);
    let mut path = vec![0usize; chunks];
    for j in (0..chunks).rev() {
        path[j] = at;
        at = usize::from(back[j][at]);
    }
    // Where the path stays on a key is one section; its confidence is that of the whole section's chroma taken together.
    let mut sections = Vec::new();
    let mut j = 0;
    while j < chunks {
        let key = path[j];
        let end = (j..chunks).find(|n| path[*n] != key).unwrap_or(chunks);
        let (sum, n) = add(j * CHUNK..(end * CHUNK).min(normal.len()));
        let c = if n >= 10 { confidence(key, &correlations(&sum)) } else { 0 };
        // How steadily the key holds: the share of the section's chunks that, on their own, call this key (or, for
        // half, one that mixes with it). A key the chunks keep disagreeing about is not a clear one.
        let held: f32 = (j..end)
            .filter_map(|n| r[n].as_ref())
            .map(|c| {
                let own = (0..24).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap_or(0);
                if own == key { 1.0 } else if key_of(own).distance(key_of(key)) <= 0.1 + 1e-9 { 0.5 } else { 0.0 }
            })
            .sum();
        let counted = (j..end).filter(|n| r[*n].is_some()).count();
        let steady = if counted == 0 { 1.0 } else { held / counted as f32 };
        let c = (f32::from(c) * ((steady - 0.15) / 0.45).clamp(0.0, 1.0)).round() as u8;
        sections.push((if j == 0 { 0.0 } else { (j * CHUNK) as f64 * STEP }, key_of(key), c));
        j = end;
    }
    // Neighbouring sections in the same key are one.
    sections.dedup_by(|b, a| a.1 == b.1);
    (sections, overall)
}

impl Heard {
    /// The marks as the data file keeps them: the key (a Camelot name) from where it begins. Nothing is written for
    /// sound that has no key to it.
    pub fn marks(&self) -> Vec<Mark> {
        self.sections.iter().filter(|(_, _, c)| *c >= 10).map(|(t, key, c)| Mark { at: (t * 1000.0).round() / 1000.0, what: key.name(), confidence: *c }).collect()
    }
}

impl Analysis {
    /// The key the person has set for the whole track, as a Camelot key.
    pub fn key_by_hand(&self) -> Option<Camelot> {
        self.by_hand("key").and_then(Camelot::parse)
    }

    /// Sets (or, with None, clears) the key by hand, keeping every other by-hand line.
    pub fn set_key_by_hand(&mut self, key: Option<Camelot>) {
        self.by_hand.retain(|line| !line.starts_with("key "));
        if let Some(k) = key {
            self.by_hand.push(format!("key {}", k.name()));
        }
    }

    /// The key playing at a time and how sure: the person's own if they set one (always sure), else the section that
    /// has begun by then, when it is sure enough to use.
    pub fn key_at(&self, t: f64) -> Option<(Camelot, u8)> {
        if let Some(k) = self.key_by_hand() {
            return Some((k, 100));
        }
        let marks = &self.later.keys.marks;
        let i = marks.partition_point(|m| m.at <= t + 1e-6).saturating_sub(1);
        let m = marks.get(i)?;
        Some((Camelot::parse(&m.what)?, m.confidence)).filter(|(_, c)| *c >= SURE)
    }

    /// The key of the track as a whole: by hand, or the one sure section that lasts longest.
    pub fn key_overall(&self) -> Option<(Camelot, u8)> {
        if let Some(k) = self.key_by_hand() {
            return Some((k, 100));
        }
        let marks = &self.later.keys.marks;
        let end = self.silence.length.max(marks.last().map_or(0.0, |m| m.at));
        (0..marks.len())
            .filter_map(|i| {
                let m = &marks[i];
                let length = marks.get(i + 1).map_or(end, |n| n.at) - m.at;
                Some((Camelot::parse(&m.what)?, m.confidence, length)).filter(|(_, c, _)| *c >= SURE)
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(k, c, _)| (k, c))
    }
}

#[cfg(test)]
#[path = "autodj_key_tests.rs"]
mod tests;
