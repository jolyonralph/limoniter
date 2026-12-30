//! An Amiga 1200: a 68EC020 at 14 MHz, two megabytes of chip RAM on a bus of 32 bits, the AA chips, Gayle with its port
//! for a hard disk, and the CIAs, keyboard, mouse, joysticks and floppy drives the older machines have. It can have a
//! board of fast RAM too.
//!
//! Or one of the big ones, with fast RAM on the motherboard and Gary and Ramsey in place of Gayle: an A3000, which has
//! the ECS chips, a 68030 and 68882 at 25 MHz and its disks on SCSI; an A3000+, which is that with AA and a signal
//! processor; or an A4000, which has AA, a 68EC030 or 68040 at 25 MHz and an IDE disk.
//!
//! The ROM is the person's own: nothing of Commodore's is here.

use super::big::{self, Big};
use super::board::{Access, Board};
use super::gayle::{self, Gayle};
use super::scsi::{Job, Scsi};
use crate::accelerator::{Accelerator, CardRom, Costs, Pace, board_says};
use crate::aaa::dsp;
use crate::agnus::Owner;
use crate::chip::{Chip, Set};
use crate::cia::{self, Cia};
use crate::debug::{Debugged, Look, Mark, Registers, byte_of, later, put_byte};
use crate::machine::drive::{Drive, Drives};
use crate::machine::keyboard::Keyboard;
use crate::reg::{COPINS, NONE};
use limoniter_m68030::{Bus, BusError, Cpu, Model, State, Width};

/// Its own processor's clocks in a colour clock: it runs from the same crystal.
pub const PER_CLOCK: u32 = 4;
/// Its fast RAM, if it has any, goes where the expansion's space for that begins.
const FAST: u32 = 0x20_0000;
/// Its own processor's clocks for an access of that, and of the ROM. (To be measured.)
const FAST_CLOCKS: u32 = 4;
const ROM_READ: u32 = 7;
/// The CIAs' clock, in colour clocks.
const E: u64 = 5;
/// As in the older machine (`crate::machine`): how long a hurried read waits, and how far it looks.
const HURRY: u16 = 1800;
const TURNS: usize = 2 * 6334 * 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Kind {
    A1200,
    A3000,
    A3000Plus,
    /// With a 68EC030, unless it's given a 68040 for its accelerator.
    A4000,
}

impl Kind {
    pub fn is_big(self) -> bool {
        self != Kind::A1200
    }

    /// Its hard disks are on SCSI.
    pub fn has_scsi(self) -> bool {
        matches!(self, Kind::A3000 | Kind::A3000Plus)
    }
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub ntsc: bool,
    /// The Kickstart: 512K.
    pub rom: Vec<u8>,
    /// Megabytes of chip RAM: 2, or 1 in an A3000.
    pub chip: usize,
    /// Megabytes of fast RAM: 0, 1, 2, 4 or 8; or 16 in a big one.
    pub fast: usize,
    /// A 68030 in place of its processor. The fast RAM is then that one's.
    pub accelerator: Option<Accelerator>,
    pub kind: Kind,
}

#[derive(limoniter_kept::Kept)]
pub struct Machine {
    pub cpu: Cpu,
    pub hardware: Hardware,
}

#[derive(limoniter_kept::Kept)]
pub struct Hardware {
    /// Every custom register the processor and the copper write, if anyone's looking.
    #[kept(skip)]
    pub log: Option<Vec<crate::machine::Wrote>>,
    pub board: Board,
    #[kept(skip)]
    rom: Vec<u32>,
    fast: Vec<u32>,
    /// The board with that has been told where it goes, or to be quiet.
    placed: bool,
    cias: [Cia; 2],
    asked: [Option<(u8, Option<u8>)>; 2],
    answered: [u8; 2],
    pub drives: Drives,
    pub gayle: Gayle,
    kind: Kind,
    /// A big one's own chips, in place of Gayle. (An A4000's IDE drive is Gayle's all the same.)
    big: Option<Big>,
    /// And its hard disks.
    pub scsi: Scsi,
    /// And its signal processor, whether it's running, and when it's next to be looked at.
    pub dsp: Option<Box<dsp::Card>>,
    dsp_runs: bool,
    dsp_due: u64,
    /// The clock with a battery, if there's one: the A1200's was on a board of its own.
    pub clock: Option<crate::rtc::Clock>,
    /// The accelerator's own ROM, if it has one, put there before the machine's first run.
    #[kept(skip)]
    pub card_rom: CardRom,
    hurry: Option<u16>,
    keyboard: Keyboard,
    pub fire: [bool; 2],
    frame_due: bool,
    line_due: bool,
    line: u16,
    pub pace: Pace,
    accelerator: Option<Accelerator>,
    /// The processor's clocks for a read of its fast RAM, a write, the ROM and Gayle.
    /// Of its fast RAM, of the ROM and what else is as slow, and of the hard disk's registers.
    costs: (Costs, u32, u32),
    /// When the chip bus next answers the processor, which is every two colour clocks.
    next_chip: u64,
    /// The sound as it's made, left and right, a pair a colour clock, if anyone's listening. As loud at most as the
    /// older machine's.
    #[kept(skip)]
    pub sound: Option<Vec<[i16; 2]>>,
    /// Bytes sent by the serial port.
    #[kept(skip)]
    pub serial: Vec<u8>,
}

impl Machine {
    pub fn new(setup: &Setup) -> Result<Machine, String> {
        if ![0x8_0000, 0x10_0000].contains(&setup.rom.len()) {
            return Err(format!("an A1200's Kickstart is 524,288 or 1,048,576 bytes long, and this is {}", setup.rom.len()));
        }
        if ![0, 1, 2, 4, 8].contains(&setup.fast) && !(setup.kind.is_big() && setup.fast == 16) {
            return Err(format!("a board has 1, 2, 4 or 8 megabytes, not {}", setup.fast));
        }
        if !matches!((setup.chip, setup.kind), (2, _) | (1, Kind::A3000)) {
            return Err(format!("{} megabytes of chip RAM won't go in this one", setup.chip));
        }
        let (big, plus) = (setup.kind.is_big(), setup.kind == Kind::A3000Plus);
        let colour = if setup.ntsc { 3_579_545 } else { 3_546_895 };
        let accelerator = setup.accelerator.or(big.then_some(Accelerator::m68030(25)));
        let mut hardware = Hardware {
            pace: accelerator.map_or(Pace::new(PER_CLOCK * colour, f64::from(colour)), |a| Pace::of(a, f64::from(colour))),
            accelerator,
            costs: Default::default(),
            log: None,
            board: Board::with(if setup.kind == Kind::A3000 { Set::Ecs } else { Set::Aa }, setup.ntsc, setup.chip),
            rom: setup.rom.as_chunks().0.iter().map(|&long| u32::from_be_bytes(long)).collect(),
            fast: vec![0; setup.fast << 18],
            placed: big,
            cias: [Cia::default(); 2],
            asked: [None; 2],
            answered: [0xFF; 2],
            drives: Drives::default(),
            gayle: Gayle::default(),
            big: big.then(|| Big::new(if setup.kind == Kind::A3000 { 0x0D } else { 0x0F }, plus)),
            kind: setup.kind,
            scsi: Scsi::default(),
            dsp: plus.then(|| Box::new(dsp::Card::new(f64::from(colour)).with_codec())),
            dsp_runs: false,
            dsp_due: 0,
            clock: None,
            card_rom: CardRom::default(),
            hurry: None,
            keyboard: Keyboard::default(),
            fire: [false; 2],
            frame_due: false,
            line_due: false,
            line: 0,
            next_chip: 0,
            sound: None,
            serial: Vec::new(),
        };
        hardware.price();
        let mut machine = Machine { cpu: Cpu::default(), hardware };
        machine.cpu.state = accelerator.map_or(State { model: Model::Ec020, ..State::default() }, Accelerator::processor);
        if setup.kind.has_scsi() && machine.cpu.state.model == Model::M68030 {
            machine.cpu.state.fpu = Some(Box::default());
        } else if setup.kind == Kind::A4000 && setup.accelerator.is_none() {
            machine.cpu.state.model = Model::Ec030;
        }
        machine.cpu.reset(&mut machine.hardware);
        Ok(machine)
    }

    /// On to the end of the frame being drawn.
    pub fn frame(&mut self) {
        // No longer than a tenth of a second, whatever a program does to the beam's counters.
        let end = self.hardware.board.clocks + 355_000;
        let mut before = self.hardware.board.alice.beam().0;
        while self.hardware.board.clocks < end {
            self.cpu.step(&mut self.hardware);
            if self.cpu.state.stopped && self.hardware.accelerator.is_some() {
                let next = self.hardware.pace.processor(self.hardware.board.clocks + 1).max(self.cpu.state.clock);
                self.hardware.pace.asleep += next - self.cpu.state.clock;
                self.cpu.state.clock = next;
            }
            self.hardware.advance(self.hardware.pace.board(self.cpu.state.clock));
            let line = self.hardware.board.alice.beam().0;
            if line < before {
                return;
            }
            before = line;
        }
    }

    /// The processor's rate; and, for one with no limit, how long the last frame took and should have, to set that by.
    pub fn megahertz(&self) -> f32 {
        self.hardware.pace.hz as f32 / 1e6
    }

    pub fn tune(&mut self, took: f64, meant: f64) {
        if self.hardware.accelerator.is_some_and(Accelerator::is_unlimited) {
            self.hardware.pace.tune(self.cpu.state.clock, took, meant);
            self.hardware.price();
        }
    }

    pub fn reset(&mut self) {
        self.hardware.reset_devices(self.cpu.state.clock);
        self.cpu.reset(&mut self.hardware);
    }

    /// A clock with a battery, or none, which gives its years as the Kickstart's own time would have them.
    pub fn set_clock(&mut self, clock: Option<crate::rtc::Clock>) {
        // Its version is the seventh word: 34 is Kickstart 1.3, and 36 the first of 2.
        let from_1900 = self.hardware.rom_long(0xF8_000C) >> 16 < 36;
        self.hardware.clock = clock.map(|mut clock| {
            clock.from_1900 = from_1900;
            clock
        });
    }

    /// A genlock fitted, or taken off: the beam goes by its video's, and the picture says which pixels it's to show the
    /// video in place of.
    pub fn set_genlock(&mut self, on: bool) {
        self.hardware.board.alice.genlock = on;
        self.hardware.board.lisa.genlock = on;
    }

    pub fn second_button(&mut self, port: usize, pressed: bool) {
        let bit = if port == 0 { 0x0400 } else { 0x4000 };
        let lines = &mut self.hardware.board.paula.pot_lines;
        *lines = if pressed { *lines | bit } else { *lines & !bit };
    }

    pub fn joystick(&mut self, [up, down, left, right]: [bool; 4]) {
        let pair = |first: bool, second: bool| u16::from(first) << 1 | u16::from(first != second);
        self.hardware.board.lisa.joy[1] = pair(left, up) << 8 | pair(right, down);
    }

    pub fn eject(&mut self, drive: usize) {
        if let Some(drive) = &mut self.hardware.drives.all[drive] {
            drive.eject();
        }
    }

    pub fn key(&mut self, code: u8, pressed: bool) {
        self.hardware.keyboard.key(code, pressed);
    }

    pub fn mouse(&mut self, across: i8, down: i8) {
        let counts = &mut self.hardware.board.lisa.joy[0];
        let [y, x] = counts.to_be_bytes();
        *counts = u16::from_be_bytes([y.wrapping_add_signed(down), x.wrapping_add_signed(across)]);
    }

    pub fn insert(&mut self, drive: usize, adf: &[u8]) -> Result<(), String> {
        self.hardware.drives.all[drive].get_or_insert_with(Drive::default).insert(adf)
    }
}

impl Debugged for Machine {
    fn registers(&self) -> Registers {
        later::registers(&self.cpu.state)
    }

    fn set_register(&mut self, which: usize, value: u32) {
        later::set_register(&mut self.cpu.state, which, value);
    }

    fn look(&self, address: u32) -> Option<u8> {
        let address = self.hardware.lines(address);
        let there = match address {
            0..=0x1F_FFFF | 0xF8_0000..=0xFF_FFFF => true,
            _ => self.hardware.fast(address).is_some(),
        };
        let long = self.cpu.state.held_data(address).or_else(|| there.then(|| self.hardware.peek(address))).or_else(|| self.hardware.card_rom.long(address));
        long.map(|long| byte_of(long, address))
    }

    fn change(&mut self, address: u32, byte: u8) -> bool {
        let address = self.hardware.lines(address);
        self.cpu.state.changed(address, byte);
        let Some(long) = self.hardware.memory(address) else { return false };
        put_byte(long, address, byte);
        true
    }

    fn chip_register(&self, offset: u16) -> Option<u32> {
        (offset < 0x200).then(|| self.hardware.board.register(offset).into())
    }

    fn one(&mut self, look: Option<&mut Look>) -> u8 {
        self.cpu.taken = 0;
        match look {
            Some(look) => self.cpu.step_watched(&mut self.hardware, look),
            None => self.cpu.step(&mut self.hardware),
        }
        if self.cpu.state.stopped && self.hardware.accelerator.is_some() {
            let next = self.hardware.pace.processor(self.hardware.board.clocks + 1).max(self.cpu.state.clock);
            self.hardware.pace.asleep += next - self.cpu.state.clock;
            self.cpu.state.clock = next;
        }
        self.hardware.advance(self.hardware.pace.board(self.cpu.state.clock));
        self.cpu.taken
    }

    fn mark(&self) -> Mark {
        Mark { began: self.hardware.board.clocks, line: self.hardware.board.alice.beam().0, last: 0 }
    }

    fn ended(&mut self, mark: &mut Mark) -> bool {
        let line = self.hardware.board.alice.beam().0;
        let before = std::mem::replace(&mut mark.line, line);
        line < before || self.hardware.board.clocks >= mark.began + 355_000
    }

    fn dsp(&mut self) -> Option<&mut dsp::Card> {
        self.hardware.dsp.as_deref_mut()
    }

    fn chips(&self) -> crate::debug::Chips {
        self.hardware.board.alice.now()
    }

    fn sent(&self) -> &[u8] {
        &self.hardware.serial
    }

    fn has_fpu(&self) -> bool {
        later::has_fpu(&self.cpu.state)
    }
}

/// A width's bytes in a longword at an address, as how far up they are and a mask of them there.
fn lane(address: u32, width: Width) -> (u32, u32) {
    let (bytes, mask) = match width {
        Width::Byte => (1, 0xFF),
        Width::Word => (2, 0xFFFF),
        Width::Long => (4, !0),
    };
    let up = (4 - bytes - (address & 3 & !(bytes - 1))) * 8;
    (up, mask << up)
}

impl Hardware {
    /// What each kind of access costs the processor at its present rate.
    fn price(&mut self) {
        let of_its_own = |clocks: u32| self.pace.clocks(f64::from(clocks) / f64::from(PER_CLOCK));
        self.costs = match self.accelerator {
            None => (Costs { read: FAST_CLOCKS, write: FAST_CLOCKS, line: FAST_CLOCKS * 4 }, ROM_READ, gayle::CLOCKS),
            Some(a) => {
                let fast = a.memory(self.pace.hz);
                // One with no limit has the ROM's contents in memory of its own.
                (fast, if a.is_unlimited() { fast.read } else { of_its_own(ROM_READ) }, of_its_own(gayle::CLOCKS))
            }
        };
    }

    /// One colour clock, and all that goes by in it.
    fn tick(&mut self, wanted: Option<Access>) -> Option<u32> {
        self.board.lines.disk_bit = self.drives.clock();
        let beam = self.board.alice.beam();
        let paula = self.board.paula.out();
        let (answer, out) = self.board.clock(wanted);
        let (writing, bit, speed) = self.board.paula.disk_out();
        if writing || self.drives.writing {
            self.drives.write(writing, bit, speed);
        }
        if self.drives.fast && (writing || self.board.paula.reading_disk()) {
            let left = self.hurry.get_or_insert(HURRY);
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.hurry = Some(u16::MAX);
                if writing {
                    self.board.rush_disk(|bit| self.drives.write(true, Some(bit), speed));
                } else {
                    self.board.hurry_disk(TURNS, || self.drives.next_bit());
                }
            }
        } else {
            self.hurry = None;
        }
        if let Some(sound) = &mut self.sound {
            let [a, b, c, d] = paula.sound;
            // Half from Paula and half from the signal processor's.
            let [left, right] = self.dsp.as_ref().and_then(|card| card.codec.as_ref()).map_or([0; 2], |codec| codec.sound);
            sound.push([a + d + left / 2, b + c + right / 2]);
        }
        if let Some(log) = &mut self.log {
            let written = match (out.owner, wanted, answer) {
                (Owner::Copper, ..) if out.rga != COPINS && out.rga != NONE => Some((true, out.rga, self.board.word(out.address))),
                (Owner::Free, Some(Access::WriteRegister(register, data)), Some(_)) => Some((false, register, data)),
                _ => None,
            };
            log.extend(written.map(|(copper, register, data)| crate::machine::Wrote { line: beam.0, clock: beam.1, copper, register, data }));
        }
        if let Some(word) = paula.serial {
            self.serial.push(word as u8);
        }
        let line = self.board.alice.beam().0;
        if line != self.line {
            self.line_due = true;
            self.frame_due |= line < self.line;
            self.line = line;
        }
        if self.board.clocks.is_multiple_of(E) {
            self.tick_cias();
        }
        answer
    }

    fn tick_cias(&mut self) {
        let drives = self.drives.lines();
        let fire = u8::from(!self.fire[0]) << 6 | u8::from(!self.fire[1]) << 7;
        let ins = [
            cia::In {
                access: self.asked[0],
                pa: drives.status & (fire | 0x3F),
                tick: std::mem::take(&mut self.frame_due),
                serial: self.keyboard.clock(self.cias[0].out().sending),
                ..cia::In::default()
            },
            cia::In { access: self.asked[1], flag: !drives.index, tick: std::mem::take(&mut self.line_due), ..cia::In::default() },
        ];
        for (n, pins) in ins.iter().enumerate() {
            if let Some((register, None)) = pins.access {
                self.answered[n] = self.cias[n].read(register, pins.pa, pins.pb);
            }
            self.cias[n].clock(pins);
        }
        self.asked = [None; 2];
        if self.kind.has_scsi() {
            self.scsi.clock(E as u32);
            while let Some((at, job)) = self.scsi.job() {
                self.move_blocks(at, job);
            }
        }
        let (level_2, level_6) = self.dsp.as_ref().map_or((false, false), |card| card.interrupts());
        self.board.lines.ports = self.cias[0].out().interrupt | if self.kind == Kind::A4000 { self.gayle.interrupting() } else { self.gayle.interrupt() } | self.scsi.interrupt() | level_2;
        self.board.lines.external = self.cias[1].out().interrupt | level_6;
        self.drives.control(self.cias[1].out().pb);
    }

    /// What the hard disks' DMA controller has for the memory, or wants from it.
    fn move_blocks(&mut self, at: u32, job: Job) {
        let up = |address: u32| 24 - (address & 3) * 8;
        match job {
            Job::Store(bytes) => {
                for (address, byte) in (at..).zip(bytes) {
                    if let Some(long) = self.memory(address) {
                        *long = *long & !(0xFF << up(address)) | u32::from(byte) << up(address);
                    }
                }
            }
            Job::Fetch(count) => {
                let bytes: Vec<u8> = (at..at + count).map(|address| self.memory(address).map_or(0xFF, |long| (*long >> up(address)) as u8)).collect();
                self.scsi.fetched(&bytes);
            }
        }
    }

    /// A longword of any memory there is.
    fn memory(&mut self, address: u32) -> Option<&mut u32> {
        match self.fast(address) {
            Some(at) => self.fast.get_mut(at),
            None => self.board.memory.get_mut(address as usize >> 2),
        }
    }

    /// Where the A4000's drive has what Gayle's has in its own place.
    fn big_port(&self, address: u32) -> Option<u32> {
        (self.kind == Kind::A4000 && (gayle::BIG_PORT..=gayle::BIG_PORT_END).contains(&address)).then_some(gayle::PORT | address & 0x101F)
    }

    pub fn power_light(&self) -> bool {
        self.cias[0].out().pa & 2 == 0
    }

    /// Everything brought up to a colour clock.
    pub(crate) fn advance(&mut self, to: u64) {
        while self.board.clocks < to {
            self.tick(None);
            if self.dsp_runs && self.board.clocks >= self.dsp_due {
                self.dsp_due = self.board.clocks + E;
                self.run_dsp(self.board.clocks as f64);
            }
        }
    }

    /// The signal processor on to one of the board's clocks. (Chosen: the chips' memory is as slow to it as it is to the
    /// processor, but it takes none of their turns.)
    fn run_dsp(&mut self, clocks: f64) {
        if let Some(card) = &mut self.dsp {
            card.run(clocks, (&mut self.fast, big::FAST_END, &mut self.board.memory, &self.rom));
            self.dsp_runs = card.running();
        }
    }

    /// The processor's clocks until the signal processor has done with the memory they share.
    #[inline(always)]
    fn after_dsp(&mut self, clock: u64) -> u32 {
        if !self.dsp_runs {
            return 0;
        }
        let now = self.pace.board_at(clock);
        self.run_dsp(now);
        self.dsp.as_ref().map_or(0, |card| self.pace.clocks(card.wait(now)))
    }

    fn dsp_register(&mut self, write: Option<u8>, clock: u64) -> u8 {
        self.advance(self.pace.board(clock));
        let now = self.pace.board_at(clock);
        if self.dsp_runs {
            self.run_dsp(now);
        }
        let Some(card) = &mut self.dsp else { return 0xFF };
        if let Some(control) = write {
            card.write(control, now);
            self.dsp_runs = card.running();
        }
        card.read()
    }

    fn overlaid(&self) -> bool {
        self.cias[0].out().pa & 1 != 0
    }

    /// An access by way of the chip bus: the longword, or register's word, and all the clocks it took.
    fn by_chip_bus(&mut self, clock: u64, wanted: Access) -> (u32, u32) {
        // It's asked for in the second of the processor's clocks, when the address is out.
        self.advance(self.pace.board_after(clock + 1).max(self.next_chip));
        loop {
            if let Some(data) = self.tick(Some(wanted)) {
                self.next_chip = self.board.clocks + 1;
                return (data, (self.pace.processor(self.board.clocks).saturating_sub(clock) as u32).max(3));
            }
        }
    }

    /// A word or byte of the CIAs, by their own clock.
    fn by_e_clock(&mut self, address: u32, width: Width, write: Option<u32>, clock: u64) -> (u32, u32) {
        self.advance(self.pace.board_after(clock + 1));
        let register = (address >> 8 & 15) as u8;
        // The first has the odd addresses and the second the even ones.
        let (odd, even) = (width != Width::Byte || address & 1 != 0, width != Width::Byte || address & 1 == 0);
        let (first, second) = (address & 0x1000 == 0 && odd, address & 0x2000 == 0 && even);
        if first {
            self.asked[0] = Some((register, write.map(|data| data as u8)));
        }
        if second {
            self.asked[1] = Some((register, write.map(|data| if width == Width::Byte { data } else { data >> 8 } as u8)));
        }
        while self.asked != [None; 2] {
            self.tick(None);
        }
        let low = if first { self.answered[0] } else { 0xFF };
        let high = if second { self.answered[1] } else { 0xFF };
        let word = u32::from(u16::from_be_bytes([high, low]));
        let data = match width {
            Width::Byte if address & 1 == 0 => word >> 8,
            Width::Byte => word & 0xFF,
            _ => word,
        };
        (data, (self.pace.processor(self.board.clocks).saturating_sub(clock) as u32).max(3))
    }

    /// A custom register, which a longword's access takes two of.
    fn register(&mut self, address: u32, width: Width, write: Option<u32>, clock: u64) -> (u32, u32) {
        let rga = (address & 0x1FE) as u16;
        if width == Width::Long {
            let (high, first) = self.register(address, Width::Word, write.map(|data| data >> 16), clock);
            let (low, second) = self.register(address | 2, Width::Word, write.map(|data| data & 0xFFFF), clock + u64::from(first));
            return (high << 16 | low, first + second);
        }
        // A byte written is on both halves of the word.
        let (data, clocks) = self.by_chip_bus(
            clock,
            match write {
                None => Access::ReadRegister(rga),
                Some(data) => Access::WriteRegister(rga, if width == Width::Byte { (data & 0xFF) as u16 * 0x101 } else { data as u16 }),
            },
        );
        (if width == Width::Byte && address & 1 == 0 { data >> 8 & 0xFF } else if width == Width::Byte { data & 0xFF } else { data & 0xFFFF }, clocks)
    }

    fn rom_long(&self, address: u32) -> u32 {
        self.rom[address as usize >> 2 & (self.rom.len() - 1)]
    }

    /// An address, of which an A1200's processor or an accelerator in it has only 24 lines.
    #[inline(always)]
    fn lines(&self, address: u32) -> u32 {
        if self.big.is_some() { address } else { address & 0xFF_FFFF }
    }

    /// Where in its fast RAM an address is.
    fn fast(&self, address: u32) -> Option<usize> {
        let from = if self.big.is_some() { big::FAST_END - self.fast.len() as u32 * 4 } else { FAST };
        let at = address.wrapping_sub(from) as usize >> 2;
        (self.placed && at < self.fast.len()).then_some(at)
    }

    /// A longword looked at with nothing disturbed.
    pub fn peek(&self, address: u32) -> u32 {
        let address = self.lines(address) & !3;
        match address {
            0..=0x1F_FFFF => self.board.memory[self.board.long(address)],
            0xF8_0000..=0xFF_FFFF => self.rom_long(address),
            _ => self.fast(address).map_or(!0, |at| self.fast[at]),
        }
    }
}

impl Bus for Hardware {
    fn read(&mut self, address: u32, width: Width, _function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        let address = self.lines(address);
        let (up, mask) = lane(address, width);
        let part = |long: u32| (long & mask) >> up;
        if let Some(at) = self.fast(address) {
            let wait = self.after_dsp(clock);
            return Ok((part(self.fast[at]), self.costs.0.read + wait));
        }
        Ok(match address {
            0..0x20_0000 if self.overlaid() => (part(self.rom_long(address | 0xF8_0000)), self.costs.1),
            0..0x20_0000 => {
                let (long, clocks) = self.by_chip_bus(clock, Access::ReadMemory(address));
                (part(long), clocks)
            }
            0xBF_C000..=0xBF_FFFF if width == Width::Long => {
                let (high, first) = self.by_e_clock(address, Width::Word, None, clock);
                let (low, second) = self.by_e_clock(address | 2, Width::Word, None, clock + u64::from(first));
                (high << 16 | low, first + second)
            }
            0xBF_C000..=0xBF_FFFF => self.by_e_clock(address, width, None, clock),
            0xDD_005C..=0xDD_005F if self.dsp.is_some() => (part(u32::from(self.dsp_register(None, clock))), self.costs.1),
            gayle::BIG_INTERRUPT..=0xDD_3021 if self.kind == Kind::A4000 => {
                self.advance(self.pace.board(clock));
                (part(u32::from(self.gayle.interrupting()) << 31), self.costs.2)
            }
            a if let Some(at) = self.big_port(a) => {
                self.advance(self.pace.board(clock));
                (self.gayle.read(at, width), self.costs.2)
            }
            0xDD_0000..=0xDD_FFFF if self.kind.has_scsi() => {
                self.advance(self.pace.board(clock));
                (part(self.scsi.read(address, mask)), self.costs.1)
            }
            0xDE_0000..=0xDE_FFFF if let Some(big) = &mut self.big => {
                let from = address & !3;
                (part(u32::from_be_bytes(std::array::from_fn(|n| if mask >> (24 - 8 * n) & 0xFF != 0 { big.read(from + n as u32) } else { 0 }))), self.costs.1)
            }
            gayle::PORT..=gayle::PORT_END | gayle::IDENTITY if self.big.is_none() => {
                self.advance(self.pace.board(clock));
                (self.gayle.read(address, width), self.costs.2)
            }
            0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                let digit = self.clock.as_mut().map_or(0, |clock| clock.read(address as usize >> 2));
                (part(0xFFF0_FFF0 | (u32::from(digit) * 0x1_0001)), self.costs.1)
            }
            0xDF_F000..=0xDF_FFFF => self.register(address, width, None, clock),
            0xE8_0000..=0xE8_FFFF if !self.placed && !self.fast.is_empty() => {
                let says = [0, 1, 2, 3].map(|n| board_says(self.fast.len() >> 18, address & 0xFC | n));
                (part(u32::from_be_bytes([says[0], says[0], says[2], says[2]])), self.costs.1)
            }
            0xF0_0000..=0xF7_FFFF if let Some(long) = self.card_rom.long(address) => (part(long), self.costs.1),
            0xE0_0000..=0xE7_FFFF | 0xF8_0000..=0xFF_FFFF => (part(self.rom_long(address)), self.costs.1),
            // Nothing there.
            _ => (0, self.costs.1),
        })
    }

    fn write(&mut self, address: u32, width: Width, data: u32, _function: u8, clock: u64) -> Result<u32, BusError> {
        let address = self.lines(address);
        let (up, mask) = lane(address, width);
        if let Some(at) = self.fast(address) {
            let wait = self.after_dsp(clock);
            self.fast[at] = self.fast[at] & !mask | data << up & mask;
            return Ok(self.costs.0.write + wait);
        }
        Ok(match address {
            0..0x20_0000 => self.by_chip_bus(clock, Access::WriteMemory(address, data << up, mask)).1,
            0xBF_C000..=0xBF_FFFF if width == Width::Long => {
                let first = self.by_e_clock(address, Width::Word, Some(data >> 16), clock).1;
                first + self.by_e_clock(address | 2, Width::Word, Some(data & 0xFFFF), clock + u64::from(first)).1
            }
            0xBF_C000..=0xBF_FFFF => self.by_e_clock(address, width, Some(data), clock).1,
            0xDD_0080 if self.dsp.is_some() => {
                self.dsp_register(Some((data << up >> 24) as u8), clock);
                self.costs.1
            }
            a if let Some(at) = self.big_port(a) => {
                self.advance(self.pace.board(clock));
                self.gayle.write(at, width, data);
                self.costs.2
            }
            0xDD_0000..=0xDD_FFFF if self.kind.has_scsi() => {
                self.advance(self.pace.board(clock));
                self.scsi.write(address, data << up, mask);
                self.costs.1
            }
            0xDE_0000..=0xDE_FFFF if let Some(big) = &mut self.big => {
                for (n, byte) in (data << up).to_be_bytes().into_iter().enumerate().filter(|(n, _)| mask >> (24 - 8 * n) & 0xFF != 0) {
                    big.write((address & !3) + n as u32, byte);
                }
                self.costs.1
            }
            gayle::PORT..=gayle::PORT_END | gayle::IDENTITY if self.big.is_none() => {
                self.advance(self.pace.board(clock));
                self.gayle.write(address, width, data);
                self.costs.2
            }
            0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                if let Some(clock) = self.clock.as_mut().filter(|_| mask & 0x000F_000F != 0) {
                    let long = data << up;
                    clock.write(address as usize >> 2, (if mask & 15 != 0 { long } else { long >> 16 }) as u8);
                }
                self.costs.1
            }
            0xDF_F000..=0xDF_FFFF => self.register(address, width, Some(data), clock).1,
            // The board's told its place, which is always the first one. It can't be told to be quiet.
            0xE8_0048 => {
                self.placed = true;
                self.costs.1
            }
            _ => self.costs.1,
        })
    }

    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        if let Some(at) = self.fast(self.lines(address)) {
            // It's from a multiple of sixteen, and so is the memory.
            let wait = self.after_dsp(clock);
            return Ok((std::array::from_fn(|n| self.fast[at + n]), self.costs.0.line + wait));
        }
        let (mut line, mut took) = ([0; 4], 0);
        for (n, long) in line.iter_mut().enumerate() {
            let (value, clocks) = self.read(address + n as u32 * 4, Width::Long, function, clock + u64::from(took))?;
            *long = value;
            took += clocks;
        }
        Ok((line, took))
    }

    fn write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError> {
        if let Some(at) = self.fast(self.lines(address)) {
            let wait = self.after_dsp(clock);
            self.fast[at..at + 4].copy_from_slice(line);
            return Ok(self.costs.0.line + wait);
        }
        let mut took = 0;
        for (n, long) in line.iter().enumerate() {
            took += self.write(address + n as u32 * 4, Width::Long, *long, function, clock + u64::from(took))?;
        }
        Ok(took)
    }

    fn cacheable(&self, address: u32) -> bool {
        // The processor has only a cache for instructions, and Gayle keeps the chips' and devices' places out of it.
        // An accelerator's has one for data too, so it keeps what the chips write to out as well.
        let address = self.lines(address);
        !matches!(address, 0xA0_0000..=0xDF_FFFF | 0xE8_0000..=0xEF_FFFF) && (self.accelerator.is_none() || address >= FAST)
    }

    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.advance(self.pace.board(clock));
        self.board.paula.out().level
    }

    fn acknowledge(&mut self, _level: u8, _clock: u64) -> u32 {
        // AVEC answers at once.
        4
    }

    fn reset_devices(&mut self, clock: u64) {
        self.advance(self.pace.board(clock));
        self.board.reset();
        self.gayle.reset();
        if let Some(big) = &mut self.big {
            big.reset();
            self.scsi.reset();
            if let Some(card) = &mut self.dsp {
                card.write(0, self.pace.board_at(clock));
                self.dsp_runs = false;
            }
        }
        self.placed = self.big.is_some();
        self.cias = [Cia::default(); 2];
        self.keyboard = Keyboard::default();
    }
}
