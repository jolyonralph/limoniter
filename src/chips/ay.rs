//! The General Instrument AY-3-8910/8912 and Yamaha YM2149 (Spectrum 128, CPC, MSX, Atari ST, the Next's three):
//! a wrapper over the `aym` crate (MIT, from rustzx, itself derived from the ayumi library) that the Vectrex and the
//! Spectrum 128 already use, so no new emulation. The wrapper adds the machines' clocks, the stereo layouts, the
//! TurboSound set (the Next's three AYs, each with its own panning) and the `SoundChip` interface.
//!
//! What `aym` gives exactly: the 12-bit tone dividers (clock / (16 x n)), the 17-bit noise LFSR, the 16 envelope
//! shapes with their 32-step tables, the AY's and the YM's own volume DACs (the YM's finer 32-level table), and a
//! decimating filter for the band limit. The chip's two I/O ports (registers 14 and 15) make no sound and are ignored.
//!
//! Registers: `write(register, value)` takes `register & 0x0F` as the register in the selected AY and
//! `register >> 8` as the AY's number (0 to 2 on a TurboSound set; the Next's port 0xFFFD with 0xFF, 0xFE or 0xFD
//! selects them, `select` does the same). `aym` is built for a fixed output rate: a render at another rate rebuilds
//! the emulation and replays the registers (the envelope and counters restart).

use super::SoundChip;
use aym::{AyMode, AySample, AymBackend, AymPrecise, SoundChip as AymKind};

/// The Spectrum 128's AY clock (the Z80's 3.5469 MHz / 2), Hz.
pub const SPECTRUM_128_CLOCK: u32 = 1_773_400;
/// The Amstrad CPC's, Hz.
pub const CPC_CLOCK: u32 = 1_000_000;
/// The Atari ST's YM2149 clock, Hz.
pub const ATARI_ST_CLOCK: u32 = 2_000_000;
/// The MSX's, Hz.
pub const MSX_CLOCK: u32 = 1_789_773;
/// The ZX Spectrum Next's, Hz.
pub const NEXT_CLOCK: u32 = 1_750_000;

/// Which chip: they differ in the volume table (the YM has finer steps).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ay,
    Ym,
}

/// How voices A, B and C sit in the stereo field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stereo {
    Mono,
    /// A left, B centre, C right (the usual Spectrum 128 add-on's, and the Next's default).
    Abc,
    /// A left, B right, C centre.
    Acb,
    Bac,
    Bca,
    Cab,
    Cba,
}

impl Stereo {
    fn mode(self) -> AyMode {
        match self {
            Stereo::Mono => AyMode::Mono,
            Stereo::Abc => AyMode::ABC,
            Stereo::Acb => AyMode::ACB,
            Stereo::Bac => AyMode::BAC,
            Stereo::Bca => AyMode::BCA,
            Stereo::Cab => AyMode::CAB,
            Stereo::Cba => AyMode::CBA,
        }
    }
}

/// The level of one chip at full volume on all voices stays within about -6 dB.
const GAIN: f64 = 0.5;

struct Unit {
    stereo: Stereo,
    regs: [u8; 14],
    chip: AymPrecise,
}

pub struct Ay {
    kind: Kind,
    clock: u32,
    rate: u32,
    units: Vec<Unit>,
    selected: usize,
}

const BUILD_RATE: u32 = 44_100;

fn build(kind: Kind, stereo: Stereo, clock: u32, rate: u32) -> AymPrecise {
    let k = if kind == Kind::Ym { AymKind::YM } else { AymKind::AY };
    let mut chip = AymPrecise::new(k, stereo.mode(), clock as usize, rate as usize);
    chip.enable_dc_filter();
    chip
}

impl Ay {
    /// One AY or YM at `clock_hz`.
    pub fn new(kind: Kind, clock_hz: u32, stereo: Stereo) -> Ay {
        Ay::set(kind, clock_hz, &[stereo])
    }

    /// The Next's TurboSound: three AYs at `clock_hz`, each with its own stereo layout.
    pub fn turbosound(clock_hz: u32, stereo: [Stereo; 3]) -> Ay {
        Ay::set(Kind::Ay, clock_hz, &stereo)
    }

    fn set(kind: Kind, clock: u32, stereo: &[Stereo]) -> Ay {
        let units = stereo.iter().map(|&s| Unit { stereo: s, regs: [0; 14], chip: build(kind, s, clock, BUILD_RATE) }).collect();
        Ay { kind, clock, rate: BUILD_RATE, units, selected: 0 }
    }

    pub fn spectrum_128() -> Ay {
        Ay::new(Kind::Ay, SPECTRUM_128_CLOCK, Stereo::Abc)
    }

    /// How many AYs there are (1, or 3 for a TurboSound set).
    pub fn count(&self) -> usize {
        self.units.len()
    }

    /// Chooses which AY plain register writes (numbers below 0x100) reach, as the Next's chip-select does.
    pub fn select(&mut self, number: usize) {
        self.selected = number.min(self.units.len() - 1);
    }

    fn rebuild(&mut self, rate: u32) {
        for u in &mut self.units {
            u.chip = build(self.kind, u.stereo, self.clock, rate);
            for (r, &v) in u.regs.iter().enumerate() {
                u.chip.write_register(r as u8, v);
            }
        }
        self.rate = rate;
    }
}

impl SoundChip for Ay {
    fn name(&self) -> &'static str {
        match (self.kind, self.units.len()) {
            (Kind::Ym, _) => "YM2149",
            (Kind::Ay, 1) => "AY-3-8912",
            (Kind::Ay, _) => "AY-3-8912 x3 (TurboSound)",
        }
    }

    fn reset(&mut self) {
        let rate = self.rate;
        for u in &mut self.units {
            u.regs = [0; 14];
        }
        self.rebuild(rate);
        self.selected = 0;
    }

    fn write(&mut self, register: u16, value: u8) {
        let unit = if register >> 8 != 0 { usize::from(register >> 8) } else { self.selected };
        let unit = unit.min(self.units.len() - 1);
        let r = (register & 0x0F) as usize;
        if r < 14 {
            let u = &mut self.units[unit];
            u.regs[r] = value;
            u.chip.write_register(r as u8, value);
        }
    }

    fn render(&mut self, out: &mut [f32], rate: u32) {
        let rate = rate.max(8000);
        if rate != self.rate {
            self.rebuild(rate);
        }
        let n = self.units.len() as f64;
        let gain = GAIN / n.sqrt();
        for frame in out.as_chunks_mut::<2>().0.iter_mut() {
            for u in &mut self.units {
                let s = u.chip.next_sample();
                frame[0] += (s.left.to_f64() * gain) as f32;
                frame[1] += (s.right.to_f64() * gain) as f32;
            }
        }
    }

    fn levels(&self) -> Vec<f32> {
        let mut v = Vec::new();
        for u in &self.units {
            for c in 0..3 {
                let reg = u.regs[8 + c];
                v.push(if reg & 0x10 != 0 { 1.0 } else { f32::from(reg & 15) / 15.0 });
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(chip: &mut Ay, seconds: f64, rate: u32) -> Vec<f32> {
        let mut out = vec![0.0f32; (seconds * f64::from(rate)) as usize * 2];
        chip.render(&mut out, rate);
        out
    }

    fn frequency(out: &[f32], rate: u32, side: usize) -> f64 {
        let left: Vec<f32> = out.iter().skip(side).step_by(2).copied().collect();
        let mut c = Vec::new();
        for i in 1..left.len() {
            if left[i - 1] < 0.0 && left[i] >= 0.0 {
                c.push(i as f64 - 1.0 + f64::from(-left[i - 1]) / f64::from(left[i] - left[i - 1]));
            }
        }
        let n = c.len() - 1;
        f64::from(rate) * n as f64 / (c[n] - c[0])
    }

    fn tone_a(chip: &mut Ay, period: u16, vol: u8) {
        chip.write(0, (period & 0xFF) as u8);
        chip.write(1, (period >> 8) as u8);
        chip.write(7, 0b0011_1110); // tone A on only
        chip.write(8, vol);
    }

    #[test]
    fn tone_frequency_within_a_cent() {
        for (kind, clock) in [(Kind::Ay, SPECTRUM_128_CLOCK), (Kind::Ym, ATARI_ST_CLOCK), (Kind::Ay, CPC_CLOCK), (Kind::Ay, MSX_CLOCK), (Kind::Ay, NEXT_CLOCK)] {
            for period in [254u16, 508, 1000] {
                let mut chip = Ay::new(kind, clock, Stereo::Mono);
                tone_a(&mut chip, period, 15);
                let out = render(&mut chip, 1.5, 48000);
                let want = f64::from(clock) / (16.0 * f64::from(period));
                let got = frequency(&out[48000 * 2..], 48000, 0);
                assert!(1200.0 * (got / want).log2().abs() < 1.0, "{clock} {period}: want {want} got {got}");
            }
        }
    }

    #[test]
    fn silence_levels_no_clipping() {
        let mut chip = Ay::spectrum_128();
        let out = render(&mut chip, 0.3, 44100);
        assert!(out.iter().all(|s| s.abs() < 1e-6));
        for c in 0..3u8 {
            chip.write(u16::from(c) * 2, 20 + c * 7);
            chip.write(8 + u16::from(c), 15);
        }
        chip.write(6, 5);
        chip.write(7, 0b0000_0000);
        let out = render(&mut chip, 1.0, 44100);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1, "peak {peak}");
        assert_eq!(chip.levels(), vec![1.0, 1.0, 1.0]);
        chip.write(8, 0);
        chip.write(9, 0);
        chip.write(10, 0);
        let _ = render(&mut chip, 0.5, 44100);
        let out = render(&mut chip, 0.2, 44100);
        assert!(out.iter().all(|s| s.abs() < 1e-3));
    }

    #[test]
    fn volume_steps_follow_the_ay_table() {
        // The AY's DAC: levels 15 and 14 are 1.0 and 0.8056 (the table has each value twice for the 4-bit volume).
        let peak = |v: u8| {
            let mut c = Ay::new(Kind::Ay, CPC_CLOCK, Stereo::Mono);
            tone_a(&mut c, 400, v);
            let o = render(&mut c, 0.5, 44100);
            o[22050..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
        };
        let r = f64::from(peak(14) / peak(15));
        assert!((r - 0.805_6).abs() < 0.04, "{r}");
        assert!(peak(15) > peak(10) && peak(10) > peak(5) && peak(5) > peak(1));
    }

    #[test]
    fn noise_and_envelope_make_sound() {
        let mut c = Ay::new(Kind::Ym, ATARI_ST_CLOCK, Stereo::Mono);
        c.write(6, 10);
        c.write(7, 0b0011_0111); // noise on A only
        c.write(8, 0x10); // envelope
        c.write(11, 0x40);
        c.write(12, 0);
        c.write(13, 0x0E); // sawtooth repeating (up)
        let out = render(&mut c, 1.0, 44100);
        assert!(out.iter().any(|s| s.abs() > 0.05));
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn stereo_layouts_and_turbosound() {
        let mut c = Ay::new(Kind::Ay, SPECTRUM_128_CLOCK, Stereo::Abc);
        tone_a(&mut c, 300, 15); // A is left
        let out = render(&mut c, 0.5, 44100);
        let r = out.iter().skip(1).step_by(2).fold(0.0f32, |m, s| m.max(s.abs()));
        let l = out.iter().step_by(2).fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(l > 0.05 && r < 0.01, "l {l} r {r}");
        // TurboSound: AY 3 plays alone when written by its number, others stay silent.
        let mut t = Ay::turbosound(NEXT_CLOCK, [Stereo::Mono; 3]);
        assert_eq!(t.count(), 3);
        t.write(0x207, 0b0011_1110);
        t.write(0x200, 100);
        t.write(0x208, 15);
        let out = render(&mut t, 0.5, 44100);
        assert!(out.iter().any(|s| s.abs() > 0.05));
        assert_eq!(t.levels().len(), 9);
        assert_eq!(&t.levels()[..6], &[0.0; 6]);
        assert_eq!(t.levels()[6], 1.0);
        // Select then plain writes.
        t.select(1);
        t.write(8, 7);
        assert!((t.levels()[3] - 7.0 / 15.0).abs() < 1e-6);
    }

    #[test]
    fn a_write_takes_effect_in_the_next_samples() {
        let mut c = Ay::new(Kind::Ay, MSX_CLOCK, Stereo::Mono);
        tone_a(&mut c, 100, 0);
        let a = render(&mut c, 0.2, 44100);
        c.write(8, 15);
        let b = render(&mut c, 0.01, 44100);
        assert!(a.iter().all(|s| s.abs() < 1e-3));
        assert!(b.iter().any(|s| s.abs() > 0.05));
    }

    #[test]
    fn changing_the_rate_keeps_the_registers() {
        let mut c = Ay::new(Kind::Ay, CPC_CLOCK, Stereo::Mono);
        tone_a(&mut c, 200, 15);
        let _ = render(&mut c, 0.1, 44100);
        let out = render(&mut c, 1.0, 22050);
        assert!(out.iter().any(|s| s.abs() > 0.05));
    }
}
