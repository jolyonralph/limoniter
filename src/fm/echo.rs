//! The synthesizer's own echo, one for all its notes.

use super::patch::*;
use super::simple;

/// The longest there is, in seconds, and a little more for reading between samples.
const LONGEST: f64 = 2.0;
/// Quieter than this (100 dB down) it's done.
const SILENT: f32 = 1e-5;

pub struct Echo {
    lines: [Vec<f32>; 2],
    at: usize,
    rate: f32,
    /// Each on its way to what's set. The time goes slowly, so it's heard as a tape changing speed and not as clicks.
    mix: f32,
    again: f32,
    time: f32,
    dull: [f32; 2],
    /// Samples since anything could be heard.
    quiet: usize,
    /// How much is let through, less and less once it's told to stop.
    open: f32,
    hushed: bool,
    speed: f32,
    time_speed: f32,
}

impl Echo {
    pub fn new(rate: f64) -> Echo {
        let length = (LONGEST * rate) as usize + 8;
        let speed = |seconds: f64| (1.0 - (-1.0 / (seconds * rate)).exp()) as f32;
        Echo {
            lines: [vec![0.0; length], vec![0.0; length]],
            at: 0,
            rate: rate as f32,
            mix: 0.0,
            again: 0.0,
            time: 0.0,
            dull: [0.0; 2],
            quiet: usize::MAX,
            open: 1.0,
            hushed: false,
            speed: speed(0.01),
            time_speed: speed(0.15),
        }
    }

    /// Everything there is to be gone, at once but without a click.
    pub fn hush(&mut self) {
        self.hushed = self.quiet <= self.lines[0].len();
    }

    /// Adds the echoes of the notes' sound to two silent buffers. False once the last has died away.
    pub fn run(&mut self, v: &[f32], from: (&[f32], &[f32]), left: &mut [f32], right: &mut [f32]) -> bool {
        let mix = simple::echo(v[ECHO], v[SPACE]);
        let length = self.lines[0].len();
        let time = (v[ECHO_TIME] * self.rate).clamp(2.0, (length - 4) as f32);
        let done = self.quiet > length;
        if done {
            // Nothing's there to hear a change in.
            (self.mix, self.again, self.time) = (mix, v[ECHO_AGAIN], time);
            if mix == 0.0 {
                return false;
            }
        }
        let tone = 1.0 - (-std::f32::consts::TAU * v[ECHO_TONE] / self.rate).exp();
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            self.mix += (mix - self.mix) * self.speed;
            self.again += (v[ECHO_AGAIN] - self.again) * self.speed;
            self.time += (time - self.time) * self.time_speed;
            let (whole, part) = (self.time as usize, self.time.fract());
            let mut loudest = 0f32;
            for (side, (into, out)) in [(from.0[i], l), (from.1[i], r)].into_iter().enumerate() {
                let line = &mut self.lines[side];
                let ago = |n: usize| line[(self.at + length - n) % length];
                let (a, b) = (ago(whole), ago(whole + 1));
                self.dull[side] += (a + (b - a) * part - self.dull[side]) * tone;
                let heard = self.dull[side];
                // What goes in is what's to be heard, so turning it up doesn't bring back what was played before.
                let put = into.clamp(-16.0, 16.0) * self.mix + heard * self.again;
                line[self.at] = if put.abs() < 1e-12 { 0.0 } else { put };
                *out += heard * self.open;
                loudest = loudest.max(put.abs()).max(heard.abs());
            }
            self.at = (self.at + 1) % length;
            if self.hushed {
                self.open -= self.speed;
                if self.open <= 0.0 {
                    self.lines.iter_mut().for_each(|line| line.fill(0.0));
                    (self.dull, self.open, self.hushed) = ([0.0; 2], 1.0, false);
                }
            }
            self.quiet = if loudest > SILENT { 0 } else { self.quiet.saturating_add(1) };
        }
        self.quiet <= length
    }
}
