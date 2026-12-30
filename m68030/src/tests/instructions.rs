//! The instructions and addressing modes the 68000 hasn't got, each worked out by hand from the manual's definition.

use super::*;

/// The flags alone.
fn ccr(state: &State) -> u16 {
    state.sr & 0x1F
}

fn d(state: &mut State, values: &[u32]) {
    state.r[..values.len()].copy_from_slice(values);
}

// ---- Addressing modes ----

/// MOVE.L with a source of mode 6 or (PC,Xn), A0 at $2000 and D1 a given index, answering what's in D0 and where the
/// program went on. Each long word in memory from $2000 to $3000 holds its own address with $AB000000 added.
fn indexed(op: u16, words: &[u16], index: u32, change: impl FnOnce(&mut Machine)) -> (u32, u32) {
    let all: Vec<u16> = [op].iter().chain(words).copied().collect();
    let (_, state) = one(&all, |machine, state| {
        for at in (0x2000..0x3000).step_by(4) {
            machine.put_long(at, 0xAB00_0000 | at);
        }
        state.r[1] = index;
        change(machine);
    });
    (state.r[0], state.pc)
}

#[test]
fn scaled_index() {
    // (8,A0,D1.L*4): $2000 + 8 + 4*3.
    assert_eq!(indexed(0x2030, &[0x1C08], 3, |_| ()), (0xAB00_2014, 0x1004));
    // (8,A0,D1.W*8), only the low word of D1 counting, with its sign: $2000 + 8 + 8*-1 = $2000.
    assert_eq!(indexed(0x2030, &[0x1608], 0x0001_FFFF, |_| ()), (0xAB00_2000, 0x1004));
    // (-4,A0,D1.W*2): $2000 - 4 + 2*$10.
    assert_eq!(indexed(0x2030, &[0x12FC], 0x10, |_| ()), (0xAB00_201C, 0x1004));
}

#[test]
fn base_displacements() {
    // (bd.W,A0,D1.W*2), $100.
    assert_eq!(indexed(0x2030, &[0x1320, 0x0100], 4, |_| ()), (0xAB00_2108, 0x1006));
    // (bd.L,A0,D1.L*8), -$10000 with D1 = $2010: $2000 - $10000 + $10080.
    assert_eq!(indexed(0x2030, &[0x1F30, 0xFFFF, 0x0000], 0x2010, |_| ()), (0xAB00_2080, 0x1008));
    // (A0,D1.L*4), with no displacement.
    assert_eq!(indexed(0x2030, &[0x1D10], 5, |_| ()), (0xAB00_2014, 0x1004));
    // (bd.L) with both registers suppressed.
    assert_eq!(indexed(0x2030, &[0x01F0, 0x0000, 0x2344], 5, |_| ()), (0xAB00_2344, 0x1008));
    // (bd.W,D1.L*4), the base suppressed: $2000 + 4*4.
    assert_eq!(indexed(0x2030, &[0x1DA0, 0x2000], 4, |_| ()), (0xAB00_2010, 0x1006));
}

#[test]
fn memory_indirect() {
    let pointer = |at: u32, to: u32| move |machine: &mut Machine| machine.put_long(at, to);
    // ([$10,A0],D1.L*4,$20): the pointer at $2010, then $2400 + 4*3 + $20.
    assert_eq!(indexed(0x2030, &[0x1D26, 0x0010, 0x0020], 3, pointer(0x2010, 0x2400)), (0xAB00_242C, 0x1008));
    // ([$10,A0,D1.L*4],$20): the pointer at $2010 + 4*3, then $2400 + $20.
    assert_eq!(indexed(0x2030, &[0x1D22, 0x0010, 0x0020], 3, pointer(0x201C, 0x2400)), (0xAB00_2420, 0x1008));
    // The same with no outer displacement, and with a long one of -$100.
    assert_eq!(indexed(0x2030, &[0x1D21, 0x0010], 3, pointer(0x201C, 0x2400)), (0xAB00_2400, 0x1006));
    assert_eq!(indexed(0x2030, &[0x1D23, 0x0010, 0xFFFF, 0xFF00], 3, pointer(0x201C, 0x2400)), (0xAB00_2300, 0x100A));
    // ([A0],D1.L*4), after, with neither displacement.
    assert_eq!(indexed(0x2030, &[0x1D15], 3, pointer(0x2000, 0x2400)), (0xAB00_240C, 0x1004));
    // ([$10,A0],$20), the index suppressed.
    assert_eq!(indexed(0x2030, &[0x0162, 0x0010, 0x0020], 3, pointer(0x2010, 0x2400)), (0xAB00_2420, 0x1008));
    // ([$2010.L],D1.L*4,$100000.L), the base suppressed: memory comes round again after 1M.
    assert_eq!(indexed(0x2030, &[0x1DB7, 0x0000, 0x2010, 0x0010, 0x0000], 3, pointer(0x2010, 0x2400)), (0xAB00_240C, 0x100C));
}

#[test]
fn relative_to_the_program_counter() {
    // The base is the index word's own address, $1002. (bd.W,PC,D1.L*4): $1002 + $FFE + 4*2.
    assert_eq!(indexed(0x203B, &[0x1D20, 0x0FFE], 2, |_| ()), (0xAB00_2008, 0x1006));
    // ([bd.W,PC],D1.L*4,$20): the pointer at $2010.
    assert_eq!(indexed(0x203B, &[0x1D26, 0x100E, 0x0020], 3, |m| m.put_long(0x2010, 0x2400)), (0xAB00_242C, 0x1008));
    // ([bd.W,PC,D1.L*4],$20): the pointer at $2004 + 4*3.
    assert_eq!(indexed(0x203B, &[0x1D22, 0x1002, 0x0020], 3, |m| m.put_long(0x2010, 0x2400)), (0xAB00_2420, 0x1008));
    // Those operands are read from program space.
    let (machine, _) = one(&[0x203A, 0x0FFE], |_, _| ());
    assert_eq!(machine.seen.last(), Some(&(false, 4, SUPERVISOR_PROGRAM, 0x2000)));
}

#[test]
fn a_destination_with_a_full_index() {
    // MOVE.W D0,([$10,A0],D1.L*4,$20), and LEA of the same.
    let (machine, state) = one(&[0x3180, 0x1D26, 0x0010, 0x0020], |machine, state| {
        machine.put_long(0x2010, 0x2400);
        d(state, &[0xBEEF, 3]);
    });
    assert_eq!((machine.word(0x242C), state.pc), (0xBEEF, 0x1008));
    let (_, state) = one(&[0x43F0, 0x1D26, 0x0010, 0x0020], |machine, state| {
        machine.put_long(0x2010, 0x2400);
        d(state, &[0, 3]);
    });
    assert_eq!(state.r[9], 0x242C);
}

#[test]
fn added_modes_of_tst_and_cmpi() {
    // TST.L A0, TST.W #$8000, TST.B (d16,PC).
    assert_eq!(ccr(&one(&[0x4A88], |_, state| state.r[8] = 0x8000_0000).1), N);
    assert_eq!(ccr(&one(&[0x4A7C, 0x8000], |_, _| ()).1), N);
    let (_, state) = one(&[0x4A3A, 0x0FFE], |machine, state| {
        machine.memory[0x2000] = 0;
        state.sr |= X | C | V;
    });
    assert_eq!(ccr(&state), X | Z);
    // TST.B A0 and CMPI.W #n,#n are still illegal.
    assert_eq!(one(&[0x4A08], |_, _| ()).1.pc, handler(4));
    assert_eq!(one(&[0x0C7C, 1, 1], |_, _| ()).1.pc, handler(4));
    // CMPI.W #5,($FFC,PC): the operand's base is after the number, at $1004.
    let (_, state) = one(&[0x0C7A, 5, 0x0FFC], |machine, _| machine.put(0x2000, &[3]));
    assert_eq!((ccr(&state), state.pc), (N | C, 0x1006));
}

#[test]
fn operands_that_are_not_aligned() {
    // MOVE.L D0,(A1) to each place in a long word, with the accesses the bus sees.
    let cases = [
        (0, vec![(true, 4, 0x2100)]),
        (1, vec![(true, 1, 0x2101), (true, 2, 0x2102), (true, 1, 0x2104)]),
        (2, vec![(true, 2, 0x2102), (true, 2, 0x2104)]),
        (3, vec![(true, 1, 0x2103), (true, 2, 0x2104), (true, 1, 0x2106)]),
    ];
    for (at, accesses) in cases {
        let (machine, _) = one(&[0x2280], |_, state| {
            state.r[0] = 0x1234_5678;
            state.r[9] += at;
        });
        assert_eq!((machine.long(0x2100 + at), machine.data()), (0x1234_5678, accesses));
    }
    // MOVE.W (A0),D0 at an odd address, and MOVE.L at each.
    let (machine, state) = one(&[0x3010], |machine, state| {
        machine.put_long(0x2000, 0x1122_3344);
        state.r[8] = 0x2001;
    });
    assert_eq!((state.r[0], machine.data()), (0x2233, vec![(false, 1, 0x2001), (false, 1, 0x2002)]));
    for at in 0..4 {
        let (_, state) = one(&[0x2010], |machine, state| {
            machine.memory[0x2000..0x2008].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
            state.r[8] += at;
        });
        assert_eq!(state.r[0], 0x0102_0304 + 0x0101_0101 * at);
    }
    // All 32 bits of an address are passed on.
    let (machine, _) = one(&[0x2010], |_, state| state.r[8] = 0xFF00_2000);
    assert_eq!(machine.data(), [(false, 4, 0xFF00_2000)]);
}

// ---- Instructions ----

#[test]
fn long_branches_and_links() {
    // BRA.L and BSR.L by $10000, from $1002.
    assert_eq!(one(&[0x60FF, 0x0001, 0x0000], |_, _| ()).1.pc, 0x1_1002);
    let (machine, state) = one(&[0x61FF, 0x0001, 0x0000], |_, _| ());
    assert_eq!((state.pc, state.r[15], machine.long(0x8FFC)), (0x1_1002, 0x8FFC, 0x1006));
    // BNE.L not taken steps over its displacement.
    assert_eq!(one(&[0x66FF, 0x0001, 0x0000], |_, state| state.sr |= Z).1.pc, 0x1006);
    // LINK.L A6,#-$12340.
    let (machine, state) = one(&[0x480E, 0xFFFE, 0xDCC0], |_, _| ());
    assert_eq!((state.r[14], state.r[15], machine.long(0x8FFC), state.pc), (0x8FFC, 0x8FFCu32.wrapping_sub(0x1_2340), 0x2600, 0x1006));
    // RTD #8: the return address and eight bytes more.
    let (_, state) = one(&[0x4E74, 0x0008], |machine, _| machine.put_long(0x9000, 0x1234));
    assert_eq!((state.pc, state.r[15]), (0x1234, 0x900C));
}

#[test]
fn sign_of_a_byte() {
    // EXTB.L D0.
    let (_, state) = one(&[0x49C0], |_, state| state.r[0] = 0x1234_5680);
    assert_eq!((state.r[0], ccr(&state)), (0xFFFF_FF80, N));
    let (_, state) = one(&[0x49C0], |_, state| state.r[0] = 0xFFFF_FF00);
    assert_eq!((state.r[0], ccr(&state)), (0, Z));
}

#[test]
fn long_multiplies() {
    // MULU.L D1,D0: $10000 * $10000 doesn't fit 32 bits.
    let (_, state) = one(&[0x4C01, 0x0000], |_, state| d(state, &[0x1_0000, 0x1_0000]));
    assert_eq!((state.r[0], ccr(&state)), (0, Z | V));
    let (_, state) = one(&[0x4C01, 0x0000], |_, state| d(state, &[0xFFFF, 0x1_0001]));
    assert_eq!((state.r[0], ccr(&state)), (0xFFFF_FFFF, N));
    // MULU.L D1,D2:D0: $FFFFFFFF squared is $FFFFFFFE_00000001.
    let (_, state) = one(&[0x4C01, 0x0402], |_, state| d(state, &[!0, !0]));
    assert_eq!((state.r[2], state.r[0], ccr(&state)), (0xFFFF_FFFE, 1, N));
    // MULS.L D1,D0 and D2:D0: -2 * 3, and $80000000 * 2.
    let (_, state) = one(&[0x4C01, 0x0800], |_, state| d(state, &[-2i32 as u32, 3]));
    assert_eq!((state.r[0], ccr(&state)), (-6i32 as u32, N));
    let (_, state) = one(&[0x4C01, 0x0C02], |_, state| d(state, &[0x8000_0000, 2]));
    assert_eq!((state.r[2], state.r[0], ccr(&state)), (!0, 0, N));
    let (_, state) = one(&[0x4C01, 0x0800], |_, state| d(state, &[0x8000_0000, 2]));
    assert_eq!((state.r[0], ccr(&state)), (0, Z | V));
}

#[test]
fn long_divisions() {
    // DIVU.L D1,D0 (Dr the same register), then DIVUL.L D1,D2:D0 with its remainder.
    let (_, state) = one(&[0x4C41, 0x0000], |_, state| d(state, &[0xFFFF_FFFF, 10]));
    assert_eq!((state.r[0], ccr(&state)), (429_496_729, 0));
    let (_, state) = one(&[0x4C41, 0x0002], |_, state| d(state, &[0xFFFF_FFFF, 10, 77]));
    assert_eq!((state.r[0], state.r[2]), (429_496_729, 5));
    // DIVSL.L: -7 / 2 is -3, and -1 over: the remainder has the dividend's sign.
    let (_, state) = one(&[0x4C41, 0x0802], |_, state| d(state, &[-7i32 as u32, 2]));
    assert_eq!((state.r[0] as i32, state.r[2] as i32, ccr(&state)), (-3, -1, N));
    // DIVU.L D1,D2:D0: $1_00000000 / 16.
    let (_, state) = one(&[0x4C41, 0x0402], |_, state| d(state, &[5, 16, 1]));
    assert_eq!((state.r[0], state.r[2]), (0x1000_0000, 5));
    // It doesn't fit: V, and the registers as they were.
    let (_, state) = one(&[0x4C41, 0x0402], |_, state| d(state, &[5, 1, 1]));
    assert_eq!((state.r[0], state.r[2], ccr(&state) & (V | C)), (5, 1, V));
    let (_, state) = one(&[0x4C41, 0x0C02], |_, state| d(state, &[0, !0, 0x8000_0000]));
    assert_eq!((state.r[0], state.r[2], ccr(&state) & (V | C)), (0, 0x8000_0000, V));
    let (_, state) = one(&[0x4C41, 0x0800], |_, state| d(state, &[0x8000_0000, !0]));
    assert_eq!((state.r[0], ccr(&state) & (V | C)), (0x8000_0000, V));
    // DIVS.L D1,D2:D0: -$1_00000000 / 16.
    let (_, state) = one(&[0x4C41, 0x0C02], |_, state| d(state, &[0, 16, !0]));
    assert_eq!((state.r[0], state.r[2], ccr(&state)), (0xF000_0000, 0, N));
    // By 0: a frame of format 2 with the next instruction's address and this one's.
    let (machine, state) = one(&[0x4C41, 0x0000], |_, _| ());
    assert_eq!((state.pc, state.r[15]), (handler(5), 0x8FF4));
    assert_eq!(frame(&machine, 0x8FF4), (0x2700, 0x1004, 0x2014, 0x1000));
}

#[test]
fn chk() {
    // CHK.L D1,D0: within, below 0 and above.
    assert_eq!(one(&[0x4101], |_, state| d(state, &[0x1_0000, 0x1_0000])).1.pc, 0x1002);
    let (machine, state) = one(&[0x4101], |_, state| d(state, &[!0, 0x1_0000]));
    assert_eq!((state.pc, state.sr & N), (handler(6), N));
    assert_eq!(frame(&machine, state.r[15]), (0x2700 | N, 0x1002, 0x2018, 0x1000));
    let (_, state) = one(&[0x4101], |_, state| d(state, &[0x1_0001, 0x1_0000]));
    assert_eq!((state.pc, state.sr & N), (handler(6), 0));
}

#[test]
fn bounds() {
    // CMP2.W (A0),D0, unsigned from $10 to $F000 and signed from -$10 to $10. Only D0's low word counts.
    let compare = |op: u16, word: u16, bounds: [u16; 2], register: usize, value: u32| {
        let (_, state) = one(&[op, word], |machine, state| {
            machine.put(0x2000, &bounds);
            state.r[register] = value;
        });
        (ccr(&state) & (Z | C), state.pc)
    };
    for (bounds, value, flags) in [
        ([0x10, 0xF000], 0x10, Z),
        ([0x10, 0xF000], 0xF000, Z),
        ([0x10, 0xF000], 0x8000, 0),
        ([0x10, 0xF000], 0xF, C),
        ([0x10, 0xF000], 0xF001, C),
        ([0xFFF0, 0x10], 0xFFF0, Z),
        ([0xFFF0, 0x10], 0, 0),
        ([0xFFF0, 0x10], 0x11, C),
        ([0xFFF0, 0x10], 0xFFEF, C),
        ([5, 5], 5, Z),
        ([5, 5], 6, C),
    ] {
        assert_eq!(compare(0x02D0, 0x0000, bounds, 0, 0xABCD_0000 | value), (flags, 0x1004), "{bounds:X?} {value:X}");
    }
    // CMP2.W (A0),A1: the bounds become long words, and all of A1 is compared.
    assert_eq!(compare(0x02D0, 0x9000, [0xFFF0, 0x10], 9, 0xFFFF_FFF8).0, 0);
    assert_eq!(compare(0x02D0, 0x9000, [0xFFF0, 0x10], 9, 0x0001_0000).0, C);
    // CMP2.B: from $80 to $7F signed is everything. CMP2.L.
    assert_eq!(compare(0x00D0, 0x0000, [0x807F, 0], 0, 0x12).0, 0);
    let (_, state) = one(&[0x04D0, 0x0000], |machine, state| {
        machine.put(0x2000, &[1, 0, 2, 0]);
        state.r[0] = 0x2_0001;
    });
    assert_eq!(ccr(&state), C);
    // CHK2 traps, CMP2 doesn't.
    assert_eq!(compare(0x02D0, 0x0800, [1, 2], 0, 3), (C, handler(6)));
    assert_eq!(compare(0x02D0, 0x0800, [1, 2], 0, 2), (Z, 0x1004));
    let (machine, state) = one(&[0x02D0, 0x0800], |_, state| state.r[0] = 3);
    assert_eq!(frame(&machine, state.r[15]), (0x2700 | C, 0x1004, 0x2018, 0x1000));
}

#[test]
fn compare_and_swap() {
    // CAS.L D1,D2,(A0), the same and not. The flags are those of memory less D1.
    let (machine, state) = one(&[0x0ED0, 0x0081], |machine, state| {
        machine.put_long(0x2000, 7);
        d(state, &[0, 7, 0x1234_5678]);
    });
    assert_eq!((machine.long(0x2000), state.r[1], ccr(&state)), (0x1234_5678, 7, Z));
    let (machine, state) = one(&[0x0ED0, 0x0081], |machine, state| {
        machine.put_long(0x2000, 6);
        d(state, &[0, 7, 0x1234_5678]);
    });
    assert_eq!((machine.long(0x2000), state.r[1], ccr(&state)), (6, 6, N | C));
    // CAS.B only changes the register's byte.
    let (_, state) = one(&[0x0AD0, 0x0081], |machine, state| {
        machine.memory[0x2000] = 9;
        d(state, &[0, 0xAABB_CC01]);
    });
    assert_eq!((state.r[1], ccr(&state)), (0xAABB_CC09, 0));
}

#[test]
fn compare_and_swap_two() {
    // CAS2.W D0:D1,D2:D3,(A0):(A1).
    let run = |first: u16, second: u16| {
        let (machine, state) = one(&[0x0CFC, 0x8080, 0x90C1], |machine, state| {
            machine.put(0x2000, &[first]);
            machine.put(0x2100, &[second]);
            d(state, &[0xFFFF_0001, 0xFFFF_0002, 0xA, 0xB]);
        });
        ((machine.word(0x2000), machine.word(0x2100)), (state.r[0], state.r[1]), ccr(&state), state.pc)
    };
    assert_eq!(run(1, 2), ((0xA, 0xB), (0xFFFF_0001, 0xFFFF_0002), Z, 0x1006));
    // The second isn't the same: both registers get what's there, and the flags are the second's.
    assert_eq!(run(1, 1), ((1, 1), (0xFFFF_0001, 0xFFFF_0001), N | C, 0x1006));
    assert_eq!(run(5, 2), ((5, 2), (0xFFFF_0005, 0xFFFF_0002), 0, 0x1006));
    // CAS2.L with one compare register for both gets the first.
    let (_, state) = one(&[0x0EFC, 0x8080, 0x90C0], |machine, _| {
        machine.put_long(0x2000, 0x1111_1111);
        machine.put_long(0x2100, 0x2222_2222);
    });
    assert_eq!(state.r[0], 0x1111_1111);
}

#[test]
fn packed_digits() {
    // PACK D0,D1,#0 of "19", and UNPK D0,D1,#$3030 back. Neither touches the flags.
    let (_, state) = one(&[0x8340, 0x0000], |_, state| {
        d(state, &[0x3139, !0]);
        state.sr |= 0x1F;
    });
    assert_eq!((state.r[1], ccr(&state)), (0xFFFF_FF19, 0x1F));
    let (_, state) = one(&[0x8380, 0x3030], |_, state| d(state, &[0x19, !0]));
    assert_eq!((state.r[1], ccr(&state)), (0xFFFF_3139, 0));
    // The number's added before packing: $3139 + $0101 = $323A.
    assert_eq!(one(&[0x8340, 0x0101], |_, state| d(state, &[0x3139])).1.r[1], 0x2A);
    // PACK -(A0),-(A1),#0 and UNPK -(A0),-(A1),#$3030.
    let (machine, state) = one(&[0x8348, 0x0000], |machine, _| machine.put(0x1FFE, &[0x3742]));
    assert_eq!((machine.byte(0x20FF), state.r[8], state.r[9]), (0x72, 0x1FFE, 0x20FF));
    let (machine, state) = one(&[0x8388, 0x3030], |machine, _| machine.memory[0x1FFF] = 0x72);
    assert_eq!((machine.word(0x20FE), state.r[8], state.r[9]), (0x3732, 0x1FFF, 0x20FE));
}

#[test]
fn trap_on_condition() {
    // TRAPEQ.W, TRAPT.L and TRAPF.
    assert_eq!(one(&[0x57FA, 0x1234], |_, _| ()).1.pc, 0x1004);
    let (machine, state) = one(&[0x57FA, 0x1234], |_, state| state.sr |= Z);
    assert_eq!((state.pc, frame(&machine, state.r[15])), (handler(7), (0x2700 | Z, 0x1004, 0x201C, 0x1000)));
    let (machine, state) = one(&[0x50FB, 1, 2], |_, _| ());
    assert_eq!((state.pc, frame(&machine, state.r[15]).1), (handler(7), 0x1006));
    assert_eq!(one(&[0x51FC], |_, _| ()).1.pc, 0x1002);
    // TRAPV has that frame too.
    let (machine, state) = one(&[0x4E76], |_, state| state.sr |= V);
    assert_eq!(frame(&machine, state.r[15]), (0x2700 | V, 0x1002, 0x201C, 0x1000));
}

#[test]
fn bit_fields_in_a_register() {
    let run = |op: u16, word: u16, values: &[u32]| {
        let (_, state) = one(&[op, word], |_, state| {
            d(state, values);
            state.sr |= X | V | C;
        });
        (state.r[0], state.r[1], ccr(&state))
    };
    // BFEXTU D0{4:8},D1 and BFEXTS.
    assert_eq!(run(0xE9C0, 0x1108, &[0x1AB2_3456]).1, 0xAB);
    assert_eq!(run(0xEBC0, 0x1108, &[0x1AB2_3456]), (0x1AB2_3456, 0xFFFF_FFAB, X | N));
    // {28:8} goes round the end: $6 then $1.
    assert_eq!(run(0xE9C0, 0x1708, &[0x1AB2_3456]).1, 0x61);
    // {0:32}, whose width is written 0.
    assert_eq!(run(0xE9C0, 0x1000, &[0x1AB2_3456]).1, 0x1AB2_3456);
    // {D2:D3}, 36 and 40, which are 4 and 8 in a register.
    assert_eq!(run(0xE9C0, 0x18A3, &[0x1AB2_3456, 0, 36, 40]).1, 0xAB);
    // BFTST D0{4:8} of 0, BFCHG, BFCLR and BFSET, whose flags are the field's before.
    assert_eq!(run(0xE8C0, 0x0108, &[0xF00F_FFFF]), (0xF00F_FFFF, 0, X | Z));
    assert_eq!(run(0xEAC0, 0x0108, &[0x1AB2_3456]), (0x1542_3456, 0, X | N));
    assert_eq!(run(0xECC0, 0x0108, &[0x1AB2_3456]), (0x1002_3456, 0, X | N));
    assert_eq!(run(0xEEC0, 0x0108, &[0x1002_3456]), (0x1FF2_3456, 0, X | Z));
    // BFINS D1,D0{4:8}, and one that goes round the end. The flags are the new field's.
    assert_eq!(run(0xEFC0, 0x1108, &[0, 0xFFFF_FF80]), (0x0800_0000, 0xFFFF_FF80, X | N));
    assert_eq!(run(0xEFC0, 0x1708, &[0xFFFF_FFFF, 0x12]), (0x2FFF_FFF1, 0x12, X));
    // BFFFO D0{8:16},D1: the first 1 is bit 19 from the left; none is the offset and the width.
    assert_eq!(run(0xEDC0, 0x1210, &[0xFF00_1000]).1, 19);
    assert_eq!(run(0xEDC0, 0x1210, &[0xFF00_00FF]), (0xFF00_00FF, 24, X | Z));
}

#[test]
fn bit_fields_in_memory() {
    let memory = [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];
    let run = |op: u16, word: u16, values: &[u32]| {
        let (machine, state) = one(&[op, word], |machine, state| {
            machine.memory[0x2000..0x2008].copy_from_slice(&memory);
            d(state, values);
        });
        let after: [u8; 8] = machine.memory[0x2000..0x2008].try_into().unwrap();
        (after, state.r[1], ccr(&state), machine.data())
    };
    // BFEXTU (A0){4:32},D1 needs five bytes.
    let (_, value, _, accesses) = run(0xE9D0, 0x1100, &[]);
    assert_eq!((value, accesses), (0x1234_5678, vec![(false, 4, 0x2000), (false, 1, 0x2004)]));
    // (A0){D2:8} with D2 = 36: four bytes on, and four bits.
    assert_eq!(run(0xE9D0, 0x1888, &[0, 0, 36]).1, 0x9A);
    // A negative offset: A0 - 1 byte + 4 bits, so the last four bits of $1FFF and the first four of $2000.
    assert_eq!(run(0xE9D0, 0x1888, &[0, 0, -4i32 as u32]).1, 0x00);
    let (machine, _) = one(&[0xEED0, 0x0888], |_, state| state.r[2] = -4i32 as u32);
    assert_eq!((machine.byte(0x1FFF), machine.byte(0x2000)), (0x0F, 0xF0));
    // BFINS D1,(A0){12:16}, from the middle of one byte to the middle of the third.
    let (after, _, flags, _) = run(0xEFD0, 0x1310, &[0, 0xFEDC]);
    assert_eq!((after, flags), ([0x01, 0x2F, 0xED, 0xC7, 0x89, 0xAB, 0xCD, 0xEF], N));
    // BFINS D1,(A0){7:10} and {15:10}, whose three bytes begin at an even address and an odd one.
    assert_eq!(run(0xEFD0, 0x11CA, &[0, 0x3FF]).0, [0x01, 0xFF, 0xC5, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    assert_eq!(run(0xEFD0, 0x13CA, &[0, 0]).0, [0x01, 0x22, 0x00, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    assert_eq!(run(0xEFD0, 0x17CA, &[0, 0]).0, [0x01, 0x23, 0x45, 0x66, 0x00, 0x2B, 0xCD, 0xEF]);
    // BFINS over five bytes, BFCLR and BFCHG of a few bits.
    assert_eq!(run(0xEFD0, 0x1100, &[0, 0xAAAA_AAAA]).0, [0x0A, 0xAA, 0xAA, 0xAA, 0xA9, 0xAB, 0xCD, 0xEF]);
    assert_eq!(run(0xECD0, 0x0284, &[]).0, [0x01, 0x03, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    assert_eq!(run(0xEAD0, 0x0208, &[]).0[1], 0xDC);
    // BFFFO (A0){D2:8}: $89 starts with a 1, at offset 32; and an empty field at -8 answers 0.
    assert_eq!(run(0xEDD0, 0x1888, &[0, 0, 32]).1, 32);
    assert_eq!(run(0xEDD0, 0x1888, &[0, 0, -8i32 as u32]).1, 0);
    // BFEXTU ($FFC,PC){0:8}: from $2000. And writing there isn't allowed.
    let (_, state) = one(&[0xE9FA, 0x1008, 0x0FFC], |machine, _| machine.memory[0x2000] = 0x5A);
    assert_eq!((state.r[1], state.pc), (0x5A, 0x1006));
    assert_eq!(one(&[0xEFFA, 0x1008, 0x0FFC], |_, _| ()).1.pc, handler(4));
}

#[test]
fn moves_of_flags_and_registers() {
    // MOVE CCR,D0: a word, with nothing from the upper byte.
    let (_, state) = one(&[0x42C0], |_, state| {
        state.sr |= X | Z;
        state.r[0] = !0;
    });
    assert_eq!(state.r[0], 0xFFFF_0014);
    assert_eq!(one(&[0x42C0], |_, state| state.set_sr(X)).1.r[0], X.into());
    // MOVE SR,D0 is the supervisor's alone.
    assert_eq!(one(&[0x40C0], |_, _| ()).1.r[0], 0x2700);
    let (machine, state) = one(&[0x40C0], |_, state| state.set_sr(X));
    assert_eq!((state.pc, state.r[0], frame(&machine, state.r[15])), (handler(8), 0, (X, 0x1000, 0x0020, 0)));
    // CLR.W and ST don't read what they're about to write.
    assert_eq!(one(&[0x4250], |_, _| ()).0.data(), [(true, 2, 0x2000)]);
    assert_eq!(one(&[0x50D0], |_, _| ()).0.data(), [(true, 1, 0x2000)]);
    // MOVEM.L A0/D0,-(A0): A0 goes out less four.
    let (machine, state) = one(&[0x48E0, 0x8080], |_, state| state.r[0] = 5);
    assert_eq!((state.r[8], machine.long(0x1FF8), machine.long(0x1FFC)), (0x1FF8, 5, 0x1FFC));
}

#[test]
fn movec() {
    // To each control register from D0 or A1, all ones, and back, with the bits each keeps.
    for (code, kept) in [(0x000, 7), (0x001, 7), (0x002, 0x3313), (0x800, !0), (0x801, !0), (0x802, !0), (0x803, !0)] {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, &[0x4E7B, code, 0x4E7A, 0x9000 | code]);
        cpu.state.r[0] = !0;
        cpu.step(&mut machine);
        cpu.step(&mut machine);
        assert_eq!((cpu.state.r[9], cpu.state.pc), (kept, 0x1008), "{code:03X}");
    }
    // The stack in use is A7, whichever it is.
    let (_, state) = one(&[0x4E7B, 0x0804], |_, state| state.r[0] = 0x7000);
    assert_eq!((state.r[15], state.interrupt_sp(), state.master_sp()), (0x7000, 0x7000, 0xA000));
    let (_, state) = one(&[0x4E7B, 0x0803], |_, state| {
        state.set_sr(S | M);
        state.r[0] = 0x7000;
    });
    assert_eq!((state.r[15], state.interrupt_sp(), state.master_sp()), (0x7000, 0x9000, 0x7000));
    // One it hasn't got, the 68040's TC, is illegal, and any is privileged.
    let (machine, state) = one(&[0x4E7A, 0x0003], |_, _| ());
    assert_eq!((state.pc, frame(&machine, state.r[15]).1), (handler(4), 0x1000));
    assert_eq!(one(&[0x4E7A, 0x0003], |_, state| state.set_sr(0)).1.pc, handler(8));
}

#[test]
fn moves_between_spaces() {
    // MOVES.L D1,(A0) in DFC's space, and MOVES.W (A0)+,A1 from SFC's, with its sign carried up.
    let (machine, _) = one(&[0x0E90, 0x1800], |_, state| {
        state.dfc = 2;
        state.r[1] = 0x1234_5678;
    });
    assert_eq!((machine.seen.last(), machine.long(0x2000)), (Some(&(true, 4, 2, 0x2000)), 0x1234_5678));
    let (machine, state) = one(&[0x0E58, 0x9000], |machine, state| {
        state.sfc = 1;
        machine.put(0x2000, &[0x8001]);
    });
    assert_eq!((state.r[9], state.r[8], machine.seen.last()), (0xFFFF_8001, 0x2002, Some(&(false, 2, 1, 0x2000))));
    // A byte leaves the rest of a data register.
    let (_, state) = one(&[0x0E10, 0x1000], |machine, state| {
        machine.memory[0x2000] = 0x42;
        state.r[1] = !0;
    });
    assert_eq!(state.r[1], 0xFFFF_FF42);
    assert_eq!(one(&[0x0E10, 0x1000], |_, state| state.set_sr(0)).1.pc, handler(8));
}

#[test]
fn what_the_chip_has_not_got() {
    // CALLM, RTM and BKPT are illegal; lines A and F have their own vectors.
    for (word, vector) in
        [(0x06D0, 4), (0x06C1, 4), (0x4848, 4), (0x4AFC, 4), (0xA123, 10), (0xF200, 11), (0xF280, 11), (0xF310, 11), (0xF080, 11)]
    {
        let (machine, state) = one(&[word, 0], |_, _| ());
        assert_eq!((state.pc, state.r[15]), (handler(vector), 0x8FF8), "{word:04X}");
        assert_eq!(frame(&machine, 0x8FF8).1, 0x1000);
        assert_eq!(machine.word(0x8FFE), u16::from(vector) * 4);
    }
}

#[test]
fn the_mmu_only_remembers() {
    // PMOVE to and from TC, SRP, CRP, TT0, TT1 and MMUSR, with the bytes each moves.
    for (word, bytes) in [(0x4000, 4), (0x4800, 8), (0x4C00, 8), (0x0800, 4), (0x0C00, 4), (0x6000, 2)] {
        let mut machine = Machine::new();
        let mut cpu = at_start(&mut machine, &[0xF010, word, 0xF029, word | 0x200, 0x0010]);
        machine.put(0x2000, &[0x1122, 0x3344, 0x5566, 0x7788]);
        cpu.step(&mut machine);
        cpu.step(&mut machine);
        assert_eq!(cpu.state.pc, 0x100A);
        let mut expected = [0; 8];
        expected[..bytes].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88][..bytes]);
        assert_eq!(machine.memory[0x2110..0x2118], expected, "{word:04X}");
    }
    // PFLUSHA, PFLUSH #5,#7,(d16,A0), PLOADR and PTESTR do nothing, over their words.
    for (words, length) in [([0xF000, 0x2400, 0], 4), ([0xF028, 0x38F5, 4], 6), ([0xF010, 0x2215, 0], 4), ([0xF010, 0x9E15, 0], 4)] {
        let (machine, state) = one(&words, |_, _| ());
        assert_eq!((state.pc, machine.data()), (0x1000 + length, vec![]), "{words:04X?}");
    }
    // In user mode they're line F, and so is a register it hasn't got.
    assert_eq!(one(&[0xF010, 0x4000], |_, state| state.set_sr(0)).1.pc, handler(11));
    assert_eq!(one(&[0xF010, 0x5000], |_, _| ()).1.pc, handler(11));
}
