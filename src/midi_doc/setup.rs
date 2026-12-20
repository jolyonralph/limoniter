//! What a track is played with and how loud: what a MIDI file has no room for.

use crate::fm::patch::Patch;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub instrument: Instrument,
    /// 1 is as it comes.
    pub level: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    /// What a .limsong says of it that this Limoniter doesn't know.
    pub rest: Vec<String>,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { instrument: Instrument::Song, level: 1.0, pan: 0.0, rest: Vec::new() }
    }
}

/// Whether the SoundFonts a song plays are kept in its file. However it is, each is named by where its own file is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keep {
    #[default]
    No,
    /// Only the sounds that it uses.
    Used,
    Whole,
}

impl Keep {
    pub const ALL: [Keep; 3] = [Keep::No, Keep::Used, Keep::Whole];
}

/// The loudest a track can be turned up to.
pub const LOUDEST: f32 = 2.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Instrument {
    /// What the song's own program changes ask for, from the SoundFont chosen for MIDI files or made by Limoniter.
    #[default]
    Song,
    /// One that Limoniter makes, by its General MIDI program, whatever SoundFont is chosen.
    Made(u8),
    MadeDrums,
    Font(Arc<FontSound>),
    Fm(Arc<FmSound>),
    /// Samples, from a module or the sample library, kept whole too.
    Sampled(Arc<super::sampled::Sampled>),
}

/// A sound of a SoundFont.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSound {
    pub path: PathBuf,
    /// 128 is the drum kits.
    pub bank: u16,
    pub program: u8,
    pub name: String,
}

/// A sound of the FM synthesizer's, kept whole, so the song has it whatever becomes of the file it's from.
#[derive(Clone, Debug, PartialEq)]
pub struct FmSound {
    pub name: String,
    pub patch: Patch,
    /// The lines of its file that weren't understood.
    pub rest: Vec<String>,
}
