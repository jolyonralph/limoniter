//! The Game Boy's (and Game Boy Color's) audio processing unit: two square channels (the first with a frequency
//! sweep), the wave channel, the noise channel with its 15- and 7-bit shift register, volume envelopes, length
//! counters, the 512 Hz frame sequencer, and the NR50/NR51 stereo mixing.
//!
//! Written from the public documentation: Pan Docs (Audio, Audio Registers) and the Game Boy sound hardware notes
//! (gbdev wiki "Gameboy sound hardware"); no emulator code was consulted or copied.
//!
//! Registers are numbered by address ($FF10-$FF26 for NR10-NR52, $FF30-$FF3F wave RAM) or by that address's low
//! byte (0x10-0x3F). The chip runs at 4.194304 MHz one clock at a time; each output sample is the average of the
//! clocks it covers (a box filter, about 90 clocks per sample), followed by a 20 Hz high-pass standing in for the
//! console's output capacitor.
//!
//! Not modelled: the wave channel's read/write-while-playing quirks, the zombie-mode envelope writes, the low two
//! bits of the square timers kept across a trigger.

use super::SoundChip;

/// The Game Boy's clock (Hz).
pub const GB_CLOCK: f64 = 4_194_304.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    /// The original Game Boy: length counters survive switching the APU off and can be written while it is off.
    Dmg,
    /// The Game Boy Color: switching the APU off clears everything and registers can't be written while off.
    Cgb,
}

const DUTY: [[u8; 8]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 0, 0, 1],
    [1, 0, 0, 0, 0, 1, 1, 1],
    [0, 1, 1, 1, 1, 1, 1, 0],
];
const NOISE_DIV: [u32; 8] = [8, 16, 32, 48, 64, 80, 96, 112];

#[derive(Clone, Default)]
struct Env {
    init: u8,
    up: bool,
    pace: u8,
    timer: u8,
    vol: u8,
}

impl Env {
    fn write(&mut self, v: u8) {
        self.init = v >> 4;
        self.up = v & 8 != 0;
        self.pace = v & 7;
    }
    fn trigger(&mut self) {
        self.vol = self.init;
        self.timer = if self.pace == 0 { 8 } else { self.pace };
    }
    fn clock(&mut self) {
        if self.pace == 0 {
            return;
        }
        self.timer = self.timer.saturating_sub(1);
        if self.timer == 0 {
            self.timer = self.pace;
            if self.up && self.vol < 15 {
                self.vol += 1;
            } else if !self.up && self.vol > 0 {
                self.vol -= 1;
            }
        }
    }
}

#[derive(Clone, Default)]
struct Square {
    enabled: bool,
    dac: bool,
    duty: u8,
    pos: u8,
    period: u16,
    timer: u32,
    length: u16,
    len_enable: bool,
    env: Env,
    // sweep (channel 1 only)
    sw_pace: u8,
    sw_negate: bool,
    sw_shift: u8,
    sw_timer: u8,
    sw_enabled: bool,
    shadow: u16,
    negate_used: bool,
}

impl Square {
    fn clock_length(&mut self) {
        if self.len_enable && self.length > 0 {
            self.length -= 1;
            if self.length == 0 {
                self.enabled = false;
            }
        }
    }
    fn sweep_calc(&mut self) -> u16 {
        let d = self.shadow >> self.sw_shift;
        let n = if self.sw_negate {
            self.negate_used = true;
            self.shadow.wrapping_sub(d)
        } else {
            self.shadow + d
        };
        if n > 2047 {
            self.enabled = false;
        }
        n
    }
    fn clock_sweep(&mut self) {
        if self.sw_timer > 0 {
            self.sw_timer -= 1;
        }
        if self.sw_timer == 0 {
            self.sw_timer = if self.sw_pace == 0 { 8 } else { self.sw_pace };
            if self.sw_enabled && self.sw_pace != 0 {
                let n = self.sweep_calc();
                if n <= 2047 && self.sw_shift != 0 {
                    self.shadow = n;
                    self.period = n;
                    self.sweep_calc();
                }
            }
        }
    }
    fn trigger(&mut self, sweep: bool) {
        self.enabled = self.dac;
        if self.length == 0 {
            self.length = 64;
        }
        self.timer = (2048 - self.period as u32) * 4;
        self.env.trigger();
        if sweep {
            self.shadow = self.period;
            self.sw_timer = if self.sw_pace == 0 { 8 } else { self.sw_pace };
            self.sw_enabled = self.sw_pace != 0 || self.sw_shift != 0;
            self.negate_used = false;
            if self.sw_shift != 0 {
                self.sweep_calc();
            }
        }
    }
    fn clock(&mut self) {
        self.timer -= 1;
        if self.timer == 0 {
            self.timer = (2048 - self.period as u32) * 4;
            self.pos = (self.pos + 1) & 7;
        }
    }
    fn output(&self) -> u8 {
        if self.enabled && DUTY[self.duty as usize][self.pos as usize] != 0 { self.env.vol } else { 0 }
    }
}

#[derive(Clone, Default)]
struct Wave {
    enabled: bool,
    dac: bool,
    level: u8,
    period: u16,
    timer: u32,
    length: u16,
    len_enable: bool,
    pos: u8,
    sample: u8,
}

#[derive(Clone)]
struct Noise {
    enabled: bool,
    dac: bool,
    length: u16,
    len_enable: bool,
    env: Env,
    shift: u8,
    narrow: bool,
    div: u8,
    timer: u32,
    lfsr: u16,
}

impl Noise {
    fn period(&self) -> u32 {
        NOISE_DIV[self.div as usize] << self.shift
    }
    /// One shift: bit 15 gets the xnor of bits 0 and 1 (and bit 7 too in the 7-bit mode).
    fn step_lfsr(&mut self) {
        let n = !(self.lfsr ^ (self.lfsr >> 1)) & 1;
        self.lfsr = (self.lfsr >> 1) | (n << 14);
        if self.narrow {
            self.lfsr = (self.lfsr & !0x40) | (n << 6);
        }
    }
    fn clock(&mut self) {
        self.timer -= 1;
        if self.timer == 0 {
            self.timer = self.period();
            if self.shift < 14 {
                self.step_lfsr();
            }
        }
    }
    fn output(&self) -> u8 {
        if self.enabled && self.lfsr & 1 == 0 { self.env.vol } else { 0 }
    }
}

pub struct GbApu {
    model: Model,
    clock: f64,
    power: bool,
    regs: [u8; 0x30],
    wave_ram: [u8; 16],
    ch1: Square,
    ch2: Square,
    ch3: Wave,
    ch4: Noise,
    fs_clock: u32,
    fs_step: u8,
    frac: f64,
    last: (f32, f32),
    hp_x: (f32, f32),
    hp_y: (f32, f32),
}

impl GbApu {
    /// `clock_hz` is `GB_CLOCK` (the Game Boy Color's double-speed mode doesn't change the APU's clock).
    pub fn new(clock_hz: f64, model: Model) -> GbApu {
        let mut a = GbApu {
            model,
            clock: clock_hz,
            power: true,
            regs: [0; 0x30],
            wave_ram: [0; 16],
            ch1: Square::default(),
            ch2: Square::default(),
            ch3: Wave::default(),
            ch4: Noise {
                enabled: false,
                dac: false,
                length: 0,
                len_enable: false,
                env: Env::default(),
                shift: 0,
                narrow: false,
                div: 0,
                timer: 8,
                lfsr: 0,
            },
            fs_clock: 0,
            fs_step: 0,
            frac: 0.0,
            last: (0.0, 0.0),
            hp_x: (0.0, 0.0),
            hp_y: (0.0, 0.0),
        };
        a.reset();
        a
    }
    pub fn dmg() -> GbApu {
        GbApu::new(GB_CLOCK, Model::Dmg)
    }
    pub fn cgb() -> GbApu {
        GbApu::new(GB_CLOCK, Model::Cgb)
    }

    /// Reads a register as the CPU would (unused bits read as 1). NR52's low bits show which channels are on.
    pub fn read(&self, register: u16) -> u8 {
        let r = (register & 0xFF) as usize;
        if (0x30..0x40).contains(&r) {
            return self.wave_ram[r - 0x30];
        }
        const MASK: [u8; 0x17] = [
            0x80, 0x3F, 0x00, 0xFF, 0xBF, 0xFF, 0x3F, 0x00, 0xFF, 0xBF, 0x7F, 0xFF, 0x9F, 0xFF, 0xBF, 0xFF, 0xFF, 0x00,
            0x00, 0xBF, 0x00, 0x00, 0x70,
        ];
        if !(0x10..=0x26).contains(&r) {
            return 0xFF;
        }
        let m = MASK[r - 0x10];
        if r == 0x26 {
            return m
                | (self.power as u8) << 7
                | self.ch1.enabled as u8
                | (self.ch2.enabled as u8) << 1
                | (self.ch3.enabled as u8) << 2
                | (self.ch4.enabled as u8) << 3;
        }
        self.regs[r - 0x10] | m
    }

    fn frame_step(&mut self) {
        let s = self.fs_step;
        if s & 1 == 0 {
            self.ch1.clock_length();
            self.ch2.clock_length();
            if self.ch3.len_enable && self.ch3.length > 0 {
                self.ch3.length -= 1;
                if self.ch3.length == 0 {
                    self.ch3.enabled = false;
                }
            }
            if self.ch4.len_enable && self.ch4.length > 0 {
                self.ch4.length -= 1;
                if self.ch4.length == 0 {
                    self.ch4.enabled = false;
                }
            }
        }
        if s == 2 || s == 6 {
            self.ch1.clock_sweep();
        }
        if s == 7 {
            self.ch1.env.clock();
            self.ch2.env.clock();
            self.ch4.env.clock();
        }
        self.fs_step = (s + 1) & 7;
    }

    /// Runs one clock and returns the stereo output (each 0 to about 1).
    pub fn tick(&mut self) -> (f32, f32) {
        self.fs_clock += 1;
        if self.fs_clock == 8192 {
            self.fs_clock = 0;
            self.frame_step();
        }
        if !self.power {
            return (0.0, 0.0);
        }
        if self.ch1.enabled {
            self.ch1.clock();
        }
        if self.ch2.enabled {
            self.ch2.clock();
        }
        if self.ch3.enabled {
            self.ch3.timer -= 1;
            if self.ch3.timer == 0 {
                self.ch3.timer = (2048 - self.ch3.period as u32) * 2;
                self.ch3.pos = (self.ch3.pos + 1) & 31;
                let b = self.wave_ram[(self.ch3.pos >> 1) as usize];
                self.ch3.sample = if self.ch3.pos & 1 == 0 { b >> 4 } else { b & 15 };
            }
        }
        if self.ch4.enabled {
            self.ch4.clock();
        }
        self.mix()
    }

    fn outs(&self) -> [u8; 4] {
        let wave = if self.ch3.enabled && self.ch3.dac {
            match self.ch3.level {
                0 => 0,
                1 => self.ch3.sample,
                2 => self.ch3.sample >> 1,
                _ => self.ch3.sample >> 2,
            }
        } else {
            0
        };
        [
            if self.ch1.dac { self.ch1.output() } else { 0 },
            if self.ch2.dac { self.ch2.output() } else { 0 },
            wave,
            if self.ch4.dac { self.ch4.output() } else { 0 },
        ]
    }
    fn mix(&self) -> (f32, f32) {
        let o = self.outs();
        let dac = [self.ch1.dac, self.ch2.dac, self.ch3.dac, self.ch4.dac];
        let nr50 = self.regs[0x14];
        let nr51 = self.regs[0x15];
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for i in 0..4 {
            if !dac[i] {
                continue;
            }
            let v = o[i] as f32 / 15.0;
            if nr51 & (0x10 << i) != 0 {
                l += v;
            }
            if nr51 & (1 << i) != 0 {
                r += v;
            }
        }
        let lv = ((nr50 >> 4) & 7) as f32 + 1.0;
        let rv = (nr50 & 7) as f32 + 1.0;
        (l / 4.0 * lv / 8.0, r / 4.0 * rv / 8.0)
    }

    fn power_off(&mut self) {
        for r in &mut self.regs[..0x16] {
            *r = 0;
        }
        let (l1, l2, l3, l4) = (self.ch1.length, self.ch2.length, self.ch3.length, self.ch4.length);
        self.ch1 = Square::default();
        self.ch2 = Square::default();
        self.ch3 = Wave { sample: self.ch3.sample, ..Wave::default() };
        self.ch4.enabled = false;
        self.ch4.dac = false;
        self.ch4.len_enable = false;
        self.ch4.env = Env::default();
        self.ch4.shift = 0;
        self.ch4.narrow = false;
        self.ch4.div = 0;
        if self.model == Model::Dmg {
            self.ch1.length = l1;
            self.ch2.length = l2;
            self.ch3.length = l3;
            self.ch4.length = l4;
        } else {
            self.ch4.length = 0;
        }
        self.power = false;
    }

    /// The length-enable edge quirk: enabling length in a frame step after one that doesn't clock it clocks it
    /// at once.
    fn extra_length(&mut self, was: bool, now: bool, len: &mut u16, enabled: &mut bool, trigger: bool) {
        if !was && now && *len > 0 && self.fs_step & 1 == 1 {
            *len -= 1;
            if *len == 0 && !trigger {
                *enabled = false;
            }
        }
    }

    fn write_square(&mut self, ch2: bool, off: u8, v: u8) {
        let first = !ch2;
        let c = if ch2 { &mut self.ch2 } else { &mut self.ch1 };
        match off {
            0 if first => {
                c.sw_pace = (v >> 4) & 7;
                c.sw_negate = v & 8 != 0;
                c.sw_shift = v & 7;
                if !c.sw_negate && c.negate_used {
                    c.enabled = false;
                }
            }
            1 => {
                c.duty = v >> 6;
                c.length = 64 - (v & 0x3F) as u16;
            }
            2 => {
                c.env.write(v);
                c.dac = v & 0xF8 != 0;
                if !c.dac {
                    c.enabled = false;
                }
            }
            3 => c.period = (c.period & 0x700) | v as u16,
            4 => {
                c.period = (c.period & 0xFF) | ((v as u16 & 7) << 8);
                let was = c.len_enable;
                c.len_enable = v & 0x40 != 0;
                let trig = v & 0x80 != 0;
                let (mut len, mut en) = (c.length, c.enabled);
                let now = c.len_enable;
                self.extra_length(was, now, &mut len, &mut en, trig);
                let c = if ch2 { &mut self.ch2 } else { &mut self.ch1 };
                c.length = len;
                c.enabled = en;
                if trig {
                    c.trigger(first);
                }
            }
            _ => {}
        }
    }

    fn write_wave(&mut self, off: u8, v: u8) {
        match off {
            0 => {
                self.ch3.dac = v & 0x80 != 0;
                if !self.ch3.dac {
                    self.ch3.enabled = false;
                }
            }
            1 => self.ch3.length = 256 - v as u16,
            2 => self.ch3.level = (v >> 5) & 3,
            3 => self.ch3.period = (self.ch3.period & 0x700) | v as u16,
            4 => {
                self.ch3.period = (self.ch3.period & 0xFF) | ((v as u16 & 7) << 8);
                let was = self.ch3.len_enable;
                self.ch3.len_enable = v & 0x40 != 0;
                let trig = v & 0x80 != 0;
                let (mut len, mut en) = (self.ch3.length, self.ch3.enabled);
                let now = self.ch3.len_enable;
                self.extra_length(was, now, &mut len, &mut en, trig);
                self.ch3.length = len;
                self.ch3.enabled = en;
                if trig {
                    self.ch3.enabled = self.ch3.dac;
                    if self.ch3.length == 0 {
                        self.ch3.length = 256;
                    }
                    self.ch3.timer = (2048 - self.ch3.period as u32) * 2;
                    self.ch3.pos = 0;
                }
            }
            _ => {}
        }
    }

    fn write_noise(&mut self, off: u8, v: u8) {
        match off {
            1 => self.ch4.length = 64 - (v & 0x3F) as u16,
            2 => {
                self.ch4.env.write(v);
                self.ch4.dac = v & 0xF8 != 0;
                if !self.ch4.dac {
                    self.ch4.enabled = false;
                }
            }
            3 => {
                self.ch4.shift = v >> 4;
                self.ch4.narrow = v & 8 != 0;
                self.ch4.div = v & 7;
            }
            4 => {
                let was = self.ch4.len_enable;
                self.ch4.len_enable = v & 0x40 != 0;
                let trig = v & 0x80 != 0;
                let (mut len, mut en) = (self.ch4.length, self.ch4.enabled);
                let now = self.ch4.len_enable;
                self.extra_length(was, now, &mut len, &mut en, trig);
                self.ch4.length = len;
                self.ch4.enabled = en;
                if trig {
                    self.ch4.enabled = self.ch4.dac;
                    if self.ch4.length == 0 {
                        self.ch4.length = 64;
                    }
                    self.ch4.timer = self.ch4.period();
                    self.ch4.env.trigger();
                    self.ch4.lfsr = 0;
                }
            }
            _ => {}
        }
    }
}

impl SoundChip for GbApu {
    fn name(&self) -> &'static str {
        "Game Boy APU"
    }

    fn reset(&mut self) {
        self.power = true;
        self.regs = [0; 0x30];
        self.ch1 = Square::default();
        self.ch2 = Square::default();
        self.ch3 = Wave::default();
        self.ch4.enabled = false;
        self.ch4.dac = false;
        self.ch4.length = 0;
        self.ch4.len_enable = false;
        self.ch4.env = Env::default();
        self.ch4.shift = 0;
        self.ch4.narrow = false;
        self.ch4.div = 0;
        self.ch4.timer = 8;
        self.ch4.lfsr = 0;
        self.fs_clock = 0;
        self.fs_step = 0;
        self.frac = 0.0;
        self.last = (0.0, 0.0);
        self.hp_x = (0.0, 0.0);
        self.hp_y = (0.0, 0.0);
    }

    fn write(&mut self, register: u16, value: u8) {
        let r = (register & 0xFF) as u8;
        let v = value;
        if (0x30..0x40).contains(&r) {
            self.wave_ram[(r - 0x30) as usize] = v;
            return;
        }
        if !(0x10..=0x26).contains(&r) {
            return;
        }
        if r == 0x26 {
            let on = v & 0x80 != 0;
            if on && !self.power {
                self.power = true;
                self.fs_step = 0;
                self.fs_clock = 0;
            } else if !on && self.power {
                self.power_off();
            }
            return;
        }
        if !self.power {
            // The DMG still takes the length registers while off.
            if self.model == Model::Dmg {
                match r {
                    0x11 => self.ch1.length = 64 - (v & 0x3F) as u16,
                    0x16 => self.ch2.length = 64 - (v & 0x3F) as u16,
                    0x1B => self.ch3.length = 256 - v as u16,
                    0x20 => self.ch4.length = 64 - (v & 0x3F) as u16,
                    _ => {}
                }
            }
            return;
        }
        self.regs[(r - 0x10) as usize] = v;
        match r {
            0x10..=0x14 => self.write_square(false, r - 0x10, v),
            0x16..=0x19 => self.write_square(true, r - 0x15, v),
            0x1A..=0x1E => self.write_wave(r - 0x1A, v),
            0x20..=0x23 => self.write_noise(r - 0x1F, v),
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
                self.last
            } else {
                let (mut sl, mut sr) = (0.0f32, 0.0f32);
                for _ in 0..n {
                    let (l, r) = self.tick();
                    sl += l;
                    sr += r;
                }
                (sl / n as f32, sr / n as f32)
            };
            self.last = x;
            self.hp_y.0 = x.0 - self.hp_x.0 + k * self.hp_y.0;
            self.hp_y.1 = x.1 - self.hp_x.1 + k * self.hp_y.1;
            self.hp_x = x;
            frame[0] += self.hp_y.0 * 0.5;
            frame[1] += self.hp_y.1 * 0.5;
        }
    }

    fn levels(&self) -> Vec<f32> {
        self.outs().iter().map(|&v| v as f32 / 15.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::nesgb_test::*;
    use super::*;

    const R: u32 = 48000;

    fn on(a: &mut GbApu) {
        a.write(0xFF26, 0x80);
        a.write(0xFF24, 0x77);
        a.write(0xFF25, 0xFF);
    }

    fn square(a: &mut GbApu, p: u16) {
        a.write(0xFF11, 0x80); // 50%
        a.write(0xFF12, 0xF0);
        a.write(0xFF13, p as u8);
        a.write(0xFF14, 0x80 | (p >> 8) as u8);
    }

    #[test]
    fn square_frequencies() {
        for p in [1792u16, 1900, 1000, 2000] {
            let mut a = GbApu::dmg();
            on(&mut a);
            square(&mut a, p);
            let (l, _) = render(&mut a, R, R as usize);
            let want = 131072.0 / (2048.0 - p as f64);
            let got = freq(&l, R, 4800);
            assert!(cents(got, want).abs() < 1.0, "p={p}: {got} vs {want}");
        }
        // channel 2
        let mut a = GbApu::cgb();
        on(&mut a);
        a.write(0xFF16, 0x80);
        a.write(0xFF17, 0xF0);
        a.write(0xFF18, 0x00);
        a.write(0xFF19, 0x87); // period 1792
        let (l, _) = render(&mut a, R, R as usize);
        assert!(cents(freq(&l, R, 4800), 512.0).abs() < 1.0);
    }

    #[test]
    fn duty_patterns() {
        assert_eq!(DUTY.map(|d| d.iter().sum::<u8>()), [1, 2, 4, 6]);
    }

    #[test]
    fn wave_frequency_and_levels() {
        let mut a = GbApu::dmg();
        on(&mut a);
        for i in 0..16u16 {
            // First half high, second half low: a clean 32-sample square.
            a.write(0xFF30 + i, if i < 8 { 0xFF } else { 0x00 });
        }
        a.write(0xFF1A, 0x80);
        a.write(0xFF1C, 0x20); // 100%
        a.write(0xFF1D, 0x00);
        a.write(0xFF1E, 0x87); // 1792 -> 65536/256 = 256 Hz
        let (l, _) = render(&mut a, R, R as usize);
        assert!(cents(freq(&l, R, 4800), 256.0).abs() < 1.0);
        assert!(a.read(0xFF26) & 4 != 0);
        a.write(0xFF1C, 0x00);
        let (l, _) = render(&mut a, R, 9600);
        assert!(peak(&l[8000..]) < 0.01, "muted wave");
        // levels shift the sample right
        a.ch3.sample = 12;
        a.ch3.level = 2;
        assert_eq!(a.outs()[2], 6);
        a.ch3.level = 3;
        assert_eq!(a.outs()[2], 3);
    }

    #[test]
    fn noise_lfsr_sequences() {
        let mut n = Noise {
            enabled: true, dac: true, length: 1, len_enable: false, env: Env::default(), shift: 0, narrow: false, div: 0,
            timer: 8, lfsr: 0,
        };
        let mut firsts = vec![];
        for _ in 0..3 {
            n.step_lfsr();
            firsts.push(n.lfsr);
        }
        assert_eq!(firsts, [0x4000, 0x6000, 0x7000]);
        let period = |narrow: bool| {
            let mut n = Noise {
                enabled: true, dac: true, length: 1, len_enable: false, env: Env::default(), shift: 0, narrow, div: 0,
                timer: 8, lfsr: 0,
            };
            // In 7-bit mode only the low seven bits cycle (the upper ones never all come back to nought together,
            // as on the hardware), so the period is of the bits that cycle; capped so a fault fails, not hangs.
            let mask = if narrow { 0x7F } else { 0x7FFF };
            for c in 1..=100_000 {
                n.step_lfsr();
                if n.lfsr & mask == 0 {
                    return c;
                }
            }
            0
        };
        assert_eq!(period(false), 32767);
        assert_eq!(period(true), 127);
        n.div = 3;
        n.shift = 2;
        assert_eq!(n.period(), 192);
        n.div = 0;
        n.shift = 0;
        assert_eq!(n.period(), 8);
    }

    #[test]
    fn noise_runs_and_stops() {
        let mut a = GbApu::dmg();
        on(&mut a);
        a.write(0xFF21, 0xF0);
        a.write(0xFF22, 0x11);
        a.write(0xFF23, 0x80);
        let (l, _) = render(&mut a, R, 9600);
        assert!(peak(&l) > 0.05);
        assert!(l.iter().all(|v| v.is_finite()));
        a.write(0xFF21, 0x00); // DAC off
        assert_eq!(a.read(0xFF26) & 8, 0);
    }

    #[test]
    fn sweep_steps_and_overflow() {
        let mut a = GbApu::dmg();
        on(&mut a);
        a.write(0xFF10, 0x11); // pace 1, add, shift 1
        a.write(0xFF12, 0xF0);
        a.write(0xFF13, (600u16 & 0xFF) as u8);
        a.write(0xFF14, 0x80 | (600 >> 8) as u8);
        // Sweep steps are frame sequencer steps 2 and 6; after each update the new frequency is checked once more.
        for _ in 0..8192 * 3 {
            a.tick();
        }
        assert_eq!(a.ch1.period, 900);
        assert!(a.ch1.enabled);
        for _ in 0..8192 * 4 {
            a.tick();
        }
        assert_eq!(a.ch1.period, 1350);
        assert!(a.ch1.enabled);
        for _ in 0..8192 * 4 {
            a.tick();
        }
        assert_eq!(a.ch1.period, 2025);
        assert!(!a.ch1.enabled, "2025 + 1012 overflows");
        // the first update's look-ahead already overflows: 1000 -> 1500, and 1500 + 750 > 2047
        let mut b = GbApu::dmg();
        on(&mut b);
        b.write(0xFF10, 0x11);
        b.write(0xFF12, 0xF0);
        b.write(0xFF13, (1000u16 & 0xFF) as u8);
        b.write(0xFF14, 0x80 | (1000 >> 8) as u8);
        for _ in 0..8192 * 3 {
            b.tick();
        }
        assert_eq!(b.ch1.period, 1500);
        assert!(!b.ch1.enabled);
        // an overflow at trigger switches the channel off
        a.write(0xFF13, 0x00);
        a.write(0xFF14, 0x87);
        assert!(!a.ch1.enabled);
    }

    #[test]
    fn length_counter() {
        let mut a = GbApu::dmg();
        on(&mut a);
        a.write(0xFF11, 0xBF); // length 1
        a.write(0xFF12, 0xF0);
        a.write(0xFF13, 0);
        a.write(0xFF14, 0xC7);
        assert_eq!(a.read(0xFF26) & 1, 1);
        for _ in 0..8192 {
            a.tick();
        }
        assert_eq!(a.read(0xFF26) & 1, 0);
        // without length enable it keeps going
        a.write(0xFF11, 0xBF);
        a.write(0xFF14, 0x87);
        for _ in 0..8192 * 8 {
            a.tick();
        }
        assert_eq!(a.read(0xFF26) & 1, 1);
        // a trigger with the DAC off doesn't start it
        a.write(0xFF12, 0x00);
        a.write(0xFF14, 0x87);
        assert_eq!(a.read(0xFF26) & 1, 0);
        // wave length is 256 steps
        a.write(0xFF1B, 0);
        assert_eq!(a.ch3.length, 256);
    }

    #[test]
    fn envelope_steps() {
        let mut a = GbApu::dmg();
        on(&mut a);
        a.write(0xFF12, 0xF1); // 15, down, pace 1
        a.write(0xFF14, 0x80);
        assert_eq!(a.ch1.env.vol, 15);
        for _ in 0..8192 * 8 {
            a.tick();
        }
        assert_eq!(a.ch1.env.vol, 14);
        for _ in 0..8192 * 8 * 20 {
            a.tick();
        }
        assert_eq!(a.ch1.env.vol, 0);
        // rising
        a.write(0xFF12, 0x09);
        a.write(0xFF14, 0x80);
        assert_eq!(a.ch1.env.vol, 0);
        for _ in 0..8192 * 8 * 3 {
            a.tick();
        }
        assert_eq!(a.ch1.env.vol, 3);
        // pace 0 holds
        a.write(0xFF12, 0x80);
        a.write(0xFF14, 0x80);
        for _ in 0..8192 * 8 * 3 {
            a.tick();
        }
        assert_eq!(a.ch1.env.vol, 8);
    }

    #[test]
    fn stereo_routing_and_volume() {
        let mut a = GbApu::dmg();
        a.write(0xFF26, 0x80);
        a.write(0xFF24, 0x77);
        a.write(0xFF25, 0x10); // channel 1 left only
        square(&mut a, 1792);
        let (l, r) = render(&mut a, R, 9600);
        assert!(peak(&l) > 0.05);
        assert_eq!(peak(&r), 0.0);
        a.write(0xFF25, 0x01);
        let (l, r) = render(&mut a, R, 9600);
        assert!(peak(&r[4800..]) > 0.05);
        assert!(peak(&l[8000..]) < 0.01);
        // master volume 0 (=1/8) against 7
        let mut loud = GbApu::dmg();
        on(&mut loud);
        square(&mut loud, 1792);
        let (ll, _) = render(&mut loud, R, 9600);
        let mut quiet = GbApu::dmg();
        quiet.write(0xFF26, 0x80);
        quiet.write(0xFF24, 0x00);
        quiet.write(0xFF25, 0xFF);
        square(&mut quiet, 1792);
        let (ql, _) = render(&mut quiet, R, 9600);
        assert!((peak(&ll[2000..]) / peak(&ql[2000..]) - 8.0).abs() < 0.5);
    }

    #[test]
    fn power_and_silence() {
        let mut a = GbApu::dmg();
        let (l, r) = render(&mut a, R, 2400);
        assert!(l.iter().chain(&r).all(|&v| v == 0.0));
        on(&mut a);
        square(&mut a, 1792);
        a.write(0xFF26, 0x00);
        assert_eq!(a.read(0xFF26) & 0x8F, 0);
        assert_eq!(a.read(0xFF25), 0);
        a.write(0xFF12, 0xF0); // ignored while off
        assert_eq!(a.read(0xFF12), 0);
        let (l, _) = render(&mut a, R, 9600);
        assert!(peak(&l[8000..]) < 0.01);
        // wave RAM stays writable
        a.write(0xFF30, 0xAB);
        assert_eq!(a.read(0xFF30), 0xAB);
        // CGB clears length counters at power off, DMG keeps them
        let mut d = GbApu::dmg();
        let mut c = GbApu::cgb();
        for x in [&mut d, &mut c] {
            x.write(0xFF26, 0x80);
            x.write(0xFF11, 0x30);
            x.write(0xFF26, 0x00);
        }
        assert_eq!(d.ch1.length, 16);
        assert_eq!(c.ch1.length, 0);
    }

    #[test]
    fn all_channels_full_volume_bounded() {
        let mut a = GbApu::dmg();
        on(&mut a);
        square(&mut a, 1500);
        a.write(0xFF16, 0x40);
        a.write(0xFF17, 0xF0);
        a.write(0xFF18, 0x00);
        a.write(0xFF19, 0x86);
        for i in 0..16u16 {
            a.write(0xFF30 + i, if i & 1 == 0 { 0xF0 } else { 0x0F });
        }
        a.write(0xFF1A, 0x80);
        a.write(0xFF1C, 0x20);
        a.write(0xFF1E, 0x86);
        a.write(0xFF21, 0xF0);
        a.write(0xFF22, 0x00);
        a.write(0xFF23, 0x80);
        let (l, r) = render(&mut a, R, R as usize);
        assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() <= 1.0));
        assert!(peak(&l) > 0.1);
        assert_eq!(a.levels().len(), 4);
    }

    #[test]
    fn write_between_renders_takes_effect_next_sample() {
        let mut a = GbApu::dmg();
        on(&mut a);
        square(&mut a, 1792);
        render(&mut a, R, 4800);
        a.write(0xFF13, (1900u16 & 0xFF) as u8);
        a.write(0xFF14, 0x80 | (1900 >> 8) as u8);
        let (l, _) = render(&mut a, R, R as usize);
        assert!(cents(freq(&l, R, 2400), 131072.0 / 148.0).abs() < 1.0);
    }
}
