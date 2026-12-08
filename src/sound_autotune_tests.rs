//! Pitch correction on synthetic sounds (a sung-like tone: a few harmonics, notes with gaps between).

use super::*;

const RATE: f64 = 44_100.0;

fn hz_of(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// A voice-like tone, harmonics falling away, for each (exact MIDI note, seconds, vibrato cents), 40 ms of quiet after each.
fn voice(notes: &[(f64, f64, f64)]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut phase = 0.0f64;
    for &(m, secs, vib) in notes {
        let n = (secs * RATE) as usize;
        for i in 0..n {
            let t = i as f64 / RATE;
            let cents = vib * (std::f64::consts::TAU * 5.5 * t).sin();
            let hz = hz_of(m + cents / 100.0);
            phase += std::f64::consts::TAU * hz / RATE;
            let env = ((i.min(n - i) as f64) / (0.01 * RATE)).min(1.0);
            let v: f64 = (1..=6).map(|h| (phase * f64::from(h)).sin() / f64::from(h)).sum();
            out.push((v * 0.3 * env) as f32);
        }
        out.extend(std::iter::repeat_n(0.0, (0.04 * RATE) as usize));
    }
    out
}

fn noop(_: f32) {}

fn track_of(x: &[f32]) -> Track {
    analyse(x, RATE, &mut noop)
}

/// The pitch of the middle of a note, in exact MIDI numbers, from sample `from` for `secs`.
fn pitch_at(x: &[f32], from: f64, secs: f64) -> f64 {
    let t = track_of(x);
    let a = (from * RATE) as usize;
    let hz = median_hz(&t, a + (secs * RATE * 0.25) as usize, a + (secs * RATE * 0.75) as usize).expect("voiced");
    69.0 + 12.0 * (hz / 440.0).log2()
}

fn plain() -> Params {
    Params { strength: 1.0, speed_ms: 0.0, keep_cents: 0.0, ..Params::default() }
}

#[test]
fn a_flat_and_sharp_melody_is_pulled_within_five_cents_of_c_major() {
    let notes = [(60.0, 35.0), (64.0, -30.0), (67.0, 38.0), (62.0, -35.0), (69.0, 33.0), (72.0, -40.0)];
    let melody: Vec<(f64, f64, f64)> = notes.iter().map(|(m, c)| (m + c / 100.0, 0.5, 0.0)).collect();
    let x = voice(&melody);
    let y = correct(std::slice::from_ref(&x), RATE, &plain(), &mut noop).remove(0);
    for (i, (m, c)) in notes.iter().enumerate() {
        let from = i as f64 * 0.54;
        let before = pitch_at(&x, from, 0.5);
        let after = pitch_at(&y, from, 0.5);
        assert!((before - m - c / 100.0).abs() < 0.03, "input measured {before}");
        assert!((after - m).abs() < 0.05, "note {i}: {after} for {m}");
    }
}

#[test]
fn a_pure_sine_ends_up_on_the_note_by_zero_crossings() {
    let hz = hz_of(69.35);
    let x: Vec<f32> = (0..(RATE * 1.0) as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / RATE).sin() as f32 * 0.5).collect();
    let y = correct(&[x], RATE, &plain(), &mut noop).remove(0);
    let (a, b) = ((RATE * 0.2) as usize, (RATE * 0.8) as usize);
    let mut crossings = Vec::new();
    for i in a..b {
        if y[i] < 0.0 && y[i + 1] >= 0.0 {
            crossings.push(i as f64 + f64::from(-y[i]) / f64::from(y[i + 1] - y[i]));
        }
    }
    let period = (crossings[crossings.len() - 1] - crossings[0]) / (crossings.len() - 1) as f64;
    let cents = 1200.0 * (440.0 / (RATE / period)).log2();
    assert!(cents.abs() < 5.0, "{cents} cents");
}

#[test]
fn strength_zero_is_the_same_sound() {
    let x = voice(&[(60.4, 0.4, 0.0), (64.3, 0.4, 0.0)]);
    let y = correct(std::slice::from_ref(&x), RATE, &Params { strength: 0.0, ..plain() }, &mut noop).remove(0);
    assert_eq!(x, y);
}

#[test]
fn half_strength_goes_half_way() {
    let x = voice(&[(60.4, 0.6, 0.0)]);
    let y = correct(&[x], RATE, &Params { strength: 0.5, ..plain() }, &mut noop).remove(0);
    let after = pitch_at(&y, 0.0, 0.6);
    assert!((after - 60.2).abs() < 0.05, "{after}");
}

#[test]
fn the_chromatic_scale_leaves_a_note_in_the_middle_of_its_pitch_alone() {
    let x = voice(&[(57.0, 0.5, 0.0), (66.0, 0.5, 0.0)]);
    let p = Params { scale: Scale::Chromatic, ..plain() };
    let y = correct(std::slice::from_ref(&x), RATE, &p, &mut noop).remove(0);
    for from in [0.0, 0.54] {
        let d = (pitch_at(&y, from, 0.5) - pitch_at(&x, from, 0.5)) * 100.0;
        assert!(d.abs() < 2.0, "{d} cents");
    }
}

#[test]
fn the_length_is_kept_to_the_sample_in_every_channel() {
    let x = voice(&[(60.4, 0.5, 0.0), (65.3, 0.3, 0.0)]);
    let right: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
    let y = correct(&[x.clone(), right.clone()], RATE, &plain(), &mut noop);
    assert_eq!((y.len(), y[0].len(), y[1].len()), (2, x.len(), x.len()));
    // The same correction on both: the right is the left at half level.
    let worst = y[0].iter().zip(&y[1]).map(|(l, r)| (l * 0.5 - r).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "{worst}");
    let short = correct(&[x[..100].to_vec()], RATE, &plain(), &mut noop);
    assert_eq!(short[0].len(), 100);
}

#[test]
fn a_noise_burst_passes_unchanged() {
    let mut seed = 12345u32;
    let noise: Vec<f32> = (0..(RATE * 0.5) as usize)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        })
        .collect();
    let y = correct(std::slice::from_ref(&noise), RATE, &plain(), &mut noop).remove(0);
    let err = noise.iter().zip(&y).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / noise.len() as f32;
    assert!(err.sqrt() < 0.01, "{}", err.sqrt());
}

fn spread(x: &[f32], from: f64, secs: f64) -> f64 {
    let t = track_of(x);
    let a = (from * RATE) as usize;
    let v: Vec<f64> = t.hz[a / t.hop..((from + secs) * RATE) as usize / t.hop].iter().flatten().map(|h| 1200.0 * (h / 440.0).log2()).collect();
    v.iter().fold(f64::MIN, |m, c| m.max(*c)) - v.iter().fold(f64::MAX, |m, c| m.min(*c))
}

#[test]
fn vibrato_narrower_than_the_setting_is_kept_and_a_wider_one_is_flattened() {
    // A4 with a 20 cent vibrato, 40 cents peak to peak.
    let x = voice(&[(69.0, 1.5, 20.0)]);
    let before = spread(&x, 0.3, 0.9);
    assert!(before > 30.0, "{before}");
    let kept = correct(std::slice::from_ref(&x), RATE, &Params { keep_cents: 30.0, ..plain() }, &mut noop).remove(0);
    let after = spread(&kept, 0.3, 0.9);
    assert!(after > before * 0.7 && after < before * 1.3, "kept {after} of {before}");
    let flat = correct(&[x], RATE, &Params { keep_cents: 0.0, ..plain() }, &mut noop).remove(0);
    let after = spread(&flat, 0.3, 0.9);
    assert!(after < before * 0.4, "flattened {after} of {before}");
}

#[test]
fn a_melody_in_c_major_is_guessed_as_c_major_or_its_relative_minor() {
    let notes = [60, 64, 67, 60, 62, 64, 65, 67, 64, 60, 67, 64, 60, 62, 60];
    let x = voice(&notes.iter().map(|m| (f64::from(*m) + 0.2, 0.25, 0.0)).collect::<Vec<_>>());
    let g = guess_key(&track_of(&x), 440.0).expect("a guess");
    assert!((g.key, g.minor) == (0, false) || (g.key, g.minor) == (9, true), "{g:?}");
    assert!(g.correlation > 0.6, "{g:?}");
    assert!(g.sure() > 0.0 && g.sure() <= 1.0);
    // Unvoiced sound gives no guess.
    assert!(guess_key(&track_of(&vec![0.0; 20_000]), 440.0).is_none());
}

#[test]
fn a_target_holds_against_flipping_on_a_pitch_between_two_notes() {
    let p = Params { scale: Scale::Chromatic, ..plain() };
    assert_eq!(p.target(60.5, Some(60)), 60);
    assert_eq!(p.target(60.55, Some(61)), 61);
    assert_eq!(p.target(60.9, Some(60)), 61);
    assert_eq!(p.target(60.51, None), 61);
    // In a scale with gaps the nearest note of the scale is taken.
    let major = Params::default();
    assert_eq!(major.target(60.9, None), 60);
    assert_eq!(major.target(61.1, None), 62);
}

#[test]
fn the_join_between_voiced_and_unvoiced_has_no_click() {
    let mut x = voice(&[(60.4, 0.4, 0.0)]);
    let join = x.len() - (0.04 * RATE) as usize;
    // Low breath noise after the note, then another note.
    let mut seed = 7u32;
    for v in x.iter_mut().skip(join) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *v = ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.02;
    }
    let second = voice(&[(64.35, 0.4, 0.0)]);
    let join2 = x.len();
    x.extend(second);
    let y = correct(std::slice::from_ref(&x), RATE, &plain(), &mut noop).remove(0);
    let steps = |s: &[f32], a: usize, b: usize| s[a..b].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for at in [join, join2] {
        let (a, b) = (at - 600, at + 600);
        assert!(steps(&y, a, b) <= steps(&x, a, b) * 1.5 + 1e-3, "at {at}: {} against {}", steps(&y, a, b), steps(&x, a, b));
    }
}

#[test]
fn a_correction_that_takes_time_glides_toward_the_note() {
    let x = voice(&[(60.4, 0.8, 0.0)]);
    let slow = correct(std::slice::from_ref(&x), RATE, &Params { speed_ms: 300.0, ..plain() }, &mut noop).remove(0);
    let t = track_of(&slow);
    let early = median_hz(&t, (0.05 * RATE) as usize, (0.15 * RATE) as usize).unwrap();
    let late = median_hz(&t, (0.6 * RATE) as usize, (0.75 * RATE) as usize).unwrap();
    let cents = |hz: f64| 1200.0 * (hz / hz_of(60.0)).log2();
    assert!(cents(early) > 10.0, "early {}", cents(early));
    assert!(cents(late).abs() < 8.0, "late {}", cents(late));
}

#[test]
fn a_minute_of_sound_takes_seconds() {
    let one = voice(&[(60.4, 0.5, 0.0), (64.3, 0.5, 0.0), (67.4, 0.5, 0.0), (62.3, 0.5, 0.0)]);
    let mut x = Vec::new();
    while x.len() < (RATE * 60.0) as usize {
        x.extend_from_slice(&one);
    }
    let start = std::time::Instant::now();
    let mut last = 0.0f32;
    let y = correct(std::slice::from_ref(&x), RATE, &plain(), &mut |p| last = last.max(p));
    let took = start.elapsed().as_secs_f64();
    assert_eq!(y[0].len(), x.len());
    assert!(last > 0.9, "progress reached {last}");
    eprintln!("a minute took {took:.2} s");
    assert!(took < if cfg!(debug_assertions) { 120.0 } else { 10.0 }, "{took} s");
}
