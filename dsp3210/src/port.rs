//! The serial port and the two DMA channels that keep it going, by chapter 9 of the manual. The bits go by as whole words:
//! whoever has the other end of the wires says when one's been taken or has come (`Dsp::sent` and `Dsp::received`).

/// Of `ioc`: which clock's its own, each way's lengths, which end of a word goes first, and what DMA moves at once.
const OWN_CLOCK: u32 = 1 << 8;
const IN_HIGH_FIRST: u32 = 1 << 16;
const OUT_HIGH_FIRST: u32 = 1 << 17;
const IN_BY_LENGTH: u32 = 1 << 18;
const OUT_BY_LENGTH: u32 = 1 << 19;

/// Where a frame is, and how many bytes past its first transfer the last one is.
#[derive(Clone, Copy, Default)]
#[derive(limoniter_kept::Kept)]
struct Frame {
    at: u32,
    last: u32,
}

#[derive(Clone, Copy, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Channel {
    next: Frame,
    now: Frame,
    counter: u32,
    pub on: bool,
    /// Goes on to the next frame by itself.
    reload: bool,
    /// One has ended, and the interrupt for that hasn't been taken.
    pub ended: bool,
}

impl Channel {
    fn load(&mut self, change: impl Fn(&mut Frame)) {
        change(&mut self.next);
        if !self.reload {
            (self.now, self.counter) = (self.next, 0);
        }
    }

    /// Where the next transfer's to be, of so many bytes, having gone past it.
    pub fn step(&mut self, bytes: u32) -> u32 {
        let at = self.now.at.wrapping_add(self.counter);
        if self.counter == self.now.last {
            self.counter = 0;
            self.ended = true;
            if self.reload {
                self.now = self.next;
            } else {
                self.on = false;
            }
        } else {
            self.counter = self.counter.wrapping_add(bytes) & 0xFFFF;
        }
        at
    }

    fn mode(&self) -> u32 {
        u32::from(self.on) << 1 | u32::from(self.reload) << 2
    }

    fn set_mode(&mut self, bits: u32) {
        if bits & 1 != 0 {
            (self.on, self.reload) = (bits & 2 != 0, bits & 4 != 0);
        }
    }
}

#[derive(Clone, Copy, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Port {
    ioc: u32,
    /// What's come and not been read, and what's to go.
    pub arrived: Option<u32>,
    last: u32,
    pub leaving: Option<u32>,
    pub into: Channel,
    pub out: Channel,
    /// A channel may have something to do.
    pub look: bool,
}

impl Port {
    pub fn read(&self, at: u32) -> u32 {
        match at {
            0x404 => self.last,
            0x40C => self.ioc,
            0x420 => self.into.now.at,
            0x424 => self.out.now.at,
            0x428 => self.into.now.last,
            0x42C => self.out.now.last,
            0x430 => self.into.mode() << 4 | self.out.mode(),
            _ => 0,
        }
    }

    pub fn write(&mut self, at: u32, data: u32) {
        match at {
            0x408 => self.leaving = Some(data),
            0x40C => self.ioc = data & 0xFF_FFFF,
            0x420 => self.into.load(|frame| frame.at = data),
            0x424 => self.out.load(|frame| frame.at = data),
            0x428 => self.into.load(|frame| frame.last = data & 0xFFFF),
            0x42C => self.out.load(|frame| frame.last = data & 0xFFFF),
            0x430 => {
                self.out.set_mode(data);
                self.into.set_mode(data >> 4);
                self.look = true;
            }
            _ => {}
        }
    }

    /// Bits in a word that goes out, and that comes in.
    fn lengths(&self) -> (u32, u32) {
        (
            match self.ioc >> 10 & 7 {
                1 => 8,
                2 => 16,
                4 => 24,
                _ => 32,
            },
            match self.ioc >> 6 & 3 {
                1 => 8,
                2 => 16,
                _ => 32,
            },
        )
    }

    /// Bytes DMA moves at once, out and in.
    pub fn sizes(&self) -> (u32, u32) {
        let (out, into) = self.lengths();
        let size = |by_length: u32, bits: u32| if self.ioc & by_length != 0 && bits < 24 { bits / 8 } else { 4 };
        (size(OUT_BY_LENGTH, out), size(IN_BY_LENGTH, into))
    }

    /// The word that's gone, its first bit at the top.
    pub fn sent(&mut self) -> Option<u32> {
        let word = self.leaving.take()?;
        self.look = true;
        Some(if self.ioc & OUT_HIGH_FIRST != 0 { word << (32 - self.lengths().0) } else { word.reverse_bits() })
    }

    /// One that's come, its first bit at the top.
    pub fn received(&mut self, word: u32) {
        let spare = 32 - self.lengths().1;
        // The first of the low end first ends up at the bottom of what's at the top.
        self.last = if self.ioc & IN_HIGH_FIRST != 0 { word >> spare } else { (word >> spare << spare).reverse_bits() << spare };
        self.arrived = Some(self.last);
        self.look = true;
    }

    /// The DSP's clocks for a word that goes out, if it's the one with the clock.
    pub fn own_clock(&self) -> Option<u32> {
        let slower = self.ioc >> 20 & 15;
        (self.ioc & OWN_CLOCK != 0 && slower > 0).then(|| slower * 4 * self.lengths().0)
    }
}
