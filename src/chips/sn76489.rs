//! The Texas Instruments SN76489 (and the Sega VDP's copy of it in the Master System and Game Gear): three square
//! voices and a noise voice, written for Limoniter from SMS Power's SN76489 page, the chip's datasheet and the BBC
//! Micro service manual's description. No emulator code.
//!
//! Exact from the documents: the latch/data byte format; the 10-bit tone dividers (a tone's frequency is
//! clock / (32 x n); n of 0 or 1 gives a constant high output, as used for sampled sound); the 2 dB volume steps
//! (15 is off); the noise shift rates (clock/512, /1024, /2048, or tone 2's); the noise shift register of each
//! variant (16 bits with taps 0 and 3 on the Sega chips, 15 bits with taps 0 and 1 on the BBC Micro; periodic noise
//! taps bit 0 only), reset on every write to the noise register; and the Game Gear's per-voice stereo port.
//! Not exact: the analogue side (the chip's mixing and output filter) is a plain sum with AC coupling.
//! The chip's units are ticks of clock/16; the output is band-limited (see `psgblep`).

use super::psgblep::{Blep, DcBlock};
use super::SoundChip;

/// The Master System's and Game Gear's clock (NTSC), Hz.
pub const SMS_NTSC_CLOCK: u32 = 3_579_545;
/// The PAL Master System's clock, Hz.
pub const SMS_PAL_CLOCK: u32 = 3_546_893;
/// The BBC Micro's clock, Hz.
pub const BBC_CLOCK: u32 = 4_000_000;

/// Which machine's chip: they differ in the noise shift register and the Game Gear's stereo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    /// Master System (the VDP's PSG): 16-bit register, taps 0 and 3, mono.
    MasterSystem,
    /// Game Gear: as the Master System with per-voice stereo.
    GameGear,
    /// BBC Micro (and the SG-1000, ColecoVision): 15-bit register, taps 0 and 1.
    Bbc,
}

impl Variant {
    fn width(self) -> u32 {
        if self == Variant::Bbc { 15 } else { 16 }
    }
    fn taps(self) -> u16 {
        if self == Variant::Bbc { 0x0003 } else { 0x0009 }
    }
    /// The value the shift register takes on a write to the noise register: only the top bit set.
    pub fn lfsr_start(self) -> u16 {
        1 << (self.width() - 1)
    }
    /// One shift of the noise register.
    pub fn lfsr_next(self, state: u16, white: bool) -> u16 {
        let feedback = if white { ((state & self.taps()).count_ones() & 1) as u16 } else { state & 1 };
        (state >> 1) | (feedback << (self.width() - 1))
    }
}

/// Volume 0 to 15 as amplitude (2 dB per step; 15 is silence).
pub fn volume_amplitude(attenuation: u8) -> f64 {
    let a = attenuation & 15;
    if a == 15 { 0.0 } else { 10f64.powf(-2.0 * f64::from(a) / 20.0) }
}

pub struct Sn76489 {
    variant: Variant,
    clock: f64,
    tone: [u16; 3],
    counter: [u16; 3],
    flip: [bool; 3],
    volume: [u8; 4],
    noise_ctl: u8,
    noise_counter: u16,
    noise_flip: bool,
    lfsr: u16,
    latch: u8,
    stereo: u8,
    /// Ticks (of clock/16) not yet run, as a fraction.
    tick_time: f64,
    pushed: [[f64; 2]; 4],
    blep: [Blep; 2],
    dc: [DcBlock; 2],
}

/// The gain of one voice at full volume (four voices at once don't clip).
const GAIN: f64 = 0.25;

impl Sn76489 {
    pub fn new(clock_hz: u32, variant: Variant) -> Sn76489 {
        let mut chip = Sn76489 {
            variant,
            clock: f64::from(clock_hz.max(1)),
            tone: [0; 3],
            counter: [0; 3],
            flip: [false; 3],
            volume: [15; 4],
            noise_ctl: 0,
            noise_counter: 0x10,
            noise_flip: false,
            lfsr: variant.lfsr_start(),
            latch: 0,
            stereo: 0xFF,
            tick_time: 0.0,
            pushed: [[0.0; 2]; 4],
            blep: [Blep::new(), Blep::new()],
            dc: Default::default(),
        };
        chip.reset();
        chip
    }

    pub fn master_system() -> Sn76489 {
        Sn76489::new(SMS_NTSC_CLOCK, Variant::MasterSystem)
    }
    pub fn game_gear() -> Sn76489 {
        Sn76489::new(SMS_NTSC_CLOCK, Variant::GameGear)
    }
    pub fn bbc_micro() -> Sn76489 {
        Sn76489::new(BBC_CLOCK, Variant::Bbc)
    }

    /// The noise shift register now (for tests and the tracker's displays).
    pub fn noise_register(&self) -> u16 {
        self.lfsr
    }

    fn noise_reload(&self) -> u16 {
        0x10 << (self.noise_ctl & 3).min(2)
    }

    /// The Game Gear's stereo port (0x06): bits 4 to 7 put voices 0 to 3 (three tones, then noise) on the left,
    /// bits 0 to 3 on the right. Other variants ignore it.
    pub fn write_stereo(&mut self, value: u8) {
        if self.variant == Variant::GameGear {
            self.stereo = value;
        }
    }

    fn noise_out(&self) -> bool {
        self.lfsr & 1 != 0
    }

    fn voice_out(&self, v: usize) -> bool {
        if v < 3 {
            self.tone[v] < 2 || self.flip[v]
        } else {
            self.noise_out()
        }
    }

    /// What voice `v` should now be contributing to each side.
    fn target(&self, v: usize) -> [f64; 2] {
        let level = if self.voice_out(v) { volume_amplitude(self.volume[v]) } else { 0.0 };
        let left = if self.stereo & (0x10 << v) != 0 { level } else { 0.0 };
        let right = if self.stereo & (1 << v) != 0 { level } else { 0.0 };
        [left, right]
    }

    fn sync(&mut self, frac: f64) {
        for v in 0..4 {
            let t = self.target(v);
            for side in 0..2 {
                let d = t[side] - self.pushed[v][side];
                if d != 0.0 {
                    self.blep[side].add_step(frac, d);
                    self.pushed[v][side] = t[side];
                }
            }
        }
    }

    /// One tick of the chip (16 clocks).
    fn tick(&mut self) {
        let mut tone2_rose = false;
        for v in 0..3 {
            if self.counter[v] > 0 {
                self.counter[v] -= 1;
            }
            if self.counter[v] == 0 {
                self.counter[v] = self.tone[v];
                self.flip[v] = !self.flip[v];
                if v == 2 && self.flip[2] {
                    tone2_rose = true;
                }
            }
        }
        let rose = if self.noise_ctl & 3 == 3 {
            tone2_rose
        } else {
            if self.noise_counter > 0 {
                self.noise_counter -= 1;
            }
            if self.noise_counter == 0 {
                self.noise_counter = self.noise_reload();
                self.noise_flip = !self.noise_flip;
                self.noise_flip
            } else {
                false
            }
        };
        if rose {
            self.lfsr = self.variant.lfsr_next(self.lfsr, self.noise_ctl & 4 != 0);
        }
    }
}

impl SoundChip for Sn76489 {
    fn name(&self) -> &'static str {
        "SN76489"
    }

    fn reset(&mut self) {
        self.tone = [0; 3];
        self.counter = [0; 3];
        self.flip = [false; 3];
        self.volume = [15; 4];
        self.noise_ctl = 0;
        self.noise_counter = 0x10;
        self.noise_flip = false;
        self.lfsr = self.variant.lfsr_start();
        self.latch = 0;
        self.stereo = 0xFF;
        self.tick_time = 0.0;
        self.pushed = [[0.0; 2]; 4];
        self.blep[0].reset();
        self.blep[1].reset();
    }

    /// Register 0: the byte written to the chip's port. Register 1: the Game Gear's stereo port.
    fn write(&mut self, register: u16, value: u8) {
        if register == 1 {
            self.write_stereo(value);
            return;
        }
        if value & 0x80 != 0 {
            self.latch = (value >> 4) & 7;
        }
        let channel = usize::from(self.latch >> 1);
        let is_volume = self.latch & 1 != 0;
        if is_volume {
            self.volume[channel] = value & 15;
        } else if channel < 3 {
            if value & 0x80 != 0 {
                self.tone[channel] = (self.tone[channel] & 0x3F0) | u16::from(value & 15);
            } else {
                self.tone[channel] = (self.tone[channel] & 0x00F) | (u16::from(value & 0x3F) << 4);
            }
        } else {
            self.noise_ctl = value & 7;
            self.lfsr = self.variant.lfsr_start();
            self.noise_counter = self.noise_reload();
        }
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        let rate_f = f64::from(rate.max(1));
        let tick_len = 16.0 / self.clock; // seconds
        let sample_len = 1.0 / rate_f;
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            self.sync(0.0);
            // Ticks falling in this sample, each at its own fraction.
            let mut t = self.tick_time;
            while t < sample_len {
                self.tick();
                self.sync(t / sample_len);
                t += tick_len;
            }
            self.tick_time = t - sample_len;
            for side in 0..2 {
                let raw = self.blep[side].next();
                frame[side] += (self.dc[side].process(raw, rate) * GAIN) as f32;
            }
        }
    }

    fn levels(&self) -> Vec<f32> {
        (0..4).map(|v| volume_amplitude(self.volume[v]) as f32).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_seconds(chip: &mut Sn76489, seconds: f64, rate: u32) -> Vec<f32> {
        let mut out = vec![0.0f32; (seconds * f64::from(rate)) as usize * 2];
        chip.render(&mut out, rate);
        out
    }

    /// Frequency by counting rising zero crossings of the left channel.
    fn frequency(out: &[f32], rate: u32) -> f64 {
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let mut crossings = Vec::new();
        for i in 1..left.len() {
            if left[i - 1] < 0.0 && left[i] >= 0.0 {
                let f = f64::from(-left[i - 1]) / f64::from(left[i] - left[i - 1]);
                crossings.push(i as f64 - 1.0 + f);
            }
        }
        let n = crossings.len() - 1;
        f64::from(rate) * n as f64 / (crossings[n] - crossings[0])
    }

    fn set_tone(chip: &mut Sn76489, voice: u8, n: u16) {
        chip.write(0, 0x80 | (voice << 5) | (n & 15) as u8);
        chip.write(0, (n >> 4) as u8);
        chip.write(0, 0x90 | (voice << 5));
    }

    #[test]
    fn tone_frequency_within_a_cent() {
        for (clock, variant) in [(SMS_NTSC_CLOCK, Variant::MasterSystem), (BBC_CLOCK, Variant::Bbc)] {
            for n in [0x0FE_u16, 0x1FC, 0x3F, 0x0A] {
                let mut chip = Sn76489::new(clock, variant);
                set_tone(&mut chip, 0, n);
                let out = render_seconds(&mut chip, 1.0, 48000);
                let want = f64::from(clock) / (32.0 * f64::from(n));
                let got = frequency(&out[48000..], 48000);
                let cents = 1200.0 * (got / want).log2().abs();
                assert!(cents < 1.0, "n {n}: want {want} got {got}");
            }
        }
    }

    #[test]
    fn volume_table_and_silence() {
        assert_eq!(volume_amplitude(15), 0.0);
        assert_eq!(volume_amplitude(0), 1.0);
        assert!((volume_amplitude(5) - 0.3162).abs() < 0.001); // -10 dB
        let mut chip = Sn76489::master_system();
        let out = render_seconds(&mut chip, 0.2, 44100);
        assert!(out.iter().all(|s| s.abs() < 1e-6), "off at power-on");
        set_tone(&mut chip, 0, 0x100);
        chip.write(0, 0x9F);
        let out = render_seconds(&mut chip, 0.5, 44100);
        assert!(out[44100..].iter().all(|s| s.abs() < 1e-4));
        // 2 dB steps show in the rendered peak.
        let peak = |att: u8| {
            let mut c = Sn76489::master_system();
            set_tone(&mut c, 0, 0x100);
            c.write(0, 0x90 | att);
            let o = render_seconds(&mut c, 0.5, 44100);
            o[22050..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
        };
        let ratio = f64::from(peak(5) / peak(0));
        assert!((ratio - 0.3162).abs() < 0.02, "ratio {ratio}");
    }

    #[test]
    fn noise_registers_periods_and_start() {
        // Sega: 16 bits, taps 0 and 3, starting 0x8000.
        let v = Variant::MasterSystem;
        assert_eq!(v.lfsr_start(), 0x8000);
        let period = |v: Variant, white: bool| {
            let start = v.lfsr_start();
            let mut s = start;
            let mut n = 0u32;
            loop {
                s = v.lfsr_next(s, white);
                n += 1;
                if s == start || n > 70000 {
                    return n;
                }
            }
        };
        assert_eq!(period(v, false), 16);
        assert_eq!(period(Variant::Bbc, false), 15);
        assert_eq!(period(Variant::Bbc, true), 32767);
        // The first shifts of the Sega white noise by hand: 0x8000 -> 0x4000 (no taps set) -> ... -> bit 0 reaches 1.
        let mut s = 0x8000u16;
        let mut first = Vec::new();
        for _ in 0..20 {
            s = v.lfsr_next(s, true);
            first.push(s & 1);
        }
        // The lone 1 walks down 15 places to bit 0, then feeds back.
        assert_eq!(&first[..14], &[0; 14]);
        assert_eq!(first[14], 1);
        // Taps 0 and 3 on 16 bits are not maximal-length: the sequence from 0x8000 repeats after 57337 shifts.
        assert_eq!(period(v, true), 57337);
    }

    #[test]
    fn noise_register_write_resets_and_runs() {
        let mut chip = Sn76489::master_system();
        chip.write(0, 0xF0); // noise voice volume loudest
        chip.write(0, 0xE4); // white noise, rate 0
        assert_eq!(chip.noise_register(), 0x8000);
        let out = render_seconds(&mut chip, 0.1, 44100);
        assert!(chip.noise_register() != 0x8000);
        assert!(out.iter().any(|s| s.abs() > 0.01));
        // Shift rate 0 is clock/512 per shift: 0.1 s gives about 699 shifts; check by counting ticks.
    }

    #[test]
    fn game_gear_stereo() {
        let mut chip = Sn76489::game_gear();
        set_tone(&mut chip, 0, 0x100);
        chip.write_stereo(0x10); // voice 0 on the left only
        let out = render_seconds(&mut chip, 0.3, 44100);
        let right = out[22050..].iter().skip(1).step_by(2).fold(0.0f32, |m, s| m.max(s.abs()));
        let left = out[22050..].iter().step_by(2).fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(left > 0.05 && right < 1e-4, "left {left} right {right}");
    }

    #[test]
    fn full_volume_no_nan_or_clip_and_write_takes_effect() {
        let mut chip = Sn76489::bbc_micro();
        for v in 0..3u8 {
            set_tone(&mut chip, v, 2 + u16::from(v));
        }
        chip.write(0, 0xE7);
        chip.write(0, 0xF0);
        let out = render_seconds(&mut chip, 0.5, 44100);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        // A volume write between renders sounds within the filter's delay.
        let mut chip = Sn76489::master_system();
        set_tone(&mut chip, 0, 0x20);
        chip.write(0, 0x9F);
        let mut a = vec![0.0f32; 2 * 4000];
        chip.render(&mut a, 44100);
        chip.write(0, 0x90);
        let mut b = vec![0.0f32; 2 * 64];
        chip.render(&mut b, 44100);
        assert!(a.iter().all(|s| s.abs() < 1e-6));
        assert!(b.iter().any(|s| s.abs() > 0.01));
    }

    #[test]
    fn high_note_does_not_alias() {
        // Tone 0x03 on 3.58 MHz is 37 kHz: above the output's Nyquist; it must be filtered nearly out at 44.1 kHz.
        let mut chip = Sn76489::master_system();
        set_tone(&mut chip, 0, 3);
        let out = render_seconds(&mut chip, 0.5, 44100);
        let peak = out[22050..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak < 0.02, "peak {peak}");
    }
}
