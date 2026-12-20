//! The tracker's chip targets: songs for the sound chips in `chips/` (the AY and YM on the Spectrum 128, Amstrad CPC,
//! MSX, Atari ST and the Next, the SN76489 on the Master System, Game Gear and BBC Micro, the Atari 2600's TIA).
//! Everything here is logic without a window: the song model (this file), the replayer that turns a song into
//! register writes once a frame (`replay`), the song file (`file`), WAV and VGM output (`export`), and what editing
//! does (`edit`). `chip_screen` and `chip_host` (the window side) show and play it.
//!
//! # The data model, for a replay routine in Z80, 6502 or 68000 to follow
//!
//! A song is a list of patterns, an order list of pattern numbers (with a restart position), and up to 31
//! instruments. A pattern is `rows` x `tracks` cells of five bytes: note, instrument, volume, effect, parameter.
//!
//! * Note: 0 none, 1 to 96 (C-0 to B-7; note 1 is MIDI 12), 97 note off.
//! * Instrument: 0 keeps the track's, 1 to 31.
//! * Volume column: 0 none, 1 to 16 sets the track's volume 0 to 15.
//! * Effect and parameter, as ProTracker's hex effects: `0xy` arpeggio (notes x and y above the note), `1xx` slide
//!   up and `2xx` slide down (xx fine units per tick, a fine unit being 1/16 of a semitone), `3xx` portamento to
//!   the note (xx fine units per tick), `4xy` vibrato (speed x, depth y fine units), `9xx` noise period or mode for
//!   this note, `Axy` volume slide (x up, y down, per tick), `Bxx` jump to order position xx, `Cxx` track volume,
//!   `Dxx` break to row xx of the next position, `ECx` note cut at tick x, `EDx` note delay to tick x, `Fxx` speed
//!   (frames per row, 1 to 255).
//! * Time: one tick is one frame (50 or 60 Hz, as the machine); a row lasts `speed` frames; the replayer runs once a
//!   frame and ends it with the register writes that changed.
//! * Instrument tables run one step a frame from the note's start: volume (0 to 15), arpeggio (semitones), pitch
//!   (fine units), mix (AY: bit 0 tone, bit 1 noise), noise (AY noise period 0 to 31) and wave (the TIA's AUDC 0 to
//!   15, the SN76489's noise mode 0 to 7: bit 2 white, bits 0 and 1 the rate, 3 being tone 2's). A table has a loop
//!   `[loop_start, loop_end)`; with none it holds its last value; empty it holds its default (volume 15, mix 1).
//! * The pitch of a track a frame is `note * 16 + slide + vibrato + (arpeggio + table arpeggio) * 16 + pitch table`
//!   in fine units; the chip's divider comes from it (`replay::divider`), a table of 1536 entries for a 6502 or Z80.
//! * The AY's hardware envelope belongs to an instrument (shape, and a period either raw or in notes: the tone's
//!   divider shifted right by 4 after moving the note by `value` semitones); the register 13 write that restarts it
//!   is made only when a note starts. The three tracks of an AY share the noise period and the envelope: the
//!   first track using each sets it.

use crate::chips::SoundChip;
use crate::i18n::tr;

pub mod edit;
pub mod export;
pub mod file;
pub mod replay;
pub mod sounder;
pub mod z80;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod z80_tests;

/// A note that lets go.
pub const NOTE_OFF: u8 = 97;
pub const MAX_NOTE: u8 = 96;
pub const MAX_INSTRUMENTS: usize = 31;
/// The most rows a pattern has.
pub const MAX_ROWS: usize = 128;
pub const MAX_PATTERNS: usize = 128;
pub const MAX_ORDER: usize = 128;
pub const TABLE_LEN: usize = 64;

/// The chip a machine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Ay,
    Sn,
    Tia,
}

/// The machine a song is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Spectrum128,
    Cpc,
    Msx,
    AtariSt,
    Next,
    MasterSystem,
    GameGear,
    Bbc,
    Atari2600,
}

impl Machine {
    pub const ALL: [Machine; 9] = [Machine::Spectrum128, Machine::Cpc, Machine::Msx, Machine::AtariSt, Machine::Next, Machine::MasterSystem, Machine::GameGear, Machine::Bbc, Machine::Atari2600];

    /// The number kept in a song file.
    pub fn id(self) -> u8 {
        Self::ALL.iter().position(|&m| m == self).unwrap_or(0) as u8
    }

    pub fn from_id(id: u8) -> Option<Machine> {
        Self::ALL.get(usize::from(id)).copied()
    }

    pub fn family(self) -> Family {
        match self {
            Machine::Spectrum128 | Machine::Cpc | Machine::Msx | Machine::AtariSt | Machine::Next => Family::Ay,
            Machine::MasterSystem | Machine::GameGear | Machine::Bbc => Family::Sn,
            Machine::Atari2600 => Family::Tia,
        }
    }

    pub fn tracks(self) -> usize {
        match self {
            Machine::Next => 9,
            Machine::MasterSystem | Machine::GameGear | Machine::Bbc => 4,
            Machine::Atari2600 => 2,
            _ => 3,
        }
    }

    /// Frames a second: 50 on the PAL machines, 60 on the NTSC ones.
    pub fn default_hz(self) -> u8 {
        match self {
            Machine::Msx | Machine::MasterSystem | Machine::GameGear | Machine::Atari2600 => 60,
            _ => 50,
        }
    }

    /// The chip's clock in Hz (for the TIA the colour clock).
    pub fn clock(self) -> u32 {
        use crate::chips::{ay, sn76489, tia};
        match self {
            Machine::Spectrum128 => ay::SPECTRUM_128_CLOCK,
            Machine::Cpc => ay::CPC_CLOCK,
            Machine::Msx => ay::MSX_CLOCK,
            Machine::AtariSt => ay::ATARI_ST_CLOCK,
            Machine::Next => ay::NEXT_CLOCK,
            Machine::MasterSystem | Machine::GameGear => sn76489::SMS_NTSC_CLOCK,
            Machine::Bbc => sn76489::BBC_CLOCK,
            Machine::Atari2600 => tia::NTSC_CLOCK,
        }
    }

    pub fn label(self) -> String {
        match self {
            Machine::Spectrum128 => tr("ZX Spectrum 128, 3 tracks (AY-3-8912)"),
            Machine::Cpc => tr("Amstrad CPC, 3 tracks (AY-3-8912)"),
            Machine::Msx => tr("MSX, 3 tracks (AY-3-8910)"),
            Machine::AtariSt => tr("Atari ST, 3 tracks (YM2149)"),
            Machine::Next => tr("ZX Spectrum Next, 9 tracks (TurboSound)"),
            Machine::MasterSystem => tr("Sega Master System, 4 tracks (SN76489)"),
            Machine::GameGear => tr("Sega Game Gear, 4 tracks (SN76489)"),
            Machine::Bbc => tr("BBC Micro, 4 tracks (SN76489)"),
            Machine::Atari2600 => tr("Atari 2600, 2 tracks (TIA)"),
        }
        .to_string()
    }

    pub fn chip_name(self) -> &'static str {
        match self {
            Machine::AtariSt => "YM2149",
            Machine::Next => "AY-3-8912 x3",
            Machine::Spectrum128 | Machine::Cpc => "AY-3-8912",
            Machine::Msx => "AY-3-8910",
            Machine::Atari2600 => "TIA",
            _ => "SN76489",
        }
    }

    /// A chip core as this machine has it.
    pub fn make_chip(self) -> Box<dyn SoundChip> {
        use crate::chips::{ay, sn76489, tia};
        match self {
            Machine::Spectrum128 => Box::new(ay::Ay::new(ay::Kind::Ay, self.clock(), ay::Stereo::Abc)),
            Machine::Cpc => Box::new(ay::Ay::new(ay::Kind::Ay, self.clock(), ay::Stereo::Acb)),
            Machine::Msx => Box::new(ay::Ay::new(ay::Kind::Ay, self.clock(), ay::Stereo::Mono)),
            Machine::AtariSt => Box::new(ay::Ay::new(ay::Kind::Ym, self.clock(), ay::Stereo::Mono)),
            Machine::Next => Box::new(ay::Ay::turbosound(self.clock(), [ay::Stereo::Abc, ay::Stereo::Acb, ay::Stereo::Bca])),
            Machine::MasterSystem => Box::new(sn76489::Sn76489::new(self.clock(), sn76489::Variant::MasterSystem)),
            Machine::GameGear => Box::new(sn76489::Sn76489::new(self.clock(), sn76489::Variant::GameGear)),
            Machine::Bbc => Box::new(sn76489::Sn76489::new(self.clock(), sn76489::Variant::Bbc)),
            Machine::Atari2600 => Box::new(tia::Tia::new(self.clock())),
        }
    }

    /// The TIA's audio clock; the AY's and SN76489's is the chip clock.
    pub fn tia_audio_clock(self) -> f64 {
        f64::from(self.clock()) / 114.0
    }
}

/// The six kinds of table an instrument has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    Volume,
    Arpeggio,
    Pitch,
    Mix,
    Noise,
    Wave,
}

impl TableKind {
    pub const ALL: [TableKind; 6] = [TableKind::Volume, TableKind::Arpeggio, TableKind::Pitch, TableKind::Mix, TableKind::Noise, TableKind::Wave];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&k| k == self).unwrap_or(0)
    }

    /// The lowest and highest value a step takes.
    pub fn range(self) -> (i16, i16) {
        match self {
            TableKind::Volume => (0, 15),
            TableKind::Arpeggio => (-48, 48),
            TableKind::Pitch => (-128, 127),
            TableKind::Mix => (0, 3),
            TableKind::Noise => (0, 31),
            TableKind::Wave => (0, 15),
        }
    }

    /// What an empty table holds.
    pub fn default_value(self, _family: Family) -> i16 {
        match self {
            TableKind::Volume => 15,
            TableKind::Mix => 1,
            TableKind::Noise => 15,
            // A pure tone: the TIA's divide-by-2 wave; the SN76489's noise: white at the fastest rate.
            TableKind::Wave => 4,
            _ => 0,
        }
    }

    pub fn label(self) -> String {
        match self {
            TableKind::Volume => tr("Volume"),
            TableKind::Arpeggio => tr("Arpeggio"),
            TableKind::Pitch => tr("Pitch"),
            TableKind::Mix => tr("Tone/noise"),
            TableKind::Noise => tr("Noise"),
            TableKind::Wave => tr("Wave"),
        }
        .to_string()
    }

    /// Whether this chip uses the table.
    pub fn used_by(self, family: Family) -> bool {
        match self {
            TableKind::Mix | TableKind::Noise => family == Family::Ay,
            TableKind::Wave => family != Family::Ay,
            _ => true,
        }
    }
}

/// One frame-by-frame table with its loop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub values: Vec<i16>,
    pub loop_start: usize,
    /// One past the loop's last step; the table loops when this is above `loop_start` (and within the table).
    pub loop_end: usize,
}

impl Table {
    pub fn looping(&self) -> bool {
        self.loop_end > self.loop_start && self.loop_end <= self.values.len()
    }

    /// The step after `pos`: on through the table, round its loop, or held on the last.
    pub fn next(&self, pos: usize) -> usize {
        let n = self.values.len();
        if n == 0 {
            return 0;
        }
        let p = pos + 1;
        if self.looping() && pos < self.loop_end && p >= self.loop_end {
            self.loop_start
        } else {
            p.min(n - 1)
        }
    }

    /// The value at `pos`, or `default` for an empty table.
    pub fn at(&self, pos: usize, default: i16) -> i16 {
        self.values.get(pos.min(self.values.len().saturating_sub(1))).copied().unwrap_or(default)
    }

    pub fn set(&mut self, index: usize, value: i16, kind: TableKind) {
        if index >= TABLE_LEN {
            return;
        }
        let (lo, hi) = kind.range();
        if index >= self.values.len() {
            self.values.resize(index + 1, 0);
        }
        self.values[index] = value.clamp(lo, hi);
    }

    pub fn set_loop(&mut self, start: usize, end: usize) {
        let n = self.values.len();
        self.loop_start = start.min(n);
        self.loop_end = end.min(n);
        if self.loop_end <= self.loop_start {
            self.loop_start = 0;
            self.loop_end = 0;
        }
    }

    pub fn truncate(&mut self, len: usize) {
        self.values.truncate(len);
        self.set_loop(self.loop_start, self.loop_end);
    }

    fn from(values: &[i16], loop_start: usize, loop_end: usize) -> Table {
        Table { values: values.to_vec(), loop_start, loop_end }
    }
}

/// The AY's hardware envelope for an instrument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Envelope {
    pub on: bool,
    /// Register 13's shape, 0 to 15.
    pub shape: u8,
    /// `value` is the envelope's period itself; otherwise notes from the track's note.
    pub raw: bool,
    pub value: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    pub name: String,
    pub tables: [Table; 6],
    pub envelope: Envelope,
}

impl Instrument {
    pub fn new(name: &str) -> Instrument {
        Instrument { name: name.chars().take(22).collect(), tables: Default::default(), envelope: Envelope::default() }
    }

    pub fn table(&self, kind: TableKind) -> &Table {
        &self.tables[kind.index()]
    }

    pub fn table_mut(&mut self, kind: TableKind) -> &mut Table {
        &mut self.tables[kind.index()]
    }

    fn with(mut self, kind: TableKind, values: &[i16], loop_start: usize, loop_end: usize) -> Instrument {
        self.tables[kind.index()] = Table::from(values, loop_start, loop_end);
        self
    }
}

/// One track on one row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub note: u8,
    pub instrument: u8,
    /// 0 none, 1 to 16: track volume 0 to 15.
    pub volume: u8,
    pub effect: u8,
    pub param: u8,
}

impl Cell {
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        *self == Cell::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub rows: usize,
    pub cells: Vec<Cell>,
}

impl Pattern {
    pub fn new(rows: usize, tracks: usize) -> Pattern {
        Pattern { rows, cells: vec![Cell::default(); rows * tracks] }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipSong {
    pub machine: Machine,
    pub title: String,
    /// Frames a second.
    pub hz: u8,
    /// Frames to a row.
    pub speed: u8,
    pub instruments: Vec<Instrument>,
    pub patterns: Vec<Pattern>,
    pub order: Vec<u8>,
    /// The order position the song goes back to at its end.
    pub restart: usize,
}

impl ChipSong {
    /// A new song for a machine, with a sensible set of instruments and one empty pattern.
    pub fn new(machine: Machine) -> ChipSong {
        ChipSong { machine, title: String::new(), hz: machine.default_hz(), speed: 6, instruments: starter_instruments(machine), patterns: vec![Pattern::new(64, machine.tracks())], order: vec![0], restart: 0 }
    }

    pub fn tracks(&self) -> usize {
        self.machine.tracks()
    }

    pub fn cell(&self, pattern: usize, row: usize, track: usize) -> Cell {
        self.patterns.get(pattern).and_then(|p| if row < p.rows && track < self.tracks() { p.cells.get(row * self.tracks() + track) } else { None }).copied().unwrap_or_default()
    }

    pub fn cell_mut(&mut self, pattern: usize, row: usize, track: usize) -> Option<&mut Cell> {
        let tracks = self.tracks();
        self.patterns.get_mut(pattern).filter(|p| row < p.rows && track < tracks).and_then(|p| p.cells.get_mut(row * tracks + track))
    }

    pub fn pattern_at(&self, position: usize) -> usize {
        self.order.get(position).map_or(0, |&p| usize::from(p))
    }

    /// The instrument a cell names (1 to 31).
    pub fn instrument(&self, n: u8) -> Option<&Instrument> {
        usize::from(n).checked_sub(1).and_then(|i| self.instruments.get(i))
    }

    /// A pattern in `order` that doesn't exist, or too much: said as a reason.
    pub fn check(&self) -> Result<(), String> {
        if self.order.is_empty() || self.order.len() > MAX_ORDER {
            return Err(tr("The order list must hold 1 to 128 positions.").to_string());
        }
        if self.instruments.len() > MAX_INSTRUMENTS || self.patterns.len() > MAX_PATTERNS || self.patterns.is_empty() {
            return Err(tr("There are too many instruments or patterns.").to_string());
        }
        if self.order.iter().any(|&p| usize::from(p) >= self.patterns.len()) {
            return Err(tr("The order list names a pattern that isn't there.").to_string());
        }
        if self.patterns.iter().any(|p| p.rows == 0 || p.rows > MAX_ROWS || p.cells.len() != p.rows * self.tracks()) {
            return Err(tr("A pattern has a wrong size.").to_string());
        }
        Ok(())
    }

    /// The name of a note: "C-4", "F#2"; "OFF" lets go and "---" is none.
    pub fn note_name(note: u8) -> String {
        const NAMES: [&str; 12] = ["C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-"];
        match note {
            0 => "---".into(),
            NOTE_OFF => "OFF".into(),
            n if n <= MAX_NOTE => format!("{}{}", NAMES[usize::from((n - 1) % 12)], (n - 1) / 12),
            _ => "???".into(),
        }
    }
}

/// An instrument made of volume steps that decay and then stop.
fn decay(from: i16, steps: usize) -> Vec<i16> {
    (0..steps).map(|i| (i32::from(from) - (i as i32 * i32::from(from)) / steps as i32).max(0) as i16).collect()
}

/// The instruments a new song starts with (so there is something to play at once).
pub fn starter_instruments(machine: Machine) -> Vec<Instrument> {
    use TableKind::*;
    let family = machine.family();
    let mut v = vec![
        Instrument::new("Lead").with(Volume, &[15, 15, 14, 13, 12, 12, 11, 11], 4, 8),
        Instrument::new("Bass").with(Volume, &[15, 14, 13, 12, 12], 3, 5).with(Arpeggio, &[0, 0, 12], 0, 0),
        Instrument::new("Pluck").with(Volume, &decay(15, 14), 0, 0).with(Pitch, &[24, 12, 4, 0], 0, 0),
        Instrument::new("Vibrato").with(Volume, &[12, 14, 15, 15], 3, 4).with(Pitch, &[0, 3, 6, 3, 0, -3, -6, -3], 0, 8),
        Instrument::new("Chord").with(Volume, &[15, 13, 12, 12], 2, 4).with(Arpeggio, &[0, 4, 7], 0, 3),
    ];
    match family {
        Family::Ay => {
            v.push(Instrument::new("Hat").with(Volume, &[15, 10, 5, 0], 0, 0).with(Mix, &[2], 0, 0).with(Noise, &[3], 0, 0));
            v.push(Instrument::new("Snare").with(Volume, &[15, 13, 10, 7, 4, 2, 0], 0, 0).with(Mix, &[3, 2], 0, 0).with(Noise, &[12, 14, 18], 0, 0).with(Pitch, &[40, 20, 0], 0, 0));
            let mut buzz = Instrument::new("Buzz bass");
            buzz.envelope = Envelope { on: true, shape: 12, raw: false, value: 0 };
            buzz.tables[Mix.index()] = Table::from(&[0], 0, 0);
            v.push(buzz);
        }
        Family::Sn => {
            v.push(Instrument::new("Hat").with(Volume, &[15, 10, 5, 0], 0, 0).with(Wave, &[4], 0, 0));
            v.push(Instrument::new("Snare").with(Volume, &[15, 13, 10, 7, 4, 2, 0], 0, 0).with(Wave, &[5], 0, 0));
            v.push(Instrument::new("Kick").with(Volume, &[15, 13, 11, 8, 5, 2, 0], 0, 0).with(Wave, &[7], 0, 0));
        }
        Family::Tia => {
            v.push(Instrument::new("Buzz").with(Volume, &[15, 15, 14, 14, 13], 3, 5).with(Wave, &[1], 0, 0));
            v.push(Instrument::new("Hat").with(Volume, &[15, 10, 5, 0], 0, 0).with(Wave, &[8], 0, 0));
            v.push(Instrument::new("Low").with(Volume, &[15, 14, 13, 12], 2, 4).with(Wave, &[6], 0, 0));
        }
    }
    v
}

/// A short tune for a machine, for pictures and for trying the chip out: a lead with a vibrato, a bass, and chords or
/// drums as the chip has tracks.
pub fn demo_song(machine: Machine) -> ChipSong {
    let mut s = ChipSong::new(machine);
    s.title = "Demo tune".into();
    let tracks = machine.tracks();
    let scale = [0u8, 3, 7, 10, 12, 10, 7, 3];
    for row in 0..32usize {
        let step = scale[(row / 2) % 8];
        if row % 2 == 0 {
            let fx = if row % 8 == 4 { (4, 0x46) } else { (0, 0) };
            *s.cell_mut(0, row, 0).unwrap() = Cell { note: 49 + step, instrument: if row % 8 == 4 { 4 } else { 1 }, volume: 0, effect: fx.0, param: fx.1 };
        }
        if tracks > 1 && row % 4 == 0 {
            *s.cell_mut(0, row, 1).unwrap() = Cell { note: 25 + [0, 0, 5, 3][(row / 4) % 4], instrument: 2, ..Cell::default() };
        }
        if tracks > 2 && machine.family() == Family::Ay && machine != Machine::Next {
            if row % 2 == 1 {
                *s.cell_mut(0, row, 2).unwrap() = Cell { note: 40, instrument: 6, ..Cell::default() };
            } else if row % 16 == 0 {
                *s.cell_mut(0, row, 2).unwrap() = Cell { note: 37, instrument: 5, effect: 0, param: 0x47, ..Cell::default() };
            }
        } else if tracks > 2 && row % 16 == 0 {
            *s.cell_mut(0, row, 2).unwrap() = Cell { note: 37, instrument: 5, effect: 0, param: 0x47, ..Cell::default() };
        }
        if machine.family() == Family::Sn && row % 2 == 1 {
            *s.cell_mut(0, row, 3).unwrap() = Cell { note: 1, instrument: if row % 8 == 3 { 7 } else { 6 }, ..Cell::default() };
        }
        if machine == Machine::Next {
            for t in 3..9 {
                if row % 8 == t % 8 {
                    *s.cell_mut(0, row, t).unwrap() = Cell { note: 37 + (t as u8) * 2, instrument: 3, ..Cell::default() };
                }
            }
        }
    }
    s.patterns[0].rows = 32;
    s.patterns[0].cells.truncate(32 * tracks);
    s
}
