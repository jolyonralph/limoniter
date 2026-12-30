//! Paula (8364): the interrupts, four channels of sound, the disk's words and the serial port. She asks Agnus for
//! the turns on the chip bus that her sound and disk need.

pub(crate) mod audio;
pub(crate) mod disk;

use crate::chip::Chip;
use crate::reg::*;
use audio::Channel;
use disk::Disk;

/// The turns asked of Agnus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Turns {
    /// A word for a channel, and whether it's to come from the start of its sample again.
    pub audio: [Option<bool>; 4],
    /// A disk word: true for one to be written to the disk, false for one read from it.
    pub disk: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct In {
    pub rga: u16,
    pub data: u16,
    /// DSKDATR's word was taken by Agnus to be kept.
    pub disk_word_taken: bool,
    /// From Agnus.
    pub vertical_blank: bool,
    pub blitter_done: bool,
    /// The two CIAs' interrupt lines: INT2, with the expansion bus's, and INT6.
    pub ports: bool,
    pub external: bool,
    /// A bit from the disk that has just gone under the head.
    pub disk_bit: Option<bool>,
}

impl Default for In {
    fn default() -> In {
        In {
            rga: NONE,
            data: 0,
            disk_word_taken: false,
            vertical_blank: false,
            blitter_done: false,
            ports: false,
            external: false,
            disk_bit: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    /// The interrupt level for the processor, 0 for none.
    pub level: u8,
    pub turns: Turns,
    /// Each channel's sample times its volume, from -128 * 64 to 127 * 64. Channels 0 and 3 go to the left.
    pub sound: [i16; 4],
    /// A bit to be written to the disk, in the clock it starts.
    pub disk_bit: Option<bool>,
    /// A serial word that has just been sent, stop bits and all.
    pub serial: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Paula {
    dmacon: u16,
    intena: u16,
    intreq: u16,
    adkcon: u16,
    channels: [Channel; 4],
    disk: Disk,
    serper: u16,
    /// The serial word waiting, and the one going out with the clocks it has left.
    serial_next: Option<u16>,
    serial: Option<(u16, u32)>,
    serial_sent: Option<u16>,
    /// The two buttons and other lines of the POT pins, set by what's plugged in: high unless pulled down.
    pub pot_lines: u16,
}

/// Which level each interrupt is, never less than the one before.
const LEVELS: [u8; 14] = [1, 1, 1, 2, 3, 3, 3, 4, 4, 4, 4, 5, 5, 6];

impl Paula {
    /// What she puts on the data bus when one of her registers is read.
    /// A read from the disk is going on.
    pub fn reading_disk(&self) -> bool {
        self.disk.reading(self.dmacon)
    }

    /// Not a thing the chip does: the rest of a disk read all at once, from the bits given and to where they're to be
    /// kept, with its interrupts. It stops with the bits, or after `most` of them, and the read then goes on as it was.
    pub fn hurry_disk(&mut self, most: usize, mut bit: impl FnMut() -> Option<bool>, mut keep: impl FnMut(u16)) {
        for _ in 0..most + usize::from(self.disk.waiting().0) * 16 {
            let taken = self.disk.waiting().1 > 0;
            if taken {
                keep(self.disk.word());
            }
            let Some(bit) = bit() else { return };
            let step = self.disk.clock(self.dmacon, self.adkcon, Some(bit), taken);
            self.intreq |= u16::from(step.done) << 1 | u16::from(step.synced) << 12;
            if !self.reading_disk() {
                return;
            }
        }
    }

    /// The disk's side of a write: whether it's at it, a bit if one has just begun, and its speed.
    pub fn disk_out(&self) -> (bool, Option<bool>, u8) {
        let bit = self.disk.writing_bit();
        (bit.is_some() || self.disk.writes(self.dmacon), bit, self.disk.speed(self.adkcon))
    }

    /// The rest of a write at once.
    pub fn rush_disk(&mut self, next: impl FnMut() -> u16, put: impl FnMut(bool)) {
        self.disk.rush(next, put);
        self.intreq |= 2;
    }

    pub fn read(&self, rga: u16) -> Option<u16> {
        match rga {
            DSKDATR => Some(self.disk.word()),
            ADKCONR => Some(self.adkcon),
            POTGOR => Some(!self.pot_lines & 0x5500),
            SERDATR => Some(u16::from(self.serial_next.is_none()) << 13 | u16::from(self.serial.is_none()) << 12 | 1 << 11),
            DSKBYTR => Some(self.disk.byte_register(self.dmacon)),
            INTENAR => Some(self.intena),
            INTREQR => Some(self.intreq),
            _ => None,
        }
    }

    fn write(&mut self, rga: u16, data: u16) {
        let set = |to: &mut u16, bits: u16| *to = if data & SETCLR != 0 { *to | data & bits } else { *to & !(data & bits) };
        match rga {
            DMACON => set(&mut self.dmacon, 0x07FF),
            INTENA => set(&mut self.intena, 0x7FFF),
            INTREQ => set(&mut self.intreq, 0x3FFF),
            ADKCON => set(&mut self.adkcon, 0x7FFF),
            SERPER => self.serper = data,
            SERDAT => self.serial_next = Some(data),
            DSKLEN => self.disk.set_length(data),
            DSKDAT => self.disk.give(data),
            DSKSYNC => self.disk.sync = data,
            0x0A0..=0x0DE => self.channels[usize::from((rga - AUD) >> 4)].write(rga & 14, data),
            _ => {}
        }
    }

    /// Written or read, DSKBYTR and the like change as they're looked at.
    pub fn was_read(&mut self, rga: u16) {
        if rga == DSKBYTR {
            self.disk.byte_read();
        }
    }

    fn channel_on(&self, n: usize) -> bool {
        self.dmacon & (DMAEN | 1 << n) == DMAEN | 1 << n
    }
}

impl Chip for Paula {
    type In = In;
    type Out = Out;

    fn out(&self) -> Out {
        let asking = if self.intena & INTEN != 0 { self.intena & self.intreq } else { 0 };
        let mut turns = Turns { disk: self.disk.wants(self.dmacon), ..Turns::default() };
        let mut sound = [0; 4];
        for (n, channel) in self.channels.iter().enumerate() {
            turns.audio[n] = channel.wants().filter(|_| self.channel_on(n));
            // A channel that changes the next one's sound isn't heard itself.
            sound[n] = if self.adkcon >> n & 0x11 != 0 { 0 } else { channel.sound() };
        }
        Out {
            level: (asking & 0x3FFF).checked_ilog2().map_or(0, |bit| LEVELS[bit as usize]),
            turns,
            sound,
            disk_bit: self.disk.writing_bit(),
            serial: self.serial_sent,
        }
    }

    fn clock(&mut self, pins: &In) {
        let mut asked = u16::from(pins.vertical_blank) << 5 | u16::from(pins.blitter_done) << 6;
        // Sound: each channel's step, and what an attached one does to the next.
        for n in 0..4 {
            let on = self.channel_on(n);
            let came = (pins.rga == AUD + n as u16 * 16 + 10).then_some(pins.data);
            let step = self.channels[n].clock(on, came, self.intreq >> (7 + n) & 1 != 0);
            asked |= u16::from(step.interrupt) << (7 + n);
            if let Some((word, second)) = step.played && n < 3 {
                let (volume, period) = (self.adkcon >> n & 1 != 0, self.adkcon >> (n + 4) & 1 != 0);
                let next = &mut self.channels[n + 1];
                // With both, the words are a volume and a period in turn.
                match (volume, period) {
                    (true, true) if second => next.write(6, word),
                    (true, _) => next.write(8, word),
                    (false, true) => next.write(6, word),
                    _ => {}
                }
            }
        }
        let disk = self.disk.clock(self.dmacon, self.adkcon, pins.disk_bit, pins.disk_word_taken);
        asked |= u16::from(disk.done) << 1 | u16::from(disk.synced) << 12;
        // The serial port sends a word as long as it has bits up to its last 1, and a start bit.
        self.serial_sent = None;
        match &mut self.serial {
            Some((word, left)) => {
                *left -= 1;
                if *left == 0 {
                    self.serial_sent = Some(*word);
                    self.serial = None;
                }
            }
            None => {
                if let Some(word) = self.serial_next.take() {
                    let bits = 17 - word.leading_zeros();
                    self.serial = Some((word, bits * (u32::from(self.serper & 0x7FFF) + 1)));
                    asked |= 1;
                }
            }
        }
        self.write(pins.rga, pins.data);
        // The CIAs hold their lines until they're read, so clearing the bit alone doesn't end those.
        self.intreq |= asked | u16::from(pins.ports) << 3 | u16::from(pins.external) << 13;
    }
}
