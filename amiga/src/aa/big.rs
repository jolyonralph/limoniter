//! What the motherboards of the big machines have that an A1200's hasn't: Gary's and Ramsey's registers, in place of
//! Gayle. The Amiga 3000+ was Commodore's prototype of 1991 for an A3000 with the AA chips, and is as Haynie's *A3000+ System Specification*
//! (revision 0.6) says, which is upward compatible with the A3000.

/// Its fast RAM ends here, and goes down as far as there is any.
pub const FAST_END: u32 = 0x0800_0000;
/// Gary's code and revision, as it says them a bit at a time.
const GARY: u8 = 0x90;
/// Its settings as it wakes: chips four bits wide, and four megabits of them.
const SETTINGS: u8 = 0x18;

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Big {
    /// Whether an access nothing answers is an error, whether there's no end to the wait, and whether it's just been
    /// switched on.
    timeout: bool,
    endless: bool,
    cold: bool,
    /// The signal processor's let out of its reset by this, and the keyboard's reset does nothing.
    pub dsp_runs: bool,
    deaf: bool,
    /// How many of its code's bits have been read.
    said: u8,
    settings: u8,
    /// Ramsey's version: the A3000's, or the later one of the A4000 (and here of the 3000+, whose specification doesn't say).
    ramsey: u8,
    /// It's Gary+, with what only that has: the signal processor's reset, and saying what it is.
    plus: bool,
}

impl Big {
    pub fn new(ramsey: u8, plus: bool) -> Big {
        Big { ramsey, plus, timeout: false, endless: false, cold: true, dsp_runs: false, deaf: false, said: 0, settings: SETTINGS }
    }

    /// The reset line, which isn't the same as being switched on.
    pub fn reset(&mut self) {
        *self = Big { cold: self.cold, ..Big::new(self.ramsey, self.plus) };
    }

    pub fn read(&mut self, address: u32) -> u8 {
        let bit = |on: bool| u8::from(on) << 7;
        match address & 0xFFFF {
            // The older one hasn't as many address lines.
            at @ 0x1000.. if !self.plus => self.read(at & 3),
            0 => bit(self.timeout),
            1 => bit(self.endless),
            2 => bit(self.cold),
            3 => self.settings,
            0x43 => self.ramsey,
            0x1000 => bit(self.dsp_runs),
            0x1001 => bit(self.deaf),
            0x1002 => {
                let next = GARY << (self.said & 7);
                self.said += 1;
                next & 0x80
            }
            _ => 0,
        }
    }

    pub fn write(&mut self, address: u32, data: u8) {
        let on = data & 0x80 != 0;
        match address & 0xFFFF {
            at @ 0x1000.. if !self.plus => self.write(at & 3, data),
            0 => self.timeout = on,
            1 => self.endless = on,
            2 => self.cold &= on,
            3 => self.settings = data,
            0x1000 => self.dsp_runs = on,
            0x1001 => self.deaf = on,
            0x1002 => self.said = 0,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gary_says_what_it_is_and_knows_a_cold_start() {
        let mut big = Big::new(0x0F, true);
        big.write(0xDE_1002, 0);
        assert_eq!((0..8).fold(0, |all, _| all << 1 | big.read(0xDE_1002) >> 7), GARY);
        assert_eq!(big.read(0xDE_0002), 0x80);
        big.write(0xDE_0002, 0);
        big.reset();
        assert_eq!(big.read(0xDE_0002), 0);
    }
}
