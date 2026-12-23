//! Creative's Sound Blaster 1.x, 2.0, Pro and Pro 2: the DSP (digitised sound by DMA, direct output, ADPCM, the
//! high-speed modes, silence, the speaker switch and the IRQ), the FM chips (one OPL2 on the 1.x and 2.0, two on the
//! Pro, one OPL3 on the Pro 2) and the Pro's mixer. Written for Limoniter from Creative's "Sound Blaster Series
//! Hardware Programming Guide" (the ports, the DSP's commands and their bytes, the version numbers, the reset and its
//! AAh, the time constant, the mixer's registers). The ADPCM decoding tables and the order of the codes in each byte
//! come from MAME's `bus/isa/sblaster.cpp` (BSD-3-Clause, R. Belmont and Miodrag Milanovic); no other emulator's code.
//!
//! Ports from the base (220h or 240h): +0 to +3 the Pro's FM (left chip at +0, right at +2; the Pro 2's OPL3 there),
//! +4 and +5 the Pro's mixer, +6 the DSP's reset, +8 and +9 the FM chips together, +Ah the DSP's data to read, +Ch
//! its commands (and, read, whether it's busy), +Eh whether it has data to read (reading it also answers the IRQ).
//! The FM is also at 388h and 389h (to 38Bh on the Pro 2), where an AdLib would be.
//!
//! The DMA side: the DSP asks for a byte on its DMA channel (`dreq`) when it needs one, a sample at a time, and the
//! machine's 8237 gives it (`dma_write`, or `dma_read` when recording). It counts the bytes of its block itself and
//! raises its IRQ when the block's last byte has come; auto-initialise starts the next block at once.
//!
//! Choices where the guide is silent: the DSP answers a reset with AAh 20 microseconds after the reset bit goes
//! back to 0, and reads as busy for 2 microseconds after each write. The Pro's mixer levels are heard relative to
//! its reset setting (99h), so a Pro sounds as loud as a 2.0 until a program turns it up or down, in 4 dB steps.
//! Nothing comes in at the microphone or line: recording gives silence (80h).

use super::card::{Card, Slot};
use super::opl::{OSC_HZ, Opl, Revision};
use super::sound_out::SoundOut;
use std::any::Any;
use std::collections::VecDeque;
use std::ops::RangeInclusive;

/// Which card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Sound Blaster 1.0 and 1.5: DSP 1.05, one OPL2.
    Sb1,
    /// Sound Blaster 2.0: DSP 2.01, auto-initialise and high-speed DMA.
    Sb2,
    /// Sound Blaster Pro: DSP 3.00, two OPL2s (left and right), stereo, the mixer.
    Pro,
    /// Sound Blaster Pro 2: DSP 3.02, an OPL3.
    Pro2,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Model::Sb1 => "Sound Blaster 1.5",
            Model::Sb2 => "Sound Blaster 2.0",
            Model::Pro => "Sound Blaster Pro",
            Model::Pro2 => "Sound Blaster Pro 2",
        }
    }

    /// The DSP's version, as command E1h gives it.
    pub fn version(self) -> (u8, u8) {
        match self {
            Model::Sb1 => (1, 5),
            Model::Sb2 => (2, 1),
            Model::Pro => (3, 0),
            Model::Pro2 => (3, 2),
        }
    }

    /// The "T" of the BLASTER setting.
    pub fn blaster_type(self) -> u8 {
        match self {
            Model::Sb1 => 1,
            Model::Sb2 => 3,
            Model::Pro => 2,
            Model::Pro2 => 4,
        }
    }

    fn pro(self) -> bool {
        matches!(self, Model::Pro | Model::Pro2)
    }

    fn version_at_least(self, major: u8) -> bool {
        self.version().0 >= major
    }
}

/// Where the card is set by its jumpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub model: Model,
    /// 220h or 240h.
    pub base: u16,
    /// 2, 3, 5 or 7 (5 and 7 on most cards).
    pub irq: u8,
    /// 0, 1 or 3 (1 on almost every card).
    pub dma: u8,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { model: Model::Sb2, base: 0x220, irq: 7, dma: 1 }
    }
}

impl Settings {
    /// The BLASTER environment setting programs read to find the card: "A220 I7 D1 T3".
    pub fn blaster(&self) -> String {
        format!("A{:X} I{} D{} T{}", self.base, self.irq, self.dma, self.model.blaster_type())
    }
}

/// What the DSP plays or records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Pcm8,
    /// Creative's ADPCM with codes of 2, 3 (the "2.6-bit", three to a byte) and 4 bits.
    Adpcm2,
    Adpcm3,
    Adpcm4,
}

impl Format {
    fn codes_per_byte(self) -> u8 {
        match self {
            Format::Pcm8 => 1,
            Format::Adpcm2 => 4,
            Format::Adpcm3 => 3,
            Format::Adpcm4 => 2,
        }
    }
}

/// A DMA transfer in progress.
#[derive(Clone, Copy, Debug)]
struct Transfer {
    format: Format,
    input: bool,
    auto_init: bool,
    high_speed: bool,
    /// Bytes left in this block.
    left: u32,
    /// The first byte is a reference sample, not codes.
    reference: bool,
    /// The block's bytes have all come and no more are to be asked for: what's left of the last byte plays out.
    finished: bool,
}

/// The DSP's commands and how many bytes follow each.
fn parameters(command: u8) -> usize {
    match command {
        0x10 | 0x38 | 0x40 | 0xE0 | 0xE4 => 1,
        0x14 | 0x16 | 0x17 | 0x24 | 0x48 | 0x74..=0x77 | 0x80 => 2,
        _ => 0,
    }
}

/// How long the DSP takes to answer a reset with AAh, and how long it's busy after a write, in crystal ticks.
const RESET_TICKS: u64 = (20e-6 * OSC_HZ) as u64;
const BUSY_TICKS: u64 = (2e-6 * OSC_HZ) as u64;

/// How loud the DAC is at full scale, and the FM.
const DAC_GAIN: f64 = 0.6;
const FM_GAIN: f64 = 1.0;

// The ADPCM tables (from MAME's sblaster.cpp): each code with the step so far picks how far to move and the next
// step.
const ADPCM2_TABLE: [u8; 12] = [0, 1, 1, 3, 2, 6, 4, 12, 8, 24, 16, 48];
const STEP2_TABLE: [u8; 12] = [0, 2, 0, 4, 2, 6, 4, 8, 6, 10, 8, 10];
const ADPCM3_TABLE: [u8; 20] = [0, 1, 2, 3, 1, 3, 5, 7, 2, 6, 10, 14, 4, 12, 20, 28, 8, 24, 40, 56];
const STEP3_TABLE: [u8; 20] = [0, 0, 0, 4, 0, 4, 4, 8, 4, 8, 8, 12, 8, 12, 12, 16, 12, 16, 16, 16];
const ADPCM4_TABLE: [u8; 32] = [0, 1, 2, 3, 4, 5, 6, 7, 1, 3, 5, 7, 9, 11, 13, 15, 2, 6, 10, 14, 18, 22, 26, 30, 4, 12, 20, 28, 36, 44, 52, 60];
const STEP4_TABLE: [u8; 32] = [0, 0, 0, 0, 0, 8, 8, 8, 0, 8, 8, 8, 8, 16, 16, 16, 8, 16, 16, 16, 16, 24, 24, 24, 16, 24, 24, 24, 24, 24, 24, 24];

/// The FM chips on the card.
enum Fm {
    /// One OPL2, heard in both speakers.
    Mono(Opl),
    /// The Pro's two OPL2s, the first on the left.
    Dual(Opl, Opl),
    /// The Pro 2's OPL3.
    Stereo(Opl),
}

pub struct Blaster {
    pub settings: Settings,
    fm: Fm,
    out: SoundOut,
    /// Crystal ticks so far.
    now: u64,
    /// Samples the FM made in the last run, with their tick (reused).
    fm_samples: Vec<(u64, f32, f32)>,
    fm_level: [f64; 2],

    // The DSP.
    reset_high: bool,
    /// When the AAh after a reset is due.
    reset_answer: Option<u64>,
    busy_until: u64,
    command: Option<u8>,
    params: Vec<u8>,
    /// Bytes for the program to read at +Ah.
    to_read: VecDeque<u8>,
    last_read: u8,
    test_register: u8,
    time_constant: u8,
    block_size: u16,
    speaker: bool,
    irq_pending: bool,
    transfer: Option<Transfer>,
    paused: bool,
    exit_auto: bool,
    /// Silence being played (command 80h): samples left.
    silence: Option<u32>,
    /// When the DSP's next sample is due, in crystal ticks.
    next_sample: Option<f64>,
    /// The DSP is asking for a DMA byte.
    want: bool,
    /// The byte whose ADPCM codes are being played, and how many are left in it.
    held: u8,
    codes_left: u8,
    adpcm_ref: i32,
    adpcm_step: u8,
    /// The DAC's levels (80h is silence), left and right.
    dac: [u8; 2],
    /// In stereo, the next byte is the right's.
    right_next: bool,
    /// MIDI bytes the DSP was given (command 38h), for the machine to send on.
    pub midi_out: Vec<u8>,

    // The Pro's mixer.
    mixer_index: u8,
    mixer: [u8; 256],
    slot: Slot,
}

impl Blaster {
    pub fn new(settings: Settings, rate: u32) -> Blaster {
        let fm = match settings.model {
            Model::Sb1 | Model::Sb2 => Fm::Mono(Opl::new(Revision::Opl2)),
            Model::Pro => Fm::Dual(Opl::new(Revision::Opl2), Opl::new(Revision::Opl2)),
            Model::Pro2 => Fm::Stereo(Opl::new(Revision::Opl3)),
        };
        let mut card = Blaster {
            settings,
            fm,
            out: SoundOut::new(rate),
            now: 0,
            fm_samples: Vec::new(),
            fm_level: [0.0; 2],
            reset_high: false,
            reset_answer: None,
            busy_until: 0,
            command: None,
            params: Vec::new(),
            to_read: VecDeque::new(),
            last_read: 0xAA,
            test_register: 0,
            time_constant: 0,
            block_size: 0x7FF,
            speaker: false,
            irq_pending: false,
            transfer: None,
            paused: false,
            exit_auto: false,
            silence: None,
            next_sample: None,
            want: false,
            held: 0,
            codes_left: 0,
            adpcm_ref: 0x80,
            adpcm_step: 0,
            dac: [0x80; 2],
            right_next: false,
            midi_out: Vec::new(),
            mixer_index: 0,
            mixer: [0; 256],
            slot: Slot::default(),
        };
        card.reset_mixer();
        card
    }

    /// The I/O ports the card answers.
    pub fn port_ranges(&self) -> Vec<RangeInclusive<u16>> {
        let base = self.settings.base;
        let fm_top = if self.settings.model == Model::Pro2 { 0x38B } else { 0x389 };
        vec![base..=base + 0x0F, 0x388..=fm_top]
    }

    /// The DSP's IRQ line.
    pub fn irq_up(&self) -> bool {
        self.irq_pending
    }

    /// Whether the DSP is asking for a DMA byte on its channel.
    pub fn dreq_up(&self) -> bool {
        self.want
    }

    /// The card's reset line: the DSP stopped and the FM chips cleared.
    pub fn reset_card(&mut self) {
        self.dsp_reset();
        self.to_read.clear();
        self.reset_answer = None;
        match &mut self.fm {
            Fm::Mono(a) | Fm::Stereo(a) => a.reset(),
            Fm::Dual(a, b) => {
                a.reset();
                b.reset();
            }
        }
        self.reset_mixer();
    }

    fn reset_mixer(&mut self) {
        self.mixer = [0; 256];
        for (index, value) in [(0x04, 0x99), (0x22, 0x99), (0x26, 0x99), (0x28, 0x11), (0x2E, 0x11), (0x0A, 0x00), (0x0C, 0x00), (0x0E, 0x00)] {
            self.mixer[index] = value;
        }
    }

    /// A level of the mixer's (a nibble's bits 3 to 1) as gain, 1 at the reset setting, in 4 dB steps.
    fn mixer_gain(&self, register: usize, right: bool) -> f64 {
        if !self.settings.model.pro() {
            return 1.0;
        }
        let nibble = if right { self.mixer[register] & 0x0F } else { self.mixer[register] >> 4 };
        let level = f64::from((nibble >> 1) & 7);
        10f64.powf((level - 4.0) * 4.0 / 20.0)
    }

    fn stereo(&self) -> bool {
        self.settings.model.pro() && self.mixer[0x0E] & 0x02 != 0
    }

    /// The level to send out now: the FM and the DAC through the mixer.
    fn update_level(&mut self) {
        let mut level = [0.0; 2];
        for (side, slot) in level.iter_mut().enumerate() {
            let right = side == 1;
            let master = self.mixer_gain(0x22, right);
            let dac = if self.speaker { (f64::from(self.dac[side]) - 128.0) / 128.0 } else { 0.0 };
            *slot = master * (self.fm_level[side] * FM_GAIN * self.mixer_gain(0x26, right) + dac * DAC_GAIN * self.mixer_gain(0x04, right));
        }
        self.out.set(level[0], level[1]);
    }

    fn sample_period(&self) -> f64 {
        let rate = 1_000_000.0 / (256.0 - f64::from(self.time_constant));
        OSC_HZ / rate
    }

    /// Brings the card up to a crystal tick: the FM's samples, and the DSP's.
    pub fn run_to_tick(&mut self, at: u64) {
        while self.now < at {
            let mut next = at;
            if let Some(due) = self.next_sample {
                next = next.min((due.ceil() as u64).max(self.now + 1));
            }
            if let Some(due) = self.reset_answer {
                next = next.min(due.max(self.now + 1));
            }
            self.run_fm(next - self.now);
            self.now = next;
            if self.reset_answer.is_some_and(|due| due <= self.now) {
                self.reset_answer = None;
                self.to_read.clear();
                self.to_read.push_back(0xAA);
            }
            if self.next_sample.is_some_and(|due| due <= self.now as f64) {
                self.dsp_tick();
            }
        }
    }

    fn run_fm(&mut self, ticks: u64) {
        let mut samples = std::mem::take(&mut self.fm_samples);
        samples.clear();
        match &mut self.fm {
            Fm::Mono(chip) | Fm::Stereo(chip) => chip.run(ticks, |t, l, r| samples.push((t, l, r))),
            Fm::Dual(left, right) => {
                left.run(ticks, |t, l, _| samples.push((t, l, 0.0)));
                let mut n = 0;
                right.run(ticks, |_, r, _| {
                    // Both chips started together, so their samples fall at the same ticks.
                    if let Some(s) = samples.get_mut(n) {
                        s.2 = r;
                    }
                    n += 1;
                });
            }
        }
        let mut last = 0;
        for &(t, l, r) in &samples {
            self.out.advance(t - last);
            last = t;
            self.fm_level = [f64::from(l), f64::from(r)];
            self.update_level();
        }
        self.out.advance(ticks - last);
        self.fm_samples = samples;
    }

    pub fn take(&mut self) -> Vec<[f32; 2]> {
        self.out.take()
    }

    /// A read from one of its ports.
    pub fn read(&mut self, port: u16, at: u64) -> u8 {
        self.run_to_tick(at);
        let base = self.settings.base;
        if (0x388..=0x38B).contains(&port) {
            return self.fm_read(port - 0x388, false);
        }
        match port.wrapping_sub(base) {
            0..=3 => {
                if self.settings.model.pro() {
                    self.fm_read(port - base, true)
                } else {
                    0xFF
                }
            }
            4 => {
                if self.settings.model.pro() {
                    self.mixer_index
                } else {
                    0xFF
                }
            }
            5 => {
                if self.settings.model.pro() {
                    self.mixer[usize::from(self.mixer_index)]
                } else {
                    0xFF
                }
            }
            8 | 9 => self.fm_read(port - base - 8, false),
            0x0A => {
                if let Some(byte) = self.to_read.pop_front() {
                    self.last_read = byte;
                }
                self.last_read
            }
            0x0C => {
                if self.now < self.busy_until || self.reset_high { 0xFF } else { 0x7F }
            }
            0x0E => {
                self.irq_pending = false;
                if self.to_read.is_empty() { 0x7F } else { 0xFF }
            }
            _ => 0xFF,
        }
    }

    /// A write to one of its ports.
    pub fn write(&mut self, port: u16, value: u8, at: u64) {
        self.run_to_tick(at);
        let base = self.settings.base;
        if (0x388..=0x38B).contains(&port) {
            self.fm_write(port - 0x388, value, false);
            return;
        }
        match port.wrapping_sub(base) {
            0..=3 if self.settings.model.pro() => self.fm_write(port - base, value, true),
            4 if self.settings.model.pro() => self.mixer_index = value,
            5 if self.settings.model.pro() => self.mixer_write(value),
            6 => {
                if value & 1 != 0 {
                    self.reset_high = true;
                    self.dsp_reset();
                } else if self.reset_high {
                    self.reset_high = false;
                    self.reset_answer = Some(self.now + RESET_TICKS);
                }
            }
            8 | 9 => self.fm_write(port - base - 8, value, false),
            0x0C => {
                self.busy_until = self.now + BUSY_TICKS;
                self.dsp_write(value);
            }
            _ => {}
        }
    }

    /// The FM's status. `pro_side`: from the Pro's own ports (+0 the left chip, +2 the right).
    fn fm_read(&self, offset: u16, pro_side: bool) -> u8 {
        match &self.fm {
            Fm::Mono(chip) => chip.read(offset & 1),
            Fm::Stereo(chip) => chip.read(offset & 3),
            Fm::Dual(left, right) => {
                if pro_side && offset & 2 != 0 {
                    right.read(offset & 1)
                } else {
                    left.read(offset & 1)
                }
            }
        }
    }

    fn fm_write(&mut self, offset: u16, value: u8, pro_side: bool) {
        match &mut self.fm {
            Fm::Mono(chip) => chip.write(offset & 1, value),
            Fm::Stereo(chip) => chip.write(offset & 3, value),
            Fm::Dual(left, right) => {
                if pro_side {
                    if offset & 2 == 0 { left.write(offset & 1, value) } else { right.write(offset & 1, value) }
                } else {
                    left.write(offset & 1, value);
                    right.write(offset & 1, value);
                }
            }
        }
    }

    fn mixer_write(&mut self, value: u8) {
        let index = usize::from(self.mixer_index);
        if index == 0 {
            self.reset_mixer();
        } else {
            self.mixer[index] = value;
        }
        self.update_level();
    }

    /// Everything the DSP was doing stops (the reset bit going to 1).
    fn dsp_reset(&mut self) {
        self.command = None;
        self.params.clear();
        self.transfer = None;
        self.silence = None;
        self.next_sample = None;
        self.paused = false;
        self.exit_auto = false;
        self.want = false;
        self.irq_pending = false;
        self.codes_left = 0;
        self.speaker = false;
        self.dac = [0x80; 2];
        self.right_next = false;
        self.update_level();
    }

    fn dsp_write(&mut self, value: u8) {
        // While a high-speed transfer runs, the DSP takes no commands: only a reset ends it.
        if self.transfer.is_some_and(|t| t.high_speed && !t.finished) {
            return;
        }
        let Some(command) = self.command else {
            if parameters(value) == 0 {
                self.run_command(value);
            } else {
                self.command = Some(value);
                self.params.clear();
            }
            return;
        };
        self.params.push(value);
        if self.params.len() >= parameters(command) {
            self.command = None;
            self.run_command(command);
        }
    }

    fn length(&self) -> u32 {
        u32::from(self.params[0]) | (u32::from(self.params[1]) << 8)
    }

    fn answer(&mut self, byte: u8) {
        self.to_read.push_back(byte);
    }

    fn run_command(&mut self, command: u8) {
        let model = self.settings.model;
        let two = model.version_at_least(2);
        match command {
            // Direct output: the byte goes to the DAC now.
            0x10 => {
                self.dac = [self.params[0]; 2];
                self.update_level();
            }
            0x14 => self.start(Format::Pcm8, false, false, false, self.length()),
            0x16 => self.start(Format::Adpcm2, false, false, false, self.length()),
            0x17 => self.start(Format::Adpcm2, true, false, false, self.length()),
            0x74 => self.start(Format::Adpcm4, false, false, false, self.length()),
            0x75 => self.start(Format::Adpcm4, true, false, false, self.length()),
            0x76 => self.start(Format::Adpcm3, false, false, false, self.length()),
            0x77 => self.start(Format::Adpcm3, true, false, false, self.length()),
            0x1C if two => self.start(Format::Pcm8, false, true, false, u32::from(self.block_size)),
            0x1F if two => self.start(Format::Adpcm2, true, true, false, u32::from(self.block_size)),
            0x7D if two => self.start(Format::Adpcm4, true, true, false, u32::from(self.block_size)),
            0x7F if two => self.start(Format::Adpcm3, true, true, false, u32::from(self.block_size)),
            0x90 if two => self.start(Format::Pcm8, false, true, true, u32::from(self.block_size)),
            0x91 if two => self.start(Format::Pcm8, false, false, true, u32::from(self.block_size)),
            // Recording: by DMA, single and auto-initialise, normal and high-speed.
            0x24 => self.start_input(false, false, self.length()),
            0x2C if two => self.start_input(true, false, u32::from(self.block_size)),
            0x98 if two => self.start_input(true, true, u32::from(self.block_size)),
            0x99 if two => self.start_input(false, true, u32::from(self.block_size)),
            // Direct input: nothing's plugged in.
            0x20 => self.answer(0x80),
            // MIDI out, one byte (the DSP's UART; reading MIDI isn't wired).
            0x38 => self.midi_out.push(self.params[0]),
            0x40 => self.time_constant = self.params[0],
            0x48 if two => self.block_size = self.length() as u16,
            0x80 => {
                self.silence = Some(self.length() + 1);
                self.transfer = None;
                self.want = false;
                self.next_sample = Some(self.now as f64 + self.sample_period());
            }
            0xD0 => {
                self.paused = true;
                self.want = false;
            }
            0xD4 => {
                if self.paused {
                    self.paused = false;
                    if self.transfer.is_some() && self.next_sample.is_none() {
                        self.next_sample = Some(self.now as f64 + self.sample_period());
                    }
                }
            }
            0xD1 => {
                self.speaker = true;
                self.update_level();
            }
            0xD3 => {
                self.speaker = false;
                self.update_level();
            }
            0xD8 if two => {
                let on = if self.speaker { 0xFF } else { 0x00 };
                self.answer(on);
            }
            0xDA if two => self.exit_auto = true,
            0xE0 => {
                let inverted = !self.params[0];
                self.answer(inverted);
            }
            0xE1 => {
                let (major, minor) = model.version();
                self.answer(major);
                self.answer(minor);
            }
            0xE4 => self.test_register = self.params[0],
            0xE8 => {
                let test = self.test_register;
                self.answer(test);
            }
            0xF2 => self.irq_pending = true,
            _ => {}
        }
    }

    fn start(&mut self, format: Format, reference: bool, auto_init: bool, high_speed: bool, length: u32) {
        self.transfer = Some(Transfer { format, input: false, auto_init, high_speed, left: length + 1, reference, finished: false });
        self.silence = None;
        self.paused = false;
        self.exit_auto = false;
        self.codes_left = 0;
        self.right_next = false;
        if reference {
            self.adpcm_step = 0;
        }
        self.next_sample = Some(self.now as f64 + self.sample_period());
    }

    fn start_input(&mut self, auto_init: bool, high_speed: bool, length: u32) {
        self.start(Format::Pcm8, false, auto_init, high_speed, length);
        if let Some(t) = &mut self.transfer {
            t.input = true;
        }
    }

    /// The DSP's sample clock.
    fn dsp_tick(&mut self) {
        let period = self.sample_period();
        let due = self.next_sample.unwrap_or(self.now as f64);
        self.next_sample = Some(due + period);
        if let Some(left) = self.silence {
            if left <= 1 {
                self.silence = None;
                self.next_sample = None;
                self.irq_pending = true;
            } else {
                self.silence = Some(left - 1);
            }
            return;
        }
        let Some(transfer) = self.transfer else {
            self.next_sample = None;
            return;
        };
        if self.paused {
            self.next_sample = None;
            return;
        }
        if self.codes_left > 0 {
            self.play_code(transfer.format);
            return;
        }
        if transfer.finished {
            self.transfer = None;
            self.next_sample = None;
            return;
        }
        // A byte is wanted for this sample; it plays when the DMA brings it.
        self.want = true;
    }

    /// A DMA cycle bringing the DSP its byte.
    pub fn dma_byte_in(&mut self, value: u8) {
        if !self.want {
            return;
        }
        self.want = false;
        let Some(mut transfer) = self.transfer else { return };
        if transfer.input {
            return;
        }
        if transfer.reference {
            transfer.reference = false;
            self.adpcm_ref = i32::from(value);
            self.dac = [value; 2];
            self.update_level();
        } else if transfer.format == Format::Pcm8 {
            if self.stereo() {
                let side = usize::from(self.right_next);
                self.dac[side] = value;
                self.right_next = !self.right_next;
            } else {
                self.dac = [value; 2];
            }
            self.update_level();
        } else {
            self.held = value;
            self.codes_left = transfer.format.codes_per_byte();
            self.play_code(transfer.format);
        }
        self.transfer = Some(transfer);
        self.byte_counted();
    }

    /// A DMA cycle taking a recorded byte from the DSP.
    pub fn dma_byte_out(&mut self) -> u8 {
        if self.want && self.transfer.is_some_and(|t| t.input) {
            self.want = false;
            self.byte_counted();
        }
        0x80
    }

    /// A byte of the block has moved: at the block's end the IRQ, and the next block or the end.
    fn byte_counted(&mut self) {
        let Some(mut transfer) = self.transfer else { return };
        transfer.left = transfer.left.saturating_sub(1);
        if transfer.left == 0 {
            self.irq_pending = true;
            if transfer.auto_init && !self.exit_auto {
                transfer.left = u32::from(self.block_size) + 1;
            } else {
                transfer.finished = true;
                self.exit_auto = false;
            }
        }
        if transfer.finished && self.codes_left == 0 {
            self.transfer = None;
            self.next_sample = None;
        } else {
            self.transfer = Some(transfer);
        }
    }

    fn play_code(&mut self, format: Format) {
        let byte = self.held;
        let n = format.codes_per_byte() - self.codes_left;
        let (code, bits) = match format {
            Format::Adpcm2 => ((byte >> (6 - 2 * n)) & 3, 2),
            Format::Adpcm3 => (
                match n {
                    0 => byte >> 5,
                    1 => (byte >> 2) & 7,
                    // The last code has only two bits, made into three with the low one of the three left at 0.
                    _ => ((byte & 2) << 1) | (byte & 1),
                },
                3,
            ),
            _ => ((byte >> (4 - 4 * n)) & 15, 4),
        };
        self.codes_left -= 1;
        self.decode(code, bits);
        if self.codes_left == 0 && self.transfer.is_some_and(|t| t.finished) {
            self.transfer = None;
            self.next_sample = None;
        }
    }

    fn decode(&mut self, code: u8, bits: u8) {
        let step = self.adpcm_step;
        let (magnitude, sign, next) = match bits {
            2 => {
                let index = usize::from((code & 1) | step);
                (ADPCM2_TABLE[index], code & 2 != 0, STEP2_TABLE[index])
            }
            3 => {
                let index = usize::from((code & 3) | step);
                (ADPCM3_TABLE[index], code & 4 != 0, STEP3_TABLE[index])
            }
            _ => {
                let index = usize::from((code & 7) | step);
                (ADPCM4_TABLE[index], code & 8 != 0, STEP4_TABLE[index])
            }
        };
        let delta = i32::from(magnitude);
        self.adpcm_ref = (self.adpcm_ref + if sign { -delta } else { delta }).clamp(0, 255);
        self.adpcm_step = next;
        self.dac = [self.adpcm_ref as u8; 2];
        self.update_level();
    }

    /// For the debugger's panel.
    pub fn lines(&self) -> Vec<String> {
        use crate::i18n::{tf, tr};
        let rate = 1_000_000 / (256 - u32::from(self.time_constant));
        let doing = match (&self.transfer, self.silence) {
            (Some(t), _) => {
                let kind = match (t.format, t.input) {
                    (_, true) => tr("recording"),
                    (Format::Pcm8, _) => tr("8-bit"),
                    (Format::Adpcm2, _) => tr("2-bit ADPCM"),
                    (Format::Adpcm3, _) => tr("2.6-bit ADPCM"),
                    (Format::Adpcm4, _) => tr("4-bit ADPCM"),
                };
                let how = match (t.auto_init, t.high_speed) {
                    (true, true) => tr("auto-initialise, high-speed"),
                    (true, false) => tr("auto-initialise"),
                    (false, true) => tr("single-cycle, high-speed"),
                    (false, false) => tr("single-cycle"),
                };
                let left = t.left;
                tf!("{kind} ({how}), {left} bytes left")
            }
            (None, Some(left)) => tf!("silence, {left} samples left"),
            _ => tr("idle").to_string(),
        };
        let (name, base, irq, dma) = (self.settings.model.name(), self.settings.base, self.settings.irq, self.settings.dma);
        let (major, minor) = self.settings.model.version();
        let speaker = if self.speaker { tr("on") } else { tr("off") };
        vec![tf!("{name} at {base:X}h, IRQ {irq}, DMA {dma}"), tf!("DSP {major}.{minor:02}: {doing}, {rate} Hz, speaker {speaker}")]
    }
}

impl Card for Blaster {
    fn name(&self) -> String {
        self.settings.model.name().to_string()
    }

    fn plug(&mut self, slot: Slot) {
        if slot.sample_rate != self.out.rate() {
            self.out = SoundOut::new(slot.sample_rate);
        }
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        self.port_ranges()
    }

    fn io_read(&mut self, port: u16, clock: u64) -> (u8, u32) {
        (self.read(port, self.slot.dot(clock)), 0)
    }

    fn io_write(&mut self, port: u16, value: u8, clock: u64) -> u32 {
        self.write(port, value, self.slot.dot(clock));
        0
    }

    fn run_to(&mut self, clock: u64) {
        self.run_to_tick(self.slot.dot(clock));
    }

    fn irq(&self) -> u8 {
        if self.irq_pending { 1 << (self.settings.irq & 7) } else { 0 }
    }

    fn dreq(&self) -> u8 {
        if self.want { 1 << (self.settings.dma & 3) } else { 0 }
    }

    fn dma_write(&mut self, channel: usize, value: u8) {
        if channel == usize::from(self.settings.dma) {
            self.dma_byte_in(value);
        }
    }

    fn dma_read(&mut self, channel: usize) -> u8 {
        if channel == usize::from(self.settings.dma) { self.dma_byte_out() } else { 0xFF }
    }

    fn take_sound(&mut self) -> Vec<[f32; 2]> {
        self.take()
    }

    fn reset(&mut self) {
        self.reset_card();
    }

    fn describe(&self) -> Vec<String> {
        self.lines()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests;
