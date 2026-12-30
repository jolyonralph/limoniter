//! Stack frames, the three stacks, tracing, faults, the caches and the clocks.

use super::*;

#[test]
fn reset() {
    let mut machine = Machine::new();
    machine.put_long(0, 0x9000);
    machine.put_long(4, 0x1000);
    let mut cpu = Cpu::default();
    cpu.state.vbr = 0x1234;
    cpu.state.set_cacr(ENABLE_INSTRUCTIONS);
    cpu.state.set_sr(M | S);
    cpu.reset(&mut machine);
    let s = &cpu.state;
    assert_eq!((s.sr, s.pc, s.r[15], s.vbr, s.cacr, s.halted), (0x2700, 0x1000, 0x9000, 0, 0, false));
    // Without its vectors, or with an odd program counter, it halts.
    machine.missing = 0..4;
    cpu.reset(&mut machine);
    assert!(cpu.state.halted);
    machine.missing = 0..0;
    machine.put_long(4, 0x1001);
    cpu.reset(&mut machine);
    assert!(cpu.state.halted);
}

#[test]
fn trap_and_back() {
    // TRAP #1 from user mode through a moved vector table, and RTE.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E41]);
    cpu.state.vbr = 0x5000;
    machine.put_long(0x5000 + 33 * 4, 0x6000);
    machine.put(0x6000, &[0x4E73]);
    cpu.state.set_sr(X);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.sr, cpu.state.r[15]), (0x6000, S | X, 0x8FF8));
    assert_eq!(frame(&machine, 0x8FF8).0, X);
    assert_eq!((machine.long(0x8FFA), machine.word(0x8FFE)), (0x1002, 33 * 4));
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.sr, cpu.state.r[15], cpu.state.interrupt_sp()), (0x1002, X, 0x8000, 0x9000));
}

#[test]
fn rte_by_format() {
    for (format, length) in [(0x0, 8), (0x2, 12), (0x9, 20), (0xA, 32), (0xB, 92)] {
        let (_, state) = one(&[0x4E73], |machine, _| machine.put(0x9000, &[0x2000, 0, 0x1234, format << 12]));
        assert_eq!((state.pc, state.sr, state.r[15]), (0x1234, 0x2000, 0x9000 + length), "{format:X}");
    }
    for format in [3, 4, 7, 8, 0xC, 0xF] {
        let (machine, state) = one(&[0x4E73], |machine, _| machine.put(0x9000, &[0x2000, 0, 0x1234, format << 12]));
        assert_eq!((state.pc, state.r[15]), (handler(14), 0x8FF8), "{format:X}");
        assert_eq!((machine.long(0x8FFA), machine.word(0x8FFE)), (0x1000, 56));
    }
}

#[test]
fn interrupts_and_the_master_stack() {
    // On the interrupt stack: one frame. The mask goes up to the level.
    let (machine, state) = one(&[0x4E71], |machine, state| {
        machine.level = 3;
        state.set_sr(S | 0x200);
    });
    assert_eq!((state.pc, state.sr, state.r[15]), (handler(27), S | 0x300, 0x8FF8));
    assert_eq!((machine.word(0x8FF8), machine.long(0x8FFA), machine.word(0x8FFE)), (0x2200, 0x1000, 27 * 4));
    // Masked at its own level.
    assert_eq!(one(&[0x4E71], |machine, state| (machine.level, state.sr) = (3, S | 0x300)).1.pc, 0x1002);

    // With M set: a frame on the master stack and a throwaway on the interrupt stack, and RTE goes through both.
    for user in [false, true] {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, &[0x4E71]);
        machine.put(handler(28), &[0x4E73]);
        machine.level = 4;
        let sr = if user { M | Z } else { S | M | Z };
        cpu.state.set_sr(sr);
        let sp = cpu.state.r[15];
        cpu.step(&mut machine);
        assert_eq!((cpu.state.pc, cpu.state.sr, cpu.state.r[15]), (handler(28), S | 0x400 | Z, 0x8FF8));
        assert_eq!((cpu.state.master_sp(), cpu.state.user_sp()), (0x9FF8, 0x8000));
        assert_eq!((machine.word(0x9FF8), machine.long(0x9FFA), machine.word(0x9FFE)), (sr, 0x1000, 28 * 4));
        assert_eq!((machine.word(0x8FF8), machine.long(0x8FFA), machine.word(0x8FFE)), (sr | S, 0x1000, 0x1000 | (28 * 4)));
        machine.level = 0;
        cpu.step(&mut machine);
        assert_eq!((cpu.state.pc, cpu.state.sr, cpu.state.r[15]), (0x1000, sr, sp));
        assert_eq!((cpu.state.master_sp(), cpu.state.interrupt_sp()), (0xA000, 0x9000));
    }
    // A TRAP leaves M alone, and uses the master stack.
    let (_, state) = one(&[0x4E40], |_, state| state.set_sr(S | M));
    assert_eq!((state.sr, state.r[15], state.interrupt_sp()), (S | M, 0x9FF8, 0x9000));
}

#[test]
fn level_seven_and_stop() {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E71]);
    // The change to 7 can't be masked, but it's only taken once.
    machine.level = 7;
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, handler(31));
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, handler(31) + 2);
    machine.level = 3;
    cpu.step(&mut machine);
    machine.level = 7;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.r[15]), (handler(31), 0x8FF0));

    // STOP #$2300 waits for a level above 3, whose frame has the address after it.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E72, 0x2300]);
    machine.level = 3;
    cpu.run(&mut machine, 1000);
    assert_eq!((cpu.state.stopped, cpu.state.pc, cpu.state.sr), (true, 0x1004, 0x2300));
    machine.level = 4;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.stopped, cpu.state.pc, machine.long(0x8FFA)), (false, handler(28), 0x1004));
}

#[test]
fn tracing() {
    // T1: each instruction, with its address and the next one's in the frame.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x7001, 0x4E71]);
    cpu.state.set_sr(S | T1);
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, 0x1002);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.sr, cpu.state.r[15]), (handler(9), S, 0x8FF4));
    assert_eq!(frame(&machine, 0x8FF4), (S | T1, 0x1002, 0x2024, 0x1000));
    // The handler isn't traced.
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, handler(9) + 2);

    // T0: a branch that's taken but not one that isn't, nor a NOP.
    for (word, sr, traced) in
        [(0x4E71, 0, false), (0x6702, 0, false), (0x6702, Z, true), (0x4E75, 0, true), (0x4E40, 0, true), (0x44FC, 0, true)]
    {
        let (_, state) = one(&[word, 0], |machine, state| {
            state.set_sr(S | T0 | sr);
            machine.put_long(0x9000, 0x3000);
        });
        assert_eq!(state.trace_due, traced, "{word:04X}");
    }
    // A trap that's traced goes to its handler, then to trace's. One that's never run isn't traced.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E40]);
    cpu.state.set_sr(S | T1);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, frame(&machine, 0x8FEC)), (handler(9), (S, handler(32), 0x2024, 0x1000)));
    assert!(!one(&[0x4AFC], |_, state| state.set_sr(S | T1)).1.trace_due);
    // It comes before an interrupt, and gets a STOP going.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E72, 0x2000]);
    cpu.state.set_sr(S | T1);
    cpu.step(&mut machine);
    machine.level = 5;
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.stopped), (handler(9), false));
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, handler(29));
}

#[test]
fn odd_program_counter() {
    // JMP (A0) to an odd address: the jump's done, then its fetch is an address error.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4ED0]);
    cpu.state.r[8] = 0x2001;
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, cpu.state.r[15]), (handler(3), 0x9000 - 92));
    let sp = cpu.state.r[15];
    assert_eq!((machine.long(sp + 2), machine.word(sp + 6), machine.word(sp + 10)), (0x2001, 0xB00C, 0x3000));
    // Its own vector odd as well is a double fault.
    let mut cpu = at_start(&mut machine, &[0x4ED0]);
    cpu.state.r[8] = 0x2001;
    machine.put_long(12, 0x3001);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert!(cpu.state.halted);
}

#[test]
fn bus_faults() {
    // MOVE.W (A0)+,-(A1) with nothing at the source: the frame tells of the read, and the registers are as before.
    let mut machine = Machine::new();
    machine.missing = 0x2000..0x2010;
    let mut cpu = at_start(&mut machine, &[0x3318, 0x4E71]);
    cpu.step(&mut machine);
    let sp = 0x9000 - 92;
    assert_eq!((cpu.state.pc, cpu.state.r[15], cpu.state.r[8], cpu.state.r[9]), (handler(2), sp, 0x2000, 0x2100));
    assert_eq!((machine.word(sp), machine.long(sp + 2), machine.word(sp + 6)), (0x2700, 0x1000, 0xB008));
    // DF, a read, a word, supervisor data.
    assert_eq!((machine.word(sp + 0xA), machine.long(sp + 0x10)), (0x0165, 0x2000));

    // RTE with DF still set runs it again, now with memory there.
    machine.put(handler(2), &[0x4E73]);
    let mut again = cpu.clone();
    machine.missing = 0..0;
    machine.put(0x2000, &[0xCAFE]);
    again.step(&mut machine);
    assert_eq!((again.state.pc, again.state.r[15]), (0x1000, 0x9000));
    again.step(&mut machine);
    assert_eq!((again.state.pc, again.state.r[8], machine.word(0x20FE)), (0x1002, 0x2002, 0xCAFE));

    // With DF cleared and the data put in the frame's input buffer, the instruction gets that.
    machine.missing = 0x2000..0x2010;
    machine.put(sp + 0xA, &[0x0065]);
    machine.put_long(sp + 0x2C, 0xBEEF);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.pc, machine.word(0x20FE), cpu.state.repairs), (0x1002, 0xBEEF, 0));

    // A write that fails: MOVE.B D0,(A0), with the data in the output buffer.
    let (machine, _) = one(&[0x1080], |machine, state| {
        machine.missing = 0x2000..0x2010;
        state.r[0] = 0x1234_5678;
    });
    assert_eq!((machine.word(sp + 0xA), machine.long(sp + 0x18)), (0x0115, 0x78));

    // An instruction that isn't there: stage B's fault and rerun bits, and its address.
    let (machine, state) = one(&[0x4E71], |machine, _| machine.missing = 0x1000..0x1004);
    assert_eq!((state.pc, machine.word(sp + 0xA), machine.long(sp + 0x24)), (handler(2), 0x5000, 0x1000));

    // No stack to put the frame on: a double fault, and it stays halted.
    let (mut machine, state) = one(&[0x3010], |machine, state| {
        machine.missing = 0..0x1000;
        (state.r[8], state.r[15]) = (0, 0x800);
    });
    assert!(state.halted);
    let mut cpu = Cpu::new(state);
    machine.level = 7;
    let pc = cpu.state.pc;
    cpu.step(&mut machine);
    assert!(cpu.state.halted && cpu.state.pc == pc);
}

// ---- The caches ----

/// Runs words at $1000 for so many steps.
fn steps(machine: &mut Machine, cpu: &mut Cpu, count: usize) {
    for _ in 0..count {
        cpu.step(machine);
    }
}

#[test]
fn a_program_that_changes_itself() {
    // MOVEQ #1,D0; BRA back to it. The cache keeps the old number until it's cleared.
    let program = [0x7001, 0x60FC];
    for (clear, sees) in [(0, 1), (CLEAR_INSTRUCTIONS, 2), (CLEAR_INSTRUCTION_ENTRY, 2)] {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, &program);
        cpu.state.set_cacr(ENABLE_INSTRUCTIONS);
        steps(&mut machine, &mut cpu, 2);
        machine.put(0x1000, &[0x7002]);
        cpu.state.caar = 0x1000;
        cpu.state.set_cacr(ENABLE_INSTRUCTIONS | clear);
        steps(&mut machine, &mut cpu, 1);
        assert_eq!((cpu.state.r[0], cpu.state.cacr), (sees, ENABLE_INSTRUCTIONS), "{clear:X}");
    }
    // Clearing another entry does nothing. With the cache off, or not allowed to keep it, the change is seen.
    for (cacr, uncached, sees) in [
        (0, 0..0, 2),
        (ENABLE_INSTRUCTIONS, 0x1000..0x1100, 2),
        (ENABLE_INSTRUCTIONS | FREEZE_INSTRUCTIONS, 0..0, 2),
        (ENABLE_INSTRUCTIONS, 0..0, 1),
    ] {
        let mut machine = Machine::new();
        machine.uncached = uncached;
        let mut cpu = at_start(&mut machine, &program);
        cpu.state.set_cacr(cacr);
        steps(&mut machine, &mut cpu, 2);
        machine.put(0x1000, &[0x7002]);
        cpu.state.caar = 0x1004;
        cpu.state.set_cacr(cacr | CLEAR_INSTRUCTION_ENTRY);
        steps(&mut machine, &mut cpu, 1);
        assert_eq!(cpu.state.r[0], sees, "{cacr:X}");
    }
}

#[test]
fn the_instruction_cache_and_the_bus() {
    // A loop of four words is two long words read once, then none. The two modes don't share entries.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x7001, 0x4E71, 0x4E71, 0x60F8]);
    cpu.state.set_cacr(ENABLE_INSTRUCTIONS);
    steps(&mut machine, &mut cpu, 40);
    assert_eq!(machine.seen.len(), 2);
    cpu.state.set_sr(0);
    steps(&mut machine, &mut cpu, 40);
    assert_eq!(machine.seen.len(), 4);
    // Turned off and on again, it still has them.
    cpu.state.set_cacr(0);
    steps(&mut machine, &mut cpu, 4);
    assert_eq!(machine.seen.len(), 6);
    cpu.state.set_cacr(ENABLE_INSTRUCTIONS);
    steps(&mut machine, &mut cpu, 4);
    assert_eq!(machine.seen.len(), 6);
    // A program 256 bytes on has the same line but another tag: all four long words of the line go.
    let line = |cpu: &Cpu| cpu.state.instructions.keys[..4].iter().filter(|key| **key != EMPTY).count();
    assert_eq!(line(&cpu), 2);
    machine.put(0x1100, &[0x4E71; 2]);
    cpu.state.pc = 0x1100;
    steps(&mut machine, &mut cpu, 1);
    assert_eq!(line(&cpu), 1);
}

/// MOVE.L (A0),D0 with the data cache as asked, after memory's been changed behind it: whether it saw the change.
fn stale(cacr: u32, uncached: std::ops::Range<u32>) -> bool {
    let mut machine = Machine::new();
    machine.uncached = uncached;
    let mut cpu = at_start(&mut machine, &[0x2010, 0x2010]);
    cpu.state.set_cacr(cacr);
    machine.put_long(0x2000, 1);
    cpu.step(&mut machine);
    machine.put_long(0x2000, 2);
    cpu.step(&mut machine);
    cpu.state.r[0] == 1
}

#[test]
fn data_reads() {
    assert!(stale(ENABLE_DATA, 0..0));
    assert!(!stale(0, 0..0));
    assert!(!stale(ENABLE_DATA | FREEZE_DATA, 0..0));
    assert!(!stale(ENABLE_DATA, 0x2000..0x2004));
    // A byte that misses reads its whole long word, or just itself where it can't be kept.
    let read = |uncached| one(&[0x1028, 1], |machine, state| (machine.uncached, state.cacr) = (uncached, ENABLE_DATA)).0.data();
    assert_eq!(read(0..0), [(false, 4, 0x2000)]);
    assert_eq!(read(0x2000..0x3000), [(false, 1, 0x2001)]);
    // TAS goes to the bus whatever the cache has.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x1010, 0x4AD0, 0x1010]);
    cpu.state.set_cacr(ENABLE_DATA);
    cpu.step(&mut machine);
    machine.memory[0x2000] = 1;
    cpu.step(&mut machine);
    assert_eq!((machine.memory[0x2000], cpu.state.sr & Z), (0x81, 0));
    cpu.step(&mut machine);
    assert_eq!(cpu.state.r[0], 0x81);
}

#[test]
fn data_writes() {
    let key = |address| Cpu::data_key(address, SUPERVISOR_DATA);
    // Runs one write of D0 with the cache set up, and answers what the cache has of $2000 afterwards.
    let after = |words: &[u16], cacr: u32, has: Option<u32>, uncached: std::ops::Range<u32>| {
        let (machine, state) = one(words, |machine, state| {
            machine.uncached = uncached;
            state.cacr = cacr;
            state.r[0] = 0x1122_3344;
            if let Some(address) = has {
                state.data.fill(address, key(address), 0xAAAA_AAAA);
            }
        });
        assert!(!machine.data().is_empty(), "every write goes to memory");
        (state.data.get(0x2000, key(0x2000)), state.data.keys[0])
    };
    let (byte, long) = (&[0x1140, 1][..], &[0x2080][..]);
    let allocate = ENABLE_DATA | WRITE_ALLOCATE;
    // A hit is updated, frozen or not.
    assert_eq!(after(byte, ENABLE_DATA, Some(0x2000), 0..0).0, Some(0xAA44_AAAA));
    assert_eq!(after(byte, ENABLE_DATA | FREEZE_DATA, Some(0x2000), 0..0).0, Some(0xAA44_AAAA));
    assert_eq!(after(long, ENABLE_DATA, Some(0x2000), 0..0).0, Some(0x1122_3344));
    // Turned off, it isn't.
    assert_eq!(after(long, 0, Some(0x2000), 0..0).0, Some(0xAAAA_AAAA));
    // A miss without write-allocate leaves the entry another address has.
    assert_eq!(after(long, ENABLE_DATA, Some(0x3000), 0..0), (None, key(0x3000)));
    // With it, a long word takes the entry, unless frozen, and a byte empties it.
    assert_eq!(after(long, allocate, Some(0x3000), 0..0).0, Some(0x1122_3344));
    assert_eq!(after(long, allocate | FREEZE_DATA, Some(0x3000), 0..0), (None, key(0x3000)));
    assert_eq!(after(byte, allocate, Some(0x3000), 0..0), (None, EMPTY));
    // A long word that isn't aligned is no better than a byte, but updates what's there.
    assert_eq!(after(&[0x2140, 2], allocate, Some(0x3000), 0..0), (None, EMPTY));
    assert_eq!(after(&[0x2140, 2], allocate, Some(0x2000), 0..0).0, Some(0xAAAA_1122));
    // A chip register isn't kept.
    assert_eq!(after(long, allocate, None, 0x2000..0x2004), (None, EMPTY));
}

#[test]
fn clocks() {
    // From the manual's cache-case tables, in the instruction cache, with a bus of two clocks and no data cache.
    let time = |words: &[u16], change: fn(&mut State)| {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, words);
        cpu.state.set_cacr(ENABLE_INSTRUCTIONS);
        // Once to fill the cache, then again.
        for _ in 0..2 {
            cpu.state.pc = 0x1000;
            change(&mut cpu.state);
            let clock = cpu.state.clock;
            cpu.step(&mut machine);
            cpu.state.caar = (cpu.state.clock - clock) as u32;
        }
        cpu.state.caar
    };
    for (words, clocks) in [
        (&[0x7001][..], 2),                 // MOVEQ
        (&[0xD081], 2),                     // ADD.L D1,D0
        (&[0xD090], 5),                     // ADD.L (A0),D0: 3 to fetch and 2
        (&[0xD190], 6),                     // ADD.L D0,(A0): 3 to fetch and 3
        (&[0x2028, 4], 6),                  // MOVE.L (4,A0),D0: 4 to fetch and 2
        (&[0x2290], 7),                     // MOVE.L (A0),(A1): 3 to fetch and 4
        (&[0xC2C0], 28),                    // MULU.W D0,D1
        (&[0xE588], 4),                     // LSL.L #2,D0
        (&[0x60FE], 6),                     // BRA
        (&[0x6602], 6),                     // BNE taken
        (&[0x6702], 4),                     // BEQ not taken
        (&[0x43E8, 4], 4),                  // LEA (4,A0),A1: 2 and 2
        (&[0x4840], 4),                     // SWAP
        (&[0x4CD8, 0x000F], 8 + 4 * 4),     // MOVEM.L (A0)+,D0-D3
        (&[0x48D0, 0x000F], 4 + 2 * 4 + 2), // MOVEM.L D0-D3,(A0), with 2 for the address
    ] {
        assert_eq!(time(words, |_| ()), clocks, "{words:04X?}");
    }
}

#[test]
fn the_68020_has_one_cache_and_no_mmu() {
    // Everything turned on: only the instruction cache's two bits are there, and data is read from the bus each time.
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0x4E7B, 0x0002, 0x2010, 0x2010, 0xF010, 0x4200]);
    cpu.state.model = Model::Ec020;
    cpu.state.r[0] = 0x3313;
    for _ in 0..3 {
        cpu.step(&mut machine);
    }
    assert_eq!(cpu.state.cacr, 3);
    assert_eq!(machine.data().len(), 2);
    // PMOVE is a line F exception.
    cpu.step(&mut machine);
    assert_eq!(cpu.state.pc, handler(11));
    // A long word from another tag leaves its neighbours in the cache.
    let mut cache = Cache::default();
    cache.fill_one(0x1000, 0x1010, 1);
    cache.fill_one(0x2004, 0x2010, 2);
    assert_eq!((cache.get(0x1000, 0x1010), cache.get(0x2004, 0x2010)), (Some(1), Some(2)));
}
