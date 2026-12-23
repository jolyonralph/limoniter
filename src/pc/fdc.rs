//! The NEC µPD765A floppy disk controller as the IBM PC and XT wire it: the digital output register at 3F2h (drive
//! select, the controller's reset, the DMA and interrupt enable, the four motors), the main status register at
//! 3F4h, the data register at 3F5h, DMA channel 2 and IRQ 6; and, on the later boards that have them, the data rate
//! (3F7h written) and the disk change line (3F7h read). Written for Limoniter from NEC's µPD765A data sheet and the
//! IBM PC and XT Technical References; no emulator's code.
//!
//! Drives take raw images (.img, .ima) of 160K, 180K, 320K, 360K, 720K, 1.2M and 1.44M. The timing is the drive's:
//! heads step at the rate Specify sets, each drive seeks on its own, the disk turns at 300 rpm (360 for a 1.2M drive),
//! a sector is found only when its ID passes the head (laid out as IBM's format puts it), bytes come at the data
//! rate (32 µs each at 250 kbit/s) and a byte the DMA doesn't take in time is an overrun. A sector that isn't there is
//! given up after two index holes. On the PC the drive is chosen by the DOR, not the controller's own select lines,
//! and only while its motor bit is on; the controller's ready input is tied high, so a command to a drive that isn't
//! turning waits for ever, as it does on the real machine (the BIOS times it out).
//!
//! Not built: the scan commands (answered as invalid), deleted data marks and other formats than the image's own
//! (a raw image can't hold them).

/// Status register 0's interrupt codes.
const ST0_ABNORMAL: u8 = 0x40;
const ST0_INVALID: u8 = 0x80;
const ST0_SEEK_END: u8 = 0x20;
const ST0_EQUIPMENT: u8 = 0x10;
/// Status register 1.
const ST1_END_OF_CYLINDER: u8 = 0x80;
const ST1_OVERRUN: u8 = 0x10;
const ST1_NO_DATA: u8 = 0x04;
const ST1_NOT_WRITABLE: u8 = 0x02;
const ST1_MISSING_ADDRESS: u8 = 0x01;
/// Status register 2.
const ST2_CONTROL_MARK: u8 = 0x40;
const ST2_WRONG_CYLINDER: u8 = 0x10;
const ST2_BAD_CYLINDER: u8 = 0x02;

/// A disk's shape, from its image's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub cylinders: u8,
    pub heads: u8,
    pub sectors: u8,
    /// The data rate it was written at, kbit/s: 250 for double density, 500 for high.
    pub rate_kbps: u16,
}

impl Geometry {
    /// The shapes PC disks come in, by image size.
    pub fn from_size(bytes: usize) -> Option<Geometry> {
        let g = |cylinders, heads, sectors, rate_kbps| Some(Geometry { cylinders, heads, sectors, rate_kbps });
        match bytes {
            163_840 => g(40, 1, 8, 250),
            184_320 => g(40, 1, 9, 250),
            327_680 => g(40, 2, 8, 250),
            368_640 => g(40, 2, 9, 250),
            737_280 => g(80, 2, 9, 250),
            1_228_800 => g(80, 2, 15, 500),
            1_474_560 => g(80, 2, 18, 500),
            _ => None,
        }
    }

    pub fn bytes(&self) -> usize {
        usize::from(self.cylinders) * usize::from(self.heads) * usize::from(self.sectors) * 512
    }
}

/// A floppy disk: a raw image.
#[derive(Clone, Debug)]
pub struct Disk {
    pub geometry: Geometry,
    pub data: Vec<u8>,
    pub write_protected: bool,
    /// Written to since it was put in.
    pub dirty: bool,
}

impl Disk {
    pub fn from_image(data: Vec<u8>, write_protected: bool) -> Option<Disk> {
        let geometry = Geometry::from_size(data.len())?;
        Some(Disk { geometry, data, write_protected, dirty: false })
    }

    /// A blank (unformatted is not kept by raw images, so zero-filled) disk of a shape.
    pub fn blank(geometry: Geometry) -> Disk {
        Disk { geometry, data: vec![0; geometry.bytes()], write_protected: false, dirty: false }
    }

    fn offset(&self, cylinder: u8, head: u8, sector: u8) -> usize {
        let g = self.geometry;
        ((usize::from(cylinder) * usize::from(g.heads) + usize::from(head)) * usize::from(g.sectors) + usize::from(sector) - 1) * 512
    }

    /// Whether the track under the head holds sectors that the controller can read at `rate`.
    fn readable(&self, cylinder: u8, head: u8, rate_kbps: u16) -> bool {
        cylinder < self.geometry.cylinders && head < self.geometry.heads && rate_kbps == self.geometry.rate_kbps
    }
}

/// What kind of drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    /// 5¼-inch, 40 tracks, double density (the PC's and XT's).
    Dd525,
    /// 5¼-inch, 80 tracks, high density, 360 rpm (the AT's 1.2M).
    Hd525,
    /// 3½-inch, 80 tracks, 720K.
    Dd35,
    /// 3½-inch, 80 tracks, 1.44M.
    Hd35,
}

impl DriveKind {
    pub fn tracks(self) -> u8 {
        if self == DriveKind::Dd525 { 40 } else { 80 }
    }
    fn revolution_us(self) -> f64 {
        if self == DriveKind::Hd525 { 1e6 / 6.0 } else { 200_000.0 }
    }
    /// The drive a disk of this shape belongs in.
    pub fn for_geometry(g: Geometry) -> DriveKind {
        match (g.cylinders, g.rate_kbps, g.sectors) {
            (40, _, _) => DriveKind::Dd525,
            (_, 500, 15) => DriveKind::Hd525,
            (_, 500, _) => DriveKind::Hd35,
            _ => DriveKind::Dd35,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub kind: DriveKind,
    pub disk: Option<Disk>,
    /// Where the head is.
    pub cylinder: u8,
    /// Time since the index hole last passed, µs.
    angle_us: f64,
    /// The disk change line (set when a disk is taken out, cleared by a step with a disk in).
    pub changed: bool,
    /// A seek in progress: the cylinder it's going to, steps left and the time to the next step.
    seek: Option<Seek>,
}

#[derive(Clone, Copy, Debug)]
struct Seek {
    target: u8,
    steps_left: u32,
    next_step_us: f64,
    recalibrate: bool,
    /// Which way the controller steps, from its own idea of where the head is, not the head's real place.
    outwards: bool,
    /// The controller's drive number the seek was asked for, for its interrupt.
    unit: u8,
    head: u8,
}

impl Drive {
    pub fn new(kind: DriveKind) -> Drive {
        Drive { kind, disk: None, cylinder: 0, angle_us: 0.0, changed: true, seek: None }
    }

    fn step(&mut self, outwards: bool) {
        if outwards {
            self.cylinder = self.cylinder.saturating_sub(1);
        } else if self.cylinder + 1 < self.kind.tracks() + 3 {
            // Drives can usually step a few tracks past their last.
            self.cylinder += 1;
        }
        if self.disk.is_some() {
            self.changed = false;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Read,
    ReadDeleted,
    ReadTrack,
    Write,
    WriteDeleted,
    ReadId,
    Format,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Waiting for the sector's ID to come round (or the index hole, for Read Track and Format).
    Searching,
    /// Moving the sector's bytes.
    Bytes,
    /// The rest of the sector passing after TC.
    Tail,
    /// Format: waiting for the next sector's place, and taking its four ID bytes.
    FormatIds,
}

#[derive(Clone, Debug)]
struct Transfer {
    op: Op,
    unit: u8,
    head: u8,
    c: u8,
    h: u8,
    r: u8,
    n: u8,
    eot: u8,
    multi_track: bool,
    skip: bool,
    stage: Stage,
    wait_us: f64,
    buf: Vec<u8>,
    pos: usize,
    /// A byte is ready for the DMA (reads) or wanted from it (writes) and hasn't been taken or given.
    waiting_byte: bool,
    /// The head has reached the data field and the first byte has been offered.
    started: bool,
    tc: bool,
    st0: u8,
    st1: u8,
    st2: u8,
    /// Read Track: sectors read so far. Format: sectors done and the fill byte.
    count: u8,
    fill: u8,
}

/// The controller and its four drives.
#[derive(Clone, Debug)]
pub struct Fdc {
    pub drives: [Drive; 4],
    pub dor: u8,
    /// The data rate, kbit/s.
    pub rate_kbps: u16,
    /// The board has the later data rate and disk change register at 3F7h (the PC and XT don't).
    pub has_rate_register: bool,
    command: Vec<u8>,
    result: Vec<u8>,
    result_pos: usize,
    transfer: Option<Transfer>,
    /// The controller's idea of where each drive's head is (PCN).
    pcn: [u8; 4],
    /// Seeks and resets ended and not yet sensed: ST0 and PCN.
    interrupts: Vec<(u8, u8)>,
    interrupt: bool,
    /// Specify: step rate, head unload, head load times, and no-DMA mode.
    pub step_ms: f64,
    pub non_dma: bool,
    /// The byte register for non-DMA transfers and the DMA's.
    data: u8,
    /// Held in reset by the DOR.
    in_reset: bool,
}

impl Fdc {
    pub fn new(has_rate_register: bool) -> Fdc {
        Fdc {
            drives: [Drive::new(DriveKind::Dd525), Drive::new(DriveKind::Dd525), Drive::new(DriveKind::Dd525), Drive::new(DriveKind::Dd525)],
            dor: 0,
            rate_kbps: 250,
            has_rate_register,
            command: Vec::new(),
            result: Vec::new(),
            result_pos: 0,
            transfer: None,
            pcn: [0; 4],
            interrupts: Vec::new(),
            interrupt: false,
            step_ms: 8.0,
            non_dma: false,
            data: 0,
            in_reset: true,
        }
    }

    /// Put a disk in a drive, taking out (and giving back) the one there.
    pub fn insert(&mut self, drive: usize, disk: Disk) -> Option<Disk> {
        let old = self.drives[drive].disk.replace(disk);
        self.drives[drive].changed = true;
        old
    }

    pub fn eject(&mut self, drive: usize) -> Option<Disk> {
        self.drives[drive].changed = true;
        self.drives[drive].disk.take()
    }

    /// The drive the DOR selects, if its motor is on (the PC's drives are selected only then).
    fn selected(&self) -> Option<usize> {
        let d = usize::from(self.dor & 3);
        (self.dor & (0x10 << d) != 0).then_some(d)
    }

    fn motor_on(&self, drive: usize) -> bool {
        self.dor & (0x10 << drive) != 0
    }

    /// IRQ 6, through the DOR's enable.
    pub fn irq(&self) -> bool {
        self.interrupt && self.dor & 0x08 != 0
    }

    /// DREQ 2, through the DOR's enable.
    pub fn dreq(&self) -> bool {
        !self.non_dma && self.dor & 0x08 != 0 && self.transfer.as_ref().is_some_and(|t| t.waiting_byte && t.stage != Stage::Tail)
    }

    fn reading(&self) -> bool {
        self.transfer.as_ref().is_some_and(|t| matches!(t.op, Op::Read | Op::ReadDeleted | Op::ReadTrack))
    }

    /// The DMA takes a byte (a disk read).
    pub fn dma_read(&mut self) -> u8 {
        if let Some(t) = self.transfer.as_mut() {
            t.waiting_byte = false;
        }
        self.data
    }

    /// The DMA gives a byte (a write, or Format's IDs).
    pub fn dma_write(&mut self, value: u8) {
        self.give_byte(value);
    }

    fn give_byte(&mut self, value: u8) {
        if let Some(t) = self.transfer.as_mut()
            && t.waiting_byte
        {
            t.waiting_byte = false;
            if t.pos < t.buf.len() {
                t.buf[t.pos] = value;
            }
        }
    }

    /// The DMA's terminal count, with the last byte.
    pub fn terminal_count(&mut self) {
        if let Some(t) = self.transfer.as_mut() {
            t.tc = true;
        }
    }

    pub fn read(&mut self, port: u16) -> u8 {
        match port & 7 {
            4 => self.status(),
            5 => self.read_data(),
            7 if self.has_rate_register => {
                let changed = self.selected().is_some_and(|d| self.drives[d].changed);
                u8::from(changed) << 7 | 0x7F
            }
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        match port & 7 {
            2 => self.write_dor(value),
            5 => self.write_data(value),
            7 if self.has_rate_register => {
                self.rate_kbps = [500, 300, 250, 1000][usize::from(value & 3)];
            }
            _ => {}
        }
    }

    fn write_dor(&mut self, value: u8) {
        let was_reset = self.dor & 0x04 == 0;
        self.dor = value;
        if value & 0x04 == 0 {
            self.in_reset = true;
            self.transfer = None;
            self.command.clear();
            self.result.clear();
            self.interrupts.clear();
            self.interrupt = false;
            self.non_dma = false;
            for d in self.drives.iter_mut() {
                d.seek = None;
            }
        } else if was_reset {
            // Out of reset: the controller polls the drives and reports each "ready changed".
            self.in_reset = false;
            self.pcn = [0; 4];
            self.interrupts = (0..4).map(|d| (0xC0 | d, 0)).collect();
            self.interrupt = true;
        }
    }

    /// The main status register.
    fn status(&self) -> u8 {
        let mut s = 0;
        for (i, d) in self.drives.iter().enumerate() {
            if d.seek.is_some() {
                s |= 1 << i;
            }
        }
        if self.in_reset {
            return s;
        }
        if self.result_pos < self.result.len() {
            return s | 0x80 | 0x40 | 0x10;
        }
        if let Some(t) = &self.transfer {
            s |= 0x10;
            if self.non_dma && t.stage == Stage::Bytes {
                s |= 0x20;
                if t.waiting_byte {
                    s |= 0x80;
                    if self.reading() {
                        s |= 0x40;
                    }
                }
            }
            return s;
        }
        if !self.command.is_empty() {
            s |= 0x10;
        }
        s | 0x80
    }

    fn read_data(&mut self) -> u8 {
        if self.result_pos < self.result.len() {
            let v = self.result[self.result_pos];
            self.result_pos += 1;
            // The first byte of a transfer's result clears its interrupt (a seek's is cleared by Sense Interrupt).
            if self.result_pos == 1 {
                self.interrupt = !self.interrupts.is_empty();
            }
            if self.result_pos == self.result.len() {
                self.result.clear();
                self.result_pos = 0;
            }
            return v;
        }
        if self.non_dma && self.reading() {
            self.interrupt = false;
            return self.dma_read();
        }
        self.data
    }

    fn write_data(&mut self, value: u8) {
        if self.in_reset || self.result_pos < self.result.len() {
            return;
        }
        if self.transfer.is_some() {
            if self.non_dma && !self.reading() {
                self.interrupt = false;
                self.give_byte(value);
            }
            return;
        }
        self.command.push(value);
        let wanted = match value_opcode(self.command[0]) {
            0x02 | 0x05 | 0x06 | 0x09 | 0x0C => 9,
            0x03 => 3,
            0x04 | 0x07 | 0x0A => 2,
            0x0D => 6,
            0x0F => 3,
            _ => 1,
        };
        if self.command.len() >= wanted {
            let command = std::mem::take(&mut self.command);
            self.execute(&command);
        }
    }

    fn set_result(&mut self, bytes: &[u8]) {
        self.result = bytes.to_vec();
        self.result_pos = 0;
    }

    fn execute(&mut self, c: &[u8]) {
        let op = value_opcode(c[0]);
        let unit = c.get(1).map_or(0, |v| v & 3);
        let head = c.get(1).map_or(0, |v| (v >> 2) & 1);
        match op {
            0x03 => {
                self.step_ms = f64::from(16 - (c[1] >> 4));
                self.non_dma = c[2] & 1 != 0;
            }
            0x04 => {
                let d = self.selected();
                let drive = d.map(|d| &self.drives[d]);
                let wp = drive.and_then(|d| d.disk.as_ref()).is_some_and(|k| k.write_protected);
                let t0 = drive.is_some_and(|d| d.cylinder == 0);
                let st3 = u8::from(wp) << 6 | 0x20 | u8::from(t0) << 4 | 0x08 | head << 2 | unit;
                self.set_result(&[st3]);
            }
            0x07 | 0x0F => {
                let recalibrate = op == 0x07;
                let target = if recalibrate { 0 } else { c[2] };
                let Some(d) = self.selected() else {
                    // No drive turning: the step pulses go nowhere and the seek never ends.
                    return;
                };
                let steps = if recalibrate { 77 } else { u32::from(target.abs_diff(self.pcn[usize::from(unit)])) };
                let outwards = recalibrate || target < self.pcn[usize::from(unit)];
                self.drives[d].seek = Some(Seek { target, steps_left: steps, next_step_us: 0.0, recalibrate, outwards, unit, head });
                if !recalibrate {
                    self.pcn[usize::from(unit)] = target;
                }
                if steps == 0 {
                    self.finish_seek(d);
                }
            }
            0x08 => {
                if self.interrupts.is_empty() {
                    self.set_result(&[ST0_INVALID]);
                } else {
                    let (st0, pcn) = self.interrupts.remove(0);
                    self.set_result(&[st0, pcn]);
                }
                self.interrupt = !self.interrupts.is_empty();
            }
            0x02 | 0x05 | 0x06 | 0x09 | 0x0A | 0x0C | 0x0D => {
                let op = match op {
                    0x02 => Op::ReadTrack,
                    0x05 => Op::Write,
                    0x06 => Op::Read,
                    0x09 => Op::WriteDeleted,
                    0x0A => Op::ReadId,
                    0x0C => Op::ReadDeleted,
                    _ => Op::Format,
                };
                let mut t = Transfer {
                    op,
                    unit,
                    head,
                    c: 0,
                    h: 0,
                    r: 0,
                    n: 0,
                    eot: 0,
                    multi_track: c[0] & 0x80 != 0,
                    skip: c[0] & 0x20 != 0,
                    stage: Stage::Searching,
                    wait_us: 0.0,
                    buf: Vec::new(),
                    pos: 0,
                    waiting_byte: false,
                    started: false,
                    tc: false,
                    st0: head << 2 | unit,
                    st1: 0,
                    st2: 0,
                    count: 0,
                    fill: 0,
                };
                if op == Op::Format {
                    t.n = c[2];
                    t.eot = c[3];
                    t.fill = c[5];
                } else if op != Op::ReadId {
                    t.c = c[2];
                    t.h = c[3];
                    t.r = c[4];
                    t.n = c[5];
                    t.eot = c[6];
                }
                self.interrupt = false;
                self.transfer = Some(t);
                self.start_search();
            }
            _ => self.set_result(&[ST0_INVALID]),
        }
    }

    fn finish_seek(&mut self, d: usize) {
        let Some(seek) = self.drives[d].seek.take() else { return };
        let mut st0 = ST0_SEEK_END | seek.head << 2 | seek.unit;
        if seek.recalibrate {
            if self.drives[d].cylinder == 0 {
                self.pcn[usize::from(seek.unit)] = 0;
            } else {
                // 77 steps weren't enough (an 80-track drive far out): equipment check, as the real chip does.
                st0 |= ST0_ABNORMAL | ST0_EQUIPMENT;
                self.pcn[usize::from(seek.unit)] = 0;
            }
        }
        self.interrupts.push((st0, self.pcn[usize::from(seek.unit)]));
        self.interrupt = true;
    }

    fn byte_us(&self) -> f64 {
        8000.0 / f64::from(self.rate_kbps)
    }

    /// The sector layout of the track under the head, as times after the index hole: where each ID starts, where its
    /// data starts, in µs at the disk's own rate.
    fn layout(drive: &Drive) -> Option<(Geometry, f64, f64, f64)> {
        let disk = drive.disk.as_ref()?;
        let g = disk.geometry;
        let byte_us = 8000.0 / f64::from(g.rate_kbps);
        let track_bytes = drive.kind.revolution_us() / byte_us;
        let per_sector_min = 574.0;
        let room = (track_bytes - 146.0) / f64::from(g.sectors) - per_sector_min;
        let gap3 = (room - 20.0).clamp(10.0, 84.0);
        Some((g, byte_us, 146.0 * byte_us, (per_sector_min + gap3) * byte_us))
    }

    /// The time from now until the angle `at` (µs after the index) comes round.
    fn until(drive: &Drive, at: f64) -> f64 {
        let rev = drive.kind.revolution_us();
        let mut t = at - drive.angle_us;
        while t <= 0.0 {
            t += rev;
        }
        t
    }

    /// Start looking for the next sector (or the index hole) for the transfer.
    fn start_search(&mut self) {
        let Some(d) = self.selected() else {
            // Nothing selected: the controller waits for an index hole that never comes.
            if let Some(t) = self.transfer.as_mut() {
                t.stage = Stage::Searching;
                t.wait_us = f64::INFINITY;
            }
            return;
        };
        let rate = self.rate_kbps;
        let drive = &self.drives[d];
        let t = self.transfer.as_mut().unwrap();
        t.stage = Stage::Searching;
        let rev = drive.kind.revolution_us();
        let give_up = Self::until(drive, 0.0) + rev;
        let Some((g, _, first, spacing)) = Self::layout(drive) else {
            t.wait_us = give_up;
            return;
        };
        let disk = drive.disk.as_ref().unwrap();
        let readable = disk.readable(drive.cylinder, t.head, rate);
        if matches!(t.op, Op::ReadTrack | Op::Format) {
            t.wait_us = Self::until(drive, 0.0);
            if !readable && t.op == Op::ReadTrack {
                t.wait_us = give_up;
            }
            return;
        }
        if !readable {
            t.wait_us = give_up;
            return;
        }
        if t.op == Op::ReadId {
            // The next ID to pass.
            let mut best = f64::INFINITY;
            for i in 0..g.sectors {
                best = best.min(Self::until(drive, first + spacing * f64::from(i)));
            }
            t.wait_us = best;
            return;
        }
        // The IDs on a raw image's track are (cylinder, head, 1..=sectors, 2).
        let matches = t.c == drive.cylinder && t.h == t.head && t.r >= 1 && t.r <= g.sectors && t.n == 2;
        t.wait_us = if matches { Self::until(drive, first + spacing * f64::from(t.r - 1)) } else { give_up };
    }

    /// Moves the controller and its drives on by `us` microseconds.
    pub fn advance(&mut self, mut us: f64) {
        while us > 0.0 {
            let mut step = us;
            for d in &self.drives {
                if let Some(s) = d.seek {
                    step = step.min(s.next_step_us.max(0.0));
                }
            }
            if let Some(t) = &self.transfer {
                step = step.min(t.wait_us.max(0.0));
            }
            // A zero-length step happens when something is due now.
            for (i, d) in self.drives.iter_mut().enumerate() {
                if self.dor & (0x10 << i) != 0 {
                    let rev = d.kind.revolution_us();
                    d.angle_us = (d.angle_us + step) % rev;
                }
            }
            us -= step;
            for i in 0..4 {
                if let Some(s) = self.drives[i].seek.as_mut() {
                    s.next_step_us -= step;
                    if s.next_step_us <= 1e-9 {
                        self.seek_step(i);
                    }
                }
            }
            let due = match self.transfer.as_mut() {
                Some(t) => {
                    t.wait_us -= step;
                    t.wait_us <= 1e-9
                }
                None => false,
            };
            if due {
                self.transfer_event();
            }
            if step == 0.0 && !due && !self.drives.iter().any(|d| d.seek.is_some_and(|s| s.next_step_us <= 1e-9)) {
                break;
            }
        }
    }

    fn seek_step(&mut self, i: usize) {
        let Some(mut s) = self.drives[i].seek else { return };
        let done = if s.recalibrate { self.drives[i].cylinder == 0 || s.steps_left == 0 } else { s.steps_left == 0 };
        if done {
            self.finish_seek(i);
            return;
        }
        self.drives[i].step(s.outwards);
        s.steps_left -= 1;
        s.next_step_us = self.step_ms * 1000.0;
        self.drives[i].seek = Some(s);
    }

    fn end_transfer(&mut self) {
        let Some(mut t) = self.transfer.take() else { return };
        // ST0's head bit is the head at the end.
        t.st0 = (t.st0 & !0x04) | t.head << 2;
        self.set_result(&[t.st0, t.st1, t.st2, t.c, t.h, t.r, t.n]);
        self.interrupt = true;
    }

    fn fail(&mut self, st1: u8, st2: u8) {
        if let Some(t) = self.transfer.as_mut() {
            t.st0 |= ST0_ABNORMAL;
            t.st1 |= st1;
            t.st2 |= st2;
        }
        self.end_transfer();
    }

    /// The next sector's C, H and R after the one just done, as the data sheet's table gives them.
    fn advance_chr(t: &mut Transfer) -> bool {
        if t.r != t.eot {
            t.r += 1;
            return false;
        }
        t.r = 1;
        if t.multi_track && t.h & 1 == 0 {
            t.h ^= 1;
            t.head = 1;
            false
        } else {
            if t.multi_track {
                t.h ^= 1;
                t.head = 0;
            }
            t.c = t.c.wrapping_add(1);
            true
        }
    }

    fn transfer_event(&mut self) {
        let byte_us = self.byte_us();
        let selected = self.selected();
        let Some(mut t) = self.transfer.take() else { return };
        let Some(d) = selected else {
            t.wait_us = f64::INFINITY;
            self.transfer = Some(t);
            return;
        };
        match t.stage {
            Stage::Searching => {
                let rate = self.rate_kbps;
                let drive = &self.drives[d];
                let cylinder = drive.cylinder;
                let readable = drive.disk.as_ref().is_some_and(|k| k.readable(cylinder, t.head, rate));
                let matches = |t: &Transfer, g: &Geometry| t.c == cylinder && t.h == t.head && t.r >= 1 && t.r <= g.sectors && t.n == 2;
                let geometry = drive.disk.as_ref().map(|k| k.geometry);
                match (t.op, geometry) {
                    _ if !readable && t.op != Op::Format => {
                        self.transfer = Some(t);
                        self.fail(ST1_MISSING_ADDRESS, 0);
                    }
                    (Op::ReadId, Some(g)) => {
                        // The ID that just passed.
                        let (_, _, first, spacing) = Self::layout(drive).unwrap();
                        let angle = drive.angle_us;
                        let i = (((angle - first) / spacing).round().max(0.0) as u8).min(g.sectors - 1);
                        t.c = cylinder;
                        t.h = t.head;
                        t.r = i + 1;
                        t.n = 2;
                        self.transfer = Some(t);
                        self.end_transfer();
                    }
                    (Op::Format, Some(_)) | (Op::Format, None) => {
                        let protected = drive.disk.as_ref().is_none_or(|k| k.write_protected);
                        if protected {
                            self.transfer = Some(t);
                            self.fail(ST1_NOT_WRITABLE, 0);
                            return;
                        }
                        t.stage = Stage::FormatIds;
                        t.buf = vec![0; 4];
                        t.pos = 0;
                        t.waiting_byte = true;
                        t.wait_us = byte_us;
                        self.transfer = Some(t);
                        self.interrupt_for_byte();
                    }
                    (Op::ReadTrack, Some(g)) => {
                        // Sector by sector from the index, whatever their IDs say.
                        t.count += 1;
                        let sector = t.count;
                        if sector > g.sectors {
                            self.transfer = Some(t);
                            self.fail(ST1_END_OF_CYLINDER, 0);
                            return;
                        }
                        let disk = drive.disk.as_ref().unwrap();
                        let at = disk.offset(cylinder, t.head, sector);
                        t.buf = disk.data[at..at + 512].to_vec();
                        if sector != t.r {
                            t.st1 |= ST1_NO_DATA;
                        }
                        self.begin_bytes(t, byte_us);
                    }
                    (_, Some(g)) => {
                        if !matches(&t, &g) {
                            let st2 = if t.c != cylinder { if t.c == 0xFF { ST2_BAD_CYLINDER } else { ST2_WRONG_CYLINDER } } else { 0 };
                            self.transfer = Some(t);
                            self.fail(ST1_NO_DATA, st2);
                            return;
                        }
                        let disk = drive.disk.as_ref().unwrap();
                        if matches!(t.op, Op::Write | Op::WriteDeleted) && disk.write_protected {
                            self.transfer = Some(t);
                            self.fail(ST1_NOT_WRITABLE, 0);
                            return;
                        }
                        if t.op == Op::ReadDeleted {
                            // A raw image's sectors all have ordinary data marks.
                            t.st2 |= ST2_CONTROL_MARK;
                            if t.skip {
                                let last = Self::advance_chr(&mut t);
                                self.transfer = Some(t);
                                if last {
                                    self.fail(ST1_END_OF_CYLINDER, 0);
                                } else {
                                    self.start_search();
                                }
                                return;
                            }
                        }
                        let at = disk.offset(cylinder, t.head, t.r);
                        t.buf = if matches!(t.op, Op::Write | Op::WriteDeleted) { vec![0; 512] } else { disk.data[at..at + 512].to_vec() };
                        self.begin_bytes(t, byte_us);
                    }
                    (_, None) => {
                        self.transfer = Some(t);
                        self.fail(ST1_MISSING_ADDRESS, 0);
                    }
                }
            }
            Stage::Bytes => {
                if !t.started {
                    t.started = true;
                    if self.reading_op(t.op) {
                        self.data = t.buf[0];
                    }
                    t.waiting_byte = true;
                    t.wait_us = byte_us;
                    self.transfer = Some(t);
                    self.interrupt_for_byte();
                    return;
                }
                if t.waiting_byte {
                    // The DMA (or the program) didn't keep up.
                    t.waiting_byte = false;
                    self.transfer = Some(t);
                    self.fail(ST1_OVERRUN, 0);
                    return;
                }
                t.pos += 1;
                if t.tc && t.pos < t.buf.len() {
                    // The rest of the sector passes (its CRC is checked) before the result.
                    let left = t.buf.len() - t.pos;
                    t.stage = Stage::Tail;
                    t.wait_us = (left as f64 + 2.0) * byte_us;
                    if matches!(t.op, Op::Write | Op::WriteDeleted) {
                        // What wasn't given is written as zeros, as the controller fills.
                        self.commit_sector(d, &t);
                    }
                    self.transfer = Some(t);
                    return;
                }
                if t.pos >= t.buf.len() {
                    if matches!(t.op, Op::Write | Op::WriteDeleted) {
                        self.commit_sector(d, &t);
                    }
                    self.transfer = Some(t);
                    self.sector_done();
                    return;
                }
                if !self.reading_op(t.op) {
                    // Next byte wanted.
                } else {
                    self.data = t.buf[t.pos];
                }
                t.waiting_byte = true;
                t.wait_us = byte_us;
                self.transfer = Some(t);
                self.interrupt_for_byte();
            }
            Stage::Tail => {
                self.transfer = Some(t);
                self.sector_done();
            }
            Stage::FormatIds => {
                if t.waiting_byte {
                    self.transfer = Some(t);
                    self.fail(ST1_OVERRUN, 0);
                    return;
                }
                t.pos += 1;
                if t.pos < 4 {
                    t.waiting_byte = true;
                    t.wait_us = byte_us;
                    self.transfer = Some(t);
                    self.interrupt_for_byte();
                    return;
                }
                // One sector's ID is in: write its data as the fill byte if it's one a raw image can hold.
                let (c, h, r, n) = (t.buf[0], t.buf[1], t.buf[2], t.buf[3]);
                let drive = &mut self.drives[d];
                let cylinder = drive.cylinder;
                if let Some(disk) = drive.disk.as_mut() {
                    let g = disk.geometry;
                    if c == cylinder && cylinder < g.cylinders && t.head < g.heads && h == t.head && r >= 1 && r <= g.sectors && n == 2 && t.n == 2 {
                        let at = disk.offset(cylinder, t.head, r);
                        disk.data[at..at + 512].fill(t.fill);
                        disk.dirty = true;
                    }
                }
                t.count += 1;
                t.c = c;
                t.h = h;
                t.r = r;
                t.n = n;
                if t.count >= t.eot || t.tc {
                    // The rest of the track is gap; the result comes at the index hole.
                    t.stage = Stage::Tail;
                    t.wait_us = Self::until(&self.drives[d], 0.0);
                    t.pos = 0;
                    t.buf.clear();
                    self.transfer = Some(t);
                    return;
                }
                let (_, _, first, spacing) = Self::layout(&self.drives[d]).unwrap_or((Geometry::from_size(368_640).unwrap(), byte_us, 146.0 * byte_us, 654.0 * byte_us));
                t.buf = vec![0; 4];
                t.pos = 0;
                t.waiting_byte = true;
                t.wait_us = Self::until(&self.drives[d], first + spacing * f64::from(t.count)).min(spacing);
                self.transfer = Some(t);
            }
        }
    }

    fn reading_op(&self, op: Op) -> bool {
        matches!(op, Op::Read | Op::ReadDeleted | Op::ReadTrack)
    }

    /// In non-DMA mode each byte interrupts.
    fn interrupt_for_byte(&mut self) {
        if self.non_dma {
            self.interrupt = true;
        }
    }

    fn begin_bytes(&mut self, mut t: Transfer, byte_us: f64) {
        // From the ID to the first data byte: the ID's CRC, gap 2, the sync bytes and the data mark.
        t.stage = Stage::Bytes;
        t.pos = 0;
        t.started = false;
        t.waiting_byte = false;
        t.wait_us = 44.0 * byte_us;
        self.transfer = Some(t);
    }

    fn commit_sector(&mut self, d: usize, t: &Transfer) {
        let drive = &mut self.drives[d];
        let cylinder = drive.cylinder;
        if let Some(disk) = drive.disk.as_mut() {
            let at = disk.offset(cylinder, t.head, t.r);
            disk.data[at..at + 512].copy_from_slice(&t.buf);
            disk.dirty = true;
        }
    }

    /// A sector is finished: end on TC, or go on to the next.
    fn sector_done(&mut self) {
        let Some(t) = self.transfer.as_mut() else { return };
        if t.op == Op::Format {
            self.end_transfer();
            return;
        }
        let tc = t.tc;
        let control_mark = t.op == Op::ReadDeleted && t.st2 & ST2_CONTROL_MARK != 0;
        let last = Self::advance_chr(t);
        if tc || control_mark {
            self.end_transfer();
            return;
        }
        if t.op == Op::ReadTrack {
            if t.count >= t.eot {
                self.fail(ST1_END_OF_CYLINDER, 0);
            } else {
                // The next sector's ID, in the order they pass.
                t.stage = Stage::Searching;
                let count = t.count;
                let wait = self.selected().and_then(|d| {
                    let drive = &self.drives[d];
                    Self::layout(drive).map(|(_, _, first, spacing)| Self::until(drive, first + spacing * f64::from(count)))
                });
                if let Some(t) = self.transfer.as_mut() {
                    t.wait_us = wait.unwrap_or(0.0);
                }
            }
            return;
        }
        if last {
            // Past the last sector without TC: "end of cylinder", which is how a non-DMA read ends.
            self.fail(ST1_END_OF_CYLINDER, 0);
            return;
        }
        self.start_search();
    }
}

/// The command's number, without the MT, MFM and SK bits.
fn value_opcode(first: u8) -> u8 {
    first & 0x1F
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 360K image whose every sector starts with its own C, H, R.
    fn test_disk() -> Disk {
        let g = Geometry::from_size(368_640).unwrap();
        let mut disk = Disk::blank(g);
        for c in 0..40u8 {
            for h in 0..2u8 {
                for r in 1..=9u8 {
                    let at = disk.offset(c, h, r);
                    disk.data[at] = c;
                    disk.data[at + 1] = h;
                    disk.data[at + 2] = r;
                    disk.data[at + 511] = 0xA5;
                }
            }
        }
        disk
    }

    fn command(fdc: &mut Fdc, bytes: &[u8]) {
        for b in bytes {
            assert_eq!(fdc.read(0x3F4) & 0xC0, 0x80, "ready for a command byte");
            fdc.write(0x3F5, *b);
        }
    }

    fn results(fdc: &mut Fdc) -> Vec<u8> {
        let mut out = Vec::new();
        while fdc.read(0x3F4) & 0xC0 == 0xC0 {
            out.push(fdc.read(0x3F5));
        }
        out
    }

    /// Reset and specify as the BIOS does, drive 0's motor on.
    fn ready_fdc() -> Fdc {
        let mut fdc = Fdc::new(false);
        fdc.insert(0, test_disk());
        fdc.write(0x3F2, 0x00);
        fdc.write(0x3F2, 0x1C);
        assert!(fdc.irq());
        for d in 0..4 {
            command(&mut fdc, &[0x08]);
            assert_eq!(results(&mut fdc), [0xC0 | d, 0]);
        }
        assert!(!fdc.irq());
        command(&mut fdc, &[0x03, 0xCF, 0x02]);
        fdc
    }

    /// Runs the FDC with DMA serving it, gathering what it reads, until it interrupts; `limit` bytes before TC.
    fn run_dma(fdc: &mut Fdc, limit: usize, give: Option<&[u8]>) -> (Vec<u8>, f64) {
        let mut got = Vec::new();
        let mut t = 0.0;
        let mut given = 0;
        while !fdc.irq() {
            fdc.advance(4.0);
            t += 4.0;
            if fdc.dreq() {
                match give {
                    Some(bytes) => {
                        fdc.dma_write(bytes[given % bytes.len()]);
                        given += 1;
                        if given == limit {
                            fdc.terminal_count();
                        }
                    }
                    None => {
                        got.push(fdc.dma_read());
                        if got.len() == limit {
                            fdc.terminal_count();
                        }
                    }
                }
            }
            assert!(t < 5e6, "no interrupt");
        }
        (got, t)
    }

    #[test]
    fn seek_then_read_two_sectors_by_dma() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0x0F, 0x00, 5]);
        assert_eq!(fdc.read(0x3F4) & 1, 1, "drive 0 seeking");
        let mut t = 0.0;
        while !fdc.irq() {
            fdc.advance(100.0);
            t += 100.0;
        }
        // Five steps at 4 ms (Specify CFh): about 20 ms.
        assert!((19_000.0..=21_000.0).contains(&t), "{t}");
        command(&mut fdc, &[0x08]);
        assert_eq!(results(&mut fdc), [0x20, 5]);
        assert_eq!(fdc.drives[0].cylinder, 5);
        command(&mut fdc, &[0xE6, 0x04, 5, 1, 3, 2, 9, 0x2A, 0xFF]);
        assert_eq!(fdc.read(0x3F4) & 0x90, 0x10, "busy in execution");
        let (data, time) = run_dma(&mut fdc, 1024, None);
        assert_eq!(&data[..3], &[5, 1, 3]);
        assert_eq!(&data[512..515], &[5, 1, 4]);
        assert_eq!(data[1023], 0xA5);
        assert!(time < 250_000.0, "found within a turn: {time}");
        // Normal end, the next sector's R.
        assert_eq!(results(&mut fdc), [0x04, 0, 0, 5, 1, 5, 2]);
        assert!(!fdc.irq());
    }

    #[test]
    fn multi_track_wraps_to_head_1_and_end_of_cylinder() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0xE6, 0x00, 0, 0, 9, 2, 9, 0x2A, 0xFF]);
        let (data, _) = run_dma(&mut fdc, 1024, None);
        assert_eq!(&data[..3], &[0, 0, 9]);
        assert_eq!(&data[512..515], &[0, 1, 1]);
        assert_eq!(results(&mut fdc), [0x04, 0, 0, 0, 1, 2, 2]);
        // Without TC and without MT it runs off the end of the track.
        command(&mut fdc, &[0x46, 0x00, 0, 0, 8, 2, 9, 0x2A, 0xFF]);
        let (data, _) = run_dma(&mut fdc, usize::MAX, None);
        assert_eq!(data.len(), 1024);
        assert_eq!(results(&mut fdc), [0x40, 0x80, 0, 1, 0, 1, 2]);
    }

    #[test]
    fn rotation_sets_the_time_to_a_sector() {
        let mut fdc = ready_fdc();
        // Read sector 1 and then sector 1 again: the second waits almost a whole turn.
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 9, 0x2A, 0xFF]);
        run_dma(&mut fdc, 512, None);
        results(&mut fdc);
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 9, 0x2A, 0xFF]);
        let (_, t) = run_dma(&mut fdc, 512, None);
        assert!((175_000.0..=215_000.0).contains(&t), "{t}");
        results(&mut fdc);
        // Sector 2 follows straight after 1.
        command(&mut fdc, &[0x46, 0x00, 0, 0, 2, 2, 9, 0x2A, 0xFF]);
        let (_, t) = run_dma(&mut fdc, 512, None);
        assert!(t < 25_000.0, "{t}");
        results(&mut fdc);
    }

    #[test]
    fn missing_sector_overrun_and_wrong_cylinder() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0x46, 0x00, 0, 0, 12, 2, 12, 0x2A, 0xFF]);
        let (_, t) = run_dma(&mut fdc, 512, None);
        assert!(t > 200_000.0, "two index holes: {t}");
        assert_eq!(&results(&mut fdc)[..3], &[0x40, ST1_NO_DATA, 0]);
        command(&mut fdc, &[0x46, 0x00, 3, 0, 1, 2, 9, 0x2A, 0xFF]);
        run_dma(&mut fdc, 512, None);
        assert_eq!(&results(&mut fdc)[..3], &[0x40, ST1_NO_DATA, ST2_WRONG_CYLINDER]);
        // Nobody takes the bytes.
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 9, 0x2A, 0xFF]);
        let mut t = 0.0;
        while !fdc.irq() {
            fdc.advance(10.0);
            t += 10.0;
            assert!(t < 1e6);
        }
        assert_eq!(&results(&mut fdc)[..2], &[0x40, ST1_OVERRUN]);
    }

    #[test]
    fn write_format_and_write_protect() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0x45, 0x00, 0, 0, 3, 2, 3, 0x2A, 0xFF]);
        run_dma(&mut fdc, 512, Some(&[0x11, 0x22]));
        assert_eq!(results(&mut fdc)[..3], [0, 0, 0]);
        let disk = fdc.drives[0].disk.as_ref().unwrap();
        let at = disk.offset(0, 0, 3);
        assert_eq!(&disk.data[at..at + 3], &[0x11, 0x22, 0x11]);
        assert!(disk.dirty);
        // Format head 1 of track 0 with E5h.
        let ids: Vec<u8> = (1..=9u8).flat_map(|r| [0, 1, r, 2]).collect();
        command(&mut fdc, &[0x4D, 0x04, 2, 9, 0x50, 0xE5]);
        run_dma(&mut fdc, 36, Some(&ids));
        assert_eq!(results(&mut fdc)[..3], [0x04, 0, 0]);
        let disk = fdc.drives[0].disk.as_ref().unwrap();
        let at = disk.offset(0, 1, 1);
        assert!(disk.data[at..at + 9 * 512].iter().all(|b| *b == 0xE5));
        assert_eq!(disk.data[disk.offset(0, 0, 3)], 0x11, "the other side untouched");
        fdc.drives[0].disk.as_mut().unwrap().write_protected = true;
        command(&mut fdc, &[0x04, 0x00]);
        assert_eq!(results(&mut fdc)[0] & 0x50, 0x50, "ST3 write protected, track 0");
        command(&mut fdc, &[0x45, 0x00, 0, 0, 3, 2, 3, 0x2A, 0xFF]);
        run_dma(&mut fdc, 512, Some(&[0]));
        assert_eq!(&results(&mut fdc)[..2], &[0x40, ST1_NOT_WRITABLE]);
    }

    #[test]
    fn recalibrate_from_far_out_needs_two_tries() {
        let mut fdc = ready_fdc();
        fdc.drives[0].kind = DriveKind::Dd35;
        fdc.drives[0].cylinder = 79;
        command(&mut fdc, &[0x07, 0x00]);
        while !fdc.irq() {
            fdc.advance(1000.0);
        }
        command(&mut fdc, &[0x08]);
        assert_eq!(results(&mut fdc), [0x70, 0]);
        assert_eq!(fdc.drives[0].cylinder, 2);
        command(&mut fdc, &[0x07, 0x00]);
        while !fdc.irq() {
            fdc.advance(1000.0);
        }
        command(&mut fdc, &[0x08]);
        assert_eq!(results(&mut fdc), [0x20, 0]);
    }

    #[test]
    fn read_id_invalid_sense_and_motor_off() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0x4A, 0x00]);
        while !fdc.irq() {
            fdc.advance(10.0);
        }
        let r = results(&mut fdc);
        assert_eq!(&r[..4], &[0, 0, 0, 0]);
        assert!((1..=9).contains(&r[5]));
        command(&mut fdc, &[0x08]);
        assert_eq!(results(&mut fdc), [0x80], "no interrupt pending: invalid");
        command(&mut fdc, &[0x10]);
        assert_eq!(results(&mut fdc), [0x80], "the 765A has no Version command");
        // Motor off: the drive isn't selected, so the read waits for ever.
        fdc.write(0x3F2, 0x0C);
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 9, 0x2A, 0xFF]);
        fdc.advance(2e6);
        assert!(!fdc.irq());
        assert_eq!(fdc.read(0x3F4) & 0x10, 0x10);
    }

    #[test]
    fn non_dma_read_and_rates() {
        let mut fdc = ready_fdc();
        command(&mut fdc, &[0x03, 0xCF, 0x03]);
        command(&mut fdc, &[0x46, 0x00, 0, 0, 9, 2, 9, 0x2A, 0xFF]);
        let mut got = Vec::new();
        let mut t = 0.0;
        loop {
            fdc.advance(8.0);
            t += 8.0;
            let s = fdc.read(0x3F4);
            if s & 0xE0 == 0xE0 {
                got.push(fdc.read(0x3F5));
            }
            if s & 0xD0 == 0xD0 && s & 0x20 == 0 {
                break;
            }
            assert!(t < 1e6);
        }
        assert_eq!(got.len(), 512);
        assert_eq!(&got[..3], &[0, 0, 9]);
        assert_eq!(&results(&mut fdc)[..2], &[0x40, 0x80]);
        // A 1.44M disk can't be read at 250 kbit/s, only once the rate register says 500.
        let mut fdc = Fdc::new(true);
        let mut disk = Disk::blank(Geometry::from_size(1_474_560).unwrap());
        let at = disk.offset(0, 0, 1);
        disk.data[at] = 0x42;
        fdc.drives[0] = Drive::new(DriveKind::Hd35);
        fdc.insert(0, disk);
        fdc.write(0x3F2, 0x1C);
        assert_eq!(fdc.read(0x3F7) & 0x80, 0x80, "disk changed");
        for _ in 0..4 {
            command(&mut fdc, &[0x08]);
            results(&mut fdc);
        }
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 18, 0x1B, 0xFF]);
        run_dma(&mut fdc, 512, None);
        assert_eq!(&results(&mut fdc)[..2], &[0x40, ST1_MISSING_ADDRESS]);
        fdc.write(0x3F7, 0x00);
        command(&mut fdc, &[0x46, 0x00, 0, 0, 1, 2, 18, 0x1B, 0xFF]);
        let (data, _) = run_dma(&mut fdc, 512, None);
        assert_eq!(data[0], 0x42);
        results(&mut fdc);
        // A step clears the change line.
        command(&mut fdc, &[0x0F, 0x00, 1]);
        while fdc.read(0x3F4) & 1 != 0 {
            fdc.advance(1000.0);
        }
        assert_eq!(fdc.read(0x3F7) & 0x80, 0);
    }

    #[test]
    fn image_sizes() {
        for (size, c, h, s) in [(163_840, 40, 1, 8), (184_320, 40, 1, 9), (327_680, 40, 2, 8), (368_640, 40, 2, 9), (737_280, 80, 2, 9), (1_228_800, 80, 2, 15), (1_474_560, 80, 2, 18)] {
            let g = Geometry::from_size(size).unwrap();
            assert_eq!((g.cylinders, g.heads, g.sectors), (c, h, s));
            assert_eq!(g.bytes(), size);
        }
        assert!(Disk::from_image(vec![0; 1000], false).is_none());
        assert_eq!(DriveKind::for_geometry(Geometry::from_size(1_228_800).unwrap()), DriveKind::Hd525);
    }
}
