//! The IWM (Integrated Woz Machine), which reads and writes the Mac's floppies: eight lines the processor turns on and off by
//! touching an address for each, and a shift register that the disk's bits go through. The disk driver in the Mac's ROM does
//! the rest, so its every poll is answered as the chip would.
//!
//! Written from Apple's IWM specification (Device Specification 343-0041) and the Guide to the Macintosh Family
//! Hardware. A bit's cell is 16 clocks, the chip being in its fast mode; a pulse from the disk is a 1, and 16 clocks without
//! one, after the first 24, a 0. A byte is ready once its top bit is 1.

use super::disk::{Drive, Kind, ONE};
use super::swim::Swim;

/// The lines, in their addresses' order.
const CA2: u8 = 2;
const STROBE: u8 = 3;
const ENABLE: u8 = 4;
const SELECT: u8 = 5;
const Q6: u8 = 6;
const Q7: u8 = 7;

/// The cells a byte takes to write.
const BYTE: u8 = 8;

pub struct Iwm {
    lines: u8,
    mode: u8,
    pub drives: [Drive; 2],
    /// The SE has room for two drives inside, and a line to say which: it's the upper, which isn't there.
    pub upper: bool,
    /// Reading: the bits so far, the byte that's ready, and when it's to be let go of after it's been read.
    shift: u8,
    ready: u8,
    let_go_at: Option<u64>,
    /// When the last pulse was, or would have been.
    pulse_at: u64,
    /// Writing: the byte going out, the bits of it left, the one waiting, and whether the Mac was too slow with the next.
    out: u8,
    out_left: u8,
    waiting: Option<u8>,
    ran_dry: bool,
    writing: bool,
    noise: u32,
    /// The SWIM's other half, if that's what it is.
    pub swim: Option<Swim>,
}

impl Iwm {
    pub fn new(internal: Kind, external: Kind) -> Iwm {
        Iwm {
            lines: 0,
            mode: 0,
            drives: [Drive::new(internal, true), Drive::new(external, true)],
            upper: false,
            shift: 0,
            ready: 0,
            let_go_at: None,
            pulse_at: 0,
            out: 0,
            out_left: 0,
            waiting: None,
            ran_dry: false,
            writing: false,
            noise: 1,
            swim: (internal == Kind::Super).then(Swim::default),
        }
    }

    /// The reset line: its lines go off, and the drives' motors with them.
    pub fn reset(&mut self) {
        self.lines = 0;
        self.mode = 0;
        self.writing = false;
        self.swim.iter_mut().for_each(Swim::reset);
        self.drives.iter_mut().for_each(|d| d.motor = false);
    }

    fn on(&self, line: u8) -> bool {
        self.lines >> line & 1 != 0
    }

    fn which(&self) -> usize {
        usize::from(self.on(SELECT))
    }

    /// The drive that isn't there is the one chosen.
    fn nobody(&self) -> bool {
        self.upper && !self.on(SELECT)
    }

    /// The drive's light is on.
    pub fn busy(&self, drive: usize) -> bool {
        let chosen = match self.swim.as_ref().filter(|s| s.on) {
            Some(swim) => swim.drive() == Some(drive),
            None => self.on(ENABLE) && self.which() == drive,
        };
        self.drives[drive].motor && chosen
    }

    /// An address touched: its line changes, and then it's a read or a write. `side` is the VIA's SEL line, which chooses the head as
    /// well as the drive's signals.
    pub fn access(&mut self, address: u8, write: Option<u8>, side: bool, now: u64) -> u8 {
        self.catch_up(side, now);
        if self.swim.as_ref().is_some_and(|s| s.on) {
            return self.access_swim(address, write, side, now);
        }
        let (line, on) = (address >> 1 & 7, address & 1 != 0);
        let before = self.lines;
        self.lines = self.lines & !(1 << line) | u8::from(on) << line;
        if line == STROBE && on && before >> STROBE & 1 == 0 && self.on(ENABLE) && !self.nobody() {
            // CA1, CA0 and SEL.
            let what = (self.lines & 3) << 1 | u8::from(side);
            let (which, value) = (self.which(), self.on(CA2));
            self.drives[which].tell(what, value, now);
        }
        match (self.on(Q7), self.on(Q6)) {
            (false, false) => {
                self.stop_writing();
                if !self.on(ENABLE) {
                    return 0xFF;
                }
                let value = self.ready;
                if value & 0x80 != 0 && self.let_go_at.is_none() {
                    // Fourteen of its own clocks, and the SWIM's is twice as fast.
                    self.let_go_at = Some(now + if self.swim.is_some() { 7 } else { 14 });
                }
                value
            }
            (false, true) => {
                self.stop_writing();
                // Looking at the drive's signal starts the shift register again.
                self.shift = 0;
                let signal = self.lines & 3;
                let signal = u8::from(self.on(CA2)) << 3 | (signal & 2) << 1 | (signal & 1) << 1 | u8::from(side);
                let which = self.which();
                let sense = !self.on(ENABLE) || self.nobody() || self.drives[which].sense(signal, now);
                u8::from(sense) << 7 | u8::from(self.on(ENABLE)) << 5 | self.mode & 0x1F
            }
            (true, false) => 0x3F | u8::from(self.waiting.is_none()) << 7 | u8::from(!self.ran_dry) << 6,
            (true, true) => {
                if let Some(value) = write {
                    if self.on(ENABLE) {
                        if !self.writing {
                            self.writing = true;
                            self.ran_dry = false;
                            self.out_left = 0;
                            let which = self.which();
                            self.drives[which].cell_at = now * ONE;
                        }
                        self.waiting = Some(value);
                    } else {
                        self.mode = value;
                        if let Some(swim) = &mut self.swim {
                            swim.knock(value, self.lines);
                        }
                    }
                }
                0xFF
            }
        }
    }

    /// The same, while the SWIM's other half is the one that's there.
    fn access_swim(&mut self, address: u8, write: Option<u8>, side: bool, now: u64) -> u8 {
        let Some(swim) = &mut self.swim else { return 0xFF };
        let which = swim.drive().filter(|which| *which == 1 || !self.upper);
        let before = swim.lines();
        if address & 8 != 0 {
            let signal = (before & 4) << 1 | (before & 2) << 1 | (before & 1) << 1 | u8::from(side);
            let sense = which.is_none_or(|which| self.drives[which].sense(signal, now));
            return swim.read(address, sense);
        }
        if let Some(value) = write {
            swim.write(address, value);
        }
        let lines = swim.lines();
        if lines & !before & 1 << STROBE != 0
            && let Some(which) = which
        {
            self.drives[which].tell((lines & 3) << 1 | u8::from(side), lines >> CA2 & 1 != 0, now);
        }
        // The IWM's own lines are the same ones, and it comes back with them as they are.
        self.lines = self.lines & 0xF0 | lines & 15;
        if !swim.on {
            self.lines &= 0x0F;
        }
        0xFF
    }

    fn stop_writing(&mut self) {
        if self.writing {
            self.writing = false;
            self.waiting = None;
            self.shift = 0;
            let which = self.which();
            self.pulse_at = self.drives[which].cell_at;
        }
    }

    /// Takes the disk on to where it is now.
    pub fn catch_up(&mut self, side: bool, now: u64) {
        if let Some(swim) = self.swim.as_mut().filter(|s| s.on) {
            if let Some(which) = swim.drive() {
                swim.catch_up(&mut self.drives[which], usize::from(side), now);
            }
            return;
        }
        if !self.on(ENABLE) || self.nobody() {
            return;
        }
        let side = usize::from(side);
        let which = self.which();
        if !self.drives[which].motor || self.drives[which].disk.is_none() {
            return;
        }
        if self.writing { self.write(which, side, now) } else { self.read(which, side, now) }
    }

    fn read(&mut self, which: usize, side: usize, now: u64) {
        if self.let_go_at.is_some_and(|at| at <= now) {
            self.let_go_at = None;
            self.ready = 0;
        }
        let drive = &mut self.drives[which];
        let time = drive.cell_time();
        let (mut cell, mut cell_at) = (drive.cell, drive.cell_at);
        let now = now * ONE;
        let Some(track) = drive.track(side) else { return };
        let cells = track.cells;
        cell %= cells;
        let due = now.saturating_sub(cell_at) / time;
        if due > 2000 {
            // Nobody was looking: only the last few bytes matter.
            let skip = due - 400;
            cell = (cell + (skip % cells as u64) as usize) % cells;
            cell_at += skip * time;
            self.pulse_at = cell_at;
            self.shift = 0;
        }
        while cell_at + time <= now {
            cell_at += time;
            cell += 1;
            if cell == cells {
                cell = 0;
            }
            let mut pulse = track.cell(cell);
            while self.pulse_at + 24 * ONE < cell_at {
                self.pulse_at += 16 * ONE;
                self.shift <<= 1;
                if self.shift & 0x80 != 0 {
                    self.ready = std::mem::take(&mut self.shift);
                    self.let_go_at = None;
                }
            }
            if !pulse && cell_at.saturating_sub(self.pulse_at) >= 16 * ONE {
                // Where nothing was ever written, the head's amplifier makes pulses of its own.
                let blank = (1..5).all(|n| !track.cell((cell + cells - n) % cells));
                if blank {
                    self.noise = self.noise.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    pulse = self.noise >> 16 & 3 == 0;
                }
            }
            if pulse {
                self.pulse_at = cell_at;
                self.shift = self.shift << 1 | 1;
                if self.shift & 0x80 != 0 {
                    self.ready = std::mem::take(&mut self.shift);
                    self.let_go_at = None;
                }
            }
        }
        drive.cell = cell;
        drive.cell_at = cell_at;
        drive.used_at = now / ONE;
    }

    /// While it writes, the disk goes by a cell at a time with the bits, whatever its speed.
    fn write(&mut self, which: usize, side: usize, now: u64) {
        let drive = &mut self.drives[which];
        let locked = drive.disk.as_ref().is_none_or(|d| d.locked);
        let (mut cell, mut cell_at) = (drive.cell, drive.cell_at);
        let mut wrote = false;
        let now = now * ONE;
        let Some(track) = drive.track(side) else { return };
        while cell_at + 16 * ONE <= now {
            cell_at += 16 * ONE;
            cell = (cell + 1) % track.cells;
            if self.out_left == 0 {
                match self.waiting.take() {
                    Some(byte) => (self.out, self.out_left) = (byte, BYTE),
                    None => self.ran_dry = true,
                }
            }
            if self.out_left > 0 {
                if !locked {
                    track.set_cell(cell, self.out & 0x80 != 0);
                    wrote = true;
                }
                self.out <<= 1;
                self.out_left -= 1;
            }
        }
        track.written |= wrote;
        drive.cell = cell;
        drive.cell_at = cell_at;
        drive.used_at = now / ONE;
        if wrote {
            drive.wrote();
        }
    }
}
