//! The clock with a battery: Oki's MSM6242B at $DC0000, as on the A501, the A500 Plus and the A2000, and the A600's
//! card. Sixteen registers of four bits, one every four bytes, on the lowest lines of the data bus. Its oscillator is
//! whatever is given for it, so it's right as long as that is, however fast the rest of the Amiga goes.
//!
//! Written from Oki's data sheet. A program can set it: it's then that much out from what it's given until the Amiga is
//! switched off, so nothing here ever sets the computer's own clock.

/// Seconds since the beginning of 1970, as a clock on the wall here has them.
pub type Wall = fn() -> i64;

const HOLD: u8 = 1;
const HOURS24: u8 = 4;
const STOP: u8 = 2;
const RESET: u8 = 1;
const AFTERNOON: u8 = 4;

#[derive(Clone, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Clock {
    #[kept(skip)]
    wall: Wall,
    /// What's been set, less what the wall had.
    ahead: i64,
    /// Seconds, minutes, hours, day, month, year and weekday, two digits each but the last; then D, E and F.
    registers: [u8; 16],
    /// The digits are no longer the wall's: it was stopped, or they were written while it was held.
    changed: bool,
    /// Years are counted from 1900, the tens going past 9: the chip itself never does. Workbench 1.3's SetClock knows no
    /// year before 78, so 26 is 1978 to it, but it takes 126 for 2026.
    pub from_1900: bool,
}

impl Clock {
    pub fn new(wall: Wall) -> Clock {
        let mut registers = [0; 16];
        registers[15] = HOURS24;
        Clock { wall, ahead: 0, registers, changed: false, from_1900: false }
    }

    fn stands(&self) -> bool {
        self.registers[13] & HOLD != 0 || self.registers[15] & (STOP | RESET) != 0
    }

    /// The digits brought up to now, unless they're held.
    fn tick(&mut self) {
        if self.stands() {
            return;
        }
        let now = (self.wall)() + self.ahead;
        let (days, seconds) = (now.div_euclid(86_400), now.rem_euclid(86_400));
        let (year, month, day) = date(days);
        let hour = seconds / 3600;
        let (shown, afternoon) = if self.registers[15] & HOURS24 != 0 { (hour, 0) } else { ((hour + 11) % 12 + 1, if hour >= 12 { AFTERNOON } else { 0 }) };
        for (i, value) in [seconds % 60, seconds / 60 % 60, shown, day, month, if self.from_1900 { (year - 1900).clamp(0, 159) } else { year.rem_euclid(100) }].into_iter().enumerate() {
            self.registers[i * 2] = (value % 10) as u8;
            self.registers[i * 2 + 1] = (value / 10) as u8;
        }
        self.registers[5] |= afternoon;
        // 1 January 1970 was a Thursday, and Sunday is 0.
        self.registers[12] = (days + 4).rem_euclid(7) as u8;
    }

    /// Goes on from what the digits have.
    fn set(&mut self) {
        let two = |i: usize, tens: u8| i64::from(self.registers[i]) + 10 * i64::from(self.registers[i + 1] & tens);
        let hour = if self.registers[15] & HOURS24 != 0 { two(4, 3) } else { two(4, 1) % 12 + if self.registers[5] & AFTERNOON != 0 { 12 } else { 0 } };
        let year = two(10, 15);
        // The Amiga's years begin at 1978.
        let year = if year < 78 { 2000 + year } else { 1900 + year };
        self.ahead = days(year, two(8, 1).clamp(1, 12), two(6, 3)) * 86_400 + hour * 3600 + two(2, 7) * 60 + two(0, 7) - (self.wall)();
    }

    pub fn read(&mut self, register: usize) -> u8 {
        self.tick();
        // It's never busy.
        self.registers[register & 15] & if register & 15 == 13 { 13 } else { 15 }
    }

    pub fn write(&mut self, register: usize, value: u8) {
        self.tick();
        let (register, stood) = (register & 15, self.stands());
        let before = std::mem::replace(&mut self.registers[register], value & 15);
        match register {
            // Held for a moment to be read, it doesn't lose the time that goes by; stopped, it does.
            13 | 15 if stood && !self.stands() && self.changed => {
                self.changed = false;
                self.set();
            }
            0..=12 if before != value & 15 => {
                if stood {
                    self.changed = true;
                } else {
                    self.set();
                }
            }
            15 if value & (STOP | RESET) != 0 => self.changed = true,
            _ => {}
        }
    }
}

/// The year, month and day so many days after 1 January 1970.
fn date(days: i64) -> (i64, i64, i64) {
    // Counted in years that begin in March, so that a leap day is a year's last.
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    (year + era * 400 + i64::from(month <= 2), month, day)
}

fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let (era, year) = (year.div_euclid(400), year.rem_euclid(400));
    let month = if month > 2 { month - 3 } else { month + 9 };
    era * 146_097 + year * 365 + year / 4 - year / 100 + (153 * month + 2) / 5 + day - 1 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

    fn digits(clock: &mut Clock) -> String {
        [11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 12].map(|n| char::from_digit(clock.read(n).into(), 16).unwrap()).iter().collect()
    }

    #[test]
    fn dates_go_both_ways() {
        for day in -3000..40_000 {
            let (year, month, date) = date(day);
            assert_eq!(days(year, month, date), day);
        }
        assert_eq!(date(19_782), (2024, 2, 29));
    }

    #[test]
    fn the_clock_keeps_time() {
        static NOW: AtomicI64 = AtomicI64::new(1_798_385_999); // 27 December 2026, 15:39:59, a Sunday
        let mut clock = Clock::new(|| NOW.load(Relaxed));
        assert_eq!(digits(&mut clock), "2612271539590");
        // Held, its digits stand still, and it has lost nothing when it's let go.
        clock.write(13, 1);
        NOW.fetch_add(1, Relaxed);
        assert_eq!(digits(&mut clock), "2612271539590");
        clock.write(13, 0);
        assert_eq!(digits(&mut clock), "2612271540000");
        // Twelve hours, and back.
        clock.write(15, 0);
        assert_eq!(digits(&mut clock), "2612274340000", "3:40, with the afternoon's bit");
        clock.write(15, 4);
        clock.from_1900 = true;
        assert_eq!(digits(&mut clock), "c612271540000", "2026 is 126 years on");
        clock.from_1900 = false;
        // Set while it's held: 31 December 1999, 23:59:58, then on over midnight.
        clock.write(13, 1);
        for (n, digit) in [8, 5, 9, 5, 3, 2, 1, 3, 2, 1, 9, 9].into_iter().enumerate() {
            clock.write(n, digit);
        }
        clock.write(13, 0);
        NOW.fetch_add(3, Relaxed);
        assert_eq!(digits(&mut clock), "0001010000016");
    }
}
