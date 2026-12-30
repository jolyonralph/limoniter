//! The other half of the SWIM, the chip that took the IWM's place in the SE FDHD and every Mac after it until 1993. It's an IWM until its mode
//! register's written four times in a set order; then its sixteen addresses are this half's registers, which read and write a
//! PC's kind of floppy a byte at a time, with the marks and the checks made in the chip. Apple calls it the ISM.
//!
//! Written from Apple's SWIM Chip User's Reference, revision 1.5.

use super::disk::Drive;
use super::mfm::{MARK, check};
use std::collections::VecDeque;

/// The mode register's bits.
const CLEAR: u8 = 0x01;
const FIRST: u8 = 0x02;
const SECOND: u8 = 0x04;
const ACTION: u8 = 0x08;
const WRITE: u8 = 0x10;
const THIS_HALF: u8 = 0x40;
const MOTOR: u8 = 0x80;
/// The error register's: the Mac too slow, a mark read as if it were data, and the Mac too fast.
const TOO_SLOW: u8 = 0x01;
const WAS_MARK: u8 = 0x02;
const TOO_FAST: u8 = 0x04;
/// What's written to the IWM's mode register to come here, as bit 6 has it.
const KNOCK: [bool; 4] = [true, false, true, true];

/// Something to be written: a byte, a mark, or the check of what's gone before.
#[derive(Clone, Copy, PartialEq)]
enum Out {
    Byte(u8),
    Mark(u8),
    Check,
}

#[derive(Default)]
pub struct Swim {
    /// This half is the one that's there.
    pub on: bool,
    knocked: usize,
    pub mode: u8,
    setup: u8,
    phases: u8,
    timing: [u8; 16],
    timing_at: usize,
    error: u8,
    /// Reading: bytes that have come, a mark having its ninth bit, and whether the check was good with each.
    come: VecDeque<(u16, bool)>,
    going: VecDeque<Out>,
    /// The second byte of a check, being written after its first.
    rest: Option<u8>,
    sum: u16,
    was_mark: bool,
    looking: bool,
    /// The disk's bytes gone by since the Mac was switched on, when it was last looked at.
    at: u64,
}

impl Swim {
    /// Something written to the IWM's mode register.
    pub fn knock(&mut self, value: u8, lines: u8) {
        let bit = value & THIS_HALF != 0;
        self.knocked = if KNOCK[self.knocked] == bit { self.knocked + 1 } else { usize::from(bit) };
        if self.knocked == KNOCK.len() {
            self.knocked = 0;
            self.on = true;
            self.mode = THIS_HALF;
            self.phases = 0xF0 | lines & 15;
        }
    }

    pub fn reset(&mut self) {
        *self = Swim::default();
    }

    /// The drive that's enabled, and the IWM's name for its lines: the phases, and whether it's enabled.
    pub fn drive(&self) -> Option<usize> {
        match self.mode & (MOTOR | FIRST | SECOND) {
            both if both & MOTOR == 0 => None,
            both if both & FIRST != 0 => Some(0),
            both if both & SECOND != 0 => Some(1),
            _ => None,
        }
    }

    pub fn lines(&self) -> u8 {
        self.phases & 15
    }

    fn working(&self) -> bool {
        self.mode & ACTION != 0
    }

    pub fn write(&mut self, register: u8, value: u8) {
        match register & 7 {
            0 => self.push(Out::Byte(value)),
            1 => self.push(Out::Mark(value)),
            2 if self.working() => self.push(Out::Check),
            3 => {
                self.timing[self.timing_at] = value;
                self.timing_at = (self.timing_at + 1) % 16;
            }
            4 => self.phases = value,
            5 => self.setup = value,
            6 => {
                self.timing_at = 0;
                self.mode &= !value;
                if self.mode & THIS_HALF == 0 {
                    self.on = false;
                    self.mode = 0;
                }
            }
            7 => {
                if value & CLEAR != 0 {
                    self.come.clear();
                    self.going.clear();
                    self.rest = None;
                    self.sum = 0xFFFF;
                    self.was_mark = false;
                }
                if value & ACTION != 0 && !self.working() {
                    self.looking = true;
                }
                self.mode |= value;
            }
            _ => {}
        }
    }

    fn push(&mut self, out: Out) {
        if self.going.len() < 2 {
            self.going.push_back(out);
        } else {
            self.fail(TOO_FAST);
        }
    }

    /// Only the first thing to go wrong is kept, until it's read.
    fn fail(&mut self, what: u8) {
        if self.error == 0 {
            self.error = what;
        }
    }

    /// A register read, with the drive's line back as it is.
    pub fn read(&mut self, register: u8, sense: bool) -> u8 {
        match register & 7 {
            which @ 0..=1 => {
                if !self.working() && which == 0 {
                    // How far out the disk's speed is: not at all.
                    return 0;
                }
                let Some((byte, _)) = self.come.pop_front() else {
                    self.fail(TOO_FAST);
                    return 0;
                };
                if which == 0 && byte & MARK != 0 {
                    self.fail(WAS_MARK);
                }
                byte as u8
            }
            2 => std::mem::take(&mut self.error),
            3 => {
                let value = self.timing[self.timing_at];
                self.timing_at = (self.timing_at + 1) % 16;
                value
            }
            4 => self.phases,
            5 => self.setup,
            6 => self.mode,
            _ => {
                let (one, two) = if self.mode & WRITE != 0 {
                    (self.going.len() < 2, self.going.is_empty())
                } else {
                    (!self.come.is_empty(), self.come.len() == 2)
                };
                let (mark, bad) = self.come.front().map_or((false, self.sum != 0), |(byte, good)| (byte & MARK != 0, !good));
                u8::from(mark)
                    | u8::from(bad) << 1
                    | u8::from(sense) << 2
                    | u8::from(sense) << 3
                    | u8::from(self.mode & MOTOR != 0) << 4
                    | u8::from(self.error != 0) << 5
                    | u8::from(two) << 6
                    | u8::from(one) << 7
            }
        }
    }

    fn add(&mut self, byte: u16) {
        let mark = byte & MARK != 0;
        if mark && !self.was_mark {
            self.sum = 0xFFFF;
        }
        self.was_mark = mark;
        self.sum = check(self.sum, byte as u8);
    }

    /// Takes the disk on to where it is now, reading it or writing to it.
    pub fn catch_up(&mut self, drive: &mut Drive, side: usize, now: u64) {
        let Some(high) = drive.disk.as_ref().and_then(|d| d.mfm()) else { return };
        // 62,500 bytes go by in a second, or half that.
        let due = now * if high { 62_500 } else { 31_250 } / super::CLOCK;
        let gone = std::mem::replace(&mut self.at, due);
        if !self.working() || !drive.motor {
            return;
        }
        let locked = drive.disk.as_ref().is_none_or(|d| d.locked);
        let mut wrote = false;
        // Nobody was looking for more than a turn: what's under the head now is what matters.
        let from = gone.max(due.saturating_sub(12_500));
        let Some(track) = drive.mfm_track(side) else { return };
        for n in from..due {
            let place = (n % track.bytes.len() as u64) as usize;
            if self.mode & WRITE == 0 {
                let byte = track.bytes[place];
                if self.looking {
                    if byte & MARK == 0 {
                        continue;
                    }
                    self.looking = false;
                    self.was_mark = false;
                }
                self.add(byte);
                if self.come.len() == 2 {
                    self.fail(TOO_SLOW);
                } else {
                    self.come.push_back((byte, self.sum == 0));
                }
                continue;
            }
            let byte = match self.rest.take().map(Out::Byte).or_else(|| self.going.pop_front()) {
                Some(Out::Byte(byte)) => u16::from(byte),
                Some(Out::Mark(byte)) => MARK | u16::from(byte),
                Some(Out::Check) => {
                    let [first, second] = self.sum.to_be_bytes();
                    self.rest = Some(second);
                    u16::from(first)
                }
                None => {
                    self.fail(TOO_SLOW);
                    self.mode &= !ACTION;
                    break;
                }
            };
            if self.rest.is_none() {
                self.add(byte);
            }
            if !locked {
                track.bytes[place] = byte;
                track.written = true;
                wrote = true;
            }
        }
        drive.used_at = now;
        if wrote {
            drive.wrote();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::disk::{Floppy, Kind};
    use super::*;

    /// The clocks a byte of a high density disk takes.
    const BYTE: u64 = super::super::CLOCK / 62_500 + 1;

    fn ready() -> (Swim, Drive) {
        let mut swim = Swim::default();
        // The first knock is wrong, and the four after it are right.
        for value in [0x57, 0x17, 0x57, 0x57, 0x57, 0x17, 0x57, 0x57] {
            swim.knock(value, 0);
        }
        assert!(swim.on);
        let mut drive = Drive::new(Kind::Super, true);
        drive.insert(Floppy::blank_high());
        drive.motor = true;
        (swim, drive)
    }

    #[test]
    fn it_reads_a_sector_and_writes_one() {
        let (mut swim, mut drive) = ready();
        // Past the mark the track itself begins with, to the first sector's address.
        let mut now = BYTE * 100;
        swim.catch_up(&mut drive, 0, now);
        swim.write(7, MOTOR | FIRST | CLEAR);
        swim.write(7, ACTION);
        assert_eq!(swim.drive(), Some(0));
        let mut next = |swim: &mut Swim, drive: &mut Drive| {
            while swim.read(7, false) & 0x80 == 0 {
                now += BYTE / 2;
                swim.catch_up(drive, 0, now);
            }
            let bad = swim.read(7, false) & 2 != 0;
            (swim.read(1, false), bad)
        };
        let address: Vec<(u8, bool)> = (0..10).map(|_| next(&mut swim, &mut drive)).collect();
        let bytes: Vec<u8> = address.iter().map(|b| b.0).collect();
        assert_eq!((&bytes[..6], bytes[7]), (&[0xA1, 0xA1, 0xA1, 0xFE, 0, 0][..], 2), "{bytes:02X?}");
        assert!(!address[9].1 && address[8].1, "the check comes right with its last byte");
        let sector = usize::from(bytes[6]) - 1;
        // Over the gap, and then a sector's data of its own.
        now += BYTE * 22;
        swim.catch_up(&mut drive, 0, now);
        swim.write(6, ACTION);
        swim.write(7, WRITE | CLEAR);
        let mut to_write = vec![(0, 0); 12];
        to_write.extend([(1, 0xA1); 3]);
        to_write.push((0, 0xFB));
        to_write.extend((0..512).map(|n| (0, n as u8)));
        to_write.extend([(2, 0), (0, 0x4E), (0, 0x4E)]);
        for (register, byte) in to_write {
            while swim.read(7, false) & 0x80 == 0 {
                now += BYTE / 2;
                swim.catch_up(&mut drive, 0, now);
            }
            swim.write(register, byte);
            swim.mode |= ACTION;
        }
        for _ in 0..8 {
            now += BYTE;
            swim.catch_up(&mut drive, 0, now);
        }
        assert!(!swim.working(), "with nothing left to write, it stops");
        let image = drive.disk.take().unwrap().image();
        assert!(image.len() == 1_474_560 && (0..512).all(|n| image[sector * 512 + n] == n as u8));
        assert_eq!(image.iter().filter(|b| **b != 0).count(), 510);
    }

    /// What formatting a disk waits for: a step that's done in a millisecond, and the pulse there is each turn.
    #[test]
    fn the_drive_steps_and_has_its_pulse() {
        let (_, mut drive) = ready();
        let clock = super::super::CLOCK;
        drive.tell(3, false, 0);
        assert_eq!((0..200).filter(|n| !drive.sense(8, clock / 1000 * n)).count(), 1);
        drive.tell(2, false, clock);
        assert!(!drive.sense(2, clock) && drive.sense(2, clock + clock / 1000));
    }
}
