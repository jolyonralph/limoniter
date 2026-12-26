use super::envelope::Envelope;
use super::patch::*;
use super::voice::Voice;
use super::*;
use crate::engine::instrument::Part;
use crate::engine::remote::{Remote, engine};
use crate::engine::player::Engine;
use crate::engine::song::{ControlData, NoteData, SongData};
use crate::engine::tests::memory_asked;
use std::f64::consts::TAU;

mod ladder;
mod measure;
mod played;

const RATE: u32 = 48_000;

fn with(mut patch: Patch, settings: &[(usize, f32)]) -> Patch {
    settings.iter().for_each(|(s, v)| patch.set(*s, *v));
    patch
}

fn plain(settings: &[(usize, f32)]) -> Patch {
    with(Patch::default(), settings)
}

fn fm(patch: &Patch) -> Fm {
    Fm::new(Arc::new([patch.clone()]), Quality::Live)
}

/// One note by itself with nothing else in the way, let go after so many samples.
fn note(fm: &mut Fm, (key, velocity): (u8, u8), held: usize, after: usize) -> (Vec<f32>, Vec<f32>) {
    fm.start(0, key, velocity);
    let mut out = (vec![0f32; held + after], vec![0f32; held + after]);
    if fm.render(0, &mut out.0[..held], &mut out.1[..held]) && after > 0 {
        fm.release(0);
        fm.render(0, &mut out.0[held..], &mut out.1[held..]);
    }
    out
}

fn left(patch: &Patch, key: u8, samples: usize) -> Vec<f32> {
    note(&mut fm(patch), (key, 127), samples, 0).0
}

fn peak(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |most, s| most.max(s.abs()))
}

fn rms(sound: &[f32]) -> f64 {
    (sound.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / sound.len().max(1) as f64).sqrt()
}

/// How strong each frequency is (a sine's own height), for a stretch whose length is a power of two. The window lets
/// nothing over 150 dB down past six places to either side.
fn spectrum(sound: &[f32]) -> Vec<f64> {
    let n = sound.len();
    let bits = n.trailing_zeros();
    let bessel = |x: f64| (1..60).fold((1.0, 1.0), |(sum, term): (f64, f64), k| (sum + term * (x / 2.0 / f64::from(k)).powi(2), term * (x / 2.0 / f64::from(k)).powi(2))).0;
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    let mut all = 0.0;
    for (i, s) in sound.iter().enumerate() {
        let x = (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
        let w = bessel(18.0 * (1.0 - x * x).sqrt());
        all += w;
        re[i.reverse_bits() >> (usize::BITS - bits)] = f64::from(*s) * w;
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (s, c) = (-std::f64::consts::PI * k as f64 / half as f64).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (r, i) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - r, im[a] - i);
                (re[a], im[a]) = (re[a] + r, im[a] + i);
            }
        }
        half *= 2;
    }
    (0..n / 2).map(|i| re[i].hypot(im[i]) * 2.0 / all).collect()
}

/// The height of a sine near a frequency.
fn height(spectrum: &[f64], hertz: f64) -> f64 {
    let at = hertz / f64::from(RATE) * 2.0 * spectrum.len() as f64;
    // Its energy rather than its top, which may be between two places.
    let near = |from: f64| -> f64 { (-7..=7).map(|d| spectrum.get((from.round() as isize + d) as usize).map_or(0.0, |s| s * s)).sum::<f64>().sqrt() };
    // The same window on a sine of 1, whose energy is the same wherever it falls.
    static ONE: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let one = ONE.get_or_init(|| {
        let sine: Vec<f32> = (0..4096).map(|i| (f64::from(i) * TAU / 16.0).sin() as f32).collect();
        super::tests::spectrum(&sine)[256 - 7..=256 + 7].iter().map(|s| s * s).sum::<f64>().sqrt()
    });
    near(at) / one
}

/// Of what can be heard, how much isn't at a multiple of `hertz`, in decibels.
fn astray(sound: &[f32], hertz: f64) -> f64 {
    let s = spectrum(sound);
    let width = f64::from(RATE) / sound.len() as f64;
    let (mut all, mut off) = (0.0, 0.0);
    for (i, s) in s.iter().enumerate().take((20_000.0 / width) as usize).skip((15.0 / width) as usize + 8) {
        let at = i as f64 * width;
        all += s * s;
        if (at - (at / hertz).round() * hertz).abs() > 8.0 * width {
            off += s * s;
        }
    }
    10.0 * (off / all).max(1e-30).log10()
}

/// The middle of what's heard, in hertz: how bright it is.
fn centre(sound: &[f32]) -> f64 {
    let s = spectrum(sound);
    let (sum, all) = s.iter().enumerate().skip(8).fold((0.0, 0.0), |(sum, all), (i, s)| (sum + i as f64 * s, all + s));
    sum / all * f64::from(RATE) / sound.len() as f64
}

/// How fast a steady sine goes round, from how far it's got between two places.
fn frequency(sound: &[f32], about: f64) -> f64 {
    let n = sound.len() / 2;
    let turn = |from: usize| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in sound[from..from + n].iter().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
            let (s1, c1) = (TAU * about * (from + i) as f64 / f64::from(RATE)).sin_cos();
            re += f64::from(*s) * w * c1;
            im -= f64::from(*s) * w * s1;
        }
        im.atan2(re) / TAU
    };
    let gone = turn(n) - turn(0);
    about + (gone - gone.round()) * f64::from(RATE) / n as f64
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

fn hertz(key: u8) -> f64 {
    440.0 * ((f64::from(key) - 69.0) / 12.0).exp2()
}

#[test]
fn every_key_is_in_tune() {
    for key in (12..=120).step_by(9) {
        let found = frequency(&left(&Patch::default(), key, 96_000), hertz(key));
        assert!(cents(found, hertz(key)).abs() < 0.01, "key {key}: {found}");
    }
    let of = |settings: &[(usize, f32)], key: u8, about: f64| cents(frequency(&left(&plain(settings), key, 96_000), about), about).abs();
    assert!(of(&[(op(0, RATIO), 3.5)], 60, hertz(60) * 3.5) < 0.01);
    assert!(of(&[(op(0, FINE), 50.0)], 60, hertz(60) * (50f64 / 1200.0).exp2()) < 0.01);
    assert!(of(&[(TUNE, -12.5)], 60, hertz(60) * (-12.5f64 / 12.0).exp2()) < 0.01);
    for key in [30, 90] {
        assert!(of(&[(op(0, FIXED), 1.0), (op(0, HERTZ), 1234.5)], key, 1234.5) < 0.01);
    }
    // The tables' waves too.
    assert!(of(&[(op(0, WAVE), Wave::Saw as usize as f32)], 69, 440.0) < 0.01);
    // Two minutes in, it hasn't crept.
    let mut f = fm(&Patch::default());
    f.start(0, 69, 127);
    let mut out = [vec![0f32; 96_000], vec![0f32; 96_000]];
    let [l, r] = &mut out;
    for _ in 0..60 {
        l.fill(0.0);
        r.fill(0.0);
        f.render(0, l, r);
    }
    assert!(cents(frequency(l, 440.0), 440.0).abs() < 0.01);
}

#[test]
fn levels_are_as_set() {
    let loud = |settings: &[(usize, f32)], velocity| f64::from(peak(&note(&mut fm(&plain(settings)), (69, velocity), 9600, 0).0[4800..]));
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 0.003, "{a} and {b}");
    // The sound's level is 0.5, and every note is at half to leave room.
    near(loud(&[], 127), 0.25);
    near(loud(&[(VOLUME, 1.0)], 127), 0.5);
    near(loud(&[(op(0, LEVEL), 0.3)], 127), 0.075);
    near(loud(&[(op(0, HEARD), 0.3)], 127), 0.075);
    near(loud(&[], 64), 0.25);
    near(loud(&[(op(0, TOUCH), 1.0)], 64), 0.25 * (64f64 / 127.0).powi(2));
    near(loud(&[(op(0, TOUCH), 0.5)], 64), 0.25 * 64.0 / 127.0);
    // Nine keys over the point at 6 dB an octave.
    near(loud(&[(op(0, KEY_ABOVE), -6.0)], 127), 0.25 * 10f64.powf(-4.5 / 20.0));
    near(loud(&[(op(0, KEY_BELOW), -6.0)], 127), 0.25);
    near(loud(&[(op(0, KEY_POINT), 81.0), (op(0, KEY_BELOW), -6.0)], 127), 0.25 * 10f64.powf(-6.0 / 20.0));
    // Copies of a note are as loud in all as one, give or take how they meet.
    let many = rms(&left(&plain(&[(UNISON, 8.0), (SPREAD, 0.0), (DETUNE, 20.0)]), 69, 96_000));
    assert!((many / rms(&left(&Patch::default(), 69, 96_000)) - 1.0).abs() < 0.25, "{many}");
    // To one side, there's as much power, and nothing in the other.
    let (l, r) = note(&mut fm(&plain(&[(op(0, PAN), -1.0)])), (69, 127), 9600, 0);
    near(f64::from(peak(&l[4800..])), 0.25 * 2f64.sqrt());
    assert!(peak(&r) < 1e-6);
}

/// Bessel's functions of the first kind: how strong the mathematics of FM has each sideband.
fn bessel(order: i32, x: f64) -> f64 {
    let n = 2000;
    (0..n).map(|i| (f64::from(i) + 0.5) / f64::from(n) * std::f64::consts::PI).map(|t| (f64::from(order) * t - x * t.sin()).cos()).sum::<f64>() / f64::from(n)
}

#[test]
fn sidebands_are_as_strong_as_the_mathematics_says() {
    // So far apart that none falls on another: 2,000 pushed by 310, all the way.
    for push in [0.5f32, 2.0, 5.0, 12.0] {
        let patch = plain(&[(op(0, FIXED), 1.0), (op(0, HERTZ), 6000.0), (op(1, FIXED), 1.0), (op(1, HERTZ), 310.0), (joins(1, 0), push)]);
        let s = spectrum(&left(&patch, 60, 4800 + 65_536)[4800..]);
        for n in -10..=10 {
            let found = height(&s, 6000.0 + 310.0 * f64::from(n)) / 0.25;
            let want = bessel(n, push.into()).abs();
            assert!((found - want).abs() < 3e-4, "pushed {push}, sideband {n}: {found} and not {want}");
        }
    }
}

/// Chance that's the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }
    /// From 0 to 1.
    fn part(&mut self) -> f32 {
        self.roll(1 << 20) as f32 / (1 << 20) as f32
    }
    fn within(&mut self, place: usize) -> f32 {
        let s = &SETTINGS[place];
        // As often as not at an end, or as usual.
        match self.roll(6) {
            0 => s.low,
            1 => s.high,
            2 => s.usual,
            _ => s.low + (s.high - s.low) * self.part(),
        }
    }
    fn patch(&mut self) -> Patch {
        let mut p = Patch::default();
        (0..COUNT).for_each(|i| p.set(i, self.within(i)));
        // Routes that go somewhere.
        (0..ROUTES).for_each(|r| p.set(route(r, TO), self.roll(COUNT as u64) as f32));
        p
    }
}

/// Six sines joined by a matrix, straight from the formula in 64 bits, a sample at a time, as `Quality::Once` has it.
fn by_the_formula(matrix: &[f32; OPS * OPS], ratios: &[f64; OPS], key: u8, samples: usize) -> Vec<f64> {
    let mask = (0..OPS * OPS).filter(|i| matrix[*i] != 0.0).fold(1 << (OPS * OPS), |m, i| m | 1u64 << i);
    let order = order::Order::new(mask, matrix);
    let (mut now, mut held) = ([0f64; OPS], [0f64; OPS]);
    let (mut before, mut steady) = (0.0, 0.0);
    (0..samples)
        .map(|n| {
            // The first tick is the way up from nothing.
            let level = (n as f64 / TICK as f64).min(1.0);
            let previous = held;
            for j in order.ops.map(usize::from) {
                let pushed: f64 = (0..OPS).map(|i| f64::from(matrix[i * OPS + j]) * if order.place[i] >= order.place[j] { previous[i] } else { now[i] }).sum();
                now[j] = (TAU * (hertz(key) * ratios[j] / f64::from(RATE) * n as f64).fract() + pushed).sin() * level;
                held[j] = now[j];
            }
            // The steady part's taken away, then the sound's level and the room left.
            steady = now[0] - before + (1.0 - TAU * 4.0 / f64::from(RATE)) * steady;
            before = now[0];
            steady * 0.25
        })
        .collect()
}

#[test]
fn the_matrix_is_the_plain_formula() {
    let mut dice = Dice(99);
    let mut worst = f64::NEG_INFINITY;
    for round in 0..60 {
        let mut matrix = [0f32; OPS * OPS];
        for (i, m) in matrix.iter_mut().enumerate() {
            let (from, to) = (i / OPS, i % OPS);
            // First chains of any shape, then rings too, pushing gently enough (in all) not to be chaos, where the
            // last digit soon decides everything.
            if round < 40 && from > to && dice.roll(2) == 0 {
                *m = (dice.part() - 0.5) * 8.0;
            } else if round >= 40 && dice.roll(2) == 0 {
                *m = (dice.part() - 0.5) * 0.4;
            }
        }
        let ratios: [f64; OPS] = std::array::from_fn(|_| (1 + dice.roll(12)) as f64 * 0.5);
        let mut patch = Patch::default();
        (0..OPS * OPS).for_each(|i| patch.set(joins(0, 0) + i, matrix[i]));
        (0..OPS).for_each(|i| patch.set(op(i, RATIO), ratios[i] as f32));
        let key = 30 + dice.roll(40) as u8;
        let mut played = Fm::new(Arc::new([patch]), Quality::Once);
        let played = note(&mut played, (key, 127), 24_000, 0).0;
        let wanted = by_the_formula(&matrix, &ratios, key, 24_000);
        let off = (played.iter().zip(&wanted).map(|(a, b)| (f64::from(*a) - b).powi(2)).sum::<f64>() / 24_000.0).sqrt() / 0.25;
        worst = worst.max(20.0 * off.log10());
        assert!(off < 1e-4, "round {round}: {off}");
    }
    println!("the furthest from the formula is {worst:.1} dB");
}

#[test]
fn an_operator_pushing_itself_as_hard_as_it_can_stays_steady() {
    for key in [33, 57, 69, 81, 93] {
        for push in [0.7f32, 1.5, 3.0, 6.0, DEEPEST, -DEEPEST] {
            let sound = left(&plain(&[(joins(0, 0), push)]), key, 9600 + 65_536);
            let off = astray(&sound[9600..], hertz(key));
            println!("key {key} pushed {push}: {off:.1} dB");
            assert!(off < -80.0, "key {key} pushed {push}: {off:.1} dB isn't in its harmonics");
            assert!(rms(&sound[9600..]) > 0.005, "key {key} pushed {push}: {}", rms(&sound[9600..]));
        }
    }
}

/// An envelope's height at each thousandth of a second, let go at one of them.
fn heights(patch: &Patch, count: usize, let_go: usize) -> Vec<f32> {
    let s = &patch.values()[op_envelope(0, 0)..op_envelope(0, 0) + LEVEL_4 + 1];
    let mut e = Envelope::new(s, true);
    (0..count).map(|i| e.tick(s, 0.001, i >= let_go, true)).collect()
}

#[test]
fn envelopes_take_the_times_set() {
    let set = |s: &[(usize, f32)]| plain(&s.iter().map(|(s, v)| (op_envelope(0, *s), *v)).collect::<Vec<_>>());
    let line = set(&[(DELAY, 0.1), (ATTACK, 0.2), (HOLD, 0.1), (DECAY, 0.4), (SUSTAIN, 0.5), (RELEASE, 0.2), (DECAY_CURVE, 0.0), (RELEASE_CURVE, 0.0)]);
    let h = heights(&line, 1400, 1000);
    for (at, want) in [(50, 0.0), (99, 0.0), (199, 0.5), (299, 1.0), (350, 1.0), (399, 1.0), (599, 0.75), (799, 0.5), (990, 0.5), (1099, 0.25), (1200, 0.0)] {
        assert!((h[at] - want).abs() < 0.006, "at {at}: {} and not {want}", h[at]);
    }
    // Curved, most of the way is gone by half the time; the other way, hardly any.
    let bent = |curve| heights(&set(&[(DECAY, 0.4), (SUSTAIN, 0.0), (DECAY_CURVE, curve)]), 400, 1000)[199];
    assert!(bent(0.6) < 0.1 && bent(-0.6) > 0.9, "{} {}", bent(0.6), bent(-0.6));
    // Let go on the way up, it goes down from there.
    let early = heights(&set(&[(ATTACK, 1.0), (RELEASE, 0.1), (RELEASE_CURVE, 0.0)]), 700, 500);
    assert!((early[499] - 0.5).abs() < 0.01 && (early[549] - 0.25).abs() < 0.01 && early[601] == 0.0);
}

#[test]
fn four_rates_go_as_a_dx7s_do() {
    let set = |s: &[(usize, f32)]| plain(&[(op_envelope(0, FOUR_RATES), 1.0)].into_iter().chain(s.iter().map(|(s, v)| (op_envelope(0, *s), *v))).collect::<Vec<_>>());
    // Straight up, then down at rate 50 (32 of 64 steps: 4 octaves and a bit... in decibels, 65 a second).
    let h = heights(&set(&[(RATE_1, 99.0), (RATE_2, 50.0), (LEVEL_2, 0.0)]), 1000, 5000);
    let decibels = |x: f32| 20.0 * x.log10();
    let fall = decibels(h[100]) - decibels(h[600]);
    let want = 0.5 * 6.0206 * 0.042_06 * (50.0 * 41.0 / 256.0f32).exp2();
    assert!(h[5] > 0.95 && (fall / want - 1.0).abs() < 0.02, "{fall} and not {want}");
    // Three quarters of a decibel for each level from 20 up, and none at all for 0.
    let held = |level| *heights(&set(&[(LEVEL_1, level), (LEVEL_2, level), (LEVEL_3, level)]), 1000, 5000).last().unwrap();
    assert!((decibels(held(79.0)) + 20.0 * 0.7526).abs() < 0.01 && held(99.0) == 1.0 && held(0.0) == 0.0);
    // A last level over nothing dies away all the same.
    let h = heights(&set(&[(LEVEL_4, 90.0)]), 3000, 500);
    assert!(h[700] > 0.3 && h[2999] == 0.0);
}

fn song(controls: bool) -> SongData {
    let mut dice = Dice(5);
    let notes = (0..60).map(|_| NoteData { part: 0, key: 30 + dice.roll(60) as u8, velocity: 1 + dice.roll(127) as u8, start: dice.roll(1500) as u32, length: 1 + dice.roll(500) as u32 }).collect();
    let mut all = Vec::new();
    for i in 0..if controls { 200 } else { 0 } {
        let control = match i % 6 {
            0 => change(dice.roll(COUNT as u64) as usize, dice.part()),
            1 => Control::Bend(dice.roll(16_000) as i16 - 8000),
            2 => Control::Controller([1, 7, 10, 11, 64, 66, 91, 93][dice.roll(8) as usize], dice.roll(128) as u8),
            3 => Control::Pressure(dice.roll(128) as u8),
            4 => choose(dice.roll(sounds::ALL.len() as u64) as usize),
            _ => change(UNISON, 1.0 + dice.roll(5) as f32),
        };
        all.push(ControlData { part: 0, tick: i * 10, control });
    }
    SongData { beat: 480, notes, controls: all, ..SongData::default() }
}

#[test]
fn the_blocks_make_no_difference() {
    let in_blocks = |size: &mut dyn FnMut() -> usize| {
        let (mut engine, mut remote) = engine(vec![Part::new(Fm::new(sounds::patches(), Quality::Live))], RATE);
        remote.set_song(&song(true));
        remote.play();
        let (mut l, mut r) = (vec![0f32; 120_000], vec![0f32; 120_000]);
        let mut at = 0;
        while at < l.len() {
            let n = size().min(l.len() - at);
            engine.render(&mut l[at..at + n], &mut r[at..at + n]);
            at += n;
        }
        (l, r)
    };
    let whole = in_blocks(&mut || 1024);
    assert!(peak(&whole.0) > 0.1);
    let mut dice = Dice(3);
    for size in [64, 441, 1] {
        assert!(in_blocks(&mut || size) == whole, "in blocks of {size}");
    }
    assert!(in_blocks(&mut || 1 + dice.roll(1500) as usize) == whole, "in blocks of any size");
}

#[test]
fn the_sound_thread_never_allocates() {
    let (mut engine, mut remote) = engine(vec![Part::new(Fm::new(sounds::patches(), Quality::Live))], RATE);
    let mut dice = Dice(11);
    let (mut l, mut r) = (vec![0f32; 2000], vec![0f32; 2000]);
    for round in 0..500 {
        for _ in 0..dice.roll(6) {
            remote.note_on(0, dice.roll(128) as u8, 1 + dice.roll(127) as u8);
            remote.note_off(0, dice.roll(128) as u8);
        }
        match round % 9 {
            0 => remote.control(0, choose(dice.roll(sounds::ALL.len() as u64 + 2) as usize)),
            1 => remote.control(0, Control::Controller(dice.roll(128) as u8, dice.roll(128) as u8)),
            2 => remote.control(0, Control::Bend(4000)),
            3 if round % 4 == 0 => remote.panic(),
            4 => remote.control(0, change(UNISON, 1.0 + dice.roll(8) as f32)),
            5 => remote.control(0, Control::KeyPressure(dice.roll(128) as u8, 90)),
            _ => {
                let place = dice.roll(COUNT as u64) as usize;
                remote.control(0, change(place, dice.within(place)))
            }
        };
        let n = 1 + dice.roll(2000) as usize;
        assert_eq!(memory_asked(|| engine.render(&mut l[..n], &mut r[..n])), 0, "in round {round}");
    }
}

#[test]
fn whatever_the_numbers_the_sound_is_sound() {
    let each = 10_000 / 8;
    std::thread::scope(|scope| {
        for thread in 0..8u64 {
            scope.spawn(move || {
                let mut dice = Dice(0x1234_5678 + thread * 7919);
                let patches: Arc<[Patch]> = (0..each).map(|_| dice.patch()).collect();
                let (mut engine, mut remote) = engine(vec![Part::new(Fm::new(patches.clone(), Quality::Live))], RATE);
                let (mut l, mut r) = (vec![0f32; 480], vec![0f32; 480]);
                for which in 0..each {
                    remote.control(0, choose(which));
                    let keys = [dice.roll(128) as u8, dice.roll(128) as u8];
                    keys.iter().for_each(|key| assert!(remote.note_on(0, *key, 1 + dice.roll(127) as u8)));
                    for block in 0..5 {
                        match block {
                            1 => {
                                // Everything anybody could send, sensible or not.
                                let wild = [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.0][dice.roll(5) as usize];
                                remote.control(0, change(dice.roll(COUNT as u64 + 9) as usize, wild));
                                let place = dice.roll(COUNT as u64) as usize;
                                remote.control(0, change(place, dice.within(place)));
                                remote.control(0, Control::Controller(dice.roll(120) as u8, dice.roll(128) as u8));
                                remote.control(0, Control::Bend(-8192));
                            }
                            3 => keys.iter().for_each(|key| assert!(remote.note_off(0, *key))),
                            _ => {}
                        }
                        engine.render(&mut l, &mut r);
                        for s in l.iter().chain(&r) {
                            assert!(s.is_finite() && s.abs() <= 0.98, "{s} from sound {which} of thread {thread}");
                        }
                    }
                    if which % 16 == 0 {
                        remote.panic();
                    }
                }
            });
        }
    });
}

#[test]
fn a_random_sound_by_itself_is_finite_too() {
    // The engine turns what isn't a number into silence, so here it isn't in the way.
    let mut dice = Dice(77);
    for round in 0..1500 {
        let patch = dice.patch();
        let (l, r) = note(&mut fm(&patch), (dice.roll(128) as u8, 1 + dice.roll(127) as u8), 1000, 400);
        assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() < 100.0), "round {round}: {}", peak(&l));
    }
}

#[test]
fn numbers_out_of_range_dont_get_in() {
    let mut p = Patch::default();
    for i in 0..COUNT + 3 {
        for wild in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 0.4, 2.6] {
            p.set(i, wild);
            if let Some(s) = SETTINGS.get(i) {
                let v = p.get(i);
                assert!((s.low..=s.high).contains(&v) && (s.kind != Kind::Step || v.fract() == 0.0), "{} is {v}", name(i));
            }
        }
    }
    let names: std::collections::BTreeSet<String> = (0..COUNT).map(name).collect();
    assert_eq!(names.len(), COUNT, "each has a name of its own");
    assert_eq!((name(op(1, RATIO)), name(joins(5, 0)), name(lfo(1, LFO_RATE))), ("operator 2 ratio".into(), "operator 6 to 1".into(), "lfo 2 rate".into()));
    assert!(SETTINGS.iter().all(|s| s.low < s.high && (s.low..=s.high).contains(&s.usual) && (s.kind != Kind::Ratio || s.low > 0.0)));
}

/// A sound in which every setting does something.
fn everything(four_rates: bool) -> Patch {
    let mut p = Patch::default();
    let rates = if four_rates { 1.0 } else { 0.0 };
    for i in 0..OPS {
        for (s, v) in [(LEVEL, 0.7), (HEARD, 0.4), (RATIO, 1.0 + i as f32), (TOUCH, 0.5), (TOUCH_SPEED, 0.3), (KEY_ABOVE, -3.0), (KEY_BELOW, -3.0), (KEY_SPEED, 0.3), (PAN, 0.2), (KEY_POINT, 60.0), (HERTZ, 300.0)] {
            p.set(op(i, s), v);
        }
        p.set(joins((i + 1) % OPS, i), 0.4);
    }
    for i in 0..OSCS {
        for (s, v) in [(O_WAVE, Shape::Pulse as usize as f32), (O_LEVEL, 0.5), (O_SEMITONES, i as f32 * 7.0), (O_PULSE, 0.3)] {
            p.set(osc(i, s), v);
        }
    }
    [(NOISE, 0.1), (PHASER, 0.5), (PHASER_RATE, 3.0)].into_iter().for_each(|(s, v)| p.set(s, v));
    for at in (0..OPS).map(|i| op_envelope(i, 0)).chain([filter_envelope(0), pitch_envelope(0), amp_envelope(0)]) {
        for (s, v) in [
            (FOUR_RATES, rates),
            (DELAY, 0.004),
            (ATTACK, 0.02),
            (HOLD, 0.01),
            (DECAY, 0.05),
            (SUSTAIN, 0.5),
            (RELEASE, 0.05),
            (ATTACK_CURVE, 0.2),
            (RATE_1, 70.0),
            (RATE_2, 75.0),
            (RATE_3, 70.0),
            (RATE_4, 60.0),
            (LEVEL_1, 95.0),
            (LEVEL_2, 85.0),
            (LEVEL_3, 90.0),
            (LEVEL_4, 20.0),
        ] {
            p.set(at + s, v);
        }
    }
    for i in 0..LFOS {
        for (s, v) in [(LFO_RATE, 9.0), (LFO_DELAY, 0.01), (LFO_FADE, 0.03)] {
            p.set(lfo(i, s), v);
        }
        for r in 0..ROUTES {
            p.set(route(r, FROM), (1 + r % 2) as f32);
            p.set(route(r, BY), Source::Velocity as usize as f32);
            p.set(route(r, TO), [TUNE, CUTOFF, VOLUME, joins(1, 0)][r / 2] as f32);
            p.set(route(r, AMOUNT), 0.05);
        }
    }
    with(
        p,
        &[(PITCH_DEPTH, 2.0), (GLIDE, 0.03), (UNISON, 2.0), (FILTER, 1.0), (CUTOFF, 1500.0), (RESONANCE, 0.4), (FOLLOW, 0.5), (FILTER_DEPTH, 1.0), (DRIVE, 0.3), (CHORUS, 0.4), (REVERB, 0.4), (ECHO, 0.4), (ECHO_TIME, 0.03)],
    )
}

/// Two notes one after the other, with all that the engine adds.
fn played(patch: &Patch, changes: &[(usize, f32)]) -> Vec<f32> {
    let (mut engine, mut remote) = engine(vec![Part::new(fm(patch))], RATE);
    let mut out = Vec::new();
    let mut run = |engine: &mut Engine, n: usize| {
        let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
        engine.render(&mut l, &mut r);
        out.extend(l.iter().zip(&r).flat_map(|(l, r)| [*l, *r]));
    };
    let on = |remote: &mut Remote, key| assert!(remote.note_on(0, key, 90));
    assert!(remote.control(0, Control::Bend(2000)));
    changes.iter().for_each(|(s, v)| assert!(remote.control(0, change(*s, *v))));
    on(&mut remote, 50);
    run(&mut engine, 4000);
    on(&mut remote, 67);
    run(&mut engine, 6000);
    remote.note_off(0, 50);
    remote.note_off(0, 67);
    run(&mut engine, 5000);
    on(&mut remote, 62);
    run(&mut engine, 3000);
    out
}

#[test]
fn every_setting_does_something() {
    let mut idle = Vec::new();
    for (four_rates, synth) in [(false, Synth::Fm), (true, Synth::Fm), (false, Synth::Analogue), (true, Synth::Analogue)] {
        let patch = with(everything(four_rates), &[(SYNTH, synth as usize as f32)]);
        // It has no joins to route to.
        let patch = if synth == Synth::Analogue { with(patch, &[(route(6, TO), osc(0, O_PULSE) as f32), (route(7, TO), osc(0, O_PULSE) as f32)]) } else { patch };
        // The other synthesizer's own settings do nothing.
        let others = |i: usize| match belongs(i) {
            Belongs::Operator(..) | Belongs::Envelope(..) | Belongs::Join(..) | Belongs::Whole(FILTER | STEEP) => synth == Synth::Analogue,
            Belongs::Oscillator(..) | Belongs::AmpEnvelope(_) | Belongs::Whole(NOISE | NOISE_SOFT | DRIFT | TOUCHED | SYNC) => synth == Synth::Fm,
            _ => false,
        };
        let as_it_is = played(&patch, &[]);
        for (i, s) in SETTINGS.iter().enumerate() {
            let now = patch.get(i);
            let to = if s.kind == Kind::Step { if now == s.low { s.low + 1.0 } else { s.low } } else if now < (s.low + s.high) / 2.0 { (now + s.high) / 2.0 } else { (now + s.low) / 2.0 };
            // Where an operator's own pitch isn't from the keys, it's from the hertz.
            let also = if i < WHOLE_FROM && patch_is(i, HERTZ) { vec![(i - HERTZ + FIXED, 1.0)] } else { Vec::new() };
            let base = if also.is_empty() { as_it_is.clone() } else { played(&patch, &also) };
            let changed = played(&patch, &[also, vec![(i, to)]].concat());
            if others(i) {
                assert!(changed == base, "{} is heard in {synth:?}", name(i));
            } else if changed == base {
                idle.push((four_rates, name(i)));
            }
        }
    }
    // Only the other kind of envelope's do nothing.
    idle.retain(|(four_rates, name)| {
        let own = ["rate 1", "rate 2", "rate 3", "rate 4", "level 1", "level 2", "level 3", "level 4"].iter().any(|e| name.ends_with(e));
        let times = ["delay", "attack", "hold", "decay", "sustain", "release", "curve"].iter().any(|e| name.ends_with(e)) && !name.starts_with("lfo");
        !(own && !four_rates || times && *four_rates)
    });
    assert!(idle.is_empty(), "{idle:?}");
}

fn patch_is(place: usize, setting: usize) -> bool {
    (0..OPS).any(|i| op(i, setting) == place)
}

#[test]
fn a_change_is_heard_in_a_note_thats_sounding_and_never_clicks() {
    // A low, plain sound, in which a jump would stand out.
    let base = plain(&[(op(1, RATIO), 2.0), (joins(1, 0), 0.3), (FILTER, 1.0), (CUTOFF, 4000.0), (RESONANCE, 0.1), (DRIVE, 0.05), (op(1, HEARD), 0.2), (op(0, LEVEL), 0.8), (UNISON, 2.0), (DETUNE, 3.0)]);
    // How far it goes at most between two samples, less what it does anyway.
    let jump = |s: &[f32]| s.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0f32, f32::max);
    let changes: Vec<(usize, f32)> = vec![
        (op(0, LEVEL), 0.0),
        (op(0, HEARD), 0.1),
        (op(0, PAN), 1.0),
        (op(0, RATIO), 1.5),
        (op(0, FINE), 100.0),
        (op(0, WAVE), 1.0),
        (op(0, FIXED), 1.0),
        (op_envelope(0, SUSTAIN), 0.2),
        (op_envelope(0, FOUR_RATES), 1.0),
        (joins(1, 0), 1.5),
        (joins(0, 1), 1.0),
        (joins(0, 0), 1.0),
        (joins(2, 1), 1.0),
        (VOLUME, 1.0),
        (VOLUME, 0.0),
        (PANNING, -1.0),
        (TUNE, 12.0),
        (UNISON, 1.0),
        (UNISON, 5.0),
        (DETUNE, 50.0),
        (SPREAD, 0.0),
        (FILTER, 0.0),
        (FILTER, 3.0),
        (STEEP, 1.0),
        (CUTOFF, 100.0),
        (RESONANCE, 0.6),
        (DRIVE, 0.6),
        (BRIGHTNESS, 1.0),
        (BRIGHTNESS, 0.0),
        (WIDTH, 0.0),
    ];
    for (place, value) in changes {
        let mut f = fm(&base);
        f.start(0, 45, 127);
        let run = |f: &mut Fm, n: usize| {
            let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
            f.render(0, &mut l, &mut r);
            (l, r)
        };
        run(&mut f, 9600);
        let before = run(&mut f, 9600);
        f.control(change(place, value));
        let during = run(&mut f, 2400);
        run(&mut f, 4800);
        let after = run(&mut f, 9600);
        for (before, during, after) in [(&before.0, &during.0, &after.0), (&before.1, &during.1, &after.1)] {
            let usual = jump(before).max(jump(after));
            let most = usual * 1.6 + 0.0012;
            println!("{} to {value}: {:.5} where {usual:.5} is usual", name(place), jump(during));
            assert!(jump(during) < most, "{} to {value}: {} where {usual} is usual", name(place), jump(during));
        }
        let (a, b) = (spectrum(&before.0[..8192]), spectrum(&after.0[..8192]));
        let differs = a.iter().zip(&b).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        let side = (rms(&before.1) - rms(&after.1)).abs();
        assert!(differs > 1e-3 || side > 1e-3, "{} to {value} isn't heard", name(place));
    }
}
