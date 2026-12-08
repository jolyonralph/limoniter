//! The Atari 8-bit's POKEY sound: four channels (AUDF1-4 dividers, AUDC1-4 distortion and volume), AUDCTL, STIMER and
//! SKCTL, with stereo as two POKEYs (the stereo upgrade: registers 0-15 are the left chip, 16-31 the right). Written for
//! Limoniter from the public POKEY documentation (the Atari 400/800 Hardware Manual's POKEY chapter, the C012294 POKEY
//! data sheet and the De Re Atari audio chapter). No emulator code.
//!
//! Exact from the documents: the clocks (machine clock 1.789773 MHz NTSC, 1.773447 MHz PAL; the 64 kHz base is the
//! clock / 28, the 15 kHz base the clock / 114), the dividers (AUDF + 1 base ticks; AUDF + 4 clock ticks for the 1.79 MHz
//! channels 1 and 3; AUDF16 + 1 or + 7 for joined pairs), the AUDCTL and AUDC bit meanings (the eight distortion modes
//! and volume-only), the polynomial counters' periods (15, 31, 511, 131071) and clocking (every machine cycle, sampled
//! when a divider underflows), the high-pass filters (a latch on channel 3's or 4's underflow XORed with the output) and
//! the 4-bit volume. The whole chip is run cycle by cycle and each change of the output is added as a band-limited step.
//! Not exact: the feedback taps of the polynomials (maximal-length registers with the right periods, so the sequence may
//! be a rotation or reflection of the hardware's), the power-on phase, the mixing (the chip's is slightly non-linear;
//! this is linear), channel 1 or 3 in a joined pair is silent here, and AUDF changes take effect at the next reload.

use super::psgblep::{Blep, DcBlock};
use super::SoundChip;

/// The NTSC machine clock, Hz.
pub const NTSC_CLOCK: u32 = 1_789_773;
/// The PAL machine clock, Hz.
pub const PAL_CLOCK: u32 = 1_773_447;

pub fn poly4_next(s: u8) -> u8 {
    let fb = (s ^ (s >> 1)) & 1;
    (s >> 1) | (fb << 3)
}
pub fn poly5_next(s: u8) -> u8 {
    let fb = (s ^ (s >> 2)) & 1;
    (s >> 1) | (fb << 4)
}
pub fn poly9_next(s: u16) -> u16 {
    let fb = (s ^ (s >> 5)) & 1;
    (s >> 1) | (fb << 8)
}
pub fn poly17_next(s: u32) -> u32 {
    let fb = (s ^ (s >> 5)) & 1;
    (s >> 1) | (fb << 16)
}

#[derive(Clone)]
struct Core {
    audf: [u8; 4],
    audc: [u8; 4],
    audctl: u8,
    init: bool,
    count: [u32; 4],
    out: [bool; 4],
    latch: [bool; 2],
    base: u32,
    p4: u8,
    p5: u8,
    p9: u16,
    p17: u32,
}

impl Core {
    fn new() -> Core {
        Core {
            audf: [0; 4],
            audc: [0; 4],
            audctl: 0,
            init: false,
            count: [0; 4],
            out: [false; 4],
            latch: [false; 2],
            base: 0,
            p4: 0xF,
            p5: 0x1F,
            p9: 0x1FF,
            p17: 0x1FFFF,
        }
    }

    fn write(&mut self, reg: u16, v: u8) {
        match reg & 0xF {
            r @ 0..=7 => {
                if r & 1 == 0 {
                    self.audf[(r >> 1) as usize] = v;
                } else {
                    self.audc[(r >> 1) as usize] = v;
                }
            }
            8 => self.audctl = v,
            9 => {
                // STIMER: dividers reload and the base clock restarts.
                self.base = 0;
                for i in 0..4 {
                    self.count[i] = self.reload(i);
                }
            }
            0xF => {
                self.init = v & 3 == 0;
                if self.init {
                    self.p4 = 0xF;
                    self.p5 = 0x1F;
                    self.p9 = 0x1FF;
                    self.p17 = 0x1FFFF;
                }
            }
            _ => {}
        }
    }

    fn joined(&self, pair: usize) -> bool {
        self.audctl & if pair == 0 { 0x10 } else { 0x08 } != 0
    }
    fn fast(&self, i: usize) -> bool {
        self.audctl & if i < 2 { 0x40 } else { 0x20 } != 0
    }

    fn reload(&self, i: usize) -> u32 {
        let pair = i / 2;
        if i % 2 == 1 && self.joined(pair) {
            let v = u32::from(self.audf[i]) * 256 + u32::from(self.audf[i - 1]);
            v + if self.fast(i) { 6 } else { 0 }
        } else if i.is_multiple_of(2) && self.joined(pair) {
            0
        } else {
            u32::from(self.audf[i]) + if self.fast(i) && i.is_multiple_of(2) { 3 } else { 0 }
        }
    }

    fn fire(&mut self, i: usize) {
        let c = self.audc[i];
        if c & 0x80 == 0 && self.p5 & 1 == 0 {
            return;
        }
        if c & 0x20 != 0 {
            self.out[i] = !self.out[i];
        } else if c & 0x40 != 0 {
            self.out[i] = self.p4 & 1 != 0;
        } else if self.audctl & 0x80 != 0 {
            self.out[i] = self.p9 & 1 != 0;
        } else {
            self.out[i] = self.p17 & 1 != 0;
        }
    }

    /// One machine cycle; `base_div` is 28 or 114.
    fn cycle(&mut self, base_div: u32) {
        if self.init {
            return;
        }
        self.p4 = poly4_next(self.p4);
        self.p5 = poly5_next(self.p5);
        self.p9 = poly9_next(self.p9);
        self.p17 = poly17_next(self.p17);
        self.base += 1;
        let tick = self.base >= base_div;
        if tick {
            self.base = 0;
        }
        let mut fired = [false; 4];
        for i in 0..4 {
            let pair = i / 2;
            let joined = self.joined(pair);
            if joined && i % 2 == 0 {
                continue;
            }
            // Odd channels (2 and 4) run from the base clock unless joined to their low neighbour.
            let clk = if i % 2 == 1 && !joined { tick } else { self.fast(i) || tick };
            if !clk {
                continue;
            }
            if self.count[i] == 0 {
                self.count[i] = self.reload(i);
                fired[i] = true;
                self.fire(i);
            } else {
                self.count[i] -= 1;
            }
        }
        let e3 = fired[2] || (self.joined(1) && fired[3]);
        if e3 {
            self.latch[0] = self.out[0];
        }
        if fired[3] {
            self.latch[1] = self.out[1];
        }
    }

    /// Each channel's output level 0..15 now.
    fn levels(&self) -> [u8; 4] {
        let mut r = [0u8; 4];
        for (i, slot) in r.iter_mut().enumerate() {
            let c = self.audc[i];
            let vol = c & 15;
            if self.joined(i / 2) && i % 2 == 0 {
                continue;
            }
            if c & 0x10 != 0 {
                *slot = vol;
                continue;
            }
            let mut o = self.out[i];
            if i == 0 && self.audctl & 0x04 != 0 {
                o ^= self.latch[0];
            }
            if i == 1 && self.audctl & 0x02 != 0 {
                o ^= self.latch[1];
            }
            if o {
                *slot = vol;
            }
        }
        r
    }

    fn sum(&self) -> f64 {
        self.levels().iter().map(|&v| f64::from(v)).sum()
    }
}

/// One POKEY, or two for the stereo upgrade.
pub struct Pokey {
    clock: u32,
    stereo: bool,
    cores: Vec<Core>,
    blep: [Blep; 2],
    dc: [DcBlock; 2],
    last: [f64; 2],
    frac: f64,
}

impl Pokey {
    pub fn new(clock_hz: u32, stereo: bool) -> Pokey {
        Pokey {
            clock: clock_hz,
            stereo,
            cores: vec![Core::new(); if stereo { 2 } else { 1 }],
            blep: [Blep::new(), Blep::new()],
            dc: [DcBlock::default(), DcBlock::default()],
            last: [0.0; 2],
            frac: 0.0,
        }
    }
    pub fn ntsc() -> Pokey {
        Pokey::new(NTSC_CLOCK, false)
    }
    pub fn pal() -> Pokey {
        Pokey::new(PAL_CLOCK, false)
    }
    pub fn ntsc_stereo() -> Pokey {
        Pokey::new(NTSC_CLOCK, true)
    }
    pub fn pal_stereo() -> Pokey {
        Pokey::new(PAL_CLOCK, true)
    }
    /// The 64 kHz (or 15 kHz) base clock for the AUDCTL given, Hz.
    pub fn base_clock(&self, audctl: u8) -> f64 {
        f64::from(self.clock) / if audctl & 1 != 0 { 114.0 } else { 28.0 }
    }

    fn mix(&self) -> [f64; 2] {
        // Each channel is 1/4 of full scale; full scale is -6 dB.
        let k = 0.5 / 60.0;
        if self.stereo {
            [self.cores[0].sum() * k, self.cores[1].sum() * k]
        } else {
            let m = self.cores[0].sum() * k;
            [m, m]
        }
    }
}

impl SoundChip for Pokey {
    fn name(&self) -> &'static str {
        "POKEY"
    }
    fn reset(&mut self) {
        let n = self.cores.len();
        self.cores = vec![Core::new(); n];
        self.blep = [Blep::new(), Blep::new()];
        self.dc = [DcBlock::default(), DcBlock::default()];
        self.last = [0.0; 2];
        self.frac = 0.0;
    }
    fn write(&mut self, register: u16, value: u8) {
        if self.stereo && register & 0x10 != 0 {
            self.cores[1].write(register, value);
        } else {
            self.cores[0].write(register, value);
        }
    }
    fn render(&mut self, out: &mut [f32], rate: u32) {
        let per = f64::from(self.clock) / f64::from(rate.max(1));
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            self.frac += per;
            let n = self.frac as u32;
            self.frac -= f64::from(n);
            for c in 0..n {
                let mut changed = false;
                for core in &mut self.cores {
                    let div = if core.audctl & 1 != 0 { 114 } else { 28 };
                    let before = core.levels();
                    core.cycle(div);
                    changed |= before != core.levels();
                }
                if changed {
                    let m = self.mix();
                    for ch in 0..2 {
                        if (m[ch] - self.last[ch]).abs() > 0.0 {
                            self.blep[ch].add_step(f64::from(c) / f64::from(n.max(1)), m[ch] - self.last[ch]);
                            self.last[ch] = m[ch];
                        }
                    }
                }
            }
            // A write between renders changes the level without a cycle: catch it here.
            let m = self.mix();
            for ch in 0..2 {
                if (m[ch] - self.last[ch]).abs() > 0.0 {
                    self.blep[ch].add_step(0.0, m[ch] - self.last[ch]);
                    self.last[ch] = m[ch];
                }
            }
            frame[0] += self.dc[0].process(self.blep[0].next(), rate) as f32;
            frame[1] += self.dc[1].process(self.blep[1].next(), rate) as f32;
        }
    }
    fn levels(&self) -> Vec<f32> {
        let mut v = Vec::new();
        for core in &self.cores {
            v.extend(core.levels().iter().map(|&l| f32::from(l) / 15.0));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(chip: &mut Pokey, seconds: f64, rate: u32) -> Vec<f32> {
        let mut out = vec![0.0f32; (seconds * f64::from(rate)) as usize * 2];
        chip.render(&mut out, rate);
        out
    }

    fn frequency(out: &[f32], rate: u32) -> f64 {
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let mut c = Vec::new();
        for i in 1..left.len() {
            if left[i - 1] < 0.0 && left[i] >= 0.0 {
                c.push(i as f64 - 1.0 + f64::from(-left[i - 1]) / f64::from(left[i] - left[i - 1]));
            }
        }
        let n = c.len() - 1;
        f64::from(rate) * n as f64 / (c[n] - c[0])
    }

    fn cents(got: f64, want: f64) -> f64 {
        1200.0 * (got / want).log2().abs()
    }

    fn setup(chip: &mut Pokey, ctl: u8, f: [(u8, u8); 4]) {
        chip.write(8, ctl);
        for (i, (audf, audc)) in f.iter().enumerate() {
            chip.write(i as u16 * 2, *audf);
            chip.write(i as u16 * 2 + 1, *audc);
        }
        chip.write(9, 0);
    }

    #[test]
    fn poly_periods() {
        fn period<T: Copy + PartialEq>(start: T, next: impl Fn(T) -> T) -> u32 {
            let mut s = next(start);
            let mut n = 1;
            while s != start {
                s = next(s);
                n += 1;
            }
            n
        }
        assert_eq!(period(0xFu8, poly4_next), 15);
        assert_eq!(period(0x1Fu8, poly5_next), 31);
        assert_eq!(period(0x1FFu16, poly9_next), 511);
        assert_eq!(period(0x1FFFFu32, poly17_next), 131071);
        // The first states from power-on (Limoniter's registers).
        let mut s = 0x1FFFFu32;
        let mut firsts = Vec::new();
        for _ in 0..4 {
            s = poly17_next(s);
            firsts.push(s);
        }
        assert_eq!(firsts[0], 0x0FFFF);
    }

    #[test]
    fn pure_tone_frequencies() {
        for (ctl, f, want_div) in [(0u8, 10u8, 2.0 * 11.0), (1, 3, 2.0 * 4.0), (0, 100, 2.0 * 101.0)] {
            let mut chip = Pokey::ntsc();
            setup(&mut chip, ctl, [(f, 0xAF), (0, 0), (0, 0), (0, 0)]);
            let out = render(&mut chip, 1.0, 48000);
            let want = chip.base_clock(ctl) / want_div;
            let got = frequency(&out[48000..], 48000);
            assert!(cents(got, want) < 1.0, "ctl {ctl} f {f}: want {want} got {got}");
        }
    }

    #[test]
    fn fast_clock_channel() {
        // Channel 1 on 1.79 MHz: period AUDF + 4 clock ticks.
        let mut chip = Pokey::ntsc();
        setup(&mut chip, 0x40, [(96, 0xAF), (0, 0), (0, 0), (0, 0)]);
        let out = render(&mut chip, 1.0, 48000);
        let want = f64::from(NTSC_CLOCK) / (2.0 * 100.0);
        assert!(cents(frequency(&out[48000..], 48000), want) < 1.0);
    }

    #[test]
    fn sixteen_bit_pairs() {
        // Channels 1+2 at the base clock: AUDF16 + 1; channels 3+4 at 1.79 MHz: AUDF16 + 7.
        let mut chip = Pokey::ntsc();
        setup(&mut chip, 0x10, [(0x20, 0), (0x01, 0xAF), (0, 0), (0, 0)]);
        let out = render(&mut chip, 1.0, 48000);
        let want = chip.base_clock(0x10) / (2.0 * (256.0 + 32.0 + 1.0));
        assert!(cents(frequency(&out[48000..], 48000), want) < 1.0);
        let mut chip = Pokey::ntsc();
        setup(&mut chip, 0x28, [(0, 0), (0, 0), (0x40, 0), (0x01, 0xAF)]);
        let out = render(&mut chip, 1.0, 48000);
        let want = f64::from(NTSC_CLOCK) / (2.0 * (256.0 + 64.0 + 7.0));
        assert!(cents(frequency(&out[48000..], 48000), want) < 1.0);
    }

    #[test]
    fn pal_clock_differs() {
        let mut chip = Pokey::pal();
        setup(&mut chip, 0, [(10, 0xAF), (0, 0), (0, 0), (0, 0)]);
        let out = render(&mut chip, 1.0, 48000);
        let want = f64::from(PAL_CLOCK) / 28.0 / 22.0;
        assert!(cents(frequency(&out[48000..], 48000), want) < 1.0);
    }

    #[test]
    fn volume_only_and_levels() {
        let mut chip = Pokey::ntsc();
        setup(&mut chip, 0, [(0, 0x1F), (0, 0), (0, 0), (0, 0)]);
        assert_eq!(chip.levels()[0], 1.0);
        let out = render(&mut chip, 0.5, 48000);
        // A constant level has no AC part after the DC block: the tail is silent.
        assert!(out[out.len() - 100..].iter().all(|s| s.abs() < 0.01));
        // The first samples carry the step.
        assert!(out.iter().any(|s| s.abs() > 0.05));
    }

    #[test]
    fn silent_when_off_and_no_clipping() {
        let mut chip = Pokey::ntsc();
        assert!(render(&mut chip, 0.2, 44100).iter().all(|&s| s == 0.0));
        setup(&mut chip, 0, [(1, 0xAF), (2, 0xAF), (3, 0xAF), (5, 0xAF)]);
        let out = render(&mut chip, 0.5, 44100);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(out.iter().any(|s| s.abs() > 0.1));
    }

    #[test]
    fn distortion_modes_make_noise() {
        for audc in [0x0Fu8, 0x2F, 0x4F, 0x6F, 0x8F, 0xCF] {
            let mut chip = Pokey::ntsc();
            setup(&mut chip, 0, [(3, audc), (0, 0), (0, 0), (0, 0)]);
            let out = render(&mut chip, 0.5, 48000);
            assert!(out.iter().any(|s| s.abs() > 0.05), "audc {audc:#x}");
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn high_pass_filter_removes_a_slow_tone() {
        // Channel 1 slow, channel 3 fast with the filter on: channel 1 becomes short pulses (less energy than without).
        let energy = |ctl: u8| {
            let mut chip = Pokey::ntsc();
            setup(&mut chip, ctl, [(200, 0xAF), (0, 0), (2, 0), (0, 0)]);
            let out = render(&mut chip, 0.5, 48000);
            out.iter().map(|s| f64::from(*s * *s)).sum::<f64>()
        };
        let plain = energy(0);
        let filtered = energy(0x04);
        assert!(filtered < plain * 0.8, "{filtered} vs {plain}");
    }

    #[test]
    fn stereo_two_pokeys_and_mid_render_write() {
        let mut chip = Pokey::ntsc_stereo();
        chip.write(0x00, 5);
        chip.write(0x01, 0xAF);
        chip.write(0x09, 0);
        let out = render(&mut chip, 0.2, 48000);
        assert!(out.iter().step_by(2).any(|s| s.abs() > 0.05));
        assert!(out.iter().skip(1).step_by(2).all(|&s| s == 0.0));
        // A volume write between two renders sounds from the first sample.
        let mut chip = Pokey::ntsc();
        chip.write(1, 0x1F);
        let _ = render(&mut chip, 0.1, 48000);
        chip.write(1, 0x1A);
        let mut buf = vec![0.0f32; 64];
        chip.render(&mut buf, 48000);
        assert!(buf.iter().any(|s| s.abs() > 0.001));
    }

    #[test]
    fn reset_silences() {
        let mut chip = Pokey::ntsc();
        setup(&mut chip, 0, [(3, 0xAF), (0, 0), (0, 0), (0, 0)]);
        chip.reset();
        assert!(chip.levels().iter().all(|&l| l == 0.0));
    }
}
