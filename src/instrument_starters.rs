//! The starter instruments: a set of drums, bass, leads, pads, keys, chip waves and effects that Limoniter makes
//! itself, in code, so the sample library is never empty. Nothing here is loaded from a file or taken from any
//! recording: every sound is a sum of sines, sweeps and noise computed on the spot, so they are original and free to
//! use (CC0, which each instrument's source details say). They are short, 16-bit (the chip waves 8-bit, one cycle
//! each, looped as trackers like them), peak near -1 dBFS, have no DC, and the ones that sustain carry a loop whose
//! ends join without a step.

use crate::instrument_library::{InsLoop, Instrument, Source};
use std::f64::consts::TAU;

/// C-4, in hertz.
const C4: f64 = 261.625_565_300_598_6;
/// The loudest sample of a sound: -1 dBFS.
const PEAK: f64 = 0.891;
/// The rate of the sounds that don't loop.
const RATE: u32 = 22_050;
/// What the instruments say of themselves.
const COMMENT: &str = "Made by Limoniter in code, from nothing but sines, sweeps and noise. CC0 1.0: free to use for anything.";

/// One starter instrument and the folder it goes in.
pub struct Starter {
    pub folder: &'static str,
    pub ins: Instrument,
}

fn source() -> Source {
    Source { file: "Limoniter's starter instruments".into(), format: "Made by Limoniter".into(), tags: vec![("Licence".into(), "CC0 1.0 (public domain)".into())], added: Source::today(), ..Source::default() }
}

/// A small, steady noise: the same every time.
struct Rng(u64);

impl Rng {
    /// -1 to 1.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        v as f64 / (1u64 << 52) as f64 - 1.0
    }
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A sound over time: `rate` times `seconds` frames of `f(t)`.
fn timed(rate: u32, seconds: f64, mut f: impl FnMut(f64) -> f64) -> Vec<f64> {
    (0..(f64::from(rate) * seconds) as usize).map(|i| f(i as f64 / f64::from(rate))).collect()
}

/// A sound that follows a sweeping pitch: its phase adds up as the frequency changes. `f(t)` is the fundamental in hertz,
/// `shape(phase)` the wave, `amp(t)` the loudness.
fn sweep(rate: u32, seconds: f64, f: impl Fn(f64) -> f64, shape: impl Fn(f64, f64) -> f64, amp: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut phase = 0.0;
    timed(rate, seconds, |t| {
        let hz = f(t);
        phase += TAU * hz / f64::from(rate);
        shape(phase, hz) * amp(t)
    })
}

/// Differences of neighbours: the low end taken out, as a hi-hat or a crash wants.
fn highpass(x: &[f64]) -> Vec<f64> {
    let mut last = 0.0;
    x.iter()
        .map(|&v| {
            let d = v - last;
            last = v;
            d
        })
        .collect()
}

/// A one-pole low pass.
fn lowpass(x: &[f64], k: f64) -> Vec<f64> {
    let mut y = 0.0;
    x.iter()
        .map(|&v| {
            y += k * (v - y);
            y
        })
        .collect()
}

/// Makes a sound that doesn't loop into an instrument: the mean taken out, the first and last milliseconds faded so it
/// starts and ends at zero, the loudest sample set to -1 dBFS.
fn one_shot(folder: &'static str, name: &str, mut x: Vec<f64>, note: Option<f64>) -> Starter {
    let mean = x.iter().sum::<f64>() / x.len().max(1) as f64;
    let n = x.len();
    let (fade_in, fade_out) = ((f64::from(RATE) * 0.0005) as usize + 1, (f64::from(RATE) * 0.006) as usize + 1);
    for (i, v) in x.iter_mut().enumerate() {
        *v = (*v - mean) * smooth(i as f64 / fade_in as f64) * smooth((n - 1 - i) as f64 / fade_out as f64);
    }
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    let data = x.iter().map(|v| (v / peak * PEAK * 32767.0).round() as i16).collect();
    Starter { folder, ins: Instrument { name: name.into(), comment: COMMENT.into(), rate: RATE, bits: 16, data, note, looped: None, source: source() } }
}

/// A sound that sustains, at C-4: `wave(t, cycles)` is one loop of it, `t` from 0 to 1 and the wave periodic in it, with
/// `cycles` of the note's cycle in a loop. Before the loop there are `lead` loops fading in, so the loop's start is the
/// same sound as its end. The rate is chosen so that a cycle is exactly `per_cycle` frames.
fn sustained(folder: &'static str, name: &str, per_cycle: usize, cycles: usize, lead: usize, wave: impl Fn(f64, f64) -> f64) -> Starter {
    let rate = (C4 * per_cycle as f64).round() as u32;
    let l = per_cycle * cycles;
    let a = l * lead;
    let x: Vec<f64> = (0..a + l).map(|n| wave((n % l) as f64 / l as f64, cycles as f64) * if n < a { smooth(n as f64 / a as f64) } else { 1.0 }).collect();
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    let data = x.iter().map(|v| (v / peak * PEAK * 32767.0).round() as i16).collect();
    Starter { folder, ins: Instrument { name: name.into(), comment: COMMENT.into(), rate, bits: 16, data, note: Some(60.0), looped: Some(InsLoop { pingpong: false, start: a, end: a + l }), source: source() } }
}

/// How far up the harmonics may go for the sound to be played an octave higher with nothing folding back.
fn top(per_cycle: usize) -> usize {
    per_cycle / 4
}

/// A sum of the harmonics 1 to `top` of a cycle, each `amp(h)` loud, softened a little at the top so it doesn't ring.
fn harmonics(t: f64, cycles: f64, top: usize, amp: impl Fn(usize) -> f64) -> f64 {
    (1..=top)
        .map(|h| {
            let taper = if top > 1 { let x = h as f64 / (top as f64 + 1.0); (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) } else { 1.0 };
            amp(h) * taper * (TAU * h as f64 * cycles * t).sin()
        })
        .sum()
}

/// A chip wave of eight bits and one cycle, looped: the values are chosen whole so they add up to nothing.
fn chip(name: &str, values: Vec<i16>) -> Starter {
    let n = values.len();
    let data: Vec<i16> = values.iter().map(|&v| v << 8).collect();
    Starter { folder: "Chip", ins: Instrument { name: name.into(), comment: COMMENT.into(), rate: (C4 * n as f64).round() as u32, bits: 8, data, note: Some(60.0), looped: Some(InsLoop { pingpong: false, start: 0, end: n }), source: source() } }
}

/// A pulse of 32 values, `high` of them up, the rest down by as much as makes the sum nothing.
fn pulse(high: usize) -> Vec<i16> {
    let up = 113i32;
    let low = ((up * high as i32) as f64 / (32 - high) as f64).round() as i32;
    (0..32).map(|i| if i < high { up as i16 } else { -low as i16 }).collect()
}

fn drums() -> Vec<Starter> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::new();
    let mut noise = |n: usize| -> Vec<f64> { (0..n).map(|_| rng.next()).collect() };
    // Kick: a sine that falls from a thump to a boom, with a click, pushed a little.
    let kick = sweep(RATE, 0.45, |t| 46.0 + 150.0 * (-t * 30.0).exp(), |p, _| p.sin(), |t| (-t * 6.5).exp());
    let click = noise(kick.len());
    let kick: Vec<f64> = kick.iter().enumerate().map(|(i, &v)| (1.7 * (v + 0.25 * click[i] * (-(i as f64) / f64::from(RATE) * 450.0).exp())).tanh()).collect();
    out.push(one_shot("Drums", "Kick", kick, None));
    // Snare: two tones that fall a little, and bright noise.
    let n = noise(6615);
    let hp = highpass(&n);
    let snare: Vec<f64> = timed(RATE, 0.3, |t| {
        let i = (t * f64::from(RATE)) as usize;
        0.6 * ((TAU * (185.0 + 40.0 * (-t * 40.0).exp()) * t).sin() + 0.5 * (TAU * 330.0 * t).sin()) * (-t * 28.0).exp() + 0.8 * hp[i.min(hp.len() - 1)] * (-t * 15.0).exp()
    });
    out.push(one_shot("Drums", "Snare", snare, None));
    // Clap: noise with a band taken from it, in three quick bursts and a tail.
    let n = noise(6615);
    let band = lowpass(&highpass(&n), 0.45);
    let clap: Vec<f64> = timed(RATE, 0.3, |t| {
        let i = (t * f64::from(RATE)) as usize;
        let bursts: f64 = [0.0, 0.011, 0.022].iter().filter(|&&b| t >= b).map(|&b| (-(t - b) * 220.0).exp()).sum();
        band[i.min(band.len() - 1)] * (bursts * 0.5 + 0.9 * (-(t - 0.03).max(0.0) * 22.0).exp() * smooth((t - 0.022) / 0.01))
    });
    out.push(one_shot("Drums", "Clap", clap, None));
    // Hi-hats: six squares that don't fit together, with the low end taken away.
    let metal = |seconds: f64, decay: f64| -> Vec<f64> {
        let squares = timed(RATE, seconds, |t| [205.3, 304.4, 369.6, 522.7, 540.0, 800.0].iter().map(|f| if (TAU * f * 2.6 * t).sin() > 0.0 { 1.0 } else { -1.0 }).sum::<f64>());
        let hp = highpass(&highpass(&squares));
        hp.iter().enumerate().map(|(i, &v)| v * (-(i as f64) / f64::from(RATE) * decay).exp()).collect()
    };
    out.push(one_shot("Drums", "Closed hi-hat", metal(0.14, 60.0), None));
    out.push(one_shot("Drums", "Open hi-hat", metal(0.55, 7.5), None));
    // Toms.
    for (name, hz) in [("Tom low", 98.0), ("Tom mid", 138.0), ("Tom high", 196.0)] {
        let tom = sweep(RATE, 0.45, move |t| hz * (1.0 + 0.7 * (-t * 22.0).exp()), |p, _| p.sin() + 0.2 * (2.0 * p).sin(), |t| (-t * 8.0).exp());
        out.push(one_shot("Drums", name, tom, None));
    }
    // Rim: two short ringing tones and a tick.
    let n = noise(2000);
    let rim: Vec<f64> = timed(RATE, 0.09, |t| {
        let i = (t * f64::from(RATE)) as usize;
        ((TAU * 1700.0 * t).sin() + 0.8 * (TAU * 480.0 * t).sin()) * (-t * 90.0).exp() + 0.4 * n[i.min(n.len() - 1)] * (-t * 400.0).exp()
    });
    out.push(one_shot("Drums", "Rim", rim, None));
    // Crash: bright noise and the metal, dying slowly.
    let n = noise(31_000);
    let bright = highpass(&highpass(&n));
    let m = metal(1.4, 0.0);
    let crash: Vec<f64> = bright.iter().zip(&m).enumerate().map(|(i, (a, b))| (a + 0.25 * b) * (-(i as f64) / f64::from(RATE) * 3.4).exp() * (0.4 + (-(i as f64) / f64::from(RATE) * 30.0).exp())).collect();
    out.push(one_shot("Drums", "Crash", crash, None));
    out
}

fn bass() -> Vec<Starter> {
    let (p, hi) = (64, top(64));
    vec![
        sustained("Bass", "Sub bass", p, 2, 1, |t, k| (TAU * k * t).sin() + 0.18 * (TAU * 2.0 * k * t).sin() + 0.05 * (TAU * 3.0 * k * t).sin()),
        sustained("Bass", "Saw bass", p, 2, 1, move |t, k| harmonics(t, k, hi, |h| (-(h as f64) / 9.0).exp() / h as f64)),
        sustained("Bass", "Square bass", p, 2, 1, move |t, k| harmonics(t, k, hi, |h| if h % 2 == 1 { (-(h as f64) / 14.0).exp() / h as f64 } else { 0.0 })),
        // A pluck: every harmonic dies away, the high ones first.
        {
            let f = C4;
            let x = timed(RATE, 0.8, |t| (1..=top(64)).map(|h| (TAU * h as f64 * f * t).sin() / h as f64 * (-t * (3.0 + 2.2 * h as f64)).exp()).sum());
            one_shot("Bass", "Pluck bass", x, Some(60.0))
        },
    ]
}

fn leads() -> Vec<Starter> {
    let (p, hi) = (64, top(64));
    // A pulse of the given width: the cosines of its harmonics, with the width's own phase.
    let pulse_wave = move |width: f64| move |t: f64, k: f64| harmonics_cos(t, k, hi, width);
    vec![
        sustained("Leads", "Square lead", p, 2, 1, pulse_wave(0.5)),
        sustained("Leads", "Pulse 25% lead", p, 2, 1, pulse_wave(0.25)),
        sustained("Leads", "Saw lead", p, 2, 1, move |t, k| harmonics(t, k, hi, |h| 1.0 / h as f64)),
        sustained("Leads", "Soft sine lead", p, 2, 1, |t, k| (TAU * k * t).sin() + 0.14 * (TAU * 2.0 * k * t).sin() + 0.04 * (TAU * 3.0 * k * t).sin()),
    ]
}

/// The harmonics of a pulse of this width (0 to 1).
fn harmonics_cos(t: f64, cycles: f64, top: usize, width: f64) -> f64 {
    (1..=top)
        .map(|h| {
            let x = h as f64 / (top as f64 + 1.0);
            let taper = (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x);
            taper * (std::f64::consts::PI * h as f64 * width).sin() / h as f64 * (TAU * h as f64 * (cycles * t - width / 2.0)).cos()
        })
        .sum()
}

fn pads() -> Vec<Starter> {
    // 88 cycles to a loop: voices a cycle either side beat three times a second, and the loop still joins exactly.
    let (p, k, hi) = (64, 88, top(64));
    let voices = |t: f64, cycles: f64, d: f64, partial: &dyn Fn(usize) -> f64| -> f64 {
        (1..=hi).map(|h| partial(h) * (TAU * h as f64 * (cycles + d) * t + h as f64 * 0.9 + d).sin()).sum()
    };
    let warm = move |t: f64, c: f64| -> f64 {
        let partial = |h: usize| if h <= 8 { 1.0 / (h as f64).powf(1.6) } else { 0.0 };
        voices(t, c, -1.0, &partial) * 0.7 + voices(t, c, 0.0, &partial) + voices(t, c, 1.0, &partial) * 0.7
    };
    let strings = move |t: f64, c: f64| -> f64 {
        let partial = |h: usize| (-(h as f64) / 11.0).exp() / h as f64;
        voices(t, c, -1.0, &partial) * 0.8 + voices(t, c, 0.0, &partial) + voices(t, c, 1.0, &partial) * 0.8
    };
    // "Ah": strong harmonics near 700, 1100 and 2500 Hz.
    let choir = move |t: f64, c: f64| -> f64 {
        let partial = |h: usize| {
            let hz = C4 * h as f64;
            [(700.0, 1.0, 130.0), (1100.0, 0.6, 150.0), (2500.0, 0.3, 250.0)].iter().map(|&(f, a, bw)| a * (-((hz - f) / bw).powi(2)).exp()).sum::<f64>() + 0.05 / h as f64
        };
        voices(t, c, -1.0, &partial) * 0.8 + voices(t, c, 0.0, &partial) + voices(t, c, 1.0, &partial) * 0.8
    };
    vec![sustained("Pads", "Warm pad", p, k, 1, warm), sustained("Pads", "Strings-like pad", p, k, 1, strings), sustained("Pads", "Choir-like pad", p, k, 1, choir)]
}

fn keys() -> Vec<Starter> {
    // An FM bell: a carrier and a modulator that don't fit, the modulation dying faster than the sound.
    let bell = timed(RATE, 1.7, |t| {
        let (fc, fm) = (C4, C4 * 3.5);
        (-t * 2.2).exp() * (TAU * fc * t + 4.5 * (-t * 3.0).exp() * (TAU * fm * t).sin()).sin() + 0.3 * (-t * 3.5).exp() * (TAU * fc * 2.76 * t + 2.0 * (-t * 5.0).exp() * (TAU * fm * 2.0 * t).sin()).sin()
    });
    // An electric piano: a soft FM tone with a bell-like tine at the start and a thump.
    let epiano = timed(RATE, 1.6, |t| {
        let fc = C4;
        (-t * 1.7).exp() * (TAU * fc * t + (0.4 + 2.6 * (-t * 6.0).exp()) * (TAU * fc * t).sin()).sin() + 0.18 * (-t * 22.0).exp() * (TAU * fc * 7.0 * t + (TAU * fc * t).sin()).sin() + 0.2 * (-t * 3.0).exp() * (TAU * fc * 2.0 * t).sin()
    });
    vec![one_shot("Keys", "FM bell", bell, Some(60.0)), one_shot("Keys", "Electric piano", epiano, Some(60.0))]
}

fn chips() -> Vec<Starter> {
    let triangle: Vec<i16> = (0..32).map(|i| (if i < 16 { -113.0 + 226.0 * i as f64 / 15.0 } else { 113.0 - 226.0 * (i - 16) as f64 / 15.0 }).round() as i16).collect();
    let saw: Vec<i16> = (0..32).map(|i| (-113.0 + 226.0 * i as f64 / 31.0).round() as i16).collect();
    // Noise, kept long enough that its loop doesn't sound like a pitch: the values with their own mean taken out.
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let raw: Vec<f64> = (0..4096).map(|_| rng.next()).collect();
    let mean = raw.iter().sum::<f64>() / raw.len() as f64;
    let noise: Vec<i16> = raw.iter().map(|v| ((v - mean) * 113.0).round() as i16).collect();
    let mut noise_ins = chip("Chip noise", noise);
    noise_ins.ins.note = None;
    noise_ins.ins.rate = 16_744;
    vec![chip("Chip square", pulse(16)), chip("Chip pulse 12.5%", pulse(4)), chip("Chip pulse 25%", pulse(8)), chip("Chip triangle", triangle), chip("Chip saw", saw), noise_ins]
}

fn effects() -> Vec<Starter> {
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    let hz_cap = f64::from(RATE) * 0.45;
    let mut out = Vec::new();
    // A laser: a bright tone falling fast.
    let laser = sweep(RATE, 0.3, |t| 3200.0 * (-t * 9.0).exp() + 260.0, |p, hz| (1..=4).filter(|&h| hz * (h as f64) < hz_cap).map(|h| (p * h as f64).sin() / h as f64).sum(), |t| (1.0 - t / 0.3).powf(1.4));
    out.push(one_shot("FX", "Laser", laser, None));
    // A zap: noise and a falling tone.
    let n: Vec<f64> = (0..6000).map(|_| rng.next()).collect();
    let tone = sweep(RATE, 0.28, |t| 1500.0 * (-t * 14.0).exp() + 55.0, |p, _| (p + 2.0 * (p * 0.5).sin()).sin(), |t| (-t * 9.0).exp());
    let zap: Vec<f64> = tone.iter().enumerate().map(|(i, v)| v + 0.45 * n[i.min(n.len() - 1)] * (-(i as f64) / f64::from(RATE) * 26.0).exp()).collect();
    out.push(one_shot("FX", "Zap", zap, None));
    // Sweeps: a bright tone rising, or falling, through a swell.
    let tone = |rising: bool| {
        sweep(
            RATE,
            1.0,
            move |t| {
                let u = if rising { t } else { 1.0 - t };
                140.0 * (14.0f64).powf(u)
            },
            |p, hz| (1..=6).filter(|&h| hz * (h as f64) < hz_cap).map(|h| (p * h as f64).sin() / h as f64).sum(),
            move |t| if rising { smooth(t / 0.9) * (1.0 - smooth((t - 0.9) / 0.1)) } else { smooth(t / 0.08) * (1.0 - smooth((t - 0.2) / 0.8)) },
        )
    };
    out.push(one_shot("FX", "Rising sweep", tone(true), None));
    out.push(one_shot("FX", "Falling sweep", tone(false), None));
    out
}

/// Every starter instrument, made fresh: nothing is read from anywhere.
pub fn all() -> Vec<Starter> {
    let mut out = drums();
    out.extend(bass());
    out.extend(leads());
    out.extend(pads());
    out.extend(keys());
    out.extend(chips());
    out.extend(effects());
    for s in &mut out {
        let i = &mut s.ins;
        (i.source.rate, i.source.bits, i.source.channels, i.source.end_frame, i.source.end_seconds) = (i.rate, u32::from(i.bits), 1, i.data.len(), i.data.len() as f64 / f64::from(i.rate.max(1)));
    }
    out
}

#[cfg(test)]
#[path = "instrument_starters_tests.rs"]
mod tests;
