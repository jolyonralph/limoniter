//! ZX Spectrum `.ay` files (the ZXAYEMUL format, with the Amstrad CPC's variant): each song's Z80 code and data
//! are loaded at their addresses in 64K, its init routine is run, and its interrupt routine called 50 times a
//! second, with the AY at the Spectrum 128's clock (or the CPC's). The AY's writes are taken from the OUTs the code
//! makes, at the time they're made.

use super::{DEFAULT_LENGTH, Engine, FADE, Info, SongInfo, Setup, Write};
use crate::chips::ay::{Ay, CPC_CLOCK, Kind, SPECTRUM_128_CLOCK, Stereo};
use rustzx_z80::{Z80, Z80Bus};

struct Song {
    name: String,
    /// Frames (50 a second) it plays for, and its fade; 0 for not known.
    length: u16,
    fade: u16,
    hi: u8,
    lo: u8,
    stack: u16,
    init: u16,
    interrupt: u16,
    blocks: Vec<(u16, Vec<u8>)>,
}

pub struct AyFile {
    cpc: bool,
    author: String,
    misc: String,
    first: usize,
    songs: Vec<Song>,
}

fn be16(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]])).ok_or_else(|| crate::i18n::tr("The AY file stops before the end of its header.").to_string())
}

/// The place a relative 16-bit pointer at `at` points to.
fn rel(b: &[u8], at: usize) -> Result<usize, String> {
    let off = be16(b, at)? as i16;
    let target = at as i64 + i64::from(off);
    usize::try_from(target).ok().filter(|&t| t <= b.len()).ok_or_else(|| crate::i18n::tr("The AY file has a pointer outside itself.").to_string())
}

fn string(b: &[u8], at: usize) -> String {
    let rest = b.get(at..).unwrap_or_default();
    let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
    super::tidy(&rest[..end].iter().map(|&c| char::from(c)).collect::<String>())
}

impl AyFile {
    pub fn read(b: &[u8]) -> Result<AyFile, String> {
        if b.len() < 20 || &b[..4] != b"ZXAY" {
            return Err(crate::i18n::tr("This isn't an AY file: it doesn't start with ZXAY.").into());
        }
        let cpc = match &b[4..8] {
            b"EMUL" => false,
            b"CPCF" => true,
            _ => return Err(crate::i18n::tr("This AY file isn't for the ZX Spectrum or the Amstrad CPC.").into()),
        };
        let author = string(b, rel(b, 12)?);
        let misc = string(b, rel(b, 14)?);
        let count = usize::from(b[16]) + 1;
        let first = usize::from(b[17]).min(count - 1);
        let table = rel(b, 18)?;
        let mut songs = Vec::new();
        for i in 0..count {
            let entry = table + 4 * i;
            let name = string(b, rel(b, entry)?);
            let d = rel(b, entry + 2)?;
            let points = rel(b, d + 10)?;
            let mut blocks = Vec::new();
            let mut at = rel(b, d + 12)?;
            loop {
                let address = be16(b, at)?;
                if address == 0 || blocks.len() > 64 {
                    break;
                }
                let length = usize::from(be16(b, at + 2)?);
                let from = rel(b, at + 4)?;
                let end = (from + length).min(b.len());
                blocks.push((address, b[from.min(end)..end].to_vec()));
                at += 6;
            }
            songs.push(Song { name, length: be16(b, d + 4)?, fade: be16(b, d + 6)?, hi: *b.get(d + 8).unwrap_or(&0), lo: *b.get(d + 9).unwrap_or(&0), stack: be16(b, points)?, init: be16(b, points + 2)?, interrupt: be16(b, points + 4)?, blocks });
        }
        Ok(AyFile { cpc, author, misc, first, songs })
    }

    fn seconds(song: &Song) -> Option<f64> {
        (song.length > 0).then(|| f64::from(song.length) / 50.0)
    }

    pub fn info(&self) -> Info {
        let mut rows = vec![(crate::i18n::tr("Machine").to_string(), if self.cpc { "Amstrad CPC" } else { "ZX Spectrum 128" }.to_string())];
        if !self.misc.is_empty() {
            rows.push((crate::i18n::tr("Comment").to_string(), self.misc.clone()));
        }
        let songs = self.songs.iter().map(|s| SongInfo { name: if s.name.is_empty() { crate::i18n::tr("Song").to_string() } else { s.name.clone() }, seconds: Self::seconds(s) }).collect();
        let title = if self.songs.len() == 1 { self.songs[0].name.clone() } else { self.misc.clone() };
        Info { format: crate::i18n::tr("ZX Spectrum AY").to_string(), title, author: self.author.clone(), rows, songs, start: self.first, notes: Vec::new(), is_sid: false }
    }

    pub fn setup(&self, song: usize) -> Result<Setup, String> {
        let s = self.songs.get(song).ok_or(crate::i18n::tr("There's no such song in this file."))?;
        let (clock, z80_clock, frame) = if self.cpc { (CPC_CLOCK, 4_000_000.0, 80_000u64) } else { (SPECTRUM_128_CLOCK, 3_546_900.0, 70_908) };
        let chip = Ay::new(Kind::Ay, clock, Stereo::Abc);
        let mut engine = AyEngine { cpu: Z80::default(), bus: Bus::new(), cpc: self.cpc, z80_clock, frame, next: 0, selected: 0, data: 0, song: Song { name: String::new(), length: 0, fade: 0, hi: s.hi, lo: s.lo, stack: s.stack, init: s.init, interrupt: s.interrupt, blocks: s.blocks.clone() } };
        engine.boot();
        let limit = match Self::seconds(s) {
            Some(len) => (len, (f64::from(s.fade) / 50.0).max(1.0)),
            None => (DEFAULT_LENGTH, FADE),
        };
        Ok(Setup { chips: vec![Box::new(chip)], pans: vec![(1.0, 1.0)], engine: Box::new(engine), limit: Some(limit), length: Some(limit.0) })
    }
}

struct Bus {
    memory: Vec<u8>,
    t: u64,
    outs: Vec<(u64, u16, u8)>,
    int_until: u64,
    halted: bool,
}

impl Bus {
    fn new() -> Bus {
        Bus { memory: vec![0; 0x10000], t: 0, outs: Vec::new(), int_until: 0, halted: false }
    }
}

impl Z80Bus for Bus {
    fn read_internal(&mut self, addr: u16) -> u8 {
        self.memory[usize::from(addr)]
    }
    fn write_internal(&mut self, addr: u16, data: u8) {
        self.memory[usize::from(addr)] = data;
    }
    fn wait_mreq(&mut self, _addr: u16, clk: usize) {
        self.t += clk as u64;
    }
    fn wait_no_mreq(&mut self, _addr: u16, clk: usize) {
        self.t += clk as u64;
    }
    fn wait_internal(&mut self, clk: usize) {
        self.t += clk as u64;
    }
    fn read_io(&mut self, _port: u16) -> u8 {
        self.t += 4;
        0xFF
    }
    fn write_io(&mut self, port: u16, data: u8) {
        self.outs.push((self.t, port, data));
        self.t += 4;
    }
    fn read_interrupt(&mut self) -> u8 {
        0xFF
    }
    fn reti(&mut self) {}
    fn halt(&mut self, halted: bool) {
        self.halted = halted;
    }
    fn int_active(&self) -> bool {
        self.t < self.int_until
    }
    fn nmi_active(&self) -> bool {
        false
    }
    fn pc_callback(&mut self, _addr: u16) {}
}

struct AyEngine {
    cpu: Z80,
    bus: Bus,
    cpc: bool,
    z80_clock: f64,
    frame: u64,
    /// T-states at the end of the stretch being run.
    next: u64,
    selected: u8,
    /// The CPC's PPI port A: what's been put there for the AY.
    data: u8,
    song: Song,
}

impl AyEngine {
    /// Memory as the format's player sets it, and the registers.
    fn boot(&mut self) {
        let s = &self.song;
        let m = &mut self.bus.memory;
        m.fill(0);
        m[..0x100].fill(0xC9);
        m[0x100..0x4000].fill(0xFF);
        m[0x38] = 0xFB;
        m[0x39] = 0xC9;
        for (address, bytes) in &s.blocks {
            let at = usize::from(*address);
            let n = bytes.len().min(0x10000 - at);
            m[at..at + n].copy_from_slice(&bytes[..n]);
        }
        let init = if s.init == 0 { s.blocks.first().map_or(0, |b| b.0) } else { s.init };
        // The player: DI, LD SP, CALL init, then EI, HALT, CALL interrupt, JR back, as the format has it.
        let mut code = vec![0xF3, 0x31, s.stack as u8, (s.stack >> 8) as u8, 0xCD, init as u8, (init >> 8) as u8];
        if s.interrupt != 0 {
            code.extend_from_slice(&[0xED, 0x56]);
        } else {
            code.extend_from_slice(&[0x00, 0x00]);
        }
        code.extend_from_slice(&[0xFB, 0x76]);
        if s.interrupt != 0 {
            code.extend_from_slice(&[0xCD, s.interrupt as u8, (s.interrupt >> 8) as u8]);
        } else {
            code.extend_from_slice(&[0x00, 0x00, 0x00]);
        }
        code.extend_from_slice(&[0x18, 0xF9]);
        m[..code.len()].copy_from_slice(&code);
        self.cpu = Z80::default();
        let r = &mut self.cpu.regs;
        let all = u16::from(s.hi) << 8 | u16::from(s.lo);
        r.set_af(all);
        r.set_bc(all);
        r.set_de(all);
        r.set_hl(all);
        r.set_ix(all);
        r.set_iy(all);
        r.set_i(3);
        r.set_sp(s.stack);
        r.set_pc(0);
        self.bus.t = 0;
        self.bus.outs.clear();
        self.bus.halted = false;
        self.next = 0;
        self.selected = 0;
        self.data = 0;
    }
}

impl Engine for AyEngine {
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64> {
        let base = self.next;
        self.next += self.frame;
        self.bus.int_until = self.bus.t.max(base) + 32;
        self.bus.outs.clear();
        while self.bus.t < self.next {
            self.cpu.emulate(&mut self.bus);
        }
        for &(t, port, value) in &self.bus.outs {
            let at = t.saturating_sub(base) as f64 / self.z80_clock;
            let hi = (port >> 8) as u8;
            if self.cpc {
                match hi {
                    0xF4 => self.data = value,
                    0xF6 => match value >> 6 {
                        3 => self.selected = self.data & 15,
                        2 => out.push(Write { at, chip: 0, reg: u16::from(self.selected), val: self.data }),
                        _ => {}
                    },
                    _ => {}
                }
            } else if port & 0xC002 == 0xC000 {
                self.selected = value & 15;
            } else if port & 0xC002 == 0x8000 {
                out.push(Write { at, chip: 0, reg: u16::from(self.selected), val: value });
            }
        }
        Some(self.frame as f64 / self.z80_clock)
    }

    fn restart(&mut self) {
        self.boot();
    }
}
