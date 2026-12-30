//! The Apple Sound Chip of the SE/30 and the Macintosh II family: two buffers of a kilobyte that a program keeps filled, or four voices
//! that go round tables of 512 bytes at any pitch. The Guide to the Macintosh Family Hardware says what it does and that programs
//! shouldn't use it; the registers' places are from NetBSD's header and from what the ROMs do.

use std::collections::VecDeque;

const BUFFER: usize = 0x400;
/// The voices' places and steps, a long each, in 32,768ths of a byte.
const VOICES: usize = 0x810;

pub struct Asc {
    memory: Vec<u8>,
    buffers: [VecDeque<u8>; 2],
    last: [u8; 2],
    /// Which buffers are half empty, and which empty or full, since it was last asked.
    flags: u8,
    /// Its line to the VIA.
    pub asks: bool,
}

impl Default for Asc {
    fn default() -> Asc {
        Asc { memory: vec![0; 0x830], buffers: Default::default(), last: [0x80; 2], flags: 0, asks: false }
    }
}

impl Asc {
    pub fn read(&mut self, address: u32) -> u8 {
        match address as usize & 0xFFF {
            // The first kind of the chip.
            0x800 => 0,
            0x804 => {
                self.asks = false;
                std::mem::take(&mut self.flags)
            }
            at => self.memory.get(at).copied().unwrap_or(0),
        }
    }

    pub fn write(&mut self, address: u32, value: u8) {
        let at = address as usize & 0xFFF;
        match at {
            0..=0x7FF if self.memory[0x801] & 3 == 1 => {
                let which = at / BUFFER;
                let buffer = &mut self.buffers[which];
                if buffer.len() < BUFFER {
                    buffer.push_back(value);
                }
                if buffer.len() == BUFFER {
                    self.flags |= 2 << (which * 2);
                }
                return;
            }
            0x801 if self.memory[at] != value => self.clear(),
            0x803 if value & 0x80 != 0 => self.clear(),
            0x804 => return,
            _ => {}
        }
        if let Some(byte) = self.memory.get_mut(at) {
            *byte = value;
        }
    }

    fn clear(&mut self) {
        self.buffers.iter_mut().for_each(VecDeque::clear);
        self.last = [0x80; 2];
        self.flags = 0;
        self.asks = false;
    }

    /// The next sample, from -1 to 1 with the volume: there are 22,255 a second. The two sides are heard as one.
    pub fn sample(&mut self) -> f64 {
        let volume = f64::from(self.memory[0x806] >> 5) / 7.0;
        let level = match self.memory[0x801] & 3 {
            1 => {
                let stereo = self.memory[0x802] & 2 != 0;
                for which in 0..2 {
                    let Some(byte) = self.buffers[which].pop_front() else { continue };
                    self.last[which] = byte;
                    let flag = match self.buffers[which].len() {
                        511 => 1,
                        0 => 3,
                        _ => continue,
                    };
                    self.flags |= flag << (which * 2);
                    self.asks = true;
                }
                let [a, b] = self.last.map(|byte| (f64::from(byte) - 128.0) / 128.0);
                if stereo { (a + b) / 2.0 } else { a }
            }
            2 => {
                let mut sum = 0.0;
                for voice in 0..4 {
                    let long = |at: usize| u32::from_be_bytes([self.memory[at], self.memory[at + 1], self.memory[at + 2], self.memory[at + 3]]);
                    let at = VOICES + voice * 8;
                    let place = long(at).wrapping_add(long(at + 4)) & 0xFF_FFFF;
                    self.memory[at..at + 4].copy_from_slice(&place.to_be_bytes());
                    sum += (f64::from(self.memory[voice * 512 + (place >> 15) as usize]) - 128.0) / 128.0;
                }
                sum / 4.0
            }
            _ => 0.0,
        };
        level * volume
    }
}
