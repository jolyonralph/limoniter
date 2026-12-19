//! The 6502 second processor on the Tube: a 65C02 at 3 MHz with 64K of RAM of its own, which the BBC Micro or
//! Master (the host) talks to through the Tube ULA (see `tube_ula`). Its 2K Tube ROM, the person's own file, is
//! at &F800 when it starts, and goes out of the way, leaving RAM under it, when the processor first reads
//! register 1's status. The Tube's registers are at &FEF8 to &FEFF.
//!
//! The chip is the 65C102 of Acorn's second processor, a 65C02 without Rockwell's bit instructions (RMB, SMB, BBR
//! and BBS), which `m6502_cpu`'s CMOS chip already is. The processor is kept in step with the host by time: the
//! host's 2 MHz clock counts three parasite cycles for every two of its own, and the host asks it to catch up to
//! its time after each instruction, and before and after it touches the Tube, so a byte moved through register 3
//! is seen by the other side as soon as the instruction making it is over.

use crate::m6502_cpu::{Bus, Cpu};
use crate::tube_ula::TubeUla;

/// The Tube ROM's size, and where it lies.
pub const ROM_SIZE: usize = 0x800;
pub const ROM_AT: u16 = 0xF800;
/// The Tube's registers on the parasite's side.
pub const REGISTERS: u16 = 0xFEF8;

/// Parasite cycles for each two host cycles.
const PER_TWO: u64 = 3;

pub struct SecondProcessor {
    pub cpu: Cpu,
    ram: Vec<u8>,
    rom: Vec<u8>,
    pub ula: TubeUla,
    /// Parasite cycles run since it was switched on.
    cycles: u64,
    held: bool,
    /// The parasite reached an OSWORD call asking for a line with A = 0, which BBC BASIC makes for its prompt.
    pub at_prompt: bool,
}

struct Wires<'a> {
    ram: &'a mut [u8],
    rom: &'a [u8],
    ula: &'a mut TubeUla,
    cycles: &'a mut u64,
}

impl Bus for Wires<'_> {
    fn read(&mut self, address: u16) -> u8 {
        *self.cycles += 1;
        if (REGISTERS..=REGISTERS + 7).contains(&address) {
            self.ula.parasite_read(address - REGISTERS)
        } else if address >= ROM_AT && !self.ula.rom_out {
            self.rom[usize::from(address - ROM_AT)]
        } else {
            self.ram[usize::from(address)]
        }
    }

    fn write(&mut self, address: u16, value: u8) {
        *self.cycles += 1;
        if (REGISTERS..=REGISTERS + 7).contains(&address) {
            self.ula.parasite_write(address - REGISTERS, value);
        } else {
            // A write under the ROM goes to the RAM there.
            self.ram[usize::from(address)] = value;
        }
    }
}

impl SecondProcessor {
    /// A second processor with its Tube ROM: 2K, or the last 2K of a 4K file.
    pub fn new(rom: &[u8]) -> SecondProcessor {
        let rom = rom[rom.len().saturating_sub(ROM_SIZE)..].to_vec();
        let mut second = SecondProcessor { cpu: Cpu { cmos: true, s: 0xFD, ..Cpu::default() }, ram: vec![0; 0x10000], rom, ula: TubeUla::new(), cycles: 0, held: false, at_prompt: false };
        second.reset_cpu();
        second
    }

    fn wires(&mut self) -> (Wires<'_>, &mut Cpu) {
        (Wires { ram: &mut self.ram, rom: &self.rom, ula: &mut self.ula, cycles: &mut self.cycles }, &mut self.cpu)
    }

    fn reset_cpu(&mut self) {
        self.ula.rom_out = false;
        let (mut wires, cpu) = self.wires();
        cpu.jammed = false;
        cpu.reset(&mut wires);
    }

    /// The host's BREAK, which resets the Tube and the processor, though not its RAM.
    pub fn reset(&mut self) {
        self.ula.reset();
        self.held = false;
        self.reset_cpu();
    }

    #[cfg(test)]
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// Runs until the parasite's clock reaches `until` (in parasite cycles), a whole instruction at a time. A
    /// processor held in reset by the host lets the time go by.
    pub fn run_to(&mut self, until: u64) {
        if self.ula.parasite_reset() {
            self.held = true;
        } else if self.held {
            self.held = false;
            self.reset_cpu();
        }
        while self.cycles < until {
            if self.held {
                self.cycles = until;
                return;
            }
            if self.cpu.pc == 0xFFF1 && self.cpu.a == 0 {
                self.at_prompt = true;
            }
            let edge = self.ula.take_nmi();
            let irq = self.ula.pirq();
            let (mut wires, cpu) = self.wires();
            if edge {
                cpu.interrupt(&mut wires, true);
            } else if irq && !cpu.i {
                cpu.interrupt(&mut wires, false);
            } else {
                cpu.step(&mut wires);
            }
            if self.cpu.jammed {
                // A jammed chip does nothing until reset; the time still passes.
                self.cycles = self.cycles.max(until);
            }
        }
    }

    /// Where the parasite's clock should be when the host's is at `host` (2 MHz cycles).
    pub fn parasite_time(host: u64) -> u64 {
        host * PER_TWO / 2
    }

    /// A byte as the processor would read it now, without the Tube noticing (the ROM's if it's still in).
    pub fn peek(&self, address: u16) -> u8 {
        if (REGISTERS..=REGISTERS + 7).contains(&address) {
            0xFF
        } else if address >= ROM_AT && !self.ula.rom_out {
            self.rom[usize::from(address - ROM_AT)]
        } else {
            self.ram[usize::from(address)]
        }
    }

    /// All 64K as the processor sees it now.
    pub fn memory(&self) -> Vec<u8> {
        (0..=0xFFFFu16).map(|a| self.peek(a)).collect()
    }

    #[cfg(test)]
    pub fn rom_in(&self) -> bool {
        !self.ula.rom_out
    }
}
