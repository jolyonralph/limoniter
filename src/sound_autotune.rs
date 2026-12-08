//! Pitch correction for the sound editor: a melody's notes pulled to a key or scale. All written here from the papers:
//! YIN (de Cheveigne and Kawahara) finds the pitch frame by frame, Krumhansl and Schmuckler's key profiles guess the
//! key, and TD-PSOLA (Moulines and Charpentier) moves the pitch of the voiced parts, keeping the length and, since
//! each cycle keeps its own shape, roughly the formants. Unvoiced parts pass through untouched.

use crate::sound_pitch::midi_name;

/// A scale, as the semitones above the key note.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scale {
    Major,
    NaturalMinor,
    HarmonicMinor,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
    Dorian,
    Mixolydian,
    Chromatic,
}

impl Scale {
    pub const ALL: [Scale; 9] = [
        Scale::Major,
        Scale::NaturalMinor,
        Scale::HarmonicMinor,
        Scale::MajorPentatonic,
        Scale::MinorPentatonic,
        Scale::Blues,
        Scale::Dorian,
        Scale::Mixolydian,
        Scale::Chromatic,
    ];

    pub fn steps(self) -> &'static [i32] {
        match self {
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::MajorPentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        }
    }

    /// English name (shown through `tr`).
    pub fn label(self) -> &'static str {
        match self {
            Scale::Major => "Major",
            Scale::NaturalMinor => "Natural minor",
            Scale::HarmonicMinor => "Harmonic minor",
            Scale::MajorPentatonic => "Major pentatonic",
            Scale::MinorPentatonic => "Minor pentatonic",
            Scale::Blues => "Blues",
            Scale::Dorian => "Dorian",
            Scale::Mixolydian => "Mixolydian",
            Scale::Chromatic => "Chromatic",
        }
    }
}

/// What the correction is set to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Params {
    /// 0 is C, 11 is B.
    pub key: u8,
    pub scale: Scale,
    /// 0 to 1: how far each note is pulled to its target.
    pub strength: f32,
    /// 0 to 400: milliseconds the glide to a new target takes.
    pub speed_ms: f32,
    /// Wobbles (vibrato) narrower than this many cents either side of the note are left alone.
    pub keep_cents: f32,
    /// The pitch of A4.
    pub ref_hz: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params { key: 0, scale: Scale::Major, strength: 1.0, speed_ms: 80.0, keep_cents: 25.0, ref_hz: 440.0 }
    }
}

impl Params {
    /// The nearest note of the scale to an exact MIDI number (counted from the reference), with `hold` giving the
    /// note held now: it is kept until the pitch is clearly nearer another (hysteresis).
    pub fn target(&self, midi: f64, hold: Option<i32>) -> i32 {
        let steps = self.scale.steps();
        let key = i32::from(self.key);
        let near = |m: f64| {
            let c = m.round() as i32;
            (c - 12..=c + 12).filter(|n| steps.contains(&(n - key).rem_euclid(12))).min_by(|a, b| (f64::from(*a) - m).abs().total_cmp(&(f64::from(*b) - m).abs())).unwrap_or(c)
        };
        let best = near(midi);
        match hold {
            Some(h) if h != best && steps.contains(&(h - key).rem_euclid(12)) => {
                let (dh, db) = ((f64::from(h) - midi).abs(), (f64::from(best) - midi).abs());
                // The pitch must pass the halfway point by a margin before the note changes.
                if dh - db > HYSTERESIS { best } else { h }
            }
            _ => best,
        }
    }

    /// The notes of the scale between two MIDI numbers.
    pub fn notes_between(&self, lo: f64, hi: f64) -> Vec<i32> {
        let steps = self.scale.steps();
        let key = i32::from(self.key);
        (lo.floor() as i32..=hi.ceil() as i32).filter(|n| steps.contains(&(n - key).rem_euclid(12))).collect()
    }

    /// An exact MIDI number (A4 is 69) for a frequency, counted from the reference pitch.
    pub fn midi_of(&self, hz: f64) -> f64 {
        69.0 + 12.0 * (hz / self.ref_hz).log2()
    }
}

/// How far (in semitones) a pitch must pass the midpoint between two notes before the target changes.
const HYSTERESIS: f64 = 0.3;

/// The pitch of a sound, frame by frame: frame `k` is centred on sample `k * hop`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub hop: usize,
    pub rate: f64,
    /// Hz, or None where the sound isn't voiced.
    pub hz: Vec<Option<f64>>,
}

const MIN_HZ: f64 = 70.0;
const MAX_HZ: f64 = 1000.0;
/// A dip in the normalised difference deeper than this is a periodic frame.
const VOICED_DEPTH: f64 = 0.2;

#[cfg(test)]
fn mix(chans: &[Vec<f32>]) -> Vec<f32> {
    let n = chans.first().map_or(0, Vec::len);
    let k = chans.len().max(1) as f32;
    (0..n).map(|i| chans.iter().map(|c| c.get(i).copied().unwrap_or(0.0)).sum::<f32>() / k).collect()
}

/// The sum of squared differences of a sound with itself `tau` later, over `len` samples from `at` (reading zeros off the ends).
fn difference(x: &[f32], at: isize, tau: usize, len: usize) -> f64 {
    let n = x.len() as isize;
    let mut sum = 0.0f64;
    for j in 0..len as isize {
        let (p, q) = (at + j, at + j + tau as isize);
        let a = if p >= 0 && p < n { x[p as usize] } else { 0.0 };
        let b = if q >= 0 && q < n { x[q as usize] } else { 0.0 };
        let e = f64::from(a - b);
        sum += e * e;
    }
    sum
}

/// Finds the pitch frame by frame (YIN on a sound thinned to about 11 kHz, then made exact at the full rate), says
/// which frames are voiced, mends octave jumps and drops voiced stretches too short to be a note.
pub fn analyse(mono: &[f32], rate: f64, progress: &mut dyn FnMut(f32)) -> Track {
    let hop = ((rate * 0.005).round() as usize).max(4);
    let frames = mono.len() / hop + 1;
    let mut track = Track { hop, rate, hz: vec![None; frames] };
    if mono.len() < (rate / MIN_HZ) as usize * 3 || rate < 4000.0 {
        return track;
    }
    let f = ((rate / 11_025.0).round() as usize).max(1);
    let thin: Vec<f32> = mono.chunks(f).map(|c| c.iter().sum::<f32>() / f as f32).collect();
    let rate_d = rate / f as f64;
    let tau_min = ((rate_d / MAX_HZ).floor() as usize).max(2);
    let tau_max = (rate_d / MIN_HZ).ceil() as usize;
    let window = tau_max;
    let peak = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let gate = f64::from(peak) * 0.02;
    let mut diff = vec![0.0f64; tau_max + 2];
    let mut cmnd = vec![1.0f64; tau_max + 2];
    for (k, slot) in track.hz.iter_mut().enumerate() {
        if k % 256 == 0 {
            progress(k as f32 / frames as f32 * 0.6);
        }
        let centre = k * hop;
        // Quiet frames aren't voiced.
        let (lo, hi) = (centre.saturating_sub(hop * 2), (centre + hop * 2).min(mono.len()));
        let rms = (mono[lo..hi].iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / (hi - lo).max(1) as f64).sqrt();
        if rms < gate.max(1e-4) {
            continue;
        }
        let at = (centre / f) as isize - (window / 2) as isize;
        for (tau, d) in diff.iter_mut().enumerate().skip(1) {
            *d = difference(&thin, at, tau, window);
        }
        let mut running = 0.0;
        for (tau, d) in diff.iter().enumerate().skip(1) {
            running += d;
            cmnd[tau] = if running > 0.0 { d * tau as f64 / running } else { 1.0 };
        }
        let mut tau = tau_min;
        let mut found = None;
        while tau <= tau_max {
            if cmnd[tau] < VOICED_DEPTH {
                while tau < tau_max && cmnd[tau + 1] < cmnd[tau] {
                    tau += 1;
                }
                found = Some(tau);
                break;
            }
            tau += 1;
        }
        let Some(tau) = found else { continue };
        let (a, b, c) = (cmnd[tau - 1], cmnd[tau], cmnd[tau + 1]);
        let denom = a - 2.0 * b + c;
        let shift = if denom.abs() > 1e-12 { (0.5 * (a - c) / denom).clamp(-1.0, 1.0) } else { 0.0 };
        let tau_full = (tau as f64 + shift) * f as f64;
        *slot = refine(mono, centre as isize, tau_full).map(|t| rate / t);
    }
    progress(0.6);
    mend(&mut track);
    track
}

/// The period near `tau0` (in samples), made exact at the full rate: the dip of the difference function there, by a parabola.
fn refine(x: &[f32], centre: isize, tau0: f64) -> Option<f64> {
    let span = (tau0 * 0.04).ceil().max(2.0) as isize;
    let len = (tau0 * 1.5).ceil() as usize;
    let at = centre - (len / 2) as isize;
    let lo = (tau0.round() as isize - span).max(2);
    let hi = tau0.round() as isize + span;
    let d: Vec<f64> = (lo..=hi).map(|t| difference(x, at, t as usize, len)).collect();
    let i = (0..d.len()).min_by(|&a, &b| d[a].total_cmp(&d[b]))?;
    let centre = (lo + i as isize) as f64;
    // The dip's floor between its neighbours, found by golden-section search on the difference at fractional lags
    // (a parabola through three integer lags is a little off for a sound with harmonics).
    let at_lag = |tau: f64| {
        let mut sum = 0.0f64;
        for j in 0..len as isize {
            let p = at + j;
            let a = if p >= 0 && (p as usize) < x.len() { x[p as usize] } else { 0.0 };
            let e = f64::from(a - interpolate(x, p as f64 + tau));
            sum += e * e;
        }
        sum
    };
    let (mut l, mut h) = (centre - 1.0, centre + 1.0);
    let g = 0.618_033_988_749_895;
    let (mut c1, mut c2) = (h - g * (h - l), l + g * (h - l));
    let (mut f1, mut f2) = (at_lag(c1), at_lag(c2));
    for _ in 0..12 {
        if f1 < f2 {
            h = c2;
            (c2, f2) = (c1, f1);
            c1 = h - g * (h - l);
            f1 = at_lag(c1);
        } else {
            l = c1;
            (c1, f1) = (c2, f2);
            c2 = l + g * (h - l);
            f2 = at_lag(c2);
        }
    }
    Some((l + h) * 0.5)
}

/// Mends octave jumps against the neighbours, smooths the pitch with a median of three, and drops voiced runs
/// shorter than 25 ms.
fn mend(track: &mut Track) {
    let min_run = ((0.025 * track.rate) as usize / track.hop).max(2);
    let n = track.hz.len();
    // Octave jumps: a frame an octave from the one before it (when that was close) is brought into line.
    let mut prev: Option<(usize, f64)> = None;
    for (k, slot) in track.hz.iter_mut().enumerate() {
        let Some(mut hz) = *slot else { continue };
        if let Some((pk, p)) = prev
            && k - pk <= 4
        {
            for _ in 0..2 {
                let r = hz / p;
                if (r - 2.0).abs() < 0.12 {
                    hz /= 2.0;
                } else if (r - 0.5).abs() < 0.06 {
                    hz *= 2.0;
                }
            }
        }
        *slot = Some(hz);
        prev = Some((k, hz));
    }
    // Runs.
    let mut k = 0;
    while k < n {
        if track.hz[k].is_none() {
            k += 1;
            continue;
        }
        let mut start = k;
        while k < n && track.hz[k].is_some() {
            k += 1;
        }
        if k - start < min_run {
            track.hz[start..k].iter_mut().for_each(|h| *h = None);
            continue;
        }
        // The frames at a run's ends reach into the quiet around it and can't be trusted: the outer two are dropped.
        if k - start >= min_run + 4 {
            track.hz[start..start + 2].iter_mut().for_each(|h| *h = None);
            track.hz[k - 2..k].iter_mut().for_each(|h| *h = None);
            start += 2;
            k -= 2;
        }
        let run: Vec<f64> = track.hz[start..k].iter().map(|h| h.unwrap_or(0.0)).collect();
        for i in 1..run.len().saturating_sub(1) {
            let mut w = [run[i - 1], run[i], run[i + 1]];
            w.sort_by(f64::total_cmp);
            track.hz[start + i] = Some(w[1]);
        }
    }
}

/// What each frame of the track becomes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The pitch found, as an exact MIDI number.
    pub found: f64,
    /// The note it is pulled to.
    pub target: i32,
    /// Semitones to move the frame by (strength and glide applied).
    pub shift: f64,
}

/// The target note and the shift for each frame: the nearest note of the scale (held against flipping), the glide at
/// the chosen speed, the strength, and any vibrato narrower than the setting left alone.
pub fn plan(track: &Track, p: &Params) -> Vec<Option<Frame>> {
    let n = track.hz.len();
    let mut out = vec![None; n];
    let hop_ms = track.hop as f64 / track.rate * 1000.0;
    let alpha = if p.speed_ms <= 0.0 { 1.0 } else { 1.0 - (-3.0 * hop_ms / f64::from(p.speed_ms)).exp() };
    let half = ((0.085 / (hop_ms / 1000.0)) as usize).max(1);
    let keep = f64::from(p.keep_cents) / 100.0;
    let mut k = 0;
    while k < n {
        if track.hz[k].is_none() {
            k += 1;
            continue;
        }
        let start = k;
        while k < n && track.hz[k].is_some() {
            k += 1;
        }
        let midi: Vec<f64> = track.hz[start..k].iter().map(|h| p.midi_of(h.unwrap_or(1.0))).collect();
        // Running sums, for the average over a vibrato cycle or so.
        let mut sums = vec![0.0f64; midi.len() + 1];
        for (i, m) in midi.iter().enumerate() {
            sums[i + 1] = sums[i] + m;
        }
        let mut hold = None;
        let mut smooth = 0.0f64;
        for (i, &m) in midi.iter().enumerate() {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(midi.len()));
            let slow = (sums[b] - sums[a]) / (b - a) as f64;
            let reference = if keep > 0.0 && (m - slow).abs() <= keep { slow } else { m };
            let target = p.target(reference, hold);
            hold = Some(target);
            let raw = f64::from(target) - reference;
            smooth += alpha * (raw - smooth);
            let mut shift = (smooth * f64::from(p.strength)).clamp(-12.0, 12.0);
            if shift.abs() < 0.005 {
                shift = 0.0;
            }
            out[start + i] = Some(Frame { found: m, target, shift });
        }
    }
    out
}

/// How the key was guessed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyGuess {
    pub key: u8,
    pub minor: bool,
    /// Correlation with the profile, -1 to 1.
    pub correlation: f64,
    /// How far ahead of the next best key it was.
    pub margin: f64,
}

impl KeyGuess {
    /// "C major", "A minor".
    pub fn name(&self) -> String {
        let note = midi_name(i32::from(self.key)).trim_end_matches(|c: char| c.is_ascii_digit() || c == '-').to_string();
        format!("{note} {}", if self.minor { crate::i18n::tr("minor") } else { crate::i18n::tr("major") })
    }

    /// The scale and key that set the box to this guess.
    pub fn scale(&self) -> Scale {
        if self.minor { Scale::NaturalMinor } else { Scale::Major }
    }

    /// 0 to 1: how sure.
    pub fn sure(&self) -> f64 {
        (self.correlation.max(0.0) * 0.5 + (self.margin * 4.0).min(1.0) * 0.5).clamp(0.0, 1.0)
    }
}

const KS_MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const KS_MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

fn correlation(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let (ma, mb) = (a.iter().sum::<f64>() / 12.0, b.iter().sum::<f64>() / 12.0);
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        num += (a[i] - ma) * (b[i] - mb);
        da += (a[i] - ma).powi(2);
        db += (b[i] - mb).powi(2);
    }
    if da <= 0.0 || db <= 0.0 { 0.0 } else { num / (da * db).sqrt() }
}

/// The key of a melody: its pitch classes counted (by time) against the Krumhansl-Schmuckler profiles of the
/// twelve major and twelve minor keys. None if there's no pitch to go on.
pub fn guess_key(track: &Track, ref_hz: f64) -> Option<KeyGuess> {
    let mut hist = [0.0f64; 12];
    for hz in track.hz.iter().flatten() {
        let m = 69.0 + 12.0 * (hz / ref_hz).log2();
        hist[(m.round() as i32).rem_euclid(12) as usize] += 1.0;
    }
    if hist.iter().sum::<f64>() < 4.0 {
        return None;
    }
    let mut all: Vec<(f64, u8, bool)> = Vec::new();
    for key in 0..12u8 {
        for (minor, profile) in [(false, &KS_MAJOR), (true, &KS_MINOR)] {
            let mut rotated = [0.0; 12];
            for (i, r) in rotated.iter_mut().enumerate() {
                *r = profile[(i + 12 - key as usize) % 12];
            }
            all.push((correlation(&hist, &rotated), key, minor));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(KeyGuess { key: all[0].1, minor: all[0].2, correlation: all[0].0, margin: all[0].0 - all[1].0 })
}

/// A sound read between its samples (a cubic through four of them); zero off the ends.
fn interpolate(x: &[f32], at: f64) -> f32 {
    let i = at.floor();
    let f = (at - i) as f32;
    let i = i as isize;
    let g = |k: isize| if k >= 0 && (k as usize) < x.len() { x[k as usize] } else { 0.0 };
    let (a, b, c, d) = (g(i - 1), g(i), g(i + 1), g(i + 2));
    b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
}

/// The pitch marks of a voiced run: one near the peak of each cycle.
fn marks(x: &[f32], start: usize, end: usize, period_at: &dyn Fn(f64) -> f64, positive: bool) -> Vec<f64> {
    let sign = if positive { 1.0 } else { -1.0 };
    let value = |i: usize| sign * x[i.min(x.len() - 1)];
    let argmax = |a: usize, b: usize| (a..b.max(a + 1)).max_by(|&p, &q| value(p).total_cmp(&value(q))).unwrap_or(a);
    let first_span = (period_at(start as f64) * 1.2) as usize;
    // The peak's place between samples: the top of a parabola through it and its neighbours.
    let exact = |i: usize| {
        if i == 0 || i + 1 >= x.len() {
            return i as f64;
        }
        let (a, b, c) = (value(i - 1), value(i), value(i + 1));
        let denom = a - 2.0 * b + c;
        i as f64 + if denom.abs() > 1e-9 { f64::from(0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 }
    };
    let mut marks = vec![exact(argmax(start, (start + first_span).min(end)))];
    loop {
        let last = *marks.last().unwrap_or(&(start as f64));
        let p = period_at(last);
        let predicted = last + p;
        if predicted >= end as f64 {
            break;
        }
        let (a, b) = ((predicted - p * 0.25).max(last + 1.0) as usize, ((predicted + p * 0.25) as usize).min(end));
        if a >= b {
            break;
        }
        marks.push(exact(argmax(a, b)));
    }
    marks
}

#[cfg(test)]
/// Corrects the pitch of a sound (all channels, the same correction on each; the pitch is found on the mix): the
/// voiced parts are re-made by TD-PSOLA at the corrected pitch, the length unchanged, the rest left as it is.
pub fn correct(chans: &[Vec<f32>], rate: f64, p: &Params, progress: &mut dyn FnMut(f32)) -> Vec<Vec<f32>> {
    if p.strength <= 0.0 || chans.is_empty() || chans[0].len() < 64 {
        return chans.to_vec();
    }
    let mono = mix(chans);
    let track = analyse(&mono, rate, progress);
    correct_with(chans, &mono, &track, p, progress)
}

/// As `correct`, with the pitch already found.
pub fn correct_with(chans: &[Vec<f32>], mono: &[f32], track: &Track, p: &Params, progress: &mut dyn FnMut(f32)) -> Vec<Vec<f32>> {
    let n = mono.len();
    let hop = track.hop;
    let frames = plan(track, p);
    let mut acc: Vec<Vec<f32>> = chans.iter().map(|_| vec![0.0; n]).collect();
    let mut wsum = vec![0.0f32; n];
    let mut k = 0;
    while k < frames.len() {
        if frames[k].is_none() {
            k += 1;
            continue;
        }
        let start_frame = k;
        while k < frames.len() && frames[k].is_some() {
            k += 1;
        }
        progress(0.6 + 0.4 * k as f32 / frames.len().max(1) as f32);
        let run = &frames[start_frame..k];
        if run.iter().all(|f| f.is_some_and(|f| f.shift == 0.0)) {
            continue;
        }
        let s = (start_frame * hop).saturating_sub(hop / 2);
        let e = ((k - 1) * hop + hop / 2).min(n);
        if e <= s + 8 {
            continue;
        }
        // The period and the shift at any sample of the run, between the frames' centres.
        let along = |t: f64| ((t / hop as f64) - start_frame as f64).clamp(0.0, (run.len() - 1) as f64);
        let period_at = |t: f64| {
            let x = along(t);
            let (i, fr) = (x.floor() as usize, x.fract());
            let hz = |i: usize| track.hz[start_frame + i.min(run.len() - 1)].unwrap_or(100.0);
            let (a, b) = (hz(i), hz(i + 1));
            track.rate / (a + (b - a) * fr)
        };
        let shift_at = |t: f64| {
            let x = along(t);
            let (i, fr) = (x.floor() as usize, x.fract());
            let sh = |i: usize| run[i.min(run.len() - 1)].map_or(0.0, |f| f.shift);
            sh(i) + (sh(i + 1) - sh(i)) * fr
        };
        let positive = {
            let (mx, mn) = mono[s..e].iter().fold((0.0f32, 0.0f32), |(a, b), v| (a.max(*v), b.min(*v)));
            mx >= -mn
        };
        let ana = marks(mono, s, e, &period_at, positive);
        if ana.len() < 2 {
            continue;
        }
        // Synthesis marks: spaced by the period the shifted pitch has, each taking the nearest analysis mark's cycle.
        let mut t = ana[0];
        let mut j = 0usize;
        while t < e as f64 {
            while j + 1 < ana.len() && (ana[j + 1] - t).abs() <= (ana[j] - t).abs() {
                j += 1;
            }
            let m = ana[j];
            let half = (period_at(m).round() as isize).max(8);
            // The cycle is laid down at the exact (fractional) time, read between samples, so the spacing doesn't jitter.
            let (lo, hi) = ((t - half as f64).ceil() as isize, (t + half as f64).floor() as isize);
            for dst in lo.max(0)..=hi.min(n as isize - 1) {
                let x = dst as f64 - t;
                let w = (0.5 + 0.5 * (std::f64::consts::PI * x / (half + 1) as f64).cos()) as f32;
                wsum[dst as usize] += w;
                let src = m + x;
                for (a, c) in acc.iter_mut().zip(chans) {
                    a[dst as usize] += w * interpolate(c, src);
                }
            }
            let ratio = 2f64.powf(shift_at(t) / 12.0);
            t += period_at(t) / ratio;
        }
    }
    // Where the new cycles cover the sound they replace it; where they thin out (the ends of a run) the old sound fades back in.
    let mut out: Vec<Vec<f32>> = chans.to_vec();
    for i in 0..n {
        let w = wsum[i];
        if w > 1e-6 {
            let g = (w / 0.8).min(1.0);
            for (o, a) in out.iter_mut().zip(&acc) {
                o[i] = g * a[i] / w + (1.0 - g) * o[i];
            }
        }
    }
    out
}

#[cfg(test)]
/// The pitch of a stretch of a sound in Hz (the median of its voiced frames), for tests and the box.
pub fn median_hz(track: &Track, from: usize, to: usize) -> Option<f64> {
    let mut v: Vec<f64> = track.hz[(from / track.hop).min(track.hz.len())..(to / track.hop).min(track.hz.len())].iter().flatten().copied().collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

#[cfg(test)]
#[path = "sound_autotune_tests.rs"]
mod tests;
