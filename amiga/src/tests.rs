//! Pictures and timings worked out from the Hardware Reference Manual, made with register writes and copper lists.

use crate::agnus::{self, Owner};
use crate::board::{Access, Board, WIDTH};
use crate::chip::Chip;
use crate::denise::{self, Denise};
use crate::reg::*;
use crate::accelerator::Accelerator;
use crate::trace::Trace;

mod blits;
mod cia;
mod machine;
mod paula;
mod states;

/// The memory a system has found, as its own list of it says: where each piece starts and ends, and what's free.
pub(crate) fn memory_list(machine: &impl crate::debug::Debugged) -> Vec<(u32, u32, u32)> {
    let long = |at: u32| (0..4).fold(0, |all, n| all << 8 | u32::from(machine.look(at + n).unwrap_or(0)));
    let mut at = long(long(4) + 0x142);
    let mut all = Vec::new();
    while long(at) != 0 && all.len() < 16 {
        all.push((long(at + 20) & !0xFFFF, long(at + 24), long(at + 28)));
        at = long(at);
    }
    all
}

pub(crate) fn say_memory(machine: &impl crate::debug::Debugged) {
    for (from, to, free) in memory_list(machine) {
        println!("memory {from:08X} to {to:08X}: {} KB, {} free", (to - from) >> 10, free >> 10);
    }
}

/// The accelerator the machines run by hand are to have: `AMIGA_ACCELERATOR`, its megahertz or "unlimited", after 68040-, 68060-
/// or 68lc060- for one of those.
pub(crate) fn accelerator() -> Option<Accelerator> {
    use crate::accelerator::{Chip, Speed};
    let name = std::env::var("AMIGA_ACCELERATOR").ok()?;
    let (chip, speed) = name.split_once('-').unwrap_or(("68030", &name));
    let chip = match chip {
        "68040" => Chip::M68040,
        "68060" => Chip::M68060,
        "68lc060" => Chip::M68Lc060,
        _ => Chip::M68030,
    };
    Some(Accelerator { chip, speed: speed.parse().map_or(Speed::Unlimited, Speed::At) })
}

/// With `AMIGA_MMU` in the environment, has every access go through the MMU, to where it was going anyway. The
/// tables are only a root pointer, whose pages are each remembered like any others.
pub(crate) fn through_the_mmu(cpu: &mut limoniter_m68030::Cpu) {
    if std::env::var("AMIGA_MMU").is_ok() {
        cpu.state.model = limoniter_m68030::Model::M68030;
        cpu.state.mmu.crp = 0x7FFF_0001_0000_0000;
        cpu.state.mmu.tc = 0x80C0_8840;
        cpu.mmu_changed();
    }
}

const LIST: u32 = 0x1000;
const PICTURE: u32 = 0x8000;

/// A board with a copper list, started at the top of a frame with the DMA asked for.
fn board(list: &[u16], dma: u16) -> Board {
    let mut board = Board::new(false, 512);
    put(&mut board, LIST, list);
    set(&mut board, &[(COP1LCH, (LIST >> 16) as u16), (COP1LCL, LIST as u16)]);
    board.frame();
    set(&mut board, &[(DMACON, SETCLR | DMAEN | dma)]);
    board.frame();
    board
}

fn put(board: &mut Board, at: u32, words: &[u16]) {
    let at = at as usize / 2;
    board.memory[at..at + words.len()].copy_from_slice(words);
}

fn set(board: &mut Board, registers: &[(u16, u16)]) {
    for &(register, data) in registers {
        board.access(Access::WriteRegister(register, data));
    }
}

/// An ordinary screen's registers: 320 or 640 across from $81, 256 lines from $2C.
fn screen(con0: u16) -> Vec<u16> {
    let (first, last) = if con0 & HIRES != 0 { (0x3C, 0xD4) } else { (0x38, 0xD0) };
    let mut list = vec![DIWSTRT, 0x2C81, DIWSTOP, 0x2CC1, DDFSTRT, first, DDFSTOP, last, BPLCON0, con0, BPLCON1, 0, BPLCON2, 0x24, BPL1MOD, 0, BPL2MOD, 0];
    for plane in 0..planes(con0) {
        let at = PICTURE + u32::from(plane) * 0x3000;
        list.extend([BPLPT + u16::from(plane) * 4, (at >> 16) as u16, BPLPT + u16::from(plane) * 4 + 2, at as u16]);
    }
    list
}

const END: [u16; 2] = [0xFFFF, 0xFFFE];

/// What has each clock of a line, by a letter: the planes by number, S a sprite, C the copper, R refresh, . nobody.
fn owners(board: &mut Board, line: u16) -> String {
    while board.agnus.beam() != (line, 0) {
        board.clock(None);
    }
    (0..227)
        .map(|_| match board.clock(None).1.agnus_out.owner {
            Owner::Free => '.',
            Owner::Refresh => 'R',
            Owner::Copper => 'C',
            Owner::Blitter => 'B',
            Owner::Disk => 'D',
            Owner::Audio(_) => 'A',
            Owner::Sprite(_) => 'S',
            Owner::Bitplane(i) => char::from(b'1' + i),
        })
        .collect()
}

#[test]
fn a_pal_frame_is_313_lines_of_227_clocks_and_an_ntsc_one_263() {
    for (ntsc, lines) in [(false, 313), (true, 263)] {
        let mut board = Board::new(ntsc, 512);
        board.frame();
        let began = board.clocks;
        board.frame();
        assert_eq!(board.clocks - began, lines * 227);
    }
    // Interlaced, long and short frames take turns.
    let mut board = Board::new(false, 512);
    set(&mut board, &[(BPLCON0, 4)]);
    board.frame();
    let began = board.clocks;
    board.frame();
    board.frame();
    assert_eq!(board.clocks - began, 625 * 227);
}

#[test]
fn bitplanes_are_fetched_in_the_manuals_order() {
    let mut list = screen(0x6200);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN);
    let line = owners(&mut b, 100);
    assert_eq!(&line[..8], ".R.R.R..");
    assert_eq!(&line[0x38..0x40], ".462.351");
    assert_eq!(line.matches('1').count(), 20);
    assert_eq!(line.rfind('1'), Some(0xD7));
    assert_eq!(&line[226..], "R");
    assert!(!owners(&mut b, 0x2B).contains('1') && owners(&mut b, 0x2C).contains('1'), "from the window's first line");
    assert!(owners(&mut b, 0x12B).contains('1') && !owners(&mut b, 0x12C).contains('1'), "to its last");
    // High resolution has no clocks to spare with four planes.
    let mut list = screen(0xC200);
    list.extend(END);
    let line = owners(&mut board(&list, COPEN | BPLEN), 100);
    assert_eq!(&line[0x3C..0x44], "42314231");
    assert_eq!(line.matches('1').count(), 40);
    assert_eq!(&line[0xD8..0xDC], "4231", "the last unit begins at DDFSTOP");
}

#[test]
fn a_picture_starts_at_the_windows_corner_and_ends_at_its_other() {
    for con0 in [0x1200, 0x9200] {
        let mut list = screen(con0);
        list.extend([COLOR00, 0x005, COLOR00 + 2, 0xFA0]);
        list.extend(END);
        let mut b = board(&list, COPEN | BPLEN);
        let across = if con0 & HIRES != 0 { 40 } else { 20 };
        // The first and last pixels of every line, and the whole of the first.
        for line in 0..256 {
            let at = PICTURE as usize / 2 + line * across;
            b.memory[at] = if line == 0 { 0xFFFF } else { 0x8000 };
            b.memory[at + across - 1] = 1;
        }
        b.frame();
        b.frame();
        let wide = if con0 & HIRES != 0 { 2 } else { 4 };
        let row = |line: usize| &b.picture[line * crate::board::WIDTH..][..crate::board::WIDTH];
        for line in [0x2D, 0x80, 0x12B] {
            let lit: Vec<usize> = row(line).iter().enumerate().filter(|(_, c)| **c == 0xFA0).map(|(x, _)| x).collect();
            let expected: Vec<usize> = (0x81 * 4..0x81 * 4 + wide).chain(0x1C1 * 4 - wide..0x1C1 * 4).collect();
            assert_eq!(lit, expected, "line {line:#x}, BPLCON0 {con0:#x}");
        }
        assert_eq!(row(0x2C).iter().filter(|c| **c == 0xFA0).count(), 16 * wide + wide);
        assert!(!row(0x2B).contains(&0xFA0) && !row(0x12C).contains(&0xFA0));
        assert_eq!(b.pixel(0x2B, 0x100), 0x005);
        assert_eq!(b.pixel(10, 0x100), 0, "black in the vertical blank");
    }
}

#[test]
fn scrolling_moves_each_playfield_by_its_own_pixels() {
    let mut list = screen(0x2600);
    list.extend([BPLCON1, 0x00F3, COLOR00 + 2, 0x111, COLOR00 + 18, 0x999]);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN);
    b.memory[PICTURE as usize / 2] = 0x8000;
    b.memory[(PICTURE as usize + 0x3000) / 2] = 0x8000;
    b.frame();
    b.frame();
    let found = |colour| (0x70..0x1D0).filter(|&x| b.pixel(0x2C, x) == colour).collect::<Vec<_>>();
    assert_eq!(found(0x111), [0x81 + 3]);
    assert_eq!(found(0x999), [0x81 + 15]);
}

#[test]
fn a_move_takes_four_clocks_and_a_wait_six() {
    // Free of everything else, each colour the copper puts lasts eight low resolution pixels.
    let mut list = vec![0x5001, 0xFFFE];
    for colour in 1..=8 {
        list.extend([COLOR00, colour]);
    }
    list.extend([0x5181, 0xFFFE, COLOR00, 0xABC]);
    list.extend(END);
    let mut b = board(&list, COPEN);
    b.frame();
    let start = (0..450).find(|&x| b.pixel(0x50, x) == 1).unwrap();
    for colour in 1..8 {
        assert!((0..8).all(|i| b.pixel(0x50, start + (colour - 1) * 8 + i) == colour as u16), "colour {colour}");
    }
    let clocks = owners(&mut b, 0x51);
    // The wait's match, then a MOVE's two words on the next two even clocks.
    assert_eq!(&clocks[0x80..0x86], "..C.C.", "{clocks}");
    // A WAIT for what has gone by costs its two words and a turn to find that out.
    let mut b = board(&[&[0x5001, 0xFFFE, 0x4001, 0xFFFE, COLOR00, 7][..], &END].concat(), COPEN);
    b.frame();
    assert_eq!(&owners(&mut b, 0x50)[..16], ".RCRCR..C.C.C.C.");
}

#[test]
fn the_copper_skips_jumps_and_is_kept_from_the_low_registers() {
    // Past line $60 the SKIP leaves out the move that would undo the first.
    let list = [&[0x6001, 0xFFFE, COLOR00, 0x111, 0x5001, 0xFFFF, COLOR00, 0x222, COLOR00 + 2, 0x333][..], &END].concat();
    let mut b = board(&list, COPEN);
    b.frame();
    assert_eq!(b.pixel(0x70, 0x100), 0x111);
    let list = [&[0x6001, 0xFFFE, COLOR00, 0x111, 0x7001, 0xFFFF, COLOR00, 0x222][..], &END].concat();
    let mut b = board(&list, COPEN);
    b.frame();
    assert_eq!(b.pixel(0x70, 0x100), 0x222);
    // A jump to the second list.
    let mut b = board(&[COP2LCH, 0, COP2LCL, 0x2000, COPJMP2, 0, COLOR00, 0x444], COPEN);
    put(&mut b, 0x2000, &[&[COLOR00, 0x555][..], &END].concat());
    b.frame();
    b.frame();
    assert_eq!(b.pixel(0x70, 0x100), 0x555);
    // A write below $080 stops it for the frame, unless COPCON lets it.
    let list = [&[COLOR00, 0x666, 0, 0, COLOR00, 0x777][..], &END].concat();
    let mut b = board(&list, COPEN);
    b.frame();
    assert_eq!(b.pixel(0x70, 0x100), 0x666);
    set(&mut b, &[(COPCON, 2)]);
    b.frame();
    b.frame();
    assert_eq!(b.pixel(0x70, 0x100), 0x777);
}

#[test]
fn the_copper_waits_below_line_255() {
    let list = [&[COLOR00, 0x001, 0xFFDF, 0xFFFE, 0x1001, 0xFFFE, COLOR00, 0xF00][..], &END].concat();
    let mut b = board(&list, COPEN);
    b.frame();
    assert_eq!((b.pixel(0x10F, 0x100), b.pixel(0x110, 0x100)), (0x001, 0xF00));
}

#[test]
fn a_sprite_is_fetched_from_its_list_and_drawn_behind_and_before_the_planes() {
    let mut list = screen(0x1200);
    for n in 0..8 {
        let at = if n == 0 { 0x6000 } else { 0x6100u16 };
        list.extend([SPRPT + n * 4, 0, SPRPT + n * 4 + 2, at]);
    }
    list.extend([COLOR00 + 2, 0x0F0, COLOR00 + 34, 0xF00, COLOR00 + 36, 0x00F]);
    let order = list.len();
    list.extend([BPLCON2, 0x24]);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN | SPREN);
    // Two lines of 16 pixels from line $50, 50 pixels into the window, then used again lower down.
    put(&mut b, 0x6000, &[0x5059, 0x5201, 0xF000, 0x00F0, 0xFFFF, 0x0000, 0x7059, 0x7101, 0x8000, 0, 0, 0]);
    b.frame();
    b.frame();
    let x = 0x59 * 2 + 1;
    let line = |b: &Board, line: usize| (0..16).map(|i| b.pixel(line, x + i)).collect::<Vec<_>>();
    assert_eq!(line(&b, 0x50), [&[0xF00; 4][..], &[0; 4], &[0x00F; 4], &[0; 4]].concat());
    assert_eq!(line(&b, 0x51), [0xF00; 16]);
    assert_eq!(line(&b, 0x52), [0; 16]);
    assert_eq!(b.pixel(0x4F, x), 0);
    assert_eq!((b.pixel(0x70, x), b.pixel(0x71, x)), (0xF00, 0), "used again");
    // With the plane solid there, BPLCON2 says which is in front.
    for word in &mut b.memory[PICTURE as usize / 2..][..20 * 256] {
        *word = 0xFFFF;
    }
    b.frame();
    assert_eq!(b.pixel(0x51, x), 0xF00);
    b.memory[LIST as usize / 2 + order + 1] = 0;
    b.frame();
    b.frame();
    assert_eq!(b.pixel(0x51, x), 0x0F0);
    let clocks = owners(&mut b, 0x51);
    assert_eq!(clocks.match_indices('S').map(|(at, _)| at).collect::<Vec<_>>(), [0x15, 0x17]);
}

#[test]
fn what_runs_into_what_is_in_clxdat_until_its_read() {
    // Sprite 0, sprite 2 wherever it's asked for, and plane 1 all of one kind.
    let made = |third: u16, con: u16, plane: u16| {
        let mut list = screen(0x1200);
        for n in 0..8 {
            let at = [0x6000, 0x6100, third, 0x6100, 0x6100, 0x6100, 0x6100, 0x6100][usize::from(n)];
            list.extend([SPRPT + n * 4, 0, SPRPT + n * 4 + 2, at]);
        }
        list.extend([CLXCON, con]);
        list.extend(END);
        let mut b = board(&list, COPEN | BPLEN | SPREN);
        put(&mut b, 0x6000, &[0x5059, 0x5100, 0xFF00, 0, 0, 0]);
        put(&mut b, 0x6040, &[0x505C, 0x5100, 0xFF00, 0, 0, 0]);
        put(&mut b, 0x6060, &[0x5069, 0x5100, 0xFF00, 0, 0, 0]);
        b.memory[PICTURE as usize / 2..][..20 * 256].fill(plane);
        b.frame();
        // What the frames before had is forgotten as it's read.
        b.access(Access::ReadRegister(CLXDAT));
        b.frame();
        let first = b.access(Access::ReadRegister(CLXDAT)).0;
        assert_eq!(b.access(Access::ReadRegister(CLXDAT)).0 & 0x7E00, 0, "read, and gone");
        first
    };
    // Only plane 1 looked at, and to be set. Nothing's there, so the even planes, which aren't looked at, count alone.
    let one = 0x0041;
    assert_eq!(made(0x6060, one, 0), 0x8000 | 0x20 | 0x40);
    // Sprite 2 reaches 0; and the plane's under both.
    assert_eq!(made(0x6040, one, 0), 0x8000 | 0x200 | 0x20 | 0x40);
    assert_eq!(made(0x6040, one, 0xFFFF), 0x8000 | 0x200 | 0x20 | 0x40 | 0x2 | 0x4 | 1);
}

#[test]
fn a_sprite_never_starts_in_the_blank() {
    let mut list = screen(0x1200);
    for n in 0..8 {
        list.extend([SPRPT + n * 4, 0, SPRPT + n * 4 + 2, if n == 0 { 0x6000 } else { 0x6100u16 }]);
    }
    list.extend([COLOR00 + 34, 0xF00]);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN | SPREN);
    // Its list doesn't end as it should: the next control words say line 7, which is before the next frame's are read.
    put(&mut b, 0x6000, &[0x5059, 0x5201, 0xFFFF, 0, 0xFFFF, 0, 0x07C0, 0, 0xFFFF, 0, 0xFFFF, 0]);
    let x = 0x59 * 2 + 1;
    b.frame();
    for _ in 0..3 {
        b.frame();
        assert_eq!([0x1A, 0x30, 0x4F, 0x50, 0x51, 0x52].map(|line| b.pixel(line, x)), [0, 0, 0, 0xF00, 0xF00, 0]);
    }
}

#[test]
fn half_brite_and_hold_and_modify_make_their_colours() {
    for (con0, words, expected) in [
        // Colour 1 and the same halved.
        (0x6200, [0xC000, 0, 0, 0, 0, 0x4000], [0xEA6, 0x753, 0x000]),
        // Colour 1, then its red made 4, its green 2 and its blue 8 in turn.
        (0x6A00, [0x8000, 0x2000, 0x4000, 0x1000, 0x3000, 0x6000], [0xEA6, 0x4A6, 0x426]),
    ] {
        let mut list = screen(con0);
        list.extend([COLOR00 + 2, 0xEA6]);
        list.extend(END);
        let mut b = board(&list, COPEN | BPLEN);
        for (plane, word) in words.into_iter().enumerate() {
            b.memory[(PICTURE as usize + plane * 0x3000) / 2] = word;
        }
        b.frame();
        b.frame();
        assert_eq!([0, 1, 2].map(|i| b.pixel(0x2C, 0x81 + i)), expected);
        if con0 & HAM != 0 {
            assert_eq!(b.pixel(0x2C, 0x81 + 3), 0x428);
        }
    }
}

#[test]
fn the_processor_waits_for_the_chips() {
    let mut list = screen(0xC200);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN);
    let mut at = |h| {
        while b.agnus.beam() != (100, h) {
            b.clock(None);
        }
        b.access(Access::ReadMemory(0)).1
    };
    // Four high resolution planes leave it nothing until the line's fetching is done; the frame's next time round.
    assert_eq!(at(0x20), 1);
    assert_eq!(at(0x3C), 0xDC - 0x3C + 1);
    assert_eq!(b.access(Access::ReadRegister(VHPOSR)).0 >> 8, 100);
}

#[test]
fn a_chip_played_its_recorded_pins_does_the_same_again() {
    let mut list = screen(0x3200);
    list.extend([COLOR00 + 2, 0x0F0]);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN);
    b.memory[PICTURE as usize / 2..][..4000].iter_mut().enumerate().for_each(|(i, w)| *w = (i * 0x9E37) as u16);
    b.frame();
    let (mut agnus, mut denise) = (b.agnus, b.denise);
    let mut trace = Trace::new::<agnus::In, agnus::Out>(Vec::new()).unwrap();
    for _ in 0..60 * 227 {
        let seen = b.clock(None).1;
        assert_eq!(agnus.out(), seen.agnus_out);
        assert_eq!(denise.out(), seen.denise_out);
        agnus.clock(&seen.agnus_in);
        Denise::clock(&mut denise, &denise::In { rga: seen.agnus_in.rga, data: seen.agnus_in.data });
        trace.clock(&seen.agnus_in, &seen.agnus_out).unwrap();
    }
    let text = String::from_utf8(trace.finish()).unwrap();
    assert!(text.starts_with("// in:rga[9] in:data[16] in:waiting[1] in:audio_turns[4] in:audio_restarts[4] in:disk_turn[1] in:disk_writes[1] out:rga[9] out:address[21] out:read[1] out:write[1] out:data_out[16] out:keep[1] out:bus_free[1] out:vertical_blank[1] out:blitter_done[1]\n"));
    assert_eq!(text.lines().count(), 60 * 227 + 1);
    assert_eq!(text.lines().nth(1), Some("08c 008e 0 0 0 0 0 08c 001000 1 0 0000 0 0 1 0"));
}

/// `cargo test --release -p limoniter-amiga -- --ignored --nocapture how_fast`
#[test]
#[ignore]
fn how_fast_a_full_screen_is_made() {
    let mut list = screen(0x6200);
    list.extend(END);
    let mut b = board(&list, COPEN | BPLEN | SPREN);
    let began = std::time::Instant::now();
    for _ in 0..100 {
        b.frame();
    }
    println!("{:.0} frames a second", 100.0 / began.elapsed().as_secs_f64());
}

/// A long blit begun before a line's WAIT, or none: the clock of the copper's first turn after it, and the board.
fn waiting_in_a_blit(blit: bool, list: &[u16]) -> (Board, Option<u16>) {
    let mut board = board(list, COPEN | BLTEN | BLTPRI);
    while board.agnus.beam() != (98, 0) {
        board.clock(None);
    }
    if blit {
        // A to D, which leaves no clock over: 200 lines of 32 words.
        set(&mut board, &[(BLTCON0, 0x09F0), (BLTCON1, 0), (BLTCPT + 8, 1), (BLTCPT + 10, 0), (BLTCPT + 12, 2), (BLTCPT + 14, 0), (BLTSIZE, 200 << 6 | 32)]);
    }
    let first = owners(&mut board, 100).find('C').map(|at| at as u16);
    (board, first)
}

/// A demo's logo slipped sideways when a blit made the copper late for it.
#[test]
fn the_blitter_never_makes_the_copper_late() {
    let list = [&[0x6441, 0xFFFE, COLOR00, 0xF00], &END[..]].concat();
    let (_, alone) = waiting_in_a_blit(false, &list);
    let (board, busy) = waiting_in_a_blit(true, &list);
    assert!(board.agnus.read(DMACONR).unwrap() & 0x4000 != 0, "the blit's still going");
    assert_eq!((alone, busy), (Some(0x42), Some(0x42)));
}

#[test]
fn the_copper_waits_for_the_blitter_if_asked_to() {
    // Line 100, and the blitter done.
    let list = [&[0x6401, 0x7FFE, COLOR00, 0xF00], &END[..]].concat();
    assert!(waiting_in_a_blit(false, &list).1.is_some());
    let (mut board, busy) = waiting_in_a_blit(true, &list);
    assert_eq!(busy, None);
    let mut done = None;
    for _ in 0..227 * 200 {
        let owner = board.clock(None).1.agnus_out.owner;
        if done.is_none() && board.agnus.read(DMACONR).unwrap() & 0x4000 == 0 {
            done = Some(board.clocks);
        }
        if owner == Owner::Copper {
            assert!(done.is_some_and(|at| board.clocks - at < 8), "straight after it: {done:?}, {}", board.clocks);
            return;
        }
    }
    panic!("it never went on");
}

/// A demo's scroller never showed: its window opens at the very first line and place, and shuts beyond the last.
#[test]
fn a_window_can_open_at_the_top_left_corner() {
    let mut list = screen(0x1000);
    for pair in list.as_chunks_mut::<2>().0 {
        match pair[0] {
            DIWSTRT => pair[1] = 0x0002,
            DIWSTOP => pair[1] = 0x3FFF,
            _ => {}
        }
    }
    let list = [&list, &[COLOR00, 0x00F, COLOR00 + 2, 0xF00][..], &END].concat();
    let mut board = board(&list, COPEN | BPLEN);
    let picture = vec![0xFFFF; 320 * 20];
    put(&mut board, PICTURE, &picture);
    board.frame();
    board.frame();
    assert!(owners(&mut board, 100).contains('1'), "the picture's fetched");
    board.frame();
    let across: Vec<u16> = (0..WIDTH / 4).map(|x| board.pixel(100, x)).collect();
    assert!(across.contains(&0xF00), "and shown");
    // An ordinary window still shuts at the top, if its stop was never reached.
    set(&mut board, &[(DMACON, COPEN), (DIWSTRT, 0x2C81), (DIWSTOP, 0x3FC1)]);
    board.frame();
    assert!(!owners(&mut board, 20).contains('1'));
}

/// Vector balls came out as streaks: a line's words and its pointers' steps with the widest fetch there is.
#[test]
fn the_widest_fetch_takes_every_word_and_the_modulo_once() {
    for (start, stop, words) in [(0x30, 0xD8, 22), (0x38, 0xD0, 20), (0x28, 0xD8, 23), (0x20, 0xD8, 24), (0x18, 0xD8, 25), (0x30, 0xFF, 22)] {
        let mut list = screen(0x4200);
        for pair in list.as_chunks_mut::<2>().0 {
            match pair[0] {
                DDFSTRT => pair[1] = start,
                DDFSTOP => pair[1] = stop,
                BPL1MOD | BPL2MOD => pair[1] = 6,
                _ => {}
            }
        }
        let mut board = board(&[&list, &END[..]].concat(), COPEN | BPLEN);
        while board.agnus.beam() != (100, 0) {
            board.clock(None);
        }
        let before = board.agnus.planes;
        let line = owners(&mut board, 100);
        for (i, name) in ['1', '2', '3', '4'].into_iter().enumerate() {
            assert_eq!(line.matches(name).count(), words, "{start:x} to {stop:x}: {line}");
            assert_eq!(board.agnus.planes[i] - before[i], words as u32 * 2 + 6, "plane {name}, {start:x} to {stop:x}: {line}");
        }
    }
}

/// A demo switched the copper off, gave it a list and switched it on with no jump, two frames later and halfway down.
#[test]
fn a_copper_switched_on_starts_on_the_list_it_has_by_then() {
    let mut board = board(&[&[COLOR00, 0xF00], &END[..]].concat(), COPEN);
    put(&mut board, 0x2000, &[&[COLOR00, 0x0F0], &END[..]].concat());
    set(&mut board, &[(DMACON, COPEN)]);
    board.frame();
    board.frame();
    while board.agnus.beam() != (150, 0) {
        board.clock(None);
    }
    set(&mut board, &[(COLOR00, 0x00F), (COP1LCL, 0x2000), (DMACON, SETCLR | COPEN)]);
    while board.agnus.beam() != (160, 0) {
        board.clock(None);
    }
    assert_eq!(board.pixel(155, 60), 0x0F0);
}

#[test]
fn a_genlock_is_told_where_the_background_is() {
    use crate::denise::ZD;
    // One plane, its first word all ones, and a border.
    let list = [screen(0x1200), vec![COLOR00, 0x005, COLOR00 + 2, 0x8F00], END.to_vec()].concat();
    let shown = |more: &[(u16, u16)], genlock: bool| {
        let mut list = list[..list.len() - 2].to_vec();
        list.extend(more.iter().flat_map(|&(register, data)| [register, data]));
        list.extend(END);
        let mut board = board(&list, COPEN | BPLEN);
        board.memory[PICTURE as usize / 2..][..0x1800].fill(0xFF00);
        (board.agnus.genlock, board.denise.genlock) = (genlock, genlock);
        board.frame();
        board.frame();
        // A pixel of the picture's, one of its background, and the border.
        [0x85, 0x8D, 0x70].map(|x| board.pixel(100, x))
    };
    assert_eq!(shown(&[], false), [0xF00, 0x005, 0x005]);
    assert_eq!(shown(&[], true), [0xF00, 0x005 | ZD, 0x005 | ZD]);
    // The border kept from it; by the colour registers' own bit; by a plane; and not at all.
    assert_eq!(shown(&[(BPLCON0, 0x1201), (BPLCON3, 0x10)], true), [0xF00, 0x005 | ZD, 0x005]);
    assert_eq!(shown(&[(BPLCON2, 0x424)], true), [0xF00 | ZD, 0x005, 0x005]);
    assert_eq!(shown(&[(BPLCON2, 0x824)], true), [0xF00 | ZD, 0x005, 0x005]);
    assert_eq!(shown(&[(BPLCON0, 0x1201), (BPLCON3, 4)], true), [0xF00, 0x005, 0x005]);
}

#[test]
fn the_beam_goes_by_a_genlock_only_if_theres_one() {
    let mut board = board(&END, 0);
    set(&mut board, &[(BPLCON0, 0x200 | ERSY)]);
    let places = |board: &mut Board| (0..50).map(|_| board.access(Access::ReadRegister(VHPOSR)).0 & 0xFF).collect::<std::collections::BTreeSet<_>>().len();
    assert_eq!(places(&mut board), 1);
    board.agnus.genlock = true;
    assert!(places(&mut board) > 20);
}
