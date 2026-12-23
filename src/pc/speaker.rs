//! The PC's speaker: PIT counter 2's output, let through by port B's bit 1, into a small loudspeaker. Programs either
//! set the counter to a square wave or flip bit 1 themselves (and some play samples by changing the counter's count
//! faster than the ear can follow). It's heard here at the host's sample rate: every change of level is placed at
//! its exact PIT clock as a band-limited step (see `chips::psgblep`), so high notes and pulse-width sound don't alias,
//! then AC-coupled as the PC's speaker circuit is.

use super::pit::PIT_HZ;
use crate::chips::psgblep::{Blep, DcBlock};

/// How loud full deflection is.
const AMPLITUDE: f64 = 0.5;

pub struct Speaker {
    rate: u32,
    clocks_per_sample: f64,
    /// PIT clocks into the sample being made.
    phase: f64,
    level: bool,
    blep: Blep,
    dc: DcBlock,
    /// Mono samples made and not yet taken.
    pub samples: Vec<f32>,
}

impl Speaker {
    pub fn new(rate: u32) -> Speaker {
        Speaker {
            rate,
            clocks_per_sample: PIT_HZ / f64::from(rate.max(1)),
            phase: 0.0,
            level: false,
            blep: Blep::new(),
            dc: DcBlock::default(),
            samples: Vec::new(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The cone's input for the PIT clock just ending: counter 2's output and port B's bit 1, both high.
    pub fn tick(&mut self, out2: bool, data: bool) {
        let level = out2 && data;
        if level != self.level {
            self.level = level;
            let frac = self.phase / self.clocks_per_sample;
            self.blep.add_step(frac, if level { AMPLITUDE } else { -AMPLITUDE });
        }
        self.phase += 1.0;
        if self.phase >= self.clocks_per_sample {
            self.phase -= self.clocks_per_sample;
            let raw = self.blep.next();
            let out = self.dc.process(raw, self.rate);
            self.samples.push(out as f32);
        }
    }

    /// The samples made since the last take.
    pub fn take(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::pit::Pit;

    /// A tone from counter 2 in mode 3, as BASIC's BEEP and SOUND make, comes out at its frequency.
    #[test]
    fn square_wave_from_counter_2() {
        let mut pit = Pit::new(false);
        let mut speaker = Speaker::new(44_100);
        pit.write(0x43, 0xB6);
        let divisor = 1193; // about 1000 Hz
        pit.write(0x42, (divisor & 0xFF) as u8);
        pit.write(0x42, (divisor >> 8) as u8);
        pit.set_gate(2, true);
        for _ in 0..PIT_HZ as usize / 2 {
            pit.tick();
            speaker.tick(pit.out(2), true);
        }
        let s = speaker.take();
        assert!((22_000..=22_100).contains(&s.len()));
        let tail = &s[4410..];
        let crossings = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
        let hz = crossings / (tail.len() as f64 / 44_100.0);
        assert!((hz - PIT_HZ / 1193.0).abs() < 5.0, "{hz}");
        let peak = tail.iter().fold(0f32, |a, v| a.max(v.abs()));
        assert!(peak > 0.3 && peak < 0.8, "{peak}");
    }

    /// Port B's bit 1 off silences it; a tone far above what the host can play stays quiet instead of aliasing.
    #[test]
    fn silence_and_band_limit() {
        let mut speaker = Speaker::new(44_100);
        for _ in 0..50_000 {
            speaker.tick(true, false);
        }
        assert!(speaker.take().iter().all(|v| v.abs() < 1e-6));
        // 1.19 MHz / 4: about 298 kHz, which should average out to almost nothing.
        let mut pit = Pit::new(false);
        pit.write(0x43, 0xB6);
        pit.write(0x42, 4);
        pit.write(0x42, 0);
        pit.set_gate(2, true);
        for _ in 0..200_000 {
            pit.tick();
            speaker.tick(pit.out(2), true);
        }
        let s = speaker.take();
        let tail = &s[2000..];
        let rms = (tail.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
        assert!(rms < 0.05, "{rms}");
    }
}
