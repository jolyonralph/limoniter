//! The signal: a recording read into samples, one channel chosen, filtered for tape, and turned into edges (the
//! moments the signal crosses zero, to a fraction of a sample), which is all a tape's decoder needs.

use super::Options;

/// A recording: its samples, one list a channel, and their rate.
pub struct Recording {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Recording {
    pub fn seconds(&self) -> f64 {
        self.channels.first().map_or(0.0, |c| c.len() as f64 / f64::from(self.rate.max(1)))
    }
}

/// The longest recording that's read: half an hour of tape.
const LONGEST: f64 = 1800.0;

/// A sound file (WAV in any depth, FLAC, Ogg, MP3, as `sound.rs` reads them) read into samples at its own rate.
pub fn load(bytes: &[u8], name: &str) -> Result<Recording, String> {
    let info = crate::sound::info(bytes, name)?;
    let rate = info.rate.max(1);
    if info.seconds.unwrap_or(0.0) > LONGEST {
        return Err(crate::i18n::tf!("This recording is {} long; a tape recording of up to half an hour is read.", crate::sound::clock(info.seconds.unwrap_or(0.0))));
    }
    let mut player = crate::sound::SoundPlayer::new(bytes.to_vec(), name, rate)?;
    let stereo = info.channels > 1;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut buffer = vec![0.0f32; 8192];
    let limit = (LONGEST * f64::from(rate)) as usize;
    while !player.ended() && left.len() < limit {
        player.render(&mut buffer);
        for frame in buffer.as_chunks::<2>().0 {
            left.push(frame[0]);
            if stereo {
                right.push(frame[1]);
            }
        }
    }
    let mut channels = vec![left];
    if stereo {
        channels.push(right);
    }
    Ok(Recording { rate, channels })
}

/// A channel's loudness, once its slow wander is taken out.
fn loudness(samples: &[f32]) -> f64 {
    let mut mean = 0.0f64;
    let mut sum = 0.0f64;
    for &x in samples.iter().step_by(3) {
        let x = f64::from(x);
        mean += (x - mean) * 0.001;
        sum += (x - mean) * (x - mean);
    }
    sum
}

/// Which channel to read: the one asked for, or the louder.
pub fn better_channel(recording: &Recording, wanted: Option<usize>) -> usize {
    if let Some(c) = wanted.filter(|c| *c < recording.channels.len()) {
        return c;
    }
    if recording.channels.len() < 2 {
        return 0;
    }
    let (a, b) = (loudness(&recording.channels[0]), loudness(&recording.channels[1]));
    usize::from(b > a * 1.2)
}

/// Where a signal changes: the time of each edge, and whether the first was a rising one.
#[derive(Clone, Debug, Default)]
pub struct Edges {
    pub times: Vec<f64>,
    pub first_rising: bool,
}

impl Edges {
    /// The times of the edges that go up (or, with `rising` false, those that go down).
    pub fn of_direction(&self, rising: bool) -> Vec<f64> {
        let first = usize::from(self.first_rising != rising);
        self.times.iter().skip(first).step_by(2).copied().collect()
    }

    /// The time between each edge and the next.
    pub fn pulses(&self) -> Vec<f64> {
        self.times.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// The same edges with the signal turned over.
    pub fn inverted(&self) -> Edges {
        Edges { times: self.times.clone(), first_rising: !self.first_rising }
    }
}

/// Finds edges in samples as they come, a chunk at a time, keeping its state between chunks, so a tape heard live is
/// read as it arrives and the same sound in chunks of any size gives the same edges as the whole of it at once.
///
/// The signal has its slow wander taken out, goes through a band-pass for tape, and passes a threshold with
/// hysteresis that follows the level, so a tape that fades is still read. Edge times are where the signal crosses
/// zero, found between samples.
pub struct EdgeFinder {
    fs: f64,
    filter: bool,
    fraction: f64,
    speed: f64,
    hp_a: f64,
    lp_a: f64,
    decay: f64,
    slow_decay: f64,
    hp_x: f64,
    hp_y: f64,
    lp1: f64,
    lp2: f64,
    hi: f64,
    lo: f64,
    peak: f64,
    level: Option<bool>,
    prev: f64,
    last_edge: f64,
    n: u64,
    pub edges: Edges,
}

impl EdgeFinder {
    pub fn new(rate: u32, options: &Options) -> Self {
        let fs = f64::from(rate.max(1));
        let lp_fc = if options.filter { (fs * 0.25).min(9000.0) } else { fs * 0.45 };
        EdgeFinder {
            fs,
            filter: options.filter,
            fraction: f64::from(options.threshold.clamp(0.02, 0.8)),
            speed: if options.speed > 0.0 { options.speed } else { 1.0 },
            hp_a: 1.0 / (1.0 + 2.0 * std::f64::consts::PI * 40.0 / fs),
            lp_a: 1.0 - (-2.0 * std::f64::consts::PI * lp_fc / fs).exp(),
            decay: (-1.0 / (0.05 * fs)).exp(),
            slow_decay: (-1.0 / (60.0 * fs)).exp(),
            hp_x: 0.0,
            hp_y: 0.0,
            lp1: 0.0,
            lp2: 0.0,
            hi: 0.0,
            lo: 0.0,
            peak: 0.0,
            level: None,
            prev: 0.0,
            last_edge: f64::NEG_INFINITY,
            n: 0,
            edges: Edges::default(),
        }
    }

    /// Seconds of sound taken so far.
    pub fn seconds(&self) -> f64 {
        self.n as f64 / self.fs
    }

    pub fn push(&mut self, chunk: &[f32]) {
        for &x in chunk {
            let x = f64::from(x);
            self.hp_y = self.hp_a * (self.hp_y + x - self.hp_x);
            self.hp_x = x;
            self.lp1 += self.lp_a * (self.hp_y - self.lp1);
            self.lp2 += self.lp_a * (self.lp1 - self.lp2);
            let y = if self.filter { self.lp2 } else { self.hp_y };
            // The signal is cut at the middle of its recent swing, not at zero, so a tape whose waves sit off
            // centre (a ZX81's, with a long low gap after each bit) is still read; both ends of the swing drift
            // back towards the middle when the signal gets quieter.
            let k = 1.0 - self.decay;
            let mid = (self.hi + self.lo) / 2.0;
            self.hi = y.max(self.hi + (mid - self.hi) * k);
            self.lo = y.min(self.lo + (mid - self.lo) * k);
            let centre = (self.hi + self.lo) / 2.0;
            let half = (self.hi - self.lo) / 2.0;
            let y = y - centre;
            self.peak = half.max(self.peak * self.slow_decay);
            let at = self.n as f64;
            let before = self.prev;
            self.prev = y;
            self.n += 1;
            let threshold = (half * self.fraction).max(self.peak * 0.12).max(1e-4);
            let wanted = if y > threshold {
                Some(true)
            } else if y < -threshold {
                Some(false)
            } else {
                None
            };
            if let Some(high) = wanted
                && self.level != Some(high)
            {
                if self.level.is_some() {
                    // The edge is where the signal crossed the threshold, as a real tape's edge is a jump that
                    // may fall back towards the middle afterwards (a tape that's AC coupled), not a crossing of zero.
                    let level = if high { threshold } else { -threshold };
                    let crossed = (before - level) * (y - level) < 0.0;
                    let t = if crossed { at - 1.0 + (level - before) / (y - before) } else { at };
                    let t = t.max(self.last_edge + 0.01);
                    if self.edges.times.is_empty() {
                        self.edges.first_rising = high;
                    }
                    self.edges.times.push(t / self.fs * self.speed);
                    self.last_edge = t;
                }
                self.level = Some(high);
            }
        }
    }
}

/// The edges of one channel, all at once.
pub fn edges(samples: &[f32], rate: u32, options: &Options) -> Edges {
    let mut finder = EdgeFinder::new(rate, options);
    finder.push(samples);
    finder.edges
}
