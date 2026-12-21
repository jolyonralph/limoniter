//! The BBC Micro (Models A and B) and the BBC Master 128 built into Limoniter: the 6502 at 2 MHz (the Master's
//! 65SC12), slowed to 1 MHz for the chips on the 1 MHz bus; the CRTC, Video ULA and SAA5050 (see `bbc_video`); the
//! system and user 6522 VIAs; the keyboard on the system VIA with its addressable latch; the SN76489 for sound;
//! the 6850 ACIA and serial ULA for tapes; the uPD7002 for the joysticks; and on the Master, its shadow, sideways
//! and filing-system RAM and the MC146818 that keeps its CMOS settings. Its ROMs are the person's own (see
//! `acorn_roms`).
//!
//! The memory map, the I/O addresses, the 1 MHz bus's slowing (an access waits for the 1 MHz clock, two or three
//! cycles in all), the addressable latch's bits and the keyboard's wiring are the BBC Micro Advanced User Guide's
//! (chapters 13 to 23), the service manual's and, for the Master, the Master Reference Manual's (part 1, its
//! memory map, ACCCON and the CMOS RAM). The uPD7002's registers are NEC's data sheet's, the MC146818's
//! Motorola's. B-em, BeebEm and b2 were read to check behaviour only.

use crate::acorn_common::{Acorn, Debugger, Typist, WrittenTape};
use crate::bbc_keyboard::{self as keyboard, Key};
use crate::bbc_tape::{Acia, Recorder, Tape};
use crate::bbc_video::Video;
use crate::chips::SoundChip;
use crate::chips::sn76489::Sn76489;
use crate::m6502_cpu::{Bus, Cpu};
use crate::tube_second::SecondProcessor;
use crate::via6522::Via;
use std::time::Instant;

/// The 2 MHz clock, and a frame (a fiftieth of a second) of it.
pub const CLOCK: f64 = 2_000_000.0;
pub const FRAME_CYCLES: u64 = 40_000;
/// The sound's rate when there's no speaker to follow (in the tests).
const TEST_RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// 16K of RAM, no user VIA.
    A,
    B,
    Master,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Model::A => "BBC Micro Model A",
            Model::B => "BBC Micro Model B",
            Model::Master => "BBC Master 128",
        }
    }
}

/// The ROMs it starts with: the MOS, and the sideways ROMs in their banks.
#[derive(Clone, Default)]
pub struct Roms {
    pub mos: Vec<u8>,
    pub banks: Vec<(usize, Vec<u8>)>,
    /// The DFS's bank, and the disc controller it drives.
    pub dfs: Option<(usize, crate::acorn_roms::Controller)>,
}

impl Roms {
    /// The BBC Micro's: its MOS, BASIC in bank 15 and a DFS in bank 14, with the controller it drives (the 8271
    /// or Acorn's 1770 interface).
    pub fn bbc(mos: Vec<u8>, basic: Vec<u8>, dfs: Option<Vec<u8>>) -> Roms {
        let mut banks = vec![(15, basic)];
        let dfs = dfs.map(|rom| {
            let controller = crate::acorn_roms::controller(&rom);
            banks.push((14, rom));
            (14, controller)
        });
        Roms { mos, banks, dfs }
    }

    /// The Master's: its 128K ROM (the MOS first, then banks 9 to 15: the DFS, ViewSheet, Edit, BASIC 4, ADFS,
    /// VIEW and TERMINAL), or its 16K MOS with BASIC 4 in bank 12, the TERMINAL ROM (with the rest of the MOS) in
    /// bank 15, the DFS in bank 9, and ADFS and VIEW, if they're to hand, where the 128K ROM has them, 13 and 14.
    pub fn master(mos: Vec<u8>, basic: Option<Vec<u8>>, terminal: Option<Vec<u8>>, dfs: Option<Vec<u8>>, adfs: Option<Vec<u8>>, view: Option<Vec<u8>>) -> Roms {
        let dfs_bank = Some((9, crate::acorn_roms::Controller::Wd1770));
        if mos.len() == 131072 {
            let banks = (9..16).map(|bank| (bank, mos[(bank - 8) * 16384..][..16384].to_vec())).collect();
            return Roms { mos: mos[..16384].to_vec(), banks, dfs: dfs_bank };
        }
        let mut banks = Vec::new();
        if let Some(adfs) = adfs {
            banks.push((13, adfs));
        }
        if let Some(view) = view {
            banks.push((14, view));
        }
        if let Some(basic) = basic {
            banks.push((12, basic));
        }
        if let Some(terminal) = terminal {
            banks.push((15, terminal));
        }
        let has_dfs = dfs.is_some();
        if let Some(dfs) = dfs {
            banks.push((9, dfs));
        }
        Roms { mos, banks, dfs: if has_dfs { dfs_bank } else { None } }
    }
}

/// The uPD7002 analogue to digital converter, which reads the joysticks: a conversion takes 10 ms (4 ms at 8
/// bits), and its end pulls CB1 low on the system VIA.
#[derive(Clone, Debug, Default)]
struct Adc {
    status: u8,
    value: u16,
    /// 2 MHz cycles left of the conversion.
    left: u32,
    /// Each channel's reading (16 bits, the top 12 meaningful): the joysticks centred.
    channels: [u16; 4],
}

impl Adc {
    fn new() -> Adc {
        Adc { status: 0x40, value: 0, left: 0, channels: [0x7FF0; 4] }
    }

    fn write(&mut self, register: u8, value: u8) {
        if register & 3 == 0 {
            self.status = (value & 0x0F) | 0x80;
            self.left = if value & 0x08 != 0 { 20_000 } else { 8_000 };
        }
    }

    fn read(&self, register: u8) -> u8 {
        match register & 3 {
            0 => self.status,
            1 => (self.value >> 8) as u8,
            2 => (self.value & 0xF0) as u8,
            _ => 0x40,
        }
    }

    /// A cycle: whether the conversion has just ended.
    fn tick(&mut self) -> bool {
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        if self.left > 0 {
            return false;
        }
        self.value = self.channels[usize::from(self.status & 3)];
        self.status = (self.status & 0x0F) | 0x40 | ((self.value >> 10) & 0x30) as u8;
        true
    }

    fn eoc(&self) -> bool {
        self.status & 0x80 != 0
    }
}

/// The Master's MC146818: the clock (read from the computer's own) and its 50 bytes of CMOS RAM, kept in a file
/// beside the settings.
#[derive(Clone, Debug)]
struct Rtc {
    ram: [u8; 64],
    address: u8,
    enabled: bool,
    strobe: bool,
    read_write: bool,
    data_strobe: bool,
    changed: bool,
}

/// The CMOS RAM as a Master is usually set up (B-em's defaults, checked against the Master Reference Manual's
/// table of CMOS RAM): BASIC (bank 12) the language and the DFS (bank 9) the filing system, so a disc boots,
/// every ROM in, mode 7, the keyboard's repeat as the MOS's own.
const CMOS_DEFAULT: [u8; 17] = [0x00, 0xFE, 0x00, 0xEB, 0x00, 0xC9, 0xFF, 0xFF, 0x15, 0x00, 0x17, 0x48, 0x32, 0x08, 0x0A, 0x2D, 0x82];

fn cmos_file() -> Option<std::path::PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("master-cmos.bin"))
}

impl Rtc {
    fn new() -> Rtc {
        let mut ram = [0u8; 64];
        ram[14..14 + CMOS_DEFAULT.len()].copy_from_slice(&CMOS_DEFAULT);
        if !cfg!(test)
            && let Some(saved) = cmos_file().and_then(|f| std::fs::read(f).ok())
            && saved.len() == 50
        {
            ram[14..].copy_from_slice(&saved);
        }
        // Register B: 24-hour, BCD; register D: the RAM and time are valid.
        ram[11] = 0x02;
        ram[13] = 0x80;
        Rtc { ram, address: 0, enabled: false, strobe: false, read_write: false, data_strobe: false, changed: false }
    }

    /// A register: the time from the computer's clock, in BCD unless register B asks for binary.
    fn read(&self) -> u8 {
        let at = usize::from(self.address & 0x3F);
        if at >= 10 {
            return if at == 10 { self.ram[10] & 0x7F } else { self.ram[at] };
        }
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let days = seconds / 86_400;
        let (year, month, day) = civil(days as i64);
        let value = match at {
            0 => seconds % 60,
            2 => seconds / 60 % 60,
            4 => seconds / 3600 % 24,
            6 => (days + 4) % 7 + 1,
            7 => day as u64,
            8 => month as u64,
            9 => (year % 100) as u64,
            _ => 0,
        } as u8;
        if self.ram[11] & 0x04 != 0 { value } else { ((value / 10) << 4) | (value % 10) }
    }

    fn write(&mut self, value: u8) {
        let at = usize::from(self.address & 0x3F);
        if at >= 10 && self.ram[at] != value {
            self.ram[at] = value;
            self.changed |= at >= 14;
        }
    }

    fn save(&mut self) {
        if std::mem::take(&mut self.changed)
            && !cfg!(test)
            && let Some(file) = cmos_file()
        {
            let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
            let _ = std::fs::write(file, &self.ram[14..]);
        }
    }
}

/// A day number from 1970 as a year, month and day (Howard Hinnant's civil-from-days).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Everything on the 6502's bus.
pub(crate) struct System {
    pub model: Model,
    /// 32K of main RAM (the Model A's 16K seen twice), and the Master's 20K of shadow RAM (kept as 32K), its 4K
    /// at &8000 (ANDY), 8K at &C000 (HAZEL) and four banks of sideways RAM.
    pub ram: Vec<u8>,
    shadow: Vec<u8>,
    andy: Vec<u8>,
    hazel: Vec<u8>,
    sideways_ram: Vec<u8>,
    mos: Vec<u8>,
    banks: Vec<Option<Vec<u8>>>,
    pub romsel: u8,
    pub acccon: u8,
    /// The instruction running started in the MOS's VDU drivers (&C000-&DFFF), for the Master's shadow RAM.
    vdu_code: bool,
    pub sys_via: Via,
    pub user_via: Via,
    /// The addressable latch, IC32: the sound chip's and speech's strobes, the keyboard's scanning, the screen's
    /// size, and the LEDs.
    pub latch: u8,
    pub video: Video,
    sound: Sn76489,
    /// Samples owed to the speaker, as a fraction.
    sound_phase: f64,
    rate: u32,
    pub samples: Vec<f32>,
    /// The keys down, a byte of rows for each column (the Master's keypad has three more).
    pub keys: [u8; 16],
    pub acia: Acia,
    serial_ula: u8,
    pub tape: Option<Tape>,
    /// What a program saves to tape, and when the ACIA's byte being sent will have gone.
    pub recorder: Recorder,
    sent_at: Option<u64>,
    adc: Adc,
    /// The joysticks' fire buttons held, the first's in bit 0 (on the system VIA's PB4 and PB5, low when held).
    fire: u8,
    rtc: Option<Rtc>,
    /// 2 MHz cycles since it was switched on.
    pub clock: u64,
    pub disc: Option<crate::bbc_disc::Disc>,
    nmi_was: bool,
    pub console: crate::debug_console::Console,
    pub blocked: std::collections::BTreeSet<u16>,
    pub touches: crate::watchpoints::Touches,
    /// The 6502 second processor on the Tube, if one is plugged in (the Model B and the Master).
    pub tube: Option<Box<SecondProcessor>>,
}

/// The screen's size, by the addressable latch's bits 4 and 5, for its hardware scrolling: 16K, 20K, 8K or 10K.
fn screen_size(latch: u8) -> u16 {
    [0x4000, 0x5000, 0x2000, 0x2800][usize::from(((latch >> 3) & 2) | ((latch >> 5) & 1))]
}

impl System {
    fn new(model: Model, roms: &Roms, rate: u32) -> System {
        let mut banks: Vec<Option<Vec<u8>>> = vec![None; 16];
        for (bank, rom) in &roms.banks {
            banks[*bank] = Some(rom.clone());
        }
        let mut video = Video::default();
        if model == Model::Master {
            video.teletext_low = 0x7C00;
        }
        let disc = roms.dfs.map(|(_, controller)| crate::bbc_disc::Disc::new(controller, model == Model::Master));
        System {
            model,
            ram: vec![0; 0x8000],
            shadow: vec![0; 0x8000],
            andy: vec![0; 0x1000],
            hazel: vec![0; 0x2000],
            sideways_ram: vec![0; 0x10000],
            mos: roms.mos.clone(),
            banks,
            romsel: 0,
            acccon: 0,
            vdu_code: false,
            sys_via: Via::default(),
            user_via: Via::default(),
            latch: 0,
            video,
            sound: Sn76489::bbc_micro(),
            sound_phase: 0.0,
            rate,
            samples: Vec::new(),
            keys: [0; 16],
            acia: Acia::default(),
            serial_ula: 0,
            tape: None,
            recorder: Recorder::default(),
            sent_at: None,
            adc: Adc::new(),
            fire: 0,
            rtc: (model == Model::Master).then(Rtc::new),
            clock: 0,
            disc,
            nmi_was: false,
            console: Default::default(),
            blocked: Default::default(),
            touches: Default::default(),
            tube: None,
        }
    }

    fn master(&self) -> bool {
        self.model == Model::Master
    }

    /// Whether the CPU sees shadow RAM at &3000-&7FFF: always with ACCCON's X, or from the VDU drivers with E.
    fn shadowed(&self, address: u16) -> bool {
        self.master() && (0x3000..0x8000).contains(&address) && (self.acccon & 0x04 != 0 || (self.acccon & 0x02 != 0 && self.vdu_code))
    }

    /// What's read at an address, with nothing changed (I/O reads as nothing): for the debugger.
    pub fn peek(&self, address: u16) -> u8 {
        match address {
            0x0000..=0x7FFF => {
                if self.shadowed(address) {
                    self.shadow[usize::from(address)]
                } else if self.model == Model::A {
                    self.ram[usize::from(address & 0x3FFF)]
                } else {
                    self.ram[usize::from(address)]
                }
            }
            0x8000..=0x8FFF if self.master() && self.romsel & 0x80 != 0 => self.andy[usize::from(address & 0x0FFF)],
            0x8000..=0xBFFF => self.bank_byte(address),
            0xC000..=0xDFFF if self.master() && self.acccon & 0x08 != 0 => self.hazel[usize::from(address & 0x1FFF)],
            0xFC00..=0xFEFF => 0xFF,
            _ => self.mos.get(usize::from(address & 0x3FFF)).copied().unwrap_or(0xFF),
        }
    }

    fn bank_byte(&self, address: u16) -> u8 {
        let bank = usize::from(self.romsel & 0x0F);
        if self.master() && (4..8).contains(&bank) {
            return self.sideways_ram[(bank - 4) * 0x4000 + usize::from(address & 0x3FFF)];
        }
        self.banks[bank].as_ref().and_then(|rom| rom.get(usize::from(address & 0x3FFF) % rom.len().max(1)).copied()).unwrap_or(0xFF)
    }

    fn poke(&mut self, address: u16, value: u8) {
        match address {
            0x0000..=0x7FFF => {
                if self.shadowed(address) {
                    self.shadow[usize::from(address)] = value;
                } else if self.model == Model::A {
                    self.ram[usize::from(address & 0x3FFF)] = value;
                } else {
                    self.ram[usize::from(address)] = value;
                }
            }
            0x8000..=0x8FFF if self.master() && self.romsel & 0x80 != 0 => self.andy[usize::from(address & 0x0FFF)] = value,
            0x8000..=0xBFFF => {
                let bank = usize::from(self.romsel & 0x0F);
                if self.master() && (4..8).contains(&bank) {
                    self.sideways_ram[(bank - 4) * 0x4000 + usize::from(address & 0x3FFF)] = value;
                }
            }
            0xC000..=0xDFFF if self.master() && self.acccon & 0x08 != 0 => self.hazel[usize::from(address & 0x1FFF)] = value,
            _ => {}
        }
    }

    /// Whether an address is on the 1 MHz bus: FRED, JIM, and SHEILA but for the Video ULA, the ROM select
    /// register (and the Master's ACCCON) and the Tube, which keep up with the 6502.
    fn slow(address: u16) -> bool {
        matches!(address, 0xFC00..=0xFEFF) && !matches!(address, 0xFE20..=0xFE3F | 0xFEE0..=0xFEFF)
    }

    /// One 2 MHz cycle of everything that isn't the 6502.
    fn cycle(&mut self) {
        self.clock += 1;
        let odd = self.clock & 1 == 1;
        let wrap = screen_size(self.latch);
        let shadow_display = self.master() && self.acccon & 0x01 != 0;
        let a = self.model == Model::A;
        let (ram, shadow) = (&self.ram, &self.shadow);
        let memory = |address: u16| {
            if shadow_display && address >= 0x3000 {
                shadow[usize::from(address)]
            } else if a {
                ram[usize::from(address & 0x3FFF)]
            } else {
                ram[usize::from(address)]
            }
        };
        if let Some(vsync) = self.video.cycle(odd, &memory, wrap) {
            self.sys_via.set_ca1(vsync);
        }
        if !odd {
            // The keyboard scanning itself goes round its sixteen columns at 1 MHz, so a key held down pulses CA2 each
            // time round, for as long as it's down.
            if self.clock & 31 == 0 && self.latch & 0x08 != 0 && self.keys.iter().any(|rows| rows & 0xFE != 0) {
                self.sys_via.set_ca2(false);
                self.keyboard();
            }
            self.sys_via.tick();
            if self.model != Model::A {
                self.user_via.tick();
            }
            if let Some(disc) = &mut self.disc {
                disc.tick(2);
            }
        }
        if self.adc.tick() {
            self.sys_via.set_cb1(false);
        }
        if self.sent_at.is_some_and(|at| self.clock >= at) {
            self.sent_at = None;
            self.acia.transmitted();
        }
    }

    /// The time by its clock, in seconds.
    fn seconds(&self) -> f64 {
        self.clock as f64 / CLOCK
    }

    /// Whether the tape is moving: the serial ULA's bit 7 runs the motor, and its bit 6 clear chooses the cassette
    /// (rather than the RS423 port).
    fn motor(&self) -> bool {
        self.serial_ula & 0x80 != 0 && self.serial_ula & 0x40 == 0
    }

    /// A byte written to the ACIA: recorded if the tape's moving, and sent in the time it takes at the cassette's
    /// baud rate (300 when the ACIA divides its clock by 64, as *TAPE3 has it; else 1200).
    fn send(&mut self, value: u8) {
        let baud = if self.acia.control & 3 == 2 { 300.0 } else { 1200.0 };
        let now = self.seconds();
        let busy = self.recorder.byte(value, baud, now);
        self.sent_at = Some(self.clock + (busy * CLOCK) as u64 + 1);
    }

    /// Waits for the 1 MHz clock, as the 1 MHz bus makes the 6502 do: the access lands on its next rising edge.
    fn stretch(&mut self) {
        self.cycle();
        if self.clock & 1 == 1 {
            self.cycle();
        }
    }

    pub fn irq(&self) -> bool {
        self.sys_via.irq() || (self.model != Model::A && self.user_via.irq()) || self.acia.irq() || self.disc.as_ref().is_some_and(|d| d.irq()) || self.tube.as_ref().is_some_and(|t| t.ula.hirq())
    }

    /// The NMI line (the disc controller's), noting its edge.
    pub fn check_nmi(&mut self) -> bool {
        let level = self.disc.as_ref().is_some_and(|d| d.nmi());
        let edge = level && !self.nmi_was;
        self.nmi_was = level;
        edge
    }

    // ---- the keyboard and the system VIA's ports ----

    /// Whether the key at a row and column is down (the links on row 0's columns 2 to 9 all open).
    fn key_down(&self, row: u8, column: u8) -> bool {
        self.keys.get(usize::from(column)).is_some_and(|rows| rows & (1 << row) != 0)
    }

    /// What's on port A's pins from the VIA (the slow data bus), with those set as inputs pulled high.
    fn slow_bus(&self) -> u8 {
        (self.sys_via.ora & self.sys_via.ddra) | !self.sys_via.ddra
    }

    /// The keyboard's lines into the system VIA: PA7 (the key port A names is down, while the latch's bit 3
    /// lets port A choose it), and CA2 (a key in rows 1 to 7 is down: in any column while the keyboard scans
    /// itself, else in the column port A names).
    fn keyboard(&mut self) {
        let bus = self.slow_bus();
        let (column, row) = (bus & 0x0F, (bus >> 4) & 7);
        let manual = self.latch & 0x08 == 0;
        let pressed = self.key_down(row, column);
        let mut port_a = self.sys_via.port_a_in;
        port_a = if manual && !pressed { port_a & 0x7F } else { port_a | 0x80 };
        // The Master's clock chip puts its register on the bus while it's being read.
        if let Some(rtc) = &self.rtc
            && rtc.enabled
            && rtc.read_write
            && rtc.data_strobe
        {
            port_a = rtc.read();
        }
        self.sys_via.port_a_in = port_a;
        let columns = if self.master() { 13 } else { 10 };
        let interrupt = if manual { self.keys.get(usize::from(column)).is_some_and(|rows| rows & 0xFE != 0) } else { self.keys[..columns].iter().any(|rows| rows & 0xFE != 0) };
        self.sys_via.set_ca2(interrupt);
    }

    /// After port B is written: a bit of the latch set or cleared, the sound chip given the slow data bus as its
    /// write strobe falls, and the Master's clock chip strobed.
    fn port_b_written(&mut self) {
        let pb = self.sys_via.port_b();
        let bit = pb & 7;
        let was = self.latch;
        if pb & 0x08 != 0 {
            self.latch |= 1 << bit;
        } else {
            self.latch &= !(1 << bit);
        }
        if was & 1 != 0 && self.latch & 1 == 0 {
            self.sound_to_now();
            let value = self.slow_bus();
            self.sound.write(0, value);
        }
        let bus = self.slow_bus();
        if let Some(rtc) = &mut self.rtc {
            // PB6 enables the chip, PB7 strobes in an address as it falls; the latch's bit 1 is read or write,
            // bit 2 the data strobe, a write taken as it falls.
            rtc.enabled = pb & 0x40 != 0;
            let strobe = pb & 0x80 != 0;
            if rtc.strobe && !strobe && rtc.enabled {
                rtc.address = bus & 0x3F;
            }
            rtc.strobe = strobe;
            rtc.read_write = self.latch & 0x02 != 0;
            let data_strobe = self.latch & 0x04 != 0;
            if rtc.data_strobe && !data_strobe && rtc.enabled && !rtc.read_write {
                rtc.write(bus);
            }
            rtc.data_strobe = data_strobe;
        }
        self.keyboard();
    }

    // ---- sound ----

    /// The sound chip played up to now, at the speaker's rate.
    fn sound_to_now(&mut self) {
        let due = self.clock as f64 * f64::from(self.rate) / CLOCK;
        let owed = (due - self.sound_phase).floor();
        if owed < 1.0 {
            return;
        }
        let count = owed as usize;
        self.sound_phase += owed;
        let mut out = vec![0f32; count * 2];
        self.sound.render(&mut out, self.rate);
        self.samples.extend(out.chunks(2).map(|pair| pair[0]));
    }

    // ---- I/O ----

    fn io_read(&mut self, address: u16) -> u8 {
        let register = (address & 0xFF) as u8;
        match address {
            0xFE00..=0xFE07 => {
                if register & 1 == 1 {
                    self.video.crtc.read()
                } else {
                    0
                }
            }
            0xFE08..=0xFE0F => self.acia.read(register),
            0xFE18..=0xFE1F if self.master() => self.adc.read(register),
            0xFE24..=0xFE2F if self.master() => self.disc.as_mut().map_or(0xFE, |d| d.read(register)),
            0xFE30..=0xFE33 if self.master() => self.romsel,
            0xFE34..=0xFE37 if self.master() => self.acccon,
            0xFE40..=0xFE5F => {
                self.keyboard();
                // PB4 and PB5 are the joysticks' fire buttons, low while held.
                self.sys_via.port_b_in = !(self.fire << 4);
                self.sys_via.read(register & 0x0F)
            }
            0xFE60..=0xFE7F if self.model != Model::A => self.user_via.read(register & 0x0F),
            0xFE80..=0xFE9F if !self.master() => self.disc.as_mut().map_or(0xFE, |d| d.read(register)),
            0xFEC0..=0xFEDF if !self.master() => self.adc.read(register),
            0xFEE0..=0xFEFF if self.tube.is_some() => {
                self.tube_catch_up();
                self.tube.as_mut().map_or(0xFE, |t| t.ula.host_read(address & 7))
            }
            0xFC00..=0xFDFF => 0xFF,
            // Nothing there: what's left on the bus, the address's high byte.
            _ => 0xFE,
        }
    }

    fn io_write(&mut self, address: u16, value: u8) {
        let register = (address & 0xFF) as u8;
        match address {
            0xFE00..=0xFE07 => {
                if register & 1 == 0 {
                    self.video.crtc.select(value);
                } else {
                    self.video.crtc.write(value);
                }
            }
            0xFE08..=0xFE0F => {
                self.acia.write(register, value);
                if register & 1 == 1 {
                    self.send(value);
                }
            }
            0xFE10..=0xFE17 => {
                self.serial_ula = value;
                let (motor, now) = (self.motor(), self.seconds());
                self.recorder.set_running(motor, now);
            }
            0xFE18..=0xFE1F if self.master() => self.start_adc(register, value),
            0xFE20..=0xFE23 if self.master() => self.video.write_ula(register, value),
            0xFE24..=0xFE2F if self.master() => {
                if let Some(disc) = &mut self.disc {
                    disc.write(register, value);
                }
            }
            0xFE20..=0xFE2F => self.video.write_ula(register, value),
            0xFE30..=0xFE33 => self.romsel = if self.master() { value & 0x8F } else { value & 0x0F },
            0xFE34..=0xFE37 if self.master() => self.acccon = value,
            0xFE34..=0xFE3F if !self.master() => self.romsel = value & 0x0F,
            0xFE40..=0xFE5F => {
                let register = register & 0x0F;
                self.sys_via.write(register, value);
                match register {
                    0x0 | 0x2 => self.port_b_written(),
                    0x1 | 0x3 | 0xF => {
                        self.port_b_written_for_bus();
                        self.keyboard();
                    }
                    _ => {}
                }
            }
            0xFE60..=0xFE7F if self.model != Model::A => self.user_via.write(register & 0x0F, value),
            0xFE80..=0xFE9F if !self.master() => {
                if let Some(disc) = &mut self.disc {
                    disc.write(register, value);
                }
            }
            0xFEC0..=0xFEDF if !self.master() => self.start_adc(register, value),
            0xFEE0..=0xFEFF if self.tube.is_some() => {
                self.tube_catch_up();
                if let Some(tube) = &mut self.tube {
                    tube.ula.host_write(address & 7, value);
                }
                // A flag may have let the parasite go, or an interrupt through.
                self.tube_catch_up();
            }
            _ => {}
        }
    }

    /// Runs the second processor up to the host's time, so that what's on the Tube is as the parasite has left it
    /// when the host looks, and what the host leaves is seen by the parasite from now.
    fn tube_catch_up(&mut self) {
        let now = SecondProcessor::parasite_time(self.clock);
        if let Some(tube) = &mut self.tube {
            tube.run_to(now);
        }
    }

    /// Port A has changed: nothing to do for the latch, but the Master's clock chip watches the bus only on its
    /// strobes, so nothing for it either.
    fn port_b_written_for_bus(&mut self) {}

    fn start_adc(&mut self, register: u8, value: u8) {
        self.adc.write(register, value);
        if self.adc.eoc() {
            self.sys_via.set_cb1(true);
        }
    }
}

impl Bus for System {
    fn read(&mut self, address: u16) -> u8 {
        if System::slow(address) {
            self.stretch();
            let value = self.io_read(address);
            self.cycle();
            return value;
        }
        self.cycle();
        if (0xFE00..=0xFEFF).contains(&address) {
            return self.io_read(address);
        }
        self.peek(address)
    }

    fn write(&mut self, address: u16, value: u8) {
        if address == crate::debug_console::ACORN_ADDRESS {
            self.console.put(value);
        }
        if System::slow(address) {
            self.stretch();
            self.io_write(address, value);
            self.cycle();
            return;
        }
        self.cycle();
        if (0xFE00..=0xFEFF).contains(&address) {
            self.io_write(address, value);
            return;
        }
        if address < 0x8000 && !self.blocked.is_empty() && self.blocked.contains(&address) {
            return;
        }
        self.touches.note(crate::watchpoints::Access::Write, u32::from(address), value);
        self.poke(address, value);
    }
}

/// What to do once the machine is ready for it: a program put in memory and run, a command typed, a disc or
/// tape's program started.
#[derive(Clone, Debug)]
pub enum Load {
    Nothing,
    /// A tokenised BASIC program, put at PAGE and RUN.
    Basic(Vec<u8>),
    /// Machine code put at an address and CALLed at another.
    Code { bytes: Vec<u8>, load: u16, exec: u16 },
    /// Something typed at the prompt.
    Type(String),
}

pub struct Bbc {
    pub cpu: Cpu,
    pub(crate) sys: System,
    pub debug: Debugger,
    typist: Typist<Key>,
    /// Keys held from the computer's keyboard, and SHIFT and CTRL as it holds them.
    held: Vec<Key>,
    shift: bool,
    ctrl: bool,
    /// What's to happen at the prompt, and whether SHIFT is held through the start (to boot a disc).
    pub load: Load,
    boot_shift: bool,
    /// Whether BASIC has asked for a line yet: the prompt.
    pub at_prompt: bool,
    /// The joysticks' directions held from the computer's keys: for each, left, right, up and down.
    sticks: [[bool; 4]; 2],
    /// The joysticks' axes held where a game controller's stick is (see `AcornMachine::analogue`).
    analogue: [[Option<f32>; 2]; 2],

    last: Instant,
    owed: f64,
    speaker: Option<crate::speaker::Speaker>,
    muted: bool,
    dc: (f32, f32),
    #[cfg(test)]
    pub heard: Vec<f32>,
}

impl Bbc {
    pub fn new(model: Model, roms: &Roms, speaker: Option<crate::speaker::Speaker>) -> Bbc {
        let rate = speaker.as_ref().map_or(TEST_RATE, |s| s.rate);
        let mut sys = System::new(model, roms, rate);
        sys.acia.reset();
        let mut cpu = Cpu { cmos: model == Model::Master, s: 0xFD, ..Cpu::default() };
        cpu.reset(&mut sys);
        Bbc {
            cpu,
            sys,
            debug: Debugger::default(),
            typist: Typist::new(3, 2),
            held: Vec::new(),
            shift: false,
            ctrl: false,
            load: Load::Nothing,
            boot_shift: false,
            at_prompt: false,
            sticks: [[false; 4]; 2],
            analogue: [[None; 2]; 2],
            last: Instant::now(),
            owed: 0.0,
            speaker,
            muted: false,
            dc: (0.0, 0.0),
            #[cfg(test)]
            heard: Vec::new(),
        }
    }

    /// Holds SHIFT through the start, as SHIFT and BREAK boot a disc.
    pub fn boot_disc(&mut self) {
        self.boot_shift = true;
    }

    pub fn insert_disc(&mut self, image: crate::bbc_disc::Image) {
        if let Some(disc) = &mut self.sys.disc {
            disc.insert(image);
        }
    }

    /// Plugs a sideways ROM into a free socket, which the MOS finds when it starts; the bank it went in is returned.
    pub fn add_sideways_rom(&mut self, rom: Vec<u8>) -> Result<usize, String> {
        let master = self.sys.model == Model::Master;
        // The Master's banks 4 to 7 are sideways RAM, and 9 to 15 its own ROMs; the Model B has sockets for 0 to 13
        // beside the DFS and BASIC. Higher banks are asked first, so a ROM added here is looked at before the others.
        let sockets: &[usize] = if master { &[8, 3, 2, 1, 0] } else { &[13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0] };
        let bank = sockets.iter().copied().find(|b| self.sys.banks[*b].is_none()).ok_or_else(|| crate::i18n::tr("Every sideways ROM socket is taken.").to_string())?;
        self.sys.banks[bank] = Some(rom);
        Ok(bank)
    }

    /// The title of the paged ROM in a sideways bank, from its header, if there's one there.
    pub fn bank_title(&self, bank: usize) -> Option<String> {
        let rom = self.sys.banks.get(bank)?.as_ref()?;
        let title = rom.get(9..rom.len().min(64))?;
        Some(title.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect())
    }

    /// Plugs in a 6502 second processor with its Tube ROM (2K, or a 4K file's last 2K). The Model A has no Tube.
    pub fn add_tube(&mut self, rom: &[u8]) -> Result<(), String> {
        if self.sys.model == Model::A {
            return Err(crate::i18n::tr("The Model A has no Tube for a second processor.").into());
        }
        if rom.len() < 0x800 {
            return Err(crate::i18n::tr("The Tube ROM is 2K.").into());
        }
        let mut second = SecondProcessor::new(rom);
        second.run_to(SecondProcessor::parasite_time(self.sys.clock));
        self.sys.tube = Some(Box::new(second));
        Ok(())
    }

    fn tape_status(&self) -> Option<String> {
        if self.sys.tape.is_none() && self.sys.recorder.running() {
            return Some(crate::i18n::tr("The cassette motor is on: anything saved now is recorded").into());
        }
        let tape = self.sys.tape.as_ref()?;
        let motor = self.sys.serial_ula & 0x80 != 0;
        Some(crate::i18n::tf!("Tape {}% through{}", (tape.progress() * 100.0) as u32, if motor { crate::i18n::tr(", playing") } else { "" }))
    }

    pub fn has_tube(&self) -> bool {
        self.sys.tube.is_some()
    }

    pub fn has_disc_drive(&self) -> bool {
        self.sys.disc.is_some()
    }

    pub fn insert_tape(&mut self, tape: Tape) {
        self.sys.tape = Some(tape);
    }

    /// Runs one instruction (or takes an interrupt), stopping first at a breakpoint if `breaks`.
    pub(crate) fn instruction(&mut self, breaks: bool) -> Result<(), String> {
        if breaks {
            let sys = &self.sys;
            if let Some(reason) = self.debug.should_stop(&self.cpu, &|a| sys.peek(a as u16)) {
                self.debug.stop(self.cpu.pc, reason);
                return Ok(());
            }
        }
        self.debug.stopped = None;
        // BASIC asks the MOS for a line through OSWORD 0: that's the prompt.
        if self.cpu.pc == 0xFFF1 && self.cpu.a == 0 && !self.at_prompt {
            self.at_prompt = true;
            self.boot_shift = false;
            self.at_the_prompt();
        }
        let pc = self.cpu.pc;
        if self.sys.check_nmi() {
            self.cpu.interrupt(&mut self.sys, true);
        } else if self.sys.irq() && !self.cpu.i {
            self.cpu.interrupt(&mut self.sys, false);
        } else {
            self.sys.vdu_code = (0xC000..0xE000).contains(&pc);
            self.cpu.step(&mut self.sys);
        }
        self.sys.tube_catch_up();
        // BASIC on the second processor asks for a line there, which is its prompt.
        if !self.at_prompt && self.sys.tube.as_ref().is_some_and(|t| t.at_prompt) {
            self.at_prompt = true;
            self.boot_shift = false;
            self.at_the_prompt();
        }
        if self.cpu.jammed {
            self.debug.stop(self.cpu.pc, None);
            return Err(crate::i18n::tf!("The 6502 has jammed: the instruction at &{:04X} stops the processor.", self.cpu.pc.wrapping_sub(1)));
        }
        // Watched writes are noted by the bus as they're made, and judged now the instruction is over.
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

    /// At BASIC's first prompt: what was asked for is done.
    fn at_the_prompt(&mut self) {
        match std::mem::replace(&mut self.load, Load::Nothing) {
            Load::Nothing => {}
            Load::Basic(program) => {
                // PAGE is BASIC's &18; the program goes there, and TOP, LOMEM and VARTOP after it, as LOAD leaves
                // them; then it's RUN.
                let page = u16::from(self.sys.peek(0x18)) << 8;
                for (i, byte) in program.iter().enumerate() {
                    self.sys.poke(page.wrapping_add(i as u16), *byte);
                }
                let top = page.wrapping_add(program.len() as u16);
                for at in [0x12u16, 0x00, 0x02] {
                    self.sys.poke(at, top as u8);
                    self.sys.poke(at + 1, (top >> 8) as u8);
                }
                self.type_text("RUN\r");
            }
            Load::Code { bytes, load, exec } => {
                for (i, byte) in bytes.iter().enumerate() {
                    self.sys.poke(load.wrapping_add(i as u16), *byte);
                }
                self.type_text(&format!("CALL &{exec:X}\r"));
            }
            Load::Type(text) => self.type_text(&text),
        }
    }

    /// The keys down now: the typist's, those held from the computer, SHIFT through a disc's boot.
    fn press_keys(&mut self) {
        let mut keys = self.sys.keys;
        keys.iter_mut().for_each(|k| *k = 0);
        let mut down: Vec<Key> = self.held.clone();
        if let Some(typed) = self.typist.frame() {
            down.extend(typed);
        }
        if self.shift || self.boot_shift {
            down.push(keyboard::SHIFT);
        }
        if self.ctrl {
            down.push(keyboard::CTRL);
        }
        for key in down {
            keys[usize::from(key.column())] |= 1 << key.row();
        }
        self.sys.keys = keys;
        self.sys.keyboard();
    }

    /// The joysticks' potentiometers moved a frame's way towards where the keys held push them, or back to the
    /// middle when none is: a stick goes from the middle to its end in a tenth of a second. The uPD7002's channel 0
    /// (ADVAL(1)) is the first stick's left and right, the highest reading at the left; channel 1 its up and down,
    /// highest at the top; channels 2 and 3 the second stick's.
    fn move_sticks(&mut self) {
        const MIDDLE: i32 = 0x7FF0;
        const STEP: i32 = MIDDLE / 5;
        for (stick, held) in self.sticks.iter().enumerate() {
            let [left, right, up, down] = *held;
            let aims = [(left, right), (up, down)];
            for (axis, (high, low)) in aims.into_iter().enumerate() {
                let target = match (high, low) {
                    (true, false) => 0xFFF0,
                    (false, true) => 0,
                    _ => MIDDLE,
                };
                let channel = &mut self.sys.adc.channels[stick * 2 + axis];
                // A pad's stick puts it where it is, at once: the highest reading at the left and the top.
                if let Some(at) = self.analogue[stick][axis] {
                    *channel = (MIDDLE as f32 - at.clamp(-1.0, 1.0) * MIDDLE as f32).round().clamp(0.0, 65520.0) as u16 & 0xFFF0;
                    continue;
                }
                let now = i32::from(*channel);
                let moved = if now < target { (now + STEP).min(target) } else { (now - STEP).max(target) };
                *channel = moved as u16;
            }
        }
    }

    /// Whether CAPS LOCK's light is on (the latch's bit 6, lit when clear).
    pub fn caps_lock(&self) -> bool {
        self.sys.latch & 0x40 == 0
    }

    /// The sound made so far, to the speaker, through a high-pass filter as a TV's would be.
    fn sound(&mut self) {
        self.sys.sound_to_now();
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

    /// The tape plays on while its motor runs (the serial ULA's bit 7, with its cassette chosen), for the time
    /// since it was last asked.
    fn tape(&mut self, seconds: f64) {
        let motor = self.sys.serial_ula & 0x80 != 0 && self.sys.serial_ula & 0x40 == 0;
        if !motor {
            return;
        }
        if let Some(tape) = &mut self.sys.tape {
            for heard in tape.play(seconds) {
                self.sys.acia.hear(heard);
            }
        }
    }

    pub fn memory_vec(&self) -> Vec<u8> {
        (0..=0xFFFFu16).map(|a| self.sys.peek(a)).collect()
    }

    /// Mode 7's screen as text.
    #[cfg(test)]
    pub fn screen_text(&self) -> Vec<String> {
        let sys = &self.sys;
        let shadow = sys.master() && sys.acccon & 0x01 != 0;
        sys.video.teletext_text(&|a| if shadow && a >= 0x3000 { sys.shadow[usize::from(a)] } else { sys.ram[usize::from(if sys.model == Model::A { a & 0x3FFF } else { a })] })
    }

    /// The Master's CMOS RAM, saved if it's changed.
    fn save_cmos(&mut self) {
        if let Some(rtc) = &mut self.sys.rtc {
            rtc.save();
        }
    }
}

impl Acorn for Bbc {
    fn name(&self) -> &'static str {
        self.sys.model.name()
    }

    fn catch_up(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.debug.paused {
            self.last = now;
            if let Some(speaker) = &self.speaker {
                speaker.clear();
            }
            return Ok(());
        }
        self.owed = (self.owed + now.duration_since(self.last).as_secs_f64() * 50.0).min(5.0);
        self.last = now;
        while self.owed >= 1.0 && !self.debug.paused {
            self.owed -= 1.0;
            self.frame()?;
        }
        Ok(())
    }

    fn frame(&mut self) -> Result<(), String> {
        self.press_keys();
        self.move_sticks();
        let end = (self.sys.clock / FRAME_CYCLES + 1) * FRAME_CYCLES;
        let mut tape_at = self.sys.clock;
        while self.sys.clock < end && !self.debug.paused {
            self.instruction(true)?;
            // The tape every half millisecond.
            if self.sys.clock - tape_at >= 1000 {
                self.tape((self.sys.clock - tape_at) as f64 / CLOCK);
                tape_at = self.sys.clock;
            }
        }
        self.tape((self.sys.clock - tape_at) as f64 / CLOCK);
        if self.sys.clock >= end {
            self.debug.frames += 1;
        }
        self.sound();
        self.save_cmos();
        Ok(())
    }

    fn picture(&self) -> (usize, usize, &[u8]) {
        let front = &self.sys.video.front;
        (front.width, front.height, &front.pixels)
    }

    fn aspect(&self) -> f32 {
        crate::bbc_video::ASPECT
    }

    fn pc_key(&mut self, key: eframe::egui::Key, pressed: bool) {
        // F12 (and Pause) is BREAK.
        if matches!(key, eframe::egui::Key::F12) {
            if pressed {
                self.break_key();
            }
            return;
        }
        let Some(bbc) = keyboard::for_pc_key(key) else {
            return;
        };
        self.held.retain(|k| *k != bbc);
        if pressed {
            self.held.push(bbc);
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
        // The joysticks are let go too, and spring back.
        self.sticks = [[false; 4]; 2];
        self.analogue = [[None; 2]; 2];
        self.sys.fire = 0;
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
            if let Some(keys) = keyboard::keys_for(c, caps) {
                self.typist.push(keys);
            }
        }
    }

    fn typing(&self) -> bool {
        self.typist.busy() || !matches!(self.load, Load::Nothing)
    }

    fn break_key(&mut self) {
        // BREAK resets the 6502 only (and the user VIA): memory and the system VIA are kept, so the MOS knows
        // it isn't a power-on.
        self.typist.clear();
        self.sys.user_via = Via::default();
        self.cpu.reset(&mut self.sys);
        // The same line resets the second processor and the Tube; its RAM is kept as the host's is.
        let now = SecondProcessor::parasite_time(self.sys.clock);
        if let Some(tube) = &mut self.sys.tube {
            tube.reset();
            tube.at_prompt = false;
            tube.run_to(now);
        }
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
        self.memory_vec()
    }

    fn poke(&mut self, address: u16, bytes: &[u8]) {
        for (i, byte) in bytes.iter().enumerate() {
            let at = address.wrapping_add(i as u16);
            if at < 0x8000 {
                self.sys.poke(at, *byte);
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
        let tape = self.tape_status();
        match (self.sys.tube.as_ref(), tape) {
            (Some(_), Some(tape)) => Some(format!("{} {tape}", crate::i18n::tr("6502 second processor on."))),
            (Some(_), None) => Some(crate::i18n::tr("6502 second processor on.").into()),
            (None, tape) => tape,
        }
    }

    fn second_cpu(&self) -> Option<&Cpu> {
        self.sys.tube.as_ref().map(|t| &t.cpu)
    }

    fn second_memory(&self) -> Option<Vec<u8>> {
        self.sys.tube.as_ref().map(|t| t.memory())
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
        use crate::media::write::uef::Target;
        if !self.sys.recorder.written() {
            return None;
        }
        let target = match self.sys.model {
            Model::A => Target::BbcA,
            Model::B => Target::BbcB,
            Model::Master => Target::Master,
        };
        Some(WrittenTape { uef: crate::media::write::uef::write(&self.sys.recorder.pieces(self.sys.seconds()), target), files: Vec::new() })
    }

    fn disc_changed(&self) -> bool {
        self.sys.disc.as_ref().and_then(|d| d.image()).is_some_and(|image| image.changed)
    }

    fn disc_bytes(&self) -> Option<Vec<u8>> {
        self.sys.disc.as_ref().and_then(|d| d.image()).map(|image| image.bytes.clone())
    }

    fn disc_saved(&mut self) {
        if let Some(image) = self.sys.disc.as_mut().and_then(|d| d.image_mut()) {
            image.changed = false;
        }
    }

    fn joystick(&mut self, control: &str, pressed: bool) {
        let (stick, what) = match control.strip_suffix('2') {
            Some(what) => (1, what),
            None => (0, control),
        };
        let direction = match what {
            "left" => 0,
            "right" => 1,
            "up" => 2,
            "down" => 3,
            "fire" => {
                let bit = 1u8 << stick;
                self.sys.fire = if pressed { self.sys.fire | bit } else { self.sys.fire & !bit };
                return;
            }
            _ => return,
        };
        self.sticks[stick][direction] = pressed;
    }

    fn analogue(&mut self, stick: usize, axis: usize, at: Option<f32>) {
        if let Some(held) = self.analogue.get_mut(stick).and_then(|s| s.get_mut(axis)) {
            *held = at;
        }
    }
}

#[cfg(test)]
#[path = "bbc_machine/tests.rs"]
pub mod tests;
#[cfg(test)]
#[path = "bbc_machine/tube_tests.rs"]
mod tube_tests;
