//! A compact Macintosh built into Limoniter: the 128K, the 512K and the Plus, with their 68000 at 7.8336 MHz (see
//! `m68000_cpu`), the 6522 VIA, the clock chip, the serial chip that hears the mouse, the keyboard, the IWM and two floppy
//! drives, and on the Plus a SCSI hard disk, running the person's own ROM. Each chip is a file of its own in
//! `mac_machine/`, written from Apple's Guide to the Macintosh Family Hardware, Inside Macintosh and the chips' data sheets; this
//! one is the board they're on.
//!
//! Time is kept in the processor's clocks. The screen is 370 lines of 352 of them, which is 60.15 times a second, and each line
//! also takes a byte of sound and a byte of the floppy drive's speed from memory. The chips are brought up to the moment as the
//! processor fetches each word, and before anything touches one.

mod adb;
mod asc;
mod clock;
pub mod disk;
mod egret;
mod gcr;
mod glue;
pub mod hard_disk;
mod iwm;
mod keyboard;
pub mod keys;
mod lc;
mod mfm;
mod scc;
mod scsi;
mod swim;
pub mod v8;

use crate::m68000_cpu::{Acknowledge, Bus, BusError, Cpu, Cycle};
use crate::m68030_cpu;
use crate::via6522::Via;
pub use disk::Floppy;
pub use hard_disk::HardDisk;
use std::collections::{BTreeSet, VecDeque};

/// The processor's clock: half the dots' 15.6672 MHz.
pub const CLOCK: u64 = 7_833_600;
pub const WIDTH: usize = 512;
pub const HEIGHT: usize = 342;
const ROW: usize = WIDTH / 8;
/// The screen's lines with the ones it goes back to the top in, and the clocks in each: 256 with dots, 96 without.
const LINES: u32 = 370;
const LINE: u64 = 352;
const DOTS: u64 = 256;
pub const FRAME: u64 = LINES as u64 * LINE;
/// The VIA's clock, E, is a tenth of the processor's.
const E: u64 = 10;
/// The seconds between 1904, when the Mac's time begins, and 1970, when the host's does.
pub const FROM_1904: u64 = 2_082_844_800;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    Mac128,
    Mac512,
    Plus,
    Se,
    Classic,
    Lc,
    Lc2,
    Classic2,
    ColorClassic,
    Lc3,
    Se30,
    Iici,
}

impl Model {
    pub const ALL: [Model; 12] = [Model::Mac128, Model::Mac512, Model::Plus, Model::Se, Model::Classic, Model::Lc, Model::Lc2, Model::Classic2, Model::ColorClassic, Model::Lc3, Model::Se30, Model::Iici];

    /// What it's kept as in a file.
    pub fn id(self) -> &'static str {
        match self {
            Model::Mac128 => "128k",
            Model::Mac512 => "512k",
            Model::Plus => "plus",
            Model::Se => "se",
            Model::Classic => "classic",
            Model::Lc => "lc",
            Model::Lc2 => "lc2",
            Model::Classic2 => "classic2",
            Model::ColorClassic => "color-classic",
            Model::Lc3 => "lc3",
            Model::Se30 => "se30",
            Model::Iici => "iici",
        }
    }

    /// Whether a floppy with two sides can be used in its drives.
    pub fn takes_800k(self) -> bool {
        self.drives() != disk::Kind::Single
    }

    /// Whether its drives can use this floppy.
    pub fn takes(self, floppy: &disk::Floppy) -> bool {
        match floppy.mfm() {
            Some(_) => self.takes_high(),
            None => floppy.sides == 1 || self.takes_800k(),
        }
    }

    /// Whether its drives are SuperDrives, for 1.4 MB floppies and a PC's.
    pub fn takes_high(self) -> bool {
        self.drives() == disk::Kind::Super
    }

    pub fn has_scsi(self) -> bool {
        self.takes_800k()
    }

    /// The SE and the Classic: their keyboard and mouse are on the Apple Desktop Bus, and one chip has the place of the others'
    /// odd parts, with more of the RAM's time for the processor.
    fn later(self) -> bool {
        matches!(self, Model::Se | Model::Classic)
    }

    /// The Macs whose keyboard and mouse are on the Apple Desktop Bus.
    fn has_adb(self) -> bool {
        self.later() || self.has_v8() || self.has_glue()
    }

    /// The Macs with the small processor for that bus which the SE has, and its clock chip.
    fn has_se_adb(self) -> bool {
        self.later() || self.has_glue() || self == Model::Iici
    }

    /// The SE/30, whose board is a Macintosh II's in a compact Mac.
    fn has_glue(self) -> bool {
        self == Model::Se30
    }

    /// The Macs whose processor is a 68020 or a 68030.
    pub fn has_later_processor(self) -> bool {
        self.has_v8() || self.has_glue()
    }

    /// The Macs that came with a 68882.
    fn has_fpu(self) -> bool {
        self.has_glue() || self == Model::Iici
    }

    /// The LC, with its 68020 and colour, and one chip for nearly everything on the board.
    pub fn has_v8(self) -> bool {
        matches!(self, Model::Lc | Model::Lc2 | Model::Classic2 | Model::ColorClassic | Model::Lc3 | Model::Iici)
    }

    /// The screens it can have, the usual first: one, if it's built in, and none for those before these.
    pub fn screens(self) -> &'static [v8::Monitor] {
        match self {
            Model::Lc | Model::Lc2 | Model::Lc3 => &[v8::Monitor::Thirteen, v8::Monitor::Twelve],
            Model::Iici => &[v8::Monitor::Thirteen, v8::Monitor::Portrait],
            Model::Classic2 => &[v8::Monitor::Nine],
            Model::ColorClassic => &[v8::Monitor::Twelve],
            _ => &[],
        }
    }

    /// The bytes of RAM on the board itself, of the Macs where it's apart from what's in the sockets.
    fn on_board(self) -> usize {
        if matches!(self, Model::Lc2 | Model::ColorClassic | Model::Lc3) { 0x40_0000 } else { 0x20_0000 }
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Mac128 => "Macintosh 128K",
            Model::Mac512 => "Macintosh 512K",
            Model::Plus => "Macintosh Plus",
            Model::Se => "Macintosh SE",
            Model::Classic => "Macintosh Classic",
            Model::Lc => "Macintosh LC",
            Model::Lc2 => "Macintosh LC II",
            Model::Classic2 => "Macintosh Classic II",
            Model::ColorClassic => "Macintosh Color Classic",
            Model::Lc3 => "Macintosh LC III",
            Model::Se30 => "Macintosh SE/30",
            Model::Iici => "Macintosh IIci",
        }
    }

    /// The memory it can have, in K, the usual first.
    pub fn memory(self) -> &'static [usize] {
        match self {
            Model::Mac128 => &[128],
            Model::Mac512 => &[512],
            Model::Plus | Model::Se | Model::Classic => &[1024, 2048, 2560, 4096],
            Model::Lc | Model::Classic2 => &[4096, 2048, 6144, 10240],
            Model::Lc2 | Model::ColorClassic => &[4096, 6144, 8192, 10240],
            Model::Lc3 => &[4096, 5120, 8192, 12288, 20480, 36864],
            Model::Se30 => &[4096, 1024, 2048, 5120, 8192],
            Model::Iici => &[8192, 4096, 5120, 16384, 20480, 32768],
        }
    }

    pub fn rom_bytes(self) -> usize {
        match self {
            Model::Mac128 | Model::Mac512 => 0x1_0000,
            Model::Plus => 0x2_0000,
            Model::Se | Model::Se30 => 0x4_0000,
            Model::Classic | Model::Lc | Model::Lc2 | Model::Classic2 | Model::Iici => 0x8_0000,
            Model::ColorClassic | Model::Lc3 => 0x10_0000,
        }
    }

    fn drives(self) -> disk::Kind {
        match self {
            Model::Mac128 | Model::Mac512 => disk::Kind::Single,
            Model::Lc | Model::Lc2 | Model::Classic2 | Model::ColorClassic | Model::Lc3 | Model::Se30 | Model::Iici => disk::Kind::Super,
            _ => disk::Kind::Double,
        }
    }
}

/// How the RAM answers: in one piece, or in two where the second begins at `second`. A piece smaller than its room is there
/// again and again.
struct Ram {
    bytes: Vec<u8>,
    second: u32,
    first_mask: u32,
    second_mask: u32,
}

impl Ram {
    fn new(kilobytes: usize) -> Ram {
        let bytes = vec![0; kilobytes * 1024];
        if kilobytes == 2560 {
            return Ram { bytes, second: 0x20_0000, first_mask: 0x1F_FFFF, second_mask: 0x7_FFFF };
        }
        Ram { second: 0, first_mask: (bytes.len() as u32).next_power_of_two() - 1, second_mask: 0, bytes }
    }

    #[inline(always)]
    fn at(&self, address: u32) -> usize {
        if address & self.second == 0 { (address & self.first_mask) as usize } else { (self.second | address & self.second_mask) as usize }
    }

    #[inline(always)]
    fn word(&self, address: u32) -> u16 {
        let at = self.at(address);
        match self.bytes.get(at..at + 2) {
            Some(two) => u16::from_be_bytes([two[0], two[1]]),
            None => 0xFFFF,
        }
    }
}

/// The picture as the beam drew it: a bit a dot, 1 for black.
pub struct Picture {
    pub rows: Vec<u8>,
}

/// The mouse of the Macs before ADB: for each way, two signals a quarter of a turn apart, the first interrupting as it changes.
#[derive(Default)]
struct Mouse {
    /// Steps still to make, right and down.
    to_go: (i32, i32),
    /// The second signal of each way.
    second: [bool; 2],
    next: u64,
}

/// Command, Option, X and O.
const ROM_DISK_KEYS: [u8; 4] = [keys::COMMAND, keys::OPTION, 0x07, 0x1F];
/// A mouse moves no faster than this many clocks a step.
const MOUSE_STEP: u64 = CLOCK / 8000;

/// The sound's samples, averaged into the speakers'.
struct Mixer {
    /// Clocks to each of the speakers' samples, and how far through one it is.
    period: f64,
    into: f64,
    sum: f64,
    /// What the capacitor before the amplifier has taken out: the level it's been at.
    steady: f64,
    smooth: f64,
    ready: Vec<f32>,
}

impl Mixer {
    fn add(&mut self, level: f64, clocks: f64) {
        let mut left = clocks;
        while left > 0.0 {
            let part = left.min(self.period - self.into);
            self.sum += level * part;
            self.into += part;
            left -= part;
            if self.into >= self.period - 1e-9 {
                let level = self.sum / self.period;
                self.steady += (level - self.steady) * 0.002;
                self.smooth += (level - self.steady - self.smooth) * 0.7;
                self.ready.push(self.smooth.clamp(-1.0, 1.0) as f32);
                (self.into, self.sum) = (0.0, 0.0);
            }
        }
    }
}

/// Everything but the processor.
pub struct Board {
    pub model: Model,
    ram: Ram,
    rom: Vec<u8>,
    /// After a reset the ROM is at 0 and the RAM at $600000, until the VIA says otherwise.
    overlay: bool,
    pub via: Via,
    pub clock: clock::Clock,
    scc: scc::Scc,
    /// When the serial chip can be used again, on the Macs with a 68020 or a 68030.
    serial_rested: u64,
    pub iwm: iwm::Iwm,
    pub scsi: scsi::Scsi,
    pub keyboard: keyboard::Keyboard,
    adb: adb::Adb,
    /// The LC's chip.
    pub v8: Option<Box<v8::V8>>,
    /// What the SE/30 has beyond a compact Mac's board.
    glue: Option<Box<glue::Glue>>,
    /// How much faster than the board its processor runs, from the LC on.
    speed: lc::Speed,
    mouse: Mouse,
    pub mouse_down: bool,
    /// The programmer's switch is held.
    switch: bool,
    /// The interrupt level the chips ask for.
    level: u8,
    /// The next tick of the VIA, the next line, the line it'll be, and the clock the picture's first line began at.
    tick: u64,
    line_at: u64,
    line: u32,
    frame_at: u64,
    second_at: u64,
    drawing: Picture,
    pub picture: Picture,
    pub frames: u64,
    mixer: Mixer,
    /// The VIA's ticks this line that the sound was let through, when timer 1 is switching it.
    let_through: u32,
    pulses: u32,
    /// Addresses whose writes the debugger watches, and the one last written.
    watched: Vec<(u32, u32)>,
    watching: bool,
    pub watch_hit: Option<(u32, u32)>,
}

/// How much of the time a byte of the drive's speed has its pulse on, in 64ths. The pulse lasts until a counter comes
/// round to the byte, and the counter isn't one that goes up by one: it's a six-bit shift register whose new bit is its top and bottom
/// bits' exclusive or, with an extra step to take in 0.
fn pulse_lengths() -> [u8; 64] {
    let (mut lengths, mut state) = ([0u8; 64], 0u8);
    for n in 0..64 {
        lengths[usize::from(state)] = n;
        let bit = (state >> 5 ^ state) & 1;
        // With 0 put in between 32 and 1, which the register by itself would go straight between.
        state = match state {
            0x20 => 0,
            0 => 1,
            _ => (state << 1 | bit) & 0x3F,
        };
    }
    lengths
}

impl Board {
    fn new(model: Model, rom: &[u8], kilobytes: usize, kept: clock::Kept, seconds: u32, rate: u32) -> Board {
        let mut rom = rom.to_vec();
        rom.resize(model.rom_bytes(), 0xFF);
        let mut via = Via::default();
        // The keyboard's clock and the two things that come in on the other lines are high at rest.
        via.set_ca1(true);
        via.set_ca2(true);
        via.set_cb1(true);
        // The Classic's ROM, which is in other Macs too, knows it's in one by this line being held low.
        via.port_a_in = match model {
            Model::Classic => 0xF7,
            // Four lines say which of the Macs with this kind of chip it is.
            Model::Lc | Model::Lc2 => 0xD5,
            Model::Classic2 => 0x93,
            Model::ColorClassic => 0x83,
            Model::Iici => 0xEF,
            _ => 0xFF,
        };
        via.ifr = 0;
        // An LC II with 8 MB in its sockets uses two megabytes of the four on its board.
        let ram = Ram::new(if model.on_board() == 0x40_0000 && kilobytes == 10_240 { 12_288 } else { kilobytes });
        Board {
            model,
            v8: model.has_v8().then(|| Box::new(v8::V8::new(model, model.screens()[0], ram.bytes.len()))),
            glue: model.has_glue().then(|| Box::new(glue::Glue::new(ram.bytes.len()))),
            speed: lc::Speed::of(model),
            ram,
            rom,
            overlay: true,
            via,
            clock: clock::Clock::new(kept, seconds, model.has_scsi()),
            scc: scc::Scc::default(),
            serial_rested: 0,
            iwm: iwm::Iwm::new(model.drives(), model.drives()),
            scsi: scsi::Scsi::default(),
            keyboard: keyboard::Keyboard::default(),
            adb: adb::Adb::default(),
            mouse: Mouse::default(),
            mouse_down: false,
            switch: false,
            level: 0,
            tick: E,
            line_at: LINE,
            line: 1,
            frame_at: 0,
            second_at: CLOCK,
            drawing: Picture { rows: vec![0; ROW * HEIGHT] },
            picture: Picture { rows: vec![0; ROW * HEIGHT] },
            frames: 0,
            mixer: Mixer { period: CLOCK as f64 / f64::from(rate), into: 0.0, sum: 0.0, steady: 0.0, smooth: 0.0, ready: Vec::new() },
            let_through: 0,
            pulses: 0,
            watched: Vec::new(),
            watching: false,
            watch_hit: None,
        }
    }

    /// Where the hardware takes the picture and the sound from: the top of memory, whatever its size.
    fn top(&self, below: u32) -> u32 {
        0x40_0000 - below
    }

    /// Brings every chip up to a clock.
    fn catch_up(&mut self, now: u64) {
        while self.tick <= now {
            let at = self.tick;
            self.tick += E;
            self.via.tick();
            if self.via.acr & 0x80 != 0 && self.via.t1_pb7 {
                self.let_through += 1;
            }
            if self.line_at <= at {
                self.next_line();
            }
            if let Some(glue) = &mut self.glue {
                glue.via.tick();
                glue.lines(self.via.port_b());
                self.via.set_ca1(glue.via.port_b() & 0x80 != 0);
            }
            if self.keyboard.next.is_some_and(|next| next <= at) {
                self.keyboard.act(&mut self.via, at);
            }
            if self.adb.next.is_some_and(|next| next <= at) {
                self.adb.act(&mut self.via, at);
            }
            if let Some(v8) = &mut self.v8 {
                if v8.egret.next.is_some_and(|next| next <= at) {
                    v8.egret.act(&mut self.via, &mut self.adb, &mut self.clock, at);
                }
                if v8.begins_at <= at {
                    v8.begin_picture();
                }
                if v8.picture_at <= at {
                    v8.end_picture(&self.ram.bytes);
                    self.frames += 1;
                }
                continue;
            }
            if self.mouse.to_go != (0, 0) && self.mouse.next <= at {
                self.move_mouse(at);
            }
        }
        self.interrupts();
    }

    fn interrupts(&mut self) {
        if let Some(glue) = &mut self.glue {
            glue.lines(self.via.port_b());
            self.level = if self.switch {
                7
            } else if self.scc.interrupt() {
                4
            } else if glue.via.irq() {
                2
            } else {
                u8::from(self.via.irq())
            };
            return;
        }
        // Level 4 from the programmer's switch; the serial chip's, 2, hides the VIA's, 1.
        self.level = if self.switch {
            7
        } else if let Some(v8) = &self.v8 {
            if self.scc.interrupt() {
                4
            } else if v8.asks() {
                2
            } else {
                u8::from(self.via.irq())
            }
        } else if self.scc.interrupt() {
            2
        } else {
            u8::from(self.via.irq())
        };
    }

    /// The line just drawn has its sound heard, and the next one is drawn.
    fn next_line(&mut self) {
        let begun = self.line_at;
        self.line_at += LINE;
        // The sound's 370 words begin as the picture ends.
        if self.v8.is_some() {
            self.next_tick();
            return self.next_second(begun);
        }
        if self.glue.is_some() {
            self.next_glue_line(begun);
            return self.next_second(begun);
        }
        let last = (self.line + LINES - 1) % LINES;
        let word = (last + LINES - HEIGHT as u32) % LINES * 2;
        let sound = self.ram.word(self.top(if self.via.port_a() & 0x08 != 0 || self.model.later() { 0x300 } else { 0x5F00 }) + word);
        self.pulses += u32::from(PULSES[usize::from(sound & 0x3F)]);
        let on = if self.via.acr & 0x80 != 0 { 1.0 - f64::from(self.let_through.min(35)) / 35.0 } else { f64::from(u8::from(self.via.port_b() & 0x80 == 0)) };
        self.let_through = 0;
        let volume = f64::from(self.via.port_a() & 7) / 7.0;
        self.mixer.add((f64::from(sound >> 8) / 128.0) * on * volume * 0.8, LINE as f64);

        let line = self.line;
        self.line = (line + 1) % LINES;
        if line == 0 {
            self.frame_at = begun;
            self.via.set_ca1(true);
        }
        if line < HEIGHT as u32 {
            let from = self.top(if self.via.port_a() & 0x40 != 0 { 0x5900 } else { 0xD900 }) + line * ROW as u32;
            let at = self.ram.at(from);
            if let Some(row) = self.ram.bytes.get(at..at + ROW) {
                self.drawing.rows[line as usize * ROW..][..ROW].copy_from_slice(row);
            }
            self.via.pulse_pb6();
        } else if line == HEIGHT as u32 {
            self.via.set_ca1(false);
            std::mem::swap(&mut self.drawing, &mut self.picture);
            self.frames += 1;
            let share = f64::from(std::mem::take(&mut self.pulses)) / f64::from(LINES * 64);
            for drive in &mut self.iwm.drives {
                drive.pulses(share, begun);
            }
        }
        self.next_second(begun);
    }

    /// The LC's sound goes at the same rate as the older Macs' lines, and it still has their sixty ticks a second.
    fn next_tick(&mut self) {
        let Some(v8) = &mut self.v8 else { return };
        self.mixer.add(v8.sample() * 0.8, LINE as f64);
        self.line = (self.line + 1) % LINES;
        if self.line == 0 || self.line == LINES / 2 {
            self.via.set_ca1(self.line != 0);
        }
    }

    /// The SE/30's picture is drawn as the older Macs' is, from memory of its own, and its sound chip has a sample for each line.
    fn next_glue_line(&mut self, begun: u64) {
        let Some(glue) = &mut self.glue else { return };
        self.mixer.add(glue.sound.sample() * 0.8, LINE as f64);
        let line = self.line as usize;
        self.line = (self.line + 1) % LINES;
        if line == 0 {
            self.frame_at = begun;
        }
        if line < HEIGHT {
            self.drawing.rows[line * ROW..][..ROW].copy_from_slice(glue.row(self.via.port_a() & 0x40 != 0, line));
        } else if line == HEIGHT {
            glue.end_picture();
            std::mem::swap(&mut self.drawing, &mut self.picture);
            self.frames += 1;
        }
    }

    fn next_second(&mut self, begun: u64) {
        if begun >= self.second_at {
            self.second_at += CLOCK;
            self.clock.seconds = self.clock.seconds.wrapping_add(1);
            self.via.set_ca2(false);
            self.via.set_ca2(true);
        }
    }

    /// The mouse's next step each way: the second signal goes to say which way, and the first changes.
    fn move_mouse(&mut self, now: u64) {
        self.mouse.next = now + MOUSE_STEP;
        for axis in 0..2 {
            let to_go = if axis == 0 { &mut self.mouse.to_go.0 } else { &mut self.mouse.to_go.1 };
            if *to_go == 0 || self.scc.waiting(axis) {
                continue;
            }
            let forward = *to_go > 0;
            *to_go -= to_go.signum();
            let first = !self.scc.carrier(axis);
            // Going right or down, the second is the same as the first has been; the other way, the same as it'll be.
            self.mouse.second[axis] = if forward == (axis == 0) { !first } else { first };
            self.scc.set_carrier(axis, first);
        }
    }

    /// The screen's dots, across and down.
    pub fn size(&self) -> (usize, usize) {
        self.v8.as_ref().map_or((WIDTH, HEIGHT), |v8| v8.size())
    }

    /// Plugs another screen in, before it's first run.
    pub fn plug_in(&mut self, monitor: v8::Monitor) {
        if let Some(chip) = &mut self.v8
            && self.model.screens().contains(&monitor)
        {
            **chip = v8::V8::new(self.model, monitor, self.ram.bytes.len());
        }
    }

    fn press(&mut self, down: bool) {
        self.mouse_down = down;
        self.adb.button = down;
    }

    fn mouse_to_go(&self) -> (i32, i32) {
        if self.model.has_adb() { self.adb.moved } else { self.mouse.to_go }
    }

    /// The keys that are down, a bit each.
    pub fn keys_down(&self) -> u128 {
        self.keyboard.down | self.adb.down
    }

    /// What comes in on the VIA's port B.
    fn port_b_in(&mut self, now: u64) {
        if let Some(v8) = self.v8.as_ref().filter(|_| !self.model.has_se_adb()) {
            self.via.port_b_in = 0xF7 | u8::from(!v8.egret.low) << 3;
            return;
        }
        let into = now.saturating_sub(self.line_at - LINE);
        let showing = (self.line + LINES - 1) % LINES < HEIGHT as u32 && into < DOTS;
        if self.model.has_se_adb() {
            self.via.port_b_in = 0xF6 | u8::from(self.clock.out.unwrap_or(true)) | u8::from(!self.adb.low) << 3;
            return;
        }
        self.via.port_b_in = 0x86
            | u8::from(self.clock.out.unwrap_or(true))
            | u8::from(!self.mouse_down) << 3
            | u8::from(self.mouse.second[0]) << 4
            | u8::from(self.mouse.second[1]) << 5
            | u8::from(!showing) << 6;
    }

    fn via_read(&mut self, register: u8, now: u64) -> u8 {
        if register == 0 {
            self.port_b_in(now);
        }
        let value = self.via.read(register);
        self.interrupts();
        value
    }

    fn via_write(&mut self, register: u8, value: u8, now: u64) {
        let side = self.side();
        self.via.write(register, value);
        match register {
            0 | 2 => {
                let b = self.via.port_b();
                if let Some(v8) = self.v8.as_mut().filter(|_| !self.model.has_se_adb()) {
                    v8.egret.lines(b, self.via.acr >> 2 & 7 == 3, now);
                    self.interrupts();
                    return;
                }
                let data = self.via.orb & 1 != 0 || self.via.ddrb & 1 == 0;
                self.clock.lines(b & 4 == 0, b & 2 != 0, data);
                if self.model.has_se_adb() {
                    self.adb.lines(b >> 4 & 3, now);
                }
            }
            1 | 3 | 15 => {
                if self.model.later() {
                    self.iwm.upper = self.model == Model::Se && self.via.port_a() & 0x10 == 0;
                } else if self.v8.is_none() {
                    self.overlay = self.via.port_a() & 0x10 != 0;
                }
                if self.side() != side {
                    self.iwm.catch_up(side, now);
                }
            }
            10 if self.via.acr >> 2 & 7 == 7 && !self.model.has_adb() => self.keyboard.asked(now),
            _ => {}
        }
        self.interrupts();
    }

    /// The line that chooses the drive's head.
    fn side(&self) -> bool {
        self.via.port_a() & 0x20 != 0
    }

    /// The clocks a RAM cycle waits. The RAM goes by in turns of four clocks; while a line's dots are being shown every other
    /// turn is the picture's, and one turn at the end of each line is the sound's.
    #[inline(always)]
    fn ram_wait(&self, clock: u64) -> u32 {
        let late = (clock as u32).wrapping_neg() & 3;
        let into = (clock + u64::from(late) - self.frame_at) as u32;
        let (line, at) = (into / LINE as u32, into % LINE as u32);
        // The SE's chip reads a long word at a time for the picture, so it takes one turn in four.
        let every = if self.model.later() { 12 } else { 4 };
        let taken = if at < DOTS as u32 { at & every == 0 && line < HEIGHT as u32 } else { at == LINE as u32 - 4 };
        late + if taken { 4 } else { 0 }
    }

    /// The clocks a cycle on the 6800's old terms takes beyond four: the processor waits for E to be about to rise, and the
    /// cycle ends as it falls, so it's from 10 clocks to 19 in all.
    fn e_wait(clock: u64) -> u32 {
        let least = clock + 10;
        (6 + (E - least % E) % E) as u32
    }

    fn device_read(&mut self, cycle: Cycle) -> (u16, u32) {
        let (address, now) = (cycle.address, cycle.clock);
        let twice = |byte: u8| u16::from(byte) * 0x101;
        match address >> 20 {
            0x5 if address & 0x8_0000 != 0 && self.model.has_scsi() => (twice(self.scsi.read((address >> 4 & 7) as u8, address & 0x200 != 0)), 0),
            0x8 | 0x9 => {
                self.catch_up(now);
                let value = if cycle.upper { self.scc.read(usize::from(address & 2 == 0), address & 4 != 0) } else { 0xFF };
                self.interrupts();
                (twice(value), 0)
            }
            0xC | 0xD => {
                let side = self.side();
                (twice(self.iwm.access((address >> 9 & 15) as u8, None, side, now)), 0)
            }
            0xE if address & 0x8_0000 != 0 => {
                let wait = Board::e_wait(now);
                let then = now + u64::from(wait) + 2;
                self.catch_up(then);
                if cycle.upper { (twice(self.via_read((address >> 9 & 15) as u8, then)), wait) } else { (0xFFFF, wait) }
            }
            _ => (0xFFFF, 0),
        }
    }

    fn device_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        let (address, now) = (cycle.address, cycle.clock);
        match address >> 20 {
            0x5 if address & 0x8_0000 != 0 && self.model.has_scsi() => {
                self.scsi.write((address >> 4 & 7) as u8, data as u8, address & 0x200 != 0);
                0
            }
            0xA | 0xB => {
                self.catch_up(now);
                if cycle.lower {
                    self.scc.write(usize::from(address & 2 == 0), address & 4 != 0, data as u8);
                }
                self.interrupts();
                0
            }
            0xC | 0xD => {
                let side = self.side();
                self.iwm.access((address >> 9 & 15) as u8, Some(data as u8), side, now);
                0
            }
            0xE if address & 0x8_0000 != 0 => {
                let wait = Board::e_wait(now);
                let then = now + u64::from(wait) + 2;
                self.catch_up(then);
                if cycle.upper {
                    self.via_write((address >> 9 & 15) as u8, (data >> 8) as u8, then);
                }
                wait
            }
            _ => 0,
        }
    }

    /// The Plus's ROM is there once only, from $400000; where its copies would be there's nothing, which is how the ROM knows
    /// it's in a Mac with SCSI.
    #[inline(always)]
    fn rom_word(&self, address: u32) -> u16 {
        if self.model == Model::Plus && address & 0x2_0000 != 0 {
            return 0xFFFF;
        }
        let at = address as usize & (self.rom.len() - 1);
        u16::from_be_bytes([self.rom[at], self.rom[at + 1]])
    }

    /// Where an address in the first eight megabytes goes: to the RAM at an address of its own, or the ROM.
    #[inline(always)]
    fn ram_address(&self, address: u32) -> Option<u32> {
        if self.overlay {
            (0x60_0000..0x80_0000).contains(&address).then_some(address & 0x1F_FFFF)
        } else {
            (address < 0x40_0000).then_some(address)
        }
    }

    /// Memory as the processor would see it, without touching a chip.
    pub fn peek_word(&self, address: u32) -> u16 {
        if self.model.has_later_processor() {
            return self.peek_v8(address & !1);
        }
        let address = address & 0xFF_FFFE;
        match self.ram_address(address) {
            Some(at) => self.ram.word(at),
            None if address < 0x50_0000 => self.rom_word(address),
            None => 0xFFFF,
        }
    }

    #[cfg(test)]
    pub fn peek(&self, address: u32) -> u8 {
        let word = self.peek_word(address);
        if address & 1 == 0 { (word >> 8) as u8 } else { word as u8 }
    }
}

static PULSES: std::sync::LazyLock<[u8; 64]> = std::sync::LazyLock::new(pulse_lengths);

impl Bus for Board {
    #[inline(always)]
    fn read(&mut self, cycle: Cycle) -> Result<(u16, u32), BusError> {
        if let Some(at) = self.ram_address(cycle.address) {
            return Ok((self.ram.word(at), self.ram_wait(cycle.clock)));
        }
        if cycle.address < 0x50_0000 {
            // The SE's ROM is at 0 only until it's first read where it belongs.
            if self.overlay && cycle.address >= 0x40_0000 && self.model.later() {
                self.overlay = false;
            }
            return Ok((self.rom_word(cycle.address), 0));
        }
        Ok(self.device_read(cycle))
    }

    #[inline(always)]
    fn write(&mut self, cycle: Cycle, data: u16) -> Result<u32, BusError> {
        let Some(address) = self.ram_address(cycle.address) else { return Ok(self.device_write(cycle, data)) };
        let at = self.ram.at(address);
        if let Some(two) = self.ram.bytes.get_mut(at..at + 2) {
            if cycle.upper {
                two[0] = (data >> 8) as u8;
            }
            if cycle.lower {
                two[1] = data as u8;
            }
        }
        if self.watching {
            let touched = cycle.address + u32::from(!cycle.upper);
            if self.watched.iter().any(|(first, last)| (*first..=*last).contains(&touched) || (cycle.upper && cycle.lower && *first == touched + 1)) {
                self.watch_hit = Some((touched, u32::from(data)));
            }
        }
        Ok(self.ram_wait(cycle.clock))
    }

    #[inline(always)]
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        if clock >= self.tick {
            self.catch_up(clock);
        }
        self.level
    }

    fn acknowledge(&mut self, _: u8, clock: u64) -> (Acknowledge, u32) {
        (Acknowledge::Autovector, Board::e_wait(clock))
    }

    fn reset_devices(&mut self, clock: u64) {
        self.reset_chips(clock);
    }
}

impl Board {
    fn reset_chips(&mut self, clock: u64) {
        self.catch_up(clock);
        // A reset clears the registers but for the timers and the shift register.
        for register in [0, 1, 2, 3, 11, 12] {
            self.via.write(register, 0);
        }
        self.via.write(13, 0x7F);
        self.via.write(14, 0x7F);
        self.scc.reset();
        self.iwm.reset();
        self.scsi.reset();
        if let Some(glue) = &mut self.glue {
            glue.reset();
        }
        if self.v8.is_some() {
            self.interrupts();
            return;
        }
        // The overlay stays off: the System's own Restart has its jump to the ROM after the RESET in RAM, and reads it there.
        self.clock.lines(false, true, true);
        self.interrupts();
    }
}

/// Where the debugger stops the machine, why it stopped, and what it was asked.
#[derive(Default)]
pub struct Stops {
    pub paused: bool,
    pub breakpoints: BTreeSet<u32>,
    /// Where it has stopped, if it's at a breakpoint or a step rather than paused by hand.
    pub stopped: Option<u32>,
    pub reason: Option<String>,
    /// Where a step over stops: the instruction after the call.
    once: Option<u32>,
}

/// The processor: the 68000, or the LC's 68020.
pub enum Processor {
    Older(Box<Cpu>),
    Later(Box<m68030_cpu::Cpu>, lc::Speed),
}

impl Processor {
    fn new(model: Model) -> Processor {
        if model.has_later_processor() {
            let fpu = model.has_fpu().then(Default::default);
            let state = m68030_cpu::State { fpu, model: if model == Model::Lc { m68030_cpu::Model::Ec020 } else { m68030_cpu::Model::M68030 }, ..Default::default() };
            Processor::Later(Box::new(m68030_cpu::Cpu::new(state)), lc::Speed::of(model))
        } else {
            Processor::Older(Box::default())
        }
    }

    /// The board's clocks since it was switched on.
    pub fn clock(&self) -> u64 {
        match self {
            Processor::Older(cpu) => cpu.state.clock,
            Processor::Later(cpu, speed) => speed.board(cpu.state.clock),
        }
    }

    /// The instruction it's about to run.
    pub fn address(&self) -> u32 {
        match self {
            Processor::Older(cpu) => cpu.state.address(),
            Processor::Later(cpu, _) => cpu.state.pc,
        }
    }

    /// D0 to D7 and A0 to A7.
    pub fn registers(&self) -> &[u32; 16] {
        match self {
            Processor::Older(cpu) => &cpu.state.r,
            Processor::Later(cpu, _) => &cpu.state.r,
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Processor::Older(cpu) => cpu.state.sr,
            Processor::Later(cpu, _) => cpu.state.sr,
        }
    }

    pub fn user_sp(&self) -> u32 {
        match self {
            Processor::Older(cpu) => cpu.state.user_sp(),
            Processor::Later(cpu, _) => cpu.state.user_sp(),
        }
    }

    fn reset(&mut self, board: &mut Board) {
        match self {
            Processor::Older(cpu) => cpu.reset(board),
            Processor::Later(cpu, _) => cpu.reset(board),
        }
    }

    fn step(&mut self, board: &mut Board) {
        match self {
            Processor::Older(cpu) => cpu.step(board),
            Processor::Later(cpu, _) => cpu.step(board),
        }
    }

    fn run(&mut self, board: &mut Board, until: u64) {
        match self {
            Processor::Older(cpu) => {
                cpu.run(board, until);
            }
            Processor::Later(cpu, speed) => cpu.run(board, speed.processor(until)),
        }
    }
}

pub struct Mac {
    pub cpu: Processor,
    pub board: Board,
    pub stops: Stops,
    speaker: Option<crate::speaker::Speaker>,
    muted: bool,
    /// Keys being typed in, each held for some frames and then let go for some: the key, and Shift and Option with it.
    typing: VecDeque<(u8, bool, bool)>,
    typed: Option<((u8, bool, bool), u32)>,
    caught_up: Option<std::time::Instant>,
    owed: f64,
    /// Samples kept instead of played, for tests.
    pub recorded: Option<Vec<f32>>,
    /// Frames the programmer's switch is still to be held for.
    switch_for: u32,
    /// And the keys that start it from its ROM's disk.
    rom_keys_for: u32,
    follow: Follow,
}

/// The host's pointer over the screen, which the Mac's is kept under: the mouse is moved until it's there. How far a step takes
/// it is up to the System, which goes further for a quick move, so it's learnt from where the last one did.
struct Follow {
    to: Option<(i32, i32)>,
    /// Dots the pointer goes across and down for a step of the mouse.
    gain: (f32, f32),
    /// The last move, and where the pointer was before it.
    moved: Option<((i32, i32), (i32, i32))>,
    /// The button pressed and let go, for when the pointer has got there.
    buttons: VecDeque<bool>,
    /// Frames a press has waited, and those left before anything else is done.
    waited: u32,
    rest: u32,
}

impl Mac {
    /// Switches one on: its ROM, its RAM in K, what its battery has kept, and the time in seconds since 1904.
    pub fn new(model: Model, rom: &[u8], kilobytes: usize, kept: Option<[u8; 256]>, seconds: u32, speaker: Option<crate::speaker::Speaker>) -> Mac {
        let rate = speaker.as_ref().map_or(44_100, |s| s.rate);
        let mut mac = Mac {
            cpu: Processor::new(model),
            board: Board::new(model, rom, kilobytes, kept.unwrap_or([0; 256]), seconds, rate),
            stops: Stops::default(),
            speaker,
            muted: false,
            typing: VecDeque::new(),
            typed: None,
            caught_up: None,
            owed: 0.0,
            recorded: None,
            switch_for: 0,
            rom_keys_for: 0,
            follow: Follow { to: None, gain: (1.0, 1.0), moved: None, buttons: VecDeque::new(), waited: 0, rest: 0 },
        };
        mac.cpu.reset(&mut mac.board);
        mac
    }

    /// The reset button of the programmer's switch: everything starts again, and the RAM keeps what it has.
    pub fn reset(&mut self) {
        let now = self.cpu.clock();
        self.board.reset_chips(now);
        self.board.overlay = true;
        if let Some(v8) = &mut self.board.v8 {
            v8.reset();
        }
        self.cpu.reset(&mut self.board);
    }

    /// Starts a Classic from the disk its ROM has inside, as holding Command, Option, X and O does. They're let go of once its
    /// ROM has looked, which is after it has tested the memory, as the System has another use for two of them as it starts.
    pub fn start_from_rom(&mut self) {
        self.reset();
        self.release_all();
        for key in ROM_DISK_KEYS {
            self.key(key, true);
        }
        self.rom_keys_for = 190 + (self.board.ram.bytes.len() / 0x1_0000 * 17) as u32;
    }

    /// The other button, which stops what's running for a debugger on the Mac itself, if there is one.
    pub fn interrupt(&mut self) {
        self.board.switch = true;
        self.switch_for = 2;
        self.board.interrupts();
    }

    /// Runs to a clock, or to a breakpoint.
    pub fn run_to(&mut self, until: u64) {
        let watching = !self.stops.breakpoints.is_empty() || self.stops.once.is_some() || self.board.watching;
        if !watching {
            self.cpu.run(&mut self.board, until);
            return;
        }
        while self.cpu.clock() < until {
            if self.should_stop() {
                return;
            }
            self.cpu.step(&mut self.board);
        }
    }

    fn should_stop(&mut self) -> bool {
        let pc = self.cpu.address();
        if let Some((address, value)) = self.board.watch_hit.take() {
            self.stop(Some(crate::i18n::tf!("Stopped because ${address:X} was written to, with ${value:X}")));
            return true;
        }
        if self.stops.once == Some(pc) {
            self.stop(None);
            return true;
        }
        // Carrying on from a breakpoint doesn't stop at it again straight away.
        if self.stops.stopped.take() != Some(pc) && self.stops.breakpoints.contains(&pc) {
            self.stop(None);
            return true;
        }
        false
    }

    fn stop(&mut self, reason: Option<String>) {
        self.stops.once = None;
        self.stops.paused = true;
        self.stops.stopped = Some(self.cpu.address());
        self.stops.reason = reason;
    }

    pub fn carry_on(&mut self) {
        self.stops.paused = false;
        self.stops.reason = None;
    }

    /// Memory where the program running has it, which on a Mac with an MMU may be anywhere.
    pub fn peek_word(&self, address: u32) -> u16 {
        let at = match &self.cpu {
            Processor::Later(cpu, _) => cpu.look_up(address, |at| u32::from(self.board.peek_word(at)) << 16 | u32::from(self.board.peek_word(at + 2))),
            Processor::Older(_) => Some(address),
        };
        at.map_or(0xFFFF, |at| self.board.peek_word(at))
    }

    /// Runs one instruction and stops.
    pub fn step(&mut self) {
        self.cpu.step(&mut self.board);
        self.stop(None);
    }

    /// Runs one instruction, or a whole JSR, BSR, trap or call of the Mac's Toolbox, and stops again.
    pub fn step_over(&mut self) {
        let pc = self.cpu.address();
        let word = self.peek_word(pc);
        let length = match word {
            0x4E90..=0x4E97 => 2,
            0x4EA8..=0x4EB8 | 0x4EBA | 0x4EBB => 4,
            0x4EB9 => 6,
            0x6100 => 4,
            0x6101..=0x61FF | 0x4E40..=0x4E4F | 0xA000..=0xAFFF => 2,
            _ => {
                self.step();
                return;
            }
        };
        self.step();
        if self.cpu.address() != pc + length {
            self.stops.once = Some(pc + length);
            self.stops.stopped = None;
            self.carry_on();
        }
    }

    /// One of the screen's frames, or until a breakpoint.
    pub fn frame(&mut self) {
        if self.stops.paused {
            return;
        }
        self.type_on();
        self.follow_on();
        if self.switch_for > 0 {
            self.switch_for -= 1;
            self.board.switch = self.switch_for > 0;
        }
        if self.rom_keys_for > 0 {
            self.rom_keys_for -= 1;
            if self.rom_keys_for == 0 {
                for key in ROM_DISK_KEYS {
                    self.key(key, false);
                }
            }
        }
        self.run_to(self.cpu.clock() + FRAME);
        if self.board.v8.as_mut().is_some_and(|v8| std::mem::take(&mut v8.egret.restart)) {
            self.reset();
        }
        let samples = std::mem::take(&mut self.board.mixer.ready);
        if let Some(recorded) = &mut self.recorded {
            recorded.extend(&samples);
        }
        if let Some(speaker) = &self.speaker
            && !self.muted
        {
            for sample in samples {
                speaker.push(sample, sample);
            }
        }
    }

    /// Runs the frames due since last time, at the machine's own speed; after a long wait, only a few.
    pub fn catch_up(&mut self) {
        let now = std::time::Instant::now();
        let since = self.caught_up.replace(now).map_or(0.02, |then| (now - then).as_secs_f64());
        if self.stops.paused {
            self.owed = 0.0;
            return;
        }
        self.owed = (self.owed + since * CLOCK as f64 / FRAME as f64).min(5.0);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            self.frame();
        }
    }

    pub fn key(&mut self, key: u8, down: bool) {
        if self.board.model.has_adb() { self.board.adb.key(key, down) } else { self.board.keyboard.key(key, down) }
    }

    /// The mouse's button, at once.
    pub fn hold_button(&mut self, down: bool) {
        self.board.press(down);
    }

    /// The mouse's button once the pointer is where it's meant.
    pub fn mouse_button(&mut self, down: bool) {
        self.follow.buttons.push_back(down);
    }

    /// Where the host's pointer is on the screen, for the Mac's to be brought to; none when it's elsewhere.
    pub fn point_at(&mut self, to: Option<(i32, i32)>) {
        let (width, height) = self.board.size();
        self.follow.to = to.map(|(x, y)| (x.clamp(0, width as i32 - 1), y.clamp(0, height as i32 - 1)));
    }

    fn follow_on(&mut self) {
        // The System moves its pointer as the next picture starts.
        if self.follow.rest > 0 || self.board.mouse_to_go() != (0, 0) {
            self.follow.rest = self.follow.rest.saturating_sub(1);
            return;
        }
        let mut there = true;
        if let Some(to) = self.follow.to {
            let at = self.pointer();
            if let Some((by, from)) = self.follow.moved.take() {
                // One stopped by the screen's edge says nothing of how far it would have gone.
                let learn = |gain: &mut f32, by: i32, went: i32, at: i32, size: usize| {
                    if by.abs() >= 4 && went.signum() == by.signum() && at > 1 && at < size as i32 - 2 {
                        *gain = (went as f32 / by as f32).clamp(0.5, 8.0);
                    }
                };
                learn(&mut self.follow.gain.0, by.0, at.0 - from.0, at.0, self.board.size().0);
                learn(&mut self.follow.gain.1, by.1, at.1 - from.1, at.1, self.board.size().1);
            }
            let steps = |away: i32, gain: f32| match away.abs() {
                // A short move goes step for dot.
                0..=3 => away,
                _ => ((away as f32 / gain) as i32).clamp(-120, 120),
            };
            let by = (steps(to.0 - at.0, self.follow.gain.0), steps(to.1 - at.1, self.follow.gain.1));
            if by != (0, 0) {
                self.move_mouse(by.0, by.1);
                self.follow.moved = Some((by, at));
                // The bus is only asked every so often whether the mouse has moved.
                self.follow.rest = if self.board.model.has_adb() { 3 } else { 1 };
                there = false;
            }
        }
        // A press doesn't wait for ever for a pointer that the program is keeping somewhere else.
        self.follow.waited += 1;
        if (there || self.follow.waited > 30)
            && let Some(down) = self.follow.buttons.pop_front()
        {
            self.board.press(down);
            self.follow.waited = 0;
            // The Mac looks at the button as each picture starts, and passes over one that's only just changed.
            self.follow.rest = 3;
        }
        if self.follow.buttons.is_empty() {
            self.follow.waited = 0;
        }
    }

    /// Every key and the button let go of, but a key that's being typed, which is let go of in its own time.
    pub fn release_all(&mut self) {
        self.follow.buttons.clear();
        self.board.press(false);
        let typed = self.typed.map(|((key, ..), _)| key);
        for key in (0..128).filter(|k| Some(*k) != typed) {
            self.key(key, false);
        }
    }

    /// A key pressed and let go of, as one typed is.
    pub fn press(&mut self, key: u8) {
        self.typing.push_back((key, false, false));
    }

    /// Text typed as the keyboard would type it, after what's being typed already.
    pub fn type_text(&mut self, text: &str) {
        self.typing.extend(text.chars().filter_map(keys::key_for).map(|(key, shift)| (key, shift, false)));
    }

    pub fn typing(&self) -> bool {
        self.typed.is_some() || !self.typing.is_empty()
    }

    /// Moves the mouse by steps to the right and down.
    pub fn move_mouse(&mut self, right: i32, down: i32) {
        let to_go = if self.board.model.has_adb() { &mut self.board.adb.moved } else { &mut self.board.mouse.to_go };
        to_go.0 += right;
        to_go.1 += down;
    }

    /// Where the Mac has its pointer, as its own low memory says: Mouse, at $830, down and then across.
    pub fn pointer(&self) -> (i32, i32) {
        let word = |at| i32::from(self.peek_word(at) as i16);
        (word(0x832), word(0x830))
    }

    /// Each key is held for three frames and let go for two.
    fn type_on(&mut self) {
        const HELD: u32 = 3;
        const KEY_TIME: u32 = 5;
        let ((key, shift, option), frame) = match self.typed.take() {
            Some(typed) => typed,
            None => match self.typing.pop_front() {
                Some(key) => (key, 0),
                None => return,
            },
        };
        if frame == 0 || frame == HELD {
            let down = frame == 0;
            for (held, code) in [(shift, 0x38), (option, 0x3A)] {
                if held {
                    self.key(code, down);
                }
            }
            self.key(key, down);
        }
        self.typed = (frame + 1 < KEY_TIME).then_some(((key, shift, option), frame + 1));
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(speaker) = &self.speaker
            && muted
        {
            speaker.clear();
        }
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn has_speaker(&self) -> bool {
        self.speaker.is_some()
    }

    pub fn hush(&self, on: bool) {
        if let Some(speaker) = &self.speaker {
            speaker.hush(on);
        }
    }

    pub fn heard(&self) -> bool {
        !self.muted && !self.stops.paused && self.speaker.as_ref().is_some_and(|s| !s.hushed())
    }

    /// Writes watched for: each a first and a last address.
    pub fn watched(&self) -> &[(u32, u32)] {
        &self.board.watched
    }

    pub fn set_watched(&mut self, list: Vec<(u32, u32)>) {
        self.board.watching = !list.is_empty();
        self.board.watched = list;
        self.board.watch_hit = None;
    }
}

#[cfg(test)]
mod tests;
