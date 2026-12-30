//! Linda (1202): two lines of picture. One is filled from memory while the other goes to Monica, and they change
//! places as a line begins. She lines up planes that begin half way through a longword, and unpacks packed pixels.

use super::reg::Mode;

/// Longwords in a line's buffer, which bounds what a line can hold: 40 to each of sixteen planes.
pub const LONGS: usize = 640;
const PLANE: usize = 40;
/// The most pixels of a line.
pub const PIXELS: usize = 1280;

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
struct Bank {
    data: [u32; LONGS],
    mode: Mode,
    planes: u8,
    /// Pixels in the line, or none if it wasn't fetched.
    pixels: u16,
}

impl Bank {
    const EMPTY: Bank = Bank { data: [0; LONGS], mode: Mode::Planes, planes: 0, pixels: 0 };
}

#[derive(Clone, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Linda {
    banks: [Bank; 2],
    /// The one being filled.
    filling: usize,
    /// What Monica is given for each pixel: planes as a bit each, an index, or a colour of 24 bits.
    line: [u32; PIXELS],
}

impl Default for Linda {
    fn default() -> Linda {
        Linda { banks: [Bank::EMPTY; 2], filling: 0, line: [0; PIXELS] }
    }
}

/// A longword's bits, from the left.
const BITS: [u32; 32] = {
    let mut bits = [0; 32];
    let mut i = 0;
    while i < 32 {
        bits[i] = 1 << (31 - i);
        i += 1;
    }
    bits
};

impl Linda {
    /// A new line's fetch begins.
    pub fn begin(&mut self, mode: Mode, planes: u8, pixels: u32) {
        let bank = &mut self.banks[self.filling];
        (bank.mode, bank.planes, bank.pixels) = (mode, planes, pixels.min(PIXELS as u32) as u16);
        bank.data.fill(0);
    }

    /// The longword from memory that is the `at`th of a plane (or colour: red is 2, green 1 and blue 0), counted from
    /// where the plane's pointer was rounded down to. `odd` planes begin at a longword's second half.
    pub fn take(&mut self, plane: usize, at: usize, odd: bool, long: u32) {
        let bank = &mut self.banks[self.filling];
        // Planes have a place of forty longwords each; the rest are one after another, and the three colours by
        // double longwords in turn.
        let place = |at: usize| match bank.mode {
            Mode::Planes => (at < PLANE).then_some(plane * PLANE + at),
            Mode::Hybrid => Some((at / 2 * 3 + (2 - plane.min(2))) * 2 + at % 2),
            _ => Some(at),
        };
        if !odd {
            if let Some(to) = place(at).filter(|&to| to < LONGS) {
                bank.data[to] = long;
            }
            return;
        }
        if let Some(to) = at.checked_sub(1).and_then(place).filter(|&to| to < LONGS) {
            bank.data[to] |= long >> 16;
        }
        if let Some(to) = place(at).filter(|&to| to < LONGS) {
            bank.data[to] = long << 16;
        }
    }

    /// The line just filled is the one to show now, and nothing has come for the next.
    pub fn flip(&mut self) {
        self.filling ^= 1;
    }

    /// There's no picture on the line to show.
    pub fn blank(&mut self) {
        self.banks[self.filling ^ 1].pixels = 0;
    }

    /// Makes the pixels of the line to show. `row` is which of its four lines for the packed kinds.
    pub fn unpack(&mut self, row: usize) {
        let bank = &self.banks[self.filling ^ 1];
        let count = usize::from(bank.pixels);
        let line = &mut self.line[..count];
        let data = &bank.data;
        match bank.mode {
            Mode::Planes => {
                line.fill(0);
                for plane in 0..usize::from(bank.planes).min(16) {
                    let longs = &data[plane * PLANE..];
                    // By tests of a bit each, which a computer can do several of at once.
                    let set = |pixels: &mut [u32], long: u32| {
                        for (pixel, bit) in pixels.iter_mut().zip(BITS) {
                            *pixel |= if long & bit != 0 { 1 << plane } else { 0 };
                        }
                    };
                    let (whole, rest) = line.as_chunks_mut::<32>();
                    for (pixels, &long) in whole.iter_mut().zip(longs) {
                        if long != 0 {
                            set(pixels, long);
                        }
                    }
                    if let Some(&long) = longs.get(whole.len()) {
                        set(rest, long);
                    }
                }
            }
            Mode::Hybrid => {
                for (i, pixel) in line.iter_mut().enumerate() {
                    let byte = |colour: usize| {
                        let long = (i / 8 * 3 + colour) * 2 + i / 4 % 2;
                        data.get(long).map_or(0, |long| long >> (24 - i % 4 * 8) & 0xFF)
                    };
                    *pixel = byte(0) << 16 | byte(1) << 8 | byte(2);
                }
            }
            Mode::Chunky => {
                for (i, pixel) in line.iter_mut().enumerate() {
                    let word = data[i / 2] >> (16 - i % 2 * 16) & 0xFFFF;
                    *pixel = word >> 15 << 24 | (word >> 10 & 31) << 19 | (word >> 5 & 31) << 11 | (word & 31) << 3;
                }
            }
            Mode::Half8 | Mode::Half4 | Mode::Half2 => {
                let bits = bank.mode.bits() as usize;
                let (each, mask) = (32 / bits, (1u32 << bits) - 1);
                for (i, pixel) in line.iter_mut().enumerate() {
                    *pixel = data[i / each] >> (32 - bits - i % each * bits) & mask;
                }
            }
            // Each longword: the two colours, and sixteen bits that say which, four to a line.
            Mode::PackLut => {
                for (i, pixel) in line.iter_mut().enumerate() {
                    let long = data[i / 4];
                    let second = long >> (15 - row * 4 - i % 4) & 1 != 0;
                    *pixel = if second { long >> 16 } else { long >> 24 } & 0xFF;
                }
            }
            // The two colours of 24 bits, then the sixteen. (The order inside the 64 bits is as the packed kind above.)
            Mode::PackHy => {
                for (i, pixel) in line.iter_mut().enumerate() {
                    let (high, low) = (data[i / 4 * 2], data[i / 4 * 2 + 1]);
                    let second = low >> (15 - row * 4 - i % 4) & 1 != 0;
                    *pixel = if second { (high & 0xFF) << 16 | low >> 16 } else { high >> 8 };
                }
            }
        }
    }

    /// The line to show: its kind of pixel, how many planes, and the pixels.
    pub fn shown(&self) -> (Mode, u8, &[u32]) {
        let bank = &self.banks[self.filling ^ 1];
        (bank.mode, bank.planes, &self.line[..usize::from(bank.pixels)])
    }
}
