//! Discs for the built-in BBC Micro and Master: a disc image in the drive, and the WD1770 controller that the
//! Master, and a BBC Micro with Acorn's 1770 interface (the DFS 2.26 ROM), read and write it with. Its INTRQ and
//! DRQ are wired to the 6502's NMI, as the DFS expects.
//!
//! The 1770's registers, commands, status bits and timings are Western Digital's WD1770 data sheet's; the Acorn
//! interface's control latch (at &FE80, its registers at &FE84) and the Master's (at &FE24, its registers at
//! &FE28), with their drive, side, density and reset bits, are the B+ and Master service manuals'. B-em was read to
//! check behaviour only.
//!
//! The BBC Micro's first controller, Intel's 8271, which Acorn's DFS 0.90 to 1.20 and Watford's DFS drive, is
//! here too: its commands (seek, read and write data, read ID, drive status, specify and the special registers),
//! its status and result registers and its non-DMA data requests, as Intel's 8271 data sheet (and its
//! application note AP-52) give them, on the BBC's &FE80 to &FE87 as the service manual wires it.

use crate::acorn_roms::Controller;

/// A disc image: 256-byte sectors, single sided or double (the sides' tracks one after the other). DFS's discs
/// (`.ssd`, `.dsd`) have ten sectors a track in single density; ADFS's (`.adf` single sided, `.adl` double)
/// sixteen in double density, which the 1770 reads only when the latch has chosen it.
#[derive(Clone, Debug)]
pub struct Image {
    pub bytes: Vec<u8>,
    pub double: bool,
    pub changed: bool,
    /// Sectors a track, and whether they're in double density (MFM).
    pub sectors: usize,
    pub mfm: bool,
}

pub const SECTOR: usize = 256;
pub const SECTORS: usize = 10;
/// ADFS's sectors a track.
pub const ADFS_SECTORS: usize = 16;

impl Image {
    pub fn new(bytes: Vec<u8>, double: bool) -> Image {
        Image { bytes, double, changed: false, sectors: SECTORS, mfm: false }
    }

    /// An ADFS disc: an .adf of one side (ADFS S or M), or an .adl of two, each track's side 0 then its side 1.
    pub fn adfs(bytes: Vec<u8>, double: bool) -> Image {
        Image { bytes, double, changed: false, sectors: ADFS_SECTORS, mfm: true }
    }

    pub fn tracks(&self) -> usize {
        let sides = if self.double { 2 } else { 1 };
        self.bytes.len().div_ceil(SECTOR * self.sectors * sides).max(1)
    }

    fn offset(&self, track: u8, side: u8, sector: u8) -> Option<usize> {
        if usize::from(sector) >= self.sectors || usize::from(track) >= self.tracks().max(80) || (side > 0 && !self.double) {
            return None;
        }
        let sides = if self.double { 2 } else { 1 };
        Some(((usize::from(track) * sides + usize::from(side)) * self.sectors + usize::from(sector)) * SECTOR)
    }

    /// A sector's bytes (as zeros past the end of a short image), if the disc has it.
    pub fn read(&self, track: u8, side: u8, sector: u8) -> Option<Vec<u8>> {
        let at = self.offset(track, side, sector)?;
        if at >= self.bytes.len() && usize::from(track) >= self.tracks() {
            return None;
        }
        let mut out = vec![0u8; SECTOR];
        if at < self.bytes.len() {
            let end = (at + SECTOR).min(self.bytes.len());
            out[..end - at].copy_from_slice(&self.bytes[at..end]);
        }
        Some(out)
    }

    pub fn write(&mut self, track: u8, side: u8, sector: u8, data: &[u8]) -> bool {
        let Some(at) = self.offset(track, side, sector) else {
            return false;
        };
        if self.bytes.len() < at + SECTOR {
            self.bytes.resize(at + SECTOR, 0);
        }
        self.bytes[at..at + SECTOR].copy_from_slice(&data[..SECTOR]);
        self.changed = true;
        true
    }
}

// The 1770's status bits.
const BUSY: u8 = 0x01;
const DRQ: u8 = 0x02;
const INDEX: u8 = 0x02;
const LOST: u8 = 0x04;
const TRACK0: u8 = 0x04;
const CRC: u8 = 0x08;
const NOT_FOUND: u8 = 0x10;
const SPUN_UP: u8 = 0x20;
const MOTOR: u8 = 0x80;

/// What the 1770 is in the middle of.
#[derive(Clone, Debug, PartialEq)]
enum Doing {
    Nothing,
    /// Waiting before a command starts (the motor spinning up and the head settling), then doing it.
    Starting,
    /// Stepping the head towards a track, a step at a time; then the track register is set (if the command
    /// changes it) and checked against the disc's (if it verifies).
    Stepping { to: u8, track_after: Option<u8>, verify: bool },
    /// Passing bytes to the 6502 (reading) or taking them (writing), one each 64 µs.
    Reading { bytes: Vec<u8>, at: usize, multiple: bool },
    Writing { bytes: Vec<u8>, at: usize, multiple: bool },
}

/// The WD1770.
#[derive(Clone, Debug)]
pub struct Wd1770 {
    pub status: u8,
    pub track: u8,
    pub sector: u8,
    pub data: u8,
    command: u8,
    /// Where the head is, and which way it last stepped.
    head: u8,
    outward: bool,
    doing: Doing,
    /// 2 MHz cycles until the next thing happens.
    wait: i64,
    pub intrq: bool,
    pub drq: bool,
    /// Cycles the motor has been idle, and where the disc is in its turn (200 ms at 300 rpm).
    idle: u64,
    turn: u64,
    pub disc: Option<Image>,
    pub side: u8,
    pub drive: u8,
    /// Double density (MFM) chosen by the latch, as ADFS does; single (FM), as DFS does, when not.
    pub mfm: bool,
}

/// A byte every 64 µs in single density (32 µs in double), and a short wait to find a sector.
const BYTE_CYCLES: i64 = 128;
const FIND_CYCLES: i64 = 2_000;
const TURN_CYCLES: u64 = 400_000;

impl Default for Wd1770 {
    fn default() -> Wd1770 {
        Wd1770 { status: 0, track: 0, sector: 0, data: 0, command: 0, head: 0, outward: true, doing: Doing::Nothing, wait: 0, intrq: false, drq: false, idle: 0, turn: 0, disc: None, side: 0, drive: 1, mfm: false }
    }
}

impl Wd1770 {
    fn motor_on(&self) -> bool {
        self.status & MOTOR != 0
    }

    fn type_one(&self) -> bool {
        self.command & 0x80 == 0
    }

    /// The status register, read: its interrupt is cleared. Type I commands show the track 0 sensor and the
    /// index hole.
    pub fn read_status(&mut self) -> u8 {
        self.intrq = false;
        let mut status = self.status;
        if self.type_one() {
            status &= !(TRACK0 | INDEX);
            if self.head == 0 {
                status |= TRACK0;
            }
            if self.motor_on() && self.disc.is_some() && self.drive & 1 != 0 && self.turn < 8_000 {
                status |= INDEX;
            }
        }
        status
    }

    pub fn read_data(&mut self) -> u8 {
        self.drq = false;
        self.status &= !DRQ;
        self.data
    }

    pub fn write_data(&mut self, value: u8) {
        self.drq = false;
        self.status &= !DRQ;
        self.data = value;
    }

    pub fn command(&mut self, value: u8) {
        // Force interrupt stops anything; with bit 3 it interrupts at once.
        if value & 0xF0 == 0xD0 {
            if self.doing == Doing::Nothing {
                self.status &= !(BUSY | DRQ | LOST | CRC | NOT_FOUND);
            }
            self.doing = Doing::Nothing;
            self.status &= !BUSY;
            self.drq = false;
            self.command = 0;
            if value & 0x08 != 0 {
                self.intrq = true;
            }
            return;
        }
        if self.status & BUSY != 0 {
            return;
        }
        self.command = value;
        self.intrq = false;
        self.drq = false;
        self.status = BUSY | (self.status & MOTOR);
        // The motor spins up (six turns, unless bit 3 says not to wait), then the head settles (bit 2 of the
        // read and write commands).
        let mut wait = 64;
        if !self.motor_on() && value & 0x08 == 0 {
            wait += 20_000;
        }
        if value & 0x80 != 0 && value & 0x04 != 0 {
            wait += 30_000;
        }
        self.status |= MOTOR;
        self.idle = 0;
        self.doing = Doing::Starting;
        self.wait = wait;
    }

    /// Runs for a number of 2 MHz cycles.
    pub fn tick(&mut self, cycles: u32) {
        if self.motor_on() {
            self.turn = (self.turn + u64::from(cycles)) % TURN_CYCLES;
            if self.status & BUSY == 0 {
                self.idle += u64::from(cycles);
                // The motor stops after ten idle turns.
                if self.idle > 10 * TURN_CYCLES {
                    self.status &= !MOTOR;
                }
            }
        }
        if self.doing == Doing::Nothing {
            return;
        }
        self.wait -= i64::from(cycles);
        while self.wait <= 0 && self.doing != Doing::Nothing {
            self.next();
        }
    }

    fn finish(&mut self, also: u8) {
        self.doing = Doing::Nothing;
        self.status = (self.status & !(BUSY | DRQ)) | also;
        self.drq = false;
        self.intrq = true;
        self.idle = 0;
    }

    fn next(&mut self) {
        match std::mem::replace(&mut self.doing, Doing::Nothing) {
            Doing::Nothing => {}
            Doing::Starting => self.begin(),
            Doing::Stepping { to, track_after, verify } => {
                if self.head == to {
                    if let Some(track) = track_after {
                        self.track = track;
                    }
                    let error = if verify && (self.present().is_none() || self.track != self.head) { NOT_FOUND } else { 0 };
                    self.finish(SPUN_UP | error);
                    return;
                }
                if to > self.head {
                    self.head += 1;
                } else {
                    self.head -= 1;
                }
                self.doing = Doing::Stepping { to, track_after, verify };
                self.wait += 6_000;
            }
            Doing::Reading { bytes, at, multiple } => {
                if at < bytes.len() {
                    if self.drq {
                        self.status |= LOST;
                    }
                    self.data = bytes[at];
                    self.drq = true;
                    self.status |= DRQ;
                    self.doing = Doing::Reading { bytes, at: at + 1, multiple };
                    self.wait += self.byte_cycles();
                    return;
                }
                if multiple && self.command & 0xF0 != 0xC0 {
                    self.sector = self.sector.wrapping_add(1);
                    self.read_sector(true);
                    return;
                }
                if self.command & 0xF0 == 0xC0 {
                    // Read address puts the track in the sector register.
                    self.sector = bytes[0];
                }
                self.finish(0);
            }
            Doing::Writing { mut bytes, at, multiple } => {
                if at < bytes.len() {
                    if self.drq {
                        self.status |= LOST;
                        bytes[at] = 0;
                    } else {
                        bytes[at] = self.data;
                    }
                    if at + 1 < bytes.len() {
                        self.drq = true;
                        self.status |= DRQ;
                    }
                    self.doing = Doing::Writing { bytes, at: at + 1, multiple };
                    self.wait += self.byte_cycles();
                    return;
                }
                let (track, side, sector) = (self.head, self.side, self.sector);
                if self.drive & 1 != 0
                    && let Some(disc) = &mut self.disc
                {
                    disc.write(track, side, sector, &bytes);
                }
                if multiple {
                    self.sector = self.sector.wrapping_add(1);
                    self.write_sector(true);
                    return;
                }
                self.finish(0);
            }
        }
    }

    /// The command starts, after its wait.
    fn begin(&mut self) {
        let command = self.command;
        match command >> 4 {
            // Restore, seek, step, step in, step out (the odd ones of the last three changing the track register).
            0x0..=0x7 => {
                let verify = command & 0x04 != 0;
                let kind = command >> 4;
                let update = kind & 1 != 0;
                let (to, track_after) = match kind {
                    0 => (0, Some(0)),
                    // A seek moves the head by the difference between the track register and where it's to go.
                    1 => ((i16::from(self.head) + i16::from(self.data) - i16::from(self.track)).clamp(0, 83) as u8, Some(self.data)),
                    2 | 3 if self.outward => (self.head.saturating_sub(1), update.then(|| self.track.wrapping_sub(1))),
                    2 | 3 => (self.head.saturating_add(1).min(83), update.then(|| self.track.wrapping_add(1))),
                    4 | 5 => (self.head.saturating_add(1).min(83), update.then(|| self.track.wrapping_add(1))),
                    _ => (self.head.saturating_sub(1), update.then(|| self.track.wrapping_sub(1))),
                };
                match kind {
                    4 | 5 => self.outward = false,
                    6 | 7 => self.outward = true,
                    0 | 1 => self.outward = to < self.head,
                    _ => {}
                }
                self.doing = Doing::Stepping { to, track_after, verify };
                self.wait += 100;
            }
            0x8 | 0x9 => self.read_sector(false),
            0xA | 0xB => self.write_sector(false),
            0xC => {
                // Read address: the next sector's ID (track, side, sector, size code and its CRC).
                if self.present().is_none() {
                    self.finish(NOT_FOUND);
                    return;
                }
                self.doing = Doing::Reading { bytes: vec![self.head, self.side, 0, 1, 0, 0], at: 0, multiple: false };
                self.wait += FIND_CYCLES;
            }
            // Read track and write track (formatting) aren't needed by DFS's reading; they finish at once.
            _ => self.finish(0),
        }
    }

    /// The disc in the drive chosen (only drive 0 has one), if it's in the density chosen: a sector of the other
    /// isn't found.
    fn present(&self) -> Option<&Image> {
        self.disc.as_ref().filter(|d| self.drive & 1 != 0 && d.mfm == self.mfm)
    }

    fn byte_cycles(&self) -> i64 {
        if self.mfm { BYTE_CYCLES / 2 } else { BYTE_CYCLES }
    }

    /// Reads the sector the registers name; past a multiple read's last sector, it ends "not found", as the chip
    /// does.
    fn read_sector(&mut self, _again: bool) {
        let found = self.present().filter(|_| self.track == self.head).and_then(|d| d.read(self.head, self.side, self.sector));
        match found {
            Some(bytes) => {
                self.doing = Doing::Reading { bytes, at: 0, multiple: self.command & 0x10 != 0 };
                self.wait += FIND_CYCLES;
            }
            None => self.finish(NOT_FOUND),
        }
    }

    fn write_sector(&mut self, _again: bool) {
        if self.track != self.head || self.present().and_then(|d| d.read(self.head, self.side, self.sector)).is_none() {
            self.finish(NOT_FOUND);
            return;
        }
        // The first byte is asked for at once.
        self.drq = true;
        self.status |= DRQ;
        self.doing = Doing::Writing { bytes: vec![0; SECTOR], at: 0, multiple: self.command & 0x10 != 0 };
        self.wait += FIND_CYCLES;
    }
}

/// What the 8271 is in the middle of.
#[derive(Clone, Debug, PartialEq)]
enum Doing8271 {
    Nothing,
    /// Waiting for a command's parameters.
    Parameters,
    /// Moving the head, then the command goes on.
    Seeking { then: Box<Doing8271> },
    /// Starting to read or write a number of sectors, the head on their track.
    Start { write: bool, count: u8 },
    /// Passing sectors' bytes to the 6502, or taking them: the sectors left, and where it is in this one.
    Reading { bytes: Vec<u8>, at: usize, sectors_left: u8 },
    Writing { bytes: Vec<u8>, at: usize, sectors_left: u8 },
    /// A command whose result is ready after a short while.
    Finishing(u8),
}

/// The Intel 8271.
#[derive(Clone, Debug)]
pub struct I8271 {
    status: u8,
    result: u8,
    data: u8,
    command: u8,
    parameters: Vec<u8>,
    doing: Doing8271,
    wait: i64,
    /// Where the head is on each drive, the special registers, and the drive control output port (its select
    /// lines and side).
    head: u8,
    specials: [u8; 256],
    pub disc: Option<Image>,
    track: u8,
    sector: u8,
    size: usize,
}

// The 8271's status bits.
const BUSY_8271: u8 = 0x80;
const COMMAND_FULL: u8 = 0x40;
const PARAMETER_FULL: u8 = 0x20;
const RESULT_FULL: u8 = 0x10;
const INTERRUPT: u8 = 0x08;
const DATA_REQUEST: u8 = 0x04;
// Its result codes.
const OK: u8 = 0x00;
const LATE: u8 = 0x0A;
const NOT_READY: u8 = 0x10;
const SECTOR_NOT_FOUND: u8 = 0x18;

impl Default for I8271 {
    fn default() -> I8271 {
        I8271 { status: 0, result: 0, data: 0, command: 0, parameters: Vec::new(), doing: Doing8271::Nothing, wait: 0, head: 0, specials: [0; 256], disc: None, track: 0, sector: 0, size: 256 }
    }
}

impl I8271 {
    /// How many parameters a command takes.
    fn parameter_count(command: u8) -> usize {
        match command & 0x3F {
            0x0A | 0x0E | 0x12 | 0x16 | 0x1E => 2,
            0x0B | 0x0F | 0x13 | 0x17 | 0x1B | 0x1F => 3,
            0x23 => 5,
            0x29 | 0x3D => 1,
            0x35 => 4,
            0x3A => 2,
            _ => 0,
        }
    }

    /// The drive the command names (its top two bits: 1 drive 0, 2 drive 1); only drive 0 has a disc.
    fn present(&self) -> Option<&Image> {
        self.disc.as_ref().filter(|_| self.command & 0xC0 == 0x40)
    }

    /// The side the drive control port chooses (bit 5).
    fn side(&self) -> u8 {
        (self.specials[0x23] >> 5) & 1
    }

    pub fn read(&mut self, register: u8) -> u8 {
        if register & 0x04 != 0 {
            self.status &= !(DATA_REQUEST | INTERRUPT);
            return self.data;
        }
        match register & 3 {
            0 => self.status,
            1 => {
                self.status &= !(RESULT_FULL | INTERRUPT);
                self.result
            }
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, register: u8, value: u8) {
        if register & 0x04 != 0 {
            self.data = value;
            self.status &= !(DATA_REQUEST | INTERRUPT);
            return;
        }
        match register & 3 {
            0 => {
                if self.status & BUSY_8271 != 0 {
                    return;
                }
                self.command = value;
                self.parameters.clear();
                self.status = (self.status & !(RESULT_FULL | INTERRUPT)) | BUSY_8271 | COMMAND_FULL;
                self.doing = Doing8271::Parameters;
                self.wait = 16;
            }
            1 => {
                self.parameters.push(value);
                self.status |= PARAMETER_FULL;
                self.wait = self.wait.max(16);
            }
            2 => {
                // Bit 0 set resets the chip (the disc stays in).
                if value & 1 != 0 {
                    let disc = self.disc.take();
                    *self = I8271 { disc, ..I8271::default() };
                }
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, cycles: u32) {
        if self.doing == Doing8271::Nothing {
            return;
        }
        self.wait -= i64::from(cycles);
        while self.wait <= 0 && self.doing != Doing8271::Nothing {
            self.next();
        }
    }

    fn finish(&mut self, result: u8) {
        self.doing = Doing8271::Nothing;
        self.result = result;
        self.status = (self.status & !(BUSY_8271 | COMMAND_FULL | PARAMETER_FULL | DATA_REQUEST)) | RESULT_FULL | INTERRUPT;
    }

    fn next(&mut self) {
        match std::mem::replace(&mut self.doing, Doing8271::Nothing) {
            Doing8271::Nothing => {}
            Doing8271::Parameters => {
                self.status &= !(COMMAND_FULL | PARAMETER_FULL);
                if self.parameters.len() < Self::parameter_count(self.command) {
                    self.doing = Doing8271::Parameters;
                    self.wait = 64;
                    return;
                }
                self.begin();
            }
            Doing8271::Seeking { then } => {
                if self.head == self.track {
                    self.specials[0x12] = self.head;
                    self.doing = *then;
                    self.wait += FIND_CYCLES;
                    return;
                }
                if self.track > self.head {
                    self.head += 1;
                } else {
                    self.head -= 1;
                }
                self.doing = Doing8271::Seeking { then };
                self.wait += 6_000;
            }
            Doing8271::Reading { bytes, at, sectors_left } => {
                if at < bytes.len() {
                    if self.status & DATA_REQUEST != 0 {
                        self.finish(LATE);
                        return;
                    }
                    self.data = bytes[at];
                    self.status |= DATA_REQUEST | INTERRUPT;
                    self.doing = Doing8271::Reading { bytes, at: at + 1, sectors_left };
                    self.wait += BYTE_CYCLES;
                    return;
                }
                if sectors_left > 1 {
                    self.sector = self.sector.wrapping_add(1);
                    self.read_sector(sectors_left - 1);
                    return;
                }
                self.finish(OK);
            }
            Doing8271::Writing { mut bytes, at, sectors_left } => {
                if at < bytes.len() {
                    if self.status & DATA_REQUEST != 0 {
                        self.finish(LATE);
                        return;
                    }
                    bytes[at] = self.data;
                    let next = at + 1;
                    if next < bytes.len() {
                        self.status |= DATA_REQUEST | INTERRUPT;
                    }
                    self.doing = Doing8271::Writing { bytes, at: next, sectors_left };
                    self.wait += BYTE_CYCLES;
                    return;
                }
                let (track, side, sector) = (self.head, self.side(), self.sector);
                if let Some(disc) = self.disc.as_mut().filter(|_| self.command & 0xC0 == 0x40) {
                    disc.write(track, side, sector, &bytes);
                }
                if sectors_left > 1 {
                    self.sector = self.sector.wrapping_add(1);
                    self.write_sector(sectors_left - 1);
                    return;
                }
                self.finish(OK);
            }
            Doing8271::Start { write: true, count } => self.write_sector(count),
            Doing8271::Start { write: false, count } => self.read_sector(count),
            Doing8271::Finishing(result) => self.finish(result),
        }
    }

    /// The command, with its parameters all in.
    fn begin(&mut self) {
        let p = |i: usize| self.parameters.get(i).copied().unwrap_or(0);
        let code = self.command & 0x3F;
        match code {
            // Read and write data (128-byte records, or a number of records of the size the third parameter's
            // top three bits give), with the implied seek first.
            0x0A..=0x0B | 0x0E..=0x0F | 0x12..=0x13 | 0x16..=0x17 | 0x1E..=0x1F => {
                if self.present().is_none() {
                    self.doing = Doing8271::Finishing(NOT_READY);
                    self.wait = 100;
                    return;
                }
                self.track = p(0);
                self.sector = p(1);
                let (size, count) = if code & 1 == 1 { (128usize << (p(2) >> 5), (p(2) & 0x1F).max(1)) } else { (128, 1) };
                self.size = size;
                self.doing = Doing8271::Seeking { then: Box::new(Doing8271::Start { write: matches!(code, 0x0A..=0x0F), count }) };
                self.wait = 100;
            }
            // Read ID: the track's sector IDs (track, head, sector, size code), as many as asked.
            0x1B => {
                if self.present().is_none() {
                    self.doing = Doing8271::Finishing(NOT_READY);
                    self.wait = 100;
                    return;
                }
                self.track = p(0);
                let ids: Vec<u8> = (0..p(2).max(1)).flat_map(|n| [p(0), 0, n % SECTORS as u8, 1]).collect();
                self.doing = Doing8271::Seeking { then: Box::new(Doing8271::Reading { bytes: ids, at: 0, sectors_left: 1 }) };
                self.wait = 100;
            }
            0x29 => {
                self.track = p(0);
                self.doing = Doing8271::Seeking { then: Box::new(Doing8271::Finishing(OK)) };
                self.wait = 100;
            }
            0x2C => {
                // Drive status: ready on drive 0 with a disc in (bit 2), track 0 (bit 1), the index hole (bit 4).
                let ready = if self.disc.is_some() { 0x04 } else { 0 };
                let track0 = if self.head == 0 { 0x02 } else { 0 };
                self.doing = Doing8271::Finishing(0x80 | ready | track0);
                self.wait = 100;
            }
            0x35 => {
                self.doing = Doing8271::Finishing(OK);
                self.wait = 100;
            }
            0x3A => {
                self.specials[usize::from(p(0))] = p(1);
                if p(0) == 0x12 {
                    self.head = p(1);
                }
                self.doing = Doing8271::Finishing(OK);
                self.wait = 100;
            }
            0x3D => {
                let value = match p(0) {
                    0x12 => self.head,
                    // The drive control input port: drive 0 ready and track 0.
                    0x23 => (if self.disc.is_some() { 0x04 } else { 0 }) | if self.head == 0 { 0x02 } else { 0 },
                    r => self.specials[usize::from(r)],
                };
                self.doing = Doing8271::Finishing(value);
                self.wait = 100;
            }
            // Format and anything else: done, nothing changed.
            _ => {
                self.doing = Doing8271::Finishing(OK);
                self.wait = 100;
            }
        }
    }

    /// The sector the registers name, a record of the size asked (DFS's are 256 bytes), and how many more after it.
    fn read_sector(&mut self, sectors_left: u8) {
        let found = self.present().and_then(|d| d.read(self.head, self.side(), self.sector)).filter(|_| self.track == self.head);
        match found {
            Some(mut bytes) => {
                bytes.resize(self.size, 0);
                self.doing = Doing8271::Reading { bytes, at: 0, sectors_left };
                self.wait += FIND_CYCLES;
            }
            None => self.finish(SECTOR_NOT_FOUND),
        }
    }

    fn write_sector(&mut self, sectors_left: u8) {
        if self.track != self.head || self.present().and_then(|d| d.read(self.head, self.side(), self.sector)).is_none() {
            self.finish(SECTOR_NOT_FOUND);
            return;
        }
        self.status |= DATA_REQUEST | INTERRUPT;
        self.doing = Doing8271::Writing { bytes: vec![0; self.size.max(SECTOR)], at: 0, sectors_left };
        self.wait += FIND_CYCLES;
    }

    /// The INT line, wired to the NMI.
    pub fn interrupt(&self) -> bool {
        self.status & INTERRUPT != 0
    }
}

/// The disc system a machine has: its controller and the latch in front of it.
#[derive(Clone, Debug)]
pub struct Disc {
    pub fdc: Wd1770,
    /// The 8271, when the DFS drives one instead.
    pub i8271: Option<I8271>,
    /// The Master's latch layout rather than Acorn's interface's.
    master: bool,
    latch: u8,
}

impl Disc {
    pub fn new(controller: Controller, master: bool) -> Disc {
        let i8271 = (controller == Controller::I8271).then(I8271::default);
        Disc { fdc: Wd1770::default(), i8271, master, latch: 0 }
    }

    pub fn insert(&mut self, image: Image) {
        match &mut self.i8271 {
            Some(chip) => chip.disc = Some(image),
            None => self.fdc.disc = Some(image),
        }
    }

    /// The disc in the drive, if there is one.
    pub fn image(&self) -> Option<&Image> {
        match &self.i8271 {
            Some(chip) => chip.disc.as_ref(),
            None => self.fdc.disc.as_ref(),
        }
    }

    pub fn image_mut(&mut self) -> Option<&mut Image> {
        match &mut self.i8271 {
            Some(chip) => chip.disc.as_mut(),
            None => self.fdc.disc.as_mut(),
        }
    }

    /// The registers' place: the latch where the address's bit 2 (the Master's bit 3) is clear, the 1770's where
    /// it's set.
    fn is_latch(&self, register: u8) -> bool {
        if self.master { register & 0x08 == 0 } else { register & 0x04 == 0 }
    }

    pub fn read(&mut self, register: u8) -> u8 {
        if let Some(chip) = &mut self.i8271 {
            return chip.read(register);
        }
        if self.is_latch(register) {
            return 0xFE;
        }
        match register & 3 {
            0 => self.fdc.read_status(),
            1 => self.fdc.track,
            2 => self.fdc.sector,
            _ => self.fdc.read_data(),
        }
    }

    pub fn write(&mut self, register: u8, value: u8) {
        if let Some(chip) = &mut self.i8271 {
            chip.write(register, value);
            return;
        }
        if self.is_latch(register) {
            self.latch = value;
            // The density bit, set for single density: the Master's bit 5, the Acorn interface's bit 3.
            let (reset, side, drive, mfm) = if self.master { (value & 0x04 == 0, (value >> 4) & 1, value & 3, value & 0x20 == 0) } else { (value & 0x20 == 0, (value >> 2) & 1, value & 3, value & 0x08 == 0) };
            self.fdc.side = side;
            self.fdc.drive = drive;
            self.fdc.mfm = mfm;
            if reset {
                let disc = self.fdc.disc.take();
                self.fdc = Wd1770 { disc, side, drive, mfm, ..Wd1770::default() };
            }
            return;
        }
        match register & 3 {
            0 => self.fdc.command(value),
            1 => self.fdc.track = value,
            2 => self.fdc.sector = value,
            _ => self.fdc.write_data(value),
        }
    }

    pub fn tick(&mut self, cycles: u32) {
        match &mut self.i8271 {
            Some(chip) => chip.tick(cycles),
            None => self.fdc.tick(cycles),
        }
    }

    pub fn irq(&self) -> bool {
        false
    }

    /// The NMI line: the 1770's INTRQ or DRQ, or the 8271's INT.
    pub fn nmi(&self) -> bool {
        match &self.i8271 {
            Some(chip) => chip.interrupt(),
            None => self.fdc.intrq || self.fdc.drq,
        }
    }
}

/// A file on a DFS disc's first side, as its catalogue gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscFile {
    /// Its name with its directory, as `$.NAME`.
    pub name: String,
    pub load: u32,
    pub exec: u32,
    pub bytes: Vec<u8>,
}

impl DiscFile {
    /// Whether it's a BASIC program: saved by BASIC (its execution address BASIC's own), or reading as one (lines
    /// that each start with &0D, ending &0D &FF).
    pub fn is_basic(&self) -> bool {
        matches!(self.exec & 0xFFFF, 0x8023 | 0x802B) || crate::bbc_tape::looks_like_basic(&self.bytes)
    }
}

/// A DFS disc's first side: its boot option (0 none, 1 *LOAD !BOOT, 2 *RUN, 3 *EXEC) and its files, from the
/// catalogue in sectors 0 and 1 (Acorn's DFS manual's layout).
pub fn catalogue(image: &Image) -> Result<(u8, Vec<DiscFile>), String> {
    let (Some(names), Some(info)) = (image.read(0, 0, 0), image.read(0, 0, 1)) else {
        return Err(crate::i18n::tr("This disc is too short to have a catalogue.").into());
    };
    let count = usize::from(info[5]) / 8;
    if usize::from(info[5]) % 8 != 0 || count > 31 {
        return Err(crate::i18n::tr("This disc's catalogue can't be read: it isn't a DFS disc.").into());
    }
    let mut files = Vec::new();
    for entry in 0..count {
        let (name, about) = (&names[8 + entry * 8..][..8], &info[8 + entry * 8..][..8]);
        let text: String = name[..7].iter().map(|b| char::from(b & 0x7F)).collect::<String>().trim_end().to_string();
        let folder = char::from(name[7] & 0x7F);
        let high = about[6];
        let wide = |bits: u8, low: u16| -> u32 { if bits & 3 == 3 { 0xFFFF_0000 | u32::from(low) } else { (u32::from(bits & 3) << 16) | u32::from(low) } };
        let load = wide(high >> 2, u16::from_le_bytes([about[0], about[1]]));
        let exec = wide(high >> 6, u16::from_le_bytes([about[2], about[3]]));
        let length = (usize::from((high >> 4) & 3) << 16) | usize::from(u16::from_le_bytes([about[4], about[5]]));
        let start = (usize::from(high & 3) << 8) | usize::from(about[7]);
        let mut bytes = Vec::with_capacity(length);
        let mut sector = start;
        while bytes.len() < length {
            let Some(data) = image.read((sector / SECTORS) as u8, 0, (sector % SECTORS) as u8) else {
                return Err(crate::i18n::tf!("{folder}.{text} runs past the end of the disc."));
            };
            let want = (length - bytes.len()).min(SECTOR);
            bytes.extend_from_slice(&data[..want]);
            sector += 1;
        }
        files.push(DiscFile { name: format!("{folder}.{text}"), load, exec, bytes });
    }
    Ok(((info[6] >> 4) & 3, files))
}

/// What a disc runs when it's booted, worked out without its DFS: the program its !BOOT CHAINs or *RUNs (or
/// !BOOT itself, if it's run), else its first BASIC program, else its first file.
pub fn what_to_run(image: &Image) -> Result<DiscFile, String> {
    let (option, files) = catalogue(image)?;
    let find = |name: &str| {
        let name = name.trim().trim_matches('"').to_ascii_uppercase();
        let full = if name.len() > 1 && name.as_bytes()[1] == b'.' { name } else { format!("$.{name}") };
        files.iter().find(|f| f.name.eq_ignore_ascii_case(&full)).cloned()
    };
    if let Some(boot) = files.iter().find(|f| f.name == "$.!BOOT") {
        if option == 2 {
            return Ok(boot.clone());
        }
        let text = String::from_utf8_lossy(&boot.bytes).to_string();
        for line in text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()) {
            let upper = line.to_ascii_uppercase();
            let named = if let Some(rest) = upper.strip_prefix("CHAIN").or_else(|| upper.strip_prefix("CH.")) {
                Some(rest)
            } else if let Some(rest) = upper.strip_prefix("*RUN").or_else(|| upper.strip_prefix("*/")) {
                Some(rest)
            } else {
                upper.strip_prefix('*').filter(|rest| !rest.starts_with(['B', 'D', 'E', 'F', 'K', 'O', 'T'])).map(|rest| rest.split_whitespace().next().unwrap_or(""))
            };
            if let Some(file) = named.and_then(|n| find(n.split_whitespace().next().unwrap_or(""))) {
                return Ok(file);
            }
        }
    }
    files.iter().find(|f| f.is_basic() && f.name != "$.!BOOT").or_else(|| files.iter().find(|f| f.name != "$.!BOOT")).cloned().ok_or_else(|| crate::i18n::tr("This disc has no program on it.").into())
}

/// What to type, once ADFS is chosen, to run an 8-bit ADFS disc (S, M or L, in ADFS's own order): its !BOOT as its
/// boot option says, else the first BASIC program in its root directory CHAINed, else the first file *RUN. The old
/// map's root directory is at sector 2 ("Hugo", then up to 47 entries of 26 bytes: the name, whose fourth byte's top
/// bit marks a directory, then the load and execution addresses), and the boot option is the free space map's byte
/// &1FD, as Acorn's ADFS user guide gives them.
pub fn adfs_command(bytes: &[u8]) -> Result<String, String> {
    if bytes.get(0x201..0x205) != Some(&b"Hugo"[..]) {
        return Err(crate::i18n::tr("This isn't an 8-bit ADFS disc: its root directory isn't where ADFS keeps it.").into());
    }
    let option = bytes.get(0x1FD).copied().unwrap_or(0) & 3;
    let mut files: Vec<(String, bool, u32)> = Vec::new();
    for entry in bytes[0x205..].chunks(26).take(47) {
        if entry.len() < 26 || entry[0] == 0 {
            break;
        }
        let name: String = entry[..10].iter().map(|b| b & 0x7F).take_while(|b| *b > 0x20).map(char::from).collect();
        let exec = u32::from_le_bytes([entry[14], entry[15], entry[16], entry[17]]);
        files.push((name, entry[3] & 0x80 != 0, exec));
    }
    if option != 0 && files.iter().any(|(name, ..)| name.eq_ignore_ascii_case("!BOOT")) {
        return Ok(["", "*LOAD !BOOT", "*RUN !BOOT", "*EXEC !BOOT"][usize::from(option)].into());
    }
    let plain = || files.iter().filter(|(name, dir, _)| !dir && !name.eq_ignore_ascii_case("!BOOT"));
    if let Some((name, ..)) = plain().find(|(_, _, exec)| matches!(exec & 0xFFFF, 0x8023 | 0x802B)) {
        return Ok(format!("CHAIN \"{name}\""));
    }
    match plain().next() {
        Some((name, ..)) => Ok(format!("*RUN {name}")),
        None => Err(crate::i18n::tr("There's nothing on this ADFS disc's root directory to run.").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc() -> Image {
        let mut bytes = vec![0u8; 80 * SECTORS * SECTOR];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = (i / SECTOR) as u8;
        }
        Image::new(bytes, false)
    }

    fn run(fdc: &mut Wd1770, most: u32) {
        for _ in 0..most {
            fdc.tick(2);
            if fdc.status & BUSY == 0 {
                break;
            }
        }
    }

    #[test]
    fn a_sector_is_read_a_byte_at_a_time_with_drq() {
        let mut fdc = Wd1770 { disc: Some(disc()), ..Wd1770::default() };
        // Seek to track 2, then read its sector 3 (sector 23 of the disc).
        fdc.write_data(2);
        fdc.command(0x10);
        run(&mut fdc, 1_000_000);
        assert!(fdc.intrq);
        assert_eq!((fdc.track, fdc.head), (2, 2));
        fdc.read_status();
        fdc.sector = 3;
        fdc.command(0x80);
        let mut got = Vec::new();
        for _ in 0..1_000_000 {
            fdc.tick(2);
            if fdc.drq {
                got.push(fdc.read_data());
            }
            if fdc.status & BUSY == 0 {
                break;
            }
        }
        assert_eq!(got.len(), 256);
        assert!(got.iter().all(|b| *b == 23));
        assert!(fdc.intrq && fdc.read_status() & (LOST | NOT_FOUND) == 0);
    }

    #[test]
    fn a_sector_is_written_and_a_missing_one_not_found() {
        let mut fdc = Wd1770 { disc: Some(disc()), ..Wd1770::default() };
        fdc.sector = 1;
        fdc.command(0xA0);
        for _ in 0..1_000_000 {
            fdc.tick(2);
            if fdc.drq {
                fdc.write_data(0x5A);
            }
            if fdc.status & BUSY == 0 {
                break;
            }
        }
        let image = fdc.disc.as_ref().unwrap();
        assert!(image.changed);
        assert!(image.bytes[256..512].iter().all(|b| *b == 0x5A));
        fdc.sector = 12;
        fdc.command(0x80);
        run(&mut fdc, 1_000_000);
        assert_eq!(fdc.read_status() & NOT_FOUND, NOT_FOUND);
    }

    #[test]
    fn a_disc_made_from_a_listing_says_what_it_runs() {
        let program = crate::basic_more::tokenise_bbc(&["10 PRINT \"HI\""]).unwrap();
        let image = Image::new(crate::running::bbc_disc("hello", &program), false);
        let (option, files) = catalogue(&image).unwrap();
        assert_eq!(option, 3, "EXEC !BOOT");
        assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["$.HELLO", "$.!BOOT"]);
        let run = what_to_run(&image).unwrap();
        assert_eq!((run.name.as_str(), run.is_basic(), run.bytes), ("$.HELLO", true, program));
        // Machine code: !BOOT *RUNs it, loaded and started where it says.
        let code = crate::running::bbc_code_disc("demo", &[0xA9, 1, 0x60], 0x2000, 0x2000);
        let run = what_to_run(&Image::new(code, false)).unwrap();
        assert_eq!((run.name.as_str(), run.load & 0xFFFF, run.exec & 0xFFFF, run.is_basic()), ("$.DEMO", 0x2000, 0x2000, false));
    }

    /// The 8271 driven as DFS drives it: specify, seek, then read two sectors with the data taken a byte at a
    /// time as it asks, and the result read at the end.
    #[test]
    fn the_8271_reads_sectors_as_dfs_asks() {
        let mut disc = Disc::new(Controller::I8271, false);
        disc.insert(self::disc());
        let run = |disc: &mut Disc, data: &mut Vec<u8>| {
            for _ in 0..2_000_000 {
                disc.tick(2);
                let status = disc.read(0x80);
                if status & DATA_REQUEST != 0 {
                    data.push(disc.read(0x84));
                }
                if status & BUSY_8271 == 0 && status & RESULT_FULL != 0 {
                    return disc.read(0x81);
                }
            }
            panic!("it never finished");
        };
        let mut data = Vec::new();
        disc.write(0x80, 0x35);
        for p in [0x0D, 0x0C, 0x0E, 0xEA] {
            disc.write(0x81, p);
        }
        assert_eq!(run(&mut disc, &mut data), 0);
        // Read data, variable length: drive 0 (&40), track 3, sector 4, two records of 256 bytes (size code 1).
        disc.write(0x80, 0x53);
        for p in [3, 4, 0x22] {
            disc.write(0x81, p);
        }
        assert_eq!(run(&mut disc, &mut data), 0);
        assert_eq!(data.len(), 512);
        assert!(data[..256].iter().all(|b| *b == 34) && data[256..].iter().all(|b| *b == 35), "sectors 34 and 35");
        // A sector that isn't there.
        disc.write(0x80, 0x53);
        for p in [3, 12, 0x21] {
            disc.write(0x81, p);
        }
        assert_eq!(run(&mut disc, &mut Vec::new()), SECTOR_NOT_FOUND);
        // Drive 1 has no disc in it.
        disc.write(0x80, 0x93);
        for p in [0, 0, 0x21] {
            disc.write(0x81, p);
        }
        assert_eq!(run(&mut disc, &mut Vec::new()), NOT_READY);
        // Drive status: drive 0 ready, the head not at track 0.
        disc.write(0x80, 0x6C);
        assert_eq!(run(&mut disc, &mut Vec::new()) & 0x06, 0x04);
    }

    #[test]
    fn the_latches_choose_side_and_reset() {
        let mut acorn = Disc::new(Controller::Wd1770, false);
        acorn.insert(disc());
        acorn.write(0x80, 0x24);
        assert_eq!(acorn.fdc.side, 1);
        acorn.write(0x85, 7);
        assert_eq!(acorn.read(0x85), 7, "the track register at &FE85");
        acorn.write(0x80, 0x00);
        assert_eq!(acorn.fdc.track, 0, "bit 5 clear resets the 1770");
        assert!(acorn.fdc.disc.is_some(), "and the disc stays in");
        let mut master = Disc::new(Controller::Wd1770, true);
        master.write(0x24, 0x14);
        assert_eq!(master.fdc.side, 1);
        master.write(0x29, 9);
        assert_eq!(master.read(0x29), 9, "the track register at &FE29");
    }

    /// Reads a sector through the Master's latch and 1770 (the latch's value choosing the drive, side and density):
    /// its bytes, or None when it isn't found.
    fn read_through(disc: &mut Disc, latch: u8, track: u8, sector: u8) -> Option<Vec<u8>> {
        disc.write(0x24, latch);
        disc.fdc.disc.as_mut()?;
        disc.fdc.head = track;
        disc.fdc.track = track;
        disc.fdc.sector = sector;
        disc.fdc.command(0x80);
        let mut got = Vec::new();
        for _ in 0..1_000_000 {
            disc.fdc.tick(2);
            if disc.fdc.drq {
                got.push(disc.fdc.read_data());
            }
            if disc.fdc.status & BUSY == 0 {
                break;
            }
        }
        (disc.fdc.read_status() & NOT_FOUND == 0).then_some(got)
    }

    #[test]
    fn adfs_discs_have_sixteen_sectors_in_double_density() {
        // An ADFS L: 80 tracks of two sides, each track's side 0 then its side 1, the sector's number in each byte.
        let mut bytes = vec![0u8; 80 * 2 * ADFS_SECTORS * SECTOR];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = (i / SECTOR) as u8;
        }
        let mut master = Disc::new(Controller::Wd1770, true);
        master.insert(Image::adfs(bytes, true));
        // Drive 0, running, double density (bit 5 clear): track 1's sector 15 on side 0 is the image's sector 47.
        let read = read_through(&mut master, 0x05, 1, 15).expect("found in double density");
        assert_eq!((read.len(), read[0]), (256, 47));
        let read = read_through(&mut master, 0x15, 1, 0).expect("side 1");
        assert_eq!(read[0], 48, "track 1's side 1 follows its side 0");
        assert!(read_through(&mut master, 0x25, 1, 15).is_none(), "not in single density");
        assert!(read_through(&mut master, 0x05, 1, 16).is_none(), "there's no sector 16");
        // DFS's discs only in single density.
        let mut dfs = Disc::new(Controller::Wd1770, true);
        dfs.insert(disc());
        assert!(read_through(&mut dfs, 0x05, 2, 3).is_none());
        assert_eq!(read_through(&mut dfs, 0x25, 2, 3).map(|b| b[0]), Some(23));
    }

    #[test]
    fn an_adfs_disc_runs_its_boot_or_its_first_program() {
        use crate::media::write::{Addition, Blank, writer};
        let program = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
        let mut disc = writer("disc.ads", Blank::AdfsS.make("GAMES")).unwrap();
        disc.add(None, &Addition { name: "Code".into(), bytes: vec![0x60], kind: "Machine code".into(), address: Some(0x1900), ..Default::default() }).unwrap();
        disc.add(None, &Addition { name: "Game".into(), bytes: program, kind: "BASIC program".into(), ..Default::default() }).unwrap();
        let mut bytes = disc.bytes().to_vec();
        assert!(crate::running::is_old_adfs(&bytes));
        assert_eq!(adfs_command(&bytes), Ok("CHAIN \"Game\"".into()), "BASIC before code");
        disc.add(None, &Addition { name: "!BOOT".into(), bytes: b"CHAIN \"Game\"\r".to_vec(), kind: "Text".into(), ..Default::default() }).unwrap();
        bytes = disc.bytes().to_vec();
        assert_eq!(adfs_command(&bytes), Ok("CHAIN \"Game\"".into()), "a !BOOT with no boot option set isn't run");
        bytes[0x1FD] = 3;
        assert_eq!(adfs_command(&bytes), Ok("*EXEC !BOOT".into()));
        assert!(adfs_command(&[0; 2048]).is_err());
        let run = crate::running::Runnable::from_file("games.adf", bytes.clone()).expect("an ADFS disc runs");
        assert_eq!((run.machine, run.format), (crate::running::Machine::Bbc, crate::running::Format::Adf));
        let run = crate::running::Runnable::from_file("games.ads", bytes).expect("an .ads too");
        assert_eq!(run.format, crate::running::Format::Adf);
    }
}
