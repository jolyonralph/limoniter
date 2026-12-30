//! Mary (1203): the interrupts, eight channels of sound, the disk's words and two serial ports. The first four
//! channels are Paula's until something new is asked of them, and Paula's again when something old is.

mod audio;
pub mod digital;

use super::reg::*;
use crate::paula::audio::Channel as Old;
use crate::paula::disk::Disk;
use crate::reg::*;
use audio::{Channel, LEFT, PERIODS, RIGHT, VOLUMES};
use digital::{Digital, Frame};

/// What she asks of Andrea.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Turns {
    /// For each channel, whether it's from its sample's start and whether it's a longword.
    pub audio: [Option<(bool, bool)>; 8],
    pub disk: Option<bool>,
    /// A longword of digital sound, and whether to the address that's waiting.
    pub digital: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub struct In {
    pub rga: u16,
    pub data: u32,
    pub disk_word_taken: bool,
    pub digital_taken: bool,
    pub vertical_blank: bool,
    pub ports: bool,
    pub external: bool,
    pub disk_bit: Option<bool>,
    pub digital: Option<Frame>,
    /// Colour clocks that went by in this bus cycle: one, or two.
    pub ticks: u8,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Serial {
    period: u16,
    next: Option<u16>,
    going: Option<(u16, u32)>,
    sent: Option<u16>,
}

impl Serial {
    fn status(&self) -> u32 {
        u32::from(self.next.is_none()) << 13 | u32::from(self.going.is_none()) << 12 | 1 << 11
    }

    /// True as its buffer empties.
    fn clock(&mut self) -> bool {
        match &mut self.going {
            Some((word, left)) => {
                *left -= 1;
                if *left == 0 {
                    self.sent = Some(*word);
                    self.going = None;
                }
                false
            }
            None => {
                let Some(word) = self.next.take() else { return false };
                self.going = Some((word, (17 - word.leading_zeros()) * (u32::from(self.period & 0x7FFF) + 1)));
                true
            }
        }
    }
}

/// ADKCONX's bit for a high-density disk's bits.
const FASTB: u8 = 1 << 7;
/// The low byte as a CD's sound needs it, with SYNCEN and FASTA above: a mark of eight bits looked for, both fast ones, edges
/// for bits, the lowest first, the mark kept, CD mode, and Biphase Mark.
const DIGITAL: u8 = 0xFB;
const SYNCEN0_FASTA: u16 = 1 << 10 | 1 << 8;

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Mary {
    /// The old channels' and the disk's enables, and the master.
    dmacon: u16,
    intena: u32,
    intreq: u32,
    adkcon: u16,
    /// ADKCONX's bits above those.
    adkconx: u16,
    /// And those below: the disk's new ways, of which only FASTB and CD mode's do anything yet; and SYNCEN1.
    ways: u8,
    sync_long: bool,
    /// Bits written in this bus cycle.
    wrote: [Option<bool>; 2],
    old: [Old; 4],
    new: [Channel; 8],
    /// Channels in their new mode, a bit each.
    modern: u8,
    disk: Disk,
    digital: Digital,
    mark: u8,
    serial: [Serial; 2],
    pub pot_lines: u16,
    pub joy: [u16; 2],
    /// The interrupt level for the processor, 0 for none.
    pub level: u8,
}

/// Each interrupt's level, up to TBE2's.
const LEVELS: [u8; 31] = [1, 1, 1, 2, 3, 3, 3, 4, 4, 4, 4, 5, 5, 6, 0, 4, 4, 4, 4, 5, 5, 5, 4, 4, 4, 4, 4, 4, 4, 4, 1];

/// The interrupts of a channel: its sample's end, and nothing having come in time.
fn finished(n: usize) -> u32 {
    if n < 4 { 1 << (7 + n) } else { INT_AUD4 << (n - 4) }
}

fn overrun(n: usize) -> u32 {
    if n < 4 { INT_AUD0OVR << n } else { INT_AUD4OVR << (n - 4) }
}

impl Mary {
    pub fn turns(&self) -> Turns {
        let mut turns = Turns { disk: self.disk.wants(self.dmacon), digital: self.digital.wants(), ..Turns::default() };
        for n in 0..8 {
            turns.audio[n] = if self.modern >> n & 1 != 0 {
                self.new[n].wants()
            } else if n < 4 && self.old_on(n) {
                self.old[n].wants().map(|restart| (restart, false))
            } else {
                None
            };
        }
        turns
    }

    /// Set up for a CD's sound in every way the chip has to be.
    fn hears_digital(&self) -> bool {
        self.digital.active() && self.ways == DIGITAL && self.sync_long && self.adkcon & SYNCEN0_FASTA == SYNCEN0_FASTA && self.digital.follows()
    }

    fn old_on(&self, n: usize) -> bool {
        self.dmacon & (DMAEN | 1 << n) == DMAEN | 1 << n
    }

    /// The left and right outputs, scaled and clipped.
    pub fn sound(&self) -> [i16; 2] {
        let mut sides = [0i32; 2];
        for n in 0..8 {
            let (sound, control) = if self.modern >> n & 1 != 0 || n >= 4 {
                let control = self.new[n].control;
                if control & (PERIODS | VOLUMES) != 0 {
                    continue;
                }
                (self.new[n].sound() / 2, control)
            } else {
                // One that changes the next isn't heard. Paula's go to the left, right, right and left.
                if self.adkcon >> n & 0x11 != 0 {
                    continue;
                }
                (i32::from(self.old[n].sound()) * 2, if n == 0 || n == 3 { LEFT } else { RIGHT })
            };
            // AUDMONO sends all of them to both.
            let control = if self.adkconx >> 10 & 1 != 0 { LEFT | RIGHT } else { control };
            sides[0] += if control & LEFT != 0 { sound } else { 0 };
            sides[1] += if control & RIGHT != 0 { sound } else { 0 };
        }
        let scale = self.adkconx >> 8 & 3;
        sides.map(|side| (side >> scale).clamp(-32768, 32767) as i16)
    }

    /// A byte's or word's sending finished, by the first port or the second.
    pub fn sent(&self) -> [Option<u16>; 2] {
        self.serial.map(|port| port.sent)
    }

    /// As Paula's: whether it's writing, the bits begun in the last bus cycle, and its speed.
    pub fn disk_out(&self) -> (bool, [Option<bool>; 2], u8) {
        (self.wrote[0].is_some() || self.disk.writes(self.dmacon), self.wrote, self.disk.speed(self.adkcon))
    }

    /// The rest of a write at once.
    pub fn rush_disk(&mut self, next: impl FnMut() -> u16, put: impl FnMut(bool)) {
        self.disk.rush(next, put);
        self.intreq |= 2;
    }

    /// FASTB: a high-density disk's bits at a full-speed drive's rate.
    pub fn doubled(&self) -> bool {
        self.disk.quick
    }

    pub fn reading_disk(&self) -> bool {
        self.disk.reading(self.dmacon)
    }

    /// As Paula's: the rest of a disk read at once, which no chip does.
    pub fn hurry_disk(&mut self, most: usize, mut bit: impl FnMut() -> Option<bool>, mut keep: impl FnMut(u16)) {
        for _ in 0..most + usize::from(self.disk.waiting().0) * 16 {
            let taken = self.disk.waiting().1 > 0;
            if taken {
                keep(self.disk.word());
            }
            let Some(bit) = bit() else { return };
            let step = self.disk.clock(self.dmacon, self.adkcon, Some(bit), taken);
            self.intreq |= u32::from(step.done) << 1 | u32::from(step.synced) << 12;
            if !self.reading_disk() {
                return;
            }
        }
    }

    pub fn read(&mut self, rga: u16) -> Option<u32> {
        Some(match rga {
            JOY0DAT => u32::from(self.joy[0]),
            JOY1DAT => u32::from(self.joy[1]),
            DSKDATR => u32::from(self.disk.word()),
            DSKDATRX => self.digital.long(),
            ADKCONR => u32::from(self.adkcon),
            ADKCONRX => u32::from(self.adkconx) << 16 | u32::from(self.adkcon & 0x7700) | u32::from(self.sync_long) << 11 | u32::from(self.ways),
            // Bit 4 says that this is Mary and not Paula.
            POTGOR => u32::from(!self.pot_lines & 0x5500 | 0x10),
            SERDATR => self.serial[0].status(),
            SERDATR2N => self.serial[1].status(),
            DSKBYTR | DSKBYTRX => {
                let byte = self.disk.byte_register(self.dmacon);
                self.disk.byte_read();
                // The long one has the same in its upper half, and whether anything's going on.
                if rga == DSKBYTR { u32::from(byte) } else { u32::from(byte) << 16 | u32::from(self.digital.active()) << 27 }
            }
            INTENAR => self.intena & 0x7FFF,
            INTREQR => self.intreq & 0x7FFF,
            INTENARX => self.intena,
            INTREQRX => self.intreq,
            _ => return None,
        })
    }

    fn write(&mut self, rga: u16, data: u32) {
        let set = |to: &mut u16, bits: u16| *to = if data & 0x8000 != 0 { *to | data as u16 & bits } else { *to & !(data as u16 & bits) };
        // The new kind has its top bit for that, and the old kind reaches the low fifteen.
        let set_long = |to: &mut u32, bits: u32, by: u32| *to = if data & by != 0 { *to | data & bits } else { *to & !(data & bits) };
        match rga {
            DMACON => {
                set(&mut self.dmacon, 0x07FF);
                // An old bit turned on makes a channel an old one; turned off it stops either kind.
                self.modern &= !(data as u8 & 15);
                self.enable();
            }
            DMACONX => {
                let on = data & SETCLRX != 0;
                let shared = (data & 0x07D0) as u16;
                self.dmacon = if on { self.dmacon | shared } else { self.dmacon & !shared };
                for n in 0..8 {
                    let (long, word) = if n < 4 { (1 << n, 0) } else { (AUD4ENX << (n - 4), AUD4EN << (n - 4)) };
                    if data & (long | word) != 0 {
                        self.modern = self.modern & !(1 << n) | u8::from(on) << n;
                        if n < 4 {
                            self.dmacon &= !(1 << n);
                        }
                        self.new[n].switch(false, data & long != 0);
                        self.new[n].switch(on && self.dmacon & DMAEN != 0, data & long != 0);
                    }
                }
            }
            INTENA => set_long(&mut self.intena, 0x7FFF, 0x8000),
            INTREQ => set_long(&mut self.intreq, 0x3FFF, 0x8000),
            INTENAX => set_long(&mut self.intena, 0x7FFF_FFFF, SETCLRX),
            INTREQX => set_long(&mut self.intreq, 0x7FFF_BFFF, SETCLRX),
            ADKCON => {
                set(&mut self.adkcon, 0x7FFF);
                if data & 0x7F00 != 0 {
                    // Old software's own disk bits put away the new ways, but for the speed and the edges.
                    self.ways &= 0xC0;
                    self.sync_long = false;
                }
            }
            ADKCONX => {
                let high = (data >> 16) as u16 & 0x7FFF;
                let low = data as u16 & 0x7700;
                if data & SETCLRX != 0 {
                    (self.adkconx, self.adkcon) = (self.adkconx | high, self.adkcon | low);
                    self.ways |= data as u8;
                } else {
                    (self.adkconx, self.adkcon) = (self.adkconx & !high, self.adkcon & !low);
                    self.ways &= !(data as u8);
                }
                if data & 1 << 11 != 0 {
                    self.sync_long = data & SETCLRX != 0;
                }
                self.disk.quick = self.ways & FASTB != 0;
            }
            SERPER => self.serial[0].period = data as u16,
            SERDAT => self.serial[0].next = Some(data as u16),
            SERPERN => self.serial[1].period = data as u16,
            SERDAT2N => self.serial[1].next = Some(data as u16),
            DSKLEN => self.disk.set_length(data as u16),
            DSKDAT => self.disk.give(data as u16),
            DSKSYNC | DSKSYNCX => (self.disk.sync, self.mark) = (data as u16, data as u8),
            DSKLENN => self.digital.set_length(data),
            DSKGAP => self.digital.sectors = (data >> 12) as u8 & 63,
            DSKPLLF => self.digital.separator[0] = data,
            DSKPLLP => self.digital.separator[1] = data,
            0x0A0..=0x0DE => {
                let (n, register) = (usize::from((rga - AUD) >> 4), rga & 14);
                self.old[n].write(register, data as u16);
                let new = &mut self.new[n];
                match register {
                    4 => new.length = data as u16,
                    6 => new.period = data as u16,
                    8 => new.volume = if data & 0x40 != 0 { 0x7FF } else { ((data & 0x3F) << 5) as i16 },
                    // Written by the processor rather than fetched, it makes the channel an old one.
                    10 => self.modern &= !(1 << n),
                    _ => {}
                }
            }
            AUDX..=0x2FC => self.new_register(usize::from((rga - AUDX) / 24), (rga - AUDX) % 24, data),
            AUDN..=0x4FC => self.new_register(4 + usize::from((rga - AUDN) / 24), (rga - AUDN) % 24, data),
            _ => {}
        }
    }

    /// The master has changed, so the new channels' DMA may have.
    fn enable(&mut self) {
        let on = self.dmacon & DMAEN != 0;
        for channel in &mut self.new {
            if channel.on() && !on {
                channel.switch(false, false);
            }
        }
    }

    fn new_register(&mut self, n: usize, register: u16, data: u32) {
        let channel = &mut self.new[n];
        match register {
            0x04 => {
                channel.length = data as u16;
                if n < 4 {
                    self.old[n].write(4, data as u16);
                }
            }
            0x08 => {
                channel.period = (data >> 16) as u16;
                if n < 4 {
                    self.old[n].write(6, (data >> 16) as u16);
                }
            }
            0x0C => channel.volume = (data as i32 >> 20) as i16,
            0x14 => channel.control = data as u8,
            0x10 => {
                self.modern |= 1 << n;
                self.sound_data(n, data, true);
            }
            _ => {}
        }
    }

    fn sound_data(&mut self, n: usize, data: u32, wide: bool) {
        let step = self.new[n].take(data, wide);
        self.intreq |= if step.interrupt { finished(n) } else { 0 };
    }

    /// A bus cycle. `data` for an old register is in its low half.
    pub fn clock(&mut self, pins: &In) {
        let mut asked = u32::from(pins.vertical_blank) << 5;
        // The word that comes for an old channel, or for a new one that takes words.
        let mut came = match pins.rga {
            0x0A0..=0x0DE if pins.rga & 14 == 10 => Some((usize::from((pins.rga - AUD) >> 4), pins.data)),
            AUD4DAT..=0x1F6 => Some((4 + usize::from(pins.rga - AUD4DAT) / 2, pins.data)),
            _ => None,
        };
        if let Some((n, word)) = came
            && self.modern >> n & 1 != 0
            && self.new[n].on()
        {
            self.sound_data(n, word, false);
            came = None;
        } else if pins.rga != NONE {
            self.write(pins.rga, pins.data);
        }
        if pins.digital_taken {
            asked |= u32::from(self.digital.taken()) << 1;
        }
        if let Some(frame) = pins.digital
            && self.hears_digital()
        {
            self.digital.come(frame, self.mark);
        }
        self.wrote = [None; 2];
        for tick in 0..pins.ticks {
            for n in 0..8 {
                if self.modern >> n & 1 != 0 {
                    let step = self.new[n].clock();
                    asked |= if step.interrupt { finished(n) } else { 0 } | if step.overrun { overrun(n) } else { 0 };
                    if let Some((word, second)) = step.played && n < 7 {
                        let (volume, period) = (self.new[n].control & VOLUMES != 0, self.new[n].control & PERIODS != 0);
                        if period && (second || !volume) {
                            self.new[n + 1].period = word;
                        } else if volume {
                            self.new[n + 1].volume = word as i16 >> 4;
                        }
                    }
                } else if n < 4 {
                    let on = self.old_on(n);
                    let word = came.filter(|&(to, _)| to == n && tick == 0).map(|(_, word)| word as u16);
                    let step = self.old[n].clock(on, word, self.intreq >> (7 + n) & 1 != 0);
                    asked |= u32::from(step.interrupt) << (7 + n);
                    if let Some((word, second)) = step.played && n < 3 {
                        let (volume, period) = (self.adkcon >> n & 1 != 0, self.adkcon >> (n + 4) & 1 != 0);
                        let next = &mut self.old[n + 1];
                        match (volume, period) {
                            (true, true) if second => next.write(6, word),
                            (true, _) => next.write(8, word),
                            (false, true) => next.write(6, word),
                            _ => {}
                        }
                    }
                }
            }
            for (port, empty) in self.serial.iter_mut().zip([1, TBE2]) {
                port.sent = if tick == 0 { None } else { port.sent };
                asked |= if port.clock() { empty } else { 0 };
            }
            let first = tick == 0;
            let disk = self.disk.clock(self.dmacon, self.adkcon, pins.disk_bit.filter(|_| first), pins.disk_word_taken && first);
            if let Some(bit) = self.disk.writing_bit() {
                self.wrote[usize::from(self.wrote[0].is_some())] = Some(bit);
            }
            asked |= u32::from(disk.done) << 1 | u32::from(disk.synced) << 12;
        }
        self.intreq |= asked | u32::from(pins.ports) << 3 | u32::from(pins.external) << 13;
        let asking = if self.intena & u32::from(INTEN) != 0 { self.intena & self.intreq & 0x7FFF_BFFF } else { 0 };
        self.level = if asking == 0 { 0 } else { (0..31).filter(|&bit| asking >> bit & 1 != 0).map(|bit| LEVELS[bit]).max().unwrap_or(0) };
    }
}
