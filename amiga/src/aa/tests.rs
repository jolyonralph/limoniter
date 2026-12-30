//! AA's display, held to what the books say.

use super::board::{Access, Board};
use crate::reg::*;
use limoniter_m68030::{Bus as _, Width};

/// The colour clocks a display takes before its first pixel's in the window, and that pixel ($81), super-high.
const LEFT: usize = 0x81 * 4;
const TOP: usize = 0x2C;

/// A board with registers written and a frame of it drawn.
fn shown(memory: &[(u32, &[u16])], registers: &[(u16, u16)]) -> Board {
    let mut board = Board::new(false);
    for (at, words) in memory {
        for (i, word) in words.iter().enumerate() {
            board.put_word(at + i as u32 * 2, *word);
        }
    }
    for &(rga, data) in registers {
        while board.clock(Some(Access::WriteRegister(rga, data))).0.is_none() {}
    }
    // The pointers aren't put back by a copper here, so only the frame begun counts.
    while board.alice.beam().0 < 0x40 {
        board.clock(None);
    }
    board
}

/// A PAL screen's usual window, with so many planes from $10000, $1000 apart.
fn screen(con0: u16, fmode: u16, fetch: [u16; 2], planes: u16) -> Vec<(u16, u16)> {
    let mut all = vec![(DIWSTRT, 0x2C81), (DIWSTOP, 0x2CC1), (DDFSTRT, fetch[0]), (DDFSTOP, fetch[1]), (BPLCON0, con0), (FMODE, fmode), (DMACON, 0x8300)];
    for n in 0..planes {
        all.extend([(BPLPT + n * 4, 1), (BPLPT + n * 4 + 2, n * 0x1000)]);
    }
    all
}

/// Colour `n` of the palette, by its two halves.
fn colour(n: u16, rgb: u32) -> [(u16, u16); 4] {
    let half = |v: u32| (v >> 8 & 0xF00 | v >> 4 & 0xF0 | v & 0xF) as u16;
    let bank = n >> 5 << 13 | 0xC00;
    [(BPLCON3, bank), (COLOR00 + (n & 31) * 2, half(rgb >> 4)), (BPLCON3, bank | 0x200), (COLOR00 + (n & 31) * 2, half(rgb))]
}

#[test]
fn every_width_of_fetch_shows_the_same_picture() {
    // Eight planes, whose pixels count up from 0 to 255, on each line's first 256.
    let mut planes = vec![vec![0u16; 40 * 20]; 8];
    for x in 0..256usize {
        for (n, plane) in planes.iter_mut().enumerate() {
            plane[x / 16] |= ((x >> n & 1) as u16) << (15 - x % 16);
        }
    }
    let memory: Vec<(u32, &[u16])> = planes.iter().enumerate().map(|(n, words)| (0x1_0000 + n as u32 * 0x1000, words.as_slice())).collect();
    let palette: Vec<_> = (0..256).flat_map(|n| colour(n, (u32::from(n) * 0x1_0203) & 0xFF_FFFF)).collect();
    for (con0, fmode, fetch, step) in [
        (0x0010, 0, [0x38, 0xD0], 4),
        (0x0010, 1, [0x38, 0xD0], 4),
        (0x0010, 3, [0x38, 0xC8], 4),
        (0x8010, 1, [0x38, 0xD0], 2),
        (0x8010, 3, [0x38, 0xC8], 2),
        (0x0050, 3, [0x38, 0xC8], 1),
    ] {
        let board = shown(&memory, &[palette.clone(), screen(con0, fmode, fetch, 8)].concat());
        for x in 0..256 {
            assert_eq!(board.pixel(TOP, LEFT + x * step), (x as u32 * 0x1_0203) & 0xFF_FFFF, "{con0:04X} {fmode} pixel {x}");
        }
    }
    // Too many for the resolution are none at all.
    let board = shown(&memory, &[palette, screen(0x8010, 0, [0x3C, 0xD4], 8)].concat());
    assert_eq!(board.pixel(TOP, LEFT + 40), 0);
}

#[test]
fn eight_planes_hold_and_modify() {
    // Pixels: colour 1 of 64, then blue, red and green each changed, whose lowest two bits stay.
    #[expect(clippy::unusual_byte_groupings, reason = "six bits and then two")]
    let wanted = [0b000001_00u8, 0b111111_01, 0b000000_10, 0b100000_11];
    let mut planes = [[0u16; 1]; 8];
    for (x, value) in wanted.iter().enumerate() {
        for (n, plane) in planes.iter_mut().enumerate() {
            plane[0] |= u16::from(value >> n & 1) << (15 - x);
        }
    }
    let memory: Vec<(u32, &[u16])> = planes.iter().enumerate().map(|(n, words)| (0x1_0000 + n as u32 * 0x1000, words.as_slice())).collect();
    let board = shown(&memory, &[colour(1, 0x12_3457).to_vec(), screen(0x0810, 0, [0x38, 0xD0], 8)].concat());
    let row: Vec<u32> = (0..4).map(|x| board.pixel(TOP, LEFT + x * 4)).collect();
    assert_eq!(row, [0x12_3457, 0x12_34FF, 0x02_34FF, 0x02_80FF]);
}

#[test]
fn colours_are_read_back_and_sprites_have_banks() {
    let mut registers = colour(0x35, 0x9A_BCDE).to_vec();
    // The even sprites' colours from $30, a sprite 64 pixels wide by hand, its first pixel at $90.
    registers.extend([(BPLCON4, 0x0031), (FMODE, 0xC), (DIWSTRT, 0x2C81), (DIWSTOP, 0x2CC1), (SPR + 8 * 2, 0x2C48), (SPR + 8 * 2 + 2, 0x3000), (SPR + 8 * 2 + 4, 0x8001)]);
    let mut board = shown(&[], &registers);
    assert_eq!([0, 4, 8, 60, 64, 248, 252, 256].map(|x| board.pixel(0x30, 0x90 * 4 + x)), [0x9A_BCDE, 0, 0, 0x9A_BCDE, 0x9A_BCDE, 0, 0x9A_BCDE, 0]);
    let mut read = |con3| {
        for (rga, data) in [(BPLCON2, 0x100), (BPLCON3, con3)] {
            while board.clock(Some(Access::WriteRegister(rga, data))).0.is_none() {}
        }
        loop {
            if let Some(data) = board.clock(Some(Access::ReadRegister(COLOR00 + 0x15 * 2))).0 {
                return data;
            }
        }
    };
    assert_eq!((read(0x2000), read(0x2200)), (0x9BD, 0xACE));
}

/// A command brings 256 sectors at most, and leaves the last one's place in the registers for the driver to go on from.
#[test]
fn a_long_read_goes_on_from_the_drives_registers() {
    use limoniter_m68030::Width::{Byte, Word};
    let disk: Vec<u8> = (0..2100u32 * 512).map(|n| (n / 512 * 7) as u8).collect();
    let mut gayle = super::gayle::Gayle::default();
    gayle.drive = Some(super::gayle::Drive::new(Box::new(disk)));
    let register = |n: u32| 0xDA_2000 + n * 4;
    for by_number in [false, true] {
        // Sector 1000 by its number, or as cylinder 0, head 15, sector 56.
        let place = if by_number { [1000 & 255, 1000 >> 8, 0, 0xE0] } else { [56, 0, 0, 0xAF] };
        for (n, value) in place.into_iter().enumerate() {
            gayle.write(register(3 + n as u32), Byte, value);
        }
        for first in [1000, 1256] {
            gayle.write(register(2), Byte, 0);
            gayle.write(register(7), Byte, 0x20);
            for sector in first..first + 256 {
                for _ in 0..256 {
                    assert_eq!(gayle.read(register(0), Word), ((sector * 7) & 255) * 0x101, "sector {sector}");
                }
            }
            assert_eq!(gayle.read(register(7), Byte), 0x50);
            let [sector, low, high, head] = [3, 4, 5, 6].map(|n| gayle.read(register(n), Byte));
            let last = if by_number { high << 16 | low << 8 | sector } else { ((high << 8 | low) * 16 + (head & 15)) * 63 + sector - 1 };
            assert_eq!(last, first + 255);
            // The next, as the driver works it out.
            let next = last + 1;
            let place = if by_number { [next & 255, next >> 8 & 255, 0, 0xE0] } else { [next % 63 + 1, next / 1008, 0, 0xA0 | (next / 63 % 16)] };
            for (n, value) in place.into_iter().enumerate() {
                gayle.write(register(3 + n as u32), Byte, value);
            }
        }
    }
}

/// Starts an A1200's Kickstart: `AA_ROM=file AA_OUT=folder AA_FRAMES=n,n [AA_ADF=file] [AA_ADF1=file] [AA_DISK=file]
/// [AA_FAST=megabytes] [AA_CHIP=1] [AA_KIND=a3000, a3000plus or a4000] [AA_HAND=...]`, with a picture for each frame named. A hand is as `aaa_boots` has it.
#[test]
#[ignore]
fn aa_boots() {
    use super::machine::{Kind, Machine, Setup};
    let env = |name: &str| std::env::var(name).ok();
    let rom = std::fs::read(env("AA_ROM").expect("AA_ROM names a Kickstart")).unwrap();
    let kind = match env("AA_KIND").as_deref() {
        Some("a3000") => Kind::A3000,
        Some("a3000plus") => Kind::A3000Plus,
        Some("a4000") => Kind::A4000,
        _ => Kind::A1200,
    };
    let number = |name: &str, usual| env(name).map_or(usual, |n| n.parse().unwrap());
    let mut machine = Machine::new(&Setup { ntsc: env("AA_NTSC").is_some(), rom, fast: number("AA_FAST", 0), accelerator: crate::tests::accelerator(), chip: number("AA_CHIP", 2), kind }).unwrap();
    crate::tests::through_the_mmu(&mut machine.cpu);
    machine.set_clock(Some(crate::rtc::Clock::new(|| 1_798_385_999)));
    machine.hardware.drives.all[0] = Some(Default::default());
    for (n, name) in ["AA_ADF", "AA_ADF1"].iter().enumerate() {
        if let Some(adf) = env(name) {
            machine.insert(n, &std::fs::read(adf).unwrap()).unwrap();
        }
    }
    if let Some(disk) = env("AA_DISK") {
        // Its file isn't changed.
        let disk = Box::new(std::fs::read(disk).unwrap());
        if kind.has_scsi() {
            machine.hardware.scsi.drives[6] = Some(super::scsi::Drive::new(disk));
        } else {
            machine.hardware.gayle.drive = Some(super::gayle::Drive::new(disk));
        }
    }
    machine.hardware.drives.fast = env("AA_SLOW").is_none();
    machine.hardware.sound = Some(Vec::new());
    let out = env("AA_OUT").unwrap_or(".".into());
    let frames: Vec<u32> = env("AA_FRAMES").unwrap_or("300".into()).split(',').map(|n| n.parse().unwrap()).collect();
    let hand: Vec<(u32, String)> = env("AA_HAND").unwrap_or_default().split(',').filter_map(|move_| move_.split_once(':').map(|(frame, what)| (frame.parse().unwrap(), what.to_owned()))).collect();
    let began = std::time::Instant::now();
    for frame in 1..=*frames.iter().max().unwrap() {
        for (at, what) in &hand {
            if let Some((across, down)) = what.split_once(':') {
                let step = |by: &str| {
                    let by: i32 = by.parse().unwrap();
                    (by.abs() - (frame as i32 - *at as i32) * 20).clamp(0, 20) * by.signum()
                };
                if frame >= *at {
                    machine.mouse(step(across) as i8, step(down) as i8);
                }
            } else if *at == frame {
                match what.as_str() {
                    "L" | "l" => machine.hardware.fire[0] = what == "L",
                    "R" | "r" => machine.second_button(0, what == "R"),
                    key => machine.key(u8::from_str_radix(key, 16).unwrap(), true),
                }
            } else if *at + 4 == frame && let Ok(key) = u8::from_str_radix(what, 16) {
                machine.key(key, false);
            }
        }
        let started = std::time::Instant::now();
        machine.frame();
        machine.tune(started.elapsed().as_secs_f64(), 0.02);
        if frames.contains(&frame) {
            let s = &machine.cpu.state;
            let sound = machine.hardware.sound.as_mut().map_or(0, |all| all.drain(..).map(|[l, r]| i32::from(l).abs().max(i32::from(r).abs())).max().unwrap_or(0));
            println!("frame {frame} at {:?}: pc {:06X} sr {:04X}{} sound {sound} beam {:?} shown {:?}", began.elapsed(), s.pc, s.sr, if s.halted { " halted" } else { "" }, machine.hardware.board.alice.programmed(), machine.hardware.board.alice.shown());
            if env("AA_CODE").is_some() {
                let pc = s.pc & 0xFF_FFFE;
                let code: String = (0..256).map(|n| format!("{:04X} ", (machine.hardware.peek((pc.wrapping_sub(256) + n * 2) & !3) >> (16 * (1 - (pc.wrapping_sub(256) + n * 2) / 2 % 2))) as u16)).collect();
                println!("code before and after: {code}\nr {:X?}", s.r);
            }
            let (across, down) = machine.hardware.board.alice.programmed().map_or((227, 313), |(across, down)| (usize::from(across), usize::from(down)));
            let double = if down < 400 { 2 } else { 1 };
            let mut ppm = format!("P6 {} {} 255\n", across * 4, down * double).into_bytes();
            for line in 0..down {
                for _ in 0..double {
                    for x in (0..across * 8).step_by(2) {
                        ppm.extend(&machine.hardware.board.pixel(line, x).to_be_bytes()[1..]);
                    }
                }
            }
            std::fs::write(format!("{out}/a{frame:05}.ppm"), ppm).unwrap();
        }
    }
    crate::tests::say_memory(&machine);
    // `AA_DUMP=address,bytes`, in hexadecimal: memory at the end, or what the processor's running with "pc".
    if let Some((at, length)) = std::env::var("AA_DUMP").ok().and_then(|text| text.split_once(',').map(|(at, length)| (at.to_string(), u32::from_str_radix(length, 16).unwrap()))) {
        let at = if at == "pc" { machine.cpu.state.pc - length / 2 } else { u32::from_str_radix(&at, 16).unwrap() };
        let bytes: Vec<String> = (0..length).map(|n| format!("{:02X}", crate::debug::Debugged::look(&machine, at + n).unwrap_or(0))).collect();
        println!("{at:08X}: {}\n{:X?}", bytes.concat(), machine.cpu.state.r);
    }
    println!("{:.0} frames a second, {:.0} MHz", f64::from(*frames.iter().max().unwrap()) / began.elapsed().as_secs_f64(), machine.megahertz());
}

/// An Amiga 3000+'s hardware, whose own processor does nothing here: what's done is done to its bus.
fn big() -> super::machine::Machine {
    super::machine::Machine::new(&super::machine::Setup { ntsc: false, rom: vec![0; 0x8_0000], fast: 8, accelerator: None, chip: 2, kind: super::machine::Kind::A3000Plus }).unwrap()
}

/// The WD33C93A, by the DMA controller's registers.
struct Chip<'a> {
    machine: &'a mut super::machine::Machine,
    clock: u64,
}

impl Chip<'_> {
    fn write(&mut self, address: u32, width: Width, data: u32) {
        self.clock += 10 + u64::from(self.machine.hardware.write(address, width, data, 5, self.clock).unwrap());
    }

    fn read(&mut self, address: u32, width: Width) -> u32 {
        let (data, took) = self.machine.hardware.read(address, width, 5, self.clock).unwrap();
        self.clock += 10 + u64::from(took);
        data
    }

    fn set(&mut self, register: u8, data: &[u8]) {
        self.write(0xDD_0041, Width::Byte, u32::from(register));
        for &byte in data {
            self.write(0xDD_0043, Width::Byte, u32::from(byte));
        }
    }

    fn get(&mut self, register: u8) -> u8 {
        self.write(0xDD_0049, Width::Byte, u32::from(register));
        self.read(0xDD_0047, Width::Byte) as u8
    }

    /// What its next interrupt is for.
    fn status(&mut self) -> u8 {
        for _ in 0..100_000 {
            if self.read(0xDD_0041, Width::Byte) & 0x80 != 0 {
                return self.get(0x17);
            }
        }
        panic!("no interrupt");
    }

    /// A whole command to drive 6, of so many bytes, to or from an address.
    fn whole(&mut self, command: &[u8], count: u32, address: u32, inward: bool) {
        self.set(0x03, command);
        self.set(0x0F, &[0]);
        self.set(0x12, &count.to_be_bytes()[1..]);
        self.set(0x15, &[6 | u8::from(inward) << 6]);
        self.set(0x01, &[0x80]);
        self.write(0xDD_0008, Width::Long, if inward { 4 } else { 6 });
        self.write(0xDD_000C, Width::Long, address);
        self.write(0xDD_0010, Width::Word, 0);
        self.set(0x18, &[0x08]);
    }
}

#[test]
fn a_big_ones_hard_disk_by_way_of_its_scsi_bus() {
    let mut machine = big();
    let disk: Vec<u8> = (0..64 * 512).map(|n| (n / 512 + n % 7) as u8).collect();
    machine.hardware.scsi.drives[6] = Some(super::scsi::Drive::new(Box::new(disk.clone())));
    let mut chip = Chip { machine: &mut machine, clock: 0 };
    chip.set(0x00, &[0x0F]);
    chip.set(0x18, &[0]);
    assert_eq!(chip.status(), 1, "reset, with what's new in the A");
    // A drive that isn't there.
    chip.set(0x15, &[3]);
    chip.set(0x18, &[0x06]);
    assert_eq!(chip.status(), 0x42);
    // Two blocks from the third on, to an address in the middle of a longword.
    chip.whole(&[0x08, 0, 0, 3, 2, 0], 1024, 0x7F0_0002, true);
    assert_eq!(chip.status(), 0x16);
    assert_eq!((chip.get(0x0F), chip.get(0x10), chip.get(0x14)), (0, 0x60, 0));
    assert_eq!(chip.status(), 0x85, "and it's let go of the bus");
    let fast = |chip: &mut Chip, at: u32| chip.read(0x7F0_0002 + at, Width::Byte) as u8;
    assert_eq!([0, 1, 511, 1023].map(|n| fast(&mut chip, n)), [0, 1, 511, 1023].map(|n| disk[3 * 512 + n as usize]));
    // Written back somewhere else, and read into the chips' memory.
    chip.whole(&[0x2A, 0, 0, 0, 0, 9, 0, 0, 2, 0], 1024, 0x7F0_0002, false);
    assert_eq!([chip.status(), chip.status()], [0x16, 0x85]);
    chip.whole(&[0x28, 0, 0, 0, 0, 9, 0, 0, 1, 0], 512, 0x1000, true);
    assert_eq!([chip.status(), chip.status()], [0x16, 0x85]);
    assert_eq!(chip.machine.hardware.peek(0x1000).to_be_bytes(), disk[3 * 512..][..4]);
    // Past its end: the status is what it has instead of any data, and then it says why, a byte at a time by hand.
    chip.whole(&[0x08, 0, 0, 63, 2, 0], 1024, 0x1000, true);
    let end = chip.status();
    assert_eq!((end, chip.get(0x0F)), (0x16, 2));
    assert_eq!(chip.status(), 0x85);
    chip.set(0x01, &[0]);
    chip.set(0x18, &[0x06]);
    assert_eq!([chip.status(), chip.status()], [0x11, 0x8E]);
    for (bytes, then) in [(&[0x80][..], 0x1A), (&[3, 0, 0, 0, 18, 0], 0x19)] {
        chip.set(0x12, &[0, 0, bytes.len() as u8]);
        chip.set(0x18, &[0x20]);
        chip.set(0x19, bytes);
        assert_eq!(chip.status(), then);
    }
    chip.set(0x12, &[0, 0, 18]);
    chip.set(0x18, &[0x20]);
    let sense: Vec<u8> = (0..18).map(|_| chip.get(0x19)).collect();
    assert_eq!((sense[2], sense[12]), (5, 0x21));
    assert_eq!(chip.status(), 0x1B);
    chip.set(0x18, &[0xA0]);
    assert_eq!((chip.get(0x19), chip.status()), (0, 0x1F));
    chip.set(0x18, &[0xA0]);
    assert_eq!((chip.get(0x19), chip.status()), (0, 0x20));
    chip.set(0x18, &[0x03]);
    assert_eq!(chip.status(), 0x85);
}

/// The same program as the A5000's test has, near enough: Commodore's own machine had the same two registers.
#[test]
fn a_big_ones_signal_processor() {
    let mut machine = big();
    let source = "r1 = (ushort24) lo(answer); r1 = r1 <<| hi(answer)
        r2 = (ushort24) 0x1234
        *r1 = r2
        r3 = (ushort24) 0x1000
        *r3 = r2
        r4 = 0x80
        *0x418 = (byte) r4
        halt: waiti
        nop
        pcgoto halt
        nop
        answer: .word 0";
    let program = limoniter_dsp3210::asm::assemble(source, 0x7D0_1000).unwrap();
    let mut bus = Chip { machine: &mut machine, clock: 0 };
    for (at, long) in (0x7D0_1000..).step_by(4).zip(program.bytes.chunks(4)) {
        bus.write(at, Width::Long, long.iter().fold(0, |all, &byte| all << 8 | u32::from(byte)));
    }
    // The ROM's no longer over the bottom of the memory.
    bus.write(0xBF_E201, Width::Byte, 3);
    bus.write(0xBF_E001, Width::Byte, 2);
    bus.write(0, Width::Long, 0x7D0_1000);
    assert_eq!(bus.read(0xDD_005C, Width::Long) & 0x80, 0, "it's kept in its reset");
    bus.write(0xDD_0080, Width::Byte, 0x91);
    bus.clock += 25_000;
    assert_eq!(bus.read(program.symbols["answer"] as u32, Width::Long), 0x1234);
    assert_eq!(bus.read(0xDD_005C, Width::Long), 0x9B, "it pulls BIO7");
    assert_eq!(bus.read(0x1000, Width::Long), 0x1234, "the chips' memory too");
    assert!(bus.machine.hardware.board.lines.ports);
}

/// The signal processor sets its sixteen-bit sound going, and it plays from memory with nobody doing any more.
#[test]
fn a_big_ones_sixteen_bit_sound() {
    let mut machine = big();
    // Its first words are the control frame, sent until the handshake comes back low and then once more with it high.
    let source = "r1 = 0x38; *0x418 = (byte) r1; r1 = 0x0580; *0x41C = r1   // the codec, being told
        r1 = (ushort24) 0x220D00; *0x40C = r1
        r2 = (ushort24) 0x2200; r2 = r2 <<| 0x002C
        r3 = 0x0400; r3 = r3 << 16; r3 = r3 | r2
        r6 = 2
        low: pccall word (r18); r1 = r2
        pccall word (r18); r1 = r0
        if (r6-- >= 0) pcgoto low
        nop
        pccall word (r18); r1 = r3
        pccall word (r18); r1 = r0
        gone: if (obf) pcgoto gone
        nop
        r1 = 100
        still: if (r1-- >= 0) pcgoto still
        nop
        r1 = (ushort24) 0x0800; *0x41C = r1                // data
        r1 = (ushort24) 0x20C00; *0x40C = r1
        r1 = (ushort24) lo(ring); r1 = r1 <<| hi(ring); *0x424 = r1
        r1 = 12; *0x42C = r1
        r1 = 3; *0x430 = r1
        r1 = 7; *0x430 = r1
        halt: waiti
        nop
        pcgoto halt
        nop
        word: if (obf) pcgoto word
        nop
        *0x408 = r1
        return (r18)
        nop
        .align 4
        ring: .word 0x4000E000, 0xC0000000, 0x20001000, 0xC0040000";
    let program = limoniter_dsp3210::asm::assemble(source, 0x7D0_1000).unwrap();
    let mut bus = Chip { machine: &mut machine, clock: 0 };
    for (at, long) in (0x7D0_1000..).step_by(4).zip(program.bytes.chunks(4)) {
        bus.write(at, Width::Long, long.iter().fold(0, |all, &byte| all << 8 | u32::from(byte)));
    }
    bus.write(0xBF_E201, Width::Byte, 3);
    bus.write(0xBF_E001, Width::Byte, 2);
    bus.write(0, Width::Long, 0x7D0_1000);
    bus.write(0xDD_0080, Width::Byte, 0x81);
    bus.clock += 250_000;
    bus.read(0, Width::Long);
    machine.hardware.sound = Some(Vec::new());
    let mut bus = Chip { machine: &mut machine, clock: 300_000 };
    bus.clock += 250_000;
    bus.read(0, Width::Long);
    let sound = machine.hardware.sound.take().unwrap();
    // Half as loud as they are, the second pair's right 6 dB down.
    let mut heard = sound.clone();
    heard.dedup();
    assert!(heard.iter().all(|pair| [[0x2000, -0x1000], [0x1000, 0x402]].contains(pair)), "{:x?}", &heard[..heard.len().min(8)]);
    let rate = heard.len() as f64 / (sound.len() as f64 / 3_546_895.0);
    assert!((rate - 44_100.0).abs() < 100.0, "{rate}");
}

#[test]
fn an_a4000s_ide_drive_is_in_its_own_place_and_interrupts_until_its_status_is_read() {
    let setup = super::machine::Setup { ntsc: false, rom: vec![0; 0x8_0000], fast: 2, accelerator: None, chip: 2, kind: super::machine::Kind::A4000 };
    let mut machine = super::machine::Machine::new(&setup).unwrap();
    let disk: Vec<u8> = (0..64 * 512).map(|n| (n / 512 + n % 7) as u8).collect();
    machine.hardware.gayle.drive = Some(super::gayle::Drive::new(Box::new(disk.clone())));
    let mut chip = Chip { machine: &mut machine, clock: 0 };
    // Two sectors from the fourth, by its number.
    for (register, data) in [(0xDD_202A, 2), (0xDD_202E, 3), (0xDD_2032, 0), (0xDD_2036, 0), (0xDD_203A, 0x40), (0xDD_203E, 0x20)] {
        chip.write(register, Width::Byte, data);
    }
    assert_eq!(chip.read(0xDD_3020, Width::Word) & 0x8000, 0x8000);
    assert_eq!(chip.read(0xDD_303A, Width::Byte) & 0x08, 0x08, "looking there leaves the interrupt");
    assert_eq!(chip.read(0xDD_3020, Width::Word) & 0x8000, 0x8000);
    chip.read(0xDD_203E, Width::Byte);
    assert_eq!(chip.read(0xDD_3020, Width::Word) & 0x8000, 0);
    let read: Vec<u8> = (0..512).flat_map(|_| (chip.read(0xDD_2020, Width::Word) as u16).to_be_bytes()).collect();
    assert_eq!(read, disk[3 * 512..5 * 512]);
    // Its memory ends where the big ones' does, and Ramsey's is the later.
    chip.write(0x07E0_0000, Width::Long, 0x1234_5678);
    assert_eq!((chip.read(0x07E0_0000, Width::Long), chip.read(0x07C0_0000, Width::Long)), (0x1234_5678, 0));
    assert_eq!(chip.read(0xDE_0043, Width::Byte), 0x0F);
}

#[test]
fn an_a3000_has_ecss_chips_and_a_megabyte_that_comes_round_again() {
    let setup = super::machine::Setup { ntsc: false, rom: vec![0; 0x8_0000], fast: 1, accelerator: None, chip: 1, kind: super::machine::Kind::A3000 };
    let mut machine = super::machine::Machine::new(&setup).unwrap();
    let mut chip = Chip { machine: &mut machine, clock: 0 };
    // The ROM's put away from address 0.
    chip.write(0xBF_E201, Width::Byte, 3);
    chip.write(0xBF_E001, Width::Byte, 2);
    chip.write(0x1000, Width::Long, 0x1234_5678);
    assert_eq!(chip.read(0x10_1000, Width::Long), 0x1234_5678);
    assert_eq!(chip.read(0xDF_F07C, Width::Word), 0xFFFC, "Denise, and not Lisa");
    // BPLCON3's bank and FMODE are nothing to it.
    chip.write(0xDF_F106, Width::Word, 0x2000);
    chip.write(0xDF_F1FC, Width::Word, 3);
    chip.write(0xDF_F180, Width::Word, 0x0F0);
    chip.machine.frame();
    chip.machine.frame();
    assert_eq!(chip.machine.hardware.board.pixel(100, 800), 0x00FF00);
    assert_eq!(chip.read(0xDE_0043, Width::Byte), 0x0D);
}
