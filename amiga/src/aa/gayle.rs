//! Gayle, the A1200's chip for what isn't on the chip bus: what it says it is, its interrupts, and the port the hard
//! disk is on, which is an ordinary IDE one (ATA). Its other half, the PC card slot, is empty here.
//!
//! The drive's as the ATA standard has it: eight registers four bytes apart from $DA0000, and the one for resetting it
//! $1000 on. It's at once ready for whatever it's asked.

use crate::aaa::harddisk::Blocks;
use limoniter_m68030::Width;

pub const PORT: u32 = 0xDA_0000;
pub const PORT_END: u32 = 0xDA_BFFF;
pub const IDENTITY: u32 = 0xDE_1000;
/// The processor's clocks for one of its registers. (To be measured.)
pub const CLOCKS: u32 = 12;

/// The A4000's port for the same kind of drive, which has nothing of Gayle's about it: the registers are two bytes on
/// from where they'd be, each a longword apart, and the interrupt's to be looked at in the last place.
pub const BIG_PORT: u32 = 0xDD_2020;
pub const BIG_PORT_END: u32 = 0xDD_303F;
pub const BIG_INTERRUPT: u32 = 0xDD_3020;

/// What an A1200's says, a bit at a time in bit 7.
const SAYS: u8 = 0xD1;
/// The hard disk's bit in each of Gayle's four registers.
const DISK: u8 = 0x80;

/// The bits of the drive's status, and its error for what it can't do.
const BUSY_NOT_READY: u8 = 0x50;
const WANTS_DATA: u8 = 0x08;
const ERROR: u8 = 0x01;
const ABORTED: u8 = 0x04;
const NOT_FOUND: u8 = 0x10;

const HEADS: u32 = 16;
const SECTORS: u32 = 63;

#[derive(Default)]
#[derive(limoniter_kept::Kept)]
pub struct Gayle {
    said: u8,
    /// Interrupts that have come, those that are let through, and what's only kept.
    changed: u8,
    enabled: u8,
    settings: u8,
    pub drive: Option<Drive>,
}

#[derive(limoniter_kept::Kept)]
pub struct Drive {
    #[kept(skip)]
    blocks: Box<dyn Blocks>,
    /// Its registers as written: the first isn't used, then features, how many, sector, cylinder (low, high) and head.
    registers: [u8; 7],
    error: u8,
    status: u8,
    interrupting: bool,
    quiet: bool,
    /// How sectors are counted, which the system can change.
    heads: u32,
    sectors: u32,
    /// The sector being read or written, where in it, and how many are to come after it.
    buffer: Vec<u8>,
    at: usize,
    sector: u32,
    left: u32,
    writing: bool,
    /// It has been read or written since this was last looked at, for a light.
    pub busy: bool,
}

impl Drive {
    pub fn new(blocks: Box<dyn Blocks>) -> Drive {
        Drive {
            blocks,
            registers: [0, 0, 1, 1, 0, 0, 0],
            error: 1,
            status: BUSY_NOT_READY,
            interrupting: false,
            quiet: false,
            heads: HEADS,
            sectors: SECTORS,
            buffer: Vec::new(),
            at: 0,
            sector: 0,
            left: 0,
            writing: false,
            busy: false,
        }
    }

    fn reset(&mut self) {
        let quiet = self.quiet;
        let blocks = std::mem::replace(&mut self.blocks, Box::new(Vec::new()));
        *self = Drive { quiet, ..Drive::new(blocks) };
    }

    fn size(&self) -> u32 {
        // As many as can be asked for with 28 bits.
        (self.blocks.length() / 512).min(0x0FFF_FFFF) as u32
    }

    /// Whether it's the one spoken to: there's no second.
    fn chosen(&self) -> bool {
        self.registers[6] & 0x10 == 0
    }

    /// The sector its registers name.
    fn asked(&self) -> Option<u32> {
        let [_, _, _, sector, low, high, head] = self.registers.map(u32::from);
        let n = if head & 0x40 != 0 {
            (head & 15) << 24 | high << 16 | low << 8 | sector
        } else {
            ((high << 8 | low) * self.heads + (head & 15)) * self.sectors + sector.checked_sub(1)?
        };
        (n < self.size()).then_some(n)
    }

    /// The sector just gone, counted off, with its place left in the registers: the A1200's own driver goes on from
    /// there when it wants more than one command can bring.
    fn next(&mut self) {
        let n = self.sector;
        let head = self.registers[6] & 0xF0;
        let [sector, low, high, last] = if head & 0x40 != 0 {
            n.to_le_bytes()
        } else {
            let (track, sector) = (n / self.sectors, n % self.sectors + 1);
            let [low, high, ..] = (track / self.heads).to_le_bytes();
            [sector as u8, low, high, (track % self.heads) as u8]
        };
        (self.registers[3], self.registers[4], self.registers[5], self.registers[6]) = (sector, low, high, head | last & 15);
        self.sector += 1;
        self.left -= 1;
        self.registers[2] = self.left as u8;
    }

    fn fail(&mut self, error: u8) {
        (self.error, self.status, self.left) = (error, BUSY_NOT_READY | ERROR, 0);
        self.interrupting = true;
    }

    fn done(&mut self) {
        self.status = BUSY_NOT_READY;
        self.interrupting = true;
    }

    /// The next sector fetched for the processor to read.
    fn fetch(&mut self) {
        self.buffer.resize(512, 0);
        self.at = 0;
        if self.sector >= self.size() || !self.blocks.read(u64::from(self.sector) * 512, &mut self.buffer) {
            return self.fail(NOT_FOUND);
        }
        self.next();
        self.status = BUSY_NOT_READY | WANTS_DATA;
        self.interrupting = true;
    }

    fn command(&mut self, command: u8) {
        (self.error, self.status, self.interrupting) = (0, BUSY_NOT_READY, false);
        let count = if self.registers[2] == 0 { 256 } else { u32::from(self.registers[2]) };
        match command {
            0x20 | 0x21 | 0xC4 | 0x30 | 0x31 | 0xC5 | 0x40 | 0x41 => {
                self.busy = true;
                let Some(sector) = self.asked() else { return self.fail(NOT_FOUND) };
                (self.sector, self.left) = (sector, count);
                match command {
                    0x40 | 0x41 => self.done(),
                    0x20 | 0x21 | 0xC4 => {
                        self.writing = false;
                        self.fetch();
                    }
                    _ => {
                        (self.writing, self.at) = (true, 0);
                        self.buffer.resize(512, 0);
                        self.status |= WANTS_DATA;
                    }
                }
            }
            0xEC => {
                self.identify();
                (self.writing, self.at, self.left) = (false, 0, 0);
                self.status |= WANTS_DATA;
                self.interrupting = true;
            }
            0x91 => {
                (self.heads, self.sectors) = (u32::from(self.registers[6] & 15) + 1, u32::from(self.registers[2]).max(1));
                self.done();
            }
            // Going to a track, sectors at a time, features and sleep: there's nothing to do.
            0x10..=0x1F | 0x70..=0x7F | 0xC6 | 0xEF | 0xE0..=0xE3 | 0xE7 => self.done(),
            _ => self.fail(ABORTED),
        }
    }

    /// The sector that says what drive it is.
    fn identify(&mut self) {
        let size = self.size();
        let cylinders = (size / (HEADS * SECTORS)).min(16383);
        let mut words = [0u16; 256];
        (words[0], words[1], words[3], words[6]) = (0x0040, cylinders as u16, HEADS as u16, SECTORS as u16);
        // A word's first letter is its upper byte.
        for (first, length, text) in [(10, 10, "1"), (23, 4, "1.0"), (27, 20, "Limoniter disk")] {
            for n in 0..length {
                let byte = |i: usize| u16::from(text.as_bytes().get(i).copied().unwrap_or(b' '));
                words[first + n] = byte(n * 2) << 8 | byte(n * 2 + 1);
            }
        }
        (words[47], words[49], words[53]) = (1, 0x0200, 1);
        let shown = cylinders * HEADS * SECTORS;
        (words[54], words[55], words[56], words[57], words[58]) = (cylinders as u16, HEADS as u16, SECTORS as u16, shown as u16, (shown >> 16) as u16);
        (words[60], words[61]) = (size as u16, (size >> 16) as u16);
        // The port has its two halves the other way about, so that a sector's bytes come in order. These don't.
        self.buffer = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    }

    fn data(&mut self) -> u16 {
        if self.status & WANTS_DATA == 0 || self.writing {
            return 0xFFFF;
        }
        let word = u16::from_be_bytes([self.buffer[self.at], self.buffer[self.at + 1]]);
        self.at += 2;
        if self.at == 512 {
            self.status = BUSY_NOT_READY;
            if self.left > 0 {
                self.fetch();
            }
        }
        word
    }

    fn put_data(&mut self, word: u16) {
        if self.status & WANTS_DATA == 0 || !self.writing {
            return;
        }
        self.buffer[self.at..self.at + 2].copy_from_slice(&word.to_be_bytes());
        self.at += 2;
        if self.at < 512 {
            return;
        }
        self.at = 0;
        if self.sector >= self.size() || !self.blocks.write(u64::from(self.sector) * 512, &self.buffer) {
            return self.fail(NOT_FOUND);
        }
        self.next();
        self.status = BUSY_NOT_READY | if self.left > 0 { WANTS_DATA } else { 0 };
        self.interrupting = true;
    }

    fn read(&mut self, register: usize, other: bool) -> u8 {
        if !self.chosen() {
            return if register == 6 { self.registers[6] } else { 0 };
        }
        match register {
            1 => self.error,
            7 => {
                // Looking at the status is what answers its interrupt, but not at the other place it can be read.
                self.interrupting &= other;
                self.status
            }
            6 if other => self.status,
            n => self.registers[n.min(6)],
        }
    }

    fn write(&mut self, register: usize, other: bool, data: u8) {
        match register {
            _ if other => {
                self.quiet = data & 2 != 0;
                if data & 4 != 0 {
                    self.reset();
                }
            }
            7 if self.chosen() => self.command(data),
            7 => {}
            n => self.registers[n] = data,
        }
    }
}

impl Gayle {
    pub fn reset(&mut self) {
        (self.said, self.changed, self.enabled, self.settings) = (0, 0, 0, 0);
        if let Some(drive) = &mut self.drive {
            drive.reset();
        }
    }

    /// The line to the processor's level 2.
    pub fn interrupt(&self) -> bool {
        self.changed & self.enabled & DISK != 0
    }

    /// The drive's interrupt noted as it comes.
    fn look(&mut self, before: bool) {
        if self.drive.as_ref().is_some_and(|drive| drive.interrupting && !drive.quiet) && !before {
            self.changed |= DISK;
        }
    }

    /// The drive's own interrupt line, which is an A4000's as it is.
    pub fn interrupting(&self) -> bool {
        self.drive.as_ref().is_some_and(|drive| drive.interrupting && !drive.quiet)
    }

    pub fn read(&mut self, address: u32, width: Width) -> u32 {
        if address == IDENTITY {
            let bit = SAYS << self.said.min(7) & 0x80;
            self.said = self.said.saturating_add(1);
            return u32::from(bit) << if width == Width::Byte { 0 } else { 8 };
        }
        let byte = match address >> 12 & 15 {
            0..=3 => {
                let before = self.interrupting();
                let Some(drive) = &mut self.drive else { return if width == Width::Byte { 0x7F } else { 0x7F7F_7F7F } };
                let register = (address >> 2 & 7) as usize;
                let other = address & 0x1000 != 0;
                if register == 0 && !other {
                    let first = u32::from(drive.data());
                    let data = match width {
                        Width::Byte => first >> 8,
                        Width::Word => first,
                        Width::Long => first << 16 | u32::from(drive.data()),
                    };
                    // Each sector interrupts, even when the last word of one brings the next at once.
                    self.look(before && drive_at(&self.drive) != 0);
                    return data;
                }
                let byte = drive.read(register, other);
                self.look(before);
                byte
            }
            8 => u8::from(self.interrupting()) * DISK,
            9 => self.changed,
            10 => self.enabled,
            11 => self.settings,
            _ => 0,
        };
        u32::from(byte) * if width == Width::Byte { 1 } else { 0x101 }
    }

    pub fn write(&mut self, address: u32, width: Width, data: u32) {
        if address == IDENTITY {
            self.said = 0;
            return;
        }
        let byte = if width == Width::Byte { data } else { data >> 8 } as u8;
        match address >> 12 & 15 {
            0..=3 => {
                let before = self.interrupting();
                let Some(drive) = &mut self.drive else { return };
                let register = (address >> 2 & 7) as usize;
                let other = address & 0x1000 != 0;
                if register == 0 && !other {
                    if width == Width::Long {
                        drive.put_data((data >> 16) as u16);
                    }
                    drive.put_data(data as u16);
                    self.look(before && drive_at(&self.drive) != 0);
                } else {
                    drive.write(register, other, byte);
                    self.look(false);
                }
            }
            // A 0 written lets an interrupt go; those that are to stay are written as 1.
            9 => self.changed &= byte,
            10 => self.enabled = byte,
            11 => self.settings = byte,
            _ => {}
        }
    }
}

/// Where in its sector a drive has got to.
fn drive_at(drive: &Option<Drive>) -> usize {
    drive.as_ref().map_or(0, |drive| drive.at)
}
