//! The 68882.

use super::fpu_answers::{ONE_OPERAND, TWO_OPERANDS};
use super::*;
use crate::float::*;

/// One instruction run with an FPU.
fn float(words: &[u16], change: impl FnOnce(&mut Machine, &mut State, &mut Fpu)) -> (Machine, State, Fpu) {
    let (machine, state) = one(words, |machine, state| {
        let mut fpu = Fpu::default();
        change(machine, state, &mut fpu);
        state.fpu = Some(Box::new(fpu));
    });
    let fpu = **state.fpu.as_ref().unwrap();
    (machine, state, fpu)
}

fn x(head: u16, bits: u64) -> Extended {
    Extended { head, bits }
}

fn number(from: f64) -> Extended {
    Extended::from_double(from.to_bits())
}

const PLUS_INFINITY: Extended = Extended { head: 0x7FFF, bits: 0 };

#[test]
fn answers_to_the_last_bit() {
    for &(what, head, bits, to_head, to_bits) in ONE_OPERAND {
        let (.., fpu) = float(&[0xF200, 0x0400 | u16::from(what)], |_, _, fpu| fpu.r[1] = x(head, bits));
        assert_eq!(fpu.r[0], x(to_head, to_bits), "{what:02X} of {:X?}", x(head, bits));
    }
    for &(what, head, bits, other_head, other_bits, to_head, to_bits) in TWO_OPERANDS {
        let (.., fpu) = float(&[0xF200, 0x0400 | u16::from(what)], |_, _, fpu| {
            fpu.r[0] = x(head, bits);
            fpu.r[1] = x(other_head, other_bits);
        });
        assert_eq!(fpu.r[0], x(to_head, to_bits), "{what:02X} of {:X?} and {:X?}", x(head, bits), x(other_head, other_bits));
    }
}

/// A plain sequence of numbers that look like chance.
fn chance(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

#[test]
fn doubles_as_this_computer_does_them() {
    let mut seed = 0x1234_5678_9ABC_DEF1;
    for n in 0..20_000u32 {
        let near = |seed: &mut u64| f64::from_bits(chance(seed) & 0x801F_FFFF_FFFF_FFFF | (1023 - 20 + chance(seed) % 40) << 52);
        let (a, b) = (near(&mut seed), near(&mut seed));
        let what = [(0x20, a / b), (0x22, a + b), (0x23, a * b), (0x28, a - b), (0x04, a.abs().sqrt())][n as usize % 5];
        let from = if what.0 == 4 { a.abs() } else { b };
        let (.., fpu) = float(&[0xF200, 0x0400 | what.0], |_, _, fpu| {
            fpu.control = 0x80;
            fpu.r[0] = number(a);
            fpu.r[1] = number(from);
        });
        assert_eq!(fpu.r[0], number(what.1), "{:02X} of {a:e} and {b:e}", what.0);
    }
}

#[test]
fn doubles_and_singles_there_and_back() {
    let mut seed = 0xDEAD_BEEF_1234_5678;
    let mut exceptions = 0;
    for _ in 0..50_000 {
        let long = chance(&mut seed) & if chance(&mut seed).is_multiple_of(8) { 0x800F_FFFF_FFFF_FFFF } else { !0 };
        if !f64::from_bits(long).is_nan() {
            assert_eq!(number(f64::from_bits(long)).to_double(Mode::Nearest, &mut exceptions), long);
        }
        let word = (long >> 32) as u32;
        if !f32::from_bits(word).is_nan() {
            assert_eq!(Extended::from_single(word).to_single(Mode::Nearest, &mut exceptions), word);
        }
        // And a double rounded to a single, small ones and all.
        let double = f64::from_bits(chance(&mut seed) & 0x800F_FFFF_FFFF_FFFF | (1023 - 160 + chance(&mut seed) % 300) << 52);
        assert_eq!(number(double).to_single(Mode::Nearest, &mut 0), (double as f32).to_bits(), "{double:e}");
    }
    assert_eq!(exceptions & !UNFL, 0);
}

#[test]
fn every_format_in_and_out() {
    // FMOVE.fmt (A0)+,FP2 and FMOVE.fmt FP2,-(A1) of -3.
    let minus_three = x(0xC000, 0xC000_0000_0000_0000);
    for (format, words) in [
        (0, &[0xFFFF, 0xFFFD][..]),
        (1, &[0xC040, 0]),
        (2, &[0xC000, 0, 0xC000, 0, 0, 0]),
        (4, &[0xFFFD]),
        (5, &[0xC008, 0, 0, 0]),
        (6, &[0xFD00]),
    ] {
        let length = if format == 6 { 1 } else { words.len() as u32 * 2 };
        let (_, state, fpu) = float(&[0xF218, 0x4100 | format << 10], |machine, _, _| machine.put(0x2000, words));
        assert_eq!((fpu.r[2], state.r[8], fpu.status, fpu.address), (minus_three, 0x2000 + length, 8 << 24, 0x1000), "{format}");
        let (machine, state, _) = float(&[0xF221, 0x6100 | format << 10], |_, _, fpu| fpu.r[2] = minus_three);
        assert_eq!(state.r[9], 0x2100 - length);
        for (n, word) in words.iter().enumerate() {
            let at = state.r[9] + n as u32 * 2;
            assert_eq!(if format == 6 { u16::from(machine.byte(at)) << 8 } else { machine.word(at) }, *word, "{format}");
        }
    }
    // Data registers, whose other bits stay, and numbers in the program.
    let (_, state, _) = float(&[0xF203, 0x7100], |_, state, fpu| {
        state.r[3] = 0x1234_5678;
        fpu.r[2] = minus_three;
    });
    assert_eq!(state.r[3], 0x1234_FFFD);
    let (_, state, fpu) = float(&[0xF23C, 0x5400, 0x3FF8, 0, 0, 0], |_, _, _| ());
    assert_eq!((fpu.r[0], state.pc), (number(1.5), 0x100C));
    let (_, state, fpu) = float(&[0xF23C, 0x5800, 0x0007], |_, _, _| ());
    assert_eq!((fpu.r[0], state.pc), (number(7.0), 0x1006));
    // An address register's no place for a number, nor a data register for a long one.
    for words in [[0xF208, 0x4000], [0xF200, 0x5400], [0xF200, 0x7400], [0xF23C, 0x6000]] {
        assert_eq!(float(&words, |_, _, _| ()).1.pc, handler(11), "{words:X?}");
    }
}

#[test]
fn whole_numbers_that_are_too_large() {
    for (from, format, to, exceptions) in [
        (32767.4, 4, 0x7FFF, INEX2),
        (32767.5, 4, 0x7FFF, OPERR),
        (-32768.5, 4, 0x8000, INEX2),
        (-32769.0, 4, 0x8000, OPERR),
        (-1e30, 0, 0x8000_0000, OPERR),
        (2.5, 0, 2, INEX2),
        (3.5, 0, 4, INEX2),
        (1e-40, 0, 0, INEX2),
        (200.0, 6, 0x7F, OPERR),
        (f64::INFINITY, 0, 0x7FFF_FFFF, OPERR),
    ] {
        let (_, state, fpu) = float(&[0xF200, 0x6000 | format << 10], |_, _, fpu| fpu.r[0] = number(from));
        assert_eq!((state.r[0], fpu.status & 0xFF00), (to, exceptions), "{from}");
    }
}

#[test]
fn rounding_by_each_mode() {
    // 1/3 and -1/3 to a single.
    for (mode, plus, minus) in [(0, 0xAA_AAAB, 0xAA_AAAB), (1, 0xAA_AAAA, 0xAA_AAAA), (2, 0xAA_AAAA, 0xAA_AAAB), (3, 0xAA_AAAB, 0xAA_AAAA)] {
        for (from, to) in [(1.0, plus), (-1.0, minus)] {
            let (.., fpu) = float(&[0xF200, 0x0420], |_, _, fpu| {
                fpu.control = 0x40 | mode << 4;
                fpu.r[0] = number(from);
                fpu.r[1] = number(3.0);
            });
            assert_eq!(fpu.r[0].bits, to << 40, "{mode} {from}");
            assert_eq!(fpu.status & 0xFFFF, INEX2 | 8);
        }
        // Too large for a single: infinity or the largest there is.
        let (.., fpu) = float(&[0xF200, 0x0423], |_, _, fpu| {
            fpu.control = 0x40 | mode << 4;
            fpu.r[0] = number(1e30);
            fpu.r[1] = number(1e30);
        });
        let largest = x(0x407E, 0xFFFF_FF00_0000_0000);
        assert_eq!(fpu.r[0], if mode == 0 || mode == 3 { PLUS_INFINITY } else { largest });
        assert_eq!(fpu.status & 0xFFFF, OVFL | INEX2 | 0x48);
        // Nothing left: -0 when rounding down.
        let (.., fpu) = float(&[0xF200, 0x0428], |_, _, fpu| {
            fpu.control = mode << 4;
            (fpu.r[0], fpu.r[1]) = (number(2.0), number(2.0));
        });
        assert_eq!(fpu.r[0], Extended::zero(mode == 2));
    }
    // The smallest numbers there are.
    let tiny = x(0, 1);
    let (.., fpu) = float(&[0xF200, 0x0420], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (tiny, number(2.0)));
    assert_eq!((fpu.r[0], fpu.status), (Extended::zero(false), 4 << 24 | UNFL | INEX2 | 0x28));
    let (.., fpu) = float(&[0xF200, 0x0422], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (tiny, tiny));
    assert_eq!((fpu.r[0], fpu.status), (x(0, 2), UNFL));
}

#[test]
fn what_has_no_answer() {
    let (inf, zero, one) = (PLUS_INFINITY, Extended::zero(false), number(1.0));
    for (what, held, from, answer, exception) in [
        (0x20, one, zero, inf, DZ),
        (0x20, zero, zero, Extended::NAN, OPERR),
        (0x20, inf, inf, Extended::NAN, OPERR),
        (0x28, inf, inf, Extended::NAN, OPERR),
        (0x22, inf, inf, inf, 0),
        (0x23, zero, inf, Extended::NAN, OPERR),
        (0x25, one, zero, Extended::NAN, OPERR),
        (0x21, one, inf, one, 0),
        (0x04, zero, number(-1.0), Extended::NAN, OPERR),
        (0x04, zero, Extended::zero(true), Extended::zero(true), 0),
        (0x14, zero, zero, x(0xFFFF, 0), DZ),
        (0x14, zero, one, zero, 0),
        (0x0D, zero, one, inf, DZ),
        (0x0E, zero, inf, Extended::NAN, OPERR),
        (0x0C, zero, number(1.5), Extended::NAN, OPERR),
        (0x1C, zero, one, zero, 0),
        (0x10, zero, x(0xFFFF, 0), zero, 0),
        (0x10, zero, zero, one, 0),
        (0x09, zero, inf, one, 0),
        (0x1E, zero, number(-12.0), number(3.0), 0),
        (0x1F, zero, number(-12.0), number(-1.5), 0),
        (0x26, number(1.5), number(-3.9), number(0.1875), 0),
        (0x01, zero, number(2.5), number(2.0), INEX2),
        (0x03, zero, number(-2.9), number(-2.0), INEX2),
    ] {
        let (.., fpu) = float(&[0xF200, 0x0400 | what], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (held, from));
        assert_eq!((fpu.r[0], fpu.status & 0xFF00), (answer, exception), "{what:02X} {held:X?} {from:X?}");
    }
    // A signaling NAN's made quiet, and its bits kept.
    let (.., fpu) = float(&[0xF200, 0x0422], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (one, x(0x7FFF, 0x1234)));
    assert_eq!((fpu.r[0], fpu.status), (x(0x7FFF, 0x4000_0000_0000_1234), 1 << 24 | SNAN | 0x80));
}

#[test]
fn quotients() {
    for (what, a, b, left, quotient) in [
        (0x21, 17.0, 5.0, 2.0, 3),
        (0x25, 18.0, 5.0, -2.0, 4),
        (0x25, -18.0, 5.0, 2.0, 0x84),
        (0x25, 2.5, 5.0, 2.5, 0),
        (0x25, 7.5, 5.0, -2.5, 2),
        (0x25, 3.0, 5.0, -2.0, 1),
        (0x25, 1.0, 5.0, 1.0, 0),
        (0x21, 1000.0, 7.0, 6.0, 142 & 0x7F),
    ] {
        let (.., fpu) = float(&[0xF200, 0x0400 | what], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (number(a), number(b)));
        assert_eq!((fpu.r[0], fpu.status >> 16 & 0xFF), (number(left), quotient), "{a} {b}");
    }
}

#[test]
fn constants() {
    for (place, to) in [
        (0x00, x(0x4000, 0xC90F_DAA2_2168_C235)),
        // These two are rounded down by the chip, whatever they should be.
        (0x0B, x(0x3FFD, 0x9A20_9A84_FBCF_F798)),
        (0x0C, x(0x4000, 0xADF8_5458_A2BB_4A9A)),
        (0x0E, x(0x3FFD, 0xDE5B_D8A9_3728_7195)),
        (0x32, number(1.0)),
        (0x33, number(10.0)),
        (0x37, number(1e16)),
        (0x3F, x(0x7525, 0xC460_5202_8A20_979B)),
        (0x55, Extended::zero(false)),
    ] {
        assert_eq!(float(&[0xF200, 0x5C00 | place], |_, _, _| ()).2.r[0], to, "{place:02X}");
    }
}

#[test]
fn packed_decimal() {
    // The manual's examples of the k-factor.
    let from = number(12345.678765);
    for (places, low, high) in [
        (-5i16, 0x2345_6787_7000_0000u64, 1),
        (-3, 0x2345_6790_0000_0000, 1),
        (-1, 0x2345_7000_0000_0000, 1),
        (0, 0x2346_0000_0000_0000, 1),
        (1, 0, 1),
        (3, 0x2300_0000_0000_0000, 1),
        (5, 0x2346_0000_0000_0000, 1),
    ] {
        let [head, a, b] = to_packed(from, places.into(), Mode::Nearest, &mut 0);
        assert_eq!((head, u64::from(a) << 32 | u64::from(b)), (4 << 16 | high, low), "{places}");
    }
    let mut seed = 77;
    for _ in 0..3000 {
        let double = f64::from_bits(chance(&mut seed) & 0x800F_FFFF_FFFF_FFFF | (chance(&mut seed) % 2046 + 1) << 52);
        let words = to_packed(number(double), 17, Mode::Nearest, &mut 0);
        let digits = u64::from(words[1]) << 32 | u64::from(words[2]);
        let sign = if words[0] >> 31 != 0 { "-" } else { "" };
        let power = if words[0] >> 30 & 1 != 0 { "-" } else { "" };
        let text = format!("{sign}{}.{digits:016X}e{power}{:X}", words[0] & 15, words[0] >> 16 & 0xFFF);
        assert_eq!(text, format!("{double:.16e}"));
        // Seventeen digits are enough to tell any double from the next.
        let back = from_packed(words, Mode::Nearest, &mut 0);
        assert_eq!(back.to_double(Mode::Nearest, &mut 0), double.to_bits(), "{double:e}");
    }
    // In and out by the instructions, the places in D1.
    let (machine, state, _) = float(&[0xF220, 0x7C10], |_, state, fpu| {
        state.r[1] = 3;
        fpu.r[0] = number(-0.00125);
    });
    assert_eq!((state.r[8], machine.long(0x1FF4), machine.long(0x1FF8)), (0x1FF4, 0xC003_0001, 0x2500_0000));
    let (.., fpu) = float(&[0xF210, 0x4C00], |machine, _, _| machine.put(0x2000, &[0xC003, 1, 0x2500, 0, 0, 0]));
    assert_eq!((fpu.r[0].to_double(Mode::Nearest, &mut 0), fpu.status & 0xFF08), ((-0.00125f64).to_bits(), INEX1 | 8));
}

#[test]
fn conditions() {
    // FBcc by each condition after comparing with 1: 0, 1, 2 and a NAN.
    for held in [0.0, 1.0, 2.0, f64::NAN] {
        let (.., compared) = float(&[0xF200, 0x0438], |_, _, fpu| (fpu.r[0], fpu.r[1]) = (number(held), number(1.0)));
        let (less, equal, more, nan) = (held < 1.0, held == 1.0, held > 1.0, held.is_nan());
        let so = [
            false, equal, more, more || equal, less, less || equal, less || more, !nan, nan, nan || equal, nan || more, nan || more || equal, nan || less,
            nan || less || equal, !equal, true,
        ];
        for which in 0..32u16 {
            let so = so[usize::from(which & 15)];
            let (_, state, fpu) = float(&[0xF280 | which, 0x100], |_, _, fpu| *fpu = compared);
            assert_eq!(state.pc, if so { 0x1102 } else { 0x1004 }, "{which:02X} of {held}");
            assert_eq!(fpu.status & BSUN != 0, nan && which >= 16);
            let (_, state, _) = float(&[0xF243, which], |_, _, fpu| *fpu = compared);
            assert_eq!(state.r[3], if so { 0xFF } else { 0 });
            let (_, state, _) = float(&[0xF27A, which, 0], |_, _, fpu| *fpu = compared);
            assert_eq!(state.pc, if so { handler(7) } else { 0x1006 });
        }
    }
    // FBF *+2, which is FNOP, and FDBF.
    assert_eq!(float(&[0xF280, 0], |_, _, _| ()).1.pc, 0x1004);
    let (_, state, _) = float(&[0xF24A, 0, 0xFFF0], |_, state, _| state.r[2] = 5);
    assert_eq!((state.pc, state.r[2]), (0xFF4, 4));
    let (_, state, _) = float(&[0xF24A, 0, 0xFFF0], |_, _, _| ());
    assert_eq!((state.pc, state.r[2]), (0x1006, 0xFFFF));
}

#[test]
fn exceptions_come_with_the_next_instruction() {
    let mut machine = Machine::new();
    // FDIV FP1,FP0; NOP; FMOVE FP0,FP2.
    let mut cpu = at_start(&mut machine, &[0xF200, 0x0420, 0x4E71, 0xF200, 0x0100]);
    let mut fpu = Fpu { control: DZ, ..Fpu::default() };
    (fpu.r[0], fpu.r[1]) = (number(1.0), Extended::zero(false));
    cpu.state.fpu = Some(Box::new(fpu));
    for _ in 0..3 {
        cpu.step(&mut machine);
    }
    assert_eq!((cpu.state.pc, machine.long(0x8FFA), machine.word(0x8FFE)), (handler(50), 0x1006, 50 * 4));
    let after = cpu.state.fpu.as_ref().unwrap();
    // The register's as it was, and the address is the division's.
    assert_eq!((after.r[0], after.address, after.r[2]), (number(1.0), 0x1000, Extended::NAN));
}

#[test]
fn several_registers() {
    // FMOVEM FP1/FP6,-(A0) and back by (A0)+, with a NAN and a number no-one should tidy.
    let (one, other) = (x(0xFFFF, 0x1234), x(0x3FFF, 5));
    let (machine, state, _) = float(&[0xF220, 0xE042], |_, _, fpu| (fpu.r[1], fpu.r[6]) = (one, other));
    assert_eq!((state.r[8], machine.long(0x1FE8), machine.long(0x1FF0), machine.long(0x1FF4), machine.long(0x1FFC)), (0x1FE8, 0xFFFF_0000, 0x1234, 0x3FFF_0000, 5));
    let (_, state, fpu) = float(&[0xF218, 0xD042], |here, state, _| {
        here.memory.copy_from_slice(&machine.memory);
        here.put(0x1000, &[0xF218, 0xD042]);
        state.r[8] = 0x1FE8;
    });
    assert_eq!((state.r[8], fpu.r[1], fpu.r[6]), (0x2000, one, other));
    // The control registers, all three and one.
    let (_, state, fpu) = float(&[0xF218, 0x9C00], |machine, _, _| machine.put(0x2000, &[0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF, 0x1234, 0x5678]));
    assert_eq!((state.r[8], fpu.control, fpu.status, fpu.address), (0x200C, 0xFFF0, 0x0FFF_FFF8, 0x1234_5678));
    let (_, state, _) = float(&[0xF204, 0xB000], |_, _, fpu| fpu.control = 0x90);
    assert_eq!(state.r[4], 0x90);
}

#[test]
fn saved_states() {
    let mut machine = Machine::new();
    // FSAVE -(A0) of one that's done nothing; FMOVE.L #1,FP0; FSAVE -(A0); FRESTORE (A0)+; FRESTORE (A0)+.
    let mut cpu = at_start(&mut machine, &[0xF320, 0xF23C, 0x4000, 0, 1, 0xF320, 0xF358, 0xF358]);
    cpu.state.fpu = Some(Box::default());
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[8], machine.long(0x1FFC)), (0x1FFC, 0));
    cpu.step(&mut machine);
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[8], machine.long(0x1FC0)), (0x1FC0, 0x1F38_0000));
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[8], cpu.state.fpu.as_ref().unwrap().r[0]), (0x1FFC, number(1.0)));
    cpu.step(&mut machine);
    assert_eq!((cpu.state.r[8], cpu.state.fpu.as_ref().unwrap().r[0]), (0x2000, Extended::NAN));
    // Not for user programs, nor another chip's state.
    assert_eq!(float(&[0xF320], |_, state, _| state.set_sr(0)).1.pc, handler(8));
    assert_eq!(float(&[0xF350], |machine, _, _| machine.put(0x2000, &[0x4100, 0])).1.pc, handler(14));
}

#[test]
fn without_one() {
    for words in [[0xF200, 0x0400], [0xF280, 0], [0xF320, 0], [0xF240, 0]] {
        assert_eq!(one(&words, |_, _| ()).1.pc, handler(11));
    }
}
