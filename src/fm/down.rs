//! From the fast rate the operators run at to the speakers' own: what's too high to be heard is filtered away before
//! it can fold back.

use super::{MOST, TICK};
use std::sync::OnceLock;

/// The distinct weights of each filter: half of the rest are nothing, and the two sides are the same.
const LONG: usize = 20;
const SHORT: usize = 6;
const LONG_HELD: usize = 4 * LONG - 2;
const SHORT_HELD: usize = 4 * SHORT - 2;

/// The weights of a filter that halves the rate.
fn weights<const N: usize>() -> [f32; N] {
    let bessel = |x: f64| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (x / 2.0 / f64::from(k)).powi(2);
            sum += term;
        }
        sum
    };
    let w: [f64; N] = std::array::from_fn(|k| {
        let x = (2 * k + 1) as f64;
        let window = bessel(10.0 * (1.0 - (x / (2 * N) as f64).powi(2)).sqrt()) / bessel(10.0);
        (std::f64::consts::FRAC_PI_2 * x).sin() / (std::f64::consts::PI * x) * window
    });
    // A steady level comes out as it went in.
    let sum: f64 = w.iter().sum();
    w.map(|w| (w * 0.25 / sum) as f32)
}

pub struct Weights {
    long: [f32; LONG],
    short: [f32; SHORT],
}

pub fn ready() -> &'static Weights {
    static WEIGHTS: OnceLock<Weights> = OnceLock::new();
    WEIGHTS.get_or_init(|| Weights { long: weights(), short: weights() })
}

/// The samples one channel still needs.
#[derive(Clone, Copy)]
pub struct Down {
    long: [f32; LONG_HELD],
    short: [f32; SHORT_HELD],
}

impl Default for Down {
    fn default() -> Down {
        Down { long: [0.0; LONG_HELD], short: [0.0; SHORT_HELD] }
    }
}

/// Halves the rate of `from` into the front of `to`.
fn halve<const N: usize, const HELD: usize>(weights: &[f32; N], held: &mut [f32; HELD], from: &[f32], to: &mut [f32]) {
    let n = from.len() / 2;
    // Every other sample, and those between.
    let (mut even, mut odd) = ([0f32; (LONG_HELD + MOST) / 2], [0f32; (LONG_HELD + MOST) / 2]);
    for (i, [a, b]) in held.as_chunks::<2>().0.iter().chain(from.as_chunks::<2>().0).enumerate() {
        (even[i], odd[i]) = (*a, *b);
    }
    for (to, middle) in to[..n].iter_mut().zip(&odd[N - 1..]) {
        *to = middle * 0.5;
    }
    for (k, w) in weights.iter().enumerate() {
        let (before, after) = (&even[N - 1 - k..][..n], &even[N + k..][..n]);
        for ((to, a), b) in to[..n].iter_mut().zip(before).zip(after) {
            *to += w * (a + b);
        }
    }
    // What's held may be longer than what came.
    if from.len() >= HELD {
        held.copy_from_slice(&from[from.len() - HELD..]);
    } else {
        held.copy_within(from.len().., 0);
        held[HELD - from.len()..].copy_from_slice(from);
    }
}

impl Down {
    /// Makes a tick at the speakers' rate of one at 1, 2 or 4 times that.
    pub fn run(&mut self, weights: &Weights, from: &[f32], to: &mut [f32; TICK]) {
        match from.len() / TICK {
            1 => to.copy_from_slice(from),
            2 => halve(&weights.long, &mut self.long, from, to),
            _ => {
                let mut half = [0f32; 2 * TICK];
                halve(&weights.short, &mut self.short, from, &mut half);
                halve(&weights.long, &mut self.long, &half, to);
            }
        }
    }
}
