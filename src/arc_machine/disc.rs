//! The Archimedes' floppy drives and the WD1772 that reads and writes them, from Western Digital's data sheet: the
//! controller, the two drives with a disc in each, and the disc as tracks of sectors, so that a format by RISC OS
//! (or a copier) makes whatever tracks it asks for. Times are in ticks of the 8 MHz clock.

/// A byte goes by every 32 microseconds in double density, and a turn of the disc is a fifth of a second.
const BYTE_TICKS: u64 = 256;
const TRACK_BYTES: u64 = 6250;
/// The longest image the drive takes: 84 cylinders, as some 800K discs were copied.
pub const LARGEST: usize = 84 * 10_240;
const TURN_TICKS: u64 = BYTE_TICKS * TRACK_BYTES;
const MILLISECOND: u64 = 8000;
/// From a sector's address to its first byte, with the gap and marks between.
const TO_DATA: u64 = 44;
/// Where the first sector's address is, past the index hole.
const FIRST_SECTOR: u64 = 60;

const BUSY: u8 = 0x01;
/// DRQ for the reading and writing commands; the index hole for the moving ones.
const DATA: u8 = 0x02;
/// Lost data for the reading and writing commands; track 0 for the moving ones.
const LOST: u8 = 0x04;
const NOT_FOUND: u8 = 0x10;
/// The motor has come up to speed, for the moving commands.
const SPUN_UP: u8 = 0x20;
const PROTECTED: u8 = 0x40;
const MOTOR: u8 = 0x80;

#[derive(Clone, Debug, PartialEq)]
pub struct Sector {
    /// What its address says: the cylinder, the head, its number, and its size's code (128 bytes doubled that often).
    pub cylinder: u8,
    pub head: u8,
    pub number: u8,
    pub size: u8,
    pub data: Vec<u8>,
}

/// A disc: each cylinder's two sides as they were formatted.
#[derive(Clone, Debug, Default)]
pub struct Floppy {
    tracks: Vec<[Vec<Sector>; 2]>,
    /// Written to since it went in or was last saved.
    pub changed: bool,
    pub protected: bool,
}

impl Floppy {
    /// A disc image's sectors, one after another: ADFS's 800K (D and E) and 640K (L), and DOS's 720K, which
    /// RISC OS 3 reads too, and the smaller single-sided ones.
    pub fn from_image(bytes: &[u8]) -> Result<Floppy, String> {
        // (bytes, cylinders, sides, sectors, their size's code, the first one's number)
        const SHAPES: &[(usize, u8, u8, u8, u8, u8)] = &[(819_200, 80, 2, 5, 3, 0), (655_360, 80, 2, 16, 1, 0), (327_680, 80, 1, 16, 1, 0), (163_840, 40, 1, 16, 1, 0), (737_280, 80, 2, 9, 2, 1), (368_640, 40, 2, 9, 2, 1)];
        // Some 800K images have a few cylinders more, as their discs were copied past the eightieth.
        let longer = (819_201..=LARGEST).contains(&bytes.len()).then_some((0, bytes.len().div_ceil(10_240) as u8, 2, 5, 3, 0));
        let Some((_, cylinders, sides, sectors, code, first)) = SHAPES.iter().copied().find(|s| s.0 == bytes.len()).or(longer) else {
            return Err(crate::i18n::tf!("This disc image is {} bytes, and the built-in Archimedes' drive takes 800K, 640K and 720K ones.", bytes.len()));
        };
        let size = 128usize << code;
        let mut left = bytes.chunks(size);
        let mut tracks = Vec::new();
        for cylinder in 0..cylinders {
            let mut both = [Vec::new(), Vec::new()];
            for head in 0..sides {
                for number in first..first + sectors {
                    let mut data = left.next().map(<[u8]>::to_vec).unwrap_or_default();
                    data.resize(size, 0);
                    both[usize::from(head)].push(Sector { cylinder, head, number, size: code, data });
                }
            }
            tracks.push(both);
        }
        Ok(Floppy { tracks, changed: false, protected: false })
    }

    /// The image of the disc as it is now: each track's sectors in their numbers' order.
    pub fn to_image(&self) -> Vec<u8> {
        let mut image = Vec::new();
        for track in self.tracks.iter().flatten() {
            let mut sectors: Vec<&Sector> = track.iter().collect();
            sectors.sort_by_key(|s| s.number);
            for sector in sectors {
                image.extend(&sector.data);
            }
        }
        image
    }

    fn track(&self, cylinder: u8, side: usize) -> &[Sector] {
        self.tracks.get(usize::from(cylinder)).map_or(&[], |t| &t[side])
    }

    fn track_mut(&mut self, cylinder: u8, side: usize) -> &mut Vec<Sector> {
        while self.tracks.len() <= usize::from(cylinder) {
            self.tracks.push(Default::default());
        }
        &mut self.tracks[usize::from(cylinder)][side]
    }
}

/// Whether an image is a floppy of RISC OS's own that fits the drive: 800K in ADFS's D or E, whose first directory
/// is at &400 or &800 and starts with a count and then its mark. (The BBC Master's discs have theirs at &200.)
pub fn is_disc(image: &[u8]) -> bool {
    let directory = |at: usize| matches!(image.get(at + 1..at + 5), Some(b"Hugo" | b"Nick"));
    (819_200..=84 * 10_240).contains(&image.len()) && (directory(0x400) || directory(0x800))
}

/// Whether the disc says to run or load its !Boot as the machine starts from it: an option from 1 to 3, in the disc's
/// record for E and the old map's for D.
pub fn starts_by_itself(image: &[u8]) -> bool {
    let old_map = matches!(image.get(0x401..0x405), Some(b"Hugo" | b"Nick"));
    image.get(if old_map { 0x1FD } else { 0x0B }).is_some_and(|option| (1..=3).contains(option))
}

#[derive(Default)]
pub struct Drive {
    pub disc: Option<Floppy>,
    cylinder: u8,
    /// The disc has been changed and the head not moved since: what the drive's own line says.
    changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Nothing,
    /// The motor is coming up to speed, and the command's start waits for it.
    SpinUp,
    /// The steps left to make, and the way.
    Stepping,
    Verify,
    /// A sector's bytes: which sector of the track's, and how many have gone.
    Reading(usize, usize),
    /// A sector written: at 0 the first byte is still being asked for.
    Writing(usize, usize),
    /// A sector looked for and not there.
    Missing,
    /// The address of a sector (read address), its bytes so far.
    Address(usize, usize),
    /// The whole track, written or read, from the index hole to the next.
    WholeTrack(usize),
    Done,
}

pub struct Fdc {
    pub drives: [Drive; 2],
    /// The drive the latch has chosen, the side, and whether it has turned the motor on.
    selected: Option<usize>,
    side: usize,
    motor: bool,
    single_density: bool,
    command: u8,
    status: u8,
    track: u8,
    sector: u8,
    data: u8,
    doing: Doing,
    /// When the next thing happens.
    pub next: u64,
    /// The controller's own idea of the motor: when it lets it stop, if nothing more is asked.
    motor_until: u64,
    outward: bool,
    pub drq: bool,
    pub intrq: bool,
    /// What's gathered for the track being written, or going out of the one being read.
    buffer: Vec<u8>,
    /// Bytes of a track being written that make two: the checks.
    doubled: usize,
    in_reset: bool,
}

impl Default for Fdc {
    fn default() -> Fdc {
        Fdc { drives: Default::default(), selected: None, side: 0, motor: false, single_density: false, command: 0, status: 0, track: 0, sector: 1, data: 0, doing: Doing::Nothing, next: u64::MAX, motor_until: 0, outward: true, drq: false, intrq: false, buffer: Vec::new(), doubled: 0, in_reset: false }
    }
}

impl Fdc {
    /// Puts a disc in a drive, or takes it out; what was in it.
    pub fn insert(&mut self, drive: usize, disc: Option<Floppy>) -> Option<Floppy> {
        self.drives[drive].changed = true;
        std::mem::replace(&mut self.drives[drive].disc, disc)
    }

    /// Latch A: the drives (each chosen by a 0), the side and the motor.
    pub fn latch_a(&mut self, value: u8) {
        self.selected = (0..4).find(|n| value & (1 << n) == 0);
        self.side = usize::from(value & 0x10 == 0);
        self.motor = value & 0x20 == 0;
    }

    /// Latch B: the density, and the controller's reset.
    pub fn latch_b(&mut self, value: u8) {
        self.single_density = value & 2 != 0;
        let reset = value & 8 == 0;
        if reset && !self.in_reset {
            (self.doing, self.next, self.status, self.sector) = (Doing::Nothing, u64::MAX, 0, 1);
            (self.drq, self.intrq) = (false, false);
        }
        self.in_reset = reset;
    }

    fn drive(&mut self) -> Option<&mut Drive> {
        self.drives.get_mut(self.selected?)
    }

    /// Whether the drive chosen is turning with a disc in it.
    pub fn ready(&self) -> bool {
        self.motor && self.disc().is_some()
    }

    fn disc(&self) -> Option<&Floppy> {
        self.drives.get(self.selected?)?.disc.as_ref()
    }

    /// The drive's line that says its disc has been changed since its head last moved.
    pub fn disc_changed(&self) -> bool {
        self.selected.and_then(|n| self.drives.get(n)).is_some_and(|d| d.changed)
    }

    /// Whether either light is on, for the panel.
    pub fn light(&self) -> Option<usize> {
        self.selected.filter(|_| self.motor)
    }

    fn sectors(&self) -> &[Sector] {
        let cylinder = self.selected.and_then(|n| self.drives.get(n)).map_or(0, |d| d.cylinder);
        // A double density disc is only noise in single density.
        self.disc().filter(|_| self.motor && !self.single_density).map_or(&[], |d| d.track(cylinder, self.side))
    }

    /// When a sector's address next comes under the head.
    fn comes_round(&self, index: usize, count: usize, now: u64) -> u64 {
        let at = (FIRST_SECTOR + index as u64 * ((TRACK_BYTES - FIRST_SECTOR) / count.max(1) as u64)) * BYTE_TICKS;
        let turn = now - now % TURN_TICKS + at;
        if turn <= now { turn + TURN_TICKS } else { turn }
    }

    pub fn read(&mut self, register: u32, now: u64) -> u8 {
        match register {
            0 => {
                self.intrq = false;
                let mut status = self.status & !(MOTOR | DATA);
                if self.doing != Doing::Nothing || now < self.motor_until {
                    status |= MOTOR;
                }
                if self.command & 0x80 == 0 || self.command & 0xF0 == 0xD0 {
                    // After a move, the drive's own lines are seen.
                    status &= !LOST;
                    if self.selected.and_then(|n| self.drives.get(n)).is_some_and(|d| d.cylinder == 0) {
                        status |= LOST;
                    }
                    if self.ready() && now % TURN_TICKS < 100 * BYTE_TICKS {
                        status |= DATA;
                    }
                } else if self.drq {
                    status |= DATA;
                }
                status
            }
            1 => self.track,
            2 => self.sector,
            _ => {
                self.drq = false;
                self.data
            }
        }
    }

    pub fn write(&mut self, register: u32, value: u8, now: u64) {
        match register {
            0 => self.start(value, now),
            1 => self.track = value,
            2 => self.sector = value,
            _ => {
                self.data = value;
                self.drq = false;
            }
        }
    }

    fn start(&mut self, command: u8, now: u64) {
        if self.in_reset {
            return;
        }
        self.intrq = false;
        if command & 0xF0 == 0xD0 {
            // Stop whatever it's doing; with any of the bottom bits, and say so.
            if self.doing == Doing::Nothing {
                self.command = command;
                self.status = 0;
            } else {
                self.motor_until = now + 10 * TURN_TICKS;
            }
            self.status &= !BUSY;
            (self.doing, self.next, self.drq) = (Doing::Nothing, u64::MAX, false);
            self.intrq = command & 8 != 0;
            return;
        }
        if self.status & BUSY != 0 {
            return;
        }
        self.command = command;
        self.status = BUSY;
        self.drq = false;
        let spinning = now < self.motor_until;
        self.motor_until = u64::MAX;
        if !spinning && command & 8 == 0 {
            // Six turns to get up to speed, counted by the index hole: with no disc they never come.
            self.doing = Doing::SpinUp;
            self.next = if self.ready() { now + 6 * TURN_TICKS } else { now + TURN_TICKS };
            return;
        }
        self.begin(now);
    }

    /// The command itself, once the motor is up to speed.
    fn begin(&mut self, now: u64) {
        if self.command & 0x80 == 0 {
            self.status |= SPUN_UP;
            match self.command >> 5 {
                0 if self.command & 0x10 == 0 => (self.track, self.data) = (0xFF, 0),
                2 => self.outward = false,
                3 => self.outward = true,
                _ => {}
            }
            self.doing = Doing::Stepping;
            self.next = now + 8;
            return;
        }
        // With E, the head is given time to settle first.
        let now = if self.command & 4 != 0 { now + 15 * MILLISECOND } else { now };
        self.seek_data(now);
    }

    /// Finds where a reading or writing command starts on the track.
    fn seek_data(&mut self, now: u64) {
        let writing = matches!(self.command & 0xF0, 0xA0 | 0xB0 | 0xF0);
        if writing && self.disc().is_some_and(|d| d.protected) {
            self.status |= PROTECTED;
            (self.doing, self.next) = (Doing::Done, now + BYTE_TICKS);
            return;
        }
        match self.command & 0xF0 {
            0xC0 => {
                let count = self.sectors().len();
                match (0..count).min_by_key(|i| self.comes_round(*i, count, now)) {
                    Some(index) => (self.doing, self.next) = (Doing::Address(index, 0), self.comes_round(index, count, now) + 5 * BYTE_TICKS),
                    None => (self.doing, self.next) = (Doing::Missing, now + 5 * TURN_TICKS),
                }
            }
            0xE0 | 0xF0 => {
                self.buffer = if self.command & 0x10 == 0 { raw_track(self.sectors()) } else { Vec::new() };
                self.doubled = 0;
                // Writing asks for its first byte at once, and starts at the index hole.
                self.drq = self.command & 0x10 != 0;
                (self.doing, self.next) = (Doing::WholeTrack(0), now - now % TURN_TICKS + TURN_TICKS);
            }
            _ => {
                let (track, sector) = (self.track, self.sector);
                let sectors = self.sectors();
                let count = sectors.len();
                match sectors.iter().position(|s| s.cylinder == track && s.number == sector) {
                    Some(index) => {
                        let address = self.comes_round(index, count, now);
                        (self.doing, self.next) = if writing { (Doing::Writing(index, 0), address + 12 * BYTE_TICKS) } else { (Doing::Reading(index, 0), address + (TO_DATA + 1) * BYTE_TICKS) };
                    }
                    None => (self.doing, self.next) = (Doing::Missing, now + 5 * TURN_TICKS),
                }
            }
        }
    }

    fn finish(&mut self, now: u64) {
        self.status &= !BUSY;
        self.intrq = true;
        (self.doing, self.next) = (Doing::Nothing, u64::MAX);
        self.motor_until = now + 10 * TURN_TICKS;
    }

    /// A byte for the machine; one it hasn't taken yet is lost.
    fn give(&mut self, byte: u8) {
        if self.drq {
            self.status |= LOST;
        }
        self.data = byte;
        self.drq = true;
    }

    /// The next thing that was due, at the time it was due.
    pub fn run(&mut self, now: u64) {
        let next = now + BYTE_TICKS;
        match self.doing {
            Doing::Nothing => self.next = u64::MAX,
            Doing::SpinUp => {
                if self.ready() {
                    self.begin(now);
                } else {
                    self.next = now + TURN_TICKS;
                }
            }
            Doing::Stepping => self.step(now),
            Doing::Verify => {
                let track = self.track;
                if !self.sectors().iter().any(|s| s.cylinder == track) {
                    self.status |= NOT_FOUND;
                }
                self.finish(now);
            }
            Doing::Missing => {
                self.status |= NOT_FOUND;
                self.finish(now);
            }
            Doing::Reading(index, done) => match self.sectors().get(index) {
                Some(sector) if done < sector.data.len() => {
                    let byte = sector.data[done];
                    self.give(byte);
                    (self.doing, self.next) = (Doing::Reading(index, done + 1), next);
                }
                Some(_) => self.next_sector(now),
                None => (self.doing, self.next) = (Doing::Missing, now + TURN_TICKS),
            },
            Doing::Writing(index, 0) => {
                self.drq = true;
                // It must have its first byte by the time the gap's over.
                (self.doing, self.next) = (Doing::Writing(index, 1), now + (TO_DATA - 12) * BYTE_TICKS);
                self.buffer.clear();
            }
            Doing::Writing(index, _) => {
                let size = self.sectors().get(index).map_or(0, |s| s.data.len());
                if self.drq {
                    self.status |= LOST;
                    if self.buffer.is_empty() {
                        self.finish(now);
                        return;
                    }
                    self.data = 0;
                }
                self.buffer.push(self.data);
                if self.buffer.len() < size {
                    self.drq = true;
                    self.next = next;
                    return;
                }
                self.drq = false;
                let written = std::mem::take(&mut self.buffer);
                let side = self.side;
                if let Some(drive) = self.drive()
                    && let Some(disc) = &mut drive.disc
                    && let Some(sector) = disc.track_mut(drive.cylinder, side).get_mut(index)
                {
                    sector.data = written;
                    disc.changed = true;
                }
                self.next_sector(next);
            }
            Doing::Address(index, done) => {
                let Some(sector) = self.sectors().get(index) else {
                    self.finish(now);
                    return;
                };
                let mut address = vec![sector.cylinder, sector.head, sector.number, sector.size];
                address.extend(crc(&[&[0xA1, 0xA1, 0xA1, 0xFE], &address[..]].concat()).to_be_bytes());
                match address.get(done) {
                    Some(byte) => {
                        self.give(*byte);
                        if done == 0 {
                            self.sector = address[0];
                        }
                        (self.doing, self.next) = (Doing::Address(index, done + 1), next);
                    }
                    None => self.finish(now),
                }
            }
            Doing::WholeTrack(done) if self.command & 0x10 == 0 => match self.buffer.get(done).copied() {
                Some(byte) => {
                    self.give(byte);
                    (self.doing, self.next) = (Doing::WholeTrack(done + 1), next);
                }
                None => self.finish(now),
            },
            Doing::WholeTrack(done) => {
                if self.drq {
                    self.status |= LOST;
                    if done == 0 {
                        self.finish(now);
                        return;
                    }
                    self.data = 0;
                }
                self.buffer.push(self.data);
                // The address's check bytes are two for one written, so the track fills sooner than it's given.
                self.doubled += usize::from(self.data == 0xF7);
                if ((self.buffer.len() + self.doubled) as u64) < TRACK_BYTES {
                    self.drq = true;
                    (self.doing, self.next) = (Doing::WholeTrack(done + 1), next);
                    return;
                }
                let sectors = sectors_in(&std::mem::take(&mut self.buffer));
                let (side, single) = (self.side, self.single_density);
                if let Some(drive) = self.drive()
                    && let Some(disc) = &mut drive.disc
                    && !single
                {
                    *disc.track_mut(drive.cylinder, side) = sectors;
                    disc.changed = true;
                }
                self.finish(now);
            }
            Doing::Done => self.finish(now),
        }
    }

    /// After a sector: the next one, for a command that's for as many as there are, or the end.
    fn next_sector(&mut self, now: u64) {
        if self.command & 0x10 != 0 {
            self.sector = self.sector.wrapping_add(1);
            self.seek_data(now);
        } else {
            (self.doing, self.next) = (Doing::Done, now + 2 * BYTE_TICKS);
        }
    }

    /// One step of a moving command, or its end.
    fn step(&mut self, now: u64) {
        let seeking = self.command >> 5 == 0;
        let restoring = seeking && self.command & 0x10 == 0;
        let cylinder = self.selected.and_then(|n| self.drives.get(n)).map_or(0, |d| d.cylinder);
        if restoring && cylinder == 0 {
            self.track = 0;
            self.stepped(now);
            return;
        }
        if seeking {
            if self.track == self.data {
                // A restore that never finds track 0 gives up after 255 steps.
                if restoring {
                    self.status |= NOT_FOUND;
                }
                self.stepped(now);
                return;
            }
            self.outward = self.data < self.track;
        }
        if seeking || self.command & 0x10 != 0 {
            self.track = if self.outward { self.track.wrapping_sub(1) } else { self.track.wrapping_add(1) };
        }
        let outward = self.outward;
        if let Some(drive) = self.drive() {
            drive.cylinder = if outward { drive.cylinder.saturating_sub(1) } else { (drive.cylinder + 1).min(83) };
            if drive.disc.is_some() {
                drive.changed = false;
            }
        }
        let wait = [6, 12, 2, 3][usize::from(self.command & 3)] * MILLISECOND;
        if seeking {
            self.next = now + wait;
        } else {
            self.stepped(now + wait);
        }
    }

    fn stepped(&mut self, now: u64) {
        (self.doing, self.next) = if self.command & 4 != 0 { (Doing::Verify, now + 15 * MILLISECOND + TURN_TICKS / 5) } else { (Doing::Done, now + BYTE_TICKS) };
    }
}

/// The check on addresses and sectors: CCITT's, from all ones.
fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |crc, byte| (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 }))
}

/// What a track's sectors would be read as whole, gaps and marks and all.
fn raw_track(sectors: &[Sector]) -> Vec<u8> {
    let mut track = vec![0x4E; FIRST_SECTOR as usize - 4];
    let spacing = (TRACK_BYTES - FIRST_SECTOR) as usize / sectors.len().max(1);
    for (i, sector) in sectors.iter().enumerate() {
        track.resize(FIRST_SECTOR as usize - 4 + i * spacing, 0x4E);
        let mut part = |marks: &[u8]| {
            track.extend([0; 12]);
            track.extend(marks);
            track.extend(crc(marks).to_be_bytes());
            track.extend([0x4E; 22]);
        };
        part(&[0xA1, 0xA1, 0xA1, 0xFE, sector.cylinder, sector.head, sector.number, sector.size]);
        part(&[&[0xA1, 0xA1, 0xA1, 0xFB], &sector.data[..]].concat());
    }
    track.resize(TRACK_BYTES as usize, 0x4E);
    track
}

/// The sectors a format lays down, from the bytes written to the track: F5 for the marks, then FE and an address,
/// or FB and a sector, with F7 for the check after each.
fn sectors_in(bytes: &[u8]) -> Vec<Sector> {
    let mut sectors: Vec<Sector> = Vec::new();
    let mut address: Option<[u8; 4]> = None;
    let mut at = 1;
    while at < bytes.len() {
        if bytes[at - 1] != 0xF5 {
            at += 1;
            continue;
        }
        match bytes[at] {
            0xFE if at + 4 < bytes.len() => {
                address = bytes[at + 1..at + 5].try_into().ok();
                at += 5;
            }
            0xF8 | 0xFB => {
                if let Some([cylinder, head, number, size]) = address.take() {
                    let length = 128 << (size & 3);
                    let data: Vec<u8> = bytes.iter().skip(at + 1).take(length).copied().collect();
                    at += data.len();
                    if data.len() == length {
                        sectors.push(Sector { cylinder, head, number, size: size & 3, data });
                    }
                }
                at += 1;
            }
            _ => at += 1,
        }
    }
    sectors
}
