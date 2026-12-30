//! The blitter: up to three words read, put together by any logic of the three, and one written, over and over; or a
//! line drawn a pixel at a time.

use crate::reg::*;

/// What one of its turns does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Turn {
    A,
    B,
    C,
    D,
    /// It works inside, and the bus is free for others.
    Inside,
}
use Turn::*;

/// The turns each word takes, by which of A, B, C and D are used (8, 4, 2 and 1). D writes the word before, so the
/// first time round it's a turn inside, and one more D ends the blit.
const TURNS: [&[Turn]; 16] = [
    &[Inside, Inside],
    &[D, Inside],
    &[C, Inside],
    &[C, D, Inside],
    &[B, Inside, Inside],
    &[B, D, Inside],
    &[B, C, Inside],
    &[B, C, D, Inside],
    &[A, Inside],
    &[A, D],
    &[A, C],
    &[A, C, D],
    &[A, B, Inside],
    &[A, B, D],
    &[A, B, C],
    &[A, B, C, D],
];
/// A line's four turns for each pixel. (Their order inside the four is to be measured.)
const LINE: &[Turn] = &[Inside, C, Inside, D];

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Blitter {
    con0: u16,
    con1: u16,
    masks: [u16; 2],
    /// A, B, C and D's.
    pub pointers: [u32; 4],
    modulo: [i16; 4],
    data: [u16; 3],
    /// The word of A and of B before, which shifting brings bits in from.
    before: [u16; 2],
    width: u16,
    height: u16,
    /// Words left in the row, this one included, and rows left.
    left: u16,
    rows: u16,
    turn: u8,
    pub busy: bool,
    /// Nothing but zeros has been written, or would have been.
    pub zero: bool,
    /// The word worked out, waiting to be written, and whether a row ends with it.
    result: Option<(u16, bool)>,
    /// All the words are read: only the last one's writing is left.
    ending: bool,
    fill: bool,
    /// The line's accumulator is below zero, and it has a pixel in this row already.
    sign: bool,
    dotted: bool,
}

impl Blitter {
    fn line(&self) -> bool {
        self.con1 & 1 != 0
    }

    fn turns(&self) -> &'static [Turn] {
        if self.line() { LINE } else { TURNS[usize::from(self.con0 >> 8 & 15)] }
    }

    /// Its next turn, if it's at work.
    pub fn wants(&self) -> Option<Turn> {
        if !self.busy {
            return None;
        }
        if self.ending {
            return Some(D);
        }
        Some(match self.turns()[usize::from(self.turn)] {
            D if self.result.is_none() => Inside,
            turn => turn,
        })
    }

    /// The word to be written by a D turn.
    pub fn output(&self) -> u16 {
        self.result.map_or(0, |(word, _)| word)
    }

    /// Its turn taken, with the word that was on the bus. True as it finishes.
    pub fn clock(&mut self, data: u16) -> bool {
        let Some(turn) = self.wants() else { return false };
        let down = !self.line() && self.con1 & 2 != 0;
        let row_ends = self.left == 1;
        match turn {
            A | B | C => {
                let i = turn as usize;
                self.data[i] = data;
                if !self.line() {
                    self.step(i, down, row_ends);
                }
            }
            D => {
                let (_, ends) = self.result.take().unwrap_or_default();
                // A line's first pixel goes where D points, and the rest where C is read from (see `along`).
                if !self.line() {
                    self.step(3, down, ends);
                }
            }
            Inside => {}
        }
        if self.ending {
            self.busy = false;
            self.ending = false;
            return true;
        }
        // A word is worked out with its last turn, after the one before has been written. A line's is worked out as
        // soon as C is read, and written in its own four turns.
        let turns = self.turns();
        let last = usize::from(self.turn) + 1 == turns.len();
        if self.line() {
            if turn == C {
                self.pixel();
            }
        } else if last {
            self.word();
        }
        self.turn = if last { 0 } else { self.turn + 1 };
        if !last {
            return false;
        }
        if self.line() {
            self.rows -= 1;
            if self.rows == 0 {
                self.busy = false;
                return true;
            }
            self.along();
            return false;
        }
        self.left -= 1;
        if self.left == 0 {
            self.left = self.width;
            self.rows -= 1;
            self.fill = self.con1 & 4 != 0;
        }
        if self.rows == 0 {
            if self.result.is_some() {
                self.ending = true;
                return false;
            }
            self.busy = false;
            return true;
        }
        false
    }

    /// A channel's pointer on to its next word, and with a row's last past its modulo.
    fn step(&mut self, i: usize, down: bool, row_ends: bool) {
        let by = 2 + if row_ends { i32::from(self.modulo[i]) } else { 0 };
        self.pointers[i] = self.pointers[i].wrapping_add_signed(if down { -by } else { by }) & 0x1F_FFFE;
    }

    /// The logic of three words that BLTCON0's low byte asks for, a bit for each of the eight cases.
    fn logic(&self, a: u16, b: u16, c: u16) -> u16 {
        (0..8).filter(|case| self.con0 >> case & 1 != 0).fold(0, |all, case| {
            let take = |word: u16, bit: u16| if case & bit != 0 { word } else { !word };
            all | take(a, 4) & take(b, 2) & take(c, 1)
        })
    }

    fn word(&mut self) {
        let mut a = self.data[0];
        if self.left == self.width {
            a &= self.masks[0];
        }
        if self.left == 1 {
            a &= self.masks[1];
        }
        let down = self.con1 & 2 != 0;
        let shift = |word: u16, before: u16, by: u16| {
            if down { ((u32::from(word) << 16 | u32::from(before)) << by >> 16) as u16 } else { ((u32::from(before) << 16 | u32::from(word)) >> by) as u16 }
        };
        let (x, y) = (shift(a, self.before[0], self.con0 >> 12), shift(self.data[1], self.before[1], self.con1 >> 12));
        self.before = [a, self.data[1]];
        let mut word = self.logic(x, y, self.data[2]);
        // Filling goes from right to left, each set bit turning it on or off.
        if self.con1 & 0x18 != 0 {
            let edges = word;
            for bit in 0..16 {
                let edge = edges >> bit & 1 != 0;
                let set = if self.con1 & 0x10 != 0 { self.fill ^ edge } else { self.fill | edge };
                self.fill ^= edge;
                word = word & !(1 << bit) | u16::from(set) << bit;
            }
        }
        self.zero &= word == 0;
        if self.con0 & 0x100 != 0 {
            self.result = Some((word, self.left == 1));
        }
    }

    /// A pixel of a line: A is the one bit, B the line's pattern.
    fn pixel(&mut self) {
        let dot = self.data[0] & self.masks[0];
        let a = dot >> (self.con0 >> 12);
        let b = if self.data[1] >> (self.con1 >> 12) & 1 != 0 { 0xFFFF } else { 0 };
        // With SING, one pixel a row, for shapes to be filled.
        let a = if self.con1 & 2 != 0 && self.dotted { 0 } else { a };
        let word = self.logic(a, b, self.data[2]);
        self.dotted = true;
        self.zero &= word == 0;
        if self.con0 & 0x200 != 0 {
            self.result = Some((word, false));
        }
    }

    /// On to a line's next pixel: always along its longer way, and along the other when the accumulator says.
    fn along(&mut self) {
        let (sud, sul, aul) = (self.con1 & 0x10 != 0, self.con1 & 8 != 0, self.con1 & 4 != 0);
        let stepping = !self.sign;
        let (x, y) = if sud { (Some(aul), stepping.then_some(sul)) } else { (stepping.then_some(sul), Some(aul)) };
        if let Some(left) = x {
            let shift = self.con0 >> 12;
            if left && shift == 0 {
                self.pointers[2] = self.pointers[2].wrapping_sub(2) & 0x1F_FFFE;
            } else if !left && shift == 15 {
                self.pointers[2] = (self.pointers[2] + 2) & 0x1F_FFFE;
            }
            let shift = if left { shift.wrapping_sub(1) } else { shift + 1 } & 15;
            self.con0 = self.con0 & 0x0FFF | shift << 12;
        }
        if let Some(up) = y {
            let by = i32::from(self.modulo[2]);
            self.pointers[2] = self.pointers[2].wrapping_add_signed(if up { -by } else { by }) & 0x1F_FFFE;
            self.dotted = false;
        }
        self.pointers[3] = self.pointers[2];
        let add = if self.sign { self.modulo[1] } else { self.modulo[0] };
        let sum = (self.pointers[0] as i16).wrapping_add(add);
        self.pointers[0] = self.pointers[0] & 0xFFFF_0000 | u32::from(sum as u16);
        self.sign = sum < 0;
        self.con1 = self.con1.wrapping_sub(0x1000);
    }

    fn start(&mut self, width: u16, height: u16) {
        (self.width, self.height) = (width, height);
        (self.left, self.rows) = (width, height);
        self.turn = 0;
        self.busy = true;
        self.zero = true;
        self.result = None;
        self.ending = false;
        self.before = [0; 2];
        self.fill = self.con1 & 4 != 0;
        self.sign = self.con1 & 0x40 != 0;
        self.dotted = false;
    }

    pub fn write(&mut self, rga: u16, data: u16) {
        let whole = |size: u16, most: u16| if size == 0 { most } else { size };
        match rga {
            BLTCON0 => self.con0 = data,
            BLTCON0L => self.con0 = self.con0 & 0xFF00 | data & 0xFF,
            BLTCON1 => self.con1 = data,
            BLTAFWM => self.masks[0] = data,
            BLTALWM => self.masks[1] = data,
            // C, B, A and D, each high then low.
            0x048..=0x056 => {
                let pointer = &mut self.pointers[[2, 1, 0, 3][usize::from((rga - BLTCPT) >> 2)]];
                if rga & 2 == 0 { super::high(pointer, data) } else { super::low(pointer, data) }
            }
            BLTSIZE => self.start(whole(data & 63, 64), whole(data >> 6, 1024)),
            BLTSIZV => self.height = whole(data & 0x7FFF, 0x8000),
            BLTSIZH => self.start(whole(data & 0x7FF, 0x800), self.height),
            0x060..=0x066 => self.modulo[[2, 1, 0, 3][usize::from((rga - BLTCMOD) >> 1)]] = (data & 0xFFFE) as i16,
            0x070..=0x074 => self.data[[2, 1, 0][usize::from((rga - BLTCDAT) >> 1)]] = data,
            _ => {}
        }
    }
}
