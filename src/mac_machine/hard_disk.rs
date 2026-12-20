//! A hard disk as the Mac sees it over SCSI: the commands a drive of the Plus's time knows, on an image that's the disk's blocks
//! of 512 bytes one after another. The commands are the SCSI-1 standard's (X3.131-1986) with the common command set's INQUIRY
//! and mode pages.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

pub const BLOCK: usize = 512;

/// The blocks of the 20, 40 and 80 megabyte drives Apple sold, which are the sizes a blank one is made in.
pub const SIZES: [u32; 3] = [38_981, 84_293, 156_369];

enum Store {
    Memory(Vec<u8>),
    File(File),
}

pub struct HardDisk {
    store: Store,
    pub blocks: u32,
    pub writes: u64,
    /// What went wrong last, for REQUEST SENSE: its key and code.
    sense: (u8, u8),
    /// An error writing to the image's file, which the window should tell of.
    pub error: Option<String>,
}

/// What a command asks for next.
pub enum Answer {
    /// Bytes to send to the Mac, then a good status.
    Send(Vec<u8>),
    /// This many bytes to have from the Mac, which `finish` is then given.
    Take(usize),
    Good,
    Bad,
}

const ILLEGAL: (u8, u8) = (5, 0x20);
const OUT_OF_RANGE: (u8, u8) = (5, 0x21);
const MEDIUM: (u8, u8) = (3, 0x11);

impl HardDisk {
    pub fn in_memory(mut bytes: Vec<u8>) -> HardDisk {
        bytes.truncate(bytes.len() / BLOCK * BLOCK);
        HardDisk { blocks: (bytes.len() / BLOCK) as u32, store: Store::Memory(bytes), writes: 0, sense: (0, 0), error: None }
    }

    /// An image's file, which what the Mac writes goes straight to.
    pub fn open(file: File) -> std::io::Result<HardDisk> {
        let blocks = (file.metadata()?.len() / BLOCK as u64).min(u64::from(u32::MAX)) as u32;
        Ok(HardDisk { blocks, store: Store::File(file), writes: 0, sense: (0, 0), error: None })
    }

    /// The whole of one that's in memory.
    pub fn image(&self) -> Option<&[u8]> {
        match &self.store {
            Store::Memory(bytes) => Some(bytes),
            Store::File(_) => None,
        }
    }

    pub fn read(&mut self, first: u32, count: u32) -> Option<Vec<u8>> {
        if first.checked_add(count)? > self.blocks {
            return None;
        }
        let (at, length) = (first as usize * BLOCK, count as usize * BLOCK);
        match &mut self.store {
            Store::Memory(bytes) => Some(bytes[at..at + length].to_vec()),
            Store::File(file) => {
                let mut out = vec![0; length];
                file.seek(SeekFrom::Start(at as u64)).and_then(|_| file.read_exact(&mut out)).ok()?;
                Some(out)
            }
        }
    }

    fn write(&mut self, first: u32, data: &[u8]) -> bool {
        self.writes += 1;
        let at = first as usize * BLOCK;
        match &mut self.store {
            Store::Memory(bytes) => bytes[at..at + data.len()].copy_from_slice(data),
            Store::File(file) => {
                if let Err(error) = file.seek(SeekFrom::Start(at as u64)).and_then(|_| file.write_all(data)) {
                    self.error = Some(error.to_string());
                    return false;
                }
            }
        }
        true
    }

    fn bad(&mut self, sense: (u8, u8)) -> Answer {
        self.sense = sense;
        Answer::Bad
    }

    /// Where a read or a write begins and how many blocks it's for, in its short and long forms.
    fn place(command: &[u8]) -> (u32, u32) {
        if command.len() == 6 {
            let first = u32::from(command[1] & 0x1F) << 16 | u32::from(command[2]) << 8 | u32::from(command[3]);
            (first, if command[4] == 0 { 256 } else { u32::from(command[4]) })
        } else {
            (u32::from_be_bytes([command[2], command[3], command[4], command[5]]), u32::from(command[7]) << 8 | u32::from(command[8]))
        }
    }

    pub fn command(&mut self, command: &[u8]) -> Answer {
        // All but the first unit of the drive's eight are empty.
        if command[1] >> 5 != 0 && !matches!(command[0], 0x03 | 0x12) {
            return self.bad((5, 0x25));
        }
        let asked = usize::from(command[4]);
        match command[0] {
            // Ready, rezero, reassign blocks and the like, seek, reserve, release, start and stop, diagnose, let go of the medium.
            0x00 | 0x01 | 0x0B | 0x16 | 0x17 | 0x1B | 0x1D | 0x1E | 0x2B | 0x35 => Answer::Good,
            0x03 => {
                let (key, code) = std::mem::take(&mut self.sense);
                let mut out = vec![0x70, 0, key, 0, 0, 0, 0, 10, 0, 0, 0, 0, code, 0, 0, 0, 0, 0];
                out.truncate(if asked == 0 { 4 } else { asked });
                Answer::Send(out)
            }
            // Format, with a list of defects that may follow: everything on it is wiped.
            0x04 => {
                if command[1] & 0x10 != 0 {
                    return Answer::Take(4);
                }
                Answer::Good
            }
            0x08 | 0x28 => {
                let (first, count) = HardDisk::place(command);
                if first.checked_add(count).is_none_or(|end| end > self.blocks) {
                    return self.bad(OUT_OF_RANGE);
                }
                match self.read(first, count) {
                    Some(out) if out.is_empty() => Answer::Good,
                    Some(out) => Answer::Send(out),
                    None => self.bad(MEDIUM),
                }
            }
            0x0A | 0x2A | 0x2E => {
                let (first, count) = HardDisk::place(command);
                if first.checked_add(count).is_none_or(|end| end > self.blocks) {
                    return self.bad(OUT_OF_RANGE);
                }
                if count == 0 { Answer::Good } else { Answer::Take(count as usize * BLOCK) }
            }
            0x12 => {
                let mut out = vec![if command[1] >> 5 == 0 { 0 } else { 0x7F }, 0, 1, 1, 31, 0, 0, 0];
                out.extend(self.name());
                out.extend(b"1.00");
                out.truncate(asked);
                Answer::Send(out)
            }
            0x15 if asked > 0 => Answer::Take(asked),
            0x15 => Answer::Good,
            0x1A => {
                let mut out = self.modes(command[2] & 0x3F);
                out[0] = (out.len() - 1) as u8;
                out.truncate(asked);
                Answer::Send(out)
            }
            0x25 => {
                let mut out = self.blocks.saturating_sub(1).to_be_bytes().to_vec();
                out.extend((BLOCK as u32).to_be_bytes());
                Answer::Send(out)
            }
            0x2F => Answer::Good,
            0x07 => Answer::Take(4),
            0x37 => Answer::Send(vec![0, command[2], 0, 0]),
            0x3B => Answer::Take(usize::from(command[7]) << 8 | usize::from(command[8])),
            0x3C => Answer::Send(vec![0; usize::from(command[7]) << 8 | usize::from(command[8])]),
            _ => self.bad(ILLEGAL),
        }
    }

    /// The maker's name and the drive's: one Apple sold, as its setup program looks them up by name and only takes a drive to be as big
    /// as the one of that name was.
    fn name(&self) -> &'static [u8; 24] {
        match self.blocks {
            n if n >= SIZES[2] => b"QUANTUM Q280            ",
            n if n >= SIZES[1] => b"SEAGATE ST250N          ",
            _ => b" SEAGATE          ST225N",
        }
    }

    /// The mode pages, after their header and the one block descriptor.
    fn modes(&self, page: u8) -> Vec<u8> {
        let size = self.blocks.min(0xFF_FFFF).to_be_bytes();
        let mut out = vec![0, 0, 0, 8, 0, size[1], size[2], size[3], 0, 0, (BLOCK >> 8) as u8, 0];
        let wants = |n| page == n || page == 0x3F;
        if wants(0x01) {
            out.extend([0x01, 6, 0, 8, 0, 0, 0, 0]);
        }
        if wants(0x03) {
            let mut format = [0u8; 24];
            format[..2].copy_from_slice(&[0x03, 22]);
            (format[3], format[11], format[12], format[15]) = (1, 17, 2, 1);
            format[20] = 0x40;
            out.extend(format);
        }
        if wants(0x04) {
            let mut shape = [0u8; 20];
            shape[..2].copy_from_slice(&[0x04, 18]);
            let cylinders = (self.blocks / (17 * 4)).max(1).to_be_bytes();
            shape[2..5].copy_from_slice(&cylinders[1..]);
            shape[5] = 4;
            out.extend(shape);
        }
        if wants(0x30) {
            // Apple's own page, by which its setup program knows a drive it sold.
            out.extend([0x30, 22]);
            out.extend(b"APPLE COMPUTER, INC   ");
        }
        out
    }

    /// What came for a command that asked to take it.
    pub fn finish(&mut self, command: &[u8], data: &[u8]) -> bool {
        match command[0] {
            0x0A | 0x2A | 0x2E => {
                let (first, _) = HardDisk::place(command);
                let done = self.write(first, data);
                if !done {
                    self.sense = (3, 0x03);
                }
                done
            }
            _ => true,
        }
    }
}
