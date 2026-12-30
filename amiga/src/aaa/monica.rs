//! Monica (1201): the pixels Linda gives her and the sprites made into colours of 24 bits. Nothing she's told but a
//! colour changes the line being shown: the rest is held, and taken up as the next begins (`latch`).

use super::linda::Linda;
use super::reg::*;
use crate::reg::*;

/// The most pixels of a line, blanking and all.
pub const WIDTH: usize = 2048;

/// A sprite as it's written, and as it's shown.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Sprite {
    /// Where it begins, in high resolution pixels.
    start: u16,
    /// Its pixels are a high resolution pixel wide, not two.
    fine: bool,
    attached: bool,
    /// Shown outside the display window too.
    everywhere: bool,
    mirrored: bool,
    /// Times it's repeated after the first.
    repeats: u8,
    /// Pixels to a line of it when its data are longwords: 32, 64 or 128.
    wide: u8,
    /// Its data were written as words, so it's 16 wide.
    narrow: bool,
    /// Its picture has been written; writing its control word puts it away.
    armed: bool,
    /// The two planes of its picture, the first pixel in the top bit.
    data: [u128; 2],
}

impl Sprite {
    fn width(&self) -> u32 {
        if self.narrow { 16 } else { u32::from(self.wide) }
    }

    /// Its bits at a pixel counted from its start.
    fn bits(&self, at: u32) -> usize {
        let at = at >> u32::from(!self.fine);
        let (turn, mut x) = (at / self.width(), at % self.width());
        if turn > u32::from(self.repeats) {
            return 0;
        }
        if self.mirrored && turn & 1 != 0 {
            x = self.width() - 1 - x;
        }
        let bit = |plane: u128| (plane >> (127 - x) & 1) as usize;
        bit(self.data[0]) | bit(self.data[1]) << 1
    }

    /// The pixel after its last.
    fn end(&self) -> u32 {
        u32::from(self.start) + ((self.width() * (u32::from(self.repeats) + 1)) << u32::from(!self.fine))
    }
}

/// The registers that are held for the next line.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Controls {
    bplcon: [u16; 5],
    diwstrt: u16,
    diwstop: u16,
    ddfstrt: u16,
    /// Planes that count in a collision, and what they must be: 16 of planes, 24 of a chunky pixel.
    collide: [u32; 2],
    collide_chunky: [u32; 2],
    /// CLXCON's four bits that bring in the odd sprites.
    collide_odd: u8,
    /// BPLOFF: the even and odd sprites', and the even and odd playfields'.
    offsets: [u8; 4],
    sprites: [Sprite; 8],
}

#[derive(Clone, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Monica {
    /// The pixel of the line, from 4 as it begins; the count goes on until Andrea's reset has come through.
    h: u16,
    reset_in: Option<u8>,
    window: bool,
    held: Controls,
    now: Controls,
    /// The line is inside the display window, from Andrea.
    open: bool,
    /// The sprites that show on this line.
    showing: [u8; 8],
    count: usize,
    ham: u32,
    pub genlock: bool,
    clxdat: u16,
    /// The overlay: the bits held, and the pixel of the line they begin at.
    overlay: u128,
    overlay_at: i32,
    overlay_coming: u128,
    colours: [u32; 256],
}

impl Default for Monica {
    fn default() -> Monica {
        let sprites = [Sprite { wide: 32, ..Sprite::default() }; 8];
        let mut held = Controls { offsets: [0x10, 0x10, 0, 0], sprites, ..Controls::default() };
        held.bplcon[4] = 0x11;
        Monica {
            h: 0,
            reset_in: None,
            window: false,
            held,
            now: held,
            open: false,
            showing: [0; 8],
            count: 0,
            ham: 0,
            genlock: false,
            clxdat: 0,
            overlay: 0,
            overlay_at: 0,
            overlay_coming: 0,
            colours: [0; 256],
        }
    }
}

/// Beside a colour: a genlock shows its video in place of it. The bit is the colour table's own, and it's only worked out
/// with a genlock fitted.
pub const ZD: u32 = 1 << 31;
/// And where a pixel of 16 bits has it, once it's taken apart.
const KEY: u32 = 1 << 24;

/// PCLKs from Andrea's reset to Monica's own line beginning, at 4.
const RESET_DELAY: u8 = 14;

impl Monica {
    /// A register read; CLXDAT is cleared by it.
    pub fn read(&mut self, rga: u16) -> Option<u32> {
        match rga {
            // One graphics chip of each kind. In the upper byte AA has how wide its memory is, low for the widest,
            // and AA's programs choose their modes by it. (Chosen: the document has the lower one only.)
            DENISEID => Some(0xFCF0),
            CLXDAT => Some(u32::from(std::mem::take(&mut self.clxdat)) | 0x8000),
            BPLOFFR => Some(u32::from_be_bytes(self.held.offsets)),
            COLORNR..COLORNW => Some(self.colours[usize::from(rga - COLORNR) / 4]),
            _ => None,
        }
    }

    /// Whether writing a register changes the pixels from here on, rather than from the next line.
    pub fn at_once(rga: u16) -> bool {
        matches!(rga, 0x180..=0x1BE | COLORNW.. | CLXDAT | BPLOVRDAT)
    }

    pub fn write(&mut self, rga: u16, data: u32) {
        let held = &mut self.held;
        let word = data as u16;
        match rga {
            BPLCON0 | BPLCON1 | BPLCON2 | BPLCON3 => held.bplcon[usize::from(rga - BPLCON0) / 2] = word,
            // The bank of the sprites are BPLOFF's own upper bits.
            BPLCON4 => {
                held.bplcon[4] = word;
                (held.offsets[0], held.offsets[1]) = (word as u8 & 0xF0, (word as u8) << 4);
            }
            BPLOFFN => {
                held.offsets = data.to_be_bytes();
                held.bplcon[4] &= 0xFF;
            }
            // The old registers leave the new low bits clear. Without DIWHIGH a stop is past 256.
            DIWSTRT => held.diwstrt = (word & 0xFF) << 1,
            DIWSTOP => held.diwstop = (word & 0xFF | 0x100) << 1,
            DIWHIGH => {
                held.diwstrt = held.diwstrt & 0x1FE | (word & 0x20) << 4;
                held.diwstop = held.diwstop & 0x1FE | (word & 0x2000) >> 4;
            }
            DIWSTRTX => held.diwstrt = word & 0x7FF,
            DIWSTOPX => held.diwstop = word & 0x7FF,
            DDFSTRT => held.ddfstrt = ddf(word),
            CLXCON => {
                held.collide_odd = (word >> 12) as u8;
                held.collide = [u32::from(word >> 6 & 63), u32::from(word & 63)];
            }
            CLXCONX => held.collide = [data >> 16, data & 0xFFFF],
            CLXCONOEN => held.collide_chunky[0] = data & 0xFF_FFFF,
            CLXCONODN => held.collide_chunky[1] = data & 0xFF_FFFF,
            0x140..=0x17E => {
                let sprite = &mut held.sprites[usize::from(rga - SPR) / 8];
                match rga & 6 {
                    0 => {
                        sprite.start = sprite.start & 3 | (word & 0xFF) << 2;
                        sprite.wide = 32;
                    }
                    2 => {
                        sprite.start = sprite.start & 0x3FC | (word & 1) << 1 | word >> 4 & 1;
                        (sprite.attached, sprite.fine) = (word & 0x80 != 0, word & 8 != 0);
                        (sprite.everywhere, sprite.mirrored, sprite.repeats, sprite.armed) = (false, false, 0, false);
                    }
                    half => {
                        sprite.data[usize::from(half == 6)] = u128::from(word) << 112;
                        sprite.narrow = true;
                        sprite.armed |= half == 4;
                    }
                }
            }
            SPRDATX..=0x37C => self.sprite_data(rga, &[data]),
            SPRPOSX..=0x3BC => {
                let sprite = &mut held.sprites[usize::from(rga - SPRPOSX) / 8];
                if rga & 4 == 0 {
                    sprite.wide = if data >> 28 & 1 != 0 { 128 } else if data >> 27 & 1 != 0 { 64 } else { 32 };
                } else {
                    sprite.start = word & 0x7FF;
                    (sprite.everywhere, sprite.mirrored) = (data >> 25 & 1 != 0, data >> 24 & 1 != 0);
                    (sprite.attached, sprite.repeats) = (data >> 23 & 1 != 0, (data >> 17 & 63) as u8);
                    (sprite.fine, sprite.armed) = (data >> 16 & 1 != 0, false);
                }
            }
            // The old colours give each gun's four bits twice.
            0x180..=0x1BE => {
                let gun = |at: u32| (data >> at & 15) * 17;
                self.colours[usize::from(rga - COLOR00) / 2] = (data >> 15 & 1) << 31 | gun(8) << 16 | gun(4) << 8 | gun(0);
            }
            COLORNW..=0xFFC => self.colours[usize::from(rga - COLORNW) / 4] = data & 0x80FF_FFFF,
            _ => {}
        }
    }

    /// A sprite's picture in longwords: one, or a burst of two or four.
    pub fn sprite_data(&mut self, rga: u16, longs: &[u32]) {
        let sprite = &mut self.held.sprites[usize::from(rga - SPRDATX) / 8];
        let plane = longs.iter().enumerate().fold(0u128, |all, (i, &long)| all | u128::from(long) << (96 - 32 * i as u32));
        let second = rga & 4 != 0;
        sprite.data[usize::from(second)] = plane;
        sprite.narrow = false;
        sprite.armed |= !second;
    }

    /// 128 bits of the overlay, for after those held.
    pub fn overlay(&mut self, longs: &[u32]) {
        self.overlay_coming = longs.iter().fold(0, |all, &long| all << 32 | u128::from(long));
    }

    /// Andrea's line has begun: hers does fourteen pixels on.
    pub fn reset(&mut self) {
        self.reset_in = Some(RESET_DELAY);
    }

    /// The registers held are taken up for the line about to be shown. `open` is whether it's in the window.
    pub fn latch(&mut self, open: bool) {
        self.now = self.held;
        self.open = open;
        self.count = 0;
        for (n, sprite) in self.now.sprites.iter().enumerate() {
            if sprite.armed && (open || sprite.everywhere) {
                self.showing[self.count] = n as u8;
                self.count += 1;
            }
        }
    }

    /// So many pixel clocks, with nothing written to her meanwhile: the colours go into the row, by their place in
    /// the line. `black` is the blanking pin. True if her line began in them: the row was changed for `next`.
    pub fn run(&mut self, mut pixels: u32, black: bool, linda: &Linda, picture: &mut [u32], row: &mut usize, next: usize) {
        while pixels > 0 {
            let most = self.reset_in.map_or(pixels, |left| pixels.min(u32::from(left)));
            let from = *row * WIDTH + usize::from(self.h);
            let room = WIDTH - usize::from(self.h).min(WIDTH);
            let took = most.min(room as u32) as usize;
            self.span(took, black, linda, &mut picture[from..from + took]);
            // Past the most a row holds nothing is kept, and she counts on.
            pixels -= most;
            if let Some(left) = &mut self.reset_in {
                *left -= most as u8;
                if *left == 0 {
                    (self.reset_in, self.h) = (None, 4);
                    (*row, self.ham) = (next, 0);
                    self.overlay_at = i32::MIN;
                }
            }
        }
    }

    fn span(&mut self, count: usize, black: bool, linda: &Linda, out: &mut [u32]) {
        let (start, stop) = (self.now.diwstrt, self.now.diwstop);
        let end = self.h + count as u16;
        let mut done = 0;
        while self.h < end {
            if self.h == start {
                self.window = true;
            } else if self.h == stop {
                self.window = false;
            }
            // On to where the window next opens or shuts.
            let until = [start, stop].into_iter().filter(|&at| at > self.h && at < end).min().unwrap_or(end);
            let length = usize::from(until - self.h);
            let out = &mut out[done..done + length];
            if black && self.count == 0 {
                out.fill(0);
            } else {
                self.colour(linda, out);
                if black {
                    out.fill(0);
                }
            }
            done += length;
            self.h = until;
        }
    }

    /// The pixels from `h` on, all of them in the window or all of them out of it.
    fn colour(&mut self, linda: &Linda, out: &mut [u32]) {
        let [con0, con1, con2, con3, con4] = self.now.bplcon;
        let new = con0 & ENBPLCN3 != 0;
        let border = if new && con3 & BRDBLNK != 0 { 0 } else { self.colours[0] & 0xFF_FFFF };
        let (mode, planes, line) = linda.shown();
        let inside = self.window && self.open;
        // What a genlock goes by: the background, unless it's told to go by a plane or by the colour table's own bit. The
        // border may be kept from it, and so may everything.
        let by_table = con2 & 0x400 != 0;
        let by_plane = (con2 & 0x800 != 0).then_some(con2 >> 12 & 7);
        let video = |index: Option<u8>, planes: u32, border: bool| {
            if !self.genlock || new && (con3 & 4 != 0 || border && con3 & (0x10 | BRDBLNK) != 0) {
                return 0;
            }
            let seen = if by_table || by_plane.is_some() {
                by_table && index.is_some_and(|index| self.colours[usize::from(index)] & ZD != 0) || by_plane.is_some_and(|plane| planes >> plane & 1 != 0)
            } else {
                index == Some(0)
            };
            if seen { ZD } else { 0 }
        };
        if self.count == 0 && (!inside || line.is_empty()) {
            out.fill(if inside { self.colours[0] & 0xFF_FFFF } else { border } | video(Some(0), 0, !inside));
            self.ham = self.colours[0] & 0xFF_FFFF;
            return;
        }
        let coarse = u32::from(con0 & HIRES == 0);
        // Where the line's first pixel shows, by when it was asked of Linda and how far each playfield is scrolled.
        let first = [con1 & 15, con1 >> 4 & 15].map(|scroll| self.now.ddfstrt as i32 + delay(mode, planes, coarse != 0) + i32::from(scroll & scrolls(mode, coarse != 0)) * 2);
        let two = con0 & DUAL != 0;
        let based = new && con3 & BASEN != 0;
        let offsets = if based { self.now.offsets } else { [0x10, 0x10, 0, 0] };
        let flip = if based { (con4 >> 8) as u8 } else { 0 };
        // A colour's place in the table, by the offsets or, if there's a BPLAM, that instead.
        let place = |index: u32, odd: bool| if flip != 0 { index as u8 ^ flip } else { (index as u8).wrapping_add(offsets[if odd { 3 } else { 2 }]) };
        let (ham8, ham6) = (con0 & HAM8 != 0 && planes > 2, con0 & HAM != 0 && planes >= 5);
        let half = planes == 6 && con2 & KILLEHB == 0;
        let direct = matches!(mode, Mode::Chunky | Mode::Hybrid | Mode::PackHy);
        let colours = &self.colours;
        let (wanted, match_) = (self.now.collide[0], self.now.collide[1]);
        // Most pictures are only colours from the table, or straight from memory.
        if inside && self.count == 0 && !self.genlock && !two && !ham8 && !ham6 && (mode != Mode::Planes || !half && first[0] == first[1]) {
            let from = i32::from(self.h) - first[0];
            let before = usize::try_from(-from).unwrap_or(0).min(out.len());
            let (left, out) = out.split_at_mut(before);
            let along = from.max(0) as usize;
            let there = (line.len() << coarse).saturating_sub(along).min(out.len());
            let (shown, right) = out.split_at_mut(there);
            let shade = |one: u32| if direct { one } else { colours[usize::from(place(one, false))] } & 0xFF_FFFF;
            let planes = mode == Mode::Planes;
            let mut same = planes && (left.len() + right.len() > 0) && match_ & wanted == 0;
            left.fill(shade(0));
            right.fill(shade(0));
            if coarse == 0 {
                for (out, &one) in shown.iter_mut().zip(line.get(along..).unwrap_or_default()) {
                    *out = shade(one);
                    same |= planes && (one ^ match_) & wanted == 0;
                }
            } else {
                for (i, out) in shown.iter_mut().enumerate() {
                    let one = line[(along + i) >> 1];
                    *out = shade(one);
                    same |= planes && (one ^ match_) & wanted == 0;
                }
            }
            self.clxdat |= u16::from(same);
            return;
        }
        let at = |x: i32| usize::try_from(x >> coarse).ok().and_then(|x| line.get(x)).copied().unwrap_or(0);
        for (i, out) in out.iter_mut().enumerate() {
            let h = i32::from(self.h) + i as i32;
            let (mut front, mut second, mut colour) = (false, true, border);
            let (mut one, mut both) = (0, 0);
            // The place in the table its colour is from, if it's from there.
            let mut from = Some(0);
            if inside {
                one = at(h - first[0]);
                if mode == Mode::Planes {
                    both = if first[0] == first[1] { one } else { one & 0x5555 | at(h - first[1]) & 0xAAAA };
                    if two {
                        let odd = squeeze(both);
                        let even = squeeze(both >> 1);
                        second = even != 0 && (odd == 0 || con2 & 0x40 != 0);
                        front = odd | even != 0;
                        // As in the older chips the second playfield's colours begin at 8, unless there's an offset.
                        let index = if second { place(if based { even } else { 8 + even }, false) } else { place(odd, true) };
                        from = Some(if second { index } else if odd == 0 { 0 } else { index });
                        colour = colours[usize::from(index)];
                    } else if ham8 {
                        // Planes 1 and 2 say what to do with the rest. With fewer than ten, what they change is
                        // the gun's upper bits. (Chosen: the document only says that all eight are replaced.) The
                        // lower ones stay as they were, as they do in AA.
                        front = both != 0;
                        let value = both >> 2 & 0xFF;
                        let kept = 10 - u32::from(planes.min(10));
                        self.ham = hold(self.ham, both & 3, colours[value as usize], value << kept, (1 << kept) - 1);
                        from = (both & 3 == 0).then_some(value as u8);
                        colour = self.ham;
                    } else if ham6 {
                        front = both & 63 != 0;
                        let value = both & 15;
                        self.ham = hold(self.ham, both >> 4 & 3, colours[value as usize], value * 17, 0);
                        from = (both >> 4 & 3 == 0).then_some(value as u8);
                        colour = self.ham;
                    } else {
                        front = both & 0xFF != 0;
                        from = Some(if front { place(both, false) } else { 0 });
                        colour = if half && both & 32 != 0 { colours[usize::from(place(both & 31, false))] >> 1 & 0x7F_7F7F } else { colours[usize::from(place(both, false))] };
                    }
                } else {
                    front = one != 0;
                    colour = if direct { one } else { colours[usize::from(place(one, false))] };
                    from = if direct { None } else if front { Some(place(one, false)) } else { Some(0) };
                    // The overlay is the second playfield, of one plane.
                    if two {
                        second = false;
                        let x = (h - first[0]) >> coarse;
                        if x >= 0 && x & 127 == 0 && x != self.overlay_at {
                            (self.overlay_at, self.overlay) = (x, self.overlay_coming);
                        }
                        if x >= 0 && self.overlay >> (127 - (x & 127)) & 1 != 0 && (one == 0 || con2 & 0x40 != 0) {
                            (front, second, from) = (true, true, None);
                            colour = colours[usize::from(place(if based { 1 } else { 9 }, false))];
                        }
                    }
                }
            }
            if self.count > 0 {
                let mut bits = [0usize; 8];
                let mut any = false;
                for &n in &self.showing[..self.count] {
                    let sprite = &self.now.sprites[usize::from(n)];
                    let along = h - i32::from(sprite.start);
                    if along >= 0 && (h as u32) < sprite.end() && (inside || sprite.everywhere) {
                        bits[usize::from(n)] = sprite.bits(along as u32);
                        any |= bits[usize::from(n)] != 0;
                    }
                }
                if any {
                    // A chunky picture is one playfield, with a mask of its own.
                    let unlike = if mode == Mode::Planes { (both ^ match_) & wanted } else if (one ^ self.now.collide_chunky[1]) & self.now.collide_chunky[0] == 0 { 0 } else { !0 };
                    let order = if second { con2 >> 3 & 7 } else { con2 & 7 };
                    let shown = (0..4).find_map(|pair| {
                        let (even, odd) = (bits[pair * 2], bits[pair * 2 + 1]);
                        // An attached pair takes its bank from the odd one. (Chosen.)
                        let index = if self.now.sprites[pair * 2 + 1].attached {
                            (even | odd << 2 != 0).then(|| offsets[1].wrapping_add((even | odd << 2) as u8))
                        } else if even != 0 {
                            Some(offsets[0].wrapping_add((pair * 4 + even) as u8))
                        } else {
                            (odd != 0).then(|| offsets[1].wrapping_add((pair * 4 + odd) as u8))
                        };
                        index.map(|index| (pair as u16, index))
                    });
                    if let Some((_, index)) = shown.filter(|(pair, _)| !front || *pair < order) {
                        (colour, from) = (colours[usize::from(index)], Some(index));
                    }
                    self.clxdat |= collisions(&bits, self.now.collide_odd, inside.then_some(unlike));
                }
            }
            if inside && mode == Mode::Planes && (both ^ match_) & wanted == 0 {
                self.clxdat |= 1;
            }
            // A pixel of 16 bits has a bit of its own for it.
            let own = if self.genlock && from.is_none() && mode == Mode::Chunky && colour & KEY != 0 { ZD } else { 0 };
            *out = colour & 0xFF_FFFF | own | if self.genlock { video(from, both, !inside) } else { 0 };
        }
    }
}

/// Hold and modify: a colour from the table, or one gun of the last changed.
#[inline]
fn hold(last: u32, what: u32, colour: u32, gun: u32, kept: u32) -> u32 {
    let up = match what {
        0 => return colour & 0xFF_FFFF,
        1 => 0,
        2 => 16,
        _ => 8,
    };
    last & !((0xFF & !kept) << up) | gun << up
}

/// Every other bit of 16, side by side.
#[inline]
fn squeeze(bits: u32) -> u32 {
    let mut bits = bits & 0x5555;
    bits = (bits | bits >> 1) & 0x3333;
    bits = (bits | bits >> 2) & 0x0F0F;
    (bits | bits >> 4) & 0xFF
}

/// CLXDAT's bits for the sprites here: with each other, and with each playfield whose planes match. `unlike` has the
/// planes that don't.
fn collisions(bits: &[usize; 8], odd: u8, unlike: Option<u32>) -> u16 {
    let there: [bool; 4] = std::array::from_fn(|pair| bits[pair * 2] != 0 || bits[pair * 2 + 1] != 0 && odd >> pair & 1 != 0);
    let mut found = 0;
    for (bit, (a, b)) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)].into_iter().enumerate() {
        found |= u16::from(there[a] && there[b]) << (9 + bit);
    }
    if let Some(unlike) = unlike {
        for (pair, _) in there.iter().enumerate().filter(|(_, there)| **there) {
            found |= u16::from(unlike & 0x5555 == 0) << (1 + pair) | u16::from(unlike & 0xAAAA == 0) << (5 + pair);
        }
    }
    found
}

/// DDFSTRT and DDFSTOP's places, in high resolution pixels: bits 7 to 0 as they were, H9 above and H01 on top.
pub fn ddf(word: u16) -> u16 {
    (word & 0x1FF) << 2 | (word >> 15) << 1
}

/// Pixels from DDFSTRT to a line's first pixel, as the document's table for programming it has them.
fn delay(mode: Mode, planes: u8, coarse: bool) -> i32 {
    match (mode, planes > 8, coarse) {
        (Mode::Planes, false, false) => 18,
        (Mode::Planes, false, true) => 34,
        (Mode::Planes, true, false) => 34,
        (Mode::Planes, true, true) => 66,
        _ => 40,
    }
}

/// The bits of a scroll that count, by how many pixels come to Monica at once.
fn scrolls(mode: Mode, coarse: bool) -> u16 {
    let most = match mode {
        Mode::Planes | Mode::Half2 => 15,
        Mode::Half4 => 7,
        Mode::Half8 | Mode::PackLut => 3,
        Mode::Chunky => 1,
        Mode::Hybrid | Mode::PackHy => 0,
    };
    if coarse { most } else { most >> 1 }
}
