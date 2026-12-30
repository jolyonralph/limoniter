use super::*;
use crate::asm::assemble;

/// 64 KB from address 0, and a bus error above.
struct Memory(Vec<u8>);

impl Bus for Memory {
    fn read(&mut self, address: u32, size: Size) -> Result<u32, BusError> {
        let at = address as usize;
        let bytes = self.0.get(at..at + size as usize).ok_or(BusError)?;
        Ok(bytes.iter().fold(0, |v, b| v << 8 | *b as u32))
    }
    fn write(&mut self, address: u32, size: Size, data: u32) -> Result<(), BusError> {
        let (at, n) = (address as usize, size as usize);
        self.0.get_mut(at..at + n).ok_or(BusError)?.copy_from_slice(&data.to_be_bytes()[4 - n..]);
        Ok(())
    }
}

/// A program at $1000, run until it stands still or `limit` instructions are done.
fn run(source: &str) -> (Dsp, Memory) {
    run_with(source, |_, _| {}, 100_000)
}
fn run_with(source: &str, prepare: impl Fn(&mut Dsp, &mut Memory), limit: usize) -> (Dsp, Memory) {
    let program = assemble(source, 0x1000).unwrap();
    let mut memory = Memory(vec![0; 0x10000]);
    memory.0[0x1000..0x1000 + program.bytes.len()].copy_from_slice(&program.bytes);
    memory.0[..4].copy_from_slice(&0x1000u32.to_be_bytes());
    let mut dsp = Dsp::new();
    dsp.reset(false);
    assert_eq!(dsp.level, Level::Boot);
    dsp.step(&mut memory);
    assert_eq!(dsp.level, Level::Boot, "it waits");
    dsp.request[1] = true;
    dsp.step(&mut memory);
    assert!(dsp.acknowledged[1]);
    dsp.request[1] = false;
    assert_eq!((dsp.pc, &memory.0[..4]), (0x1000, &[0; 4][..]), "it said it's begun");
    let end = program.symbols.get("end").map(|e| *e as u32);
    prepare(&mut dsp, &mut memory);
    for _ in 0..limit {
        if Some(dsp.pc) == end {
            break;
        }
        dsp.step(&mut memory);
    }
    dsp.drain(&mut memory);
    (dsp, memory)
}
fn word(memory: &Memory, at: usize) -> u32 {
    u32::from_be_bytes(memory.0[at..at + 4].try_into().unwrap())
}
fn value(raw: Raw) -> f64 {
    float::to_f64(raw)
}

#[test]
fn encodings_are_the_manuals() {
    let bits = |s: &str| u32::from_str_radix(&s.replace(' ', ""), 2).unwrap();
    for (source, encoding) in [
        ("do 4, r20", "1000111 0 0 00000 0000100 000000 11000"),
        ("*r1++ = a1 = dsp(*r9++)", "01111 1101 01 0000000 1001111 0001111"),
        ("if(ir0c) r2 = r3 ^ r4", "1 001100 1000 00010 00011 101100 00100"),
        ("a1 = *r5-- - *r7++", "001 101 0 0 1 01 0111111 0101110 0000111"),
        ("a1 = (*r13=a3) - *r1--", "001 110 0 0 1 01 0001110 0000011 1101000"),
        ("*r1 = a2 = *r2--", "001 100 0 0 0 10 0000000 0010110 0001000"),
        ("*r1++r15 = a3 = float16(*r2)", "01111 0010 11 0000000 0010000 0001001"),
        ("*r5++r17 = a3 = float32(*r2)", "01111 1000 11 0000000 0010000 0101011"),
        ("*r1++ = a0 = a1 - *r2-- * *r3++r17", "011 001 0 0 1 00 0011011 0010110 0001111"),
        ("a0 = -a1 + (*r2--=*r3++r17) * *r1++", "010 001 0 1 0 00 0001111 0011011 0010110"),
        ("*r2++r16 = a2 = *r14++ - a0 * *r10--", "001 000 0 0 1 10 1010110 1110111 0010010"),
        ("*r2++r17 = a3 = *r12++ * *r11--", "011 100 0 0 0 11 1011110 1100111 0010011"),
        ("a0 = -(*r2++r16=*r1) * *r8--", "010 100 0 0 1 00 1000110 0001000 0010010"),
        ("goto r1", "10000 000001 00001 0000000000000000"),
        ("if(pl) goto r1+0x0800", "10000 000010 00001 0000100000000000"),
        ("if(r1-->=0) goto r2 - 0x00ab", "000011 00001 00010 1111111101010101"),
        ("*r1++ = a0 = ic(*r2++)", "01111 0000 00 0000000 0010111 0001111"),
        ("*r4-- = a1 = ieee(*r9++)", "01111 1100 01 0000000 1001111 0100110"),
        ("a0 = ifaeq(*r7)", "01111 0110 00 0000000 0111000 0000111"),
        ("*r13 = a1 = ifagt(*r9++r18)", "01111 0111 01 0000000 1001100 1101000"),
        ("*r11-- = a2 = ifalt(*r7--)", "01111 0101 10 0000000 0111110 1011110"),
        ("if(vs) r5 = (short) r5 + 1", "0 001100 0000 00101 00101 000111 10111"),
        ("*r3 = a0 = int16(a0)", "01111 0011 00 0000000 0000000 0011000"),
        ("*r12++ = a2 = int32(*r1++)", "01111 1001 10 0000000 0001111 1100111"),
        ("ireturn", "10000 000001 11110 0000000000000000"),
        ("r10 = (ushort) *0xaa", "000111 0 0 010 01010 0000000010101010"),
        ("ior8 = (short) *r2", "1 001111 0 011 01000 00010 0 00000 00000"),
        ("nop", "10000 000000 00000 0000000000000000"),
        ("a1 = oc(a1)", "01111 0001 01 0000000 0000001 0000111"),
        ("r15 = (long) r15 | 0x55", "1 001101 1010 10001 0000000001010101"),
        ("return (r18)", "10000 000001 10100 0000000000000000"),
        ("if(cs) r5 = r6 <<< 1", "1 001100 1011 00101 00110 001001 00110"),
        ("if(cs) r5 = r6 >>> 1", "1 001100 1001 00101 00110 001001 00110"),
        ("*r12++r16 = a3 = round(*r1--)", "01111 0100 11 0000000 0001110 1100010"),
        ("a3 = seed(*r9++)", "01111 1110 11 0000000 1001111 0000111"),
        ("r2 = (short) 0x0800", "000101 00010 00000 0000100000000000"),
        ("r2 = (ushort24) 0x080000", "110 00001000 00010 0000000000000000"),
        ("if(ane) r3 = (short) r2 << 1", "0 001100 0001 00011 00010 010100 10111"),
        ("r2 = (long) r1 <<| 0x0800", "100100 00010 00001 0000100000000000"),
        ("r2 = (long) r2 >> 30", "1 001101 1100 00010 0000000000011110"),
        ("r4 = (long) r2 $>> r13", "1 001100 1101 00100 00010 000001 01101"),
        ("*r1++ = (hbyte) r3", "1 001110 1 100 00011 00001 0 00000 10111"),
        ("if(mi) r10 = -r5", "1 001100 0100 01010 00000 000011 00101"),
        ("r1 - 15", "1 001101 0111 00001 0000000000001111"),
    ] {
        let program = assemble(source, 0).unwrap_or_else(|e| panic!("{source}: {e}"));
        let word = u32::from_be_bytes(program.bytes[..4].try_into().unwrap());
        assert_eq!(word, bits(encoding), "{source}: {word:032b}");
    }
}

#[test]
fn numbers() {
    // The manual's own: one, minus one, two, and the limits.
    for (number, word) in [(1.0, 0x80), (-1.0, 0x8000_007F), (2.0, 0x81), (-2.0, 0x8000_0080), (0.5, 0x7F), (1.5, 0x4000_0080), (-1.5, 0xC000_0080)] {
        assert_eq!(float::from_f64(number), word, "{number}");
        assert_eq!(value(float::widen(word)), number);
    }
    let mut seed = 1u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..200_000 {
        let r = random();
        let pick = |shift: u32| float::widen(((r >> shift) as u32 & 0xFFFF_FF00) | (108 + (r >> (shift + 3) & 31) as u32));
        let (a, x, y) = (pick(0) | random() & 0xFF00, pick(9), pick(20));
        let (answer, flags) = float::multiply_add(a, r & 1 != 0, float::narrow(x), float::narrow(y), r & 2 != 0);
        let s = if r & 1 != 0 { -value(a) } else { value(a) };
        let p = value(x) * value(y) * if r & 2 != 0 { -1.0 } else { 1.0 };
        let error = (value(answer) - (s + p)).abs();
        assert!(error <= s.abs().max(p.abs()) * 2f64.powi(-29), "{s} + {p} = {}", value(answer));
        assert_eq!(flags & float::N != 0, value(answer) < 0.0);
        // By way of IEEE's and back.
        let ieee = (float::to_ieee(x) >> 8) as u32;
        assert_eq!(f32::from_bits(ieee) as f64, value(x));
        assert_eq!(float::narrow(float::from_ieee(ieee).0), float::narrow(x));
        // Integers, each way there is of making them.
        let small = value(x) * 1000.0;
        let raw = float::widen(float::from_f64(small));
        let small = value(raw);
        assert_eq!(float::to_int32(raw, 0) as u32 >> 8, ((small + 0.5).floor() as i32 as u32) & 0xFF_FFFF);
        assert_eq!(float::to_int32(raw, 1) as u32 >> 8, (small.floor() as i32 as u32) & 0xFF_FFFF);
        assert_eq!(float::to_int32(raw, 3) as u32 >> 8, (small.trunc() as i32 as u32) & 0xFF_FFFF);
        assert_eq!(value(float::from_integer(r as i32).0), r as i32 as f64);
    }
    let (most, flags) = float::multiply_add(0, false, 0x7FFF_FFFF, 0x7FFF_FFFF, false);
    assert_eq!((most, flags), (0x7F_FFFF_FFFF, float::V));
    let (none, flags) = float::multiply_add(0, false, 0x01, 0x01, false);
    assert_eq!((none, flags), (0, float::U | float::Z));
    assert_eq!(float::to_int16(float::widen(float::from_f64(1e6)), 0) >> 24, 0x7FFF);
    assert_eq!(float::to_int16(float::widen(float::from_f64(-1e6)), 0) >> 24, 0x8000);
    // A guess, then Newton: closer each time.
    for number in [3.0, 0.7, 1e5, -12.5] {
        let guess = value(float::seed(float::widen(float::from_f64(number))).0);
        assert!((guess * number - 1.0).abs() < 0.13, "{number}: {guess}");
    }
}

#[test]
fn companded_sound() {
    for a_law in [false, true] {
        let mut last = f64::MIN;
        for i in 0..256 {
            // In order from the most negative.
            let size = if i < 128 { 127 - i } else { i - 128 } as u8;
            let byte = (size | if i < 128 { 0 } else { 0x80 }) ^ if a_law { 0x55 } else { 0x7F };
            let (raw, _) = float::from_law(byte, a_law);
            assert!(value(raw) > last || i == 128 && value(raw) == last, "{i}");
            last = value(raw);
            if value(raw) != 0.0 {
                assert_eq!((float::to_law(raw, a_law) >> 32) as u8, byte, "{}", value(raw));
            }
        }
        assert_eq!(last, if a_law { 4032.0 } else { 4015.5 });
    }
}

#[test]
fn whole_number_arithmetic() {
    let (dsp, _) = run("
        r1 = (ushort24) 0x123456
        r2 = r1; r2 = r2 << 8
        r3 = 5; r4 = 7
        r3 - r4
        if(cs) r5 = r3 + r4          // 12
        r3 - r4
        if(ge) r6 = r3 + 1           // no
        r7 = -1
        r7 = (short) r7 + 1
        if(eq) r8 = r0 + 1           // which changes the flags
        r7 = -1; r7 = (short) r7 + 1
        if(cs) r9 = r0 + 1
        r10 = (short) 0x7FFF
        r10 = (short) r10 + 1
        if(vs) r11 = r0 + 1
        r12 = 0; r12 = r12 # 1       // nonsense, but a sum from the top down
        r13 = (short) 0x4000
        r13 = r13 # r13
        r14 = 0x100; r14 = 0x30 - r14
        end: nop");
    assert_eq!(dsp.r[1..15], [0x123456, 0x12345600, 5, 7, 12, 0, 0, 1, 1, 0xFFFF_8000, 1, 1, 0x2000, 0xFFFF_FF30]);
}

#[test]
fn memory_in_every_size() {
    let (dsp, memory) = run("
        r1 = 0x2000
        r2 = (ushort24) 0x8586; r2 = r2 <<| 0x1234
        *r1++ = r2
        *r1++ = (short) r2
        *r1++ = (byte) r2
        *r1 = (hbyte) r2
        r1 = 0x2000
        r3 = (char) *r1++
        r4 = *r1--
        nop
        r15 = -4
        r1 = 0x2006
        r5 = (char) *r1++r15
        r6 = (hbyte) *r1
        r7 = (ushort) *r1++
        r8 = (short) *r1
        *0xE000 = r2
        r9 = (ushort) *0xE002
        r10 = (ushort24) 0xE001; r10 = r10 <<| 0x5003
        r11 = (byte) *r10
        end: nop");
    assert_eq!(memory.0[0x2000..0x2008], [0x12, 0x34, 0x85, 0x86, 0x85, 0x86, 0x86, 0x85]);
    assert_eq!(dsp.r[3], 0x12);
    assert_eq!(dsp.r[5], 0xFFFF_FF86);
    assert_eq!(dsp.r[6], 0x8500);
    assert_eq!(dsp.r[7], 0x8586);
    assert_eq!(dsp.r[8], 0xFFFF_8586);
    assert_eq!((dsp.r[9], dsp.r[11]), (0x8586, 0x34));
}

#[test]
fn branches_and_loops() {
    let (dsp, _) = run("
        r1 = 3; r2 = 0; r3 = 0; r4 = 0; r5 = 0
        a: r2 = r2 + 1
        if(r1-- >= 0) goto a
        r3 = r3 + 1                  // done each time
        do 1, 9
        r4 = r4 + 1
        r5 = r5 + 2
        r6 = 4
        do 0, r6
        r7 = r7 + 1
        pccall sub (r18)
        r8 = 1                       // before it
        r9 = r9 + 1                  // where it comes back to
        pcgoto end
        nop
        r10 = 1
        sub: return (r18)
        r11 = r8 + 1
        end: nop");
    assert_eq!(dsp.r[1..12], [-2i32 as u32, 5, 5, 10, 20, 4, 5, 1, 1, 0, 2]);
}

/// The pipeline: an accumulator is as it was three instructions ago to the multiplier, and at once to the adder.
#[test]
fn accumulators_reach_the_multiplier_late() {
    let (dsp, memory) = run("
        r1 = two; r2 = 0x2000; r3 = 0x2000
        a0 = *r1
        nop; nop; nop
        a0 = a0 + a0                 // 4
        a1 = a0 * *r1                // still 2, so 4
        a2 = a0 * *r1                // still 2, so 4
        a3 = a0 * *r1                // 8
        *r2 = a3 = a3 + a0           // 12
        r4 = *r3
        nop; nop
        r5 = *r3                     // the fourth sees it
        pcgoto end
        nop
        two: .float 2
        end: nop");
    assert_eq!([1, 2, 3].map(|n| value(dsp.a(n))), [4.0, 4.0, 12.0]);
    assert_eq!((dsp.r[4], dsp.r[5]), (0, float::from_f64(12.0)));
    assert_eq!(word(&memory, 0x2000), float::from_f64(12.0));
}

#[test]
fn a_filter_and_its_time() {
    let (dsp, memory) = run("
        r1 = samples; r2 = taps
        r3 = (ushort24) 0xE000; r3 = r3 <<| 0x5003
        r4 = r3 + 64
        do 1, 15
        a0 = (*r3++=*r1++) * a0
        a0 = (*r4++=*r2++) * a0
        r3 = r3 - 64; r4 = r4 - 64
        a0 = a0 - a0
        nop; nop; nop
        go: do 0, 15
        a0 = a0 + *r3++ * *r4++
        r5 = 0x2000
        *r5 = a0 = int32(a0)
        end: nop
        samples: .float 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16
        taps: .float 1,1,1,1,1,1,1,1,2,2,2,2,2,2,2,2.5");
    assert_eq!(value(float::from_integer(word(&memory, 0x2000) as i32).0), 36.0 + 200.0 + 8.0);
    assert!(!dsp.stopped());
}

#[test]
fn conditions_of_the_float_unit_come_late() {
    let (dsp, _) = run("
        r1 = numbers
        a0 = *r1++                   // -1
        a0 = *r1++                   // 1
        nop
        nop
        if(alt) r2 = r0 + 1          // the first's
        if(alt) r3 = r0 + 1          // the second's
        a1 = -a0
        a1 = ifalt(*r1)              // at once
        a2 = ifagt(*r1)
        end: nop
        numbers: .float -1, 1, 5");
    assert_eq!((dsp.r[2], dsp.r[3]), (1, 0));
    assert_eq!((value(dsp.a(1)), value(dsp.a(2))), (5.0, 0.0));
}

#[test]
fn interrupts_come_and_go() {
    let source = "
        r22 = vectors
        r1 = 0x0301; r1 = 0x0300     // 8 and 9
        emr = r1
        r2 = 99
        *0x414 = r2
        r2 = 3
        *0x410 = (byte) r2
        main: r3 = r3 + 1
        a0 = a0 + a1
        pcgoto main
        nop
        .align 8
        vectors: .space 64
        pcgoto external; r4 = r4 + 1
        pcgoto timed; r5 = r5 + 1
        external: ireturn
        timed: a0 = a0 - a0
        r3 - 0
        ireturn";
    let (dsp, _) = run_with(source, |dsp, _| dsp.a[1] = float::widen(0x80), 4000);
    // Four clocks each, and the timer counts every other one: 100 of them is fifty instructions.
    assert!((80..86).contains(&dsp.r[5]), "{}", dsp.r[5]);
    assert_eq!(dsp.r[4], 0);
    assert!((value(dsp.a(0)) - dsp.r[3] as f64).abs() <= 1.0, "nothing's lost: {} of {}", value(dsp.a(0)), dsp.r[3]);
    let (dsp, _) = run_with(source, |dsp, _| dsp.request[0] = true, 200);
    assert!(dsp.acknowledged[0]);
}

#[test]
fn errors() {
    let vectors = "
        r22 = vectors
        r1 = 0x10; emr = r1
        pcgoto on; nop
        .align 8
        vectors: nop; nop; pcgoto end; r5 = 1; pcgoto end; r5 = 2; nop; nop; pcgoto end; r5 = 4
        on: r2 = (ushort24) 0x400002; r3 = (ushort24) 0x20000\n";
    let after = |what: &str| run(&format!("{vectors}{what}\nnop; nop; nop; nop; nop; end: nop")).0;
    let dsp = after("r4 = *r3");
    assert_eq!((dsp.r[5], dsp.level), (1, Level::Error(true)));
    assert_eq!(after(".word 0").r[5], 2);
    assert_eq!(after("r2 = 0x2002; r4 = *r2").r[5], 4);
    assert_eq!(after("r2 = 0x2002; r4 = (short) *r2").r[5], 0);
}

#[test]
fn what_the_assembler_wont_have() {
    for source in ["r1 = r2 & 5", "a0 = dsp(a1)", "goto", "r1 = nowhere", "*r15 = a0 = a1", "r25 = 1", "x: x: nop", "if(maybe) goto r1", "r1 = 0x12345", "r1 = 0x8000", "r1 = r1 | 0xC000", "a0 = a1 +"] {
        assert!(assemble(source, 0).is_err(), "{source}");
    }
    assert!(assemble("nop\n/* two\nlines */ r1 = $", 0).unwrap_err().starts_with("line 3"));
}

/// Two frames of memory go out one after the other for ever, by themselves; and what comes in is stored.
#[test]
fn a_serial_port_kept_going_by_dma() {
    let source = "
        r22 = vectors
        r1 = (ushort24) 0x4000
        emr = r1
        r1 = (ushort24) 0x20C00; *0x40C = r1        // 32 bits out, the high end first
        r1 = first; *0x424 = r1
        r1 = 4; *0x42C = r1
        r1 = 3; *0x430 = r1
        nop
        r1 = 7; *0x430 = r1
        r1 = second; *0x424 = r1
        r1 = into; *0x420 = r1
        r1 = 4; *0x428 = r1
        r1 = 0x30; *0x430 = r1
        wait: waiti
        nop
        pcgoto wait
        nop
        first: .word 0x11111111, 0x22222222
        second: .word 0x33333333, 0x80000001
        into: .word 0, 0, 0
        .align 8
        vectors: .space 112
        pcgoto ended; r5 = r5 + 1
        ended: ireturn";
    let program = assemble(source, 0x1000).unwrap();
    let (mut dsp, mut memory) = run_with(source, |_, _| {}, 200);
    let mut words = Vec::new();
    for n in 0..6 {
        words.push(dsp.sent().unwrap());
        dsp.received(0x8000_0000 + n);
        for _ in 0..20 {
            dsp.step(&mut memory);
        }
    }
    assert_eq!(words, [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x8000_0001, 0x3333_3333, 0x8000_0001]);
    assert_eq!(dsp.r[5], 3, "an interrupt as the last of each is taken from the memory");
    // The low end's first when it comes in, two words of it, and then no more.
    let into = program.symbols["into"] as usize;
    assert_eq!([0, 4, 8].map(|n| word(&memory, into + n)), [1, 0x8000_0001, 0]);
    assert!(dsp.condition(33) && dsp.serial_clock().is_none());
}

/// Whatever's taken apart goes together again as it was.
#[test]
fn every_word_that_can_be_written_is_the_same_again() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut known = [0u32; 64];
    let mut tried = [0u32; 64];
    for _ in 0..400_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let word = (seed >> 16) as u32;
        tried[word as usize >> 26] += 1;
        if let Some(text) = disasm::decode(word, 0x5003_F220) {
            assert_eq!(asm::word(&text, 0x5003_F220), Some(word), "{text}");
            known[word as usize >> 26] += 1;
        }
    }
    // Most of what multiplies is an instruction whatever's in it, but for pointers there aren't.
    for code in [0x08, 0x18, 0x1C, 0x30, 0x24] {
        assert!(known[code] * 8 > tried[code], "{code:X}: {} of {}", known[code], tried[code]);
    }
}

fn listing(source: &str) -> asm::Listing {
    asm::assemble_files(std::path::Path::new("dir/main.dsp"), source, 0x1000, &|path| {
        // As paths, not text: Windows joins them with its own stroke.
        if path == std::path::Path::new("dir/more.dsp") {
            Ok(b"X = 5\n r1 = none\n".to_vec())
        } else if path == std::path::Path::new("dir/data.bin") {
            Ok(vec![1, 2, 3, 4])
        } else {
            Err("it isn't there".into())
        }
    })
}
fn said(faults: &[asm::Fault]) -> Vec<(usize, usize)> {
    faults.iter().map(|f| (f.file, f.line)).collect()
}

#[test]
fn every_mistake_is_found_in_its_own_file() {
    let made = listing("start: r1 = lost\n nop\nstart: nop\n .include \"more.dsp\"\n .include \"gone.dsp\"\n r2 = X ; r3 = (long\nend: .incbin \"data.bin\"\n");
    assert_eq!(said(&made.problems), [(0, 0), (0, 2), (0, 4), (0, 5), (1, 1)], "{:?}", made.problems);
    // What's wrong still takes its room, so the labels are where they should be.
    assert_eq!(made.symbols["end"], 0x1000 + 6 * 4);
    assert_eq!(made.bytes[24..], [1, 2, 3, 4]);
    assert_eq!(made.files.len(), 2);
}

#[test]
fn a_program_says_where_it_runs() {
    let made = listing("X = 4\n .org 0x5003F220\nfirst: nop\n .org 0x5003F230\nsecond: .word first\n");
    assert!(made.problems.is_empty(), "{:?}", made.problems);
    assert_eq!((made.origin, made.bytes.len(), made.symbols["second"]), (0x5003_F220, 20, 0x5003_F230));
    assert_eq!(made.bytes[16..], [0x50, 0x03, 0xF2, 0x20]);
    assert_eq!(made.definitions.iter().map(|p| (&p.name[..], p.line)).collect::<Vec<_>>(), [("X", 0), ("first", 2), ("second", 4)]);
    assert_eq!(made.uses.iter().map(|p| (&p.name[..], p.line)).collect::<Vec<_>>(), [("first", 4)]);
    assert_eq!(said(&listing(" nop\n .org 0\n").problems), [(0, 1)]);
}

/// The manual's own examples of what isn't allowed, and near ones that are.
#[test]
fn orders_that_arent_allowed() {
    for (source, line) in [
        ("*r1++ = a2 = a2 + a3 * a1\n r1 = r1 + 12", 1),
        ("*r1-- = a2 = a2 + a3 * a1\n a2 = a2 + *r1 * a1", 1),
        ("a2 = a2 + *r2 * a3\n *r4 = r5", 1),
        ("a0 = ic(*r1)\n *r4 = r5", 1),
        ("r3 = *r2\n r4 = r3 + r7", 1),
        ("r4 = *r7++\n if(eq) r1 = r2", 1),
        ("r3 = *r2\n if(r3-- >= 0) goto r1\n nop", 1),
        // Where a jump goes, after what follows it; and a loop's end and beginning.
        ("there: r4 = r3\n pcgoto there\n r3 = *r1", 0),
        ("do 1, 5\n r4 = r3\n r3 = *r1", 1),
    ] {
        assert_eq!(said(&listing(source).problems), [(0, line)], "{source}");
    }
    for source in [
        "*r1++ = a2 = a2 + a3 * a1\n *r1++ = a2 = a2 + a3 * a1",
        "*r1 = a2 = a2 + a3 * a1\n r1 = r1 + 12",
        "a2 = a2 + a3 * *r2\n *r4 = r5",
        "r3 = *r2\n nop\n r4 = r3 + r7",
        "r3 = *r2\n *r3 = a0 = a1",
        // What's above isn't always before.
        "goto r1\n nop\n r4 = r3 + 1",
        "r1 = *r2++\n r3 = *r2++",
    ] {
        assert_eq!(listing(source).problems, [], "{source}");
    }
}

#[test]
fn late_answers_are_warned_of() {
    for (source, warned) in [
        ("a0 = a0 + *r1 * *r2\n a1 = a0 * a0", true),
        ("a0 = a0 + *r1 * *r2\n nop\n a1 = a0 * a0", true),
        ("a0 = a0 + *r1 * *r2\n nop\n nop\n a1 = a0 * a0", false),
        ("a0 = a0 + *r1 * *r2\n a1 = a0 + a2 * a3", false),
        ("*r3 = a0 = a0 + a1 * a2\n nop\n nop\n r1 = *r3", true),
        ("*r3 = a0 = a0 + a1 * a2\n nop\n nop\n nop\n r1 = *r3", false),
        ("*r3 = a0 = a0 + a1 * a2\n r3 = r3 + 4\n r1 = *r3", false),
        ("a0 = a0 + a1 * a2\n nop\n nop\n if(agt) goto r1\n nop", true),
        ("a0 = a0 + a1 * a2\n nop\n nop\n nop\n if(agt) goto r1\n nop", false),
        ("*r3 = a0 = int32(a0)\n nop\n nop\n if(agt) goto r1\n nop", false),
        (".late\n a0 = a0 + *r1 * *r2\n a1 = a0 * a0\n .late off", false),
        (".late\n nop\n .late off\n a0 = a0 + *r1 * *r2\n a1 = a0 * a0", true),
    ] {
        let made = listing(source);
        assert_eq!(made.problems, [], "{source}");
        assert_eq!(!made.warnings.is_empty(), warned, "{source}: {:?}", made.warnings);
    }
}

/// The warnings are true: what's read early is what was there before, in the emulator, and when it says to it's the new.
#[test]
fn the_warnings_are_what_happens() {
    for nops in 0..6 {
        let source = format!(
            "r1 = numbers; r2 = r1 + 4; r3 = r1 + 8; r4 = r1 + 12\n a0 = *r1\n nop\n nop\n nop\n a0 = *r2\n{} *r4 = a1 = a0 * a0\n nop\n nop\n nop\n nop\nend: nop\nnumbers: .float 1.0, 3.0, 0.0, 0.0\n",
            " nop\n".repeat(nops)
        );
        let warned = !listing(&source).warnings.is_empty();
        let (dsp, _) = run(&source);
        assert_eq!(value(dsp.a[1]), if warned { 1.0 } else { 9.0 }, "{nops}");
    }
}
