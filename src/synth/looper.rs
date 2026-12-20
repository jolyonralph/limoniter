//! Finding where a held sound can be looped with nothing heard at the join, and making the join.
//!
//! A loop is only as good as the likeness of what's before its start to what's before its end: played round, the one
//! follows on as the other did. For a sound that stays as it is, any whole number of its waves will do. One that's
//! slowly moving, as detuned copies beat together, is only like itself again when all its parts have come round, so
//! every length there's room for is tried, from several starts.

use crate::sample_restore::Fft;

/// What's searched, in samples a second: enough to tell the likely places by. They're then compared at the sound's
/// own rate.
const COARSE: f64 = 12_000.0;
/// A mismatch that's gone over this often, in seconds, is heard as an unsteadiness; one further apart, as a change.
const OFTEN: f64 = 0.5;
/// A join as good as this isn't heard at all, so the shortest loop that has one will do.
const PERFECT: f64 = 0.002;
/// The most a join can be out by, by `cost`, and be called good; and be worth having.
pub const GOOD: f64 = 0.05;
pub const FAIR: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// In samples of the sound searched. The length isn't a whole number of them.
    pub end: usize,
    pub length: f64,
    /// How unlike the two sides of the join are, weighed by how often it's gone over: 0 is not at all.
    pub cost: f64,
    /// How many samples before the join are to be blended.
    pub blend: usize,
}

/// A sound at another rate: `step` is how far on in the old each sample of the new is. What the new can't hold is left
/// out.
pub fn resample(sound: &[f32], step: f64, frames: usize) -> Vec<f32> {
    const HALF: f64 = 24.0;
    let cut = (1.0 / step).min(1.0) * 0.97;
    let reach = HALF / cut;
    // The bell the sinc is cut off by, looked up: a Kaiser window, over 90 dB down outside.
    let bell: Vec<f64> = (0..=1024).map(|i| kaiser(f64::from(i) / 1024.0)).collect();
    (0..frames)
        .map(|n| {
            let at = n as f64 * step;
            let (from, to) = ((at - reach).ceil() as i64, (at + reach).floor() as i64);
            // The sine goes round by the same angle from each sample to the next, so it's turned and not worked out.
            let turn = std::f64::consts::PI * cut;
            let (mut sin, mut cos) = ((from as f64 - at) * turn).sin_cos();
            let (by_sin, by_cos) = turn.sin_cos();
            let mut sum = 0.0;
            for i in from..=to {
                let away = i as f64 - at;
                if i >= 0 && (i as usize) < sound.len() {
                    let wave = if away.abs() < 1e-9 { cut } else { sin / (std::f64::consts::PI * away) };
                    let place = (away.abs() / reach * 1024.0).min(1023.999);
                    let (low, part) = (place as usize, place.fract());
                    sum += f64::from(sound[i as usize]) * wave * (bell[low] + (bell[low + 1] - bell[low]) * part);
                }
                (sin, cos) = (sin * by_cos + cos * by_sin, cos * by_cos - sin * by_sin);
            }
            sum as f32
        })
        .collect()
}

fn kaiser(x: f64) -> f64 {
    let bessel = |x: f64| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (x / 2.0 / f64::from(k)).powi(2);
            sum += term;
        }
        sum
    };
    bessel(9.0 * (1.0 - x * x).max(0.0).sqrt()) / bessel(9.0)
}

/// How alike two stretches are, from 1 down: their difference against their size, so one louder than the other is
/// unlike it too.
fn alike(a: &[f32], b: &[f32]) -> f64 {
    let (mut cross, mut size) = (0.0, 1e-12);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (f64::from(*a), f64::from(*b));
        cross += a * b;
        size += a * a + b * b;
    }
    2.0 * cross / size
}

pub fn cost(likeness: f64, seconds: f64) -> f64 {
    (1.0 - likeness).max(0.0) / (seconds / OFTEN).min(1.0)
}

/// The loudness of each twentieth of a second: of the whole sound, and of what's bright in it.
fn levels(sound: &[f32], rate: f64) -> (Vec<f64>, Vec<f64>) {
    let piece = (rate / 20.0) as usize;
    let power = |p: &[f32]| p.iter().map(|s| f64::from(s * s)).sum::<f64>() / p.len() as f64 + 1e-14;
    let bright: Vec<f32> = sound.windows(2).map(|w| w[1] - w[0]).collect();
    (sound.chunks_exact(piece).map(power).collect(), bright.chunks_exact(piece).map(power).collect())
}

/// When a held sound has got to how it will stay, in seconds: its loudness and brightness, smoothed over half a
/// second, are what they are later on.
pub fn settled(sound: &[f32], rate: f64) -> f64 {
    let (loud, bright) = levels(sound, rate);
    [loud, bright]
        .into_iter()
        .map(|levels| {
            let smooth: Vec<f64> = levels.windows(10.min(levels.len().max(1))).map(|w| 10.0 * (w.iter().sum::<f64>() / w.len() as f64).log10()).collect();
            let late = &smooth[smooth.len() / 2..];
            if late.is_empty() {
                return 0.0;
            }
            let usual = late.iter().sum::<f64>() / late.len() as f64;
            let moves = late.iter().fold(0.0f64, |most, l| most.max((l - usual).abs()));
            let near = moves * 1.2 + 1.0;
            smooth.iter().rposition(|l| (l - usual).abs() > near).map_or(0.0, |i| (i + 1) as f64 / 20.0)
        })
        .fold(0.0, f64::max)
}

/// The best loop in a sound, of at least `least` samples, between `from` and the end.
pub fn find(sound: &[f32], rate: f64, hertz: f64, from: usize, least: usize) -> Option<Found> {
    let shrink = (rate / COARSE).max(1.0);
    let small = resample(sound, shrink, (sound.len() as f64 / shrink) as usize);
    let small_rate = rate / shrink;
    // Four waves, or a twenty-fifth of a second: long enough to be sure of every part's place.
    let window = (0.04f64.max(4.0 / hertz).min(0.2) * small_rate) as usize;
    let (from, least) = ((from as f64 / shrink) as usize, (least as f64 / shrink).ceil() as usize);
    let first = from.max(window);
    if small.len() < first + least + 2 {
        return None;
    }
    let size = (small.len() + window).next_power_of_two();
    let fft = Fft::new(size);
    let (mut whole_re, mut whole_im) = (vec![0.0; size], vec![0.0; size]);
    small.iter().zip(&mut whole_re).for_each(|(s, w)| *w = f64::from(*s));
    fft.run(&mut whole_re, &mut whole_im, false);
    let mut energy = vec![0.0f64; small.len() + 1];
    for (i, s) in small.iter().enumerate() {
        energy[i + 1] = energy[i] + f64::from(s * s);
    }
    let room = small.len() - first - least;
    let starts = 8.min(room / (window / 4).max(1) + 1);
    let mut likely: Vec<(f64, usize, usize)> = Vec::new();
    for n in 0..starts {
        let start = first + room * n / (starts * 2);
        // What's before the start, against what's before every end there could be.
        let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
        small[start - window..start].iter().zip(&mut re).for_each(|(s, w)| *w = f64::from(*s));
        fft.run(&mut re, &mut im, false);
        for i in 0..size {
            (re[i], im[i]) = (whole_re[i] * re[i] + whole_im[i] * im[i], whole_im[i] * re[i] - whole_re[i] * im[i]);
        }
        fft.run(&mut re, &mut im, true);
        let here = energy[start] - energy[start - window];
        let like = |end: usize| 2.0 * re[end - window] / (here + energy[end] - energy[end - window] + 1e-12);
        let mut tops: Vec<(f64, usize, usize)> = Vec::new();
        for end in start + least..small.len() {
            let l = like(end);
            if l > 0.5 && l >= like(end - 1) && (end + 1 == small.len() || l > like(end + 1)) {
                tops.push((cost(l, (end - start) as f64 / small_rate), start, end));
            }
        }
        // The shortest good one, and then the best of all.
        likely.extend(tops.iter().filter(|t| t.0 < PERFECT * 4.0).take(4));
        tops.sort_by(|a, b| a.0.total_cmp(&b.0));
        likely.extend(tops.iter().take(10));
    }
    // At the sound's own rate, to a fraction of a sample.
    let window = ((window as f64 * shrink) as usize).min(sound.len());
    let mut best: Option<(f64, Found)> = None;
    for (_, start, end) in likely {
        let start = ((start as f64 * shrink) as usize).max(window);
        let about = (end as f64 * shrink) as usize;
        let near = shrink.ceil() as usize + 1;
        let like = |end: usize| if end <= sound.len() && end > start + window { alike(&sound[start - window..start], &sound[end - window..end]) } else { -1.0 };
        let Some(at) = (about.saturating_sub(near)..=about + near).max_by(|a, b| like(*a).total_cmp(&like(*b))) else { continue };
        let (before, top, after) = (like(at - 1), like(at), like(at + 1));
        if top < 0.0 {
            continue;
        }
        // The top of a curve through three points.
        let bend = before - 2.0 * top + after;
        let (part, top) = if before > 0.0 && after > 0.0 && bend < 0.0 {
            let part = (0.5 * (before - after) / bend).clamp(-0.5, 0.5);
            (part, (top - 0.25 * (before - after) * part).min(1.0))
        } else {
            (0.0, top)
        };
        let length = (at - start) as f64 + part;
        let seconds = length / rate;
        let cost = cost(top, seconds);
        // Perfect ones are as good as each other, and then the soonest over takes the least room. One that's nearly so
        // pulls each part of the sound to a whole number of times in the loop, which is less the longer it is.
        let rank = (cost - PERFECT).max(0.0) + 0.004 * at as f64 / rate + if cost > PERFECT { 0.02 * (1.0 - seconds).max(0.0) + if seconds < 0.25 { 0.05 } else { 0.0 } } else { 0.0 };
        if best.is_none_or(|(b, _)| rank < b) {
            let blend = if cost <= PERFECT { (0.01 * rate) as usize } else { (0.15 * rate) as usize };
            best = Some((rank, Found { end: at, length, cost, blend: blend.min((length * 0.45) as usize).min(start) }));
        }
    }
    best.map(|(_, found)| found)
}

/// Blends what's before the end of a loop into what's before its start, so that it goes round with no step. The two
/// are kept as loud together as they are apart.
pub fn join(sound: &mut [f32], start: usize, end: usize, blend: usize) {
    let blend = blend.min(start).min(end - start);
    let like = alike(&sound[start - blend..start], &sound[end - blend..end]).clamp(0.0, 1.0) as f32;
    for i in 0..blend {
        let along = (i + 1) as f32 / (blend + 1) as f32;
        let along = along * along * (3.0 - 2.0 * along);
        let keep = 1.0 / (along * along + (1.0 - along) * (1.0 - along) + 2.0 * along * (1.0 - along) * like).sqrt();
        let (a, b) = (sound[end - blend + i], sound[start - blend + i]);
        sound[end - blend + i] = (a * (1.0 - along) + b * along) * keep;
    }
}
