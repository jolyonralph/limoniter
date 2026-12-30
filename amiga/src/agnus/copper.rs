//! The copper: it follows a list in chip RAM, putting words in registers and waiting for the beam.

use crate::debug::{CopperNow, Doing};
use crate::reg::COPINS;

/// What it does with its next clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
enum Next {
    /// Nothing until the next frame, or a jump: it was told to write where it may not.
    #[default]
    Stopped,
    First,
    Second,
    /// Waiting for the beam. The clock that finds it there is used up: a WAIT is three turns long.
    Waiting,
    /// A SKIP's third turn, where it's settled.
    Skipping,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Copper {
    /// COP1LC and COP2LC.
    pub lists: [u32; 2],
    /// COPCON's bit: it may write every register, not only those from $080 on.
    pub danger: bool,
    pc: u32,
    /// Where the instruction going on began, for a debugger.
    begun: u32,
    /// The list it's to start on. Its address is only looked at with the first word fetched, so a program can switch the
    /// copper off, give it another list and switch it on without a jump, however long ago the frame began.
    starting: Option<usize>,
    first: u16,
    second: u16,
    /// The instruction coming is skipped: fetched, and not done.
    skip: bool,
    next: Next,
}

impl Copper {
    pub fn jump(&mut self, list: usize) {
        self.starting = Some(list);
        self.next = Next::First;
        self.skip = false;
    }

    fn at(&self) -> u32 {
        self.starting.map_or(self.pc, |list| self.lists[list])
    }

    /// The word it wants, and the register that's for. A MOVE's second word goes straight from memory to its register.
    pub fn wants(&self) -> Option<(u16, u32)> {
        match self.next {
            Next::First => Some((COPINS, self.at())),
            Next::Second if self.first & 1 == 0 && !self.skip && self.may_write() => Some((self.first & 0x1FE, self.pc)),
            Next::Second => Some((COPINS, self.pc)),
            _ => None,
        }
    }

    /// What it's doing, for a debugger.
    pub fn now(&self) -> CopperNow {
        let (doing, at) = match self.next {
            Next::Stopped => (Doing::Stopped, self.begun),
            Next::First => (Doing::Running, self.at()),
            Next::Waiting => (Doing::Waiting, self.begun),
            Next::Second | Next::Skipping => (Doing::Running, self.begun),
        };
        CopperNow { doing, at, ..CopperNow::default() }
    }

    fn may_write(&self) -> bool {
        self.danger || self.first & 0x1FE >= 0x80
    }

    /// One of its turns: whether it had the bus, and the word that came. The clock before a jump by one of its own
    /// moves is dealt with by the register written, after this.
    pub fn clock(&mut self, v: u16, h: u16, fetched: bool, data: u16, blitting: bool) {
        match self.next {
            Next::First if fetched => {
                (self.first, self.begun) = (data, self.at());
                self.pc = (self.at() + 2) & 0x1F_FFFE;
                self.starting = None;
                self.next = Next::Second;
            }
            Next::Second if fetched => {
                self.second = data;
                self.pc = (self.pc + 2) & 0x1F_FFFE;
                let skipped = std::mem::take(&mut self.skip);
                self.next = if self.first & 1 == 0 {
                    if skipped || self.may_write() { Next::First } else { Next::Stopped }
                } else if skipped {
                    Next::First
                } else if data & 1 == 0 {
                    Next::Waiting
                } else {
                    Next::Skipping
                };
            }
            Next::Waiting if self.reached(v, h, blitting) => self.next = Next::First,
            Next::Skipping => {
                self.skip = self.reached(v, h, blitting);
                self.next = Next::First;
            }
            _ => {}
        }
    }

    /// Whether the blitter is done, if the second word's top bit is clear to ask for that, and the beam is at the place
    /// in the instruction or past it, where its mask says to look. The line's top bit is always looked at. (Which
    /// clock of the line counts, this one or one just ahead, is to be measured.)
    fn reached(&self, v: u16, h: u16, blitting: bool) -> bool {
        if blitting && self.second & 0x8000 == 0 {
            return false;
        }
        let mask = self.second & 0x7FFE | 0x8000;
        let beam = v << 8 | h & 0xFE;
        beam & mask >= self.first & mask
    }
}
