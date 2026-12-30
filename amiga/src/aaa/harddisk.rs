//! A port to a hard disk, for the AAA machine. The document leaves disks to whoever builds a board, so this is chosen
//! here and as simple as one can be: it's told a block, how many and where in memory, and moves them by itself. In an
//! FPGA it would be a memory card behind the same registers.
//!
//! At $D80000, which is spare in every Amiga and which a 68040.library maps, longwords: 0 says "AAAD" if there's a
//! disk, 4 how many blocks of 512 bytes it has, and 8 the first longword on it, which is its file system's kind.
//! Written: $0C the first block, $10 how many, $14 the address, and $18 what to do, 1 to read and 2 to write, which it
//! has done before the processor goes on. $18 then says 0 if all went well, and 1 if not.

/// What the blocks are kept in.
pub trait Blocks: Send {
    /// In bytes: what's past the last whole block isn't used.
    fn length(&self) -> u64;
    /// False if it couldn't be.
    fn read(&mut self, at: u64, to: &mut [u8]) -> bool;
    fn write(&mut self, at: u64, from: &[u8]) -> bool;
}

/// A disk in memory.
impl Blocks for Vec<u8> {
    fn length(&self) -> u64 {
        self.len() as u64
    }

    fn read(&mut self, at: u64, to: &mut [u8]) -> bool {
        self.get(at as usize..at as usize + to.len()).is_some_and(|from| {
            to.copy_from_slice(from);
            true
        })
    }

    fn write(&mut self, at: u64, from: &[u8]) -> bool {
        self.get_mut(at as usize..at as usize + from.len()).is_some_and(|to| {
            to.copy_from_slice(from);
            true
        })
    }
}

/// Processor clocks for a longword, at five megabytes a second, and to begin.
pub(super) const LONG: u32 = 20;
pub(super) const BEGIN: u32 = 500;
/// The most blocks at once: the processor's stopped for them.
const MOST: u32 = 128;

/// What's been asked for, for the machine to do as it has the memory.
pub struct Job {
    pub write: bool,
    pub byte: u64,
    pub address: u32,
    pub longs: u32,
}

#[derive(limoniter_kept::Kept)]
pub struct HardDisk {
    #[kept(skip)]
    blocks: Box<dyn Blocks>,
    first: u32,
    count: u32,
    address: u32,
    failed: bool,
    /// It has been read or written since this was last looked at, for a light.
    pub busy: bool,
}

impl HardDisk {
    pub fn new(blocks: Box<dyn Blocks>) -> HardDisk {
        HardDisk { blocks, first: 0, count: 0, address: 0, failed: false, busy: false }
    }

    fn size(&self) -> u32 {
        (self.blocks.length() / 512).try_into().unwrap_or(u32::MAX)
    }

    pub fn register(&mut self, offset: u32) -> u32 {
        match offset & 0x1C {
            0 => u32::from_be_bytes(*b"AAAD"),
            4 => self.size(),
            8 => {
                let mut kind = [0; 4];
                if self.blocks.read(0, &mut kind) { u32::from_be_bytes(kind) } else { 0 }
            }
            0x18 => u32::from(self.failed),
            _ => !0,
        }
    }

    /// A longword written: what's to be done now, if it asks for something.
    pub fn set(&mut self, offset: u32, data: u32) -> Option<Job> {
        match offset & 0x1C {
            0x0C => self.first = data,
            0x10 => self.count = data,
            0x14 => self.address = data,
            0x18 => {
                self.busy = true;
                let on_it = self.first.checked_add(self.count).is_some_and(|end| end <= self.size());
                self.failed = !(on_it && (1..=MOST).contains(&self.count) && self.address & 3 == 0 && (1..=2).contains(&data));
                if !self.failed {
                    return Some(Job { write: data == 2, byte: u64::from(self.first) * 512, address: self.address, longs: self.count * 128 });
                }
            }
            _ => {}
        }
        None
    }

    /// Does it, with the memory from the job's address on. The processor's clocks it took.
    pub fn work(&mut self, job: &Job, memory: &mut [u32]) -> u32 {
        let mut bytes = vec![0; job.longs as usize * 4];
        let place = memory.get_mut(..job.longs as usize);
        self.failed = !match place {
            None => false,
            Some(place) if job.write => {
                for (four, long) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(place) {
                    *four = long.to_be_bytes();
                }
                self.blocks.write(job.byte, &bytes)
            }
            Some(place) => {
                let read = self.blocks.read(job.byte, &mut bytes);
                for (&four, long) in bytes.as_chunks::<4>().0.iter().zip(place).filter(|_| read) {
                    *long = u32::from_be_bytes(four);
                }
                read
            }
        };
        BEGIN + job.longs * LONG
    }
}
