//! A chip song's instruments played live through the sound engine: the same replayer and chip as the song has, with a
//! track of its own for each note held. A chip has only so many, so one note more takes the oldest's.

use super::replay::{Replayer, Write};
use super::{Cell, ChipSong, Family, MAX_NOTE, TableKind};
use crate::chips::SoundChip;
use crate::engine::instrument::{Control, Instrument};
use crate::engine::{MAX_BLOCK, SLOTS};
use crate::tracker::sounder::Plan;

/// Register writes a frame can make: every one of three AYs' registers.
const WRITES: usize = 64;

/// A track's volume for a touch, as a cell holds it: 1 to 16. The chips' own steps of volume go by the ear, so this
/// goes evenly over them.
pub fn touch(velocity: u8) -> u8 {
    (f32::from(velocity.clamp(1, 127)) / 127.0 * 15.0).round().max(1.0) as u8 + 1
}

impl super::Machine {
    /// The tracks that can play a tune: the SN76489's last is noise.
    pub fn tuned_tracks(self) -> usize {
        if self.family() == Family::Sn { self.tracks() - 1 } else { self.tracks() }
    }
}

pub struct Sounder {
    replayer: Replayer,
    chip: Box<dyn SoundChip>,
    plan: Plan,
    tuned: usize,
    rate: u32,
    carry: f64,
    left_in_frame: usize,
    writes: Vec<Write>,
    both: Vec<f32>,
    /// The place of the note on each track, and when it began.
    on: Vec<Option<(usize, u64)>>,
    begun: u64,
    places: Vec<Option<usize>>,
    /// Samples left of the chip dying away once nothing's on.
    tail: usize,
}

impl Sounder {
    pub fn new(song: &ChipSong, plan: Plan) -> Sounder {
        Sounder {
            replayer: Replayer::new(song),
            chip: song.machine.make_chip(),
            plan,
            tuned: song.machine.tuned_tracks(),
            rate: 48_000,
            carry: 0.0,
            left_in_frame: 0,
            writes: Vec::with_capacity(WRITES),
            both: vec![0.0; MAX_BLOCK * 2],
            on: vec![None; song.tracks()],
            begun: 0,
            places: vec![None; SLOTS],
            tail: 0,
        }
    }

    fn off(&mut self, place: usize) {
        if let Some(track) = self.places[place].take()
            && self.on[track].is_some_and(|(p, _)| p == place)
        {
            self.on[track] = None;
            self.replayer.live_off(track);
        }
    }
}

impl Instrument for Sounder {
    fn set_rate(&mut self, rate: f64) {
        self.rate = rate as u32;
        // The chip makes itself ready for the rate the first time it's asked for sound: that's now, not in the sound
        // thread.
        self.chip.render(&mut [0.0; 2], self.rate);
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        self.off(place);
        let (instrument, note) = match &self.plan.pads {
            Some(pads) => pads[usize::from(key) % pads.len()],
            None => (self.plan.instrument, self.plan.note(key).unwrap_or(0)),
        };
        if instrument == 0 || !(1..=MAX_NOTE).contains(&note) {
            return;
        }
        let noise = self.tuned < self.on.len() && self.replayer.song.instrument(instrument).is_some_and(|i| !i.table(TableKind::Wave).values.is_empty());
        let (first, tracks) = if noise { (self.tuned, &self.on[self.tuned..]) } else { (0, &self.on[..self.tuned]) };
        let track = first + tracks.iter().position(Option::is_none).or_else(|| (0..tracks.len()).min_by_key(|t| tracks[*t].map_or(0, |(_, begun)| begun))).unwrap_or(0);
        if let Some((old, _)) = self.on[track].take() {
            self.places[old] = None;
        }
        self.begun += 1;
        self.on[track] = Some((place, self.begun));
        self.places[place] = Some(track);
        // The note begins now, not when the next of the machine's frames would have come, up to a fiftieth of a second
        // away.
        self.left_in_frame = 0;
        self.replayer.live_note(track, Cell { note, instrument, volume: touch(velocity), ..Cell::default() });
    }

    fn release(&mut self, place: usize) {
        self.off(place);
    }

    fn stop(&mut self, place: usize) {
        self.off(place);
    }

    /// The chip makes all its notes together, so that's done in `echo`: this only says whether the note's still on.
    fn render(&mut self, place: usize, _left: &mut [f32], _right: &mut [f32]) -> bool {
        self.places[place].is_some()
    }

    fn echo(&mut self, _from: (&[f32], &[f32]), left: &mut [f32], right: &mut [f32]) -> bool {
        if self.on.iter().any(Option::is_some) {
            // Long enough for a chip's output to settle back to nothing.
            self.tail = self.rate as usize / 2;
        } else if self.tail == 0 {
            return false;
        }
        let mut done = 0;
        while done < left.len() {
            if self.left_in_frame == 0 {
                self.writes.clear();
                self.replayer.live_frame(&mut self.writes);
                for (register, value) in self.writes.drain(..) {
                    self.chip.write(register, value);
                }
                self.carry += f64::from(self.rate) / f64::from(self.replayer.hz());
                self.left_in_frame = (self.carry.floor() as usize).max(1);
                self.carry = self.carry.fract();
            }
            let n = self.left_in_frame.min(left.len() - done).min(MAX_BLOCK);
            let both = &mut self.both[..n * 2];
            both.fill(0.0);
            self.chip.render(both, self.rate);
            for (i, [l, r]) in both.as_chunks::<2>().0.iter().enumerate() {
                left[done + i] += l * super::export::OUTPUT_GAIN;
                right[done + i] += r * super::export::OUTPUT_GAIN;
            }
            self.left_in_frame -= n;
            done += n;
        }
        self.tail = self.tail.saturating_sub(left.len());
        self.tail > 0
    }

    fn hush(&mut self) {
        (0..self.on.len()).for_each(|track| self.replayer.live_off(track));
        self.on.fill(None);
        self.places.fill(None);
    }

    fn level(&self, place: usize) -> f32 {
        self.places[place].map_or(0.0, |track| f32::from(self.replayer.live_level(track)) / 15.0)
    }

    fn control(&mut self, control: Control) {
        if let Control::Setting(..) = control {
            self.plan.obey(control);
        }
    }
}

#[cfg(test)]
#[path = "sounder_tests.rs"]
mod tests;
