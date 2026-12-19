//! The Acorn Atom built into Limoniter: its 6502 at 1 MHz, 32K of RAM and 6K of video RAM, the MC6847 for its
//! picture (see `mc6847`), and the 8255 PPI that reads its keyboard, chooses the 6847's mode, clicks its speaker
//! and reads its tape and the 6847's field sync. Its ROMs (BASIC, its kernel, and floating point) are the
//! person's own (see `acorn_roms`). Programs are .atm files, put in memory as the kernel's LOAD would leave them,
//! and Atom BASIC listings; its tapes (a UEF, a recording, an .atm) are played into PC5 as its own tones, and what
//! it sends through PC0 and PC1 is recorded (see `atom_tape`).
//!
//! The memory map, the 8255's wiring and the keyboard's matrix are the Atom's technical manual's and "Atomic
//! Theory and Practice" (David Johnson-Davies, 1979), checked against MAME's Atom driver (BSD licence); the 8255's
//! modes are Intel's data sheet's.

use crate::acorn_common::{Acorn, Debugger, Typist, WrittenTape};
use crate::m6502_cpu::{Bus, Cpu};
use std::time::Instant;

/// An Atom program file (.atm): a 22-byte header (the name in 16 bytes, then where it loads, where it starts and
/// how long it is), then the bytes. Its name, load and execution addresses, and bytes.
pub fn read_atm(bytes: &[u8]) -> Result<(String, u16, u16, Vec<u8>), String> {
    if bytes.len() < 22 {
        return Err(crate::i18n::tr("This is too short to be an Atom program.").into());
    }
    let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let (load, exec, length) = (word(16), word(18), usize::from(word(20)));
    if bytes.len() < 22 + length || bytes[..16].iter().any(|b| *b != 0 && !(0x20..0x7F).contains(b)) {
        return Err(crate::i18n::tr("This isn't an Atom program: its header doesn't match its length.").into());
    }
    let name = bytes[..16].iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect();
    Ok((name, load, exec, bytes[22..22 + length].to_vec()))
}

/// Where Atom BASIC's program text starts, and the address an Atom BASIC program saved to tape is started at
/// (BASIC's own RUN).
pub const TEXT_START: u16 = 0x2900;
pub const BASIC_RUN: u16 = 0xC2B2;

/// Whether a file is a BASIC program: started at BASIC's RUN, or loaded at the text space. Machine code often loads
/// there too; it starts somewhere inside itself, and not with the return that begins BASIC's text.
pub fn is_basic_file(load: u16, exec: u16, bytes: &[u8]) -> bool {
    let inside = (usize::from(load)..usize::from(load) + bytes.len()).contains(&usize::from(exec));
    exec == BASIC_RUN || (load == TEXT_START && (!inside || bytes.first() == Some(&0x0D)))
}

/// A listing as Atom BASIC keeps it: each line a carriage return, its number (high byte first) and its text as
/// typed after the number; the program ends with a carriage return and &FF. Lines without a number are an error.
pub fn program<S: AsRef<str>>(lines: &[S]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let line = line.as_ref().trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let trimmed = line.trim_start();
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        let number: u16 = trimmed[..digits].parse().map_err(|_| crate::i18n::tf!("Line {} has no line number, which Atom BASIC needs.", index + 1))?;
        if number > 32767 {
            return Err(crate::i18n::tf!("Line {} is numbered {number}; Atom BASIC's lines go up to 32767.", index + 1));
        }
        out.push(0x0D);
        out.extend_from_slice(&number.to_be_bytes());
        out.extend(trimmed[digits..].chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }));
    }
    out.extend_from_slice(&[0x0D, 0xFF]);
    Ok(out)
}

/// An .atm file of bytes: the name (up to 13 characters, in capitals, padded with zeros to 16), where it loads
/// and starts, and its length.
pub fn atm(name: &str, load: u16, exec: u16, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 22];
    let name: String = name.split('.').next().unwrap_or(name).chars().filter(|c| c.is_ascii_alphanumeric()).take(13).collect::<String>().to_ascii_uppercase();
    out[..name.len()].copy_from_slice(name.as_bytes());
    out[16..18].copy_from_slice(&load.to_le_bytes());
    out[18..20].copy_from_slice(&exec.to_le_bytes());
    out[20..22].copy_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// The 6847's frame at 60 a second, in cycles of the Atom's 1 MHz clock: 262 lines of 64 µs.
const LINE_CYCLES: u64 = 64;
const FRAME_CYCLES: u64 = 262 * LINE_CYCLES;
/// The lines the 6847's field sync is low for: from the bottom of the picture to the top of the next.
const SYNC_LINES: std::ops::Range<u64> = 216..262;
const TEST_RATE: u32 = 44_100;

/// The keyboard's ten rows of six keys (bit 0 first), with what each types unshifted and shifted.
const KEYS: [[(&str, Option<(char, char)>); 6]; 10] = [
    [("", None), ("3", Some(('3', '#'))), ("-", Some(('-', '='))), ("G", Some(('G', 'g'))), ("Q", Some(('Q', 'q'))), ("ESC", None)],
    [("", None), ("2", Some(('2', '"'))), (",", Some((',', '<'))), ("F", Some(('F', 'f'))), ("P", Some(('P', 'p'))), ("Z", Some(('Z', 'z')))],
    [("UP", None), ("1", Some(('1', '!'))), (";", Some((';', '+'))), ("E", Some(('E', 'e'))), ("O", Some(('O', 'o'))), ("Y", Some(('Y', 'y')))],
    [("RIGHT", None), ("0", Some(('0', '0'))), (":", Some((':', '*'))), ("D", Some(('D', 'd'))), ("N", Some(('N', 'n'))), ("X", Some(('X', 'x')))],
    [("LOCK", None), ("DELETE", None), ("9", Some(('9', ')'))), ("C", Some(('C', 'c'))), ("M", Some(('M', 'm'))), ("W", Some(('W', 'w')))],
    [("^", Some(('^', '^'))), ("COPY", None), ("8", Some(('8', '('))), ("B", Some(('B', 'b'))), ("L", Some(('L', 'l'))), ("V", Some(('V', 'v')))],
    [("]", Some((']', ']'))), ("RETURN", Some(('\n', '\n'))), ("7", Some(('7', '\''))), ("A", Some(('A', 'a'))), ("K", Some(('K', 'k'))), ("U", Some(('U', 'u')))],
    [("\\", Some(('\\', '\\'))), ("", None), ("6", Some(('6', '&'))), ("@", Some(('@', '@'))), ("J", Some(('J', 'j'))), ("T", Some(('T', 't')))],
    [("[", Some(('[', '['))), ("", None), ("5", Some(('5', '%'))), ("/", Some(('/', '?'))), ("I", Some(('I', 'i'))), ("S", Some(('S', 's')))],
    [("SPACE", Some((' ', ' '))), ("", None), ("4", Some(('4', '$'))), (".", Some(('.', '>'))), ("H", Some(('H', 'h'))), ("R", Some(('R', 'r')))],
];

/// A key: its row and bit, or SHIFT, CTRL and REPT, which have lines of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Matrix(u8, u8),
    Shift,
    Ctrl,
    Rept,
}

pub fn named(name: &str) -> Option<Key> {
    match name {
        "SHIFT" => return Some(Key::Shift),
        "CTRL" => return Some(Key::Ctrl),
        "REPT" => return Some(Key::Rept),
        _ => {}
    }
    KEYS.iter().enumerate().find_map(|(row, keys)| keys.iter().position(|(n, _)| !n.is_empty() && n.eq_ignore_ascii_case(name)).map(|bit| Key::Matrix(row as u8, bit as u8)))
}

/// The keys to type a character. The Atom has no small letters: they're typed as capitals.
pub fn keys_for(c: char) -> Option<Vec<Key>> {
    let c = match c {
        '\r' => '\n',
        c if c.is_ascii_lowercase() => c.to_ascii_uppercase(),
        c => c,
    };
    if c == '\u{1B}' {
        return named("ESC").map(|k| vec![k]);
    }
    let all = || KEYS.iter().enumerate().flat_map(|(row, keys)| keys.iter().enumerate().map(move |(bit, (_, types))| (Key::Matrix(row as u8, bit as u8), *types)));
    all().find_map(|(k, t)| t.filter(|(p, _)| *p == c).map(|_| vec![k])).or_else(|| all().find_map(|(k, t)| t.filter(|(_, s)| *s == c).map(|_| vec![Key::Shift, k])))
}

/// The Atom key where a PC key sits (as MAME lays them).
fn for_pc_key(key: eframe::egui::Key) -> Option<Key> {
    use eframe::egui::Key as K;
    let name = match key {
        K::Escape => "ESC",
        K::Tab | K::End => "COPY",
        K::Enter => "RETURN",
        K::Space => "SPACE",
        K::Backspace | K::Delete => "DELETE",
        K::ArrowUp | K::ArrowDown => "UP",
        K::ArrowLeft | K::ArrowRight => "RIGHT",
        K::Home => "REPT",
        K::Minus => "-",
        K::Equals => ":",
        K::Semicolon => ";",
        K::Quote => "[",
        K::OpenBracket => "@",
        K::CloseBracket => "\\",
        K::Backslash => "]",
        K::Backtick => "^",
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

/// Everything on the 6502's bus.
pub(crate) struct System {
    pub ram: Vec<u8>,
    pub video: Vec<u8>,
    basic: Vec<u8>,
    float: Vec<u8>,
    kernel: Vec<u8>,
    /// The 8255's port A and C outputs and its control word.
    port_a: u8,
    port_c: u8,
    control: u8,
    pub clock: u64,
    /// The keys down: each row's six, and SHIFT, CTRL and REPT.
    pub rows: [u8; 10],
    pub shift: bool,
    pub ctrl: bool,
    pub rept: bool,
    picture: Vec<u8>,
    pub frames: u64,
    sound_phase: f64,
    level_sum: f32,
    level_count: u32,
    rate: u32,
    pub samples: Vec<f32>,
    pub console: crate::debug_console::Console,
    pub blocked: std::collections::BTreeSet<u16>,
    pub touches: crate::watchpoints::Touches,
    /// The tape in the cassette player and the level it gives PC5 now; what the tone output has sent.
    pub tape: Option<crate::atom_tape::Player>,
    tape_level: bool,
    pub recorder: crate::atom_tape::Recorder,
}

impl System {
    pub fn peek(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x7FFF => self.ram[usize::from(address)],
            0x8000..=0x97FF => self.video[usize::from(address - 0x8000)],
            0xB000..=0xB3FF => self.ppi_peek((address & 3) as u8),
            // The printer's 6522, as it is with no printer used: the kernel looks at &B80C before each letter it shows,
            // and if that isn't 0 it waits for the printer to be ready.
            0xB800..=0xBBFF => 0,
            0xC000..=0xCFFF => self.basic.get(usize::from(address & 0x0FFF)).copied().unwrap_or(0xFF),
            0xD000..=0xDFFF => self.float.get(usize::from(address & 0x0FFF)).copied().unwrap_or(0xFF),
            0xF000..=0xFFFF => self.kernel.get(usize::from(address & 0x0FFF)).copied().unwrap_or(0xFF),
            _ => 0xFF,
        }
    }

    fn mode(&self) -> crate::mc6847::Mode {
        crate::mc6847::Mode { graphics: self.port_a & 0x10 != 0, gm: self.port_a >> 5, css: self.port_c & 0x08 != 0 }
    }

    /// The 8255's ports as read: B the keyboard's columns (low for a key down) with CTRL and SHIFT; C's top half
    /// the 2.4 kHz signal, the tape, REPT and the 6847's field sync.
    fn ppi_peek(&self, register: u8) -> u8 {
        match register {
            0 => self.port_a,
            1 => {
                let row = usize::from(self.port_a & 0x0F);
                let keys = self.rows.get(row).copied().unwrap_or(0);
                !keys & 0x3F | if self.ctrl { 0 } else { 0x40 } | if self.shift { 0 } else { 0x80 }
            }
            2 => {
                let line = (self.clock % FRAME_CYCLES) / LINE_CYCLES;
                // 2403.85 Hz: a half cycle every 208 µs.
                let tone = (self.clock / 208) & 1 == 1;
                (self.port_c & 0x0F) | if tone { 0x10 } else { 0 } | if self.tape_level { 0x20 } else { 0 } | if self.rept { 0 } else { 0x40 } | if SYNC_LINES.contains(&line) { 0 } else { 0x80 }
            }
            _ => self.control,
        }
    }

    fn ppi_write(&mut self, register: u8, value: u8) {
        match register {
            0 => self.port_a = value,
            1 => {}
            2 => {
                self.port_c = (self.port_c & 0xF0) | (value & 0x0F);
                self.recorder.port_c(self.clock, self.port_c);
            }
            _ => {
                if value & 0x80 != 0 {
                    self.control = value;
                } else {
                    // A bit of port C set or cleared on its own.
                    let bit = (value >> 1) & 7;
                    if value & 1 != 0 {
                        self.port_c |= 1 << bit;
                    } else {
                        self.port_c &= !(1 << bit);
                    }
                    self.recorder.port_c(self.clock, self.port_c);
                }
            }
        }
    }

    /// A cycle of the 1 MHz clock: the frame drawn as it ends, and the speaker's level sampled.
    fn cycle(&mut self) {
        self.clock += 1;
        if let Some(tape) = &mut self.tape {
            self.tape_level = tape.tick();
        }
        if self.clock.is_multiple_of(FRAME_CYCLES) {
            crate::mc6847::draw(self.mode(), &self.video, &mut self.picture);
            self.frames += 1;
        }
        self.level_sum += if self.port_c & 0x04 != 0 { 0.2 } else { -0.2 };
        self.level_count += 1;
        let due = self.clock as f64 * f64::from(self.rate) / 1_000_000.0;
        if due - self.sound_phase >= 1.0 {
            self.sound_phase += 1.0;
            self.samples.push(self.level_sum / self.level_count.max(1) as f32);
            self.level_sum = 0.0;
            self.level_count = 0;
        }
    }
}

impl Bus for System {
    fn read(&mut self, address: u16) -> u8 {
        self.cycle();
        self.peek(address)
    }

    fn write(&mut self, address: u16, value: u8) {
        self.cycle();
        if address == crate::debug_console::ACORN_ADDRESS {
            self.console.put(value);
        }
        match address {
            0x0000..=0x7FFF if !self.blocked.contains(&address) => {
                self.touches.note(crate::watchpoints::Access::Write, u32::from(address), value);
                self.ram[usize::from(address)] = value;
            }
            0x8000..=0x97FF => self.video[usize::from(address - 0x8000)] = value,
            0xB000..=0xB3FF => self.ppi_write((address & 3) as u8, value),
            _ => {}
        }
    }
}

/// What's to happen at the prompt.
#[derive(Clone, Debug)]
pub enum Load {
    Nothing,
    /// A BASIC program put in the text space and RUN.
    Basic(Vec<u8>),
    /// Machine code put at its address and LINKed.
    Code { bytes: Vec<u8>, load: u16, exec: u16 },
    /// Something typed at the prompt.
    Type(String),
}

pub struct Atom {
    pub cpu: Cpu,
    pub(crate) sys: System,
    pub debug: Debugger,
    typist: Typist<Key>,
    held: Vec<Key>,
    shift: bool,
    ctrl: bool,
    pub load: Load,
    pub at_prompt: bool,
    /// A load from tape typed from F9: the tape starts once it's typed, and this is typed once the tape has played.
    after_tape: Option<String>,
    /// The frames since that load was typed, before the tape is played.
    tape_wait: u32,
    last: Instant,
    owed: f64,
    speaker: Option<crate::speaker::Speaker>,
    muted: bool,
    dc: (f32, f32),
    #[cfg(test)]
    pub heard: Vec<f32>,
}

impl Atom {
    /// The Atom with its BASIC (MAME's 8K ROM, BASIC then the kernel; or 4K by itself, with the kernel's 4K), and
    /// its floating-point ROM if there is one.
    pub fn new(basic: Vec<u8>, kernel: Option<Vec<u8>>, float: Option<Vec<u8>>, speaker: Option<crate::speaker::Speaker>) -> Atom {
        let (basic, kernel) = if basic.len() == 8192 { (basic[..4096].to_vec(), basic[4096..].to_vec()) } else { (basic, kernel.unwrap_or_default()) };
        let rate = speaker.as_ref().map_or(TEST_RATE, |s| s.rate);
        let mut sys = System {
            ram: vec![0; 0x8000],
            video: vec![0; 0x1800],
            basic,
            float: float.unwrap_or_default(),
            kernel,
            port_a: 0,
            port_c: 0,
            control: 0x8A,
            clock: 0,
            rows: [0; 10],
            shift: false,
            ctrl: false,
            rept: false,
            picture: Vec::new(),
            frames: 0,
            sound_phase: 0.0,
            level_sum: 0.0,
            level_count: 0,
            rate,
            samples: Vec::new(),
            console: Default::default(),
            blocked: Default::default(),
            touches: Default::default(),
            tape: None,
            tape_level: false,
            recorder: Default::default(),
        };
        crate::mc6847::draw(sys.mode(), &sys.video, &mut sys.picture);
        let mut cpu = Cpu { s: 0xFD, ..Cpu::default() };
        cpu.reset(&mut sys);
        Atom { cpu, sys, debug: Debugger::default(), typist: Typist::new(3, 3), held: Vec::new(), shift: false, ctrl: false, load: Load::Nothing, at_prompt: false, after_tape: None, tape_wait: 0, last: Instant::now(), owed: 0.0, speaker, muted: false, dc: (0.0, 0.0), #[cfg(test)] heard: Vec::new() }
    }

    /// An .atm file: BASIC (loaded at the text space, or started at BASIC's RUN) to be RUN, anything else LINKed.
    pub fn load_run(&mut self, run: &crate::running::Runnable) -> Result<(), String> {
        if run.format == crate::running::Format::Uef {
            // A tape: played as the Atom's tones once its first file's load has been typed, then BASIC's RUN.
            let pieces = crate::bbc_tape::read_uef(&run.bytes)?;
            let files = crate::atom_tape::read_files(&pieces);
            let (name, file) = files.first().ok_or_else(|| crate::i18n::tr("No Atom program is on this tape: its blocks start with four asterisks."))?;
            let (_, load, exec, bytes) = read_atm(file)?;
            self.sys.tape = Some(crate::atom_tape::Player::new(crate::atom_tape::Signal::from_pieces(&pieces)));
            let basic = is_basic_file(load, exec, &bytes);
            self.tape_wait = 0;
            self.load = Load::Type(if basic { format!("LOAD\"{name}\"\r") } else { format!("*RUN\"{name}\"\r") });
            self.after_tape = Some(if basic { "RUN\r".into() } else { String::new() });
            return Ok(());
        }
        let (_, load, exec, bytes) = read_atm(&run.bytes)?;
        self.load = if is_basic_file(load, exec, &bytes) { Load::Basic(bytes) } else { Load::Code { bytes, load, exec } };
        Ok(())
    }

    /// The tape played once a load from F9 has been typed, and what follows typed once it has played.
    fn follow_tape(&mut self) {
        if self.after_tape.is_none() || self.typing() {
            return;
        }
        let Some(tape) = &mut self.sys.tape else { return };
        if !tape.playing && !tape.ended() {
            // The kernel says PLAY TAPE and waits for a key: it's given time to say it, then the key, then the tape.
            self.tape_wait += 1;
            tape.playing = self.tape_wait > 40;
            if self.tape_wait == 20 {
                self.type_text("\r");
            }
        } else if tape.ended() {
            let then = self.after_tape.take().unwrap_or_default();
            self.type_text(&then);
        }
    }

    fn instruction(&mut self, breaks: bool) -> Result<(), String> {
        if breaks {
            let sys = &self.sys;
            if let Some(reason) = self.debug.should_stop(&self.cpu, &|a| sys.peek(a as u16)) {
                self.debug.stop(self.cpu.pc, reason);
                return Ok(());
            }
        }
        self.debug.stopped = None;
        // BASIC's prompt reads its line through OSRDCH, &FFE3.
        if self.cpu.pc == 0xFFE3 && !self.at_prompt {
            self.at_prompt = true;
            self.at_the_prompt();
        }
        let pc = self.cpu.pc;
        self.cpu.step(&mut self.sys);
        if self.cpu.jammed {
            self.debug.stop(self.cpu.pc, None);
            return Err(crate::i18n::tf!("The 6502 has jammed: the instruction at #{:04X} stops the processor.", self.cpu.pc.wrapping_sub(1)));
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
                // The text space starts at the page in ?18 (#29 unless it's been moved).
                let page = match self.sys.ram[0x12] {
                    page @ 0x04..=0x7F => u16::from(page) << 8,
                    _ => TEXT_START,
                };
                for (i, byte) in program.iter().enumerate() {
                    if let Some(at) = self.sys.ram.get_mut(usize::from(page) + i) {
                        *at = *byte;
                    }
                }
                self.type_text("RUN\r");
            }
            Load::Code { bytes, load, exec } => {
                for (i, byte) in bytes.iter().enumerate() {
                    let at = load.wrapping_add(i as u16);
                    match at {
                        0x0000..=0x7FFF => self.sys.ram[usize::from(at)] = *byte,
                        0x8000..=0x97FF => self.sys.video[usize::from(at - 0x8000)] = *byte,
                        _ => {}
                    }
                }
                self.type_text(&format!("LINK #{exec:X}\r"));
            }
            Load::Type(text) => self.type_text(&text),
        }
    }

    fn press_keys(&mut self) {
        let mut rows = [0u8; 10];
        let (mut shift, mut ctrl, mut rept) = (self.shift, self.ctrl, false);
        let mut down = self.held.clone();
        if let Some(typed) = self.typist.frame() {
            down.extend(typed);
        }
        for key in down {
            match key {
                Key::Matrix(row, bit) => rows[usize::from(row)] |= 1 << bit,
                Key::Shift => shift = true,
                Key::Ctrl => ctrl = true,
                Key::Rept => rept = true,
            }
        }
        self.sys.rows = rows;
        self.sys.shift = shift;
        self.sys.ctrl = ctrl;
        self.sys.rept = rept;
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

    /// The text screen as text: the 6847's characters, inverse ones as capitals too, graphics as spaces.
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        (0..16)
            .map(|row| {
                self.sys.video[row * 32..row * 32 + 32]
                    .iter()
                    .map(|b| if b & 0x40 != 0 { ' ' } else { let c = b & 0x3F; char::from(if c < 0x20 { c + 0x40 } else { c }) })
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }
}

impl Acorn for Atom {
    fn name(&self) -> &'static str {
        "Acorn Atom"
    }

    fn catch_up(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.debug.paused {
            self.last = now;
            return Ok(());
        }
        self.owed = (self.owed + now.duration_since(self.last).as_secs_f64() * 1_000_000.0 / FRAME_CYCLES as f64).min(5.0);
        self.last = now;
        while self.owed >= 1.0 && !self.debug.paused {
            self.owed -= 1.0;
            self.frame()?;
        }
        Ok(())
    }

    fn frame(&mut self) -> Result<(), String> {
        self.press_keys();
        if self.at_prompt {
            self.follow_tape();
        }
        let end = (self.sys.clock / FRAME_CYCLES + 1) * FRAME_CYCLES;
        while self.sys.clock < end && !self.debug.paused {
            self.instruction(true)?;
        }
        if self.sys.clock >= end {
            self.debug.frames += 1;
        }
        self.sound();
        Ok(())
    }

    fn picture(&self) -> (usize, usize, &[u8]) {
        (crate::mc6847::WIDTH, crate::mc6847::HEIGHT, &self.sys.picture)
    }

    fn aspect(&self) -> f32 {
        4.0 / 3.0
    }

    fn pc_key(&mut self, key: eframe::egui::Key, pressed: bool) {
        if matches!(key, eframe::egui::Key::F12) {
            if pressed {
                self.break_key();
            }
            return;
        }
        let Some(atom) = for_pc_key(key) else {
            return;
        };
        self.held.retain(|k| *k != atom);
        if pressed {
            self.held.push(atom);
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
        // The kernel waits for every key to be up before it listens for one, so a letter already down as it starts to is
        // lost: nothing is pressed for a moment first.
        if !self.typist.busy() {
            self.typist.push(Vec::new());
        }
        for c in text.chars() {
            if let Some(keys) = keys_for(c) {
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
        for _ in 0..60 * 5 {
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
        let tape = self.sys.tape.as_ref()?;
        Some(crate::i18n::tf!("Tape {}% through{}", (tape.progress() * 100.0) as u32, if tape.playing { crate::i18n::tr(", playing") } else { "" }))
    }

    fn has_tape(&self) -> bool {
        self.sys.tape.is_some()
    }

    fn tape_can_be_fast(&self) -> bool {
        false
    }

    fn tape_playing(&self) -> Option<bool> {
        self.sys.tape.as_ref().map(|t| t.playing)
    }

    fn play_tape(&mut self, on: bool) {
        if let Some(tape) = &mut self.sys.tape {
            tape.playing = on && !tape.ended();
        }
    }

    /// A tape for the cassette player: a recording (a WAV), a UEF or an .atm, as the Atom's tones; put in stopped,
    /// to be played once the Atom is told to load.
    fn insert_tape_file(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        let signal = match ending.as_str() {
            "uef" => crate::atom_tape::Signal::from_pieces(&crate::bbc_tape::read_uef(bytes)?),
            "atm" => crate::atom_tape::Signal::from_atm(bytes)?,
            _ => crate::atom_tape::Signal::from_recording(bytes, name)?,
        };
        self.after_tape = None;
        self.sys.tape = Some(crate::atom_tape::Player::new(signal));
        Ok(())
    }

    fn tape_written(&self) -> bool {
        self.sys.recorder.busy()
    }

    /// The tones sent read back: the whole tape as a UEF, and each file on it as an .atm.
    fn written_tape(&self) -> Option<WrittenTape> {
        if !self.sys.recorder.busy() {
            return None;
        }
        let pieces = self.sys.recorder.signal(self.sys.clock).pieces();
        if !pieces.iter().any(|p| matches!(p, crate::bbc_tape::Piece::Byte(..))) {
            return None;
        }
        let uef = crate::media::write::uef::write(&pieces, crate::media::write::uef::Target::Atom);
        Some(WrittenTape { uef, files: crate::atom_tape::read_files(&pieces) })
    }
}

#[cfg(test)]
#[path = "atom_machine/tests.rs"]
pub(crate) mod tests;
