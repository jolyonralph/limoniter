//! The reverb and the chorus that instruments may send some of each note to. Each is one for the whole mix, as on a
//! synthesizer. When nothing has been sent to them for a while they're not run, so they cost nothing and change
//! nothing.

use super::{FADE_SECONDS, MAX_BLOCK};

/// What's sent to the effects, each in one channel. They spread it to both sides.
#[derive(Default)]
pub struct Sends {
    pub reverb: Vec<f32>,
    pub chorus: Vec<f32>,
    /// Set by whoever adds something.
    pub used: bool,
    /// The length of this stretch.
    length: usize,
}

impl Sends {
    pub fn new() -> Sends {
        Sends { reverb: vec![0.0; MAX_BLOCK], chorus: vec![0.0; MAX_BLOCK], used: false, length: 0 }
    }

    /// Made silent for the next stretch, if it isn't already.
    pub fn clear(&mut self, n: usize) {
        if std::mem::take(&mut self.used) {
            // As far as the last stretch went, which may be further than this one.
            self.reverb[..self.length].fill(0.0);
            self.chorus[..self.length].fill(0.0);
        }
        self.length = n;
    }
}

/// A line of samples going round.
struct Line {
    held: Vec<f32>,
    at: usize,
}

impl Line {
    fn new(samples: f64) -> Line {
        Line { held: vec![0.0; (samples as usize).max(1)], at: 0 }
    }

    /// What went in a whole line ago.
    fn last(&self) -> f32 {
        self.held[self.at]
    }

    fn put(&mut self, sample: f32) {
        self.held[self.at] = sample;
        self.at = (self.at + 1) % self.held.len();
    }

    /// What went in some samples ago, with a part of one.
    fn ago(&self, samples: f32) -> f32 {
        let whole = samples as usize;
        let get = |back: usize| self.held[(self.at + self.held.len() - 1 - back) % self.held.len()];
        let (a, b) = (get(whole), get(whole + 1));
        a + (b - a) * samples.fract()
    }
}

/// How long the reverb takes to fall 60 dB, in seconds, and the eight lines' lengths, in thousandths: no two with a
/// beat in common.
const FALL: f64 = 1.4;
const LENGTHS: [f64; 8] = [29.87, 33.35, 38.89, 42.77, 46.91, 49.97, 54.53, 58.27];
/// What the sound is scattered by before it gets there.
const SCATTER: [f64; 3] = [4.77, 3.59, 12.73];

/// Eight lines that feed back into one another, each time round a little quieter and duller.
struct Reverb {
    scatter: [Line; 3],
    lines: [Line; 8],
    gains: [f32; 8],
    dull: [f32; 8],
    duller: f32,
}

impl Reverb {
    fn new(rate: f64) -> Reverb {
        let line = |ms: f64| Line::new(ms / 1000.0 * rate);
        Reverb {
            scatter: SCATTER.map(line),
            lines: LENGTHS.map(line),
            gains: LENGTHS.map(|ms| 10f64.powf(-3.0 * ms / 1000.0 / FALL) as f32),
            dull: [0.0; 8],
            // What's over 6,000 a second goes sooner.
            duller: (1.0 - (-std::f64::consts::TAU * 6000.0 / rate).exp()) as f32,
        }
    }

    fn run(&mut self, sample: f32) -> (f32, f32) {
        let mut sample = sample;
        for line in &mut self.scatter {
            let last = line.last();
            let into = sample + last * 0.6;
            line.put(into);
            sample = last - into * 0.6;
        }
        let mut now = [0f32; 8];
        for (i, now) in now.iter_mut().enumerate() {
            self.dull[i] += (self.lines[i].last() - self.dull[i]) * self.duller;
            *now = self.dull[i] * self.gains[i];
        }
        let left = now[0] - now[1] + now[2] - now[3] + now[4] - now[5] + now[6] - now[7];
        let right = now[0] + now[1] - now[2] - now[3] + now[4] + now[5] - now[6] - now[7];
        // Each line takes from all the others, with no more and no less in all than there was.
        for gap in [1, 2, 4] {
            for i in (0..8).filter(|i| i & gap == 0) {
                (now[i], now[i + gap]) = (now[i] + now[i + gap], now[i] - now[i + gap]);
            }
        }
        for (line, now) in self.lines.iter_mut().zip(now) {
            line.put(sample * 0.35 + now * std::f32::consts::FRAC_1_SQRT_2 * 0.5);
        }
        (left * 0.35, right * 0.35)
    }
}

/// Two copies a little late, by an amount that slowly changes.
struct Chorus {
    line: Line,
    /// Turns, 0 to 1.
    phase: f32,
    step: f32,
    /// A thousandth of a second, in samples.
    ms: f32,
}

impl Chorus {
    fn new(rate: f64) -> Chorus {
        Chorus { line: Line::new(rate * 0.03 + 4.0), phase: 0.0, step: (0.5 / rate) as f32, ms: (rate / 1000.0) as f32 }
    }

    fn run(&mut self, sample: f32) -> (f32, f32) {
        self.line.put(sample);
        self.phase = (self.phase + self.step).fract();
        let late = |turn: f32| self.line.ago((10.0 + 3.0 * (turn * std::f32::consts::TAU).sin()) * self.ms);
        (late(self.phase) * 0.7, late(self.phase + 0.25) * 0.7)
    }
}

pub struct Effects {
    reverb: Reverb,
    chorus: Chorus,
    /// Samples until the last thing sent has died away.
    left: u32,
    tail: u32,
    /// Samples left of being faded out, if they've been told to stop, and how many that takes.
    fading: Option<u32>,
    fade: u32,
}

impl Effects {
    pub fn new(rate: f64) -> Effects {
        // By when the reverb is 100 dB down.
        let tail = (FALL * 100.0 / 60.0 * rate) as u32;
        Effects { reverb: Reverb::new(rate), chorus: Chorus::new(rate), left: 0, tail, fading: None, fade: ((FADE_SECONDS * rate) as u32).max(1) }
    }

    pub fn sounding(&self) -> bool {
        self.left > 0
    }

    /// Everything there is to be gone, in the time the notes take to fade, so without a click.
    pub fn hush(&mut self) {
        self.fading = self.fading.or((self.left > 0).then_some(self.fade));
    }

    /// Adds the effects of what's been sent to the mix.
    pub fn run(&mut self, sends: &Sends, left: &mut [f32], right: &mut [f32]) {
        if !sends.used && self.left == 0 {
            return;
        }
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let (reverb, chorus) = if sends.used { (sends.reverb[i], sends.chorus[i]) } else { (0.0, 0.0) };
            if reverb != 0.0 || chorus != 0.0 {
                self.left = self.tail;
            } else if self.left == 0 {
                continue;
            } else {
                self.left -= 1;
                if self.left == 0 {
                    self.fading = None;
                    self.clear();
                    continue;
                }
            }
            let (a, b) = self.reverb.run(reverb);
            let (c, d) = self.chorus.run(chorus);
            let mut open = 1.0;
            if let Some(left) = &mut self.fading {
                *left -= 1;
                open = *left as f32 / self.fade as f32;
            }
            *l += (a + c) * open;
            *r += (b + d) * open;
            if self.fading == Some(0) {
                (self.fading, self.left) = (None, 0);
                self.clear();
            }
        }
    }

    /// What little is left goes, so that the next note finds them as the first did.
    fn clear(&mut self) {
        for line in self.reverb.scatter.iter_mut().chain(&mut self.reverb.lines).chain([&mut self.chorus.line]) {
            line.held.fill(0.0);
            line.at = 0;
        }
        self.reverb.dull = [0.0; 8];
        self.chorus.phase = 0.0;
    }
}
