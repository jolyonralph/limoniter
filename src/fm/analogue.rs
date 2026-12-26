//! The analogue synthesizer's note: three oscillators and noise, mixed, through a ladder filter of four stages, and
//! then the envelope of loudness. The rest of a note (the envelopes, slow waves, routes, glide and copies) is `voice`'s,
//! the same as for FM.
//!
//! The ladder is worked out from its circuit's equations with no delay in the loop (as in Vadim Zavalishin's *The Art
//! of VA Filter Design*), so it's in tune when it whistles by itself, and what goes into it is rounded off as it gets
//! loud, which is what stops the whistle growing and makes a full mixer warm.

use super::patch::*;
use super::voice::{chance, share, soft, step_of};
use super::waves::{Table, Waves, sine};
use super::{MOST, TICK};

const TURN: f32 = 1.0 / 4_294_967_296.0;
/// How loud the mixer goes into the ladder: one oscillator is hardly rounded, and three are.
const INTO: f32 = 0.4;
/// And what brings it back.
const OUT: f32 = 2.6;
/// The ladder goes round and round by itself at 4: the last of the resonance is past it.
const ROUND: f32 = 4.4;
/// How far an oscillator wanders at most, in cents, and how many times a second it turns.
const WANDERS: f32 = 14.0;
const TURNS: f32 = 0.6;

/// Where everything is at the end of a tick.
#[derive(Clone, Copy)]
struct At {
    steps: [[f64; COPIES]; OSCS],
    levels: [f32; OSCS],
    pulses: [f32; OSCS],
    noise: f32,
    soft: f32,
    gains: [[f32; 2]; COPIES],
    loud: f32,
    /// The filter: how far each stage goes, how much comes round, and what that's made up by.
    g: f32,
    round: f32,
    gain: f32,
}

#[derive(Clone, Copy)]
pub struct Analogue {
    phases: [[u32; COPIES]; OSCS],
    seed: u32,
    hiss: u32,
    /// The noise's last sample, and what makes it soft.
    noise: f32,
    pink: [f32; 3],
    ladders: [[f32; 4]; 2],
    /// Each copy of the second oscillator as it is now, while it begins again with the first.
    synced: [Option<f32>; COPIES],
    was: Option<At>,
    /// Where it's going, between `mix` and `finish`.
    next: Option<At>,
}

/// What a tick of it needs to be told.
pub struct Now<'a> {
    pub v: &'a [f32],
    pub waves: &'a Waves,
    pub rate: f32,
    pub over: usize,
    pub seconds: f32,
    /// The note's pitch in hertz, and each copy's as a share of that.
    pub played: f64,
    pub detuned: &'a [f64],
    pub gains: [[f32; 2]; COPIES],
    /// How loud: the envelope, and how hard it was struck.
    pub loud: f32,
    pub cutoff: f32,
    pub stereo: bool,
}

impl Analogue {
    pub fn silent() -> Analogue {
        Analogue { phases: [[0; COPIES]; OSCS], seed: 0, hiss: 1, noise: 0.0, pink: [0.0; 3], ladders: [[0.0; 4]; 2], synced: [None; COPIES], was: None, next: None }
    }

    /// At the start of a note: the more they drift, the less the oscillators begin together. All of a copy's begin
    /// somewhere else.
    pub fn start(&mut self, seed: u32, drift: f32) {
        *self = Analogue { seed, hiss: chance(seed ^ 0x51) | 1, ..Analogue::silent() };
        for (i, copies) in self.phases.iter_mut().enumerate() {
            for (c, phase) in copies.iter_mut().enumerate() {
                let own = share(seed ^ (0x700 + i as u32)) * (drift * 2.0).min(1.0);
                let late = if c == 0 { 0.0 } else { share(seed ^ 0x1_0000 << c) };
                *phase = (f64::from((own + late).fract()) * 4_294_967_296.0) as u64 as u32;
            }
        }
    }

    /// How far an oscillator has wandered, from -1 to 1.
    fn wander(&self, which: usize, seconds: f32) -> f32 {
        let at = seconds * TURNS * (1.0 + which as f32 * 0.17) + share(self.seed ^ (0x900 + which as u32));
        let one = |n: u32| share(self.seed ^ n.wrapping_mul(0x9E37).wrapping_add(0xA00 + which as u32 * 131)) * 2.0 - 1.0;
        let (n, p) = (at as u32, at.fract());
        one(n) + (one(n + 1) - one(n)) * p * p * (3.0 - 2.0 * p)
    }

    /// Makes a tick's mix, for the drive and then `finish`.
    pub fn mix(&mut self, now: &Now, left: &mut [f32], right: &mut [f32]) {
        let v = now.v;
        let m = left.len();
        let part = 1.0 / m as f32;
        let fast = f64::from(now.rate) * now.over as f64;
        let mut hertz = [0f64; OSCS];
        let mut to = At {
            steps: [[0.0; COPIES]; OSCS],
            levels: [0.0; OSCS],
            pulses: std::array::from_fn(|i| v[osc(i, O_PULSE)]),
            noise: v[NOISE],
            soft: v[NOISE_SOFT],
            gains: now.gains,
            loud: now.loud,
            g: (std::f32::consts::PI * now.cutoff.clamp(16.0, 20_000.0).min(0.45 * fast as f32) / fast as f32).tan(),
            round: v[RESONANCE] * ROUND,
            // What comes round takes away from the lows, and so from how loud it is: most of that's put back.
            gain: OUT * (1.0 + v[RESONANCE] * ROUND * 0.55),
        };
        for i in 0..OSCS {
            let cents = v[osc(i, O_FINE)] + self.wander(i, now.seconds) * v[DRIFT] * WANDERS;
            hertz[i] = now.played * ((f64::from(v[osc(i, O_SEMITONES)]) + f64::from(cents) / 100.0) / 12.0).exp2();
            // As FM's: what's far above hearing is let fade.
            to.levels[i] = v[osc(i, O_LEVEL)] * ((0.45 - hertz[i] as f32 / (2.0 * now.rate)) * 10.0).clamp(0.0, 1.0);
            for (step, detuned) in to.steps[i].iter_mut().zip(now.detuned) {
                *step = (hertz[i] * detuned / fast).min(0.49);
            }
        }
        let was = self.was.unwrap_or(At { loud: 0.0, ..to });
        left.fill(0.0);
        right.fill(0.0);
        for c in 0..now.detuned.len() {
            let mut mixed = [0f32; MOST];
            let mixed = &mut mixed[..m];
            let first = (self.phases[0][c], step_of(was.steps[0][c], to.steps[0][c]));
            for i in 0..OSCS {
                let step = step_of(was.steps[i][c], to.steps[i][c]);
                let phase = self.phases[i][c];
                if i == 1 && v[SYNC] >= 0.5 {
                    let wave = Naive { shape: Shape::of(v[osc(i, O_WAVE)]), wide: was.pulses[i], by: (to.pulses[i] - was.pulses[i]) * part };
                    let level = (was.levels[i], (to.levels[i] - was.levels[i]) * part);
                    self.phases[i][c] = begin_again(mixed, first, (phase, step), &mut self.synced[c], &wave, level);
                    continue;
                }
                self.phases[i][c] = phase.wrapping_add(step.wrapping_mul(m as u32));
                if was.levels[i] == 0.0 && to.levels[i] == 0.0 {
                    continue;
                }
                let level = (was.levels[i], (to.levels[i] - was.levels[i]) * part);
                let table = |wave| now.waves.table(wave, hertz[i] as f32, 1.5 * now.rate);
                match (Shape::of(v[osc(i, O_WAVE)]), table(Wave::Triangle), table(Wave::Saw)) {
                    (Shape::Triangle, Some(triangle), _) => run(mixed, phase, step, level, |t, _| triangle.at(t)),
                    (Shape::Shark, Some(triangle), Some(saw)) => run(mixed, phase, step, level, |t, _| (triangle.at(t) + saw.at(t)) * 0.5),
                    (Shape::Saw, _, Some(saw)) => run(mixed, phase, step, level, |t, _| saw.at(t)),
                    (Shape::Pulse, _, Some(saw)) => {
                        let (wide, by) = (was.pulses[i], (to.pulses[i] - was.pulses[i]) * part);
                        run(mixed, phase, step, level, |t, n| pulse(saw, t, wide + by * n));
                    }
                    _ => run(mixed, phase, step, level, |t, _| sine(t)),
                }
            }
            for (side, out) in [&mut *left, &mut *right].into_iter().enumerate().take(1 + usize::from(now.stereo)) {
                let (gain, by) = (was.gains[c][side], (to.gains[c][side] - was.gains[c][side]) * part);
                out.iter_mut().zip(&*mixed).enumerate().for_each(|(n, (o, s))| *o += s * (gain + by * n as f32));
            }
        }
        // One new sample of noise for each the speakers have, however fast this is, with lines between: so it's the same
        // in an export. A trace is always there, which is what a circuit begins to whistle from.
        for tick in 0..TICK {
            self.hiss = self.hiss.wrapping_mul(0x9E37_79B1).wrapping_add(0x6D2B_79F5);
            let white = chance(self.hiss) as i32 as f32 / 2_147_483_648.0;
            // Paul Kellet's three filters, for as much in each octave.
            let [a, b, c] = &mut self.pink;
            *a = 0.997_65 * *a + white * 0.099_046;
            *b = 0.963 * *b + white * 0.296_516_4;
            *c = 0.57 * *c + white * 1.052_691_3;
            let pink = (*a + *b + *c + white * 0.1848) * 0.28;
            let along = (tick * now.over) as f32 * part;
            let level = was.noise + (to.noise - was.noise) * along + 1e-6;
            let soft = was.soft + (to.soft - was.soft) * along;
            let next = (white + (pink - white) * soft) * level;
            for n in 0..now.over {
                let s = self.noise + (next - self.noise) * (n as f32 + 1.0) / now.over as f32;
                left[tick * now.over + n] += s;
                if now.stereo {
                    right[tick * now.over + n] += s;
                }
            }
            self.noise = next;
        }
        (self.was, self.next) = (Some(was), Some(to));
    }

    /// The ladder and the loudness, over the mix.
    pub fn finish(&mut self, left: &mut [f32], right: &mut [f32], stereo: bool) {
        let (Some(was), Some(to)) = (self.was, self.next.take()) else { return };
        let part = 1.0 / left.len() as f32;
        for (side, ladder) in [left, right].into_iter().zip(&mut self.ladders).take(1 + usize::from(stereo)) {
            let [mut a, mut b, mut c, mut d] = *ladder;
            for (n, s) in side.iter_mut().enumerate() {
                let t = (n + 1) as f32 * part;
                let g = was.g + (to.g - was.g) * t;
                let round = was.round + (to.round - was.round) * t;
                // One stage gives this much of what goes in, and this much of what it holds.
                let held = 1.0 / (1.0 + g);
                let through = g * held;
                let two = through * through;
                // What will come out of the last because of what they hold, and so what's going in now.
                let from_held = held * (d + through * (c + through * (b + through * a)));
                let mut x = soft((*s * INTO - round * from_held) / (1.0 + round * two * two));
                for stage in [&mut a, &mut b, &mut c, &mut d] {
                    let by = (x - *stage) * through;
                    x = *stage + by;
                    *stage = x + by;
                }
                *s = x * (was.gain + (to.gain - was.gain) * t) * (was.loud + (to.loud - was.loud) * t);
            }
            *ladder = [a, b, c, d];
        }
        if !stereo {
            self.ladders[1] = self.ladders[0];
        }
        self.was = Some(to);
    }
}

/// A pulse as the difference of two saws, which has no more harmonics than they have, and no steady part.
#[inline(always)]
fn pulse(saw: &Table, turns: f32, wide: f32) -> f32 {
    saw.at(turns) - saw.at(turns - wide)
}

#[inline(always)]
fn run(mixed: &mut [f32], phase: u32, step: u32, (level, change): (f32, f32), wave: impl Fn(f32, f32) -> f32) {
    let mut phase = phase;
    for (n, mixed) in mixed.iter_mut().enumerate() {
        let n = n as i32 as f32;
        *mixed += wave(phase as i32 as f32 * TURN, n) * (level + change * n);
        phase = phase.wrapping_add(step);
    }
}

/// A wave worked out as it's drawn, for one that doesn't go round evenly and so can't come from a table.
struct Naive {
    shape: Shape,
    /// A pulse's width, and how it changes by the sample.
    wide: f32,
    by: f32,
}

impl Naive {
    fn at(&self, x: f32, wide: f32) -> f32 {
        let triangle = || if x < 0.25 { 4.0 * x } else if x < 0.75 { 2.0 - 4.0 * x } else { 4.0 * x - 4.0 };
        match self.shape {
            Shape::Triangle => triangle(),
            Shape::Shark => (triangle() + 1.0 - 2.0 * x) * 0.5,
            Shape::Saw => 1.0 - 2.0 * x,
            Shape::Pulse => 2.0 * (f32::from(x < wide) - wide),
            Shape::Sine => sine(x),
        }
    }

    /// Goes on from `x` by so much, adding to `soft` (what's to be added to the sample before, and to the one after)
    /// for each jump on the way. `after` is how long before the next sample it ends, in samples.
    fn go(&self, x: f32, by: f32, wide: f32, step: f32, after: f32, soft: &mut [f32; 2]) -> f32 {
        let end = x + by;
        let mut jump = |place: f32, height: f32| {
            if height != 0.0 && x < place && end >= place {
                rounded(height, after + (end - place) / step, soft);
            }
        };
        jump(1.0, self.at(0.0, wide) - self.at(1.0, wide));
        if self.shape == Shape::Pulse {
            jump(wide, -2.0);
            jump(1.0 + wide, -2.0);
        }
        end.fract()
    }
}

/// A jump, `ago` of a sample before the next one, rounded so that it holds little above what can be heard.
fn rounded(height: f32, ago: f32, soft: &mut [f32; 2]) {
    let ago = ago.clamp(0.0, 1.0);
    soft[0] += height * ago * ago * 0.5;
    soft[1] -= height * (1.0 - ago) * (1.0 - ago) * 0.5;
}

/// An oscillator that begins again each time another comes round ("hard sync"): it keeps the other's pitch, and its own
/// is heard as a tone within it. Gives back where it's got to.
fn begin_again(mixed: &mut [f32], (mut lead, lead_step): (u32, u32), (phase, step): (u32, u32), held: &mut Option<f32>, wave: &Naive, (level, change): (f32, f32)) -> u32 {
    let (mut x, by) = (phase as f32 * TURN, step as f32 * TURN);
    // A phase just under one can come out as one.
    x = x.min(0.999_999_9);
    let mut now = held.unwrap_or_else(|| wave.at(x, wave.wide));
    for (n, mixed) in mixed.iter_mut().enumerate() {
        let wide = wave.wide + wave.by * (n + 1) as f32;
        let mut soft = [0f32; 2];
        let (next, round) = lead.overflowing_add(lead_step);
        lead = next;
        if round && lead_step > 0 {
            // How long ago it was, in samples.
            let ago = (lead as f32 / lead_step as f32).min(1.0);
            let end = wave.go(x, by * (1.0 - ago), wide, by, ago, &mut soft);
            rounded(wave.at(0.0, wide) - wave.at(end, wide), ago, &mut soft);
            x = wave.go(0.0, by * ago, wide, by, 0.0, &mut soft);
        } else {
            x = wave.go(x, by, wide, by, 0.0, &mut soft);
        }
        *mixed += (now + soft[0]) * (level + change * n as f32);
        now = wave.at(x, wide) + soft[1];
    }
    *held = Some(now);
    (f64::from(x) * 4_294_967_296.0) as u32
}

/// A wave as it's drawn, at a place from 0 to 1.
pub fn drawn(shape: Shape, pulse: f32, x: f64) -> f64 {
    let one = |wave| super::waves::drawn(wave, x);
    match shape {
        Shape::Triangle => one(Wave::Triangle),
        Shape::Shark => (one(Wave::Triangle) + one(Wave::Saw)) * 0.5,
        Shape::Saw => one(Wave::Saw),
        Shape::Pulse => if x < f64::from(pulse) { 1.0 } else { -1.0 },
        Shape::Sine => one(Wave::Sine),
    }
}
