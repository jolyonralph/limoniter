//! Lisa, which took Denise's place in the AA chips: up to eight bitplanes and eight sprites, by up to 64 pixels at once,
//! made into colours of 24 bits from a palette of 256. Like Denise it counts pixels for itself from the strobe at each
//! line's start. Its counter goes by super-high resolution pixels, eight a colour clock.
//!
//! Written from the Hardware Reference Manual's and Commodore's own notes on AA. "To be measured" is what they leave
//! open.

use crate::chip::Chip;
use crate::denise::{In, PIXELS};
use crate::reg::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    /// The colours of the clock before, eight bits each of red, green and blue, and `ZD`.
    pub pixels: [u32; PIXELS],
}

/// As `denise::ZD`: the pixel's to give way to a genlock's video.
pub const ZD: u32 = 1 << 24;

/// The pins: Denise's, and the whole of a wide word, its first word uppermost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pins {
    pub bus: In,
    pub wide: u64,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Sprite {
    pos: u16,
    ctl: u16,
    data: [u64; 2],
    armed: bool,
    shift: [u64; 2],
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Lisa {
    /// The super-high resolution pixel the next clock starts at.
    h: u16,
    blank: bool,
    window: bool,
    bplcon: [u16; 5],
    fmode: u16,
    diwstrt: u16,
    diwstop: u16,
    diwhigh: Option<u16>,
    data: [u64; 8],
    arriving: Option<[u64; 8]>,
    held: [u64; 8],
    armed: [bool; 2],
    shift: [u64; 8],
    pub genlock: bool,
    /// Hold and modify's colour so far.
    modified: u32,
    sprites: [Sprite; 8],
    /// 24 bits each, and in bit 31 a genlock's.
    colours: [u32; 256],
    pixels: [u32; PIXELS],
    /// The mouse and joystick counters, JOY0DAT and JOY1DAT, as what's plugged in has turned them.
    pub joy: [u16; 2],
    /// It's an ECS Denise, on an A3000's board: what only Lisa has isn't there.
    pub older: bool,
    /// CLXCON and CLXCON2, and what's run into what since CLXDAT was read.
    collide: [u16; 2],
    collided: u16,
}

impl Default for Lisa {
    fn default() -> Lisa {
        Lisa {
            h: 0,
            blank: true,
            window: false,
            // The second playfield's colours from 8, and the sprites' from 16, as on the older chips.
            bplcon: [0, 0, 0, 0x0C00, 0x0011],
            fmode: 0,
            diwstrt: 0,
            diwstop: 0,
            diwhigh: None,
            data: [0; 8],
            arriving: None,
            held: [0; 8],
            armed: [false; 2],
            shift: [0; 8],
            genlock: false,
            modified: 0,
            sprites: [Sprite::default(); 8],
            colours: [0; 256],
            pixels: [0; PIXELS],
            joy: [0; 2],
            older: false,
            collide: [0; 2],
            collided: 0,
        }
    }
}

/// A sprite pixel that shows: its pair, and its colour.
type Shown = Option<(u16, u8)>;

/// Every other bit of eight, from the lowest, as four together.
fn alternate(bits: u8) -> u8 {
    bits & 1 | bits >> 1 & 2 | bits >> 2 & 4 | bits >> 3 & 8
}

/// Four bits of a colour as the upper and the lower four of each eight.
fn spread(data: u16) -> u32 {
    let data = u32::from(data);
    (data & 0xF00) << 8 | (data & 0xF0) << 4 | data & 0xF
}

impl Lisa {
    /// One, or an ECS Denise if it's to be the older.
    pub fn new(older: bool) -> Lisa {
        Lisa { older, ..Lisa::default() }
    }

    pub fn read(&self, rga: u16) -> Option<u16> {
        match rga {
            DENISEID => Some(if self.older { 0xFFFC } else { 0x00F8 }),
            JOY0DAT => Some(self.joy[0]),
            JOY1DAT => Some(self.joy[1]),
            CLXDAT => Some(self.collided | 0x8000),
            // The palette, while it's to be read.
            0x180..=0x1BE if self.bplcon[2] & READ_COLOURS != 0 => {
                let colour = self.colours[self.palette(rga)];
                let half = colour >> if self.bplcon[3] & LOW_HALF != 0 { 0 } else { 4 } & 0x0F0F0F;
                Some((half >> 8 | half >> 4) as u16 & 0xFF0 | half as u16 & 0xF | ((colour >> 31) as u16) << 15)
            }
            _ => None,
        }
    }

    /// What reading a register does to it.
    pub fn was_read(&mut self, rga: u16) {
        if rga == CLXDAT {
            self.collided = 0;
        }
    }

    /// Which of the 256 a colour register is, in the bank chosen.
    fn palette(&self, rga: u16) -> usize {
        usize::from(self.bplcon[3] >> 13) * 32 + usize::from((rga - COLOR00) >> 1)
    }

    /// The bits of BPLCON3 that only count with BPLCON0's asking for them.
    fn more(&self) -> u16 {
        if self.bplcon[0] & ECSENA != 0 { self.bplcon[3] } else { 0 }
    }

    fn window_pixels(&self) -> (u16, u16) {
        let (start, stop) = ((self.diwstrt & 0xFF) << 2, (self.diwstop & 0xFF) << 2);
        match self.diwhigh {
            Some(high) => (start | (high & 0x20) << 5 | high >> 3 & 3, stop | (high & 0x2000) >> 3 | high >> 11 & 3),
            None => (start, stop | 0x400),
        }
    }

    /// The window opens or shuts if this is the pixel for it.
    fn open_or_shut(&mut self) -> bool {
        let (start, stop) = self.window_pixels();
        if self.h == start || self.h == stop {
            self.window = self.h == start;
            return true;
        }
        false
    }

    /// How far a playfield's shown late, in super-high pixels: 0 for the odd planes' and 1 for the even ones'.
    fn scroll(&self, side: usize) -> u16 {
        let con1 = self.bplcon[1] >> (side * 4);
        (con1 & 0xF) << 2 | con1 >> 8 & 3 | (con1 >> 10 & 3) << 6
    }

    /// The planes' bits at the front of the shifters, plane 1 in bit 0.
    fn plane_bits(&self) -> u8 {
        let planes = usize::from(planes_aa(self.bplcon[0], self.fmode));
        self.shift[..planes].iter().enumerate().fold(0, |bits, (i, word)| bits | ((word >> 63) as u8) << i)
    }

    /// The bits at the front of each sprite.
    fn sprite_pixels(&self) -> [u8; 8] {
        self.sprites.map(|sprite| (sprite.shift[0] >> 63 | sprite.shift[1] >> 63 << 1) as u8)
    }

    /// The frontmost sprite showing here.
    fn sprite(&self, pixels: &[u8; 8]) -> Shown {
        let banks = [self.bplcon[4] >> 4 & 15, self.bplcon[4] & 15].map(|bank| (bank as u8) << 4);
        (0..4).find_map(|pair| {
            let (even, odd) = (pixels[pair * 2], pixels[pair * 2 + 1]);
            // An attached pair goes by the odd ones' bank.
            let colour = if self.sprites[pair * 2 + 1].ctl & 0x80 != 0 {
                (even | odd << 2 != 0).then_some(banks[1] | even | odd << 2)
            } else if even != 0 {
                Some(banks[0] | (pair as u8) << 2 | even)
            } else {
                (odd != 0).then_some(banks[1] | (pair as u8) << 2 | odd)
            };
            colour.map(|colour| (pair as u16, colour))
        })
    }

    /// The colour of a pixel, whether `new_pixel` is the first of one of the bitplanes'.
    fn colour(&mut self, bits: u8, sprites: &[u8; 8], new_pixel: bool) -> u32 {
        let [con0, _, con2, _, con4] = self.bplcon;
        let more = self.more();
        let border = !self.window;
        let mut from = Some(0);
        let mut playfield = self.colours[0];
        let (mut front, mut second) = (false, true);
        if border {
            self.modified = playfield;
            if more & BORDER_BLACK != 0 {
                (playfield, from) = (0, None);
            }
        } else {
            let turned = (con4 >> 8) as u8;
            let planes = planes_aa(con0, self.fmode);
            front = bits != 0;
            if con0 & DUAL != 0 {
                let (one, two) = (alternate(bits), alternate(bits >> 1));
                second = two != 0 && (one == 0 || con2 & 0x40 != 0);
                let further = [0, 2, 4, 8, 16, 32, 64, 128][usize::from(self.bplcon[3] >> 10 & 7)];
                let index = turned ^ if second { two + further } else { one };
                (from, playfield) = (Some(index), self.colours[usize::from(index)]);
            } else if con0 & HAM != 0 && planes >= 5 {
                if new_pixel {
                    // With eight planes the first two say what to do, and the others are six bits of a colour; with
                    // fewer it's the last two, and four.
                    let (what, value) = if planes == 8 { (bits & 3, bits >> 2) } else { (bits >> 4 & 3, bits & 15) };
                    let (part, kept) = if planes == 8 { (u32::from(value) << 2, 3) } else { (u32::from(value) * 0x11, 0) };
                    let put = |old: u32, up: u32| old & !((0xFF & !kept) << up) | part << up;
                    self.modified = match what {
                        0 => self.colours[usize::from(value ^ turned)],
                        1 => put(self.modified, 0),
                        2 => put(self.modified, 16),
                        _ => put(self.modified, 8),
                    };
                    from = (what == 0).then_some(value ^ turned);
                } else {
                    from = None;
                }
                playfield = self.modified;
            } else if planes == 6 && con2 & KILL_HALF == 0 {
                // The sixth plane alone halves the colour.
                let index = bits & 31 ^ turned;
                let colour = self.colours[usize::from(index)];
                from = Some(index);
                playfield = if bits & 32 != 0 { colour >> 1 & 0x7F7F7F | colour & 1 << 31 } else { colour };
            } else {
                from = Some(bits ^ turned);
                playfield = self.colours[usize::from(bits ^ turned)];
            }
        }
        let order = if second { con2 >> 3 & 7 } else { con2 & 7 };
        if (!border || more & BORDER_SPRITES != 0)
            && let Some((pair, colour)) = self.sprite(sprites)
            && (!front || pair < order)
        {
            (from, playfield) = (Some(colour), self.colours[usize::from(colour)]);
        }
        let colour = playfield & 0xFF_FFFF;
        if self.genlock && self.shows_video(from, playfield, bits) { colour | ZD } else { colour }
    }

    /// Whether a genlock shows its video in place of a pixel, as ECS's Denise decides it.
    fn shows_video(&self, from: Option<u8>, colour: u32, bits: u8) -> bool {
        let (con2, more) = (self.bplcon[2], self.more());
        if more & 4 != 0 || !self.window && more & 0x10 != 0 {
            return false;
        }
        if con2 & 0xC00 != 0 {
            let plane = self.window && con2 & 0x800 != 0 && bits >> (con2 >> 12 & 7) & 1 != 0;
            return plane || con2 & 0x400 != 0 && from.is_some() && colour >> 31 != 0;
        }
        from == Some(0)
    }

    /// What runs into what in a pixel of the window, for CLXDAT.
    fn run_together(&mut self, bits: u8, sprites: &[u8; 8]) {
        let [con, con2] = self.collide;
        // The planes looked at, and what each is to have: odd ones and even ones apart.
        let looked = (con >> 6 & 0x3F | con2 & 0xC0) as u8;
        let wanted = (con & 0x3F | con2 << 6 & 0xC0) as u8;
        let unlike = (bits ^ wanted) & looked;
        let fields = [unlike & 0x55 == 0, unlike & 0xAA == 0];
        let pairs: [bool; 4] = std::array::from_fn(|pair| sprites[pair * 2] != 0 || sprites[pair * 2 + 1] != 0 && con >> (12 + pair) & 1 != 0);
        let mut found = u16::from(fields[0] && fields[1]);
        let mut bit = 9;
        for pair in 0..4 {
            found |= u16::from(pairs[pair] && fields[0]) << (1 + pair) | u16::from(pairs[pair] && fields[1]) << (5 + pair);
            for other in pair + 1..4 {
                found |= u16::from(pairs[pair] && pairs[other]) << bit;
                bit += 1;
            }
        }
        self.collided |= found;
    }

    fn write(&mut self, pins: &Pins) {
        let In { rga, data } = pins.bus;
        let data = if self.older {
            match rga {
                BPLCON0 => data & !0x10,
                BPLCON1 => data & 0xFF,
                BPLCON2 => data & 0x7C7F,
                BPLCON3 => data & 0x35 | 0x0C00,
                DIWHIGH => data & !0x1818,
                BPLCON4 | FMODE | CLXCON2 => return,
                0x140..=0x17E if rga & 6 == 2 => data & !0x78,
                _ => data,
            }
        } else {
            data
        };
        match rga {
            // As in Denise: the strobe's clock is the line's second, and what follows is low resolution pixel 4.
            STREQU | STRVBL | STRHOR | STRLONG => {
                for h in 8..16 {
                    self.h = h;
                    self.open_or_shut();
                }
                self.h = 16;
                self.blank = matches!(rga, STREQU | STRVBL);
            }
            BPLCON0 | BPLCON1 | BPLCON2 | BPLCON3 | BPLCON4 => self.bplcon[usize::from((rga - BPLCON0) >> 1).min(4)] = data,
            FMODE => self.fmode = data,
            CLXCON => self.collide = [data, 0],
            CLXCON2 => self.collide[1] = data,
            DIWSTRT => (self.diwstrt, self.diwhigh) = (data, None),
            DIWSTOP => (self.diwstop, self.diwhigh) = (data, None),
            DIWHIGH => self.diwhigh = Some(data),
            0x110..=0x11E => {
                self.data[usize::from((rga - BPL1DAT) >> 1)] = pins.wide;
                if rga == BPL1DAT {
                    self.arriving = Some(self.data);
                }
            }
            0x140..=0x17E => {
                let sprite = &mut self.sprites[usize::from((rga - SPR) >> 3)];
                match rga & 6 {
                    0 => sprite.pos = data,
                    2 => (sprite.ctl, sprite.armed) = (data, false),
                    4 => (sprite.data[0], sprite.armed) = (pins.wide, true),
                    _ => sprite.data[1] = pins.wide,
                }
            }
            0x180..=0x1BE if self.bplcon[2] & READ_COLOURS == 0 => {
                let low = self.bplcon[3] & LOW_HALF != 0;
                let colour = &mut self.colours[usize::from(self.bplcon[3] >> 13) * 32 + usize::from((rga - COLOR00) >> 1)];
                *colour = if low { *colour & 0x80F0_F0F0 | spread(data) } else { (u32::from(data >> 15) << 31) | (spread(data) * 0x11) };
            }
            _ => {}
        }
    }
}

/// BPLCON2's bits: reading a colour register reads it and writing doesn't, and six planes are just that.
const READ_COLOURS: u16 = 1 << 8;
const KILL_HALF: u16 = 1 << 9;
/// BPLCON3's: colours are written by their lower halves, the border's black, and sprites show in it.
const LOW_HALF: u16 = 1 << 9;
const BORDER_BLACK: u16 = 1 << 5;
const BORDER_SPRITES: u16 = 1 << 1;

impl Chip for Lisa {
    type In = Pins;
    type Out = Out;

    fn out(&self) -> Out {
        Out { pixels: self.pixels }
    }

    fn clock(&mut self, pins: &Pins) {
        if !self.plain_pixels() {
            self.any_pixels();
        }
        self.write(pins);
    }
}

impl Lisa {
    /// Not a thing the chip has: a short way to the eight pixels of a clock in which nothing begins or ends, with no
    /// sprite, second playfield, hold and modify or genlock. False, and nothing done, if it's not one of those.
    fn plain_pixels(&mut self) -> bool {
        let (start, stop) = self.window_pixels();
        let changes = |at: u16| at.wrapping_sub(self.h) < PIXELS as u16;
        if self.arriving.is_some() || self.armed != [false; 2] || self.genlock || changes(start) || changes(stop) {
            return false;
        }
        if self.sprites.iter().any(|sprite| sprite.armed || sprite.shift != [0; 2]) {
            return false;
        }
        let con0 = self.bplcon[0];
        if self.window && con0 & (DUAL | HAM) != 0 {
            return false;
        }
        let wide = 4 >> finer(con0);
        let gone = self.shift == [0; 8];
        if !self.window || self.blank {
            if !self.window {
                self.modified = self.colours[0];
            }
            let border = if self.more() & BORDER_BLACK != 0 { 0 } else { self.colours[0] & 0xFF_FFFF };
            self.pixels = [if self.blank { 0 } else { border }; PIXELS];
            if !gone {
                self.shift = self.shift.map(|word| word << (PIXELS / wide));
            }
        } else {
            let (turned, planes) = ((self.bplcon[4] >> 8) as u8, planes_aa(con0, self.fmode));
            let halves = planes == 6 && self.bplcon[2] & KILL_HALF == 0;
            // As `run_together`, with no sprites to do it.
            let [con, con2] = self.collide;
            let (looked, wanted) = ((con >> 6 & 0x3F | con2 & 0xC0) as u8, (con & 0x3F | con2 << 6 & 0xC0) as u8);
            for i in (0..PIXELS).step_by(wide) {
                let bits = if gone { 0 } else { self.plane_bits() };
                self.collided |= u16::from((bits ^ wanted) & looked == 0);
                let shown = if halves {
                    let colour = self.colours[usize::from(bits & 31 ^ turned)];
                    if bits & 32 != 0 { colour >> 1 & 0x7F7F7F } else { colour & 0xFF_FFFF }
                } else {
                    self.colours[usize::from(bits ^ turned)] & 0xFF_FFFF
                };
                self.pixels[i..i + wide].fill(shown);
                if gone {
                    self.pixels = [shown; PIXELS];
                    break;
                }
                self.shift = self.shift.map(|word| word << 1);
            }
        }
        self.h = self.h.wrapping_add(PIXELS as u16);
        true
    }

    /// The eight pixels of any clock.
    fn any_pixels(&mut self) {
        let finer = finer(self.bplcon[0]);
        // How many super-high pixels one of the bitplanes' is, and the pixels of the counter between their words.
        let wide = 4 >> finer;
        let between = (((64 * words(self.fmode)) >> finer) - 1) as u16;
        let scroll = [self.scroll(0) & between, self.scroll(1) & between];
        // Sprites' pixels are low resolution ones unless they're told, or half that on super-high resolution.
        let step: u16 = match self.bplcon[3] >> 6 & 3 {
            0 if finer == 2 && !self.older => 2,
            2 => 2,
            3 => 1,
            _ => 4,
        };
        let half = if self.fmode & SSCAN2 != 0 { 0x7F } else { 0xFF };
        let starts = self.sprites.map(|sprite| if sprite.armed { (sprite.pos & half) << 3 | (sprite.ctl & 1) << 2 | sprite.ctl >> 3 & 3 } else { u16::MAX });
        let quiet = starts.iter().all(|start| *start == u16::MAX) && self.sprites.iter().all(|sprite| sprite.shift == [0; 2]);
        let mut sprites = self.sprite_pixels();
        let mut colour = None;
        for i in 0..PIXELS as u16 {
            if i == 4 && let Some(words) = self.arriving.take() {
                self.held = words;
                self.armed = [true; 2];
            }
            let mut changed = self.open_or_shut();
            for side in 0..2 {
                if self.armed[side] && self.h.wrapping_sub(4) & between == scroll[side] {
                    self.armed[side] = false;
                    for plane in (side..8).step_by(2) {
                        self.shift[plane] = self.held[plane];
                    }
                    changed = true;
                }
            }
            if !quiet {
                for (sprite, start) in self.sprites.iter_mut().zip(starts) {
                    if self.h == start {
                        sprite.shift = sprite.data;
                    }
                }
                let now = self.sprite_pixels();
                changed |= now != sprites;
                sprites = now;
            }
            let new = u32::from(i) % wide == 0;
            let shown = match colour {
                Some(colour) if !new && !changed => colour,
                _ => {
                    let bits = self.plane_bits();
                    if self.window && !self.blank {
                        self.run_together(bits, &sprites);
                    }
                    self.colour(bits, &sprites, new)
                }
            };
            colour = Some(shown);
            self.pixels[usize::from(i)] = if self.blank { 0 } else { shown };
            if u32::from(i) % wide == wide - 1 {
                self.shift = self.shift.map(|word| word << 1);
            }
            if !quiet {
                for (sprite, start) in self.sprites.iter_mut().zip(starts) {
                    // Each counts from where it started.
                    if sprite.shift != [0; 2] && (self.h.wrapping_sub(start) & (step - 1) == step - 1 || start == u16::MAX && self.h & (step - 1) == step - 1) {
                        sprite.shift = sprite.shift.map(|word| word << 1);
                    }
                }
            }
            self.h = self.h.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The short way to a clock's pixels leaves everything as the long way does.
    #[test]
    fn plain_pixels_are_as_any() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 16
        };
        let mut taken = [0; 3];
        for _ in 0..200_000 {
            let mut lisa = Lisa { h: (random() % 1900) as u16, ..Lisa::default() };
            (lisa.blank, lisa.window) = (random() % 4 == 0, random() % 3 != 0);
            lisa.bplcon = std::array::from_fn(|_| random() as u16);
            lisa.bplcon[0] &= if random() % 4 == 0 { 0xFFFF } else { !(HAM | DUAL) };
            (lisa.fmode, lisa.diwstrt, lisa.diwstop) = (random() as u16, random() as u16, random() as u16);
            lisa.diwhigh = (random() % 2 == 0).then(|| random() as u16);
            if random() % 4 != 0 {
                lisa.shift = std::array::from_fn(|_| random() << 16 ^ random() << 40);
            }
            lisa.modified = random() as u32;
            lisa.colours = std::array::from_fn(|_| random() as u32 & 0x80FF_FFFF);
            lisa.collide = [random() as u16 & random() as u16, random() as u16 & random() as u16];
            lisa.armed[0] = random() % 16 == 0;
            lisa.sprites[3].armed = random() % 16 == 0;
            let mut long = lisa;
            if lisa.plain_pixels() {
                taken[if lisa.blank { 0 } else { 1 + usize::from(lisa.window) }] += 1;
                long.any_pixels();
                assert_eq!(format!("{lisa:?}"), format!("{long:?}"));
            }
        }
        assert!(taken.iter().all(|&n| n > 10_000), "{taken:?}");
    }
}
