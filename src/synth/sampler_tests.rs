//! The samples against the synthesizer they're of: pitch, joins, and what's heard.

use super::*;
use crate::fm::sounds;
use crate::sample_restore::Fft;
use crate::tracker::doc::{KEY_OFF, Module, Step, Target};
use crate::tracker::play::Player;
use std::sync::Arc;

fn named(id: &str) -> Patch {
    let at = sounds::ALL.iter().position(|s| s.id == id).unwrap();
    sounds::patches()[at].clone()
}

fn made(patch: &Patch, how: &How) -> Made {
    make(patch, "Test", how, &AtomicBool::new(false)).unwrap()
}

/// A song that holds a key of a set of samples for `held` seconds, played by the tracker's player, both sides together.
fn in_a_song(made: &Made, key: u8, held: f64, seconds: f64) -> Vec<f32> {
    let amiga = made.how.shape == Shape::Amiga;
    let mut m = Module::new(if amiga { Target::Amiga(4) } else { Target::Pc(8) });
    if amiga { m.slots[0] = made.slot().unwrap() } else { m.instruments[0] = made.instrument(125).unwrap() }
    // A row is 0.12 of a second: as many patterns as it takes.
    let rows = (seconds / 0.12) as usize + 1;
    (m.length, m.patterns) = (rows / 64 + 1, (0..=rows / 64).map(|_| crate::tracker::doc::Pattern::new(64, m.channels())).collect());
    (0..m.length).for_each(|i| m.order[i] = i as u8);
    m.patterns[0].steps[0] = Step { note: made.how.note_of(key).unwrap(), sample: 1, ..Step::default() };
    if !amiga {
        let row = (held / 0.12).round() as usize;
        let channels = m.channels();
        if row < rows {
            m.patterns[row / 64].steps[row % 64 * channels].note = KEY_OFF;
        }
    }
    let mut player = Player::new(Arc::new(m.to_song().unwrap()), 48_000);
    player.set_enhancements(crate::tracker::enhance::Options { smooth: true, ..crate::tracker::enhance::Options::NONE });
    let mut out = vec![0.0; (seconds * 48_000.0) as usize * 2];
    player.render(&mut out);
    out.as_chunks::<2>().0.iter().map(|f| f[0] + f[1]).collect()
}

const SIZE: usize = 1 << 16;

fn spectrum(sound: &[f32]) -> Vec<f64> {
    let mut re: Vec<f64> = (0..SIZE).map(|i| f64::from(sound[i]) * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / SIZE as f64).cos())).collect();
    let mut im = vec![0.0; SIZE];
    Fft::new(SIZE).run(&mut re, &mut im, false);
    (0..SIZE / 2).map(|i| re[i] * re[i] + im[i] * im[i]).collect()
}

/// A sound's pitch near one, in hertz: the middle of the power around its strongest there, so detuned copies are weighed
/// together, over several stretches, so that it doesn't matter where in their beating each began.
fn pitch(sound: &[f32], near: f64) -> f64 {
    let stretch = |sound: &[f32]| {
        let power = spectrum(sound);
        let bin = |hz: f64| (hz / 48_000.0 * SIZE as f64) as usize;
        let around = (bin(near * 0.975)).min(bin(near) - 4)..=(bin(near * 1.025)).max(bin(near) + 4);
        let (mut sum, mut at) = (0.0, 0.0);
        for i in around {
            sum += power[i];
            at += power[i] * i as f64;
        }
        (sum, at)
    };
    let step = (sound.len() - SIZE) / 6;
    let (sum, at) = (0..=6).map(|i| stretch(&sound[i * step..])).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    at / sum * 48_000.0 / SIZE as f64
}

/// The strongest partial of a sound.
fn strongest(sound: &[f32]) -> f64 {
    let power = spectrum(sound);
    let top = (20..SIZE / 2).max_by(|a, b| power[*a].total_cmp(&power[*b])).unwrap();
    top as f64 * 48_000.0 / SIZE as f64
}

/// How far apart two sounds are in each third of an octave they have anything in, on average, in dB, up to a pitch.
fn apart(a: &[f32], b: &[f32], under: f64) -> f64 {
    let bands = |sound: &[f32]| {
        let power = spectrum(sound);
        let all: f64 = power.iter().sum();
        let mut bands = Vec::new();
        let mut low = 50.0;
        while low < under {
            let high = low * 2f64.powf(1.0 / 3.0);
            let (from, to) = ((low / 48_000.0 * SIZE as f64) as usize, (high / 48_000.0 * SIZE as f64) as usize);
            bands.push(10.0 * (power[from..to].iter().sum::<f64>() / all + 1e-4).log10());
            low = high;
        }
        bands
    };
    let (a, b) = (bands(a), bands(b));
    a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f64>() / a.len() as f64
}

/// How far the loudness goes up and down, in dB, over the twentieths of a second.
fn unsteady(sound: &[f32]) -> f64 {
    let loud: Vec<f64> = sound.as_chunks::<2400>().0.iter().map(|c| 10.0 * (c.iter().map(|s| f64::from(s * s)).sum::<f64>() / 2400.0 + 1e-12).log10()).collect();
    let mean = loud.iter().sum::<f64>() / loud.len() as f64;
    (loud.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / loud.len() as f64).sqrt()
}

/// The sharpest bend at a loop's join against the sharpest anywhere else in the loop: a click would stand out.
fn click(sample: &Sample) -> Option<f64> {
    let End::Looped { start, length, .. } = sample.end else { return None };
    let round = |i: usize| f64::from(sample.data[start + i % length]);
    let bend = |i: usize| (round(i) - 2.0 * round(i + 1) + round(i + 2)).abs();
    let join = (length - 3..length + 2).map(bend).fold(0.0, f64::max);
    Some(join / (0..length - 4).map(bend).fold(1.0, f64::max))
}

#[test]
fn a_resampled_wave_is_the_same_wave() {
    let wave = |hertz: f64, rate: f64, n: usize| -> Vec<f32> { (0..n).map(|i| (std::f64::consts::TAU * hertz * i as f64 / rate).sin() as f32).collect() };
    for (from, to) in [(48_000.0, 44_100.0), (48_000.0, 16_574.3), (48_000.0, 48_000.0)] {
        let made = looper::resample(&wave(1000.0, from, 48_000), from / to, to as usize / 2);
        let worst = made.iter().zip(wave(1000.0, to, to as usize / 2)).skip(200).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 2e-3, "to {to}: {worst}");
    }
    // And what the new rate can't hold isn't folded back into it.
    let gone = looper::resample(&wave(10_000.0, 48_000.0, 48_000), 48_000.0 / 16_574.3, 8000);
    assert!(gone.iter().skip(200).all(|s| s.abs() < 1e-3));
}

#[test]
fn every_sound_of_ours_loops_without_a_click_in_tune_and_like_itself() {
    let mut looped = 0;
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        for shape in [Shape::Pc, Shape::Amiga] {
            let how = How { low: if shape == Shape::Pc { 48 } else { 72 }, high: 72, ..How::usual(shape) };
            let made = made(patch, &how);
            assert!(made.bytes() <= how.at_most() && (shape == Shape::Pc || made.bytes() <= AMIGA_MOST), "{}", sound.id);
            for sample in &made.samples {
                let End::Looped { cost, .. } = sample.end else { continue };
                // Its filter moves for longer than a sample lasts, so there's nothing to loop: that's said when it's made.
                if sound.id == "slow-sweep" {
                    continue;
                }
                looped += 1;
                let about = format!("{} {shape:?} {} {:?}", sound.id, sample.key, sample.end);
                // Oscillators that beat against each other never quite come round, and what's made says so.
                let most = if patch.synth() == crate::fm::patch::Synth::Analogue { looper::FAIR } else { looper::GOOD };
                assert!(cost < most, "{about}");
                assert!(click(sample).unwrap() < 1.5, "{about}: {:?}", click(sample));
                let itself = played(&how.sound(patch), sample.key, how.velocity, 8 * 48_000, 0);
                let song = in_a_song(&made, sample.key, 100.0, 8.0);
                let (a, b) = (&song[3 * 48_000..], &itself[3 * 48_000..]);
                let near = strongest(b);
                let cents = 1200.0 * (pitch(a, near) / pitch(b, near)).log2();
                // Where they beat, the pitch is measured from whichever is loudest at that moment.
                assert!(cents.abs() < if cost < looper::GOOD { 2.0 } else { 4.0 }, "{about}: {cents} cents");
                assert!(apart(a, b, sample.rate * 0.45) < 2.0, "{about}: {} dB", apart(a, b, sample.rate * 0.45));
                assert!(unsteady(a) < unsteady(b) + 1.5, "{about}: {} {}", unsteady(a), unsteady(b));
            }
        }
    }
    assert!(looped >= 24, "{looped}");
}

#[test]
fn what_never_comes_round_is_said_to_have_no_good_loop() {
    // Noise, which is never like itself.
    let mut seed = 7u32;
    let noise: Vec<f32> = (0..96_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 32768.0 - 1.0
        })
        .collect();
    assert!(looper::find(&noise, RATE, 100.0, 0, 2000).is_none_or(|f| f.cost > looper::FAIR));
    let made = Made { how: How::usual(Shape::Amiga), name: "Wind".into(), samples: vec![Sample { key: 72, data: vec![0; 100], rate: 16_574.0, cents: 0.0, end: End::Looped { start: 0, length: 90, cost: 0.4 } }], release: Vec::new() };
    let words = made.words();
    assert!(words.len() == 1 && words[0].1 && words[0].0.contains("No good loop"), "{words:?}");
}

#[test]
fn leaving_the_doubling_out_makes_for_a_better_loop() {
    let patch = named("strings");
    let cost = |no: bool| {
        let how = How { low: 60, high: 60, seconds: 2.0, no_copies: no, no_effects: no, ..How::usual(Shape::Pc) };
        match made(&patch, &how).samples[0].end {
            End::Looped { cost, .. } => cost,
            _ => 1.0,
        }
    };
    let (with, without) = (cost(false), cost(true));
    assert!(without < with, "{without} {with}");
}

#[test]
fn a_sound_that_dies_away_isnt_looped_and_ends_at_nothing() {
    for (id, seconds, end) in [("marimba", 8.0, End::Dies), ("bell", 1.0, End::Cut)] {
        let made = made(&named(id), &How { low: 60, high: 60, seconds, ..How::usual(Shape::Pc) });
        let sample = &made.samples[0];
        assert_eq!(sample.end, end, "{id}");
        assert!(sample.data[sample.data.len() - 20..].iter().all(|s| s.abs() < 60), "{id}");
        assert!(made.instrument(125).unwrap().samples[0].loop_len == 0 && made.slot().unwrap().loop_len == 2);
    }
}

#[test]
fn letting_go_in_a_pc_song_dies_away_as_the_synthesizer_does() {
    for id in ["strings", "organ", "pad"] {
        let patch = named(id);
        let how = How { low: 60, high: 60, ..How::usual(Shape::Pc) };
        let made = made(&patch, &how);
        let (held, after) = ((2.04 * RATE) as usize, (2.0 * RATE) as usize);
        let itself = played(&patch, 60, how.velocity, held, after);
        let song = in_a_song(&made, 60, 2.04, 4.04);
        let level = |s: &[f32], at: f64| {
            let at = held + (at * RATE) as usize;
            let before = s[held - 24_000..held].iter().map(|v| v * v).sum::<f32>() / 24_000.0;
            10.0 * (s[at..at + 4800].iter().map(|v| v * v).sum::<f32>() / 4800.0 / before + 1e-6).log10()
        };
        for at in [0.0, 0.1, 0.2, 0.4, 0.8, 1.5] {
            let (a, b) = (level(&song, at), level(&itself, at));
            // To within what its copies' beating makes of a twentieth of a second, and no nearer than is heard under -30 dB.
            assert!((a - b).abs() < 6.0 || a < -30.0 && b < -24.0, "{id} {at}: {a} {b}");
        }
        assert!(level(&song, 1.85) < -30.0 || id == "pad", "{id} is over");
    }
}

#[test]
fn a_keymap_gives_each_key_the_sample_nearest_it() {
    let how = How { low: 48, high: 72, apart: 12, seconds: 0.4, middle: 60, ..How::usual(Shape::Pc) };
    let made = made(&named("marimba"), &how);
    let instr = made.instrument(125).unwrap();
    assert_eq!(instr.samples.len(), 3);
    let of = |key: u8| instr.sample_for(how.note_of(key).unwrap());
    assert_eq!([30, 48, 53, 55, 60, 65, 67, 90].map(of), [0, 0, 0, 1, 1, 1, 2, 2]);
    // Every key's as high as it should be, whichever sample it has.
    for key in [50, 58, 70, 76] {
        let (song, itself) = (in_a_song(&made, key, 100.0, 2.0), played(&named("marimba"), key, 100, 96_000, 0));
        let hertz = hertz(key);
        let cents = 1200.0 * (pitch(&song, hertz) / pitch(&itself, hertz)).log2();
        assert!(cents.abs() < 2.0, "{key}: {cents}");
    }
    // The files' notes and rates come to the same.
    assert!(made.files().iter().zip([48.0, 60.0, 72.0]).all(|(f, key)| f.note == Some(key) && f.name.starts_with("Test C")));
}

#[test]
fn it_stops_when_its_told_to() {
    assert!(make(&named("pad"), "x", &How::usual(Shape::Pc), &AtomicBool::new(true)).is_none());
}

#[test]
#[ignore = "prints a table to be read"]
fn table() {
    println!("{:14} {:6} {:>4} {:>7} {:>7} {:>6} {:>6} {:>6} {:>6} {:>7}", "sound", "shape", "key", "KB", "cents", "cost", "loop s", "click", "dB", "steady");
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        for shape in [Shape::Pc, Shape::Amiga] {
            let how = How::usual(shape);
            let began = std::time::Instant::now();
            let made = made(patch, &how);
            let took = began.elapsed().as_secs_f32();
            for sample in &made.samples {
                let key = sample.key;
                let itself = played(patch, key, how.velocity, 8 * 48_000, 0);
                let song = in_a_song(&made, key, 100.0, 8.0);
                let late = 3 * 48_000;
                let (cents, db, steady) = if matches!(sample.end, End::Looped { .. }) {
                    let near = strongest(&itself[late..]);
                    (1200.0 * (pitch(&song[late..], near) / pitch(&itself[late..], near)).log2(), apart(&song[late..], &itself[late..], sample.rate * 0.45), (unsteady(&song[late..]), unsteady(&itself[late..])))
                } else {
                    let near = strongest(&itself);
                    (1200.0 * (pitch(&song, near) / pitch(&itself, near)).log2(), apart(&song, &itself, sample.rate * 0.45), (0.0, 0.0))
                };
                let (cost, length) = if let End::Looped { cost, length, .. } = sample.end { (cost, length as f64 / sample.rate) } else { (-1.0, 0.0) };
                println!("{:14} {shape:?} {key:>4} {:>7.1} {cents:>7.2} {cost:>6.3} {length:>6.3} {:>6.2} {db:>6.1} {:>4.1}/{:.1} {:?}", sound.id, (sample.data.len() * how.width()) as f32 / 1024.0, click(sample).unwrap_or(0.0), steady.0, steady.1, if cost < 0.0 { Some(sample.end) } else { None });
            }
            println!("   {} KB in {took:.1} s, release {} fiftieths, {:?}", made.bytes() / 1024, made.release.len(), envelope(&made.release, 125));
        }
    }
}
