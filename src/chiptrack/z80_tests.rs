//! The Z80 player against the replayer: every AY register after every frame, for songs that use every effect and
//! table, long enough to go round.

use super::replay::Replayer;
use super::z80::*;
use super::*;

/// What the AYs of a machine hold, from the writes made to their ports.
#[derive(Default)]
pub(crate) struct Chips {
    pub regs: [[u8; 16]; 3],
    chip: usize,
    reg: usize,
    pub writes: usize,
}

impl Chips {
    pub fn out(&mut self, port: u16, value: u8) {
        match port {
            0xFFFD if value >= 0xF0 => self.chip = usize::from(0xFFu8 - value).min(2),
            0xFFFD => self.reg = usize::from(value & 15),
            0xBFFD => {
                self.regs[self.chip][self.reg] = value;
                self.writes += 1;
            }
            _ => {}
        }
    }
}

/// The player assembled and loaded in a bare Z80.
pub(crate) struct Bare {
    pub z80: crate::sfx::z80::Machine,
    pub asm: crate::asm::Assembly,
    pub chips: Chips,
    seen: usize,
    pub units: usize,
    pub worst: u64,
}

impl Bare {
    pub fn new(song: &ChipSong, target: Target) -> Bare {
        let (source, _) = program_source(song, target).expect("the program is made");
        let asm = crate::gamekit_zx::harness::assemble(&source);
        assert!(asm.ok(), "the player assembles: {:?}", crate::gamekit_zx::harness::problems(&asm));
        let image = asm.image(0x8000, asm.highest().unwrap());
        let z80 = crate::sfx::z80::Machine::with(&image, 0x8000);
        let (_, units, _) = retarget(song, target).unwrap();
        let mut b = Bare { z80, asm, chips: Chips::default(), seen: 0, units, worst: 0 };
        let at = b.sym("ay_init");
        let hl = b.sym("song");
        assert!(b.z80.call(at, 0, hl, 5_000_000), "ay_init returns");
        b.collect();
        b
    }

    pub fn sym(&self, name: &str) -> u16 {
        *self.asm.symbols.get(name).unwrap_or_else(|| panic!("no label {name}")) as u16
    }

    fn collect(&mut self) {
        let outs: Vec<(u64, u16, u8)> = self.z80.bus.outs[self.seen..].to_vec();
        self.seen = self.z80.bus.outs.len();
        for (_, port, value) in outs {
            self.chips.out(port, value);
        }
    }

    /// Plays a frame; the T-states it took.
    pub fn frame(&mut self) -> u64 {
        let at = self.sym("ay_frame");
        let before = self.z80.bus.t;
        assert!(self.z80.call(at, 0, 0, 2_000_000), "ay_frame returns");
        self.collect();
        let t = self.z80.bus.t - before;
        self.worst = self.worst.max(t);
        t
    }

    pub fn byte(&self, label: &str) -> u8 {
        self.z80.bus.memory[usize::from(self.sym(label))]
    }
}

/// The chip registers the replayer's writes leave.
pub(crate) struct Reference {
    pub replayer: Replayer,
    pub regs: [[u8; 16]; 3],
}

impl Reference {
    pub fn new(song: &ChipSong) -> Reference {
        Reference { replayer: Replayer::new(song), regs: [[0; 16]; 3] }
    }
    pub fn frame(&mut self) {
        for (reg, value) in self.replayer.frame() {
            self.regs[usize::from(reg >> 8)][usize::from(reg & 15)] = value;
        }
    }
}

/// Plays `frames` on both and says where they first differ.
pub(crate) fn compare(song: &ChipSong, target: Target, frames: usize) -> Result<Bare, String> {
    let (reference_song, units, _) = retarget(song, target)?;
    let mut bare = Bare::new(song, target);
    let mut reference = Reference::new(&reference_song);
    for f in 0..frames {
        reference.frame();
        bare.frame();
        for u in 0..units {
            for r in 0..14 {
                if bare.chips.regs[u][r] != reference.regs[u][r] {
                    let (p, row) = (reference.replayer.position, reference.replayer.row);
                    let dbg: Vec<String> = ["ay_pos", "ay_row", "ay_tick", "ay_run", "ay_speed", "ay_rows", "ay_flags", "ay_playing", "ay_frames", "ay_t3", "ay_speed"].iter().map(|n| format!("{n}={}", bare.byte(n))).collect();
                    let cur = bare.sym("ay_cursor");
                    let cursor = u16::from(bare.z80.bus.memory[usize::from(cur)]) | u16::from(bare.z80.bus.memory[usize::from(cur) + 1]) << 8;
                    let cell: Vec<u8> = (0..5).map(|i| bare.z80.bus.memory[usize::from(bare.sym("ay_cell")) + i]).collect();
                    for t in 0..units * 3 {
                        let pat = reference_song.pattern_at(p);
                        eprintln!("track {t} rows {}..={}: {:?}", row.saturating_sub(1), row, (row.saturating_sub(1)..=row).map(|r| reference_song.cell(pat, r, t)).collect::<Vec<_>>());
                    }
                    if std::env::var("AYPLAY_WHOLE").is_ok() {
                        for pat in 0..reference_song.patterns.len() {
                            for t in 0..units * 3 {
                                eprintln!("pattern {pat} track {t}: {:?}", (0..reference_song.patterns[pat].rows).map(|r| reference_song.cell(pat, r, t)).filter(|c| !c.is_empty()).map(|c| format!("{}/{}/{}/{:X}{:02X}", c.note, c.instrument, c.volume, c.effect, c.param)).collect::<Vec<_>>());
                            }
                        }
                        eprintln!("order {:?} restart {}", reference_song.order, reference_song.restart);
                        for (n, i) in reference_song.instruments.iter().enumerate() {
                            eprintln!("instrument {}: {:?} {:?}", n + 1, i.tables.iter().map(|t| (&t.values, t.loop_start, t.loop_end)).collect::<Vec<_>>(), i.envelope);
                        }
                    }
                    if std::env::var("AYPLAY_CHAN").is_ok() {
                        for t in 0..units * 3 {
                            let at = usize::from(bare.sym("AY_CHANS")) + t * 32;
                            eprintln!("Z80 channel {t}: {:?}", &bare.z80.bus.memory[at..at + 32]);
                            eprintln!("replayer {t}: {}", reference.replayer.debug_channel(t));
                        }
                    }
                    {
                        let at = usize::from(bare.sym("ay_pitch"));
                        eprintln!("Z80 last pitch (the last voice's) {}", i16::from_le_bytes([bare.z80.bus.memory[at], bare.z80.bus.memory[at + 1]]));
                    }
                    eprintln!("Z80 state: {dbg:?} cursor {cursor:#x} cell {cell:?} song at {:#x}", bare.sym("song"));
                    if std::env::var("AYPLAY_DUMP").is_ok() {
                        let at = usize::from(bare.sym("song"));
                        eprintln!("data: {:?}", &bare.z80.bus.memory[at..at + 200]);
                    }
                    return Err(format!("frame {f} (the replayer is at position {p} row {row}): chip {u} register {r}: the Z80 has {}, the replayer {}\nZ80:      {:?}\nreplayer: {:?}", bare.chips.regs[u][r], reference.regs[u][r], &bare.chips.regs[u][..14], &reference.regs[u][..14]));
                }
            }
        }
    }
    Ok(bare)
}

// ---------- Songs ----------

fn instrument(name: &str, tables: &[(TableKind, &[i16], usize, usize)]) -> Instrument {
    let mut i = Instrument::new(name);
    for &(kind, values, ls, le) in tables {
        *i.table_mut(kind) = Table { values: values.to_vec(), loop_start: ls, loop_end: le };
    }
    i
}

fn put(s: &mut ChipSong, pattern: usize, row: usize, track: usize, note: u8, instrument: u8, volume: u8, effect: u8, param: u8) {
    *s.cell_mut(pattern, row, track).unwrap() = Cell { note, instrument, volume, effect, param };
}

/// A song with every effect, every table with and without loops, both kinds of envelope, a speed change, a jump and
/// a break, and a note delayed and cut.
pub(crate) fn everything(machine: Machine) -> ChipSong {
    let mut s = ChipSong::new(machine);
    s.title = "Every effect".into();
    s.speed = 4;
    let tracks = machine.tracks();
    s.instruments = vec![
        instrument("Plain", &[]),
        instrument("Looped volume", &[(TableKind::Volume, &[15, 14, 12, 9, 6, 8, 10, 12], 3, 8)]),
        instrument("Arp and pitch", &[(TableKind::Volume, &[15, 15, 13], 0, 0), (TableKind::Arpeggio, &[0, 4, 7, 12, -12], 1, 5), (TableKind::Pitch, &[0, 20, 40, 20, 0, -20, -40, -20], 0, 8)]),
        instrument("Hat", &[(TableKind::Volume, &[15, 9, 4, 0], 0, 0), (TableKind::Mix, &[2], 0, 0), (TableKind::Noise, &[3, 5, 8], 0, 0)]),
        instrument("Snare", &[(TableKind::Volume, &[15, 13, 10, 7, 4, 2, 0], 0, 0), (TableKind::Mix, &[3, 2, 2, 1], 1, 4), (TableKind::Noise, &[12, 14, 18, 31], 0, 0), (TableKind::Pitch, &[40, 20, 0], 0, 0)]),
        {
            let mut i = instrument("Buzz", &[(TableKind::Mix, &[0], 0, 0)]);
            i.envelope = Envelope { on: true, shape: 12, raw: false, value: -12 };
            i
        },
        {
            let mut i = instrument("Raw envelope", &[(TableKind::Volume, &[15, 15, 0, 0], 0, 4)]);
            i.envelope = Envelope { on: true, shape: 10, raw: true, value: 700 };
            i
        },
        {
            let mut i = instrument("Odd loop", &[(TableKind::Volume, &[15, 12, 9], 2, 1), (TableKind::Arpeggio, &[3], 0, 5)]);
            i.envelope = Envelope { on: true, shape: 8, raw: true, value: 0 };
            i
        },
    ];
    let row = std::cell::Cell::new(0usize);
    let n = |s: &mut ChipSong, track: usize, note: u8, ins: u8, vol: u8, fx: u8, par: u8| {
        put(s, 0, row.get(), track, note, ins, vol, fx, par);
    };
    // Plain notes, the volume column, arpeggios, slides, portamento, vibrato.
    n(&mut s, 0, 49, 1, 0, 0, 0);
    n(&mut s, 1, 37, 2, 9, 0, 0);
    n(&mut s, 2, 61, 3, 0, 0, 0);
    row.set(2);
    n(&mut s, 0, 0, 0, 0, 0, 0x37);
    n(&mut s, 1, 41, 3, 16, 1, 0x18);
    n(&mut s, 2, 40, 4, 0, 9, 0x07);
    row.set(4);
    n(&mut s, 0, 52, 2, 0, 0, 0x47);
    n(&mut s, 1, 0, 0, 0, 2, 0x25);
    n(&mut s, 2, 64, 3, 0, 0xC, 7);
    row.set(6);
    n(&mut s, 0, 55, 0, 0, 3, 0x20);
    n(&mut s, 1, 0, 0, 0, 0xA, 0x03);
    n(&mut s, 2, 49, 2, 0, 4, 0x58);
    row.set(8);
    n(&mut s, 0, 0, 0, 0, 3, 0x00);
    n(&mut s, 1, 45, 6, 0, 0xA, 0x40);
    n(&mut s, 2, 0, 0, 0, 4, 0x00);
    row.set(10);
    n(&mut s, 0, 47, 7, 0, 0xE, 0xC2);
    n(&mut s, 1, 50, 6, 2, 0xE, 0xD2);
    n(&mut s, 2, NOTE_OFF, 0, 0, 0, 0);
    row.set(12);
    n(&mut s, 0, 60, 6, 0, 0xF, 3);
    n(&mut s, 1, 52, 7, 0, 0xE, 0xC0);
    n(&mut s, 2, 48, 5, 0, 0xD, 0);
    row.set(14);
    n(&mut s, 0, 0, 0, 0, 0x1, 0xFF);
    n(&mut s, 1, 0, 0, 0, 0x2, 0xFF);
    n(&mut s, 2, 70, 9, 20, 0, 0);
    s.patterns[0].rows = 16;
    s.patterns[0].cells.truncate(16 * tracks);
    // A second pattern: a break to the third row, and a jump back to the start of the order.
    let mut p = Pattern::new(8, tracks);
    p.cells[0] = Cell { note: 36, instrument: 5, volume: 0, effect: 0, param: 0 };
    p.cells[tracks + 1] = Cell { note: 50, instrument: 1, volume: 0, effect: 0xD, param: 2 };
    p.cells[4 * tracks] = Cell { note: 60, instrument: 2, volume: 0, effect: 0, param: 0 };
    p.cells[6 * tracks + 2] = Cell { note: 0, instrument: 0, volume: 0, effect: 0xB, param: 0 };
    s.patterns.push(p);
    s.order = vec![0, 1, 0, 1];
    s.restart = 1;
    if tracks == 9 {
        for t in 3..9 {
            put(&mut s, 0, t, t, 40 + t as u8, (t % 7 + 1) as u8, 0, if t % 2 == 0 { 4 } else { 0 }, 0x35);
        }
    }
    s
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

/// A song of random cells, instruments and effects.
pub(crate) fn random_song(seed: u64, machine: Machine) -> ChipSong {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut s = ChipSong::new(machine);
    s.speed = 1 + r.below(7) as u8;
    let tracks = machine.tracks();
    let kinds = [TableKind::Volume, TableKind::Arpeggio, TableKind::Pitch, TableKind::Mix, TableKind::Noise];
    s.instruments.clear();
    for n in 0..1 + r.below(10) {
        let mut i = Instrument::new(&format!("Random {n}"));
        for kind in kinds {
            if r.below(3) == 0 {
                continue;
            }
            let (lo, hi) = kind.range();
            let len = 1 + r.below(12) as usize;
            let values: Vec<i16> = (0..len).map(|_| lo + r.below((hi - lo + 1) as u32) as i16).collect();
            let ls = r.below(len as u32 + 1) as usize;
            let le = r.below(len as u32 + 3) as usize;
            *i.table_mut(kind) = Table { values, loop_start: ls, loop_end: le };
        }
        if r.below(3) == 0 {
            i.envelope = Envelope { on: true, shape: r.below(16) as u8, raw: r.below(2) == 0, value: if r.below(2) == 0 { r.below(1500) as i16 - 100 } else { r.below(120) as i16 - 60 } };
        }
        s.instruments.push(i);
    }
    let count = s.instruments.len() as u32;
    s.patterns.clear();
    for _ in 0..1 + r.below(4) {
        let rows = 4 + r.below(28) as usize;
        let mut p = Pattern::new(rows, tracks);
        for c in &mut p.cells {
            if r.below(3) != 0 {
                continue;
            }
            let note = match r.below(10) {
                0 => NOTE_OFF,
                1 => 0,
                _ => 1 + r.below(96) as u8,
            };
            let effect = [0, 0, 0, 1, 2, 3, 4, 9, 0xA, 0xB, 0xC, 0xD, 0xE, 0xF, 5, 7][r.below(16) as usize];
            let mut param = r.next() as u8;
            if r.below(3) == 0 {
                param = 0;
            }
            if effect == 0xF {
                param = r.below(9) as u8;
            }
            if effect == 0xB || effect == 0xD {
                param = r.below(6) as u8;
            }
            if effect == 0xE {
                param = [0xC0 + r.below(8) as u8, 0xD0 + r.below(8) as u8, 0x10][r.below(3) as usize];
            }
            *c = Cell { note, instrument: if r.below(3) == 0 { 0 } else { r.below(count + 2) as u8 }, volume: if r.below(3) == 0 { r.below(19) as u8 } else { 0 }, effect, param };
        }
        s.patterns.push(p);
    }
    let positions = 1 + r.below(5) as usize;
    s.order = (0..positions).map(|_| r.below(s.patterns.len() as u32) as u8).collect();
    s.restart = r.below(positions as u32) as usize;
    s
}

// ---------- The tests ----------

#[test]
fn the_divider_tables_agree_with_the_replayer_for_every_pitch() {
    for machine in [Machine::Spectrum128, Machine::Next] {
        let table = divider_table(machine).expect("a table that agrees");
        assert_eq!(table.len(), 576);
        for pitch in -50..2700 {
            let want = super::replay::divider(machine, 0, pitch);
            let got = if pitch < 0 {
                4095
            } else if pitch >= 192 * 13 {
                1
            } else {
                let (o, r) = ((pitch / 192) as u32, (pitch % 192) as usize);
                let v = u32::from(table[r * 3]) | u32::from(table[r * 3 + 1]) << 8 | u32::from(table[r * 3 + 2]) << 16;
                let w = v >> 8;
                let d = ((w >> (o + 2)) + 1) >> 1;
                if d >= 4096 { 4095 } else { d.max(1) as u16 }
            };
            assert_eq!(got, want, "{machine:?} pitch {pitch}");
        }
    }
}

#[test]
fn the_player_assembles_and_its_data_is_the_same_as_source_or_binary() {
    let song = everything(Machine::Spectrum128);
    let (song, units, _) = retarget(&song, Target::Spectrum128).unwrap();
    let l = layout(&song, units, "song");
    // The source assembled at an address gives the bytes the binary form has there.
    let source = format!("        org     $9000\n{}", l.asm());
    let assembly = crate::gamekit_zx::harness::assemble(&source);
    assert!(assembly.ok(), "{:?}", crate::gamekit_zx::harness::problems(&assembly));
    let made = assembly.image(0x9000, 0x9000 + l.len() as i64);
    assert_eq!(made, l.binary(0x9000));
}

#[test]
fn every_effect_and_table_is_what_the_replayer_does_on_the_128() {
    let bare = compare(&everything(Machine::Spectrum128), Target::Spectrum128, 1500).unwrap_or_else(|e| panic!("{e}"));
    assert!(bare.chips.writes > 500);
    println!("worst frame of the every-effect song: {} T-states", bare.worst);
}

#[test]
fn every_effect_and_table_is_what_the_replayer_does_on_the_nexts_three() {
    let bare = compare(&everything(Machine::Next), Target::Next, 1500).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bare.units, 3);
    println!("worst frame of the Next's every-effect song: {} T-states", bare.worst);
}

#[test]
fn the_demo_song_and_the_starter_instruments_agree() {
    if std::env::var("AYPLAY_COST").is_ok() {
        let mut bare = Bare::new(&demo_song(Machine::Spectrum128), Target::Spectrum128);
        let times: Vec<u64> = (0..400).map(|_| bare.frame()).collect();
        let mut sorted = times.clone();
        sorted.sort();
        // Where a steady frame's time goes, by routine.
        let mut labels: Vec<(i64, String)> = bare.asm.symbols.iter().filter(|(n, a)| n.starts_with("ay_") && **a >= 0x8000 && !n.starts_with("ay_vars")).map(|(n, a)| (*a, n.clone())).collect();
        labels.sort();
        let at = bare.sym("ay_frame");
        let mut spent: std::collections::BTreeMap<String, u64> = Default::default();
        {
            let regs = &mut bare.z80.cpu.regs;
            regs.set_sp(0xFF00 - 2);
            regs.set_pc(at);
        }
        bare.z80.bus.memory[0xFF00 - 2] = 0;
        bare.z80.bus.memory[0xFF00 - 1] = 0;
        while bare.z80.cpu.regs.get_pc() != 0 {
            let pc = i64::from(bare.z80.cpu.regs.get_pc());
            let t0 = bare.z80.bus.t;
            bare.z80.cpu.emulate(&mut bare.z80.bus);
            let name = labels.iter().rev().find(|(a, _)| *a <= pc).map_or("?".to_string(), |l| l.1.clone());
            *spent.entry(name).or_default() += bare.z80.bus.t - t0;
        }
        eprintln!("time by routine in one frame: {spent:?}");
        eprintln!("demo: min {} median {} p90 {} max {}; the first frames {:?}; the dearest at {:?}", sorted[0], sorted[200], sorted[360], sorted[399], &times[..8], times.iter().enumerate().filter(|(_, t)| **t > 12000).map(|(i, t)| (i, *t)).take(10).collect::<Vec<_>>());
    }
    for machine in [Machine::Spectrum128, Machine::Cpc, Machine::Msx, Machine::AtariSt] {
        let bare = compare(&demo_song(machine), Target::Spectrum128, 800).unwrap_or_else(|e| panic!("{machine:?}: {e}"));
        println!("{machine:?} demo: worst frame {} T-states", bare.worst);
    }
    compare(&demo_song(Machine::Next), Target::Next, 800).unwrap_or_else(|e| panic!("{e}"));
    // A song for three tracks on the Next plays on its first AY; a nine track song on the 128 plays its first three.
    compare(&demo_song(Machine::Spectrum128), Target::Next, 400).unwrap_or_else(|e| panic!("{e}"));
    compare(&demo_song(Machine::Next), Target::Spectrum128, 400).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn random_songs_agree_with_the_replayer() {
    let mut worst = 0;
    for seed in 1..=400u64 {
        let (machine, target) = if seed % 3 == 0 { (Machine::Next, Target::Next) } else { (Machine::Spectrum128, Target::Spectrum128) };
        let song = random_song(seed, machine);
        let bare = compare(&song, target, 700).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        worst = worst.max(bare.worst);
    }
    println!("worst frame over the random songs: {worst} T-states");
}

#[test]
fn a_song_goes_round_at_its_restart_and_the_player_says_so() {
    let mut s = song_one_row_each();
    s.restart = 0;
    let mut bare = Bare::new(&s, Target::Spectrum128);
    assert_eq!(bare.byte("ay_looped"), 0);
    for _ in 0..400 {
        bare.frame();
    }
    assert_eq!(bare.byte("ay_looped"), 1);
}

fn song_one_row_each() -> ChipSong {
    let mut s = ChipSong::new(Machine::Spectrum128);
    s.speed = 2;
    s.patterns[0].rows = 4;
    s.patterns[0].cells.truncate(12);
    put(&mut s, 0, 0, 0, 49, 1, 0, 0, 0);
    s
}

#[test]
fn stopping_silences_the_chip_and_pausing_goes_on_where_it_was() {
    let song = everything(Machine::Spectrum128);
    let (reference_song, _, _) = retarget(&song, Target::Spectrum128).unwrap();
    let mut bare = Bare::new(&song, Target::Spectrum128);
    let mut reference = Reference::new(&reference_song);
    for _ in 0..60 {
        reference.frame();
        bare.frame();
    }
    let pause = bare.sym("ay_pause");
    let resume = bare.sym("ay_resume");
    assert!(bare.z80.call(pause, 0, 0, 100_000));
    bare.collect();
    assert_eq!(&bare.chips.regs[0][8..11], &[0, 0, 0], "silent while paused");
    assert_eq!(bare.chips.regs[0][7], 0x3F);
    for _ in 0..10 {
        bare.frame();
    }
    assert_eq!(&bare.chips.regs[0][8..11], &[0, 0, 0], "frames do nothing while paused");
    assert!(bare.z80.call(resume, 0, 0, 100_000));
    bare.collect();
    for f in 0..200 {
        reference.frame();
        bare.frame();
        for r in 0..13 {
            assert_eq!(bare.chips.regs[0][r], reference.regs[0][r], "after the pause, frame {f} register {r}");
        }
    }
    let stop = bare.sym("ay_stop");
    assert!(bare.z80.call(stop, 0, 0, 100_000));
    bare.collect();
    assert_eq!(&bare.chips.regs[0][8..11], &[0, 0, 0]);
    assert_eq!(bare.byte("ay_playing"), 0);
}

#[test]
fn the_player_s_size_and_worst_frames_are_known() {
    let (source, _) = program_source(&everything(Machine::Spectrum128), Target::Spectrum128).unwrap();
    let asm = crate::gamekit_zx::harness::assemble(&source);
    let start = *asm.symbols.get("ay_init").unwrap();
    let end = *asm.symbols.get("ay_end").unwrap();
    let code = *asm.symbols.get("ay_amptab").unwrap() - start;
    let tables = end - *asm.symbols.get("ay_amptab").unwrap();
    println!("the player: {code} bytes of code, {tables} bytes of tables");
    let ws = *asm.symbols.get("AY_WS_SIZE").unwrap();
    assert_eq!(ws as usize, WORKSPACE_SIZE);
}

#[test]
fn a_song_saved_as_a_128_tape_loads_and_plays_on_the_built_in_128k() {
    use crate::running::{Format, Machine as Spectrum, Runnable};
    let song = everything(Machine::Spectrum128);
    let (tap, source, _) = tape(&song, "song").expect("a tape");
    let asm = crate::gamekit_zx::harness::assemble(&source);
    let frames_at = *asm.symbols.get("ay_frames").unwrap() as u16;
    let run = Runnable { machine: Spectrum::Spectrum128, format: Format::Tap, name: "song.tap".into(), bytes: std::sync::Arc::new(tap) };
    let mut built = crate::zx_machine::BuiltIn::start(&run).unwrap();
    built.ports().on = true;
    // The 128 loads through its menu, which takes a while.
    for _ in 0..3000 {
        built.frame().unwrap();
    }
    let n = usize::from(built.peek(frames_at)) | usize::from(built.peek(frames_at + 1)) << 8;
    assert!(n > 100, "the song is playing ({n} frames)");
    let (reference_song, _, _) = retarget(&song, Target::Spectrum128).unwrap();
    let mut reference = Reference::new(&reference_song);
    for _ in 0..n {
        reference.frame();
    }
    let ay = built.ports().ay;
    for r in 0..14 {
        assert_eq!(ay[r], reference.regs[0][r], "register {r} after {n} frames");
    }
}
