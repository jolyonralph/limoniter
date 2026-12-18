//! An Acorn Archimedes built into Limoniter: an A310 or an A3000, with its ARM2 at 8 MHz (see `arm2_cpu`), MEMC,
//! VIDC and IOC, the keyboard and mouse, two 800K floppy drives and its eight-channel sound, running the person's
//! own Arthur or RISC OS ROMs (see `arc_roms`). Each chip is a file of its own in `arc_machine/`, written from its
//! data sheet and the Programmer's Reference Manual; this one is the board they're on.
//!
//! Time is kept in ticks of the 8 MHz clock. The processor runs an instruction at a time, its memory cycles taking
//! the ticks MEMC gives them, and whatever the other chips were due to do by then is done before the next.

mod cmos;
mod disc;
mod ioc;
pub mod keys;
mod memc;
mod vidc;

use crate::arm2_cpu::{Arm2, Bus};
pub use disc::{Floppy, LARGEST, is_disc, starts_by_itself};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The processor's clock, and the ticks in a fiftieth of a second, which is what `frame` runs for.
pub const CLOCK: u64 = 8_000_000;
const FRAME_TICKS: u64 = CLOCK / 50;
/// A byte on the keyboard's link: 31250 bits a second, with its start and stop bits.
const KEYBOARD_BYTE: u64 = 10 * CLOCK / 31_250;

/// Everything but the processor.
pub struct Board {
    ram: Vec<u32>,
    rom: Vec<u32>,
    /// After a reset the ROM answers at 0 too, until it's read at its own address.
    rom_at_0: bool,
    memc: memc::Memc,
    ioc: ioc::Ioc,
    vidc: vidc::Vidc,
    pub cmos: cmos::Cmos,
    pub keyboard: keys::Keyboard,
    pub fdc: disc::Fdc,
    pub now: u64,
    /// The earliest that any chip has something to do, and when each does.
    next: u64,
    line_ends: u64,
    sound_next: u64,
    /// A byte on its way to the keyboard, and one on its way from it, and when each is there.
    to_keyboard: Option<(u64, u8)>,
    from_keyboard: Option<(u64, u8)>,
    /// The processor's last cycle was one of its own, when MEMC gets ahead with the next address.
    was_internal: bool,
    /// What the picture's fetching adds to each of the processor's memory ticks, in 256ths, and what's over.
    slowed: u32,
    slowed_over: u32,
    sound: Mixer,
    /// Addresses whose writes the debugger watches, and the one last written.
    watched: Vec<(u32, u32)>,
    pub watch_hit: Option<(u32, u32)>,
}

/// The sound's bytes, each lasting some microseconds, averaged into the speakers' samples.
struct Mixer {
    /// Microseconds to each of the speakers' samples, and how far through one it is.
    period: f64,
    into: f64,
    sum: (f64, f64),
    /// The machine's own filter before its amplifier, which takes the edge off the samples' steps: two stages of
    /// it, each with a left and a right.
    filter: [(f64, f64); 2],
    ready: Vec<(f32, f32)>,
}

impl Mixer {
    fn add(&mut self, (left, right): (f32, f32), microseconds: f64) {
        let mut left_over = microseconds;
        while left_over > 0.0 {
            let part = left_over.min(self.period - self.into);
            self.sum.0 += f64::from(left) * part;
            self.sum.1 += f64::from(right) * part;
            self.into += part;
            left_over -= part;
            if self.into >= self.period - 1e-9 {
                // A channel in the middle gives each side half of itself.
                let mut out = (self.sum.0 / self.period * 1.8, self.sum.1 / self.period * 1.8);
                // About 9 kHz.
                let share = 1.0 - (-self.period * 0.0565).exp();
                for stage in &mut self.filter {
                    stage.0 += (out.0 - stage.0) * share;
                    stage.1 += (out.1 - stage.1) * share;
                    out = *stage;
                }
                self.ready.push((out.0.clamp(-1.0, 1.0) as f32, out.1.clamp(-1.0, 1.0) as f32));
                self.into = 0.0;
                self.sum = (0.0, 0.0);
            }
        }
    }
}

impl Board {
    fn new(rom: &[u8], ram_bytes: usize, cmos: [u8; 256], rate: u32) -> Board {
        let mut words: Vec<u32> = rom.chunks(4).map(|c| c.iter().rev().fold(0, |w, b| (w << 8) | u32::from(*b))).collect();
        words.resize(words.len().next_power_of_two().max(1), 0xFFFF_FFFF);
        Board {
            ram: vec![0; ram_bytes / 4],
            rom: words,
            rom_at_0: true,
            memc: memc::Memc::default(),
            ioc: ioc::Ioc::default(),
            vidc: vidc::Vidc::default(),
            cmos: cmos::Cmos::new(cmos),
            keyboard: keys::Keyboard::default(),
            fdc: disc::Fdc::default(),
            now: 0,
            next: 0,
            line_ends: 0,
            sound_next: 0,
            to_keyboard: None,
            from_keyboard: Some((CLOCK / 100, keys::Keyboard::power_on())),
            was_internal: false,
            slowed: 0,
            slowed_over: 0,
            sound: Mixer { period: 1e6 / f64::from(rate), into: 0.0, sum: (0.0, 0.0), filter: Default::default(), ready: Vec::new() },
            watched: Vec::new(),
            watch_hit: None,
        }
    }

    /// Passes the ticks of a memory cycle, and what the picture's fetching holds it up by.
    #[inline(always)]
    fn spend(&mut self, ticks: u32) {
        self.slowed_over += ticks * self.slowed;
        self.now += u64::from(ticks + (self.slowed_over >> 8));
        self.slowed_over &= 0xFF;
    }

    /// A cycle of the RAM: a tick if it follows on in the same sixteen bytes, two if not. A cycle of the
    /// processor's own just before has let MEMC start on the address already.
    #[inline(always)]
    fn ram_cycle(&mut self, address: u32, sequential: bool) {
        let ticks = if sequential && (address & 0xC != 0 || self.was_internal) { 1 } else { 2 };
        self.was_internal = false;
        self.spend(ticks);
    }

    fn rom_cycle(&mut self, high: bool, sequential: bool) {
        self.was_internal = false;
        let speed = (self.memc.control >> if high { 6 } else { 4 }) & 3;
        self.spend([4, 3, 2, if sequential { 1 } else { 2 }][speed as usize]);
    }

    /// A word of memory for the processor, as the memory map has it. None is an abort.
    #[inline(always)]
    fn read_word(&mut self, address: u32, sequential: bool, user: bool) -> Option<u32> {
        if address < 0x0200_0000 && !self.rom_at_0 {
            self.ram_cycle(address, sequential);
            let entry = self.memc.map[(address >> 12) as usize];
            if entry == memc::UNMAPPED || (user && entry & memc::USER_READS == 0 && !self.memc.os_mode()) {
                return None;
            }
            return Some(self.ram[((entry & !0xFFF | address & 0xFFC) >> 2) as usize & (self.ram.len() - 1)]);
        }
        self.read_elsewhere(address, sequential, user)
    }

    fn read_elsewhere(&mut self, address: u32, sequential: bool, user: bool) -> Option<u32> {
        match address >> 20 {
            0x00..=0x1F => {
                self.rom_cycle(true, sequential);
                Some(self.rom[(address >> 2) as usize & (self.rom.len() - 1)])
            }
            0x20..=0x2F => {
                self.ram_cycle(address, sequential);
                (!user).then(|| self.ram[self.physical(address)])
            }
            0x30..=0x33 => {
                if user {
                    self.ram_cycle(address, sequential);
                    return None;
                }
                self.device_cycle(address);
                Some(u32::from(self.read_device(address)))
            }
            0x34..=0x37 => {
                self.rom_cycle(false, sequential);
                self.rom_at_0 = false;
                // The sockets for an extension's ROMs, which are empty.
                Some(0xFFFF_FFFF)
            }
            _ => {
                self.rom_cycle(true, sequential);
                self.rom_at_0 = false;
                Some(self.rom[((address & 0x7F_FFFF) >> 2) as usize & (self.rom.len() - 1)])
            }
        }
    }

    /// The word of the RAM a physical address is in. MEMC sends the RAM's chips the address a half at a time, with
    /// the halves' places set by the page size: told 32K pages with less than 4 megabytes on the board, it sends
    /// one bit (8K's) where there's no chip to hear it. That's how RISC OS finds how much RAM there is.
    fn physical(&self, address: u32) -> usize {
        let unheard = if self.memc.page_shift() == 15 && self.ram.len() < 1 << 20 { 0x2000 } else { 0 };
        ((address & 0xFF_FFFF & !unheard) >> 2) as usize & (self.ram.len() - 1)
    }

    /// A cycle of one of the IOC's devices, at the speed its address asks for.
    fn device_cycle(&mut self, address: u32) {
        self.was_internal = false;
        let ticks = match (address >> 19) & 3 {
            _ if address < 0x0320_0000 => 4,
            0 => 7,
            1 => 6,
            2 => 5,
            // In step with the 2 MHz clock.
            _ => 6 + (4 - (self.now % 4) as u32),
        };
        self.spend(ticks);
    }

    /// Catches the other chips up before one of them is looked at.
    fn read_device(&mut self, address: u32) -> u8 {
        if address < 0x0320_0000 {
            // Expansion cards straight on MEMC, and the A5000's controller: there are none.
            return 0xFF;
        }
        let register = address & 0x7C;
        match (address >> 16) & 7 {
            0 => {
                let mut inputs = 0xFF;
                if !self.cmos.data_line() {
                    inputs &= !1;
                }
                // The drive's own line: up once it's turning with a disc in.
                if !self.fdc.ready() {
                    inputs &= !4;
                }
                self.ioc.read(register, self.now, inputs, self.vidc.flyback)
            }
            1 => {
                let value = self.fdc.read((address >> 2) & 3, self.now);
                self.disc_lines();
                value
            }
            _ => 0xFF,
        }
    }

    fn write_device(&mut self, address: u32, value: u8) {
        if address < 0x0320_0000 {
            return;
        }
        match (address >> 16) & 7 {
            0 => {
                let register = address & 0x7C;
                if self.ioc.write(register, value, self.now) {
                    self.to_keyboard = Some((self.now + KEYBOARD_BYTE, value));
                }
                if register == 0 {
                    self.cmos.lines(value & 1 != 0, value & 2 != 0);
                }
            }
            1 => {
                self.fdc.write((address >> 2) & 3, value, self.now);
                self.disc_lines();
            }
            5 => {
                match address & 0x7C {
                    0x18 => self.fdc.latch_b(value),
                    0x40 => self.fdc.latch_a(value),
                    _ => {}
                }
                self.disc_lines();
            }
            _ => {}
        }
        self.plan();
    }

    fn disc_lines(&mut self) {
        self.ioc.set_fiq(ioc::FIQ_DISC_DATA, self.fdc.drq);
        self.ioc.set_fiq(ioc::FIQ_DISC_DONE, self.fdc.intrq);
        self.ioc.set_irq_b(ioc::IRQB_DISC_CHANGED, self.fdc.disc_changed());
    }

    fn write_word(&mut self, address: u32, value: u32, byte: bool, sequential: bool, user: bool) -> bool {
        if address < 0x0200_0000 {
            self.ram_cycle(address, sequential);
            let entry = self.memc.map[(address >> 12) as usize];
            let allowed = entry != memc::UNMAPPED && (!user || entry & memc::USER_WRITES != 0 || (self.memc.os_mode() && entry & memc::OS_WRITES != 0));
            if allowed {
                self.write_ram(entry & !0xFFF | address & 0xFFF, value, byte);
                if !self.watched.is_empty() && self.watched.iter().any(|(from, to)| (*from..=*to).contains(&address)) {
                    self.watch_hit = Some((address, value));
                }
            }
            return allowed;
        }
        if user {
            self.ram_cycle(address, sequential);
            return false;
        }
        match address >> 20 {
            0x20..=0x2F => {
                self.ram_cycle(address, sequential);
                self.write_ram((self.physical(address) as u32) << 2 | address & 3, value, byte);
            }
            0x30..=0x33 => {
                self.device_cycle(address);
                // The IOC's eight data lines are on the processor's 16 to 23.
                self.write_device(address, (value >> 16) as u8);
            }
            0x34..=0x35 => {
                self.ram_cycle(address, false);
                // What the beam has passed is drawn as things were.
                self.vidc.draw(self.now, &self.memc, &self.ram);
                self.vidc.write(value);
                self.plan_line();
            }
            0x36..=0x37 => {
                self.ram_cycle(address, false);
                self.vidc.draw(self.now, &self.memc, &self.ram);
                self.memc.write_register(address);
                self.ioc.set_irq_b(ioc::IRQB_SOUND, self.memc.sound_wants_more);
                self.plan_line();
            }
            _ => {
                self.ram_cycle(address, false);
                self.memc.write_translation(address);
            }
        }
        true
    }

    fn write_ram(&mut self, address: u32, value: u32, byte: bool) {
        let size = self.ram.len() - 1;
        let word = &mut self.ram[(address >> 2) as usize & size];
        if byte {
            let mask = 0xFF << ((address & 3) * 8);
            *word = *word & !mask | value & mask;
        } else {
            *word = value;
        }
    }

    /// When this line ends and what its fetching slows the processor by, after the video's registers change.
    fn plan_line(&mut self) {
        self.line_ends = self.vidc.line_ends().max(self.now);
        self.work_out_slowing();
        self.plan();
    }

    /// What this line's fetching takes from the processor, spread over the whole line.
    fn work_out_slowing(&mut self) {
        let stolen = if self.memc.video_on() { u64::from(self.vidc.stolen()) } else { 0 };
        let length = self.vidc.line_ticks();
        self.slowed = (256 * stolen / length.saturating_sub(stolen).max(length / 8).max(1)) as u32;
    }

    /// The earliest of the times the chips next do something.
    fn plan(&mut self) {
        let keyboard = [self.to_keyboard, self.from_keyboard].into_iter().flatten().map(|(at, _)| at).min().unwrap_or(u64::MAX);
        self.next = self.line_ends.min(self.sound_next).min(self.ioc.next).min(self.fdc.next).min(keyboard);
    }

    /// Does whatever the chips were due to do by now.
    fn run_chips(&mut self) {
        while self.now >= self.line_ends {
            if self.vidc.next_line(&self.memc, &self.ram) {
                self.ioc.flyback();
            }
            self.line_ends = self.vidc.line_ends();
            self.work_out_slowing();
        }
        while self.now >= self.sound_next {
            self.play_sixteen();
        }
        if self.now >= self.ioc.next {
            self.ioc.run_timers(self.now);
        }
        if self.now >= self.fdc.next {
            while self.now >= self.fdc.next {
                self.fdc.run(self.fdc.next);
            }
            self.disc_lines();
        }
        self.run_keyboard();
        self.plan();
    }

    /// Sixteen bytes of sound, two for each channel, fetched together.
    fn play_sixteen(&mut self) {
        let period = self.vidc.sound_period();
        self.sound_next += period * 16 * CLOCK / 1_000_000;
        if !self.memc.sound_on() {
            self.sound.add((0.0, 0.0), period as f64 * 16.0);
            return;
        }
        let place = (self.memc.next_sound() >> 2) as usize & (self.ram.len() - 1);
        self.now += 5;
        for n in 0..16 {
            let byte = (self.ram[place + n / 4] >> (n % 4 * 8)) as u8;
            self.sound.add(self.vidc.sound(n % 8, byte), period as f64);
        }
        self.ioc.set_irq_b(ioc::IRQB_SOUND, self.memc.sound_wants_more);
    }

    fn run_keyboard(&mut self) {
        if let Some((at, byte)) = self.to_keyboard
            && self.now >= at
        {
            self.to_keyboard = None;
            self.ioc.set_irq_b(ioc::IRQB_KEYS_SENT, true);
            if let Some(answer) = self.keyboard.hear(byte) {
                self.from_keyboard = Some((self.now + KEYBOARD_BYTE + 800, answer));
            }
        }
        if let Some((at, byte)) = self.from_keyboard
            && self.now >= at
        {
            self.from_keyboard = None;
            self.ioc.receive(byte);
        }
        self.keyboard_speaks();
    }

    /// Lets the keyboard say what it has to, if its line's free.
    fn keyboard_speaks(&mut self) {
        if self.from_keyboard.is_none()
            && let Some(byte) = self.keyboard.speak()
        {
            self.from_keyboard = Some((self.now + KEYBOARD_BYTE, byte));
            self.plan();
        }
    }

    /// Memory for the debugger, without passing any time or touching a device: None where there's nothing.
    pub fn peek(&self, address: u32) -> Option<u8> {
        let word = match address >> 20 {
            0x00..=0x1F if self.rom_at_0 => self.rom[(address >> 2) as usize & (self.rom.len() - 1)],
            0x00..=0x1F => {
                let entry = self.memc.map[(address >> 12) as usize];
                if entry == memc::UNMAPPED {
                    return None;
                }
                self.ram[((entry & !0xFFF | address & 0xFFC) >> 2) as usize & (self.ram.len() - 1)]
            }
            0x20..=0x2F => self.ram[self.physical(address)],
            0x38..=0x3F => self.rom[((address & 0x7F_FFFF) >> 2) as usize & (self.rom.len() - 1)],
            _ => return None,
        };
        Some((word >> ((address & 3) * 8)) as u8)
    }

    pub fn peek_word(&self, address: u32) -> Option<u32> {
        (0..4).try_fold(0, |word, n| Some(word | u32::from(self.peek(address + n)?) << (n * 8)))
    }
}

impl Bus for Board {
    #[inline(always)]
    fn fetch(&mut self, address: u32, sequential: bool, user: bool) -> Option<u32> {
        self.read_word(address, sequential, user)
    }

    fn load(&mut self, address: u32, byte: bool, sequential: bool, user: bool) -> Option<u32> {
        let word = self.read_word(address, sequential, user)?;
        Some(if byte { (word >> ((address & 3) * 8)) & 0xFF } else { word })
    }

    fn store(&mut self, address: u32, value: u32, byte: bool, sequential: bool, user: bool) -> bool {
        self.write_word(address, value, byte, sequential, user)
    }

    fn internal(&mut self, cycles: u32) {
        self.now += u64::from(cycles);
        self.was_internal = true;
    }

    fn irq(&self) -> bool {
        self.ioc.irq_line
    }

    fn fiq(&self) -> bool {
        self.ioc.fiq_line
    }
}

/// The frames a key is held for as it's switched on, for RISC OS to see it and have done with it.
const STARTING: u64 = 400;

/// Where the debugger stops the machine, why it stopped, and what it was asked.
#[derive(Default)]
pub struct Stops {
    pub paused: bool,
    pub breakpoints: BTreeSet<u32>,
    /// Where it has stopped, if it's at a breakpoint or a step rather than paused by hand.
    pub stopped: Option<u32>,
    pub reason: Option<String>,
    /// Where a step over stops: the instruction after the call.
    once: Option<u32>,
}

pub struct Archimedes {
    pub cpu: Arm2,
    pub board: Board,
    pub stops: Stops,
    speaker: Option<crate::speaker::Speaker>,
    muted: bool,
    /// Keys being typed in: each held for some frames, then let go for some.
    typing: VecDeque<(u8, bool)>,
    typed: Option<(u8, bool, u32)>,
    /// When the machine was last caught up with the clock on the wall.
    caught_up: Option<std::time::Instant>,
    owed: f64,
    pub frames: u64,
    /// Samples kept instead of played, for tests.
    pub recorded: Option<Vec<(f32, f32)>>,
    /// Keys to let go of at a time: what's held as it's switched on.
    let_go_at: BTreeMap<u64, u8>,
    follow: Follow,
}

/// The host's pointer over the screen, which the machine's is kept under: the mouse is moved until it's there. How
/// far a move takes it is up to the program, so it's learnt from where the last one did.
struct Follow {
    to: Option<(i32, i32)>,
    /// Pixels the pointer goes across and down for one step of the mouse.
    gain: (f32, f32),
    /// The last move, and where the pointer was before it.
    moved: Option<((i32, i32), (i32, i32))>,
    /// Buttons pressed and let go, for when the pointer has got there.
    buttons: VecDeque<(u8, bool)>,
    /// Frames a button has waited, and those left before the next can change.
    waited: u32,
    rest: u32,
}

impl Default for Follow {
    fn default() -> Follow {
        Follow { to: None, gain: (1.0, 1.0), moved: None, buttons: VecDeque::new(), waited: 0, rest: 0 }
    }
}

impl Archimedes {
    /// Switches one on: its ROM as one image, its RAM's bytes (1 or 4 megabytes), and what its battery has kept.
    /// With nothing kept, Delete is held down as it starts, which has RISC OS put its own usual settings there.
    pub fn new(rom: &[u8], ram_bytes: usize, cmos: Option<[u8; 256]>, speaker: Option<crate::speaker::Speaker>) -> Archimedes {
        let rate = speaker.as_ref().map_or(44_100, |s| s.rate);
        let mut machine = Archimedes {
            cpu: Arm2::default(),
            board: Board::new(rom, ram_bytes, cmos.unwrap_or([0; 256]), rate),
            stops: Stops::default(),
            speaker,
            muted: false,
            typing: VecDeque::new(),
            typed: None,
            caught_up: None,
            owed: 0.0,
            frames: 0,
            recorded: None,
            let_go_at: BTreeMap::new(),
            follow: Follow::default(),
        };
        if cmos.is_none() {
            machine.board.keyboard.key(keys::matrix::DELETE, true);
            machine.let_go_at.insert(250, keys::matrix::DELETE);
            machine.board.cmos.settling = true;
        } else {
            machine.board.cmos.set_year();
        }
        machine
    }

    /// Holds Shift while it starts, which has RISC OS run what the disc says to as it starts.
    pub fn start_from_disc(&mut self) {
        self.board.keyboard.key(keys::matrix::SHIFT, true);
        self.let_go_at.insert(STARTING, keys::matrix::SHIFT);
    }

    /// The reset button on the keyboard's back: the processor and its chips start again, and the RAM keeps what it
    /// has.
    pub fn reset(&mut self) {
        self.cpu.reset();
        self.board.rom_at_0 = true;
        self.board.memc = memc::Memc::default();
        self.board.ioc.irq_a &= !ioc::IRQA_POWER_ON;
        (self.board.ioc.mask_a, self.board.ioc.mask_b, self.board.ioc.fiq_mask) = (0, 0, 0);
        self.board.ioc.lines();
    }

    /// Runs for some ticks of the 8 MHz clock, or until a breakpoint.
    pub fn run(&mut self, ticks: u64) {
        let end = self.board.now + ticks;
        let watching = !self.stops.breakpoints.is_empty() || self.stops.once.is_some() || !self.board.watched.is_empty();
        while self.board.now < end {
            if watching && self.should_stop() {
                return;
            }
            self.cpu.step(&mut self.board);
            if self.board.now >= self.board.next {
                self.board.run_chips();
            }
        }
    }

    fn should_stop(&mut self) -> bool {
        let pc = self.cpu.pc;
        if let Some((address, value)) = self.board.watch_hit.take() {
            self.stop(Some(crate::i18n::tf!("Stopped because &{address:X} was written to, with &{value:X}")));
            return true;
        }
        if self.stops.once == Some(pc) {
            self.stop(None);
            return true;
        }
        // Carrying on from a breakpoint doesn't stop at it again straight away.
        if self.stops.stopped.take() != Some(pc) && self.stops.breakpoints.contains(&pc) {
            self.stop(None);
            return true;
        }
        false
    }

    fn stop(&mut self, reason: Option<String>) {
        self.stops.once = None;
        self.stops.paused = true;
        self.stops.stopped = Some(self.cpu.pc);
        self.stops.reason = reason;
    }

    pub fn carry_on(&mut self) {
        self.stops.paused = false;
        self.stops.reason = None;
    }

    /// Runs one instruction and stops.
    pub fn step(&mut self) {
        self.cpu.step(&mut self.board);
        self.board.run_chips();
        self.stop(None);
    }

    /// Runs one instruction, or a whole BL or SWI and what it calls, and stops again.
    pub fn step_over(&mut self) {
        let pc = self.cpu.pc;
        match self.board.peek_word(pc) {
            Some(word) if word >> 24 & 15 == 15 || word >> 24 & 15 == 11 => {
                self.step();
                if self.cpu.pc != pc + 4 {
                    self.stops.once = Some(pc + 4);
                    self.stops.stopped = None;
                    self.carry_on();
                }
            }
            _ => self.step(),
        }
    }

    /// A fiftieth of a second, or until a breakpoint.
    pub fn frame(&mut self) {
        if self.stops.paused {
            return;
        }
        self.frames += 1;
        if let Some(key) = self.let_go_at.remove(&self.frames) {
            self.board.keyboard.key(key, false);
            self.board.cmos.settling = false;
        }
        self.type_on();
        self.follow_on();
        self.board.keyboard_speaks();
        self.run(FRAME_TICKS);
        let samples = std::mem::take(&mut self.board.sound.ready);
        if let Some(recorded) = &mut self.recorded {
            recorded.extend(&samples);
        }
        if let Some(speaker) = &self.speaker
            && !self.muted
        {
            for (left, right) in samples {
                speaker.push(left, right);
            }
        }
    }

    /// Runs the frames due since last time, at the machine's own speed; after a long wait, only a few.
    pub fn catch_up(&mut self) {
        let now = std::time::Instant::now();
        let since = self.caught_up.replace(now).map_or(0.02, |then| (now - then).as_secs_f64());
        if self.stops.paused {
            self.owed = 0.0;
            return;
        }
        self.owed = (self.owed + since * 50.0).min(5.0);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            self.frame();
        }
    }

    pub fn picture(&self) -> &vidc::Picture {
        &self.board.vidc.picture
    }

    /// Which of the machine's own frames `picture` is.
    pub fn picture_number(&self) -> u64 {
        self.board.vidc.frames
    }

    /// Where the machine's pointer is on the shown part of the screen, if it has one out; and where that part is in
    /// the picture.
    pub fn pointer(&self) -> Option<(i32, i32)> {
        self.board.vidc.pointer(&self.board.memc, &self.board.ram)
    }

    pub fn shown(&self) -> (i32, i32, i32, i32) {
        self.board.vidc.shown()
    }

    pub fn key(&mut self, key: u8, down: bool) {
        self.board.keyboard.key(key, down);
        self.board.keyboard_speaks();
    }

    pub fn move_mouse(&mut self, right: i32, up: i32) {
        self.board.keyboard.move_mouse(right, up);
        self.board.keyboard_speaks();
    }

    /// Where the host's pointer is on the shown part of the screen, for the machine's to be brought to; none when
    /// it's elsewhere.
    pub fn point_at(&mut self, to: Option<(i32, i32)>) {
        let (_, _, width, height) = self.shown();
        self.follow.to = to.map(|(x, y)| (x.clamp(0, (width - 1).max(0)), y.clamp(0, (height - 1).max(0))));
    }

    /// A mouse button pressed or let go, once the pointer is where it's meant.
    pub fn mouse_button(&mut self, button: u8, down: bool) {
        self.follow.buttons.push_back((button, down));
    }

    fn follow_on(&mut self) {
        // The machine takes a frame or two to move its pointer once it's had the whole of the last move.
        if self.follow.rest > 0 || !self.board.keyboard.mouse_still() || self.board.keyboard.busy() {
            self.follow.rest = self.follow.rest.saturating_sub(1);
            return;
        }
        let (_, _, width, height) = self.shown();
        let mut there = true;
        if let (Some(to), Some(at)) = (self.follow.to, self.pointer()) {
            if let Some((by, from)) = self.follow.moved.take() {
                // One stopped by the screen's edge says nothing of how far it would have gone.
                let learn = |gain: &mut f32, by: i32, went: i32, at: i32, size: i32| {
                    if by.abs() >= 4 && went.signum() == by.signum() && at > 1 && at < size - 2 {
                        *gain = (went as f32 / by as f32).clamp(0.1, 16.0);
                    }
                };
                learn(&mut self.follow.gain.0, by.0, at.0 - from.0, at.0, width);
                learn(&mut self.follow.gain.1, by.1, at.1 - from.1, at.1, height);
            }
            let away = (to.0 - at.0, to.1 - at.1);
            let steps = |away: i32, gain: f32| if away == 0 { 0 } else { ((away as f32 / gain) as i32).clamp(-400, 400) };
            let by = (steps(away.0, self.follow.gain.0), steps(away.1, self.follow.gain.1));
            if by != (0, 0) {
                self.board.keyboard.move_mouse(by.0, -by.1);
                self.follow.moved = Some((by, at));
                self.follow.rest = 2;
                there = false;
            }
        }
        // A button doesn't wait for ever for a pointer that the program is keeping somewhere else.
        self.follow.waited += 1;
        if (there || self.follow.waited > 25)
            && let Some((button, down)) = self.follow.buttons.pop_front()
        {
            self.board.keyboard.key(button, down);
            self.follow.waited = 0;
            self.follow.rest = 2;
        }
        if self.follow.buttons.is_empty() {
            self.follow.waited = 0;
        }
    }

    /// Every key and button let go of.
    pub fn release_all(&mut self) {
        self.follow.buttons.clear();
        // Those held for it as it starts, and the one being typed, are let go of in their own time.
        let typed = self.typed.map(|(key, ..)| key);
        for key in (0..128).filter(|k| Some(*k) != typed && !self.let_go_at.values().any(|l| l == k)) {
            self.board.keyboard.key(key, false);
        }
    }

    /// A key pressed and let go, as one typed is.
    pub fn press(&mut self, key: u8) {
        self.typing.push_back((key, false));
    }

    /// Shift, Ctrl or Alt as the PC's is, but for one held for it as it starts.
    pub fn modifier(&mut self, key: u8, down: bool) {
        if down || !self.let_go_at.values().any(|k| *k == key) {
            self.key(key, down);
        }
    }

    /// Text typed as the keyboard would type it, after what's being typed already.
    pub fn type_text(&mut self, text: &str) {
        self.typing.extend(text.chars().filter_map(keys::key_for));
    }

    pub fn typing(&self) -> bool {
        self.typed.is_some() || !self.typing.is_empty()
    }

    /// Each key is held for three frames and let go for two.
    fn type_on(&mut self) {
        const HELD: u32 = 3;
        const KEY_TIME: u32 = 5;
        let (key, shift, frame) = match self.typed.take() {
            Some((key, shift, frame)) => (key, shift, frame),
            None => match self.typing.pop_front() {
                Some((key, shift)) => (key, shift, 0),
                None => return,
            },
        };
        if frame == 0 || frame == HELD {
            let down = frame == 0;
            if shift {
                self.board.keyboard.key(keys::matrix::SHIFT, down);
            }
            self.board.keyboard.key(key, down);
        }
        self.typed = (frame + 1 < KEY_TIME).then_some((key, shift, frame + 1));
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(speaker) = &self.speaker
            && muted
        {
            speaker.clear();
        }
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn has_speaker(&self) -> bool {
        self.speaker.is_some()
    }

    pub fn hush(&self, on: bool) {
        if let Some(speaker) = &self.speaker {
            speaker.hush(on);
        }
    }

    pub fn heard(&self) -> bool {
        !self.muted && !self.stops.paused && self.speaker.as_ref().is_some_and(|s| !s.hushed())
    }

    /// Writes watched for: each a first and a last address.
    pub fn watched(&self) -> &[(u32, u32)] {
        &self.board.watched
    }

    pub fn set_watched(&mut self, list: Vec<(u32, u32)>) {
        self.board.watched = list;
        self.board.watch_hit = None;
    }
}

#[cfg(test)]
mod tests;
