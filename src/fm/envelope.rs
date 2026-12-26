//! The envelopes, worked out once a tick. Each keeps how far it is through its stage, not the time, so a stage whose
//! length is changed goes on from where it is.

use super::patch::*;

/// Less than this (100 dB down) is silence.
pub const SILENT: f32 = 1e-5;
/// The least a release takes, in seconds: shorter is a click.
const SHORTEST: f32 = 0.004;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
    Done,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Envelope {
    stage: Stage,
    /// How far through the stage, 0 to 1.
    through: f32,
    /// Where it was let go from.
    from: f32,
    /// For the four rates: which is in use, and the height, in octaves of loudness below the top or, for what isn't
    /// loudness, as it is.
    rate: usize,
    height: f32,
    pub value: f32,
}

/// From 0 to 1 in a curve: at `bend` over 0 most of the way is gone at once.
pub fn curve(through: f32, bend: f32) -> f32 {
    let k = bend * 8.0;
    if k.abs() < 0.01 { through } else { (-k * through).exp_m1() / (-k).exp_m1() }
}

/// How far through a curve gets to a height.
fn along(height: f32, bend: f32) -> f32 {
    let k = bend * 8.0;
    let through = if k.abs() < 0.01 { height } else { -(height * (-k).exp_m1()).ln_1p() / k };
    if through.is_finite() { through.clamp(0.0, 1.0) } else { 1.0 }
}

/// A DX7's level, 0 to 99, as octaves below the top. Its first twenty steps are bigger than the rest.
pub fn octaves(level: f32) -> f32 {
    const LOW: [f32; 20] = [0.0, 5.0, 9.0, 13.0, 17.0, 20.0, 23.0, 25.0, 27.0, 29.0, 31.0, 33.0, 35.0, 37.0, 39.0, 41.0, 42.0, 43.0, 45.0, 46.0];
    let whole = level as usize;
    let of = |n: usize| LOW.get(n).copied().unwrap_or(28.0 + n as f32);
    let steps = of(whole) + (of(whole + 1) - of(whole)) * level.fract();
    (steps - 127.0) / 8.0
}

/// This far down is nothing at all.
const BOTTOM: f32 = -15.8;

impl Envelope {
    /// At the start of a note.
    pub fn new(s: &[f32], loudness: bool) -> Envelope {
        let height = if loudness { octaves(s[LEVEL_4]) } else { s[LEVEL_4] / 99.0 };
        Envelope { height, ..Envelope::default() }
    }

    /// Struck again before it's died away: up from where it is, and not from nothing.
    pub fn again(&mut self, s: &[f32]) {
        (self.rate, self.stage, self.from) = (0, Stage::Attack, 0.0);
        self.through = if s[FOUR_RATES] >= 0.5 { 0.0 } else { along(self.value.clamp(0.0, 1.0), s[ATTACK_CURVE]) };
    }

    /// On by so many seconds (of the envelope's own, which may be faster than the clock's).
    pub fn tick(&mut self, s: &[f32], seconds: f32, let_go: bool, loudness: bool) -> f32 {
        self.value = if s[FOUR_RATES] >= 0.5 { self.four_rates(s, seconds, let_go, loudness) } else { self.stages(s, seconds, let_go) };
        self.value
    }

    fn stages(&mut self, s: &[f32], mut seconds: f32, let_go: bool) -> f32 {
        if let_go && !matches!(self.stage, Stage::Release | Stage::Done) {
            (self.stage, self.through, self.from) = (Stage::Release, 0.0, self.value);
        }
        loop {
            let (length, next) = match self.stage {
                Stage::Delay => (s[DELAY], Stage::Attack),
                Stage::Attack => (s[ATTACK], Stage::Hold),
                Stage::Hold => (s[HOLD], Stage::Decay),
                Stage::Decay => (s[DECAY], Stage::Sustain),
                Stage::Release => (s[RELEASE].max(SHORTEST), Stage::Done),
                Stage::Sustain | Stage::Done => break,
            };
            let left = (1.0 - self.through) * length;
            if seconds < left {
                self.through += seconds / length;
                break;
            }
            seconds -= left;
            (self.stage, self.through) = (next, 0.0);
        }
        match self.stage {
            Stage::Delay | Stage::Done => 0.0,
            Stage::Attack => curve(self.through, s[ATTACK_CURVE]),
            Stage::Hold => 1.0,
            Stage::Decay => 1.0 - (1.0 - s[SUSTAIN]) * curve(self.through, s[DECAY_CURVE]),
            Stage::Sustain => s[SUSTAIN],
            Stage::Release => self.from * (1.0 - curve(self.through, s[RELEASE_CURVE])),
        }
    }

    /// The DX7's way: a rate and a level to go to, three times over, and the fourth once it's let go. The speeds are
    /// those of Google's version of it (music-synthesizer-for-android, Apache 2.0).
    fn four_rates(&mut self, s: &[f32], seconds: f32, let_go: bool, loudness: bool) -> f32 {
        if let_go && self.rate < 3 {
            (self.rate, self.through) = (3, 0.0);
        }
        let to = s[LEVEL_1 + self.rate];
        let to = if loudness { octaves(to) } else { to / 99.0 };
        // Octaves a second: twice as fast for every four steps of the DX7's 64 rates.
        let speed = 0.042_06 * (s[RATE_1 + self.rate] * 41.0 / 64.0 / 4.0).exp2() * seconds;
        if !loudness {
            let way = to - self.height;
            self.height += way.clamp(-speed / 16.0, speed / 16.0);
        } else if self.height < to {
            // Upwards it starts part of the way there, and slows as it nears a place above the top.
            let from = self.height.max(-8.3);
            self.height = (2.0 - (2.0 - from) * (-speed).exp()).min(to);
        } else {
            self.height = (self.height - speed).max(to);
        }
        if self.height == to {
            if self.rate < 2 {
                self.rate += 1;
            } else if self.rate == 3 {
                // A last level that isn't silence would sound for ever, so it's gone in a second.
                self.through = (self.through + seconds).min(1.0);
            }
        }
        let value = if !loudness { self.height } else if self.height <= BOTTOM { 0.0 } else { self.height.exp2() };
        if loudness && self.rate == 3 { value * (1.0 - self.through) } else { value }
    }

    /// Whether nothing more will come of it.
    pub fn over(&self, s: &[f32]) -> bool {
        if s[FOUR_RATES] >= 0.5 {
            self.rate >= 2 && self.value < SILENT && (self.rate == 3 || s[LEVEL_3] < 0.5)
        } else {
            self.stage == Stage::Done || self.stage == Stage::Sustain && s[SUSTAIN] < SILENT
        }
    }
}
