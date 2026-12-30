//! What only the 68040 has: its caches with copyback, its MMU, its faults and writebacks, and its instructions.

use super::*;

const CACHES: u32 = 0x8000_8000;
/// A data transparent translation register for everything, copyback.
pub(super) const COPYBACK: u32 = 0x00FF_C020;
pub(super) const ROOT: u32 = 0xA000;
pub(super) const POINTERS: u32 = 0xA200;
pub(super) const PAGES: u32 = 0xA400;

fn a_68040(words: &[u16]) -> (Machine, Cpu) {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, words);
    cpu.state.model = Model::M68040;
    (machine, cpu)
}

/// Its memory, with the first 256K of the address space mapped to itself in 4K pages, the user's and the
/// supervisor's alike.
pub(super) fn mapped(words: &[u16]) -> (Machine, Cpu) {
    let (mut machine, mut cpu) = a_68040(words);
    machine.put_long(ROOT, POINTERS | 2);
    machine.put_long(POINTERS, PAGES | 2);
    for page in 0..64 {
        machine.put_long(PAGES + page * 4, page << 12 | 1);
    }
    let forty = &mut cpu.state.forty;
    (forty.tc, forty.urp, forty.srp) = (0x8000, ROOT, ROOT);
    (machine, cpu)
}

pub(super) fn run(machine: &mut Machine, cpu: &mut Cpu, steps: usize) {
    for _ in 0..steps {
        cpu.step(machine);
    }
}

#[test]
fn copyback_keeps_a_write_until_it_is_pushed() {
    // MOVE.L D0,(A0); MOVE.L (A0),D1; CPUSHL DC,(A0); MOVE.L (A0),D2.
    let (mut machine, mut cpu) = a_68040(&[0x2080, 0x2210, 0xF468, 0x2410]);
    cpu.state.cacr = CACHES;
    cpu.state.forty.tt[2] = COPYBACK;
    cpu.state.r[0] = 0x1234_5678;
    machine.put_long(0x2004, 0xAAAA_5555);
    run(&mut machine, &mut cpu, 2);
    assert_eq!((cpu.state.r[1], machine.long(0x2000), cpu.state.forty.data.count()), (0x1234_5678, 0, (1, 1)));
    run(&mut machine, &mut cpu, 1);
    assert_eq!((machine.long(0x2000), machine.long(0x2004), cpu.state.forty.data.count()), (0x1234_5678, 0xAAAA_5555, (0, 0)));
    // Changed from outside, it's read again.
    machine.put_long(0x2000, 7);
    run(&mut machine, &mut cpu, 1);
    assert_eq!(cpu.state.r[2], 7);
}

#[test]
fn a_device_that_moves_memory_sees_what_the_cache_holds() {
    // MOVE.L 16(A0),D1; MOVE.L D0,(A0); MOVE.L D0,COPIER; MOVE.L 16(A0),D2.
    let (mut machine, mut cpu) = a_68040(&[0x2228, 0x10, 0x2080, 0x23C0, (COPIER >> 16) as u16, 0, 0x2428, 0x10]);
    cpu.state.cacr = CACHES;
    cpu.state.forty.tt[2] = COPYBACK;
    cpu.state.r[0] = 0x1234_5678;
    machine.uncached = COPIER..COPIER + 1;
    run(&mut machine, &mut cpu, 4);
    assert_eq!((cpu.state.r[1], cpu.state.r[2], machine.long(0x2000)), (0, 0x1234_5678, 0x1234_5678));
}

#[test]
fn the_other_modes_and_what_cinv_loses() {
    // MOVE.L D0,(A0); CINVA DC; MOVE.L (A0),D1.
    let words = [0x2080, 0xF458, 0x2210];
    for (mode, kept) in [(0x00, true), (0x20, false), (0x40, true), (0x60, true)] {
        let (mut machine, mut cpu) = a_68040(&words);
        cpu.state.cacr = CACHES;
        cpu.state.forty.tt[2] = 0x00FF_C000 | mode;
        cpu.state.r[0] = 99;
        run(&mut machine, &mut cpu, 3);
        assert_eq!((machine.long(0x2000), cpu.state.r[1]), if kept { (99, 99) } else { (0, 0) }, "mode {mode:X}");
        assert_eq!(cpu.state.forty.data.count().0, usize::from(mode < 0x40));
    }
}

#[test]
fn the_program_is_kept_until_cinv() {
    // MOVEQ #1,D0; BRA to it; and at $1004 CINVA IC; BRA to it.
    let (mut machine, mut cpu) = a_68040(&[0x7001, 0x60FC, 0xF498, 0x60F8]);
    cpu.state.cacr = CACHES;
    run(&mut machine, &mut cpu, 2);
    machine.put(0x1000, &[0x7002]);
    run(&mut machine, &mut cpu, 2);
    assert_eq!(cpu.state.r[0], 1);
    cpu.state.pc = 0x1004;
    run(&mut machine, &mut cpu, 3);
    assert_eq!(cpu.state.r[0], 2);
}

/// Reads and writes of every size and alignment, in pages of every mode, against a plain copy of the memory.
#[test]
fn memory_is_as_it_would_be_without_a_cache() {
    memory_is_the_same(Model::M68040, CACHES);
}

pub(super) fn memory_is_the_same(model: Model, cacr: u32) {
    // MOVE of each size from (A0) to D0, and of D1 to (A0).
    let reads = [(0x1010u16, 1u32), (0x3010, 2), (0x2010, 4)];
    let writes = [(0x1081u16, 1u32), (0x3081, 2), (0x2081, 4)];
    let (mut machine, mut cpu) = mapped(&[]);
    for page in 16..64 {
        machine.put_long(PAGES + page * 4, page << 12 | (page & 3) << 5 | 1);
    }
    (cpu.state.model, cpu.state.cacr) = (model, cacr);
    let mut plain = machine.memory.clone();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as u32
    };
    for _ in 0..200_000 {
        let at = 0x1_0000 + random() % 0x2_FFF0;
        // Mostly close together, so that lines are found again.
        let at = if random() % 4 != 0 { 0x1_0000 | at & 0x3_0C7F } else { at };
        let (word, size) = if random() & 1 == 0 { reads } else { writes }[random() as usize % 3];
        machine.put(0x1000, &[word]);
        (cpu.state.pc, cpu.state.r[0], cpu.state.r[1], cpu.state.r[8]) = (0x1000, 0, random(), at);
        cpu.state.forty.instructions = Default::default();
        cpu.state.forty.forget_line();
        cpu.state.held_key = 0;
        cpu.step(&mut machine);
        let there = at as usize..(at + size) as usize;
        if word & 0xFFF == 0x010 {
            let should = plain[there].iter().fold(0, |value, byte| value << 8 | u32::from(*byte));
            assert_eq!(cpu.state.r[0], should, "{size} bytes at {at:X}");
        } else {
            plain[there].copy_from_slice(&cpu.state.r[1].to_be_bytes()[4 - size as usize..]);
        }
    }
    let (kept, dirty) = cpu.state.forty.data.count();
    assert!(kept > 200 && dirty > 20, "{kept} lines, {dirty} of them dirty");
    cpu.push_everything(&mut machine);
    assert!(machine.memory[0x1_0000..0x4_0000] == plain[0x1_0000..0x4_0000]);
}

#[test]
fn a_page_is_marked_and_remembered() {
    // MOVE.L (A0),D0 twice; MOVE.L D0,(A0).
    let (mut machine, mut cpu) = mapped(&[0x2010, 0x2010, 0x2080]);
    cpu.state.r[8] = 0x2_0010;
    let page = PAGES + 0x20 * 4;
    run(&mut machine, &mut cpu, 1);
    assert_eq!((machine.long(ROOT), machine.long(POINTERS), machine.long(page)), (POINTERS | 0xA, PAGES | 0xA, 0x2_0009));
    machine.seen.clear();
    run(&mut machine, &mut cpu, 1);
    assert_eq!(machine.data(), [(false, 4, 0x2_0010)]);
    run(&mut machine, &mut cpu, 1);
    assert_eq!(machine.long(page), 0x2_0019);
}

#[test]
fn eight_kilobyte_pages_and_an_indirect_one() {
    let (mut machine, mut cpu) = mapped(&[0x2010]);
    cpu.state.forty.tc = 0xC000;
    // Each entry's now for 8K: 0 the program's, 5 for $A000 on, by way of another place.
    machine.put_long(PAGES + 5 * 4, 0xB000 | 2);
    machine.put_long(0xB000, 0x3_0001);
    machine.put_long(0x3_1234, 0xFEED_BEEF);
    cpu.state.r[8] = 0xB234;
    run(&mut machine, &mut cpu, 1);
    assert_eq!((cpu.state.r[0], machine.long(0xB000)), (0xFEED_BEEF, 0x3_0009));
}

/// The frame of an access error: the status register, the program counter, and the rest as the manual names it.
struct Fault7 {
    pc: u32,
    status: u16,
    writebacks: [u16; 3],
    address: u32,
    second: (u32, u32),
    first: (u32, u32),
}

fn fault_frame(machine: &Machine, sp: u32) -> Fault7 {
    assert_eq!(machine.word(sp + 6), 0x7008);
    Fault7 {
        pc: machine.long(sp + 2),
        status: machine.word(sp + 12),
        writebacks: [14, 16, 18].map(|at| machine.word(sp + at)),
        address: machine.long(sp + 20),
        second: (machine.long(sp + 32), machine.long(sp + 36)),
        first: (machine.long(sp + 40), machine.long(sp + 44)),
    }
}

#[test]
fn a_read_with_no_page_begins_again() {
    // MOVE.L (A0)+,D0, and a handler: PFLUSH (A1), RTE.
    let (mut machine, mut cpu) = mapped(&[0x2018]);
    machine.put(handler(2), &[0xF509, 0x4E73]);
    machine.put_long(PAGES + 0x20 * 4, 0);
    machine.put_long(0x2_0010, 0xCAFE);
    (cpu.state.r[8], cpu.state.r[9], cpu.state.dfc) = (0x2_0010, 0x2_0010, 5);
    run(&mut machine, &mut cpu, 1);
    let sp = 0x9000 - 60;
    assert_eq!((cpu.state.pc, cpu.state.r[15], cpu.state.r[8]), (handler(2), sp, 0x2_0010));
    let frame = fault_frame(&machine, sp);
    // Translation, a read, a long word of the supervisor's data.
    assert_eq!((frame.pc, frame.status, frame.writebacks, frame.address), (0x1000, 0x0505, [0; 3], 0x2_0010));
    machine.put_long(PAGES + 0x20 * 4, 0x2_0001);
    run(&mut machine, &mut cpu, 3);
    assert_eq!((cpu.state.r[0], cpu.state.r[8], cpu.state.pc, cpu.state.r[15]), (0xCAFE, 0x2_0014, 0x1002, 0x9000));
}

#[test]
fn a_page_that_was_not_there_is_remembered_until_it_is_flushed() {
    let (mut machine, mut cpu) = mapped(&[0x2010]);
    machine.put(handler(2), &[0x4E73]);
    machine.put_long(PAGES + 0x20 * 4, 0);
    cpu.state.r[8] = 0x2_0000;
    run(&mut machine, &mut cpu, 1);
    machine.put_long(PAGES + 0x20 * 4, 0x2_0001);
    run(&mut machine, &mut cpu, 2);
    assert_eq!(cpu.state.pc, handler(2));
}

#[test]
fn a_write_is_left_to_the_handler() {
    // MOVE.W D0,(A0)+ to a page that's write-protected; ADDQ.L #1,D1 after it.
    let (mut machine, mut cpu) = mapped(&[0x30C0, 0x5281]);
    machine.put(handler(2), &[0x4E73]);
    machine.put_long(PAGES + 0x20 * 4, 0x2_0005);
    (cpu.state.r[0], cpu.state.r[8]) = (0xBEEF, 0x2_0002);
    run(&mut machine, &mut cpu, 1);
    let frame = fault_frame(&machine, 0x9000 - 60);
    // The instruction's done, and its write's the second writeback: valid, a word, the supervisor's data.
    assert_eq!((frame.pc, frame.status, frame.writebacks), (0x1002, 0x0445, [0, 0xC5, 0]));
    assert_eq!((frame.address, frame.second, cpu.state.r[8]), (0x2_0002, (0x2_0002, 0xBEEF), 0x2_0004));
    // A handler that does nothing about it gets past.
    run(&mut machine, &mut cpu, 2);
    assert_eq!((cpu.state.r[1], cpu.state.pc, machine.word(0x2_0002)), (1, 0x1004, 0));
}

#[test]
fn a_write_nothing_answers_and_one_across_two_pages() {
    let (mut machine, mut cpu) = mapped(&[0x1080]);
    machine.missing = 0x2_0000..0x2_1000;
    (cpu.state.r[0], cpu.state.r[8]) = (0x5A, 0x2_0001);
    run(&mut machine, &mut cpu, 1);
    let frame = fault_frame(&machine, 0x9000 - 60);
    // From the bus, so it's the first writeback, with the byte where it was on the bus.
    assert_eq!((frame.status, frame.writebacks, frame.first), (0x0025, [0, 0, 0xA5], (0x2_0001, 0x005A_0000)));

    let (mut machine, mut cpu) = mapped(&[0x2080]);
    machine.put_long(PAGES + 0x21 * 4, 0);
    (cpu.state.r[0], cpu.state.r[8]) = (0x1122_3344, 0x2_0FFE);
    run(&mut machine, &mut cpu, 1);
    let frame = fault_frame(&machine, 0x9000 - 60);
    assert_eq!((frame.status, frame.address, frame.second), (0x0C05, 0x2_0FFE, (0x2_0FFE, 0x1122_3344)));
}

#[test]
fn a_movem_begins_again_and_can_be_got_past() {
    // MOVEM.L D0-D3,(A0) over the edge of a page that isn't there.
    let words = [0x48D0, 0x000F];
    for repaired in [true, false] {
        let (mut machine, mut cpu) = mapped(&words);
        // PFLUSHA; RTE.
        machine.put(handler(2), &[0xF518, 0x4E73]);
        machine.put_long(PAGES + 0x21 * 4, 0);
        cpu.state.r[..4].copy_from_slice(&[1, 2, 3, 4]);
        cpu.state.r[8] = 0x2_0FF8;
        run(&mut machine, &mut cpu, 1);
        let frame = fault_frame(&machine, 0x9000 - 60);
        assert_eq!((frame.pc, frame.status, frame.writebacks, frame.address), (0x1000, 0x1405, [0; 3], 0x2_1000));
        if repaired {
            machine.put_long(PAGES + 0x21 * 4, 0x2_1001);
            run(&mut machine, &mut cpu, 3);
            assert_eq!(([0x2_0FF8, 0x2_0FFC, 0x2_1000, 0x2_1004].map(|at| machine.long(at)), cpu.state.pc), ([1, 2, 3, 4], 0x1004));
        } else {
            // A fault for each of the two that can't be written, and then it's over.
            run(&mut machine, &mut cpu, 3);
            assert_eq!(cpu.state.pc, handler(2));
            run(&mut machine, &mut cpu, 3);
            assert_eq!((cpu.state.pc, cpu.state.r[15]), (0x1004, 0x9000));
        }
    }
}

#[test]
fn the_supervisor_s_pages_and_the_program_s_faults() {
    // The user's MOVE.L (A0),D0 from a page of the supervisor's.
    let (mut machine, mut cpu) = mapped(&[0x2010]);
    machine.put_long(PAGES + 0x20 * 4, 0x2_0081);
    cpu.state.r[8] = 0x2_0000;
    cpu.state.set_sr(0);
    run(&mut machine, &mut cpu, 1);
    assert_eq!(fault_frame(&machine, cpu.state.r[15]).status, 0x0501);
    // JMP (A0) to a page that isn't there.
    let (mut machine, mut cpu) = mapped(&[0x4ED0]);
    machine.put_long(PAGES + 0x20 * 4, 0);
    cpu.state.r[8] = 0x2_0000;
    run(&mut machine, &mut cpu, 2);
    let frame = fault_frame(&machine, cpu.state.r[15]);
    assert_eq!((frame.pc, frame.address, frame.status), (0x2_0000, 0x2_0000, 0x0546));
    // And to an odd address: a frame of format $2 with the jump's address, and the even one below.
    let (mut machine, mut cpu) = a_68040(&[0x4ED0]);
    cpu.state.r[8] = 0x2001;
    run(&mut machine, &mut cpu, 2);
    assert_eq!(frame_of(&machine, &cpu), (0x1000, 0x200C, 0x2000));
}

fn frame_of(machine: &Machine, cpu: &Cpu) -> (u32, u16, u32) {
    let (_, pc, format, address) = frame(machine, cpu.state.r[15]);
    (pc, format, address)
}

#[test]
fn ptest_says_what_is_there() {
    // PTESTR (A0); MOVEC MMUSR,D0; PTESTW (A0); MOVEC MMUSR,D1.
    let words = [0xF568, 0x4E7A, 0x0805, 0xF548, 0x4E7A, 0x1805];
    let (mut machine, mut cpu) = mapped(&words);
    cpu.state.dfc = 5;
    cpu.state.r[8] = 0x2_0123;
    // Global, U0, the supervisor's, copyback.
    machine.put_long(PAGES + 0x20 * 4, 0x7_05A1);
    run(&mut machine, &mut cpu, 4);
    assert_eq!((cpu.state.r[0], cpu.state.r[1]), (0x7_05A1, 0x7_05B1));
    // Not there; by a transparent register; and a table nothing answers for.
    let told = |change: &dyn Fn(&mut Machine, &mut State)| {
        let (mut machine, mut cpu) = mapped(&words);
        cpu.state.dfc = 1;
        change(&mut machine, &mut cpu.state);
        run(&mut machine, &mut cpu, 2);
        cpu.state.r[0]
    };
    assert_eq!(told(&|machine, _| machine.put_long(PAGES + 8, 0)), 0);
    assert_eq!(told(&|_, state| state.forty.tt[3] = 0x0000_8000), 3);
    assert_eq!(told(&|_, state| state.forty.tt[3] = 0x0000_A000), 0x2001, "the supervisor's isn't the user's");
    assert_eq!(told(&|machine, state| (machine.missing, state.forty.urp) = (0xD_0000..0xD_1000, 0xD_0000)), 0x800);
}

#[test]
fn pflush_spares_the_global_ones_if_it_is_asked_to() {
    for (flush, spared) in [(0xF510u16, true), (0xF518, false), (0xF500, true), (0xF508, false)] {
        let (mut machine, mut cpu) = mapped(&[0x2010, flush, 0x2210]);
        cpu.state.dfc = 5;
        cpu.state.r[8] = 0x2_0000;
        machine.put_long(PAGES + 0x20 * 4, 0x2_0401);
        machine.put_long(0x2_0000, 1);
        machine.put_long(0x3_0000, 2);
        run(&mut machine, &mut cpu, 1);
        machine.put_long(PAGES + 0x20 * 4, 0x3_0401);
        run(&mut machine, &mut cpu, 2);
        assert_eq!(cpu.state.r[1], if spared { 1 } else { 2 }, "{flush:04X}");
    }
}

#[test]
fn move16_in_all_its_forms() {
    let line = [0x1111_1111u32, 0x2222_2222, 0x3333_3333, 0x4444_4444];
    // The words, and how far A0 and A1 go.
    let forms: [(&[u16], u32, u32); 5] = [
        (&[0xF620, 0x9000], 16, 16),
        (&[0xF600, 0, 0x2100], 16, 0),
        (&[0xF610, 0, 0x2100], 0, 0),
        (&[0xF609, 0, 0x2000], 0, 16),
        (&[0xF619, 0, 0x2000], 0, 0),
    ];
    for (words, first, second) in forms {
        let (mut machine, mut cpu) = a_68040(words);
        cpu.state.cacr = CACHES;
        for (n, long) in line.into_iter().enumerate() {
            machine.put_long(0x2000 + n as u32 * 4, long);
        }
        // Neither address need be a line's own.
        cpu.state.r[8] += 5;
        cpu.state.r[9] += 9;
        run(&mut machine, &mut cpu, 1);
        assert_eq!([0, 4, 8, 12].map(|n| machine.long(0x2100 + n)), line, "{words:04X?}");
        assert_eq!((cpu.state.r[8], cpu.state.r[9]), (0x2005 + first, 0x2109 + second), "{words:04X?}");
    }
}

#[test]
fn its_registers_and_what_it_has_not_got() {
    // MOVEC D0 to each and back to D1.
    for (which, there) in [(0x002, CACHES), (0x003, 0xC000), (0x004, 0xFFFF_E364), (0x007, 0xFFFF_E364), (0x805, !0), (0x806, !0x1FF), (0x807, !0x1FF)] {
        let (mut machine, mut cpu) = a_68040(&[0x4E7B, which, 0x4E7A, 0x1000 | which]);
        cpu.state.r[0] = !0;
        // A transparent register for everything, or translation with no tables, would lose the program.
        cpu.step(&mut machine);
        cpu.state.pc = 0x1004;
        if which == 0x003 {
            cpu.state.forty.tt[0] = 0x00FF_C000;
        }
        cpu.step(&mut machine);
        assert_eq!(cpu.state.r[1], there, "{which:03X}");
    }
    // CAAR's an illegal instruction, the 68030's PMOVE is line F's, and a user can't CINVA.
    for (words, user, vector) in [(&[0x4E7A, 0x0802][..], false, 4), (&[0xF010, 0x4200], false, 11), (&[0xF4D8], true, 8), (&[0xF4D8], false, 0)] {
        let (mut machine, mut cpu) = a_68040(words);
        if user {
            cpu.state.set_sr(0);
        }
        run(&mut machine, &mut cpu, 1);
        assert_eq!(cpu.state.pc, if vector == 0 { 0x1002 } else { handler(vector) }, "{words:04X?}");
    }
    // And the 68030 takes the 68040's for line F.
    let (_, state) = one(&[0xF4D8], |_, state| state.model = Model::M68030);
    assert_eq!(state.pc, handler(11));
}

#[test]
fn a_write_does_not_hold_the_processor_up() {
    // MOVE.L D0,(A0) and some register work, against two writes one after the other.
    let took = |words: &[u16], steps| {
        let (mut machine, mut cpu) = a_68040(words);
        cpu.state.cacr = 0x8000;
        cpu.step(&mut machine);
        cpu.state.pc = 0x1000;
        let clock = cpu.state.clock.max(100);
        cpu.state.clock = clock;
        run(&mut machine, &mut cpu, steps);
        cpu.state.clock - clock
    };
    assert_eq!((took(&[0x2080, 0x5281], 2), took(&[0x2080, 0x2080], 2)), (2, 3));
}
