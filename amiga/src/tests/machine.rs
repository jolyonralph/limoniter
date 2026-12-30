//! The whole machine: small programs of our own in a made-up ROM, and real Kickstarts where there are some.

use crate::board::{Access, HEIGHT, WIDTH};
use crate::chip::Set;
use crate::machine::floppy::encode;
use crate::debug::Debugged;
use crate::machine::{Machine, Setup};
use crate::reg::*;

/// A machine whose ROM starts a program of these words.
fn running(program: &[u16]) -> Machine {
    running_on(Set::Ecs, program)
}

fn running_on(chips: Set, program: &[u16]) -> Machine {
    let mut words = vec![0u16; 0x2_0000];
    words[..4].copy_from_slice(&[0x0004, 0, 0x00FC, 0x0100]);
    words[0x80..0x80 + program.len()].copy_from_slice(program);
    let rom = words.into_iter().flat_map(u16::to_be_bytes).collect();
    Machine::new(&Setup { chips, ntsc: false, chip: 512, slow: 512, fast: 0, rom, accelerator: None }).unwrap()
}

#[test]
fn a_program_in_rom_takes_the_overlay_off_and_reaches_every_memory() {
    let mut machine = running(&[
        0x13FC, 0x0003, 0x00BF, 0xE201, // move.b #3,$bfe201
        0x13FC, 0x0002, 0x00BF, 0xE001, // move.b #2,$bfe001
        0x33FC, 0x1234, 0x0000, 0x1000, // move.w #$1234,$1000
        0x33FC, 0x5678, 0x00C0, 0x1000, // move.w #$5678,$c01000
        0x33FC, 0x0F00, 0x00DF, 0xF180, // move.w #$f00,$dff180
        0x33F9, 0x00DF, 0xF004, 0x0000, 0x1002, // move.w $dff004,$1002
        0x60FE, // bra.s *
    ]);
    machine.frame();
    machine.frame();
    assert_eq!(machine.hardware.peek(0x1000), 0x1234);
    assert_eq!(machine.hardware.peek(0xC0_1000), 0x5678);
    assert_eq!(machine.hardware.peek(0x1002) & 0x7F00, 0x2000, "an ECS Agnus, PAL");
    assert_eq!(machine.hardware.board.pixel(100, 200), 0xF00);
}

#[test]
fn a_track_of_mfm_reads_back_as_its_sectors() {
    let data: Vec<u8> = (0..11 * 512).map(|i| (i * 7 + i / 512) as u8).collect();
    let words = encode(33, &data);
    let long = |at: usize| u32::from(words[at]) << 16 | u32::from(words[at + 1]);
    let join = |odd: usize, even: usize| (long(odd) & 0x5555_5555) << 1 | long(even) & 0x5555_5555;
    let starts: Vec<usize> = (0..words.len() - 1).filter(|&i| words[i] == 0x4489 && words[i + 1] == 0x4489).map(|i| i + 2).collect();
    assert_eq!(starts.len(), 11);
    for (n, at) in starts.into_iter().enumerate() {
        assert_eq!(join(at, at + 2), u32::from_be_bytes([0xFF, 33, n as u8, 11 - n as u8]));
        for i in 0..128 {
            let expected = u32::from_be_bytes(data[n * 512 + i * 4..][..4].try_into().unwrap());
            assert_eq!(join(at + 28 + i * 2, at + 28 + 256 + i * 2), expected, "sector {n}, long {i}");
        }
        let sum = (at + 28..at + 28 + 512).step_by(2).fold(0, |sum, i| sum ^ long(i)) & 0x5555_5555;
        assert_eq!(join(at + 24, at + 26), sum);
    }
    // Never two 1s together, nor more than three 0s, but for the sync words' own gap.
    let bits: Vec<bool> = words.iter().flat_map(|w| (0..16).rev().map(move |n| w >> n & 1 != 0)).collect();
    assert!(bits.windows(2).all(|b| !(b[0] && b[1])));
    assert!(bits.windows(4).all(|b| b.iter().any(|&b| b)) || bits.windows(5).all(|b| b.iter().any(|&b| b)));
}

/// Starts a real Kickstart: `AMIGA_ROM=file [AMIGA_ADF=file] [AMIGA_FRAMES=n] [AMIGA_OUT=picture.ppm]
/// [AMIGA_CHIP=kilobytes] [AMIGA_SLOW=kilobytes] [AMIGA_MEGABYTES=of fast RAM]`, with
/// `cargo test --release -p limoniter-amiga -- --ignored --nocapture a_kickstart`.
#[test]
#[ignore]
fn a_kickstart_starts() {
    let env = |name: &str| std::env::var(name).ok();
    let rom = std::fs::read(env("AMIGA_ROM").expect("AMIGA_ROM names a Kickstart")).unwrap();
    let chips = if env("AMIGA_OCS").is_some() { Set::Ocs } else { Set::Ecs };
    let slow = env("AMIGA_SLOW").map_or(512, |n| n.parse().unwrap());
    let mut machine = Machine::new(&Setup { chips, ntsc: false, chip: env("AMIGA_CHIP").map_or(if chips == Set::Ocs { 512 } else { 1024 }, |n| n.parse().unwrap()), slow, fast: env("AMIGA_MEGABYTES").map_or(0, |n| n.parse().unwrap()), rom, accelerator: super::accelerator() }).unwrap();
    let clock = Some(crate::rtc::Clock::new(|| 1_798_385_999 + std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_millis() as i64 / 100 % 600)));
    machine.set_clock(clock);
    machine.hardware.drives.all[0] = Some(Default::default());
    if let Ok(adf) = std::env::var("AMIGA_ADF1") {
        // A high-density drive, and whatever it's to have in it.
        let mut drive = crate::machine::drive::Drive::new(true);
        drive.insert(&std::fs::read(adf).unwrap()).unwrap();
        machine.hardware.drives.all[1] = Some(drive);
    }
    if let Some(adf) = env("AMIGA_ADF") {
        machine.insert(0, &std::fs::read(adf).unwrap()).unwrap();
    }
    machine.hardware.drives.fast = env("AMIGA_FAST").is_some();
    let frames: usize = env("AMIGA_FRAMES").map_or(300, |n| n.parse().unwrap());
    let shots = env("AMIGA_SHOTS").map(|text| {
        let parts: Vec<&str> = text.splitn(3, ',').collect();
        (parts[0].parse::<usize>().unwrap(), parts[1].parse::<usize>().unwrap(), parts[2].to_string())
    });
    let began = std::time::Instant::now();
    // AMIGA_CLICKS=700r,900l: a mouse button held for ten frames from each of those, or k and a key's code in hex.
    let clicks: Vec<(usize, String)> = env("AMIGA_CLICKS").map_or(Vec::new(), |text| {
        text.split(',').map(|click| click.split_at(click.find(|c: char| !c.is_ascii_digit()).unwrap())).map(|(at, what)| (at.parse().unwrap(), what.to_string())).collect()
    });
    for n in 0..frames {
        for (at, what) in clicks.iter().filter(|(at, _)| *at == n || at + 10 == n) {
            let down = *at == n;
            match what.as_str() {
                "l" => machine.hardware.fire[0] = down,
                "r" => machine.second_button(0, down),
                "f" => machine.hardware.fire[1] = down,
                // AMIGA_LATER's disk put in, or whatever's there taken out.
                "in" => _ = down.then(|| machine.insert(0, &std::fs::read(env("AMIGA_LATER").unwrap()).unwrap()).unwrap()),
                "out" => _ = down.then(|| machine.eject(0)),
                key => machine.key(u8::from_str_radix(&key[1..], 16).unwrap(), down),
            }
        }
        // AMIGA_LOG=frame,file: every register written in that frame.
        let logged = env("AMIGA_LOG").and_then(|text| text.split_once(',').map(|(at, file)| (at.parse::<usize>().unwrap(), file.to_string()))).filter(|(at, _)| *at == n);
        machine.hardware.log = logged.as_ref().map(|_| Vec::new());
        let started = std::time::Instant::now();
        machine.frame();
        machine.tune(started.elapsed().as_secs_f64(), 0.02);
        if let (Some((_, file)), Some(log)) = (logged, machine.hardware.log.take()) {
            let lines = log.iter().map(|w| format!("{:3} {:3} {} {:03x} {:04x}\n", w.line, w.clock, if w.copper { "cop" } else { "cpu" }, w.register, w.data));
            let memory: Vec<u8> = machine.hardware.board.memory.iter().flat_map(|w| w.to_be_bytes()).collect();
            std::fs::write(format!("{file}.mem"), memory).unwrap();
            std::fs::write(file, lines.collect::<String>()).unwrap();
        }
        // AMIGA_SHOTS=from,every,folder: a picture of every so many frames from one on.
        if let Some((from, every, folder)) = &shots
            && n >= *from
            && (n - from).is_multiple_of(*every)
        {
            std::fs::write(format!("{folder}/{n:05}.ppm"), picture(&machine)).unwrap();
        }
        if n % (frames / 12).max(1) == 0 {
            let s = &machine.cpu.state;
            println!("frame {n}: pc {:06x} sr {:04x} {}{}", s.address(), s.sr, if s.stopped { "stopped " } else { "" }, if s.halted { "halted" } else { "" });
        }
    }
    super::say_memory(&machine);
    println!("{:.0} frames a second, {:.0} MHz", frames as f64 / began.elapsed().as_secs_f64(), machine.megahertz());
    if !machine.hardware.serial.is_empty() {
        println!("serial: {}", String::from_utf8_lossy(&machine.hardware.serial));
    }
    if let Some(out) = env("AMIGA_OUT") {
        std::fs::write(out, picture(&machine)).unwrap();
    }
}

/// The picture as a PPM, as the panel shows it.
fn picture(machine: &Machine) -> Vec<u8> {
    let (left, across, top) = (0x73 * 4, 348 * 4, 26);
    let mut bytes = format!("P6 {} {} 255\n", across / 2, (HEIGHT - 1 - top) * 2).into_bytes();
    for line in top..HEIGHT - 1 {
        for _ in 0..2 {
            for x in (left..left + across).step_by(2) {
                let c = machine.hardware.board.picture[line * WIDTH + x];
                bytes.extend([c >> 8 & 15, c >> 4 & 15, c & 15].map(|gun| gun as u8 * 17));
            }
        }
    }
    bytes
}

#[test]
fn the_older_chips_say_so_and_leave_out_what_came_after() {
    let program = [
        0x33F9, 0x00DF, 0xF004, 0x00C0, 0x0000, // move.w $dff004,$c00000
        0x33F9, 0x00DF, 0xF07C, 0x00C0, 0x0002, // move.w $dff07c,$c00002
        0x60FE, // bra.s *
    ];
    for (chips, agnus, denise) in [(Set::Ocs, 0, 0xFFFF), (Set::Ecs, 0x2000, 0xFFFC)] {
        let mut machine = running_on(chips, &program);
        machine.frame();
        assert_eq!((machine.hardware.peek(0xC0_0000) & 0x7F00, machine.hardware.peek(0xC0_0002)), (agnus, denise), "{chips:?}");
    }
}

#[test]
fn a_joystick_and_a_second_button_are_read_as_the_manual_has_them() {
    let mut machine = running(&[0x60FE]);
    for (ways, bits) in [([true, false, false, false], 0x100), ([false, true, false, false], 1), ([false, false, true, false], 0x300), ([false, false, false, true], 3), ([true, false, false, true], 0x103)] {
        machine.joystick(ways);
        assert_eq!(machine.hardware.board.denise.joy[1], bits, "{ways:?}");
    }
    machine.second_button(0, true);
    assert_eq!(machine.hardware.board.paula.pot_lines, 0x400);
    machine.second_button(0, false);
    assert_eq!(machine.hardware.board.paula.pot_lines, 0);
}

/// Both ways, a track is read into memory whole from its sync word, and the fast way takes a small part of the time.
#[test]
fn a_first_button_pulls_its_own_pin_low() {
    let mut machine = running(&[
        0x13FC, 0x0003, 0x00BF, 0xE201, // move.b #3,$bfe201
        0x13FC, 0x0002, 0x00BF, 0xE001, // move.b #2,$bfe001
        0x13F9, 0x00BF, 0xE001, 0x0000, 0x1000, // move.b $bfe001,$1000
        0x60F4, // bra.s to that
    ]);
    // The mouse's left button or a joystick's fire: port 0 on bit 6, port 1 on bit 7.
    for (fire, pins) in [([false, false], 0xC0), ([true, false], 0x80), ([false, true], 0x40), ([true, true], 0), ([false, false], 0xC0)] {
        machine.hardware.fire = fire;
        machine.frame();
        machine.frame();
        assert_eq!(machine.hardware.peek(0x1000) >> 8 & 0xC0, pins, "{fire:?}");
    }
}

#[test]
fn a_track_is_read_at_a_drives_speed_or_as_fast_as_can_be() {
    let program = [
        0x13FC, 0x0003, 0x00BF, 0xE201, // move.b #3,$bfe201
        0x13FC, 0x0002, 0x00BF, 0xE001, // move.b #2,$bfe001: the overlay off
        0x13FC, 0x00FF, 0x00BF, 0xD300, // move.b #$ff,$bfd300
        0x13FC, 0x007F, 0x00BF, 0xD100, // move.b #$7f,$bfd100: the motor on
        0x13FC, 0x0077, 0x00BF, 0xD100, // move.b #$77,$bfd100: and the first drive selected
        0x33FC, 0x8210, 0x00DF, 0xF096, // move.w #$8210,$dff096
        0x33FC, 0x9500, 0x00DF, 0xF09E, // move.w #$9500,$dff09e: from the sync word, fast bits
        0x33FC, 0x4489, 0x00DF, 0xF07E, // move.w #$4489,$dff07e
        0x23FC, 0x0001, 0x0000, 0x00DF, 0xF020, // move.l #$10000,$dff020
        0x33FC, 0x9800, 0x00DF, 0xF024, // move.w #$9800,$dff024, twice: 6,144 words
        0x33FC, 0x9800, 0x00DF, 0xF024,
        0x3039, 0x00DF, 0xF01E, // move.w $dff01e,d0
        0x0800, 0x0001, // btst #1,d0
        0x67F4, // beq.s back to the move
        0x33FC, 0x600D, 0x0000, 0x1000, // move.w #$600d,$1000
        0x60FE, // bra.s *
    ];
    let adf: Vec<u8> = (0..901_120u32).map(|i| (i * 13 + i / 512) as u8).collect();
    let track = encode(0, &adf[..11 * 512]);
    let read = |fast: bool| {
        let mut machine = running(&program);
        machine.insert(0, &adf).unwrap();
        machine.hardware.drives.fast = fast;
        let frames = (1..40).find(|_| {
            machine.frame();
            machine.hardware.peek(0x1000) == 0x600D
        });
        let words: Vec<u16> = (0..6144).map(|i| machine.hardware.peek(0x1_0000 + i * 2)).collect();
        // It begins with the second of some sector's two sync words, and goes on round the track.
        let begins = (0..track.len()).find(|&at| (0..3000).all(|i| words[i] == track[(at + i) % track.len()]));
        assert!(begins.is_some_and(|at| track[at] == 0x4489), "fast: {fast}, {:04x?}", &words[..8]);
        frames.expect("it's read")
    };
    let (slow, fast) = (read(false), read(true));
    // 6,144 words at two microseconds a bit are just under ten frames.
    assert!((10..=12).contains(&slow), "{slow}");
    assert!(fast <= 2, "{fast}");
}

/// A drive's identity as disk.resource reads it: the motor on and off, then a bit of the ready line at each selection.
#[test]
fn a_drive_says_what_it_is() {
    use crate::machine::drive::{Drive, Drives};
    let identity = |drives: &mut Drives, n: usize| {
        let select = !(8u8 << n);
        [select & 0x7F, 0xFF, select, 0xFF].into_iter().for_each(|pins| drives.control(pins));
        (0..32).fold(0u32, |told, _| {
            drives.control(select);
            let high = drives.lines().status & 0x20 != 0;
            drives.control(0xFF);
            told << 1 | u32::from(high)
        })
    };
    let mut drives = Drives::default();
    drives.control(0xFF);
    drives.all[1] = Some(Drive::default());
    drives.all[2] = Some(Drive::new(true));
    assert_eq!([1, 2, 3].map(|n| identity(&mut drives, n)), [0, 0, !0], "two drives, and none");
    let dense = vec![0; 1_802_240];
    drives.all[2].as_mut().unwrap().insert(&dense).unwrap();
    assert_eq!(identity(&mut drives, 2), 0xAAAA_AAAA, "it turns at half the speed");
    assert!(drives.all[1].as_mut().unwrap().insert(&dense).is_err());
    assert_eq!(crate::machine::floppy::encode(3, &dense[..22 * 512]).len(), 2 * 6334);
}

/// Writes what's at $10000 on the first track, `words` of it, and says when it's done.
fn writer(words: u16) -> Vec<u16> {
    vec![
        0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, 0x13FC, 0x00FF, 0x00BF, 0xD300,
        0x13FC, 0x007F, 0x00BF, 0xD100, 0x13FC, 0x0077, 0x00BF, 0xD100, // the motor on, and the first drive selected
        0x33FC, 0x8210, 0x00DF, 0xF096, 0x33FC, 0x8100, 0x00DF, 0xF09E,
        0x23FC, 0x0001, 0x0000, 0x00DF, 0xF020,
        0x33FC, 0xC000 | words, 0x00DF, 0xF024, 0x33FC, 0xC000 | words, 0x00DF, 0xF024,
        0x3039, 0x00DF, 0xF01E, 0x0800, 0x0001, 0x67F4, // till the disk's interrupt is asked for
        0x33FC, 0x600D, 0x0000, 0x1000, 0x60FE,
    ]
}

#[test]
fn a_track_is_written_on_a_disk_that_may_be_and_on_no_other() {
    let data: Vec<u8> = (0..11 * 512u32).map(|i| (i * 7 + i / 512) as u8).collect();
    let track = encode(0, &data);
    for (writable, fast) in [(true, false), (true, true), (false, false)] {
        let mut machine = running(&writer(track.len() as u16));
        machine.hardware.board.memory[0x8000..0x8000 + track.len()].copy_from_slice(&track);
        machine.insert(0, &[0x55; 901_120]).unwrap();
        machine.hardware.drives.all[0].as_mut().unwrap().disk().unwrap().writable = writable;
        machine.hardware.drives.fast = fast;
        let protected = machine.hardware.drives.lines().status;
        assert_eq!(protected, 0xFF, "nothing's selected yet");
        let frames = (1..40).find(|_| {
            machine.frame();
            machine.hardware.peek(0x1000) == 0x600D
        }).expect("it's done");
        assert!(if fast { frames <= 2 } else { (10..=12).contains(&frames) }, "{frames}");
        assert_eq!(machine.hardware.drives.lines().status & 8 != 0, writable);
        let written = machine.hardware.drives.written(0).map(<[u8]>::to_vec);
        assert_eq!(written.is_some(), writable, "fast: {fast}");
        if let Some(image) = written {
            assert!(image[..data.len()] == data && image[data.len()..].iter().all(|&byte| byte == 0x55), "fast: {fast}");
        }
    }
}

#[test]
fn a_board_of_fast_ram_is_placed_and_is_no_slower_with_every_plane_on() {
    // It's told its place, then counts from there: move.b #$20,$E80048; lea $200100,a0; the counting; and back.
    let program = [0x13FCu16, 0x0020, 0x00E8, 0x0048, 0x41F9, 0x0020, 0x0100, 0x5290, 0x60FC];
    let mut rom = vec![0u8; 0x8_0000];
    rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
    for (n, word) in program.iter().enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    let setup = Setup { chips: Set::Ocs, ntsc: false, chip: 1024, slow: 1536, fast: 2, rom, accelerator: None };
    let counted = |planes: bool| {
        let mut machine = Machine::new(&setup).unwrap();
        machine.frame();
        if planes {
            for (register, data) in [(BPLCON0, 0x6000), (DIWSTRT, 0x2C81), (DIWSTOP, 0x2CC1), (DDFSTRT, 0x38), (DDFSTOP, 0xD0), (DMACON, 0x8300)] {
                machine.hardware.board.access(Access::WriteRegister(register, data));
            }
        }
        let at = |machine: &Machine| u32::from(machine.hardware.peek(0x20_0100)) << 16 | u32::from(machine.hardware.peek(0x20_0102));
        let before = at(&machine);
        machine.frame();
        at(&machine) - before
    };
    let (still, drawing) = (counted(false), counted(true));
    assert!(still > 2_000 && still.abs_diff(drawing) < 20, "{still} {drawing}");
    // Its slow RAM goes as far as the clock, and a megabyte of chip RAM isn't the first half over again.
    let mut machine = Machine::new(&setup).unwrap();
    assert!(machine.look(0xD7_FFFF).is_some() && machine.change(0x8_0000, 7));
    assert_eq!((machine.look(0x8_0000), machine.look(0)), (Some(7), Some(0)));
}
