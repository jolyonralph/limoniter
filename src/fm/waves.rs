//! The operators' waves. The sine is worked out. The others are tables made without the harmonics that are too high
//! for the pitch they're played at, so they don't fold back; and with no steady part, so they can't thump.

use super::patch::Wave;
use std::sync::OnceLock;

/// The sine of so many turns.
#[inline(always)]
pub fn sine(turns: f32) -> f32 {
    // Adding and taking away so big a number leaves the nearest whole one: quicker here than rounding.
    const BIG: f32 = 12_582_912.0;
    let x = turns - ((turns + BIG) - BIG);
    let z = x * x;
    // Exactly nothing at a half turn, and within 0.0000002 elsewhere.
    let zz = z * z;
    let p = (25.132_73 + z * -64.834_68) + zz * ((67.043_9 + z * -38.123_196) + zz * 12.233_301);
    x * (0.25 - z) * p
}

/// The harmonics in the fullest table. Each one after has half as many.
const MOST: usize = 1024;
const TABLES: usize = 11;
const SHAPES: usize = 10;

pub struct Table {
    /// One more than the length, so the last can be joined to the first.
    samples: Vec<f32>,
    length: f32,
}

impl Table {
    #[inline(always)]
    pub fn at(&self, turns: f32) -> f32 {
        let place = (turns - turns.floor()) * self.length;
        let whole = (place as usize).min(self.samples.len() - 2);
        let (a, b) = (self.samples[whole], self.samples[whole + 1]);
        a + (b - a) * (place - whole as f32)
    }
}

pub struct Waves {
    tables: Vec<[Table; TABLES]>,
}

/// A wave as it's drawn, at a place from 0 to 1.
pub fn drawn(wave: Wave, x: f64) -> f64 {
    let sine = (x * std::f64::consts::TAU).sin();
    match wave {
        Wave::Sine | Wave::Noise => sine,
        Wave::Half => sine.max(0.0),
        Wave::Humps => sine.abs(),
        Wave::Quarters => if x % 0.5 < 0.25 { sine.abs() } else { 0.0 },
        Wave::Double => if x < 0.5 { (2.0 * x * std::f64::consts::TAU).sin() } else { 0.0 },
        Wave::DoubleHumps => if x < 0.5 { (2.0 * x * std::f64::consts::TAU).sin().abs() } else { 0.0 },
        Wave::Square => if x < 0.5 { 1.0 } else { -1.0 },
        // The chip's falls by a level of its logarithm table for each step: 96 dB in half a turn.
        Wave::Spike => if x < 0.5 { 10f64.powf(-x * 2.0 * 96.0 / 20.0) } else { -10f64.powf(-(1.0 - x) * 2.0 * 96.0 / 20.0) },
        Wave::Triangle => if x < 0.25 { 4.0 * x } else if x < 0.75 { 2.0 - 4.0 * x } else { 4.0 * x - 4.0 },
        Wave::Saw => if x == 0.0 { 0.0 } else { 1.0 - 2.0 * x },
        Wave::Pulse => if x < 0.25 { 1.0 } else { 0.0 },
    }
}

/// A plain fast Fourier transform, in place. The length is a power of two.
fn transform(real: &mut [f64], imaginary: &mut [f64]) {
    let n = real.len();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            real.swap(i, j);
            imaginary.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (s, c) = (-std::f64::consts::PI * k as f64 / half as f64).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (r, i) = (real[b] * c - imaginary[b] * s, real[b] * s + imaginary[b] * c);
                (real[b], imaginary[b]) = (real[a] - r, imaginary[a] - i);
                (real[a], imaginary[a]) = (real[a] + r, imaginary[a] + i);
            }
        }
        half *= 2;
    }
}

/// The wave's harmonics, as the sine and cosine of each.
fn harmonics(wave: Wave) -> Vec<(f64, f64)> {
    const N: usize = 1 << 15;
    // Each place is halfway along its step, so that a jump falls between two.
    let mut real: Vec<f64> = (0..N).map(|i| drawn(wave, (i as f64 + 0.5) / N as f64)).collect();
    let mut imaginary = vec![0.0; N];
    transform(&mut real, &mut imaginary);
    (0..=MOST)
        .map(|h| {
            // Put back by the half step.
            let (s, c) = (-std::f64::consts::PI * h as f64 / N as f64).sin_cos();
            let (r, i) = (real[h] * c - imaginary[h] * s, real[h] * s + imaginary[h] * c);
            (-2.0 * i / N as f64, 2.0 * r / N as f64)
        })
        .collect()
}

/// So long that the straight lines between its samples are 80 dB closer to the wave than it's loud.
fn table(harmonics: &[(f64, f64)], which: usize) -> Table {
    let most = MOST >> which;
    let length = (most * 16).max(2048);
    let (mut real, mut imaginary) = (vec![0.0; length], vec![0.0; length]);
    for (h, (sine, cosine)) in harmonics.iter().enumerate().take(most + 1).skip(1) {
        (real[h], imaginary[h]) = (*cosine, *sine);
    }
    transform(&mut real, &mut imaginary);
    let mut samples: Vec<f32> = real.iter().map(|s| *s as f32).collect();
    samples.push(samples[0]);
    Table { samples, length: length as f32 }
}

/// The tables, made the first time they're asked for, which is not to be in the sound thread.
pub fn waves() -> &'static Waves {
    static WAVES: OnceLock<Waves> = OnceLock::new();
    WAVES.get_or_init(make)
}

pub(super) fn make() -> Waves {
    let tables = Wave::ALL[1..=SHAPES]
        .iter()
        .map(|wave| {
            let harmonics = harmonics(*wave);
            std::array::from_fn(|which| table(&harmonics, which))
        })
        .collect();
    Waves { tables }
}

impl Waves {
    /// The table of a wave with as many harmonics as fit under a frequency, for a note of another.
    pub fn table(&self, wave: Wave, hertz: f32, under: f32) -> Option<&Table> {
        let fit = (under / hertz.max(0.01)).clamp(1.0, MOST as f32);
        let which = (MOST as f32 / fit).log2().ceil() as usize;
        self.tables.get((wave as usize).checked_sub(1)?)?.get(which.min(TABLES - 1))
    }
}
