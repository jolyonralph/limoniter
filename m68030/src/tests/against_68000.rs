//! Random 68000 instructions run on both cores, with random registers, and everything they leave compared.

use super::*;
use limoniter_m68000 as old;

/// 64K of memory for either processor, that knows how to take back what was written to it.
struct Memory {
    bytes: Vec<u8>,
    /// Each byte written, and what was there.
    written: Vec<(u16, u8)>,
    /// The 68000 read a vector, or something that might be one, so it may have taken an exception.
    vector: bool,
}

/// Where the programs are, which the data cache mustn't keep since they're put there from outside.
const PROGRAMS: std::ops::Range<u32> = 0x8000..0x9000;

impl Memory {
    fn set(&mut self, address: u32, byte: u8) {
        let at = address as u16;
        self.written.push((at, self.bytes[usize::from(at)]));
        self.bytes[usize::from(at)] = byte;
    }

    fn get(&self, address: u32) -> u32 {
        u32::from(self.bytes[usize::from(address as u16)])
    }

    fn take_back(&mut self) {
        while let Some((at, byte)) = self.written.pop() {
            self.bytes[usize::from(at)] = byte;
        }
    }
}

impl old::Bus for Memory {
    fn read(&mut self, cycle: old::Cycle) -> Result<(u16, u32), old::BusError> {
        self.vector |= cycle.function == SUPERVISOR_DATA && cycle.address < 0x400;
        Ok(((self.get(cycle.address) << 8 | self.get(cycle.address + 1)) as u16, 0))
    }
    fn write(&mut self, cycle: old::Cycle, data: u16) -> Result<u32, old::BusError> {
        if cycle.upper {
            self.set(cycle.address, (data >> 8) as u8);
        }
        if cycle.lower {
            self.set(cycle.address + 1, data as u8);
        }
        Ok(0)
    }
    fn interrupt_level(&mut self, _: u64) -> u8 {
        0
    }
    fn acknowledge(&mut self, _: u8, _: u64) -> (old::Acknowledge, u32) {
        (old::Acknowledge::Autovector, 0)
    }
    fn reset_devices(&mut self, _: u64) {}
}

impl Bus for Memory {
    fn read(&mut self, address: u32, width: Width, _: u8, _: u64) -> Result<(u32, u32), BusError> {
        Ok(((0..bytes(width)).fold(0, |value, n| value << 8 | self.get(address.wrapping_add(n))), 2))
    }
    fn write(&mut self, address: u32, width: Width, data: u32, _: u8, _: u64) -> Result<u32, BusError> {
        for n in 0..bytes(width) {
            self.set(address.wrapping_add(n), (data >> ((bytes(width) - 1 - n) * 8)) as u8);
        }
        Ok(2)
    }
    fn cacheable(&self, address: u32) -> bool {
        !PROGRAMS.contains(&(address & 0xFFFF))
    }
    fn interrupt_level(&mut self, _: u64) -> u8 {
        0
    }
    fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
        0
    }
    fn reset_devices(&mut self, _: u64) {}
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    /// A register: often a small number or one near a sign's edge, where the flags change.
    fn register(&mut self) -> u32 {
        let value = self.next();
        match self.next() % 8 {
            0 => value & 7,
            1 => (value & 7).wrapping_sub(4),
            2 => 0x8000_0000u32.wrapping_add(value & 3).wrapping_sub(2),
            3 => value & 0xFFFF_0000 | (0x7FFE + (value & 3)),
            4 => value as i16 as u32,
            _ => value,
        }
    }
}

/// Instructions the two chips run differently on purpose.
fn differs(op: u16, words: &[u16], later: bool) -> bool {
    match op {
        // MOVEP, which the 68060 leaves to a program.
        _ if later && op & 0xF138 == 0x0108 => true,
        // RESET, STOP and RTE.
        0x4E70 | 0x4E72 | 0x4E73 => true,
        // MOVEM to -(An) with An in its list.
        _ if op & 0xFFB8 == 0x48A0 => words[0] >> (7 - (op & 7)) & 1 != 0,
        // Branches with $FF, which is a long displacement now.
        _ => op >> 12 == 6 && op & 0xFF == 0xFF,
    }
}

fn compare(seed: u64, rounds: usize, cacr: u32) -> usize {
    compare_with(seed, rounds, State::default(), cacr)
}

fn compare_with(seed: u64, rounds: usize, state: State, cacr: u32) -> usize {
    let mut random = Random(seed);
    let bytes: Vec<u8> = (0..0x1_0000).map(|_| random.next() as u8).collect();
    let mut memories = [bytes.clone(), bytes].map(|bytes| Memory { bytes, written: Vec::new(), vector: false });
    let mut cpu = Cpu::new(state);
    cpu.state.set_cacr(cacr);
    let mut ran = 0;
    let mut kinds = std::collections::HashSet::new();
    for round in 0..rounds {
        let op = random.next() as u16;
        // An index word's bits 8 to 10 mean nothing to the 68000, so they're only random when there isn't one. An
        // odd address stops it, so most numbers are even.
        let index = |mode: u16, register: u16| mode == 6 || mode == 7 && register == 3;
        let indexed = index(op >> 3 & 7, op & 7) || (1..4).contains(&(op >> 12)) && index(op >> 6 & 7, op >> 9 & 7);
        let words: [u16; 4] = std::array::from_fn(|_| {
            random.next() as u16 & if indexed { 0xF8FE } else { 0xFFFF } & if round % 4 != 0 { 0xFFFE } else { 0xFFFF }
        });
        if differs(op, &words, cpu.state.model == Model::M68060) {
            continue;
        }
        let at = PROGRAMS.start + (random.next() & 0xFF0);
        for memory in &mut memories {
            for (n, word) in [op].iter().chain(&words).enumerate() {
                let to = at as usize + n * 2;
                memory.bytes[to..to + 2].copy_from_slice(&word.to_be_bytes());
            }
            memory.written.clear();
        }
        let mut r: [u32; 16] = std::array::from_fn(|_| random.register());
        for (n, register) in r.iter_mut().enumerate() {
            if n > 7 || random.0 >> n & 3 != 0 {
                *register &= !1;
            }
        }
        r[15] &= !1;
        let other = random.next() & !1;
        let supervisor = random.next() & 3 != 0;
        let sr = random.next() as u16 & 0x71F & !0x700 | if supervisor { S } else { 0 };

        let mut state = old::State { r, other_sp: other, sr, ..old::State::default() };
        state.jump(at, [op, words[0]]);
        let mut before = old::Cpu::new(state);
        memories[0].vector = false;
        before.step(&mut memories[0]);
        // MOVE from SR is the supervisor's alone now.
        if memories[0].vector || op & 0xFFC0 == 0x40C0 && !supervisor {
            memories[0].take_back();
            continue;
        }

        cpu.state.r = r;
        cpu.state.sr = sr;
        (cpu.state.usp, cpu.state.isp) = (other, other);
        cpu.state.pc = at;
        cpu.state.held_key = 0;
        cpu.state.instructions.clear();
        cpu.step(&mut memories[1]);
        cpu.push_everything(&mut memories[1]);
        // This memory is seen again every 64K, and a cache that goes by the place can't know that two are the same.
        cpu.state.forty.data = Default::default();
        assert!(!cpu.state.trace_due && !cpu.state.halted);
        if cpu.state.sr & (M | T0) != 0 {
            // Bits the 68000 hasn't got, set by a MOVE to SR. What was written is in neither.
            cpu.state.sr = sr;
            for memory in &mut memories {
                memory.take_back();
            }
            continue;
        }
        let what = || format!("{op:04X} {words:04X?} sr {sr:04X} r {r:08X?} other {other:08X}");
        let (a, b) = (&before.state, &cpu.state);
        assert_eq!(a.r, b.r, "registers, {}\n{:08X?}\n{:08X?}", what(), a.r, b.r);
        // A division that overflows leaves N and Z undefined.
        let undefined = if op & 0xB0C0 == 0x80C0 && op >> 12 == 8 && a.sr & V != 0 { N | Z } else { 0 };
        assert_eq!(a.sr & !undefined, b.sr & !undefined, "flags, {}", what());
        assert_eq!(a.address(), b.pc, "program counter, {}", what());
        assert_eq!((a.user_sp(), a.supervisor_sp()), (b.user_sp(), b.interrupt_sp()), "stacks, {}", what());
        for &(at, _) in memories[0].written.iter().chain(&memories[1].written) {
            assert_eq!(memories[0].get(at.into()), memories[1].get(at.into()), "memory at {at:04X}, {}", what());
        }
        kinds.insert(op);
        ran += 1;
    }
    assert!(kinds.len() > 20_000, "only {} different first words", kinds.len());
    ran
}

#[test]
fn as_the_68000_does_without_caches() {
    let ran = compare(0x1234_5678_9ABC_DEF1, 2_000_000, 0);
    println!("{ran} instructions compared");
    assert!(ran >= 1_000_000, "only {ran}");
}

#[test]
fn as_the_68000_does_with_caches() {
    let ran = compare(0xFEDC_BA98_7654_3211, 2_000_000, ENABLE_INSTRUCTIONS | ENABLE_DATA | WRITE_ALLOCATE);
    println!("{ran} instructions compared");
    assert!(ran >= 1_000_000, "only {ran}");
}

#[test]
fn the_68060_does_too() {
    for (seed, mode, cacr) in [(0x2468_ACE0_1357_9BDF, 0, 0), (0x5A69_788F_96A5_B4C3, 0x20, 0xA080_8000)] {
        let mut state = State { model: Model::M68060, ..a_68040(mode) };
        state.sixty.pcr = 1;
        let ran = compare_with(seed, 1_500_000, state, cacr);
        assert!(ran >= 750_000, "only {ran}");
    }
}

/// A 68040 whose data is in `mode`'s pages: 0 for write-through and $20 for copyback.
fn a_68040(mode: u32) -> State {
    let mut state = State { model: Model::M68040, ..State::default() };
    state.forty.tt[2] = 0x00FF_C000 | mode;
    state
}

#[test]
fn the_68040_does_too_without_caches() {
    let ran = compare_with(0x1357_9BDF_0246_8ACF, 2_000_000, a_68040(0), 0);
    assert!(ran >= 1_000_000, "only {ran}");
}

#[test]
fn the_68040_does_too_with_caches() {
    for (seed, mode) in [(0x7F6E_5D4C_3B2A_1908, 0), (0x0192_A3B4_C5D6_E7F1, 0x20)] {
        let ran = compare_with(seed, 1_500_000, a_68040(mode), 0x8000_8000);
        assert!(ran >= 750_000, "only {ran}");
    }
}
