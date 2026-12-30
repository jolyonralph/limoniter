//! Checked against Motorola's manuals: its timing tables, its exceptions, and arithmetic worked out another way. The
//! programs are words made by hand, so nothing else is needed.

use super::alu::{self, Shift};
use super::*;

mod times;

/// 64K of memory, seen again and again through the address space, with each bus cycle noted down.
struct Machine {
    memory: Vec<u8>,
    /// The cycles as text: r or w, the function code, the address, and its strobe if it's a byte.
    cycles: Vec<String>,
    clocks: Vec<u64>,
    /// The interrupt level from each clock on.
    levels: Vec<(u64, u8)>,
    answer: Acknowledge,
    /// What the machine adds to each cycle, and to an acknowledge.
    wait: u32,
    answer_wait: u32,
    /// Addresses nothing answers at, from the first to the last.
    missing: std::ops::Range<u32>,
    stop_at: Option<u32>,
    resets: Vec<u64>,
    locked: usize,
}

impl Machine {
    fn new() -> Machine {
        let mut machine = Machine {
            memory: vec![0; 0x1_0000],
            cycles: Vec::new(),
            clocks: Vec::new(),
            levels: Vec::new(),
            answer: Acknowledge::Autovector,
            wait: 0,
            answer_wait: 0,
            missing: 0..0,
            stop_at: None,
            resets: Vec::new(),
            locked: 0,
        };
        // Each vector's handler is at $4000 and sixteen bytes on for each, all NOPs.
        for vector in 0..256 {
            machine.put(vector * 4 + 2, &[handler(vector as u8) as u16]);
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

    fn word(&self, address: u32) -> u16 {
        let at = address as usize & 0xFFFE;
        u16::from_be_bytes([self.memory[at], self.memory[at + 1]])
    }

    fn long(&self, address: u32) -> u32 {
        u32::from(self.word(address)) << 16 | u32::from(self.word(address + 2))
    }

    fn note(&mut self, kind: char, cycle: Cycle) -> Result<u32, BusError> {
        let strobe = match (cycle.upper, cycle.lower) {
            (true, true) => "",
            (true, false) => "u",
            _ => "l",
        };
        self.cycles.push(format!("{kind}{}:{:x}{strobe}", cycle.function, cycle.address));
        self.clocks.push(cycle.clock);
        self.locked += usize::from(cycle.locked);
        if self.missing.contains(&cycle.address) { Err(BusError { wait: self.wait }) } else { Ok(self.wait) }
    }

    fn seen(&self) -> String {
        self.cycles.join(" ")
    }
}

impl Bus for Machine {
    fn read(&mut self, cycle: Cycle) -> Result<(u16, u32), BusError> {
        let wait = self.note('r', cycle)?;
        Ok((self.word(cycle.address), wait))
    }
    fn write(&mut self, cycle: Cycle, data: u16) -> Result<u32, BusError> {
        let wait = self.note('w', cycle)?;
        let at = cycle.address as usize & 0xFFFE;
        if cycle.upper {
            self.memory[at] = (data >> 8) as u8;
        }
        if cycle.lower {
            self.memory[at + 1] = data as u8;
        }
        Ok(wait)
    }
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.levels.iter().rev().find(|(from, _)| *from <= clock).map_or(0, |(_, level)| *level)
    }
    fn acknowledge(&mut self, level: u8, clock: u64) -> (Acknowledge, u32) {
        self.cycles.push(format!("a{level}"));
        self.clocks.push(clock);
        (self.answer, self.answer_wait)
    }
    fn reset_devices(&mut self, clock: u64) {
        self.resets.push(clock);
    }
    fn pause(&mut self, address: u32, _: u64) -> bool {
        self.stop_at == Some(address)
    }
}

fn handler(vector: u8) -> u32 {
    0x4000 + u32::from(vector) * 16
}

/// A processor about to run the words at $1000, in supervisor mode with its stack at $9000 and the user's at $8000,
/// D0 to D7 holding 2, 4 and so on, and A0 to A6 pointing at $2000, $2100 and so on.
fn at_start(machine: &mut Machine, words: &[u16]) -> Cpu {
    machine.put(0x1000, words);
    let mut state = State { other_sp: 0x8000, ..State::default() };
    for n in 0..7 {
        state.r[n] = 2 * n as u32 + 2;
        state.r[n + 8] = 0x2000 + 0x100 * n as u32;
    }
    state.r[7] = 16;
    state.r[15] = 0x9000;
    state.jump(0x1000, [machine.word(0x1000), machine.word(0x1002)]);
    Cpu::new(state)
}

/// One instruction run, with a change to the state before it.
fn one(words: &[u16], change: impl FnOnce(&mut State)) -> (Machine, State) {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, words);
    change(&mut cpu.state);
    cpu.step(&mut machine);
    (machine, cpu.state)
}

const USER: u16 = 0;

// ---- Times and bus cycles ----

#[test]
fn instructions_take_the_clocks_and_words_motorola_gives() {
    assert!(times::TIMES.len() > 300);
    for &(name, words, clocks, reads, writes) in times::TIMES {
        let words: Vec<u16> = words.split(' ').map(|w| u16::from_str_radix(w, 16).unwrap()).collect();
        let (machine, state) = one(&words, |_| {});
        let count = |kind: char| machine.cycles.iter().filter(|c| c.starts_with(kind)).count() as u32;
        assert_eq!((state.clock, count('r'), count('w')), (u64::from(clocks), reads, writes), "{name} {words:04x?}: {}", machine.seen());
    }
}

/// Those whose time depends on what they're given, or that the tables give only as a most.
#[test]
fn times_that_depend_on_the_numbers() {
    for (name, words, clocks) in [
        ("beq.s, not taken", &[0x6706][..], 8),
        ("beq.w, not taken", &[0x6700, 0x0100], 12),
        ("bne.s, taken", &[0x6606], 10),
        ("bne.w, taken", &[0x6600, 0x0100], 10),
        ("bra.s", &[0x6006], 10),
        ("bsr.s", &[0x6106], 18),
        ("bsr.w", &[0x6100, 0x0100], 18),
        ("dbra, round again", &[0x51C8, 0xFFFE], 10),
        ("dbt", &[0x50C8, 0xFFFE], 12),
        ("st d0", &[0x50C0], 6),
        ("sf d0", &[0x51C0], 4),
        ("lsl.w d0,d1, by 2", &[0xE169], 10),
        ("lsl.l #8,d1", &[0xE189], 24),
        ("bchg d0,d1, bit 2", &[0x0141], 6),
        ("bchg d7,d1, bit 16", &[0x0F41], 8),
        ("bset d7,d1, bit 16", &[0x0FC1], 8),
        ("bclr d0,d1, bit 2", &[0x0181], 8),
        ("bclr d7,d1, bit 16", &[0x0F81], 10),
        ("btst d7,d1, bit 16", &[0x0F01], 6),
        ("btst d0,#4", &[0x013C, 4], 10),
        ("mulu #0,d0", &[0xC0FC, 0], 42),
        ("mulu #$ffff,d0", &[0xC0FC, 0xFFFF], 74),
        ("muls #$5555,d0", &[0xC1FC, 0x5555], 74),
        ("muls #$ffff,d0", &[0xC1FC, 0xFFFF], 44),
        ("divu #1,d0, too big never", &[0x80FC, 1], 138),
        ("chk d1,d0, within", &[0x4181], 10),
        ("trapv, no overflow", &[0x4E76], 4),
        ("trap #0", &[0x4E40], 34),
        ("illegal", &[0x4AFC], 34),
        ("line a", &[0xA123], 34),
        ("line f", &[0xF123], 34),
        ("reset", &[0x4E70], 132),
        ("stop", &[0x4E72, 0x2700], 4),
        ("rts", &[0x4E75], 16),
        ("rte", &[0x4E73], 20),
        ("rtr", &[0x4E77], 20),
    ] {
        assert_eq!(one(words, |_| {}).1.clock, clocks, "{name}");
    }
    // DBRA at the end of its count looks at the branch's target on its way on.
    let (machine, state) = one(&[0x51C8, 0x00FE], |s| s.r[0] = 0xABCD_0000);
    assert_eq!((state.clock, state.address(), state.r[0]), (14, 0x1004, 0xABCD_FFFF));
    assert_eq!(machine.seen(), "r6:1100 r6:1004 r6:1006");
    assert_eq!(one(&[0x4E76], |s| s.sr |= V).1.clock, 34, "TRAPV that traps");
    assert_eq!(one(&[0x4181], |s| s.r[0] = 5).1.clock, 38, "CHK, past the bound");
    assert_eq!(one(&[0x4181], |s| s.r[0] = 0xFFFF).1.clock, 40, "CHK, below 0");
    assert_eq!(one(&[0x80C1], |s| s.r[1] = 0).1.clock, 38, "DIVU by 0");
}

/// The order, width and function codes of what the bus sees.
#[test]
fn bus_cycles_come_in_the_chips_order() {
    for (name, words, seen) in [
        ("nop", &[0x4E71][..], "r6:1004"),
        ("move.w (a0),(a1)", &[0x3290], "r5:2000 w5:2100 r6:1004"),
        ("move.w d0,-(a1) fetches first", &[0x3300], "r6:1004 w5:20fe"),
        ("move.l d0,(a1) is high word first", &[0x2280], "w5:2100 w5:2102 r6:1004"),
        ("move.l d0,-(a1) is low word first", &[0x2300], "r6:1004 w5:20fe w5:20fc"),
        ("move.b 1(a0),d0", &[0x1028, 1], "r6:1004 r5:2000l r6:1006"),
        ("move.w d0,$3000.l fetches past it first", &[0x33C0, 0, 0x3000], "r6:1004 r6:1006 w5:3000 r6:1008"),
        ("move.w (a0),$3000.l writes sooner", &[0x33D0, 0, 0x3000], "r5:2000 r6:1004 w5:3000 r6:1006 r6:1008"),
        ("move.w 4(pc),d0 reads as a program", &[0x303A, 4], "r6:1004 r6:1006 r6:1006"),
        ("add.l d0,(a0) puts back low word first", &[0xD190], "r5:2000 r5:2002 r6:1004 w5:2002 w5:2000"),
        ("clr.w (a0) reads first", &[0x4250], "r5:2000 r6:1004 w5:2000"),
        ("addx.l -(a0),-(a1)", &[0xD388], "r5:1ffe r5:1ffc r5:20fe r5:20fc w5:20fe r6:1004 w5:20fc"),
        ("abcd -(a0),-(a1)", &[0xC308], "r5:1ffel r5:20fel r6:1004 w5:20fel"),
        ("cmpm.w (a0)+,(a1)+", &[0xB348], "r5:2000 r5:2100 r6:1004"),
        ("movem.l d0/a0,-(a1)", &[0x48E1, 0x8080], "r6:1004 w5:20fe w5:20fc w5:20fa w5:20f8 r6:1006"),
        ("movem.w (a0)+,d0/d1 reads a word more", &[0x4C98, 3], "r6:1004 r5:2000 r5:2002 r5:2004 r6:1006"),
        ("movep.w d0,1(a0)", &[0x0188, 1], "r6:1004 w5:2000l w5:2002l r6:1006"),
        ("movep.l 0(a0),d0", &[0x0148, 0], "r6:1004 r5:2000u r5:2002u r5:2004u r5:2006u r6:1006"),
        ("jsr (a0) fetches, pushes, fetches", &[0x4E90], "r6:2000 w5:8ffc w5:8ffe r6:2002"),
        ("bsr.s pushes first", &[0x6106], "w5:8ffc w5:8ffe r6:1008 r6:100a"),
        ("pea 4(a0)", &[0x4868, 4], "r6:1004 r6:1006 w5:8ffc w5:8ffe"),
        ("pea $3000.w pushes before its last fetch", &[0x4878, 0x3000], "r6:1004 w5:8ffc w5:8ffe r6:1006"),
        ("link a0,#-4", &[0x4E50, 0xFFFC], "r6:1004 w5:8ffc w5:8ffe r6:1006"),
        ("move d0,ccr fetches again", &[0x44C0], "r6:1002 r6:1004"),
        ("rte, to user mode", &[0x4E73], "r5:9000 r5:9002 r5:9004 r2:0 r2:2"),
        ("trap #1", &[0x4E41], "w5:8ffe w5:8ffa w5:8ffc r5:84 r5:86 r6:4210 r6:4212"),
    ] {
        assert_eq!(one(words, |_| {}).0.seen(), seen, "{name}");
    }
    let (machine, state) = one(&[0x3010], |s| s.set_sr(USER));
    assert_eq!((machine.seen().as_str(), state.r[0]), ("r1:2000 r2:1004", 0), "user mode's function codes");
}

#[test]
fn tas_holds_the_bus_between_its_read_and_its_write() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4AD0]);
    machine.memory[0x2000] = 0x41;
    cpu.step(&mut machine);
    assert_eq!((machine.seen().as_str(), machine.locked, machine.memory[0x2000]), ("r5:2000u w5:2000u r6:1004", 2, 0xC1));
    assert_eq!((machine.clocks, cpu.state.clock), (vec![0, 6, 10], 14));
}

#[test]
fn waits_put_off_everything_after_them() {
    let mut machine = Machine::new();
    machine.wait = 2;
    let mut cpu = at_start(&mut machine, &[0x3290]);
    cpu.step(&mut machine);
    assert_eq!((machine.clocks, cpu.state.clock), (vec![0, 6, 12], 18));
}

/// The two words already fetched are what runs, whatever's been written over them.
#[test]
fn a_program_that_changes_the_next_instruction_runs_the_old_one() {
    let mut machine = Machine::new();
    // move.w d0,(a0) with a0 at the very next instruction, moveq #1,d1, which it makes a NOP; then moveq #2,d2,
    // changed by a second write in time.
    let mut cpu = at_start(&mut machine, &[0x3080, 0x7201, 0x3280, 0x4E71, 0x7402]);
    (cpu.state.r[0], cpu.state.r[8], cpu.state.r[9]) = (0x4E71, 0x1002, 0x1008);
    for _ in 0..5 {
        cpu.step(&mut machine);
    }
    assert_eq!(machine.word(0x1002), 0x4E71);
    assert_eq!((cpu.state.r[1], cpu.state.r[2]), (1, 6));
}

// ---- Results ----

/// Each instruction with D0 and D1 before it, and D0 and the flags (X, N, Z, V, C) after it.
#[test]
fn results_and_flags() {
    const XC: u16 = X | C;
    for (name, words, d0, d1, before, after, flags) in [
        ("add.b d1,d0", &[0xD001][..], 0x1234_567F, 1, 0, 0x1234_5680, N | V),
        ("add.b d1,d0", &[0xD001], 0x1234_56FF, 1, 0, 0x1234_5600, Z | XC),
        ("add.w d1,d0", &[0xD041], 0x8000, 0x8000, 0, 0, Z | V | XC),
        ("add.l d1,d0", &[0xD081], 0x7FFF_FFFF, 1, 0, 0x8000_0000, N | V),
        ("sub.b d1,d0", &[0x9001], 0x80, 1, 0, 0x7F, V),
        ("sub.w d1,d0", &[0x9041], 0, 1, 0, 0xFFFF, N | XC),
        ("sub.l d1,d0", &[0x9081], 5, 5, X, 0, Z),
        ("cmp.w d1,d0 leaves x", &[0xB041], 0, 1, X, 0, XC | N),
        ("cmp.b d1,d0", &[0xB001], 7, 7, 0, 7, Z),
        ("addx.b d1,d0 keeps z", &[0xD101], 0, 0, X | Z, 1, 0),
        ("addx.w d1,d0 leaves z set", &[0xD141], 0xFFFF, 0, X | Z, 0, Z | XC),
        ("addx.w d1,d0 never sets z", &[0xD141], 0xFFFF, 0, X, 0, XC),
        ("subx.l d1,d0", &[0x9181], 0, 0, X, 0xFFFF_FFFF, N | XC),
        ("abcd d1,d0", &[0xC101], 0x99, 1, Z, 0, Z | XC),
        ("abcd d1,d0 with x", &[0xC101], 0x45, 0x38, X, 0x84, N | V),
        ("sbcd d1,d0", &[0x8101], 0x20, 0x21, 0, 0x99, N | XC),
        ("nbcd d0", &[0x4800], 1, 0, 0, 0x99, N | XC),
        ("neg.b d0", &[0x4400], 0x80, 0, 0, 0x80, N | V | XC),
        ("neg.w d0", &[0x4440], 0, 0, X, 0, Z),
        ("negx.w d0", &[0x4040], 0, 0, X | Z, 0xFFFF, N | XC),
        ("not.w d0", &[0x4640], 0x1_FFFF, 0, X, 0x1_0000, X | Z),
        ("clr.b d0", &[0x4200], 0x1234, 0, X | N | V | C, 0x1200, X | Z),
        ("tst.b d0", &[0x4A00], 0x180, 0, V | C, 0x180, N),
        ("and.w d1,d0", &[0xC041], 0xF0F0, 0x0F0F, V | C, 0, Z),
        ("or.b d1,d0", &[0x8001], 0x40, 0x80, 0, 0xC0, N),
        ("eor.l d1,d0", &[0xB380], 5, 5, 0, 0, Z),
        ("moveq #-1,d0", &[0x70FF], 0, 0, X | V, 0xFFFF_FFFF, X | N),
        ("ext.w d0", &[0x4880], 0x1234_0080, 0, 0, 0x1234_FF80, N),
        ("ext.l d0", &[0x48C0], 0x8000, 0, 0, 0xFFFF_8000, N),
        ("swap d0", &[0x4840], 0x1234_8765, 0, 0, 0x8765_1234, N),
        ("addq.w #8,d0", &[0x5040], 0xFFFF_FFF8, 0, 0, 0xFFFF_0000, Z | XC),
        ("subq.b #1,d0", &[0x5300], 0, 0, 0, 0xFF, N | XC),
        ("asl.b #1,d0", &[0xE300], 0x40, 0, 0, 0x80, N | V),
        ("asl.w #8,d0", &[0xE140], 0x0180, 0, 0, 0x8000, N | V | XC),
        ("asr.b #8,d0", &[0xE000], 0x80, 0, 0, 0xFF, N | XC),
        ("lsr.w d1,d0 by 16", &[0xE268], 0x8000, 16, 0, 0, Z | XC),
        ("lsr.w d1,d0 by 17", &[0xE268], 0x8000, 17, 0, 0, Z),
        ("lsr.l d1,d0 by 64 is by none", &[0xE2A8], 0x8000, 64, X | C, 0x8000, X),
        ("rol.b #1,d0", &[0xE318], 0x81, 0, X, 3, XC),
        ("ror.l #1,d0", &[0xE298], 1, 0, 0, 0x8000_0000, N | C),
        ("roxl.b #1,d0", &[0xE310], 0x80, 0, X, 1, XC),
        ("roxr.w #1,d0", &[0xE250], 1, 0, 0, 0, Z | XC),
        ("roxr.w d1,d0 by none has x in c", &[0xE270], 1, 0, X, 1, XC),
        ("btst #31,d0", &[0x0800, 31], 0x8000_0000, 0, N | Z, 0x8000_0000, N),
        ("bset #33,d0 is bit 1", &[0x08C0, 33], 0, 0, 0, 2, Z),
        ("bchg d1,d0", &[0x0340], 0x10, 4, 0, 0, 0),
        ("bclr d1,d0", &[0x0380], 0x10, 3, 0, 0x10, Z),
        ("mulu d1,d0", &[0xC0C1], 0xFFFF_FFFF, 0xFFFF, C | V, 0xFFFE_0001, N),
        ("muls d1,d0", &[0xC1C1], 0xFFFF, 2, 0, 0xFFFF_FFFE, N),
        ("divu d1,d0", &[0x80C1], 100_007, 10, C, 7 << 16 | 10_000, 0),
        ("divu d1,d0, too big", &[0x80C1], 0x10_0000, 1, C, 0x10_0000, N | V),
        ("divs d1,d0", &[0x81C1], -7i32 as u32, 2, C, 0xFFFF_FFFD, N),
        ("divs d1,d0, to -32768", &[0x81C1], 0x8000, 0xFFFF, C, 0x8000, N),
        ("divs d1,d0, to 32768", &[0x81C1], 0x8000, 1, C, 0x8000, N | V),
        ("divs d1,d0, the most negative", &[0x81C1], 0x8000_0000, 0xFFFF, 0, 0x8000_0000, N | V),
        ("seq d0", &[0x57C0], 0x1200, 0, Z, 0x12FF, Z),
        ("sgt d0", &[0x5EC0], 0x12FF, 0, N, 0x1200, N),
        ("tas d0", &[0x4AC0], 0, 0, C, 0x80, Z),
        ("ori #3,ccr", &[0x003C, 3], 0, 0, N, 0, N | V | C),
        ("andi #3,ccr", &[0x023C, 3], 0, 0, 0x1F, 0, V | C),
        ("eori #$ff,ccr", &[0x0A3C, 0xFF], 0, 0, N, 0, 0x17),
        ("move d1,ccr", &[0x44C1], 0, 0xFFE5, 0, 0, Z | C),
    ] {
        let (_, state) = one(words, |s| {
            (s.r[0], s.r[1]) = (d0, d1);
            s.sr |= before;
        });
        assert_eq!((state.r[0], state.sr & 0x1F), (after, flags), "{name}: {:x} and {:x}", state.r[0], state.sr & 0x1F);
    }
}

#[test]
fn address_registers_and_the_stack() {
    let a = |words: &[u16], n: usize| one(words, |s| s.r[0] = 0x8000).1.r[8 + n];
    assert_eq!(a(&[0x3040], 0), 0xFFFF_8000, "MOVEA.W spreads the sign");
    assert_eq!(a(&[0xD0C0], 0), 0xFFFF_A000, "ADDA.W too");
    assert_eq!(a(&[0x5048], 0), 0x2008, "ADDQ.W takes all of an address register");
    assert_eq!(a(&[0x43F0, 0x08FF], 1), 0x2000 + 0x8000 - 1, "LEA -1(A0,D0.L)");
    assert_eq!(a(&[0x43F0, 0x00FF], 1), 0xFFFF_9FFF, "LEA -1(A0,D0.W)");
    assert_eq!(a(&[0x43FA, 0x0010], 1), 0x1012, "LEA 16(PC) counts from its own word");
    assert_eq!(a(&[0x1E1F], 7), 0x9002, "a byte off the stack takes a word");
    assert_eq!(a(&[0x1F00], 7), 0x8FFE);
    let (machine, state) = one(&[0x4E57, 0xFFF0], |_| {});
    assert_eq!((machine.long(0x8FFC), state.r[15]), (0x9000, 0x8FEC), "LINK A7 pushes it as it was");
    let (_, state) = one(&[0x4E5F], |_| {});
    assert_eq!(state.r[15], 0, "UNLK A7 ends with what it read");
    let (_, state) = one(&[0xC188], |_| {});
    assert_eq!((state.r[0], state.r[8]), (0x2000, 2), "EXG D0,A0");
    let (machine, state) = one(&[0x48D0, 0x8001], |_| {});
    assert_eq!((machine.long(0x2000), machine.long(0x2004), state.r[8]), (2, 0x9000, 0x2000), "MOVEM.L D0/A7,(A0)");
    let (machine, _) = one(&[0x48E0, 0x0080], |_| {});
    assert_eq!(machine.long(0x1FFC), 0x2000, "MOVEM.L A0,-(A0) stores A0 as it was");
}

#[test]
fn every_condition_on_every_setting_of_the_flags() {
    for flags in 0..16u16 {
        let on = |bit: u16| flags & bit != 0;
        let less = on(N) != on(V);
        let want = [true, false, !on(C) && !on(Z), on(C) || on(Z), !on(C), on(C), !on(Z), on(Z), !on(V), on(V), !on(N), on(N), !less, less, !less && !on(Z), less || on(Z)];
        for (condition, want) in want.into_iter().enumerate() {
            let (_, state) = one(&[0x50C0 | (condition as u16) << 8], |s| s.sr |= flags);
            assert_eq!(state.r[0] == 0xFF, want, "condition {condition}, flags {flags:x}");
        }
    }
}

/// A list of numbers that has the awkward ones, and others spread about.
fn numbers() -> Vec<u32> {
    let mut seed = 0x1234_5678u32;
    let mut all = vec![0, 1, 2, 0x7F, 0x80, 0xFF, 0x7FFF, 0x8000, 0xFFFF, 0x1_0000, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_8000, 0xFFFF_FFFF];
    all.extend((0..60).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed >> (seed & 15)
    }));
    all
}

fn sums_agree<const SIZE: u32>() {
    let bits = SIZE * 8;
    let mask = u64::from(alu::mask::<SIZE>());
    let signed = |v: u64| i64::from(alu::extend::<SIZE>(v as u32) as i32);
    let low = -(1i64 << (bits - 1));
    for a in numbers() {
        for b in numbers() {
            for carry in [false, true] {
                let (a, b) = (u64::from(a) & mask, u64::from(b) & mask);
                let check = |got: (u32, u16), all: u64, real: i64, what: &str| {
                    let answer = (all & mask) as u32;
                    let borrowed = all >> bits & 1 != 0;
                    let want = alu::nz::<SIZE>(answer) | if borrowed { X | C } else { 0 } | if real < low || real >= -low { V } else { 0 };
                    assert_eq!(got, (answer, want), "{a:x} {what} {b:x}, {carry}, {SIZE}");
                };
                let x = i64::from(carry);
                check(alu::add::<SIZE>(a as u32, b as u32, carry), a + b + x as u64, signed(a) + signed(b) + x, "+");
                check(alu::sub::<SIZE>(a as u32, b as u32, carry), a.wrapping_sub(b).wrapping_sub(x as u64), signed(a) - signed(b) - x, "-");
            }
        }
    }
}

#[test]
fn sums_agree_with_wider_ones() {
    sums_agree::<1>();
    sums_agree::<2>();
    sums_agree::<4>();
}

/// Shifts by n places are n shifts by one, with V for any change of sign on the way.
fn shifts_agree<const SIZE: u32>() {
    for kind in [Shift::Arithmetic, Shift::Logical, Shift::ThroughX, Shift::Around] {
        for left in [false, true] {
            for value in numbers() {
                for at_first in [false, true] {
                    let value = value & alu::mask::<SIZE>();
                    let (mut now, mut flags) = alu::shift::<SIZE>(kind, left, value, 0, at_first);
                    let mut overflow = 0;
                    for count in 1..64 {
                        let top = alu::top::<SIZE>();
                        let (out, x) = (if left { now & top != 0 } else { now & 1 != 0 }, flags & X != 0);
                        let came_in = match kind {
                            Shift::Arithmetic => !left && now & top != 0,
                            Shift::Logical => false,
                            Shift::ThroughX => x,
                            Shift::Around => out,
                        };
                        let next = if left { (now << 1) & alu::mask::<SIZE>() | u32::from(came_in) } else { now >> 1 | if came_in { top } else { 0 } };
                        if kind == Shift::Arithmetic && left && (next ^ now) & top != 0 {
                            overflow = V;
                        }
                        let new_x = if kind == Shift::Around { x } else { out };
                        now = next;
                        flags = alu::nz::<SIZE>(now) | overflow | if out { C } else { 0 } | if new_x { X } else { 0 };
                        assert_eq!(alu::shift::<SIZE>(kind, left, value, count, at_first), (now, flags), "{kind:?} {left} {value:x} by {count}, {SIZE}");
                    }
                }
            }
        }
    }
}

#[test]
fn shifts_agree_with_one_place_at_a_time() {
    shifts_agree::<1>();
    shifts_agree::<2>();
    shifts_agree::<4>();
}

#[test]
fn divides_agree_with_plain_division() {
    let mut fitted = 0;
    for dividend in numbers() {
        for divisor in numbers().into_iter().map(|n| n as u16).filter(|n| *n != 0) {
            let (answer, clocks) = alu::divide_unsigned(dividend, divisor);
            let (quotient, remainder) = (dividend / u32::from(divisor), dividend % u32::from(divisor));
            assert_eq!(answer, u16::try_from(quotient).ok().map(|q| (q, remainder as u16)), "{dividend:x} / {divisor:x}");
            // Motorola says at most 140 and 158.
            assert!(if answer.is_some() { (76..=136).contains(&clocks) } else { clocks == 10 });
            fitted += u32::from(answer.is_some());

            let (answer, clocks) = alu::divide_signed(dividend, divisor);
            let (a, b) = (i64::from(dividend as i32), i64::from(divisor as i16));
            assert_eq!(answer, i16::try_from(a / b).ok().map(|q| (q as u16, (a % b) as u16)), "{a} / {b}");
            assert!((120..=158).contains(&clocks) || answer.is_none() && [16, 18].contains(&clocks), "{a} / {b} in {clocks}");
        }
    }
    assert!(fitted > 1000);
}

#[test]
fn decimal_sums_agree_with_decimal() {
    let coded = |n: u32| (n / 10 * 16 + n % 10) as u8;
    for a in 0..100 {
        for b in 0..100 {
            for x in 0..2 {
                let (sum, flags) = alu::add_decimal(coded(a), coded(b), x != 0);
                let all = a + b + x;
                assert_eq!((sum, flags & (X | Z | C)), (coded(all % 100), if all > 99 { X | C } else { 0 } | if all % 100 == 0 { Z } else { 0 }), "{a} + {b} + {x}");
                let (left, flags) = alu::sub_decimal(coded(a), coded(b), x != 0);
                let all = 100 + a - b - x;
                assert_eq!((left, flags & (X | Z | C)), (coded(all % 100), if all < 100 { X | C } else { 0 } | if all % 100 == 0 { Z } else { 0 }), "{a} - {b} - {x}");
            }
        }
    }
    // Digits past 9, as the chip has them.
    assert_eq!(alu::add_decimal(0x0F, 0x0F, false), (0x24, 0));
    assert_eq!(alu::add_decimal(0xFF, 0xFF, true), (0x65, X | C));
    assert_eq!(alu::sub_decimal(0, 0xFF, false), (0x9B, N | X | C));
}

#[test]
fn every_first_word_is_known_for_what_it_is() {
    let kinds = decode::table();
    let count = |kind: decode::Kind| kinds.iter().filter(|k| **k == kind).count();
    assert_eq!((count(decode::Kind::LineA), count(decode::Kind::LineF)), (4096, 4096));
    assert_eq!(0x10000 - 8192 - count(decode::Kind::Illegal), LEGAL);
    for (word, what) in [
        (0x4AFC, "ILLEGAL itself"),
        (0x4AFA, "Motorola's own"),
        (0x4848, "BKPT, a 68010's"),
        (0x42C0, "MOVE from CCR, a 68010's"),
        (0x4E7A, "MOVEC"),
        (0x4E74, "RTD"),
        (0x1048, "MOVEA.B"),
        (0x1008, "MOVE.B from an address register"),
        (0x003A, "ORI to something counted from PC"),
        (0x4AB9 + 1, "TST of the same"),
        (0x0C3A, "CMPI with the same"),
        (0x083C, "BTST #n,#n"),
        (0xE8D0, "a bit field, a 68020's"),
        (0x7100, "MOVEQ with bit 8 set"),
        (0x8140, "PACK"),
        (0xC180, "what EXG leaves out"),
        (0x41C0, "LEA of a register"),
        (0x4C98 & !0x80 | 0x40, "a long multiply"),
    ] {
        assert_eq!(kinds[word], decode::Kind::Illegal, "{what}");
    }
}

/// The words that are 68000 instructions, the same ones Limoniter's disassembler and timing table know.
const LEGAL: usize = 45_815;

// ---- Exceptions ----

/// The short stack frame: the status and the address to go back to.
fn frame(machine: &Machine, state: &State) -> (u16, u32) {
    (machine.word(state.r[15]), machine.long(state.r[15] + 2))
}

#[test]
fn each_exception_has_its_vector_and_goes_back_to_the_right_place() {
    for (name, words, sr, vector, back) in [
        ("illegal", &[0x4AFC][..], S, 4, 0x1000),
        ("line a", &[0xA000], USER, 10, 0x1000),
        ("line f", &[0xF000], S, 11, 0x1000),
        ("divu #0,d0", &[0x80FC, 0], USER, 5, 0x1004),
        ("divs #0,d0", &[0x81FC, 0], S, 5, 0x1004),
        ("chk #1,d0", &[0x41BC, 1], USER, 6, 0x1004),
        ("trapv", &[0x4E76], S | V, 7, 0x1002),
        ("trap #15", &[0x4E4F], USER, 47, 0x1002),
        ("stop in user mode", &[0x4E72, 0x2000], USER, 8, 0x1000),
        ("reset in user mode", &[0x4E70], USER, 8, 0x1000),
        ("rte in user mode", &[0x4E73], USER, 8, 0x1000),
        ("move d0,sr in user mode", &[0x46C0], USER, 8, 0x1000),
        ("andi #0,sr in user mode", &[0x027C, 0], USER, 8, 0x1000),
        ("move usp,a0 in user mode", &[0x4E68], USER, 8, 0x1000),
    ] {
        let (machine, state) = one(words, |s| s.set_sr(sr));
        // In user mode what A7 was is the user's, and the frame's on the supervisor's.
        assert_eq!(state.address(), handler(vector), "{name}");
        assert_eq!(state.r[15], 0x9000 - 6, "{name}");
        assert_eq!((frame(&machine, &state).1, frame(&machine, &state).0 & !0x1F), (back, sr & !0x1F), "{name}");
        assert_eq!(state.sr & (S | T), S, "{name}");
    }
    let (_, state) = one(&[0x40C0], |s| s.set_sr(USER | C));
    assert_eq!((state.address(), state.r[0]), (0x1002, 1), "MOVE from SR is anyone's on a 68000");
    // A divide by 0 leaves the register, and the flags the chip makes.
    let (machine, state) = one(&[0x80FC, 0], |s| s.r[0] = 0x8000_0001);
    assert_eq!((state.r[0], frame(&machine, &state).0 & 0x1F), (0x8000_0001, N));
    let (machine, state) = one(&[0x81FC, 0], |s| s.r[0] = 0x8000_0001);
    assert_eq!(frame(&machine, &state).0 & 0x1F, Z);
}

#[test]
fn mode_changes_swap_the_stack_pointers() {
    let (_, state) = one(&[0x46FC, 0x0000], |_| {});
    assert_eq!((state.sr, state.r[15], state.user_sp(), state.supervisor_sp()), (0, 0x8000, 0x8000, 0x9000));
    let (_, state) = one(&[0x4E60], |_| {});
    assert_eq!(state.user_sp(), 0x2000, "MOVE A0,USP");
    let (_, state) = one(&[0x46FC, 0xFFFF], |_| {});
    assert_eq!(state.sr, 0xA71F, "only the bits there are");
}

/// The long stack frame, from the top down.
fn long_frame(machine: &Machine, state: &State) -> (u16, u32, u16, u16, u32) {
    let sp = state.r[15];
    (machine.word(sp), machine.long(sp + 2), machine.word(sp + 6), machine.word(sp + 8), machine.long(sp + 10))
}

#[test]
fn a_word_at_an_odd_address_is_an_address_error() {
    let (machine, state) = one(&[0x3010], |s| s.r[8] = 0xFF00_2001);
    // Read, an instruction's, supervisor data; the opcode's upper bits with them.
    assert_eq!(long_frame(&machine, &state), (0x3000 | 0x15, 0xFF00_2001, 0x3010, 0x2700, 0x1002));
    assert_eq!((state.address(), state.r[15], state.clock), (handler(3), 0x9000 - 14, 4 + 8 + 28 + 8 + 10));
    assert_eq!(machine.seen(), "w5:8ffe w5:8ffa w5:8ffc w5:8ff8 w5:8ff6 w5:8ff2 w5:8ff4 r5:c r5:e r6:4030 r6:4032", "the odd one never gets to the bus");
    let (machine, state) = one(&[0x3080], |s| {
        s.r[8] = 0x2001;
        s.set_sr(USER);
    });
    assert_eq!(long_frame(&machine, &state).0, 0x3080 | 1, "written, user data");
    let (machine, state) = one(&[0x4ED0], |s| s.r[8] = 0x2001);
    assert_eq!(long_frame(&machine, &state), (0x4EC0 | 0x16, 0x2001, 0x4ED0, 0x2700, 0x1002), "a jump, from the program");
    let (_, state) = one(&[0x1010], |s| s.r[8] = 0x2001);
    assert_eq!(state.address(), 0x1002, "a byte may be anywhere");
}

#[test]
fn no_answer_is_a_bus_error() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x3010]);
    machine.missing = 0x2000..0x2002;
    machine.wait = 6;
    cpu.step(&mut machine);
    assert_eq!(long_frame(&machine, &cpu.state).1, 0x2000);
    assert_eq!(long_frame(&machine, &cpu.state).0 & 0x1F, 0x15);
    assert_eq!(cpu.state.address(), handler(2));
    assert_eq!(machine.clocks[..2], [0, 10 + 12], "eight clocks and four more before the first is stacked");
    assert_eq!(cpu.state.r[0], 2, "nothing read");
    // The supervisor's mark is on one made while an exception's being dealt with, and it's no instruction's.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4AFC]);
    machine.missing = handler(4)..handler(4) + 2;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.address(), long_frame(&machine, &cpu.state).0 & 0x1F), (handler(2), 0x1E));
}

#[test]
fn an_error_within_an_error_halts_until_a_reset() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x3010]);
    (cpu.state.r[8], cpu.state.r[15]) = (1, 0x9001);
    cpu.step(&mut machine);
    assert!(cpu.state.halted);
    let before = (cpu.state.clock, machine.cycles.len());
    cpu.step(&mut machine);
    assert_eq!((cpu.state.clock, machine.cycles.len()), (before.0 + 4, before.1), "only the clock goes on");
    machine.put(0, &[0, 0x9000, 0, 0x1000]);
    cpu.reset(&mut machine);
    assert!(!cpu.state.halted);
    assert_eq!(cpu.state.address(), 0x1000);
}

#[test]
fn a_reset_fetches_its_stack_and_its_start() {
    let mut machine = Machine::new();
    machine.put(0, &[0x0001, 0x2345 & !1, 0, 0x1000]);
    let mut cpu = Cpu::default();
    cpu.reset(&mut machine);
    assert_eq!((cpu.state.r[15], cpu.state.address(), cpu.state.sr, cpu.state.clock), (0x1_2344, 0x1000, 0x2700, 40));
    assert_eq!(machine.seen(), "r6:0 r6:2 r6:4 r6:6 r6:1000 r6:1002");
    machine.put(4, &[0, 0x1001]);
    cpu.reset(&mut machine);
    assert!(cpu.state.halted, "an odd start");
}

#[test]
fn the_reset_instruction_pulls_the_line_for_124_clocks() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E70]);
    cpu.step(&mut machine);
    assert_eq!((machine.resets, machine.clocks, cpu.state.address()), (vec![4], vec![128], 0x1002));
}

// ---- Trace ----

#[test]
fn trace_comes_after_each_instruction() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x7001, 0x7002]);
    cpu.state.sr |= T;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[0], cpu.state.address()), (1, 0x1002));
    let before = cpu.state.clock;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.address(), cpu.state.clock - before, cpu.state.sr & T), (handler(9), 34, 0));
    assert_eq!(frame(&machine, &cpu.state), (T | 0x2700, 0x1002));
    cpu.step(&mut machine);
    assert_eq!(cpu.state.address(), handler(9) + 2, "the handler isn't traced");
}

#[test]
fn what_trace_follows_and_what_it_does_not() {
    let run = |words: &[u16], sr: u16, change: fn(&mut State)| {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, words);
        cpu.state.set_sr(sr);
        change(&mut cpu.state);
        cpu.step(&mut machine);
        let first = cpu.state.address();
        cpu.step(&mut machine);
        (first, cpu.state.address(), frame(&machine, &cpu.state).1)
    };
    let traced = handler(9);
    // A trap is dealt with first, then traced at its handler's first instruction.
    assert_eq!(run(&[0x4E40], S | T, |_| {}), (handler(32), traced, handler(32)));
    assert_eq!(run(&[0x80FC, 0], S | T, |_| {}), (handler(5), traced, handler(5)));
    // One that's refused, or given up on, never ran.
    assert_eq!(run(&[0x4AFC], S | T, |_| {}).1, handler(4) + 2);
    assert_eq!(run(&[0x4E70], T, |_| {}).1, handler(8) + 2);
    assert_eq!(run(&[0x3010], S | T, |s| s.r[8] = 1).1, handler(3) + 2);
    // It's the bit before the instruction that counts.
    assert_eq!(run(&[0x46FC, 0xA000, 0x4E71], S, |_| {}).1, 0x1006, "turned on");
    assert_eq!(run(&[0x46FC, 0x2000], S | T, |_| {}).1, traced, "turned off");
    // STOP doesn't stop if it's traced.
    assert_eq!(run(&[0x4E72, 0x2000], S | T, |_| {}), (0x1004, traced, 0x1004));
}

// ---- Interrupts and STOP ----

fn interrupted(level: u8, mask: u16, answer: Acknowledge) -> (Machine, Cpu) {
    let mut machine = Machine::new();
    machine.levels = vec![(0, level)];
    machine.answer = answer;
    let mut cpu = at_start(&mut machine, &[0x4E71; 4]);
    cpu.state.sr = S | mask << 8;
    cpu.step(&mut machine);
    machine.cycles.clear();
    cpu.state.clock = 0;
    (machine, cpu)
}

#[test]
fn an_interrupt_is_acknowledged_and_goes_to_its_vector() {
    for (answer, vector) in [(Acknowledge::Autovector, 28), (Acknowledge::Vector(0x40), 0x40), (Acknowledge::Spurious, 24), (Acknowledge::Vector(15), 15)] {
        let (mut machine, mut cpu) = interrupted(4, 3, answer);
        cpu.step(&mut machine);
        assert_eq!((cpu.state.address(), cpu.state.clock, cpu.state.sr), (handler(vector), 44, S | 4 << 8), "{answer:?}");
        assert_eq!(frame(&machine, &cpu.state), (S | 3 << 8, 0x1002));
        let at = u32::from(vector) * 4;
        let to = handler(vector);
        // The low half of the address is stacked before the acknowledge, the rest after.
        assert_eq!(machine.seen(), format!("w5:8ffe a4 w5:8ffa w5:8ffc r5:{at:x} r5:{:x} r6:{to:x} r6:{:x}", at + 2, to + 2));
    }
    let (mut machine, mut cpu) = interrupted(4, 3, Acknowledge::Autovector);
    machine.answer_wait = 10;
    cpu.step(&mut machine);
    assert_eq!(cpu.state.clock, 54, "the wait for the E clock");
}

#[test]
fn the_mask_holds_off_its_level_and_below() {
    for level in 1..=6u8 {
        for mask in 0..=7 {
            let (mut machine, mut cpu) = interrupted(level, mask, Acknowledge::Autovector);
            cpu.step(&mut machine);
            let taken = cpu.state.address() == handler(24 + level);
            assert_eq!(taken, u16::from(level) > mask, "level {level}, mask {mask}");
            if taken {
                cpu.step(&mut machine);
                assert_eq!(cpu.state.address(), handler(24 + level) + 2, "held off by its own mask");
            }
        }
    }
}

#[test]
fn level_7_is_taken_once_as_it_comes_and_again_if_the_mask_drops() {
    let mut machine = Machine::new();
    machine.levels = vec![(0, 7)];
    let mut cpu = at_start(&mut machine, &[0x4E71; 4]);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.address(), cpu.state.sr), (handler(31), 0x2700), "whatever the mask");
    for _ in 0..4 {
        cpu.step(&mut machine);
    }
    assert_eq!(cpu.state.address(), handler(31) + 8, "not again while it's held");
    // Let go and pulled again.
    let now = cpu.state.clock;
    machine.levels.extend([(now, 0), (now + 5, 7)]);
    for _ in 0..4 {
        cpu.step(&mut machine);
    }
    assert_eq!(cpu.state.address(), handler(31));
    // Still held when the handler lowers the mask.
    machine.put(handler(31), &[0x46FC, 0x2600]);
    cpu.state.jump(handler(31), [0x46FC, 0x2600]);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!(cpu.state.address(), handler(31));
    assert_eq!(frame(&machine, &cpu.state), (0x2600, handler(31) + 4));
}

#[test]
fn an_interrupt_waits_for_the_instruction_after_the_last_prefetch_that_saw_it() {
    for (from, waits) in [(0, false), (1, true)] {
        let mut machine = Machine::new();
        machine.levels = vec![(from, 1)];
        // MULU looks at the pins as it starts its one fetch, then works on for a long time.
        let mut cpu = at_start(&mut machine, &[0xC0C1, 0x4E71]);
        cpu.state.sr = S;
        cpu.step(&mut machine);
        cpu.step(&mut machine);
        assert_eq!(cpu.state.address() == handler(25), !waits);
        if waits {
            cpu.step(&mut machine);
            assert_eq!(cpu.state.address(), handler(25));
        }
    }
}

#[test]
fn trace_comes_before_an_interrupt() {
    let (mut machine, mut cpu) = interrupted(2, 0, Acknowledge::Autovector);
    cpu.state.trace_due = true;
    cpu.step(&mut machine);
    assert_eq!(cpu.state.address(), handler(9));
    cpu.step(&mut machine);
    assert_eq!((cpu.state.address(), frame(&machine, &cpu.state).1), (handler(26), handler(9)), "so the interrupt's handler runs first");
}

#[test]
fn stop_waits_for_an_interrupt_past_its_mask() {
    let mut machine = Machine::new();
    machine.levels = vec![(100, 2), (200, 3)];
    let mut cpu = at_start(&mut machine, &[0x4E72, 0x2200, 0x7001]);
    cpu.step(&mut machine);
    assert!(cpu.state.stopped);
    assert_eq!((cpu.state.sr, cpu.state.address(), cpu.state.clock), (0x2200, 0x1004, 4));
    assert_eq!(cpu.run(&mut machine, 199), Ran::ToTheClock);
    assert!(cpu.state.stopped && machine.cycles.is_empty(), "nothing on the bus while it waits");
    cpu.run(&mut machine, 206);
    assert!(!cpu.state.stopped);
    assert_eq!((cpu.state.address(), frame(&machine, &cpu.state)), (handler(27), (0x2200, 0x1004)));
}

#[test]
fn a_stop_that_leaves_supervisor_mode_is_a_violation() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E72, 0x0000]);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.address(), frame(&machine, &cpu.state)), (handler(8), (0, 0x1004)));
}

// ---- For the machine ----

#[test]
fn a_breakpoint_stops_before_its_instruction() {
    let mut machine = Machine::new();
    machine.stop_at = Some(0x1004);
    let mut cpu = at_start(&mut machine, &[0x7001, 0x7002, 0x7003, 0x7004]);
    assert_eq!(cpu.run(&mut machine, 1000), Ran::Paused);
    assert_eq!((cpu.state.address(), cpu.state.r[0]), (0x1004, 2));
    cpu.step(&mut machine);
    assert_eq!(cpu.run(&mut machine, 16), Ran::ToTheClock);
    assert_eq!(cpu.state.r[0], 4);
}

#[test]
fn a_saved_state_goes_on_just_the_same() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x5240, 0xD240, 0x2F01, 0x60F8]);
    cpu.run(&mut machine, 100);
    let saved = cpu.state.save();
    let mut other = Cpu::new(State::restore(&saved).unwrap());
    assert_eq!(other.state, cpu.state);
    let memory = machine.memory.clone();
    cpu.run(&mut machine, 1000);
    let after = std::mem::replace(&mut machine.memory, memory);
    other.run(&mut machine, 1000);
    assert_eq!((other.state, machine.memory), (cpu.state, after));
    let odd = State { stopped: true, halted: true, trace_due: true, edge: true, level: 7, clock: u64::MAX, other_sp: 5, ..cpu.state };
    assert_eq!(State::restore(&odd.save()), Some(odd));
    assert_eq!(State::restore(&saved[1..]), None);
    let mut wrong = saved;
    wrong[72] = 0xFF;
    assert_eq!(State::restore(&wrong), None, "a status register that can't be");
}
