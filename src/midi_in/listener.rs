//! What runs in the MIDI driver's own thread for each keyboard: its bytes are read, its notes go straight to the
//! sound engine, and the window is told of it all by another ring, to show and to learn knobs from.

use super::decoder::{Decoder, Message};
use crate::engine::instrument::Control;
use crate::engine::live::Live;
use crate::engine::ring::Sender;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

/// The channel that General MIDI keeps for drums: the tenth.
pub const DRUM_CHANNEL: u8 = 9;

/// What the notes are for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan {
    /// Played: the keys by one part of the engine, and the drums by another.
    Play { keys: u8, drums: u8 },
    /// Every key and pad is the same click, for measuring the delay.
    Click,
}

/// The way from the keyboard to the engine, changed by the window when the speakers open and close. The window holds
/// its lock only to swap it, and the sound thread never does.
pub struct Outlet {
    pub live: Option<Live>,
    pub plan: Plan,
}

/// What a pad plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadSound {
    /// General MIDI's number for the drum.
    pub drum: u8,
    /// 0 to 1.
    pub level: f32,
    /// How much a harder hit is a louder one: 0 not at all, 1 as a key would.
    pub answers: f32,
}

impl PadSound {
    /// The velocity that makes a hit as loud as this pad should be. A note's loudness goes by its square.
    pub fn velocity(self, hit: u8) -> u8 {
        let hard = (f32::from(hit) / 127.0).powi(2);
        let loud = self.level * (1.0 - self.answers + self.answers * hard);
        (loud.max(0.0).sqrt() * 127.0).round().clamp(0.0, 127.0) as u8
    }
}

/// Which notes and controllers of one keyboard are spoken for, by channel and number. The window writes it and the
/// driver's thread reads it, neither waiting for the other.
pub struct Routes {
    /// 0 is a key like any other, `KEPT` one that only the window wants, and the rest a pad's sound.
    notes: Box<[AtomicU32]>,
    /// A bit for each controller that a knob on the screen has.
    controllers: [AtomicU64; 32],
    /// While the pads are being set up, a note that isn't a pad's yet plays nothing.
    hush: AtomicBool,
}

const KEPT: u32 = 1 << 31;
const PAD: u32 = 1 << 30;

impl Default for Routes {
    fn default() -> Routes {
        Routes { notes: (0..2048).map(|_| AtomicU32::new(0)).collect(), controllers: Default::default(), hush: AtomicBool::new(false) }
    }
}

fn place(channel: u8, number: u8) -> usize {
    usize::from(channel & 15) << 7 | usize::from(number & 127)
}

/// How a note is to be played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Key,
    /// It isn't to be: it's a button's, or the pads are being set up.
    Kept,
    Pad(PadSound),
}

impl Routes {
    pub fn become_like(&self, other: &Routes) {
        self.notes.iter().zip(&other.notes).for_each(|(to, from)| to.store(from.load(Ordering::Relaxed), Ordering::Relaxed));
        self.controllers.iter().zip(&other.controllers).for_each(|(to, from)| to.store(from.load(Ordering::Relaxed), Ordering::Relaxed));
        self.hush.store(other.hush.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    pub fn set_pad(&self, channel: u8, key: u8, sound: PadSound) {
        let thousandths = |x: f32| (x.clamp(0.0, 1.0) * 1000.0).round() as u32;
        self.notes[place(channel, key)].store(PAD | u32::from(sound.drum & 127) | thousandths(sound.level) << 7 | thousandths(sound.answers) << 17, Ordering::Relaxed);
    }

    /// Only the window wants this note: it's a button.
    pub fn keep_note(&self, channel: u8, key: u8) {
        self.notes[place(channel, key)].store(KEPT, Ordering::Relaxed);
    }

    /// Only the window wants this controller: it's a knob for something on the screen.
    pub fn keep_controller(&self, channel: u8, number: u8) {
        let at = place(channel, number);
        self.controllers[at / 64].fetch_or(1 << (at % 64), Ordering::Relaxed);
    }

    pub fn hush(&self, on: bool) {
        self.hush.store(on, Ordering::Relaxed);
    }

    pub fn way(&self, channel: u8, key: u8) -> Way {
        let word = self.notes[place(channel, key)].load(Ordering::Relaxed);
        if word == KEPT {
            Way::Kept
        } else if word & PAD != 0 {
            let part = |shift: u32| (word >> shift & 1023) as f32 / 1000.0;
            Way::Pad(PadSound { drum: (word & 127) as u8, level: part(7), answers: part(17) })
        } else if self.hush.load(Ordering::Relaxed) {
            Way::Kept
        } else if channel == DRUM_CHANNEL {
            Way::Pad(PadSound { drum: key, level: 1.0, answers: 1.0 })
        } else {
            Way::Key
        }
    }

    fn controller_kept(&self, channel: u8, number: u8) -> bool {
        let at = place(channel, number);
        self.controllers[at / 64].load(Ordering::Relaxed) & 1 << (at % 64) != 0
    }
}

/// What the times messages arrived at are counted from, which is when this was first asked.
pub fn began() -> Instant {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    *BEGAN.get_or_init(Instant::now)
}

/// No note went anywhere from this key.
const NOWHERE: (u8, u8) = (255, 255);

pub struct Listener {
    decoder: Decoder,
    outlet: Arc<Mutex<Outlet>>,
    routes: Arc<Routes>,
    heard: Sender,
    /// What `At` counts from.
    began: Instant,
    /// The part and key each key held down was sent to, so it's let go there whatever has been changed since.
    went: Box<[(u8, u8)]>,
}

impl Listener {
    pub fn new(outlet: Arc<Mutex<Outlet>>, routes: Arc<Routes>, heard: Sender) -> Listener {
        Listener { decoder: Decoder::default(), outlet, routes, heard, began: began(), went: vec![NOWHERE; 2048].into() }
    }

    pub fn hear(&mut self, bytes: &[u8]) {
        let at = u64::try_from(self.began.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let mut outlet = self.outlet.lock().unwrap_or_else(PoisonError::into_inner);
        let Outlet { live, plan } = &mut *outlet;
        let (routes, went, heard) = (&self.routes, &mut self.went, &mut self.heard);
        self.decoder.read(bytes, |message| {
            if let Some(live) = live {
                play(live, *plan, routes, went, message);
            }
            // If the window has stopped looking there may be no room: it can do without.
            if message.by_hand() {
                heard.push([message.pack(), at, 0]);
            }
        });
    }
}

fn play(live: &mut Live, plan: Plan, routes: &Routes, went: &mut [(u8, u8)], message: Message) {
    let Plan::Play { keys, drums } = plan else {
        if let Message::NoteOn { .. } = message {
            live.note_on(0, 84, 110);
        }
        return;
    };
    // Controllers on the drums' channel are for the drums.
    let part = |channel: u8| if channel == DRUM_CHANNEL { drums } else { keys };
    match message {
        Message::NoteOn { channel, key, velocity } => {
            let (part, sounds, velocity) = match routes.way(channel, key) {
                Way::Kept => return,
                Way::Key => (keys, key, velocity),
                Way::Pad(pad) => (drums, pad.drum, pad.velocity(velocity)),
            };
            if velocity > 0 {
                went[place(channel, key)] = (part, sounds);
                live.note_on(part, sounds, velocity);
            }
        }
        Message::NoteOff { channel, key } => {
            let (part, sounds) = std::mem::replace(&mut went[place(channel, key)], NOWHERE);
            if (part, sounds) != NOWHERE {
                live.note_off(part, sounds);
            }
        }
        Message::KeyPressure { channel, key, value } => {
            let (part, sounds) = went[place(channel, key)];
            if (part, sounds) != NOWHERE {
                live.control(part, Control::KeyPressure(sounds, value));
            }
        }
        Message::Controller { channel, number, value } => {
            // The pedal coming up always gets through: it may have been down when it was given to something else.
            if !routes.controller_kept(channel, number) || (number, value < 64) == (64, true) {
                live.control(part(channel), Control::Controller(number, value));
            }
        }
        Message::Program { channel, number } => {
            live.control(part(channel), Control::Program(number));
        }
        Message::Pressure { channel, value } => {
            live.control(part(channel), Control::Pressure(value));
        }
        Message::Bend { channel, by } => {
            live.control(part(channel), Control::Bend(by));
        }
        Message::Exclusive { .. } | Message::Realtime(_) | Message::Common(_) => {}
    }
}
