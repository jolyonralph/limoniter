//! The buses: from the music's mix and each strip's sound before its fader, every logical output.
//!
//! - Master is the mix at the master level; Booth the same mix at a level of its own.
//! - Record is the mix itself, taken before any monitoring is added and before the master level, so what's recorded
//!   is the public mix and nothing else.
//! - Each deck feed is that deck's own sound before its fader, for an external mixer.
//! - Headphones is the sound of the strips cued (taken before their faders, so a deck with its fader closed is still
//!   heard there) blended with Master as the DJ chooses, at the headphones' own volume; or, with split cue, the cue in
//!   the left ear and Master in the right, each in mono.
//!
//! Every level moves to a new value in a short ramp (ten milliseconds), so a button pressed mid-song never clicks.
//! Nothing here allocates: the engine gives it buffers made once.

use super::{Block, Controls, Frame, Output, Strip};
use std::sync::atomic::Ordering;

/// How long a level takes to reach a new one.
pub const RAMP_SECONDS: f32 = 0.01;
/// A test tone: A at 440 Hz, 18 dB under full scale, so it's clear without being loud.
pub const TONE_HZ: f32 = 440.0;
pub const TONE_LEVEL: f32 = 0.125;

/// A level that moves to its target a step a frame.
#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    pub now: f32,
    target: f32,
    step: f32,
}

impl Ramp {
    pub fn new(value: f32, rate: u32) -> Ramp {
        Ramp { now: value, target: value, step: 1.0 / (RAMP_SECONDS * rate.max(1) as f32) }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    /// The level for the next frame.
    pub fn next(&mut self) -> f32 {
        if self.now < self.target {
            self.now = (self.now + self.step).min(self.target);
        } else if self.now > self.target {
            self.now = (self.now - self.step).max(self.target);
        }
        self.now
    }
}

pub struct BusMixer {
    rate: u32,
    master: Ramp,
    booth: Ramp,
    headphones: Ramp,
    blend: Ramp,
    split: Ramp,
    cue: [Ramp; Strip::COUNT],
    /// Each output's test tone coming and going, and where its sine is.
    tone: [Ramp; 10],
    phase: f32,
}

impl BusMixer {
    pub fn new(rate: u32) -> BusMixer {
        let r = |v| Ramp::new(v, rate);
        BusMixer { rate, master: r(1.0), booth: r(1.0), headphones: r(0.8), blend: r(0.0), split: r(0.0), cue: std::array::from_fn(|_| r(0.0)), tone: std::array::from_fn(|_| r(0.0)), phase: 0.0 }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Takes up what the controls say now; the levels move there over the next block's frames.
    fn follow(&mut self, controls: &Controls) {
        self.master.set(controls.master());
        self.booth.set(controls.booth());
        self.headphones.set(controls.headphones());
        self.blend.set(controls.blend());
        self.split.set(if controls.split.load(Ordering::Relaxed) { 1.0 } else { 0.0 });
        for s in Strip::ALL {
            self.cue[s.index()].set(if controls.cued(s) { 1.0 } else { 0.0 });
        }
        let tones = controls.tones.load(Ordering::Relaxed);
        for o in Output::ALL {
            self.tone[o.index()].set(if tones & (1 << o.index()) != 0 { 1.0 } else { 0.0 });
        }
    }

    /// Makes every output's `block.frames` frames into `outputs` (one buffer per output, in [`Output::ALL`]'s order,
    /// each with room for the block).
    pub fn process(&mut self, block: &Block, controls: &Controls, outputs: &mut [Vec<Frame>; 10]) {
        self.follow(controls);
        let tone_step = TONE_HZ / self.rate.max(1) as f32 * std::f32::consts::TAU;
        for i in 0..block.frames {
            let mix = block.mix[i];
            let master = self.master.next();
            let booth = self.booth.next();
            let mut cue = [0.0f32; 2];
            for s in Strip::ALL {
                let g = self.cue[s.index()].next();
                if g > 0.0 {
                    let f = block.strips[s.index()][i];
                    cue[0] += f[0] * g;
                    cue[1] += f[1] * g;
                }
            }
            let (volume, blend, split) = (self.headphones.next(), self.blend.next(), self.split.next());
            let blended = [cue[0] * (1.0 - blend) + mix[0] * blend, cue[1] * (1.0 - blend) + mix[1] * blend];
            let split_pair = [(cue[0] + cue[1]) * 0.5, (mix[0] + mix[1]) * 0.5];
            let phones = [(blended[0] * (1.0 - split) + split_pair[0] * split) * volume, (blended[1] * (1.0 - split) + split_pair[1] * split) * volume];
            let deck = |s: Strip| block.strips[s.index()][i];
            let made: [Frame; 10] = [
                [mix[0] * master, mix[1] * master],
                phones,
                [mix[0] * booth, mix[1] * booth],
                deck(Strip::DeckA),
                deck(Strip::DeckB),
                deck(Strip::DeckC),
                deck(Strip::DeckD),
                mix,
                [0.0; 2],
                [0.0; 2],
            ];
            let sine = self.phase.sin() * TONE_LEVEL;
            self.phase = (self.phase + tone_step) % std::f32::consts::TAU;
            for (k, frame) in made.iter().enumerate() {
                let t = self.tone[k].next() * sine;
                outputs[k][i] = [frame[0] + t, frame[1] + t];
            }
        }
    }
}
