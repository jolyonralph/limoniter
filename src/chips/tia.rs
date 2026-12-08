//! The Atari 2600's TIA sound: two channels, each AUDCx (4-bit waveform control), AUDFx (5-bit divider) and AUDVx
//! (4-bit volume), written for Limoniter from the Stella Programmer's Guide's audio section and public notes on the
//! chip's polynomial counters. No emulator code.
//!
//! Exact from the documents: the audio clock (the colour clock / 114: 31 399 Hz NTSC, 31 112 Hz PAL), the divider
//! (AUDF + 1), the waveform controls' set (silent, 4-bit, 5-bit and 9-bit polynomials, divide by 2, 6, 31 and 93
//! pure tones), the polynomials' periods (15, 31 and 511) and the volume's 16 linear steps.
//! Not exact: which polynomial sequence phase the counters power up in and the feedback taps are Limoniter's
//! choice of maximal-length registers (x^4+x+1, x^5+x^2+1, x^9+x^4+1) with the periods the TIA has; the divide-by-31
//! pattern is 18 low then 13 high; and the gated modes (2, 3, 7, 15) clock their second stage when the first's
//! output is high. Real hardware's sequence for those may be a rotation or reflection of these.

use super::psgblep::{Blep, DcBlock};
use super::SoundChip;

/// The NTSC colour clock, Hz (the audio clock is this / 114).
pub const NTSC_CLOCK: u32 = 3_579_545;
/// The PAL colour clock, Hz.
pub const PAL_CLOCK: u32 = 3_546_894;

const GAIN: f64 = 0.25;

/// The 4-bit polynomial counter's next state (period 15).
pub fn poly4_next(s: u8) -> u8 {
    let fb = (s ^ (s >> 1)) & 1;
    (s >> 1) | (fb << 3)
}
/// The 5-bit polynomial counter's next state (period 31).
pub fn poly5_next(s: u8) -> u8 {
    let fb = (s ^ (s >> 2)) & 1;
    (s >> 1) | (fb << 4)
}
/// The 9-bit polynomial counter's next state (period 511).
pub fn poly9_next(s: u16) -> u16 {
    let fb = (s ^ (s >> 4)) & 1;
    (s >> 1) | (fb << 8)
}

#[derive(Clone)]
struct Channel {
    audc: u8,
    audf: u8,
    audv: u8,
    divider: u8,
    p4: u8,
    p5: u8,
    p9: u16,
    /// Position in the divide-by-31 pattern, and the sub-count for the /3 stages.
    idx31: u8,
    sub3: u8,
    out: bool,
}

impl Channel {
    fn new() -> Channel {
        Channel { audc: 0, audf: 0, audv: 0, divider: 0, p4: 0xF, p5: 0x1F, p9: 0x1FF, idx31: 0, sub3: 0, out: true }
    }

    fn div31_high(&self) -> bool {
        self.idx31 >= 18
    }

    fn step_div31(&mut self) {
        self.idx31 = (self.idx31 + 1) % 31;
    }

    fn step_div3_toggle(&mut self) {
        self.sub3 += 1;
        if self.sub3 >= 3 {
            self.sub3 = 0;
            self.out = !self.out;
        }
    }

    /// The audio clock ticks: the divider counts, and on reaching its end the pattern generator steps.
    fn tick(&mut self) {
        if self.divider > 0 {
            self.divider -= 1;
            return;
        }
        self.divider = self.audf;
        match self.audc & 15 {
            0 | 11 => self.out = true,
            1 => {
                self.p4 = poly4_next(self.p4);
                self.out = self.p4 & 1 != 0;
            }
            2 => {
                self.step_div31();
                if self.div31_high() {
                    self.p4 = poly4_next(self.p4);
                }
                self.out = self.p4 & 1 != 0;
            }
            3 => {
                self.p5 = poly5_next(self.p5);
                if self.p5 & 1 != 0 {
                    self.p4 = poly4_next(self.p4);
                }
                self.out = self.p4 & 1 != 0;
            }
            4 | 5 => self.out = !self.out,
            6 | 10 => {
                self.step_div31();
                self.out = self.div31_high();
            }
            7 => {
                self.p5 = poly5_next(self.p5);
                if self.p5 & 1 != 0 {
                    self.out = !self.out;
                }
            }
            8 => {
                self.p9 = poly9_next(self.p9);
                self.out = self.p9 & 1 != 0;
            }
            9 => {
                self.p5 = poly5_next(self.p5);
                self.out = self.p5 & 1 != 0;
            }
            12 | 13 => self.step_div3_toggle(),
            14 => {
                self.sub3 += 1;
                if self.sub3 >= 3 {
                    self.sub3 = 0;
                    self.step_div31();
                }
                self.out = self.div31_high();
            }
            _ => {
                self.p5 = poly5_next(self.p5);
                if self.p5 & 1 != 0 {
                    self.step_div3_toggle();
                }
            }
        }
    }

    fn level(&self) -> f64 {
        if self.out { f64::from(self.audv & 15) / 15.0 } else { 0.0 }
    }
}

pub struct Tia {
    audio_clock: f64,
    ch: [Channel; 2],
    tick_time: f64,
    pushed: [f64; 2],
    blep: Blep,
    dc: DcBlock,
}

impl Tia {
    /// `clock_hz` is the colour clock (`NTSC_CLOCK` or `PAL_CLOCK`).
    pub fn new(clock_hz: u32) -> Tia {
        Tia { audio_clock: f64::from(clock_hz.max(1)) / 114.0, ch: [Channel::new(), Channel::new()], tick_time: 0.0, pushed: [0.0; 2], blep: Blep::new(), dc: DcBlock::default() }
    }

    pub fn ntsc() -> Tia {
        Tia::new(NTSC_CLOCK)
    }

    pub fn pal() -> Tia {
        Tia::new(PAL_CLOCK)
    }

    /// The audio clock in Hz.
    pub fn audio_clock(&self) -> f64 {
        self.audio_clock
    }

    fn sync(&mut self, frac: f64) {
        for v in 0..2 {
            let t = self.ch[v].level();
            let d = t - self.pushed[v];
            if d != 0.0 {
                self.blep.add_step(frac, d);
                self.pushed[v] = t;
            }
        }
    }
}

impl SoundChip for Tia {
    fn name(&self) -> &'static str {
        "TIA"
    }

    fn reset(&mut self) {
        self.ch = [Channel::new(), Channel::new()];
        self.tick_time = 0.0;
        self.pushed = [0.0; 2];
        self.blep.reset();
    }

    /// Registers as the 2600's addresses number them: 0x15 AUDC0, 0x16 AUDC1, 0x17 AUDF0, 0x18 AUDF1, 0x19 AUDV0,
    /// 0x1A AUDV1; also accepted as 0 to 5 in the same order.
    fn write(&mut self, register: u16, value: u8) {
        let r = if register >= 0x15 { register - 0x15 } else { register };
        match r {
            0 | 1 => self.ch[usize::from(r)].audc = value & 15,
            2 | 3 => {
                let c = &mut self.ch[usize::from(r - 2)];
                c.audf = value & 31;
            }
            4 | 5 => self.ch[usize::from(r - 4)].audv = value & 15,
            _ => {}
        }
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        let tick_len = 1.0 / self.audio_clock;
        let sample_len = 1.0 / f64::from(rate.max(1));
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            self.sync(0.0);
            let mut t = self.tick_time;
            while t < sample_len {
                self.ch[0].tick();
                self.ch[1].tick();
                self.sync(t / sample_len);
                t += tick_len;
            }
            self.tick_time = t - sample_len;
            let raw = self.blep.next();
            let s = (self.dc.process(raw, rate) * GAIN) as f32;
            frame[0] += s;
            frame[1] += s;
        }
    }

    fn levels(&self) -> Vec<f32> {
        self.ch.iter().map(|c| f32::from(c.audv & 15) / 15.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(chip: &mut Tia, seconds: f64, rate: u32) -> Vec<f32> {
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

    #[test]
    fn pure_tone_frequencies() {
        // AUDC 4: audio clock / (2 (f+1)); AUDC 12: / (6 (f+1)); AUDC 6: / (31 (f+1)); AUDC 14: / (93 (f+1)).
        for (audc, div, f) in [(4u8, 2.0, 5u8), (4, 2.0, 20), (12, 6.0, 3), (6, 31.0, 0), (14, 93.0, 0), (6, 31.0, 1)] {
            let mut chip = Tia::ntsc();
            chip.write(0x15, audc);
            chip.write(0x17, f);
            chip.write(0x19, 15);
            let out = render(&mut chip, 1.0, 48000);
            let want = chip.audio_clock() / (div * (f64::from(f) + 1.0));
            let got = frequency(&out[48000..], 48000);
            assert!(1200.0 * (got / want).log2().abs() < 1.0, "audc {audc} f {f}: want {want} got {got}");
        }
    }

    #[test]
    fn audio_clock_is_the_colour_clock_over_114() {
        assert!((Tia::ntsc().audio_clock() - 31399.5).abs() < 0.1);
        assert!((Tia::pal().audio_clock() - 31113.1).abs() < 0.1);
    }

    #[test]
    fn polynomial_periods() {
        let (mut s, mut n) = (0xFu8, 0);
        loop { s = poly4_next(s); n += 1; if s == 0xF { break; } }
        assert_eq!(n, 15);
        let (mut s, mut n) = (0x1Fu8, 0);
        loop { s = poly5_next(s); n += 1; if s == 0x1F { break; } }
        assert_eq!(n, 31);
        let (mut s, mut n) = (0x1FFu16, 0);
        loop { s = poly9_next(s); n += 1; if s == 0x1FF { break; } }
        assert_eq!(n, 511);
        // The first 4-bit outputs from the all-ones start.
        let mut s = 0xFu8;
        let bits: Vec<u8> = (0..15).map(|_| { s = poly4_next(s); s & 1 }).collect();
        assert_eq!(bits.iter().filter(|b| **b == 1).count(), 8); // maximal length: 8 ones, 7 zeros
    }

    #[test]
    fn noise_mode_sounds_and_volume_is_linear() {
        let peak = |v: u8| {
            let mut chip = Tia::ntsc();
            chip.write(0x16, 4);
            chip.write(0x18, 7);
            chip.write(0x1A, v);
            let out = render(&mut chip, 0.5, 44100);
            out[22050..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
        };
        let (a, b) = (peak(15), peak(5));
        assert!((f64::from(b / a) - 5.0 / 15.0).abs() < 0.03, "{a} {b}");
        let mut chip = Tia::ntsc();
        chip.write(0x15, 8);
        chip.write(0x19, 15);
        let out = render(&mut chip, 0.5, 44100);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(out.iter().any(|s| s.abs() > 0.05));
    }

    #[test]
    fn silent_when_off_and_write_takes_effect() {
        let mut chip = Tia::ntsc();
        chip.write(0x15, 4);
        let out = render(&mut chip, 0.5, 44100);
        assert!(out.iter().all(|s| s.abs() < 1e-5));
        chip.write(0x19, 15);
        let b = render(&mut chip, 0.01, 44100);
        assert!(b.iter().any(|s| s.abs() > 0.01));
        chip.write(0x19, 0);
        let _ = render(&mut chip, 0.6, 44100);
        let c = render(&mut chip, 0.1, 44100);
        assert!(c.iter().all(|s| s.abs() < 1e-5));
    }
}
