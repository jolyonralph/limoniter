//! What's between Paula and the sockets on the back: the low-pass filters, of which one always counts and the other goes
//! by the power light. Worked out from the parts on the boards.

use std::f64::consts::PI;

/// The A500's fixed one, of 360 ohms and 0.1 microfarads. The A1200's, at 34 kHz, is past what anyone hears.
const FIXED: f64 = 1.0 / (2.0 * PI * 360.0 * 0.1e-6);
/// The power light's: two of 10,000 ohms with 6,800 and 3,900 picofarads.
const LIGHT: [f64; 3] = [10_000.0, 6_800e-12, 3_900e-12];

/// A filter's sums for the last two samples in and out.
type Past = [[f64; 4]; 2];

pub struct Filter {
    /// The parts of what came in and what went out that make a sample; none for the machines without it.
    fixed: Option<[f64; 2]>,
    light: [f64; 5],
    before: [[f64; 2]; 2],
    past: Past,
}

impl Filter {
    /// For samples at a rate, with the older machines' fixed filter or without.
    pub fn new(rate: u32, fixed: bool) -> Filter {
        let rate = f64::from(rate);
        // The bilinear transform, with each filter's corner put where it belongs.
        let bend = |corner: f64| (PI * corner / rate).tan();
        let once = bend(FIXED);
        let [r, c1, c2] = LIGHT;
        let k = bend(1.0 / (2.0 * PI * r * (c1 * c2).sqrt()));
        let quality = (c1 / c2).sqrt() / 2.0;
        let all = 1.0 + k / quality + k * k;
        let into = k * k / all;
        Filter {
            fixed: fixed.then_some([once / (1.0 + once), (1.0 - once) / (1.0 + once)]),
            light: [into, 2.0 * into, into, 2.0 * (k * k - 1.0) / all, (1.0 - k / quality + k * k) / all],
            before: [[0.0; 2]; 2],
            past: [[0.0; 4]; 2],
        }
    }

    /// A sample of each side as it comes out, with the power light bright or dim.
    pub fn pass(&mut self, sample: [f32; 2], bright: bool) -> [f32; 2] {
        std::array::from_fn(|side| {
            let mut now = f64::from(sample[side]);
            if let Some([into, back]) = self.fixed {
                let [x, y] = self.before[side];
                let out = into * (now + x) + back * y;
                self.before[side] = [now, out];
                now = out;
            }
            // It's kept up while it isn't heard, so that switching it makes no click.
            let [x1, x2, y1, y2] = self.past[side];
            let [b0, b1, b2, a1, a2] = self.light;
            let out = b0 * now + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            self.past[side] = [now, x1, out, y1];
            if bright { out as f32 } else { now as f32 }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud a tone comes out, against what went in, in decibels.
    fn heard(tone: f64, fixed: bool, bright: bool) -> f64 {
        let mut filter = Filter::new(48_000, fixed);
        let most = (0..9_600).map(|n| {
            let sample = (2.0 * PI * tone * f64::from(n) / 48_000.0).sin() as f32;
            (n, filter.pass([sample; 2], bright)[1])
        });
        let most = most.filter(|(n, _)| *n > 4_800).fold(0f32, |most, (_, sample)| most.max(sample.abs()));
        20.0 * f64::from(most).log10()
    }

    #[test]
    fn each_filter_takes_off_what_its_parts_would() {
        // Three decibels at the fixed one's corner, and next to nothing far below it.
        assert!((heard(FIXED, true, false) + 3.0).abs() < 0.1);
        assert!(heard(200.0, true, true).abs() < 0.1);
        assert!(heard(9_000.0, false, false).abs() < 0.2);
        // The light's own is at 3,091 Hz, where it lets through as much as its quality, 0.66; then 12 an octave.
        assert!((heard(3_090.5, false, true) + 3.6).abs() < 0.1, "{}", heard(3_090.5, false, true));
        assert!(heard(9_000.0, false, true) < -18.0);
    }
}
