//! A song's instruments played live through the sound engine (`engine`): from a MIDI keyboard, with no song playing
//! or over one that is. Each note is the player's own voice (`play::Voice`), with its pitch, loops and envelopes worked
//! out by the same code, so a key sounds as the note it writes will.

use super::play::{RAMP, Voice, tick_samples};
use super::{Format, Loop, Song};
use crate::engine::SLOTS;
use crate::engine::instrument::{Control, Instrument};
use std::sync::Arc;

/// The pads' numbers, as MIDI has notes.
pub const PADS: usize = 128;

/// How loud a touch makes a note of something with this volume (0 to 64): a tracker's volumes go by amplitude, and a
/// key's touch by its square, as in the rest of Limoniter. The softest touch is still heard.
pub fn touch(volume: u8, velocity: u8) -> u8 {
    let hard = f32::from(velocity.min(127)) / 127.0;
    let loud = (f32::from(volume.min(64)) * hard * hard).round() as u8;
    loud.max(u8::from(volume > 0 && velocity > 0))
}

/// What's played by what. The window has one for how things are to be, and another for what the engine has been told.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The instrument the keys play, from 1.
    pub instrument: u8,
    /// The song's note (1 is C-0) that MIDI's note 0 would be.
    pub shift: i16,
    /// The lowest and highest of the song's notes.
    pub range: (u8, u8),
    /// The samples smoothed as they're played, as chosen for modules in the settings.
    pub smooth: bool,
    /// A key let go stops a sound with no envelope to end it, as the note off it writes will.
    pub cuts: bool,
    /// Set for the pads, which each play an instrument (from 1; 0 for none) and one of the song's notes.
    pub pads: Option<Box<[(u8, u8); PADS]>>,
    /// Each sample's volume, as the song has them in order.
    pub volumes: Vec<u8>,
}

const INSTRUMENT: u16 = 0;
const SHIFT: u16 = 1;
const SMOOTH: u16 = 2;
const CUTS: u16 = 3;
const PAD: u16 = 128;
const VOLUME: u16 = 1024;

impl Plan {
    /// The song's note a key plays, if it's one the song can have.
    pub fn note(&self, key: u8) -> Option<u8> {
        let note = i16::from(key) + self.shift;
        (i16::from(self.range.0)..=i16::from(self.range.1)).contains(&note).then_some(note as u8)
    }

    /// The changes that make what the engine was told into this, to be sent one by one.
    pub fn changes(&self, told: &Plan) -> Vec<Control> {
        let mut changes = Vec::new();
        let mut say = |different: bool, which: u16, value: f32| {
            if different {
                changes.push(Control::Setting(which, value));
            }
        };
        say(self.instrument != told.instrument, INSTRUMENT, self.instrument.into());
        say(self.shift != told.shift, SHIFT, self.shift.into());
        say(self.smooth != told.smooth, SMOOTH, u8::from(self.smooth).into());
        say(self.cuts != told.cuts, CUTS, u8::from(self.cuts).into());
        if let (Some(pads), Some(old)) = (&self.pads, &told.pads) {
            for (i, (now, was)) in pads.iter().zip(old.iter()).enumerate() {
                say(now != was, PAD + i as u16, (u16::from(now.0) << 8 | u16::from(now.1)).into());
            }
        }
        for (i, (now, was)) in self.volumes.iter().zip(&told.volumes).enumerate() {
            say(now != was, VOLUME + i as u16, (*now).into());
        }
        changes
    }

    /// One of those changes, in the sound thread.
    pub fn obey(&mut self, control: Control) {
        let Control::Setting(which, value) = control else { return };
        // Each was a whole number well within what these hold.
        match which {
            INSTRUMENT => self.instrument = value as u8,
            SHIFT => self.shift = value as i16,
            SMOOTH => self.smooth = value >= 0.5,
            CUTS => self.cuts = value >= 0.5,
            PAD..VOLUME => {
                if let Some(pad) = self.pads.as_mut().and_then(|pads| pads.get_mut(usize::from(which - PAD))) {
                    *pad = ((value as u16 >> 8) as u8, (value as u16 & 255) as u8);
                }
            }
            _ => {
                if let Some(volume) = self.volumes.get_mut(usize::from(which - VOLUME)) {
                    *volume = value as u8;
                }
            }
        }
    }
}

#[derive(Clone, Default)]
struct Note {
    voice: Voice,
    velocity: u8,
    /// Its speed before the bend wheel.
    rate: f64,
    /// Samples left of this tick of the song's.
    left_in_tick: usize,
}

/// How long a sound with no end of its own takes to go when its key's let go, in seconds.
const STOP: f64 = 0.005;
/// How much of a note is left after each tick, when its envelope has run out and it would otherwise sound for ever.
const RUN_OUT: f32 = 0.8;

pub struct Sounder {
    song: Arc<Song>,
    plan: Plan,
    rate: f64,
    bend: f64,
    notes: Vec<Note>,
}

impl Sounder {
    pub fn new(song: Arc<Song>, mut plan: Plan) -> Sounder {
        plan.volumes.resize(song.samples.len(), 0);
        Sounder { song, plan, rate: 48_000.0, bend: 1.0, notes: vec![Note::default(); SLOTS] }
    }
}

impl Instrument for Sounder {
    fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        let song = &*self.song;
        self.notes[place] = Note::default();
        let (instrument, note) = match &self.plan.pads {
            Some(pads) => {
                let (instrument, note) = pads[usize::from(key) % PADS];
                (instrument, (note > 0).then_some(note))
            }
            None => (self.plan.instrument, self.plan.note(key)),
        };
        let Some(note) = note else { return };
        let instrument = usize::from(instrument);
        let (Some(sample), played) = song.resolve(instrument, note) else { return };
        let Some(data) = song.samples.get(sample).filter(|s| !s.data.is_empty()) else { return };
        let made_with = instrument.checked_sub(1).filter(|_| !song.instruments.is_empty());
        // A module's own tracks are to the left and the right; a key belongs to none of them, so it's in the middle.
        let pan = data.pan.or(made_with.and_then(|i| song.instruments.get(i)).and_then(|i| i.pan)).unwrap_or(128);
        let rate = song.period_rate(song.note_period(played, sample, None), sample);
        let voice = Voice { sample, instrument: made_with, on: true, fade: 1.0, pan: f32::from(pan) / 255.0, ..Voice::default() };
        self.notes[place] = Note { voice, velocity, rate, left_in_tick: 0 };
    }

    fn release(&mut self, place: usize) {
        let song = &*self.song;
        let voice = &mut self.notes[place].voice;
        let envelope = voice.instrument.and_then(|i| song.instruments.get(i)).is_some_and(|i| i.volume.on);
        if envelope {
            (voice.released, voice.fading) = (true, true);
            return;
        }
        // With no envelope, a note off silences it. A drum or a plucked string that ends by itself is left to, unless
        // the note off is to be written too: an Amiga song has none.
        let goes_on = song.samples.get(voice.sample).is_some_and(|s| s.loop_kind != Loop::None || s.sustain.is_some());
        if goes_on || self.plan.cuts && song.format != Format::Mod {
            voice.vanishing = true;
            (voice.target_left, voice.target_right) = (0.0, 0.0);
            voice.ramp = ((self.rate * STOP) as usize).max(RAMP);
        }
    }

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        let song = &*self.song;
        let gain = song.gain();
        let Note { voice, velocity, rate, left_in_tick } = &mut self.notes[place];
        let Some(sample) = song.samples.get(voice.sample) else { return false };
        let mut done = 0;
        while voice.on && done < left.len() {
            if *left_in_tick == 0 {
                voice.rate = *rate * self.bend;
                if !voice.vanishing {
                    let volume = self.plan.volumes.get(voice.sample).copied().unwrap_or(0);
                    voice.volume = f32::from(touch(volume, *velocity)) / 64.0 * f32::from(sample.global_volume) / 64.0;
                    if voice.released && let Some(instrument) = voice.instrument.and_then(|i| song.instruments.get(i)) {
                        // FastTracker 2 would let a note with nothing to end it go on for ever.
                        let over = instrument.volume.ended(voice.volume_tick, true);
                        if over && instrument.volume.value(voice.volume_tick) <= 0.0 {
                            voice.vanishing = true;
                        } else if over && instrument.fadeout <= 0.0 {
                            voice.fade *= RUN_OUT;
                            voice.vanishing = voice.fade < 0.001;
                        }
                    }
                    voice.tick(song, 1.0);
                }
                *left_in_tick = tick_samples(self.rate, song.tempo.into());
            }
            let n = (*left_in_tick).min(left.len() - done);
            let (l, r) = (&mut left[done..done + n], &mut right[done..done + n]);
            voice.mix(sample, self.rate, self.plan.smooth, n, |i, value, level_left, level_right| {
                l[i] += value * level_left * gain;
                r[i] += value * level_right * gain;
            });
            *left_in_tick -= n;
            done += n;
        }
        voice.on
    }

    fn level(&self, place: usize) -> f32 {
        let voice = &self.notes[place].voice;
        if voice.on { voice.left.abs().max(voice.right.abs()) } else { 0.0 }
    }

    fn control(&mut self, control: Control) {
        match control {
            Control::Setting(..) => self.plan.obey(control),
            // Two semitones either way, MIDI's usual range.
            Control::Bend(by) => self.bend = (f64::from(by) / 8192.0 * 2.0 / 12.0).exp2(),
            _ => {}
        }
    }

    fn reset_controls(&mut self) {
        self.bend = 1.0;
    }
}

impl super::doc::Module {
    /// The song's instruments with nothing written in its patterns, to be played live.
    pub fn sounds(&self) -> Result<Song, String> {
        let bare = super::doc::Module { patterns: vec![super::doc::Pattern::new(64, self.channels())], order: vec![0; self.order.len()], length: 1, ..self.clone_with_samples() };
        bare.to_song()
    }

    /// Each sample's volume, in the order the song to play has them.
    pub fn volumes(&self) -> Vec<u8> {
        if self.target.is_amiga() { self.slots.iter().map(|s| s.volume.min(64)).collect() } else { self.instruments.iter().flat_map(|i| &i.samples).map(|s| s.volume.min(64)).collect() }
    }
}

#[cfg(test)]
#[path = "sounder_tests.rs"]
mod tests;
