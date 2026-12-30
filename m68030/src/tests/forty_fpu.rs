//! The 68040's own FPU, as Motorola's package needs it to be. `package` has it with the package itself.

use super::*;
use crate::float::{Extended, Mode, DZ, INEX2, OPERR, OVFL, SNAN, UNFL};

fn number(from: f64) -> Extended {
    Extended::from_double(from.to_bits())
}

fn run(words: &[u16], count: usize, change: impl FnOnce(&mut Machine, &mut State, &mut Fpu)) -> (Machine, State) {
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, words);
    let mut fpu = Fpu::default();
    cpu.state.model = Model::M68040;
    change(&mut machine, &mut cpu.state, &mut fpu);
    cpu.state.fpu = Some(Box::new(fpu));
    for _ in 0..count {
        cpu.step(&mut machine);
    }
    cpu.push_everything(&mut machine);
    (machine, cpu.state)
}

fn fpu(state: &State) -> Fpu {
    **state.fpu.as_ref().unwrap()
}

#[test]
fn its_own_round_to_a_single_or_a_double() {
    let third = 1.0f64 / 3.0;
    let ops: [(u16, f64); 8] = [(0x40, 3.0), (0x41, 3f64.sqrt()), (0x58, 3.0), (0x5A, -3.0), (0x60, third), (0x62, 4.0), (0x63, 3.0), (0x68, -2.0)];
    for (what, answer) in ops {
        // FSxxx.X FP1,FP0, with FP1 3 and FP0 1
        let set = |_: &mut Machine, _: &mut State, fpu: &mut Fpu| {
            fpu.r[0] = number(1.0);
            fpu.r[1] = number(3.0);
        };
        let (_, state) = run(&[0xF200, 0x0400 | what], 1, set);
        assert_eq!(fpu(&state).r[0].to_double(Mode::Nearest, &mut 0), f64::from(answer as f32).to_bits(), "{what:X}");
        let (_, state) = run(&[0xF200, 0x0404 | what], 1, set);
        assert_eq!(fpu(&state).r[0].to_double(Mode::Nearest, &mut 0), answer.to_bits(), "{:X}", what | 4);
        // The 68882 hasn't got them at all, nor has a 68030 beside it.
        assert_eq!(state.pc, 0x1004);
    }
}

#[test]
fn what_it_has_not_got_is_a_line_f_with_the_operands() {
    // FSIN.D (A0)+,FP2 ; the handler saves the state
    let (machine, state) = run(&[0xF218, 0x550E], 2, |machine, _, fpu| {
        fpu.r[2] = number(5.0);
        machine.put(0x2000, &[0x3FF8, 0, 0, 0]);
        machine.put(handler(11), &[0xF327]);
    });
    // The frame has the instruction after, and where the operand was.
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x1004, 0x202C, 0x2000));
    assert_eq!(state.r[8], 0x2008);
    let saved = 0x9000 - 12 - 0x34;
    assert_eq!(state.r[15], saved);
    assert_eq!(machine.long(saved), 0x4130_0000);
    // CMDREG1B, the tags, and both operands
    assert_eq!(machine.word(saved + 0x34 - 36), 0x550E);
    assert_eq!(machine.byte(saved + 0x34 - 40), 0x10, "a plain number, whose exponent's in the lower half");
    assert_eq!(machine.long(saved + 0x34 - 12), 0x3FFF_0000);
    assert_eq!(machine.long(saved + 0x34 - 8), 0xC000_0000);
    assert_eq!(machine.long(saved + 0x34 - 24), 0x4001_0000);
    assert_eq!(fpu(&state).address, 0x1000);
}

#[test]
fn a_mode_that_steps_nothing_has_its_address_worked_out() {
    // FSIN.D $10(A0),FP0 and FSIN.D #1.5,FP0
    let (machine, _) = run(&[0xF228, 0x540E, 0x0010], 1, |_, _, _| {});
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x1006, 0x202C, 0x2010));
    let (machine, _) = run(&[0xF23C, 0x540E, 0x3FF8, 0, 0, 0], 1, |_, _, _| {});
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x100C, 0x202C, 0x1004));
    // FMOVECR has none.
    let (machine, _) = run(&[0xF200, 0x5C00], 1, |_, _, _| {});
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x1004, 0x202C, 0));
}

#[test]
fn what_is_not_normalized_can_be_put_right_and_gone_on_with() {
    // FADD.X FP1,FP0 with FP1 a denormal: the handler saves the state, and what's done to it here is what the
    // package does.
    let small = Extended { head: 0, bits: 1 << 62 };
    let mut machine = Machine::new();
    let mut cpu = at_start(&mut machine, &[0xF200, 0x0422, 0xF280, 0]);
    cpu.state.model = Model::M68040;
    let r = [Extended { head: 1, bits: 1 << 63 }, small, number(0.0), number(0.0), number(0.0), number(0.0), number(0.0), number(0.0)];
    cpu.state.fpu = Some(Box::new(Fpu { r, ..Fpu::default() }));
    machine.put(handler(55), &[0xF327, 0xF35F, 0x4E73]);
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    cpu.push_everything(&mut machine);
    assert_eq!(frame(&machine, 0x9000 - 8).2, 0x00DC);
    let end = 0x9000 - 8;
    assert_eq!(cpu.state.r[15], end - 0x64);
    assert_eq!(machine.long(end - 0x64), 0x4160_0000);
    assert_eq!(machine.byte(end - 40) & 0xE0, 0x80, "the source's tag");
    assert_eq!(machine.byte(end - 32) & 0xE0, 0, "the other's");
    assert_eq!(machine.byte(end - 28) & 7, 4, "E1");
    // As a quarter of what it's added to, its exponent goes below 0, to -1.
    machine.put_long(end - 12, 0x7FFF_0000);
    machine.put_long(end - 8, 0x8000_0000);
    machine.put_long(end - 40, 0x1000_0000);
    machine.put_long(end - 28, 0);
    machine.put_long(end - 92, 0xFE00_0000);
    for _ in 0..3 {
        cpu.step(&mut machine);
    }
    assert_eq!(cpu.state.pc, 0x1008);
    assert_eq!(cpu.state.r[15], 0x9000);
    assert_eq!(fpu(&cpu.state).r[0], Extended { head: 1, bits: 0xA000_0000_0000_0000 });
}

#[test]
fn too_large_and_too_small_are_always_exceptions() {
    // FMUL.X FP0,FP0 ; FNOP
    for (head, vector, bit) in [(0x7000, 53u32, OVFL), (0x1000, 51, UNFL)] {
        let big = Extended { head, bits: 1 << 63 };
        let (machine, state) = run(&[0xF200, 0x0023, 0xF280, 0], 2, |_, _, fpu| fpu.r[0] = big);
        // It's only when the next comes along.
        assert_eq!(frame(&machine, 0x9000 - 8), (0x2700, 0x1004, (vector * 4) as u16, 0));
        assert_eq!(fpu(&state).r[0], big, "the register's left alone");
        assert_ne!(fpu(&state).status & bit, 0);
    }
}

#[test]
fn the_others_are_only_if_asked_for() {
    let nan = Extended { head: 0x7FFF, bits: 1 << 61 };
    // FDIV.X FP1,FP0 and FADD.X FP1,FP0
    for (what, from, vector, bit) in [(0x20, number(0.0), 50u32, DZ), (0x22, nan, 54, SNAN), (0x20, number(3.0), 49, INEX2)] {
        for asked in [0, bit] {
            let (_, state) = run(&[0xF200, 0x0400 | what, 0xF280, 0], 2, |_, _, fpu| {
                fpu.r[0] = number(1.0);
                fpu.r[1] = from;
                fpu.control = asked;
            });
            assert_eq!(state.pc, if asked == 0 { 0x1008 } else { handler(vector as u8) }, "{what:X}");
            assert_ne!(fpu(&state).status & bit, 0);
        }
    }
}

#[test]
fn a_store_has_its_exception_at_once_with_the_address() {
    // FMOVE.W FP0,(A0) with 100000, OPERR asked for
    let (machine, _) = run(&[0xF210, 0x7000], 1, |_, _, fpu| {
        fpu.r[0] = number(100_000.0);
        fpu.control = OPERR;
    });
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x1004, 0x30D0, 0x2000));
    // FMOVE.P FP0,(A0): packed is always for the package.
    let (machine, state) = run(&[0xF210, 0x6C00], 1, |_, _, fpu| fpu.r[0] = number(1.0));
    assert_eq!(frame(&machine, 0x9000 - 12), (0x2700, 0x1004, 0x30DC, 0x2000));
    assert_eq!(state.pc, handler(55));
}

#[test]
fn saving_says_whether_it_has_been_used() {
    // FSAVE -(A7), before anything and after an FMOVE; and FRESTORE of a null frame, which forgets everything
    let (machine, _) = run(&[0xF327], 1, |_, _, _| {});
    assert_eq!(machine.long(0x8FFC), 0);
    let (machine, _) = run(&[0xF200, 0x0400, 0xF327], 2, |_, _, _| {});
    assert_eq!(machine.long(0x8FFC), 0x4100_0000);
    let (_, state) = run(&[0xF358], 1, |_, _, fpu| {
        fpu.r[3] = number(1.0);
        fpu.control = 0x40;
    });
    assert_eq!((fpu(&state).r[3], fpu(&state).control, state.r[8]), (Extended::NAN, 0, 0x2004));
    // The 68882's own frame is another chip's.
    let (_, state) = run(&[0xF358], 1, |machine, _, _| machine.put(0x2000, &[0x1F38, 0]));
    assert_eq!(state.pc, handler(14));
}

#[test]
fn without_one_it_is_the_68lc040() {
    let lc = |words: &[u16]| {
        one(words, |_, state| {
            state.model = Model::M68040;
        })
    };
    // FADD.D (A0)+,FP0: after it, the operand, and itself, with A0 not yet moved
    let (machine, state) = lc(&[0xF218, 0x5422]);
    assert_eq!(state.pc, handler(11));
    assert_eq!((machine.word(0x8FF0), machine.long(0x8FF2), machine.word(0x8FF6)), (0x2700, 0x1004, 0x402C));
    assert_eq!((machine.long(0x8FF8), machine.long(0x8FFC)), (0x2000, 0x1000));
    assert_eq!(state.r[8], 0x2000);
    // FMOVEM.X FP0-FP3,-(A0) ; FBEQ.L ; FMOVE.X #...,FP0
    let (machine, _) = lc(&[0xF220, 0xE00F]);
    assert_eq!((machine.long(0x8FF2), machine.long(0x8FF8)), (0x1004, 0x2000 - 48));
    let (machine, _) = lc(&[0xF2C1, 0, 0x10]);
    assert_eq!((machine.long(0x8FF2), machine.long(0x8FF8)), (0x1006, 0));
    let (machine, _) = lc(&[0xF23C, 0x4800, 0, 0, 0, 0, 0, 0]);
    assert_eq!((machine.long(0x8FF2), machine.long(0x8FF8)), (0x1010, 0x1004));
}
