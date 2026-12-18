//! The Archimedes' clock and its battery-backed memory: a PCF8583 on two lines of the IOC's control port, spoken to
//! a bit at a time by I2C. Its first sixteen bytes are the clock, and the other 240 are where RISC OS keeps what
//! `*Configure` sets. The time is the computer's own, moved by whatever the machine's clock has been set to.

use chrono::{Datelike, Duration, Local, NaiveDateTime, Timelike};

/// Where RISC OS keeps the year, whose last two bits are all the chip counts: its CMOS RAM's bytes 128 and 129, two
/// digits in each. And where RISC OS 3 keeps a check on the lot.
const YEAR: usize = 0xC0;
const CENTURY: usize = 0xC1;
const CHECK: usize = 0x3F;

/// The chip's address on the two lines, its bottom bit being whether it's read.
const ADDRESS: u8 = 0xA0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    /// Taking a byte in: its address, then the memory's, then what to keep.
    Address,
    Place,
    Writing,
    Reading,
}

pub struct Cmos {
    pub memory: [u8; 256],
    /// Set when the machine has written to the memory since it was last saved.
    pub changed: bool,
    /// How far the machine's clock has been set from the computer's.
    offset: Duration,
    /// A time that stands still, for tests and pictures.
    pub fixed_time: Option<NaiveDateTime>,
    /// RISC OS is putting its usual settings in a blank memory: the year among them is made this one.
    pub settling: bool,
    state: State,
    place: u8,
    bits: u32,
    shift: u8,
    data: bool,
    clock: bool,
    /// What the chip is putting on the data line.
    out: bool,
    /// The answer going out is to the chip's own address, so it's not the machine's to refuse.
    answering: bool,
}

impl Cmos {
    pub fn new(memory: [u8; 256]) -> Cmos {
        Cmos { memory, changed: false, offset: Duration::zero(), fixed_time: None, settling: false, state: State::Idle, place: 0, bits: 0, shift: 0, data: true, clock: true, out: true, answering: false }
    }

    /// Puts this year where RISC OS looks for it, as nothing else has moved it on while the machine was off, and
    /// makes RISC OS 3's check right again if it was before.
    pub fn set_year(&mut self) {
        let check = |memory: &[u8; 256]| (0x40..0x100).chain(0x10..CHECK).fold(1u8, |sum, at| sum.wrapping_add(memory[at]));
        let was_right = check(&self.memory) == self.memory[CHECK];
        let year = self.time().year();
        (self.memory[YEAR], self.memory[CENTURY]) = ((year % 100) as u8, (year / 100) as u8);
        if was_right {
            self.memory[CHECK] = check(&self.memory);
        }
    }

    fn time(&self) -> NaiveDateTime {
        self.fixed_time.unwrap_or_else(|| Local::now().naive_local()) + self.offset
    }

    /// The data line, as both ends leave it.
    pub fn data_line(&self) -> bool {
        self.data && self.out
    }

    /// The clock's bytes, in the chip's way: two digits to a byte, the year's last two bits above the day's.
    fn clock_byte(&self, place: u8) -> u8 {
        let bcd = |n: u32| (((n / 10) << 4) | (n % 10)) as u8;
        let t = self.time();
        match place {
            1 => bcd(t.nanosecond() / 10_000_000 % 100),
            2 => bcd(t.second()),
            3 => bcd(t.minute()),
            4 => bcd(t.hour()),
            5 => bcd(t.day()) | ((t.year() & 3) << 6) as u8,
            6 => bcd(t.month()) | (t.weekday().num_days_from_sunday() << 5) as u8,
            _ => self.memory[usize::from(place)],
        }
    }

    /// The machine sets its clock: the difference from the computer's is kept.
    fn set_clock_byte(&mut self, place: u8, value: u8) {
        let number = |v: u8| u32::from(v >> 4) * 10 + u32::from(v & 15);
        let now = self.time();
        let new = match place {
            2 => now.with_second(number(value & 0x7F)),
            3 => now.with_minute(number(value & 0x7F)),
            4 => now.with_hour(number(value & 0x3F)),
            5 => now.with_day(number(value & 0x3F)),
            6 => now.with_month(number(value & 0x1F)),
            _ => None,
        };
        if let Some(new) = new {
            self.offset += new - now;
        }
        self.memory[usize::from(place)] = value;
    }

    /// The two lines as the machine has just set them.
    pub fn lines(&mut self, data: bool, clock: bool) {
        let (old_data, old_clock) = (self.data, self.clock);
        (self.data, self.clock) = (data, clock);
        if old_clock && clock {
            // The data line moving while the clock is high is how a message starts and ends.
            if old_data && !data {
                (self.state, self.bits, self.shift, self.out) = (State::Address, 0, 0, true);
            } else if !old_data && data {
                (self.state, self.out) = (State::Idle, true);
            }
            return;
        }
        if self.state == State::Idle {
            return;
        }
        if !old_clock && clock {
            // Rising: a bit is read. The ninth is the other end's answer.
            if self.bits < 8 {
                self.answering = false;
            }
            if self.state != State::Reading && self.bits < 8 {
                self.shift = (self.shift << 1) | u8::from(data);
            } else if self.bits == 8 && self.answering {
                self.answering = false;
            } else if self.state == State::Reading && self.bits == 8 && data {
                // The machine doesn't want any more.
                (self.state, self.out) = (State::Idle, true);
                return;
            }
            self.bits += 1;
        } else if old_clock && !clock {
            // Falling: the next bit goes out.
            if self.bits == 9 {
                self.bits = 0;
            }
            if self.state == State::Reading {
                if self.bits == 0 {
                    self.shift = self.clock_byte(self.place);
                    self.place = self.place.wrapping_add(1);
                }
                self.out = self.bits == 8 || self.shift & (0x80 >> self.bits) != 0;
                return;
            }
            self.out = true;
            if self.bits == 8 {
                self.out = !self.byte_came();
            }
        }
    }

    /// A whole byte has come; whether the chip says so.
    fn byte_came(&mut self) -> bool {
        match self.state {
            State::Address if self.shift & 0xFE == ADDRESS => {
                self.state = if self.shift & 1 == 0 { State::Place } else { State::Reading };
                self.answering = true;
            }
            State::Address => {
                self.state = State::Idle;
                return false;
            }
            State::Place => {
                self.place = self.shift;
                self.state = State::Writing;
            }
            _ => {
                let place = self.place;
                let value = match usize::from(place) {
                    YEAR if self.settling => (self.time().year() % 100) as u8,
                    CENTURY if self.settling => (self.time().year() / 100) as u8,
                    _ => self.shift,
                };
                if (1..8).contains(&place) {
                    self.set_clock_byte(place, value);
                } else if self.memory[usize::from(place)] != value {
                    self.memory[usize::from(place)] = value;
                    self.changed = true;
                }
                self.place = place.wrapping_add(1);
            }
        }
        true
    }
}
