//! Helpers shared by the NES and Game Boy chip tests: render to memory and measure a tone's frequency.

use super::SoundChip;

/// Renders `frames` frames at `rate`, returning (left, right).
pub fn render(chip: &mut dyn SoundChip, rate: u32, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut buf = vec![0.0f32; frames * 2];
    chip.render(&mut buf, rate);
    let l = buf.iter().step_by(2).copied().collect();
    let r = buf.iter().skip(1).step_by(2).copied().collect();
    (l, r)
}

/// Frequency of a periodic signal from its rising crossings of the mid level (linear interpolation), skipping the
/// first `skip` samples.
pub fn freq(sig: &[f32], rate: u32, skip: usize) -> f64 {
    let s = &sig[skip..];
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for &v in s {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let mid = (lo + hi) / 2.0;
    let mut first = None;
    let mut last = 0.0;
    let mut n = 0usize;
    for i in 1..s.len() {
        if s[i - 1] < mid && s[i] >= mid {
            let t = (i - 1) as f64 + ((mid - s[i - 1]) / (s[i] - s[i - 1])) as f64;
            if first.is_none() {
                first = Some(t);
            } else {
                n += 1;
            }
            last = t;
        }
    }
    let first = first.expect("no crossings");
    n as f64 * rate as f64 / (last - first)
}

pub fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

pub fn peak(sig: &[f32]) -> f32 {
    sig.iter().fold(0.0, |m, v| m.max(v.abs()))
}
