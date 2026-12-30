//! A whole AAA Amiga of the cheaper kind Commodore meant to sell: a 68EC030 at 25 MHz, four megabytes of video RAM
//! on the chip bus and four of its own, with the CIAs, keyboard, mouse, joysticks and floppy drives the older
//! machines have. None was ever made, so what the document leaves to whoever builds one is chosen here: the
//! processor's memory is where the A3000's is, and what a new start-up ROM would do first is done by `start_monitor`.

use super::andrea::Owner;
use super::board::{Access, Board};
use super::dsp;
use super::harddisk::HardDisk;
use crate::accelerator::{Accelerator, CardRom, Costs, Pace};
use crate::chip::Chip;
use crate::cia::{self, Cia};
use crate::debug::{Debugged, Look, Mark, Registers, byte_of, later, put_byte};
use crate::machine::drive::{Drive, Drives};
use crate::machine::keyboard::Keyboard;
use limoniter_m68030::{Bus, BusError, Cpu, Width};

/// The processor's rate, unless it has an accelerator.
pub const PROCESSOR: u32 = 25_000_000;
/// Its own memory: where, and how much.
const FAST_END: u32 = 0x0800_0000;
/// Processor clocks for an access of its memory, which 80 ns RAM without its paged mode gives, and of the ROM.
const FAST_READ: u32 = 5;
const FAST_WRITE: u32 = 4;
const ROM_READ: u32 = 8;
/// The CIAs' clock, in BUSCLKs.
const E: u64 = 20;
/// As in the older machine (`crate::machine`): how long a hurried read waits, and how far it looks.
const HURRY: u16 = 1800;
const TURNS: usize = 2 * 6334 * 16;

#[derive(Clone, Debug)]
pub struct Setup {
    pub ntsc: bool,
    /// The Kickstart: 256K, 512K or 1M, whose first half is at $E00000. Any of the older machines' will do.
    pub rom: Vec<u8>,
    /// More of it, at $F00000, where Kickstart 2 and later look for modules too: up to 512K, or nothing.
    pub extension: Vec<u8>,
    /// Megabytes of the processor's own memory: 4 or 8, which end at $08000000.
    pub fast: usize,
    /// A 68030 at another rate than 25 MHz, with its MMU and faster memory.
    pub accelerator: Option<Accelerator>,
    /// A DSP3210 beside it.
    pub dsp: bool,
}

#[derive(limoniter_kept::Kept)]
pub struct Machine {
    pub cpu: Cpu,
    pub hardware: Hardware,
}

#[derive(limoniter_kept::Kept)]
pub struct Hardware {
    pub board: Board,
    #[kept(skip)]
    rom: Vec<u32>,
    /// As long as its place is, or empty.
    #[kept(skip)]
    extension: Vec<u32>,
    fast: Vec<u32>,
    cias: [Cia; 2],
    asked: [Option<(u8, Option<u8>)>; 2],
    answered: [u8; 2],
    pub drives: Drives,
    /// At $D80000, if there's one.
    pub disk: Option<HardDisk>,
    /// At $D80100, always there.
    pub cd: super::cdrom::CdRom,
    /// The accelerator's own ROM, if it has one, put there before the machine's first run.
    #[kept(skip)]
    pub card_rom: CardRom,
    /// The clock with a battery, if there's one. (Chosen: the same as the older Amigas'.)
    pub clock: Option<crate::rtc::Clock>,
    hurry: Option<u16>,
    /// A bit from the drives that Mary hasn't had her turn to take.
    later: Option<bool>,
    keyboard: Keyboard,
    pub fire: [bool; 2],
    frame_due: bool,
    line_due: bool,
    frames: u64,
    raster: u16,
    /// The next clock of the CIAs, in BUSCLKs.
    next_e: u64,
    colour_clocks: u64,
    /// The sound as it's made, left and right, a pair a colour clock, if anyone's listening. As loud at most as the
    /// older machine's.
    #[kept(skip)]
    pub sound: Option<Vec<[i16; 2]>>,
    /// Bytes sent by the first serial port.
    #[kept(skip)]
    pub serial: Vec<u8>,
    /// Bus cycles each owner has had, for tests and the debugger: free, processor, graphics, sprites, copper, blitter
    /// and the rest.
    pub cycles: [u64; 7],
    /// The processor's clock beside BUSCLK.
    pub pace: Pace,
    accelerator: Option<Accelerator>,
    /// The signal processor, if there's one, and whether it's doing anything.
    pub dsp: Option<Box<dsp::Card>>,
    dsp_runs: bool,
    /// The board's clock by which it's next to be brought up to the rest, if the processor doesn't use memory before.
    dsp_due: u64,
    /// The processor's clocks for a read of its memory, a write, and the ROM.
    /// Of its fast RAM, and of the ROM and what else is as slow.
    costs: (Costs, u32),
}

impl Machine {
    pub fn new(setup: &Setup) -> Result<Machine, String> {
        if ![0x4_0000, 0x8_0000, 0x10_0000].contains(&setup.rom.len()) {
            return Err(format!("a Kickstart is 262,144, 524,288 or 1,048,576 bytes long, and this is {}", setup.rom.len()));
        }
        if setup.extension.len() > 0x8_0000 {
            return Err(format!("there's room for 524,288 bytes of extension ROM, and this is {}", setup.extension.len()));
        }
        if ![4, 8, 16].contains(&setup.fast) {
            return Err(format!("the processor's memory is 4, 8 or 16 MB, and this is {}", setup.fast));
        }
        let mut extension: Vec<u32> = setup.extension.chunks(4).map(|long| long.iter().zip([24, 16, 8, 0]).map(|(&byte, up)| u32::from(byte) << up).sum()).collect();
        if !extension.is_empty() {
            extension.resize(0x2_0000, !0);
        }
        let mut board = Board::new(setup.ntsc, 4);
        board.start_monitor();
        let bus_rate = f64::from(board.bus_rate);
        let mut hardware = Hardware {
            rom: setup.rom.as_chunks().0.iter().map(|&long| u32::from_be_bytes(long)).collect(),
            extension,
            fast: vec![0; setup.fast << 18],
            cias: [Cia::default(); 2],
            asked: [None; 2],
            answered: [0xFF; 2],
            // It comes with one for high-density disks.
            drives: Drives::with(Drive::new(true)),
            disk: None,
            cd: super::cdrom::CdRom::at(if setup.ntsc { 3_579_545 } else { 3_546_895 }),
            card_rom: CardRom::default(),
            clock: None,
            hurry: None,
            later: None,
            keyboard: Keyboard::default(),
            fire: [false; 2],
            frame_due: false,
            line_due: false,
            frames: 0,
            raster: 0,
            next_e: board.busclks + E,
            colour_clocks: board.busclks / 4,
            sound: None,
            serial: Vec::new(),
            cycles: [0; 7],
            pace: setup.accelerator.map_or(Pace::new(PROCESSOR, bus_rate), |a| Pace::of(a, bus_rate)),
            accelerator: setup.accelerator,
            dsp: setup.dsp.then(|| Box::new(dsp::Card::new(bus_rate))),
            dsp_runs: false,
            dsp_due: 0,
            costs: Default::default(),
            board,
        };
        hardware.price();
        let mut machine = Machine { cpu: Cpu::default(), hardware };
        if let Some(accelerator) = setup.accelerator {
            machine.cpu.state = accelerator.processor();
        }
        machine.cpu.state.clock = machine.hardware.processor_clock();
        machine.cpu.reset(&mut machine.hardware);
        Ok(machine)
    }

    /// On to the end of the frame being drawn.
    pub fn frame(&mut self) {
        let frames = self.hardware.board.frames;
        // No longer than a tenth of a second, whatever a program does to the beam's counters.
        let end = self.cpu.state.clock + u64::from(self.hardware.pace.hz) / 10;
        while self.hardware.board.frames == frames && self.cpu.state.clock < end {
            // A stopped one's steps are short, so it's looked at more often.
            let on = if self.cpu.state.stopped && self.hardware.accelerator.is_some() { 4 } else { 200 };
            self.cpu.run(&mut self.hardware, self.cpu.state.clock + on);
            if self.cpu.state.stopped && self.hardware.accelerator.is_some() {
                let woken = self.hardware.doze((self.cpu.state.sr >> 8 & 7) as u8);
                let next = self.hardware.pace.processor(woken).max(self.cpu.state.clock);
                self.hardware.pace.asleep += next - self.cpu.state.clock;
                self.cpu.state.clock = next;
            }
            self.hardware.advance(self.cpu.state.clock);
        }
        self.hardware.board.catch_up();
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

    /// Starts a program with no Kickstart, from an entry so many bytes into it. As a Kickstart would, it first puts
    /// the ROM away from where memory begins.
    pub fn start_program(&mut self, program: &[u8], entry: u32) {
        const AT: u32 = 0x07D0_0000;
        let away: [u16; 11] = [0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, 0x4EF9, (AT >> 16) as u16, entry as u16];
        self.hardware.poke(AT - 0x100, &away.map(u16::to_be_bytes).concat());
        self.hardware.poke(AT, program);
        let state = &mut self.cpu.state;
        (state.halted, state.pc, state.r[15], state.sr) = (false, AT - 0x100, AT + 0x8_0000, 0x2700);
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
        self.hardware.board.andrea.genlock = on;
        self.hardware.board.monica.genlock = on;
    }

    pub fn second_button(&mut self, port: usize, pressed: bool) {
        let bit = if port == 0 { 0x0400 } else { 0x4000 };
        let lines = &mut self.hardware.board.mary.pot_lines;
        *lines = if pressed { *lines | bit } else { *lines & !bit };
    }

    pub fn joystick(&mut self, [up, down, left, right]: [bool; 4]) {
        let pair = |first: bool, second: bool| u16::from(first) << 1 | u16::from(first != second);
        self.hardware.board.mary.joy[1] = pair(left, up) << 8 | pair(right, down);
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
        let counts = &mut self.hardware.board.mary.joy[0];
        let [y, x] = counts.to_be_bytes();
        *counts = u16::from_be_bytes([y.wrapping_add_signed(down), x.wrapping_add_signed(across)]);
    }

    pub fn insert(&mut self, drive: usize, adf: &[u8]) -> Result<(), String> {
        self.hardware.drives.all[drive].get_or_insert_with(|| Drive::new(true)).insert(adf)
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
        let there = match address {
            0..0x40_0000 | 0xF8_0000..=0xFF_FFFF => true,
            0xF0_0000..=0xF7_FFFF => !self.hardware.extension.is_empty(),
            _ => self.hardware.fast_long(address).is_some(),
        };
        let long = self.cpu.state.held_data(address).or_else(|| there.then(|| self.hardware.peek(address))).or_else(|| self.hardware.card_rom.long(address));
        long.map(|long| byte_of(long, address))
    }

    fn change(&mut self, address: u32, byte: u8) -> bool {
        self.cpu.state.changed(address, byte);
        let long = match self.hardware.fast_long(address) {
            Some(at) => self.hardware.fast.get_mut(at),
            None => self.hardware.board.memory.get_mut(address as usize >> 2),
        };
        let Some(long) = long else { return false };
        put_byte(long, address, byte);
        true
    }

    fn chip_register(&self, offset: u16) -> Option<u32> {
        (offset < 0x1000).then(|| self.hardware.board.register(offset))
    }

    fn one(&mut self, look: Option<&mut Look>) -> u8 {
        self.cpu.taken = 0;
        match look {
            Some(look) => self.cpu.step_watched(&mut self.hardware, look),
            None => self.cpu.step(&mut self.hardware),
        }
        if self.cpu.state.stopped && self.hardware.accelerator.is_some() {
            let woken = self.hardware.doze((self.cpu.state.sr >> 8 & 7) as u8);
            let next = self.hardware.pace.processor(woken).max(self.cpu.state.clock);
            self.hardware.pace.asleep += next - self.cpu.state.clock;
            self.cpu.state.clock = next;
        }
        self.hardware.advance(self.cpu.state.clock);
        self.cpu.taken
    }

    fn mark(&self) -> Mark {
        Mark { began: self.hardware.board.frames, line: 0, last: self.cpu.state.clock + u64::from(self.hardware.pace.hz) / 10 }
    }

    fn ended(&mut self, mark: &mut Mark) -> bool {
        // By the clock too, as `frame` goes: a program can keep the beam from ever getting there.
        let over = self.hardware.board.frames != mark.began || self.cpu.state.clock >= mark.last;
        if over {
            self.hardware.board.catch_up();
        }
        over
    }

    fn dsp(&mut self) -> Option<&mut dsp::Card> {
        self.hardware.dsp.as_deref_mut()
    }

    fn chips(&self) -> crate::debug::Chips {
        self.hardware.board.andrea.now()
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

/// Memory from an address on, the processor's own or video RAM, for a drive to write to.
fn memory_from<'a>(fast: &'a mut [u32], video: &'a mut [u32], address: u32) -> &'a mut [u32] {
    let from = FAST_END - fast.len() as u32 * 4;
    let (memory, at) = if (from..FAST_END).contains(&address) { (fast, address - from) } else { (video, address) };
    memory.get_mut(at as usize >> 2..).unwrap_or_default()
}

impl Hardware {
    /// The processor's clock as the present bus cycle begins, rounded up.
    fn processor_clock(&self) -> u64 {
        self.pace.processor(self.board.busclks)
    }

    /// What each kind of access costs the processor at its present rate.
    fn price(&mut self) {
        self.costs = match self.accelerator {
            None => (Costs { read: FAST_READ, write: FAST_WRITE, line: FAST_READ * 4 }, ROM_READ),
            Some(a) => {
                let fast = a.memory(self.pace.hz);
                // The ROM takes as long as ever, but for one with no limit, which has its contents in memory of its own.
                let rom = (u64::from(ROM_READ) * u64::from(self.pace.hz)).div_ceil(u64::from(PROCESSOR)) as u32;
                (fast, if a.is_unlimited() { fast.read } else { rom })
            }
        };
    }

    /// One bus cycle, and all that goes by in it.
    fn tick(&mut self, wanted: Option<Access>) -> Option<[u32; 4]> {
        // The colour clocks of the last cycle for the drives, whose bits are seven or more apart.
        let clocks = self.board.busclks / 4;
        let mut bit = self.later.take();
        let mut digital = None;
        self.drives.set_doubled(self.board.mary.doubled());
        while self.colour_clocks < clocks {
            self.colour_clocks += 1;
            if let Some(next) = self.drives.clock() {
                // Mary takes one in a bus cycle, so a second waits for the next.
                if bit.is_none() { bit = Some(next) } else { self.later = Some(next) }
            }
            let disc = if self.cd.busy() { self.cd.clock() } else { [0; 2] };
            digital = digital.or(self.cd.sent());
            if let Some(sound) = &mut self.sound {
                let own = self.board.mary.sound();
                sound.push([0, 1].map(|side| own[side] / 2 + disc[side] / 2));
            }
            if let Some(left) = &mut self.hurry {
                *left = left.saturating_sub(1);
            }
        }
        // The one input: with the CD drive on it, the floppies aren't.
        if self.cd.reading() {
            self.cd.step(self.board.busclks);
        }
        self.board.lines.disk_bit = bit.filter(|_| !self.cd.linked());
        self.board.lines.digital = digital;
        let (answer, out) = self.board.clock(wanted);
        self.cycles[match out.owner {
            Owner::Free => 0,
            Owner::Processor => 1,
            Owner::Graphics(_) => 2,
            Owner::Sprite(_) => 3,
            Owner::Copper => 4,
            Owner::Blitter => 5,
            _ => 6,
        }] += 1;
        let (writing, bits, speed) = self.board.mary.disk_out();
        if writing || self.drives.writing {
            for bit in bits.into_iter().flatten() {
                self.drives.write(true, Some(bit), speed);
            }
            self.drives.write(writing, None, speed);
        }
        if self.drives.fast && (writing || self.board.mary.reading_disk() && !self.cd.linked()) {
            if *self.hurry.get_or_insert(HURRY) == 0 {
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
        if let Some(word) = self.board.mary.sent()[0] {
            self.serial.push(word as u8);
        }
        if self.board.frames != self.frames {
            (self.frames, self.frame_due) = (self.board.frames, true);
        }
        let raster = self.board.andrea.raster();
        if raster != self.raster {
            (self.raster, self.line_due) = (raster, true);
        }
        if self.board.busclks >= self.next_e {
            self.next_e += E;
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
        let (level_2, level_6) = self.dsp.as_ref().map_or((false, false), |card| card.interrupts());
        self.board.lines.ports = self.cias[0].out().interrupt || level_2 || self.cd.asking();
        self.board.lines.external = self.cias[1].out().interrupt || level_6;
        self.drives.control(self.cias[1].out().pb);
    }

    pub fn power_light(&self) -> bool {
        self.cias[0].out().pa & 2 == 0
    }

    /// Everything brought up to one of the processor's clocks.
    pub(crate) fn advance(&mut self, clock: u64) {
        let to = self.pace.board(clock);
        while self.board.busclks < to {
            self.tick(None);
        }
        // It's looked at no oftener than the CIAs, which are how it asks the processor for anything.
        if self.dsp_runs && self.board.busclks >= self.dsp_due {
            self.dsp_due = self.board.busclks + E;
            self.run_dsp(self.pace.board_at(clock));
        }
    }

    /// All but the processor, which is stopped, until an interrupt above its mask or a while has gone by; to which of the
    /// board's clocks.
    fn doze(&mut self, mask: u8) -> u64 {
        let (until, frames) = (self.board.busclks + 400, self.board.frames);
        loop {
            self.tick(None);
            if self.dsp_runs && self.board.busclks >= self.dsp_due {
                self.dsp_due = self.board.busclks + E;
                self.run_dsp(self.board.busclks as f64);
            }
            if self.board.mary.level > mask || self.board.frames != frames || self.board.busclks >= until {
                return self.board.busclks;
            }
        }
    }

    /// The signal processor on to one of the board's clocks.
    fn run_dsp(&mut self, busclks: f64) {
        if let Some(card) = &mut self.dsp {
            card.run(busclks, (&mut self.fast, FAST_END, &mut self.board.memory, &self.rom));
            self.dsp_runs = card.running();
        }
    }
    /// The processor's clocks until the signal processor has done with the memory.
    #[cold]
    fn after_dsp(&mut self, clock: u64) -> u32 {
        let now = self.pace.board_at(clock);
        self.run_dsp(now);
        self.dsp.as_ref().map_or(0, |card| self.pace.clocks(card.wait(now)))
    }
    fn dsp_register(&mut self, write: Option<u8>, clock: u64) -> u8 {
        self.advance(clock);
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

    /// An access by way of the chip bus: the longword, and all the clocks it took.
    fn by_chip_bus(&mut self, clock: u64, wanted: Access) -> (u32, u32) {
        // It's asked for in the second of the processor's clocks, when the address is out.
        self.advance(clock + 1);
        loop {
            if let Some(data) = self.tick(Some(wanted)) {
                return (data[0], (self.processor_clock().saturating_sub(clock) as u32).max(3));
            }
        }
    }

    /// A word or byte of the CIAs, by their own clock.
    fn by_e_clock(&mut self, address: u32, width: Width, write: Option<u32>, clock: u64) -> (u32, u32) {
        self.advance(clock + 1);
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
        (data, (self.processor_clock().saturating_sub(clock) as u32).max(3))
    }

    /// A custom register: words up to $200, which a longword's access takes two of, and longwords above.
    fn register(&mut self, address: u32, width: Width, write: Option<u32>, clock: u64) -> (u32, u32) {
        let rga = (address & 0xFFE) as u16;
        if rga >= 0x200 {
            let (up, mask) = lane(address, width);
            let wanted = match write {
                None => Access::ReadRegister(rga & 0xFFC),
                Some(data) => Access::WriteRegister(rga & 0xFFC, data << up),
            };
            let (data, clocks) = self.by_chip_bus(clock, wanted);
            return ((data & mask) >> up, clocks);
        }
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
                Some(data) => Access::WriteRegister(rga, if width == Width::Byte { (data & 0xFF) * 0x101 } else { data & 0xFFFF }),
            },
        );
        (if width == Width::Byte && address & 1 == 0 { data >> 8 & 0xFF } else if width == Width::Byte { data & 0xFF } else { data & 0xFFFF }, clocks)
    }

    /// A longword to the hard disk's port, and the clocks the processor waits for what it asks.
    fn disk_register(&mut self, address: u32, data: u32) -> u32 {
        let Some(disk) = &mut self.disk else { return 0 };
        let Some(job) = disk.set(address, data) else { return 0 };
        disk.work(&job, memory_from(&mut self.fast, &mut self.board.memory, job.address))
    }

    /// Which longword of the processor's own memory has an address in it, if one has.
    #[inline(always)]
    fn fast_long(&self, address: u32) -> Option<usize> {
        let at = (address.wrapping_sub(FAST_END) as usize >> 2).wrapping_sub((1 << 30) - self.fast.len());
        (at < self.fast.len()).then_some(at)
    }

    fn rom_long(&self, address: u32) -> u32 {
        self.rom[address as usize >> 2 & (self.rom.len() - 1)]
    }

    /// A longword looked at with nothing disturbed.
    pub fn peek(&self, address: u32) -> u32 {
        match address & !3 {
            a @ 0..0x40_0000 => self.board.memory[a as usize >> 2],
            a @ 0xF8_0000..=0xFF_FFFF => self.rom_long(a),
            a @ 0xF0_0000..=0xF7_FFFF if !self.extension.is_empty() => self.extension[(a - 0xF0_0000) as usize >> 2],
            a if let Some(at) = self.fast_long(a) => self.fast[at],
            _ => !0,
        }
    }

    /// Puts a program in the processor's memory, for tests.
    pub fn poke(&mut self, address: u32, bytes: &[u8]) {
        for (i, &byte) in bytes.iter().enumerate() {
            let at = address + i as u32;
            let (up, mask) = lane(at, Width::Byte);
            let long = if let Some(at) = self.fast_long(at) { &mut self.fast[at] } else { &mut self.board.memory[at as usize >> 2 & 0xF_FFFF] };
            *long = *long & !mask | u32::from(byte) << up;
        }
    }
}

impl Bus for Hardware {
    fn read(&mut self, address: u32, width: Width, _function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        let wait = if self.dsp_runs { self.after_dsp(clock) } else { 0 };
        let (up, mask) = lane(address, width);
        let part = |long: u32| (long & mask) >> up;
        Ok(match address {
            a if let Some(at) = self.fast_long(a) => (part(self.fast[at]), self.costs.0.read + wait),
            a @ 0..0x08_0000 if self.overlaid() => (part(self.rom_long(a | 0xF8_0000)), self.costs.1),
            a @ 0..0x40_0000 => {
                let (long, clocks) = self.by_chip_bus(clock, Access::Read { address: a & !3, burst: false });
                (part(long), clocks)
            }
            0xBF_C000..=0xBF_FFFF if width == Width::Long => {
                let (high, first) = self.by_e_clock(address, Width::Word, None, clock);
                let (low, second) = self.by_e_clock(address | 2, Width::Word, None, clock + u64::from(first));
                (high << 16 | low, first + second)
            }
            0xBF_C000..=0xBF_FFFF => self.by_e_clock(address, width, None, clock),
            0xDF_F000..=0xDF_FFFF => self.register(address, width, None, clock),
            a @ 0xE0_0000..=0xF7_FFFF if let Some(long) = self.card_rom.long(a) => (part(long), self.costs.1),
            a @ (0xE0_0000..=0xE7_FFFF | 0xF8_0000..=0xFF_FFFF) => (part(self.rom_long(a)), self.costs.1),
            a @ 0xF0_0000..=0xF7_FFFF if !self.extension.is_empty() => (part(self.extension[(a - 0xF0_0000) as usize >> 2]), self.costs.1),
            a @ 0xD8_0000..=0xD8_001F if self.disk.is_some() => (part(self.disk.as_mut().map_or(!0, |disk| disk.register(a))), self.costs.1),
            a @ 0xD8_0100..=0xD8_01FF => (part(self.cd.register(a)), self.costs.1),
            a @ 0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                let digit = self.clock.as_mut().map_or(0, |clock| clock.read(a as usize >> 2));
                (part(0xFFF0_FFF0 | (u32::from(digit) * 0x1_0001)), self.costs.1)
            }
            0xDD_005C..=0xDD_005F | 0x0900_0000..=0x0900_0003 if self.dsp.is_some() => (part(u32::from(self.dsp_register(None, clock))), self.costs.1),
            // Nothing there: no expansion boards.
            _ => (part(!0), self.costs.1),
        })
    }

    fn write(&mut self, address: u32, width: Width, data: u32, _function: u8, clock: u64) -> Result<u32, BusError> {
        let wait = if self.dsp_runs { self.after_dsp(clock) } else { 0 };
        let (up, mask) = lane(address, width);
        Ok(match address {
            a if let Some(at) = self.fast_long(a) => {
                let long = &mut self.fast[at];
                *long = *long & !mask | data << up & mask;
                self.costs.0.write + wait
            }
            a @ 0..0x40_0000 => self.by_chip_bus(clock, Access::Write { address: a & !3, data: data << up, mask }).1,
            0xBF_C000..=0xBF_FFFF if width == Width::Long => {
                let first = self.by_e_clock(address, Width::Word, Some(data >> 16), clock).1;
                first + self.by_e_clock(address | 2, Width::Word, Some(data & 0xFFFF), clock + u64::from(first)).1
            }
            0xBF_C000..=0xBF_FFFF => self.by_e_clock(address, width, Some(data), clock).1,
            0xDF_F000..=0xDF_FFFF => self.register(address, width, Some(data), clock).1,
            a @ 0xDC_0000..=0xDC_FFFF if self.clock.is_some() => {
                if let Some(clock) = self.clock.as_mut().filter(|_| mask & 0x000F_000F != 0) {
                    let long = data << up;
                    clock.write(a as usize >> 2, (if mask & 15 != 0 { long } else { long >> 16 }) as u8);
                }
                self.costs.1
            }
            0xDD_0080 | 0x0900_0004 if self.dsp.is_some() => {
                self.dsp_register(Some((data << up >> 24) as u8), clock);
                self.costs.1
            }
            a @ 0xD8_0000..=0xD8_001F if width == Width::Long => self.costs.1 + self.disk_register(a, data),
            a @ 0xD8_0100..=0xD8_01FF if width == Width::Long => {
                let moved = if self.cd.set(a, data) { self.cd.give(memory_from(&mut self.fast, &mut self.board.memory, self.cd.address())) } else { 0 };
                self.costs.1 + moved
            }
            _ => self.costs.1,
        })
    }

    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        let wait = if self.dsp_runs { self.after_dsp(clock) } else { 0 };
        if let Some(at) = self.fast_long(address) {
            // It's from a multiple of sixteen, and so is the memory.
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
        let wait = if self.dsp_runs { self.after_dsp(clock) } else { 0 };
        if let Some(at) = self.fast_long(address) {
            self.fast[at..at + 4].copy_from_slice(line);
            return Ok(self.costs.0.line + wait);
        }
        let mut took = 0;
        for (n, long) in line.iter().enumerate() {
            took += self.write(address + n as u32 * 4, Width::Long, *long, function, clock + u64::from(took))?;
        }
        Ok(took)
    }

    fn moves_memory(&self, address: u32) -> bool {
        // The hard disk's port, or the CD-ROM drive's, told to begin or to move what it's read.
        address == 0xD8_0018 && self.disk.is_some() || address == 0xD8_011C
    }

    fn cacheable(&self, address: u32) -> bool {
        // What the chips write behind the processor's back isn't kept.
        self.fast_long(address).is_some() || matches!(address, 0xF0_0000..=0xFF_FFFF)
    }

    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.advance(clock);
        self.board.mary.level
    }

    fn acknowledge(&mut self, _level: u8, _clock: u64) -> u32 {
        // AVEC answers at once.
        4
    }

    fn reset_devices(&mut self, clock: u64) {
        self.advance(clock);
        self.board.reset();
        self.cias = [Cia::default(); 2];
        self.keyboard = Keyboard::default();
        self.cd.reset();
        if let Some(card) = &mut self.dsp {
            card.write(0, self.board.busclks as f64);
            self.dsp_runs = false;
        }
    }
}
