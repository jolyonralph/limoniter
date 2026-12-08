//! Band-limited steps for the square-wave chips (SN76489, TIA): each time a voice's level changes, a windowed-sinc
//! step (Blackman window, 16 taps, 64 sub-sample positions, each position normalised to a gain of exactly 1) is added
//! at the exact moment it happened, so high notes don't alias. Written for Limoniter from the textbook method of
//! band-limited synthesis; no code from any emulator. The output is delayed by 8 samples by the filter.

const TAPS: usize = 16;
const PHASES: usize = 64;
const RING: usize = 32;

pub struct Blep {
    table: Vec<[f64; TAPS]>,
    ring: [f64; RING],
    pos: usize,
    acc: f64,
}

impl Default for Blep {
    fn default() -> Blep {
        Blep::new()
    }
}

impl Blep {
    pub fn new() -> Blep {
        let cutoff = 0.46; // of the sample rate
        let mut table = Vec::with_capacity(PHASES);
        for p in 0..PHASES {
            let frac = p as f64 / PHASES as f64;
            let mut w = [0.0; TAPS];
            let mut sum = 0.0;
            for (k, slot) in w.iter_mut().enumerate() {
                let x = k as f64 - (TAPS / 2) as f64 - frac;
                let arg = 2.0 * cutoff * x;
                let sinc = if arg.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * arg).sin() / (std::f64::consts::PI * arg) };
                let t = (x / (TAPS as f64 / 2.0)).clamp(-1.0, 1.0);
                let win = 0.42 + 0.5 * (std::f64::consts::PI * t).cos() + 0.08 * (2.0 * std::f64::consts::PI * t).cos();
                *slot = sinc * win;
                sum += *slot;
            }
            for slot in w.iter_mut() {
                *slot /= sum;
            }
            table.push(w);
        }
        Blep { table, ring: [0.0; RING], pos: 0, acc: 0.0 }
    }

    /// A step of `delta` at `frac` (0 to 1) of the way through the sample that `next` returns next.
    pub fn add_step(&mut self, frac: f64, delta: f64) {
        let phase = ((frac * PHASES as f64) as usize).min(PHASES - 1);
        let w = &self.table[phase];
        for (k, wk) in w.iter().enumerate() {
            self.ring[(self.pos + k) % RING] += delta * wk;
        }
    }

    pub fn next(&mut self) -> f64 {
        self.acc += self.ring[self.pos];
        self.ring[self.pos] = 0.0;
        self.pos = (self.pos + 1) % RING;
        self.acc
    }

    pub fn reset(&mut self) {
        self.ring = [0.0; RING];
        self.acc = 0.0;
    }
}

/// A one-pole high-pass (about 10 Hz at 44.1 kHz): the chips' outputs are unipolar and the machines AC-couple them.
#[derive(Default)]
pub struct DcBlock {
    x: f64,
    y: f64,
}

impl DcBlock {
    pub fn process(&mut self, x: f64, rate: u32) -> f64 {
        let r = 1.0 - 2.0 * std::f64::consts::PI * 10.0 / f64::from(rate.max(8000));
        self.y = x - self.x + r * self.y;
        self.x = x;
        self.y
    }
}
