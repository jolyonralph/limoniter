//! The VZ200 and VZ300 built into Limoniter: Dick Smith's names for VTech's Laser 210 and Laser 310, sold under
//! other names too (the Laser 110 and 200, the Texet TX8000, the Sanyo PHC-25's cousin aside). A Z80 with the ROM
//! the person chooses (see `micro_roms`), the MC6847 for its picture (see `mc6847`), its keyboard, its one-bit
//! speaker, its cassette, and its memory with or without the 16K module.
//!
//! The memory map, the latch and the keyboard's matrix are VTech's VZ300 technical reference manual's, checked
//! against MAME's VZ driver (by reading it; nothing is copied): the 16K ROM at &0000; the cartridge and DOS space
//! to &67FF; from &6800 to &6FFF the keyboard, read with the rows chosen by the address's low byte (a row by each
//! line that's low) and its keys in bits 0 to 5, the tape's input in bit 6 and the 6847's field sync in bit 7, and
//! the latch written there (bits 0 and 5 the speaker, 1 and 2 the tape's output, 3 the 6847's A/G, 4 its CSS);
//! the 2K of video memory at &7000; and the RAM from &7800: to &8FFF on the VZ200, to &B7FF on the VZ300, 16K more
//! with the memory module. The field sync interrupts the Z80 once a frame, fifty times a second.
//!
//! Programs are `.vz` files (see `msbasic_z80`), put in memory as MAME's VZ snapshot loader puts them: a BASIC
//! program at its address, with the system variables that say where it ends set, and RUN typed; machine code at its
//! address, with USR's address set to it and X=USR(0) typed. The cassette is the real signal: a `.vz` file is
//! played as the VZ's tape would sound (MAME's VZ tape writer's timing: each bit a short cycle, then two more short
//! cycles for a one or a long one for a nought, about 600 bits a second, the most significant first) for the ROM's
//! own CLOAD to read, and what CSAVE writes is heard and made back into a `.vz` file.

use crate::msbasic_z80::{self as ms, VZ_BASIC};
use crate::z80_micro::{Beeper, Core, Hardware, Key, HEIGHT, WIDTH};
use rustzx_z80::{Z80, Z80Bus};

/// Which machine: the VZ200 (Laser 210) or the VZ300 (Laser 310).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Vz200,
    Vz300,
}

impl Model {
    /// Its clock: 3.5795 MHz on the VZ200, 3.5469 MHz (17.734 MHz divided by five) on the VZ300.
    pub fn clock(self) -> u64 {
        match self {
            Model::Vz200 => 3_579_500,
            Model::Vz300 => 3_546_894,
        }
    }

    /// The last address of its RAM, with the 16K module or without.
    pub fn ram_top(self, module: bool) -> u16 {
        match (self, module) {
            (Model::Vz200, false) => 0x8FFF,
            (Model::Vz200, true) => 0xCFFF,
            (Model::Vz300, false) => 0xB7FF,
            (Model::Vz300, true) => 0xF7FF,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Vz200 => "VZ200",
            Model::Vz300 => "VZ300",
        }
    }
}

/// The keys on the matrix, by row (address lines A0 to A7) and bit (D0 to D5), as the technical reference manual
/// sets them out; an empty name where a row has no key.
pub const ROWS: [[&str; 6]; 8] = [
    ["T", "W", "", "E", "Q", "R"],
    ["G", "S", "CTRL", "D", "A", "F"],
    ["B", "X", "SHIFT", "C", "Z", "V"],
    ["5", "2", "", "3", "1", "4"],
    ["N", ".", "", ",", "SPACE", "M"],
    ["6", "9", "-", "8", "0", "7"],
    ["Y", "O", "RETURN", "I", "P", "U"],
    ["H", "L", ":", "K", ";", "J"],
];

pub const SHIFT: Key = (2, 2);
pub const CTRL: Key = (1, 2);

/// A key by its name on the keyboard.
pub fn key(name: &str) -> Option<Key> {
    ROWS.iter().enumerate().find_map(|(row, keys)| keys.iter().position(|k| !k.is_empty() && *k == name).map(|bit| (row, bit as u8)))
}

/// The signs SHIFT makes, by the key under them, as the keyboard's legends have them.
const SHIFTED: [(char, &str); 22] = [
    ('!', "1"), ('"', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('&', "6"), ('\'', "7"), ('(', "8"), (')', "9"), ('@', "0"), ('=', "-"),
    ('+', ";"), ('*', ":"), ('/', "K"), ('?', "L"), ('\\', "M"), ('<', ","), ('>', "."), ('^', "N"), ('[', "O"), (']', "P"), ('~', "SPACE"),
];

/// The keys that type a character: on its own, or with SHIFT. Small letters are typed as capitals, as the VZ has
/// none.
pub fn keys_for(c: char) -> Option<Vec<Key>> {
    let c = c.to_ascii_uppercase();
    let plain = match c {
        '\n' | '\r' => Some("RETURN".to_string()),
        ' ' => Some("SPACE".to_string()),
        c if c.is_ascii_alphanumeric() || matches!(c, '.' | ',' | '-' | ';' | ':') => Some(c.to_string()),
        _ => None,
    };
    if let Some(name) = plain {
        return key(&name).map(|k| vec![k]);
    }
    let (_, under) = SHIFTED.iter().find(|(sign, _)| *sign == c)?;
    Some(vec![SHIFT, key(under)?])
}

/// Where the screen is.
const VIDEO: u16 = 0x7000;
/// Field sync is low (and the interrupt waiting) for this many of a frame's 312 lines.
const SYNC_LINES: u64 = 32;
const LINES: u64 = 312;

pub struct Hw {
    console: crate::debug_console::Console,
    rom: Vec<u8>,
    /// All 64K, of which the video memory and the RAM up to `ram_top` can be written.
    ram: Vec<u8>,
    ram_top: u16,
    pub latch: u8,
    t: u64,
    frame_t: u64,
    /// When the frame now going started; the interrupt comes at its start.
    frame_start: u64,
    int_pending: std::cell::Cell<bool>,
    iff1: bool,
    keys: [u8; 8],
    /// Whether the ROM has read the keyboard since last asked.
    read_keys: bool,
    rgba: Vec<u8>,
    pub frames: u64,
    /// The tape playing, if one is.
    tape: Option<Playing>,
    /// What the tape's output has done: the times its level changed, by the latch's bits 1 and 2.
    recorded: [Vec<u64>; 2],
    pub beeper: Beeper,
}

/// A tape being played: its stretches of signal, each how long it lasts and whether it's high, from when it started.
struct Playing {
    stretches: Vec<(u32, bool)>,
    started: u64,
    /// The stretch now playing, and when it began.
    at: usize,
    at_t: u64,
}

impl Playing {
    /// Whether the signal is high at `t`, moving on through it.
    fn high(&mut self, t: u64) -> bool {
        if t < self.started {
            return false;
        }
        while self.at < self.stretches.len() && t >= self.at_t + u64::from(self.stretches[self.at].0) {
            self.at_t += u64::from(self.stretches[self.at].0);
            self.at += 1;
        }
        self.stretches.get(self.at).is_some_and(|s| s.1)
    }

    fn finished(&self) -> bool {
        self.at >= self.stretches.len()
    }
}

/// The colour of nothing on the screen before the ROM has drawn it.
const BLANK: [u8; 4] = [0, 0, 0, 255];

impl Hw {
    fn new(model: Model, rom: Vec<u8>, module: bool, rate: u32) -> Hw {
        let mut rgba = vec![0; WIDTH * HEIGHT * 4];
        for pixel in rgba.chunks_mut(4) {
            pixel.copy_from_slice(&BLANK);
        }
        let frame_t = model.clock() / 50;
        Hw {
            console: Default::default(),
            rom,
            ram: vec![0; 0x10000],
            ram_top: model.ram_top(module),
            latch: 0,
            t: 0,
            frame_t,
            frame_start: 0,
            int_pending: std::cell::Cell::new(false),
            iff1: false,
            keys: [0x3F; 8],
            read_keys: false,
            rgba,
            frames: 0,
            tape: None,
            recorded: [Vec::new(), Vec::new()],
            beeper: Beeper::new(model.clock(), rate),
        }
    }

    fn tick(&mut self, n: u32) {
        self.t += u64::from(n);
        if self.t >= self.frame_start + self.frame_t {
            self.frame_start += self.frame_t;
            self.int_pending.set(true);
            self.draw();
        }
        if self.int_pending.get() && self.t >= self.frame_start + self.frame_t * SYNC_LINES / LINES {
            // Field sync has gone high again without the interrupt being taken: it's lost, as on the machine.
            self.int_pending.set(false);
        }
    }

    /// The picture, from the video memory as the latch's A/G and CSS have the 6847 show it.
    fn draw(&mut self) {
        let video = &self.ram[usize::from(VIDEO)..usize::from(VIDEO) + 0x800];
        crate::mc6847::draw_vz(self.latch & 0x08 != 0, self.latch & 0x10 != 0, video, &mut self.rgba);
        self.frames += 1;
    }

    /// The keyboard as read at an address from &6800 to &6FFF: the rows its low byte chooses, the tape and field
    /// sync.
    fn keyboard(&self, address: u16, tape_high: bool) -> u8 {
        let mut keys = 0x3F;
        for (row, held) in self.keys.iter().enumerate() {
            if address & (1 << row) == 0 {
                keys &= held;
            }
        }
        let sync_low = self.t < self.frame_start + self.frame_t * SYNC_LINES / LINES;
        keys | if tape_high { 0 } else { 0x40 } | if sync_low { 0 } else { 0x80 }
    }

    fn write_latch(&mut self, value: u8) {
        let changed = self.latch ^ value;
        for (n, bit) in [(0, 0x02), (1, 0x04)] {
            if changed & bit != 0 {
                self.recorded[n].push(self.t);
            }
        }
        if changed & 0x21 != 0 {
            let level = f32::from(value & 1) - f32::from((value >> 5) & 1);
            self.beeper.set(self.t, level * 0.25);
        }
        self.latch = value;
    }

    fn writable(&self, address: u16) -> bool {
        (VIDEO..VIDEO + 0x800).contains(&address) || (0x7800..=self.ram_top).contains(&address)
    }

    /// Whether the tape's output hasn't moved: nothing has been saved.
    pub fn recorded_nothing(&self) -> bool {
        self.recorded.iter().all(|r| r.len() < 64)
    }

    /// The video memory, for tests and the screen as text.
    #[cfg(test)]
    pub fn video(&self) -> &[u8] {
        &self.ram[usize::from(VIDEO)..usize::from(VIDEO) + 0x800]
    }
}

impl Z80Bus for Hw {
    fn read_internal(&mut self, addr: u16) -> u8 {
        if (0x6800..0x7000).contains(&addr) {
            self.read_keys = true;
            let t = self.t;
            let high = self.tape.as_mut().is_some_and(|tape| tape.high(t));
            return self.keyboard(addr, high);
        }
        self.peek(addr)
    }

    fn write_internal(&mut self, addr: u16, data: u8) {
        if (0x6800..0x7000).contains(&addr) {
            self.write_latch(data);
        } else {
            self.poke(addr, data);
        }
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

    fn read_io(&mut self, _port: u16) -> u8 {
        self.tick(4);
        0xFF
    }

    fn write_io(&mut self, port: u16, data: u8) {
        self.tick(4);
        if port & 0xFF == u16::from(crate::debug_console::Z80_PORT) {
            self.console.put(data);
        }
    }

    fn read_interrupt(&mut self) -> u8 {
        0xFF
    }

    fn reti(&mut self) {}

    fn halt(&mut self, _halted: bool) {}

    fn int_active(&self) -> bool {
        self.iff1 && self.int_pending.replace(false)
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
        self.iff1 = cpu.regs.get_iff1();
        false
    }

    fn after(&mut self, _cpu: &mut Z80, _r_before: u8) {}

    fn peek(&self, address: u16) -> u8 {
        match address {
            0..0x4000 => self.rom.get(usize::from(address)).copied().unwrap_or(0xFF),
            0x6800..0x7000 => self.keyboard(address, false),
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
        std::mem::take(&mut self.read_keys)
    }

    fn frame_t(&self) -> u64 {
        self.frame_t
    }

    fn key_bits(&self) -> u8 {
        6
    }
}

/// The VZ200 or VZ300, running.
pub struct Vz {
    pub core: Core<Hw>,
    pub model: Model,
    /// A tape to start playing once what's being typed (CLOAD) has been typed.
    waiting_tape: Option<Vec<(u32, bool)>>,
    speaker: Option<crate::speaker::Speaker>,
    #[cfg(test)]
    pub heard: Vec<f32>,
}

/// Frames for the ROM to start and say READY.
const BOOT_FRAMES: usize = 100;
/// The sample rate when there's no speaker.
const QUIET_RATE: u32 = 22_050;

impl Vz {
    /// Switches on a VZ with this ROM (16K), with the 16K memory module or without.
    pub fn start(model: Model, rom: Vec<u8>, module: bool, speaker: Option<crate::speaker::Speaker>) -> Result<Vz, String> {
        if rom.len() != 0x4000 {
            return Err(crate::i18n::tr("The VZ200's and VZ300's ROM is 16K.").into());
        }
        let rate = speaker.as_ref().map_or(QUIET_RATE, |s| s.rate);
        let mut vz = Vz {
            core: Core::new(Z80::default(), Hw::new(model, rom, module, rate)),
            model,
            waiting_tape: None,
            speaker,
            #[cfg(test)]
            heard: Vec::new(),
        };
        for _ in 0..BOOT_FRAMES {
            vz.frame();
        }
        Ok(vz)
    }

    /// A frame, with its sound sent to the speaker and a tape waiting for CLOAD started once it's typed.
    pub fn frame(&mut self) {
        self.core.frame();
        self.after_frames();
    }

    /// Runs the frames due since last time, at the machine's own speed.
    pub fn catch_up(&mut self) {
        let before = self.core.hw.frames;
        self.core.catch_up();
        if self.core.hw.frames != before {
            self.after_frames();
        }
    }

    fn after_frames(&mut self) {
        if !self.core.typing()
            && let Some(stretches) = self.waiting_tape.take()
        {
            let started = self.core.hw.t;
            self.core.hw.tape = Some(Playing { stretches, started, at: 0, at_t: started });
        }
        self.sound();
    }

    fn sound(&mut self) {
        let t = self.core.hw.t;
        self.core.hw.beeper.advance(t);
        let samples = std::mem::take(&mut self.core.hw.beeper.samples);
        #[cfg(test)]
        self.heard.extend_from_slice(&samples);
        if let Some(speaker) = &self.speaker {
            if self.core.paused {
                return speaker.clear();
            }
            for s in samples {
                speaker.push(s, s);
            }
        }
    }

    /// Text typed in, as at the keyboard: each character's keys held for four frames, with two between.
    pub fn type_text(&mut self, text: &str) -> Result<(), String> {
        let mut presses = Vec::new();
        for c in text.chars() {
            let c = if c == '\t' { ' ' } else { c };
            presses.push(keys_for(c).ok_or_else(|| crate::i18n::tf!("The VZ has no key for {c}."))?);
        }
        for keys in presses {
            self.core.type_keys(keys, 4, 2);
        }
        Ok(())
    }

    /// A `.vz` file put in memory as MAME's snapshot loader puts it, and started: a BASIC program with RUN, machine
    /// code with X=USR(0).
    pub fn load(&mut self, file: &[u8]) -> Result<(), String> {
        let (_, kind, start, bytes) = ms::read_vz(file)?;
        let end = usize::from(start) + bytes.len();
        if end > usize::from(self.core.hw.ram_top) + 1 || start < 0x7800 {
            return Err(crate::i18n::tf!("The program goes from &{start:04X} to &{:04X}, outside the {}'s memory.", end.saturating_sub(1), self.model.name()));
        }
        for (i, byte) in bytes.iter().enumerate() {
            self.core.hw.poke(start.wrapping_add(i as u16), *byte);
        }
        let set = |hw: &mut Hw, at: u16, value: u16| {
            let [low, high] = value.to_le_bytes();
            hw.poke(at, low);
            hw.poke(at + 1, high);
        };
        if kind == VZ_BASIC {
            set(&mut self.core.hw, ms::VZ_START_OF_BASIC, start);
            for at in [ms::VZ_END_OF_PROGRAM, ms::VZ_START_OF_ARRAYS, ms::VZ_END_OF_ARRAYS] {
                set(&mut self.core.hw, at, end as u16);
            }
            self.type_text("RUN\n")
        } else {
            set(&mut self.core.hw, ms::VZ_USR, start);
            // Code where BASIC's program goes is kept from BASIC's variables, as a program would be.
            if start == ms::VZ_TEXT {
                for at in [ms::VZ_END_OF_PROGRAM, ms::VZ_START_OF_ARRAYS, ms::VZ_END_OF_ARRAYS] {
                    set(&mut self.core.hw, at, end as u16);
                }
            }
            self.type_text("X=USR(0)\n")
        }
    }

    /// Plays a `.vz` file on the tape for the ROM's CLOAD, which is typed first.
    pub fn play_tape(&mut self, file: &[u8]) -> Result<(), String> {
        let stretches = tape_signal(file, self.model.clock())?;
        self.type_text("CLOAD\n")?;
        self.waiting_tape = Some(stretches);
        Ok(())
    }

    /// Whether a tape is playing still.
    pub fn tape_playing(&self) -> bool {
        self.waiting_tape.is_some() || self.core.hw.tape.as_ref().is_some_and(|t| !t.finished())
    }

    /// What CSAVE has saved, each file as a `.vz` file.
    pub fn saved(&self) -> Vec<Vec<u8>> {
        // The output's level is the latch's bit 2, or bit 1 if the ROM moved only that.
        let edges = if self.core.hw.recorded[1].len() >= self.core.hw.recorded[0].len() { &self.core.hw.recorded[1] } else { &self.core.hw.recorded[0] };
        let lengths: Vec<u64> = edges.windows(2).map(|w| w[1] - w[0]).collect();
        files_from_tape(&bits_from_half_cycles(&lengths))
    }

    /// The characters on the screen, a row a line.
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        let video = self.core.hw.video();
        (0..16).map(|row| video[row * 32..row * 32 + 32].iter().map(|b| crate::mc6847::vz_char(*b)).collect::<String>().trim_end().to_string()).collect()
    }
}

/// File, New as, VZ200 and VZ300 machine code: stripes of the four colours in the 128 by 64 mode until a key is
/// pressed, then back to BASIC.
pub const STARTER: &str = "; machine: VZ200
; Stripes of the four colours in the 128 by 64 mode, until a key is pressed.
; F9 puts it in the VZ's memory as a .vz file and starts it with X=USR(0).
        org $7ae9
start:  ld a,$08            ; the latch: the 6847's graphics mode, the first colours
        ld ($6800),a
        ld ($79e8),a        ; and the ROM's copy of it
        ld hl,$7000         ; the video memory
        ld b,64             ; rows
row:    ld a,64
        sub b
        rrca
        rrca
        rrca                ; a new colour every eight rows
        and 3
        ld e,a
        xor a
        ld d,4
spread: rlca
        rlca
        or e
        dec d
        jr nz,spread        ; that colour in each of a byte's four pixels
        ld c,32
fill:   ld (hl),a
        inc hl
        dec c
        jr nz,fill
        djnz row
wait:   ld a,($6800)        ; every row of the keyboard at once
        and $3f
        cp $3f
        jr z,wait
        xor a
        ld ($6800),a        ; back to text
        ld ($79e8),a
        ret
";

// ---------- The tape ----------

/// The tape's signal for a `.vz` file: silence, the leader of &80s, five &FE, the file's kind, its name and a
/// zero, a moment's pause (while the ROM shows the name), where it starts and ends, its bytes, a check sum (the
/// bytes and the two addresses added up in sixteen bits) and twenty zeros. Each stretch is how long it lasts in
/// T-states at `clock`, and whether it's high.
pub fn tape_signal(file: &[u8], clock: u64) -> Result<Vec<(u32, bool)>, String> {
    let (name, kind, start, bytes) = ms::read_vz(file)?;
    let end = start.wrapping_add(bytes.len() as u16);
    let half = (clock / 3600) as u32;
    let mut out = vec![(half * 600, false)];
    let byte = |out: &mut Vec<(u32, bool)>, value: u8| {
        for bit in (0..8).rev() {
            out.push((half, true));
            out.push((half, false));
            if value >> bit & 1 != 0 {
                out.extend([(half, true), (half, false), (half, true), (half, false)]);
            } else {
                out.extend([(half * 2, true), (half * 2, false)]);
            }
        }
    };
    for _ in 0..255 {
        byte(&mut out, 0x80);
    }
    for _ in 0..5 {
        byte(&mut out, 0xFE);
    }
    byte(&mut out, kind);
    for c in name.bytes().take(16) {
        byte(&mut out, c);
    }
    byte(&mut out, 0);
    out.push((half * 12, false));
    let mut sum: u16 = 0;
    for b in start.to_le_bytes().into_iter().chain(end.to_le_bytes()).chain(bytes.iter().copied()) {
        sum = sum.wrapping_add(u16::from(b));
        byte(&mut out, b);
    }
    for b in sum.to_le_bytes() {
        byte(&mut out, b);
    }
    for _ in 0..20 {
        byte(&mut out, 0);
    }
    Ok(out)
}

/// Bits from the lengths of a signal's half-cycles (from one change of level to the next), however fast they
/// were made: the shortest common length is a short half-cycle, half again as long or more a long one, and three
/// times as long or more a pause. A bit is a short cycle, then two short ones (a one) or a long one (a nought).
pub fn bits_from_half_cycles(lengths: &[u64]) -> Vec<bool> {
    let mut sorted: Vec<u64> = lengths.iter().copied().filter(|l| *l > 0).collect();
    if sorted.len() < 16 {
        return Vec::new();
    }
    sorted.sort_unstable();
    let short = sorted[sorted.len() / 5].max(1);
    let is_short = |l: u64| l * 2 < short * 3;
    let is_long = |l: u64| !is_short(l) && l < short * 3;
    let mut bits = Vec::new();
    let mut i = 0;
    while i + 3 < lengths.len() {
        let l = &lengths[i..];
        if !(is_short(l[0]) && is_short(l[1])) {
            i += 1;
            continue;
        }
        // A nought's long cycle may end in a pause (the tape's gap after a file's name), so its second half need
        // only not be short.
        if is_long(l[2]) && !is_short(l[3]) {
            bits.push(false);
            i += 4;
        } else if l.len() >= 6 && l[2..6].iter().all(|x| is_short(*x)) {
            bits.push(true);
            i += 6;
        } else {
            i += 1;
        }
    }
    bits
}

/// The `.vz` files in a tape's bits: each after a leader of &80s and at least three &FE, as CSAVE writes them.
pub fn files_from_tape(bits: &[bool]) -> Vec<Vec<u8>> {
    let byte_at = |at: usize| -> Option<u8> { bits.get(at..at + 8).map(|b| b.iter().fold(0u8, |v, bit| v << 1 | u8::from(*bit))) };
    let mut files = Vec::new();
    let mut at = 8;
    while at + 24 < bits.len() {
        if !(byte_at(at - 8) == Some(0x80) && byte_at(at) == Some(0xFE) && byte_at(at + 8) == Some(0xFE) && byte_at(at + 16) == Some(0xFE)) {
            at += 1;
            continue;
        }
        let mut p = at;
        while byte_at(p) == Some(0xFE) {
            p += 8;
        }
        let mut next = || {
            let b = byte_at(p);
            p += 8;
            b
        };
        let parsed = (|| {
            let kind = next()?;
            let mut name = String::new();
            loop {
                match next()? {
                    0 => break,
                    c if name.len() < 17 => name.push(char::from(c)),
                    _ => return None,
                }
            }
            let start = u16::from_le_bytes([next()?, next()?]);
            let end = u16::from_le_bytes([next()?, next()?]);
            let length = usize::from(end.checked_sub(start)?);
            let bytes: Vec<u8> = (0..length).map(|_| next()).collect::<Option<_>>()?;
            Some(ms::vz_file(&name, kind, start, &bytes))
        })();
        match parsed {
            Some(file) => {
                files.push(file);
                at = p;
            }
            None => at += 8,
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ROM of our own, laid out as the VZ's memory is: it writes characters on the screen, counts the frame's
    /// interrupts, keeps what the keyboard's row with SHIFT reads, and clicks the speaker.
    pub(crate) fn test_rom() -> Vec<u8> {
        let source = r#"
            org 0
            di
            ld sp,$7f00
            im 1
            jp start
            org $38
            push af
            ld a,($7800)
            inc a
            ld ($7800),a        ; the frame count
            ld a,($68fb)
            ld ($7801),a        ; the row with SHIFT
            ld a,($7802)
            xor $21
            ld ($7802),a
            ld ($6800),a        ; the speaker, the other way each frame
            pop af
            ei
            reti
start:      ld a,$41
            ld ($7000),a        ; A, dark on green
            ld a,$01
            ld ($7001),a        ; and the other way about
            ld a,$01
            ld ($7802),a        ; bits 0 and 5 apart, so each xor swaps the speaker's two sides
            ei
loop:       halt
            jr loop
            org $3fff
            db 0
        "#;
        let assembly = crate::assemblers::assemble_own(crate::assemblers::Cpu::Z80, std::path::Path::new("vz.asm"), source).assembly;
        assert!(assembly.ok(), "{:?}", assembly.problems);
        assembly.image(0, 0x4000)
    }

    #[test]
    fn the_screen_keyboard_interrupt_and_speaker_work_as_the_vzs() {
        let mut vz = Vz::start(Model::Vz200, test_rom(), false, None).unwrap();
        assert!(vz.screen_text()[0].starts_with("AA"), "{:?}", vz.screen_text()[0]);
        let rgba = vz.core.hw.picture();
        let green = |x: usize, y: usize| rgba[(y * WIDTH + x) * 4 + 1] > 0x80;
        assert!(green(32, 24) && !green(32 + 3, 24 + 3), "the first A dark on green");
        assert!(!green(40, 24) && green(40 + 3, 24 + 3), "the second green on dark");
        assert!(vz.core.hw.peek(0x7800) >= 99, "an interrupt each frame ({})", vz.core.hw.peek(0x7800));
        vz.core.hold(&[SHIFT, key("Z").unwrap()], true);
        vz.frame();
        assert_eq!(vz.core.hw.peek(0x7801) & 0x3F, 0x3F & !(1 << 2) & !(1 << 4), "SHIFT and Z on their row");
        assert!(vz.heard.iter().any(|s| *s > 0.1) && vz.heard.iter().any(|s| *s < -0.1), "the speaker clicks both ways");
        // Memory: the VZ200's RAM ends at &8FFF; with the module at &CFFF.
        vz.core.hw.poke(0x9000, 1);
        assert_eq!(vz.core.hw.peek(0x9000), 0xFF);
        let mut bigger = Vz::start(Model::Vz300, test_rom(), true, None).unwrap();
        bigger.core.hw.poke(0xF7FF, 1);
        assert_eq!(bigger.core.hw.peek(0xF7FF), 1);
        assert!(Vz::start(Model::Vz200, vec![0; 100], false, None).is_err());
    }

    #[test]
    fn characters_are_typed_with_their_keys() {
        assert_eq!(keys_for('a'), Some(vec![(1, 4)]));
        assert_eq!(keys_for('"'), Some(vec![SHIFT, (3, 1)]));
        assert_eq!(keys_for('\n'), key("RETURN").map(|k| vec![k]));
        assert_eq!(keys_for('='), Some(vec![SHIFT, (5, 2)]));
        assert_eq!(keys_for('\u{e9}'), None);
    }

    #[test]
    fn a_program_is_put_in_memory_as_a_snapshot_is() {
        let mut vz = Vz::start(Model::Vz200, test_rom(), false, None).unwrap();
        let program = ms::tokenise(&["10 PRINT 1"], ms::Dialect::Vz).unwrap();
        vz.load(&ms::vz_file("one", VZ_BASIC, ms::VZ_TEXT, &program)).unwrap();
        assert_eq!(vz.core.hw.peek(ms::VZ_TEXT + 4), 0xB2, "PRINT in place");
        let end = ms::VZ_TEXT + program.len() as u16;
        assert_eq!(u16::from_le_bytes([vz.core.hw.peek(ms::VZ_END_OF_PROGRAM), vz.core.hw.peek(ms::VZ_END_OF_PROGRAM + 1)]), end);
        assert!(vz.core.typing(), "RUN is typed");
        let code = ms::vz_file("m", ms::VZ_CODE, 0x8000, &[0xC9]);
        vz.load(&code).unwrap();
        assert_eq!(u16::from_le_bytes([vz.core.hw.peek(ms::VZ_USR), vz.core.hw.peek(ms::VZ_USR + 1)]), 0x8000);
        let too_big = ms::vz_file("m", ms::VZ_CODE, 0x8F00, &[0; 0x200]);
        assert!(vz.load(&too_big).unwrap_err().contains("outside"));
    }

    #[test]
    fn a_tape_is_played_and_heard_back_as_the_same_file() {
        let program = ms::tokenise(&["10 PRINT \"TAPE\"", "20 GOTO 10"], ms::Dialect::Vz).unwrap();
        let file = ms::vz_file("TAPED", VZ_BASIC, ms::VZ_TEXT, &program);
        let clock = Model::Vz200.clock();
        let signal = tape_signal(&file, clock).unwrap();
        // The signal's changes of level, as the latch's would be heard, made back into bits and the file.
        let mut lengths = Vec::new();
        let mut run = 0u64;
        let mut level = signal[0].1;
        for (length, high) in &signal {
            if *high != level {
                lengths.push(run);
                run = 0;
                level = *high;
            }
            run += u64::from(*length);
        }
        let files = files_from_tape(&bits_from_half_cycles(&lengths));
        assert_eq!(files, vec![file.clone()]);
        // A recording made a little faster or slower is read the same.
        let faster: Vec<u64> = lengths.iter().map(|l| l * 9 / 10).collect();
        assert_eq!(files_from_tape(&bits_from_half_cycles(&faster)), vec![file.clone()]);
        // Played into the machine, bit 6 of the keyboard follows the signal.
        let mut vz = Vz::start(Model::Vz200, test_rom(), false, None).unwrap();
        vz.play_tape(&file).unwrap();
        assert!(vz.tape_playing());
        for _ in 0..200 {
            vz.frame();
        }
        let t = vz.core.hw.t;
        let mut seen = [false; 2];
        for dt in 0..4000 {
            vz.core.hw.t = t + dt;
            seen[usize::from(vz.core.hw.read_internal(0x68FF) & 0x40 != 0)] = true;
        }
        assert_eq!(seen, [true, true], "the tape's signal goes both ways");
    }

    /// With the real ROM (LIMONITER_VZ_ROM names it), a listing from New as runs and draws.
    #[test]
    fn with_the_real_rom_a_starter_runs() {
        let Some(Ok(rom)) = crate::micro_roms::rom(crate::micro_roms::Needs::Vz) else {
            return;
        };
        let model = crate::micro_roms::vz_model(&rom);
        let mut vz = Vz::start(model, rom, true, None).unwrap();
        assert!(vz.screen_text().iter().any(|row| row.contains("READY")), "{:?}", vz.screen_text());
        vz.type_text("PRINT 6*7\n").unwrap();
        for _ in 0..300 {
            vz.frame();
        }
        assert!(vz.screen_text().iter().any(|row| row.trim() == "42"), "{:?}", vz.screen_text());
        let program = ms::tokenise(&crate::basic_starters::VZ.lines().collect::<Vec<_>>(), ms::Dialect::Vz).unwrap();
        vz.load(&ms::vz_file("starter", VZ_BASIC, ms::VZ_TEXT, &program)).unwrap();
        for _ in 0..1500 {
            vz.frame();
        }
        assert!(vz.core.hw.latch & 0x08 != 0, "the starter is in its graphics mode: {:?}", vz.screen_text());
    }
}
