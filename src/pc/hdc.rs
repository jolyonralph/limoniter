//! The IBM XT's fixed disk adapter (made by Xebec), at ports 320h to 323h with DMA channel 3 and IRQ 5, and raw hard
//! disk images of any geometry. Written for Limoniter from the IBM XT Technical Reference's fixed disk chapter (the
//! registers, the six-byte command block, the status and sense bytes, the commands and their error codes); no
//! emulator's code.
//!
//! The adapter has its own BIOS ROM at C8000h on the real card; IBM's can't be shipped, so Limoniter's BIOS drives
//! the adapter through the same ports. The protocol, as a BIOS uses it:
//! 1. Write anything to 322h (select). The status register (321h) shows BSY, C/D and REQ: send the six command bytes
//!    to 320h (the command; the drive in bit 5 and head; the cylinder's top two bits and the sector, counted from 0;
//!    the cylinder's low byte; the block count, or the interleave for formatting; a control byte).
//! 2. Data, if the command has any, moves by DMA channel 3 when 323h's bit 0 is set, or through 320h with REQ.
//!    Initialize Drive Characteristics (0Ch) takes eight bytes after the command (cylinders high and low, heads,
//!    reduced-write cylinder, precompensation cylinder, ECC burst length).
//! 3. The status byte (bit 1 an error, bit 5 the drive) is read from 320h when C/D, I/O and REQ show; IRQ 5 comes with
//!    it when 323h's bit 1 is set. After an error, Request Sense (03h) gives four bytes: the error code (bit 7 set
//!    when the address is valid), the drive and head, the cylinder's top bits and sector, the cylinder's low byte.
//!
//! Timing is the ST-412's: 3600 rpm, 17 sectors a track, a seek of 3 ms plus 0.3 ms a cylinder, sectors laid out at
//! the interleave they were formatted with (3 by default). The adapter reads a whole sector into its buffer before
//! moving it, as the real one does, so an interleave of 1 costs a turn per sector.

/// Request sense's error codes.
pub const ERR_NONE: u8 = 0x00;
pub const ERR_NOT_READY: u8 = 0x04;
pub const ERR_RECORD_NOT_FOUND: u8 = 0x14;
pub const ERR_SEEK: u8 = 0x15;
pub const ERR_INVALID_COMMAND: u8 = 0x20;
pub const ERR_ILLEGAL_ADDRESS: u8 = 0x21;

const REVOLUTION_US: f64 = 1e6 / 60.0;
/// The adapter's own time between finishing with one sector and looking for the next.
const OVERHEAD_US: f64 = 100.0;

/// A hard disk's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HdGeometry {
    pub cylinders: u16,
    pub heads: u8,
    pub sectors: u8,
}

impl HdGeometry {
    /// IBM's 10 MB disk in the XT: 306 cylinders, 4 heads, 17 sectors.
    pub const XT_10MB: HdGeometry = HdGeometry { cylinders: 306, heads: 4, sectors: 17 };

    pub fn bytes(&self) -> usize {
        usize::from(self.cylinders) * usize::from(self.heads) * usize::from(self.sectors) * 512
    }

    /// The shape of a saved machine's disk: what its partition table says, whoever made it; Limoniter's own shape, 16
    /// heads of 63 sectors, for one without a table that's whole cylinders of that; else the likeliest. The controller
    /// counts cylinders to 1024.
    pub fn of_image(data: &[u8]) -> Option<HdGeometry> {
        const OURS: usize = 16 * 63 * 512;
        let blank = data.get(510..512) != Some(&[0x55, 0xAA][..]);
        let shape = if blank && !data.is_empty() && data.len().is_multiple_of(OURS) {
            HdGeometry { cylinders: (data.len() / OURS).min(1024) as u16, heads: 16, sectors: 63 }
        } else {
            HdGeometry::guess(data)?
        };
        Some(HdGeometry { cylinders: shape.cylinders.min(1024), ..shape })
    }

    /// The shape of an image of `data`: from its partition table if it has one, else 17 sectors and the fewest heads
    /// that keep the cylinders within 1024.
    pub fn guess(data: &[u8]) -> Option<HdGeometry> {
        let sectors_total = data.len() / 512;
        if sectors_total == 0 {
            return None;
        }
        if data.len() >= 512 && data[510] == 0x55 && data[511] == 0xAA {
            let mut heads = 0u8;
            let mut sectors = 0u8;
            for e in 0..4 {
                let p = &data[0x1BE + e * 16..0x1BE + e * 16 + 16];
                if p[4] == 0 {
                    continue;
                }
                heads = heads.max(p[5].saturating_add(1));
                sectors = sectors.max(p[6] & 0x3F);
            }
            if heads > 0 && sectors > 0 {
                let cylinders = sectors_total / (usize::from(heads) * usize::from(sectors));
                if cylinders > 0 {
                    return Some(HdGeometry { cylinders: cylinders.min(65535) as u16, heads, sectors });
                }
            }
        }
        for heads in [4u8, 2, 6, 8, 16] {
            let per_cylinder = usize::from(heads) * 17;
            if sectors_total.is_multiple_of(per_cylinder) && sectors_total / per_cylinder <= 1024 {
                return Some(HdGeometry { cylinders: (sectors_total / per_cylinder) as u16, heads, sectors: 17 });
            }
        }
        let cylinders = (sectors_total / (16 * 17)).max(1);
        Some(HdGeometry { cylinders: cylinders.min(65535) as u16, heads: 16, sectors: 17 })
    }
}

/// How much of a disk is written back at once.
const PIECE: usize = 16 * 1024;

/// A hard disk: a raw image and its shape.
#[derive(Clone, Debug)]
pub struct HardDisk {
    pub geometry: HdGeometry,
    pub data: Vec<u8>,
    /// The pieces of it, of `PIECE` bytes each, written to since they were last kept.
    pub changed: std::collections::BTreeSet<usize>,
    /// The interleave its tracks were formatted with.
    pub interleave: u8,
}

impl HardDisk {
    /// An image, its shape given or guessed; a short last cylinder is padded.
    pub fn from_image(mut data: Vec<u8>, geometry: Option<HdGeometry>) -> Option<HardDisk> {
        let geometry = geometry.or_else(|| HdGeometry::guess(&data))?;
        if data.len() < geometry.bytes() {
            data.resize(geometry.bytes(), 0);
        }
        Some(HardDisk { geometry, data, changed: Default::default(), interleave: 3 })
    }

    /// A blank disk, as from the factory.
    pub fn blank(geometry: HdGeometry) -> HardDisk {
        HardDisk { geometry, data: vec![0; geometry.bytes()], changed: Default::default(), interleave: 3 }
    }

    fn touch(&mut self, at: usize, length: usize) {
        self.changed.extend(at / PIECE..=(at + length - 1) / PIECE);
    }

    /// Writes what's changed to the disk's image, `length` bytes long, and nothing else of it: it's a person's disk, so
    /// it's never cut short to be written again whole.
    pub fn keep(&mut self, image: &mut (impl std::io::Write + std::io::Seek), length: usize) -> std::io::Result<()> {
        let end = length.min(self.data.len());
        while let Some(piece) = self.changed.first().copied() {
            let (from, to) = (piece * PIECE, ((piece + 1) * PIECE).min(end));
            if from < to {
                image.seek(std::io::SeekFrom::Start(from as u64))?;
                image.write_all(&self.data[from..to])?;
            }
            self.changed.remove(&piece);
        }
        image.flush()
    }

    /// The byte offset of a sector (counted from 0), if it's on the disk.
    pub fn offset(&self, cylinder: u16, head: u8, sector: u8) -> Option<usize> {
        let g = self.geometry;
        (cylinder < g.cylinders && head < g.heads && sector < g.sectors)
            .then(|| ((usize::from(cylinder) * usize::from(g.heads) + usize::from(head)) * usize::from(g.sectors) + usize::from(sector)) * 512)
    }

    /// Where on the track a sector passes the head, as a fraction of a turn.
    fn place(&self, sector: u8) -> f64 {
        let n = u32::from(self.geometry.sectors.max(1));
        let slot = (u32::from(sector) * u32::from(self.interleave.max(1))) % n;
        f64::from(slot) / f64::from(n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Command,
    /// Seeking, waiting for a sector or reading it into the buffer.
    Busy,
    DataIn,
    DataOut,
    Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Finished: give the status.
    Done,
    /// Read the next sector into the buffer.
    ReadSector,
    /// Write the buffer to the sector.
    WriteSector,
    /// Format the current track, then go on.
    FormatTrack,
}

/// What a drive's controller thinks of its shape (set by Initialize Drive Characteristics).
#[derive(Clone, Copy, Debug)]
struct DriveParams {
    cylinders: u16,
    heads: u8,
}

#[derive(Clone, Debug)]
pub struct Hdc {
    pub disks: [Option<HardDisk>; 2],
    /// The drive type switches read at 322h (two bits a drive).
    pub switches: u8,
    params: [Option<DriveParams>; 2],
    head_cylinder: [u16; 2],
    phase: Phase,
    command: Vec<u8>,
    buf: Vec<u8>,
    pos: usize,
    next: Next,
    wait_us: f64,
    /// Time since power-on, µs, which says where each disk has turned to.
    now_us: f64,
    /// 323h: bit 0 DMA, bit 1 interrupts.
    pub mask: u8,
    interrupt: bool,
    status_byte: u8,
    sense: [u8; 4],
    // The command in progress.
    drive: usize,
    cylinder: u16,
    head: u8,
    sector: u8,
    blocks_left: u16,
    op: u8,
}

impl Default for Hdc {
    fn default() -> Hdc {
        Hdc {
            disks: [None, None],
            switches: 0,
            params: [None, None],
            head_cylinder: [0; 2],
            phase: Phase::Idle,
            command: Vec::new(),
            buf: Vec::new(),
            pos: 0,
            next: Next::Done,
            wait_us: 0.0,
            now_us: 0.0,
            mask: 0,
            interrupt: false,
            status_byte: 0,
            sense: [0; 4],
            drive: 0,
            cylinder: 0,
            head: 0,
            sector: 0,
            blocks_left: 0,
            op: 0,
        }
    }
}

impl Hdc {
    /// IRQ 5.
    pub fn irq(&self) -> bool {
        self.interrupt && self.mask & 2 != 0
    }

    /// DREQ 3.
    pub fn dreq(&self) -> bool {
        self.mask & 1 != 0 && matches!(self.phase, Phase::DataIn | Phase::DataOut)
    }

    /// The DMA takes a byte (a read).
    pub fn dma_read(&mut self) -> u8 {
        if self.phase == Phase::DataIn { self.take_byte() } else { 0xFF }
    }

    /// The DMA gives a byte (a write).
    pub fn dma_write(&mut self, value: u8) {
        if self.phase == Phase::DataOut {
            self.give_byte(value);
        }
    }

    pub fn read(&mut self, port: u16) -> u8 {
        match port & 3 {
            0 => match self.phase {
                Phase::DataIn => self.take_byte(),
                Phase::Status => {
                    let s = self.status_byte;
                    self.phase = Phase::Idle;
                    self.interrupt = false;
                    s
                }
                _ => 0xFF,
            },
            1 => {
                let bits = match self.phase {
                    Phase::Idle => 0x00,
                    Phase::Command => 0x0D,
                    Phase::Busy => 0x08,
                    Phase::DataIn => 0x0B,
                    Phase::DataOut => 0x09,
                    Phase::Status => 0x0F,
                };
                bits | u8::from(self.interrupt) << 5
            }
            2 => self.switches,
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, port: u16, value: u8) {
        match port & 3 {
            0 => match self.phase {
                Phase::Command => {
                    self.command.push(value);
                    if self.command.len() == 6 {
                        self.start();
                    }
                }
                Phase::DataOut => self.give_byte(value),
                _ => {}
            },
            1 => {
                // Reset.
                self.phase = Phase::Idle;
                self.interrupt = false;
                self.command.clear();
                self.params = [None, None];
            }
            2 => {
                // Select: the adapter answers if it's free.
                if self.phase == Phase::Idle {
                    self.phase = Phase::Command;
                    self.command.clear();
                    self.interrupt = false;
                }
            }
            _ => self.mask = value & 3,
        }
    }

    fn take_byte(&mut self) -> u8 {
        let v = self.buf.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.data_done();
        }
        v
    }

    fn give_byte(&mut self, value: u8) {
        if let Some(slot) = self.buf.get_mut(self.pos) {
            *slot = value;
        }
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.data_done();
        }
    }

    fn finish(&mut self, error: u8) {
        self.sense = [error, (self.drive as u8) << 5 | self.head, ((self.cylinder >> 2) as u8 & 0xC0) | self.sector, self.cylinder as u8];
        if error != ERR_NONE {
            self.sense[0] |= 0x80;
        }
        self.status_byte = u8::from(error != ERR_NONE) << 1 | (self.drive as u8) << 5;
        self.phase = Phase::Status;
        self.interrupt = true;
    }

    fn params(&self, drive: usize) -> Option<DriveParams> {
        let disk = self.disks[drive].as_ref()?;
        Some(self.params[drive].unwrap_or(DriveParams { cylinders: disk.geometry.cylinders, heads: disk.geometry.heads }))
    }

    fn seek_us(&mut self, to: u16) -> f64 {
        let from = std::mem::replace(&mut self.head_cylinder[self.drive], to);
        if from == to { 0.0 } else { 3000.0 + 300.0 * f64::from(from.abs_diff(to)) }
    }

    /// Time from now (after `after` µs) until the current sector starts to pass, and then its own time.
    fn sector_us(&self, after: f64) -> f64 {
        let Some(disk) = self.disks[self.drive].as_ref() else { return 0.0 };
        let at = disk.place(self.sector) * REVOLUTION_US;
        let angle = (self.now_us + after + OVERHEAD_US) % REVOLUTION_US;
        let mut wait = at - angle;
        if wait < 0.0 {
            wait += REVOLUTION_US;
        }
        OVERHEAD_US + wait + REVOLUTION_US / f64::from(disk.geometry.sectors.max(1))
    }

    fn start(&mut self) {
        let c = std::mem::take(&mut self.command);
        self.op = c[0];
        self.drive = usize::from((c[1] >> 5) & 1);
        self.head = c[1] & 0x1F;
        self.sector = c[2] & 0x3F;
        self.cylinder = u16::from(c[2] & 0xC0) << 2 | u16::from(c[3]);
        self.blocks_left = if c[4] == 0 { 256 } else { u16::from(c[4]) };
        let present = self.disks[self.drive].is_some();
        let needs_disk = !matches!(self.op, 0x03 | 0x0E | 0x0F | 0xE0 | 0xE4 | 0x0C | 0x0D);
        if needs_disk && !present {
            self.finish(ERR_NOT_READY);
            return;
        }
        match self.op {
            0x00 | 0xE0 | 0xE3 | 0xE4 => {
                self.phase = Phase::Busy;
                self.next = Next::Done;
                self.wait_us = 200.0;
            }
            0x01 => {
                self.cylinder = 0;
                self.phase = Phase::Busy;
                self.next = Next::Done;
                self.wait_us = self.seek_us(0) + 200.0;
            }
            0x03 => {
                self.buf = self.sense.to_vec();
                self.sense = [0; 4];
                self.pos = 0;
                self.next = Next::Done;
                self.phase = Phase::DataIn;
            }
            0x0B => {
                if let Some(e) = self.check_address() {
                    self.finish(e);
                    return;
                }
                self.phase = Phase::Busy;
                self.next = Next::Done;
                self.wait_us = self.seek_us(self.cylinder) + 200.0;
            }
            0x0C => {
                self.buf = vec![0; 8];
                self.pos = 0;
                self.next = Next::Done;
                self.phase = Phase::DataOut;
            }
            0x0D => {
                self.buf = vec![11];
                self.pos = 0;
                self.next = Next::Done;
                self.phase = Phase::DataIn;
            }
            0x0E => {
                self.buf.resize(512, 0);
                self.pos = 0;
                self.next = Next::Done;
                self.phase = Phase::DataIn;
            }
            0x0F => {
                self.buf = vec![0; 512];
                self.pos = 0;
                self.next = Next::Done;
                self.phase = Phase::DataOut;
            }
            0x05 | 0x08 | 0xE5 => {
                if let Some(e) = self.check_address() {
                    self.finish(e);
                    return;
                }
                self.phase = Phase::Busy;
                self.next = Next::ReadSector;
                let seek = self.seek_us(self.cylinder);
                self.wait_us = seek + self.sector_us(seek);
            }
            0x0A | 0xE6 => {
                if let Some(e) = self.check_address() {
                    self.finish(e);
                    return;
                }
                self.buf = vec![0; if self.op == 0xE6 { 516 } else { 512 }];
                self.pos = 0;
                self.next = Next::WriteSector;
                self.phase = Phase::DataOut;
            }
            0x04 | 0x06 | 0x07 => {
                if self.op == 0x04 {
                    self.cylinder = 0;
                    self.head = 0;
                }
                if let Some(e) = self.check_address() {
                    self.finish(e);
                    return;
                }
                if let Some(disk) = self.disks[self.drive].as_mut() {
                    disk.interleave = (self.blocks_left as u8).clamp(1, 16);
                }
                self.sector = 0;
                self.phase = Phase::Busy;
                self.next = Next::FormatTrack;
                let seek = self.seek_us(self.cylinder);
                // Formatting starts at the index and takes a whole turn.
                self.wait_us = seek + (REVOLUTION_US - (self.now_us + seek) % REVOLUTION_US) + REVOLUTION_US;
            }
            _ => self.finish(ERR_INVALID_COMMAND),
        }
    }

    fn check_address(&self) -> Option<u8> {
        let disk = self.disks[self.drive].as_ref()?;
        let g = disk.geometry;
        let p = self.params(self.drive)?;
        if self.cylinder >= g.cylinders || self.cylinder >= p.cylinders.max(1) {
            return Some(ERR_SEEK);
        }
        if self.head >= g.heads || self.head >= p.heads.max(1) {
            return Some(ERR_ILLEGAL_ADDRESS);
        }
        if self.sector >= g.sectors {
            return Some(ERR_RECORD_NOT_FOUND);
        }
        None
    }

    /// On to the next sector, as the controller counts: sectors, then heads, then cylinders.
    fn step_address(&mut self) {
        let Some(p) = self.params(self.drive) else { return };
        let sectors = self.disks[self.drive].as_ref().map_or(17, |d| d.geometry.sectors);
        self.sector += 1;
        if self.sector >= sectors {
            self.sector = 0;
            self.head += 1;
            if self.head >= p.heads {
                self.head = 0;
                self.cylinder += 1;
            }
        }
    }

    /// The host has taken or given all of the buffer.
    fn data_done(&mut self) {
        match self.op {
            0x0C => {
                let b = &self.buf;
                self.params[self.drive] = Some(DriveParams { cylinders: u16::from(b[0]) << 8 | u16::from(b[1]), heads: b[2] });
                self.finish(ERR_NONE);
            }
            0x08 | 0xE5 => {
                self.blocks_left -= 1;
                if self.blocks_left == 0 {
                    self.finish(ERR_NONE);
                    return;
                }
                self.step_address();
                if let Some(e) = self.check_address() {
                    self.finish(e);
                    return;
                }
                self.phase = Phase::Busy;
                self.next = Next::ReadSector;
                let seek = self.seek_us(self.cylinder);
                self.wait_us = seek + self.sector_us(seek);
            }
            0x0A | 0xE6 => {
                self.phase = Phase::Busy;
                self.next = Next::WriteSector;
                let seek = self.seek_us(self.cylinder);
                self.wait_us = seek + self.sector_us(seek);
            }
            _ => self.finish(ERR_NONE),
        }
    }

    /// Moves the adapter and its disks on by `us` microseconds.
    pub fn advance(&mut self, us: f64) {
        let mut us = us;
        while us > 0.0 {
            if self.phase != Phase::Busy {
                self.now_us += us;
                return;
            }
            let step = us.min(self.wait_us);
            self.now_us += step;
            us -= step;
            self.wait_us -= step;
            if self.wait_us <= 1e-9 {
                self.busy_done();
            }
        }
        if self.phase == Phase::Busy && self.wait_us <= 1e-9 {
            self.busy_done();
        }
    }

    fn busy_done(&mut self) {
        let drive = self.drive;
        match self.next {
            Next::Done => self.finish(ERR_NONE),
            Next::ReadSector => {
                let (cylinder, head, sector) = (self.cylinder, self.head, self.sector);
                let Some(disk) = self.disks[drive].as_ref() else { return self.finish(ERR_NOT_READY) };
                let Some(at) = disk.offset(cylinder, head, sector) else { return self.finish(ERR_RECORD_NOT_FOUND) };
                if self.op == 0x05 {
                    // Verify: nothing moves; on to the next.
                    self.blocks_left -= 1;
                    if self.blocks_left == 0 {
                        return self.finish(ERR_NONE);
                    }
                    self.step_address();
                    if let Some(e) = self.check_address() {
                        return self.finish(e);
                    }
                    let seek = self.seek_us(self.cylinder);
                    self.wait_us = seek + self.sector_us(seek);
                    return;
                }
                self.buf = disk.data[at..at + 512].to_vec();
                if self.op == 0xE5 {
                    self.buf.extend_from_slice(&[0; 4]);
                }
                self.pos = 0;
                self.phase = Phase::DataIn;
            }
            Next::WriteSector => {
                let (cylinder, head, sector) = (self.cylinder, self.head, self.sector);
                let Some(disk) = self.disks[drive].as_mut() else { return self.finish(ERR_NOT_READY) };
                let Some(at) = disk.offset(cylinder, head, sector) else { return self.finish(ERR_RECORD_NOT_FOUND) };
                disk.data[at..at + 512].copy_from_slice(&self.buf[..512]);
                disk.touch(at, 512);
                self.blocks_left -= 1;
                if self.blocks_left == 0 {
                    return self.finish(ERR_NONE);
                }
                self.step_address();
                if let Some(e) = self.check_address() {
                    return self.finish(e);
                }
                self.buf = vec![0; self.buf.len()];
                self.pos = 0;
                self.phase = Phase::DataOut;
            }
            Next::FormatTrack => {
                let (cylinder, head) = (self.cylinder, self.head);
                let Some(disk) = self.disks[drive].as_mut() else { return self.finish(ERR_NOT_READY) };
                if let Some(at) = disk.offset(cylinder, head, 0) {
                    let n = usize::from(disk.geometry.sectors) * 512;
                    disk.data[at..at + n].fill(0);
                    disk.touch(at, n);
                }
                if self.op != 0x04 {
                    return self.finish(ERR_NONE);
                }
                // Format Drive goes on to the end of the disk.
                self.sector = disk.geometry.sectors - 1;
                let (cylinders, heads) = (disk.geometry.cylinders, disk.geometry.heads);
                self.step_address();
                if self.cylinder >= cylinders || self.params(drive).is_some_and(|p| self.cylinder >= p.cylinders) {
                    self.cylinder = cylinders - 1;
                    self.head = heads - 1;
                    return self.finish(ERR_NONE);
                }
                let seek = self.seek_us(self.cylinder);
                self.wait_us = seek + REVOLUTION_US;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> HardDisk {
        let mut d = HardDisk::blank(HdGeometry::XT_10MB);
        for (i, chunk) in d.data.chunks_mut(512).enumerate() {
            chunk[0] = i as u8;
            chunk[1] = (i >> 8) as u8;
        }
        d
    }

    fn command(hdc: &mut Hdc, bytes: [u8; 6]) {
        hdc.write(0x322, 0);
        assert_eq!(hdc.read(0x321) & 0x0F, 0x0D);
        for b in bytes {
            hdc.write(0x320, b);
        }
    }

    /// Runs until the status phase, the DMA taking or giving bytes; returns the bytes read and the time.
    fn run(hdc: &mut Hdc, give: &[u8]) -> (Vec<u8>, f64) {
        let mut got = Vec::new();
        let mut t = 0.0;
        let mut given = 0;
        while hdc.read(0x321) & 0x0F != 0x0F {
            if hdc.dreq() {
                if hdc.read(0x321) & 0x02 != 0 {
                    got.push(hdc.dma_read());
                } else {
                    hdc.dma_write(give[given % give.len().max(1)]);
                    given += 1;
                }
            } else {
                hdc.advance(10.0);
                t += 10.0;
            }
            assert!(t < 3e7, "never finished");
        }
        (got, t)
    }

    #[test]
    fn initialise_read_and_status() {
        let mut hdc = Hdc::default();
        hdc.disks[0] = Some(disk());
        hdc.mask = 3;
        // Initialize drive characteristics, by PIO.
        command(&mut hdc, [0x0C, 0, 0, 0, 0, 0]);
        for b in [1, 0x32, 4, 1, 0x32, 0, 0x80, 0x0B] {
            assert_eq!(hdc.read(0x321) & 0x0F, 0x09);
            hdc.write(0x320, b);
        }
        assert!(hdc.irq());
        assert_eq!(hdc.read(0x320), 0x00);
        assert!(!hdc.irq());
        // Read 3 sectors from cylinder 1, head 3, sector 15: they wrap to cylinder 2, head 0.
        command(&mut hdc, [0x08, 0x03, 15, 1, 3, 0x05]);
        let (data, t) = run(&mut hdc, &[]);
        assert_eq!(data.len(), 1536);
        let lba = |c: usize, h: usize, s: usize| (c * 4 + h) * 17 + s;
        assert_eq!(u16::from(data[0]) | u16::from(data[1]) << 8, lba(1, 3, 15) as u16);
        assert_eq!(u16::from(data[1024]) | u16::from(data[1025]) << 8, lba(2, 0, 0) as u16);
        assert!(t < 100_000.0, "{t}");
        assert_eq!(hdc.read(0x320), 0x00);
        assert_eq!(hdc.read(0x321), 0x00);
    }

    #[test]
    fn errors_and_sense() {
        let mut hdc = Hdc::default();
        hdc.disks[0] = Some(disk());
        command(&mut hdc, [0x08, 0x00, 20, 0, 1, 0]);
        run(&mut hdc, &[]);
        assert_eq!(hdc.read(0x320), 0x02);
        command(&mut hdc, [0x03, 0x00, 0, 0, 0, 0]);
        let mut sense = Vec::new();
        while hdc.read(0x321) & 0x0F == 0x0B {
            sense.push(hdc.read(0x320));
        }
        assert_eq!(sense, [0x80 | ERR_RECORD_NOT_FOUND, 0, 20, 0]);
        assert_eq!(hdc.read(0x320), 0x00);
        // Drive 1 has nothing.
        command(&mut hdc, [0x00, 0x20, 0, 0, 0, 0]);
        assert_eq!(hdc.read(0x320), 0x22);
        command(&mut hdc, [0x77, 0x00, 0, 0, 0, 0]);
        assert_eq!(hdc.read(0x320), 0x02);
        command(&mut hdc, [0x08, 0x00, 0xC0, 0xFF, 1, 0]);
        run(&mut hdc, &[]);
        assert_eq!(hdc.read(0x320), 0x02);
        command(&mut hdc, [0x03, 0x00, 0, 0, 0, 0]);
        assert_eq!(hdc.read(0x320), 0x80 | ERR_SEEK);
    }

    #[test]
    fn write_and_interleave_timing() {
        let mut hdc = Hdc::default();
        hdc.disks[0] = Some(disk());
        hdc.mask = 1;
        command(&mut hdc, [0x0A, 0x01, 2, 0, 2, 0]);
        let (_, _) = run(&mut hdc, &[0xAB]);
        assert_eq!(hdc.read(0x320), 0);
        let d = hdc.disks[0].as_ref().unwrap();
        let at = d.offset(0, 1, 2).unwrap();
        assert!(d.data[at..at + 1024].iter().all(|b| *b == 0xAB));
        assert!(!d.changed.is_empty());
        // Reading a whole track at interleave 3 takes about three turns; at 1, about a turn a sector.
        let mut time = |interleave: u8| {
            hdc.disks[0].as_mut().unwrap().interleave = interleave;
            command(&mut hdc, [0x08, 0x00, 0, 0, 17, 0]);
            let (_, t) = run(&mut hdc, &[]);
            hdc.read(0x320);
            t
        };
        let t3 = time(3);
        let t1 = time(1);
        assert!(t3 > 2.0 * REVOLUTION_US && t3 < 4.5 * REVOLUTION_US, "{t3}");
        assert!(t1 > 15.0 * REVOLUTION_US, "{t1}");
    }

    #[test]
    fn geometry_guesses() {
        assert_eq!(HdGeometry::guess(&vec![0; HdGeometry::XT_10MB.bytes()]), Some(HdGeometry::XT_10MB));
        let mut mbr = vec![0u8; 20 * 1024 * 1024];
        mbr[510] = 0x55;
        mbr[511] = 0xAA;
        mbr[0x1BE + 4] = 0x04;
        mbr[0x1BE + 5] = 3;
        mbr[0x1BE + 6] = 17;
        let g = HdGeometry::guess(&mbr).unwrap();
        assert_eq!((g.heads, g.sectors, g.cylinders), (4, 17, 602));
        let d = HardDisk::from_image(vec![0; 1000], Some(HdGeometry { cylinders: 1, heads: 1, sectors: 2 })).unwrap();
        assert_eq!(d.data.len(), 1024);
    }

    #[test]
    fn format_track_and_buffer() {
        let mut hdc = Hdc::default();
        hdc.disks[0] = Some(disk());
        command(&mut hdc, [0x06, 0x02, 0, 5, 3, 0]);
        run(&mut hdc, &[]);
        assert_eq!(hdc.read(0x320), 0);
        let d = hdc.disks[0].as_ref().unwrap();
        let at = d.offset(5, 2, 0).unwrap();
        assert!(d.data[at..at + 17 * 512].iter().all(|b| *b == 0));
        assert_eq!(d.interleave, 3);
        command(&mut hdc, [0x0F, 0, 0, 0, 0, 0]);
        for i in 0..512 {
            hdc.write(0x320, i as u8);
        }
        assert_eq!(hdc.read(0x320), 0);
        command(&mut hdc, [0x0E, 0, 0, 0, 0, 0]);
        assert_eq!(hdc.read(0x320), 0);
        assert_eq!(hdc.read(0x320), 1);
    }

    #[test]
    fn a_disk_from_elsewhere_keeps_its_own_shape() {
        // An XT's 10 MB disk: one partition that ends on head 3, sector 17.
        let mut xt = vec![0; HdGeometry::XT_10MB.bytes()];
        xt[0x1BE..0x1BE + 8].copy_from_slice(&[0x80, 0, 2, 0, 1, 3, 0x51, 0x30]);
        xt[510..512].copy_from_slice(&[0x55, 0xAA]);
        assert_eq!(HdGeometry::of_image(&xt), Some(HdGeometry::XT_10MB));
        let blank = vec![0; 20 * 16 * 63 * 512];
        assert_eq!(HdGeometry::of_image(&blank), Some(HdGeometry { cylinders: 20, heads: 16, sectors: 63 }));
        // One made here, formatted.
        let path = std::env::temp_dir().join(format!("limoniter-hdc-shape-{}.img", std::process::id()));
        crate::hard_disk::make_pc(&path, 5, crate::hard_disk::PcDisk::Dos2, "").unwrap();
        let ours = HdGeometry::of_image(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((ours.heads, ours.sectors), (16, 63));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn only_what_changed_is_written_to_the_image() {
        let shape = HdGeometry { cylinders: 4, heads: 4, sectors: 17 };
        let mut disk = HardDisk::from_image(vec![1; shape.bytes()], Some(shape)).unwrap();
        disk.data[PIECE * 2 + 5] = 9;
        disk.touch(PIECE * 2, 512);
        // The last piece reaches past the image, which stays as long as it was.
        let length = shape.bytes() - 512;
        disk.touch(shape.bytes() - 1024, 1024);
        let mut image = std::io::Cursor::new(vec![7; length]);
        disk.keep(&mut image, length).unwrap();
        let image = image.into_inner();
        let last = (length - 1) / PIECE * PIECE;
        assert_eq!((image.len(), image[PIECE * 2 + 5], image[last], image[length - 1]), (length, 9, 1, 1));
        assert!(disk.changed.is_empty() && image[..PIECE * 2].iter().chain(&image[PIECE * 3..last]).all(|b| *b == 7));
    }
}
