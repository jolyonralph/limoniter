//! LimAmp's DJ audio: independent sound buses between the mixing and the sound devices.
//!
//! The music is mixed as it always was (in `theme_audio`), and with a DJ routing chosen it is handed, block by block,
//! to a mixing thread of its own. That thread makes each logical output (Master, Headphones, Booth, Record, the deck
//! feeds) from the mix and from each deck's sound taken before its fader, and writes each output into the channels
//! of the device it is routed to, through a ring buffer that the device's callback reads without waiting, locking or
//! allocating. Ordinary playback ("Standard playback") never comes here: LimAmp then plays as it did before.
//!
//! The parts:
//! - [`routing`]: which output goes to which device and channels, the presets, and the rule that private sound
//!   (Headphones, Preview) never shares a channel with public sound (Master, Booth, Record, the deck feeds).
//! - [`mix`]: the buses themselves, with their levels moved in short ramps so nothing clicks.
//! - [`ring`]: the lock-free queue of samples between the mixing thread and a device.
//! - [`drift`]: a second device's clock never quite matches the first's, so its feed is resampled by a ratio that
//!   follows how full its queue is.
//! - [`backend`]: what a device is to the bus layer, so that a device can later be a helper program's stream (ASIO)
//!   as well as cpal's; [`cpal_backend`] is the one built now.
//! - [`engine`]: the mixing thread, the devices it has open, device loss, meters, latency and underruns.
//! - [`panel`]: Settings, Sound, DJ routing.

pub mod backend;
pub mod cpal_backend;
pub mod drift;
pub mod engine;
pub mod mix;
pub mod panel;
pub mod ring;
pub mod routing;
mod awake;
pub mod setup;

#[cfg(test)]
pub mod fake;
#[cfg(test)]
mod tests;

/// A logical output: a sound the routing sends to a device's channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Output {
    Master,
    Headphones,
    Booth,
    DeckA,
    DeckB,
    DeckC,
    DeckD,
    Record,
    Preview,
    Sampler,
}

impl Output {
    pub const ALL: [Output; 10] = [Output::Master, Output::Headphones, Output::Booth, Output::DeckA, Output::DeckB, Output::DeckC, Output::DeckD, Output::Record, Output::Preview, Output::Sampler];

    /// Private sound is for the DJ alone: it must never reach a channel the audience hears or the recording.
    pub fn private(self) -> bool {
        matches!(self, Output::Headphones | Output::Preview)
    }

    pub fn index(self) -> usize {
        Output::ALL.iter().position(|o| *o == self).unwrap_or(0)
    }

    /// The name shown in the routing matrix.
    pub fn label(self) -> &'static str {
        match self {
            Output::Master => "Master",
            Output::Headphones => "Headphones (cue)",
            Output::Booth => "Booth",
            Output::DeckA => "Deck A feed",
            Output::DeckB => "Deck B feed",
            Output::DeckC => "Deck C feed",
            Output::DeckD => "Deck D feed",
            Output::Record => "Record",
            Output::Preview => "Preview",
            Output::Sampler => "Sampler",
        }
    }

    /// What it's for, said when the pointer is over its name.
    pub fn purpose(self) -> &'static str {
        match self {
            Output::Master => "The main stereo mix, for the audience",
            Output::Headphones => "Private: the decks you cue, blended with Master as you choose, for your ears alone",
            Output::Booth => "The DJ booth's monitors: Master at a level of its own",
            Output::DeckA | Output::DeckB => "The deck's own sound, before its fader, for an external mixer",
            Output::DeckC | Output::DeckD => "Kept for decks still to come",
            Output::Record => "Master taken before any monitoring is added, for recording or streaming",
            Output::Preview => "Private: listening to a track from the library before it's on a deck (not fed yet)",
            Output::Sampler => "Samples and sound effects of their own (not fed yet)",
        }
    }

    /// The word written in the routing file.
    pub fn key(self) -> &'static str {
        match self {
            Output::Master => "master",
            Output::Headphones => "headphones",
            Output::Booth => "booth",
            Output::DeckA => "deck-a",
            Output::DeckB => "deck-b",
            Output::DeckC => "deck-c",
            Output::DeckD => "deck-d",
            Output::Record => "record",
            Output::Preview => "preview",
            Output::Sampler => "sampler",
        }
    }

    pub fn from_key(key: &str) -> Option<Output> {
        Output::ALL.into_iter().find(|o| o.key() == key)
    }
}

/// A source that can be cued: LimAmp's player, and each deck. Its sound reaches the buses before its fader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Strip {
    Player,
    DeckA,
    DeckB,
    DeckC,
    DeckD,
}

impl Strip {
    pub const ALL: [Strip; 5] = [Strip::Player, Strip::DeckA, Strip::DeckB, Strip::DeckC, Strip::DeckD];
    pub const COUNT: usize = 5;

    pub fn index(self) -> usize {
        self as usize
    }

    /// Auto DJ's decks are A and B, 0 and 1.
    pub fn deck(which: usize) -> Strip {
        match which {
            0 => Strip::DeckA,
            1 => Strip::DeckB,
            2 => Strip::DeckC,
            _ => Strip::DeckD,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Strip::Player => "LimAmp's player",
            Strip::DeckA => "Deck A",
            Strip::DeckB => "Deck B",
            Strip::DeckC => "Deck C",
            Strip::DeckD => "Deck D",
        }
    }
}

/// A frame of stereo sound.
pub type Frame = [f32; 2];

/// What the music's mixing gives the buses for each block: the public mix (after every fader), and each strip's sound
/// before its fader, for cueing and the deck feeds.
pub struct Block {
    pub frames: usize,
    pub mix: Vec<Frame>,
    pub strips: [Vec<Frame>; Strip::COUNT],
}

impl Block {
    /// A block with room for `most` frames, made once before the mixing starts (nothing is allocated after).
    pub fn with_room(most: usize) -> Block {
        Block { frames: 0, mix: vec![[0.0; 2]; most], strips: std::array::from_fn(|_| vec![[0.0; 2]; most]) }
    }

    /// Ready for `frames` frames of silence.
    pub fn clear(&mut self, frames: usize) {
        let frames = frames.min(self.mix.len());
        self.frames = frames;
        self.mix[..frames].fill([0.0; 2]);
        for s in &mut self.strips {
            s[..frames].fill([0.0; 2]);
        }
    }
}

/// What makes the sound: LimAmp's mixer, or a test's own.
pub trait Program: Send {
    /// Fills `block.frames` frames of the block (it has been cleared to silence).
    fn render(&mut self, block: &mut Block);
    /// The rate the devices run at, which the program should make its sound at.
    fn set_rate(&mut self, rate: u32);
}

/// The level of a sample in decibels below full scale, for meters.
pub fn decibels(level: f32) -> f32 {
    if level <= 1e-6 { -120.0 } else { 20.0 * level.log10() }
}

pub use setup::{controls, Controls};
