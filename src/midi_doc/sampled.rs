//! An instrument made of samples, for a track of a song: one of a module's, or a sound from the sample library. It's
//! kept whole as a module with nothing but that instrument in it, which is everything the trackers have for a sound:
//! its samples over the keys, loops, envelopes and tuning.

use crate::engine::instrument::Part;
use crate::i18n::tr;
use crate::instrument_library::Instrument as Sound;
use crate::instrument_slots::{Fit, to_slot};
use crate::tracker::Song;
use crate::tracker::doc::{Instr, Module, Pattern, Slot, Target};
use crate::tracker::sounder::{Plan, Sounder};
use std::sync::Arc;

/// Bigger than this when it's unpacked and it's something else.
const MOST: usize = 1 << 27;
/// The song's note that MIDI's note 0 would be: its middle C, 60, is the trackers' (C-4 on the PC and C-2 on the
/// Amiga, which the player has as 49).
pub const SHIFT: i16 = -11;

pub struct Sampled {
    pub name: String,
    /// With one instrument, the first.
    module: Module,
    /// A key let go always ends the sound, as the notes of a module's own song do; otherwise one that ends by itself,
    /// such as a drum, is left to.
    pub cuts: bool,
    /// As the player has it, made once and shared with the sound thread.
    song: Arc<Song>,
}

impl PartialEq for Sampled {
    fn eq(&self, other: &Sampled) -> bool {
        (&self.name, self.cuts) == (&other.name, other.cuts) && self.module == other.module
    }
}

/// So that two that are one and the same needn't be compared sample by sample.
impl Eq for Sampled {}

impl std::fmt::Debug for Sampled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Sampled({}, {} bytes)", self.name, self.bytes())
    }
}

impl Sampled {
    fn new(name: String, module: Module, cuts: bool) -> Result<Sampled, String> {
        let song = Arc::new(module.to_song()?);
        Ok(Sampled { name, module, cuts, song })
    }

    /// One of a module's instruments, from 1. `name` is what it's called if it has no name of its own.
    pub fn of_module(module: &Module, n: usize, name: &str, cuts: bool) -> Result<Sampled, String> {
        let nothing = || tr("That instrument has no sound.").to_string();
        let i = n.checked_sub(1).ok_or_else(nothing)?;
        let mut one = Module::new(module.target);
        (one.tag, one.flags, one.version) = (module.tag, module.flags, module.version);
        let own = if module.target.is_amiga() {
            let slot = module.slots.get(i).filter(|s| !s.data.is_empty()).ok_or_else(nothing)?;
            one.slots[0] = slot.clone();
            slot.name_text()
        } else {
            // Its envelopes go by the tempo. An Amiga module's file has none of either.
            (one.speed, one.tempo) = (module.speed, module.tempo);
            let instr = module.instruments.get(i).filter(|i| i.samples.iter().any(|s| !s.data.is_empty())).ok_or_else(nothing)?;
            one.instruments = vec![instr.clone()];
            instr.name_text()
        };
        one.patterns = vec![Pattern::new(64, one.channels())];
        Sampled::new(if own.trim().is_empty() { name.to_string() } else { own.trim().to_string() }, one, cuts)
    }

    /// A sound from the sample library.
    pub fn of_library(sound: &Sound) -> Result<Sampled, String> {
        let mut module = Module::new(Target::Pc(4));
        module.instruments = vec![Instr::with_sample(to_slot(sound, false, Fit::default()).slot)];
        Sampled::new(sound.name.clone(), module, false)
    }

    /// The module, whose first instrument it is.
    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Roughly how big it is.
    pub fn bytes(&self) -> usize {
        let of = |slots: &[Slot]| slots.iter().map(|s| s.data.len() * if s.wide { 2 } else { 1 }).sum::<usize>();
        of(&self.module.slots) + self.module.instruments.iter().map(|i| of(&i.samples)).sum::<usize>()
    }

    /// For the engine to play.
    pub fn part(&self) -> Part {
        let plan = Plan { instrument: 1, shift: SHIFT, range: (1, 119), smooth: crate::tracker::enhance::chosen().smooth, cuts: self.cuts, pads: None, volumes: self.module.volumes() };
        Part::new(Sounder::for_a_track(self.song.clone(), plan))
    }

    /// The instrument packed, to be kept in a song's own file.
    pub fn packed(&self) -> Vec<u8> {
        miniz_oxide::deflate::compress_to_vec_zlib(&self.module.to_bytes(), 6)
    }

    pub fn unpack(name: &str, packed: &[u8], cuts: bool) -> Option<Sampled> {
        let bytes = crate::image_format::inflate(packed, MOST)?;
        let (module, _) = Module::open(&bytes, name).ok()?;
        Sampled::new(name.to_string(), module, cuts).ok()
    }

    /// The same, in lines of text.
    pub fn lines(&self) -> String {
        crate::conversions::base64_encode(&self.packed(), true)
    }

    pub fn of_lines(name: &str, lines: &[&str], cuts: bool) -> Option<Sampled> {
        Sampled::unpack(name, &crate::conversions::base64_decode(&lines.concat()).ok()?, cuts)
    }
}

#[cfg(test)]
#[path = "sampled_tests.rs"]
mod tests;
