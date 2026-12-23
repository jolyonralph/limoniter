//! How the sound cards' output reaches the host's sample rate. A card's DAC (or an FM chip's) holds each level until
//! the next, so its output is a staircase; each step is placed at its exact tick of the PC's crystal as a
//! band-limited step (`chips::psgblep`), which resamples any card rate to the host's without aliasing and lines the
//! cards up with the speaker, made the same way. Then AC-coupled, as the cards' outputs are.

use crate::chips::psgblep::{Blep, DcBlock};

/// Stereo output at the host's rate, made from levels set at crystal ticks.
pub struct SoundOut {
    rate: u32,
    /// Crystal ticks to a host sample.
    per_sample: f64,
    /// Crystal ticks into the sample being made.
    phase: f64,
    level: [f64; 2],
    blep: [Blep; 2],
    dc: [DcBlock; 2],
    /// Frames made and not yet taken.
    frames: Vec<[f32; 2]>,
}

impl SoundOut {
    pub fn new(rate: u32) -> SoundOut {
        let rate = rate.max(1);
        SoundOut {
            rate,
            per_sample: super::opl::OSC_HZ / f64::from(rate),
            phase: 0.0,
            level: [0.0; 2],
            blep: [Blep::new(), Blep::new()],
            dc: Default::default(),
            frames: Vec::new(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Time goes on by crystal ticks, making the host's samples that fall in it.
    pub fn advance(&mut self, ticks: u64) {
        self.phase += ticks as f64;
        while self.phase >= self.per_sample {
            self.phase -= self.per_sample;
            let mut frame = [0.0f32; 2];
            for (side, slot) in frame.iter_mut().enumerate() {
                let raw = self.blep[side].next();
                *slot = self.dc[side].process(raw, self.rate) as f32;
            }
            self.frames.push(frame);
        }
    }

    /// The output becomes these levels (about -1 to 1) now.
    pub fn set(&mut self, left: f64, right: f64) {
        let frac = (self.phase / self.per_sample).clamp(0.0, 1.0);
        for (side, level) in [left, right].into_iter().enumerate() {
            let delta = level - self.level[side];
            if delta != 0.0 {
                self.blep[side].add_step(frac, delta);
                self.level[side] = level;
            }
        }
    }

    /// The frames made since the last take.
    pub fn take(&mut self) -> Vec<[f32; 2]> {
        std::mem::take(&mut self.frames)
    }

    /// Frames waiting to be taken.
    pub fn waiting(&self) -> usize {
        self.frames.len()
    }
}

/// Adds one card's frames to a mix, as far as both go.
pub fn mix_into(mix: &mut [[f32; 2]], add: &[[f32; 2]]) {
    for (m, a) in mix.iter_mut().zip(add) {
        m[0] += a[0];
        m[1] += a[1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::opl::OSC_HZ;

    /// A level held for a second makes exactly the host's rate of frames, and a 1 kHz square from a "DAC" at
    /// 22 kHz comes out at 1 kHz with no energy left far above it.
    #[test]
    fn rate_and_band_limit() {
        let mut out = SoundOut::new(44_100);
        out.advance(OSC_HZ as u64);
        assert!((44_099..=44_100).contains(&out.take().len()));
        // 1 kHz square wave as a card at 22,050 Hz would make it.
        let per = OSC_HZ / 22_050.0;
        let mut t = 0.0f64;
        let mut done = 0u64;
        for n in 0..22_050 {
            let level = if (n / 11) % 2 == 0 { 0.5 } else { -0.5 };
            t += per;
            out.set(level, level);
            let to = t as u64;
            out.advance(to - done);
            done = to;
        }
        let frames = out.take();
        let tail: Vec<f32> = frames[4410..].iter().map(|f| f[0]).collect();
        let crossings = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
        let hz = crossings / (tail.len() as f64 / 44_100.0);
        assert!((hz - 1002.27).abs() < 10.0, "{hz}");
    }
}
