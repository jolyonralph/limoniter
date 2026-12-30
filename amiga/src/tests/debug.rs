use super::*;
use crate::accelerator::Accelerator;
use crate::chip::Set;
use crate::{aa, aaa, machine};

/// A ROM that starts at $F80100, puts the overlay away and then does what it's given.
fn rom(program: &[u16]) -> Vec<u8> {
    let mut rom = vec![0u8; 0x8_0000];
    rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
    let start: [u16; 8] = [0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001];
    for (n, word) in start.iter().chain(program).enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    rom
}

/// One of each, with the later ones' accelerators too.
fn all(program: &[u16]) -> Vec<(&'static str, Box<dyn Debugged>)> {
    let old = |accelerator| machine::Machine::new(&machine::Setup { chips: Set::Ocs, ntsc: false, chip: 512, slow: 0, fast: 0, rom: rom(program), accelerator }).unwrap();
    let aa = |accelerator| aa::machine::Machine::new(&aa::machine::Setup { ntsc: false, rom: rom(program), fast: 0, accelerator, chip: 2, kind: aa::machine::Kind::A1200 }).unwrap();
    let new = |accelerator| aaa::machine::Machine::new(&aaa::machine::Setup { ntsc: false, rom: rom(program), extension: Vec::new(), fast: 4, accelerator, dsp: false }).unwrap();
    vec![
        ("68000", Box::new(old(None))),
        ("68060 card", Box::new(old(Some(Accelerator::m68060(50))))),
        ("A1200", Box::new(aa(None))),
        ("A1200 68040", Box::new(aa(Some(Accelerator::m68040(40))))),
        ("AAA", Box::new(new(None))),
        ("AAA 68040", Box::new(new(Some(Accelerator::m68040(33))))),
    ]
}

/// Steps to an address, with what was read and written on the way.
fn to(machine: &mut dyn Debugged, address: u32) -> Vec<(bool, u32, u32, u32)> {
    let mut seen = Vec::new();
    for _ in 0..1000 {
        if machine.registers()[PC] == address {
            return seen;
        }
        machine.one(Some(&mut |write, address, size, value| seen.push((write, address, size, value))));
    }
    panic!("it's at {:X}", machine.registers()[PC]);
}

#[test]
fn an_instruction_at_a_time_with_what_it_reads_and_writes() {
    // move.w #$1234,$2000; move.l $2000,d1; move.b d1,$2005; bra.s *
    let program = [0x33FC, 0x1234, 0, 0x2000, 0x2239, 0, 0x2000, 0x13C1, 0, 0x2005, 0x60FE];
    for (name, mut machine) in all(&program) {
        let machine = machine.as_mut();
        to(machine, 0xF8_0110);
        assert!(machine.change(0x2003, 0x56) && !machine.change(0xF8_0000, 1), "{name}");
        let touched: Vec<_> = to(machine, 0xF8_0124).into_iter().flat_map(|(write, at, size, value)| (0..size).map(move |n| (write, at + n, value.to_be_bytes()[(4 - size + n) as usize]))).collect();
        let want = [(true, 0x2000, 0x12), (true, 0x2001, 0x34), (false, 0x2000, 0x12), (false, 0x2001, 0x34), (false, 0x2002, 0), (false, 0x2003, 0x56), (true, 0x2005, 0x56)];
        assert_eq!(touched, want, "{name}");
        assert_eq!((machine.registers()[1], machine.look(0x2005), machine.look(0x00A0_0000)), (0x1234_0056, Some(0x56), None), "{name}");
        machine.set_register(1, 7);
        machine.set_register(PC, 0xF8_011E);
        to(machine, 0xF8_0124);
        assert_eq!(machine.look(0x2005), Some(7), "{name}");
    }
}

#[test]
fn an_exception_says_which() {
    // illegal, with its vector at the bra.s after it.
    let program = [0x23FC, 0x00F8, 0x011C, 0, 0x0010, 0x4AFC, 0x60FE];
    for (name, mut machine) in all(&program) {
        let machine = machine.as_mut();
        to(machine, 0xF8_011A);
        assert_eq!(machine.one(None), 4, "{name}");
        assert_eq!(machine.registers()[PC], 0xF8_011C, "{name}");
        assert_eq!(machine.one(None), 0, "{name}");
    }
}

#[test]
fn the_chips_registers_are_as_they_are_now() {
    // move.w #$8380,$DFF096; move.w #$0100,$DFF096; move.w #$0ABC,$DFF180; bra.s *
    let program = [0x33FC, 0x8380, 0x00DF, 0xF096, 0x33FC, 0x0100, 0x00DF, 0xF096, 0x33FC, 0x0ABC, 0x00DF, 0xF180, 0x60FE];
    for (name, mut machine) in all(&program) {
        let machine = machine.as_mut();
        to(machine, 0xF8_0128);
        machine.one(None);
        assert_eq!([0x096, 0x180].map(|offset| machine.chip_register(offset)), [Some(0x0280), Some(0x0ABC)], "{name}");
    }
}

#[test]
fn what_only_the_cache_has_is_seen() {
    // Copyback for all and the caches on, then a write to its own memory at $7F00000.
    let program = [
        0x203C, 0x07FF, 0xC020, 0x4E7B, 0x0006, // move.l #$07FFC020,d0; movec d0,dtt0
        0x203C, 0x8000, 0x8000, 0x4E7B, 0x0002, // move.l #$80008000,d0; movec d0,cacr
        0x2039, 0x07F0, 0x0000, // move.l $7F00000,d0
        0x23FC, 0x1234, 0x5678, 0x07F0, 0x0000, // move.l #$12345678,$7F00000
        0x60FE,
    ];
    let setup = aaa::machine::Setup { ntsc: false, rom: rom(&program), extension: Vec::new(), fast: 4, accelerator: Some(Accelerator::m68040(33)), dsp: false };
    let mut machine = aaa::machine::Machine::new(&setup).unwrap();
    to(&mut machine, 0xF8_0134);
    assert_eq!(machine.hardware.peek(0x07F0_0000), 0);
    assert_eq!([0, 3].map(|n| machine.look(0x07F0_0000 + n)), [Some(0x12), Some(0x78)]);
    machine.change(0x07F0_0003, 0x99);
    machine.set_register(PC, 0xF8_0124);
    machine.one(None);
    assert_eq!(machine.registers()[0], 0x1234_5699);
}

#[test]
fn a_frame_of_them_is_a_frame() {
    // addq.l #1,d0; bra.s back
    for (name, mut machine) in all(&[0x5280, 0x60FC]) {
        for _ in 0..3 {
            let mut mark = machine.mark();
            while !machine.ended(&mut mark) {
                machine.one(None);
            }
        }
        let before = machine.registers()[0];
        let mut mark = machine.mark();
        while !machine.ended(&mut mark) {
            machine.one(None);
        }
        let counted = machine.registers()[0] - before;
        assert!(counted > 5_000, "{name}: {counted}");
    }
}

/// The chips say what they're doing: a copper that waits is where its WAIT is.
#[test]
fn where_the_copper_is() {
    // move.l #$1000,COP1LC; move.w #$8280,DMACON; bra.s *
    let program = [0x23FC, 0, 0x1000, 0x00DF, 0xF080, 0x33FC, 0x8280, 0x00DF, 0xF096, 0x60FE];
    // MOVE COLOR00, a WAIT for line 200, and the end.
    let list = [0x01, 0x80, 0x0F, 0x00, 0xC8, 0x01, 0xFF, 0xFE, 0xFF, 0xFF, 0xFF, 0xFE];
    for (name, mut machine) in all(&program) {
        let machine = machine.as_mut();
        to(machine, 0xF8_0110);
        (0x1000..).zip(list).for_each(|(at, byte)| assert!(machine.change(at, byte)));
        let mut waits = Vec::new();
        for frame in 0..3 {
            let mut mark = machine.mark();
            while !machine.ended(&mut mark) {
                machine.one(None);
                let now = machine.chips();
                if frame == 2 && now.copper.doing == Doing::Waiting && waits.last().is_none_or(|(at, _)| *at != now.copper.at) {
                    waits.push((now.copper.at, now.beam.0));
                }
            }
        }
        let place = waits.iter().position(|(at, _)| *at == 0x1004).unwrap_or_else(|| panic!("{name}: {waits:X?}"));
        assert!(waits[place].1 <= 1, "{name}: {waits:X?}");
        assert!(waits[place + 1..].iter().any(|(at, line)| *at == 0x1008 && (200..=201).contains(line)), "{name}: {waits:X?}");
        assert_eq!((machine.chips().lists[0], machine.chips().shown), (0x1000, 0), "{name}");
    }
}

/// The signal processor stops at a place and does so many instructions from there, whatever the machine's about.
#[test]
fn the_dsp_is_stopped_and_stepped() {
    let new = |program: &[u16]| aaa::machine::Machine::new(&aaa::machine::Setup { ntsc: false, rom: rom(program), extension: Vec::new(), fast: 4, accelerator: None, dsp: true }).unwrap();
    let source = "        r1 = (short)1\nagain:  r1 = r1 + 1\n        r2 = r1 + 2\n        goto again\n        nop\n";
    let program = limoniter_dsp3210::asm::assemble(source, 0x1000).unwrap();
    // move.b #$91,$DD0080; bra.s *
    let mut machine = new(&[0x13FC, 0x0091, 0x00DD, 0x0080, 0x60FE]);
    to(&mut machine, 0xF8_0110);
    // Where it's to start is the first longword.
    (0..).zip([0, 0, 0x10, 0]).chain((0x1000..).zip(program.bytes)).for_each(|(at, byte)| assert!(machine.change(at, byte)));
    machine.dsp().unwrap().stops = Some(Box::new(aaa::dsp::Stops { at: vec![0x1008], ..Default::default() }));
    let mut stops = |steps: Option<u32>| {
        machine.dsp().unwrap().stops.as_mut().unwrap().go(steps);
        for _ in 0..10_000 {
            machine.one(None);
            let card = machine.dsp().unwrap();
            if card.stops.as_ref().unwrap().stopped {
                return (card.dsp.pc, card.dsp.r[1], card.dsp.r[2]);
            }
        }
        panic!("it goes on");
    };
    assert_eq!(stops(None), (0x1008, 2, 0));
    assert_eq!(stops(Some(1)), (0x100C, 2, 4));
    assert_eq!(stops(Some(3)), (0x1008, 3, 4), "round, by the nop after the goto");
    assert_eq!(stops(None), (0x1008, 4, 5));
}

/// What being looked at costs, with the registers read before each instruction: run it with --ignored --nocapture.
#[test]
#[ignore = "a measurement"]
fn what_an_instruction_at_a_time_costs() {
    // again: move.l d0,(a0)+; add.l d1,d0; subq.w #1,d2; bne again; lea $2000,a0; bra again
    let program = [0x20C0, 0xD081, 0x5342, 0x66F8, 0x41F9, 0, 0x2000, 0x343C, 1000, 0x60EC];
    for (name, mut machine) in all(&program) {
        let machine = machine.as_mut();
        let mut run = |look: bool| {
            let began = std::time::Instant::now();
            let mut sum = 0u32;
            for _ in 0..50 {
                let mut mark = machine.mark();
                while !machine.ended(&mut mark) {
                    if look {
                        sum = sum.wrapping_add(machine.registers()[PC]);
                    }
                    machine.one(None);
                }
            }
            std::hint::black_box(sum);
            began.elapsed().as_secs_f64() * 20.0
        };
        run(false);
        println!("{name}: {:.2} ms a frame an instruction at a time, {:.2} with the registers", run(false), run(true));
    }
}
