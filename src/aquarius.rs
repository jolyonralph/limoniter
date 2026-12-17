//! The Mattel Aquarius (1983) built into Limoniter: a Z80 at 3.58 MHz with the system ROM and the character ROM the
//! person chooses (see `micro_roms`), its 40 by 25 screen of characters and the colour of each, its one-bit sound,
//! its keyboard, its cassette, 4K of RAM with the 16K or 32K cartridges, cartridges in its port, and the Mini
//! Expander's AY-3-8910 with its two hand controllers.
//!
//! The memory map and the ports are MAME's Aquarius driver's and the Aquarius+ project's technical reference
//! (read, not copied): the ROM to &1FFF; the characters at &3000 and their colours at &3400 (the high four bits
//! the ink, the low four the paper; the first of each, at &3000 and &3400, is the border's); RAM from &3800; more
//! RAM from &4000 with a memory cartridge; a game cartridge from &C000, its bytes read through the scrambler, whose
//! key the ROM writes to port &FF from the cartridge's header. Port &FC is the sound and the tape (bit 0 out and
//! in), &FD bit 0 is low while the picture is between frames, &FE the printer, &FF the keyboard (its eight columns
//! chosen by the address's top byte, a column by each line that's low, its keys in bits 0 to 5), and &F7 and &F6
//! the Mini Expander's AY: the register, then its value. The hand controllers are read through the AY's two I/O
//! registers, 14 and 15, their lines low while pressed (z88dk's Aquarius joystick routine reads them so: bit 0
//! down, 1 right, 2 up, 3 left, 6 the first button). There's no interrupt: programs watch port &FD.
//!
//! The cassette is the ROM's own CLOAD and CSAVE, given and taking whole bytes: the second edition (S2) ROM's
//! routines that read and write a byte, and look for and write the synchronisation runs, are caught where the
//! Aquarius+ programmer's guide (Curtis F. Kaylor) puts them, so a `.caq` tape loads at once and what CSAVE saves
//! is kept as one. F9 puts a BASIC program in memory as CLOAD would leave it, where the ROM's pointer TXTTAB says
//! (the system variables are z88dk's sbasic.inc names), and types RUN.

use crate::msbasic_z80 as ms;
use crate::z80_micro::{Beeper, Core, Hardware, Key, HEIGHT, WIDTH};
use rustzx_z80::{Z80, Z80Bus};

/// The Z80's clock, from the 7.16 MHz crystal, and the frames a second (the American Aquarius's).
pub const CLOCK: u64 = 3_579_545;
const FPS: u64 = 60;
const FRAME_T: u64 = CLOCK / FPS;
/// Lines in a frame, and those that show the picture (port &FD's bit 0 is high on them).
const LINES: u64 = 262;
const SHOWN: std::ops::Range<u64> = 16..216;

/// The keys on the matrix, by column (address lines A8 to A15) and bit (D0 to D5), as MAME's driver has them.
pub const COLUMNS: [[&str; 6]; 8] = [
    ["=", "BACKSPACE", ":", "RTN", ";", "."],
    ["-", "/", "0", "P", "L", ","],
    ["9", "O", "K", "M", "N", "J"],
    ["8", "I", "7", "U", "H", "B"],
    ["6", "Y", "G", "V", "C", "F"],
    ["5", "T", "4", "R", "D", "X"],
    ["3", "E", "S", "Z", "SPACE", "A"],
    ["2", "W", "1", "Q", "SHIFT", "CTL"],
];

pub const SHIFT: Key = (7, 4);
pub const CTL: Key = (7, 5);

/// A key by its name.
pub fn key(name: &str) -> Option<Key> {
    COLUMNS.iter().enumerate().find_map(|(column, keys)| keys.iter().position(|k| *k == name).map(|bit| (column, bit as u8)))
}

/// The signs SHIFT makes, by the key under them, as the keyboard's legends have them.
const SHIFTED: [(char, &str); 20] = [
    ('!', "1"), ('"', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('&', "6"), ('\'', "7"), ('(', "8"), (')', "9"), ('?', "0"),
    ('+', "="), ('*', ":"), ('@', ";"), ('>', "."), ('<', ","), ('_', "-"), ('^', "/"), ('\\', "BACKSPACE"), ('[', "P"), (']', "L"),
];

/// The keys that type a character. Capitals are the keys on their own, as BASIC wants them; small letters are
/// typed with SHIFT.
pub fn keys_for(c: char) -> Option<Vec<Key>> {
    let plain = match c {
        '\n' | '\r' => Some("RTN".to_string()),
        ' ' => Some("SPACE".to_string()),
        c if c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '=' | ':' | ';' | '.' | '-' | '/' | ',') => Some(c.to_string()),
        _ => None,
    };
    if let Some(name) = plain {
        return key(&name).map(|k| vec![k]);
    }
    if c.is_ascii_lowercase() {
        return Some(vec![SHIFT, key(&c.to_ascii_uppercase().to_string())?]);
    }
    let (_, under) = SHIFTED.iter().find(|(sign, _)| *sign == c)?;
    Some(vec![SHIFT, key(under)?])
}

/// The sixteen colours, as the TEA1002 colour encoder makes them: black, red, green, yellow, blue, violet, light
/// blue-green, white, light grey, blue-green, magenta, dark blue, light yellow, light green, orange, dark grey.
const PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0xC3, 0x00, 0x1B],
    [0x07, 0xBF, 0x00],
    [0xC8, 0xB9, 0x07],
    [0x00, 0x06, 0xB7],
    [0xB7, 0x00, 0xD1],
    [0x00, 0xC6, 0xA4],
    [0xFF, 0xFF, 0xFF],
    [0xBF, 0xBF, 0xBF],
    [0x40, 0xA6, 0x95],
    [0x83, 0x27, 0x90],
    [0x05, 0x0D, 0x68],
    [0xB9, 0xB1, 0x56],
    [0x3B, 0x97, 0x2E],
    [0xC0, 0x60, 0x20],
    [0x40, 0x40, 0x40],
];

/// The 40 by 25 characters' place in the picture: the full width, with a border above and below.
const TOP: usize = (HEIGHT - 200) / 2;

/// The S2 ROM's cassette routines (the Aquarius+ programmer's guide): reading a byte, looking for a synchronisation
/// run, writing a byte and a run, and the two that say "Press <PLAY>" or "<RECORD>" and wait for RETURN; and
/// where it reads the keyboard waiting for a key.
const RDBYTE: u16 = 0x1B4D;
const RDSYNC: u16 = 0x1BCE;
const WRBYTE: u16 = 0x1B8A;
const WRSYNC: u16 = 0x1BBC;
const PPLAY: u16 = 0x1B2E;
const PRECRD: u16 = 0x1B7F;
const INCHR: u16 = 0x1E7E;
const S2_ROM: u32 = 0x5CFA_5B42;

/// Where BASIC keeps the start of the program, and where its variables, arrays and free space start (z88dk's
/// sbasic.inc).
const TXTTAB: u16 = 0x384F;
const VARTAB: u16 = 0x38D6;
const ARYTAB: u16 = 0x38D8;
const STREND: u16 = 0x38DA;

/// How much RAM: the Aquarius's own 4K, or with the 16K or 32K cartridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    Plain,
    Plus16,
    Plus32,
}

impl Memory {
    fn top(self) -> u16 {
        match self {
            Memory::Plain => 0x3FFF,
            Memory::Plus16 => 0x7FFF,
            Memory::Plus32 => 0xBFFF,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Memory::Plain => "4K",
            Memory::Plus16 => "4K and the 16K cartridge",
            Memory::Plus32 => "4K and the 32K cartridge",
        }
    }

    pub const ALL: [Memory; 3] = [Memory::Plain, Memory::Plus16, Memory::Plus32];
}

/// The Mini Expander's hand controllers' lines (low while pressed): bit 0 down, 1 right, 2 up, 3 left, 6 the first
/// button, 5 the second.
pub const DOWN: u8 = 0x01;
pub const RIGHT: u8 = 0x02;
pub const UP: u8 = 0x04;
pub const LEFT: u8 = 0x08;
pub const FIRE: u8 = 0x40;
pub const FIRE2: u8 = 0x20;

pub struct Hw {
    console: crate::debug_console::Console,
    rom: Vec<u8>,
    chars: Vec<u8>,
    /// All 64K: the screen, the colours and the RAM up to `top` can be written.
    ram: Vec<u8>,
    top: u16,
    /// A game cartridge, at the top of memory, and the scrambler's key.
    cartridge: Option<Vec<u8>>,
    key: u8,
    t: u64,
    frame_start: u64,
    keys: [u8; 8],
    read_keys: bool,
    /// Whether the S2 ROM's routines are known, to catch them; and whether it has waited for a key since last asked.
    s2: bool,
    waited: bool,
    rgba: Vec<u8>,
    pub frames: u64,
    /// The Mini Expander's AY: its registers' values, the register chosen, the sound chip, and the hand
    /// controllers' lines.
    ay_regs: [u8; 16],
    ay_chosen: u8,
    ay: crate::chips::ay::Ay,
    pub pads: [u8; 2],
    pub beeper: Beeper,
    /// The tape: its bytes for CLOAD and how far it's been read, and what CSAVE has written.
    tape: Vec<u8>,
    tape_at: usize,
    pub saved: Vec<u8>,
    sound_bit: bool,
}

impl Hw {
    fn new(rom: Vec<u8>, chars: Vec<u8>, memory: Memory, cartridge: Option<Vec<u8>>, rate: u32) -> Hw {
        use crate::chips::SoundChip;
        let s2 = crate::z80_micro::crc32(&rom) == S2_ROM;
        let mut ay = crate::chips::ay::Ay::new(crate::chips::ay::Kind::Ay, (CLOCK / 2) as u32, crate::chips::ay::Stereo::Mono);
        ay.reset();
        Hw {
            console: Default::default(),
            rom,
            chars,
            ram: vec![0; 0x10000],
            top: memory.top(),
            cartridge,
            key: 0,
            t: 0,
            frame_start: 0,
            keys: [0x3F; 8],
            read_keys: false,
            s2,
            waited: false,
            rgba: vec![0; WIDTH * HEIGHT * 4],
            frames: 0,
            ay_regs: [0; 16],
            ay_chosen: 0,
            ay,
            pads: [0xFF; 2],
            beeper: Beeper::new(CLOCK, rate),
            tape: Vec::new(),
            tape_at: 0,
            saved: Vec::new(),
            sound_bit: false,
        }
    }

    fn tick(&mut self, n: u32) {
        self.t += u64::from(n);
        if self.t >= self.frame_start + FRAME_T {
            self.frame_start += FRAME_T;
            self.draw();
        }
    }

    /// The picture: each character from the character ROM in its ink on its paper, the border round them in the
    /// first character's.
    fn draw(&mut self) {
        let colour = |c: u8| {
            let [r, g, b] = PALETTE[usize::from(c & 15)];
            [r, g, b, 255]
        };
        let put = |rgba: &mut Vec<u8>, x: usize, y: usize, c: [u8; 4]| {
            let at = (y * WIDTH + x) * 4;
            rgba[at..at + 4].copy_from_slice(&c);
        };
        let cell = |hw: &Hw, at: usize, line: usize, dot: usize| -> [u8; 4] {
            let code = hw.ram[0x3000 + at];
            let colours = hw.ram[0x3400 + at];
            let row = hw.chars.get(usize::from(code) * 8 + line).copied().unwrap_or(0);
            colour(if row & (0x80 >> dot) != 0 { colours >> 4 } else { colours })
        };
        let mut rgba = std::mem::take(&mut self.rgba);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let c = if (TOP..TOP + 200).contains(&y) {
                    let (row, line) = ((y - TOP) / 8, (y - TOP) % 8);
                    cell(self, row * 40 + x / 8, line, x % 8)
                } else {
                    cell(self, 0, y % 8, x % 8)
                };
                put(&mut rgba, x, y, c);
            }
        }
        self.rgba = rgba;
        self.frames += 1;
    }

    fn line(&self) -> u64 {
        (self.t - self.frame_start) * LINES / FRAME_T
    }

    fn keyboard(&self, port: u16) -> u8 {
        let mut keys = 0x3F;
        for (column, held) in self.keys.iter().enumerate() {
            if port & (0x100 << column) == 0 {
                keys &= held;
            }
        }
        keys | 0xC0
    }

    fn writable(&self, address: u16) -> bool {
        (0x3000..=self.top).contains(&address)
    }

    /// The characters on the screen, as their codes.
    #[cfg(test)]
    pub fn screen(&self) -> &[u8] {
        &self.ram[0x3000..0x3000 + 1000]
    }

    #[cfg(test)]
    pub fn colours(&self) -> &[u8] {
        &self.ram[0x3400..0x3400 + 1000]
    }

    /// A RET, done for a routine that was caught.
    fn ret(&self, cpu: &mut Z80) {
        let sp = cpu.regs.get_sp();
        cpu.regs.set_pc(u16::from_le_bytes([self.peek(sp), self.peek(sp.wrapping_add(1))]));
        cpu.regs.set_sp(sp.wrapping_add(2));
    }
}

impl Z80Bus for Hw {
    fn read_internal(&mut self, addr: u16) -> u8 {
        self.peek(addr)
    }

    fn write_internal(&mut self, addr: u16, data: u8) {
        self.poke(addr, data);
    }

    fn wait_mreq(&mut self, _addr: u16, clk: usize) {
        self.tick(clk as u32);
    }

    fn wait_no_mreq(&mut self, _addr: u16, clk: usize) {
        self.tick(clk as u32);
    }

    fn wait_internal(&mut self, clk: usize) {
        self.tick(clk as u32);
    }

    fn read_io(&mut self, port: u16) -> u8 {
        self.tick(4);
        match port & 0xFF {
            0xF6 => match self.ay_chosen {
                14 => self.pads[0],
                15 => self.pads[1],
                r => self.ay_regs[usize::from(r & 15)],
            },
            0xFC => 0xFE,
            0xFD => u8::from(SHOWN.contains(&self.line())) | 0xFE,
            0xFF => {
                self.read_keys = true;
                self.keyboard(port)
            }
            _ => 0xFF,
        }
    }

    fn write_io(&mut self, port: u16, data: u8) {
        use crate::chips::SoundChip;
        self.tick(4);
        match port & 0xFF {
            0xF7 => self.ay_chosen = data & 15,
            0xF6 => {
                self.ay_regs[usize::from(self.ay_chosen)] = data;
                if self.ay_chosen < 14 {
                    self.ay.write(u16::from(self.ay_chosen), data);
                }
            }
            0xFC => {
                let bit = data & 1 != 0;
                if bit != self.sound_bit {
                    self.sound_bit = bit;
                    self.beeper.set(self.t, if bit { 0.25 } else { -0.25 });
                }
            }
            0xFF => self.key = data,
            p if p == u16::from(crate::debug_console::Z80_PORT) => self.console.put(data),
            _ => {}
        }
    }

    fn read_interrupt(&mut self) -> u8 {
        0xFF
    }

    fn reti(&mut self) {}

    fn halt(&mut self, _halted: bool) {}

    fn int_active(&self) -> bool {
        false
    }

    fn nmi_active(&self) -> bool {
        false
    }

    fn pc_callback(&mut self, _addr: u16) {}
}

impl Hardware for Hw {
    fn take_console(&mut self) -> Vec<String> {
        self.console.take()
    }

    fn now(&self) -> u64 {
        self.t
    }

    fn before(&mut self, cpu: &mut Z80) -> bool {
        if !self.s2 {
            return false;
        }
        let pc = cpu.regs.get_pc();
        match pc {
            INCHR => self.waited = true,
            // "Press <PLAY>" and "Press <RECORD>": the tape is ready at once.
            PPLAY | PRECRD => {
                self.ret(cpu);
                self.tick(100);
                return true;
            }
            RDSYNC => {
                // On to just after the next run of &FF and its zero; with none, the ROM waits as for a tape.
                let mut at = self.tape_at;
                let found = loop {
                    let Some(run) = self.tape.get(at..) else { break None };
                    let Some(start) = run.iter().position(|b| *b == 0xFF) else { break None };
                    let ffs = run[start..].iter().take_while(|b| **b == 0xFF).count();
                    let after = at + start + ffs;
                    if ffs >= 6 && self.tape.get(after) == Some(&0) {
                        break Some(after + 1);
                    }
                    at = after.max(at + 1);
                };
                let Some(after) = found else { return false };
                self.tape_at = after;
                self.ret(cpu);
                self.tick(1000);
                return true;
            }
            RDBYTE if self.tape_at < self.tape.len() => {
                cpu.regs.set_acc(self.tape[self.tape_at]);
                self.tape_at += 1;
                self.ret(cpu);
                self.tick(200);
                return true;
            }
            WRSYNC => {
                self.saved.extend([0xFF; 12]);
                self.saved.push(0);
                self.ret(cpu);
                self.tick(1000);
                return true;
            }
            WRBYTE => {
                self.saved.push(cpu.regs.get_acc());
                self.ret(cpu);
                self.tick(200);
                return true;
            }
            _ => {}
        }
        false
    }

    fn after(&mut self, _cpu: &mut Z80, _r_before: u8) {}

    fn peek(&self, address: u16) -> u8 {
        match address {
            0..0x2000 => self.rom.get(usize::from(address)).copied().unwrap_or(0xFF),
            0xC000.. if self.top < 0xC000 => match &self.cartridge {
                // A cartridge smaller than 16K is seen again through the 16K, and read through the scrambler.
                Some(cart) if !cart.is_empty() => cart[usize::from(address - 0xC000) % cart.len()] ^ self.key,
                _ => 0xFF,
            },
            _ if self.writable(address) => self.ram[usize::from(address)],
            _ => 0xFF,
        }
    }

    fn poke(&mut self, address: u16, value: u8) {
        if self.writable(address) {
            self.ram[usize::from(address)] = value;
        }
    }

    fn picture(&self) -> &[u8] {
        &self.rgba
    }

    fn set_key(&mut self, row: usize, bit: u8, down: bool) {
        if down {
            self.keys[row] &= !(1 << bit);
        } else {
            self.keys[row] |= 1 << bit;
        }
    }

    fn keyboard_listened(&mut self) -> bool {
        // Waiting in INCHR, or reading the keyboard some other way (as the first screen does, waiting for RETURN).
        let read = std::mem::take(&mut self.read_keys);
        std::mem::take(&mut self.waited) || read
    }

    fn frame_t(&self) -> u64 {
        FRAME_T
    }

    fn frames_per_second(&self) -> f64 {
        FPS as f64
    }

    fn key_bits(&self) -> u8 {
        6
    }
}

/// The Aquarius, running.
pub struct Aquarius {
    pub core: Core<Hw>,
    speaker: Option<crate::speaker::Speaker>,
    rate: u32,
    #[cfg(test)]
    pub heard: Vec<f32>,
}

/// Frames for the ROM to start and show its first screen, which waits for RETURN.
const BOOT_FRAMES: usize = 60;
const QUIET_RATE: u32 = 22_050;

impl Aquarius {
    /// Switches on an Aquarius with these ROMs (the system's 8K, the characters' 2K), its memory, and a cartridge
    /// in its port if one's given.
    pub fn start(rom: Vec<u8>, chars: Vec<u8>, memory: Memory, cartridge: Option<Vec<u8>>, speaker: Option<crate::speaker::Speaker>) -> Result<Aquarius, String> {
        if rom.len() != 0x2000 {
            return Err(crate::i18n::tr("The Aquarius's ROM is 8K.").into());
        }
        if chars.len() != 0x800 {
            return Err(crate::i18n::tr("The Aquarius's character ROM is 2K.").into());
        }
        let rate = speaker.as_ref().map_or(QUIET_RATE, |s| s.rate);
        let mut aquarius = Aquarius {
            core: Core::new(Z80::default(), Hw::new(rom, chars, memory, cartridge, rate)),
            speaker,
            rate,
            #[cfg(test)]
            heard: Vec::new(),
        };
        for _ in 0..BOOT_FRAMES {
            aquarius.frame();
        }
        Ok(aquarius)
    }

    pub fn frame(&mut self) {
        self.core.frame();
        self.sound();
    }

    pub fn catch_up(&mut self) {
        let before = self.core.hw.frames;
        self.core.catch_up();
        if self.core.hw.frames != before {
            self.sound();
        }
    }

    /// The speaker's samples and the AY's, together.
    fn sound(&mut self) {
        use crate::chips::SoundChip;
        let t = self.core.hw.t;
        self.core.hw.beeper.advance(t);
        let samples = std::mem::take(&mut self.core.hw.beeper.samples);
        let mut ay = vec![0.0f32; samples.len() * 2];
        self.core.hw.ay.render(&mut ay, self.rate);
        let mixed: Vec<f32> = samples.iter().zip(ay.chunks(2)).map(|(s, a)| s + a[0]).collect();
        #[cfg(test)]
        self.heard.extend_from_slice(&mixed);
        if let Some(speaker) = &self.speaker {
            if self.core.paused {
                return speaker.clear();
            }
            for s in mixed {
                speaker.push(s, s);
            }
        }
    }

    /// Text typed in, as at the keyboard.
    pub fn type_text(&mut self, text: &str) -> Result<(), String> {
        let mut presses = Vec::new();
        for c in text.chars() {
            let c = if c == '\t' { ' ' } else { c };
            presses.push(keys_for(c).ok_or_else(|| crate::i18n::tf!("The Aquarius has no key for {c}."))?);
        }
        for keys in presses {
            self.core.type_keys(keys, 4, 2);
        }
        Ok(())
    }

    /// A tape in the cassette player, for the ROM's CLOAD.
    pub fn insert_tape(&mut self, bytes: Vec<u8>) {
        self.core.hw.tape = bytes;
        self.core.hw.tape_at = 0;
    }

    /// Whether the ROM's tape routines are caught (the S2 ROM's are), so CLOAD and CSAVE work at once.
    pub fn tape_works(&self) -> bool {
        self.core.hw.s2
    }

    /// A BASIC program put in memory where BASIC keeps its program, as CLOAD leaves it, and RUN typed.
    pub fn load_basic(&mut self, program: &[u8]) -> Result<(), String> {
        let word = |hw: &Hw, at: u16| u16::from_le_bytes([hw.peek(at), hw.peek(at + 1)]);
        let mut start = word(&self.core.hw, TXTTAB);
        if !(0x3800..0x4000).contains(&start) {
            start = ms::AQUARIUS_TEXT;
        }
        let program = ms::relink(program, start);
        let end = usize::from(start) + program.len();
        if end + 256 > usize::from(self.core.hw.top) {
            return Err(crate::i18n::tf!("The program is {} bytes, more than this Aquarius's memory ({}) has room for; a memory cartridge gives more.", program.len(), crate::i18n::tr(self.memory().name())));
        }
        for (i, byte) in program.iter().enumerate() {
            self.core.hw.poke(start + i as u16, *byte);
        }
        for at in [VARTAB, ARYTAB, STREND] {
            let [low, high] = (end as u16).to_le_bytes();
            self.core.hw.poke(at, low);
            self.core.hw.poke(at + 1, high);
        }
        self.type_text("RUN\n")
    }

    fn memory(&self) -> Memory {
        match self.core.hw.top {
            0x3FFF => Memory::Plain,
            0x7FFF => Memory::Plus16,
            _ => Memory::Plus32,
        }
    }

    /// The characters on the screen, a row a line (the first row, the border's, included).
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        self.core.hw.screen().chunks(40).map(|row| row.iter().map(|b| if (0x20..0x7F).contains(b) { char::from(*b) } else { ' ' }).collect::<String>().trim_end().to_string()).collect()
    }

    /// A hand controller's line pressed or let go (`pad` 0 the left, 1 the right).
    pub fn set_pad(&mut self, pad: usize, line: u8, down: bool) {
        let lines = &mut self.core.hw.pads[pad.min(1)];
        if down {
            *lines &= !line;
        } else {
            *lines |= line;
        }
    }
}

/// File, New as, Mattel Aquarius cartridge: bands of colour down the screen until a key is pressed.
pub const STARTER: &str = "; machine: Aquarius
; A cartridge: bands of colour down the screen until a key is pressed.
; F9 makes it an 8K cartridge, which the Aquarius starts at $E010.
        org $e000
        db $53,$43,$30,$38,$4b,$9c,$b5,$b0,$a8,$6c,$ac,$64,$cc,$a8,$06,$70 ; the header the ROM looks for
start:  ld sp,$3fff
        ld hl,$3000         ; the characters: spaces
        ld bc,1000
clear:  ld (hl),$20
        inc hl
        dec bc
        ld a,b
        or c
        jr nz,clear
        ld hl,$3400         ; their colours: a band of each paper colour
        ld e,0              ; the row
band:   ld a,e
        and 7
        inc a
        ld d,a
        ld b,40
cell:   ld (hl),d
        inc hl
        djnz cell
        inc e
        ld a,e
        cp 25
        jr nz,band
wait:   ld bc,$00ff         ; every column of the keyboard at once
        in a,(c)
        and $3f
        cp $3f
        jr z,wait
        jp 0                ; and start again
";

// ---------- Cartridges ----------

/// The six bytes the ROM looks for in a cartridge's header, at its odd places from the sixth.
const SIGNATURE: [u8; 6] = [0x9C, 0xB0, 0x6C, 0x64, 0xA8, 0x70];

/// The header a cartridge made here starts with: the one z88dk's Aquarius cartridges have, whose key is nought, so
/// the code after it is read as it is.
pub const CARTRIDGE_HEADER: [u8; 16] = [0x53, 0x43, 0x30, 0x38, 0x4B, 0x9C, 0xB5, 0xB0, 0xA8, 0x6C, 0xAC, 0x64, 0xCC, 0xA8, 0x06, 0x70];

/// What a cartridge image is: None if it isn't the Aquarius's; Some(None) if its header is as the ROM reads it;
/// Some(Some(key)) if it was dumped through the scrambler, so its header only matches with that key.
pub fn cartridge_kind(bytes: &[u8]) -> Option<Option<u8>> {
    if !matches!(bytes.len(), 0x1000 | 0x2000 | 0x4000) {
        return None;
    }
    // The header is at &E000: the start of an 8K or 4K cartridge, 8K into a 16K one.
    let header = bytes.get(bytes.len().saturating_sub(0x2000)..)?.get(..16)?;
    let at = |n: usize| header[5 + n * 2];
    if (0..6).all(|n| at(n) == SIGNATURE[n]) {
        return Some(None);
    }
    let key = at(0) ^ SIGNATURE[0];
    (key != 0 && (0..6).all(|n| at(n) ^ key == SIGNATURE[n])).then_some(Some(key))
}

/// An 8K cartridge of machine code that starts at &E010.
pub fn cartridge(code: &[u8]) -> Result<Vec<u8>, String> {
    if code.len() > 0x2000 - 16 {
        return Err(crate::i18n::tf!("The code is {} bytes; an 8K cartridge has room for 8,176 after its header.", code.len()));
    }
    let mut out = CARTRIDGE_HEADER.to_vec();
    out.extend(code);
    out.resize(0x2000, 0xFF);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ROM of our own, laid out as the Aquarius's: it fills the screen's colours, puts characters on it, keeps
    /// what the keyboard's last column reads, and makes the AY play.
    fn test_rom() -> Vec<u8> {
        let source = r#"
            org 0
            di
            ld sp,$3fff
            ld hl,$3400
            ld de,$3401
            ld bc,999
            ld (hl),$61         ; ink 6 on paper 1
            ldir
            ld a,'A'
            ld ($3029),a        ; row 1, column 1
            ld a,8
            out ($f7),a
            ld a,15
            out ($f6),a         ; voice A at full volume
            ld a,7
            out ($f7),a
            ld a,$3e
            out ($f6),a         ; its tone on
            ld a,0
            out ($f7),a
            ld a,$40
            out ($f6),a
loop:       ld bc,$7fff
            in a,(c)
            ld ($3801),a        ; the last column
            ld a,14
            out ($f7),a
            in a,($f6)
            ld ($3802),a        ; the left hand controller
            jr loop
            org $1fff
            db 0
        "#;
        let assembly = crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, std::path::Path::new("aq.asm"), source).assembly;
        assert!(assembly.ok(), "{:?}", assembly.problems);
        assembly.image(0, 0x2000)
    }

    /// A character ROM of our own: every character a box.
    fn test_chars() -> Vec<u8> {
        (0..256).flat_map(|_| [0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF]).collect()
    }

    #[test]
    fn the_screen_is_drawn_from_its_characters_and_colours() {
        let aquarius = Aquarius::start(test_rom(), test_chars(), Memory::Plain, None, None).unwrap();
        assert_eq!(aquarius.screen_text()[1], " A");
        let rgba = aquarius.core.hw.picture();
        let at = |x: usize, y: usize| rgba[(y * WIDTH + x) * 4..][..3].to_vec();
        assert_eq!(at(8, TOP + 8), PALETTE[6].to_vec(), "the box's corner in the ink");
        assert_eq!(at(11, TOP + 11), PALETTE[1].to_vec(), "its middle in the paper");
        assert_eq!(at(3, 2), PALETTE[1].to_vec(), "the border is the first character's paper");
        assert_eq!(at(3, 0), PALETTE[6].to_vec(), "and its ink, where its pattern is set");
        assert!(aquarius.heard.iter().any(|s| s.abs() > 0.01), "the AY plays");
    }

    #[test]
    fn keys_and_hand_controllers_are_read() {
        let mut aquarius = Aquarius::start(test_rom(), test_chars(), Memory::Plain, None, None).unwrap();
        aquarius.core.hold(&[SHIFT, key("Q").unwrap()], true);
        aquarius.set_pad(0, UP | FIRE, true);
        aquarius.frame();
        assert_eq!(aquarius.core.hw.peek(0x3801) & 0x3F, 0x3F & !(1 << 4) & !(1 << 3), "SHIFT and Q in the last column");
        assert_eq!(aquarius.core.hw.peek(0x3802), !(UP | FIRE));
        assert_eq!(keys_for('A'), Some(vec![(6, 5)]));
        assert_eq!(keys_for('a'), Some(vec![SHIFT, (6, 5)]));
        assert_eq!(keys_for('"'), Some(vec![SHIFT, (7, 0)]));
        assert_eq!(keys_for('\n'), Some(vec![(0, 3)]));
    }

    #[test]
    fn memory_and_cartridges_are_where_they_should_be() {
        let mut aquarius = Aquarius::start(test_rom(), test_chars(), Memory::Plus16, Some(cartridge(&[0xC9]).unwrap()), None).unwrap();
        aquarius.core.hw.poke(0x7FFF, 1);
        aquarius.core.hw.poke(0x8000, 1);
        assert_eq!((aquarius.core.hw.peek(0x7FFF), aquarius.core.hw.peek(0x8000)), (1, 0xFF));
        assert_eq!(aquarius.core.hw.peek(0xE010), 0xC9, "the cartridge's code after its header");
        assert_eq!(aquarius.core.hw.peek(0xC010), 0xC9, "seen twice in its 16K");
        aquarius.core.hw.key = 0x5A;
        assert_eq!(aquarius.core.hw.peek(0xE010), 0xC9 ^ 0x5A, "read through the scrambler");
        let cart = cartridge(&[0; 10]).unwrap();
        assert_eq!(cartridge_kind(&cart), Some(None));
        let scrambled: Vec<u8> = cart.iter().map(|b| b ^ 0x33).collect();
        assert_eq!(cartridge_kind(&scrambled), Some(Some(0x33)));
        assert_eq!(cartridge_kind(&[0; 0x2000]), None);
        assert_eq!(cartridge_kind(&[0; 100]), None);
    }

    #[test]
    fn the_starter_is_a_cartridge_the_aquarius_starts() {
        let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, std::path::Path::new("cart.asm"), STARTER);
        assert!(assembled.assembly.ok(), "{:?}", assembled.assembly.problems);
        let run = crate::app::asm_host::runnable_from(crate::assemblers::Cpu::Z80, &assembled, "cart", Default::default()).unwrap();
        assert_eq!((run.machine, run.format), (crate::running::Machine::Aquarius, crate::running::Format::AqCart));
        assert_eq!(cartridge_kind(&run.bytes), Some(None));
        // Run from the cartridge: it colours the screen in bands.
        let mut boot = test_rom();
        boot[..3].copy_from_slice(&[0xC3, 0x10, 0xE0]);
        let mut aquarius = Aquarius::start(boot, test_chars(), Memory::Plain, Some(run.bytes.to_vec()), None).unwrap();
        aquarius.frame();
        assert_eq!(aquarius.core.hw.colours()[40], 2, "the second row's band");
        assert_eq!(aquarius.screen_text()[3], "");
    }

    #[test]
    fn a_program_goes_where_txttab_says() {
        let mut aquarius = Aquarius::start(test_rom(), test_chars(), Memory::Plain, None, None).unwrap();
        let program = ms::tokenise(&["10 PRINT 1"], ms::Dialect::Aquarius).unwrap();
        aquarius.load_basic(&program).unwrap();
        assert_eq!(aquarius.core.hw.peek(ms::AQUARIUS_TEXT + 4), 0x95, "PRINT");
        let end = ms::AQUARIUS_TEXT + program.len() as u16;
        assert_eq!(u16::from_le_bytes([aquarius.core.hw.peek(VARTAB), aquarius.core.hw.peek(VARTAB + 1)]), end);
        let huge = ms::tokenise(&(0..300).map(|n| format!("{} PRINT \"A LONG LINE OF TEXT\"", n + 1)).collect::<Vec<_>>(), ms::Dialect::Aquarius).unwrap();
        assert!(aquarius.load_basic(&huge).unwrap_err().contains("memory"));
    }

    /// With the real ROMs (LIMONITER_AQUARIUS_ROM and LIMONITER_AQUARIUS_CHARS name them), BASIC is reached, the
    /// starter runs, and a program saved with CSAVE loads again with CLOAD.
    #[test]
    fn with_the_real_roms_a_starter_runs_and_tapes_save_and_load() {
        let (Some(Ok(rom)), Some(Ok(chars))) = (crate::micro_roms::rom(crate::micro_roms::Needs::Aquarius), crate::micro_roms::rom(crate::micro_roms::Needs::AquariusChars)) else {
            return;
        };
        let mut aquarius = Aquarius::start(rom.clone(), chars.clone(), Memory::Plus16, None, None).unwrap();
        aquarius.type_text("\n").unwrap();
        for _ in 0..200 {
            aquarius.frame();
        }
        aquarius.type_text("PRINT 6*7\n").unwrap();
        for _ in 0..300 {
            aquarius.frame();
        }
        assert!(aquarius.screen_text().iter().any(|row| row.trim() == "42"), "{:?}", aquarius.screen_text());
        let program = ms::tokenise(&crate::basic_starters::AQUARIUS.lines().collect::<Vec<_>>(), ms::Dialect::Aquarius).unwrap();
        aquarius.load_basic(&program).unwrap();
        for _ in 0..1500 {
            aquarius.frame();
        }
        assert_ne!(aquarius.core.hw.colours()[12 * 40 + 19], aquarius.core.hw.colours()[2 * 40 + 2], "the diamonds are coloured");
        if aquarius.tape_works() {
            let mut fresh = Aquarius::start(rom, chars, Memory::Plus16, None, None).unwrap();
            fresh.insert_tape(ms::caq_file("TEST", &ms::tokenise(&["10 PRINT 3*4"], ms::Dialect::Aquarius).unwrap()));
            fresh.type_text("\nCLOAD\nRUN\n").unwrap();
            for _ in 0..600 {
                fresh.frame();
            }
            assert!(fresh.screen_text().iter().any(|row| row.trim() == "12"), "{:?}", fresh.screen_text());
            fresh.type_text("CSAVE\"KEPT\"\n").unwrap();
            for _ in 0..300 {
                fresh.frame();
            }
            assert!(ms::list_caq(&fresh.core.hw.saved).lines.iter().any(|l| l.contains("PRINT 3*4")), "{:?}", fresh.core.hw.saved);
        }
    }
}
