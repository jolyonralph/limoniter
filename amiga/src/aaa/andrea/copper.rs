//! Andrea's copper. It has levels now, as a processor has interrupts: the frame's start (3), a wait that's over (2)
//! and the blitter finishing (1), each begun when an instruction ends and nothing higher is going on. A WAIT puts
//! by where to go on from and ends the level it's in, so an old list runs as it always did.
//!
//! It takes words as the old one, or with COPENX longwords: then a MOVE can fill many registers running.

use super::super::reg::*;
use crate::debug::{CopperNow, Doing};
use crate::reg::{COPINS, COPJMP1};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
enum Next {
    #[default]
    Idle,
    First,
    /// A MOVE's data, or the second half of a WAIT or SKIP.
    Second,
    Skipping,
}

/// What's put by when something higher begins.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Below {
    pc: u32,
    lists: [u32; 2],
    begun: u32,
    priority: bool,
    danger: bool,
    level: u8,
    next: Next,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Copper {
    /// COP1LC to COP4LC.
    pub lists: [u32; 4],
    /// COPBLITLC, and whether COINTREW lets it be used.
    pub after_blit: u32,
    pub blits: bool,
    pub danger: bool,
    /// COPPRI: it may have every bus cycle, not just the odd ones.
    pub priority: bool,
    pc: u32,
    /// Where the instruction going on began, for a debugger.
    begun: u32,
    level: u8,
    stack: [Below; 3],
    depth: u8,
    /// Levels 1 to 3 asked for, by bit; and the list level 3 begins on.
    asked: u8,
    frame_list: u8,
    /// A list to go on from, whose address is looked at with the first word fetched.
    starting: Option<u8>,
    first: u32,
    second: u32,
    /// Registers still to fill, less one.
    more: u8,
    skip: bool,
    next: Next,
    /// A WAIT going on: its two halves, whether it's of longwords, and where it goes on from.
    waiting: Option<(u32, u32, bool)>,
    wait_pc: u32,
    /// Where the beam was a bus cycle ago, which may be many pixels.
    beam: (u16, u16),
}

/// Which registers it may only write if allowed.
fn guarded(rga: u16) -> bool {
    matches!(rga, 0..0x80 | 0x200..=0x27C | 0x400..=0x48C)
}

impl Copper {
    /// The frame begins.
    pub fn frame(&mut self) {
        (self.asked, self.frame_list) = (self.asked | 1 << 3, 0);
    }

    pub fn blit_done(&mut self) {
        self.asked |= u8::from(self.blits) << 1;
    }

    /// COPJMP1 to 4. When it's idle that starts it, with any wait given up.
    pub fn jump(&mut self, list: u8) {
        if self.level == 0 {
            (self.asked, self.frame_list, self.waiting) = (self.asked | 1 << 3, list, None);
        } else {
            (self.starting, self.next, self.skip) = (Some(list), Next::First, false);
        }
    }

    /// COPRET and COPRETC: back to what was going on before this level.
    pub fn back(&mut self) {
        if self.depth == 0 {
            (self.level, self.next) = (0, Next::Idle);
            return;
        }
        self.depth -= 1;
        let below = self.stack[usize::from(self.depth)];
        (self.pc, self.begun, self.priority, self.danger, self.level, self.next) = (below.pc, below.begun, below.priority, below.danger, below.level, below.next);
        self.lists[2..].copy_from_slice(&below.lists);
        self.starting = None;
    }

    fn at(&self) -> u32 {
        self.starting.map_or(self.pc, |list| self.lists[usize::from(list)])
    }

    /// Something higher than what it's doing begins.
    fn enter(&mut self) {
        let Some(level) = (self.level + 1..=3).rev().find(|level| self.asked >> level & 1 != 0) else { return };
        self.stack[usize::from(self.depth.min(2))] = Below { pc: self.at(), begun: self.begun, lists: [self.lists[2], self.lists[3]], priority: self.priority, danger: self.danger, level: self.level, next: self.next };
        self.depth = (self.depth + 1).min(3);
        self.asked &= !(1 << level);
        self.starting = None;
        match level {
            3 => self.starting = Some(self.frame_list),
            2 => self.pc = self.wait_pc,
            _ => self.pc = self.after_blit,
        }
        // An old list keeps COPCON's say; the document sets it for every level. (Chosen: at level 1 alone, since an
        // old list may end on a register it can't write.)
        (self.level, self.priority, self.next, self.skip) = (level, false, Next::First, false);
        self.danger |= level == 1;
    }

    /// The register it's fetching for, where from, and whether that's a longword.
    pub fn wants(&self, long: bool) -> Option<(u16, u32, bool)> {
        match self.next {
            Next::First => Some((COPINS, self.at(), long)),
            Next::Second if self.moving() && !self.skip && self.may_write() => Some((self.register(long), self.pc, long)),
            Next::Second => Some((COPINS, self.pc, long)),
            _ => None,
        }
    }

    /// What it's doing, for a debugger. A wait is let go of as it begins, so that's told by what's waited for.
    pub fn now(&self, long: bool) -> CopperNow {
        let (doing, at) = match (self.next, self.waiting) {
            (Next::Idle, Some((.., long))) => (Doing::Waiting, self.wait_pc.wrapping_sub(if long { 8 } else { 4 })),
            (Next::Idle, None) => (Doing::Stopped, self.begun),
            (Next::First, _) => (Doing::Running, self.at()),
            _ => (Doing::Running, self.begun),
        };
        CopperNow { doing, at, long, level: self.level }
    }

    fn moving(&self) -> bool {
        self.first & 1 == 0
    }

    fn register(&self, long: bool) -> u16 {
        (self.first & if long { 0xFFE } else { 0x1FE }) as u16
    }

    fn may_write(&self) -> bool {
        self.danger || !guarded((self.first & 0xFFE) as u16)
    }

    /// A bus cycle: the word or longword that came, if it had it. `beam` is the line and the pixel along it, and
    /// `end` a line's last pixel.
    pub fn clock(&mut self, beam: (u16, u16), end: u16, long: bool, fetched: Option<u32>, blitting: bool) {
        if let Some((first, second, long)) = self.waiting
            && (reached(beam, first, second, long, blitting) || long && second >> 31 != 0 && self.passed(beam, end, first, second, blitting))
        {
            self.waiting = None;
            self.asked |= 1 << 2;
        }
        self.beam = beam;
        match (self.next, fetched) {
            (Next::First, Some(data)) => {
                self.begun = self.at();
                self.first = if long { data } else { data & 0xFFFF };
                self.pc = self.at().wrapping_add(if long { 4 } else { 2 });
                self.starting = None;
                self.more = if long { (data >> 16) as u8 } else { 0 };
                self.next = Next::Second;
            }
            (Next::Second, Some(data)) => {
                self.second = data;
                self.pc = self.pc.wrapping_add(if long { 4 } else { 2 });
                if self.moving() {
                    // Skipping one that fills several leaves out all its data.
                    let stops = !self.skip && !self.may_write();
                    if !stops && self.more > 0 {
                        self.more -= 1;
                        self.first = self.first & !0xFFE | (self.first + 4) & 0xFFE;
                        return;
                    }
                    self.skip = false;
                    if stops {
                        // It was told to write where it may not: nothing more this frame.
                        self.back();
                        return;
                    }
                    self.next = Next::First;
                } else if std::mem::take(&mut self.skip) {
                    self.next = Next::First;
                } else if data & 1 != 0 {
                    self.next = Next::Skipping;
                } else {
                    self.wait_pc = self.pc;
                    self.waiting = Some((self.first, data, long));
                    self.asked &= !(1 << 2);
                    self.back();
                }
            }
            (Next::Skipping, _) => {
                self.skip = reached(beam, self.first, self.second, long, blitting);
                self.next = Next::First;
            }
            _ => {}
        }
    }

    /// Whether the beam has been at a WAIT's one place since the last bus cycle: the chip compares all the time.
    fn passed(&self, (v, h): (u16, u16), end: u16, first: u32, second: u32, blitting: bool) -> bool {
        let (v0, h0) = self.beam;
        let at = |v, mut along: std::ops::RangeInclusive<u16>| along.any(|h| reached((v, h), first, second, true, blitting));
        if v == v0 { h0 < h && at(v, h0 + 1..=h) } else { h0 < end && at(v0, h0 + 1..=end) || at(v, 0..=h) }
    }

    /// After any register it wrote has been: between instructions something higher may begin, unless the next one is
    /// to be skipped.
    pub fn settle(&mut self) {
        if matches!(self.next, Next::Idle | Next::First) && !self.skip {
            self.enter();
        }
    }

    /// COINTREW: bit 0 lets the blitter's finishing start it, and bit 16 asks for that now.
    pub fn enable(&mut self, data: u32) {
        self.blits = data & 1 != 0;
        self.asked = self.asked & !(1 << 1) | u8::from(data >> 16 & 1 != 0) << 1;
    }

    /// COINTRER.
    pub fn enabled(&self) -> u32 {
        u32::from(self.blits) | u32::from(self.asked >> 1 & 1) << 16
    }

    /// A list's address, or one of its halves.
    pub fn set_list(&mut self, rga: u16, data: u32) {
        match rga {
            COP1LCX => self.lists[0] = data & !1,
            COP2LCX => self.lists[1] = data & !1,
            COP3LC => self.lists[2] = data & !1,
            COP4LC => self.lists[3] = data & !1,
            0x080..COPJMP1 => {
                let list = &mut self.lists[usize::from(rga >> 2 & 1)];
                *list = if rga & 2 == 0 { *list & 0xFFFF | (data & 0xFFFF) << 16 } else { *list & 0xFFFF_0000 | data & 0xFFFE };
            }
            _ => {}
        }
    }
}

/// Whether the beam is at a WAIT's place or past it, and the blitter done if it asks for that.
fn reached((v, h): (u16, u16), first: u32, second: u32, long: bool, blitting: bool) -> bool {
    if blitting && second & 0x8000 == 0 {
        return false;
    }
    if long {
        let mask = second & 0x07FF_07FC;
        let beam = u32::from(v) << 16 | u32::from(h);
        // GTDIS: only that very place, not those past it.
        if second >> 31 != 0 { beam & mask == first & mask } else { beam & mask >= first & mask }
    } else {
        let mask = second & 0x7FFE | 0x8000;
        let beam = u32::from(v << 8 | h >> 2 & 0xFE);
        beam & mask >= first & mask
    }
}
