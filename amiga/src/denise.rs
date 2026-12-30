//! Denise, the ECS one (8373): the bitplanes and sprites made into colours. It counts pixels for itself from the
//! strobe at each line's start, in low resolution pixels, two a colour clock.

use crate::chip::{Chip, Set};
use crate::reg::{self, *};

/// The super-high resolution pixels in a colour clock.
pub const PIXELS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct In {
    pub rga: u16,
    pub data: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    /// The colours of the clock before, four bits each of red, green and blue, and `ZD`.
    pub pixels: [u16; PIXELS],
}

/// The pin that tells a genlock to show its video in place of a pixel, beside the colour. It's only worked out with a
/// genlock fitted.
pub const ZD: u16 = 1 << 12;

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Sprite {
    pos: u16,
    ctl: u16,
    data: [u16; 2],
    /// Its picture has been written, so it's drawn when the beam gets there; writing SPRxCTL puts it away.
    armed: bool,
    shift: [u16; 2],
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Denise {
    pub set: Set,
    /// The low resolution pixel the next clock starts at.
    h: u16,
    /// In a line of the vertical blank, by its strobe.
    blank: bool,
    window: bool,
    bplcon: [u16; 4],
    diwstrt: u16,
    diwstop: u16,
    /// DIWHIGH, while it holds: writing either of the others puts it by.
    diwhigh: Option<u16>,
    data: [u16; 6],
    /// All the planes' words as they were when BPL1DAT was written, taken up a pixel into the clock after.
    arriving: Option<[u16; 6]>,
    held: [u16; 6],
    /// The words held haven't yet been put in the shifters: the odd planes', and the even ones'.
    armed: [bool; 2],
    shift: [u16; 6],
    /// The colour registers with a genlock's bit set.
    keyed: u32,
    /// The register the last colour came from, if it was from one.
    from: Option<u8>,
    pub genlock: bool,
    /// Hold and modify's colour so far.
    modified: u16,
    sprites: [Sprite; 8],
    colours: [u16; 32],
    pixels: [u16; PIXELS],
    /// The mouse and joystick counters, JOY0DAT and JOY1DAT, as what's plugged in has turned them.
    pub joy: [u16; 2],
    /// CLXCON, and what's run into what since CLXDAT was read.
    collide: u16,
    collided: u16,
}

impl Default for Denise {
    fn default() -> Denise {
        Denise {
            set: Set::Ecs,
            h: 0,
            blank: true,
            window: false,
            bplcon: [0; 4],
            diwstrt: 0,
            diwstop: 0,
            diwhigh: None,
            data: [0; 6],
            arriving: None,
            held: [0; 6],
            armed: [false; 2],
            shift: [0; 6],
            keyed: 0,
            from: None,
            genlock: false,
            modified: 0,
            sprites: [Sprite::default(); 8],
            colours: [0; 32],
            pixels: [0; PIXELS],
            joy: [0; 2],
            collide: 0,
            collided: 0,
        }
    }
}

impl Denise {
    pub fn read(&self, rga: u16) -> Option<u16> {
        match rga {
            // The older chip has no such register, and leaves the bus floating.
            DENISEID => (self.set != Set::Ocs).then_some(0xFFFC),
            JOY0DAT => Some(self.joy[0]),
            JOY1DAT => Some(self.joy[1]),
            CLXDAT => Some(self.collided | 0x8000),
            _ => None,
        }
    }

    /// What reading a register does to it.
    pub fn was_read(&mut self, rga: u16) {
        if rga == CLXDAT {
            self.collided = 0;
        }
    }

    /// What runs into what in a pixel of the window, for CLXDAT.
    fn run_together(&mut self) {
        let con = self.collide;
        // Where the planes looked at aren't as they're to be: the odd ones and the even ones apart.
        let unlike = (u16::from(self.plane_bits()) ^ con) & con >> 6 & 0x3F;
        let fields = [unlike & 0x15 == 0, unlike & 0x2A == 0];
        let shows = |n: usize| (self.sprites[n].shift[0] | self.sprites[n].shift[1]) >> 15 != 0;
        // An odd sprite counts with the even one before it if it's asked for.
        let pairs: [bool; 4] = std::array::from_fn(|pair| shows(pair * 2) || con >> (12 + pair) & 1 != 0 && shows(pair * 2 + 1));
        let mut found = u16::from(fields[0] && fields[1]);
        if pairs != [false; 4] {
            let mut bit = 9;
            for pair in 0..4 {
                found |= u16::from(pairs[pair] && fields[0]) << (1 + pair) | u16::from(pairs[pair] && fields[1]) << (5 + pair);
                for other in pair + 1..4 {
                    found |= u16::from(pairs[pair] && pairs[other]) << bit;
                    bit += 1;
                }
            }
        }
        self.collided |= found;
    }

    /// The window's first pixel and the one after its last. Without DIWHIGH a stop is always past 256.
    fn window_pixels(&self) -> (u16, u16) {
        let (start, stop) = (self.diwstrt & 0xFF, self.diwstop & 0xFF);
        match self.diwhigh {
            Some(high) => (start | (high & 0x20) << 3, stop | (high & 0x2000) >> 5),
            None => (start, stop | 0x100),
        }
    }

    /// The window opens or shuts if this is the pixel for it.
    fn open_or_shut(&mut self) {
        let (start, stop) = self.window_pixels();
        if self.h == start {
            self.window = true;
        } else if self.h == stop {
            self.window = false;
        }
    }

    /// The planes' bits at the front of the shifters, plane 1 in bit 0.
    fn plane_bits(&self) -> u8 {
        let planes = usize::from(reg::planes(self.bplcon[0]));
        self.shift[..planes].iter().enumerate().fold(0, |bits, (i, word)| bits | ((word >> 15) as u8) << i)
    }

    /// The frontmost sprite showing here: its pair, and its colour.
    fn sprite_bits(&self) -> Option<(u16, usize)> {
        let bits = |n: usize| {
            let [a, b] = self.sprites[n].shift;
            usize::from(a >> 15 | (b >> 15) << 1)
        };
        (0..4).find_map(|pair| {
            let (even, odd) = (bits(pair * 2), bits(pair * 2 + 1));
            // The odd one's attach bit makes one sprite of 15 colours of the two.
            let colour = if self.sprites[pair * 2 + 1].ctl & 0x80 != 0 {
                let both = even | odd << 2;
                if both == 0 { 0 } else { 16 + both }
            } else {
                match if even != 0 { even } else { odd } {
                    0 => 0,
                    bits => 16 + pair * 4 + bits,
                }
            };
            (colour != 0).then_some((pair as u16, colour))
        })
    }

    /// The colour of a pixel. (Super-high resolution's own way of sharing out the colour registers' bits isn't here
    /// yet: its four colours are taken from the first four registers.)
    fn colour(&mut self, new_pixel: bool) -> u16 {
        let [con0, _, con2, con3] = self.bplcon;
        if !self.window {
            self.modified = self.colours[0];
            let black = con0 & ECSENA != 0 && con3 & 0x20 != 0;
            self.from = (!black).then_some(0);
            return if black { 0 } else { self.colours[0] };
        }
        let bits = self.plane_bits();
        let planes = reg::planes(con0);
        let (front, second, playfield) = if con0 & DUAL != 0 {
            let one = bits & 1 | bits >> 1 & 2 | bits >> 2 & 4;
            let two = bits >> 1 & 1 | bits >> 2 & 2 | bits >> 3 & 4;
            let second = two != 0 && (one == 0 || con2 & 0x40 != 0);
            let index = if second { 8 + two } else { one };
            self.from = Some(index);
            (index != 0, second, self.colours[usize::from(index)])
        } else if con0 & HAM != 0 && planes >= 5 {
            if new_pixel {
                let value = u16::from(bits & 15);
                self.from = (bits >> 4 == 0).then_some(bits & 15);
                self.modified = match bits >> 4 {
                    0 => self.colours[usize::from(value)],
                    1 => self.modified & 0xFF0 | value,
                    2 => self.modified & 0x0FF | value << 8,
                    _ => self.modified & 0xF0F | value << 4,
                };
            }
            (bits != 0, true, self.modified)
        } else {
            let colour = self.colours[usize::from(bits & 31)];
            self.from = Some(bits & 31);
            // The sixth plane alone halves the colour.
            (bits != 0, true, if bits & 32 != 0 { colour >> 1 & 0x777 } else { colour })
        };
        let order = if second { con2 >> 3 & 7 } else { con2 & 7 };
        match self.sprite_bits() {
            Some((pair, colour)) if !front || pair < order => {
                self.from = Some(colour as u8);
                self.colours[colour]
            }
            _ => playfield,
        }
    }

    /// Whether a genlock shows its video in place of the pixel just made: where it's the background, unless the ECS
    /// chip is told to go by a plane, or by a bit of the colour registers.
    fn shows_video(&self) -> bool {
        let [con0, _, con2, con3] = self.bplcon;
        if self.set != Set::Ocs {
            let more = con0 & ECSENA != 0;
            // The pin gives a clock instead; or the border isn't to be seen through.
            if more && (con3 & 4 != 0 || !self.window && con3 & 0x10 != 0) {
                return false;
            }
            if con2 & 0xC00 != 0 {
                let plane = self.window && con2 & 0x800 != 0 && self.plane_bits() >> (con2 >> 12 & 7) & 1 != 0;
                return plane || con2 & 0x400 != 0 && self.from.is_some_and(|from| self.keyed >> from & 1 != 0);
            }
        }
        self.from == Some(0)
    }

    fn write(&mut self, rga: u16, data: u16) {
        if self.set == Set::Ocs && matches!(rga, DIWHIGH | BPLCON3) {
            return;
        }
        let data = if self.set == Set::Ocs && rga == BPLCON0 { data & !(SHRES | ECSENA) } else { data };
        match rga {
            // The strobe comes in a line's clock 1, so what follows is pixel 4.
            STREQU | STRVBL | STRHOR | STRLONG => {
                // The strobe's own clock is 2 and 3, the first places a window can open.
                for h in 2..4 {
                    self.h = h;
                    self.open_or_shut();
                }
                self.h = 4;
                self.blank = matches!(rga, STREQU | STRVBL);
            }
            BPLCON0 | BPLCON1 | BPLCON2 | BPLCON3 => self.bplcon[usize::from((rga - BPLCON0) >> 1)] = data,
            DIWSTRT => (self.diwstrt, self.diwhigh) = (data, None),
            DIWSTOP => (self.diwstop, self.diwhigh) = (data, None),
            DIWHIGH => self.diwhigh = Some(data),
            CLXCON => self.collide = data,
            0x110..=0x11A => {
                self.data[usize::from((rga - BPL1DAT) >> 1)] = data;
                if rga == BPL1DAT {
                    self.arriving = Some(self.data);
                }
            }
            0x140..=0x17E => {
                let sprite = &mut self.sprites[usize::from((rga - SPR) >> 3)];
                match rga & 6 {
                    0 => sprite.pos = data,
                    2 => (sprite.ctl, sprite.armed) = (data, false),
                    4 => (sprite.data[0], sprite.armed) = (data, true),
                    _ => sprite.data[1] = data,
                }
            }
            0x180..=0x1BE => {
                let n = usize::from((rga - COLOR00) >> 1);
                self.colours[n] = data & 0xFFF;
                self.keyed = self.keyed & !(1 << n) | u32::from(data >> 15) << n;
            }
            _ => {}
        }
    }
}

impl Chip for Denise {
    type In = In;
    type Out = Out;

    fn out(&self) -> Out {
        Out { pixels: self.pixels }
    }

    fn clock(&mut self, pins: &In) {
        let con0 = self.bplcon[0];
        // How many super-high pixels one of the bitplanes' is, and the pixels of the counter between their words.
        let (wide, between) = if con0 & SHRES != 0 { (1, 3) } else if con0 & HIRES != 0 { (2, 7) } else { (4, 15) };
        for half in 0..2 {
            if half == 1 && let Some(words) = self.arriving.take() {
                self.held = words;
                self.armed = [true; 2];
            }
            self.open_or_shut();
            for side in 0..2 {
                let scroll = self.bplcon[1] >> (side * 4) & between;
                if self.armed[side] && self.h.wrapping_sub(1) & between == scroll {
                    self.armed[side] = false;
                    for i in (side..6).step_by(2) {
                        self.shift[i] = self.held[i];
                    }
                }
            }
            for sprite in &mut self.sprites {
                if sprite.armed && self.h == (sprite.pos & 0xFF) << 1 | sprite.ctl & 1 {
                    sprite.shift = sprite.data;
                }
            }
            for i in 0..4 {
                if i % wide == 0 && self.window && !self.blank {
                    self.run_together();
                }
                let colour = self.colour(i % wide == 0);
                let video = if self.genlock && self.shows_video() { ZD } else { 0 };
                self.pixels[half * 4 + i] = if self.blank { 0 } else { colour | video };
                if i % wide == wide - 1 {
                    self.shift = self.shift.map(|word| word << 1);
                }
            }
            for sprite in &mut self.sprites {
                sprite.shift = sprite.shift.map(|word| word << 1);
            }
            self.h += 1;
        }
        self.write(pins.rga, pins.data);
    }
}
