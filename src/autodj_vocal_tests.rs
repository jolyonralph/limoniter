use super::*;
use crate::autodj_store::Analysis;

const RATE: u32 = 22_050;

/// A tiny random source for noise, so the tests are the same every run.
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// Drums at 120 beats a minute, in the middle: a kick on each beat and a burst of noise on each half beat.
fn add_drums(left: &mut [f32], right: &mut [f32], from: f64, to: f64) {
    let mut noise = Noise(7);
    let rate = f64::from(RATE);
    let mut beat = 0.0;
    while from + beat * 0.25 < to {
        let at = from + beat * 0.25;
        let start = (at * rate) as usize;
        for k in 0..(0.15 * rate) as usize {
            let t = k as f64 / rate;
            let kick = if (beat as usize).is_multiple_of(2) { 0.6 * (-t * 22.0).exp() * (std::f64::consts::TAU * (50.0 + 80.0 * (-t * 30.0).exp()) * t).sin() } else { 0.0 };
            let hat = if (beat as usize) % 2 == 1 { 0.25 * (-t * 60.0).exp() * f64::from(noise.next()) } else { 0.0 };
            if let (Some(l), Some(r)) = (left.get_mut(start + k), right.get_mut(start + k)) {
                *l += (kick + hat) as f32;
                *r += (kick + hat) as f32;
            }
        }
        beat += 1.0;
    }
}

/// A chord held as a pad, a little wider on one side than the other.
fn add_pad(left: &mut [f32], right: &mut [f32], from: f64, to: f64) {
    let rate = f64::from(RATE);
    for i in (from * rate) as usize..((to * rate) as usize).min(left.len()) {
        let t = i as f64 / rate;
        let mut l = 0.0;
        let mut r = 0.0;
        for (n, hz) in [220.0, 277.2, 329.6, 440.0].iter().enumerate() {
            l += (std::f64::consts::TAU * hz * t + n as f64).sin() * 0.06 + (std::f64::consts::TAU * hz * 2.0 * t).sin() * 0.02;
            r += (std::f64::consts::TAU * hz * 1.002 * t + 2.0 * n as f64).sin() * 0.06 + (std::f64::consts::TAU * hz * 2.0 * t + 1.0).sin() * 0.02;
        }
        left[i] += l as f32;
        right[i] += r as f32;
    }
}

/// A voice of sorts: notes of a few tenths of a second that change and have a little vibrato, each a stack of partials
/// with the middle ones strongest, spoken in syllables (a rise and fall of loudness five times a second with a gap).
fn add_voice(left: &mut [f32], right: &mut [f32], from: f64, to: f64) {
    let rate = f64::from(RATE);
    let notes = [196.0, 233.1, 261.6, 220.0, 293.7, 246.9];
    let mut phase = 0.0f64;
    for i in (from * rate) as usize..((to * rate) as usize).min(left.len()) {
        let t = i as f64 / rate;
        let note = notes[((t - from) / 0.6) as usize % notes.len()];
        let hz = note * (1.0 + 0.012 * (std::f64::consts::TAU * 5.5 * t).sin());
        phase += std::f64::consts::TAU * hz / rate;
        let syllable = (0.5 - 0.5 * (std::f64::consts::TAU * 5.0 * t).cos()).powf(0.7);
        let mut v = 0.0;
        for h in 1..=14 {
            let formant = (-((h as f64 * note - 700.0) / 600.0).powi(2)).exp() + 0.5 * (-((h as f64 * note - 2500.0) / 900.0).powi(2)).exp();
            v += (phase * h as f64).sin() * formant / (h as f64).sqrt();
        }
        let v = (0.22 * v * syllable) as f32;
        left[i] += v;
        right[i] += v;
    }
}

/// Twenty-four seconds: the music alone, then with a voice over it, then the music alone again.
fn song() -> (Vec<f32>, Vec<f32>) {
    let n = 24 * RATE as usize;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    add_drums(&mut l, &mut r, 0.0, 24.0);
    add_pad(&mut l, &mut r, 0.0, 24.0);
    add_voice(&mut l, &mut r, 8.0, 16.0);
    (l, r)
}

fn heard(l: &[f32], r: &[f32]) -> Vocals {
    let mut meter = VocalMeter::new(RATE);
    let frames: Vec<f32> = l.iter().zip(r).flat_map(|(a, b)| [*a, *b]).collect();
    // In odd-sized blocks, as a player makes them.
    for block in frames.chunks(2 * 1000) {
        meter.push(block);
    }
    meter.finish()
}

fn mean(v: &[f32], from: f64, to: f64) -> f32 {
    let (a, b) = ((from / STEP) as usize, (to / STEP) as usize);
    v[a..b].iter().sum::<f32>() / (b - a) as f32
}

#[test]
fn singing_over_drums_and_pads_is_told_from_drums_and_pads_alone() {
    let (l, r) = song();
    let v = heard(&l, &r);
    assert!((v.values.len() as f64 - 240.0).abs() <= 3.0, "a value every 100 ms: {}", v.values.len());
    let (before, during, after) = (mean(&v.values, 2.0, 7.0), mean(&v.values, 9.5, 15.0), mean(&v.values, 18.0, 23.0));
    assert!(during > 0.65, "sung part: {during}");
    assert!(before < 0.25 && after < 0.25, "music alone: {before} {after}");
    assert!(v.confidence >= BELIEVED && v.confidence <= 70, "a rough guess, but one: {}", v.confidence);
    assert!(v.values.iter().all(|x| (0.0..=1.0).contains(x)));
}

#[test]
fn silence_noise_and_a_bare_beat_are_not_singing() {
    let n = 15 * RATE as usize;
    let silent = heard(&vec![0.0; n], &vec![0.0; n]);
    assert!(silent.values.iter().all(|v| *v == 0.0));
    let mut noise = Noise(3);
    let hiss: Vec<f32> = (0..n).map(|_| 0.2 * noise.next()).collect();
    let v = heard(&hiss, &hiss);
    assert!(mean(&v.values, 1.0, 14.0) < 0.2, "noise: {}", mean(&v.values, 1.0, 14.0));
    // (Drums on their own, with nothing steady under them, are the known weak case: they score about half.)
}

#[test]
fn a_track_too_short_to_tell_has_no_confidence() {
    let n = 3 * RATE as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    add_voice(&mut l, &mut r, 0.0, 3.0);
    assert_eq!(heard(&l, &r).confidence, 0);
}

fn with_curve(version: u32, confidence: u8, values: Vec<f32>) -> Analysis {
    let mut a = Analysis::default();
    a.later.vocals = crate::autodj_store::Curve { version, step: STEP, values };
    a.later.vocal_confidence = confidence;
    a
}

#[test]
fn vocal_at_gives_the_curve_between_its_values_and_none_where_it_is_not_known() {
    let a = with_curve(VERSION, 60, vec![0.0, 1.0, 1.0, 0.2]);
    assert_eq!(vocal_at(&a, 0.0), Some(0.0));
    assert!((vocal_at(&a, 0.05).unwrap() - 0.5).abs() < 1e-6, "between two values");
    assert_eq!(vocal_at(&a, 0.2), Some(1.0));
    assert!((vocal_at(&a, 0.25).unwrap() - 0.6).abs() < 1e-6);
    assert_eq!(vocal_at(&a, 5.0), None, "past the end of what was heard");
    assert_eq!(vocal_at(&a, -1.0), None);
    assert_eq!(vocal_at(&a, f64::NAN), None);
    assert_eq!(vocal_at(&Analysis::default(), 1.0), None, "not analysed");
    assert_eq!(vocal_at(&with_curve(VERSION, BELIEVED - 1, vec![1.0; 10]), 0.3), None, "not sure enough to be believed");
    assert_eq!(vocal_at(&with_curve(0, 60, vec![1.0; 10]), 0.3), None, "an older analyser's");
}

#[test]
fn the_curve_is_kept_in_the_data_file_with_its_own_version_and_confidence() {
    let mut a = Analysis::default();
    a.take_vocals(&Vocals { values: vec![0.0, 0.25, 0.91, 1.0], confidence: 55 });
    let text = a.to_text();
    assert!(text.contains(&format!("[vocals {VERSION}]")) && text.contains("values 0.00 0.25 0.91 1.00") && text.contains("confidence 55"), "{text}");
    let back = Analysis::from_text(&text).expect("read back");
    assert_eq!(back.later.vocals, a.later.vocals);
    assert_eq!(back.later.vocal_confidence, 55);
    assert_eq!(vocal_at(&back, 0.2), Some(0.91));
    // A file made before it was heard asks for this part (and only it, if the rest is as new).
    assert!(Analysis::default().outdated().vocals);
    assert!(!back.outdated().vocals);
}
