//! One of Mary's eight channels in its new mode: samples of eight or sixteen bits, twelve of volume with a sign,
//! and periods to a 64th of a colour clock. (The first four also have Paula's own mode: see `crate::paula::audio`.)

/// AUDxCTL's bits.
const TURBO: u8 = 1 << 7;
const STOP: u8 = 1 << 6;
const FINE: u8 = 1 << 5;
const SIXTEEN: u8 = 1 << 4;
pub const PERIODS: u8 = 1 << 3;
pub const VOLUMES: u8 = 1 << 2;
pub const LEFT: u8 = 1 << 1;
pub const RIGHT: u8 = 1;

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Channel {
    /// In words, whichever way they're fetched.
    pub length: u16,
    pub period: u16,
    pub volume: i16,
    pub control: u8,
    /// Its DMA, and in longwords.
    on: bool,
    wide: bool,
    /// Words held, the next to play first, and whether each is the last of the sample.
    words: [(u16, bool); 4],
    held: u8,
    left: u16,
    restart: bool,
    /// No more is to be fetched: AUDSTOP was set as the sample's last word began.
    ending: bool,
    playing: bool,
    /// Which half of an 8-bit word is next.
    second: bool,
    other: bool,
    /// 64ths of a colour clock until the next sample.
    clocks: i32,
    sample: i16,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    pub interrupt: bool,
    pub overrun: bool,
    /// A word has begun to play, and whether it's the second of a pair.
    pub played: Option<(u16, bool)>,
}

impl Channel {
    pub fn switch(&mut self, on: bool, wide: bool) {
        if on && !self.on {
            *self = Channel { length: self.length, period: self.period, volume: self.volume, control: self.control, on, wide, left: self.length, restart: true, ..Channel::default() };
        }
        (self.on, self.wide) = (on, wide);
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// What it asks of Andrea: from the sample's start again or not, and a longword or a word.
    pub fn wants(&self) -> Option<(bool, bool)> {
        (self.on && !self.ending && self.held <= if self.wide { 2 } else { 1 }).then_some((self.restart, self.wide))
    }

    /// From -32768 to 32767, at half of what the output can show.
    pub fn sound(&self) -> i32 {
        if !self.playing {
            return 0;
        }
        // Turbo has no time to multiply by the volume's lower six bits.
        let volume = if self.control & TURBO != 0 { self.volume & !63 } else { self.volume };
        (i32::from(self.sample) * i32::from(volume)) >> 11
    }

    fn hold(&mut self, word: u16, last: bool) {
        if self.held < 4 {
            self.words[usize::from(self.held)] = (word, last);
            self.held += 1;
        }
    }

    /// Data by DMA, or written by the processor.
    pub fn take(&mut self, data: u32, wide: bool) -> Step {
        let mut step = Step::default();
        if !self.on {
            self.hold((data >> 16) as u16, false);
            self.hold(data as u16, true);
            return step;
        }
        for word in if wide { [Some((data >> 16) as u16), Some(data as u16)] } else { [Some(data as u16), None] }.into_iter().flatten() {
            // A sample of an odd length leaves the longword's second half.
            if std::mem::take(&mut self.restart) {
                self.left = self.length;
                // The first interrupt is as a sound's first word comes; the others are as last words begin.
                step.interrupt |= !self.playing && self.held == 0;
            }
            self.left = self.left.wrapping_sub(1);
            self.hold(word, self.left == 0);
            if self.left == 0 {
                self.restart = true;
                self.ending = self.control & STOP != 0;
                break;
            }
        }
        step
    }

    /// A colour clock.
    #[inline]
    pub fn clock(&mut self) -> Step {
        if self.playing {
            self.clocks -= 64;
            if self.clocks > 0 {
                return Step::default();
            }
        } else if self.held == 0 {
            return Step::default();
        }
        self.on_to_next()
    }

    /// The next sample, the last one's time being up.
    fn on_to_next(&mut self) -> Step {
        let mut step = Step::default();
        let small = self.control & SIXTEEN == 0;
        if small && self.second {
            self.sample = (self.words[0].0 as i8 as i16) << 8;
            self.second = false;
            self.next();
        } else {
            if self.held == 0 {
                // Nothing came in time, or there's no more.
                step.overrun = true;
                if !self.on || self.ending {
                    self.playing = false;
                } else {
                    self.clocks += self.period();
                }
                return step;
            }
            let (word, last) = self.words[0];
            self.sample = if small { (word & 0xFF00) as i16 } else { word as i16 };
            step.interrupt = last;
            step.played = Some((word, self.other));
            self.other = !self.other;
            self.second = small;
            if !small {
                self.next();
            }
        }
        // What's left over is carried, so fractions of a clock add up.
        self.clocks = if self.playing { self.clocks } else { 0 } + self.period();
        self.playing = true;
        step
    }

    fn next(&mut self) {
        self.words.rotate_left(1);
        self.held -= 1;
    }

    fn period(&self) -> i32 {
        let period = if self.period == 0 { 1 << 18 } else { i32::from(self.period) };
        if self.control & FINE != 0 { period } else { period * 64 }
    }
}
