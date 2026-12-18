use super::*;
use crate::arm2_cpu::Bus;
use std::path::Path;

const IOC: u32 = 0x0320_0000;
const VIDC: u32 = 0x0340_0000;
const MEMC: u32 = 0x0360_0000;
const MILLISECOND: u64 = CLOCK / 1000;

/// A ROM from ARM source, assembled where the ROM is.
fn rom(source: &str) -> Vec<u8> {
    let source = format!(" org &3800000\n{source}\n");
    let assembly = crate::asm::assemble(&crate::asm::arm::Arm, Path::new("rom.s"), &source, &|_| Err("no files".into()));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let mut rom = assembly.image(0x0380_0000, assembly.highest().unwrap());
    rom.resize(0x8000, 0);
    rom
}

/// A board by itself, its registers written and read as a supervisor's program would.
fn board() -> Board {
    let mut board = Board::new(&[0; 64], 1 << 20, [0; 256], 44_100);
    board.load(0x0380_0000, false, false, false);
    board
}

impl Board {
    fn put(&mut self, address: u32, value: u32) {
        assert!(self.store(address, value, false, false, false), "{address:X}");
    }

    fn put_byte(&mut self, address: u32, value: u8) {
        assert!(self.store(address, u32::from(value) * 0x0101_0101, true, false, false), "{address:X}");
    }

    fn get(&mut self, address: u32) -> u32 {
        self.load(address, false, false, false).unwrap_or_else(|| panic!("{address:X}"))
    }

    fn get_byte(&mut self, address: u32) -> u8 {
        self.load(address, true, false, false).unwrap_or_else(|| panic!("{address:X}")) as u8
    }

    /// Lets time pass, a little at a time as a program's instructions would.
    fn wait(&mut self, ticks: u64) {
        let end = self.now + ticks;
        while self.now < end {
            self.now += 4;
            if self.now >= self.next {
                self.run_chips();
            }
        }
    }

    /// Waits until something is so, for at most some milliseconds.
    fn wait_until(&mut self, most: u64, what: &str, so: impl Fn(&mut Board) -> bool) {
        let end = self.now + most * MILLISECOND;
        while !so(self) {
            assert!(self.now < end, "{what} never came");
            self.wait(40);
        }
    }

    /// A mode set up on VIDC: 320 by 64 pixels of 8 MHz, so many bits each, in a line of 512 and a frame of 100.
    fn set_mode(&mut self, depth: u32) {
        let late = [19, 11, 7, 5][depth as usize];
        for (register, n) in [(0x80, 512 - 2), (0x84, 36 - 2), (0x88, 91 - 1), (0x8C, 115 - late), (0x90, 435 - late), (0x94, 459 - 1)] {
            self.put(VIDC, register << 24 | (n / 2) << 14);
        }
        for (register, n) in [(0xA0, 100), (0xA4, 3), (0xA8, 10), (0xAC, 18), (0xB0, 82), (0xB4, 90), (0xB8, 99), (0xBC, 99)] {
            self.put(VIDC, register << 24 | (n - 1) << 14);
        }
        self.put(VIDC, 0xE000_0000 | depth << 2);
        // Vinit and Vstart at 0, Vend at 64K; the video's fetching on.
        self.put(MEMC, 0);
        self.put(MEMC | 1 << 17, 0);
        self.put(MEMC | 2 << 17 | (0x1_0000 - 16) >> 2, 0);
        self.put(MEMC | 7 << 17 | 1 << 10, 0);
    }

    /// A whole frame from its start, and then the colour of any pixel of the shown part (or round it).
    fn look(&mut self) -> impl Fn(i32, i32) -> u32 + use<> {
        let frames = self.vidc.frames + 2;
        self.wait_until(100, "a picture", |b| b.vidc.frames >= frames);
        let (left, top, ..) = self.vidc.shown();
        let picture = self.vidc.picture.clone();
        move |x, y| {
            let at = ((y + top) as usize * picture.width + (x + left) as usize) * 4;
            u32::from_be_bytes([0, picture.pixels[at], picture.pixels[at + 1], picture.pixels[at + 2]])
        }
    }
}

#[test]
fn memc_maps_the_ram_a_page_at_a_time_and_guards_it() {
    // The address to write for each page size, from the data sheet's tables: (the control's bits, the page's shift,
    // how a physical page and a logical one are scattered).
    type Scatter = fn(u32, u32) -> u32;
    let sizes: [(u32, u32, Scatter); 4] = [
        (0, 12, |p, l| p | (l & 0x7FF) << 12 | (l >> 11) << 10),
        (1, 13, |p, l| (p & 0x3F) << 1 | p >> 6 | (l & 0x3FF) << 13 | (l >> 10) << 10),
        (2, 14, |p, l| (p & 0x1F) << 2 | p >> 5 | (l & 0x1FF) << 14 | (l >> 9) << 10),
        (3, 15, |p, l| (p & 0xF) << 3 | (p >> 4 & 1) | (p >> 5 & 1) << 2 | (p >> 6 & 1) << 1 | (l & 0xFF) << 15 | (l >> 8) << 10),
    ];
    for (bits, shift, scatter) in sizes {
        let mut board = Board::new(&[0; 64], 4 << 20, [0; 256], 44_100);
        assert_eq!(board.get(0), 0, "the ROM's at 0 until it's been read in its place");
        board.get(0x0380_0000);
        assert!(board.load(0, false, false, false).is_none(), "nothing's mapped yet");
        board.put(MEMC | 7 << 17 | bits << 2, 0);
        let logicals = 1u32 << (25 - shift);
        for (physical, logical) in [(0, 5), (1, 0), (127, logicals - 1), (64, logicals / 2 + 1), (37, 9), (18, logicals / 4)] {
            board.put(0x0380_0000 | scatter(physical, logical), 0);
            let (there, here) = ((logical << shift) + 0x124, 0x0200_0000 + (physical << shift) + 0x124);
            board.put(there, 0x1234_0000 | physical);
            assert_eq!(board.get(here), 0x1234_0000 | physical, "page {physical} at {logical}, 2^{shift} bytes");
        }
        // A page of the RAM is only ever in one place.
        board.put(0x0380_0000 | scatter(0, 20), 0);
        assert!(board.load(5 << shift, false, false, false).is_none());
        assert!(board.load(20 << shift, false, false, false).is_some());
        // Protection, and the operating system's mode: (who, the level, can read, can write).
        for (level, reads, writes) in [(0, true, true), (1, true, false), (2, false, false), (3, false, false)] {
            board.put(0x0380_0000 | scatter(0, 20) | level << 8, 0);
            assert_eq!(board.load(20 << shift, false, false, true).is_some(), reads, "user mode reading at {level}");
            assert_eq!(board.store(20 << shift, 1, false, false, true), writes, "user mode writing at {level}");
            assert!(board.store(20 << shift, 1, false, false, false), "the supervisor always can");
            board.put(MEMC | 7 << 17 | bits << 2 | 1 << 12, 0);
            assert!(board.load(20 << shift, false, false, true).is_some());
            assert_eq!(board.store(20 << shift, 1, false, false, true), level < 2, "the OS's mode writing at {level}");
            board.put(MEMC | 7 << 17 | bits << 2, 0);
        }
        for elsewhere in [0x0200_0000, IOC, VIDC] {
            assert!(!board.store(elsewhere, 0, false, false, true), "{elsewhere:X} is the supervisor's");
        }
    }
}

#[test]
fn memory_takes_the_ticks_memc_gives_it() {
    let mut board = board();
    let mut took = |address, sequential| {
        let before = board.now;
        board.load(address, false, sequential, false);
        board.now - before
    };
    assert_eq!([took(0x0200_0000, false), took(0x0200_0004, true), took(0x0200_000C, true), took(0x0200_0010, true)], [2, 1, 1, 2]);
    assert_eq!(took(0x0380_0000, true), 4, "the slowest ROM, which is what a reset asks for");
    board.put(MEMC | 7 << 17 | 2 << 6, 0);
    let before = board.now;
    board.get(0x0380_0000);
    assert_eq!(board.now - before, 2);
    // Fetching a picture slows the processor: 320 pixels of 8 bits are a hundred ticks of each line's 512.
    board.set_mode(3);
    board.wait_until(100, "the picture", |b| b.slowed != 0);
    assert_eq!(board.slowed, 256 * 100 / 412);
}

#[test]
fn the_timers_interrupt_at_their_time() {
    let mut board = board();
    // Every hundredth of a second, as RISC OS asks: 20000 at 2 MHz, less one.
    board.put_byte(IOC + 0x40, 0x1F);
    board.put_byte(IOC + 0x44, 0x4E);
    board.put_byte(IOC + 0x48, 0);
    let start = board.now;
    board.put_byte(IOC + 0x14, 0x7F);
    board.put_byte(IOC + 0x18, 0x20);
    assert!(!board.irq());
    for n in 1..=3 {
        board.wait_until(11, "the timer", |b| b.irq());
        let late = board.now - start - n * 10 * MILLISECOND;
        assert!(late < 60, "interrupt {n} was {late} ticks late");
        assert_eq!(board.get_byte(IOC + 0x14), 0x20);
        board.put_byte(IOC + 0x14, 0x20);
        assert!(!board.irq());
    }
    // Reading the count: held when asked, and two bytes of it.
    board.wait(4 * 1000);
    board.put_byte(IOC + 0x4C, 0);
    let count = u32::from(board.get_byte(IOC + 0x40)) | u32::from(board.get_byte(IOC + 0x44)) << 8;
    assert!((18_950..19_000).contains(&count), "{count}");
    // The force bit, which is always asked for.
    board.put_byte(IOC + 0x18, 0x80);
    assert!(board.irq());
    board.put_byte(IOC + 0x18, 0);
    board.put_byte(IOC + 0x38, 0x80);
    assert!(board.fiq() && !board.irq());
}

#[test]
fn every_depth_of_pixel_comes_out_in_its_colour() {
    for depth in 0..4u32 {
        let mut board = board();
        board.set_mode(depth);
        // Each of the sixteen a colour of its own, and the border another.
        for n in 0..16 {
            board.put(VIDC, n << 26 | n | (15 - n) << 4 | 7 << 8);
        }
        board.put(VIDC, 0x4000_0F0F);
        for n in 0..0x4000u32 {
            board.put(0x0200_0000 + n * 4, n.wrapping_mul(0x9E37_79B1));
        }
        let pixel = board.look();
        let bits = 1 << depth;
        for (x, y) in [(0, 0), (1, 0), (7, 0), (319, 0), (0, 1), (100, 31), (319, 63)] {
            let at = (y * 320 + x) as u32 * bits;
            let value = board.peek_word(0x0200_0000 + (at / 32) * 4).unwrap() >> (at % 32) & ((1u64 << bits) - 1) as u32;
            let (mut red, mut green, mut blue) = (value & 15, 15 - (value & 15), 7);
            if depth == 3 {
                red = red & 7 | (value >> 4 & 1) << 3;
                green = green & 3 | (value >> 5 & 3) << 2;
                blue = blue & 7 | (value >> 7 & 1) << 3;
            }
            assert_eq!(pixel(x, y), red * 0x11_0000 + green * 0x1100 + blue * 0x11, "{bits} bits, at {x},{y}");
        }
        for (x, y) in [(-1, 0), (320, 0), (0, -1), (0, 64)] {
            assert_eq!(pixel(x, y), 0xFF_00FF, "the border at {x},{y}");
        }
    }
}

#[test]
fn a_change_part_way_down_or_across_shows_from_there() {
    let mut board = board();
    board.set_mode(2);
    board.put(VIDC, 0x0000_000F);
    let _ = board.look();
    // Wait for the line twenty down the shown part, and 200 pixels across it, and change the colour there.
    let (from, line) = (115, 18 + 20);
    board.wait_until(40, "the line", |b| b.vidc.line == line);
    let into = (board.now * 6 - (board.line_ends * 6 - 512 * 6)) / 6;
    board.wait(from + 200 - into);
    board.put(VIDC, 0x0000_0F00);
    let frames = board.vidc.frames;
    board.wait_until(40, "the end", |b| b.vidc.frames > frames);
    let (left, top, ..) = board.vidc.shown();
    let picture = &board.vidc.picture;
    let red = |x: i32, y: i32| picture.pixels[((y + top) as usize * picture.width + (x + left) as usize) * 4] == 255;
    assert!(red(0, 19) && red(319, 19) && red(150, 20));
    assert!(!red(250, 20) && !red(0, 21) && !red(319, 63));
    let turns = (150..250).find(|x| !red(*x, 20)).unwrap();
    assert!((195..=215).contains(&turns), "at {turns}");
}

#[test]
fn the_pointer_lies_over_the_picture_and_the_buffer_goes_round() {
    let mut board = board();
    board.set_mode(2);
    for n in 0..3 {
        board.put(VIDC, (n + 0x11) << 26 | 0xF << (n * 4));
    }
    // Vinit half-way to the end of a buffer of 32 lines: the picture goes round it.
    board.put(MEMC | (160 * 16) >> 2, 0);
    board.put(MEMC | 2 << 17 | (160 * 32 - 16) >> 2, 0);
    board.put(0x0200_0000 + 160 * 31, 1);
    board.put(VIDC, 0x0400_0FFF);
    // The pointer: two lines, at 10,5, with each of its colours and a gap.
    board.put(MEMC | 3 << 17 | 0x8000 >> 2, 0);
    board.put(0x0200_8000, 0b11_00_10_01);
    board.put(0x0200_8008, 0b01);
    board.put(VIDC, 0x9800_0000 | (115 + 10 - 6) << 13);
    board.put(VIDC, 0xB800_0000 | (18 + 5 - 1) << 14);
    board.put(VIDC, 0xBC00_0000 | (18 + 7 - 1) << 14);
    let pixel = board.look();
    assert_eq!([pixel(10, 5), pixel(11, 5), pixel(12, 5), pixel(13, 5)], [0xFF_0000, 0x00_FF00, 0, 0x00_00FF]);
    assert_eq!([pixel(10, 6), pixel(11, 6), pixel(10, 7), pixel(9, 5)], [0xFF_0000, 0, 0, 0]);
    assert_eq!([pixel(0, 14), pixel(0, 15), pixel(0, 16), pixel(0, 47)], [0, 0xFF_FFFF, 0, 0xFF_FFFF], "round the buffer");
    assert_eq!(board.vidc.pointer(&board.memc, &board.ram), Some((10, 5)));
}

#[test]
fn the_sound_goes_from_buffer_to_buffer_and_says_so() {
    let mut board = board();
    // A square wave of a kilohertz: 48 microseconds to a sample of all eight channels, so about 21 samples round.
    board.put(VIDC, 0xC000_0000 | (6 - 2));
    for channel in 0..8 {
        // All of them to the left.
        board.put(VIDC, 0x6000_0001 + (channel << 26));
    }
    for n in 0..0x100 {
        let loud = if n / 2 / 5 % 2 == 0 { 0xFEFE_FEFE } else { 0xFFFF_FFFF };
        board.put(0x0200_1000 + n * 4, loud);
        board.put(0x0200_2000 + n * 4, 0);
    }
    let buffer = |board: &mut Board, from: u32, bytes: u32| {
        board.put(MEMC | 5 << 17 | (from + bytes - 16) >> 2, 0);
        board.put(MEMC | 4 << 17 | from >> 2, 0);
    };
    buffer(&mut board, 0x1000, 0x400);
    board.put(MEMC | 6 << 17, 0);
    board.put_byte(IOC + 0x28, 2);
    assert!(board.irq(), "it has started on one, and asks for the next");
    buffer(&mut board, 0x2000, 0x400);
    assert!(!board.irq());
    board.put(MEMC | 7 << 17 | 1 << 11, 0);
    board.sound.ready.clear();
    let start = board.now;
    board.wait_until(20, "the next buffer", |b| b.irq());
    let took = (board.now - start) / 8;
    assert!((5900..6300).contains(&took), "1024 bytes of 6 microseconds took {took}");
    let heard = std::mem::take(&mut board.sound.ready);
    let turns = heard.windows(2).filter(|w| w[0].0 * w[1].0 < 0.0).count();
    assert!((24..=27).contains(&turns), "{turns} turns in 6 milliseconds");
    assert!(heard.iter().any(|s| s.0 > 0.9) && heard.iter().all(|s| s.1.abs() < 0.01), "on the left alone");
    board.wait(6 * MILLISECOND);
    let quiet = &board.sound.ready[board.sound.ready.len() - 40..];
    assert!(quiet.iter().all(|s| s.0.abs() < 0.01), "the second buffer's silence");
    // The steps are logarithmic, the last bit being the sign.
    let level = |byte| board.vidc.sound(0, byte).0;
    assert!((level(0xFE) - 1.0).abs() < 0.001 && (level(0xFF) + 1.0).abs() < 0.001 && level(0) == 0.0);
    assert!((1..128).all(|n| level(n * 2) > level(n * 2 - 2)));
}

/// A byte from the keyboard, when it comes.
fn from_keyboard(board: &mut Board) -> u8 {
    board.wait_until(20, "the keyboard", |b| b.get_byte(IOC + 0x20) & 0x80 != 0);
    board.get_byte(IOC + 4)
}

fn to_keyboard(board: &mut Board, byte: u8) {
    board.wait_until(5, "the link", |b| b.get_byte(IOC + 0x20) & 0x40 != 0);
    board.put_byte(IOC + 4, byte);
}

#[test]
fn the_keyboard_speaks_its_protocol() {
    let mut board = board();
    board.keyboard.key(keys::matrix::DELETE, true);
    assert_eq!(from_keyboard(&mut board), 0xFF, "it says it's there");
    for byte in [0xFF, 0xFE, 0xFD] {
        to_keyboard(&mut board, byte);
        assert_eq!(from_keyboard(&mut board), byte);
    }
    // Let send keys: the one already held is said first, a half at a time.
    to_keyboard(&mut board, 0x31);
    assert_eq!(from_keyboard(&mut board), 0xC3);
    to_keyboard(&mut board, 0x3F);
    assert_eq!(from_keyboard(&mut board), 0xC4);
    board.keyboard.key(keys::matrix::DELETE, false);
    board.keyboard.move_mouse(100, -3);
    to_keyboard(&mut board, 0x33);
    assert_eq!(from_keyboard(&mut board), 0xD3);
    to_keyboard(&mut board, 0x3F);
    assert_eq!(from_keyboard(&mut board), 0xD4);
    // Then the mouse, with no more than 63 at once.
    to_keyboard(&mut board, 0x33);
    for (x, y) in [(63, 0x7D), (37, 0)] {
        assert_eq!(from_keyboard(&mut board), x);
        to_keyboard(&mut board, 0x3F);
        assert_eq!(from_keyboard(&mut board), y);
        to_keyboard(&mut board, 0x33);
    }
    // Told to keep quiet, it does.
    to_keyboard(&mut board, 0x30);
    board.wait(MILLISECOND);
    board.keyboard.key(0x27, true);
    board.wait(10 * MILLISECOND);
    assert_eq!(board.get_byte(IOC + 0x20) & 0x80, 0);
    to_keyboard(&mut board, 5);
    board.wait(MILLISECOND);
    assert_eq!(board.keyboard.lights, 5);
    to_keyboard(&mut board, 0x20);
    assert_eq!(from_keyboard(&mut board), 0x81);
}

#[test]
fn characters_are_typed_on_their_keys() {
    assert_eq!(keys::key_for('a'), Some((0x3C, false)));
    assert_eq!(keys::key_for('Q'), Some((0x27, true)));
    assert_eq!(keys::key_for('"'), Some((0x46, true)));
    assert_eq!(keys::key_for('\r'), Some((0x47, false)));
    assert_eq!(keys::key_for('\u{A3}'), Some((0x1D, false)));
    assert_eq!(keys::key_for('/'), Some((0x57, false)));
    assert!((' '..='~').all(|c| keys::key_for(c).is_some()));
}

/// The clock chip's two lines, moved as a program moves them.
struct Lines<'a>(&'a mut Board);

impl Lines<'_> {
    fn set(&mut self, data: bool, clock: bool) {
        self.0.put_byte(IOC, 0xFC | u8::from(data) | u8::from(clock) << 1);
        self.0.wait(40);
    }

    fn start(&mut self) {
        for (data, clock) in [(true, true), (false, true), (false, false)] {
            self.set(data, clock);
        }
    }

    fn stop(&mut self) {
        for (data, clock) in [(false, false), (false, true), (true, true)] {
            self.set(data, clock);
        }
    }

    fn bit(&mut self, data: bool) -> bool {
        self.set(data, false);
        self.set(data, true);
        let seen = self.0.get_byte(IOC) & 1 != 0;
        self.set(data, false);
        seen
    }

    /// A byte to the chip; whether it answered.
    fn send(&mut self, byte: u8) -> bool {
        for n in (0..8).rev() {
            self.bit(byte >> n & 1 != 0);
        }
        !self.bit(true)
    }

    fn receive(&mut self, more: bool) -> u8 {
        let byte = (0..8).fold(0, |byte, _| byte << 1 | u8::from(self.bit(true)));
        self.bit(!more);
        byte
    }

    fn read(&mut self, place: u8, count: usize) -> Vec<u8> {
        self.start();
        assert!(self.send(0xA0) && self.send(place));
        self.start();
        assert!(self.send(0xA1));
        let bytes = (0..count).map(|n| self.receive(n + 1 < count)).collect();
        self.stop();
        bytes
    }
}

#[test]
fn the_clock_and_its_memory_answer_on_their_two_wires() {
    let mut board = board();
    board.cmos.fixed_time = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).and_then(|d| d.and_hms_opt(21, 45, 7));
    let mut lines = Lines(&mut board);
    lines.start();
    assert!(!lines.send(0x50), "nobody else is there");
    lines.stop();
    lines.start();
    assert!([0xA0, 0x40, 0x12, 0x34, 0x56].into_iter().all(|b| lines.send(b)));
    lines.stop();
    assert_eq!(lines.read(0x40, 3), [0x12, 0x34, 0x56]);
    assert_eq!(lines.read(0x41, 1), [0x34]);
    // Friday the 18th, in a year two past a leap year.
    assert_eq!(lines.read(2, 5), [0x07, 0x45, 0x21, 0x98, 0xB2]);
    // Set to five in the morning, it goes on from there.
    lines.start();
    assert!([0xA0, 4, 0x05].into_iter().all(|b| lines.send(b)));
    lines.stop();
    assert_eq!(lines.read(3, 2), [0x45, 0x05]);
    assert!(board.cmos.changed);
    board.cmos.memory[0x3F] = board.cmos.memory.iter().skip(0x10).fold(1u8, |s, b| s.wrapping_add(*b));
    board.cmos.set_year();
    assert_eq!(board.cmos.memory[0xC0..0xC2], [26, 20]);
    let sum = (0x10..0x100).filter(|n| *n != 0x3F).fold(1u8, |s, n| s.wrapping_add(board.cmos.memory[n]));
    assert_eq!(board.cmos.memory[0x3F], sum, "RISC OS's check is right again");
}

const FDC: u32 = 0x0331_0000;

/// Gives the controller a command and moves its bytes as the FIQ's program would; what it read, and its status.
fn disc_command(board: &mut Board, command: u8, out: &[u8]) -> (Vec<u8>, u8) {
    board.put_byte(FDC, command);
    let (mut read, mut sent) = (Vec::new(), 0);
    let end = board.now + 8 * CLOCK;
    loop {
        assert!(board.now < end, "command {command:X} never ended");
        board.wait(32);
        let asks = board.get_byte(IOC + 0x30);
        if asks & 1 != 0 {
            if out.is_empty() {
                read.push(board.get_byte(FDC + 12));
            } else {
                board.put_byte(FDC + 12, out.get(sent).copied().unwrap_or(0x4E));
                sent += 1;
            }
        }
        if asks & 2 != 0 {
            return (read, board.get_byte(FDC));
        }
    }
}

fn board_with_disc() -> Board {
    let mut board = board();
    let image: Vec<u8> = (0..819_200u32).map(|n| (n / 1024 + n % 251) as u8).collect();
    board.fdc.insert(0, Some(Floppy::from_image(&image).unwrap()));
    // Drive 0, side 0, the motor on; double density, and out of reset.
    board.put_byte(0x0335_0018, 0);
    board.put_byte(0x0335_0018, 8);
    board.put_byte(0x0335_0040, 0b1101_1110);
    board
}

#[test]
fn the_disc_controller_reads_writes_and_steps() {
    let mut board = board_with_disc();
    assert_ne!(board.get_byte(IOC) & 4, 0, "the drive's ready");
    assert_ne!(board.get_byte(IOC + 0x20) & 0x10, 0, "its disc has been changed");
    let (_, status) = disc_command(&mut board, 0x00, &[]);
    assert_eq!(status & 0x75, 0x24, "back at track 0, and up to speed");
    // Track 3's side 1, sector 2: the image has the sides by turns.
    board.put_byte(FDC + 12, 3);
    let (_, status) = disc_command(&mut board, 0x14, &[]);
    assert_eq!((status & 0x1D, board.get_byte(FDC + 4)), (0, 3));
    assert_eq!(board.get_byte(IOC + 0x20) & 0x10, 0, "moving the head is how it's known that's been seen");
    board.put_byte(0x0335_0040, 0b1100_1110);
    board.put_byte(FDC + 8, 2);
    let (bytes, status) = disc_command(&mut board, 0x80, &[]);
    let first = (3 * 10 + 5 + 2) * 1024u32;
    let want: Vec<u8> = (first..first + 1024).map(|n| (n / 1024 + n % 251) as u8).collect();
    assert_eq!((bytes.len(), status & 0x7F), (1024, 0));
    assert!(bytes == want);
    // Several at once end after the last there is, with a sector that isn't found.
    let (bytes, status) = disc_command(&mut board, 0x90, &[]);
    assert_eq!((bytes.len(), status & 0x10), (3 * 1024, 0x10));
    // Read an address, and one written over.
    let (address, _) = disc_command(&mut board, 0xC0, &[]);
    assert_eq!((address.len(), &address[..2], address[3]), (6, &[3u8, 1][..], 3));
    board.put_byte(FDC + 8, 4);
    let new: Vec<u8> = (0..1024u32).map(|n| (n * 7) as u8).collect();
    let (_, status) = disc_command(&mut board, 0xA0, &new);
    assert_eq!(status & 0x7F, 0);
    let disc = board.fdc.drives[0].disc.as_ref().unwrap();
    assert!(disc.changed);
    let at = (3 * 10 + 5 + 4) * 1024;
    assert!(disc.to_image()[at..at + 1024] == new);
    // One that isn't there, and the whole disc in single density, which is none of it.
    board.put_byte(FDC + 8, 9);
    assert_eq!(disc_command(&mut board, 0x80, &[]).1 & 0x10, 0x10);
    board.put_byte(0x0335_0018, 0b1010);
    board.put_byte(FDC + 8, 1);
    assert_eq!(disc_command(&mut board, 0x80, &[]).1 & 0x10, 0x10);
}

#[test]
fn a_track_can_be_formatted_afresh() {
    let mut board = board_with_disc();
    disc_command(&mut board, 0x00, &[]);
    // Nine sectors of 512 bytes, numbered from 1, as DOS has them.
    let mut track = vec![0x4E; 60];
    for number in 1..=9 {
        track.extend([0; 12]);
        track.extend([0xF5, 0xF5, 0xF5, 0xFE, 0, 0, number, 2, 0xF7]);
        track.extend([0x4E; 22]);
        track.extend([0; 12]);
        track.extend([0xF5, 0xF5, 0xF5, 0xFB]);
        track.extend([number * 16; 512]);
        track.push(0xF7);
        track.extend([0x4E; 80]);
    }
    let (_, status) = disc_command(&mut board, 0xF0, &track);
    assert_eq!(status & 0x7F, 0);
    board.put_byte(FDC + 8, 9);
    let (bytes, status) = disc_command(&mut board, 0x80, &[]);
    assert_eq!((bytes, status & 0x7F), (vec![0x90; 512], 0));
    board.put_byte(FDC + 8, 0);
    assert_eq!(disc_command(&mut board, 0x80, &[]).1 & 0x10, 0x10, "its old sector 0 has gone");
    let (raw, _) = disc_command(&mut board, 0xE0, &[]);
    assert!((6240..=6250).contains(&raw.len()), "{}", raw.len());
    assert!(Floppy::from_image(&[0; 1000]).is_err());
    assert_eq!(Floppy::from_image(&[0; 841_728]).unwrap().to_image().len(), 83 * 10_240, "a longer copy, to a whole cylinder");
}

#[test]
fn a_rom_runs_stops_at_a_breakpoint_and_steps() {
    let rom = rom(" b start\n dcd 0,0,0,0,0,0,0\nstart mov r3,#&3800000\n add pc,r3,#&28\n mov r0,#&2000000\n mov r1,#0\nloop add r1,r1,#1\n str r1,[r0]\n bl sub\n b loop\nsub mov r2,r1\n mov pc,r14");
    let mut machine = Archimedes::new(&rom, 1 << 20, Some([0; 256]), None);
    machine.frame();
    let count = machine.board.peek_word(0x0200_0000).unwrap();
    assert!(count > 1000, "{count}");
    // At the BL, the fifth instruction after the jump to the ROM's own address: stepped into, then over.
    let bl = 0x0380_0028 + 16;
    machine.stops.breakpoints.insert(bl);
    machine.frame();
    assert!(machine.stops.paused);
    assert_eq!(machine.cpu.pc, bl);
    machine.step();
    assert_eq!(machine.cpu.pc, bl + 8);
    machine.carry_on();
    machine.frame();
    let at = machine.cpu.r[1];
    assert_eq!(machine.cpu.pc, bl, "round to it again");
    machine.step_over();
    machine.frame();
    assert_eq!((machine.cpu.pc, machine.cpu.r[2]), (bl + 4, at));
    // A watched write.
    machine.stops.breakpoints.clear();
    machine.set_watched(vec![(0x10, 0x13)]);
    machine.board.put(0x0380_0000, 0);
    machine.board.put(0x10, 5);
    machine.carry_on();
    machine.frame();
    assert!(machine.stops.paused && machine.stops.reason.as_ref().is_some_and(|r| r.contains("&10")));
}

/// RISC OS itself, from a ROM of the person's own: `LIMONITER_RISCOS_ROM` names its one whole image, and
/// `LIMONITER_RISCOS_SHOT` a PNG to write. It comes up at its desktop with the icon bar along the bottom, the mouse
/// moves its pointer, and typing reaches its command line.
#[test]
#[ignore = "needs a RISC OS ROM"]
fn risc_os_comes_up_at_its_desktop() {
    let Some(path) = std::env::var_os("LIMONITER_RISCOS_ROM") else { return };
    let rom = std::fs::read(path).unwrap();
    let mut machine = Archimedes::new(&rom, 4 << 20, None, None);
    let start = std::time::Instant::now();
    for _ in 0..1500 {
        machine.frame();
    }
    println!("30 seconds of it took {:?}", start.elapsed());
    let before = machine.pointer().expect("a pointer on the desktop");
    machine.move_mouse(40, 10);
    for _ in 0..20 {
        machine.frame();
    }
    let after = machine.pointer().unwrap();
    assert!(after.0 > before.0 && after.1 < before.1, "{before:?} to {after:?}");
    // Following the host's pointer, it's there within a third of a second, or as near as its steps go.
    for to in [(100, 200), (500, 30), (639, 255), (0, 0), (320, 128)] {
        machine.point_at(Some(to));
        for _ in 0..17 {
            machine.frame();
        }
        let at = machine.pointer().unwrap();
        assert!((at.0 - to.0).abs() <= 2 && (at.1 - to.1).abs() <= 2, "{at:?}, not {to:?}");
    }
    if let Some(shot) = std::env::var_os("LIMONITER_RISCOS_SHOT") {
        let picture = machine.picture();
        let mut encoder = png::Encoder::new(std::fs::File::create(shot).unwrap(), picture.width as u32, picture.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&picture.pixels).unwrap();
    }
    let (_, _, width, height) = machine.shown();
    assert_eq!((width, height), (640, 256));
    assert!(machine.board.cmos.memory[0x40..].iter().any(|b| *b != 0), "it has put its own settings in the blank memory");
}
