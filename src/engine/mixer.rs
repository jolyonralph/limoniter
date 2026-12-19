//! The mix: each part's level, pan and mute, and a limiter at the end.

/// The loudest a sample leaves the engine at.
pub const CEILING: f32 = 0.98;

/// A level that moves to a new value over a few thousandths of a second, so a change can't be heard as a click.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smooth {
    now: f32,
    to: f32,
}

impl Smooth {
    pub fn at(value: f32) -> Smooth {
        Smooth { now: value, to: value }
    }

    pub fn set(&mut self, value: f32) {
        self.to = value;
    }

    /// Arrives at once: for when nothing's sounding.
    pub fn arrive(&mut self) {
        self.now = self.to;
    }

    fn next(&mut self, speed: f32) -> f32 {
        self.now += (self.to - self.now) * speed;
        // Close enough is there: a step too small for the number to hold would never arrive.
        if (self.to - self.now).abs() < 1e-4 * self.to.max(1.0) {
            self.now = self.to;
        }
        self.now
    }
}

/// How much of the way a `Smooth` goes in a sample: about a third of the way is left after 5 ms.
pub fn smoothing(rate: f64) -> f32 {
    (1.0 - (-1.0 / (0.005 * rate)).exp()) as f32
}

/// A number the mix can use: what isn't one, or is out of range, can't get in.
fn sane(value: f32, low: f32, high: f32, otherwise: f32) -> f32 {
    if value.is_finite() { value.clamp(low, high) } else { otherwise }
}

#[derive(Clone, Copy, Debug)]
pub struct Strip {
    level: f32,
    pan: f32,
    mute: bool,
    left: Smooth,
    right: Smooth,
}

impl Default for Strip {
    fn default() -> Strip {
        Strip { level: 1.0, pan: 0.0, mute: false, left: Smooth::at(1.0), right: Smooth::at(1.0) }
    }
}

impl Strip {
    pub fn set(&mut self, level: f32, pan: f32, mute: bool) {
        (self.level, self.pan, self.mute) = (sane(level, 0.0, 8.0, 1.0), sane(pan, -1.0, 1.0, 0.0), mute);
        // As much power wherever it's put, and left alone in the middle.
        let angle = (self.pan + 1.0) * std::f32::consts::FRAC_PI_4;
        let level = if mute { 0.0 } else { self.level * std::f32::consts::SQRT_2 };
        // In the middle the two are the same and the level itself, with no rounding.
        let (left, right) = if self.pan == 0.0 { (if mute { 0.0 } else { self.level }, if mute { 0.0 } else { self.level }) } else { (level * angle.cos(), level * angle.sin()) };
        self.left.set(left.max(0.0));
        self.right.set(right.max(0.0));
    }

    pub fn set_level(&mut self, level: f32) {
        self.set(level, self.pan, self.mute);
    }

    pub fn set_pan(&mut self, pan: f32) {
        self.set(self.level, pan, self.mute);
    }

    pub fn set_mute(&mut self, mute: bool) {
        self.set(self.level, self.pan, mute);
    }

    pub fn arrive(&mut self) {
        self.left.arrive();
        self.right.arrive();
    }

    /// Adds a part's sound to the mix.
    pub fn mix(&mut self, from: (&[f32], &[f32]), into: (&mut [f32], &mut [f32]), speed: f32) {
        for (((l, r), out_l), out_r) in from.0.iter().zip(from.1).zip(into.0).zip(into.1) {
            *out_l += l * self.left.next(speed);
            *out_r += r * self.right.next(speed);
        }
    }

    /// Adds what a part sends to the effects, at its level. To be done before `mix`, which moves the level on.
    pub fn send(&self, from: &[f32], into: &mut [f32], speed: f32) {
        let (mut left, mut right) = (self.left, self.right);
        for (s, out) in from.iter().zip(into) {
            *out += s * (left.next(speed) + right.next(speed)) * 0.5;
        }
    }
}

/// The whole mix's level, then a limiter: sound under the ceiling goes through untouched, and louder is turned down at
/// once and let back up slowly. It looks at nothing ahead, so it adds no delay.
pub struct Master {
    level: Smooth,
    gain: f32,
    recovery: f32,
}

impl Master {
    pub fn new(rate: f64) -> Master {
        Master { level: Smooth::at(1.0), gain: 1.0, recovery: (1.0 - (-1.0 / (0.1 * rate)).exp()) as f32 }
    }

    pub fn set_level(&mut self, level: f32) {
        self.level.set(sane(level, 0.0, 8.0, 1.0));
    }

    pub fn arrive(&mut self) {
        self.level.arrive();
    }

    /// Finishes the mix, and says the loudest it came to.
    pub fn finish(&mut self, left: &mut [f32], right: &mut [f32], speed: f32) -> f32 {
        let mut loudest = 0.0f32;
        for (l, r) in left.iter_mut().zip(right) {
            let level = self.level.next(speed);
            let (a, b) = (*l * level, *r * level);
            let peak = a.abs().max(b.abs());
            self.gain += (1.0 - self.gain) * self.recovery;
            // The last of the way back is too small to hear, and too small a step for the number to hold.
            if self.gain > 0.9995 {
                self.gain = 1.0;
            }
            if peak * self.gain > CEILING {
                self.gain = CEILING / peak;
            }
            *l = (a * self.gain).clamp(-CEILING, CEILING);
            *r = (b * self.gain).clamp(-CEILING, CEILING);
            loudest = loudest.max(l.abs()).max(r.abs());
        }
        loudest
    }
}
