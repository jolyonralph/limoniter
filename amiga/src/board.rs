//! The chips joined up with their memory: the chip bus, a clock at a time.

use crate::agnus::{self, Agnus, LAST_CLOCK, Owner};
use crate::chip::{Chip, Set};
use crate::denise::{self, Denise, PIXELS};
use crate::paula::{self, Paula};
use crate::reg::NONE;

/// A whole line as Denise makes it, blanking and all, in super-high resolution pixels.
pub const WIDTH: usize = (LAST_CLOCK as usize + 1) * PIXELS;
pub const HEIGHT: usize = 313;

/// What the processor asks of the chip bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadMemory(u32),
    /// With the bytes to change: 0xFF00 the one at the even address, 0x00FF the other, 0xFFFF both.
    WriteMemory(u32, u16, u16),
    ReadRegister(u16),
    WriteRegister(u16, u16),
}

/// The pins of each chip in one clock, as they were.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub agnus_out: agnus::Out,
    pub agnus_in: agnus::In,
    pub denise_in: denise::In,
    pub denise_out: denise::Out,
    pub paula_in: paula::In,
    pub paula_out: paula::Out,
}

/// The lines from outside the chips: the CIAs' and the disk drive's.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Lines {
    pub ports: bool,
    pub external: bool,
    pub disk_bit: Option<bool>,
}

#[derive(limoniter_kept::Kept)]
pub struct Board {
    pub agnus: Agnus,
    pub denise: Denise,
    pub paula: Paula,
    pub lines: Lines,
    pub memory: Vec<u16>,
    /// The picture being drawn, a line of the beam to each row.
    pub picture: Vec<u16>,
    /// Colour clocks since it was made.
    pub clocks: u64,
    /// What each register was last written with, for a debugger.
    pub held: [u16; 256],
}

/// Half a megabyte is all the first Agnus reaches. The A500s with one had the next, beside a Denise of the old kind.
fn agnus_for(set: Set, kilobytes: usize) -> Set {
    if kilobytes > 512 { set.max(Set::Ecs) } else { set }
}

impl Board {
    /// A PAL or NTSC board with so many kilobytes of chip RAM: 256 or more, doubling.
    pub fn new(ntsc: bool, kilobytes: usize) -> Board {
        Board::with(Set::Ecs, ntsc, kilobytes)
    }

    pub fn with(set: Set, ntsc: bool, kilobytes: usize) -> Board {
        assert!(kilobytes.is_power_of_two() && (256..=2048).contains(&kilobytes));
        let mut denise = Denise::default();
        denise.set = set;
        Board { agnus: Agnus::new(ntsc, agnus_for(set, kilobytes)), denise, paula: Paula::default(), lines: Lines::default(), memory: vec![0; kilobytes * 512], picture: vec![0; WIDTH * HEIGHT], clocks: 0, held: [0; 256] }
    }

    /// A register as it is (see `debug::Debugged::chip_register`).
    pub fn register(&self, offset: u16) -> u16 {
        let (by, bits) = crate::debug::read_by(offset & 0x1FE);
        let read = self.agnus.read(by).or_else(|| self.denise.read(by)).or_else(|| self.paula.read(by));
        read.map_or(self.held[usize::from(offset >> 1 & 0xFF)], |word| word & bits as u16)
    }

    /// The reset line: the chips start again, and the memory and what's plugged in stay as they are.
    pub fn reset(&mut self) {
        self.held = [0; 256];
        let (joy, pot_lines) = (self.denise.joy, self.paula.pot_lines);
        let set = self.denise.set;
        self.agnus = Agnus::new(self.agnus.wired_ntsc(), self.agnus.set());
        self.denise = Denise::default();
        (self.denise.set, self.denise.joy) = (set, joy);
        self.paula = Paula::default();
        self.paula.pot_lines = pot_lines;
    }

    fn word(&self, address: u32) -> usize {
        address as usize >> 1 & (self.memory.len() - 1)
    }

    /// One clock. What the processor wants is done if no chip has the bus, with the word read; else it waits.
    pub fn clock(&mut self, wanted: Option<Access>) -> (Option<u16>, Seen) {
        let agnus_out = self.agnus.out();
        let denise_out = self.denise.out();
        let paula_out = self.paula.out();
        // Denise's pixels are those of the clock before.
        let (v, h) = self.agnus.beam();
        if (v, h) != (0, 0) {
            // In a line's first clock, that's the end of the line above.
            let at = (usize::from(v) * WIDTH + usize::from(h) * PIXELS) - PIXELS;
            // A program can put the beam past the last line, where nothing's seen.
            if let Some(row) = self.picture.get_mut(at..at + PIXELS) {
                row.copy_from_slice(&denise_out.pixels);
            }
        }
        let mut answer = None;
        let (rga, data) = if agnus_out.read {
            (agnus_out.rga, self.memory[self.word(agnus_out.address)])
        } else if let Some(word) = agnus_out.write {
            let at = self.word(agnus_out.address);
            self.memory[at] = word;
            (agnus_out.rga, word)
        } else if agnus_out.keep {
            let word = self.paula.read(agnus_out.rga).unwrap_or(0xFFFF);
            let at = self.word(agnus_out.address);
            self.memory[at] = word;
            (agnus_out.rga, word)
        } else if agnus_out.owner != Owner::Free {
            (agnus_out.rga, 0xFFFF)
        } else {
            match wanted {
                Some(Access::ReadMemory(address)) => {
                    answer = Some(self.memory[self.word(address)]);
                    (NONE, 0xFFFF)
                }
                Some(Access::WriteMemory(address, data, bytes)) => {
                    let at = self.word(address);
                    self.memory[at] = self.memory[at] & !bytes | data & bytes;
                    answer = Some(data);
                    (NONE, 0xFFFF)
                }
                // A register that can't be read leaves the bus as it was, floating high.
                Some(Access::ReadRegister(rga)) => {
                    answer = Some(self.agnus.read(rga).or_else(|| self.denise.read(rga)).or_else(|| self.paula.read(rga)).unwrap_or(0xFFFF));
                    self.paula.was_read(rga);
                    self.denise.was_read(rga);
                    (NONE, 0xFFFF)
                }
                Some(Access::WriteRegister(rga, data)) => {
                    answer = Some(data);
                    (rga & 0x1FE, data)
                }
                None => (NONE, 0xFFFF),
            }
        };
        self.held[usize::from(rga >> 1 & 0xFF)] = data;
        let paula_in = paula::In {
            rga,
            data,
            disk_word_taken: agnus_out.keep,
            vertical_blank: agnus_out.vertical_blank,
            blitter_done: agnus_out.blitter_done,
            ports: self.lines.ports,
            external: self.lines.external,
            disk_bit: self.lines.disk_bit,
        };
        let seen = Seen { agnus_out, agnus_in: agnus::In { rga, data, turns: paula_out.turns, waiting: wanted.is_some() && answer.is_none() }, denise_in: denise::In { rga, data }, denise_out, paula_in, paula_out };
        self.agnus.clock(&seen.agnus_in);
        self.denise.clock(&seen.denise_in);
        self.paula.clock(&seen.paula_in);
        self.clocks += 1;
        (answer, seen)
    }

    /// The rest of a disk read done at once (see `Paula::hurry_disk`).
    pub fn hurry_disk(&mut self, most: usize, bit: impl FnMut() -> Option<bool>) {
        let (agnus, memory) = (&mut self.agnus, &mut self.memory);
        let within = memory.len() - 1;
        self.paula.hurry_disk(most, bit, |word| memory[agnus.next_disk_word() as usize >> 1 & within] = word);
    }

    /// The rest of a disk write done at once.
    pub fn rush_disk(&mut self, put: impl FnMut(bool)) {
        let (agnus, memory) = (&mut self.agnus, &self.memory);
        let within = memory.len() - 1;
        self.paula.rush_disk(|| memory[agnus.next_disk_word() as usize >> 1 & within], put);
    }

    /// Waits for the bus and does what the processor wants: the word, and the clocks it all took.
    pub fn access(&mut self, wanted: Access) -> (u16, u32) {
        let mut clocks = 1;
        loop {
            if let (Some(word), _) = self.clock(Some(wanted)) {
                return (word, clocks);
            }
            clocks += 1;
        }
    }

    /// On to the start of the next frame.
    pub fn frame(&mut self) {
        loop {
            self.clock(None);
            if self.agnus.beam() == (0, 0) {
                return;
            }
        }
    }

    /// The colour drawn at a line of the beam and a low resolution pixel, as DIWSTRT counts them.
    pub fn pixel(&self, line: usize, x: usize) -> u16 {
        self.picture[line * WIDTH + x * 4]
    }
}
