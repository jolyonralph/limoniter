//! The AA chips joined up with their memory, which is 32 bits wide: a clock of the chip bus at a time.

use super::lisa::{Lisa, Pins};
use crate::agnus::{self, Agnus, LAST_CLOCK, Owner};
use crate::board::Lines;
use crate::chip::{Chip, Set};
use crate::denise::{self, PIXELS};
use crate::paula::{self, Paula};
use crate::reg::NONE;

/// A whole line, in super-high resolution pixels, and the most lines a program's own beam is shown for.
pub const WIDTH: usize = (LAST_CLOCK as usize + 1) * PIXELS;
pub const HEIGHT: usize = 640;

/// What the processor asks of the chip bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadMemory(u32),
    /// The longword at an address, and which of its bits to change.
    WriteMemory(u32, u32, u32),
    ReadRegister(u16),
    WriteRegister(u16, u16),
}

#[derive(limoniter_kept::Kept)]
pub struct Board {
    pub alice: Agnus,
    pub lisa: Lisa,
    pub paula: Paula,
    pub lines: Lines,
    pub memory: Vec<u32>,
    /// The picture being drawn, a line of the beam to each row.
    pub picture: Vec<u32>,
    /// Colour clocks since it was made.
    pub clocks: u64,
    /// What each register was last written with, for a debugger.
    pub held: [u16; 256],
}

impl Board {
    /// With two megabytes, and the AA chips.
    pub fn new(ntsc: bool) -> Board {
        Board::with(Set::Aa, ntsc, 2)
    }

    /// With one or two megabytes, and either those or an A3000's, which are ECS's on the same bus.
    pub fn with(set: Set, ntsc: bool, megabytes: usize) -> Board {
        Board {
            alice: Agnus::new(ntsc, set),
            lisa: Lisa::new(set != Set::Aa),
            paula: Paula::default(),
            lines: Lines::default(),
            memory: vec![0; megabytes << 18],
            picture: vec![0; WIDTH * HEIGHT],
            clocks: 0,
            held: [0; 256],
        }
    }

    /// A register as it is (see `debug::Debugged::chip_register`).
    pub fn register(&self, offset: u16) -> u16 {
        let (by, bits) = crate::debug::read_by(offset & 0x1FE);
        let read = self.alice.read(by).or_else(|| self.lisa.read(by)).or_else(|| self.paula.read(by));
        read.map_or(self.held[usize::from(offset >> 1 & 0xFF)], |word| word & bits as u16)
    }

    /// The reset line: the chips start again, and the memory and what's plugged in stay as they are.
    pub fn reset(&mut self) {
        self.held = [0; 256];
        let (joy, genlock, pot_lines) = (self.lisa.joy, self.lisa.genlock, self.paula.pot_lines);
        self.alice = Agnus::new(self.alice.wired_ntsc(), self.alice.set());
        self.alice.genlock = genlock;
        self.lisa = Lisa::new(self.lisa.older);
        (self.lisa.joy, self.lisa.genlock) = (joy, genlock);
        self.paula = Paula::default();
        self.paula.pot_lines = pot_lines;
    }

    pub fn long(&self, address: u32) -> usize {
        address as usize >> 2 & (self.memory.len() - 1)
    }

    pub fn word(&self, address: u32) -> u16 {
        (self.memory[self.long(address)] >> (16 - (address & 2) * 8)) as u16
    }

    pub fn put_word(&mut self, address: u32, word: u16) {
        let up = 16 - (address & 2) * 8;
        let at = self.long(address);
        let long = &mut self.memory[at];
        *long = *long & !(0xFFFF << up) | u32::from(word) << up;
    }

    /// One clock. What the processor wants is done if no chip has the bus, with what's read; else it waits.
    pub fn clock(&mut self, wanted: Option<Access>) -> (Option<u32>, agnus::Out) {
        let out = self.alice.out();
        let paula_out = self.paula.out();
        // Lisa's pixels are those of the clock before.
        let (v, h) = self.alice.beam();
        let at = (usize::from(v) * WIDTH + usize::from(h) * PIXELS).wrapping_sub(PIXELS);
        if let Some(row) = self.picture.get_mut(at..at.wrapping_add(PIXELS)) {
            row.copy_from_slice(&self.lisa.out().pixels);
        }
        let mut answer = None;
        let mut wide = None;
        let (rga, data) = if out.read {
            let first = self.word(out.address);
            wide = match out.words {
                1 => None,
                2 => Some(u64::from(self.memory[self.long(out.address)]) << 32),
                _ => Some(u64::from(self.memory[self.long(out.address)]) << 32 | u64::from(self.memory[self.long(out.address + 4)])),
            };
            if out.words == 1 {
                wide = Some(u64::from(first) << 48);
            }
            (out.rga, first)
        } else if let Some(word) = out.write {
            self.put_word(out.address, word);
            (out.rga, word)
        } else if out.keep {
            let word = self.paula.read(out.rga).unwrap_or(0xFFFF);
            self.put_word(out.address, word);
            (out.rga, word)
        } else if out.owner != Owner::Free {
            (out.rga, 0xFFFF)
        } else {
            match wanted {
                Some(Access::ReadMemory(address)) => {
                    answer = Some(self.memory[self.long(address)]);
                    (NONE, 0xFFFF)
                }
                Some(Access::WriteMemory(address, data, mask)) => {
                    let at = self.long(address);
                    let long = &mut self.memory[at];
                    *long = *long & !mask | data & mask;
                    answer = Some(data);
                    (NONE, 0xFFFF)
                }
                Some(Access::ReadRegister(rga)) => {
                    answer = Some(u32::from(self.alice.read(rga).or_else(|| self.lisa.read(rga)).or_else(|| self.paula.read(rga)).unwrap_or(0xFFFF)));
                    self.paula.was_read(rga);
                    self.lisa.was_read(rga);
                    (NONE, 0xFFFF)
                }
                Some(Access::WriteRegister(rga, data)) => {
                    answer = Some(u32::from(data));
                    (rga & 0x1FE, data)
                }
                None => (NONE, 0xFFFF),
            }
        };
        self.held[usize::from(rga >> 1 & 0xFF)] = data;
        let paula_in = paula::In {
            rga,
            data,
            disk_word_taken: out.keep,
            vertical_blank: out.vertical_blank,
            blitter_done: out.blitter_done,
            ports: self.lines.ports,
            external: self.lines.external,
            disk_bit: self.lines.disk_bit,
        };
        self.alice.clock_from(&agnus::In { rga, data, turns: paula_out.turns, waiting: wanted.is_some() && answer.is_none() }, out);
        // A word written by the processor or the copper is on the whole of the bus.
        let wide = wide.unwrap_or(u64::from(data) * 0x1_0001_0001_0001);
        self.lisa.clock(&Pins { bus: denise::In { rga, data }, wide });
        self.paula.clock(&paula_in);
        self.clocks += 1;
        (answer, out)
    }

    /// The rest of a disk write done at once.
    pub fn rush_disk(&mut self, put: impl FnMut(bool)) {
        let mut paula = self.paula;
        paula.rush_disk(|| { let at = self.alice.next_disk_word(); self.word(at) }, put);
        self.paula = paula;
    }

    /// The rest of a disk read done at once (see `Paula::hurry_disk`).
    pub fn hurry_disk(&mut self, most: usize, bit: impl FnMut() -> Option<bool>) {
        let mut words = Vec::new();
        self.paula.hurry_disk(most, bit, |word| words.push(word));
        for word in words {
            let address = self.alice.next_disk_word();
            self.put_word(address, word);
        }
    }

    /// On to the start of the next frame.
    pub fn frame(&mut self) {
        loop {
            self.clock(None);
            if self.alice.beam() == (0, 0) {
                return;
            }
        }
    }

    /// The colour drawn at a line of the beam and a super-high resolution pixel, four of which are one of DIWSTRT's.
    pub fn pixel(&self, line: usize, x: usize) -> u32 {
        self.picture[line * WIDTH + x]
    }
}
