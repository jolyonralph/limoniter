//! Paula's disk side: bits from the drive made into words, the sync word looked for, and three words held for
//! Agnus's turns; or words given out as bits.

use crate::reg::{DMAEN, DSKEN};

/// ADKCON's bits: begin a read at the sync word, and write bits of two microseconds rather than four.
const WORDSYNC: u16 = 1 << 10;
const FAST: u16 = 1 << 8;

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Disk {
    length: u16,
    /// DSKLEN has been written twice running with its top bit: it's going.
    active: bool,
    /// The sync word has been found, or wasn't asked for; or the first words to write are in.
    started: bool,
    pub sync: u16,
    shift: u16,
    bits: u8,
    fifo: [u16; 3],
    held: u8,
    /// Words still to pass between the disk and memory.
    left: u16,
    /// DSKBYTR's byte, not yet looked at.
    byte: u8,
    fresh: bool,
    /// Writing: the bits left of `shift`, the clocks to the next, and the bit just begun.
    /// They're counted in halves.
    clocks: u8,
    writing: Option<bool>,
    /// Mary's FASTB: bits four times as fast.
    pub quick: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    pub done: bool,
    pub synced: bool,
}

impl Disk {
    pub fn set_length(&mut self, data: u16) {
        let twice = self.length & data & 0x8000 != 0;
        self.length = data;
        self.active = twice && data & 0x3FFF != 0;
        self.left = data & 0x3FFF;
        self.held = 0;
        self.bits = 0;
        self.started = false;
        self.clocks = 0;
    }

    fn write_mode(&self) -> bool {
        self.length & 0x4000 != 0
    }

    pub fn wants(&self, dmacon: u16) -> Option<bool> {
        if !self.active || dmacon & (DMAEN | DSKEN) != DMAEN | DSKEN {
            None
        } else if self.write_mode() {
            // As many as fit, of those there are: `left` counts words that have come.
            (self.held < 3 && self.left > 0).then_some(true)
        } else {
            (self.held > 0).then_some(false)
        }
    }

    /// Going, and reading rather than writing.
    pub fn reading(&self, dmacon: u16) -> bool {
        self.active && !self.write_mode() && dmacon & (DMAEN | DSKEN) == DMAEN | DSKEN
    }

    /// Words still to come, and those that wait for Agnus.
    pub fn waiting(&self) -> (u16, u8) {
        (self.left, self.held)
    }

    pub fn word(&self) -> u16 {
        self.fifo[0]
    }

    /// A word from memory to be written.
    pub fn give(&mut self, word: u16) {
        if self.active && self.write_mode() && self.held < 3 && self.left > 0 {
            self.fifo[usize::from(self.held)] = word;
            self.held += 1;
            self.left -= 1;
        }
    }

    fn take(&mut self) -> u16 {
        let word = self.fifo[0];
        self.fifo = [self.fifo[1], self.fifo[2], 0];
        self.held -= 1;
        word
    }

    /// FASTA, which is Paula's FAST, and FASTB above it.
    pub fn speed(&self, adkcon: u16) -> u8 {
        u8::from(adkcon & FAST != 0) | u8::from(self.quick) << 1
    }

    /// Going, and writing rather than reading.
    pub fn writes(&self, dmacon: u16) -> bool {
        self.active && self.write_mode() && dmacon & (DMAEN | DSKEN) == DMAEN | DSKEN
    }

    /// All that's still to be written, at once, which no chip does: `next` has the words that haven't come from memory.
    pub fn rush(&mut self, mut next: impl FnMut() -> u16, mut put: impl FnMut(bool)) {
        (0..self.bits).for_each(|n| put(self.shift << n & 0x8000 != 0));
        let mut word = |word: u16| (0..16).for_each(|n| put(word << n & 0x8000 != 0));
        while self.held > 0 {
            word(self.take());
        }
        (0..self.left).for_each(|_| word(next()));
        (self.bits, self.left, self.active) = (0, 0, false);
    }

    pub fn writing_bit(&self) -> Option<bool> {
        self.writing
    }

    pub fn byte_register(&self, dmacon: u16) -> u16 {
        let on = self.active && dmacon & (DMAEN | DSKEN) == DMAEN | DSKEN;
        u16::from(self.fresh) << 15 | u16::from(on) << 14 | u16::from(self.write_mode()) << 13 | u16::from(self.shift == self.sync) << 12 | u16::from(self.byte)
    }

    pub fn byte_read(&mut self) {
        self.fresh = false;
    }

    pub fn clock(&mut self, dmacon: u16, adkcon: u16, bit: Option<bool>, taken: bool) -> Step {
        let mut step = Step::default();
        self.writing = None;
        if self.active && self.write_mode() {
            // Seven colour clocks are just under two microseconds. It begins with all three words in hand, since a line
            // is longer than two words take. (What the chip does before then is to be measured.)
            self.started |= self.held == 3 || self.left == 0;
            if !self.started {
                return step;
            }
            if self.clocks >= 2 {
                self.clocks -= 2;
            } else if self.bits > 0 || self.held > 0 {
                if self.bits == 0 {
                    self.shift = self.take();
                    self.bits = 16;
                }
                self.writing = Some(self.shift >> 15 != 0);
                self.shift <<= 1;
                self.bits -= 1;
                self.clocks += [28, 14, 7, 4][usize::from(self.speed(adkcon))] - 2;
                if self.bits == 0 && self.held == 0 && self.left == 0 {
                    self.active = false;
                    step.done = true;
                }
            }
            return step;
        }
        if taken && self.held > 0 {
            self.take();
            self.left -= 1;
            if self.left == 0 {
                self.active = false;
                step.done = true;
            }
        }
        if let Some(bit) = bit {
            self.shift = self.shift << 1 | u16::from(bit);
            self.bits = (self.bits + 1) & 15;
            if self.bits & 7 == 0 {
                self.byte = self.shift as u8;
                self.fresh = true;
            }
            let found = self.shift == self.sync;
            step.synced = found;
            let on = self.active && dmacon & (DMAEN | DSKEN) == DMAEN | DSKEN;
            if found && adkcon & WORDSYNC != 0 {
                // Words are counted from the sync word's end, and the first sync word itself isn't kept.
                self.bits = 0;
                if on && !self.started {
                    self.started = true;
                    return step;
                }
            }
            if on && adkcon & WORDSYNC == 0 {
                self.started = true;
            }
            if on && self.started && self.bits == 0 && self.held < 3 {
                self.fifo[usize::from(self.held)] = self.shift;
                self.held += 1;
            }
        }
        step
    }
}
