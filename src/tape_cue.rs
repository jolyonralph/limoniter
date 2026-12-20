//! A cassette deck's own sounds, for the preview's 1970s look, made here rather than recorded: the clunk of its
//! piano keys going down and springing up, and the cue and review sound of the tape winding past the head. Winding,
//! the tape moves at 22 times its speed; what's heard is short fragments of the music around the moving place, each
//! sped up three to five times (and backwards for rewind), 30 to 70 ms long and crossfaded so nothing clicks, through
//! a band-pass (400 Hz to 7 kHz), at about a third of the level, over a quiet motor whir and tape hiss, with the
//! motor's speed wobbling a little, rising as a key goes down and running down when it comes up. No egui.

use std::collections::VecDeque;

/// How many times its speed the tape moves while winding.
pub const WIND_SPEED: f64 = 22.0;
/// How loud the music is while winding, against normal.
pub const CUE_LEVEL: f32 = 0.3;
/// The shortest and longest fragment, in seconds, and how long the crossfade between two is.
pub const SHORTEST: f32 = 0.030;
pub const LONGEST: f32 = 0.070;
pub const CROSSFADE: f32 = 0.004;
/// How much faster than normal each fragment is played, at the motor's full speed.
pub const SLOWEST_CUE: f32 = 3.0;
pub const FASTEST_CUE: f32 = 5.0;
/// The band the cue sound is heard through.
pub const HIGH_PASS: f32 = 400.0;
pub const LOW_PASS: f32 = 7000.0;
/// How long the motor takes to come up to speed when a key goes down, and to run down when it comes up.
pub const SPIN_UP: f32 = 0.25;
pub const SPIN_DOWN: f32 = 0.08;

/// A small generator of numbers that look random, the same from the same seed.
#[derive(Clone, Debug)]
struct Rng(u32);

impl Rng {
    fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// From -1 to 1.
    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// A second-order filter (the audio cookbook's), for one channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(rate: u32, frequency: f32, high: bool) -> Biquad {
        let w = std::f32::consts::TAU * frequency / rate.max(1) as f32;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b = if high { [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0] } else { [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0] };
        Biquad { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }

    pub fn high_pass(rate: u32, frequency: f32) -> Biquad {
        Biquad::new(rate, frequency, true)
    }

    pub fn low_pass(rate: u32, frequency: f32) -> Biquad {
        Biquad::new(rate, frequency, false)
    }

    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The cue sound's band: 400 Hz to 7 kHz, for each channel, each edge two filters deep so it falls away firmly.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    filters: [[Biquad; 4]; 2],
}

impl Band {
    pub fn new(rate: u32) -> Band {
        let (high, low) = (Biquad::high_pass(rate, HIGH_PASS), Biquad::low_pass(rate, LOW_PASS));
        Band { filters: [[high, high, low, low]; 2] }
    }

    pub fn run(&mut self, frame: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|c| self.filters[c].iter_mut().fold(frame[c], |x, f| f.run(x)))
    }
}

/// Which clunk: a key going down, or one springing up (lighter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clunk {
    Engage,
    Release,
}

/// How many slightly different clunks there are of each kind, so they aren't all the same.
pub const CLUNK_VARIANTS: u32 = 3;

/// A clunk, mono, at `rate`: a short low thump that drops in pitch, a click on top, and a little metallic ring.
pub fn clunk(kind: Clunk, variant: u32, rate: u32) -> Vec<f32> {
    let variant = variant % CLUNK_VARIANTS;
    let v = variant as f32;
    let (length, thump_hz, thump_decay, ring, peak) = match kind {
        Clunk::Engage => (0.09, 68.0 + 7.0 * v, 0.026, 0.09, 0.45),
        Clunk::Release => (0.055, 105.0 + 9.0 * v, 0.014, 0.05, 0.22),
    };
    let rate_f = rate.max(1) as f32;
    let n = (length * rate_f) as usize;
    let mut rng = Rng(0x9E37_79B9 ^ (variant + 1).wrapping_mul(0x85EB_CA6B) ^ if kind == Clunk::Release { 0x1234_5678 } else { 0 });
    let mut phase = 0.0f32;
    let mut last_noise = 0.0;
    let partials = [1830.0 + 90.0 * v, 2710.0 - 70.0 * v, 4160.0 + 40.0 * v];
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / rate_f;
            // The thump: a sine falling in pitch as it dies away.
            let f = thump_hz * (1.0 + 1.4 * (-t / 0.008).exp());
            phase += std::f32::consts::TAU * f / rate_f;
            let thump = phase.sin() * (-t / thump_decay).exp();
            // The click: a moment of noise, its lows taken off.
            let noise = rng.signed();
            let click = (noise - last_noise) * 0.5 * (-t / 0.0015).exp();
            last_noise = noise;
            // The metal: a few unrelated partials ringing briefly.
            let metal: f32 = partials.iter().enumerate().map(|(k, p)| (std::f32::consts::TAU * p * t + k as f32).sin()).sum::<f32>() * (-t / 0.03).exp() * ring;
            // A short fade at the very end, so it doesn't stop with a click of its own.
            let tail = ((n - i) as f32 / (rate_f * 0.004)).min(1.0);
            (thump * 0.8 + click * 0.6 + metal) * tail
        })
        .collect();
    let loudest = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    out.iter_mut().for_each(|s| *s *= peak / loudest);
    out
}

/// One-shot sounds mixed over whatever plays (the clunks), each from when it's due.
#[derive(Debug, Default)]
pub struct Effects {
    playing: Vec<(Vec<f32>, isize)>,
    /// Which variant the next clunk is.
    pub next: u32,
}

impl Effects {
    /// A sound to start `delay` frames from now.
    pub fn play(&mut self, sound: Vec<f32>, delay: usize) {
        self.playing.push((sound, -(delay as isize)));
        if self.playing.len() > 8 {
            self.playing.remove(0);
        }
    }

    pub fn busy(&self) -> bool {
        !self.playing.is_empty()
    }

    /// Adds them into stereo, interleaved.
    pub fn mix(&mut self, out: &mut [f32]) {
        for (sound, at) in &mut self.playing {
            for frame in out.as_chunks_mut::<2>().0 {
                if *at >= 0
                    && let Some(s) = sound.get(*at as usize)
                {
                    frame[0] += s;
                    frame[1] += s;
                }
                *at += 1;
            }
        }
        self.playing.retain(|(sound, at)| *at < sound.len() as isize);
    }
}

/// A fragment of the music heard while winding.
#[derive(Clone, Debug)]
struct Fragment {
    samples: Vec<[f32; 2]>,
    at: usize,
}

/// What the music sounds like `frames` frames from `seconds` in, at normal speed; fewer (or silence) past its end.
pub type Reader<'a> = dyn FnMut(f64, usize) -> Vec<[f32; 2]> + 'a;

/// A fragment `frames` long from a stretch of the music: played faster to fit (by reading between its samples),
/// backwards for rewind, and faded in and out over `fade` frames so neighbours crossfade.
pub fn fragment(window: &[[f32; 2]], frames: usize, backwards: bool, fade: usize) -> Vec<[f32; 2]> {
    if window.is_empty() || frames == 0 {
        return vec![[0.0; 2]; frames];
    }
    let step = window.len() as f32 / frames as f32;
    let fade = fade.clamp(1, frames / 2);
    (0..frames)
        .map(|j| {
            let along = j as f32 * step;
            let along = if backwards { (window.len() - 1) as f32 - along } else { along };
            let k = (along.max(0.0) as usize).min(window.len() - 1);
            let t = along - k as f32;
            let next = window[(k + 1).min(window.len() - 1)];
            let here = window[k];
            // Raised-cosine ends: two overlapping fades add up to one.
            let edge = j.min(frames - 1 - j);
            let gain = if edge < fade { 0.5 - 0.5 * (std::f32::consts::PI * edge as f32 / fade as f32).cos() } else { 1.0 };
            [(here[0] + (next[0] - here[0]) * t) * gain, (here[1] + (next[1] - here[1]) * t) * gain]
        })
        .collect()
}

/// The tape winding: where it's got to, the motor, and the cue sound.
#[derive(Clone, Debug)]
pub struct Cue {
    rate: u32,
    /// -1 rewinding, 1 winding forward.
    pub direction: i8,
    /// The key is down; when it comes up the motor runs down and the winding ends.
    pub engaged: bool,
    /// The motor's speed, 0 to 1.
    pub motor: f32,
    /// Where the tape is, in seconds, and how long it is.
    pub position: f64,
    length: f64,
    /// Where rewinding stops by itself: the start of the tape, or where its counter reads 000.
    pub stop: f64,
    /// It ran to the start or the end of the tape, or to its stop.
    pub at_end: bool,
    fragments: Vec<Fragment>,
    until_next: usize,
    rng: Rng,
    band: Band,
    hiss: [f32; 2],
    motor_phase: f32,
    clock: f32,
    /// The whir and hiss's level (0 in some tests).
    pub motor_level: f32,
    /// The latest fragments: how long each was (frames), how much faster than normal, and where in the music it began.
    pub made: VecDeque<(usize, f32, f64)>,
}

impl Cue {
    pub fn new(direction: i8, position: f64, length: f64, rate: u32, seed: u32) -> Cue {
        Cue {
            rate: rate.max(1000),
            direction: direction.signum(),
            engaged: true,
            motor: 0.0,
            position: position.clamp(0.0, length.max(0.0)),
            length: length.max(0.0),
            stop: 0.0,
            at_end: false,
            fragments: Vec::new(),
            until_next: 0,
            rng: Rng(seed | 1),
            band: Band::new(rate.max(1000)),
            hiss: [0.0; 2],
            motor_phase: 0.0,
            clock: 0.0,
            motor_level: 1.0,
            made: VecDeque::new(),
        }
    }

    /// The other key: winding the other way, without stopping.
    pub fn engage(&mut self, direction: i8) {
        self.direction = direction.signum();
        self.engaged = true;
        self.at_end = false;
    }

    pub fn release(&mut self) {
        self.engaged = false;
    }

    /// Wound down after its key came up: nothing more to hear.
    pub fn finished(&self) -> bool {
        !self.engaged && self.motor <= 0.0
    }

    /// Plays the next stretch into `out` (stereo, interleaved, replacing what's there), reading the music through
    /// `read`.
    pub fn render(&mut self, out: &mut [f32], read: &mut Reader) {
        let rate = self.rate as f32;
        let up = 1.0 - (-1.0 / (rate * SPIN_UP)).exp();
        let down = 1.0 - (-1.0 / (rate * SPIN_DOWN)).exp();
        for frame in out.as_chunks_mut::<2>().0 {
            self.clock += 1.0 / rate;
            if self.engaged {
                self.motor += (1.0 - self.motor) * up;
            } else {
                self.motor -= self.motor * down;
                if self.motor < 0.002 {
                    self.motor = 0.0;
                }
            }
            let wobble = 1.0 + 0.015 * (std::f32::consts::TAU * 5.3 * self.clock).sin() + 0.008 * (std::f32::consts::TAU * 0.9 * self.clock).sin();
            let speed = self.motor * wobble;
            self.position += f64::from(self.direction) * WIND_SPEED * f64::from(speed) / f64::from(rate);
            let start = if self.direction < 0 { self.stop.clamp(0.0, self.length) } else { 0.0 };
            if self.position <= start || self.position >= self.length {
                self.position = self.position.clamp(start, self.length);
                if self.engaged {
                    self.engaged = false;
                    self.at_end = true;
                }
            }
            if self.until_next == 0 && self.motor > 0.0 {
                self.start_fragment(read, speed);
            }
            self.until_next = self.until_next.saturating_sub(1);
            let mut music = [0.0f32; 2];
            for f in &mut self.fragments {
                if let Some(s) = f.samples.get(f.at) {
                    music[0] += s[0];
                    music[1] += s[1];
                }
                f.at += 1;
            }
            self.fragments.retain(|f| f.at < f.samples.len());
            let music = self.band.run(music);
            let level = CUE_LEVEL * self.motor.sqrt();
            let (whir, hiss) = self.motor_noise(speed);
            frame[0] = music[0] * level + (whir + hiss[0]) * self.motor_level;
            frame[1] = music[1] * level + (whir + hiss[1]) * self.motor_level;
        }
    }

    /// The next fragment: 30 to 70 ms of output from a stretch of the music around the tape's place, three to five
    /// times as long (less as the motor comes up to speed, so the pitch rises with it), backwards for rewind.
    fn start_fragment(&mut self, read: &mut Reader, speed: f32) {
        let rate = self.rate as f32;
        let seconds = SHORTEST + (LONGEST - SHORTEST) * self.rng.unit();
        let frames = (seconds * rate) as usize;
        let fade = ((CROSSFADE + 0.001 * self.rng.signed()) * rate) as usize;
        let cue = (SLOWEST_CUE + (FASTEST_CUE - SLOWEST_CUE) * self.rng.unit()) * (0.2 + 0.8 * speed.clamp(0.0, 1.2));
        let window = ((frames as f32 * cue) as usize).max(1);
        let span = f64::from(window as f32 / rate);
        let start = if self.direction < 0 { (self.position - span).max(0.0) } else { self.position };
        let music = read(start, window);
        self.fragments.push(Fragment { samples: fragment(&music, frames, self.direction < 0, fade), at: 0 });
        self.until_next = frames.saturating_sub(fade).max(1);
        self.made.push_back((frames, cue, start));
        if self.made.len() > 64 {
            self.made.pop_front();
        }
    }

    /// The motor's whir (a low note with its harmonics, rising with its speed; rewind's lower and buzzier than
    /// forward's) and the tape's hiss, both quiet.
    fn motor_noise(&mut self, speed: f32) -> (f32, [f32; 2]) {
        let rate = self.rate as f32;
        let (note, buzz) = if self.direction < 0 { (112.0, 0.5) } else { (138.0, 0.25) };
        self.motor_phase = (self.motor_phase + std::f32::consts::TAU * note * (0.35 + 0.65 * speed) / rate) % (std::f32::consts::TAU * 64.0);
        let p = self.motor_phase;
        let whir = (p.sin() + 0.45 * (2.0 * p).sin() + buzz * (3.0 * p).sin() + buzz * 0.6 * (5.0 * p).sin()) * 0.012 * self.motor;
        let hiss = std::array::from_fn(|c| {
            let white = self.rng.signed();
            // A gentle tilt towards the highs.
            let tilted = white - self.hiss[c] * 0.7;
            self.hiss[c] = white;
            tilted * 0.006 * self.motor
        });
        (whir, hiss)
    }
}

#[cfg(test)]
#[path = "tape_cue_tests.rs"]
mod tests;
