//! Limoniter's FM synthesizer: six operators, each a wave that can push any other's along, and itself. `patch` is a
//! whole sound as numbers; `sounds` has the ready-made ones; this is the instrument of the sound engine that plays them.
//!
//! The operators run at twice the speakers' rate while it's played live and four times for an export, since what they
//! make goes far above what can be heard and would fold back as noise.
//!
//! It runs in the sound thread, so everything is made beforehand. A setting is changed with the order `patch::change`
//! makes, and every note that's sounding moves to it smoothly.

mod down;
mod echo;
pub mod envelope;
pub mod order;
pub mod patch;
mod simple;
pub mod sounds;
mod voice;
pub mod waves;

#[cfg(test)]
mod tests;

use crate::engine::SLOTS;
use crate::engine::effects::Sends;
use crate::engine::instrument::{Control, Instrument};
use echo::Echo;
use patch::{COUNT, GLIDE, Kind, LEGATO, Order, Patch, SETTINGS};
use std::sync::Arc;
use voice::{Desk, Shared, Voice};

/// How many samples a note goes between working things out, at the speakers' rate, and the most at the operators'.
const TICK: usize = 32;
const MOST: usize = TICK * 4;
/// The copies of notes there may be in all. As it fills, a new note has fewer copies, but always one.
const STACKS: usize = 192;

// The controllers, kept after the settings and moved as smoothly.
const WHEEL: usize = COUNT;
const PRESSED: usize = COUNT + 1;
const BENT: usize = COUNT + 2;
const LOUDNESS: usize = COUNT + 3;
const EXPRESSION: usize = COUNT + 4;
const PANNED: usize = COUNT + 5;
const SENT_REVERB: usize = COUNT + 6;
const SENT_CHORUS: usize = COUNT + 7;
const TOTAL: usize = COUNT + 8;

/// How many times the speakers' rate the operators run at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Only to measure what the others save us from.
    #[cfg(test)]
    Once,
    Live,
    /// For a file, where time doesn't matter.
    #[allow(dead_code)] // Until a song can have this instrument.
    Export,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Key {
    #[default]
    Up,
    Down,
    /// The key's up, and a pedal holds the note.
    Pedal,
}

#[derive(Clone, Copy, Debug, Default)]
struct Note {
    key: Key,
    /// The middle pedal has it.
    caught: bool,
}

pub struct Fm {
    sounds: Arc<[Patch]>,
    voices: Vec<Voice>,
    notes: Vec<Note>,
    shared: Box<Shared>,
    desk: Desk,
    echo: Echo,
    key_pressure: [f32; 128],
    pedal: bool,
    middle_pedal: bool,
    /// The numbered parameter that's being set, by controllers 101 and 100.
    parameter: (u8, u8),
    /// Counts the notes, so that what's left to chance is the same each time a song is played.
    started: u32,
    last: Option<usize>,
}

const NO_PARAMETER: (u8, u8) = (127, 127);

impl Fm {
    /// Plays the first of these until told otherwise (`patch::choose`).
    pub fn new(sounds: Arc<[Patch]>, quality: Quality) -> Fm {
        let mut wanted = [0.0; TOTAL];
        wanted[..COUNT].copy_from_slice(sounds.first().unwrap_or(&Patch::default()).values());
        (wanted[LOUDNESS], wanted[EXPRESSION]) = (1.0, 1.0);
        let over = match quality {
            #[cfg(test)]
            Quality::Once => 1,
            Quality::Live => 2,
            Quality::Export => 4,
        };
        let steps = (0..COUNT).filter(|i| SETTINGS[*i].kind == Kind::Step).collect();
        let shared = Box::new(Shared { waves: waves::waves(), weights: down::ready(), rate: 48_000.0, over, wanted, steps, ease: [0.0; TOTAL] });
        let mut fm = Fm {
            sounds,
            voices: vec![Voice::silent(); SLOTS],
            notes: vec![Note::default(); SLOTS],
            shared,
            desk: Desk::new(),
            echo: Echo::new(48_000.0),
            key_pressure: [0.0; 128],
            pedal: false,
            middle_pedal: false,
            parameter: NO_PARAMETER,
            started: 0,
            last: None,
        };
        fm.set_rate(48_000.0);
        fm
    }

    /// Something's been changed that every note is to hear.
    fn moved(&mut self) {
        self.voices.iter_mut().for_each(|v| v.settled = false);
    }

    fn want(&mut self, place: usize, value: f32) {
        self.shared.wanted[place] = value;
        self.moved();
    }

    fn let_go(&mut self, place: usize) {
        self.notes[place].key = Key::Up;
        self.voices[place].release();
    }

    fn let_go_of(&mut self, which: impl Fn(Note, u8) -> bool) {
        for place in 0..self.voices.len() {
            if self.voices[place].on && which(self.notes[place], self.voices[place].key) {
                self.let_go(place);
            }
        }
    }

    /// Notes nothing holds any longer, after a pedal has moved.
    fn pedals_moved(&mut self) {
        let pedal = self.pedal;
        self.let_go_of(|n, _| n.key == Key::Pedal && !pedal && !n.caught);
    }

    fn controller(&mut self, number: u8, value: u8) {
        let part = f32::from(value) / 127.0;
        match number {
            1 => self.want(WHEEL, part),
            6 if self.parameter == (0, 0) => self.want(patch::BEND_RANGE, patch::clean(patch::BEND_RANGE, value.into())),
            // MIDI's usual volume is 100, which leaves the sound as it is.
            7 => self.want(LOUDNESS, (f32::from(value) / 100.0).powi(2)),
            10 => self.want(PANNED, ((f32::from(value) - 64.0) / 63.0).max(-1.0)),
            11 => self.want(EXPRESSION, part * part),
            64 => {
                self.pedal = value >= 64;
                self.pedals_moved();
            }
            66 => {
                let down = value >= 64;
                // It catches the keys that are down as it goes down, and no others after.
                if down != self.middle_pedal {
                    self.notes.iter_mut().for_each(|n| n.caught = down && n.key == Key::Down);
                }
                self.middle_pedal = down;
                self.pedals_moved();
            }
            91 => self.want(SENT_REVERB, part),
            93 => self.want(SENT_CHORUS, part),
            98 | 99 => self.parameter = NO_PARAMETER,
            100 => self.parameter.1 = value,
            101 => self.parameter.0 = value,
            120 => {
                for place in 0..self.voices.len() {
                    self.stop(place);
                }
                self.echo.hush();
            }
            // Every controller back, but the volume, the pan and the effects, which stay (MIDI's RP-015).
            121 => self.controllers_back(),
            123..=127 => self.let_go_of(|_, _| true),
            _ => {}
        }
    }

    fn controllers_back(&mut self) {
        (self.shared.wanted[WHEEL], self.shared.wanted[PRESSED], self.shared.wanted[BENT], self.shared.wanted[EXPRESSION]) = (0.0, 0.0, 0.0, 1.0);
        (self.key_pressure, self.parameter, self.pedal, self.middle_pedal) = ([0.0; 128], NO_PARAMETER, false, false);
        self.voices.iter_mut().for_each(|v| v.pressed = 0.0);
        self.notes.iter_mut().for_each(|n| n.caught = false);
        self.moved();
        self.pedals_moved();
    }
}

impl Instrument for Fm {
    fn set_rate(&mut self, rate: f64) {
        let rate = rate.clamp(8_000.0, 384_000.0);
        self.shared.rate = rate as f32;
        let ease = voice::easing(rate as f32);
        for (i, e) in self.shared.ease.iter_mut().enumerate() {
            *e = if SETTINGS.get(i).is_some_and(|s| s.kind == Kind::Step) { 0.0 } else { ease };
        }
        (0..SLOTS).for_each(|place| self.stop(place));
        self.echo = Echo::new(rate);
    }

    fn start(&mut self, place: usize, key: u8, velocity: u8) {
        // A string that's struck again stops ringing as it was.
        self.let_go_of(|n, k| n.key == Key::Pedal && k == key);
        let wanted = &self.shared.wanted;
        let slide = match self.last {
            Some(last) if wanted[GLIDE] > 0.0 && (wanted[LEGATO] < 0.5 || self.notes.iter().zip(&self.voices).any(|(n, v)| v.on && n.key == Key::Down)) => {
                let last = &self.voices[last];
                f32::from(last.key) + last.sliding() - f32::from(key)
            }
            _ => 0.0,
        };
        self.started = self.started.wrapping_add(1);
        self.voices[place].start(&self.shared, &mut self.desk, (key, velocity), self.started, slide);
        self.voices[place].pressed = self.key_pressure[usize::from(key & 127)];
        self.notes[place] = Note { key: Key::Down, caught: false };
        self.last = Some(place);
    }

    fn release(&mut self, place: usize) {
        if self.notes[place].key != Key::Down {
            return;
        }
        if self.pedal || self.notes[place].caught {
            self.notes[place].key = Key::Pedal;
        } else {
            self.let_go(place);
        }
    }

    fn stop(&mut self, place: usize) {
        self.notes[place] = Note::default();
        self.voices[place].stop(&mut self.desk);
    }

    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        self.voices[place].render(&self.shared, &mut self.desk, left, right, None)
    }

    fn render_with_sends(&mut self, place: usize, left: &mut [f32], right: &mut [f32], sends: &mut Sends) -> bool {
        self.voices[place].render(&self.shared, &mut self.desk, left, right, Some(sends))
    }

    fn echo(&mut self, from: (&[f32], &[f32]), left: &mut [f32], right: &mut [f32]) -> bool {
        self.echo.run(&self.shared.wanted, from, left, right)
    }

    fn hush(&mut self) {
        self.echo.hush();
    }

    fn level(&self, place: usize) -> f32 {
        let voice = &self.voices[place];
        if voice.on { voice.loud } else { 0.0 }
    }

    fn control(&mut self, control: Control) {
        match control {
            Control::Controller(number, value) => self.controller(number, value),
            Control::Bend(by) => self.want(BENT, f32::from(by) / 8192.0),
            Control::Pressure(value) => self.want(PRESSED, f32::from(value) / 127.0),
            Control::KeyPressure(key, value) => {
                let pressed = f32::from(value) / 127.0;
                self.key_pressure[usize::from(key & 127)] = pressed;
                self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.pressed = pressed);
            }
            // A keyboard's own buttons don't change a sound that's been chosen on the screen.
            Control::Program(_) => {}
            Control::Setting(number, value) => match patch::order(number, value) {
                Some(Order::Change(place, value)) => self.want(place, patch::clean(place, value)),
                Some(Order::Afresh) => self.voices.iter_mut().for_each(|v| v.left_behind = true),
                Some(Order::Choose(sound)) => {
                    if let Some(patch) = self.sounds.get(sound) {
                        self.shared.wanted[..COUNT].copy_from_slice(patch.values());
                        self.voices.iter_mut().for_each(|v| v.left_behind = true);
                    }
                }
                None => {}
            },
        }
    }

    fn reset_controls(&mut self) {
        (self.shared.wanted[LOUDNESS], self.shared.wanted[PANNED], self.shared.wanted[SENT_REVERB], self.shared.wanted[SENT_CHORUS]) = (1.0, 0.0, 0.0, 0.0);
        self.controllers_back();
    }
}
