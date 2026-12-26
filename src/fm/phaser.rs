//! A phaser: the sound with a copy of itself through four all-pass filters, which leaves two deep notches that go slowly
//! up and down. Each note has its own, but all are at the same place in the sweep, and as nothing in it depends on how
//! loud it is, that's the same as one phaser over them all. So the reverb and the echo hear it too.

use super::TICK;

const STAGES: usize = 4;
/// The filters' middle at the bottom of the sweep, and how many octaves up it goes.
const BOTTOM: f32 = 200.0;
const OCTAVES: f32 = 4.0;

#[derive(Clone, Copy, Default)]
struct Side {
    was: [f32; STAGES],
    last: f32,
}

#[derive(Clone, Copy, Default)]
pub struct Phaser {
    /// Where in the sweep it is, in turns.
    pub turn: f32,
    sides: [Side; 2],
    /// The filters' setting at the end of the last tick, and how much there was of it.
    at: Option<(f32, f32)>,
}

impl Phaser {
    /// Over a tick. `again` is how much goes round again, which makes it ring between the notches.
    pub fn run(&mut self, out: &mut [[f32; TICK]], (amount, hertz, again): (f32, f32, f32), rate: f32) {
        self.turn = (self.turn + hertz * TICK as f32 / rate).fract();
        if amount == 0.0 && self.at.is_none_or(|(_, was)| was == 0.0) {
            (self.sides, self.at) = ([Side::default(); 2], None);
            return;
        }
        let up = 0.5 - 0.5 * (self.turn * std::f32::consts::TAU).cos();
        let g = (std::f32::consts::PI * (BOTTOM * (OCTAVES * up).exp2()).min(0.4 * rate) / rate).tan();
        let to = ((g - 1.0) / (g + 1.0), amount);
        let was = self.at.unwrap_or((to.0, 0.0));
        let step = ((to.0 - was.0) / TICK as f32, (to.1 - was.1) / TICK as f32);
        for (out, side) in out.iter_mut().zip(&mut self.sides) {
            for (n, s) in out.iter_mut().enumerate() {
                let n = (n + 1) as f32;
                let (a, amount) = (was.0 + step.0 * n, was.1 + step.1 * n);
                let mut x = *s + side.last * again;
                for held in &mut side.was {
                    let y = a * x + *held;
                    *held = x - a * y;
                    x = y;
                }
                side.last = x;
                // Half of each has notches that go all the way down.
                *s += (x * (1.0 - again * 0.5) - *s) * amount * 0.5;
            }
            // Never so small that the processor slows down for it.
            side.was.iter_mut().chain([&mut side.last]).filter(|h| h.abs() < 1e-15).for_each(|h| *h = 0.0);
        }
        self.at = Some(to);
    }

    /// Both sides the same.
    pub fn as_one(&mut self) {
        self.sides[1] = self.sides[0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_two_deep_notches_and_leaves_the_rest() {
        // How loud a sine comes through while the sweep stands still at the bottom.
        let through = |hertz: f32| {
            let mut phaser = Phaser::default();
            let mut most = 0f32;
            for tick in 0..600 {
                let mut out = [std::array::from_fn(|n| ((tick * TICK + n) as f32 * hertz * std::f32::consts::TAU / 48_000.0).sin())];
                phaser.run(&mut out, (1.0, 0.0, 0.0), 48_000.0);
                if tick > 400 {
                    most = out[0].iter().fold(most, |m, s| m.max(s.abs()));
                }
            }
            most
        };
        // Four stages turn it half round where each turns it an eighth, and three halves where each turns it three.
        let eighth = |part: f32| BOTTOM * (std::f32::consts::PI * part).tan();
        assert!(through(eighth(0.125)) < 0.02 && through(eighth(0.375)) < 0.02);
        assert!(through(20.0) > 0.9 && through(BOTTOM) > 0.98 && through(3100.0) > 0.95);
    }
}
