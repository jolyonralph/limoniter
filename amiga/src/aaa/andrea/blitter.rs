//! Andrea's blitter: the old one, and beside it one of 32 bits that's given its work in pixels. It finds its own
//! masks and shifts, copies either way through any logic of three pictures, adds and subtracts pixels, draws lines
//! inside or outside a rectangle, sorts pixels and counts runs of them.
//!
//! It works in passes: `plan` lists the transfers a pass needs, each a turn on the bus of one longword or, with
//! bursts allowed, up to the four of a 16-byte line; when the last read has come the pass is worked out and its
//! writes listed.

use super::super::reg::*;
use crate::agnus::blitter::{Blitter as Old, Turn};

/// A turn on the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Transfer {
    pub address: u32,
    /// Longwords, inside one 16-byte line; none for one word of the old kind.
    pub longs: u8,
    pub write: bool,
    /// Which of its pictures: A, B, C or D.
    picture: u8,
}

const A: usize = 0;
const B: usize = 1;
const C: usize = 2;
const D: usize = 3;

/// What BLTFUNCX asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
enum Work {
    #[default]
    Copy,
    /// Bottom to top and right to left.
    Reverse,
    Line,
    Tally,
    Sort,
}

/// Two 16-byte lines of a picture, by their address's bit 4.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Lines {
    tags: [u32; 2],
    valid: [u8; 2],
    data: [[u32; 4]; 2],
}

impl Lines {
    /// The longword at an address in longwords, if it's here.
    fn get(&self, long: u32) -> Option<u32> {
        let (slot, i) = ((long >> 2 & 1) as usize, (long & 3) as usize);
        (self.tags[slot] == long >> 2 && self.valid[slot] >> i & 1 != 0).then_some(self.data[slot][i])
    }

    fn put(&mut self, long: u32, data: u32) {
        let (slot, i) = ((long >> 2 & 1) as usize, (long & 3) as usize);
        if self.tags[slot] != long >> 2 {
            (self.tags[slot], self.valid[slot]) = (long >> 2, 0);
        }
        self.valid[slot] |= 1 << i;
        self.data[slot][i] = data;
    }

    /// 32 bits from any bit address. What isn't here reads as zeros: it's outside the rectangle, and masked.
    fn bits(&self, at: u32) -> u32 {
        let (long, shift) = (at >> 5, at & 31);
        let high = self.get(long).unwrap_or(0);
        if shift == 0 { high } else { high << shift | self.get(long.wrapping_add(1)).unwrap_or(0) >> (32 - shift) }
    }
}

/// A line's place, as Bresenham's method keeps it.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Along {
    x: i32,
    y: i32,
    error: i32,
    /// Steps left after this pixel, or none of the line left.
    left: Option<u32>,
    /// A pixel has been drawn in this row.
    dotted: bool,
}

/// A sort's or a tally's place in the list of pixels.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct List {
    at: u32,
    end: u32,
    carry: [u32; 2],
    swapped: bool,
    run: u32,
    out: u32,
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Blitter {
    old: Old,
    old_busy: bool,
    plane_mask: u32,
    /// A's, B's and D's bit addresses, widths in pixels, and origins (X then Y).
    maps: [u32; 3],
    widths: [u16; 3],
    origins: [[u16; 2]; 3],
    /// Height, then width.
    size: [u16; 2],
    constant: [u32; 3],
    func: u32,
    clip: [[i16; 2]; 2],
    colour: u32,
    pattern: u32,
    line_mask: u32,
    line_map: u32,
    line_width: u16,
    ends: [[i16; 2]; 2],
    busy: bool,
    zero: bool,
    pub bursts: bool,
    work: Work,
    /// Bus cycles it takes to work out where it begins.
    setting_up: u8,
    queue: [Option<Transfer>; 8],
    next: u8,
    count: u8,
    /// Reads are asked for and what follows them isn't done.
    planned: bool,
    rows: u16,
    /// Where this row begins in A, B and D, and D's bits done, or left in reverse.
    row: [u32; 3],
    done: u32,
    /// The longwords of D in this pass: the first, and how many.
    first: u32,
    longs: u8,
    held: [Lines; 3],
    output: [u32; 4],
    fill: bool,
    along: Along,
    /// The line's pixels gathered for one longword.
    gathered: Option<(u32, u32)>,
    list: List,
    /// The longword a sort's last pixel was in, of each source, once it's on to another.
    kept: [(u32, u32); 2],
}

impl Default for Blitter {
    fn default() -> Blitter {
        Blitter {
            old: Old::default(),
            old_busy: false,
            plane_mask: !0,
            maps: [0; 3],
            widths: [0; 3],
            origins: [[0; 2]; 3],
            size: [0; 2],
            constant: [!0; 3],
            func: 0,
            clip: [[0; 2]; 2],
            colour: 0,
            pattern: !0,
            line_mask: !0,
            line_map: 0,
            line_width: 0,
            ends: [[0; 2]; 2],
            busy: false,
            zero: false,
            bursts: false,
            work: Work::Copy,
            setting_up: 0,
            queue: [None; 8],
            next: 0,
            count: 0,
            planned: false,
            rows: 0,
            row: [0; 3],
            done: 0,
            first: 0,
            longs: 0,
            held: [Lines::default(); 3],
            output: [0; 4],
            fill: false,
            along: Along::default(),
            gathered: None,
            list: List::default(),
            kept: [(0, 0); 2],
        }
    }
}

/// The document gives no figure for the time to work out a blit's addresses, masks and shifts. (Chosen.)
const SET_UP: u8 = 4;

impl Blitter {
    pub fn busy(&self) -> bool {
        self.busy || self.old.busy
    }

    pub fn zero(&self) -> bool {
        if self.old_busy { self.old.zero } else { self.zero }
    }

    /// BLTPATRNR: a line's pattern, turned to where the next would begin.
    pub fn pattern(&self) -> u32 {
        self.pattern
    }

    /// What it'd use the bus for next.
    pub fn wants(&self) -> Option<Transfer> {
        if self.busy {
            return if self.setting_up > 0 { None } else { self.queue[usize::from(self.next)] };
        }
        let turn = self.old.wants()?;
        let picture = match turn {
            Turn::A => A,
            Turn::B => B,
            Turn::C => C,
            Turn::D => D,
            Turn::Inside => return None,
        };
        Some(Transfer { address: self.old.pointers[picture], longs: 0, write: picture == D, picture: picture as u8 })
    }

    /// The longwords for a write, or the word of the old kind.
    pub fn output(&self) -> [u32; 4] {
        if !self.busy {
            [u32::from(self.old.output()); 4]
        } else if matches!(self.work, Work::Sort | Work::Tally) {
            // These write a longword at a time, up to four in a pass.
            [self.output[usize::from(self.next & 3)]; 4]
        } else {
            self.output
        }
    }

    /// A bus cycle it could have had: used for what it `wants`, with the data read. True as a blit finishes.
    pub fn clock(&mut self, data: &[u32; 4]) -> bool {
        if !self.busy {
            return self.old.clock(data[0] as u16);
        }
        if self.setting_up > 0 {
            self.setting_up -= 1;
        } else if let Some(transfer) = self.queue[usize::from(self.next)] {
            if !transfer.write {
                for i in 0..transfer.longs {
                    self.held[usize::from(transfer.picture)].put((transfer.address >> 2) + u32::from(i), data[usize::from(i)]);
                }
            }
            self.next += 1;
        }
        while self.busy && self.setting_up == 0 && self.next == self.count {
            (self.next, self.count) = (0, 0);
            self.queue = [None; 8];
            if self.planned {
                self.planned = false;
                self.finish_pass();
            } else {
                self.plan();
            }
        }
        !self.busy
    }

    fn ask(&mut self, picture: usize, long: u32, longs: u8, write: bool) {
        self.queue[usize::from(self.count)] = Some(Transfer { address: long << 2, longs, write, picture: picture as u8 });
        self.count += 1;
    }

    /// Asks for longwords of a picture that aren't held, from one to another, a burst at a time.
    fn fetch(&mut self, picture: usize, from: u32, to: u32) {
        let mut long = from;
        while long.wrapping_sub(to) as i32 <= 0 {
            if self.held[picture].get(long).is_some() {
                long = long.wrapping_add(1);
                continue;
            }
            let count = if self.bursts { (4 - (long & 3)).min(to.wrapping_sub(long).wrapping_add(1)) } else { 1 };
            self.ask(picture, long, count as u8, false);
            long = long.wrapping_add(count);
        }
    }

    fn uses(&self, picture: usize) -> bool {
        self.func >> (8 + picture) & 1 != 0
    }

    /// Bits to a pixel: BLTFUNCX has them, and twice over. Its sixth size, 32, is five there.
    fn bpp(&self) -> u32 {
        1 << (self.func >> 24 & 7).min(5)
    }

    fn arithmetic(&self) -> bool {
        self.func >> 16 & 1 != 0
    }

    /// Whether its result depends on what D has already, masks aside.
    fn uses_c(&self) -> bool {
        if self.arithmetic() { matches!(self.func & 0xFF, 2 | 5) } else { self.func & 0x55 != self.func >> 1 & 0x55 }
    }

    /// The bits of this pass's longword that are inside the row, and may be changed.
    fn mask(&self, i: u32) -> u32 {
        let long = self.first.wrapping_add(i) << 5;
        let (from, bits) = (self.row[2].wrapping_sub(long) as i32, self.row_bits() as i32);
        let below = |at: i32| if at <= 0 { !0 } else if at >= 32 { 0 } else { !0u32 >> at };
        below(from) & !below(from.saturating_add(bits)) & self.plane_mask
    }

    fn row_bits(&self) -> u32 {
        u32::from(self.size[1]) * self.bpp()
    }

    fn start(&mut self, func: u32) {
        self.func = func;
        // The work a function register is for is in its own bits, so either one starts any.
        self.work = match func >> 12 & 15 {
            5..=7 => Work::Reverse,
            8 => Work::Line,
            0xB => Work::Tally,
            0xC | 0xD => Work::Sort,
            _ => Work::Copy,
        };
        self.busy = true;
        self.old_busy = false;
        self.zero = true;
        self.setting_up = SET_UP;
        (self.next, self.count, self.planned) = (0, 0, false);
        self.queue = [None; 8];
        self.held = [Lines::default(); 3];
        if self.work == Work::Line {
            self.start_line();
            return;
        }
        let bpp = self.bpp();
        self.rows = self.size[0];
        for i in 0..3 {
            let [x, y] = self.origins[i].map(u32::from);
            let corner = self.maps[i].wrapping_add(y.wrapping_mul(u32::from(self.widths[i])).wrapping_add(x).wrapping_mul(bpp));
            // Backwards, an origin is the lower right pixel of the rectangle, itself inside it. (Chosen.)
            self.row[i] = if self.work == Work::Reverse { corner.wrapping_add(bpp).wrapping_sub(self.row_bits()) } else { corner };
        }
        self.begin_row();
        self.list = List { end: u32::from(self.size[0]) * u32::from(self.size[1]), out: self.row[2] >> 5, ..List::default() };
        if self.list.end == 0 {
            self.rows = 0;
        }
    }

    fn begin_row(&mut self) {
        self.done = 0;
        self.fill = self.func >> 21 & 1 != 0;
        self.held = [Lines::default(); 3];
    }

    fn plan(&mut self) {
        match self.work {
            Work::Line => self.plan_line(),
            Work::Tally | Work::Sort => self.plan_list(),
            Work::Copy | Work::Reverse => {
                if self.rows == 0 {
                    self.busy = false;
                    return;
                }
                let bits = self.row_bits();
                let end = self.row[2].wrapping_add(bits);
                // The longwords of D to do now: to the end of its 16-byte line, or of the row.
                let (from, to);
                if self.work == Work::Copy {
                    from = self.row[2].wrapping_add(self.done);
                    let last = end.wrapping_sub(1) >> 5;
                    let far = if self.bursts { from >> 5 | 3 } else { from >> 5 };
                    let span = (last.wrapping_sub(from >> 5)).min(far - (from >> 5));
                    self.first = from >> 5;
                    self.longs = span as u8 + 1;
                    to = if span == last.wrapping_sub(self.first) { end } else { self.first.wrapping_add(span + 1) << 5 };
                    self.done = to.wrapping_sub(self.row[2]);
                } else {
                    to = end.wrapping_sub(self.done);
                    let last = to.wrapping_sub(1) >> 5;
                    let begins = self.row[2] >> 5;
                    let far = if self.bursts { last & 3 } else { 0 };
                    let span = last.wrapping_sub(begins).min(far);
                    self.first = last - span;
                    self.longs = span as u8 + 1;
                    from = if self.first == begins { self.row[2] } else { self.first << 5 };
                    self.done = end.wrapping_sub(from);
                }
                for source in [A, B] {
                    if self.uses(source) {
                        let away = self.row[source].wrapping_sub(self.row[2]);
                        self.fetch(source, from.wrapping_add(away) >> 5, to.wrapping_sub(1).wrapping_add(away) >> 5);
                    }
                }
                // D is read first where only some of a longword's bits change, or if the logic asks for it.
                let whole = (0..u32::from(self.longs)).all(|i| self.mask(i) == !0);
                if self.uses_c() && self.uses(C) || !whole && self.uses(D) {
                    self.held[C] = Lines::default();
                    self.fetch(C, self.first, self.first.wrapping_add(u32::from(self.longs) - 1));
                }
                self.planned = true;
            }
        }
    }

    /// The reads of a pass have all come.
    fn finish_pass(&mut self) {
        match self.work {
            Work::Line => self.finish_line(),
            Work::Tally | Work::Sort => self.finish_list(),
            Work::Copy | Work::Reverse => {
                let reverse = self.work == Work::Reverse;
                for i in 0..u32::from(self.longs) {
                    let i = if reverse { u32::from(self.longs) - 1 - i } else { i };
                    let long = self.first.wrapping_add(i);
                    let source = |n: usize| {
                        if self.uses(n) { self.held[n].bits((long << 5).wrapping_add(self.row[n].wrapping_sub(self.row[2]))) } else { self.constant[n] }
                    };
                    let (a, b) = (source(A), source(B));
                    let old = self.held[C].get(long).unwrap_or(0);
                    let c = if self.uses(C) { old } else { self.constant[C] };
                    let mask = self.mask(i);
                    let mut word = if self.arithmetic() { sum(self.func, self.bpp(), a, b, c) } else { logic(self.func, a, b, c) };
                    // Filling, from the right as the old one does it, so only backwards.
                    if reverse && self.func >> 22 & 3 != 0 && !self.arithmetic() {
                        for bit in (0..32).filter(|bit| mask >> bit & 1 != 0) {
                            let edge = word >> bit & 1 != 0;
                            let set = if self.func >> 23 & 1 != 0 { self.fill ^ edge } else { self.fill | edge };
                            self.fill ^= edge;
                            word = word & !(1 << bit) | u32::from(set) << bit;
                        }
                    }
                    self.zero &= word & mask == 0;
                    self.output[i as usize] = word & mask | old & !mask;
                }
                if self.uses(D) {
                    self.ask(D, self.first, self.longs, true);
                }
                if self.done >= self.row_bits() {
                    self.rows -= 1;
                    for (row, &width) in self.row.iter_mut().zip(&self.widths) {
                        let by = u32::from(width) * (1 << (self.func >> 24 & 7).min(5));
                        *row = if reverse { row.wrapping_sub(by) } else { row.wrapping_add(by) };
                    }
                    self.begin_row();
                }
            }
        }
    }

    /// The rectangle a line is drawn in, or kept out of: its left, top, right and bottom, all inside it.
    fn clipped(&self, x: i32, y: i32) -> bool {
        let kind = self.func >> 21 & 7;
        if kind < 4 {
            return false;
        }
        let [[xa, ya], [xb, yb]] = self.clip.map(|point| point.map(i32::from));
        let (left, right, top, bottom) = (xa.min(xb), xa.max(xb), ya.min(yb), ya.max(yb));
        let edge = i32::from(kind == 5 || kind == 6);
        let inside = x >= left + edge && x <= right - edge && y >= top + edge && y <= bottom - edge;
        if kind < 6 { !inside } else { inside }
    }

    fn start_line(&mut self) {
        let [[x1, y1], [x2, y2]] = self.ends.map(|point| point.map(i32::from));
        let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
        self.along = Along { x: x1, y: y1, error: 2 * dx.min(dy) - dx.max(dy), left: Some(dx.max(dy) as u32), dotted: false };
        self.gathered = None;
        // One that goes on from another leaves out its first pixel, which that drew.
        if self.func >> 20 & 1 != 0 {
            self.on_along();
        }
    }

    fn on_along(&mut self) {
        let Some(left) = self.along.left else { return };
        if left == 0 {
            self.along.left = None;
            return;
        }
        let [[x1, y1], [x2, y2]] = self.ends.map(|point| point.map(i32::from));
        let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
        let (sx, sy) = ((x2 - x1).signum(), (y2 - y1).signum());
        let along = &mut self.along;
        let both = along.error >= 0;
        if dx >= dy || both {
            along.x += sx;
        }
        if dy > dx || both {
            along.y += sy;
            along.dotted = false;
        }
        along.error += 2 * dx.min(dy) - if both { 2 * dx.max(dy) } else { 0 };
        along.left = Some(left - 1);
    }

    /// Goes along the line until its pixels leave a longword, and asks for that one. What's outside the clip rectangle
    /// takes no time: the chip finds where the line comes into it by halving.
    fn plan_line(&mut self) {
        let bpp = self.bpp();
        self.gathered = None;
        while self.along.left.is_some() {
            let Along { x, y, dotted, .. } = self.along;
            let drawn = self.pattern >> 31 != 0 && !(self.func >> 17 & 1 != 0 && dotted) && !self.clipped(x, y);
            if drawn {
                let at = self.line_map.wrapping_add_signed((y.wrapping_mul(i32::from(self.line_width)).wrapping_add(x)).wrapping_mul(bpp as i32));
                let bits = (!0u32 << (32 - bpp)) >> (at & 31);
                match &mut self.gathered {
                    None => self.gathered = Some((at >> 5, bits)),
                    Some((long, mask)) if *long == at >> 5 => *mask |= bits,
                    Some(_) => break,
                }
                self.along.dotted = true;
            }
            self.pattern = self.pattern.rotate_left(1);
            self.on_along();
        }
        match self.gathered {
            Some((long, _)) => {
                self.held[C] = Lines::default();
                self.ask(C, long, 1, false);
                self.planned = true;
            }
            None => {
                self.ends[0] = self.ends[1];
                self.busy = false;
            }
        }
    }

    fn finish_line(&mut self) {
        let Some((long, bits)) = self.gathered else { return };
        let c = self.held[C].get(long).unwrap_or(0);
        let mask = bits & self.line_mask;
        let word = logic(self.func, !0, self.colour, c);
        self.zero &= word & mask == 0;
        self.output[0] = word & mask | c & !mask;
        self.ask(D, long, 1, true);
    }

    /// The bit address of a pixel of the list that A or B's rectangle is, row after row.
    fn listed(&self, picture: usize, at: u32) -> u32 {
        let width = u32::from(self.size[1]);
        self.row[picture].wrapping_add((at / width).wrapping_mul(u32::from(self.widths[picture])).wrapping_add(at % width).wrapping_mul(self.bpp()))
    }

    fn sources(&self) -> usize {
        1 + usize::from(self.func >> 12 & 15 == 0xD)
    }

    fn plan_list(&mut self) {
        if self.rows == 0 || self.list.at >= self.list.end {
            self.busy = false;
            return;
        }
        for picture in 0..if self.work == Work::Sort { self.sources() } else { 1 } {
            let long = self.listed(picture, self.list.at) >> 5;
            self.fetch(picture, long, long);
        }
        self.planned = true;
    }

    /// One pixel further through the list. In a sort the greatest so far is carried along, and what's passed goes
    /// down a place: a pass of a bubble sort, the smallest coming first. (Chosen: the document doesn't say which.)
    fn finish_list(&mut self) {
        let bpp = self.bpp();
        let pixel = |all: &Blitter, picture: usize, at: u32| {
            let bit = all.listed(picture, at);
            all.held[picture].get(bit >> 5).unwrap_or(0) << (bit & 31) >> (32 - bpp)
        };
        let at = self.list.at;
        let value = pixel(self, A, at);
        if self.work == Work::Tally {
            let begins = at == 0 || value != self.list.carry[0];
            if begins && at > 0 {
                self.tallied();
            }
            self.list.run = if begins { 1 } else { self.list.run + 1 };
            self.list.carry[0] = value;
            self.list.at += 1;
            if self.list.at == self.list.end {
                self.tallied();
            }
            return;
        }
        let other = if self.sources() == 2 { pixel(self, B, at) } else { 0 };
        if at == 0 {
            self.list.carry = [value, other];
            self.list.swapped = false;
        } else {
            let down = if self.list.carry[0] > value {
                self.list.swapped = true;
                [value, other]
            } else {
                std::mem::replace(&mut self.list.carry, [value, other])
            };
            self.place(at - 1, down);
        }
        for picture in 0..self.sources() {
            let long = self.listed(picture, at) >> 5;
            self.kept[picture] = (long, self.held[picture].get(long).unwrap_or(0));
        }
        self.list.at += 1;
        if self.list.at == self.list.end {
            let carry = self.list.carry;
            self.place(at, carry);
            self.list.end -= 1;
            self.list.at = if self.list.swapped && self.list.end > 1 { 0 } else { self.list.end };
        }
    }

    /// Puts a pixel of each source back in the list, and has its longword written.
    fn place(&mut self, at: u32, pixels: [u32; 2]) {
        let bpp = self.bpp();
        for (picture, value) in pixels.into_iter().enumerate().take(self.sources()) {
            let bit = self.listed(picture, at);
            let shift = 32 - bpp - (bit & 31);
            let mask = !0u32 >> (32 - bpp) << shift;
            let held = self.held[picture].get(bit >> 5);
            let old = held.unwrap_or(self.kept[picture].1);
            let new = old & !mask | value << shift;
            self.kept[picture] = (bit >> 5, new);
            if new != old {
                if held.is_some() {
                    self.held[picture].put(bit >> 5, new);
                }
                self.put_out(bit >> 5, new);
            }
        }
    }

    /// A longword to be written by a turn of its own.
    fn put_out(&mut self, long: u32, data: u32) {
        self.output[usize::from(self.count & 3)] = data;
        self.ask(D, long, 1, true);
    }

    /// A run's pixel and its length are written, a longword each.
    fn tallied(&mut self) {
        let (out, value, run) = (self.list.out, self.list.carry[0], self.list.run);
        self.list.out += 2;
        self.put_out(out, value);
        self.put_out(out + 1, run);
    }

    pub fn write(&mut self, rga: u16, data: u32) {
        let pair = [(data >> 16) as u16, data as u16];
        match rga {
            0..0x200 => {
                self.old.write(rga, data as u16);
                self.old_busy |= self.old.busy;
            }
            BLTPMSKX => self.plane_mask = data,
            BLTASRCPTX => self.maps[0] = data,
            BLTBSRCPTX => self.maps[1] = data,
            BLTDSRCPTX => self.maps[2] = data,
            BLTASRCWDX => self.widths[0] = pair[0],
            BLTBSRCWDX => self.widths[1] = pair[0],
            BLTDSRCWDX => self.widths[2] = pair[0],
            BLTSIZEX => self.size = pair.map(|side| side & 0x7FFF),
            BLTAORGX => self.origins[0] = pair,
            BLTBORGX => self.origins[1] = pair,
            BLTDORGX => self.origins[2] = pair,
            BLTADATX => self.constant[0] = data,
            BLTBDATX => self.constant[1] = data,
            BLTCDATX => self.constant[2] = data,
            BLTLCLPAX => self.clip[0] = pair.map(|side| side as i16),
            BLTLCLPBX => self.clip[1] = pair.map(|side| side as i16),
            BLTLCOLORX => self.colour = data,
            BLTLPATRNX => self.pattern = data,
            BLTLPMSKX => self.line_mask = data,
            BLTLMAPPTX => self.line_map = data,
            BLTLMAPWDX => self.line_width = pair[0],
            BLTLEND1X => self.ends[0] = pair.map(|side| side as i16),
            BLTLEND2X => self.ends[1] = pair.map(|side| side as i16),
            BLTFUNCX | BLTLFUNCX => self.start(data),
            _ => {}
        }
    }
}

/// Any logic of three, by the low byte's bit for each of the eight cases.
fn logic(func: u32, a: u32, b: u32, c: u32) -> u32 {
    match func & 0xFF {
        0xF0 => a,
        0xCA => a & b | !a & c,
        _ => (0..8).filter(|case| func >> case & 1 != 0).fold(0, |all, case| {
            let take = |word: u32, bit: u32| if case & bit != 0 { word } else { !word };
            all | take(a, 4) & take(b, 2) & take(c, 1)
        }),
    }
}

/// Each pixel's sum or difference, or with the function's CK each of the three parts of a chunky one, whose sixteenth
/// bit is A's.
fn sum(func: u32, bpp: u32, a: u32, b: u32, c: u32) -> u32 {
    let parts = func >> 20 & 1 != 0;
    let (step, bits) = if parts { (16, 5) } else { (bpp, bpp) };
    let mut all = if parts { a & 0x8000_8000 } else { 0 };
    let most = (1u64 << bits) - 1;
    for pixel in (0..32).step_by(step as usize) {
        for part in 0..if parts { 3 } else { 1 } {
            let at = pixel + part * 5;
            let [a, b, c] = [a, b, c].map(|word| u64::from(word) >> at & most);
            let value = match func & 0xFF {
                1 => (a + b) & most,
                2 => (a + b + c) & most,
                3 => a.wrapping_sub(b) & most,
                4 => (a + b).min(most),
                5 => (a + b + c).min(most),
                6 => a.saturating_sub(b),
                7 => (a + b) >> 1,
                _ => a,
            };
            all |= (value as u32) << at;
        }
    }
    all
}
