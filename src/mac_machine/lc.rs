//! The board of the Macintosh LC, as its 68020 has it: the V8 chip (see `v8`) answers for the memory and the devices, which
//! are the older Macs' chips at other addresses, and its RAM is 16 bits wide.

use super::Board;
use super::v8::Place;
use crate::m68030_cpu::{Bus, BusError, Width};

/// The processor's clocks to each of the board's: two, or at 25 MHz sixteen to five.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Twice,
    TwentyFive,
}

impl Speed {
    pub fn of(model: super::Model) -> Speed {
        if matches!(model, super::Model::Lc3 | super::Model::Iici) { Speed::TwentyFive } else { Speed::Twice }
    }

    /// The board's clock when the processor's is this.
    #[inline(always)]
    pub fn board(self, clock: u64) -> u64 {
        match self {
            Speed::Twice => clock / 2,
            Speed::TwentyFive => clock * 5 / 16,
        }
    }

    /// The processor's clocks that are so many of the board's, or just over.
    #[inline(always)]
    pub fn processor(self, clock: u64) -> u64 {
        match self {
            Speed::Twice => clock * 2,
            Speed::TwentyFive => (clock * 16).div_ceil(5),
        }
    }
}
/// The processor's clocks for a read or write of 16 bits of RAM and of video memory, of a word of any size from the ROM, and of a
/// byte of a device.
const RAM: u32 = 4;
const VRAM: u32 = 5;
const ROM: u32 = 5;
const DEVICE: u32 = 6;

/// The board's clocks the serial chip must be left alone for after it's used: 2.2 microseconds.
const SERIAL_REST: u64 = (super::CLOCK * 22).div_ceil(10_000_000);

/// How long a VIA keeps the processor waiting beyond what any device does (the board's clocks, `DEVICE` being three of them). It
/// answers as its own clock goes low, once in ten, if it was asked by the time that went high, four before. A loop that does
/// nothing but look at it goes round once for each: the floppy's driver counts on that to begin a sector in the right place.
fn via_wait(now: u64) -> u32 {
    1 + (super::E - (now + 4) % super::E) as u32 % super::E as u32
}

/// The devices' places, from the bottom of the megabyte they share, 8K each.
const VIA: u32 = 0x0;
/// The SE/30's own second one; from the LC on there's only something like it.
const REAL_SECOND_VIA: u32 = 0x1;
const SERIAL: u32 = 0x2;
const SCSI_HANDSHAKE: u32 = 0x3;
const SCSI: u32 = 0x8;
const SCSI_BLIND: u32 = 0x9;
const SOUND: u32 = 0xA;
const FLOPPY: u32 = 0xB;
const TABLE: u32 = 0x12;
const SECOND_VIA: u32 = 0x13;
/// Sonora's video registers.
const VIDEO_CONTROL: u32 = 0x14;
/// The video memory's 8Ks.
const VIDEO: std::ops::RangeInclusive<u32> = 0x20..=0x5F;

/// What the LC III says it is.
const ID: u32 = 0xA55A_0001;

fn bytes_in(width: Width) -> usize {
    match width {
        Width::Byte => 1,
        Width::Word => 2,
        Width::Long => 4,
    }
}

#[inline(always)]
fn load(memory: &[u8], at: usize, width: Width) -> u32 {
    let Some(bytes) = memory.get(at..at + bytes_in(width)) else { return 0xFFFF_FFFF };
    match *bytes {
        [a, b, c, d] => u32::from_be_bytes([a, b, c, d]),
        [a, b] => u32::from(u16::from_be_bytes([a, b])),
        [a] => u32::from(a),
        _ => 0,
    }
}

#[inline(always)]
fn store(memory: &mut [u8], at: usize, width: Width, data: u32) {
    if let Some(bytes) = memory.get_mut(at..at + bytes_in(width)) {
        bytes.copy_from_slice(&data.to_be_bytes()[4 - bytes_in(width)..]);
    }
}

fn halves(width: Width) -> u32 {
    if width == Width::Long { 2 } else { 1 }
}

impl Board {
    fn place(&self, address: u32) -> (Place, u32) {
        match (&self.v8, &self.glue) {
            (Some(v8), _) => v8.decode(address),
            (_, Some(glue)) => glue.decode(address, self.overlay),
            _ => (Place::Nothing, address),
        }
    }

    /// Memory without touching a chip.
    pub(super) fn peek_v8(&self, address: u32) -> u16 {
        let (place, address) = self.place(address);
        match place {
            Place::Ram(from) => load(&self.ram.bytes, (from + (address & 0xF_FFFF)) as usize, Width::Word) as u16,
            Place::Rom => load(&self.rom, address as usize & (self.rom.len() - 1), Width::Word) as u16,
            _ => 0xFFFF,
        }
    }

    /// How long the board keeps the processor waiting for the serial chip, which can't be used twice too close together. The ROM
    /// times itself by that as it starts, and later begins to write a floppy's sector by what it found.
    fn serial_wait(&mut self, now: u64) -> u32 {
        let from = now.max(self.serial_rested);
        self.serial_rested = from + SERIAL_REST;
        (from - now) as u32
    }

    /// A byte from a device, and the clocks of the board it took.
    fn device_byte(&mut self, address: u32, now: u64) -> (u8, u32) {
        let place = address >> 13 & 0x7F;
        match place {
            VIA => {
                let wait = via_wait(now);
                let then = now + u64::from(wait) + 2;
                self.catch_up(then);
                (self.via_read((address >> 9 & 15) as u8, then), wait)
            }
            REAL_SECOND_VIA => {
                let wait = via_wait(now);
                self.catch_up(now + u64::from(wait) + 2);
                let value = self.glue.as_mut().map_or(0, |glue| glue.via.read((address >> 9 & 15) as u8));
                self.interrupts();
                (value, wait)
            }
            SOUND if self.glue.is_some() => {
                self.catch_up(now);
                let value = self.glue.as_mut().map_or(0, |glue| glue.sound.read(address));
                self.interrupts();
                (value, 0)
            }
            SERIAL => {
                let wait = self.serial_wait(now);
                self.catch_up(now + u64::from(wait));
                let value = self.scc.read(usize::from(address & 2 == 0), address & 4 != 0);
                self.interrupts();
                (value, wait)
            }
            SCSI | SCSI_BLIND | SCSI_HANDSHAKE => {
                let value = self.scsi.read((address >> 4 & 7) as u8, place != SCSI);
                self.tell_of_scsi();
                (value, 0)
            }
            FLOPPY => {
                self.catch_up(now);
                let side = self.side();
                (self.iwm.access((address >> 9 & 15) as u8, None, side, now), 0)
            }
            SOUND | TABLE | SECOND_VIA | VIDEO_CONTROL => {
                self.catch_up(now);
                let Some(v8) = &mut self.v8 else { return (0, 0) };
                let value = match place {
                    SOUND => v8.read_sound(address),
                    TABLE => v8.read_table(address),
                    VIDEO_CONTROL => v8.read_video(address),
                    _ => v8.read_register(address),
                };
                self.interrupts();
                (value, 0)
            }
            _ => (0, 0),
        }
    }

    fn set_device_byte(&mut self, address: u32, value: u8, now: u64) -> u32 {
        let place = address >> 13 & 0x7F;
        match place {
            VIA => {
                let wait = via_wait(now);
                let then = now + u64::from(wait) + 2;
                self.catch_up(then);
                self.via_write((address >> 9 & 15) as u8, value, then);
                return wait;
            }
            REAL_SECOND_VIA => {
                let wait = via_wait(now);
                self.catch_up(now + u64::from(wait) + 2);
                if let Some(glue) = &mut self.glue {
                    glue.via.write((address >> 9 & 15) as u8, value);
                }
                self.interrupts();
                return wait;
            }
            SOUND if self.glue.is_some() => {
                self.catch_up(now);
                if let Some(glue) = &mut self.glue {
                    glue.sound.write(address, value);
                }
                self.interrupts();
            }
            SERIAL => {
                let wait = self.serial_wait(now);
                self.catch_up(now + u64::from(wait));
                self.scc.write(usize::from(address & 2 == 0), address & 4 != 0, value);
                self.interrupts();
                return wait;
            }
            SCSI | SCSI_BLIND | SCSI_HANDSHAKE => {
                self.scsi.write((address >> 4 & 7) as u8, value, place != SCSI);
                self.tell_of_scsi();
            }
            FLOPPY => {
                self.catch_up(now);
                let side = self.side();
                self.iwm.access((address >> 9 & 15) as u8, Some(value), side, now);
            }
            SOUND | TABLE | SECOND_VIA | VIDEO_CONTROL => {
                self.catch_up(now);
                let Some(v8) = &mut self.v8 else { return 0 };
                match place {
                    SOUND => v8.write_sound(address, value),
                    TABLE => v8.write_table(address, value),
                    VIDEO_CONTROL => v8.write_video(address, value),
                    _ => {
                        if v8.write_register(address, value) {
                            v8.arrange(self.overlay);
                        }
                    }
                }
                self.interrupts();
            }
            _ => {}
        }
        0
    }

    fn tell_of_scsi(&mut self) {
        let (irq, wants) = (self.scsi.asks(), self.scsi.ready(1, false) || self.scsi.ready(1, true));
        if let Some(v8) = &mut self.v8 {
            v8.set_scsi(irq, wants);
        }
        if let Some(glue) = &mut self.glue {
            glue.via.set_ca2(wants);
            glue.via.set_cb2(irq);
        }
        self.interrupts();
    }

    /// Whether the SCSI chip would keep the processor waiting for ever, which the bus's timer puts an end to.
    fn scsi_stuck(&self, address: u32, width: Width, writing: bool) -> bool {
        matches!(address >> 13 & 0x7F, SCSI_BLIND | SCSI_HANDSHAKE) && !self.scsi.ready(bytes_in(width), writing)
    }
}

impl Bus for Board {
    #[inline(always)]
    fn read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        // The processor's own space, where a maths chip would answer.
        if function == 7 {
            return Err(BusError);
        }
        let (place, address) = self.place(address);
        match place {
            Place::Ram(from) => Ok((load(&self.ram.bytes, (from + (address & 0xF_FFFF)) as usize, width), RAM * halves(width))),
            Place::Rom => {
                if self.overlay && self.v8.is_some() && address >= if self.speed == Speed::Twice { 0xA0_0000 } else { 0x4080_0000 } {
                    self.overlay = false;
                    if let Some(v8) = &mut self.v8 {
                        v8.arrange(false);
                    }
                }
                Ok((load(&self.rom, address as usize & (self.rom.len() - 1), width), ROM))
            }
            Place::Nothing => Ok((0xFFFF_FFFF >> (32 - 8 * bytes_in(width)), RAM * halves(width))),
            Place::Slot => Err(BusError),
            Place::Id => Ok((ID >> (32 - 8 * (bytes_in(width) as u32 + (address & 3)).min(4)), ROM)),
            Place::Video => {
                let memory = match (&self.v8, &self.glue) {
                    (Some(v8), _) => &v8.vram[..],
                    (_, Some(glue)) => &glue.vram,
                    _ => &[],
                };
                Ok((load(memory, address as usize, width), ROM))
            }
            Place::Card => Ok((self.glue.as_ref().map_or(0, |glue| (0..bytes_in(width) as u32).fold(0, |value, n| value << 8 | u32::from(glue.card_byte(address + n)))), ROM)),
            Place::Devices => {
                if self.speed == Speed::Twice && VIDEO.contains(&(address >> 13 & 0x7F)) {
                    let vram = self.v8.as_ref().map_or(&[][..], |v8| &v8.vram);
                    return Ok((load(vram, (address - 0xF4_0000) as usize, width), VRAM * halves(width)));
                }
                if address >= 0xFF_FFFC || self.scsi_stuck(address, width, false) {
                    return Err(BusError);
                }
                let (mut value, mut time) = (0, 0);
                for n in 0..bytes_in(width) as u32 {
                    let (byte, wait) = self.device_byte(address + n, self.speed.board(clock + u64::from(time)));
                    value = value << 8 | u32::from(byte);
                    time += DEVICE + self.speed.processor(u64::from(wait)) as u32;
                }
                Ok((value, time))
            }
        }
    }

    #[inline(always)]
    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError> {
        if function == 7 {
            return Err(BusError);
        }
        let whole = address;
        let (place, address) = self.place(address);
        match place {
            Place::Ram(from) => {
                store(&mut self.ram.bytes, (from + (address & 0xF_FFFF)) as usize, width, data);
                if self.watching {
                    let last = address + bytes_in(width) as u32 - 1;
                    if let Some((first, _)) = self.watched.iter().find(|(first, end)| *first <= last && *end >= address) {
                        self.watch_hit = Some((address.max(*first), data));
                    }
                }
                Ok(RAM * halves(width))
            }
            Place::Rom | Place::Nothing | Place::Id | Place::Card => Ok(RAM * halves(width)),
            Place::Slot => Err(BusError),
            Place::Video => {
                if let Some(v8) = &mut self.v8 {
                    store(&mut v8.vram, address as usize, width, data);
                } else if let Some(glue) = &mut self.glue {
                    store(&mut glue.vram, address as usize, width, data);
                }
                Ok(RAM)
            }
            Place::Devices => {
                if self.speed == Speed::Twice && VIDEO.contains(&(address >> 13 & 0x7F)) {
                    if let Some(v8) = &mut self.v8 {
                        store(&mut v8.vram, (address - 0xF4_0000) as usize, width, data);
                    }
                    return Ok(VRAM * halves(width));
                }
                if whole & 0xFF_FFFF >= 0xFF_FFFC || self.scsi_stuck(address, width, true) {
                    return Err(BusError);
                }
                let mut time = 0;
                let count = bytes_in(width) as u32;
                for n in 0..count {
                    let byte = (data >> (8 * (count - 1 - n))) as u8;
                    let wait = self.set_device_byte(address + n, byte, self.speed.board(clock + u64::from(time)));
                    time += DEVICE + self.speed.processor(u64::from(wait)) as u32;
                }
                Ok(time)
            }
        }
    }

    fn cacheable(&self, address: u32) -> bool {
        !matches!(self.place(address).0, Place::Devices | Place::Slot)
    }

    #[inline(always)]
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        if self.speed.board(clock) >= self.tick {
            self.catch_up(self.speed.board(clock));
        }
        self.level
    }

    fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
        8
    }

    fn reset_devices(&mut self, clock: u64) {
        self.reset_chips(self.speed.board(clock));
    }
}
