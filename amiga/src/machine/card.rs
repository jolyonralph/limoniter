//! An accelerator in an older machine: a 68030 or 68040 where the 68000 was. It has the old bus, 16 bits wide and as slow as
//! ever, for all that's on the main board, and memory of its own that it reaches at its own speed.

use super::Hardware;
use crate::accelerator::{Accelerator, CardRom, Costs, Pace, board_says};
use crate::debug::{Look, byte_of, put_byte};
use limoniter_m68000::{Bus as Older, Cycle};
use limoniter_m68030::{Bus, BusError, Cpu, Width};

/// Where its memory goes: the first of the space for expansion boards'.
const FAST: u32 = 0x20_0000;

#[derive(limoniter_kept::Kept)]
pub struct Card {
    pub cpu: Cpu,
    board: Board,
}

#[derive(limoniter_kept::Kept)]
struct Board {
    accelerator: Accelerator,
    /// Beside the 68000's clock, two to a colour clock.
    pace: Pace,
    fast: Vec<u32>,
    placed: bool,
    costs: Costs,
    #[kept(skip)]
    rom: CardRom,
}

/// Both, as the processor has them for an instruction or a few.
struct Joined<'a> {
    board: &'a mut Board,
    hardware: &'a mut Hardware,
}

impl Card {
    pub fn new(accelerator: Accelerator, megabytes: usize, ntsc: bool) -> Card {
        let pace = Pace::of(accelerator, 2.0 * if ntsc { 3_579_545.0 } else { 3_546_895.0 });
        let costs = accelerator.memory(pace.hz);
        let cpu = Cpu::new(accelerator.processor());
        Card { cpu, board: Board { accelerator, pace, fast: vec![0; megabytes << 18], placed: false, costs, rom: CardRom::default() } }
    }

    /// Puts a ROM on it, before its first run.
    pub fn fit(&mut self, rom: CardRom) {
        self.board.rom = rom;
    }

    pub fn reset(&mut self, hardware: &mut Hardware) {
        let mut bus = Joined { board: &mut self.board, hardware };
        bus.reset_devices(self.cpu.state.clock);
        self.cpu.reset(&mut bus);
    }

    /// For a hundred colour clocks, or, stopped, until the next of them.
    pub fn run(&mut self, hardware: &mut Hardware) {
        let mut bus = Joined { board: &mut self.board, hardware };
        let stopped = self.cpu.state.stopped;
        let until = self.cpu.state.clock + if stopped { 1 } else { u64::from(bus.board.pace.clocks(200.0)) };
        self.cpu.run(&mut bus, until);
        if stopped && self.cpu.state.stopped {
            let next = bus.board.pace.processor((bus.hardware.board.clocks + 1) * 2).max(self.cpu.state.clock);
            bus.board.pace.asleep += next - self.cpu.state.clock;
            self.cpu.state.clock = next;
        }
        let clock = bus.board.pace.board(self.cpu.state.clock);
        bus.hardware.advance(clock / 2);
    }

    /// One instruction, for a debugger (see `Debugged::one`).
    pub(super) fn one(&mut self, hardware: &mut Hardware, look: Option<&mut Look>) -> u8 {
        let mut bus = Joined { board: &mut self.board, hardware };
        self.cpu.taken = 0;
        match look {
            Some(look) => self.cpu.step_watched(&mut bus, look),
            None => self.cpu.step(&mut bus),
        }
        if self.cpu.state.stopped {
            let next = bus.board.pace.processor((bus.hardware.board.clocks + 1) * 2).max(self.cpu.state.clock);
            bus.board.pace.asleep += next - self.cpu.state.clock;
            self.cpu.state.clock = next;
        }
        let clock = bus.board.pace.board(self.cpu.state.clock);
        bus.hardware.advance(clock / 2);
        self.cpu.taken
    }

    /// A byte that its processor has in its cache, or that's in its memory or its ROM.
    pub(super) fn look(&self, address: u32) -> Option<u8> {
        let at = address.wrapping_sub(FAST) as usize >> 2;
        let own = if self.board.placed { self.board.fast.get(at).copied() } else { None };
        self.cpu.state.held_data(address).or(own).or_else(|| self.board.rom.long(address)).map(|long| byte_of(long, address))
    }

    /// Changes a byte of its memory; whether it's there. What it has in its caches is changed too.
    pub(super) fn change(&mut self, address: u32, byte: u8) -> bool {
        self.cpu.state.changed(address, byte);
        let at = address.wrapping_sub(FAST) as usize >> 2;
        let Some(long) = self.board.fast.get_mut(at).filter(|_| self.board.placed) else { return false };
        put_byte(long, address, byte);
        true
    }

    pub fn megahertz(&self) -> f32 {
        self.board.pace.hz as f32 / 1e6
    }

    pub fn tune(&mut self, took: f64, meant: f64) {
        if self.board.accelerator.is_unlimited() {
            self.board.pace.tune(self.cpu.state.clock, took, meant);
        }
    }
}

/// How far up a longword a part of it is, and its mask there.
fn lane(address: u32, width: Width) -> (u32, u32) {
    let (bytes, mask) = match width {
        Width::Byte => (1, 0xFF),
        Width::Word => (2, 0xFFFF),
        Width::Long => (4, !0),
    };
    let up = (4 - bytes - (address & 3 & !(bytes - 1))) * 8;
    (up, mask << up)
}

impl Joined<'_> {
    fn fast(&self, address: u32) -> Option<usize> {
        let at = address.wrapping_sub(FAST) as usize >> 2;
        (self.board.placed && at < self.board.fast.len()).then_some(at)
    }

    fn cycle(&self, address: u32, width: Width, function: u8, clock: u64) -> Cycle {
        let byte = width == Width::Byte;
        // It begins with the old bus's next clock.
        Cycle { address: address & !1, upper: !byte || address & 1 == 0, lower: !byte || address & 1 != 0, function, locked: false, clock: self.board.pace.board_after(clock) }
    }

    /// The processor's clocks for a cycle there that waited for so many more than the usual four.
    fn took(&self, begun: u64, extra: u32, clock: u64) -> u32 {
        (self.board.pace.processor(begun + 4 + u64::from(extra)).saturating_sub(clock) as u32).max(3)
    }
}

impl Bus for Joined<'_> {
    fn read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        // The old bus has 24 address lines.
        let address = address & 0xFF_FFFF;
        if let Some(at) = self.fast(address) {
            let (up, mask) = lane(address, width);
            return Ok(((self.board.fast[at] & mask) >> up, self.board.costs.read));
        }
        if let Some(long) = self.board.rom.long(address) {
            let (up, mask) = lane(address, width);
            return Ok(((long & mask) >> up, self.board.costs.read));
        }
        if width == Width::Long {
            let (high, first) = self.read(address, Width::Word, function, clock)?;
            let (low, second) = self.read(address | 2, Width::Word, function, clock + u64::from(first))?;
            return Ok((high << 16 | low, first + second));
        }
        let half = |word: u16| match width {
            Width::Byte if address & 1 == 0 => u32::from(word >> 8),
            Width::Byte => u32::from(word & 0xFF),
            _ => u32::from(word),
        };
        // One with no limit has the ROM's contents in memory of its own.
        if address >= 0xF8_0000 && self.board.accelerator.is_unlimited() {
            return Ok((half(self.hardware.rom_word(address)), self.board.costs.read));
        }
        let cycle = self.cycle(address, width, function, clock);
        if (0xE8_0000..0xE9_0000).contains(&address) && !self.board.placed && !self.board.fast.is_empty() {
            let says = board_says(self.board.fast.len() >> 18, address);
            return Ok((half(u16::from_be_bytes([says, 0xFF])), self.took(cycle.clock, 0, clock)));
        }
        let begun = cycle.clock;
        let (word, extra) = Older::read(self.hardware, cycle).map_err(|_| BusError)?;
        Ok((half(word), self.took(begun, extra, clock)))
    }

    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError> {
        let address = address & 0xFF_FFFF;
        if let Some(at) = self.fast(address) {
            let (up, mask) = lane(address, width);
            let long = &mut self.board.fast[at];
            *long = *long & !mask | data << up & mask;
            return Ok(self.board.costs.write);
        }
        if width == Width::Long {
            let first = self.write(address, Width::Word, data >> 16, function, clock)?;
            return Ok(first + self.write(address | 2, Width::Word, data & 0xFFFF, function, clock + u64::from(first))?);
        }
        let cycle = self.cycle(address, width, function, clock);
        let begun = cycle.clock;
        if address == 0xE8_0048 && !self.board.fast.is_empty() {
            // It's told its place, which is always the first one.
            self.board.placed = true;
            return Ok(self.took(begun, 0, clock));
        }
        // A byte written is on both halves of the bus.
        let word = if width == Width::Byte { (data & 0xFF) as u16 * 0x101 } else { data as u16 };
        let extra = Older::write(self.hardware, cycle, word).map_err(|_| BusError)?;
        Ok(self.took(begun, extra, clock))
    }

    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        if let Some(at) = self.fast(address & 0xFF_FFFF) {
            // It's from a multiple of sixteen, and so is the memory.
            return Ok((std::array::from_fn(|n| self.board.fast[at + n]), self.board.costs.line));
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
        if let Some(at) = self.fast(address & 0xFF_FFFF) {
            self.board.fast[at..at + 4].copy_from_slice(line);
            return Ok(self.board.costs.line);
        }
        let mut took = 0;
        for (n, long) in line.iter().enumerate() {
            took += self.write(address + n as u32 * 4, Width::Long, *long, function, clock + u64::from(took))?;
        }
        Ok(took)
    }

    fn cacheable(&self, address: u32) -> bool {
        // What the chips write behind the processor's back isn't kept.
        let address = address & 0xFF_FFFF;
        (FAST..0xA0_0000).contains(&address) || address >= 0xF8_0000
    }

    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.hardware.advance(self.board.pace.board(clock) / 2);
        self.hardware.level
    }

    fn acknowledge(&mut self, _level: u8, _clock: u64) -> u32 {
        // AVEC answers at once.
        4
    }

    fn reset_devices(&mut self, clock: u64) {
        self.board.placed = false;
        Older::reset_devices(self.hardware, self.board.pace.board(clock));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Machine, Setup};
    use super::*;
    use crate::accelerator::{Chip, Speed};
    use crate::chip::Set;

    /// A ROM that starts at $F80100 with the overlay put away and then does what it's given, for ever.
    fn machine(accelerator: Option<(Accelerator, usize)>, program: &[u16]) -> Machine {
        let (accelerator, fast) = (accelerator.map(|with| with.0), accelerator.map_or(0, |with| with.1));
        let mut rom = vec![0u8; 0x8_0000];
        rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
        let start: [u16; 8] = [0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001];
        for (n, word) in start.iter().chain(program).enumerate() {
            rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
        }
        Machine::new(&Setup { chips: Set::Ocs, ntsc: false, chip: 512, slow: 0, fast, rom, accelerator }).unwrap()
    }

    #[test]
    fn a_card_has_its_memory_placed_and_reaches_the_chips() {
        // The board's first bytes looked at and kept, its place given, then a longword in its memory copied to chip RAM.
        let program = [
            0x33F9, 0x00E8, 0x0000, 0x0000, 0x2000, // move.w $E80000,$2000
            0x13FC, 0x0020, 0x00E8, 0x0048, // move.b #$20,$E80048
            0x23FC, 0x1234, 0x5678, 0x0020, 0x0100, // move.l #$12345678,$200100
            0x23F9, 0x0020, 0x0100, 0x0000, 0x2004, // move.l $200100,$2004
            0x13F9, 0x0020, 0x0103, 0x0000, 0x2009, // move.b $200103,$2009
            0x60FE,
        ];
        for accelerator in [Accelerator::m68030(50), Accelerator::m68040(40), Accelerator::m68060(50)] {
            let mut with = machine(Some((accelerator, 8)), &program);
            with.frame();
            let hardware = &with.hardware;
            assert_eq!([0x2000, 0x2004, 0x2006, 0x2008].map(|a| hardware.peek(a)), [0xEFFF, 0x1234, 0x5678, 0x0078]);
        }
    }

    #[test]
    fn the_later_ones_have_an_fpu_and_the_caches_lines_come_from_its_memory() {
        // The caches on with copyback for all, 1.5 doubled by the FPU into fast RAM, and read back through a pushed line.
        let program = [
            0x13FC, 0x0020, 0x00E8, 0x0048, // move.b #$20,$E80048
            0x203C, 0x00FF, 0xC020, 0x4E7B, 0x0006, // move.l #$00FFC020,d0; movec d0,dtt0
            0x203C, 0x8000, 0x8000, 0x4E7B, 0x0002, // move.l #$80008000,d0; movec d0,cacr
            0xF23C, 0x4400, 0x3FC0, 0x0000, 0xF200, 0x0022, // fmove.s #1.5,fp0; fadd.x fp0,fp0
            0x41F9, 0x0020, 0x0100, 0xF210, 0x6400, // lea $200100,a0; fmove.s fp0,(a0)
            0xF468, 0x23D0, 0x0000, 0x2000, // cpushl dc,(a0); move.l (a0),$2000
            0x60FE,
        ];
        for accelerator in [Accelerator::m68040(25), Accelerator::m68060(66)] {
            // The 68060's is off till it's asked for: moveq #1,d1; movec d1,pcr.
            let asks: &[u16] = if accelerator == Accelerator::m68060(66) { &[0x7201, 0x4E7B, 0x1808] } else { &[] };
            let mut with = machine(Some((accelerator, 8)), &[asks, &program].concat());
            with.frame();
            assert_eq!([0x2000, 0x2002].map(|a| with.hardware.peek(a)), [0x4040, 0]);
        }
    }

    #[test]
    fn it_counts_further_in_a_frame_the_faster_it_goes() {
        // addq.l #1,d0; bra.s back
        let counted = |accelerator: Option<Accelerator>| {
            let mut machine = machine(accelerator.map(|a| (a, 0)), &[0x203C, 0, 0, 0x72_01, 0x4E7B, 0x1002, 0x5280, 0x60FC]);
            machine.frame();
            machine.frame();
            let before = machine.card.as_ref().unwrap().cpu.state.r[0];
            machine.frame();
            machine.card.as_ref().unwrap().cpu.state.r[0] - before
        };
        let [slow, fast] = [25, 50].map(|mhz| counted(Some(Accelerator::m68030(mhz))));
        assert!(slow > 10_000 && (1.9..2.1).contains(&(f64::from(fast) / f64::from(slow))), "{slow} {fast}");
    }

    #[test]
    fn a_stopped_one_sleeps_and_wakes() {
        // Level 3's vector set, the vertical blank's interrupt on, and STOP in a loop with a count of its wakings.
        let program = [
            0x23FC, 0x00F8, 0x0140, 0x0000, 0x006C, // move.l #$F80140,$6C
            0x33FC, 0xC020, 0x00DF, 0xF09A, // move.w #$C020,$DFF09A
            0x4E72, 0x2000, 0x60FA, // stop #$2000; bra.s back
            0, 0, 0, 0, // to $F80128
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0x5280, 0x33FC, 0x0020, 0x00DF, 0xF09C, 0x4E73, // at $F80140: addq.l #1,d0; move.w #$20,$DFF09C; rte
        ];
        let at = 0x110 + program.iter().position(|w| *w == 0x5280).unwrap() * 2;
        let mut program = program.to_vec();
        program[2] = at as u16;
        let mut machine = machine(Some((Accelerator { chip: Chip::M68030, speed: Speed::Unlimited }, 0)), &program);
        (0..10).for_each(|_| machine.frame());
        let card = machine.card.as_ref().unwrap();
        assert!((8..=10).contains(&card.cpu.state.r[0]), "{}", card.cpu.state.r[0]);
        assert!(card.board.pace.asleep > card.cpu.state.clock / 2);
    }
}
