//! The Plus's SCSI: an NCR 5380, whose registers are nearly the bus's own wires, and the drives on the bus. The processor does each
//! step of the protocol itself through them, or, for the bytes of a block, has the chip make each one's handshake as it's read or
//! written at the chip's other addresses (Apple's "pseudo-DMA").
//!
//! From NCR's 5380 design manual and the Guide to the Macintosh Family Hardware.

use super::hard_disk::{Answer, HardDisk};

/// The initiator command register's bits.
const BUS_RESET: u8 = 0x80;
const ACK: u8 = 0x10;
const BSY: u8 = 0x08;
const SEL: u8 = 0x04;
const ATN: u8 = 0x02;
const DATA: u8 = 0x01;
/// The mode register's.
const DMA: u8 = 0x02;
const WATCH_BUSY: u8 = 0x04;
const ARBITRATE: u8 = 0x01;

/// The bus's phases, as their three wires have them: message, command and input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Free = 8,
    /// A drive has answered to its number, and waits for the Mac to let go of SEL.
    Chosen = 9,
    DataOut = 0,
    DataIn = 1,
    Command = 2,
    Status = 3,
    MessageOut = 6,
    MessageIn = 7,
}

pub struct Scsi {
    pub drives: [Option<HardDisk>; 7],
    /// The registers as written: data, command, mode, target command.
    data: u8,
    command: u8,
    mode: u8,
    target: u8,
    phase: Phase,
    /// The drive on the bus, its command so far, the bytes going either way, how far through them it is (or how many are to come),
    /// and how it's to end.
    drive: usize,
    bytes: Vec<u8>,
    moving: Vec<u8>,
    at: usize,
    status: u8,
    req: bool,
    irq: bool,
    lost_busy: bool,
    /// The chip has sent the last byte it was given, and asks for another though the drive wants no more: the ROM waits for that to
    /// know the last one has gone.
    emptied: bool,
    /// The last block moved by, for the window's light.
    pub used: u64,
}

impl Default for Scsi {
    fn default() -> Scsi {
        Scsi {
            drives: Default::default(),
            data: 0,
            command: 0,
            mode: 0,
            target: 0,
            phase: Phase::Free,
            drive: 0,
            bytes: Vec::new(),
            moving: Vec::new(),
            at: 0,
            status: 0,
            req: false,
            irq: false,
            lost_busy: false,
            emptied: false,
            used: 0,
        }
    }
}

impl Scsi {
    pub fn reset(&mut self) {
        let drives = std::mem::take(&mut self.drives);
        *self = Scsi { drives, used: self.used, ..Scsi::default() };
    }

    fn busy(&self) -> bool {
        self.phase != Phase::Free
    }

    /// Message, command and input, as the target command register has them in its low bits.
    fn wires(&self) -> u8 {
        match self.phase {
            Phase::Free | Phase::Chosen => 0,
            phase => phase as u8,
        }
    }

    fn go(&mut self, phase: Phase) {
        self.phase = phase;
        self.at = 0;
        self.req = !matches!(phase, Phase::Free | Phase::Chosen);
        if phase == Phase::Free && self.mode & WATCH_BUSY != 0 {
            self.lost_busy = true;
            self.irq = true;
        }
    }

    /// The byte on the bus.
    fn on_bus(&self) -> u8 {
        match self.phase {
            Phase::DataIn => self.moving.get(self.at).copied().unwrap_or(0),
            Phase::Status => self.status,
            Phase::MessageIn => 0,
            _ if self.command & DATA != 0 || self.mode & ARBITRATE != 0 => self.data,
            _ => 0,
        }
    }

    /// A byte has been handed over, whichever way it goes.
    fn handed(&mut self, byte: u8) {
        match self.phase {
            Phase::Command => {
                self.bytes.push(byte);
                let length = match self.bytes[0] >> 5 {
                    1 | 2 => 10,
                    5 => 12,
                    _ => 6,
                };
                if self.bytes.len() == length {
                    self.run();
                }
            }
            Phase::DataOut => {
                self.moving.push(byte);
                if self.moving.len() == self.at {
                    let good = self.drives[self.drive].as_mut().is_some_and(|d| d.finish(&self.bytes, &self.moving));
                    self.end(good);
                }
            }
            Phase::DataIn => {
                self.at += 1;
                if self.at == self.moving.len() {
                    self.end(true);
                }
            }
            Phase::Status => self.go(Phase::MessageIn),
            Phase::MessageIn => self.go(Phase::Free),
            Phase::MessageOut => self.go(Phase::Command),
            Phase::Free | Phase::Chosen => {}
        }
    }

    fn end(&mut self, good: bool) {
        self.status = if good { 0 } else { 2 };
        self.used += 1;
        self.go(Phase::Status);
    }

    fn run(&mut self) {
        let Some(drive) = self.drives[self.drive].as_mut() else { return self.go(Phase::Free) };
        match drive.command(&self.bytes) {
            Answer::Send(bytes) if !bytes.is_empty() => {
                self.moving = bytes;
                self.go(Phase::DataIn);
            }
            Answer::Take(count) if count > 0 => {
                self.moving = Vec::with_capacity(count);
                self.go(Phase::DataOut);
                self.at = count;
            }
            Answer::Bad => self.end(false),
            _ => self.end(true),
        }
    }

    /// The chip is making the handshakes itself, in the phase it was told to expect.
    fn moving_itself(&self) -> bool {
        self.mode & DMA != 0 && self.req && self.target & 7 == self.wires()
    }

    /// The chip's interrupt line.
    pub fn asks(&self) -> bool {
        self.irq
    }

    /// Whether there are this many bytes to be read, or wanted, without the Mac doing more than taking or giving them.
    pub fn ready(&self, count: usize, writing: bool) -> bool {
        self.moving_itself()
            && match self.phase {
                Phase::DataIn => !writing && self.moving.len() - self.at >= count,
                Phase::DataOut => writing && self.at - self.moving.len() >= count,
                phase => (phase as u8 & 1 == 0) == writing,
            }
    }

    /// A register read, or with `by_itself`, the next byte of a block.
    pub fn read(&mut self, register: u8, by_itself: bool) -> u8 {
        if by_itself && self.moving_itself() && self.wires() & 1 != 0 {
            let byte = self.on_bus();
            self.handed(byte);
            return byte;
        }
        match register {
            0 | 6 => self.on_bus(),
            // Bit 6, that it's arbitrating, which it wins, there being nobody else.
            1 => self.command & 0x9F | if self.mode & ARBITRATE != 0 && !self.busy() { 0x40 } else { 0 },
            2 => self.mode,
            3 => self.target,
            4 => {
                u8::from(self.command & BUS_RESET != 0) << 7
                    | u8::from(self.busy() || self.command & BSY != 0) << 6
                    | u8::from(self.req) << 5
                    | self.wires() << 2
                    | u8::from(self.command & SEL != 0) << 1
            }
            5 => {
                u8::from(self.moving_itself() || self.emptied) << 6
                    | u8::from(self.irq) << 4
                    | u8::from(self.target & 7 == self.wires()) << 3
                    | u8::from(self.lost_busy) << 2
                    | (self.command & ATN)
                    | u8::from(self.command & ACK != 0)
            }
            _ => {
                self.irq = false;
                self.lost_busy = false;
                0
            }
        }
    }

    pub fn write(&mut self, register: u8, value: u8, by_itself: bool) {
        if by_itself && self.moving_itself() && self.wires() & 1 == 0 {
            self.data = value;
            self.handed(value);
            self.emptied = true;
            return;
        }
        match register {
            0 => self.data = value,
            1 => self.set_command(value),
            2 => {
                self.mode = value;
                self.emptied &= value & DMA != 0;
                if value & WATCH_BUSY == 0 {
                    self.lost_busy = false;
                }
            }
            3 => self.target = value,
            _ => {}
        }
    }

    fn set_command(&mut self, value: u8) {
        let before = std::mem::replace(&mut self.command, value);
        if value & BUS_RESET != 0 {
            if before & BUS_RESET == 0 {
                self.go(Phase::Free);
                self.mode = 0;
                self.emptied = false;
                self.target = 0;
                self.irq = true;
                self.lost_busy = false;
            }
            return;
        }
        match self.phase {
            // A drive whose number is on the bus with SEL answers once nobody else is busy.
            Phase::Free if value & SEL != 0 && value & BSY == 0 && value & DATA != 0 => {
                if let Some(drive) = (0..7).find(|n| self.data >> n & 1 != 0 && self.drives[*n].is_some()) {
                    self.drive = drive;
                    self.bytes.clear();
                    self.go(Phase::Chosen);
                }
            }
            Phase::Chosen if value & SEL == 0 => self.go(if value & ATN != 0 { Phase::MessageOut } else { Phase::Command }),
            Phase::Free | Phase::Chosen => {}
            // The handshake by hand: the drive lets go of REQ when ACK comes, and goes on when it goes.
            _ if before & ACK == 0 && value & ACK != 0 => self.req = false,
            _ if before & ACK != 0 && value & ACK == 0 && !self.req => {
                self.req = true;
                let byte = self.on_bus();
                self.handed(if self.wires() & 1 == 0 { self.data } else { byte });
            }
            _ => {}
        }
    }
}
