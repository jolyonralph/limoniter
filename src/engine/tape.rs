//! What the engine made in the last half minute, kept for the synthesizer to make samples of. The sound thread writes it
//! as it goes: it waits for nobody and allocates nothing. The window reads it, and has to keep up.
//!
//! What's kept isn't what went to the speakers, but each of the first two parts (the synthesizer's keys, and the drums)
//! by itself, with its own chorus and reverb, at the level it was made: how loud a tab is turned, or where it's panned, is
//! no part of the sound, and neither's the limiter at the end.

use super::effects::{Effects, Sends};
use super::MAX_BLOCK;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// The parts kept, each with two sides.
pub const PARTS: usize = 2;
/// How long is kept, in seconds, with a little over for what's being written as it's read.
pub const HELD: u32 = 30;
const ROOM: u32 = HELD + 1;
/// Silence longer than this, in seconds, isn't kept, so that what was played isn't pushed out by nobody playing.
const QUIET: u32 = 2;
/// How many notes are kept.
const NOTES: usize = 1024;
const SOUNDING: u64 = u64::MAX;

/// A key or a drum that went down or was let go of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noted {
    /// The first sample with it in.
    pub at: u64,
    pub part: u8,
    pub key: u8,
    pub on: bool,
}

pub struct Tape {
    pub rate: u32,
    /// Both sides of one part, and then of the other, round and round.
    sides: [Box<[AtomicU32]>; PARTS * 2],
    /// How many samples have ever been written.
    written: AtomicU64,
    /// Where it fell silent, or `SOUNDING`.
    quiet: AtomicU64,
    /// Every silence is wanted, as it's being recorded.
    all: AtomicBool,
    notes: Box<[AtomicU64]>,
    noted: AtomicU64,
}

impl Tape {
    pub fn new(rate: u32) -> Tape {
        let side = || (0..rate as usize * ROOM as usize).map(|_| AtomicU32::new(0)).collect();
        Tape { rate, sides: std::array::from_fn(|_| side()), written: AtomicU64::new(0), quiet: AtomicU64::new(0), all: AtomicBool::new(false), notes: (0..NOTES).map(|_| AtomicU64::new(0)).collect(), noted: AtomicU64::new(0) }
    }

    /// Whether silences are to be kept however long they are.
    pub fn keep_all(&self, on: bool) {
        self.all.store(on, Ordering::Relaxed);
    }

    /// How many samples have ever been written.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::Acquire)
    }

    /// The oldest sample that's still there for certain.
    pub fn oldest(&self) -> u64 {
        self.written().saturating_sub(u64::from(self.rate) * u64::from(HELD))
    }

    /// Where it fell silent, if nothing's sounding.
    pub fn quiet_from(&self) -> Option<u64> {
        Some(self.quiet.load(Ordering::Acquire)).filter(|at| *at != SOUNDING)
    }

    /// Adds the samples from one to another to the four given. False if they'd been written over by the time they were
    /// read.
    pub fn read(&self, from: u64, to: u64, sides: &mut [Vec<f32>; PARTS * 2]) -> bool {
        for (side, out) in self.sides.iter().zip(sides) {
            let room = side.len() as u64;
            out.extend((from..to).map(|i| f32::from_bits(side[(i % room) as usize].load(Ordering::Relaxed))));
        }
        self.written() + MAX_BLOCK as u64 <= from + self.sides[0].len() as u64
    }

    /// How many notes there have been.
    pub fn noted(&self) -> u64 {
        self.noted.load(Ordering::Acquire)
    }

    /// The notes after the first so many.
    pub fn notes(&self, after: u64) -> Vec<Noted> {
        let now = self.noted();
        (after.max(now.saturating_sub(NOTES as u64 - 64))..now)
            .map(|i| {
                let word = self.notes[i as usize % NOTES].load(Ordering::Relaxed);
                Noted { at: word >> 9, part: (word >> 7 & 1) as u8, key: (word & 127) as u8, on: word >> 8 & 1 == 1 }
            })
            .collect()
    }

    fn note(&self, noted: Noted) {
        let n = self.noted.load(Ordering::Relaxed);
        self.notes[n as usize % NOTES].store(noted.at << 9 | u64::from(noted.on) << 8 | u64::from(noted.part) << 7 | u64::from(noted.key & 127), Ordering::Relaxed);
        self.noted.store(n + 1, Ordering::Release);
    }

    fn write(&self, at: u64, parts: &[Kept; PARTS], n: usize) {
        let mut sides = self.sides.iter();
        for part in parts {
            for (from, to) in [&part.left, &part.right].into_iter().zip(&mut sides) {
                let first = (at % to.len() as u64) as usize;
                let (after, before) = (&to[first..], &to[..first]);
                for (s, to) in from[..n].iter().zip(after.iter().chain(before)) {
                    to.store(s.to_bits(), Ordering::Relaxed);
                }
            }
        }
        self.written.store(at + n as u64, Ordering::Release);
    }
}

/// One part as it's being made.
struct Kept {
    sends: Sends,
    effects: Effects,
    left: Vec<f32>,
    right: Vec<f32>,
}

/// The engine's end of it.
pub struct Taper {
    tape: Arc<Tape>,
    parts: [Kept; PARTS],
    at: u64,
    silent_for: u64,
}

impl Taper {
    /// Goes on from where the tape is, if another engine has written to it. Only one may be at a time.
    pub fn new(tape: Arc<Tape>) -> Taper {
        let kept = || Kept { sends: Sends::new(), effects: Effects::new(tape.rate.into()), left: vec![0.0; MAX_BLOCK], right: vec![0.0; MAX_BLOCK] };
        Taper { parts: std::array::from_fn(|_| kept()), at: tape.written(), silent_for: 0, tape }
    }

    /// A note that begins, or is let go of, with the next sample to be made.
    pub(super) fn note(&self, part: u8, key: u8, on: bool) {
        if usize::from(part) < PARTS {
            self.tape.note(Noted { at: self.at, part, key, on });
        }
    }

    /// What's kept stops as what's heard does.
    pub(super) fn hush(&mut self) {
        self.parts.iter_mut().for_each(|part| part.effects.hush());
    }

    pub(super) fn begin(&mut self, n: usize) {
        for part in &mut self.parts {
            part.left[..n].fill(0.0);
            part.right[..n].fill(0.0);
            part.sends.clear(n);
        }
    }

    /// What a part made, before its level and pan.
    pub(super) fn add(&mut self, part: usize, sound: (&[f32], &[f32]), sends: &Sends) {
        let n = sound.0.len();
        let Some(kept) = self.parts.get_mut(part) else { return };
        kept.left[..n].copy_from_slice(sound.0);
        kept.right[..n].copy_from_slice(sound.1);
        if sends.used {
            kept.sends.reverb[..n].copy_from_slice(&sends.reverb[..n]);
            kept.sends.chorus[..n].copy_from_slice(&sends.chorus[..n]);
            kept.sends.used = true;
        }
    }

    /// `sounding` is whether there are notes, or their echoes, still to be heard.
    pub(super) fn end(&mut self, n: usize, sounding: bool) {
        for part in &mut self.parts {
            part.effects.run(&part.sends, &mut part.left[..n], &mut part.right[..n]);
        }
        let tape = &*self.tape;
        let sounding = sounding || self.parts.iter().any(|p| p.effects.sounding());
        if sounding {
            self.silent_for = 0;
        } else {
            self.silent_for += n as u64;
            if self.silent_for > u64::from(QUIET * tape.rate) && !tape.all.load(Ordering::Relaxed) {
                return;
            }
        }
        // Said before the samples are, so whoever sees them all knows whether they're the last.
        if sounding {
            tape.quiet.store(SOUNDING, Ordering::Release);
        } else if tape.quiet.load(Ordering::Relaxed) == SOUNDING {
            tape.quiet.store(self.at + n as u64, Ordering::Release);
        }
        tape.write(self.at, &self.parts, n);
        self.at += n as u64;
    }
}

#[cfg(test)]
#[path = "tape_tests.rs"]
mod tests;
