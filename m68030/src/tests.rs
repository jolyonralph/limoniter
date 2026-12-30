//! Checked against Motorola's manuals, and against the 68000 core for what the two chips share. The programs are
//! words made by hand, so nothing else is needed.

use super::*;

mod against_68000;
mod forty;
mod forty_fpu;
mod fpu;
mod fpu_answers;
mod instructions;
mod mmu;
mod package;
mod sixty;
mod system;

/// A device: a write here has it copy the long word at $2000 to $2010 by itself.
const COPIER: u32 = 0x5_0000;

/// 1M of memory, seen again and again through the address space, with each access noted down.
struct Machine {
    memory: Vec<u8>,
    /// The accesses: whether it's a write, the width in bytes, the function code and the address.
    seen: Vec<(bool, u32, u8, u32)>,
    level: u8,
    /// Addresses nothing answers at, and those the caches may not keep.
    missing: std::ops::Range<u32>,
    uncached: std::ops::Range<u32>,
    resets: usize,
    /// The bits of an address it looks at.
    wrap: u32,
}

impl Machine {
    fn new() -> Machine {
        let mut machine = Machine { memory: vec![0; 0x10_0000], seen: Vec::new(), level: 0, missing: 0..0, uncached: 0..0, resets: 0, wrap: 0xF_FFFF };
        // Each vector's handler is at $4000 and sixteen bytes on for each, all NOPs.
        for vector in 0..256 {
            machine.put(vector * 4, &[0, handler(vector as u8) as u16]);
        }
        machine.put(0x4000, &[0x4E71; 0x800]);
        machine
    }

    fn put(&mut self, address: u32, words: &[u16]) {
        for (n, word) in words.iter().enumerate() {
            let at = address as usize + n * 2;
            self.memory[at..at + 2].copy_from_slice(&word.to_be_bytes());
        }
    }

    fn put_long(&mut self, address: u32, long: u32) {
        self.put(address, &[(long >> 16) as u16, long as u16]);
    }

    fn byte(&self, address: u32) -> u8 {
        self.memory[(address & self.wrap) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_be_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn long(&self, address: u32) -> u32 {
        u32::from(self.word(address)) << 16 | u32::from(self.word(address + 2))
    }

    /// The data accesses alone.
    fn data(&self) -> Vec<(bool, u32, u32)> {
        self.seen
            .iter()
            .filter(|(_, _, function, _)| function & 3 == 1)
            .map(|&(write, width, _, address)| (write, width, address))
            .collect()
    }
}

fn bytes(width: Width) -> u32 {
    match width {
        Width::Byte => 1,
        Width::Word => 2,
        Width::Long => 4,
    }
}

impl Bus for Machine {
    fn read(&mut self, address: u32, width: Width, function: u8, _: u64) -> Result<(u32, u32), BusError> {
        let width = bytes(width);
        assert_eq!(address % width, 0);
        self.seen.push((false, width, function, address));
        if self.missing.contains(&address) {
            return Err(BusError);
        }
        Ok(((0..width).fold(0, |value, n| value << 8 | u32::from(self.byte(address + n))), 2))
    }

    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, _: u64) -> Result<u32, BusError> {
        let width = bytes(width);
        assert_eq!(address % width, 0);
        assert!(width == 4 || data >> (width * 8) == 0, "right-justified, with nothing above");
        self.seen.push((true, width, function, address));
        if self.missing.contains(&address) {
            return Err(BusError);
        }
        if address == COPIER {
            let long = self.long(0x2000);
            self.put_long(0x2010, long);
        }
        for n in 0..width {
            self.memory[((address + n) & self.wrap) as usize] = (data >> ((width - 1 - n) * 8)) as u8;
        }
        Ok(2)
    }

    fn cacheable(&self, address: u32) -> bool {
        !self.uncached.contains(&address)
    }

    fn moves_memory(&self, address: u32) -> bool {
        address == COPIER
    }

    fn interrupt_level(&mut self, _: u64) -> u8 {
        self.level
    }

    fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
        4
    }

    fn reset_devices(&mut self, _: u64) {
        self.resets += 1;
    }
}

fn handler(vector: u8) -> u32 {
    0x4000 + u32::from(vector) * 16
}

/// A processor about to run the words at $1000, in supervisor mode with its interrupt stack at $9000, its master
/// stack at $A000 and the user's at $8000, D0 to D7 all 0, and A0 to A6 pointing at $2000, $2100 and so on.
fn at_start(machine: &mut Machine, words: &[u16]) -> Cpu {
    machine.put(0x1000, words);
    let mut state = State { pc: 0x1000, usp: 0x8000, msp: 0xA000, ..State::default() };
    for n in 0..7 {
        state.r[n + 8] = 0x2000 + 0x100 * n as u32;
    }
    state.r[15] = 0x9000;
    Cpu::new(state)
}

/// One instruction run, with a change to the machine and the processor before it.
fn one(words: &[u16], change: impl FnOnce(&mut Machine, &mut State)) -> (Machine, State) {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, words);
    change(&mut machine, &mut cpu.state);
    cpu.step(&mut machine);
    (machine, cpu.state)
}

/// A frame of format $0 or $2 at the stack pointer: the status register, the program counter, the format and vector,
/// and the instruction's address after it.
fn frame(machine: &Machine, sp: u32) -> (u16, u32, u16, u32) {
    (machine.word(sp), machine.long(sp + 2), machine.word(sp + 6), machine.long(sp + 8))
}

/// Run by hand, in release: `cargo test --release -p limoniter-m68030 speed -- --ignored --nocapture`.
#[test]
#[ignore = "measures the speed, which means nothing in a test run"]
fn speed() {
    struct Fast(Vec<u32>);
    impl Bus for Fast {
        fn read(&mut self, address: u32, width: Width, _: u8, _: u64) -> Result<(u32, u32), BusError> {
            let long = self.0[address as usize >> 2 & 0xFFFF];
            Ok(match width {
                Width::Long => (long, 3),
                Width::Word => (long >> (16 - (address & 2) * 8) & 0xFFFF, 3),
                Width::Byte => (long >> (24 - (address & 3) * 8) & 0xFF, 3),
            })
        }
        fn write(&mut self, address: u32, width: Width, data: u32, _: u8, _: u64) -> Result<u32, BusError> {
            let long = &mut self.0[address as usize >> 2 & 0xFFFF];
            let (up, mask) = match width {
                Width::Long => (0, !0),
                Width::Word => (16 - (address & 2) * 8, 0xFFFF),
                Width::Byte => (24 - (address & 3) * 8, 0xFF),
            };
            *long = *long & !(mask << up) | data << up;
            Ok(3)
        }
        fn cacheable(&self, address: u32) -> bool {
            address < 0x1000_0000
        }
        fn interrupt_level(&mut self, _: u64) -> u8 {
            0
        }
        fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
            4
        }
        fn reset_devices(&mut self, _: u64) {}
    }
    let loops: [(&str, &[u16]); 2] = [
        // add.l d1,d0; eor.l d0,d2; lsr.l #3,d3; addq.l #1,d4; moveq #5,d5; and.w d0,d5; move.l d2,d6; bra
        ("registers", &[0xD081, 0xB182, 0xE68B, 0x5284, 0x7A05, 0xCA40, 0x2C02, 0x60F0]),
        // move.l (a0)+,d0; add.l d0,d1; move.l d1,(a1)+; subq.l #4,a0; subq.l #4,a1; addq.w #1,(a2); tst.l 4(a2); bra
        ("memory", &[0x2018, 0xD280, 0x22C1, 0x5988, 0x5989, 0x5252, 0x4AAA, 0x0004, 0x60EE]),
    ];
    let forty = std::env::var("FORTY").unwrap_or_default();
    for (name, words) in loops {
        let mut bus = Fast(vec![0; 0x1_0000]);
        for (n, word) in words.iter().enumerate() {
            bus.0[0x400 + n / 2] |= u32::from(*word) << (16 - (n & 1) * 16);
        }
        let mut cpu = Cpu::new(State { pc: 0x1000, cacr: ENABLE_INSTRUCTIONS | ENABLE_DATA | WRITE_ALLOCATE, ..State::default() });
        cpu.state.r[8..16].copy_from_slice(&[0x2000, 0x3010, 0x4020, 0, 0, 0, 0, 0x8000]);
        if !forty.is_empty() {
            let later = forty == "60";
            cpu.state.model = if later { Model::M68060 } else { Model::M68040 };
            cpu.state.cacr = if later { 0xA080_8000 } else { 0x8000_8000 };
            cpu.state.sixty.pcr = 1;
            cpu.state.forty.tt[2] = 0x00FF_C020;
        }
        cpu.run(&mut bus, 1000);
        let clocks = cpu.state.clock;
        for _ in 0..800 {
            cpu.step(&mut bus);
        }
        let each = (cpu.state.clock - clocks) as f64 / 800.0;
        let started = std::time::Instant::now();
        let clocks = cpu.state.clock;
        cpu.run(&mut bus, clocks + 500_000_000);
        let ran = (cpu.state.clock - clocks) as f64 / each;
        println!("{name}: {:.0} million instructions a second", ran / started.elapsed().as_secs_f64() / 1e6);
    }
}
