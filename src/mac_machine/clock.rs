//! The Mac's clock chip: the seconds since 1904, and the parameter RAM a battery keeps (256 bytes of it on the Plus and
//! later; the first Macs' chip has only the first 20). It's on three of the VIA's lines, a bit at a time. Its
//! commands are the Guide to the Macintosh Family Hardware's.

pub type Kept = [u8; 256];

enum Doing {
    /// Taking a command's first byte, or its second.
    Command,
    Second(u8),
    /// Taking a byte to write, and where it goes.
    Write(Place),
    /// Giving a byte out.
    Read(u8),
}

#[derive(Clone, Copy)]
enum Place {
    Second(u8),
    Ram(u8),
    Test,
    Protect,
}

pub struct Clock {
    pub kept: Kept,
    pub seconds: u32,
    /// The chip with all 256 bytes.
    large: bool,
    protected: bool,
    doing: Doing,
    bits: u8,
    count: u8,
    was_high: bool,
    /// Its data line, when it's giving a byte out.
    pub out: Option<bool>,
    /// Counts changes to what's kept, so that a window knows to save it.
    pub changes: u64,
}

impl Clock {
    pub fn new(kept: Kept, seconds: u32, large: bool) -> Clock {
        Clock { kept, seconds, large, protected: false, doing: Doing::Command, bits: 0, count: 0, was_high: true, out: None, changes: 0 }
    }

    /// The lines as the VIA has them: not enabled (it's low to enable), the clock, and the data going to the chip.
    pub fn lines(&mut self, enabled: bool, high: bool, data: bool) {
        if !enabled {
            self.doing = Doing::Command;
            self.count = 0;
            self.out = None;
            self.was_high = high;
            return;
        }
        if high == self.was_high {
            return;
        }
        self.was_high = high;
        if let Doing::Read(byte) = self.doing {
            // Its bits change as the clock falls, to be read while it's high.
            if !high && self.count < 8 {
                self.out = Some(byte >> (7 - self.count) & 1 != 0);
                self.count += 1;
            }
            return;
        }
        if !high {
            return;
        }
        self.bits = self.bits << 1 | u8::from(data);
        self.count += 1;
        if self.count == 8 {
            self.count = 0;
            self.byte(self.bits);
        }
    }

    fn byte(&mut self, byte: u8) {
        match self.doing {
            Doing::Command if self.large && byte & 0x78 == 0x38 => self.doing = Doing::Second(byte),
            Doing::Command => {
                let place = match byte >> 2 & 0x1F {
                    n @ 0..=7 => Place::Second(n & 3),
                    n @ 8..=11 => Place::Ram(0x10 + (n & 3)),
                    12 => Place::Test,
                    13 => Place::Protect,
                    n @ 16..=31 => Place::Ram(n & 15),
                    _ => Place::Test,
                };
                self.go(byte & 0x80 != 0, place);
            }
            Doing::Second(first) => self.go(first & 0x80 != 0, Place::Ram((first & 7) << 5 | byte >> 2 & 0x1F)),
            Doing::Write(place) => {
                self.put(place, byte);
                self.doing = Doing::Command;
            }
            Doing::Read(_) => {}
        }
    }

    fn go(&mut self, read: bool, place: Place) {
        self.doing = if read {
            Doing::Read(match place {
                Place::Second(n) => (self.seconds >> (8 * n)) as u8,
                Place::Ram(at) => self.kept[usize::from(at)],
                Place::Test | Place::Protect => 0,
            })
        } else {
            Doing::Write(place)
        };
    }

    fn put(&mut self, place: Place, byte: u8) {
        match place {
            Place::Protect => self.protected = byte & 0x80 != 0,
            _ if self.protected => {}
            Place::Second(n) => self.seconds = self.seconds & !(0xFF << (8 * n)) | u32::from(byte) << (8 * n),
            Place::Ram(at) => self.keep(at, byte),
            Place::Test => {}
        }
    }

    /// Puts a byte in the parameter RAM.
    pub fn keep(&mut self, at: u8, byte: u8) {
        if self.kept[usize::from(at)] != byte {
            self.kept[usize::from(at)] = byte;
            self.changes += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(clock: &mut Clock, byte: u8) {
        for n in (0..8).rev() {
            clock.lines(true, false, byte >> n & 1 != 0);
            clock.lines(true, true, byte >> n & 1 != 0);
        }
    }

    fn take(clock: &mut Clock) -> u8 {
        let byte = (0..8).fold(0, |byte, _| {
            clock.lines(true, false, false);
            clock.lines(true, true, false);
            byte << 1 | u8::from(clock.out.unwrap())
        });
        clock.lines(false, true, false);
        byte
    }

    #[test]
    fn it_keeps_the_time_and_its_ram() {
        let mut clock = Clock::new([0; 256], 0x1234_5678, true);
        send(&mut clock, 0x85);
        assert_eq!(take(&mut clock), 0x56);
        // RAM $08, the short way and then the long way.
        send(&mut clock, 0x61);
        send(&mut clock, 0xA5);
        clock.lines(false, true, false);
        send(&mut clock, 0xE1);
        assert_eq!(take(&mut clock), 0xA5);
        send(&mut clock, 0xB8);
        send(&mut clock, 0x20);
        assert_eq!(take(&mut clock), 0xA5);
        // RAM $C7, written and read back, and kept from being written once it's protected.
        for byte in [0x3E, 0x1C, 0x77] {
            send(&mut clock, byte);
        }
        clock.lines(false, true, false);
        for byte in [0x35, 0x80] {
            send(&mut clock, byte);
        }
        clock.lines(false, true, false);
        for byte in [0x3E, 0x1C, 0x11] {
            send(&mut clock, byte);
        }
        clock.lines(false, true, false);
        assert_eq!((clock.kept[0xC7], clock.changes), (0x77, 2));
    }
}
