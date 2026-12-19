//! The Acorn Electron built into Limoniter: its 6502 at 2 MHz, slowed to 1 MHz whenever it touches RAM (and held
//! off RAM altogether while modes 0 to 3 are being drawn), and its ULA, which does everything else: the picture
//! (modes 0 to 6), the one-channel sound, the cassette, the keyboard (read through ROM pages 8 and 9), ROM paging
//! and the interrupts. Its ROMs (its MOS, and BBC BASIC II) are the person's own (see `acorn_roms`).
//!
//! The ULA's registers, interrupts, paging rule, palette and screen layout are the Acorn Electron Advanced User
//! Guide's (Bray, Dickens and Holmes, 1984) as MAME's Electron ULA (BSD licence) implements them, read to check
//! behaviour; the keyboard's matrix is MAME's electron driver's. Nothing was copied.

use crate::acorn_common::{Acorn, Debugger, Typist, WrittenTape};
use crate::bbc_machine::Load;
use crate::bbc_tape::{Heard, Recorder, Tape};
use crate::m6502_cpu::{Bus, Cpu};
use std::time::Instant;

/// Cycles of the 2 MHz clock in a line, lines in a frame.
const LINE_CYCLES: u64 = 128;
const FRAME_LINES: u64 = 312;
const FRAME_CYCLES: u64 = LINE_CYCLES * FRAME_LINES;
/// The part of a line that's drawn, in 2 MHz cycles from its start.
const DRAWN_CYCLES: u64 = 80;
pub const WIDTH: usize = 768;
pub const HEIGHT: usize = 288;
/// Where the drawn area sits in the picture: four microseconds of border either side, sixteen lines above.
const LEFT: usize = 64;
const TOP: usize = 16;
const TEST_RATE: u32 = 44_100;

// The interrupt status bits.
const POWER_ON: u8 = 0x02;
const DISPLAY_END: u8 = 0x04;
const RTC: u8 = 0x08;
const RECEIVE_FULL: u8 = 0x10;
const TRANSMIT_EMPTY: u8 = 0x20;
const HIGH_TONE: u8 = 0x40;

/// Each palette pen's red, green and blue bits: the register (from &FE08) and bit holding each.
const PENS: [(usize, [(usize, u8); 3]); 16] = [
    (0, [(1, 0), (1, 4), (0, 4)]),
    (1, [(7, 0), (7, 4), (6, 4)]),
    (2, [(1, 1), (1, 5), (0, 5)]),
    (3, [(7, 1), (7, 5), (6, 5)]),
    (4, [(3, 0), (3, 4), (2, 4)]),
    (5, [(5, 0), (5, 4), (4, 4)]),
    (6, [(3, 1), (3, 5), (2, 5)]),
    (7, [(5, 1), (5, 5), (4, 5)]),
    (8, [(1, 2), (0, 2), (0, 6)]),
    (9, [(7, 2), (6, 2), (6, 6)]),
    (10, [(1, 3), (0, 3), (0, 7)]),
    (11, [(7, 3), (6, 3), (6, 7)]),
    (12, [(3, 2), (2, 2), (2, 6)]),
    (13, [(5, 2), (4, 2), (4, 6)]),
    (14, [(3, 3), (2, 3), (2, 7)]),
    (15, [(5, 3), (4, 3), (4, 7)]),
];

/// The keyboard: each of the fourteen address lines' four keys, and what they type unshifted and shifted.
const KEYS: [[(&str, Option<(char, char)>); 4]; 14] = [
    [("RIGHT", None), ("COPY", None), ("", None), ("SPACE", Some((' ', ' ')))],
    [("LEFT", None), ("DOWN", None), ("RETURN", Some(('\n', '\n'))), ("DELETE", None)],
    [("-", Some(('-', '='))), ("UP", None), (":", Some((':', '*'))), ("", None)],
    [("0", Some(('0', '@'))), ("P", Some(('P', 'p'))), (";", Some((';', '+'))), ("/", Some(('/', '?')))],
    [("9", Some(('9', ')'))), ("O", Some(('O', 'o'))), ("L", Some(('L', 'l'))), (".", Some(('.', '>')))],
    [("8", Some(('8', '('))), ("I", Some(('I', 'i'))), ("K", Some(('K', 'k'))), (",", Some((',', '<')))],
    [("7", Some(('7', '\''))), ("U", Some(('U', 'u'))), ("J", Some(('J', 'j'))), ("M", Some(('M', 'm')))],
    [("6", Some(('6', '&'))), ("Y", Some(('Y', 'y'))), ("H", Some(('H', 'h'))), ("N", Some(('N', 'n')))],
    [("5", Some(('5', '%'))), ("T", Some(('T', 't'))), ("G", Some(('G', 'g'))), ("B", Some(('B', 'b')))],
    [("4", Some(('4', '$'))), ("R", Some(('R', 'r'))), ("F", Some(('F', 'f'))), ("V", Some(('V', 'v')))],
    [("3", Some(('3', '#'))), ("E", Some(('E', 'e'))), ("D", Some(('D', 'd'))), ("C", Some(('C', 'c')))],
    [("2", Some(('2', '"'))), ("W", Some(('W', 'w'))), ("S", Some(('S', 's'))), ("X", Some(('X', 'x')))],
    [("1", Some(('1', '!'))), ("Q", Some(('Q', 'q'))), ("A", Some(('A', 'a'))), ("Z", Some(('Z', 'z')))],
    [("ESCAPE", None), ("FUNC", None), ("CTRL", None), ("SHIFT", None)],
];

/// The signs on the cursor keys, typed with CTRL (and SHIFT for the second of each).
const CURSOR_SIGNS: [(&str, char, char); 4] = [("RIGHT", '\\', '|'), ("LEFT", '^', '~'), ("DOWN", '_', '}'), ("UP", '\u{A3}', '{')];

/// A key: its address line and data bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(u8, u8);

pub fn named(name: &str) -> Option<Key> {
    KEYS.iter().enumerate().find_map(|(line, keys)| keys.iter().position(|(n, _)| !n.is_empty() && n.eq_ignore_ascii_case(name)).map(|bit| Key(line as u8, bit as u8)))
}

const SHIFT: Key = Key(13, 3);
const CTRL: Key = Key(13, 2);

/// The keys to type a character, with CAPS LOCK on or off.
pub fn keys_for(c: char, caps_lock: bool) -> Option<Vec<Key>> {
    if c.is_ascii_alphabetic() {
        let key = named(&c.to_ascii_uppercase().to_string())?;
        return Some(if c.is_ascii_lowercase() == caps_lock { vec![SHIFT, key] } else { vec![key] });
    }
    let c = if c == '\r' { '\n' } else { c };
    if c == '\u{1B}' {
        return named("ESCAPE").map(|k| vec![k]);
    }
    if let Some((name, plain, _)) = CURSOR_SIGNS.iter().find(|(_, p, s)| *p == c || *s == c) {
        let key = named(name)?;
        return Some(if c == *plain { vec![CTRL, key] } else { vec![CTRL, SHIFT, key] });
    }
    let all = || KEYS.iter().enumerate().flat_map(|(line, keys)| keys.iter().enumerate().map(move |(bit, (_, types))| (Key(line as u8, bit as u8), *types)));
    all().find_map(|(k, t)| t.filter(|(p, _)| *p == c).map(|_| vec![k])).or_else(|| all().find_map(|(k, t)| t.filter(|(_, s)| *s == c).map(|_| vec![SHIFT, k])))
}

/// The Electron key where a PC key sits.
fn for_pc_key(key: eframe::egui::Key) -> Option<Key> {
    use eframe::egui::Key as K;
    let name = match key {
        K::Escape => "ESCAPE",
        K::Tab => "FUNC",
        K::Enter => "RETURN",
        K::Space => "SPACE",
        K::Backspace | K::Delete => "DELETE",
        K::End => "COPY",
        K::ArrowLeft => "LEFT",
        K::ArrowRight => "RIGHT",
        K::ArrowUp => "UP",
        K::ArrowDown => "DOWN",
        K::Minus => "-",
        K::Semicolon => ";",
        K::Quote => ":",
        K::Comma => ",",
        K::Period => ".",
        K::Slash => "/",
        _ => {
            let name = key.name();
            return (name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric())).then(|| named(name)).flatten();
        }
    };
    named(name)
}

/// Everything on the 6502's bus: RAM, the ROMs, and the ULA.
pub(crate) struct System {
    pub ram: Vec<u8>,
    os: Vec<u8>,
    basic: Vec<u8>,
    /// Sideways ROMs plugged in besides BASIC, each in the page it answers to.
    extra: Vec<(u8, Vec<u8>)>,
    page: u8,
    /// The ULA's registers: the interrupts' status and enables, the screen's start, the counter, the control
    /// register, and the eight palette registers (as written).
    status: u8,
    enables: u8,
    screen_start: u16,
    counter: u8,
    control: u8,
    palette: [u8; 8],
    cassette: u8,
    /// 2 MHz cycles since it was switched on.
    pub clock: u64,
    /// The screen address the next line starts at, and the picture being drawn and the last whole one.
    line_address: u16,
    picture: Vec<u8>,
    pub front: Vec<u8>,
    pub frames: u64,
    pub keys: [u8; 14],
    pub tape: Option<Tape>,
    /// What a program saves to tape, and when the byte being sent will have gone.
    pub recorder: Recorder,
    sent_at: Option<u64>,
    /// The square wave's phase, in cycles, and its level; the samples made.
    tone_left: u64,
    tone_high: bool,
    sound_phase: f64,
    rate: u32,
    pub samples: Vec<f32>,
    pub console: crate::debug_console::Console,
    pub blocked: std::collections::BTreeSet<u16>,
    pub touches: crate::watchpoints::Touches,
}

impl System {
    /// Whether the ULA's cassette is in output mode (the control register's bits 1 and 2), sending to the tape.
    fn output(&self) -> bool {
        (self.control >> 1) & 3 == 2
    }

    /// The time by its clock, in seconds.
    fn seconds(&self) -> f64 {
        self.clock as f64 / 2_000_000.0
    }

    fn mode(&self) -> u8 {
        (self.control >> 3) & 7
    }

    /// Bytes a line in the mode, the screen's size, and whether its rows have two blank lines below them.
    fn layout(&self) -> (u16, u16, bool) {
        match self.mode() {
            0..=2 => (80, 0x5000, false),
            3 => (80, 0x4000, true),
            6 => (40, 0x2000, true),
            _ => (40, 0x2800, false),
        }
    }

    /// Plugs a sideways ROM into a free page (the highest first, as the MOS looks from 15 down), which the MOS finds
    /// when it starts; the page it went in is returned.
    pub fn add_sideways_rom(&mut self, rom: Vec<u8>) -> Result<u8, String> {
        let page = [15u8, 14, 13, 12, 7, 6, 5, 4, 3, 2, 1, 0].into_iter().find(|p| !self.extra.iter().any(|(used, _)| used == p)).ok_or_else(|| crate::i18n::tr("Every sideways ROM page is taken.").to_string())?;
        self.extra.push((page, rom));
        Ok(page)
    }

    pub fn peek(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x7FFF => self.ram[usize::from(address)],
            0x8000..=0xBFFF => match self.page {
                8 | 9 => self.keyboard(address),
                10 | 11 => self.basic.get(usize::from(address & 0x3FFF)).copied().unwrap_or(0xFF),
                page => self.extra.iter().find(|(p, _)| *p == page).and_then(|(_, rom)| rom.get(usize::from(address & 0x3FFF) % rom.len().max(1)).copied()).unwrap_or(0xFF),
            },
            0xFC00..=0xFEFF => 0xFF,
            _ => self.os.get(usize::from(address & 0x3FFF)).copied().unwrap_or(0xFF),
        }
    }

    /// The keyboard, read through ROM pages 8 and 9: each address line held low adds its four keys.
    fn keyboard(&self, address: u16) -> u8 {
        (0..14).filter(|line| address & (1 << line) == 0).fold(0, |data, line| data | (self.keys[line] & 0x0F))
    }

    fn irq(&self) -> bool {
        self.status & self.enables & 0x7C != 0
    }

    fn update_status(&mut self) {
        if self.irq() {
            self.status |= 0x01;
        } else {
            self.status &= !0x01;
        }
    }

    fn flag(&mut self, bits: u8) {
        self.status |= bits;
        self.update_status();
    }

    fn ula_read(&mut self, register: u8) -> u8 {
        match register & 0x0F {
            0x0 => {
                let status = self.status | 0x80;
                self.status &= !POWER_ON;
                status
            }
            0x4 => {
                self.status &= !RECEIVE_FULL;
                self.update_status();
                self.cassette
            }
            _ => 0xFF,
        }
    }

    fn ula_write(&mut self, register: u8, value: u8) {
        match register & 0x0F {
            0x0 => {
                self.enables = value;
                self.update_status();
            }
            0x2 => self.screen_start = (self.screen_start & 0x7E00) | ((u16::from(value) & 0xE0) << 1),
            0x3 => self.screen_start = (self.screen_start & 0x01C0) | ((u16::from(value) & 0x3F) << 9),
            0x4 => {
                self.cassette = value;
                self.status &= !TRANSMIT_EMPTY;
                self.update_status();
                // In output mode the byte goes to the tape at 1200 baud, and the register is empty again once
                // it's gone.
                if self.output() {
                    let busy = self.recorder.byte(value, 1200.0, self.seconds());
                    self.sent_at = Some(self.clock + (busy * 2_000_000.0) as u64 + 1);
                }
            }
            0x5 => {
                // Pages 8 to 11 (the keyboard and BASIC) can only be left for 12 to 15.
                let page = value & 0x0F;
                if !(8..12).contains(&self.page) || page >= 8 {
                    self.page = page;
                }
                let cleared = (if value & 0x10 != 0 { DISPLAY_END } else { 0 }) | (if value & 0x20 != 0 { RTC } else { 0 }) | (if value & 0x40 != 0 { HIGH_TONE } else { 0 });
                self.status &= !cleared;
                self.update_status();
            }
            0x6 => self.counter = value,
            0x7 => {
                self.control = value;
                if (value >> 1) & 3 == 2 {
                    self.status |= TRANSMIT_EMPTY;
                }
                // The tape records while the motor (bit 6) runs in output mode.
                let (on, now) = (self.output() && value & 0x40 != 0, self.seconds());
                self.recorder.set_running(on, now);
            }
            r => self.palette[usize::from(r - 8)] = value,
        }
    }

    /// A pen's colour as RGBA: the palette's bits are written inverted.
    fn pen(&self, pen: usize) -> [u8; 4] {
        let [r, g, b] = PENS[pen].1.map(|(register, bit)| if self.palette[register] & (1 << bit) == 0 { 255 } else { 0 });
        [r, g, b, 255]
    }

    /// Draws one line of the picture (`line` from the frame's start), from the screen address it's reached: the
    /// cells' bytes eight apart, each byte's pixels from its top bit down (modes 1 and 5 pair bits 7 and 3, 6 and
    /// 2...; mode 2 takes bits 7, 5, 3 and 1, then 6, 4, 2 and 0).
    fn draw_line(&mut self, line: u64) {
        let (bytes, size, gaps) = self.layout();
        let mode = self.mode();
        let y = line as usize + TOP;
        if y >= HEIGHT {
            return;
        }
        let pens: [[u8; 4]; 16] = std::array::from_fn(|p| self.pen(p));
        let cell_line = if gaps { line % 10 } else { line % 8 };
        let blank = line >= 256 || (gaps && (cell_line >= 8 || line >= 250));
        let base = u32::from(self.line_address);
        let ram = &self.ram;
        let row = &mut self.picture[y * WIDTH * 4..(y + 1) * WIDTH * 4];
        for pixel in row.chunks_mut(4) {
            pixel.copy_from_slice(&[0, 0, 0, 255]);
        }
        if blank {
            return;
        }
        let width = 640 / usize::from(bytes);
        for column in 0..usize::from(bytes) {
            let mut at = base + column as u32 * 8 + cell_line as u32;
            if at >= 0x8000 {
                at -= u32::from(size);
            }
            let byte = ram[(at & 0x7FFF) as usize];
            let bit = |n: usize| usize::from((byte >> n) & 1);
            let mut logical = [0usize; 8];
            let count = match mode {
                1 | 5 => {
                    for (i, pen) in logical.iter_mut().take(4).enumerate() {
                        *pen = (bit(7 - i) << 3) | (bit(3 - i) << 1);
                    }
                    4
                }
                2 => {
                    for (i, pen) in logical.iter_mut().take(2).enumerate() {
                        *pen = (bit(7 - i) << 3) | (bit(5 - i) << 2) | (bit(3 - i) << 1) | bit(1 - i);
                    }
                    2
                }
                _ => {
                    for (i, pen) in logical.iter_mut().enumerate() {
                        *pen = bit(7 - i) << 3;
                    }
                    8
                }
            };
            let each = width / count;
            for (i, pen) in logical.iter().take(count).enumerate() {
                for p in 0..each {
                    let x = LEFT + column * width + i * each + p;
                    row[x * 4..x * 4 + 4].copy_from_slice(&pens[*pen]);
                }
            }
        }
    }

    /// The end of a character row's last line: the next row starts a row of cells further on.
    fn next_line_address(&mut self, line: u64) {
        let (bytes, size, gaps) = self.layout();
        let last = if gaps { line % 10 == 9 } else { line % 8 == 7 };
        if last {
            let mut next = u32::from(self.line_address) + u32::from(bytes) * 8;
            if next >= 0x8000 {
                next -= u32::from(size);
            }
            self.line_address = next as u16;
        }
    }

    /// One 2 MHz cycle of the ULA: a line drawn as its drawn part ends, the interrupts at their lines, the frame
    /// at its end, and the sound's square wave.
    fn cycle(&mut self) {
        self.clock += 1;
        if self.sent_at.is_some_and(|at| self.clock >= at) {
            self.sent_at = None;
            self.flag(TRANSMIT_EMPTY);
        }
        let in_frame = self.clock % FRAME_CYCLES;
        let (line, at) = (in_frame / LINE_CYCLES, in_frame % LINE_CYCLES);
        if at == DRAWN_CYCLES {
            self.draw_line(line);
            self.next_line_address(line);
            if line == 99 {
                self.flag(RTC);
            }
            if line == 255 {
                self.flag(DISPLAY_END);
            }
        }
        if in_frame == 0 {
            self.line_address = self.screen_start;
            self.frames += 1;
            std::mem::swap(&mut self.front, &mut self.picture);
        }
        // The counter's square wave: 1 MHz over 32 times one more than it, while the ULA makes sound.
        if self.tone_left == 0 {
            self.tone_left = 32 * (u64::from(self.counter) + 1);
            self.tone_high = !self.tone_high;
        }
        self.tone_left -= 1;
        if self.clock.is_multiple_of(2) {
            // A level a microsecond, averaged into the speaker's samples.
            let due = self.clock as f64 * f64::from(self.rate) / 2_000_000.0;
            if due - self.sound_phase >= 1.0 {
                self.sound_phase += 1.0;
                let on = (self.control >> 1) & 3 == 1;
                self.samples.push(if on && self.tone_high { 0.25 } else if on { -0.25 } else { 0.0 });
            }
        }
    }

    /// Waits for RAM: in modes 0 to 3 the ULA has it while a line is drawn; then the 6502 runs at 1 MHz for it.
    fn wait_for_ram(&mut self) {
        if self.mode() <= 3 {
            let in_frame = self.clock % FRAME_CYCLES;
            let (line, at) = (in_frame / LINE_CYCLES, in_frame % LINE_CYCLES);
            if line < 256 && at < DRAWN_CYCLES {
                for _ in at..DRAWN_CYCLES {
                    self.cycle();
                }
            }
        }
        self.cycle();
        if self.clock & 1 == 1 {
            self.cycle();
        }
    }

    fn slow(&self, address: u16) -> bool {
        address < 0x8000 || ((0x8000..0xC000).contains(&address) && matches!(self.page, 8 | 9))
    }
}

impl Bus for System {
    fn read(&mut self, address: u16) -> u8 {
        if self.slow(address) {
            self.wait_for_ram();
        } else {
            self.cycle();
        }
        if (0xFE00..=0xFEFF).contains(&address) {
            return self.ula_read((address & 0x0F) as u8);
        }
        self.peek(address)
    }

    fn write(&mut self, address: u16, value: u8) {
        if address == crate::debug_console::ACORN_ADDRESS {
            self.console.put(value);
        }
        if self.slow(address) {
            self.wait_for_ram();
        } else {
            self.cycle();
        }
        match address {
            0xFE00..=0xFEFF => self.ula_write((address & 0x0F) as u8, value),
            0x0000..=0x7FFF if !self.blocked.contains(&address) => {
                self.touches.note(crate::watchpoints::Access::Write, u32::from(address), value);
                self.ram[usize::from(address)] = value;
            }
            _ => {}
        }
    }
}

pub struct Electron {
    pub cpu: Cpu,
    pub(crate) sys: System,
    pub debug: Debugger,
    typist: Typist<Key>,
    held: Vec<Key>,
    shift: bool,
    ctrl: bool,
    pub load: Load,
    pub at_prompt: bool,
    last: Instant,
    owed: f64,
    speaker: Option<crate::speaker::Speaker>,
    muted: bool,
    dc: (f32, f32),
    #[cfg(test)]
    pub heard: Vec<f32>,
}

impl Electron {
    /// The Electron with its MOS (16K, or the 32K ROM with BASIC in its first half) and BBC BASIC II.
    pub fn new(os: Vec<u8>, basic: Option<Vec<u8>>, speaker: Option<crate::speaker::Speaker>) -> Electron {
        let (os, basic) = if os.len() == 32768 { (os[16384..].to_vec(), os[..16384].to_vec()) } else { (os, basic.unwrap_or_default()) };
        let rate = speaker.as_ref().map_or(TEST_RATE, |s| s.rate);
        let mut sys = System {
            ram: vec![0; 0x8000],
            os,
            basic,
            extra: Vec::new(),
            page: 0,
            status: POWER_ON | TRANSMIT_EMPTY,
            enables: 0,
            screen_start: 0x3000,
            counter: 0,
            control: 0,
            palette: [0; 8],
            cassette: 0,
            clock: 0,
            line_address: 0x3000,
            picture: vec![0; WIDTH * HEIGHT * 4],
            front: vec![0; WIDTH * HEIGHT * 4],
            frames: 0,
            keys: [0; 14],
            tape: None,
            recorder: Recorder::default(),
            sent_at: None,
            tone_left: 0,
            tone_high: false,
            sound_phase: 0.0,
            rate,
            samples: Vec::new(),
            console: Default::default(),
            blocked: Default::default(),
            touches: Default::default(),
        };
        let mut cpu = Cpu { s: 0xFD, ..Cpu::default() };
        cpu.reset(&mut sys);
        Electron { cpu, sys, debug: Debugger::default(), typist: Typist::new(3, 2), held: Vec::new(), shift: false, ctrl: false, load: Load::Nothing, at_prompt: false, last: Instant::now(), owed: 0.0, speaker, muted: false, dc: (0.0, 0.0), #[cfg(test)] heard: Vec::new() }
    }

    /// What a disc (read by Limoniter: the Electron has no disc drive of its own) or a tape runs.
    pub fn load_run(&mut self, run: &crate::running::Runnable) -> Result<(), String> {
        use crate::running::Format;
        match run.format {
            Format::Ssd | Format::Dsd => {
                let image = crate::bbc_disc::Image::new(run.bytes.to_vec(), run.format == Format::Dsd);
                let file = crate::bbc_disc::what_to_run(&image)?;
                self.load = if file.is_basic() { Load::Basic(file.bytes) } else { Load::Code { bytes: file.bytes, load: file.load as u16, exec: file.exec as u16 } };
            }
            Format::Uef => {
                let pieces = crate::bbc_tape::read_uef(&run.bytes)?;
                let basic = crate::bbc_tape::first_file(&pieces).is_none_or(|(_, _, exec)| matches!(exec & 0xFFFF, 0x8023 | 0x802B));
                self.sys.tape = Some(Tape::new(pieces));
                self.load = Load::Type(if basic { "CHAIN \"\"\r".into() } else { "*RUN\r".into() });
            }
            Format::Rom => {
                self.sys.add_sideways_rom(crate::sideways_rom::image(&run.bytes)?)?;
                self.load = Load::Type("*HELP\r".into());
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn instruction(&mut self, breaks: bool) -> Result<(), String> {
        if breaks {
            let sys = &self.sys;
            if let Some(reason) = self.debug.should_stop(&self.cpu, &|a| sys.peek(a as u16)) {
                self.debug.stop(self.cpu.pc, reason);
                return Ok(());
            }
        }
        self.debug.stopped = None;
        if self.cpu.pc == 0xFFF1 && self.cpu.a == 0 && !self.at_prompt {
            self.at_prompt = true;
            self.at_the_prompt();
        }
        let pc = self.cpu.pc;
        if self.sys.irq() && !self.cpu.i {
            self.cpu.interrupt(&mut self.sys, false);
        } else {
            self.cpu.step(&mut self.sys);
        }
        if self.cpu.jammed {
            self.debug.stop(self.cpu.pc, None);
            return Err(crate::i18n::tf!("The 6502 has jammed: the instruction at &{:04X} stops the processor.", self.cpu.pc.wrapping_sub(1)));
        }
        let touched = self.sys.touches.take();
        self.debug.instructions += 1;
        if !touched.is_empty() {
            let sys = &self.sys;
            let peek = |a: u32| sys.peek(a as u16);
            if let Some(hit) = touched.iter().find_map(|(what, address, value)| self.debug.watcher.judge(*what, *address, *value, &peek)) {
                self.debug.stop(self.cpu.pc, Some(hit.reason(Some(u32::from(pc)), 4)));
            }
        }
        Ok(())
    }

    fn at_the_prompt(&mut self) {
        match std::mem::replace(&mut self.load, Load::Nothing) {
            Load::Nothing => {}
            Load::Basic(program) => {
                let page = u16::from(self.sys.ram[0x18]) << 8;
                for (i, byte) in program.iter().enumerate() {
                    if let Some(at) = self.sys.ram.get_mut(usize::from(page) + i) {
                        *at = *byte;
                    }
                }
                let top = page.wrapping_add(program.len() as u16);
                for at in [0x12usize, 0x00, 0x02] {
                    self.sys.ram[at..at + 2].copy_from_slice(&top.to_le_bytes());
                }
                self.type_text("RUN\r");
            }
            Load::Code { bytes, load, exec } => {
                for (i, byte) in bytes.iter().enumerate() {
                    if let Some(at) = self.sys.ram.get_mut(usize::from(load) + i) {
                        *at = *byte;
                    }
                }
                self.type_text(&format!("CALL &{exec:X}\r"));
            }
            Load::Type(text) => self.type_text(&text),
        }
    }

    fn press_keys(&mut self) {
        let mut keys = [0u8; 14];
        let mut down = self.held.clone();
        if let Some(typed) = self.typist.frame() {
            down.extend(typed);
        }
        if self.shift {
            down.push(SHIFT);
        }
        if self.ctrl {
            down.push(CTRL);
        }
        for Key(line, bit) in down {
            keys[usize::from(line)] |= 1 << bit;
        }
        self.sys.keys = keys;
    }

    /// CAPS LOCK's light: bit 7 of the control register.
    pub fn caps_lock(&self) -> bool {
        self.sys.control & 0x80 != 0
    }

    fn tape(&mut self, seconds: f64) {
        let motor = self.sys.control & 0x40 != 0 && (self.sys.control >> 1) & 3 == 0;
        if !motor {
            return;
        }
        let Some(tape) = &mut self.sys.tape else { return };
        for heard in tape.play(seconds) {
            match heard {
                Heard::Carrier => self.sys.flag(HIGH_TONE),
                Heard::Quiet => {}
                Heard::Byte(byte) => {
                    self.sys.cassette = byte;
                    self.sys.flag(RECEIVE_FULL);
                }
            }
        }
    }

    fn sound(&mut self) {
        let samples = std::mem::take(&mut self.sys.samples);
        #[cfg(test)]
        self.heard.extend_from_slice(&samples);
        let Some(speaker) = self.speaker.as_ref().filter(|_| !self.muted) else {
            return;
        };
        for x in samples {
            let (last_in, last_out) = self.dc;
            let out = x - last_in + 0.995 * last_out;
            self.dc = (x, out);
            speaker.push(out, out);
        }
    }

    /// The screen's text in modes 4 and 6 aren't kept as text, so the tests read memory instead; this is the
    /// mode the ULA shows.
    #[cfg(test)]
    pub fn mode(&self) -> u8 {
        self.sys.mode()
    }
}

impl Acorn for Electron {
    fn name(&self) -> &'static str {
        "Acorn Electron"
    }

    fn catch_up(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.debug.paused {
            self.last = now;
            return Ok(());
        }
        self.owed = (self.owed + now.duration_since(self.last).as_secs_f64() * 2_000_000.0 / FRAME_CYCLES as f64).min(5.0);
        self.last = now;
        while self.owed >= 1.0 && !self.debug.paused {
            self.owed -= 1.0;
            self.frame()?;
        }
        Ok(())
    }

    fn frame(&mut self) -> Result<(), String> {
        self.press_keys();
        let end = (self.sys.clock / FRAME_CYCLES + 1) * FRAME_CYCLES;
        let mut tape_at = self.sys.clock;
        while self.sys.clock < end && !self.debug.paused {
            self.instruction(true)?;
            if self.sys.clock - tape_at >= 1000 {
                self.tape((self.sys.clock - tape_at) as f64 / 2_000_000.0);
                tape_at = self.sys.clock;
            }
        }
        self.tape((self.sys.clock - tape_at) as f64 / 2_000_000.0);
        if self.sys.clock >= end {
            self.debug.frames += 1;
        }
        self.sound();
        Ok(())
    }

    fn picture(&self) -> (usize, usize, &[u8]) {
        (WIDTH, HEIGHT, &self.sys.front)
    }

    fn aspect(&self) -> f32 {
        crate::bbc_video::ASPECT
    }

    fn pc_key(&mut self, key: eframe::egui::Key, pressed: bool) {
        if matches!(key, eframe::egui::Key::F12) {
            if pressed {
                self.break_key();
            }
            return;
        }
        let Some(electron) = for_pc_key(key) else {
            return;
        };
        self.held.retain(|k| *k != electron);
        if pressed {
            self.held.push(electron);
        }
        self.press_keys();
    }

    fn modifiers(&mut self, shift: bool, ctrl: bool) {
        if (shift, ctrl) != (self.shift, self.ctrl) {
            self.shift = shift;
            self.ctrl = ctrl;
            self.press_keys();
        }
    }

    fn release_all(&mut self) {
        if !self.held.is_empty() || self.shift || self.ctrl {
            self.held.clear();
            self.shift = false;
            self.ctrl = false;
            self.press_keys();
        }
    }

    fn type_text(&mut self, text: &str) {
        let caps = self.caps_lock();
        for c in text.chars() {
            if let Some(keys) = keys_for(c, caps) {
                self.typist.push(keys);
            }
        }
    }

    fn typing(&self) -> bool {
        self.typist.busy() || !matches!(self.load, Load::Nothing)
    }

    fn break_key(&mut self) {
        self.typist.clear();
        self.cpu.reset(&mut self.sys);
    }

    fn debug(&mut self) -> &mut Debugger {
        &mut self.debug
    }

    fn debug_ref(&self) -> &Debugger {
        &self.debug
    }

    fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    fn memory(&self) -> Vec<u8> {
        (0..=0xFFFFu16).map(|a| self.sys.peek(a)).collect()
    }

    fn poke(&mut self, address: u16, bytes: &[u8]) {
        for (i, byte) in bytes.iter().enumerate() {
            let at = usize::from(address) + i;
            if at < 0x8000 {
                self.sys.ram[at] = *byte;
            }
        }
    }

    fn step(&mut self) -> Result<(), String> {
        self.debug.instructions = 0;
        self.debug.paused = false;
        self.debug.stopped = None;
        self.debug.stop_reason = None;
        let result = self.instruction(false);
        self.debug.stop(self.cpu.pc, None);
        result
    }

    fn step_over(&mut self) -> Result<(), String> {
        let pc = self.cpu.pc;
        if !crate::acorn_common::is_call(self.sys.peek(pc)) {
            return self.step();
        }
        self.debug.once = Some(pc.wrapping_add(3));
        self.debug.stop_reason = None;
        self.debug.paused = false;
        self.instruction(false)?;
        for _ in 0..50 * 5 {
            self.frame()?;
            if self.debug.paused {
                return Ok(());
            }
        }
        self.debug.once = None;
        self.debug.stop(self.cpu.pc, None);
        Ok(())
    }

    fn set_watchpoints(&mut self, list: Vec<crate::watchpoints::Resolved>) {
        let sys = &self.sys;
        let kept = self.debug.set_watchpoints(list, &|a| sys.peek(a as u16));
        self.sys.touches.set(&kept);
    }

    fn set_blocked(&mut self, addresses: Vec<u16>) {
        self.sys.blocked = addresses.into_iter().collect();
    }

    fn has_speaker(&self) -> bool {
        self.speaker.is_some()
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(speaker) = &self.speaker {
            speaker.clear();
        }
    }

    fn muted(&self) -> bool {
        self.muted
    }

    fn hush(&self, on: bool) {
        if let Some(speaker) = &self.speaker {
            speaker.hush(on);
        }
    }

    fn heard(&self) -> bool {
        !self.muted && !self.debug.paused && self.speaker.as_ref().is_some_and(|s| !s.hushed())
    }

    fn take_console(&mut self) -> Vec<String> {
        self.sys.console.take()
    }

    fn status(&self) -> Option<String> {
        if self.sys.recorder.running() {
            return Some(crate::i18n::tr("The cassette motor is on: anything saved now is recorded").into());
        }
        let tape = self.sys.tape.as_ref()?;
        let motor = self.sys.control & 0x40 != 0;
        Some(crate::i18n::tf!("Tape {}% through{}", (tape.progress() * 100.0) as u32, if motor { crate::i18n::tr(", playing") } else { "" }))
    }

    fn has_tape(&self) -> bool {
        self.sys.tape.is_some() || self.sys.recorder.written()
    }

    fn tape_fast(&self) -> bool {
        self.sys.tape.as_ref().map_or(self.sys.recorder.fast, |t| t.fast)
    }

    fn set_tape_fast(&mut self, fast: bool) {
        if let Some(tape) = &mut self.sys.tape {
            tape.fast = fast;
        }
        self.sys.recorder.fast = fast;
    }

    fn tape_written(&self) -> bool {
        self.sys.recorder.written()
    }

    fn written_tape(&self) -> Option<WrittenTape> {
        if !self.sys.recorder.written() {
            return None;
        }
        let pieces = self.sys.recorder.pieces(self.sys.seconds());
        Some(WrittenTape { uef: crate::media::write::uef::write(&pieces, crate::media::write::uef::Target::Electron), files: Vec::new() })
    }
}

#[cfg(test)]
#[path = "electron_machine/tests.rs"]
pub(crate) mod tests;
