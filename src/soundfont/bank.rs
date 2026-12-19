//! A SoundFont made ready to play: every sound's zones worked out and laid flat, so that a note only has to be
//! compared with their ranges. The samples stay in the `SoundFont`, shared and never copied.

use super::modulators::{Modulator, RawModulator, ready, together};
use super::{COUNT, INSTRUMENT, KEY_RANGE, SAMPLE_ID, SoundFont, VEL_RANGE, Zone};
use std::collections::HashMap;
use std::sync::Arc;

/// Generators by number, besides those `soundfont` reads for itself.
pub mod id {
    pub const START: [usize; 2] = [0, 4];
    pub const END: [usize; 2] = [1, 12];
    pub const LOOP_START: [usize; 2] = [2, 45];
    pub const LOOP_END: [usize; 2] = [3, 50];
    pub const MOD_LFO_PITCH: usize = 5;
    pub const VIB_LFO_PITCH: usize = 6;
    pub const MOD_ENV_PITCH: usize = 7;
    pub const FILTER: usize = 8;
    pub const RESONANCE: usize = 9;
    pub const MOD_LFO_FILTER: usize = 10;
    pub const MOD_ENV_FILTER: usize = 11;
    pub const MOD_LFO_VOLUME: usize = 13;
    pub const CHORUS: usize = 15;
    pub const REVERB: usize = 16;
    pub const PAN: usize = 17;
    pub const MOD_LFO_DELAY: usize = 21;
    pub const MOD_LFO_RATE: usize = 22;
    pub const VIB_LFO_DELAY: usize = 23;
    pub const VIB_LFO_RATE: usize = 24;
    /// Of an envelope's generators, the first: then attack, hold, decay, sustain, release, and what a key does to the
    /// hold and the decay.
    pub const MOD_ENV: usize = 25;
    pub const VOL_ENV: usize = 33;
    pub const KEY: usize = 46;
    pub const VELOCITY: usize = 47;
    pub const ATTENUATION: usize = 48;
    pub const COARSE_TUNE: usize = 51;
    pub const FINE_TUNE: usize = 52;
    pub const SAMPLE_MODES: usize = 54;
    pub const SCALE: usize = 56;
    pub const CLASS: usize = 57;
    pub const ROOT: usize = 58;
}

/// How many generators there are to keep.
pub const GENS: usize = 60;
pub type Settings = [f32; GENS];

/// What each is when nothing sets it.
const USUAL: [i32; GENS] = {
    let mut g = [0; GENS];
    g[id::FILTER] = 13_500;
    let mut i = 21;
    while i <= 38 {
        // The delays, and all the envelopes' times.
        if !matches!(i, 22 | 24 | 29 | 31 | 32 | 37) {
            g[i] = -12_000;
        }
        i += 1;
    }
    (g[id::KEY], g[id::VELOCITY], g[id::ROOT]) = (-1, -1, -1);
    g[id::SCALE] = 100;
    g
};

/// The specification's range for each.
pub fn range(id: usize) -> (f32, f32) {
    match id {
        5..=7 | 10 | 11 => (-12_000.0, 12_000.0),
        id::FILTER => (1500.0, 13_500.0),
        id::RESONANCE => (0.0, 960.0),
        id::MOD_LFO_VOLUME => (-960.0, 960.0),
        id::CHORUS | id::REVERB | 29 => (0.0, 1000.0),
        id::PAN => (-500.0, 500.0),
        21 | 23 | 25 | 27 | 33 | 35 => (-12_000.0, 5000.0),
        id::MOD_LFO_RATE | id::VIB_LFO_RATE => (-16_000.0, 4500.0),
        26 | 28 | 30 | 34 | 36 | 38 => (-12_000.0, 8000.0),
        31 | 32 | 39 | 40 => (-1200.0, 1200.0),
        37 | id::ATTENUATION => (0.0, 1440.0),
        id::COARSE_TUNE => (-120.0, 120.0),
        id::SCALE => (0.0, 1200.0),
        _ => (-32_768.0, 32_767.0),
    }
}

/// One zone of an instrument as one zone of a preset plays it.
pub struct Region {
    pub keys: (u8, u8),
    pub velocities: (u8, u8),
    gens: [i16; GENS],
    mods: (u32, u32),
    pub header: u32,
}

impl Region {
    pub fn covers(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key) && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }

    pub fn gen_(&self, id: usize) -> i32 {
        self.gens[id].into()
    }

    pub fn settings(&self) -> Settings {
        self.gens.map(f32::from)
    }
}

/// What a SoundFont has, for the window to list.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// 128 is the drum kits.
    pub bank: u16,
    pub program: u8,
    pub name: String,
}

struct Preset {
    bank: u16,
    number: u16,
    regions: (u32, u32),
}

pub struct Bank {
    pub font: Arc<SoundFont>,
    presets: Vec<Preset>,
    regions: Vec<Region>,
    mods: Vec<Modulator>,
}

/// No real SoundFont comes near these. A damaged one could ask for billions.
const MOST_OF_A_PRESET: usize = 1 << 14;
const MOST_IN_ALL: usize = 1 << 18;

fn within(a: (u8, u8), b: (u8, u8)) -> Option<(u8, u8)> {
    let both = (a.0.max(b.0), a.1.min(b.1));
    (both.0 <= both.1).then_some(both)
}

/// A zone's range, or the one for all of them if it has none.
fn range_of(zone: &Zone, global: &Zone, id: usize) -> (u8, u8) {
    if zone.gens[id].is_some() { zone.range(id) } else { global.range(id) }
}

/// Those only an instrument may set: where the sample is and how it's played.
fn instrument_only(id: usize) -> bool {
    matches!(id, 0..=4 | 12 | 41..=47 | 50 | 53 | 54 | 57 | 58)
}

impl Bank {
    pub fn new(font: Arc<SoundFont>) -> Bank {
        let mut bank = Bank { font: font.clone(), presets: Vec::new(), regions: Vec::new(), mods: Vec::new() };
        // Most zones have the same modulators as others, so each set is kept once.
        let mut known: HashMap<Vec<RawModulator>, (u32, u32)> = HashMap::new();
        for preset in &font.presets {
            let from = bank.regions.len();
            'zones: for pz in &preset.zones {
                let keys = range_of(pz, &preset.global, KEY_RANGE);
                let velocities = range_of(pz, &preset.global, VEL_RANGE);
                let Some(instrument) = pz.gens[INSTRUMENT].and_then(|i| font.instruments.get((i & 0xFFFF) as usize)) else { continue };
                for iz in &instrument.zones {
                    if bank.regions.len() - from >= MOST_OF_A_PRESET || bank.regions.len() >= MOST_IN_ALL {
                        break 'zones;
                    }
                    let keys = within(keys, range_of(iz, &instrument.global, KEY_RANGE));
                    let velocities = within(velocities, range_of(iz, &instrument.global, VEL_RANGE));
                    let (Some(keys), Some(velocities)) = (keys, velocities) else { continue };
                    let header = (iz.gens[SAMPLE_ID].unwrap_or(0) & 0xFFFF) as u32;
                    // A sample in a sound card's own ROM isn't in the file.
                    if font.headers.get(header as usize).is_none_or(|h| h.kind & 0x8000 != 0) {
                        continue;
                    }
                    let mut gens = [0i16; GENS];
                    for (id, gen_) in gens.iter_mut().enumerate().take(GENS.min(COUNT)) {
                        let own = iz.gens[id].or(instrument.global.gens[id]).unwrap_or(USUAL[id]);
                        let added = if instrument_only(id) { None } else { pz.gens[id].or(preset.global.gens[id]) };
                        let (low, high) = range(id);
                        *gen_ = ((own + added.unwrap_or(0)) as f32).clamp(low, high) as i16;
                    }
                    let mods = together([&instrument.global.mods, &iz.mods], [&preset.global.mods, &pz.mods]);
                    let mods = *known.entry(mods).or_insert_with_key(|mods| {
                        let from = bank.mods.len() as u32;
                        bank.mods.extend(ready(mods));
                        (from, bank.mods.len() as u32)
                    });
                    bank.regions.push(Region { keys, velocities, gens, mods, header });
                }
            }
            bank.presets.push(Preset { bank: preset.bank, number: preset.number, regions: (from as u32, bank.regions.len() as u32) });
        }
        bank
    }

    /// Every sound it has, by bank and program.
    pub fn sounds(&self) -> Vec<Sound> {
        let mut all: Vec<Sound> = self
            .presets
            .iter()
            .zip(&self.font.presets)
            .filter(|(p, _)| p.regions.0 < p.regions.1 && p.number < 128)
            .map(|(p, named)| Sound { bank: p.bank, program: p.number as u8, name: named.name.clone() })
            .collect();
        all.sort_by_key(|s| (s.bank, s.program));
        // Of two in one place, the first is the one that plays.
        all.dedup_by_key(|s| (s.bank, s.program));
        all
    }

    /// The place of what plays for a bank and program: the very one, or for a drum kit the first kit, or for another
    /// the same program in bank 0.
    pub fn find(&self, bank: u16, program: u8) -> Option<usize> {
        let find = |bank: u16, program: Option<u16>| self.presets.iter().position(|p| p.bank == bank && program.is_none_or(|n| p.number == n) && p.regions.0 < p.regions.1);
        let exact = find(bank, Some(program.into()));
        if bank == 128 { exact.or_else(|| find(128, Some(0))).or_else(|| find(128, None)) } else { exact.or_else(|| find(0, Some(program.into()))) }
    }

    pub fn regions(&self, preset: usize) -> std::ops::Range<usize> {
        self.presets.get(preset).map_or(0..0, |p| p.regions.0 as usize..p.regions.1 as usize)
    }

    pub fn region(&self, at: usize) -> &Region {
        &self.regions[at]
    }

    /// Whether a sound has anything on a key, at any velocity.
    pub fn has_key(&self, preset: usize, key: u8) -> bool {
        self.regions[self.regions(preset)].iter().any(|r| (r.keys.0..=r.keys.1).contains(&key))
    }

    pub fn mods(&self, region: &Region) -> &[Modulator] {
        &self.mods[region.mods.0 as usize..region.mods.1 as usize]
    }
}
