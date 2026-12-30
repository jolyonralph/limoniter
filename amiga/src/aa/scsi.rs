//! The Amiga 3000+'s hard disks, as the A3000's are: Western Digital's WD33C93A, which runs the SCSI bus by itself, and
//! Commodore's DMA controller, which moves what it asks for to and from any memory. From the WD33C93A's data sheet,
//! X3.131-1986 (SCSI-1) and the *A3000+ System Specification*.
//!
//! The drives never let go of the bus in the middle of a command, so nothing here is ever reselected, and the chip is only
//! ever the one asking. A block goes over all at once, and the interrupt comes when it would have.

use crate::aaa::harddisk::Blocks;
use std::collections::VecDeque;

const BLOCK: u64 = 512;
/// The chip's registers: its own number and mode, the way data's moved, the command's bytes, the unit (and then the
/// status), how far a command has got, how many bytes, the drive's number, and what the last interrupt was for.
const OWN: usize = 0;
const CONTROL: usize = 1;
const COMMAND_BYTES: usize = 3;
const UNIT: usize = 0x0F;
const STEP: usize = 0x10;
const COUNT: usize = 0x12;
const DRIVE: usize = 0x15;
const SOURCE: usize = 0x16;
const STATUS: usize = 0x17;
const COMMAND: usize = 0x18;
const DATA: usize = 0x19;
/// Its interrupts, some with the bus's phase in the last three bits.
const WAS_RESET: u8 = 0x00;
const CHOSEN: u8 = 0x11;
const ALL_DONE: u8 = 0x16;
const MOVED: u8 = 0x18;
const MESSAGE_WAITS: u8 = 0x20;
const ABORTED: u8 = 0x22;
const STOPPED_IN: u8 = 0x28;
const INVALID: u8 = 0x40;
const NOBODY: u8 = 0x42;
const UNEXPECTED: u8 = 0x48;
const GONE: u8 = 0x85;
const ASKS_FOR: u8 = 0x88;
/// Colour clocks for the chip to think, and for a drive that isn't there: the ROM asks for a quarter of a second, but
/// nothing's gained by waiting as long as that.
const SOON: u32 = 70;
const NO_ANSWER: u32 = 20_000;

/// The bus's phases, by its three wires: message, command and input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[derive(limoniter_kept::Kept)]
enum Phase {
    DataOut = 0,
    DataIn = 1,
    Command = 2,
    Status = 3,
    MessageOut = 6,
    MessageIn = 7,
    Free = 8,
}

impl Phase {
    fn inward(self) -> bool {
        self as u8 & 1 != 0
    }
    fn data(self) -> bool {
        matches!(self, Phase::DataIn | Phase::DataOut)
    }
}

/// How long a command is, by its first byte.
fn length(first: u8) -> usize {
    match first >> 5 {
        1 | 2 => 10,
        5 => 12,
        _ => 6,
    }
}

/// A hard disk on the bus.
#[derive(limoniter_kept::Kept)]
pub struct Drive {
    #[kept(skip)]
    blocks: Box<dyn Blocks>,
    /// What went wrong last: its key and code.
    sense: (u8, u8),
    /// It has been read or written since this was last looked at, for a light.
    pub busy: bool,
}

#[derive(limoniter_kept::Kept)]
enum Answer {
    Send(Vec<u8>),
    Take(usize),
    Good,
    Bad,
}

impl Drive {
    pub fn new(blocks: Box<dyn Blocks>) -> Drive {
        Drive { blocks, sense: (0, 0), busy: false }
    }

    fn size(&self) -> u32 {
        (self.blocks.length() / BLOCK).try_into().unwrap_or(u32::MAX)
    }

    fn bad(&mut self, key: u8, code: u8) -> Answer {
        self.sense = (key, code);
        Answer::Bad
    }

    /// Where a read or write begins, and how many blocks it's for.
    fn place(command: &[u8]) -> (u64, u64) {
        let of = |bytes: &[u8]| bytes.iter().fold(0u64, |all, &byte| all << 8 | u64::from(byte));
        match command.len() {
            6 => (of(&command[1..4]) & 0x1F_FFFF, if command[4] == 0 { 256 } else { u64::from(command[4]) }),
            10 => (of(&command[2..6]), of(&command[7..9])),
            _ => (of(&command[2..6]), of(&command[6..10])),
        }
    }

    fn command(&mut self, command: &[u8]) -> Answer {
        let here = command[1] >> 5 == 0;
        if !here && !matches!(command[0], 0x03 | 0x12) {
            return self.bad(5, 0x25);
        }
        let asked = usize::from(command[4]);
        let mut out = match command[0] {
            // Is it ready, rezero, seek, reserve, release, start and stop, test itself, let go of the medium, verify, flush.
            0x00 | 0x01 | 0x0B | 0x16 | 0x17 | 0x1B | 0x1D | 0x1E | 0x2B | 0x2F | 0x35 => return Answer::Good,
            // Format: it always is, and nothing's wiped, a drive's own patterns being no use to anyone.
            0x04 if command[1] & 0x10 != 0 => return Answer::Take(4),
            0x04 => return Answer::Good,
            0x03 => {
                let (key, code) = std::mem::take(&mut self.sense);
                vec![0x70, 0, key, 0, 0, 0, 0, 10, 0, 0, 0, 0, code, 0, 0, 0, 0, 0]
            }
            0x12 => {
                let mut out = vec![if here { 0 } else { 0x7F }, 0, 1, 1, 31, 0, 0, 0];
                out.extend(b"LIMO    HARD DISK       1.0 ");
                out
            }
            0x15 if asked > 0 => return Answer::Take(asked),
            0x15 => return Answer::Good,
            0x1A => self.pages(command[2] & 0x3F),
            0x25 => {
                let last = self.size().saturating_sub(1).to_be_bytes();
                return Answer::Send([last, (BLOCK as u32).to_be_bytes()].concat());
            }
            0x08 | 0x28 | 0xA8 | 0x0A | 0x2A | 0x2E | 0xAA => {
                let (first, count) = Drive::place(command);
                self.busy = true;
                if first + count > u64::from(self.size()) {
                    return self.bad(5, 0x21);
                }
                let bytes = (count * BLOCK) as usize;
                if matches!(command[0], 0x0A | 0x2A | 0x2E | 0xAA) {
                    return if count == 0 { Answer::Good } else { Answer::Take(bytes) };
                }
                let mut out = vec![0; bytes];
                return if self.blocks.read(first * BLOCK, &mut out) { Answer::Send(out) } else { self.bad(3, 0x11) };
            }
            _ => return self.bad(5, 0x20),
        };
        out.truncate(asked);
        Answer::Send(out)
    }

    /// Its shape, for a partitioning program: heads and sectors that come to about a megabyte a cylinder.
    fn pages(&self, page: u8) -> Vec<u8> {
        const SECTORS: u8 = 64;
        const HEADS: u8 = 16;
        let size = self.size().min(0xFF_FFFF).to_be_bytes();
        let mut out = vec![0, 0, 0, 8, 0, size[1], size[2], size[3], 0, 0, 2, 0];
        if matches!(page, 3 | 0x3F) {
            let mut format = [0; 24];
            (format[0], format[1], format[3], format[11], format[12], format[15], format[20]) = (3, 22, HEADS, SECTORS, 2, 1, 0x40);
            out.extend(format);
        }
        if matches!(page, 4 | 0x3F) {
            let cylinders = (self.size() / (u32::from(SECTORS) * u32::from(HEADS))).max(1).to_be_bytes();
            let mut shape = [0; 20];
            (shape[0], shape[1], shape[5]) = (4, 18, HEADS);
            shape[2..5].copy_from_slice(&cylinders[1..]);
            out.extend(shape);
        }
        out[0] = (out.len() - 1) as u8;
        out
    }

    fn finish(&mut self, command: &[u8], data: &[u8]) -> bool {
        if !matches!(command[0], 0x0A | 0x2A | 0x2E | 0xAA) || self.blocks.write(Drive::place(command).0 * BLOCK, data) {
            return true;
        }
        self.sense = (3, 0x03);
        false
    }
}

#[derive(limoniter_kept::Kept)]
pub struct Scsi {
    pub drives: [Option<Drive>; 7],
    phase: Phase,
    drive: usize,
    command: Vec<u8>,
    /// What's going over: all that's to be sent, and how far it's got; or what has come, and how many are to.
    bytes: Vec<u8>,
    at: usize,
    good: bool,

    registers: [u8; 32],
    /// Which register is next.
    chosen: usize,
    advanced: bool,
    /// The interrupt's asked for. Others wait for its status to be read, each with how long it'll be.
    asks: bool,
    waiting: VecDeque<(u8, u32)>,
    /// Bytes being moved: how many are left, and whether the DMA controller's to do it.
    moving: Option<(u32, bool)>,
    /// It's doing a whole command by itself.
    by_itself: bool,

    /// The DMA controller's: data goes to the drive, its interrupt's let through, and it's been started, from where.
    outward: bool,
    lets: bool,
    started: bool,
    address: u32,
}

impl Default for Scsi {
    fn default() -> Scsi {
        Scsi {
            drives: Default::default(),
            phase: Phase::Free,
            drive: 0,
            command: Vec::new(),
            bytes: Vec::new(),
            at: 0,
            good: true,
            registers: [0; 32],
            chosen: 0,
            advanced: false,
            asks: false,
            waiting: VecDeque::new(),
            moving: None,
            by_itself: false,
            outward: false,
            lets: false,
            started: false,
            address: 0,
        }
    }
}

impl Scsi {
    pub fn reset(&mut self) {
        *self = Scsi { drives: std::mem::take(&mut self.drives), ..Scsi::default() };
        self.later(WAS_RESET, SOON);
    }

    /// The processor's level 2.
    pub fn interrupt(&self) -> bool {
        self.asks && self.lets
    }

    // The drive at the other end.

    fn go(&mut self, phase: Phase) {
        (self.phase, self.at) = (phase, 0);
    }

    fn end(&mut self, good: bool) {
        self.good = good;
        self.go(Phase::Status);
    }

    fn given(&mut self, byte: u8) {
        match self.phase {
            Phase::MessageOut => self.go(Phase::Command),
            Phase::Command => {
                self.command.push(byte);
                if self.command.len() == length(self.command[0]) {
                    self.obey();
                }
            }
            Phase::DataOut => {
                self.bytes.push(byte);
                if self.bytes.len() == self.at {
                    let good = self.drives[self.drive].as_mut().is_some_and(|drive| drive.finish(&self.command, &self.bytes));
                    self.end(good);
                }
            }
            _ => {}
        }
    }

    fn taken(&mut self) -> u8 {
        match self.phase {
            Phase::DataIn => {
                let byte = self.bytes[self.at];
                self.at += 1;
                if self.at == self.bytes.len() {
                    self.end(true);
                }
                byte
            }
            Phase::Status => {
                self.go(Phase::MessageIn);
                if self.good { 0 } else { 2 }
            }
            _ => 0,
        }
    }

    fn obey(&mut self) {
        let Some(drive) = self.drives[self.drive].as_mut() else { return self.go(Phase::Free) };
        match drive.command(&self.command) {
            Answer::Send(bytes) if !bytes.is_empty() => {
                self.bytes = bytes;
                self.go(Phase::DataIn);
            }
            Answer::Take(count) => {
                self.bytes = Vec::with_capacity(count);
                self.go(Phase::DataOut);
                self.at = count;
            }
            Answer::Bad => self.end(false),
            Answer::Send(_) | Answer::Good => self.end(true),
        }
    }

    // The WD33C93A.

    fn later(&mut self, status: u8, clocks: u32) {
        self.waiting.push_back((status, clocks));
    }

    /// So many colour clocks gone by.
    pub fn clock(&mut self, clocks: u32) {
        if self.asks {
            return;
        }
        if let Some((status, left)) = self.waiting.front_mut() {
            *left = left.saturating_sub(clocks);
            if *left == 0 {
                self.registers[STATUS] = *status;
                self.asks = true;
                self.waiting.pop_front();
            }
        }
    }

    fn count(&self) -> u32 {
        u32::from_be_bytes([0, self.registers[COUNT], self.registers[COUNT + 1], self.registers[COUNT + 2]])
    }

    fn set_count(&mut self, count: u32) {
        self.registers[COUNT..COUNT + 3].copy_from_slice(&count.to_be_bytes()[1..]);
    }

    fn choose(&mut self, attention: bool) -> bool {
        let drive = usize::from(self.registers[DRIVE] & 7);
        self.registers[STEP] = 0;
        if self.drives.get(drive).is_none_or(Option::is_none) {
            self.later(NOBODY, NO_ANSWER);
            return false;
        }
        self.drive = drive;
        self.command.clear();
        self.registers[STEP] = 0x10;
        self.go(if attention { Phase::MessageOut } else { Phase::Command });
        true
    }

    fn order(&mut self, command: u8) {
        self.registers[COMMAND] = command;
        let connected = self.phase != Phase::Free;
        match command & 0x7F {
            0x00 => {
                let own = self.registers[OWN];
                let kept = (self.outward, self.lets, self.started, self.address);
                *self = Scsi { drives: std::mem::take(&mut self.drives), ..Scsi::default() };
                (self.outward, self.lets, self.started, self.address) = kept;
                self.registers[OWN] = own;
                self.advanced = own & 8 != 0;
                self.later(WAS_RESET | u8::from(self.advanced), SOON);
            }
            0x01 => {
                (self.moving, self.by_itself) = (None, false);
                self.waiting.clear();
                self.later(if connected { STOPPED_IN | self.phase as u8 } else { ABORTED }, SOON);
            }
            // The last byte of a message has been accepted, and it's always the one that ends a command.
            0x03 if self.phase == Phase::MessageIn && self.at != 0 => {
                self.go(Phase::Free);
                self.later(GONE, SOON);
            }
            0x02 | 0x03 | 0x0F => {}
            0x04 => {
                (self.moving, self.by_itself) = (None, false);
                self.go(Phase::Free);
            }
            0x06 | 0x07 if !connected => {
                if self.choose(command & 1 == 0) {
                    self.later(CHOSEN, SOON);
                    self.later(ASKS_FOR | self.phase as u8, SOON);
                }
            }
            0x08 | 0x09 => {
                if connected || self.choose(command & 1 == 0) {
                    self.by_itself = true;
                    self.go_on();
                }
            }
            0x20 if connected => {
                let count = if command & 0x80 != 0 { 0 } else { self.count() };
                self.moving = Some((count.max(1), count != 0 && self.phase.data() && self.registers[CONTROL] >> 5 != 0));
            }
            _ => self.later(INVALID, SOON),
        }
    }

    /// As much as it can do of a whole command without any data being moved for it.
    fn go_on(&mut self) {
        loop {
            match self.phase {
                Phase::MessageOut => {
                    self.given(0x80 | self.registers[UNIT] & 7);
                    self.registers[STEP] = 0x20;
                }
                Phase::Command => {
                    let long = length(self.registers[COMMAND_BYTES]);
                    for n in 0..long {
                        self.given(self.registers[COMMAND_BYTES + n]);
                    }
                    self.registers[STEP] = 0x30 + long as u8;
                }
                Phase::DataIn | Phase::DataOut => {
                    let count = self.count();
                    let inward = self.registers[DRIVE] & 0x40 != 0;
                    if count == 0 || self.advanced && inward != self.phase.inward() {
                        return self.surprised();
                    }
                    self.moving = Some((count, self.registers[CONTROL] >> 5 != 0));
                    return;
                }
                Phase::Status => {
                    self.registers[UNIT] = self.taken();
                    self.registers[STEP] = 0x50;
                }
                Phase::MessageIn => {
                    self.registers[STEP] = 0x60;
                    self.by_itself = false;
                    self.go(Phase::Free);
                    self.later(ALL_DONE, SOON);
                    if self.registers[CONTROL] & 8 == 0 {
                        self.later(GONE, SOON);
                    }
                    return;
                }
                Phase::Free => return,
            }
        }
    }

    fn surprised(&mut self) {
        self.by_itself = false;
        self.later(UNEXPECTED | self.phase as u8, SOON);
    }

    /// Bytes have been moved, from a phase, and there may be no more to: the drive has changed its mind, or that's all.
    fn moved(&mut self, from: Phase, count: u32) {
        let Some((left, dma)) = self.moving else { return };
        let left = left - count;
        // As fast as the bus went: five megabytes a second.
        let took = SOON + count * 7 / 10;
        if self.registers[COMMAND] & 0x80 == 0 {
            self.set_count(left);
        }
        if left > 0 && self.phase == from {
            self.moving = Some((left, dma));
            return;
        }
        self.moving = None;
        if self.by_itself {
            if left > 0 {
                return self.surprised();
            }
            self.registers[STEP] = 0x46;
            self.go_on();
            if let Some(first) = self.waiting.front_mut() {
                first.1 += took;
            }
        } else if left > 0 {
            self.later(UNEXPECTED | self.phase as u8, took);
        } else if from == Phase::MessageIn {
            self.later(MESSAGE_WAITS, took);
        } else {
            self.later(MOVED | self.phase as u8, took);
        }
    }

    fn auxiliary(&self) -> u8 {
        let by_hand = self.moving.is_some_and(|(_, dma)| !dma);
        u8::from(self.asks) << 7 | u8::from(self.moving.is_some() || self.by_itself) << 5 | u8::from(by_hand)
    }

    fn chip_read(&mut self) -> u8 {
        let register = self.chosen & 0x1F;
        if !matches!(register, COMMAND | DATA) {
            self.chosen += 1;
        }
        match register {
            STATUS => {
                self.asks = false;
                self.registers[STATUS]
            }
            DATA => match self.moving {
                Some((_, false)) if self.phase.inward() => {
                    let from = self.phase;
                    let byte = self.taken();
                    if from == Phase::MessageIn {
                        self.at = 1;
                    }
                    self.registers[DATA] = byte;
                    self.moved(from, 1);
                    byte
                }
                _ => self.registers[DATA],
            },
            0x1A..=0x1E => 0xFF,
            0x1F => self.auxiliary(),
            _ => self.registers[register],
        }
    }

    fn chip_write(&mut self, data: u8) {
        let register = self.chosen & 0x1F;
        if !matches!(register, COMMAND | DATA) {
            self.chosen += 1;
        }
        match register {
            COMMAND => self.order(data),
            DATA => {
                if matches!(self.moving, Some((_, false))) && !self.phase.inward() {
                    let from = self.phase;
                    self.given(data);
                    self.moved(from, 1);
                }
            }
            SOURCE => self.registers[SOURCE] = data & 0xE0 | self.registers[SOURCE] & 0x0F,
            0x17 | 0x1A.. => {}
            _ => self.registers[register] = data,
        }
    }

    // The DMA controller.

    /// What it's ready to move: where, and either what's to be written there or how many bytes it wants.
    pub fn job(&mut self) -> Option<(u32, Job)> {
        let (count, true) = self.moving? else { return None };
        if !self.started || self.outward == self.phase.inward() {
            return None;
        }
        let at = self.address;
        if self.outward {
            let count = count.min((self.at - self.bytes.len()) as u32);
            self.address = at.wrapping_add(count);
            return Some((at, Job::Fetch(count)));
        }
        let count = count.min((self.bytes.len() - self.at) as u32);
        let bytes = self.bytes[self.at..self.at + count as usize].to_vec();
        self.at += count as usize;
        if self.at == self.bytes.len() {
            self.end(true);
        }
        self.address = at.wrapping_add(count);
        self.moved(Phase::DataIn, count);
        Some((at, Job::Store(bytes)))
    }

    /// What it wanted from the memory.
    pub fn fetched(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.given(byte);
        }
        self.moved(Phase::DataOut, bytes.len() as u32);
    }

    /// A register read, by its longword and which of its bytes are looked at.
    pub fn read(&mut self, offset: u32, mask: u32) -> u32 {
        match offset & 0xFC {
            0x08 => u32::from(self.started) << 8 | u32::from(self.lets) << 2 | u32::from(self.outward) << 1,
            0x0C => self.address,
            // Its own FIFO is always empty.
            0x1C => {
                let asks = if self.asks { 0xE0 } else { 0 };
                asks | u32::from(self.interrupt()) << 4 | 1
            }
            0x40 | 0x48 if mask & 0xFF_0000 != 0 => u32::from(self.auxiliary()) << 16,
            0x40 | 0x44 if mask & 0xFF != 0 => u32::from(self.chip_read()),
            _ => {
                self.strobe(offset);
                0
            }
        }
    }

    pub fn write(&mut self, offset: u32, data: u32, mask: u32) {
        match offset & 0xFC {
            0x08 => {
                (self.lets, self.outward) = (data & 4 != 0, data & 2 != 0);
                if data & 0x10 != 0 {
                    let kept = (self.outward, self.lets);
                    self.reset();
                    (self.outward, self.lets) = kept;
                }
            }
            0x0C => self.address = data & !1,
            // All of the first is the chip's address register, for a 68040.
            0x40 if mask == !0 => self.chosen = usize::from(data as u8),
            0x40 | 0x48 if mask & 0xFF_0000 != 0 => self.chosen = usize::from((data >> 16) as u8),
            0x40 | 0x44 if mask & 0xFF != 0 => self.chip_write(data as u8),
            _ => self.strobe(offset),
        }
    }

    fn strobe(&mut self, offset: u32) {
        match offset & 0xFC {
            0x10 => self.started = true,
            0x3C => self.started = false,
            _ => {}
        }
    }
}

#[derive(limoniter_kept::Kept)]
pub enum Job {
    Store(Vec<u8>),
    Fetch(u32),
}
