//! The disk controller's CD mode: digital sound as the Philips and Sony link carries it, already made from its raw
//! bits into longwords, one for each channel's sample, 192 pairs to a block. Bits 27 to 12 have a CD's sample, 28 to
//! 31 its validity, subcode, status and parity, and 3 to 0 which mark it came with: 5 for a block's start, else 9.
//!
//! It takes so many from each mark it's told to wait for, a sector, and asks for an interrupt as Andrea has begun on
//! the next, for the pointer to the one after that to be written.

/// DSKLENN's and DSKPLLP's bits.
const ON: u32 = 1 << 31;
const WRITE: u32 = 1 << 30;
const VARYPLL: u32 = 1 << 28;
/// The data separator's rate for a CD's sound: 8192 over the ticks of 28 MHz in a raw bit, of which there are 64 to a
/// sample and channel.
const RATE: u32 = 1630;

/// A longword from the link, and the mark it came with, as raw bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Frame {
    pub mark: u8,
    pub data: u32,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Held {
    data: u32,
    /// A sector's first, but not the first sector's: its address is the one that was waiting.
    next: bool,
    last: bool,
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Digital {
    length: u32,
    pub sectors: u8,
    /// DSKPLLF and DSKPLLP.
    pub separator: [u32; 2],
    active: bool,
    /// Looking for the mark, and whether any has been found.
    looking: bool,
    begun: bool,
    /// Longwords still to come in this sector.
    left: u16,
    fifo: [Held; 2],
    held: u8,
}

impl Digital {
    pub fn set_length(&mut self, data: u32) {
        let twice = self.length & data & ON != 0;
        *self = Digital { length: data, sectors: self.sectors, separator: self.separator, ..Digital::default() };
        // Sending isn't done: there's nothing on this machine for it to go to.
        self.active = twice && data & WRITE == 0 && data & 0xFFFE != 0;
        self.looking = true;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Whether the data separator can follow the link.
    pub fn follows(&self) -> bool {
        let [rate, phase] = self.separator;
        phase & VARYPLL != 0 && (rate & 0xFFF..=rate >> 16 & 0xFFF).contains(&RATE)
    }

    /// One wants to go to memory: whether to the address that's waiting.
    pub fn wants(&self) -> Option<bool> {
        (self.held > 0).then_some(self.fifo[0].next)
    }

    pub fn long(&self) -> u32 {
        self.fifo[0].data
    }

    pub fn come(&mut self, frame: Frame, mark: u8) {
        if !self.active || self.looking && frame.mark != mark || self.held == 2 {
            return;
        }
        let first = self.looking;
        if first {
            self.left = (self.length as u16) / 2;
            self.looking = false;
        }
        self.left -= 1;
        self.fifo[usize::from(self.held)] = Held { data: frame.data, next: first && self.begun, last: self.left == 0 };
        self.held += 1;
        self.begun = true;
        self.looking = self.left == 0;
    }

    /// The first has gone to memory. True if that's an interrupt.
    pub fn taken(&mut self) -> bool {
        if self.held == 0 {
            return false;
        }
        let gone = self.fifo[0];
        self.fifo[0] = self.fifo[1];
        self.held -= 1;
        if gone.last {
            self.sectors = self.sectors.saturating_sub(1);
            if self.sectors == 0 {
                (self.active, self.held) = (false, 0);
                return true;
            }
        }
        gone.next
    }
}
