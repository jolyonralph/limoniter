//! There's no AAA to compare with, so these hold the chips to what the document says, and the blitter to a slow and
//! plain version of the same work.

use super::board::{Access, Board};
use super::reg::*;
use crate::reg::*;

fn board() -> Board {
    let mut board = Board::new(false, 4);
    board.start_monitor();
    board
}

fn set(board: &mut Board, rga: u16, data: u32) {
    board.access(Access::WriteRegister(rga, data));
}

fn get(board: &mut Board, rga: u16) -> u32 {
    board.access(Access::ReadRegister(rga))[0]
}

fn random(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

/// A window of 640 by 200 at line 44, whose picture is at $100000, of a kind with so many bits a pixel.
fn screen(board: &mut Board, mode: u32, planes: u32) {
    set(board, DIWSTRTX, 44 << 16 | 258);
    set(board, DIWSTOPX, 244 << 16 | 898);
    // The document's rule for chunky pixels: 40 before the window, and 32 less than the line's length on.
    let start = 258 - 40;
    let place = |h: u32| h >> 2 & 0x1FF | (h >> 1 & 1) << 15;
    set(board, DDFSTRT, place(start));
    set(board, DDFSTOP, place(start + 640 - 32));
    set(board, BPLCON3, mode << 12);
    set(board, BPLCON0, 0x8000 | (planes & 7) << 12 | (planes >> 3) << 4 | 1);
    set(board, BPL1MOD, 0);
    set(board, BPL2MOD, 0);
}

/// Runs a frame with the pointers put back at its start, and leaves its picture.
fn show(board: &mut Board, pointers: &[(usize, u32)]) {
    set(board, DMACONX, SETCLRX | 0x300);
    for _ in 0..2 {
        board.frame();
        for &(plane, at) in pointers {
            set(board, if plane < 6 { BPLPTX + plane as u16 * 4 } else { BPL7PT + (plane as u16 - 6) * 4 }, at);
        }
    }
    board.frame();
}

const AT: u32 = 0x10_0000;

#[test]
fn the_beam_has_the_televisions_rate() {
    let mut board = board();
    board.frame();
    let start = board.busclks;
    for _ in 0..10 {
        board.frame();
    }
    // 313 lines of 908 pixels at the native rate, which is the bus's.
    let each = (board.busclks - start) / 10;
    assert!(each.abs_diff(313 * 908) < 8, "{each}");
    assert_eq!((board.frame.width, board.frame.height, board.frame.top), (908 + 22 - 0xAE, 313 - 25, 25));
}

#[test]
fn a_genlock_is_told_where_the_background_is() {
    use super::monica::ZD;
    let shown = |mode: u32, planes: u32, long: u32, more: &[(u16, u32)], genlock: bool| {
        let mut board = board();
        screen(&mut board, mode, planes);
        set(&mut board, COLORNW, 0x00_0005);
        set(&mut board, COLORNW + 4, 0x80FF_0000);
        for &(register, data) in more {
            set(&mut board, register, data);
        }
        board.memory[AT as usize / 4..][..0x2_0000].fill(long);
        (board.andrea.genlock, board.monica.genlock) = (genlock, genlock);
        show(&mut board, &[(0, AT)]);
        // Two pixels side by side, and the border.
        [258 + 64, 258 + 65, 200].map(|x| board.pixel(100, x))
    };
    // A byte a pixel: colour 1, then the background.
    let bytes = 0x0100_0100;
    assert_eq!(shown(5, 8, bytes, &[], false), [0xFF_0000, 5, 5]);
    assert_eq!(shown(5, 8, bytes, &[], true), [0xFF_0000, 5 | ZD, 5 | ZD]);
    assert_eq!(shown(5, 8, bytes, &[(BPLCON2, 0x424)], true), [0xFF_0000 | ZD, 5, 5]);
    assert_eq!(shown(5, 8, bytes, &[(BPLCON3, 5 << 12 | 0x10)], true), [0xFF_0000, 5 | ZD, 5]);
    // Sixteen bits: a pixel has a bit of its own for it.
    assert_eq!(shown(2, 16, 0xFC00_7C00, &[], true)[..2], [0xF8_0000 | ZD, 0xF8_0000]);
}

#[test]
fn nothing_shows_until_the_monitor_is_set_up() {
    let mut board = Board::new(false, 4);
    set(&mut board, COLORNW, 0xFFFFFF);
    board.frame();
    board.frame();
    assert!(board.picture.iter().all(|&pixel| pixel == 0));
    board.start_monitor();
    board.frame();
    board.frame();
    assert_eq!(board.pixel(100, 400), 0xFFFFFF);
}

#[test]
fn chunky_pixels() {
    let mut board = board();
    let mut seed = 1;
    let words: Vec<u16> = (0..640 * 200).map(|_| random(&mut seed) as u16).collect();
    for (i, &word) in words.iter().enumerate() {
        board.put_word(AT + i as u32 * 2, word);
    }
    screen(&mut board, 2, 1);
    show(&mut board, &[(0, AT)]);
    for (x, y) in [(0, 0), (1, 0), (639, 0), (0, 199), (639, 199), (317, 101)] {
        let word = u32::from(words[y * 640 + x]);
        let expected = (word >> 10 & 31) << 19 | (word >> 5 & 31) << 11 | (word & 31) << 3;
        assert_eq!(board.pixel(44 + y, 258 + x), expected, "at {x}, {y}");
    }
    assert_eq!(board.pixel(44, 257), 0);
    assert_eq!(board.pixel(44, 898), 0);
    assert_eq!(board.pixel(244, 400), 0);
}

#[test]
fn half_chunky_pixels_go_through_the_colours() {
    let mut board = board();
    for i in 0..256 {
        set(&mut board, COLORNW + i * 4, (u32::from(i) * 0x01_0203) & 0xFF_FFFF);
    }
    for i in 0..640 * 50 {
        board.memory[(AT / 4 + i) as usize] = (0..4).fold(0, |long, x| (long << 8) | ((i * 4 + x) % 251));
    }
    screen(&mut board, 5, 1);
    show(&mut board, &[(0, AT)]);
    for (x, y) in [(0, 0), (5, 0), (639, 7), (100, 199)] {
        let index = (y * 640 + x) as u32 % 251;
        assert_eq!(board.pixel(44 + y, 258 + x), (index * 0x01_0203) & 0xFF_FFFF, "at {x}, {y}");
    }
    assert_eq!(get(&mut board, COLORNR + 5 * 4), 5 * 0x01_0203);
}

#[test]
fn hybrid_pixels_have_a_plane_for_each_gun() {
    let mut board = board();
    let gun = |plane: u32, x: u32, y: u32| (x * (plane + 3) + y * 7 + plane * 50) & 0xFF;
    for plane in 0..3 {
        for i in 0..640 * 50 {
            let at = (AT + plane * 0x2_0000) / 4 + i;
            board.memory[at as usize] = (0..4).fold(0, |long, x| long << 8 | gun(plane, (i * 4 + x) % 640, i * 4 / 640));
        }
    }
    screen(&mut board, 1, 5);
    show(&mut board, &[(4, AT), (2, AT + 0x2_0000), (0, AT + 0x4_0000)]);
    for (x, y) in [(0, 0), (3, 1), (4, 1), (9, 1), (639, 199)] {
        assert_eq!(board.pixel(44 + y as usize, 258 + x as usize), gun(0, x, y) << 16 | gun(1, x, y) << 8 | gun(2, x, y), "at {x}, {y}");
    }
}

#[test]
fn ham10_changes_all_eight_bits_of_a_gun() {
    let mut board = board();
    for i in 0..256 {
        set(&mut board, COLORNW + i * 4, (u32::from(i) * 0x01_0203) & 0xFF_FFFF);
    }
    let mut seed = 9;
    let codes: Vec<u32> = (0..640 * 200).map(|_| random(&mut seed) >> 7 & 0x3FF).collect();
    for (i, &code) in codes.iter().enumerate() {
        for plane in 0..10 {
            board.memory[(AT as usize + plane * 0x4000) / 4 + i / 32] |= (code >> plane & 1) << (31 - i % 32);
        }
    }
    screen(&mut board, 0, 10);
    // More than eight planes have their first pixel 34 from the fetch's beginning.
    let place = |h: u32| h >> 2 & 0x1FF | (h >> 1 & 1) << 15;
    set(&mut board, DDFSTRT, place(258 - 34));
    set(&mut board, DDFSTOP, place(258 - 34 + 640 - 32));
    set(&mut board, BPLCON0, 0x8000 | 2 << 12 | 1 << 4 | u32::from(HAM8) | 1);
    let pointers: Vec<(usize, u32)> = (0..10).map(|plane| (plane, AT + plane as u32 * 0x4000)).collect();
    show(&mut board, &pointers);
    for y in [0, 77, 199] {
        // By the document's table: 0 is a colour, and 1, 2 and 3 are blue, red and green.
        let mut colour = 0;
        for x in 0..640 {
            let (what, value) = (codes[y * 640 + x] & 3, codes[y * 640 + x] >> 2);
            colour = match what {
                0 => (value * 0x01_0203) & 0xFF_FFFF,
                1 => colour & 0xFF_FF00 | value,
                2 => colour & 0x00_FFFF | value << 16,
                _ => colour & 0xFF_00FF | value << 8,
            };
            assert_eq!(board.pixel(44 + y, 258 + x), colour, "at {x}, {y}");
        }
    }
}

#[test]
fn packed_pixels_hold_two_colours_for_every_sixteen() {
    let mut board = board();
    for i in 0..256 {
        set(&mut board, COLORNW + i * 4, u32::from(i) * 0x01_0101);
    }
    let mut seed = 5;
    let cells: Vec<u32> = (0..160 * 50).map(|_| random(&mut seed)).collect();
    board.memory[AT as usize / 4..][..cells.len()].copy_from_slice(&cells);
    screen(&mut board, 3, 1);
    show(&mut board, &[(0, AT)]);
    for (x, y) in [(0, 0), (1, 1), (6, 3), (639, 199), (322, 66), (37, 4)] {
        let cell = cells[y / 4 * 160 + x / 4];
        let second = cell >> (15 - (y % 4 * 4 + x % 4)) & 1 != 0;
        let index = if second { cell >> 16 & 0xFF } else { cell >> 24 };
        assert_eq!(board.pixel(44 + y, 258 + x), index * 0x01_0101, "at {x}, {y}");
    }
    // Two colours of 24 bits to a cell of twice the size.
    let pairs: Vec<u32> = (0..320 * 50).map(|_| random(&mut seed)).collect();
    board.memory[AT as usize / 4..][..pairs.len()].copy_from_slice(&pairs);
    screen(&mut board, 7, 1);
    show(&mut board, &[(0, AT)]);
    for (x, y) in [(0, 0), (1, 1), (6, 3), (639, 199), (322, 66), (37, 4)] {
        let cell = u64::from(pairs[(y / 4 * 160 + x / 4) * 2]) << 32 | u64::from(pairs[(y / 4 * 160 + x / 4) * 2 + 1]);
        let second = cell >> (15 - (y % 4 * 4 + x % 4)) & 1 != 0;
        assert_eq!(board.pixel(44 + y, 258 + x), if second { cell >> 16 } else { cell >> 40 } as u32 & 0xFF_FFFF, "at {x}, {y}");
    }
}

#[test]
fn an_old_low_resolution_screen_is_where_it_was() {
    let mut board = board();
    for (i, colour) in [0x000, 0xF00, 0x0F0, 0x00F].into_iter().enumerate() {
        set(&mut board, COLOR00 + i as u16 * 2, colour);
    }
    // Plane 1 has the first pixel of each word, and plane 2 the second.
    for i in 0..20 * 256 {
        board.put_word(AT + i * 2, 0x8000);
        board.put_word(AT + 0x4000 + i * 2, 0x4000);
    }
    for (rga, data) in [(DIWSTRT, 0x2C81), (DIWSTOP, 0x2CC1), (DDFSTRT, 0x38), (DDFSTOP, 0xD0), (BPLCON0, 0x2200), (BPL1MOD, 0), (BPL2MOD, 0)] {
        set(&mut board, rga, data);
    }
    show(&mut board, &[(0, AT), (1, AT + 0x4000)]);
    let line = 0x2C;
    let row: Vec<u32> = (0..36).map(|x| board.pixel(line, 0x81 * 2 + x)).collect();
    assert_eq!(row[..6], [0xFF0000, 0xFF0000, 0x00FF00, 0x00FF00, 0, 0]);
    assert_eq!(row[32..], [0xFF0000, 0xFF0000, 0x00FF00, 0x00FF00]);
    assert_eq!(board.pixel(0x12B, 0x81 * 2), 0xFF0000);
    assert_eq!([board.pixel(line - 1, 0x81 * 2), board.pixel(0x12C, 0x81 * 2)], [0, 0]);
}

#[test]
fn a_line_is_fetched_within_its_time_and_an_overrun_is_told() {
    let mut board = board();
    screen(&mut board, 2, 1);
    show(&mut board, &[(0, AT)]);
    assert_eq!(get(&mut board, INTREQRX) & VIDOVR, 0);
    // From video RAM a chunky line of 1280 bytes takes a turn or two of the bus.
    let (mut turns, mut lines) = (0, 0);
    let frames = board.frames;
    while board.frames == frames {
        let (_, out) = board.clock(None);
        turns += u32::from(matches!(out.owner, super::andrea::Owner::Graphics(_)));
        lines += u32::from(matches!(out.owner, super::andrea::Owner::Graphics(_)) && out.longs > 0 && out.address % 1280 == 0);
    }
    assert!(lines > 0 && (200..=400).contains(&turns), "{turns}");
}

/// A bitmap for the blitter's checks: where it is, its width and height in pixels, and bits to a pixel.
#[derive(Clone, Copy)]
struct Map {
    at: u32,
    width: u32,
    bits: u32,
}

impl Map {
    fn get(&self, memory: &[u32], x: u32, y: u32) -> u32 {
        let bit = self.at * 8 + (y * self.width + x) * self.bits;
        memory[bit as usize / 32] << (bit & 31) >> (32 - self.bits)
    }

    fn put(&self, memory: &mut [u32], x: u32, y: u32, value: u32) {
        let bit = self.at * 8 + (y * self.width + x) * self.bits;
        let shift = 32 - self.bits - (bit & 31);
        let mask = !0u32 >> (32 - self.bits) << shift;
        let long = &mut memory[bit as usize / 32];
        *long = *long & !mask | value << shift & mask;
    }
}

const CODES: [(u32, u32); 6] = [(1, 0x08), (2, 0x11), (4, 0x22), (8, 0x43), (16, 0x84), (32, 0x05)];

fn until_done(board: &mut Board) -> u64 {
    let start = board.busclks;
    board.clock(None);
    while get(board, DMACONR) & 1 << 14 != 0 {
        assert!(board.busclks - start < 40_000_000, "the blitter never ended");
        board.clock(None);
    }
    board.busclks - start
}

#[test]
fn copies_by_pixel_match_a_plain_copy() {
    let mut board = board();
    let mut seed = 77;
    for turn in 0..400 {
        let (bits, code) = CODES[(random(&mut seed) % 6) as usize];
        let mut map = |at: u32| Map { at: at + (random(&mut seed) % 8) * 4, width: 100 + random(&mut seed) % 60, bits };
        let (a, b, d) = (map(0x1_0000), map(0x2_0000), map(0x3_0000));
        board.memory[0x1_0000 / 4..0x4_0000 / 4].fill_with(|| random(&mut seed));
        let (width, height) = (1 + random(&mut seed) % 60, 1 + random(&mut seed) % 9);
        let mut point = || (random(&mut seed) % 40, random(&mut seed) % 5);
        let (from, other, to) = (point(), point(), point());
        let logic = [0xF0, 0xCA, 0x3C, 0x5A, 0xFF, 0x80][(random(&mut seed) % 6) as usize];
        let mask = if turn % 3 == 0 { random(&mut seed) } else { !0 };
        let reverse = turn % 2 == 1;
        let bursts = turn % 4 < 2;
        let mut expected = board.memory.clone();
        for y in 0..height {
            for x in 0..width {
                let pixel = |map: &Map, at: (u32, u32)| map.get(&board.memory, at.0 + x, at.1 + y);
                let (p, q, r) = (pixel(&a, from), pixel(&b, other), pixel(&d, to));
                let result = (0..8).filter(|case| logic >> case & 1 != 0).fold(0, |all, case: u32| {
                    all | (if case & 4 != 0 { p } else { !p }) & (if case & 2 != 0 { q } else { !q }) & (if case & 1 != 0 { r } else { !r })
                });
                // The plane mask is a longword's, so what part of it a pixel meets depends on where that is.
                let place = d.at * 8 + ((to.1 + y) * d.width + to.0 + x) * bits;
                let part = mask << (place & 31) >> (32 - bits);
                d.put(&mut expected, to.0 + x, to.1 + y, result & part | r & !part);
            }
        }
        set(&mut board, DMACONX, if bursts { SETCLRX } else { 0 } | BBRSTENX);
        set(&mut board, DMACONX, SETCLRX | 0x240);
        let corner = |at: (u32, u32)| if reverse { (at.0 + width - 1) << 16 | (at.1 + height - 1) } else { at.0 << 16 | at.1 };
        for (rga, data) in [
            (BLTASRCPTX, a.at * 8),
            (BLTBSRCPTX, b.at * 8),
            (BLTDSRCPTX, d.at * 8),
            (BLTASRCWDX, a.width << 16),
            (BLTBSRCWDX, b.width << 16),
            (BLTDSRCWDX, d.width << 16),
            (BLTAORGX, corner(from)),
            (BLTBORGX, corner(other)),
            (BLTDORGX, corner(to)),
            (BLTSIZEX, height << 16 | width),
            (BLTPMSKX, mask),
            (BLTFUNCX, code << 24 | if reverse { 7 } else { 4 } << 12 | 0xF00 | logic),
        ] {
            set(&mut board, rga, data);
        }
        until_done(&mut board);
        let wrong = (0..0x4_0000 / 4).find(|&at| board.memory[at] != expected[at]);
        assert_eq!(wrong, None, "turn {turn}: {bits} bits, {width} by {height}, reverse {reverse}, bursts {bursts}, logic {logic:02X}");
    }
}

#[test]
fn chunky_sums_keep_each_gun_to_itself() {
    let mut board = board();
    set(&mut board, DMACONX, SETCLRX | 0x240);
    board.memory[0x1_0000 / 4] = 0x7C1F_0421;
    board.memory[0x2_0000 / 4] = 0x0421_7FFF;
    for operation in [1, 3, 4, 6, 7] {
        for (rga, data) in [
            (BLTASRCPTX, 0x1_0000 * 8),
            (BLTBSRCPTX, 0x2_0000 * 8),
            (BLTDSRCPTX, 0x3_0000 * 8),
            (BLTAORGX, 0),
            (BLTBORGX, 0),
            (BLTDORGX, 0),
            (BLTPMSKX, !0),
            (BLTSIZEX, 1 << 16 | 2),
            (BLTFUNCX, 0x84 << 24 | 1 << 20 | 1 << 16 | 3 << 12 | 0xB00 | operation),
        ] {
            set(&mut board, rga, data);
        }
        until_done(&mut board);
        let mut parts = 0;
        for shift in [0u32, 5, 10, 16, 21, 26] {
            let (a, b) = (0x7C1F_0421 >> shift & 31, 0x0421_7FFF >> shift & 31);
            let value: u32 = match operation {
                1 => (a + b) & 31,
                3 => a.wrapping_sub(b) & 31,
                4 => (a + b).min(31),
                6 => a.saturating_sub(b),
                _ => (a + b) >> 1,
            };
            parts |= value << shift;
        }
        assert_eq!(board.memory[0x3_0000 / 4], parts, "operation {operation}");
    }
}

#[test]
fn a_line_is_kept_inside_its_rectangle() {
    let mut board = board();
    set(&mut board, DMACONX, SETCLRX | 0x240);
    let map = Map { at: 0x3_0000, width: 100, bits: 16 };
    for (kind, inside) in [(0, None), (4, Some(true)), (7, Some(false))] {
        board.memory[0x3_0000 / 4..0x4_0000 / 4].fill(0);
        for (rga, data) in [
            (BLTLMAPPTX, map.at * 8),
            (BLTLMAPWDX, map.width << 16),
            (BLTLCLPAX, 20 << 16 | 10),
            (BLTLCLPBX, 40 << 16 | 30),
            (BLTLCOLORX, 0x1234_1234),
            (BLTLPATRNX, !0),
            (BLTLPMSKX, !0),
            (BLTLEND1X, 5 << 16 | 2),
            (BLTLEND2X, 75 << 16 | 37),
            (BLTLFUNCX, 0x84 << 24 | kind << 21 | 8 << 12 | 0xCA),
        ] {
            set(&mut board, rga, data);
        }
        until_done(&mut board);
        let drawn: Vec<(u32, u32)> = (0..50).flat_map(|y| (0..100).map(move |x| (x, y))).filter(|&(x, y)| map.get(&board.memory, x, y) == 0x1234).collect();
        // One pixel for each step the longer way, near enough to the true line.
        let all: Vec<u32> = (5..=75).collect();
        assert_eq!(drawn.len(), all.iter().filter(|&&x| {
            // Half way between two rows it takes the second.
            let y = 2 + (x - 4) / 2;
            let within = (20..=40).contains(&x) && (10..=30).contains(&y);
            inside.is_none_or(|inside| inside == within)
        }).count(), "kind {kind}");
        assert!(drawn.iter().all(|&(x, y)| ((x as i32 - 5) - 2 * (y as i32 - 2)).abs() <= 1));
    }
}

#[test]
fn sorting_and_tallying() {
    let mut board = board();
    set(&mut board, DMACONX, SETCLRX | 0x240);
    let mut seed = 9;
    let (keys, others) = (Map { at: 0x1_0000, width: 40, bits: 8 }, Map { at: 0x2_0000, width: 40, bits: 8 });
    let mut pairs = Vec::new();
    for i in 0..60 {
        let pair = (random(&mut seed) & 15, i);
        keys.put(&mut board.memory, 3 + i % 20, 1 + i / 20, pair.0);
        others.put(&mut board.memory, 3 + i % 20, 1 + i / 20, pair.1);
        pairs.push(pair);
    }
    let common = [(BLTASRCPTX, keys.at * 8), (BLTBSRCPTX, others.at * 8), (BLTASRCWDX, 40 << 16), (BLTBSRCWDX, 40 << 16), (BLTAORGX, 3 << 16 | 1), (BLTBORGX, 3 << 16 | 1), (BLTSIZEX, 3 << 16 | 20)];
    for (rga, data) in common.into_iter().chain([(BLTFUNCX, 0x43 << 24 | 0xD << 12 | 0xB00)]) {
        set(&mut board, rga, data);
    }
    until_done(&mut board);
    pairs.sort_by_key(|pair| pair.0);
    let sorted: Vec<(u32, u32)> = (0..60).map(|i| (keys.get(&board.memory, 3 + i % 20, 1 + i / 20), others.get(&board.memory, 3 + i % 20, 1 + i / 20))).collect();
    assert_eq!(sorted, pairs);
    for (rga, data) in common.into_iter().chain([(BLTDSRCPTX, 0x3_0000 * 8), (BLTDORGX, 0), (BLTFUNCX, 0x43 << 24 | 0xB << 12 | 0x900)]) {
        set(&mut board, rga, data);
    }
    until_done(&mut board);
    let mut at = 0x3_0000 / 4;
    for key in 0..16 {
        let count = pairs.iter().filter(|pair| pair.0 == key).count();
        if count > 0 {
            assert_eq!(board.memory[at..at + 2], [key, count as u32]);
            at += 2;
        }
    }
}

#[test]
fn the_copper_fills_many_registers_with_one_move() {
    let mut board = board();
    let list = [
        // Four colours from the third on, at line 100.
        100 << 16 | 1,
        0x07FF_07FC & !0x7FC | 0x8000,
        3 << 16 | u32::from(COLORNW + 8),
        0x11,
        0x22,
        0x33,
        0x44,
        0x07FF_07FD,
        0x07FF_87FC,
    ];
    board.memory[0x1_0000 / 4..][..list.len()].copy_from_slice(&list);
    set(&mut board, COP1LCX, 0x1_0000);
    set(&mut board, DMACONX, SETCLRX | 0x280);
    board.frame();
    while board.andrea.beam().0 < 99 {
        board.clock(None);
    }
    assert_eq!(get(&mut board, COLORNR + 8), 0);
    while board.andrea.beam().0 < 101 {
        board.clock(None);
    }
    let read: Vec<u32> = (1..7).map(|i| get(&mut board, COLORNR + i * 4)).collect();
    assert_eq!(read, [0, 0x11, 0x22, 0x33, 0x44, 0]);
}

/// A list that waits for one place along whichever line it's on, called at two heights by the frame's: on every line
/// it's there, however long the bus cycles are. It comes back by COP2LC, as a wait puts back COP3LC and COP4LC.
#[test]
fn a_list_that_waits_along_any_line_is_called_twice() {
    let mut board = board();
    let mut frame = Vec::new();
    for line in [60u32, 100] {
        let next = 0x1_0000 + (frame.len() as u32 + 8) * 4;
        // From late on the line above, so that it's there in time.
        frame.extend([(line - 1) << 16 | 600 | 1, 0x07FF_87FC, u32::from(COP2LCX), next, u32::from(COP3LC), 0x1_1000, u32::from(COPJMP3), 0]);
    }
    frame.extend([0x07FF_07FD, 0x07FF_87FC]);
    let called: Vec<u32> = (1..=8).flat_map(|n| [148 | 1, 0x8000_87FC, u32::from(GENERALW), n]).chain([u32::from(COPJMP2), 0]).collect();
    board.memory[0x1_0000 / 4..][..frame.len()].copy_from_slice(&frame);
    board.memory[0x1_1000 / 4..][..called.len()].copy_from_slice(&called);
    set(&mut board, COP1LCX, 0x1_0000);
    set(&mut board, DMACONX, SETCLRX | 0x280);
    board.frame();
    for (line, count) in [(61, 1), (65, 5), (68, 8), (101, 1), (105, 5), (108, 8)] {
        while board.andrea.beam().0 < line {
            board.clock(None);
        }
        assert_eq!(get(&mut board, GENERALR), count, "line {line}");
    }
}

#[test]
fn the_blitters_end_starts_a_list_while_another_waits() {
    let mut board = board();
    // The frame's list waits for line 200 and then sets a colour.
    let frame = [200 << 16 | 1, 0x07FF_8000, u32::from(COLORNW + 4), 0xAA, 0x07FF_07FD, 0x07FF_87FC];
    // The blitter's says that it came, and ends.
    let after = [u32::from(GENERALW), 0x1234, u32::from(COPRETC), 0];
    board.memory[0x1_0000 / 4..][..frame.len()].copy_from_slice(&frame);
    board.memory[0x1_1000 / 4..][..after.len()].copy_from_slice(&after);
    for (rga, data) in [(COP1LCX, 0x1_0000), (COPBLITLC, 0x1_1000), (COINTREW, 1), (DMACONX, SETCLRX | 0x2C0)] {
        set(&mut board, rga, data);
    }
    board.frame();
    while board.andrea.beam().0 < 50 {
        board.clock(None);
    }
    for (rga, data) in [(BLTDSRCPTX, 0x3_0000 * 8), (BLTDSRCWDX, 64 << 16), (BLTSIZEX, 4 << 16 | 8), (BLTFUNCX, 0x84 << 24 | 2 << 12 | 0x8FF)] {
        set(&mut board, rga, data);
    }
    until_done(&mut board);
    while board.andrea.beam().0 < 60 {
        board.clock(None);
    }
    assert_eq!(get(&mut board, GENERALR), 0x1234);
    assert_eq!(get(&mut board, COINTRER) & 1, 0);
    assert_eq!(get(&mut board, COLORNR + 4), 0);
    while board.andrea.beam().0 < 201 {
        board.clock(None);
    }
    assert_eq!(get(&mut board, COLORNR + 4), 0xAA);
}

#[test]
fn an_old_copper_list_changes_a_colour_down_the_screen() {
    let mut board = board();
    let words: [u16; 10] = [0x0180, 0x0F00, 0x6401, 0xFFFE, 0x0180, 0x00F0, 0x9601, 0xFFFE, 0x0180, 0x000F];
    for (i, word) in words.into_iter().chain([0xFFFF, 0xFFFE]).enumerate() {
        board.put_word(0x1_0000 + i as u32 * 2, word);
    }
    set(&mut board, COP1LCH, 1);
    set(&mut board, COP1LCL, 0);
    set(&mut board, DMACON, 0x8280);
    board.frame();
    board.frame();
    let row = |line: usize| board.picture[line * super::monica::WIDTH + 500];
    assert_eq!([row(99), row(100), row(149), row(150), row(300)], [0xFF0000, 0x00FF00, 0x00FF00, 0x0000FF, 0x0000FF]);
}

#[test]
fn a_new_channel_plays_sixteen_bit_samples() {
    let mut board = board();
    let samples: [u16; 4] = [0x4000, 0x7FFF, 0xC000, 0x8000];
    for (i, sample) in samples.into_iter().enumerate() {
        board.put_word(AT + i as u32 * 2, sample);
    }
    // Channel 6, at a period of 100 and full volume, to the left alone.
    let at = AUDN + 2 * 24;
    for (rga, data) in [(at, AT), (at + 4, 4), (at + 8, 100 << 16), (at + 12, 0x7FF << 20), (at + 20, 0x12), (DMACONX, SETCLRX | 0x200 | AUD4ENX << 2)] {
        set(&mut board, rga, data);
    }
    let mut heard: Vec<(i16, u32)> = Vec::new();
    while board.busclks < 20_000 {
        let before = board.busclks;
        board.clock(None);
        let [left, right] = board.mary.sound();
        assert_eq!(right, 0);
        let clocks = (board.busclks - before) as u32;
        match heard.last_mut() {
            Some((level, time)) if *level == left => *time += clocks,
            _ => heard.push((left, clocks)),
        }
    }
    let levels: Vec<i16> = heard.iter().skip_while(|&&(level, _)| level == 0).take(5).map(|&(level, _)| level).collect();
    let near = |level: i16, sample: i32| (i32::from(level) - sample / 2).abs() < 20;
    assert!(near(levels[0], 0x4000) && near(levels[1], 0x7FFF) && near(levels[2], -0x4000) && near(levels[3], -0x8000) && near(levels[4], 0x4000), "{levels:?}");
    // The time of the last three whole ones, which refresh and the like only shift by a cycle.
    let time: u32 = heard[2..10].iter().map(|&(_, time)| time).sum();
    assert!(time.abs_diff(8 * 400) < 16, "{time}");
    assert_ne!(get(&mut board, INTREQRX) & INT_AUD4 << 2, 0);
}

#[test]
fn a_low_resolution_picture_fills_a_finer_screen() {
    let mut board = board();
    // Each line twice, on a screen of twice the rate.
    for (rga, data) in [(BEAMCON0, 0x10), (HTOTALX, 909), (VTOTAL, 524), (BEAMCON0, 0x410), (COLOR00, 0x000), (COLOR00 + 2, 0xFFF)] {
        set(&mut board, rga, data);
    }
    for (rga, data) in [(DIWSTRT, 0x2C81), (DIWSTOP, 0xF4C1), (DDFSTRT, 0x3C), (DDFSTOP, 0xD4), (BPLCON3, 0x8000 | 2 << 7 | 1 << 9), (BPLCON0, 0x9001), (BPL1MOD, 0)] {
        set(&mut board, rga, data);
    }
    // Every other line of the picture is white.
    for line in 0..200u32 {
        let from = AT as usize / 4 + line as usize * 20;
        board.memory[from..from + 20].fill(if line % 2 == 0 { !0 } else { 0 });
    }
    show(&mut board, &[(0, AT)]);
    let row = |line: usize| board.picture[line * super::monica::WIDTH + 500];
    // Fetched in the two lines of 44, and shown in the two after them.
    let rows: Vec<u32> = (88..98).map(row).collect();
    assert_eq!(rows, [0, 0, 0xFFFFFF, 0xFFFFFF, 0, 0, 0xFFFFFF, 0xFFFFFF, 0, 0]);
    assert_eq!(board.frame.pixel_rate, 28_636_363);
}

mod whole {
    use super::super::machine::{Machine, Setup};

    /// Runs a Kickstart, and a disk if there's one, and saves the picture: for a person to look at.
    /// `AAA_ROM=… [AAA_ADF=…] AAA_OUT=dir AAA_FRAMES=100,200 cargo test --release -p limoniter-amiga aaa_boots -- --ignored`
    #[test]
    #[ignore = "needs a Kickstart"]
    fn aaa_boots() {
        // Without a Kickstart, a program that needs none can be started at its fifth byte.
        let rom = std::env::var("AAA_ROM").map_or_else(|_| vec![0; 0x8_0000], |rom| std::fs::read(rom).expect("the ROM"));
        let extension = std::env::var("AAA_EXTENSION").map_or_else(|_| Vec::new(), |rom| std::fs::read(rom).expect("the extension ROM"));
        let mut machine = Machine::new(&Setup { ntsc: std::env::var("AAA_NTSC").is_ok(), rom, extension, fast: std::env::var("AAA_FAST").map_or(4, |n| n.parse().expect("megabytes")), accelerator: crate::tests::accelerator(), dsp: std::env::var("AAA_DSP").is_ok() }).expect("a machine");
        crate::tests::through_the_mmu(&mut machine.cpu);
        machine.set_genlock(std::env::var("AAA_GENLOCK").is_ok());
        // A 68060's own ROM, at $E00000 beside an extension.
        if let Ok(rom) = std::env::var("AAA_CARD_ROM") {
            machine.hardware.card_rom = crate::accelerator::CardRom::new(0xE0_0000, &std::fs::read(rom).expect("the card's ROM"));
        }
        // A hard disk, whose file isn't changed.
        if let Ok(disk) = std::env::var("AAA_DISK") {
            machine.hardware.disk = Some(super::super::harddisk::HardDisk::new(Box::new(std::fs::read(disk).expect("the hard disk"))));
        }
        machine.hardware.clock = Some(crate::rtc::Clock::new(|| 1_798_385_999 + std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_millis() as i64 / 100 % 600)));
        machine.hardware.drives.all[0] = Some(crate::machine::drive::Drive::new(true));
        if let Ok(adf) = std::env::var("AAA_ADF1") {
            // A high-density drive, and whatever it's to have in it.
            let mut drive = crate::machine::drive::Drive::new(true);
            drive.insert(&std::fs::read(adf).unwrap()).unwrap();
            machine.hardware.drives.all[1] = Some(drive);
        }
        machine.hardware.drives.fast = std::env::var("AAA_SLOW").is_err();
        if let Ok(adf) = std::env::var("AAA_ADF") {
            machine.insert(0, &std::fs::read(adf).expect("the disk")).expect("a disk");
            if std::env::var("AAA_WRITABLE").is_ok() {
                machine.hardware.drives.all[0].as_mut().and_then(crate::machine::drive::Drive::disk).expect("a disk").writable = true;
            }
        }
        machine.hardware.drives.fast = std::env::var("AAA_FAST_DISKS").is_ok();
        // A second drive, which is then the one that disks go in as it runs.
        if std::env::var("AAA_TWO").is_ok() {
            machine.hardware.drives.all[1].get_or_insert_default();
        }
        if let Ok(program) = std::env::var("AAA_PROGRAM") {
            // The first hunk of an Amiga program: its length and itself follow five longwords and two.
            let bytes = std::fs::read(program).expect("the program");
            let start = bytes.windows(4).position(|w| w == [0, 0, 3, 0xE9]).expect("a code hunk") + 8;
            machine.start_program(&bytes[start..], 4);
        }
        machine.hardware.sound = Some(Vec::new());
        let out = std::env::var("AAA_OUT").unwrap_or(".".into());
        let frames: Vec<u32> = std::env::var("AAA_FRAMES").unwrap_or("300".into()).split(',').map(|n| n.parse().expect("a number")).collect();
        let started = std::time::Instant::now();
        // The way to an address that shouldn't be come to: the places jumped from and to before it, and the registers.
        let profile = std::env::var("AAA_PROFILE").is_ok();
        let mut spent = std::collections::BTreeMap::<u32, (u64, u64)>::new();
        let trap = std::env::var("AAA_TRAP").ok().map(|at| u32::from_str_radix(&at, 16).expect("hexadecimal"));
        // What a hand does: `frame:across:down` moves the mouse, `frame:L` and `frame:l` press its button and let it go,
        // R and r the other, and `frame:hexadecimal` presses a key and lets it go a little later.
        let hand: Vec<(u32, String)> = std::env::var("AAA_HAND").unwrap_or_default().split(',').filter_map(|move_| move_.split_once(':').map(|(frame, what)| (frame.parse().expect("a frame"), what.to_owned()))).collect();
        let mut watched: Vec<Vec<[i32; 3]>> = Vec::new();
        for frame in 1..=*frames.iter().max().expect("a frame") {
            for (at, what) in &hand {
                if let Some((across, down)) = what.split_once(':') {
                    let [across, down] = [across, down].map(|by| by.parse::<i32>().expect("a number"));
                    // At a speed a hand can go, over as many frames as it takes.
                    let step = |by: i32, n: i32| (by.abs() - n * 20).clamp(0, 20) * by.signum();
                    let n = frame as i32 - *at as i32;
                    if n >= 0 && (step(across, n), step(down, n)) != (0, 0) {
                        machine.mouse(step(across, n) as i8, step(down, n) as i8);
                    }
                } else if *at == frame {
                    match what.as_str() {
                        "L" | "l" => machine.hardware.fire[0] = what == "L",
                        "R" | "r" => machine.second_button(0, what == "R"),
                        // One of the disks in AAA_LATER put in (in0, in1 and on), or whatever's there taken out.
                        disk if disk.starts_with("in") => {
                            let disks = std::env::var("AAA_LATER").expect("AAA_LATER");
                            let disk = disks.split(',').nth(disk[2..].parse().expect("which")).expect("that many");
                            machine.insert(usize::from(std::env::var("AAA_TWO").is_ok()), &std::fs::read(disk).expect("the disk")).expect("a disk");
                        }
                        "out" => machine.eject(0),
                        key => machine.key(u8::from_str_radix(key, 16).expect("a key"), true),
                    }
                } else if *at + 4 == frame && let Ok(key) = u8::from_str_radix(what, 16) {
                    machine.key(key, false);
                }
            }
            match trap {
                Some(trap) => {
                    let mut way = std::collections::VecDeque::new();
                    let before = machine.hardware.board.frames;
                    while machine.hardware.board.frames == before {
                        let from = machine.cpu.state.pc;
                        machine.cpu.step(&mut machine.hardware);
                        machine.hardware.advance(machine.cpu.state.clock);
                        let to = machine.cpu.state.pc;
                        if to.wrapping_sub(from) > 10 {
                            way.push_back((from, to));
                            if way.len() > 60 {
                                way.pop_front();
                            }
                        }
                        if to == trap {
                            println!("at {trap:X} in frame {frame}: {:X?}", machine.cpu.state.r);
                            for (from, to) in &way {
                                println!("  {from:X} -> {to:X}");
                            }
                            println!("serial: {}", String::from_utf8_lossy(&machine.hardware.serial));
                            return;
                        }
                    }
                }
                // The clocks each instruction took, over the frames between the last two asked for.
                None if profile && frames.len() > 1 && frame > frames[frames.len() - 2] => {
                    let before = machine.hardware.board.frames;
                    while machine.hardware.board.frames == before {
                        let (pc, clock) = (machine.cpu.state.pc, machine.cpu.state.clock);
                        machine.cpu.step(&mut machine.hardware);
                        machine.hardware.advance(machine.cpu.state.clock);
                        let spent = spent.entry(pc).or_default();
                        *spent = (spent.0 + machine.cpu.state.clock - clock, spent.1 + 1);
                    }
                    if Some(&frame) == frames.last() {
                        for (pc, (clocks, times)) in &spent {
                            println!("profile {pc:X} {clocks} {times}");
                        }
                    }
                }
                None => {
                    let started = std::time::Instant::now();
                    machine.frame();
                    machine.tune(started.elapsed().as_secs_f64(), 0.018);
                }
            }
            // Flicker: squares of 16 pixels that are one way for a single frame, and before and after it another.
            if std::env::var("AAA_WATCH").is_ok() {
                let place = machine.hardware.board.frame;
                let squares: Vec<[i32; 3]> = (0..place.height / 16 * (place.width / 16))
                    .map(|n| {
                        let (x, y) = (place.left + n % (place.width / 16) * 16, place.top + n / (place.width / 16) * 16);
                        let mut sum = [0; 3];
                        for row in y..y + 16 {
                            for pixel in &machine.hardware.board.picture[row * super::super::monica::WIDTH + x..][..16] {
                                sum = [0, 1, 2].map(|gun| sum[gun] + (pixel >> (16 - gun * 8) & 255) as i32);
                            }
                        }
                        sum.map(|gun| gun / 256)
                    })
                    .collect();
                let far = |a: &[i32; 3], b: &[i32; 3]| (0..3).map(|gun| (a[gun] - b[gun]).abs()).max().unwrap_or(0);
                if let [before, was] = &watched[..]
                    && before.len() == squares.len()
                    && was.len() == squares.len()
                {
                    let odd: Vec<usize> = (0..squares.len()).filter(|&n| far(&was[n], &before[n]).min(far(&was[n], &squares[n])) > 12 + 2 * far(&before[n], &squares[n])).collect();
                    if let (Some(first), Some(last)) = (odd.first(), odd.last()) {
                        let wide = place.width / 16;
                        println!("frame {}: {} squares, {:?} to {:?}", frame - 1, odd.len(), (first % wide, first / wide), (last % wide, last / wide));
                    }
                }
                if watched.len() == 2 {
                    watched.remove(0);
                }
                watched.push(squares);
            }
            if frames.contains(&frame) {
                let place = machine.hardware.board.frame;
                let mut ppm = format!("P6 {} {} 255\n", place.width, place.height).into_bytes();
                for y in place.top..place.top + place.height {
                    let row = &machine.hardware.board.picture[y * super::super::monica::WIDTH + place.left..][..place.width];
                    // A genlock's video is a pink here.
                    ppm.extend(row.iter().flat_map(|pixel| if pixel & super::super::monica::ZD != 0 { [255, 128, 192] } else { [16, 8, 0].map(|up| (pixel >> up) as u8) }));
                }
                std::fs::write(format!("{out}/f{frame:05}.ppm"), ppm).expect("saved");
                println!("frame {frame} at {:?}: pc {:08X} {:?} cycles {:?}", started.elapsed(), machine.cpu.state.pc, place, machine.hardware.cycles);
                machine.hardware.cycles = [0; 7];
            }
        }
        crate::tests::say_memory(&machine);
        if std::env::var("AAA_STATE").is_ok() {
            println!("{}", machine.hardware.board.andrea.said());
            println!("{:?} {:X?}", machine.cpu.state.pc, machine.cpu.state.r);
        }
        if !machine.hardware.serial.is_empty() {
            println!("serial: {}", String::from_utf8_lossy(&machine.hardware.serial));
        }
        if let Ok(range) = std::env::var("AAA_DUMP") {
            // An address and a number of longwords, both in hexadecimal.
            let (from, count) = range.split_once(':').expect("address:longwords");
            let [from, count] = [from, count].map(|n| u32::from_str_radix(n, 16).expect("hexadecimal"));
            let bytes: Vec<u8> = (0..count).flat_map(|i| machine.hardware.peek(from + i * 4).to_be_bytes()).collect();
            std::fs::write(format!("{out}/dump.bin"), bytes).expect("saved");
        }
        let sound: Vec<u8> = machine.hardware.sound.take().expect("sound").chunks(80).flat_map(|chunk| {
            let side = |n: usize| (chunk.iter().map(|pair| i32::from(pair[n])).sum::<i32>() / chunk.len() as i32) as i16;
            [side(0).to_le_bytes(), side(1).to_le_bytes()].concat()
        }).collect();
        std::fs::write(format!("{out}/sound.raw"), sound).expect("saved");
    }
}

/// VPOSW can put the beam past a frame's last line; every machine's goes on to the next frame.
#[test]
fn the_beam_can_be_put_past_the_last_line() {
    let (mut old, mut aa, mut new) = (crate::board::Board::new(false, 512), crate::aa::board::Board::new(false), board());
    for line in [0u16, 40, 0x60, 0xFF] {
        for (register, data) in [(crate::reg::VHPOSW, line << 8), (crate::reg::VPOSW, 0x8007)] {
            old.access(crate::board::Access::WriteRegister(register, data));
            while aa.clock(Some(crate::aa::board::Access::WriteRegister(register, data))).0.is_none() {}
            set(&mut new, register, u32::from(data));
        }
        old.frame();
        aa.frame();
        new.frame();
    }
}

/// A Kickstart of a megabyte has its first half at $E00000 and starts from its second.
#[test]
fn a_rom_can_be_a_megabyte() {
    let mut rom = vec![0u8; 0x10_0000];
    rom[..4].copy_from_slice(b"LOW!");
    rom[0x8_0000..0x8_0008].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 0, 0x20]);
    // move.l $E00000,d0, and then on to itself.
    rom[0x8_0020..0x8_002C].copy_from_slice(&[0x20, 0x39, 0, 0xE0, 0, 0, 0x60, 0xFE, 0, 0, 0, 0]);
    let mut machine = super::machine::Machine::new(&super::machine::Setup { ntsc: false, rom: rom.clone(), extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
    machine.frame();
    assert_eq!((machine.cpu.state.pc, machine.cpu.state.r[0].to_be_bytes()), (0xF8_0026, *b"LOW!"));
    let mut machine = crate::aa::machine::Machine::new(&crate::aa::machine::Setup { ntsc: false, rom, fast: 0, accelerator: None, chip: 2, kind: crate::aa::machine::Kind::A1200 }).unwrap();
    machine.frame();
    assert_eq!((machine.cpu.state.pc, machine.cpu.state.r[0].to_be_bytes()), (0xF8_0026, *b"LOW!"));
}

/// The older screens are the older machine's, pixel for pixel, but a line lower: every line's fetched into Linda while
/// the one before is shown. The same registers and memory are given to both.
#[test]
fn an_old_screen_is_the_same_as_the_old_machines() {
    let mut seed = 0x1357_9BDF;
    for con0 in [0x1200u32, 0x5200, 0x6200, 0x6A00, 0x4600, 0x6600, 0x9200, 0xC200, 0xC600, 0xA600] {
        let mut old = crate::board::Board::new(false, 512);
        let mut new = board();
        for at in 0..0x4_0000u32 {
            let word = (random(&mut seed) & random(&mut seed)) as u16;
            old.memory[at as usize] = word;
            new.put_word(at * 2, word);
        }
        let hires = con0 & 0x8000 != 0;
        let planes = con0 >> 12 & 7;
        let mut list: Vec<u32> = Vec::new();
        let mut give = |register: u16, data: u32| list.extend([u32::from(register), data & 0xFFFF]);
        for (register, data) in [(DIWSTRT, 0x2C81), (DIWSTOP, 0x2CC1), (DDFSTRT, if hires { 0x3C } else { 0x38 }), (DDFSTOP, if hires { 0xD4 } else { 0xD0 }), (BPLCON0, con0), (BPLCON1, random(&mut seed) & 0xFF), (BPLCON2, 0x24), (BPL1MOD, 0), (BPL2MOD, 0)] {
            give(register, data);
        }
        for plane in 0..planes {
            let at = 0x1_0000 + plane * 0x6000;
            give(BPLPT + plane as u16 * 4, at >> 16);
            give(BPLPT + plane as u16 * 4 + 2, at);
        }
        for n in 0..32 {
            give(COLOR00 + n * 2, random(&mut seed) & 0xFFF);
        }
        for n in 0..8u16 {
            let at = 0x6000 + u32::from(n) * 0x100;
            give(SPRPT + n * 4, 0);
            give(SPRPT + n * 4 + 2, at);
            // Twenty lines from 80 on, somewhere across, and then no more.
            let across = 0x48 + (random(&mut seed) >> 8 & 0x7F);
            for (i, word) in [0x5000 | across, 0x6400 | random(&mut seed) >> 9 & 1].into_iter().enumerate() {
                old.memory[at as usize / 2 + i] = word as u16;
                new.put_word(at + i as u32 * 2, word as u16);
            }
            for i in 42..44 {
                old.memory[at as usize / 2 + i] = 0;
                new.put_word(at + i as u32 * 2, 0);
            }
        }
        list.extend([0xFFFF, 0xFFFE]);
        for (i, word) in list.iter().enumerate() {
            old.memory[0x1000 / 2 + i] = *word as u16;
            new.put_word(0x1000 + i as u32 * 2, *word as u16);
        }
        for (register, data) in [(COP1LCH, 0u32), (COP1LCH + 2, 0x1000)] {
            old.access(crate::board::Access::WriteRegister(register, data as u16));
            set(&mut new, register, data);
        }
        old.frame();
        new.frame();
        old.access(crate::board::Access::WriteRegister(DMACON, 0x83A0));
        set(&mut new, DMACON, 0x83A0);
        for _ in 0..3 {
            old.frame();
            new.frame();
        }
        let mut wrong = Vec::new();
        for line in [0x2C, 0x50, 0x51, 0x5F, 0x63, 0x64, 0x90, 0x12B, 0x12C] {
            let theirs = |x: usize| {
                let colour = u32::from(old.picture[line * crate::board::WIDTH + x * 2]);
                ((colour >> 8 & 15) * 0x11_0000) | ((colour >> 4 & 15) * 0x1100) | ((colour & 15) * 0x11)
            };
            // From just before the window to just after it.
            for x in 0x78 * 2..0x1C8 * 2 {
                let ours = new.picture[(line + 1) * super::monica::WIDTH + x];
                // Half as bright is half of eight bits here, not of four.
                let near = |a: u32, b: u32| [16, 8, 0].iter().all(|at| (a >> at & 0xFF).abs_diff(b >> at & 0xFF) <= if con0 == 0x6200 { 8 } else { 0 });
                if !near(ours, theirs(x)) {
                    wrong.push((line, x, ours, theirs(x)));
                }
            }
        }
        if std::env::var("AAA_ROWS").is_ok() && !wrong.is_empty() {
            for line in [0x2C, 0x90, 0x51] {
                let first = old.picture[line * crate::board::WIDTH + 0x100 * 2];
                println!("{line:X} old {}", (0x100..0x180).map(|x| if old.picture[line * crate::board::WIDTH + x * 2] == first { '.' } else { '#' }).collect::<String>());
                let first = new.picture[(line + 1) * super::monica::WIDTH + 0x100];
                println!("{line:X} new {}", (0x100..0x180).map(|x| if new.picture[(line + 1) * super::monica::WIDTH + x] == first { '.' } else { '#' }).collect::<String>());
            }
        }
        assert!(wrong.is_empty(), "BPLCON0 {con0:X}: {} wrong: {:X?}", wrong.len(), &wrong[..wrong.len().min(12)]);
    }
}

#[test]
fn an_overlay_lies_over_chunky_pixels() {
    let mut board = board();
    screen(&mut board, 2, 1);
    set(&mut board, BPLCON0, 0x8000 | 1 << 12 | 0x400 | 1);
    set(&mut board, BPLCON2, 0x40);
    set(&mut board, COLORNW + 9 * 4, 0x12_3456);
    let mut seed = 77;
    let over: Vec<u32> = (0..200 * 24).map(|_| random(&mut seed) & random(&mut seed)).collect();
    for y in 0..200 {
        for x in 0..320 {
            // Black and red, a word to a pixel.
            board.memory[(AT as usize >> 2) + y * 320 + x] = 0x7C00;
        }
        for x in 0..24 {
            board.memory[(0x20_0000 >> 2) + y * 24 + x] = over[y * 24 + x];
        }
    }
    set(&mut board, DMACONX, SETCLRX | OVRLAYEN);
    show(&mut board, &[(0, AT), (1, 0x20_0000)]);
    for (y, x) in (0..200).flat_map(|y| (0..640).map(move |x| (y, x))) {
        let lit = over[y * 24 + x / 32] >> (31 - x % 32) & 1 != 0;
        let expected = if lit { 0x12_3456 } else if x % 2 == 0 { 0 } else { board.pixel(44, 259) };
        assert_eq!(board.pixel(44 + y, 258 + x), expected, "at {x}, {y}");
    }
}

#[test]
fn bit_fields_go_into_video_memory_whole() {
    use super::machine::{Machine, Setup};
    let mut machine = Machine::new(&Setup { ntsc: true, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
    // BFINS D2,(A1){D5:10} twice, twelve dots apart, then BRA to itself.
    let program = [0xEFD1u16, 0x294A, 0x0685, 0, 12, 0xEFD1, 0x294A, 0x60FE];
    machine.start_program(&program.map(u16::to_be_bytes).concat(), 0);
    let state = &mut machine.cpu.state;
    (state.r[2], state.r[5], state.r[9]) = (0x3FF, 3, 0x1_0002);
    machine.frame();
    assert_eq!([machine.hardware.peek(0x1_0000), machine.hardware.peek(0x1_0004)], [0x1FF9, 0xFF80_0000]);
}

#[test]
fn the_hard_disks_port_moves_blocks() {
    use super::harddisk::HardDisk;
    let mut disk = HardDisk::new(Box::new((0..4096u32).map(|n| (n / 512) as u8).collect::<Vec<u8>>()));
    assert_eq!((disk.register(0), disk.register(4)), (0x4141_4144, 8));
    let mut memory = vec![0; 300];
    let mut ask = |first, count, what, memory: &mut [u32]| {
        disk.set(0x0C, first);
        disk.set(0x10, count);
        disk.set(0x14, 0);
        if let Some(job) = disk.set(0x18, what) {
            disk.work(&job, memory);
        }
        disk.register(0x18)
    };
    assert_eq!(ask(6, 2, 1, &mut memory), 0);
    assert_eq!((memory[127], memory[128], memory[256]), (0x0606_0606, 0x0707_0707, 0));
    memory[0] = 0x1234_5678;
    assert_eq!(ask(0, 1, 2, &mut memory), 0);
    memory[0] = 0;
    assert_eq!(ask(0, 1, 1, &mut memory), 0);
    assert_eq!(memory[0], 0x1234_5678);
    // Past its end, nothing at all, and more than there's memory for.
    assert_eq!([ask(7, 2, 1, &mut memory), ask(0, 0, 1, &mut memory), ask(0, 3, 1, &mut memory)], [1, 1, 1]);
}

/// The processor starts the signal processor on a program in the memory they share, which adds up numbers and asks for
/// an interrupt.
#[test]
fn a_signal_processor_beside_the_68040() {
    use super::machine::{Machine, Setup};
    let accelerator = Some(crate::accelerator::Accelerator::m68040(33));
    let mut machine = Machine::new(&Setup { ntsc: false, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 8, accelerator, dsp: true }).unwrap();
    let source = "r1 = (ushort24) lo(numbers); r1 = r1 <<| hi(numbers)
        a0 = a0 - a0
        do 0, 9
        a0 = a0 + *r1++
        r2 = (ushort24) lo(answer); r2 = r2 <<| hi(answer)
        *r2 = a0 = int32(a0)
        r3 = (ushort24) 0x1000
        *r3 = r3
        r4 = 0x80
        *0x418 = (byte) r4
        halt: waiti
        nop
        pcgoto halt
        nop
        numbers: .float 1, 2, 3, 4, 5, 6, 7, 8, 9, 10
        answer: .word 0";
    let program = limoniter_dsp3210::asm::assemble(source, 0x7D0_1000).unwrap();
    machine.hardware.poke(0x7D0_1000, &program.bytes);
    // move.l #$07D01000,0 ; move.b #$81,$DD0080 ; wait: move.l $DD005C,d0 ; btst #2,d0 ; bne wait ; move.l $DD005C,d1 ; stop #$2700
    let words: [u16; 23] = [
        0x23FC, 0x07D0, 0x1000, 0, 0, 0x13FC, 0x0091, 0x00DD, 0x0080, 0x2039, 0x00DD, 0x005C, 0x0800, 2, 0x66F4, 0x2239, 0x00DD, 0x005C, 0x7401, 0x4E72, 0x2700, 0x60FE, 0,
    ];
    machine.start_program(&words.map(u16::to_be_bytes).concat(), 0);
    for _ in 0..3 {
        machine.frame();
    }
    assert_eq!(machine.hardware.peek(program.symbols["answer"] as u32), 55);
    assert_eq!(machine.hardware.peek(0), 0, "it says it's started");
    assert_eq!(machine.cpu.state.r[2], 1);
    // Out of reset, its interrupt taken, the processor's allowed, and BIO7 pulled.
    assert_eq!(machine.cpu.state.r[1], 0x9B);
    assert!(machine.hardware.board.lines.ports);
    assert_eq!(machine.hardware.peek(0x1000), 0x1000, "video RAM too");
}

#[test]
fn a_disc_is_read_changed_and_asks_for_an_interrupt() {
    use super::cdrom::{CdRom, Disc};
    let blocks = |first: u8| (0..5 * 2048u32).map(|n| (n / 2048) as u8 + first).collect::<Vec<u8>>();
    let mut cd = CdRom::default();
    let mut memory = vec![0; 1200];
    let mut ask = |cd: &mut CdRom, first, count, what| {
        for (register, data) in [(0x10, first), (0x14, count), (0x18, 0)] {
            cd.set(register, data);
        }
        cd.set(0x1C, what);
        let mut now = 1 << 40;
        while cd.reading() {
            assert_eq!(cd.register(0x1C), 3);
            now += 100_000;
            cd.step(now);
        }
        if cd.set(0x1C, 3) {
            assert_eq!(cd.register(0x1C), 4);
            cd.give(&mut memory);
        }
        (cd.register(0x1C), memory[0], memory[512])
    };
    assert_eq!([0, 4, 8, 0x0C, 0x24].map(|n| cd.register(n)), [u32::from_be_bytes(*b"CDRM"), 0, 0, 0, 0]);
    assert_eq!(ask(&mut cd, 0, 1, 1).0, 2, "there's no disc");
    cd.change(None);
    cd.change(Disc::new(Box::new(blocks(0))));
    assert_eq!(([4, 8, 0x0C].map(|n| cd.register(n)), cd.asking()), ([5, 1, 1], false), "nobody's listening yet");
    assert_eq!(ask(&mut cd, 3, 2, 1), (0, 0x0303_0303, 0x0404_0404));
    // Past its end, nothing at all, more than there's memory for, and to write.
    assert_eq!([ask(&mut cd, 4, 2, 1).0, ask(&mut cd, 0, 0, 1).0, ask(&mut cd, 0, 3, 1).0, ask(&mut cd, 0, 1, 2).0], [1; 4]);
    cd.set(0x20, 1);
    // Whole sectors, of both kinds.
    for (kind, first) in [(1, 16), (2, 24)] {
        let raw: Vec<u8> = blocks(10).chunks(2048).flat_map(|block| {
            let mut sector = vec![0xEE; 2352];
            sector[..12].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0]);
            sector[15] = kind;
            sector[first..first + 2048].copy_from_slice(block);
            sector
        }).collect();
        cd.change(Disc::new(Box::new(raw)));
        assert_eq!((cd.register(4), cd.register(8), cd.asking()), (5, 3, true));
        assert_eq!(ask(&mut cd, 1, 2, 1), (0, 0x0B0B_0B0B, 0x0C0C_0C0C));
        cd.set(8, 2);
        assert_eq!((cd.register(8), cd.asking()), (1, false));
    }
    cd.change(None);
    assert_eq!([4, 8, 0x0C].map(|n| cd.register(n)), [0, 2, 4]);
    cd.reset();
    assert_eq!([8, 0x20, 0x0C].map(|n| cd.register(n)), [0, 0, 4]);
    assert!(Disc::new(Box::new(vec![0; 2047])).is_none());
}

/// A disc with data, a gap, and two sound tracks, one of each order of bytes.
#[test]
fn sound_tracks_are_played_and_read() {
    use super::cdrom::{CdRom, Disc, Kind, Track};
    let sound = |high_first: bool| (0..3 * 588i16).flat_map(|n| [n, -n]).flat_map(|n| if high_first { n.to_be_bytes() } else { n.to_le_bytes() }).collect::<Vec<u8>>();
    let track = |block, blocks, kind, image| Track { block, blocks, kind, image, at: 0 };
    let tracks = vec![track(0, 4, Kind::Data { step: 2048, first: 0 }, 0), track(6, 3, Kind::Sound { high_first: false }, 1), track(9, 3, Kind::Sound { high_first: true }, 2)];
    let images = || -> Vec<Box<dyn super::harddisk::Blocks>> { vec![Box::new(vec![9u8; 4 * 2048]), Box::new(sound(false)), Box::new(sound(true))] };
    assert!(Disc::of(images(), tracks.iter().rev().copied().collect()).is_none(), "out of order");
    let mut cd = CdRom::at(44_100 * 4);
    cd.change(Disc::of(images(), tracks));
    assert_eq!((cd.register(0x24), cd.register(4)), (1 << 16 | 3, 12));
    let said: Vec<(u32, u32)> = [0, 1, 2, 3, 4, 0xAA].iter().map(|&n| { cd.set(0x28, n); (cd.register(0x28), cd.register(0x2C)) }).collect();
    assert_eq!(said, [(0, 0), (0, 1), (6, 2), (9, 2), (0, 0), (12, 0)]);
    let play = |cd: &mut CdRom, from, to| {
        for (register, data) in [(0x30, from), (0x34, to), (0x38, 1)] {
            cd.set(register, data);
        }
    };
    cd.set(0x20, 2);
    play(&mut cd, 5, 10);
    let mut heard = Vec::new();
    let mut at = Vec::new();
    while cd.plays() && heard.len() < 10_000 {
        let pair = (0..4).map(|_| cd.clock()).last().unwrap();
        at.push(cd.register(0x3C));
        heard.push(pair);
        if heard.len() == 1000 {
            cd.set(0x38, 2);
            assert!(!cd.plays() && cd.register(0x38) == 2);
            cd.set(0x38, 3);
        }
    }
    // The gap's silent, then the tracks run on from one to the next, sample for sample.
    assert_eq!(heard.len(), 5 * 588 + 1);
    let wanted: Vec<[i16; 2]> = (0..588).map(|_| 0).chain(0..3 * 588).chain(0..588).map(|n| [n, -n]).collect();
    assert!(heard[..5 * 588] == wanted && heard[5 * 588] == [0; 2]);
    assert_eq!((at[0], at[588], at[5 * 588 - 1]), (5, 6, 9));
    assert_eq!((cd.register(0x38), cd.register(8), cd.asking()), (3, 5, true));
    cd.set(8, 4);
    assert_eq!((cd.register(8), cd.asking()), (1, false));
    // Quieter, to one side only.
    cd.set(0x40, 0x4000 << 16);
    play(&mut cd, 6, 7);
    let pair = (0..400).map(|_| cd.clock()).last().unwrap();
    assert_eq!(pair, [99 / 2, 0]);
    // Data isn't played, nor is what's past the end.
    for (from, to) in [(3, 7), (11, 13), (7, 7)] {
        play(&mut cd, from, to);
        if cd.plays() {
            (0..4).for_each(|_| _ = cd.clock());
        }
        assert_eq!(cd.register(0x38), 4, "{from}");
    }
    // Into memory, whatever's playing; and not by the way for data, nor data by this one.
    let mut memory = vec![0; 588 * 2];
    let mut ask = |cd: &mut CdRom, first, count, what| {
        for (register, data) in [(0x10, first), (0x14, count), (0x18, 0)] {
            cd.set(register, data);
        }
        cd.set(0x1C, what);
        let mut now = 1 << 40;
        while cd.reading() {
            assert_eq!(cd.register(0x1C), 3);
            now += 100_000;
            cd.step(now);
        }
        if cd.set(0x1C, 3) {
            assert_eq!(cd.register(0x1C), 4);
            cd.give(&mut memory);
        }
        (cd.register(0x1C), memory[1], memory[588 + 2])
    };
    let pair = |n: i16| u32::from(n as u16) << 16 | u32::from(-n as u16);
    assert_eq!(ask(&mut cd, 8, 2, 2), (0, pair(2 * 588 + 1), pair(2)));
    assert_eq!([ask(&mut cd, 0, 1, 2).0, ask(&mut cd, 6, 1, 1).0, ask(&mut cd, 3, 2, 1).0, ask(&mut cd, 0, 1, 1).0], [1, 1, 1, 0]);
    // Taken out while it plays, it stops, and says so.
    cd.set(8, 6);
    play(&mut cd, 6, 12);
    cd.change(None);
    assert!(!cd.plays() && cd.register(0x38) == 0 && cd.register(8) == 4);
}

/// A CD's sound through Mary's disk input, into two buffers by turns, as it's played.
#[test]
fn a_discs_sound_comes_in_by_the_disk_input() {
    use super::cdrom::{Disc, Kind, Track};
    use super::machine::{Machine, Setup};
    let mut machine = Machine::new(&Setup { ntsc: false, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
    machine.start_program(&[0x60, 0xFE], 0);
    let samples = (0..20 * 588i32).flat_map(|n| [(n * 7) as i16, -n as i16]).flat_map(i16::to_le_bytes).collect::<Vec<u8>>();
    let track = Track { block: 0, blocks: 20, kind: Kind::Sound { high_first: false }, image: 0, at: 0 };
    machine.hardware.cd.change(Disc::of(vec![Box::new(samples)], vec![track]));
    // Quiet, which the digital output isn't.
    for (register, data) in [(0x40, 0), (0x30, 0), (0x34, 20), (0x44, 1), (0x38, 1)] {
        machine.hardware.cd.set(register, data);
    }
    assert_eq!(machine.hardware.cd.register(0x44), 1);
    // Whole blocks: 384 longwords, which the length counts in words.
    let length = 1 << 31 | 768;
    let begin = |machine: &mut Machine, sectors: u32| {
        let ways = 0xDFB;
        for (rga, data) in [
            (DSKPLLF, 0x16B8_4618), (DSKPLLP, 0x1828_04A4), (ADKCONX, SETCLRX | ways), (DMACONX, SETCLRX | 0x210), (DSKSYNCX, 0x9C),
            (DSKPTX, 0x10_0000), (DSKBKPT, 0x11_0000), (DSKGAP, sectors << 12), (INTREQX, 2), (DSKLENN, 0), (DSKLENN, length), (DSKLENN, length),
        ] {
            set(&mut machine.hardware.board, rga, data);
        }
    };
    // Until the interrupt, for so many frames at most.
    let wait = |machine: &mut Machine| {
        let there = (0..4).any(|_| { machine.frame(); get(&mut machine.hardware.board, INTREQRX) & 2 != 0 });
        set(&mut machine.hardware.board, INTREQX, 2);
        there
    };
    begin(&mut machine, 3);
    assert_ne!(get(&mut machine.hardware.board, DSKBYTRX) & 1 << 27, 0);
    assert!(wait(&mut machine));
    // A frame has four and a half blocks and a bit: by now the other two are in, one over the other.
    assert!(get(&mut machine.hardware.board, DSKBYTRX) & 1 << 27 == 0 || wait(&mut machine));
    let read = |machine: &Machine, at: u32| (0..384).map(|n| machine.hardware.peek(at + n * 4)).collect::<Vec<u32>>();
    let first = read(&machine, 0x10_0000);
    let sample = |long: u32| (long >> 12) as i16;
    let start = -i32::from(sample(first[1]));
    assert!(first.iter().all(|long| (long >> 4).count_ones() & 1 == 0), "parity");
    for (n, pair) in first.as_chunks::<2>().0.iter().enumerate() {
        let at = start + n as i32;
        assert_eq!((sample(pair[0]), sample(pair[1])), ((at * 7) as i16, -at as i16), "{n}");
        assert_eq!((pair[0] & 15, pair[1] & 15, pair[0] >> 30 & 1), (if n == 0 { 5 } else { 9 }, 9, u32::from(n == 8)));
    }
    // The third went where the second had, as the pointer wasn't written again.
    assert_eq!(-i32::from(sample(read(&machine, 0x11_0000)[1])), start + 2 * 192);
    // Left as it is for a floppy disk, the data separator can't follow it.
    begin(&mut machine, 1);
    set(&mut machine.hardware.board, DSKPLLP, 0);
    assert!(!wait(&mut machine));
    // Nor is it for the way of working with tracks and CRCs, which has one bit more.
    begin(&mut machine, 1);
    set(&mut machine.hardware.board, ADKCONX, SETCLRX | 4);
    assert!(!wait(&mut machine));
    set(&mut machine.hardware.board, ADKCONX, 4);
    // Stopped, it's silence that comes, and it still comes.
    machine.hardware.cd.set(0x38, 0);
    begin(&mut machine, 1);
    assert!(wait(&mut machine));
    assert!(read(&machine, 0x10_0000).iter().all(|&long| sample(long) == 0));
    machine.hardware.cd.reset();
    assert_eq!(machine.hardware.cd.register(0x44), 0);
}

/// Twice as fast as it's played and no faster, and what comes next is read ahead.
#[test]
fn the_cd_rom_drive_reads_at_double_speed() {
    use super::cdrom::{CdRom, Disc};
    let mut cd = CdRom::at(150 * 1000);
    cd.change(Disc::new(Box::new(vec![7u8; 300 * 2048])));
    cd.set(0x20, 4);
    let mut memory = vec![0; 32 * 512];
    // The bus has four clocks to the machine's one, so a block is 4000: how long one takes from a time.
    let mut read = |cd: &mut CdRom, block, count, from: u64| {
        for (register, data) in [(0x10, block), (0x14, count), (0x18, 0), (0x1C, 1)] {
            cd.set(register, data);
        }
        let mut now = from;
        while cd.reading() {
            assert_eq!((cd.register(8), cd.asking()), (1, false));
            cd.step(now);
            now += 10;
        }
        assert_eq!((cd.register(0x1C), cd.register(8), cd.asking()), (4, 9, true));
        cd.set(8, 8);
        assert!(cd.set(0x1C, 3));
        cd.give(&mut memory);
        assert_eq!((cd.register(0x1C), memory[count as usize * 512 - 1]), (0, 0x0707_0707));
        now - from
    };
    let near = |took: u64, wanted: u64| assert!(took.abs_diff(wanted) <= 40, "{took} {wanted}");
    near(read(&mut cd, 0, 32, 1_000_000), 32 * 4000);
    // Straight on, one that's asked for late has what's come since: but no more than there's room for.
    near(read(&mut cd, 32, 4, 1_136_000), 2 * 4000);
    near(read(&mut cd, 36, 32, 9_000_000), 32 * 10);
    // Somewhere else, it's from the beginning.
    near(read(&mut cd, 100, 2, 10_000_000), 2 * 4000);
    // And as fast as it can be, if that's what's wanted: a block each time it's looked at.
    cd.fast = true;
    near(read(&mut cd, 0, 32, 20_000_000), 32 * 10);
    cd.fast = false;
    near(read(&mut cd, 200, 1, 30_000_000), 4000);
    // Given up, there's no interrupt; taken out, there is.
    for (register, data) in [(0x10, 0), (0x1C, 1), (0x1C, 0)] {
        cd.set(register, data);
    }
    assert_eq!((cd.reading(), cd.asking(), cd.register(0x1C)), (false, false, 1));
    cd.set(0x1C, 1);
    cd.change(None);
    assert_eq!((cd.reading(), cd.register(8), cd.register(0x1C)), (false, 8, 2));
}

/// Through the machine: found, read into its fast memory, and the interrupt where the system looks for it.
#[test]
fn the_machine_has_a_cd_rom_drive() {
    use super::machine::{Machine, Setup};
    let mut machine = Machine::new(&Setup { ntsc: false, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
    machine.hardware.cd.change(super::cdrom::Disc::new(Box::new((0..4096u32).map(|n| (n / 2048) as u8 + 1).collect::<Vec<u8>>())));
    // lea $D80100,a0 ; move.l (a0),d0 ; moveq #1,d1 ; move.l d1,$20(a0) ; move.l d1,$10(a0) ; move.l d1,$14(a0)
    // move.l #$07C01000,$18(a0) ; move.l d1,$1C(a0) ; .wait: cmpi.l #4,$1C(a0) ; bne .wait ; moveq #3,d1
    // move.l d1,$1C(a0) ; move.l $1C(a0),d2 ; bra *
    let words: [u16; 30] = [
        0x41F9, 0x00D8, 0x0100, 0x2010, 0x7201, 0x2141, 0x20, 0x2141, 0x10, 0x2141, 0x14, 0x217C, 0x07C0, 0x1000, 0x18, 0x2141, 0x1C, 0x0CA8, 0, 4, 0x1C, 0x66F6, 0x7203, 0x2141, 0x1C,
        0x2428, 0x1C, 0x60FE, 0, 0,
    ];
    machine.start_program(&words.map(u16::to_be_bytes).concat(), 0);
    machine.frame();
    assert_eq!([0, 1, 2].map(|n| machine.cpu.state.r[n]), [0x4344_524D, 3, 0]);
    assert_eq!([0x7C0_1000, 0x7C0_17FC, 0x7C0_1800].map(|at| machine.hardware.peek(at)), [0x0202_0202, 0x0202_0202, 0]);
    assert!(!machine.hardware.board.lines.ports);
    machine.hardware.cd.change(None);
    machine.frame();
    assert!(machine.hardware.board.lines.ports);
}

/// A high-density disk at half speed for Paula's bits, and at full speed for Mary's faster ones; an ordinary disk is
/// nothing she can read then.
#[test]
fn a_high_density_disk_turns_at_full_speed_for_mary() {
    use super::machine::{Machine, Setup};
    let data: Vec<u8> = (0..22 * 512u32).map(|i| (i * 7 + i / 512) as u8).collect();
    let track = crate::machine::floppy::encode(0, &data);
    let ready = |length: u16, quick: bool| {
        let mut words: Vec<u16> = vec![
            0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, 0x13FC, 0x00FF, 0x00BF, 0xD300,
            0x13FC, 0x007F, 0x00BF, 0xD100, 0x13FC, 0x0077, 0x00BF, 0xD100, // the motor on, and the first drive selected
            0x33FC, 0x8210, 0x00DF, 0xF096, 0x33FC, 0x4489, 0x00DF, 0xF07E, 0x33FC, 0x8400, 0x00DF, 0xF09E,
        ];
        // FASTA alone, or FASTB alone.
        words.extend([0x23FC, 0x8000, if quick { 0x0080 } else { 0x0100 }, 0x00DF, 0xF28C]);
        words.extend([0x23FC, 0x0001, 0x0000, 0x00DF, 0xF020, 0x33FC, length, 0x00DF, 0xF024, 0x33FC, length, 0x00DF, 0xF024]);
        words.extend([0x3039, 0x00DF, 0xF01E, 0x0800, 0x0001, 0x67F4, 0x33FC, 0x600D, 0x0000, 0x1000, 0x60FE]);
        let mut machine = Machine::new(&Setup { ntsc: false, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
        machine.start_program(&words.iter().flat_map(|word| word.to_be_bytes()).collect::<Vec<u8>>(), 0);
        machine
    };
    let done = |machine: &mut Machine| {
        (1..45).find(|_| {
            machine.frame();
            machine.hardware.peek(0x1000) >> 16 == 0x600D
        })
    };
    let long = track.len() as u16;
    for (quick, about) in [(false, 20..=23), (true, 10..=12)] {
        let mut machine = ready(0x8000 | long, quick);
        machine.insert(0, &[&data[..], &vec![0; 1_802_240 - data.len()]].concat()).unwrap();
        let frames = done(&mut machine).expect("it's read");
        assert!(about.contains(&frames), "read, {quick}: {frames}");
        let words: Vec<u16> = (0..u32::from(long)).map(|n| (machine.hardware.peek(0x1_0000 + (n & !1) * 2) >> if n & 1 == 0 { 16 } else { 0 }) as u16).collect();
        let begins = (0..track.len()).find(|&at| (0..6000).all(|i| words[i] == track[(at + i) % track.len()]));
        assert!(begins.is_some_and(|at| track[at] == 0x4489), "{quick}: {:04x?}", &words[..8]);

        let mut machine = ready(0xC000 | long, quick);
        for (n, pair) in track.chunks(2).enumerate() {
            machine.hardware.board.memory[0x4000 + n] = u32::from(pair[0]) << 16 | u32::from(pair[1]);
        }
        machine.insert(0, &vec![0; 1_802_240]).unwrap();
        machine.hardware.drives.all[0].as_mut().unwrap().disk().unwrap().writable = true;
        let frames = done(&mut machine).expect("it's written");
        assert!(about.contains(&frames), "written, {quick}: {frames}");
        assert!(machine.hardware.drives.written(0).is_some_and(|image| image[..data.len()] == data), "{quick}");
    }
    let mut machine = ready(0x9000, true);
    machine.insert(0, &vec![0; 901_120]).unwrap();
    assert_eq!(done(&mut machine), None);
}
