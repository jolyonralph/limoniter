//! The NES's 2A03 audio processing unit: two pulse channels with sweeps, the triangle, noise (both LFSR modes), the
//! DMC (delta-modulation sample player reading memory the caller gives), the frame counter (4- and 5-step) and the
//! non-linear mixer; NTSC and PAL.
//!
//! Written from the public NESdev wiki documentation (APU, APU Pulse, APU Triangle, APU Noise, APU DMC, APU Frame
//! Counter, APU Length Counter, APU Envelope, APU Sweep, APU Mixer); no emulator code was consulted or copied.
//!
//! Registers are numbered $4000-$4017 (or 0x00-0x17). The chip runs at the CPU clock one cycle at a time and the
//! output of each output sample is the average of the cycles it covers (a box filter over about 40 chip cycles per
//! sample), followed by the NES's own high-pass (about 20 Hz).

use super::SoundChip;

/// NTSC CPU clock (Hz).
pub const NTSC_CLOCK: f64 = 1_789_773.0;
/// PAL CPU clock (Hz).
pub const PAL_CLOCK: f64 = 1_662_607.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Ntsc,
    Pal,
}

const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16,
    28, 32, 30,
];
const DUTY: [[u8; 8]; 4] = [
    [0, 1, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 0, 0, 0],
    [1, 0, 0, 1, 1, 1, 1, 1],
];
const NOISE_NTSC: [u16; 16] = [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068];
const NOISE_PAL: [u16; 16] = [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778];
const DMC_NTSC: [u16; 16] = [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54];
const DMC_PAL: [u16; 16] = [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50];
/// Frame counter event times in CPU cycles: the four 4-step events (the last also ends the frame) and the 5-step
/// sequence's fifth.
const FRAME_NTSC: [u32; 5] = [7457, 14913, 22371, 29829, 37281];
const FRAME_PAL: [u32; 5] = [8313, 16627, 24939, 33253, 41565];

#[derive(Default, Clone)]
struct Envelope {
    start: bool,
    looping: bool,
    constant: bool,
    period: u8,
    divider: u8,
    decay: u8,
}

impl Envelope {
    fn clock(&mut self) {
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = self.period;
        } else if self.divider == 0 {
            self.divider = self.period;
            if self.decay > 0 {
                self.decay -= 1;
            } else if self.looping {
                self.decay = 15;
            }
        } else {
            self.divider -= 1;
        }
    }
    fn volume(&self) -> u8 {
        if self.constant { self.period } else { self.decay }
    }
}

#[derive(Clone)]
struct Pulse {
    /// Pulse 1's sweep negates in ones' complement, pulse 2's in two's complement.
    ones_complement: bool,
    enabled: bool,
    env: Envelope,
    duty: u8,
    pos: u8,
    period: u16,
    timer: u16,
    length: u8,
    sweep_enabled: bool,
    sweep_period: u8,
    sweep_negate: bool,
    sweep_shift: u8,
    sweep_divider: u8,
    sweep_reload: bool,
}

impl Pulse {
    fn new(ones_complement: bool) -> Pulse {
        Pulse {
            ones_complement,
            enabled: false,
            env: Envelope::default(),
            duty: 0,
            pos: 0,
            period: 0,
            timer: 0,
            length: 0,
            sweep_enabled: false,
            sweep_period: 0,
            sweep_negate: false,
            sweep_shift: 0,
            sweep_divider: 0,
            sweep_reload: false,
        }
    }
    fn write(&mut self, reg: u8, v: u8) {
        match reg {
            0 => {
                self.duty = v >> 6;
                self.env.looping = v & 0x20 != 0;
                self.env.constant = v & 0x10 != 0;
                self.env.period = v & 15;
            }
            1 => {
                self.sweep_enabled = v & 0x80 != 0;
                self.sweep_period = (v >> 4) & 7;
                self.sweep_negate = v & 8 != 0;
                self.sweep_shift = v & 7;
                self.sweep_reload = true;
            }
            2 => self.period = (self.period & 0x700) | v as u16,
            _ => {
                self.period = (self.period & 0xFF) | ((v as u16 & 7) << 8);
                if self.enabled {
                    self.length = LENGTHS[(v >> 3) as usize];
                }
                self.pos = 0;
                self.env.start = true;
            }
        }
    }
    fn target(&self) -> i32 {
        let change = (self.period >> self.sweep_shift) as i32;
        if self.sweep_negate {
            self.period as i32 - change - self.ones_complement as i32
        } else {
            self.period as i32 + change
        }
    }
    fn muted(&self) -> bool {
        self.period < 8 || self.target() > 0x7FF
    }
    fn clock_sweep(&mut self) {
        if self.sweep_divider == 0 && self.sweep_enabled && self.sweep_shift != 0 && !self.muted() {
            self.period = self.target().max(0) as u16;
        }
        if self.sweep_divider == 0 || self.sweep_reload {
            self.sweep_divider = self.sweep_period;
            self.sweep_reload = false;
        } else {
            self.sweep_divider -= 1;
        }
    }
    fn clock_length(&mut self) {
        if !self.env.looping && self.length > 0 {
            self.length -= 1;
        }
    }
    /// One APU cycle (two CPU cycles).
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.pos = (self.pos + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }
    fn output(&self) -> u8 {
        if self.length == 0 || self.muted() || DUTY[self.duty as usize][self.pos as usize] == 0 {
            0
        } else {
            self.env.volume()
        }
    }
}

#[derive(Clone)]
struct Triangle {
    enabled: bool,
    control: bool,
    linear_reload: u8,
    linear: u8,
    reload_flag: bool,
    period: u16,
    timer: u16,
    pos: u8,
    length: u8,
}

impl Triangle {
    /// A cold triangle sits at the bottom of its sequence (output 0), so an idle APU is silent.
    fn new() -> Triangle {
        Triangle {
            enabled: false,
            control: false,
            linear_reload: 0,
            linear: 0,
            reload_flag: false,
            period: 0,
            timer: 0,
            pos: 15,
            length: 0,
        }
    }
    fn clock_linear(&mut self) {
        if self.reload_flag {
            self.linear = self.linear_reload;
        } else if self.linear > 0 {
            self.linear -= 1;
        }
        if !self.control {
            self.reload_flag = false;
        }
    }
    fn clock_length(&mut self) {
        if !self.control && self.length > 0 {
            self.length -= 1;
        }
    }
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            if self.length > 0 && self.linear > 0 {
                self.pos = (self.pos + 1) & 31;
            }
        } else {
            self.timer -= 1;
        }
    }
    fn output(&self) -> u8 {
        if self.pos < 16 { 15 - self.pos } else { self.pos - 16 }
    }
}

#[derive(Clone)]
struct Noise {
    enabled: bool,
    env: Envelope,
    short: bool,
    period: u16,
    timer: u16,
    lfsr: u16,
    length: u8,
}

impl Noise {
    fn clock_length(&mut self) {
        if !self.env.looping && self.length > 0 {
            self.length -= 1;
        }
    }
    /// One step of the shift register: feedback is bit 0 xor bit 1 (bit 6 in the short mode) into bit 14.
    fn step_lfsr(&mut self) {
        let other = if self.short { self.lfsr >> 6 } else { self.lfsr >> 1 };
        let fb = (self.lfsr ^ other) & 1;
        self.lfsr = (self.lfsr >> 1) | (fb << 14);
    }
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period - 1;
            self.step_lfsr();
        } else {
            self.timer -= 1;
        }
    }
    fn output(&self) -> u8 {
        if self.length == 0 || self.lfsr & 1 != 0 { 0 } else { self.env.volume() }
    }
}

type Reader = Box<dyn FnMut(u16) -> u8 + Send>;

struct Dmc {
    irq_enabled: bool,
    looping: bool,
    period: u16,
    timer: u16,
    level: u8,
    addr_start: u16,
    len_start: u16,
    addr: u16,
    remaining: u16,
    buffer: Option<u8>,
    shift: u8,
    bits_left: u8,
    silence: bool,
    irq: bool,
}

pub struct NesApu {
    region: Region,
    clock: f64,
    p1: Pulse,
    p2: Pulse,
    tri: Triangle,
    noise: Noise,
    dmc: Dmc,
    reader: Option<Reader>,
    odd_cycle: bool,
    fc: u32,
    five_step: bool,
    irq_inhibit: bool,
    frame_irq: bool,
    // mixer
    pulse_tab: [f32; 31],
    last_mix: (u8, u8, u8, u8, u8),
    mix: f32,
    // rendering
    frac: f64,
    last_out: f32,
    hp_x: f32,
    hp_y: f32,
}

impl NesApu {
    /// `clock_hz` is the CPU clock (`NTSC_CLOCK` or `PAL_CLOCK`); `region` picks the noise, DMC and frame counter
    /// tables.
    pub fn new(clock_hz: f64, region: Region) -> NesApu {
        let mut pulse_tab = [0.0; 31];
        for (n, p) in pulse_tab.iter_mut().enumerate().skip(1) {
            *p = (95.88 / (8128.0 / n as f64 + 100.0)) as f32;
        }
        let mut a = NesApu {
            region,
            clock: clock_hz,
            p1: Pulse::new(true),
            p2: Pulse::new(false),
            tri: Triangle::new(),
            noise: Noise {
                enabled: false,
                env: Envelope::default(),
                short: false,
                period: 4,
                timer: 0,
                lfsr: 1,
                length: 0,
            },
            dmc: Dmc {
                irq_enabled: false,
                looping: false,
                period: 428,
                timer: 428,
                level: 0,
                addr_start: 0xC000,
                len_start: 1,
                addr: 0xC000,
                remaining: 0,
                buffer: None,
                shift: 0,
                bits_left: 8,
                silence: true,
                irq: false,
            },
            reader: None,
            odd_cycle: false,
            fc: 0,
            five_step: false,
            irq_inhibit: false,
            frame_irq: false,
            pulse_tab,
            last_mix: (255, 0, 0, 0, 0),
            mix: 0.0,
            frac: 0.0,
            last_out: 0.0,
            hp_x: 0.0,
            hp_y: 0.0,
        };
        a.reset();
        a
    }
    pub fn ntsc() -> NesApu {
        NesApu::new(NTSC_CLOCK, Region::Ntsc)
    }
    pub fn pal() -> NesApu {
        NesApu::new(PAL_CLOCK, Region::Pal)
    }

    /// The DMC's sample memory: `data` appears at CPU address `base` (typically $C000); reads elsewhere give 0.
    /// Replaces any reader set before.
    pub fn set_sample_memory(&mut self, base: u16, data: Vec<u8>) {
        self.reader = Some(Box::new(move |a| a.checked_sub(base).and_then(|i| data.get(i as usize)).copied().unwrap_or(0)));
    }
    /// The DMC's sample memory as a function of the CPU address (for a caller whose memory changes).
    pub fn set_memory_reader(&mut self, reader: impl FnMut(u16) -> u8 + Send + 'static) {
        self.reader = Some(Box::new(reader));
    }

    /// $4015 as the CPU reads it: length counters running (bits 0-3), DMC bytes remaining (4), frame IRQ (6, cleared
    /// by the read), DMC IRQ (7).
    pub fn status(&mut self) -> u8 {
        let v = (self.p1.length > 0) as u8
            | ((self.p2.length > 0) as u8) << 1
            | ((self.tri.length > 0) as u8) << 2
            | ((self.noise.length > 0) as u8) << 3
            | ((self.dmc.remaining > 0) as u8) << 4
            | (self.frame_irq as u8) << 6
            | (self.dmc.irq as u8) << 7;
        self.frame_irq = false;
        v
    }
    /// Whether the APU is asking the CPU for an IRQ (frame counter or DMC).
    pub fn irq(&self) -> bool {
        self.frame_irq || self.dmc.irq
    }

    fn noise_table(&self) -> &'static [u16; 16] {
        if self.region == Region::Pal { &NOISE_PAL } else { &NOISE_NTSC }
    }
    fn dmc_table(&self) -> &'static [u16; 16] {
        if self.region == Region::Pal { &DMC_PAL } else { &DMC_NTSC }
    }
    fn frame_table(&self) -> &'static [u32; 5] {
        if self.region == Region::Pal { &FRAME_PAL } else { &FRAME_NTSC }
    }

    fn quarter(&mut self) {
        self.p1.env.clock();
        self.p2.env.clock();
        self.noise.env.clock();
        self.tri.clock_linear();
    }
    fn half(&mut self) {
        self.p1.clock_length();
        self.p2.clock_length();
        self.tri.clock_length();
        self.noise.clock_length();
        self.p1.clock_sweep();
        self.p2.clock_sweep();
    }

    fn dmc_fetch(&mut self) {
        if self.dmc.buffer.is_some() || self.dmc.remaining == 0 {
            return;
        }
        let b = self.reader.as_mut().map_or(0, |r| r(self.dmc.addr));
        self.dmc.buffer = Some(b);
        self.dmc.addr = self.dmc.addr.wrapping_add(1) | 0x8000;
        self.dmc.remaining -= 1;
        if self.dmc.remaining == 0 {
            if self.dmc.looping {
                self.dmc.addr = self.dmc.addr_start;
                self.dmc.remaining = self.dmc.len_start;
            } else if self.dmc.irq_enabled {
                self.dmc.irq = true;
            }
        }
    }
    fn dmc_clock(&mut self) {
        if self.dmc.timer > 1 {
            self.dmc.timer -= 1;
            return;
        }
        self.dmc.timer = self.dmc.period;
        if !self.dmc.silence {
            if self.dmc.shift & 1 != 0 {
                if self.dmc.level <= 125 {
                    self.dmc.level += 2;
                }
            } else if self.dmc.level >= 2 {
                self.dmc.level -= 2;
            }
            self.dmc.shift >>= 1;
        }
        self.dmc.bits_left -= 1;
        if self.dmc.bits_left == 0 {
            self.dmc.bits_left = 8;
            match self.dmc.buffer.take() {
                Some(b) => {
                    self.dmc.shift = b;
                    self.dmc.silence = false;
                }
                None => self.dmc.silence = true,
            }
            self.dmc_fetch();
        }
    }

    fn frame_clock(&mut self) {
        self.fc += 1;
        let t = *self.frame_table();
        let fc = self.fc;
        if fc == t[0] || fc == t[2] {
            self.quarter();
        } else if fc == t[1] {
            self.quarter();
            self.half();
        } else if !self.five_step && fc == t[3] {
            self.quarter();
            self.half();
            if !self.irq_inhibit {
                self.frame_irq = true;
            }
        } else if self.five_step && fc == t[4] {
            self.quarter();
            self.half();
        }
        let end = if self.five_step { t[4] } else { t[3] } + 1;
        if fc >= end {
            self.fc = 0;
        }
    }

    /// Runs one CPU cycle and returns the mixed output (0 to about 1).
    pub fn tick(&mut self) -> f32 {
        self.frame_clock();
        if self.odd_cycle {
            self.p1.clock_timer();
            self.p2.clock_timer();
        }
        self.odd_cycle = !self.odd_cycle;
        self.tri.clock_timer();
        self.noise.clock_timer();
        self.dmc_clock();
        let m = (self.p1.output(), self.p2.output(), self.tri.output(), self.noise.output(), self.dmc.level);
        if m != self.last_mix {
            self.last_mix = m;
            self.mix = self.mix_of(m.0, m.1, m.2, m.3, m.4);
        }
        self.mix
    }

    fn mix_of(&self, p1: u8, p2: u8, t: u8, n: u8, d: u8) -> f32 {
        let pulse = self.pulse_tab[(p1 + p2) as usize];
        let sum = t as f64 / 8227.0 + n as f64 / 12241.0 + d as f64 / 22638.0;
        let tnd = if sum == 0.0 { 0.0 } else { 159.79 / (1.0 / sum + 100.0) };
        pulse + tnd as f32
    }
    /// The mixer's output for the given channel levels (pulse 0-15 each, triangle 0-15, noise 0-15, DMC 0-127).
    pub fn mixer(&self, p1: u8, p2: u8, t: u8, n: u8, d: u8) -> f32 {
        self.mix_of(p1, p2, t, n, d)
    }
}

impl SoundChip for NesApu {
    fn name(&self) -> &'static str {
        "2A03 APU"
    }

    fn reset(&mut self) {
        self.p1 = Pulse::new(true);
        self.p2 = Pulse::new(false);
        self.tri = Triangle::new();
        self.noise.enabled = false;
        self.noise.env = Envelope::default();
        self.noise.short = false;
        self.noise.period = self.noise_table()[0];
        self.noise.timer = 0;
        self.noise.lfsr = 1;
        self.noise.length = 0;
        let p = self.dmc_table()[0];
        self.dmc.irq_enabled = false;
        self.dmc.looping = false;
        self.dmc.period = p;
        self.dmc.timer = p;
        self.dmc.level = 0;
        self.dmc.addr_start = 0xC000;
        self.dmc.len_start = 1;
        self.dmc.addr = 0xC000;
        self.dmc.remaining = 0;
        self.dmc.buffer = None;
        self.dmc.shift = 0;
        self.dmc.bits_left = 8;
        self.dmc.silence = true;
        self.dmc.irq = false;
        self.odd_cycle = false;
        self.fc = 0;
        self.five_step = false;
        self.irq_inhibit = false;
        self.frame_irq = false;
        self.last_mix = (255, 0, 0, 0, 0);
        self.mix = 0.0;
        self.frac = 0.0;
        self.last_out = 0.0;
        self.hp_x = 0.0;
        self.hp_y = 0.0;
    }

    fn write(&mut self, register: u16, value: u8) {
        let r = if register >= 0x4000 { register - 0x4000 } else { register } as u8;
        let v = value;
        match r {
            0x00..=0x03 => self.p1.write(r, v),
            0x04..=0x07 => self.p2.write(r - 4, v),
            0x08 => {
                self.tri.control = v & 0x80 != 0;
                self.tri.linear_reload = v & 0x7F;
            }
            0x0A => self.tri.period = (self.tri.period & 0x700) | v as u16,
            0x0B => {
                self.tri.period = (self.tri.period & 0xFF) | ((v as u16 & 7) << 8);
                if self.tri.enabled {
                    self.tri.length = LENGTHS[(v >> 3) as usize];
                }
                self.tri.reload_flag = true;
            }
            0x0C => {
                self.noise.env.looping = v & 0x20 != 0;
                self.noise.env.constant = v & 0x10 != 0;
                self.noise.env.period = v & 15;
            }
            0x0E => {
                self.noise.short = v & 0x80 != 0;
                self.noise.period = self.noise_table()[(v & 15) as usize];
            }
            0x0F => {
                if self.noise.enabled {
                    self.noise.length = LENGTHS[(v >> 3) as usize];
                }
                self.noise.env.start = true;
            }
            0x10 => {
                self.dmc.irq_enabled = v & 0x80 != 0;
                if !self.dmc.irq_enabled {
                    self.dmc.irq = false;
                }
                self.dmc.looping = v & 0x40 != 0;
                self.dmc.period = self.dmc_table()[(v & 15) as usize];
            }
            0x11 => self.dmc.level = v & 0x7F,
            0x12 => self.dmc.addr_start = 0xC000 + v as u16 * 64,
            0x13 => self.dmc.len_start = v as u16 * 16 + 1,
            0x15 => {
                self.p1.enabled = v & 1 != 0;
                self.p2.enabled = v & 2 != 0;
                self.tri.enabled = v & 4 != 0;
                self.noise.enabled = v & 8 != 0;
                if !self.p1.enabled {
                    self.p1.length = 0;
                }
                if !self.p2.enabled {
                    self.p2.length = 0;
                }
                if !self.tri.enabled {
                    self.tri.length = 0;
                }
                if !self.noise.enabled {
                    self.noise.length = 0;
                }
                self.dmc.irq = false;
                if v & 0x10 == 0 {
                    self.dmc.remaining = 0;
                } else if self.dmc.remaining == 0 {
                    self.dmc.addr = self.dmc.addr_start;
                    self.dmc.remaining = self.dmc.len_start;
                    self.dmc_fetch();
                }
            }
            0x17 => {
                self.five_step = v & 0x80 != 0;
                self.irq_inhibit = v & 0x40 != 0;
                if self.irq_inhibit {
                    self.frame_irq = false;
                }
                self.fc = 0;
                if self.five_step {
                    self.quarter();
                    self.half();
                }
            }
            _ => {}
        }
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        let per_frame = self.clock / rate.max(1) as f64;
        let k = (-std::f64::consts::TAU * 20.0 / rate.max(1) as f64).exp() as f32;
        for frame in out.as_chunks_mut::<2>().0 {
            self.frac += per_frame;
            let n = self.frac as u32;
            self.frac -= n as f64;
            let x = if n == 0 {
                self.last_out
            } else {
                let mut sum = 0.0f32;
                for _ in 0..n {
                    sum += self.tick();
                }
                sum / n as f32
            };
            self.last_out = x;
            // The NES's high-pass: removes the mixer's DC offset.
            self.hp_y = x - self.hp_x + k * self.hp_y;
            self.hp_x = x;
            let s = self.hp_y * 0.5;
            frame[0] += s;
            frame[1] += s;
        }
    }

    fn levels(&self) -> Vec<f32> {
        vec![
            self.p1.output() as f32 / 15.0,
            self.p2.output() as f32 / 15.0,
            if self.tri.length > 0 && self.tri.linear > 0 { self.tri.output() as f32 / 15.0 } else { 0.0 },
            self.noise.output() as f32 / 15.0,
            self.dmc.level as f32 / 127.0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::super::nesgb_test::*;
    use super::*;

    const R: u32 = 48000;

    fn pulse_chip(region: Region, timer: u16) -> NesApu {
        let mut a = if region == Region::Pal { NesApu::pal() } else { NesApu::ntsc() };
        a.write(0x4015, 1);
        a.write(0x4000, 0xBF); // duty 2 (50%), halt, constant volume 15
        a.write(0x4002, timer as u8);
        a.write(0x4003, 0x08 | (timer >> 8) as u8);
        a
    }

    #[test]
    fn pulse_frequency_ntsc_and_pal() {
        for (region, clock) in [(Region::Ntsc, NTSC_CLOCK), (Region::Pal, PAL_CLOCK)] {
            for t in [253u16, 100, 600] {
                let mut a = pulse_chip(region, t);
                let (l, _) = render(&mut a, R, R as usize);
                let want = clock / (16.0 * (t as f64 + 1.0));
                let got = freq(&l, R, 4800);
                assert!(cents(got, want).abs() < 1.0, "{region:?} t={t}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn triangle_frequency() {
        let mut a = NesApu::ntsc();
        a.write(0x4015, 4);
        a.write(0x4008, 0xFF);
        a.write(0x400A, 0x7F);
        a.write(0x400B, 0x08);
        let (l, _) = render(&mut a, R, R as usize);
        let want = NTSC_CLOCK / (32.0 * 128.0);
        assert!(cents(freq(&l, R, 9600), want).abs() < 1.0);
    }

    #[test]
    fn noise_sequences() {
        let mut n = Noise { enabled: true, env: Envelope::default(), short: false, period: 4, timer: 0, lfsr: 1, length: 1 };
        let mut firsts = vec![];
        for _ in 0..4 {
            n.step_lfsr();
            firsts.push(n.lfsr);
        }
        assert_eq!(firsts, [0x4000, 0x2000, 0x1000, 0x0800]);
        let period = |short: bool| {
            let mut n = Noise { enabled: true, env: Envelope::default(), short, period: 4, timer: 0, lfsr: 1, length: 1 };
            // Capped so a fault fails rather than hangs the run.
            for c in 1..=100_000 {
                n.step_lfsr();
                if n.lfsr == 1 {
                    return c;
                }
            }
            0
        };
        assert_eq!(period(false), 32767);
        assert_eq!(period(true), 93);
    }

    #[test]
    fn noise_rates_per_region() {
        let mut a = NesApu::ntsc();
        a.write(0x4015, 8);
        a.write(0x400C, 0x3F);
        a.write(0x400E, 0x0F);
        assert_eq!(a.noise.period, 4068);
        let mut p = NesApu::pal();
        p.write(0x400E, 0x0F);
        assert_eq!(p.noise.period, 3778);
        // Shift register clocked every `period` CPU cycles.
        a.write(0x400F, 0x08);
        let before = a.noise.lfsr;
        for _ in 0..4068 {
            a.tick();
        }
        assert_ne!(before, a.noise.lfsr);
    }

    #[test]
    fn length_counter_expires() {
        let mut a = NesApu::ntsc();
        a.write(0x4015, 1);
        a.write(0x4000, 0x9F); // duty 2, no halt, constant 15
        a.write(0x4002, 0xFD);
        a.write(0x4003, 0x18); // length index 3 = 2
        assert_eq!(a.status() & 1, 1);
        assert!(a.levels()[0] >= 0.0);
        for _ in 0..FRAME_NTSC[3] + 5 {
            a.tick();
        }
        assert_eq!(a.status() & 1, 0, "two half frames have passed");
        let (l, _) = render(&mut a, R, 9600);
        assert!(peak(&l[4800..]) < 1e-3);
        assert_eq!(LENGTHS[0x1F], 30);
        assert_eq!(LENGTHS[0x18], 192);
    }

    #[test]
    fn envelope_decays_over_sixteen_quarter_frames() {
        let mut a = NesApu::ntsc();
        a.write(0x4015, 1);
        a.write(0x4000, 0x00); // decay, period 0, no loop
        a.write(0x4003, 0x08);
        let mut vols = vec![];
        for _ in 0..FRAME_NTSC[3] * 5 {
            a.tick();
            if vols.last() != Some(&a.p1.env.volume()) {
                vols.push(a.p1.env.volume());
            }
        }
        assert_eq!(&vols[..4], &[0, 15, 14, 13]);
        assert!(vols.contains(&0));
        // looping restarts at 15
        let mut e = Envelope { looping: true, ..Envelope::default() };
        e.start = true;
        e.clock();
        for _ in 0..16 {
            e.clock();
        }
        assert_eq!(e.decay, 15);
    }

    #[test]
    fn sweep_targets_and_muting() {
        let mut a = NesApu::ntsc();
        a.p1.period = 0x100;
        a.p1.sweep_shift = 1;
        a.p1.sweep_negate = true;
        assert_eq!(a.p1.target(), 0x100 - 0x80 - 1);
        a.p2.period = 0x100;
        a.p2.sweep_shift = 1;
        a.p2.sweep_negate = true;
        assert_eq!(a.p2.target(), 0x100 - 0x80);
        a.p1.sweep_negate = false;
        a.p1.period = 0x600;
        assert!(a.p1.muted());
        a.p1.period = 7;
        assert!(a.p1.muted());
        // sweep moves the period at the first half frame
        let mut b = NesApu::ntsc();
        b.write(0x4015, 1);
        b.write(0x4000, 0xBF);
        b.write(0x4001, 0x81); // enabled, period 0, add, shift 1
        b.write(0x4002, 0x00);
        b.write(0x4003, 0x09);
        assert_eq!(b.p1.period, 0x100);
        for _ in 0..FRAME_NTSC[1] {
            b.tick();
        }
        assert_eq!(b.p1.period, 0x180);
    }

    #[test]
    fn dmc_plays_memory() {
        let mut a = NesApu::ntsc();
        a.set_sample_memory(0xC000, vec![0xFF]);
        a.write(0x4010, 0x8F);
        a.write(0x4012, 0);
        a.write(0x4013, 0);
        a.write(0x4015, 0x10);
        assert_eq!(a.status() & 0x10, 0, "the single byte was already fetched");
        // The timer still runs at the power-up rate (428) until it first expires, and the first eight output
        // cycles are silent (nothing was in the shift register); then eight bits of 1 raise the level by 16.
        for _ in 0..428 + 54 * 15 + 10 {
            a.tick();
        }
        assert_eq!(a.dmc.level, 16);
        assert!(a.irq());
        assert_eq!(a.status() & 0x80, 0x80);
        a.write(0x4015, 0);
        assert!(!a.irq());
        // decreasing from a direct load
        let mut b = NesApu::ntsc();
        b.set_memory_reader(|_| 0x00);
        b.write(0x4011, 0x40);
        b.write(0x4010, 0x4F); // loop
        b.write(0x4013, 1);
        b.write(0x4015, 0x10);
        for _ in 0..54 * 8 * 40 {
            b.tick();
        }
        assert_eq!(b.dmc.level, 0);
        assert_eq!(DMC_NTSC[15], 54);
        assert_eq!(DMC_PAL[15], 50);
    }

    #[test]
    fn mixer_levels() {
        let a = NesApu::ntsc();
        assert_eq!(a.mixer(0, 0, 0, 0, 0), 0.0);
        assert!((a.mixer(15, 0, 0, 0, 0) - 0.1490).abs() < 1e-3);
        assert!((a.mixer(15, 15, 15, 15, 127) - 1.0).abs() < 5e-3);
        assert!((a.mixer(0, 0, 15, 0, 0) - 159.79 / (1.0 / (15.0 / 8227.0) + 100.0) as f32).abs() < 1e-4);
    }

    #[test]
    fn silent_and_bounded() {
        let mut a = NesApu::ntsc();
        let (l, r) = render(&mut a, R, 4800);
        assert!(l.iter().chain(&r).all(|&v| v == 0.0));
        a.write(0x4015, 0x1F);
        a.write(0x4000, 0xBF);
        a.write(0x4002, 0x20);
        a.write(0x4003, 0x08);
        a.write(0x4004, 0x7F);
        a.write(0x4006, 0x30);
        a.write(0x4007, 0x08);
        a.write(0x4008, 0xFF);
        a.write(0x400A, 0x10);
        a.write(0x400B, 0x08);
        a.write(0x400C, 0x3F);
        a.write(0x400E, 0x02);
        a.write(0x400F, 0x08);
        a.write(0x4011, 0x7F);
        let (l, r) = render(&mut a, R, R as usize);
        assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() <= 1.0));
        assert!(peak(&l) > 0.1);
        a.write(0x4015, 0);
        let (l, _) = render(&mut a, R, 9600);
        assert!(peak(&l[8000..]) < 0.05);
    }

    #[test]
    fn write_between_renders_takes_effect_next_sample() {
        let mut a = pulse_chip(Region::Ntsc, 253);
        render(&mut a, R, 4800);
        a.write(0x4002, 100);
        a.write(0x4003, 0x08);
        assert_eq!(a.levels().len(), 5);
        let (l, _) = render(&mut a, R, R as usize);
        let want = NTSC_CLOCK / (16.0 * 101.0);
        assert!(cents(freq(&l, R, 2400), want).abs() < 1.0);
    }

    #[test]
    fn five_step_mode_clocks_at_once() {
        let mut a = NesApu::ntsc();
        a.write(0x4015, 1);
        a.write(0x4000, 0x00);
        a.write(0x4003, 0x08);
        let before = a.p1.length;
        a.write(0x4017, 0x80);
        assert_eq!(a.p1.length, before - 1);
        let mut b = NesApu::ntsc();
        b.write(0x4017, 0x00);
        for _ in 0..FRAME_NTSC[3] {
            b.tick();
        }
        assert!(b.irq());
        let mut c = NesApu::ntsc();
        c.write(0x4017, 0x80);
        for _ in 0..FRAME_NTSC[4] + 5 {
            c.tick();
        }
        assert!(!c.irq());
    }

    #[test]
    fn pal_frame_counter_timing() {
        // NESdev "APU Frame Counter": PAL 4-step IRQ at 33253 CPU cycles, steps at 8313, 16627, 24939.
        let mut a = NesApu::pal();
        a.write(0x4015, 1);
        a.write(0x4000, 0x00);
        a.write(0x4003, 0x08);
        let len = a.p1.length;
        for _ in 0..8312 {
            a.tick();
        }
        assert_eq!(a.p1.length, len);
        a.tick();
        a.tick();
        a.tick();
        assert_eq!(a.p1.length, len, "first step is a quarter frame, no length clock");
        for _ in 0..16627 - 8315 {
            a.tick();
        }
        assert_eq!(a.p1.length, len - 1);
        for _ in 0..33252 - 16627 {
            a.tick();
        }
        assert!(!a.irq());
        a.tick();
        a.tick();
        assert!(a.irq());
    }

    #[test]
    fn cold_triangle_is_silent() {
        let a = NesApu::ntsc();
        assert_eq!(a.tri.output(), 0);
    }
}
