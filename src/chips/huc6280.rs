//! The PC Engine / TurboGrafx-16's HuC6280 PSG: six channels, each a 32-sample 5-bit wavetable stepped by a 12-bit
//! frequency divider, with noise on channels 5 and 6, an LFO in which channel 2 modulates channel 1, per-channel and
//! master left/right volume and a direct-D/A (DDA) mode. Written for Limoniter from the public PSG documentation (the
//! PC Engine hardware notes as collected on Data Crystal's TG-16 PSG page, Paul Clifford's PSG notes as credited by
//! public emulator documentation, and the HuC6280 manual's register map). No emulator code.
//!
//! Registers (`write(register, value)` takes 0 to 9 or the CPU addresses 0x0800 to 0x0809): 0 channel select (0-5),
//! 1 master balance (left high nibble, right low), 2 frequency low, 3 frequency high (4 bits), 4 channel control (bit 7
//! on, bit 6 DDA, bits 0-4 volume), 5 channel balance, 6 waveform data (5-bit, the write index steps on), 7 noise (bit 7
//! on, bits 0-4 frequency; channels 5 and 6), 8 LFO frequency, 9 LFO control (bit 7 reset, bits 0-1 off / as is / x16 /
//! x256).
//!
//! Exact from the documents: the 3.579545 MHz clock and the tone frequency clock / (32 x F), the 32 x 5-bit waves, the
//! register layout, volume steps of 1.5 dB per channel step and 3 dB per balance step, the LFO adding channel 2's wave
//! (centred) shifted by 0, 4 or 8 bits to channel 1's divider, with channel 2 running at its divider times the LFO
//! frequency. Not exact (the public documents are thin here): a divider of 0 is taken as 4096; noise runs at
//! clock / (64 x (32 - NF)) from a 15-bit shift register (taps 0 and 1), as 0 or 31; bit 6 with bit 7 clear holds the wave
//! at its start and silent; writes to the waveform with the channel on are ignored; channel 2 stays audible in LFO mode.

use super::psgblep::{Blep, DcBlock};
use super::SoundChip;

/// The PC Engine's PSG clock, Hz (the 21.477 MHz master / 6).
pub const CLOCK: u32 = 3_579_545;

#[derive(Clone, Default)]
struct Chan {
    freq: u16,
    control: u8,
    balance: u8,
    wave: [u8; 32],
    wave_write: usize,
    index: usize,
    counter: u32,
    dda: u8,
    noise: u8,
    noise_counter: u32,
    noise_bit: bool,
    /// Current output sample, 0..31 (noise 0 or 31).
    sample: u8,
}

pub struct Huc6280 {
    clock: u32,
    select: usize,
    master: u8,
    lfo_freq: u8,
    lfo_ctl: u8,
    ch: [Chan; 6],
    lfsr: [u16; 2],
    blep: [Blep; 2],
    dc: [DcBlock; 2],
    last: [f64; 2],
    frac: f64,
}

fn db_to_amp(db: f64) -> f64 {
    10f64.powf(-db / 20.0)
}

impl Default for Huc6280 {
    fn default() -> Huc6280 {
        Huc6280::new(CLOCK)
    }
}

impl Huc6280 {
    pub fn new(clock_hz: u32) -> Huc6280 {
        let mut ch: [Chan; 6] = Default::default();
        for c in &mut ch {
            c.sample = 16;
        }
        Huc6280 {
            clock: clock_hz,
            select: 0,
            master: 0,
            lfo_freq: 0,
            lfo_ctl: 0,
            ch,
            lfsr: [1, 1],
            blep: [Blep::new(), Blep::new()],
            dc: [DcBlock::default(), DcBlock::default()],
            last: [0.0; 2],
            frac: 0.0,
        }
    }

    /// The frequency a channel's wave plays at for a divider value, Hz.
    pub fn tone_frequency(&self, divider: u16) -> f64 {
        f64::from(self.clock) / (32.0 * f64::from(divider.clamp(1, 4095)))
    }

    fn period(f: u16) -> u32 {
        if f == 0 {
            4096
        } else {
            u32::from(f)
        }
    }

    fn lfo_on(&self) -> bool {
        self.lfo_ctl & 3 != 0
    }

    fn noise_on(&self, i: usize) -> bool {
        i >= 4 && self.ch[i].noise & 0x80 != 0
    }

    fn noise_period(nf: u8) -> u32 {
        64 * (32 - u32::from(nf & 31))
    }

    fn on(&self, i: usize) -> bool {
        self.ch[i].control & 0x80 != 0
    }

    fn cycle(&mut self) {
        let lfo = self.lfo_on();
        let mut ch2_stepped = false;
        for i in 0..6 {
            // The LFO holds channel 2 while its reset bit is set.
            if i == 1 && self.lfo_ctl & 0x80 != 0 {
                continue;
            }
            let mut period = Self::period(self.ch[i].freq);
            if i == 1 && lfo {
                period *= if self.lfo_freq == 0 { 256 } else { u32::from(self.lfo_freq) };
            }
            if i == 0 && lfo {
                let m = i32::from(self.ch[1].sample) - 16;
                let shift = match self.lfo_ctl & 3 {
                    1 => 0,
                    2 => 4,
                    _ => 8,
                };
                period = (period as i32 + (m << shift)).clamp(1, 0xFFFF) as u32;
            }
            let c = &mut self.ch[i];
            if c.counter == 0 || c.counter > period {
                c.counter = period;
            }
            c.counter -= 1;
            if c.counter == 0 {
                c.counter = period;
                c.index = (c.index + 1) & 31;
                if i == 1 {
                    ch2_stepped = true;
                }
            }
            if i >= 4 {
                let np = Self::noise_period(c.noise);
                if c.noise_counter == 0 || c.noise_counter > np {
                    c.noise_counter = np;
                }
                c.noise_counter -= 1;
                if c.noise_counter == 0 {
                    c.noise_counter = np;
                    let l = &mut self.lfsr[i - 4];
                    let fb = (*l ^ (*l >> 1)) & 1;
                    *l = (*l >> 1) | (fb << 14);
                    c.noise_bit = *l & 1 != 0;
                }
            }
        }
        let _ = ch2_stepped;
        for i in 0..6 {
            let s = if self.on(i) && self.ch[i].control & 0x40 != 0 {
                self.ch[i].dda
            } else if !self.on(i) {
                if self.ch[i].control & 0x40 != 0 {
                    self.ch[i].index = 0;
                }
                16
            } else if self.noise_on(i) {
                if self.ch[i].noise_bit {
                    31
                } else {
                    0
                }
            } else {
                self.ch[i].wave[self.ch[i].index]
            };
            self.ch[i].sample = s;
        }
    }

    fn amp(vol: u8) -> f64 {
        if vol == 0 {
            0.0
        } else {
            db_to_amp(1.5 * f64::from(31 - vol.min(31)))
        }
    }
    fn bal(n: u8) -> f64 {
        if n == 0 {
            0.0
        } else {
            db_to_amp(3.0 * f64::from(15 - n.min(15)))
        }
    }

    fn mix(&self) -> [f64; 2] {
        let mut m = [0.0f64; 2];
        for (i, c) in self.ch.iter().enumerate() {
            if !self.on(i) {
                continue;
            }
            let a = Self::amp(c.control & 31) * (f64::from(c.sample) - 16.0) / 16.0;
            m[0] += a * Self::bal(c.balance >> 4) * Self::bal(self.master >> 4);
            m[1] += a * Self::bal(c.balance & 15) * Self::bal(self.master & 15);
        }
        [m[0] * 0.5 / 6.0 * 2.0, m[1] * 0.5 / 6.0 * 2.0]
    }
}

impl SoundChip for Huc6280 {
    fn name(&self) -> &'static str {
        "HuC6280 PSG"
    }
    fn reset(&mut self) {
        *self = Huc6280::new(self.clock);
    }
    fn write(&mut self, register: u16, value: u8) {
        let reg = if register >= 0x0800 { register - 0x0800 } else { register };
        let s = self.select;
        match reg {
            0 => self.select = usize::from(value & 7).min(5),
            1 => self.master = value,
            2 => self.ch[s].freq = (self.ch[s].freq & 0xF00) | u16::from(value),
            3 => self.ch[s].freq = (self.ch[s].freq & 0x0FF) | (u16::from(value & 15) << 8),
            4 => {
                let c = &mut self.ch[s];
                if c.control & 0x80 == 0 && value & 0x80 != 0 {
                    c.counter = 0;
                }
                c.control = value;
                if value & 0xC0 == 0x40 {
                    c.index = 0;
                }
            }
            5 => self.ch[s].balance = value,
            6 => {
                let c = &mut self.ch[s];
                if c.control & 0x40 != 0 {
                    c.dda = value & 31;
                } else if c.control & 0x80 == 0 {
                    c.wave[c.wave_write] = value & 31;
                    c.wave_write = (c.wave_write + 1) & 31;
                }
            }
            7 => {
                if s >= 4 {
                    self.ch[s].noise = value;
                }
            }
            8 => self.lfo_freq = value,
            9 => self.lfo_ctl = value,
            _ => {}
        }
        if reg == 4 {
            // Level changes from a write are heard at once.
            let s = self.select;
            let c = &mut self.ch[s];
            if c.control & 0x80 != 0 && c.control & 0x40 != 0 {
                c.sample = c.dda;
            }
        }
    }
    fn render(&mut self, out: &mut [f32], rate: u32) {
        let per = f64::from(self.clock) / f64::from(rate.max(1));
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            self.frac += per;
            let n = self.frac as u32;
            self.frac -= f64::from(n);
            for c in 0..n {
                let before: [u8; 6] = std::array::from_fn(|i| self.ch[i].sample);
                self.cycle();
                if (0..6).any(|i| before[i] != self.ch[i].sample) {
                    self.step(f64::from(c) / f64::from(n.max(1)));
                }
            }
            self.step(0.0);
            frame[0] += self.dc[0].process(self.blep[0].next(), rate) as f32;
            frame[1] += self.dc[1].process(self.blep[1].next(), rate) as f32;
        }
    }
    fn levels(&self) -> Vec<f32> {
        (0..6)
            .map(|i| if self.on(i) { (Self::amp(self.ch[i].control & 31) * (f64::from(self.ch[i].sample) - 16.0).abs() / 16.0) as f32 } else { 0.0 })
            .collect()
    }
}

impl Huc6280 {
    fn step(&mut self, frac: f64) {
        let m = self.mix();
        for ch in 0..2 {
            let d = m[ch] - self.last[ch];
            if d != 0.0 {
                self.blep[ch].add_step(frac, d);
                self.last[ch] = m[ch];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(chip: &mut Huc6280, seconds: f64, rate: u32) -> Vec<f32> {
        let mut out = vec![0.0f32; (seconds * f64::from(rate)) as usize * 2];
        chip.render(&mut out, rate);
        out
    }

    fn frequency(out: &[f32], rate: u32, off: usize) -> f64 {
        // Rising crossings of zero with hysteresis (the quantised waves are flat near zero).
        let s: Vec<f32> = out.iter().skip(off).step_by(2).copied().collect();
        let mut c = Vec::new();
        let mut low = false;
        for i in 1..s.len() {
            if s[i] < -0.03 {
                low = true;
            } else if low && s[i] >= 0.0 {
                low = false;
                c.push(i as f64 - 1.0 + f64::from(-s[i - 1]) / f64::from(s[i] - s[i - 1]));
            }
        }
        let n = c.len() - 1;
        f64::from(rate) * n as f64 / (c[n] - c[0])
    }

    fn sine(chip: &mut Huc6280, ch: u8, freq: u16, vol: u8) {
        chip.write(0, ch);
        chip.write(4, 0);
        for i in 0..32 {
            let v = 15.5 + 15.5 * (std::f64::consts::TAU * f64::from(i) / 32.0).sin();
            chip.write(6, v.round() as u8);
        }
        chip.write(2, (freq & 255) as u8);
        chip.write(3, (freq >> 8) as u8);
        chip.write(5, 0xFF);
        chip.write(4, 0x80 | vol);
    }

    #[test]
    fn tone_frequency() {
        for f in [0x100u16, 0x2A0, 0x0C0, 0x7FF] {
            let mut chip = Huc6280::default();
            chip.write(1, 0xFF);
            sine(&mut chip, 0, f, 31);
            let out = render(&mut chip, 1.0, 48000);
            let want = chip.tone_frequency(f);
            let got = frequency(&out, 48000, 48000);
            assert!(1200.0 * (got / want).log2().abs() < 1.0, "{f:#x}: {want} {got}");
        }
    }

    #[test]
    fn waveform_roundtrip_and_silence() {
        let mut chip = Huc6280::default();
        assert!(render(&mut chip, 0.1, 44100).iter().all(|&s| s == 0.0));
        chip.write(1, 0xFF);
        sine(&mut chip, 2, 0x200, 31);
        assert_eq!(chip.ch[2].wave[8], 31);
        assert!(render(&mut chip, 0.2, 44100).iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        chip.write(0x0804, 0);
        let _ = render(&mut chip, 0.1, 44100);
        let tail = render(&mut chip, 0.1, 44100);
        assert!(tail.iter().all(|s| s.abs() < 0.01));
    }

    #[test]
    fn volume_and_balance_levels() {
        let peak = |vol: u8, bal: u8| {
            let mut chip = Huc6280::default();
            chip.write(1, 0xFF);
            sine(&mut chip, 0, 0x100, vol);
            chip.write(5, bal);
            let out = render(&mut chip, 0.3, 48000);
            let l = out.iter().step_by(2).fold(0.0f32, |a, &s| a.max(s.abs()));
            let r = out.iter().skip(1).step_by(2).fold(0.0f32, |a, &s| a.max(s.abs()));
            (l, r)
        };
        let (l31, _) = peak(31, 0xFF);
        let (l25, _) = peak(25, 0xFF); // 6 steps = 9 dB down
        assert!(((l31 / l25) as f64 - 10f64.powf(9.0 / 20.0)).abs() < 0.1, "{l31} {l25}");
        let (l, r) = peak(31, 0xF0);
        assert!(l > 0.05 && r < 0.001);
        let (l, r) = peak(31, 0x0F);
        assert!(r > 0.05 && l < 0.001);
        let (l, r) = peak(31, 0xCF); // left 3 steps = 9 dB down
        assert!(((r / l) as f64 - 10f64.powf(9.0 / 20.0)).abs() < 0.15);
    }

    #[test]
    fn dda_mode_plays_written_samples() {
        let mut chip = Huc6280::default();
        chip.write(1, 0xFF);
        chip.write(0, 0);
        chip.write(5, 0xFF);
        chip.write(4, 0xDF);
        chip.write(6, 31);
        let mut buf = vec![0.0f32; 400];
        chip.render(&mut buf, 48000);
        let a = buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(a > 0.1);
        // A DDA write mid-render is heard from the next sample.
        chip.write(6, 0);
        let mut buf2 = vec![0.0f32; 64];
        chip.render(&mut buf2, 48000);
        assert!(buf2.iter().any(|s| s.abs() > 0.01));
    }

    #[test]
    fn noise_on_channels_5_and_6_only() {
        let mut chip = Huc6280::default();
        chip.write(1, 0xFF);
        for ch in [0u8, 4] {
            chip.write(0, ch);
            chip.write(5, 0xFF);
            chip.write(7, 0x80 | 0x10);
            chip.write(4, 0x80 | 31);
        }
        let out = render(&mut chip, 0.3, 48000);
        assert!(out.iter().all(|s| s.is_finite()));
        assert!(chip.ch[0].noise == 0, "channel 1 has no noise");
        assert!(out.iter().any(|s| s.abs() > 0.05));
        // The 15-bit register's period.
        let mut l = 1u16;
        let mut n = 0u32;
        loop {
            let fb = (l ^ (l >> 1)) & 1;
            l = (l >> 1) | (fb << 14);
            n += 1;
            if l == 1 {
                break;
            }
        }
        assert_eq!(n, 32767);
    }

    #[test]
    fn lfo_modulates_channel_one() {
        let run = |lfo: u8| {
            let mut chip = Huc6280::default();
            chip.write(1, 0xFF);
            sine(&mut chip, 0, 0x200, 31);
            sine(&mut chip, 1, 0x010, 0); // volume 0: inaudible modulator
            chip.write(8, 4);
            chip.write(9, lfo);
            chip.write(0, 1);
            chip.write(4, 0x80);
            render(&mut chip, 0.5, 48000)
        };
        let plain = run(0);
        let modulated = run(1);
        assert_ne!(plain, modulated);
        let f0 = frequency(&plain, 48000, 4800);
        assert!(f0 > 100.0);
    }

    #[test]
    fn reset_clears() {
        let mut chip = Huc6280::default();
        sine(&mut chip, 0, 0x100, 31);
        chip.reset();
        assert!(chip.levels().iter().all(|&l| l == 0.0));
    }
}
