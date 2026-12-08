//! Instruments Limoniter makes in code for an imported MIDI file when no SoundFont is chosen: one for each of the
//! sixteen General MIDI families (a sine, a square, a saw, an organ, a plucked string, a piano-like decaying tone,
//! bells, noise) and a drum for each drum key. No samples are bundled; every one is calculated here.

use std::f32::consts::TAU;

/// A made instrument's sample: at `rate`, it sounds as MIDI note 60 (middle C), or for a drum, as it is.
#[derive(Clone, Debug)]
pub struct Made {
    pub name: String,
    pub data: Vec<i16>,
    /// How fast it plays for the note it was made at.
    pub rate: f32,
    /// A loop for a held tone; none for a sound that dies away by itself.
    pub looped: Option<(usize, usize)>,
    /// A tone that goes on while the key is held, with an envelope that holds; else a decay.
    pub sustained: bool,
    /// How long, in seconds, a held key takes to rise to full volume.
    pub attack: f32,
}

const MIDDLE_C: f32 = 261.6256;
const CYCLE: usize = 64;

pub const FAMILIES: [&str; 16] = [
    "Piano", "Chromatic percussion", "Organ", "Guitar", "Bass", "Strings", "Ensemble", "Brass", "Reed", "Pipe", "Synth lead", "Synth pad", "Synth effects", "Ethnic", "Percussive", "Sound effects",
];

pub fn family_name(family: u8) -> &'static str {
    FAMILIES[usize::from(family.min(15))]
}

/// A General MIDI program's family, 0 to 15.
pub fn family_of(program: u8) -> u8 {
    (program >> 3).min(15)
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn finish(mut v: Vec<f32>) -> Vec<i16> {
    let peak = v.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-6);
    for x in &mut v {
        *x = *x / peak * 0.85;
    }
    v.iter().map(|x| (x * 32767.0).round() as i16).collect()
}

/// One cycle of a wave of harmonics, each with its weight.
fn cycle(harmonics: &[(usize, f32)]) -> Vec<f32> {
    (0..CYCLE).map(|i| harmonics.iter().filter(|(n, _)| *n * 2 < CYCLE).map(|&(n, a)| a * (TAU * (n * i) as f32 / CYCLE as f32).sin()).sum()).collect()
}

fn held(name: &str, harmonics: &[(usize, f32)], attack: f32) -> Made {
    // Many cycles, so the loop is a long one and the mixer's rounding doesn't make a tone of its own.
    let one = cycle(harmonics);
    let data: Vec<f32> = (0..CYCLE * 4).map(|i| one[i % CYCLE]).collect();
    Made { name: name.into(), data: finish(data), rate: CYCLE as f32 * MIDDLE_C, looped: Some((0, CYCLE * 4)), sustained: true, attack }
}

fn pluck(name: &str, damping: f32) -> Made {
    // Karplus-Strong: a burst of noise round a short delay line with a little averaging.
    let rate = 22_050.0;
    let delay = (rate / MIDDLE_C).round() as usize;
    let mut noise = Noise(0x9E37_79B9);
    let mut line: Vec<f32> = (0..delay).map(|_| noise.next()).collect();
    let mut out = Vec::new();
    for i in 0..(rate * 1.6) as usize {
        let at = i % delay;
        let next = (at + 1) % delay;
        let v = line[at];
        out.push(v);
        line[at] = damping * 0.5 * (line[at] + line[next]);
    }
    Made { name: name.into(), data: finish(out), rate: delay as f32 * MIDDLE_C, looped: None, sustained: false, attack: 0.0 }
}

fn piano(name: &str) -> Made {
    let rate = 22_050.0;
    let mut noise = Noise(12345);
    let out: Vec<f32> = (0..(rate * 2.2) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            let mut v = 0.0;
            for n in 1..=10usize {
                let f = MIDDLE_C * n as f32 * (1.0 + 0.0004 * (n * n) as f32).sqrt();
                let decay = 1.6 / (1.0 + 0.7 * n as f32);
                v += (TAU * f * t).sin() * (1.0 / n as f32) * (-t / decay).exp();
            }
            v + noise.next() * 0.25 * (-t * 90.0).exp()
        })
        .collect();
    Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
}

fn bell(name: &str, length: f32) -> Made {
    let rate = 22_050.0;
    let out: Vec<f32> = (0..(rate * length) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            [(1.0, 1.0, 1.4), (2.76, 0.6, 0.9), (5.4, 0.35, 0.5), (8.93, 0.2, 0.3)].iter().map(|&(r, a, d)| a * (TAU * MIDDLE_C * r * t).sin() * (-t / d).exp()).sum()
        })
        .collect();
    Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
}

fn noise_burst(name: &str, length: f32, decay: f32, high: bool, seed: u32) -> Made {
    let rate = 22_050.0;
    let mut noise = Noise(seed);
    let mut last = 0.0;
    let out: Vec<f32> = (0..(rate * length) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            let n = noise.next();
            let v = if high { n - last } else { n };
            last = n;
            v * (-t / decay).exp()
        })
        .collect();
    Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
}

fn sweep(name: &str, from: f32, to: f32, length: f32, decay: f32, click: f32) -> Made {
    let rate = 22_050.0;
    let mut phase = 0.0f32;
    let mut noise = Noise(777);
    let out: Vec<f32> = (0..(rate * length) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            let f = to + (from - to) * (-t * 18.0).exp();
            phase += TAU * f / rate;
            phase.sin() * (-t / decay).exp() + noise.next() * click * (-t * 200.0).exp()
        })
        .collect();
    Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
}

/// The instrument for a General MIDI family, as it sounds at middle C.
pub fn melodic(family: u8) -> Made {
    let name = family_name(family);
    let saw: Vec<(usize, f32)> = (1..=15).map(|n| (n, 1.0 / n as f32)).collect();
    match family {
        0 => piano(name),
        1 => bell(name, 1.5),
        2 => held(name, &[(1, 1.0), (2, 0.8), (3, 0.5), (4, 0.4), (6, 0.25), (8, 0.2)], 0.0),
        3 | 13 => pluck(name, 0.996),
        4 => pluck(name, 0.9985),
        5 => held(name, &saw.iter().map(|&(n, a)| (n, a * if n > 8 { 0.4 } else { 1.0 })).collect::<Vec<_>>(), 0.12),
        6 => held(name, &[(1, 1.0), (2, 0.5), (3, 0.6), (4, 0.2), (5, 0.3), (7, 0.15)], 0.15),
        7 => held(name, &(1..=12).map(|n| (n, 1.0 / (n as f32).powf(0.7))).collect::<Vec<_>>(), 0.04),
        8 => held(name, &(1..=15).step_by(2).map(|n| (n, 1.0 / n as f32)).collect::<Vec<_>>(), 0.03),
        9 => held(name, &[(1, 1.0), (3, 0.18), (5, 0.05)], 0.05),
        10 => held(name, &(1..=15).step_by(2).map(|n| (n, 1.0 / n as f32)).collect::<Vec<_>>(), 0.0),
        11 => held(name, &[(1, 1.0), (2, 0.4), (3, 0.35), (4, 0.15), (5, 0.1)], 0.3),
        14 => bell(name, 0.5),
        _ => noise_burst(name, 1.0, 0.35, false, 4242),
    }
}

/// A drum for a General MIDI percussion key (35 to 81; others are a short click).
pub fn drum(key: u8) -> Made {
    let name = drum_name(key);
    match key {
        35 | 36 => sweep(name, 170.0, 48.0, 0.45, 0.16, 0.5),
        38 | 40 => {
            let mut m = noise_burst(name, 0.28, 0.07, false, 31337);
            let tone = sweep(name, 220.0, 170.0, 0.28, 0.05, 0.0);
            for (a, b) in m.data.iter_mut().zip(&tone.data) {
                *a = (i32::from(*a) / 2 + i32::from(*b) / 3) as i16;
            }
            m
        }
        37 | 31 | 32 | 33 | 34 | 75 | 76 | 77 => sweep(name, 1800.0, 1300.0, 0.06, 0.012, 0.3),
        39 => {
            let rate = 22_050.0;
            let mut noise = Noise(99);
            let out: Vec<f32> = (0..(rate * 0.3) as usize)
                .map(|i| {
                    let t = i as f32 / rate;
                    let burst = |s: f32| (-((t - s).max(0.0)) / 0.012).exp() * if t >= s { 1.0 } else { 0.0 };
                    noise.next() * (burst(0.0) + burst(0.012) + burst(0.024) + 0.6 * (-t / 0.1).exp())
                })
                .collect();
            Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
        }
        41 | 43 | 45 | 47 | 48 | 50 => {
            let f = 70.0 + f32::from(key - 41) * 14.0;
            sweep(name, f * 1.6, f, 0.5, 0.17, 0.2)
        }
        42 | 44 => noise_burst(name, 0.08, 0.016, true, 5150),
        46 => noise_burst(name, 0.4, 0.1, true, 5151),
        49 | 52 | 55 | 57 => noise_burst(name, 1.2, 0.35, true, 2112),
        51 | 53 | 59 => {
            let mut m = noise_burst(name, 0.9, 0.2, true, 8080);
            let ring = bell(name, 0.9);
            for (a, b) in m.data.iter_mut().zip(&ring.data) {
                *a = (i32::from(*a) / 2 + i32::from(*b) / 4) as i16;
            }
            m
        }
        54 | 69 | 70 | 82 => noise_burst(name, 0.15, 0.04, true, 606),
        56 => {
            let rate = 22_050.0;
            let out: Vec<f32> = (0..(rate * 0.35) as usize)
                .map(|i| {
                    let t = i as f32 / rate;
                    let sq = |f: f32| (TAU * f * t).sin().signum();
                    (sq(540.0) + sq(800.0)) * (-t / 0.08).exp()
                })
                .collect();
            Made { name: name.into(), data: finish(out), rate, looped: None, sustained: false, attack: 0.0 }
        }
        60..=68 => sweep(name, 600.0 - f32::from(key - 60) * 40.0, 400.0 - f32::from(key - 60) * 30.0, 0.25, 0.07, 0.4),
        _ => sweep(name, 1200.0, 900.0, 0.1, 0.02, 0.4),
    }
}

pub fn drum_name(key: u8) -> &'static str {
    match key {
        35 | 36 => "Kick",
        37 => "Side stick",
        38 | 40 => "Snare",
        39 => "Clap",
        41 | 43 | 45 | 47 | 48 | 50 => "Tom",
        42 | 44 => "Closed hi-hat",
        46 => "Open hi-hat",
        49 | 52 | 55 | 57 => "Crash",
        51 | 53 | 59 => "Ride",
        56 => "Cowbell",
        _ => "Percussion",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_and_drum_makes_a_sound() {
        for f in 0..16 {
            let m = melodic(f);
            assert!(m.data.len() > 100, "{}", m.name);
            assert!(m.data.iter().any(|&s| s.abs() > 10000), "{} is silent", m.name);
            if let Some((a, b)) = m.looped {
                assert!(a < b && b <= m.data.len());
            }
        }
        for k in 27..=87 {
            assert!(drum(k).data.iter().any(|&s| s.abs() > 10000), "drum {k}");
        }
    }

    #[test]
    fn a_held_tone_is_at_middle_c() {
        let m = melodic(10);
        // Playing the loop at its rate gives middle C: 64 samples a cycle at 64 * 261.6 Hz.
        let rises = m.data.windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count();
        assert_eq!(rises, 4);
        assert!((m.rate / CYCLE as f32 - MIDDLE_C).abs() < 0.01);
    }
}
