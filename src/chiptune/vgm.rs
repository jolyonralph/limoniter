//! VGM and VGZ (gzipped VGM) logs: a register log with waits at 44100 Hz, played through the chips Limoniter has:
//! the AY-3-8910 and YM2149, the SN76489 (with the Game Gear's stereo), and the POKEY and HuC6280. The NES's and
//! Game Boy's slot in at `extra_chip`. A chip the log wants that Limoniter hasn't is named, and the rest played.
//! The GD3 tag's title, game, system and author are shown.

use super::{Engine, Info, SongInfo, Setup, Write};
use crate::chips::SoundChip;
use crate::chips::ay::{Ay, Kind, Stereo};
use crate::chips::huc6280::Huc6280;
use crate::chips::pokey::Pokey;
use crate::chips::sn76489::{Sn76489, Variant};
use std::sync::Arc;

const RATE: f64 = 44_100.0;

/// The chips a VGM header gives clocks for: name, and where the clock is.
const HEADER_CHIPS: [(&str, usize); 31] = [
    ("SN76489", 0x0C), ("YM2413", 0x10), ("YM2612", 0x2C), ("YM2151", 0x30), ("Sega PCM", 0x38), ("RF5C68", 0x40), ("YM2203", 0x44), ("YM2608", 0x48), ("YM2610", 0x4C),
    ("YM3812", 0x50), ("YM3526", 0x54), ("Y8950", 0x58), ("YMF262", 0x5C), ("YMF278B", 0x60), ("YMF271", 0x64), ("YMZ280B", 0x68), ("RF5C164", 0x6C), ("PWM", 0x70),
    ("AY8910", 0x74), ("Game Boy DMG", 0x80), ("NES APU", 0x84), ("MultiPCM", 0x88), ("uPD7759", 0x8C), ("OKIM6258", 0x90), ("OKIM6295", 0x98), ("K051649", 0x9C),
    ("K054539", 0xA0), ("HuC6280", 0xA4), ("C140", 0xA8), ("K053260", 0xAC), ("POKEY", 0xB0),
];

pub struct VgmFile {
    data: Arc<Vec<u8>>,
    start: usize,
    loop_at: Option<usize>,
    seconds: f64,
    title: String,
    author: String,
    rows: Vec<(String, String)>,
    notes: Vec<String>,
    /// The chips the log writes to that this player has, in the order their numbers are given.
    chips: Vec<ChipSpec>,
    game_gear: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Sn,
    Ay,
    Nes,
    Gb,
    Pokey,
    Huc,
}

#[derive(Clone, Copy, Debug)]
struct ChipSpec {
    which: Which,
    /// 0, or 1 for the second chip of a dual pair.
    index: u8,
    clock: u32,
    /// For the SN76489 the variant; for the AY its kind and the rest.
    extra: u8,
}

fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn utf16(b: &[u8], at: &mut usize) -> String {
    let mut units = Vec::new();
    while let Some(s) = b.get(*at..*at + 2) {
        *at += 2;
        let u = u16::from_le_bytes([s[0], s[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    super::tidy(&String::from_utf16_lossy(&units))
}

/// How many operand bytes follow a command, for the ones that aren't waits or data blocks.
fn operands(op: u8) -> usize {
    match op {
        0x30..=0x3F => 1,
        0x40..=0x4E => 2,
        0x4F | 0x50 => 1,
        0x51..=0x5F => 2,
        0x61 => 2,
        0x62 | 0x63 | 0x66 => 0,
        0x70..=0x8F => 0,
        0x90 | 0x91 | 0x95 => 4,
        0x92 => 5,
        0x93 => 10,
        0x94 => 1,
        0xA0..=0xBF => 2,
        0xC0..=0xDF => 3,
        0xE0..=0xFF => 4,
        _ => 0,
    }
}

impl VgmFile {
    pub fn read(bytes: &[u8]) -> Result<VgmFile, String> {
        let raw = if bytes.starts_with(&[0x1F, 0x8B]) { crate::media::gunzip_bytes(bytes)? } else { bytes.to_vec() };
        if raw.len() < 0x40 || &raw[..4] != b"Vgm " {
            return Err(crate::i18n::tr("This isn't a VGM file: it doesn't start with Vgm .").into());
        }
        let version = le32(&raw, 8);
        let start = if version >= 0x150 { 0x34 + le32(&raw, 0x34) as usize } else { 0x40 };
        if start >= raw.len() {
            return Err(crate::i18n::tr("The VGM file's data starts past its end.").into());
        }
        let header_end = start.min(raw.len());
        let clock = |at: usize| if at + 4 <= header_end { le32(&raw, at) } else { 0 };
        let loop_at = (le32(&raw, 0x1C) != 0 && version >= 0x100).then(|| 0x1C + le32(&raw, 0x1C) as usize).filter(|&a| a >= start && a < raw.len());
        let mut file = VgmFile { data: Arc::new(raw.clone()), start, loop_at, seconds: f64::from(le32(&raw, 0x18)) / RATE, title: String::new(), author: String::new(), rows: Vec::new(), notes: Vec::new(), chips: Vec::new(), game_gear: false };
        // Which commands the log uses (a Game Gear's stereo says what the SN76489 is).
        let mut at = start;
        let mut total = 0u64;
        while at < raw.len() {
            let op = raw[at];
            at += 1;
            match op {
                0x4F => file.game_gear = true,
                0x61 => total += raw.get(at..at + 2).map_or(0, |b| u64::from(u16::from_le_bytes([b[0], b[1]]))),
                0x62 => total += 735,
                0x63 => total += 882,
                0x66 => break,
                0x70..=0x7F => total += u64::from(op & 15) + 1,
                0x80..=0x8F => total += u64::from(op & 15),
                0x67 => {
                    at += 6 + (le32(&raw, at + 2) & 0x7FFF_FFFF) as usize;
                    continue;
                }
                _ => {}
            }
            at += operands(op);
        }
        if file.seconds <= 0.0 {
            file.seconds = total as f64 / RATE;
        }
        // The chips.
        let mut missing = Vec::new();
        for (name, offset) in HEADER_CHIPS {
            let raw_clock = clock(offset);
            let hz = raw_clock & 0x3FFF_FFFF;
            if hz == 0 {
                continue;
            }
            let dual = raw_clock & 0x8000_0000 != 0;
            let count = if dual { 2 } else { 1 };
            let which = match name {
                "SN76489" => Some(Which::Sn),
                "AY8910" => Some(Which::Ay),
                "NES APU" => extra_chip(Which::Nes, hz).map(|_| Which::Nes),
                "Game Boy DMG" => extra_chip(Which::Gb, hz).map(|_| Which::Gb),
                "POKEY" => Some(Which::Pokey),
                "HuC6280" => Some(Which::Huc),
                _ => None,
            };
            let Some(which) = which else {
                missing.push(name);
                continue;
            };
            for index in 0..count {
                let extra = match which {
                    Which::Sn => {
                        let (feedback, width) = if header_end > 0x2A { (u16::from_le_bytes([raw[0x28], raw[0x29]]), raw[0x2A]) } else { (0, 0) };
                        if file.game_gear {
                            2
                        } else if feedback == 0x0003 || feedback == 0x0006 && width != 16 || width == 15 {
                            1
                        } else {
                            0
                        }
                    }
                    Which::Ay => raw.get(0x78).copied().filter(|_| header_end > 0x78).unwrap_or(0),
                    _ => 0,
                };
                file.chips.push(ChipSpec { which, index, clock: hz, extra });
            }
        }
        if !missing.is_empty() {
            file.notes.push(crate::i18n::tf!("It needs {}, which Limoniter doesn't have; the rest is played.", missing.join(", ")));
        }
        // GD3 tag.
        let gd3 = le32(&raw, 0x14);
        if gd3 != 0 && version >= 0x150 {
            let mut p = 0x14 + gd3 as usize;
            if raw.get(p..p + 4) == Some(b"Gd3 ") {
                p += 12;
                let mut field = || utf16(&raw, &mut p);
                let (track, _) = (field(), field());
                let (game, _) = (field(), field());
                let (system, _) = (field(), field());
                let (author, _) = (field(), field());
                let date = field();
                file.title = track;
                file.author = author;
                for (label, value) in [("Game", game), ("System", system), ("Released", date)] {
                    if !value.is_empty() {
                        file.rows.push((crate::i18n::tr(label).to_string(), value));
                    }
                }
            }
        }
        let names: Vec<&str> = file.chips.iter().map(|c| chip_name(c.which)).collect();
        if names.is_empty() {
            return Err(if missing.is_empty() { crate::i18n::tr("The VGM file doesn't name any chip.").into() } else { crate::i18n::tf!("It needs {}, which Limoniter doesn't have, so there's nothing to play.", missing.join(", ")) });
        }
        let mut unique = names.clone();
        unique.dedup();
        file.rows.push((crate::i18n::tr("Chips").to_string(), unique.join(", ")));
        Ok(file)
    }

    pub fn info(&self) -> Info {
        Info { format: "VGM".into(), title: self.title.clone(), author: self.author.clone(), rows: self.rows.clone(), songs: vec![SongInfo { name: self.title.clone(), seconds: Some(self.seconds) }], start: 0, notes: self.notes.clone(), is_sid: false }
    }

    pub fn setup(&self) -> Result<Setup, String> {
        let mut chips: Vec<Box<dyn SoundChip>> = Vec::new();
        let mut ids = Vec::new();
        for spec in &self.chips {
            let chip: Box<dyn SoundChip> = match spec.which {
                Which::Sn => Box::new(SnChip(Sn76489::new(spec.clock, [Variant::MasterSystem, Variant::Bbc, Variant::GameGear][usize::from(spec.extra.min(2))]))),
                Which::Ay => Box::new(Ay::new(if spec.extra >= 0x10 { Kind::Ym } else { Kind::Ay }, spec.clock, Stereo::Mono)),
                Which::Pokey => Box::new(Pokey::new(spec.clock, false)),
                Which::Huc => Box::new(Huc6280::new(spec.clock)),
                Which::Nes | Which::Gb => match extra_chip(spec.which, spec.clock) {
                    Some(chip) => chip,
                    None => continue,
                },
            };
            ids.push((spec.which, spec.index, chips.len()));
            chips.push(chip);
        }
        let pans = vec![(1.0, 1.0); chips.len()];
        let engine = VgmEngine { data: self.data.clone(), start: self.start, loop_at: self.loop_at, at: self.start, ids, looping: false, done: false, pass: 0 };
        Ok(Setup { chips, pans, engine: Box::new(engine), limit: None, length: Some(self.seconds) })
    }
}

fn chip_name(which: Which) -> &'static str {
    match which {
        Which::Sn => "SN76489",
        Which::Ay => "AY8910",
        Which::Nes => "NES APU",
        Which::Gb => "Game Boy DMG",
        Which::Pokey => "POKEY",
        Which::Huc => "HuC6280",
    }
}

/// The NES's and the Game Boy's chips, as another part of Limoniter is adding them: when `chips::nes` and
/// `chips::gb` exist, they're made here, from the VGM's clock, and the log's register numbers (the NES's from
/// $4000, the Game Boy's from $FF10) are passed on as `register`.
fn extra_chip(_which: Which, _clock: u32) -> Option<Box<dyn SoundChip>> {
    None
}

/// The SN76489 with its stereo port as register 1.
struct SnChip(Sn76489);

impl SoundChip for SnChip {
    fn name(&self) -> &'static str {
        self.0.name()
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn write(&mut self, register: u16, value: u8) {
        if register == 1 {
            self.0.write_stereo(value);
        } else {
            self.0.write(0, value);
        }
    }
    fn render(&mut self, out: &mut [f32], rate: u32) {
        self.0.render(out, rate);
    }
    fn levels(&self) -> Vec<f32> {
        self.0.levels()
    }
}

struct VgmEngine {
    data: Arc<Vec<u8>>,
    start: usize,
    loop_at: Option<usize>,
    at: usize,
    /// Which player chip each (kind, index) writes to.
    ids: Vec<(Which, u8, usize)>,
    looping: bool,
    done: bool,
    /// Waits made since the log last came round to its loop.
    pass: u64,
}

impl VgmEngine {
    fn chip(&self, which: Which, index: u8) -> Option<usize> {
        self.ids.iter().find(|(w, i, _)| *w == which && *i == index).map(|c| c.2)
    }
}

impl Engine for VgmEngine {
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64> {
        if self.done {
            return None;
        }
        let d = self.data.clone();
        let mut waited = 0u64;
        let mut jumped = false;
        // A stretch is up to a sixtieth of a second of the log.
        while waited < 735 {
            let Some(&op) = d.get(self.at) else {
                // No end mark: the data ran out.
                self.done = true;
                break;
            };
            let arg = |n: usize| d.get(self.at + 1 + n).copied().unwrap_or(0);
            let time = waited as f64 / RATE;
            let mut put = |chip: Option<usize>, reg: u16, val: u8| {
                if let Some(chip) = chip {
                    out.push(Write { at: time, chip, reg, val });
                }
            };
            let mut skip = 1 + operands(op);
            match op {
                0x4F => put(self.chip(Which::Sn, 0), 1, arg(0)),
                0x50 => put(self.chip(Which::Sn, 0), 0, arg(0)),
                0x30 => put(self.chip(Which::Sn, 1), 0, arg(0)),
                0x3F => put(self.chip(Which::Sn, 1), 1, arg(0)),
                0xA0 => put(self.chip(Which::Ay, arg(0) >> 7), u16::from(arg(0) & 0x7F), arg(1)),
                0xB3 => put(self.chip(Which::Gb, arg(0) >> 7), u16::from(arg(0) & 0x7F), arg(1)),
                0xB4 => put(self.chip(Which::Nes, arg(0) >> 7), u16::from(arg(0) & 0x7F), arg(1)),
                0xB9 => put(self.chip(Which::Huc, arg(0) >> 7), u16::from(arg(0) & 0x7F), arg(1)),
                0xBB => put(self.chip(Which::Pokey, arg(0) >> 7), u16::from(arg(0) & 0x7F), arg(1)),
                0x61 => waited += u64::from(u16::from_le_bytes([arg(0), arg(1)])),
                0x62 => waited += 735,
                0x63 => waited += 882,
                0x70..=0x7F => waited += u64::from(op & 15) + 1,
                0x80..=0x8F => waited += u64::from(op & 15),
                0x67 => {
                    // A data block: 0x66, a type, a 32-bit size, then the data.
                    skip = 7 + (le32(&d, self.at + 3) & 0x7FFF_FFFF) as usize;
                }
                0x66 => {
                    skip = 0;
                    if self.looping && self.pass + waited > 0 {
                        self.at = self.loop_at.unwrap_or(self.start);
                        jumped = true;
                        break;
                    }
                    self.done = true;
                }
                _ => {}
            }
            self.at += skip;
            if self.done {
                break;
            }
        }
        self.pass = if jumped { 0 } else { self.pass + waited };
        if waited == 0 && self.done {
            return None;
        }
        Some(waited as f64 / RATE)
    }

    fn restart(&mut self) {
        self.at = self.start;
        self.done = false;
    }

    fn set_looping(&mut self, on: bool) {
        self.looping = on;
    }
}
