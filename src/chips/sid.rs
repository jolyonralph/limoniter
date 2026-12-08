//! The MOS 6581 / 8580 SID, written for Limoniter from public documentation: the MOS 6581 datasheet (register map,
//! waveform and envelope descriptions, the attack/decay/release time tables), Bob Yannes's published description of the
//! chip's design, and the widely circulated technical write-ups of the envelope generator's rate counter and
//! exponential steps, the 23-bit noise shift register and the state-variable filter. No code from reSID or any
//! other emulator.
//!
//! Exact from the documents: the clock (985 248 Hz PAL, 1 022 727 Hz NTSC), 24-bit phase accumulators and the
//! frequency they give (reg * clock / 2^24), the 12-bit pulse width compare, the noise LFSR (23 bits, taps 22 and 17,
//! clocked by bit 19 of the accumulator, output bits 20 18 14 11 9 5 2 0), hard sync and ring modulation, the TEST
//! bit, the envelope's rate-period table (9 ... 31251 cycles), the 15-bit rate counter (so the "ADSR delay bug" when a
//! rate is lowered happens), the exponential decay steps (periods 1, 2, 4, 8, 16, 30 at levels 93, 54, 26, 14, 6),
//! sustain = nibble * 17, and the register map `$D400`-`$D418` numbered 0-24 (25-28 read: pots, oscillator 3, envelope 3).
//! Approximate (and said so): the combined waveforms (the bitwise AND of the components, then a table with the 6581's
//! tendency to pull a bit down unless its upper neighbour is also high; noise combined with another waveform gives 0
//! and does not lock the LFSR), the filter (an ideal Chamberlin state-variable filter run at the chip clock; the
//! 8580's cutoff is linear to about 12.5 kHz, the 6581's a distorted curve fc = 150 + 11500 * (x/2047)^2 Hz; the
//! Q range 0.7 to 4 is a choice, the 6581's filter distortion is not modelled), the 6581's DC offset from the volume
//! register (a fixed offset mixed before the volume stage; the 8580's is small), and the analogue voice DC offsets.
//! Output is the chip clocked cycle by cycle, averaged to 4x the output rate and decimated with a 32-tap windowed-sinc
//! FIR, so high notes and noise are band-limited. The output passes a 10 Hz DC blocker, as the machines' coupling does.

use super::SoundChip;

/// PAL clock, Hz.
pub const PAL_CLOCK: u32 = 985_248;
/// NTSC clock, Hz.
pub const NTSC_CLOCK: u32 = 1_022_727;

/// The envelope's rate periods in clock cycles, indexed by the 4-bit rate.
pub const RATE_PERIODS: [u16; 16] = [9, 32, 63, 95, 149, 220, 267, 313, 392, 977, 1954, 3126, 3907, 11720, 19532, 31251];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    Mos6581,
    Mos8580,
}

/// The noise register's initial value after reset (all ones).
pub const LFSR_RESET: u32 = 0x7F_FFFF;

/// The noise LFSR's next state.
pub fn lfsr_next(s: u32) -> u32 {
    let fb = ((s >> 22) ^ (s >> 17)) & 1;
    ((s << 1) | fb) & 0x7F_FFFF
}

/// The noise generator's 8-bit output for a register state.
pub fn lfsr_out(s: u32) -> u8 {
    let bit = |n: u32| ((s >> n) & 1) as u8;
    (bit(20) << 7) | (bit(18) << 6) | (bit(14) << 5) | (bit(11) << 4) | (bit(9) << 3) | (bit(5) << 2) | (bit(2) << 1) | bit(0)
}

/// The exponential decay's period at an envelope level.
pub fn exp_period(env: u8) -> u8 {
    match env {
        0x5E..=0xFF => 1,
        0x37..=0x5D => 2,
        0x1B..=0x36 => 4,
        0x0F..=0x1A => 8,
        0x07..=0x0E => 16,
        0x01..=0x06 => 30,
        0 => 1,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EnvState {
    Attack,
    Decay,
    Release,
}

/// One voice's envelope generator.
#[derive(Clone)]
pub struct Envelope {
    state: EnvState,
    gate: bool,
    rate_counter: u16,
    rate_period: u16,
    exp_counter: u8,
    exp_period: u8,
    pub level: u8,
    hold_zero: bool,
    attack: u8,
    decay: u8,
    sustain: u8,
    release: u8,
}

impl Envelope {
    pub fn new() -> Envelope {
        Envelope {
            state: EnvState::Release,
            gate: false,
            rate_counter: 0,
            rate_period: RATE_PERIODS[0],
            exp_counter: 0,
            exp_period: 1,
            level: 0,
            hold_zero: true,
            attack: 0,
            decay: 0,
            sustain: 0,
            release: 0,
        }
    }

    fn period_for_state(&self) -> u16 {
        RATE_PERIODS[usize::from(match self.state {
            EnvState::Attack => self.attack,
            EnvState::Decay => self.decay,
            EnvState::Release => self.release,
        })]
    }

    pub fn set_attack_decay(&mut self, v: u8) {
        self.attack = v >> 4;
        self.decay = v & 15;
        self.rate_period = self.period_for_state();
    }

    pub fn set_sustain_release(&mut self, v: u8) {
        self.sustain = v >> 4;
        self.release = v & 15;
        self.rate_period = self.period_for_state();
    }

    pub fn set_gate(&mut self, gate: bool) {
        if gate && !self.gate {
            self.state = EnvState::Attack;
            self.hold_zero = false;
        } else if !gate && self.gate {
            self.state = EnvState::Release;
        }
        self.gate = gate;
        self.rate_period = self.period_for_state();
    }

    /// One clock cycle.
    #[inline]
    pub fn step(&mut self) {
        self.rate_counter = (self.rate_counter + 1) & 0x7FFF;
        if self.rate_counter != self.rate_period {
            return;
        }
        self.rate_counter = 0;
        if self.state != EnvState::Attack {
            self.exp_counter += 1;
            if self.exp_counter != self.exp_period {
                return;
            }
        }
        self.exp_counter = 0;
        if self.hold_zero {
            return;
        }
        match self.state {
            EnvState::Attack => {
                self.level += 1;
                if self.level == 0xFF {
                    self.state = EnvState::Decay;
                    self.rate_period = self.period_for_state();
                }
            }
            EnvState::Decay => {
                if self.level != self.sustain * 17 {
                    self.level = self.level.wrapping_sub(1);
                }
            }
            EnvState::Release => self.level = self.level.wrapping_sub(1),
        }
        self.exp_period = exp_period(self.level);
        if self.level == 0 {
            self.hold_zero = true;
        }
    }
}

impl Default for Envelope {
    fn default() -> Envelope {
        Envelope::new()
    }
}

#[derive(Clone)]
struct Voice {
    freq: u16,
    pw: u16,
    ctrl: u8,
    acc: u32,
    lfsr: u32,
    env: Envelope,
}

impl Voice {
    fn new() -> Voice {
        Voice { freq: 0, pw: 0, ctrl: 0, acc: 0, lfsr: LFSR_RESET, env: Envelope::new() }
    }
}

const FIR_TAPS: usize = 32;
const OVERSAMPLE: usize = 4;

pub struct Sid {
    model: Model,
    clock: u32,
    regs: [u8; 32],
    v: [Voice; 3],
    // filter
    cutoff: u16,
    res: u8,
    filt: u8,
    mode: u8,
    vol: u8,
    f_coef: f64,
    q_inv: f64,
    lp: f64,
    bp: f64,
    // output chain
    shape: Vec<u16>,
    taps: [f64; FIR_TAPS],
    hist: [f64; FIR_TAPS],
    cyc_acc: f64,
    dc_x: f64,
    dc_y: f64,
    last_out: f64,
    osc3: u8,
}

impl Sid {
    pub fn new(clock_hz: u32, model: Model) -> Sid {
        let mut taps = [0.0; FIR_TAPS];
        let fc = 0.45 / OVERSAMPLE as f64;
        let mut sum = 0.0;
        for (n, t) in taps.iter_mut().enumerate() {
            let x = n as f64 - (FIR_TAPS as f64 - 1.0) / 2.0;
            let a = 2.0 * fc * x;
            let sinc = if a.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * a).sin() / (std::f64::consts::PI * a) };
            let p = 2.0 * std::f64::consts::PI * n as f64 / (FIR_TAPS as f64 - 1.0);
            let win = 0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos();
            *t = sinc * win;
            sum += *t;
        }
        for t in taps.iter_mut() {
            *t /= sum;
        }
        // The shaping table for combined waveforms: indexed by the 12-bit AND of the components.
        let shape: Vec<u16> = (0..4096u16)
            .map(|v| match model {
                Model::Mos8580 => v,
                Model::Mos6581 => v & ((v << 1) | 1) & 0xFFF | (v & 0x800),
            })
            .collect();
        let mut s = Sid {
            model,
            clock: clock_hz.max(1),
            regs: [0; 32],
            v: [Voice::new(), Voice::new(), Voice::new()],
            cutoff: 0,
            res: 0,
            filt: 0,
            mode: 0,
            vol: 0,
            f_coef: 0.0,
            q_inv: 1.0,
            lp: 0.0,
            bp: 0.0,
            shape,
            taps,
            hist: [0.0; FIR_TAPS],
            cyc_acc: 0.0,
            dc_x: 0.0,
            dc_y: 0.0,
            last_out: 0.0,
            osc3: 0,
        };
        s.update_filter();
        s
    }

    pub fn model(&self) -> Model {
        self.model
    }

    /// Reads a register: 25, 26 the pots (0xFF here), 27 oscillator 3's top 8 bits, 28 envelope 3; the rest read 0
    /// (they are write-only).
    pub fn read(&self, register: u8) -> u8 {
        match register {
            25 | 26 => 0xFF,
            27 => self.osc3,
            28 => self.v[2].env.level,
            _ => 0,
        }
    }

    fn update_filter(&mut self) {
        let x = f64::from(self.cutoff) / 2047.0;
        let fc = match self.model {
            Model::Mos8580 => 12_500.0 * x + 20.0,
            Model::Mos6581 => 150.0 + 11_500.0 * x * x,
        };
        self.f_coef = (2.0 * std::f64::consts::PI * fc / f64::from(self.clock)).min(0.5);
        let q = 0.707 + 3.3 * f64::from(self.res) / 15.0;
        self.q_inv = 1.0 / q;
    }

    /// The voice's 12-bit waveform output.
    #[inline]
    fn wave(&self, i: usize) -> u16 {
        let v = &self.v[i];
        let sel = v.ctrl >> 4;
        if sel == 0 {
            return 0;
        }
        let acc12 = (v.acc >> 12) as u16;
        let tri = || {
            let src = &self.v[(i + 2) % 3];
            let mut msb = v.acc >> 23 & 1;
            if v.ctrl & 4 != 0 {
                msb ^= src.acc >> 23 & 1;
            }
            let t = ((v.acc >> 12) & 0x7FF) as u16;
            (if msb != 0 { t ^ 0x7FF } else { t }) << 1
        };
        let pulse = || if v.ctrl & 8 != 0 || acc12 >= v.pw { 0xFFF } else { 0 };
        let combined = |x: u16| self.shape[usize::from(x)];
        match sel {
            1 => tri(),
            2 => acc12,
            4 => pulse(),
            8 => u16::from(lfsr_out(v.lfsr)) << 4,
            3 => combined(acc12 & tri()),
            5 => combined(tri() & pulse()),
            6 => combined(acc12 & pulse()),
            7 => combined(acc12 & tri() & pulse()),
            _ => 0,
        }
    }

    /// One clock cycle; returns the (unsigned) mixed and filtered output before the volume stage's scaling.
    #[inline]
    fn cycle(&mut self) -> f64 {
        let mut rose = [false; 3];
        for (i, vo) in self.v.iter_mut().enumerate() {
            vo.env.step();
            if vo.ctrl & 8 != 0 {
                vo.acc = 0;
                vo.lfsr = LFSR_RESET;
                continue;
            }
            let old = vo.acc;
            vo.acc = (old + u32::from(vo.freq)) & 0xFF_FFFF;
            rose[i] = old & 0x80_0000 == 0 && vo.acc & 0x80_0000 != 0;
            if old & 0x08_0000 == 0 && vo.acc & 0x08_0000 != 0 {
                vo.lfsr = lfsr_next(vo.lfsr);
            }
        }
        for i in 0..3 {
            if self.v[i].ctrl & 2 != 0 && rose[(i + 2) % 3] {
                self.v[i].acc = 0;
            }
        }
        self.osc3 = (self.wave(2) >> 4) as u8;
        let mut direct = 0.0;
        let mut filtered = 0.0;
        for i in 0..3 {
            let out = f64::from((u32::from(self.wave(i)) * u32::from(self.v[i].env.level)) >> 8);
            if self.filt & (1 << i) != 0 {
                filtered += out;
            } else if !(i == 2 && self.mode & 8 != 0) {
                direct += out;
            }
        }
        // state-variable filter
        let hp = filtered - self.lp - self.q_inv * self.bp;
        self.bp = (self.bp + self.f_coef * hp).clamp(-60000.0, 60000.0);
        self.lp = (self.lp + self.f_coef * self.bp).clamp(-60000.0, 60000.0);
        let mut mix = direct;
        if self.mode & 1 != 0 {
            mix += self.lp;
        }
        if self.mode & 2 != 0 {
            mix += self.bp;
        }
        if self.mode & 4 != 0 {
            mix += hp;
        }
        let dc = match self.model {
            Model::Mos6581 => 1500.0,
            Model::Mos8580 => 100.0,
        };
        (mix + dc) * f64::from(self.vol) / 15.0
    }
}

impl SoundChip for Sid {
    fn name(&self) -> &'static str {
        match self.model {
            Model::Mos6581 => "SID 6581",
            Model::Mos8580 => "SID 8580",
        }
    }

    fn reset(&mut self) {
        *self = Sid::new(self.clock, self.model);
    }

    fn write(&mut self, register: u16, value: u8) {
        let r = (register & 31) as usize;
        if r > 24 {
            return;
        }
        self.regs[r] = value;
        if r < 21 {
            let vi = r / 7;
            let vo = &mut self.v[vi];
            match r % 7 {
                0 => vo.freq = (vo.freq & 0xFF00) | u16::from(value),
                1 => vo.freq = (vo.freq & 0x00FF) | (u16::from(value) << 8),
                2 => vo.pw = (vo.pw & 0x0F00) | u16::from(value),
                3 => vo.pw = (vo.pw & 0x00FF) | (u16::from(value & 15) << 8),
                4 => {
                    let was_test = vo.ctrl & 8 != 0;
                    vo.ctrl = value;
                    if value & 8 != 0 && !was_test {
                        vo.acc = 0;
                        vo.lfsr = LFSR_RESET;
                    }
                    vo.env.set_gate(value & 1 != 0);
                }
                5 => vo.env.set_attack_decay(value),
                _ => vo.env.set_sustain_release(value),
            }
            return;
        }
        match r {
            21 => self.cutoff = (self.cutoff & 0x7F8) | u16::from(value & 7),
            22 => self.cutoff = (self.cutoff & 0x007) | (u16::from(value) << 3),
            23 => {
                self.res = value >> 4;
                self.filt = value & 7;
            }
            _ => {
                self.mode = value >> 4;
                self.vol = value & 15;
            }
        }
        self.update_filter();
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        let rate = rate.max(1);
        let cpo = f64::from(self.clock) / (f64::from(rate) * OVERSAMPLE as f64);
        let scale = 1.2 / 12288.0;
        let r = 1.0 - 2.0 * std::f64::consts::PI * 10.0 / f64::from(rate.max(8000));
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            self.hist.copy_within(OVERSAMPLE.., 0);
            for k in 0..OVERSAMPLE {
                self.cyc_acc += cpo;
                let n = self.cyc_acc.floor();
                self.cyc_acc -= n;
                let n = (n as usize).max(1);
                let mut sum = 0.0;
                for _ in 0..n {
                    sum += self.cycle();
                }
                self.hist[FIR_TAPS - OVERSAMPLE + k] = sum / n as f64;
            }
            let s: f64 = self.hist.iter().zip(self.taps.iter()).map(|(a, b)| a * b).sum();
            let s = s * scale;
            self.dc_y = s - self.dc_x + r * self.dc_y;
            self.dc_x = s;
            self.last_out = self.dc_y;
            let o = self.dc_y.tanh() as f32; // a soft limiter: peaks from resonance never clip
            frame[0] += o;
            frame[1] += o;
        }
    }

    fn levels(&self) -> Vec<f32> {
        self.v.iter().map(|v| if v.ctrl >> 4 == 0 { 0.0 } else { f32::from(v.env.level) / 255.0 }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    fn render(s: &mut Sid, secs: f64) -> Vec<f32> {
        let n = (secs * f64::from(RATE)) as usize;
        let mut buf = vec![0.0f32; n * 2];
        s.render(&mut buf, RATE);
        buf.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
    }

    fn setup_voice(s: &mut Sid, v: u16, freq: u16, ctrl: u8) {
        let b = v * 7;
        s.write(b, (freq & 255) as u8);
        s.write(b + 1, (freq >> 8) as u8);
        s.write(b + 2, 0);
        s.write(b + 3, 8);
        s.write(b + 5, 0x00);
        s.write(b + 6, 0xF0);
        s.write(b + 4, ctrl);
    }

    fn goertzel(x: &[f32], f: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * f / f64::from(RATE);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            re += f64::from(v) * (w * i as f64).cos();
            im += f64::from(v) * (w * i as f64).sin();
        }
        (re * re + im * im).sqrt() / x.len() as f64 * 2.0
    }

    fn reg_hz(clock: u32, reg: u16) -> f64 {
        f64::from(reg) * f64::from(clock) / 16_777_216.0
    }

    #[test]
    fn frequency_within_a_cent() {
        for &(clock, reg) in &[(PAL_CLOCK, 0x1CD6u16), (NTSC_CLOCK, 0x0A00), (PAL_CLOCK, 0x6000)] {
            let mut s = Sid::new(clock, Model::Mos8580);
            s.write(24, 15);
            setup_voice(&mut s, 0, reg, 0x11);
            let x = render(&mut s, 1.0);
            let mut cr = Vec::new();
            for i in 2000..x.len() - 1 {
                if x[i] <= 0.0 && x[i + 1] > 0.0 {
                    cr.push(i as f64 + f64::from(-x[i] / (x[i + 1] - x[i])));
                }
            }
            let f = (cr.len() - 1) as f64 * f64::from(RATE) / (cr[cr.len() - 1] - cr[0]);
            let want = reg_hz(clock, reg);
            let cents = 1200.0 * (f / want).log2();
            assert!(cents.abs() < 1.0, "{f} vs {want}: {cents} cents");
        }
    }

    #[test]
    fn noise_lfsr() {
        let mut s = LFSR_RESET;
        assert_eq!(lfsr_out(s), 0xFF);
        s = lfsr_next(s);
        assert_eq!(s, 0x7F_FFFE);
        assert_eq!(lfsr_out(s), 0xFE);
        s = lfsr_next(s);
        assert_eq!(s, 0x7F_FFFC);
        // maximal length: back to the start after 2^23 - 1 steps, not before
        let start = LFSR_RESET;
        let mut s = start;
        let mut n = 0u32;
        loop {
            s = lfsr_next(s);
            n += 1;
            if s == start {
                break;
            }
        }
        assert_eq!(n, 8_388_607);
    }

    #[test]
    fn noise_is_clocked_by_bit_19() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos8580);
        s.write(24, 15);
        setup_voice(&mut s, 0, 0x1000, 0x81);
        // 0x1000 per cycle: bit 19 rises every 2^20 / 0x1000 = 256 cycles
        let before = s.v[0].lfsr;
        for _ in 0..256 {
            s.cycle();
        }
        assert_eq!(s.v[0].lfsr, lfsr_next(before));
    }

    fn cycles_until(env: &mut Envelope, target: u8, limit: u64) -> u64 {
        for n in 1..=limit {
            env.step();
            if env.level == target {
                return n;
            }
        }
        panic!("not reached");
    }

    #[test]
    fn adsr_rates() {
        for rate in 0..16u8 {
            // attack
            let mut e = Envelope::new();
            e.set_attack_decay(rate << 4);
            e.set_sustain_release(0xF0);
            e.set_gate(true);
            let n = cycles_until(&mut e, 0xFF, 10_000_000);
            let want = 255 * u64::from(RATE_PERIODS[usize::from(rate)]);
            assert!(n.abs_diff(want) <= u64::from(RATE_PERIODS[usize::from(rate)]) + 1, "attack {rate}: {n} vs {want}");
            // release from full: 255 -> 0 with the exponential steps
            e.set_sustain_release(rate);
            e.set_gate(false);
            let n = cycles_until(&mut e, 0, 100_000_000);
            let want: u64 = (1..=255u32).map(|l| u64::from(exp_period(l as u8))).sum::<u64>() * u64::from(RATE_PERIODS[usize::from(rate)]);
            assert!(n.abs_diff(want) <= 40 * u64::from(RATE_PERIODS[usize::from(rate)]), "release {rate}: {n} vs {want}");
        }
        // datasheet: rate 0 attack 2 ms, decay/release 6 ms, rate 15 attack 8 s (PAL clock)
        let mut e = Envelope::new();
        e.set_sustain_release(0xF0);
        e.set_gate(true);
        let ms = cycles_until(&mut e, 0xFF, 1_000_000) as f64 * 1000.0 / f64::from(PAL_CLOCK);
        assert!((ms - 2.0).abs() < 0.5, "{ms}");
        e.set_gate(false);
        let ms = cycles_until(&mut e, 0, 10_000_000) as f64 * 1000.0 / f64::from(PAL_CLOCK);
        assert!((ms - 6.0).abs() < 1.5, "{ms}");
    }

    #[test]
    fn sustain_levels() {
        for sus in 0..16u8 {
            let mut e = Envelope::new();
            e.set_attack_decay(0x00);
            e.set_sustain_release(sus << 4);
            e.set_gate(true);
            for _ in 0..200_000 {
                e.step();
            }
            assert_eq!(e.level, sus * 17, "sustain {sus}");
        }
    }

    fn spectrum_peak_ratio(x: &[f32], f: f64, others: &[f64]) -> f64 {
        let a = goertzel(x, f);
        let b: f64 = others.iter().map(|&o| goertzel(x, o)).fold(1e-9, f64::max);
        a / b
    }

    #[test]
    fn hard_sync_moves_the_fundamental() {
        // voice 0 saw at ~733 Hz synced by voice 2 at ~200 Hz (voice 2 itself switched off with the voice 3 off bit)
        let f2 = 0x0D1Fu16; // about 200 Hz PAL
        let f0 = 0x2F00u16;
        let hz2 = reg_hz(PAL_CLOCK, f2);
        let hz0 = reg_hz(PAL_CLOCK, f0);
        let mut a = Sid::new(PAL_CLOCK, Model::Mos8580);
        a.write(24, 0x8F);
        setup_voice(&mut a, 0, f0, 0x21);
        setup_voice(&mut a, 2, f2, 0x01);
        let xa = render(&mut a, 0.5);
        let mut b = Sid::new(PAL_CLOCK, Model::Mos8580);
        b.write(24, 0x8F);
        setup_voice(&mut b, 0, f0, 0x23);
        setup_voice(&mut b, 2, f2, 0x01);
        let xb = render(&mut b, 0.5);
        let (xa, xb) = (&xa[4000..], &xb[4000..]);
        assert!(goertzel(xa, hz2) < 0.02 * goertzel(xa, hz0));
        assert!(goertzel(xb, hz2) > 10.0 * goertzel(xa, hz2), "{} {}", goertzel(xb, hz2), goertzel(xa, hz2));
    }

    #[test]
    fn ring_mod_adds_sidebands() {
        let f2 = 0x1000u16;
        let f0 = 0x2800u16;
        let (h2, h0) = (reg_hz(PAL_CLOCK, f2), reg_hz(PAL_CLOCK, f0));
        let mut a = Sid::new(PAL_CLOCK, Model::Mos8580);
        a.write(24, 0x8F);
        setup_voice(&mut a, 0, f0, 0x11);
        setup_voice(&mut a, 2, f2, 0x11);
        let xa = render(&mut a, 0.5);
        let mut b = Sid::new(PAL_CLOCK, Model::Mos8580);
        b.write(24, 0x8F);
        setup_voice(&mut b, 0, f0, 0x15);
        setup_voice(&mut b, 2, f2, 0x11);
        let xb = render(&mut b, 0.5);
        let (xa, xb) = (&xa[4000..], &xb[4000..]);
        let side_a = goertzel(xa, h0 + h2) + goertzel(xa, h0 - h2);
        let side_b = goertzel(xb, h0 + h2) + goertzel(xb, h0 - h2);
        assert!(side_b > 8.0 * side_a, "{side_b} {side_a}");
        assert!(goertzel(xb, h0) < 0.3 * goertzel(xa, h0));
    }

    #[test]
    fn filter_sweep_and_resonance() {
        let measure = |hz_reg: u16, cutoff: u16, res: u8, mode: u8| {
            let mut s = Sid::new(PAL_CLOCK, Model::Mos8580);
            s.write(21, (cutoff & 7) as u8);
            s.write(22, (cutoff >> 3) as u8);
            s.write(23, (res << 4) | 1);
            s.write(24, (mode << 4) | 15);
            setup_voice(&mut s, 0, hz_reg, 0x11);
            let x = render(&mut s, 0.4);
            let f = reg_hz(PAL_CLOCK, hz_reg);
            goertzel(&x[6000..], f)
        };
        let cut = 164u16; // about 1 kHz on the 8580
        let regs = |hz: f64| (hz * 16_777_216.0 / f64::from(PAL_CLOCK)) as u16;
        let open = measure(regs(200.0), 2047, 0, 1);
        let low = measure(regs(200.0), cut, 0, 1);
        let high = measure(regs(5000.0), cut, 0, 1);
        let open_high = measure(regs(5000.0), 2047, 0, 1);
        assert!(low > 0.8 * open);
        assert!(high < 0.1 * open_high, "{high} {open_high}");
        let res0 = measure(regs(1000.0), cut, 0, 1);
        let res15 = measure(regs(1000.0), cut, 15, 1);
        assert!(res15 > 2.5 * res0, "{res15} {res0}");
        // high pass is the opposite
        let hp_low = measure(regs(200.0), cut, 0, 4);
        let hp_high = measure(regs(5000.0), cut, 0, 4);
        assert!(hp_low < 0.3 * hp_high);
        // 6581 cutoff is nonlinear: register 1024 sits well below the 8580's
        let s6 = Sid::new(PAL_CLOCK, Model::Mos6581);
        let mut s6 = s6;
        s6.write(22, 128);
        let mut s8 = Sid::new(PAL_CLOCK, Model::Mos8580);
        s8.write(22, 128);
        assert!(s6.f_coef < 0.6 * s8.f_coef);
    }

    #[test]
    fn volume_dc_on_6581() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos6581);
        s.write(24, 0);
        let _ = render(&mut s, 0.1);
        s.write(24, 15);
        let x = render(&mut s, 0.01);
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1, "{peak}");
        // a digi stream: volume written as samples gives a signal
        let mut d = Sid::new(PAL_CLOCK, Model::Mos6581);
        let mut all = Vec::new();
        for i in 0..400 {
            d.write(24, if i % 2 == 0 { 3 } else { 12 });
            all.extend(render(&mut d, 0.0005));
        }
        assert!(goertzel(&all, 1000.0) > 0.02);
        let mut e = Sid::new(PAL_CLOCK, Model::Mos8580);
        e.write(24, 15);
        let x = render(&mut e, 0.01);
        assert!(x.iter().fold(0.0f32, |m, v| m.max(v.abs())) < peak);
    }

    #[test]
    fn no_nan_or_clipping_at_full_volume() {
        for model in [Model::Mos6581, Model::Mos8580] {
            let mut s = Sid::new(PAL_CLOCK, model);
            s.write(23, 0xF7);
            s.write(22, 0x40);
            s.write(24, 0x7F);
            for (i, c) in [0x21u8, 0x41, 0x81].iter().enumerate() {
                setup_voice(&mut s, i as u16, 0x1500 + 0x300 * i as u16, *c);
                s.write(i as u16 * 7 + 6, 0xF0);
            }
            let x = render(&mut s, 1.0);
            assert!(x.iter().all(|v| v.is_finite() && v.abs() < 1.0));
            assert!(x.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.1);
        }
    }

    #[test]
    fn write_mid_render_takes_effect() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos8580);
        s.write(24, 15);
        let a = render(&mut s, 0.1);
        assert!(a[3000..].iter().all(|v| v.abs() < 0.01));
        setup_voice(&mut s, 0, 0x2000, 0x21);
        let b = render(&mut s, 0.05);
        assert!(b.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.1);
    }

    #[test]
    fn test_tune_not_silent_not_clipped() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos6581);
        s.write(24, 0x1F);
        s.write(23, 0x31);
        s.write(22, 0x30);
        s.write(2, 0);
        s.write(3, 8);
        s.write(5, 0x09);
        s.write(6, 0xA9);
        let mut all = Vec::new();
        for note in [0x1CD6u16, 0x2345, 0x2A3E, 0x3947] {
            s.write(4, 0x40);
            s.write(0, (note & 255) as u8);
            s.write(1, (note >> 8) as u8);
            s.write(4, 0x41);
            all.extend(render(&mut s, 0.2));
            s.write(4, 0x40);
            all.extend(render(&mut s, 0.05));
        }
        let peak = all.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let big = all.iter().position(|v| v.abs() >= 0.99);
        assert!(peak > 0.05 && peak < 1.0, "{peak} at {big:?}");
        assert!(all.iter().all(|v| v.is_finite()));
        assert_eq!(s.levels().len(), 3);
    }

    #[test]
    fn read_only_registers() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos8580);
        setup_voice(&mut s, 2, 0x4000, 0x21);
        let _ = render(&mut s, 0.05);
        assert!(s.read(28) > 0);
        assert_ne!(s.read(27), 0);
        assert_eq!(s.read(25), 0xFF);
    }

    #[test]
    fn test_bit_holds_oscillator() {
        let mut s = Sid::new(PAL_CLOCK, Model::Mos8580);
        setup_voice(&mut s, 0, 0x4000, 0x29);
        for _ in 0..1000 {
            s.cycle();
        }
        assert_eq!(s.v[0].acc, 0);
    }
}
