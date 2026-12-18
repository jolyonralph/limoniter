//! Changing the speed of music as a stream, for Auto DJ's beatmatching, in three ways the person can choose between
//! for each join (`Way`), as each has its own small fault and which one matters depends on the music:
//!
//! - **Steady**: a phase vocoder with identity phase locking (Laroche and Dolson, 1999). The sound is cut into
//!   overlapping frames of about 46 ms, taken from the input further apart (or closer) than they're laid down, and each
//!   peak of the spectrum is moved on by as much as its own frequency turns in an output step, the bins around it
//!   turned by the same angle so that a note keeps its shape. The beats stay exactly where they should be; drum hits
//!   are a touch softer.
//! - **Crisp**: the sound goes on as it was, untouched, and when it has drifted a few milliseconds from where it should
//!   be it jumps to where it goes on best. At the jump each note's phase is turned so that it carries on, and the turn
//!   is let go slowly afterwards. Most of the sound is the original's; the beats move by up to `CRISP_MOST`.
//! - **Turntable**: played faster or slower, as a record is, so the pitch moves with the speed and nothing is cut up.
//!
//! In the first two the channels are turned together, so the stereo picture is as it was, and at a speed of exactly
//! one the turns are let go, so the sound comes through as it was.
//!
//! All have the same interface: sound pushed in, sound pulled out, the speed changed at any moment, and `position`
//! saying where in the input the sound being pulled is from.

use crate::sample_restore::Fft;
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

/// How a beatmatched track's speed is changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Steady,
    Crisp,
    Turntable,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Steady, Way::Crisp, Way::Turntable];

    /// The word it's kept as in a track's data file.
    pub fn word(self) -> &'static str {
        match self {
            Way::Steady => "steady",
            Way::Crisp => "crisp",
            Way::Turntable => "turntable",
        }
    }

    pub fn from_word(word: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.word() == word)
    }

    pub fn label(self) -> &'static str {
        match self {
            Way::Steady => crate::i18n::tr("Steady"),
            Way::Crisp => crate::i18n::tr("Crisp"),
            Way::Turntable => crate::i18n::tr("Turntable"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Way::Steady => crate::i18n::tr("Keeps the pitch and puts every beat exactly in place. Drum hits can sound a little softer"),
            Way::Crisp => crate::i18n::tr("Keeps the pitch and leaves most of the sound untouched, so drums stay sharp. Beats can be a few thousandths of a second out"),
            Way::Turntable => crate::i18n::tr("Plays the song faster or slower like a record, so nothing is cut up, but its pitch moves with the speed"),
        }
    }
}

/// Crisp: how far the sound may drift from where it should be before it must jump, the drift a good jump is looked
/// for from, and the farthest it can jump, in milliseconds.
const CRISP_MOST: f64 = 8.0;
const CRISP_LEAST: f64 = 2.0;
const CRISP_REACH: f64 = 20.0;
/// How fast a bin's turn is let go of: this share of its own frequency, about seven cents, too little to hear.
const LET_GO: f64 = 0.004;

/// A stream whose speed is changed in one of the ways.
pub enum Stretcher {
    Frames(Box<Frames>),
    Turntable(Turntable),
}

impl Stretcher {
    pub fn new(way: Way, channels: usize, rate: f64) -> Stretcher {
        match way {
            Way::Steady => Stretcher::Frames(Box::new(Frames::new(false, channels, rate))),
            Way::Crisp => Stretcher::Frames(Box::new(Frames::new(true, channels, rate))),
            Way::Turntable => Stretcher::Turntable(Turntable::new(channels)),
        }
    }

    /// The speed: 1.05 plays 5% faster. Kept between half and nearly double.
    pub fn set_speed(&mut self, speed: f64) {
        let speed = if speed.is_finite() { speed.clamp(0.5, 1.9) } else { 1.0 };
        match self {
            Stretcher::Frames(s) => s.speed = speed,
            Stretcher::Turntable(s) => s.set_speed(speed),
        }
    }

    /// Starts again from nothing, at the same speed, with the input's next frame as its first.
    pub fn reset(&mut self) {
        match self {
            Stretcher::Frames(s) => {
                let speed = s.speed;
                **s = Frames::new(s.crisp, s.channels, s.rate);
                s.speed = speed;
            }
            Stretcher::Turntable(s) => {
                let speed = s.speed;
                *s = Turntable::new(s.input.channels.len());
                s.set_speed(speed);
            }
        }
    }

    fn input(&mut self) -> &mut Input {
        match self {
            Stretcher::Frames(s) => &mut s.input,
            Stretcher::Turntable(s) => &mut s.input,
        }
    }

    /// Takes in frames of the input (interleaved, the channels of each together).
    pub fn push(&mut self, frames: &[f32]) {
        self.input().push(frames);
    }

    /// Says the input has ended: what comes after it is silence, so the last of it is all brought out.
    pub fn finish_input(&mut self) {
        self.input().finished = true;
    }

    /// Where in the input (in frames, a fraction) the next frame to be pulled is from.
    pub fn position(&self) -> f64 {
        match self {
            Stretcher::Frames(s) => s.position_at(s.pulled),
            Stretcher::Turntable(s) => s.at,
        }
    }

    /// Whether everything has been brought out: the input is finished and used up.
    pub fn done(&self) -> bool {
        match self {
            Stretcher::Frames(s) => s.ended || (s.flushed && s.ready.is_empty()),
            Stretcher::Turntable(s) => s.input.finished && s.at >= s.input.given() as f64,
        }
    }

    /// Brings out as many frames as fit in `out` and the input given so far allows. Returns how many.
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        match self {
            Stretcher::Frames(s) => s.pull(out),
            Stretcher::Turntable(s) => s.pull(out),
        }
    }
}

/// The input kept, per channel, from frame `base` of the whole stream.
struct Input {
    channels: Vec<Vec<f32>>,
    base: usize,
    finished: bool,
}

impl Input {
    fn new(channels: usize) -> Input {
        Input { channels: vec![Vec::new(); channels.max(1)], base: 0, finished: false }
    }

    fn push(&mut self, frames: &[f32]) {
        for chunk in frames.chunks_exact(self.channels.len()) {
            for (kept, v) in self.channels.iter_mut().zip(chunk) {
                kept.push(*v);
            }
        }
    }

    /// How many frames have been given, counted from the start.
    fn given(&self) -> usize {
        self.base + self.channels[0].len()
    }

    /// A sample; silence before the start and after the end.
    fn at(&self, channel: usize, frame: i64) -> f64 {
        usize::try_from(frame).ok().and_then(|f| f.checked_sub(self.base)).and_then(|i| self.channels[channel].get(i)).map_or(0.0, |v| f64::from(*v))
    }

    /// The channels added.
    fn sum(&self, frame: i64) -> f64 {
        (0..self.channels.len()).map(|c| self.at(c, frame)).sum()
    }

    /// Lets go of what's before `keep`, once there's enough of it to be worth the move.
    fn let_go(&mut self, keep: i64) {
        let keep = usize::try_from(keep).unwrap_or(0);
        if keep > self.base + 8192 {
            let drop = (keep - self.base).min(self.channels[0].len());
            for v in &mut self.channels {
                v.drain(..drop);
            }
            self.base += drop;
        }
    }
}

/// Steady and Crisp: overlapping frames, each bin's phase turned so that they join up.
pub struct Frames {
    crisp: bool,
    channels: usize,
    rate: f64,
    n: usize,
    hop: usize,
    fft: Fft,
    window: Vec<f64>,
    speed: f64,
    input: Input,
    /// Where the next frame belongs in the input: a fraction, as it moves by `hop * speed` each time. It starts before
    /// the input does (there it is silence) so that the first output sample has its full overlap.
    ideal: f64,
    last: Option<Last>,
    /// The overlap-add of the output, per channel, `n` long; its first `hop` are finished after each frame.
    acc: Vec<Vec<f64>>,
    ready: VecDeque<f32>,
    /// Output frames made and samples pulled, and for the frames whose output isn't all pulled yet (from number
    /// `log_first`) where each was taken from and how fast the input moves through it, for `position_at`.
    made: usize,
    pulled: usize,
    log: VecDeque<(f64, f64)>,
    log_first: usize,
    /// Scratch: each channel's spectrum, then that of the channels added.
    re: Vec<Vec<f64>>,
    im: Vec<Vec<f64>>,
    flushed: bool,
    /// The input is finished and the output has reached its end (what's left is the last frames' overlap with the
    /// silence after it).
    ended: bool,
}

/// The last frame: where it was taken from, its phases (of the channels added) and the angle each bin was turned by.
struct Last {
    start: i64,
    phase: Vec<f64>,
    turn: Vec<f64>,
}

impl Frames {
    fn new(crisp: bool, channels: usize, rate: f64) -> Frames {
        let channels = channels.max(1);
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 44_100.0 };
        // About 46 ms: 2048 at 44.1 and 48 kHz, 4096 at 96 kHz.
        let n = ((rate * 0.046) as usize).next_power_of_two().clamp(256, 8192);
        let n = if (n as f64) > rate * 0.07 { n / 2 } else { n };
        // Steady turns the phases at every frame, and is smoother with more of them.
        let hop = if crisp { n / 4 } else { n / 8 };
        let window = (0..n).map(|i| 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()).collect();
        Frames {
            crisp,
            channels,
            rate,
            n,
            hop,
            fft: Fft::new(n),
            window,
            speed: 1.0,
            input: Input::new(channels),
            ideal: -((n - hop) as f64),
            last: None,
            acc: vec![vec![0.0; n]; channels],
            ready: VecDeque::new(),
            made: 0,
            pulled: 0,
            log: VecDeque::new(),
            log_first: 0,
            re: vec![vec![0.0; n]; channels + 1],
            im: vec![vec![0.0; n]; channels + 1],
            flushed: false,
            ended: false,
        }
    }

    /// Where in the input output sample `t` (counted from the start) is from: each output frame's middle is its own
    /// frame's middle in the input, and around it the input moves at that frame's speed.
    fn position_at(&self, t: usize) -> f64 {
        let half = (self.n / 2) as f64;
        let before = (self.n - self.hop) as f64;
        let t = t as f64;
        let nearest = ((t + before - half) / self.hop as f64).round().max(0.0) as usize;
        let Some(newest) = self.log.len().checked_sub(1) else { return t };
        let i = nearest.saturating_sub(self.log_first).min(newest);
        let (start, speed) = self.log[i];
        let middle = ((self.log_first + i) * self.hop) as f64 - before + half;
        (start + half + (t - middle) * speed).max(0.0)
    }

    /// The spectra of the frame at `start`, into the scratch.
    fn analyse(&mut self, start: i64) {
        for c in 0..=self.channels {
            for (j, w) in self.window.iter().enumerate() {
                let i = start + j as i64;
                self.re[c][j] = w * if c < self.channels { self.input.at(c, i) } else { self.input.sum(i) };
                self.im[c][j] = 0.0;
            }
            self.fft.run(&mut self.re[c], &mut self.im[c], false);
        }
    }

    /// The phases of the channels added, of what was analysed last.
    fn phases(&self) -> Vec<f64> {
        let (re, im) = (&self.re[self.channels], &self.im[self.channels]);
        (0..=self.n / 2).map(|k| im[k].atan2(re[k])).collect()
    }

    /// Makes one more output frame if the input has enough for it; false when it hasn't (or all is done).
    fn make_frame(&mut self) -> bool {
        let (n, hop) = (self.n, self.hop);
        let given = self.input.given() as i64;
        // Straight on from the last frame: where Crisp goes unless it jumps.
        let on = self.last.as_ref().map_or(self.ideal.round() as i64, |l| l.start + hop as i64);
        let reach = if self.crisp { (CRISP_REACH * self.rate / 1000.0) as i64 } else { 0 };
        let first = if self.crisp { on } else { self.ideal.round() as i64 };
        if !self.input.finished && first + reach + n as i64 > given {
            return false;
        }
        let start = if self.crisp && self.last.is_some() { self.jump(on) } else { first };
        if self.input.finished && start >= given {
            if !self.flushed {
                // What's left in the overlap is the end of the sound.
                for j in 0..n - hop {
                    for a in &self.acc {
                        self.ready.push_back(a[j] as f32);
                    }
                }
                self.flushed = true;
            }
            return false;
        }
        let half = n / 2 + 1;
        // At a jump, the phases the sound would have had, had it gone straight on.
        let carried = (self.crisp && start != on).then(|| {
            self.analyse(on);
            self.phases()
        });
        self.analyse(start);
        let phase = self.phases();
        // The magnitudes for finding the peaks are the channels' own, added, so that a sound out of phase between them
        // still counts.
        let mag: Vec<f64> = (0..half).map(|k| (0..self.channels).map(|c| self.re[c][k].hypot(self.im[c][k])).sum()).collect();
        let turn = match &self.last {
            None => vec![0.0; half],
            Some(last) => match &carried {
                Some(carried) => by_peaks(&mag, |k| wrap(carried[k] + last.turn[k] - phase[k])),
                None if self.crisp || self.speed == 1.0 && start == on => last.turn.iter().enumerate().map(|(k, t)| let_go(*t, LET_GO * TAU * k as f64 / n as f64 * hop as f64)).collect(),
                None => {
                    let taken = (start - last.start) as f64;
                    by_peaks(&mag, |k| {
                        if taken <= 0.0 {
                            return last.turn[k];
                        }
                        // How far the bin really turned between the two frames, so its true frequency, and how far
                        // that frequency turns in one output hop.
                        let expected = TAU * k as f64 / n as f64 * taken;
                        let turned = expected + wrap(phase[k] - last.phase[k] - expected);
                        wrap(last.phase[k] + last.turn[k] + turned / taken * hop as f64 - phase[k])
                    })
                }
            },
        };
        // Each channel turned by the bins' angles, back to sound, and added in. (Hann on both sides adds up to 3/8 of
        // the frames that overlap.)
        let whole = 0.375 * n as f64 / hop as f64;
        for c in 0..self.channels {
            let (re, im) = (&mut self.re[c], &mut self.im[c]);
            for (k, t) in turn.iter().enumerate() {
                let (s, co) = t.sin_cos();
                (re[k], im[k]) = (re[k] * co - im[k] * s, re[k] * s + im[k] * co);
            }
            for k in 1..n / 2 {
                re[n - k] = re[k];
                im[n - k] = -im[k];
            }
            im[0] = 0.0;
            im[n / 2] = 0.0;
            self.fft.run(re, im, true);
            for ((a, v), w) in self.acc[c].iter_mut().zip(re.iter()).zip(&self.window) {
                *a += v * w / whole;
            }
        }
        // The first frames lie partly before the output's start: only what's from the start on is given out.
        let early = (n - hop).saturating_sub(self.made * hop).min(hop);
        for j in early..hop {
            for a in &self.acc {
                self.ready.push_back(a[j] as f32);
            }
        }
        for a in &mut self.acc {
            a.copy_within(hop.., 0);
            a[n - hop..].fill(0.0);
        }
        self.log.push_back(if self.crisp { (start as f64, 1.0) } else { (self.ideal, self.speed) });
        self.made += 1;
        self.last = Some(Last { start, phase, turn });
        self.ideal += hop as f64 * self.speed;
        self.input.let_go(start - 2 * n as i64);
        true
    }

    /// Crisp: where the next frame is taken from, straight on at `on` or, once that has drifted from where it should
    /// be, where the sound goes on best. A jump waits for a good place (one that matches well, with no drum hit in
    /// what's skipped or played again) while the drift is small, and takes the best there is when it's at its most.
    fn jump(&self, on: i64) -> i64 {
        let ms = self.rate / 1000.0;
        let (most, least) = (CRISP_MOST * ms, CRISP_LEAST * ms);
        let drift = self.ideal - on as f64;
        let away = drift.abs();
        if away < least || (self.speed == 1.0 && away < most) {
            return on;
        }
        let ahead = drift > 0.0;
        let farthest = (away + most).min(CRISP_REACH * ms) as i64;
        let nearest = ((away - most).max(ms) as i64).min(farthest);
        // What's matched is the middle half of the frame, where the sound before and after the jump are crossfaded.
        let (from, to) = (on + self.n as i64 / 4, on + 3 * self.n as i64 / 4);
        let here: Vec<f64> = (from..to).map(|i| self.input.sum(i)).collect();
        let origin = if ahead { from } else { from - farthest };
        let there: Vec<f64> = (origin..origin + here.len() as i64 + farthest).map(|i| self.input.sum(i)).collect();
        let match_at = |lag: i64, step: usize| {
            let there = &there[if ahead { lag } else { farthest - lag } as usize..];
            let (mut both, mut a, mut b) = (0.0, 1e-9, 1e-9);
            for (u, v) in here.iter().zip(there).step_by(step) {
                both += u * v;
                a += u * u;
                b += v * v;
            }
            both / f64::sqrt(a * b) - 0.03 * (away - lag as f64).abs() / most
        };
        let best = |lags: &mut dyn Iterator<Item = i64>, step: usize| lags.map(|l| (match_at(l, step), l)).max_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, near)) = best(&mut (nearest..=farthest).step_by(4), 4) else { return on };
        let Some((matched, lag)) = best(&mut ((near - 4).max(nearest)..=(near + 4).min(farthest)), 1) else { return on };
        // A hit in what's joined: its sharpest 3 ms against the sound before it.
        let sharpness = |x: &[f64]| x.windows(2).map(|p| (p[1] - p[0]).powi(2)).sum::<f64>() / x.len().max(1) as f64;
        let before: Vec<f64> = (from - (30.0 * ms) as i64..from).map(|i| self.input.sum(i)).collect();
        let sharpest = there.chunks_exact((3.0 * ms) as usize).map(sharpness).fold(0.0, f64::max);
        let hit = (sharpest / (sharpness(&before) + 1e-9) / 3.0).max(1.0).ln();
        let must = away / most;
        if must >= 1.0 || matched - 0.05 * hit > 0.995 - 0.5 * must.powi(3) { if ahead { on + lag } else { on - lag } } else { on }
    }

    fn pull(&mut self, out: &mut [f32]) -> usize {
        if self.ended {
            return 0;
        }
        let want = out.len() / self.channels;
        while self.ready.len() < want * self.channels && self.make_frame() {}
        let mut n = want.min(self.ready.len() / self.channels);
        // Once the input is finished, the output ends where it has used all of it.
        if self.input.finished {
            let end = self.input.given() as f64 - 0.5;
            if let Some(last) = (0..n).find(|j| self.position_at(self.pulled + j) >= end) {
                n = last;
                self.ended = true;
            }
        }
        for (o, v) in out.iter_mut().zip(self.ready.drain(..n * self.channels)) {
            *o = v;
        }
        self.pulled += n;
        // Frames whose middles are well behind what's been pulled are no longer needed for the position.
        while self.log.len() > 1 && (self.log_first + 2) * self.hop + self.n / 2 < self.pulled + self.n - self.hop {
            self.log.pop_front();
            self.log_first += 1;
        }
        n
    }
}

/// The angle for every bin: each peak of the spectrum (a bin louder than the two on either side) has its own from
/// `angle`, and every bin turns as the peak whose region it's in; the regions meet at the quietest bin between two.
fn by_peaks(mag: &[f64], angle: impl Fn(usize) -> f64) -> Vec<f64> {
    let peaks: Vec<usize> = (0..mag.len())
        .filter(|&k| {
            let m = mag[k];
            m > 0.0 && (k.saturating_sub(2)..=(k + 2).min(mag.len() - 1)).all(|j| j == k || mag[j] < m || (mag[j] == m && j > k))
        })
        .collect();
    let mut turn = vec![0.0; mag.len()];
    let mut from = 0;
    for (i, &k) in peaks.iter().enumerate() {
        let to = peaks.get(i + 1).map_or(mag.len(), |&next| (k..=next).min_by(|x, y| mag[*x].total_cmp(&mag[*y])).unwrap_or(k) + 1);
        turn[from..to].fill(angle(k));
        from = to;
    }
    turn
}

/// An angle moved towards nothing by at most `most`.
fn let_go(angle: f64, most: f64) -> f64 {
    angle - angle.clamp(-most, most)
}

/// An angle brought into -π..π.
fn wrap(a: f64) -> f64 {
    a - TAU * ((a + PI) / TAU).floor()
}

/// How many input samples on each side of a place make its output sample, and how many places between two samples the
/// filter is worked out for (those between are interpolated).
const SIDE: usize = 24;
const PLACES: usize = 512;

/// Turntable: the input read at the speed wanted, through a windowed sinc filter that keeps out what a faster speed
/// would fold back from above the highest frequency there is room for.
pub struct Turntable {
    speed: f64,
    input: Input,
    /// Where in the input the next output frame is from.
    at: f64,
    /// The filter for `PLACES + 1` places, `2 * SIDE` long each, and how much of the band it lets through, in
    /// hundredths.
    filter: Vec<f32>,
    band: u32,
}

impl Turntable {
    fn new(channels: usize) -> Turntable {
        let mut t = Turntable { speed: 1.0, input: Input::new(channels), at: 0.0, filter: Vec::new(), band: 0 };
        t.set_speed(1.0);
        t
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        let band = (100.0 / speed.max(1.0)).floor() as u32;
        if band == self.band {
            return;
        }
        self.band = band;
        let width = f64::from(band) / 100.0;
        self.filter.clear();
        for place in 0..=PLACES {
            let part = place as f64 / PLACES as f64;
            let taps: Vec<f64> = (0..2 * SIDE)
                .map(|i| {
                    let x = i as f64 - (SIDE - 1) as f64 - part;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x * width).sin() / (PI * x * width) };
                    let w = (x / SIDE as f64).clamp(-1.0, 1.0) * PI;
                    sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
                })
                .collect();
            let sum: f64 = taps.iter().sum();
            self.filter.extend(taps.iter().map(|t| (t / sum) as f32));
        }
    }

    fn pull(&mut self, out: &mut [f32]) -> usize {
        let given = self.input.given();
        let mut n = 0;
        for frame in out.chunks_exact_mut(self.input.channels.len()) {
            let whole = self.at.floor();
            if if self.input.finished { self.at >= given as f64 } else { whole as usize + SIDE >= given } {
                break;
            }
            let place = (self.at - whole) * PLACES as f64;
            let (p, part) = (place as usize, place.fract() as f32);
            let (a, b) = (&self.filter[p * 2 * SIDE..][..2 * SIDE], &self.filter[(p + 1).min(PLACES) * 2 * SIDE..][..2 * SIDE]);
            let first = whole as i64 + 1 - SIDE as i64;
            for (c, o) in frame.iter_mut().enumerate() {
                *o = a.iter().zip(b).enumerate().map(|(i, (x, y))| self.input.at(c, first + i as i64) as f32 * (x + (y - x) * part)).sum();
            }
            self.at += self.speed;
            n += 1;
        }
        self.input.let_go(self.at as i64 - SIDE as i64);
        n
    }
}

#[cfg(test)]
#[path = "sound_stretch_tests.rs"]
mod tests;
