//! A whole Amiga with the ECS chips: the 68000 joined to the chip bus, the memory and ROM, the two CIAs, the keyboard,
//! mouse, joysticks and floppy drives. Everything is brought up to each of the processor's bus cycles as it comes.
//!
//! The ROM is the person's own: nothing of Commodore's is here.

pub mod card;
pub mod drive;
pub mod floppy;
pub(crate) mod keyboard;

use crate::accelerator::{Accelerator, board_says};
use crate::board::{Access, Board};
use crate::chip::{Chip, Set};
use crate::cia::{self, Cia};
use crate::debug::{self, Debugged, Look, Mark, Registers, Watched, later};
use crate::agnus::Owner;
use crate::reg::{COPINS, NONE};
use card::Card;
use drive::{Drive, Drives};
use keyboard::Keyboard;
use limoniter_m68000::{Acknowledge, Bus, BusError, Cpu, Cycle};

/// Where a board of fast RAM goes: the first of the space for them.
const FAST: u32 = 0x20_0000;
/// The E clock's period in colour clocks: the CIAs' clock.
const E: u64 = 5;

/// With fast drives, the colour clocks between a read being asked for and its being done: half a millisecond, since a
/// program may still be getting ready for the interrupt just after it asks.
const HURRY: u16 = 1800;
/// How far they look for the sync word before giving up: two turns of a disk.
const TURNS: usize = 2 * 6334 * 16;

/// What's in the machine.
#[derive(Clone, Debug)]
pub struct Setup {
    pub chips: Set,
    pub ntsc: bool,
    /// Kilobytes of chip RAM (256 to 2048, doubling), and of slow RAM at $C00000 (up to 1536).
    pub chip: usize,
    pub slow: usize,
    /// The Kickstart: 256K or 512K.
    pub rom: Vec<u8>,
    /// Megabytes of fast RAM on a board: 0, 1, 2, 4 or 8. An accelerator's is its own, at its own speed.
    pub fast: usize,
    /// Another processor in place of the 68000.
    pub accelerator: Option<Accelerator>,
}

#[derive(limoniter_kept::Kept)]
pub struct Machine {
    /// Switched off while there's a card.
    pub cpu: Cpu,
    pub card: Option<Box<Card>>,
    pub hardware: Hardware,
}

/// A custom register written, and where the beam was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wrote {
    pub line: u16,
    pub clock: u16,
    /// By the copper, not the processor.
    pub copper: bool,
    pub register: u16,
    pub data: u16,
}

#[derive(limoniter_kept::Kept)]
pub struct Hardware {
    /// Every custom register the processor and the copper write, if anyone's looking.
    #[kept(skip)]
    pub log: Option<Vec<Wrote>>,
    pub board: Board,
    #[kept(skip)]
    rom: Vec<u16>,
    slow: Vec<u16>,
    /// A board of fast RAM, and whether it's been told its place.
    fast: Vec<u16>,
    placed: bool,
    cias: [Cia; 2],
    /// The processor's wait for the CIAs' next clock: for each, the register and what's written, and what was read.
    asked: [Option<(u8, Option<u8>)>; 2],
    answered: [u8; 2],
    pub drives: Drives,
    /// Clocks until a read is done at once, with fast drives; one that's been tried isn't again.
    hurry: Option<u16>,
    keyboard: Keyboard,
    /// Joystick buttons and left mouse buttons, port 0 then 1.
    pub fire: [bool; 2],
    level: u8,
    /// The frame and the line have begun since the CIAs last counted them.
    frame_due: bool,
    line_due: bool,
    /// Each channel's sound as it's made, left and right, a pair a colour clock, if anyone's listening.
    #[kept(skip)]
    pub sound: Option<Vec<[i16; 2]>>,
    /// Serial bytes sent, which test ROMs talk by.
    #[kept(skip)]
    pub serial: Vec<u8>,
    /// The clock with a battery, if there's one.
    pub clock: Option<crate::rtc::Clock>,
    ntsc: bool,
}

impl Machine {
    pub fn new(setup: &Setup) -> Result<Machine, String> {
        if ![0x4_0000, 0x8_0000].contains(&setup.rom.len()) {
            return Err(format!("a Kickstart is 262,144 or 524,288 bytes long, and this is {}", setup.rom.len()));
        }
        if ![0, 1, 2, 4, 8].contains(&setup.fast) {
            return Err(format!("a board has 1, 2, 4 or 8 megabytes, not {}", setup.fast));
        }
        let rom = setup.rom.as_chunks().0.iter().map(|&word| u16::from_be_bytes(word)).collect();
        let hardware = Hardware {
            log: None,
            board: Board::with(setup.chips, setup.ntsc, setup.chip),
            rom,
            slow: vec![0; setup.slow.min(1536) * 512],
            fast: vec![0; if setup.accelerator.is_some() { 0 } else { setup.fast << 19 }],
            placed: false,
            cias: [Cia::default(); 2],
            asked: [None; 2],
            answered: [0xFF; 2],
            drives: Drives::default(),
            hurry: None,
            keyboard: Keyboard::default(),
            fire: [false; 2],
            level: 0,
            frame_due: false,
            line_due: false,
            sound: None,
            serial: Vec::new(),
            clock: None,
            ntsc: setup.ntsc,
        };
        let card = setup.accelerator.map(|accelerator| Box::new(Card::new(accelerator, setup.fast, setup.ntsc)));
        let mut machine = Machine { cpu: Cpu::default(), card, hardware };
        match &mut machine.card {
            Some(card) => card.reset(&mut machine.hardware),
            None => machine.cpu.reset(&mut machine.hardware),
        }
        Ok(machine)
    }

    /// On to the end of the frame being drawn.
    pub fn frame(&mut self) {
        let lines = if self.hardware.ntsc { 263 } else { 313 };
        let started = self.hardware.board.clocks;
        let mut before = self.hardware.board.agnus.beam().0;
        // By line, so that a program that writes to the beam's counter can't keep it from coming back.
        while self.hardware.board.clocks < started + 2 * lines * 227 {
            match &mut self.card {
                Some(card) => card.run(&mut self.hardware),
                None => {
                    let until = self.cpu.state.clock + 200;
                    self.cpu.run(&mut self.hardware, until);
                    self.hardware.advance(self.cpu.state.clock / 2);
                }
            }
            let line = self.hardware.board.agnus.beam().0;
            if line < before {
                return;
            }
            before = line;
        }
    }

    /// The reset line, as Ctrl and both Amiga keys pull it: the memory stays as it was.
    pub fn reset(&mut self) {
        if let Some(card) = &mut self.card {
            return card.reset(&mut self.hardware);
        }
        let clock = self.cpu.state.clock;
        self.hardware.reset_devices(clock);
        self.cpu.reset(&mut self.hardware);
    }

    /// The processor's rate; and, for a card with no limit, how long the last frame took and should have, to set that by.
    pub fn megahertz(&self) -> f32 {
        let own = if self.hardware.ntsc { 7.159_09 } else { 7.093_79 };
        self.card.as_ref().map_or(own, |card| card.megahertz())
    }

    pub fn tune(&mut self, took: f64, meant: f64) {
        if let Some(card) = &mut self.card {
            card.tune(took, meant);
        }
    }

    /// A clock with a battery, or none, which gives its years as the Kickstart's own time would have them.
    pub fn set_clock(&mut self, clock: Option<crate::rtc::Clock>) {
        // Its version is the seventh word: 34 is Kickstart 1.3, and 36 the first of 2.
        let from_1900 = self.hardware.rom[6] < 36;
        self.hardware.clock = clock.map(|mut clock| {
            clock.from_1900 = from_1900;
            clock
        });
    }

    /// A genlock fitted, or taken off: the beam goes by its video's, and the picture says which pixels it's to show the
    /// video in place of.
    pub fn set_genlock(&mut self, on: bool) {
        self.hardware.board.agnus.genlock = on;
        self.hardware.board.denise.genlock = on;
    }

    /// Joystick or mouse buttons besides the first, for a port: the second (a mouse's right one).
    pub fn second_button(&mut self, port: usize, pressed: bool) {
        let bit = if port == 0 { 0x0400 } else { 0x4000 };
        let lines = &mut self.hardware.board.paula.pot_lines;
        *lines = if pressed { *lines | bit } else { *lines & !bit };
    }

    /// A joystick in port 1: up, down, left and right.
    pub fn joystick(&mut self, [up, down, left, right]: [bool; 4]) {
        let pair = |first: bool, second: bool| u16::from(first) << 1 | u16::from(first != second);
        self.hardware.board.denise.joy[1] = pair(left, up) << 8 | pair(right, down);
    }

    pub fn eject(&mut self, drive: usize) {
        if let Some(drive) = &mut self.hardware.drives.all[drive] {
            drive.eject();
        }
    }

    /// A key by its Amiga code, pressed or let go.
    pub fn key(&mut self, code: u8, pressed: bool) {
        self.hardware.keyboard.key(code, pressed);
    }

    /// The mouse in port 0 moved by so much.
    pub fn mouse(&mut self, across: i8, down: i8) {
        let counts = &mut self.hardware.board.denise.joy[0];
        let [y, x] = counts.to_be_bytes();
        *counts = u16::from_be_bytes([y.wrapping_add_signed(down), x.wrapping_add_signed(across)]);
    }

    pub fn insert(&mut self, drive: usize, adf: &[u8]) -> Result<(), String> {
        self.hardware.drives.all[drive].get_or_insert_with(Drive::default).insert(adf)
    }
}

impl Debugged for Machine {
    fn registers(&self) -> Registers {
        if let Some(card) = &self.card {
            return later::registers(&card.cpu.state);
        }
        let state = &self.cpu.state;
        std::array::from_fn(|n| match n {
            debug::SR => state.sr.into(),
            debug::PC => state.address(),
            _ => state.r[n],
        })
    }

    fn set_register(&mut self, which: usize, value: u32) {
        if let Some(card) = &mut self.card {
            return later::set_register(&mut card.cpu.state, which, value);
        }
        match which {
            debug::SR => self.cpu.state.set_sr(value as u16),
            debug::PC => self.cpu.state.jump(value, [self.hardware.peek(value), self.hardware.peek(value.wrapping_add(2))]),
            _ => self.cpu.state.r[which & 15] = value,
        }
    }

    fn look(&self, address: u32) -> Option<u8> {
        let address = address & 0xFF_FFFF;
        if let Some(card) = &self.card
            && let Some(byte) = card.look(address)
        {
            return Some(byte);
        }
        let there = match address {
            0..=0x1F_FFFF => (address as usize) < self.hardware.board.memory.len() * 2,
            0xC0_0000..=0xD7_FFFF => self.hardware.slow(address).is_some(),
            _ if self.hardware.fast(address).is_some() => true,
            _ => address >= 0xF8_0000,
        };
        there.then(|| self.hardware.peek(address).to_be_bytes()[address as usize & 1])
    }

    fn change(&mut self, address: u32, byte: u8) -> bool {
        let address = address & 0xFF_FFFF;
        if self.card.as_mut().is_some_and(|card| card.change(address, byte)) {
            return true;
        }
        let word = match address {
            0..=0x1F_FFFF => self.hardware.board.memory.get_mut(address as usize / 2),
            0xC0_0000..=0xD7_FFFF => self.hardware.slow.get_mut((address - 0xC0_0000) as usize / 2),
            _ => self.hardware.fast(address).map(|at| &mut self.hardware.fast[at]),
        };
        let Some(word) = word else { return false };
        let up = if address & 1 == 0 { 8 } else { 0 };
        *word = *word & !(0xFF << up) | u16::from(byte) << up;
        // The next instruction's first words are in the processor already.
        if self.card.is_none() && !self.cpu.state.stopped {
            let next = self.cpu.state.address();
            self.cpu.state.prefetch = [self.hardware.peek(next), self.hardware.peek(next.wrapping_add(2))];
        }
        true
    }

    fn chip_register(&self, offset: u16) -> Option<u32> {
        (offset < 0x200).then(|| self.hardware.board.register(offset).into())
    }

    fn one(&mut self, look: Option<&mut Look>) -> u8 {
        if let Some(card) = &mut self.card {
            return card.one(&mut self.hardware, look);
        }
        self.cpu.taken = 0;
        match look {
            Some(look) => self.cpu.step(&mut Watched { bus: &mut self.hardware, look }),
            None => self.cpu.step(&mut self.hardware),
        }
        self.hardware.advance(self.cpu.state.clock / 2);
        self.cpu.taken
    }

    fn mark(&self) -> Mark {
        Mark { began: self.hardware.board.clocks, line: self.hardware.board.agnus.beam().0, last: 0 }
    }

    fn ended(&mut self, mark: &mut Mark) -> bool {
        let line = self.hardware.board.agnus.beam().0;
        let before = std::mem::replace(&mut mark.line, line);
        line < before || self.hardware.board.clocks >= mark.began + 2 * 313 * 227
    }

    fn chips(&self) -> crate::debug::Chips {
        self.hardware.board.agnus.now()
    }

    fn sent(&self) -> &[u8] {
        &self.hardware.serial
    }

    fn has_fpu(&self) -> bool {
        self.card.as_ref().is_some_and(|card| later::has_fpu(&card.cpu.state))
    }
}

impl Hardware {
    /// One colour clock of everything but the processor.
    fn tick(&mut self, wanted: Option<Access>) -> Option<u16> {
        let clocks = self.board.clocks;
        let (line, clock) = self.board.agnus.beam();
        self.board.lines.disk_bit = self.drives.clock();
        let (answer, seen) = self.board.clock(wanted);
        let (writing, bit, speed) = self.board.paula.disk_out();
        if writing || self.drives.writing {
            self.drives.write(writing, bit, speed);
        }
        if self.drives.fast && (writing || self.board.paula.reading_disk()) {
            let left = self.hurry.get_or_insert(HURRY);
            if *left > 0 {
                *left -= 1;
                if *left == 0 && writing {
                    self.board.rush_disk(|bit| self.drives.write(true, Some(bit), speed));
                } else if *left == 0 {
                    self.board.hurry_disk(TURNS, || self.drives.next_bit());
                }
            }
        } else {
            self.hurry = None;
        }
        self.level = seen.paula_out.level;
        if let Some(log) = &mut self.log {
            let copper = seen.agnus_out.owner == Owner::Copper;
            let processor = seen.agnus_out.owner == Owner::Free && matches!(wanted, Some(Access::WriteRegister(..)));
            let register = seen.agnus_in.rga;
            if (copper || processor) && register != NONE && register != COPINS {
                log.push(Wrote { line, clock, copper, register, data: seen.agnus_in.data });
            }
        }
        if let Some(word) = seen.paula_out.serial {
            self.serial.push(word as u8);
        }
        if let Some(sound) = &mut self.sound {
            let [a, b, c, d] = seen.paula_out.sound;
            sound.push([a + d, b + c]);
        }
        let (frame, line_begins) = (seen.agnus_out.vertical_blank, self.board.agnus.beam().1 == 0);
        self.frame_due |= frame;
        self.line_due |= line_begins;
        if clocks % E == E - 1 {
            self.tick_cias();
        }
        answer
    }

    fn tick_cias(&mut self) {
        let drives = self.drives.lines();
        // Low when pressed.
        let fire = u8::from(!self.fire[0]) << 6 | u8::from(!self.fire[1]) << 7;
        let ins = [
            cia::In {
                access: self.asked[0],
                pa: drives.status & (fire | 0x3F),
                tick: std::mem::take(&mut self.frame_due),
                serial: self.keyboard.clock(self.cias[0].out().sending),
                ..cia::In::default()
            },
            cia::In {
                access: self.asked[1],
                flag: !drives.index,
                tick: std::mem::take(&mut self.line_due),
                ..cia::In::default()
            },
        ];
        for (n, pins) in ins.iter().enumerate() {
            if let Some((register, None)) = pins.access {
                self.answered[n] = self.cias[n].read(register, pins.pa, pins.pb);
            }
            self.cias[n].clock(pins);
        }
        self.asked = [None; 2];
        self.board.lines.ports = self.cias[0].out().interrupt;
        self.board.lines.external = self.cias[1].out().interrupt;
        self.drives.control(self.cias[1].out().pb);
    }

    /// The power light, which programs dim to say something (and which also turns the sound's filter off).
    pub fn power_light(&self) -> bool {
        self.cias[0].out().pa & 2 == 0
    }

    /// Everything brought up to a colour clock.
    fn advance(&mut self, to: u64) {
        while self.board.clocks < to {
            self.tick(None);
        }
    }

    /// The ROM shows at address 0 until the first CIA's lowest pin is driven low.
    fn overlaid(&self) -> bool {
        self.cias[0].out().pa & 1 != 0
    }

    /// An access by way of the chip bus: the word, and the clocks beyond the usual four.
    fn by_chip_bus(&mut self, cycle: Cycle, wanted: Access) -> (u16, u32) {
        // The bus is had in the second of the cycle's two colour clocks, or as soon after as nobody else wants it.
        let begun = cycle.clock.div_ceil(2);
        self.advance(begun + 1);
        loop {
            if let Some(word) = self.tick(Some(wanted)) {
                return (word, (self.board.clocks * 2 - cycle.clock - 4) as u32);
            }
        }
    }

    /// An access to the CIAs, which goes by the E clock.
    fn by_e_clock(&mut self, cycle: Cycle, write: Option<u16>) -> (u16, u32) {
        self.advance(cycle.clock.div_ceil(2) + 2);
        // The even one is on the lower half of the data bus; each is there when its own address line is low.
        let register = (cycle.address >> 8 & 15) as u8;
        let (first, second) = (cycle.address & 0x1000 == 0, cycle.address & 0x2000 == 0);
        if first && (write.is_none() || cycle.lower) {
            self.asked[0] = Some((register, write.map(|word| word as u8)));
        }
        if second && (write.is_none() || cycle.upper) {
            self.asked[1] = Some((register, write.map(|word| (word >> 8) as u8)));
        }
        let end = (self.board.clocks / E + 1) * E;
        self.advance(end);
        let low = if first { self.answered[0] } else { 0xFF };
        let high = if second { self.answered[1] } else { 0xFF };
        (u16::from_be_bytes([high, low]), (end * 2 - cycle.clock).saturating_sub(4) as u32)
    }

    /// The custom registers answer over the whole of the space slow RAM would be in, but for where it is.
    fn slow(&self, address: u32) -> Option<usize> {
        let at = (address - 0xC0_0000) as usize / 2;
        (at < self.slow.len()).then_some(at)
    }

    fn fast(&self, address: u32) -> Option<usize> {
        let at = address.wrapping_sub(FAST) as usize / 2;
        (self.placed && at < self.fast.len()).then_some(at)
    }

    fn rom_word(&self, address: u32) -> u16 {
        self.rom[(address as usize / 2) & (self.rom.len() - 1)]
    }

    /// A word looked at with nothing disturbed, for tests and the debugger.
    pub fn peek(&self, address: u32) -> u16 {
        match address & 0xFF_FFFE {
            a @ 0..=0x1F_FFFE => self.board.memory[(a as usize / 2) & (self.board.memory.len() - 1)],
            a @ 0xC0_0000..=0xD7_FFFE => self.slow(a).map_or(0xFFFF, |at| self.slow[at]),
            a @ 0xF8_0000..=0xFF_FFFE => self.rom_word(a),
            a => self.fast(a).map_or(0xFFFF, |at| self.fast[at]),
        }
    }
}

impl Bus for Hardware {
    fn read(&mut self, cycle: Cycle) -> Result<(u16, u32), BusError> {
        Ok(match cycle.address {
            a @ 0..=0x07_FFFF if self.overlaid() => (self.rom_word(a), 0),
            a @ 0..=0x1F_FFFF => self.by_chip_bus(cycle, Access::ReadMemory(a)),
            0xA0_0000..=0xBF_FFFF => self.by_e_clock(cycle, None),
            a @ 0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                let digit = self.clock.as_mut().map_or(0, |clock| clock.read(a as usize >> 2));
                (0xFFF0 | u16::from(digit), 0)
            }
            a @ 0xC0_0000..=0xDF_FFFF => match self.slow(a) {
                Some(at) => (self.slow[at], self.by_chip_bus(cycle, Access::ReadRegister(NONE)).1),
                None => self.by_chip_bus(cycle, Access::ReadRegister(a as u16 & 0x1FE)),
            },
            a @ (0xE0_0000..=0xE7_FFFF | 0xF8_0000..=0xFF_FFFF) => (self.rom_word(a), 0),
            // The chips have no part in a board's memory, so nothing's waited for.
            a if let Some(at) = self.fast(a) => (self.fast[at], 0),
            a @ 0xE8_0000..=0xE8_FFFF if !self.placed && !self.fast.is_empty() => (u16::from_be_bytes([board_says(self.fast.len() >> 19, a), 0xFF]), 0),
            // Nothing there.
            _ => (0xFFFF, 0),
        })
    }

    fn write(&mut self, cycle: Cycle, data: u16) -> Result<u32, BusError> {
        let bytes = if cycle.upper { 0xFF00 } else { 0 } | if cycle.lower { 0x00FF } else { 0 };
        Ok(match cycle.address {
            a @ 0..=0x1F_FFFF => self.by_chip_bus(cycle, Access::WriteMemory(a, data, bytes)).1,
            0xA0_0000..=0xBF_FFFF => self.by_e_clock(cycle, Some(data)).1,
            a @ 0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                if let Some(clock) = self.clock.as_mut().filter(|_| cycle.lower) {
                    clock.write(a as usize >> 2, data as u8);
                }
                0
            }
            a @ 0xC0_0000..=0xDF_FFFF => match self.slow(a) {
                Some(at) => {
                    self.slow[at] = self.slow[at] & !bytes | data & bytes;
                    self.by_chip_bus(cycle, Access::ReadRegister(NONE)).1
                }
                None => self.by_chip_bus(cycle, Access::WriteRegister(a as u16 & 0x1FE, data)).1,
            },
            a if let Some(at) = self.fast(a) => {
                self.fast[at] = self.fast[at] & !bytes | data & bytes;
                0
            }
            // It's always told the first place there is.
            0xE8_0048 if !self.fast.is_empty() => {
                self.placed = true;
                0
            }
            _ => 0,
        })
    }

    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.advance(clock / 2);
        self.level
    }

    fn acknowledge(&mut self, _level: u8, clock: u64) -> (Acknowledge, u32) {
        // An autovector is a cycle by the E clock too.
        let end = (clock.div_ceil(2) + 2).div_ceil(E) * E;
        (Acknowledge::Autovector, (end * 2 - clock).saturating_sub(4) as u32)
    }

    fn reset_devices(&mut self, clock: u64) {
        self.advance(clock / 2);
        self.board.reset();
        self.placed = false;
        self.cias = [Cia::default(); 2];
        self.keyboard = Keyboard::default();
    }
}
