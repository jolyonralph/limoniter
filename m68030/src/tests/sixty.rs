//! What only the 68060 has: its faults, its registers and few instructions, what it leaves to a program, and its clocks.

use super::forty::{COPYBACK, PAGES, POINTERS, ROOT, mapped, memory_is_the_same, run};
use super::*;

/// Both caches, the store buffer and the branch cache.
const ALL: u32 = 0xA080_8000;

fn a_68060(words: &[u16]) -> (Machine, Cpu) {
    let (mut machine, mut cpu) = mapped(words);
    machine.put_long(ROOT, POINTERS | 2);
    cpu.state.model = Model::M68060;
    (machine, cpu)
}

/// An access error's frame: the program counter, the address and the status.
fn fault(machine: &Machine, cpu: &Cpu) -> (u32, u32, u32) {
    let sp = cpu.state.r[15];
    assert_eq!((cpu.state.pc, machine.word(sp + 6)), (handler(2), 0x4008));
    (machine.long(sp + 2), machine.long(sp + 8), machine.long(sp + 12))
}

#[test]
fn memory_is_as_it_would_be_without_its_cache() {
    memory_is_the_same(Model::M68060, ALL);
    memory_is_the_same(Model::M68060, 0x8000_8000);
}

#[test]
fn a_fault_of_either_kind_begins_again() {
    // MOVE.L (A0)+,D0 and MOVE.W D1,-(A0), with a handler: RTE.
    for (word, at, after, status) in [(0x2018, 0x2_0010, 0x2_0014, 0x0145_0200), (0x3101, 0x2_0012, 0x2_0010, 0x00A5_0200)] {
        let (mut machine, mut cpu) = a_68060(&[word]);
        machine.put(handler(2), &[0x4E73]);
        machine.put_long(PAGES + 0x20 * 4, 0);
        machine.put_long(0x2_0010, 0xCAFE_F00D);
        (cpu.state.r[8], cpu.state.r[1]) = (at, 0x1234);
        run(&mut machine, &mut cpu, 1);
        assert_eq!((fault(&machine, &cpu), cpu.state.r[8]), ((0x1000, 0x2_0010, status), at));
        // It isn't remembered that it wasn't there.
        machine.put_long(PAGES + 0x20 * 4, 0x2_0001);
        run(&mut machine, &mut cpu, 2);
        assert_eq!((cpu.state.r[8], cpu.state.pc, cpu.state.r[15]), (after, 0x1002, 0x9000));
        assert_eq!((cpu.state.r[0], machine.word(0x2_0010)), if word == 0x2018 { (0xCAFE_F00D, 0xCAFE) } else { (0, 0x1234) });
    }
}

#[test]
fn the_status_says_why() {
    let why = |words: &[u16], change: &dyn Fn(&mut Machine, &mut State)| {
        let (mut machine, mut cpu) = a_68060(words);
        cpu.state.r[8] = 0x2_0000;
        change(&mut machine, &mut cpu.state);
        run(&mut machine, &mut cpu, 2);
        fault(&machine, &cpu).2
    };
    // MOVE.L (A0),D0 for the reads and MOVE.L D0,(A0) for the writes, with a NOP before each.
    let (read, write): (&[u16], &[u16]) = (&[0x4E71, 0x2010], &[0x4E71, 0x2080]);
    let page = PAGES + 0x20 * 4;
    assert_eq!(why(read, &|machine, _| machine.put_long(page, 0)), 0x0145_0200);
    assert_eq!(why(write, &|machine, _| machine.put_long(page, 0x2_0005)), 0x00C5_0080);
    assert_eq!(why(read, &|_, state| state.r[8] = 0x200_0000), 0x0145_1000);
    assert_eq!(why(read, &|_, state| state.r[8] = 0x4_0000), 0x0145_0800);
    assert_eq!(why(read, &|machine, _| machine.missing = 0x2_0000..0x2_0010), 0x0145_0020);
    assert_eq!(why(write, &|machine, _| machine.missing = 0x2_0000..0x2_0010), 0x00C5_0010);
    assert_eq!(why(read, &|machine, _| machine.missing = page..page + 4), 0x0145_0040);
    assert_eq!(why(read, &|machine, _| (machine.put_long(page, 0x3002), machine.put_long(0x3000, 0x3006)).1), 0x0145_0400);
    // A transparent register's page that's protected, and the control register's own say of everything.
    // (The stack's in the first 16M, which stays as it was.)
    let further = |tc: u32, tt: [u32; 4]| {
        why(write, &|_, state| (state.r[8], state.forty.tc, state.forty.tt) = (0x102_0000, tc, tt))
    };
    assert_eq!(further(0x8000, [0, 0, 0x0100_C004, 0]), 0x00C5_0088);
    assert_eq!(further(0x20, [0, 0, 0x0000_C000, 0]), 0x00C5_0080);
    // TAS (A0), which reads and writes, and an operand that goes on into a page that isn't there.
    assert_eq!(why(&[0x4E71, 0x4AD0], &|machine, _| machine.put_long(page, 0)), 0x0385_0200);
    let edge = |machine: &mut Machine, state: &mut State| {
        machine.put_long(page + 4, 0);
        state.r[8] = 0x2_0FFE;
    };
    assert_eq!(why(read, &edge), 0x0945_0200);
}

#[test]
fn the_program_s_own_faults() {
    // The user's NOP, and MOVE.L #n,D0 whose number is over the edge of a page.
    let (mut machine, mut cpu) = a_68060(&[]);
    machine.put(0x1_FFFE, &[0x203C]);
    machine.put_long(PAGES + 0x20 * 4, 0);
    cpu.state.pc = 0x1_FFFE;
    cpu.state.set_sr(0);
    run(&mut machine, &mut cpu, 1);
    assert_eq!(fault(&machine, &cpu), (0x1_FFFE, 0x1_FFFE, 0x0942_8200));
    cpu.state.pc = 0x2_0000;
    run(&mut machine, &mut cpu, 1);
    assert_eq!(fault(&machine, &cpu), (0x2_0000, 0x2_0000, 0x0146_8200));
}

#[test]
fn it_has_one_stack_for_the_supervisor() {
    // MOVE #$3000,SR, and an interrupt after it.
    let (mut machine, mut cpu) = a_68060(&[0x46FC, 0x7000, 0x4E71]);
    run(&mut machine, &mut cpu, 1);
    assert_eq!((cpu.state.sr, cpu.state.r[15]), (0x3000, 0x9000), "M's only a bit, and T0 isn't there");
    machine.level = 3;
    run(&mut machine, &mut cpu, 1);
    assert_eq!((cpu.state.sr, cpu.state.r[15], machine.word(0x8FF8), machine.word(0x8FFE)), (0x2300, 0x8FF8, 0x3000, 0x006C));
}

#[test]
fn its_registers() {
    // MOVEC PCR,D0; MOVEC D1,PCR; MOVEC PCR,D2; MOVEC BUSCR,D3.
    let words = [0x4E7A, 0x0808, 0x4E7B, 0x1808, 0x4E7A, 0x2808, 0x4E7A, 0x3008];
    for (fpu, chip) in [(true, 0x0430_0600), (false, 0x0431_0600)] {
        let (mut machine, mut cpu) = a_68060(&words);
        cpu.state.fpu = fpu.then(Box::default);
        cpu.state.r[1] = !0;
        cpu.state.sixty.buscr = 0xF000_0000;
        run(&mut machine, &mut cpu, 4);
        assert_eq!((cpu.state.r[0], cpu.state.r[2], cpu.state.r[3]), (chip, chip | 0x83, 0xF000_0000));
    }
    // The ones it hasn't got: CAAR, MSP, ISP and MMUSR; and PTESTR (A0) and MOVEP.
    for word in [0x0802, 0x0803, 0x0804, 0x0805] {
        let (mut machine, mut cpu) = a_68060(&[0x4E7A, word]);
        run(&mut machine, &mut cpu, 1);
        assert_eq!(cpu.state.pc, handler(4));
    }
    let left_out = |words: &[u16], vector: u8| {
        let (mut machine, mut cpu) = a_68060(words);
        cpu.state.r[8] = 0x2001;
        run(&mut machine, &mut cpu, 1);
        let sp = cpu.state.r[15];
        assert_eq!((cpu.state.pc, machine.long(sp + 2), machine.word(sp + 6)), (handler(vector), 0x1000, u16::from(vector) * 4), "{words:X?}");
        assert_eq!((cpu.state.r[8], sp), (0x2001, 0x8FF8));
    };
    left_out(&[0xF568], 11);
    // MOVEP; CMP2; CAS2; CAS.W D0,D1,(A0)+ at an odd address; MULU.L D0,D1:D2; DIVU.L D0,D1:D2.
    for words in [&[0x0108u16, 0][..], &[0x02D0, 0], &[0x0CFC, 0, 0], &[0x0CD8, 0x40], &[0x4C00, 0x2401], &[0x4C40, 0x2401]] {
        left_out(words, 61);
    }
}

#[test]
fn a_card_does_them_till_a_library_comes() {
    // MULU.L D0,D1:D2, and MOVEP.L D0,0(A0).
    for (words, multiplied) in [(&[0x4C00u16, 0x2401][..], true), (&[0x01C8, 0], false)] {
        for library in [false, true] {
            let (mut machine, mut cpu) = a_68060(words);
            (cpu.state.r[0], cpu.state.r[2], cpu.state.r[8]) = (0x1234_5678, 0x100, 0x2000);
            cpu.state.sixty.card = if library { 0x8_0000..0x9_0000 } else { 0..0x8000 };
            run(&mut machine, &mut cpu, 1);
            if library {
                assert_eq!(cpu.state.pc, handler(61));
            } else if multiplied {
                assert_eq!((cpu.state.pc, cpu.state.r[1], cpu.state.r[2]), (0x1004, 0x12, 0x3456_7800));
            } else {
                assert_eq!((cpu.state.pc, machine.word(0x2000) >> 8, machine.word(0x2006) >> 8), (0x1004, 0x12, 0x78));
            }
        }
    }
    // FSAVE -(A0); FRESTORE (A0)+, for a Kickstart that takes it to have an FPU.
    let (mut machine, mut cpu) = a_68060(&[0xF320, 0xF358]);
    (cpu.state.sixty.card, cpu.state.sixty.pcr) = (0..0x8000, 2);
    machine.put_long(0x1FFC, 7);
    run(&mut machine, &mut cpu, 1);
    assert_eq!((cpu.state.r[8], machine.long(0x1FFC)), (0x1FFC, 0));
    run(&mut machine, &mut cpu, 1);
    assert_eq!((cpu.state.r[8], cpu.state.pc), (0x2000, 0x1004));
    // And a reset has the FPU off.
    let (mut machine, mut cpu) = a_68060(&[]);
    cpu.state.sixty.card = 0..0x8000;
    cpu.reset(&mut machine);
    assert_eq!((cpu.state.sixty.pcr, cpu.state.sixty.card.end), (2, 0x8000));
}

#[test]
fn an_address_is_told_where_it_really_is() {
    // PLPAR (A0); PLPAW (A0).
    let (mut machine, mut cpu) = a_68060(&[0xF5C8, 0xF588]);
    machine.put_long(PAGES + 0x20 * 4, 0x7_0005);
    (cpu.state.r[8], cpu.state.dfc) = (0x2_0123, 5);
    run(&mut machine, &mut cpu, 1);
    assert_eq!(cpu.state.r[8], 0x7_0123);
    cpu.state.r[8] = 0x2_0123;
    run(&mut machine, &mut cpu, 1);
    assert_eq!(fault(&machine, &cpu), (0x1002, 0x2_0123, 0x0085_0080));
}

#[test]
fn a_line_is_pushed_whole_and_can_be_kept() {
    // MOVE.L D0,(A0); CPUSHL DC,(A0).
    for (cacr, kept) in [(ALL, 0), (ALL | 1 << 28, 1)] {
        let (mut machine, mut cpu) = a_68060(&[0x2080, 0xF468]);
        cpu.state.cacr = cacr;
        cpu.state.forty.tt[2] = COPYBACK;
        cpu.state.r[0] = 7;
        run(&mut machine, &mut cpu, 1);
        assert_eq!((machine.long(0x2000), cpu.state.forty.data.count()), (0, (1, 1)));
        machine.put_long(0x2004, 9);
        run(&mut machine, &mut cpu, 1);
        assert_eq!((machine.long(0x2000), machine.long(0x2004), cpu.state.forty.data.count()), (7, 0, (kept, 0)));
    }
    // With no new lines to be kept.
    let (mut machine, mut cpu) = a_68060(&[0x2010]);
    cpu.state.cacr = ALL | 1 << 30;
    run(&mut machine, &mut cpu, 1);
    assert_eq!(cpu.state.forty.data.count(), (0, 0));
}

#[test]
fn lpstop_stops() {
    let (mut machine, mut cpu) = a_68060(&[0xF800, 0x01C0, 0x2000]);
    run(&mut machine, &mut cpu, 3);
    assert_eq!((cpu.state.stopped, cpu.state.sr, cpu.state.pc), (true, 0x2000, 0x1006));
}

/// The clocks a program takes, over and over, once everything's in the caches: it's to end in a branch back.
fn clocks(words: &[u16], instructions: usize) -> u64 {
    let (mut machine, mut cpu) = a_68060(words);
    cpu.state.cacr = ALL;
    cpu.state.forty.tc = 0;
    cpu.state.forty.tt[2] = COPYBACK;
    cpu.state.sixty.pcr = 1;
    cpu.state.fpu = Some(Box::default());
    cpu.state.fpu.as_mut().unwrap().r = [crate::float::Extended { head: 0x3FFF, bits: 1 << 63 }; 8];
    run(&mut machine, &mut cpu, instructions * 8);
    let before = cpu.state.clock;
    run(&mut machine, &mut cpu, instructions * 8);
    assert_eq!((cpu.state.pc, (cpu.state.clock - before) % 8), (0x1000, 0));
    (cpu.state.clock - before) / 8
}

#[test]
fn two_go_together_when_they_can() {
    // Each before BRA back, which costs nothing. ADD.L D0,D1 with ADD.L D2,D3; and with ADD.L D1,D3, which needs the first's.
    assert_eq!(clocks(&[0xD280, 0xD682, 0x60FA], 3), 1);
    assert_eq!(clocks(&[0xD280, 0xD681, 0x60FA], 3), 2);
    // MOVE.L (A0),D1 with ADD.L D1,D3, which gets it on the way; and with MOVE.L (A1),D2, memory having one place.
    assert_eq!(clocks(&[0x2210, 0xD681, 0x60FA], 3), 1);
    assert_eq!(clocks(&[0x2210, 0x2411, 0x60FA], 3), 2);
    // ADD.L D0,D1 with MOVE.L D1,(A0).
    assert_eq!(clocks(&[0xD280, 0x2081, 0x60FA], 3), 1);
    // SWAP goes by itself. MULU.W D0,D1 is two, and MOVE.L (A0),(A1) too, though something can go with the second.
    assert_eq!(clocks(&[0x4840, 0xD682, 0x60FA], 3), 2);
    assert_eq!(clocks(&[0xC2C0, 0x60FC], 2), 2);
    assert_eq!(clocks(&[0x2290, 0xD682, 0x60FA], 3), 2);
}

#[test]
fn an_address_waits_for_its_register() {
    // MOVEA.L A2,A0 and MOVE.L (A0),D0: one, two more for it to be ready, and one.
    assert_eq!(clocks(&[0x204A, 0x2010, 0x60FA], 3), 4);
    // LEA (A2),A0 before it instead has it ready, but not to go along with it; MOVEA.L from memory is one more.
    assert_eq!(clocks(&[0x41D2, 0x2010, 0x60FA], 3), 2);
    assert_eq!(clocks(&[0x2C12, 0x2A53, 0x2015, 0x60F8], 4), 4);
    // ADD.L D0,D1 and MOVE.L 0(A0,D1.L*2),D2, whose index is one longer still.
    assert_eq!(clocks(&[0x7200, 0xD280, 0x2430, 0x1A00, 0x60F6], 4), 5);
}

#[test]
fn branches_and_the_fpu() {
    // SUBQ.L #1,D0; BNE back, taken every time but the first.
    assert_eq!(clocks(&[0x5380, 0x66FC], 2), 1);
    // Both FADD.X FP0,FP1: each waits for the one before.
    assert_eq!(clocks(&[0xF200, 0x00A2, 0xF200, 0x00A2, 0x60F6], 3), 6);
    // FDIV.X FP0,FP1 with sixteen others going by meanwhile, two at once.
    let mut words = vec![0xF200, 0x00A0];
    words.extend([0xD280, 0xD682].repeat(8));
    words.push(0x6000 | (0u16.wrapping_sub(38) & 0xFF));
    assert_eq!(clocks(&words, 18), 37);
}
