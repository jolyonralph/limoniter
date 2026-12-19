//! Modulators: how a key's velocity, the controllers, the wheel and so on move a sound's settings. A SoundFont has the
//! ten the specification gives every sound (section 8.4 of SoundFont 2.04), and may change them or add its own.

use super::le16;

/// The settings modulators move, by generator number.
pub const FILTER: u8 = 8;
pub const VIBRATO_TO_PITCH: u8 = 6;
pub const CHORUS: u8 = 15;
pub const REVERB: u8 = 16;
pub const PAN: u8 = 17;
pub const ATTENUATION: u8 = 48;
/// A note's whole pitch, in cents: the fine tuning, with no end to its range.
pub const PITCH: u8 = 52;
/// How the specification writes the same thing for the wheel.
const INITIAL_PITCH: u16 = 59;

/// One as the file has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RawModulator {
    source: u16,
    to: u16,
    amount: i16,
    by: u16,
    transform: u16,
}

impl RawModulator {
    pub fn read(b: &[u8]) -> RawModulator {
        RawModulator { source: le16(b, 0), to: le16(b, 2), amount: le16(b, 4) as i16, by: le16(b, 6), transform: le16(b, 8) }
    }

    const fn standard(source: u16, to: u16, amount: i16, by: u16) -> RawModulator {
        RawModulator { source, to, amount, by, transform: 0 }
    }

    /// The same in everything but its amount, so one takes the other's place.
    fn same(&self, other: &RawModulator) -> bool {
        let to = |m: &RawModulator| if m.to == INITIAL_PITCH { PITCH.into() } else { m.to };
        (self.source, to(self), self.by, self.transform) == (other.source, to(other), other.by, other.transform)
    }
}

/// Those every sound has unless its file says otherwise.
const STANDARD: [RawModulator; 10] = [
    // Velocity to loudness, and to the filter: softer is duller.
    RawModulator::standard(0x0502, ATTENUATION as u16, 960, 0),
    RawModulator::standard(0x0102, FILTER as u16, -2400, 0),
    // How hard the keys are held, and the modulation wheel, to vibrato.
    RawModulator::standard(0x000D, VIBRATO_TO_PITCH as u16, 50, 0),
    RawModulator::standard(0x0081, VIBRATO_TO_PITCH as u16, 50, 0),
    // Volume, pan and expression. The specification gives pan 1000, twice the way from the middle to a side, which
    // would have a sound hard over with the controller half way there. Nothing made plays it so.
    RawModulator::standard(0x0587, ATTENUATION as u16, 960, 0),
    RawModulator::standard(0x028A, PAN as u16, 500, 0),
    RawModulator::standard(0x058B, ATTENUATION as u16, 960, 0),
    // How much goes to the reverb and the chorus.
    RawModulator::standard(0x00DB, REVERB as u16, 200, 0),
    RawModulator::standard(0x00DD, CHORUS as u16, 200, 0),
    // The bend wheel, by its range.
    RawModulator::standard(0x020E, INITIAL_PITCH, 12_700, 0x0010),
];

/// What the sources are at this moment.
pub struct Sources<'a> {
    pub velocity: u8,
    pub key: u8,
    pub key_pressure: u8,
    pub pressure: u8,
    /// -8192 to 8191.
    pub wheel: i16,
    /// Cents the wheel goes to either side.
    pub wheel_range: f32,
    pub controllers: &'a [u8; 128],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    /// Nothing: always 1.
    One,
    Velocity,
    Key,
    KeyPressure,
    Pressure,
    Wheel,
    WheelRange,
    Controller(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    Linear,
    Concave,
    Convex,
    Switch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Source {
    from: From,
    downwards: bool,
    both_ways: bool,
    curve: Curve,
}

/// The specification's concave curve, 0 to 1: such that 960 tenths of a decibel of it make loudness go by the square.
fn concave(x: f32) -> f32 {
    if x >= 1.0 { 1.0 } else { (-40.0 / 96.0 * (1.0 - x).log10()).clamp(0.0, 1.0) }
}

/// The same curve turned about: quick to rise, then flat.
pub fn convex(x: f32) -> f32 {
    1.0 - concave(1.0 - x)
}

impl Source {
    /// None is one that isn't allowed, or is joined to another modulator, which isn't done here.
    fn read(number: u16) -> Option<Source> {
        let index = (number & 0x7F) as u8;
        let from = if number & 0x80 != 0 {
            if matches!(index, 0 | 6 | 32 | 38 | 98..=101 | 120..) {
                return None;
            }
            From::Controller(index)
        } else {
            match index {
                0 => From::One,
                2 => From::Velocity,
                3 => From::Key,
                10 => From::KeyPressure,
                13 => From::Pressure,
                14 => From::Wheel,
                16 => From::WheelRange,
                _ => return None,
            }
        };
        let curve = match number >> 10 {
            0 => Curve::Linear,
            1 => Curve::Concave,
            2 => Curve::Convex,
            3 => Curve::Switch,
            _ => return None,
        };
        Some(Source { from, downwards: number & 0x100 != 0, both_ways: number & 0x200 != 0, curve })
    }

    fn value(self, now: &Sources) -> f32 {
        // The value and the most it can be.
        let (value, most) = match self.from {
            From::One => return 1.0,
            From::WheelRange => return now.wheel_range / 12_700.0,
            From::Wheel => (f32::from(now.wheel) + 8192.0, 16_383.0),
            From::Velocity => (now.velocity.into(), 127.0),
            From::Key => (now.key.into(), 127.0),
            From::KeyPressure => (now.key_pressure.into(), 127.0),
            From::Pressure => (now.pressure.into(), 127.0),
            From::Controller(n) => (now.controllers[usize::from(n & 127)].into(), 127.0),
        };
        if self.both_ways {
            // The middle is 64 of 128 (or 8192 of 16384).
            let x = value / ((most + 1.0) / 2.0) - 1.0;
            let x = if self.downwards { -x } else { x };
            return match self.curve {
                Curve::Linear => x,
                Curve::Concave => concave(x.abs()).copysign(x),
                Curve::Convex => convex(x.abs()).copysign(x),
                Curve::Switch => if x >= 0.0 { 1.0 } else { -1.0 },
            };
        }
        let value = if self.downwards { most - value } else { value };
        match self.curve {
            Curve::Linear => value / (most + 1.0),
            // By the most it can be, so that full velocity and volume are full loudness.
            Curve::Concave => concave(value / most),
            Curve::Convex => convex(value / most),
            Curve::Switch => if value >= (most + 1.0) / 2.0 { 1.0 } else { 0.0 },
        }
    }

    /// Whether it can change while a note sounds.
    fn moves(self) -> bool {
        !matches!(self.from, From::One | From::Velocity | From::Key)
    }
}

/// One ready to be worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modulator {
    source: Source,
    by: Source,
    pub to: u8,
    amount: f32,
    absolute: bool,
}

impl Modulator {
    fn read(raw: &RawModulator) -> Option<Modulator> {
        let to = if raw.to == INITIAL_PITCH { PITCH } else { u8::try_from(raw.to).ok()? };
        // What isn't a setting that can be moved: the links to instruments and samples, the ranges and the keys.
        if to >= 60 || matches!(to, 14 | 18..=20 | 41..=44 | 46 | 47 | 49 | 53..=55 | 57..=59) || raw.amount == 0 {
            return None;
        }
        let absolute = match raw.transform {
            0 => false,
            2 => true,
            _ => return None,
        };
        Some(Modulator { source: Source::read(raw.source)?, by: Source::read(raw.by)?, to, amount: raw.amount.into(), absolute })
    }

    pub fn value(&self, now: &Sources) -> f32 {
        let value = self.amount * self.source.value(now) * self.by.value(now);
        if self.absolute { value.abs() } else { value }
    }

    pub fn moves(&self) -> bool {
        self.source.moves() || self.by.moves()
    }
}

/// Puts a zone's own over those from further out.
fn lay_over(under: &mut Vec<RawModulator>, over: &[RawModulator]) {
    for m in over {
        match under.iter_mut().find(|u| u.same(m)) {
            Some(u) => *u = *m,
            None => under.push(*m),
        }
    }
}

/// More than any real sound has. A damaged file mustn't make each note take long.
const MOST: usize = 64;

/// All that act on a note: the standard ones with the instrument's over them, and the preset's added.
pub fn together(instrument: [&[RawModulator]; 2], preset: [&[RawModulator]; 2]) -> Vec<RawModulator> {
    let mut all = STANDARD.to_vec();
    let mut added = Vec::new();
    for (into, zones) in [(&mut all, instrument), (&mut added, preset)] {
        for zone in zones {
            lay_over(into, &zone[..zone.len().min(MOST)]);
        }
    }
    all.extend(added);
    all
}

pub fn ready(all: &[RawModulator]) -> impl Iterator<Item = Modulator> {
    all.iter().filter_map(Modulator::read).take(MOST)
}
