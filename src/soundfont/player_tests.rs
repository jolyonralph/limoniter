//! SoundFonts made here, a thing at a time, and measured as they play.

use super::super::tests::{chunk, gen_, list, padded, tiny};
use super::*;
use crate::engine::instrument::Part;
use crate::engine::remote::{self, render};
use crate::engine::song::{ControlData, NoteData, SongData};
use crate::engine::tests::memory_asked;
use std::f64::consts::TAU;

const RATE: u32 = 48_000;

/// Generators and modulators: (source, to, amount, by, transform).
#[derive(Clone, Default)]
struct Z {
    gens: Vec<(usize, i32)>,
    mods: Vec<(u16, u16, i16, u16, u16)>,
}

fn z(gens: &[(usize, i32)]) -> Z {
    Z { gens: gens.to_vec(), mods: Vec::new() }
}

fn keys(low: u8, high: u8) -> i32 {
    i32::from(low) | i32::from(high) << 8
}

struct Wav {
    data: Vec<i16>,
    round: (u32, u32),
    rate: u32,
    root: u8,
    correction: i8,
}

fn wav(data: Vec<i16>, round: (u32, u32)) -> Wav {
    Wav { data, round, rate: RATE, root: 60, correction: 0 }
}

/// A level that never changes, so that what comes out is the envelope.
fn steady() -> Wav {
    wav(vec![16_384; 480], (100, 400))
}

/// A sine of so many samples to a turn, looped exactly.
fn sine(turn: u32) -> Wav {
    wav((0..turn * 20).map(|i| ((f64::from(i) / f64::from(turn) * TAU).sin() * 16_384.0).round() as i16).collect(), (turn * 8, turn * 18))
}

/// Zones each for a sample or an instrument, with a first one for all of them.
struct Set {
    all: Z,
    zones: Vec<(usize, Z)>,
}

fn set(zones: Vec<(usize, Z)>) -> Set {
    Set { all: Z::default(), zones }
}

/// Writes the bags, generators, modulators and where each set begins.
fn bags(sets: &[Set], link: usize) -> (Vec<u16>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let (mut firsts, mut bag, mut gens, mut mods) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let begin = |bag: &mut Vec<u8>, gens: &[u8], mods: &[u8]| {
        bag.extend(((gens.len() / 4) as u16).to_le_bytes());
        bag.extend(((mods.len() / 10) as u16).to_le_bytes());
    };
    for set in sets {
        firsts.push((bag.len() / 4) as u16);
        for (to, zone) in std::iter::once((None, &set.all)).chain(set.zones.iter().map(|(to, z)| (Some(*to), z))) {
            begin(&mut bag, &gens, &mods);
            for (id, v) in &zone.gens {
                gens.extend(gen_(*id as u16, *v as u16));
            }
            for (source, dest, amount, by, transform) in &zone.mods {
                for word in [*source, *dest, *amount as u16, *by, *transform] {
                    mods.extend(word.to_le_bytes());
                }
            }
            if let Some(to) = to {
                gens.extend(gen_(link as u16, to as u16));
            }
        }
    }
    firsts.push((bag.len() / 4) as u16);
    begin(&mut bag, &gens, &mods);
    gens.extend([0; 4]);
    mods.extend([0; 10]);
    (firsts, bag, gens, mods)
}

/// `presets` are (bank, program, zones).
fn file(wavs: &[Wav], instruments: &[Set], presets: Vec<(u16, u16, Set)>) -> Vec<u8> {
    let (mut smpl, mut shdr) = (Vec::new(), Vec::new());
    for w in wavs {
        let from = (smpl.len() / 2) as u32;
        smpl.extend(w.data.iter().flat_map(|s| s.to_le_bytes()));
        shdr.extend(padded("wav"));
        for n in [from, from + w.data.len() as u32, from + w.round.0, from + w.round.1, w.rate] {
            shdr.extend(n.to_le_bytes());
        }
        shdr.extend([w.root, w.correction as u8, 0, 0, 1, 0]);
        smpl.extend([0; 92]);
    }
    shdr.extend([0; 46]);
    let (firsts, ibag, igen, imod) = bags(instruments, 53);
    let inst: Vec<u8> = firsts.iter().flat_map(|f| [padded("inst"), f.to_le_bytes().to_vec()].concat()).collect();
    let (places, sets): (Vec<(u16, u16)>, Vec<Set>) = presets.into_iter().map(|(bank, program, set)| ((bank, program), set)).unzip();
    let (firsts, pbag, pgen, pmod) = bags(&sets, 41);
    let mut phdr = Vec::new();
    for (i, first) in firsts.iter().enumerate() {
        let (bank, program) = places.get(i).copied().unwrap_or_default();
        phdr.extend(padded(&format!("Sound {bank} {program}")));
        for n in [program, bank, *first, 0, 0, 0, 0, 0, 0] {
            phdr.extend(n.to_le_bytes());
        }
    }
    let info = list(b"INFO", &[chunk(b"ifil", &[2, 0, 4, 0]), chunk(b"INAM", b"Made\0")]);
    let pdta = [(b"phdr", phdr), (b"pbag", pbag), (b"pmod", pmod), (b"pgen", pgen), (b"inst", inst), (b"ibag", ibag), (b"imod", imod), (b"igen", igen), (b"shdr", shdr)];
    let body = [b"sfbk".to_vec(), info, list(b"sdta", &[chunk(b"smpl", &smpl)]), list(b"pdta", &pdta.map(|(id, b)| chunk(id, &b)))].concat();
    chunk(b"RIFF", &body)
}

fn bank(bytes: &[u8]) -> Arc<Bank> {
    ready(Arc::new(SoundFont::read(bytes).unwrap()))
}

/// One sample, in one instrument of these zones, as the first sound.
fn one(w: Wav, zones: &[Z]) -> Arc<Bank> {
    bank(&file(&[w], &[set(zones.iter().map(|z| (0, z.clone())).collect())], vec![(0, 0, set(vec![(0, Z::default())]))]))
}

/// Looped, as loud as it comes whatever the velocity, and with no filter; and then more.
fn held(more: &[(usize, i32)]) -> Z {
    let mut zone = z(&[(id::SAMPLE_MODES, 1)]);
    zone.gens.extend(more);
    zone.mods = vec![(0x0502, 48, 0, 0, 0), (0x0102, 8, 0, 0, 0)];
    zone
}

fn player(bank: &Arc<Bank>) -> Player {
    let mut p = Player::new(bank.clone(), false);
    p.set_rate(RATE.into());
    // Full volume, so that only what's tested changes the level.
    p.control(Control::Controller(7, 127));
    p
}

fn on(p: &mut Player, place: usize, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    p.render(place, &mut left, &mut right);
    (left, right)
}

/// A note's left side, for so long held and then let go.
fn note(bank: &Arc<Bank>, key: u8, velocity: u8, down: usize, up: usize) -> Vec<f32> {
    let mut p = player(bank);
    p.start(0, key, velocity);
    let mut sound = on(&mut p, 0, down).0;
    p.release(0);
    sound.extend(on(&mut p, 0, up).0);
    sound
}

fn loudness(sound: &[f32]) -> f64 {
    (sound.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / sound.len().max(1) as f64).sqrt()
}

fn decibels(a: f64, b: f64) -> f64 {
    20.0 * (a / b).log10()
}

/// How often a wave turns in a second, from its upward crossings.
fn hertz(sound: &[f32]) -> f64 {
    let up: Vec<f64> = sound.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(i, w)| i as f64 + f64::from(w[0] / (w[0] - w[1]))).collect();
    (up.len() - 1) as f64 / (up[up.len() - 1] - up[0]) * f64::from(RATE)
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

/// How much of one frequency there is.
fn strength(sound: &[f32], hertz: f64) -> f64 {
    let (mut a, mut b) = (0.0, 0.0);
    for (i, s) in sound.iter().enumerate() {
        let turn = TAU * hertz * i as f64 / f64::from(RATE);
        a += f64::from(*s) * turn.sin();
        b += f64::from(*s) * turn.cos();
    }
    a.hypot(b)
}

/// What full level comes to in the middle: the sample's half, and the room left for other notes.
const FULL: f64 = 0.5 * ROOM as f64;

#[test]
fn a_stereo_pair_plays_both_sides_and_layers_play_together() {
    let pair = [(0, held(&[(id::PAN, -500)])), (1, held(&[(id::PAN, 500)]))];
    let b = bank(&file(&[sine(100), sine(60)], &[set(pair.to_vec())], vec![(0, 0, set(vec![(0, Z::default())]))]));
    let mut p = player(&b);
    p.start(0, 60, 100);
    let (left, right) = on(&mut p, 0, 24_000);
    assert!((hertz(&left) - 480.0).abs() < 0.01 && (hertz(&right) - 800.0).abs() < 0.01);
    assert!(strength(&left[4800..], 800.0) < strength(&right[4800..], 800.0) * 1e-4);
    // Two zones alike are twice as loud; ranges of keys and velocities choose, and a preset's narrow an instrument's.
    let layers = [held(&[]), held(&[(43, keys(60, 70))]), held(&[(44, keys(100, 127))])];
    let count = |key, velocity| (loudness(&note(&one(steady(), &layers), key, velocity, 9600, 0)[4800..]) / FULL).round();
    assert_eq!((count(50, 99), count(60, 99), count(70, 100), count(71, 127)), (1.0, 2.0, 3.0, 2.0));
    let narrow = set(vec![(0, z(&[(43, keys(40, 64))])), (0, z(&[(44, keys(1, 50))]))]);
    let b = bank(&file(&[steady()], &[set(vec![(0, held(&[(43, keys(60, 80))]))])], vec![(0, 0, narrow)]));
    let count = |key, velocity| (loudness(&note(&b, key, velocity, 9600, 0)[4800..]) / FULL).round();
    assert_eq!((count(50, 40), count(62, 40), count(62, 60), count(70, 40), count(70, 60)), (0.0, 2.0, 1.0, 1.0, 0.0));
    // A range given to all of an instrument's zones holds for those with none of their own.
    let all = Set { all: z(&[(43, keys(0, 40))]), zones: vec![(0, held(&[])), (0, held(&[(43, keys(50, 60))]))] };
    let b = bank(&file(&[steady()], &[all], vec![(0, 0, set(vec![(0, Z::default())]))]));
    let count = |key| (loudness(&note(&b, key, 100, 9600, 0)[4800..]) / FULL).round();
    assert_eq!((count(40), count(45), count(55)), (1.0, 0.0, 1.0));
}

#[test]
fn pitch_is_right_to_a_hundredth_of_a_cent() {
    let at = |zone: &[(usize, i32)], key: u8, change: &dyn Fn(&mut Player)| {
        let mut p = player(&one(Wav { correction: 7, rate: 44_100, root: 57, ..sine(100) }, &[held(zone)]));
        change(&mut p);
        p.start(0, key, 100);
        hertz(&on(&mut p, 0, 96_000).0[4800..])
    };
    let none = |_: &mut Player| {};
    let close = |found: f64, wanted: f64| {
        let wanted = 441.0 * ((wanted + 7.0) / 1200.0).exp2();
        assert!(cents(found, wanted).abs() < 0.01, "{found} for {wanted}");
    };
    close(at(&[], 57, &none), 0.0);
    close(at(&[], 69, &none), 1200.0);
    close(at(&[], 33, &none), -2400.0);
    close(at(&[(id::COARSE_TUNE, -3), (id::FINE_TUNE, 41)], 60, &none), 41.0);
    close(at(&[(id::ROOT, 60)], 61, &none), 100.0);
    close(at(&[(id::SCALE, 50)], 67, &none), 500.0);
    close(at(&[(id::SCALE, 0)], 90, &none), 0.0);
    close(at(&[(id::KEY, 58)], 90, &none), 100.0);
    // The wheel, two semitones and then twelve; and the channel's own tuning.
    close(at(&[], 57, &|p| p.control(Control::Bend(-8192))), -200.0);
    close(at(&[], 57, &|p| [(101, 0), (100, 0), (6, 12)].iter().for_each(|(n, v)| p.control(Control::Controller(*n, *v)))), 0.0);
    let wide = |p: &mut Player| {
        [(101, 0), (100, 0), (6, 12), (38, 50)].iter().for_each(|(n, v)| p.control(Control::Controller(*n, *v)));
        p.control(Control::Bend(4096));
    };
    close(at(&[], 57, &wide), 625.0);
    close(at(&[], 57, &|p| [(101, 0), (100, 1), (6, 96), (101, 0), (100, 2), (6, 62)].iter().for_each(|(n, v)| p.control(Control::Controller(*n, *v)))), -150.0);
    // A preset's tuning is added.
    let sets = [set(vec![(0, held(&[(id::FINE_TUNE, 20)]))])];
    let b = bank(&file(&[sine(100)], &sets, vec![(0, 0, Set { all: z(&[(id::FINE_TUNE, 99)]), zones: vec![(0, z(&[(id::FINE_TUNE, 30), (id::COARSE_TUNE, 1)]))] })]));
    assert!(cents(hertz(&note(&b, 60, 100, 96_000, 0)[4800..]), 480.0 * (150f64 / 1200.0).exp2()).abs() < 0.01);
}

#[test]
fn levels_follow_velocity_the_controllers_and_the_generators() {
    let at = |zone: Z, velocity: u8, controls: &[(u8, u8)]| {
        let mut p = player(&one(steady(), &[zone]));
        controls.iter().for_each(|(n, v)| p.control(Control::Controller(*n, *v)));
        p.start(0, 60, velocity);
        let (left, right) = on(&mut p, 0, 9600);
        (decibels(loudness(&left[4800..]), FULL), decibels(loudness(&right[4800..]), FULL))
    };
    let close = |(left, right): (f64, f64), wanted: f64| assert!((left - wanted).abs() < 0.01 && (right - wanted).abs() < 0.01, "{left} {right} for {wanted}");
    // Velocity, volume and expression each by the square.
    let touch = || z(&[(id::SAMPLE_MODES, 1)]);
    close(at(touch(), 127, &[]), 0.0);
    close(at(touch(), 64, &[]), 40.0 * (64f64 / 127.0).log10());
    close(at(touch(), 10, &[]), 40.0 * (10f64 / 127.0).log10());
    close(at(held(&[]), 1, &[(7, 100)]), 40.0 * (100f64 / 127.0).log10());
    close(at(held(&[]), 1, &[(7, 100), (11, 50)]), 40.0 * (100f64 / 127.0 * 50.0 / 127.0).log10());
    close(at(held(&[(id::ATTENUATION, 125)]), 1, &[]), -12.5);
    close(at(held(&[(id::VELOCITY, 127)]), 1, &[]), 0.0);
    // As much power at a side as in the middle.
    let (left, right) = at(held(&[]), 1, &[(10, 0)]);
    assert!((left - 3.0103).abs() < 0.01 && right < -100.0);
    let (left, right) = at(held(&[(id::PAN, -250)]), 1, &[]);
    assert!((decibels(10f64.powf(left / 20.0).hypot(10f64.powf(right / 20.0)), 2f64.sqrt())).abs() < 0.01);
    assert!((left - right - 7.656).abs() < 0.01, "{}", left - right);
}

/// The first place where a sound reaches a height, or falls to it.
fn reaches(sound: &[f32], from: usize, height: f64, up: bool) -> usize {
    from + sound[from..].iter().position(|s| (f64::from(*s) >= height) == up).unwrap()
}

#[test]
fn the_volume_envelope_keeps_its_times() {
    // 0.25 s of delay, 0.5 of attack, 0.125 of hold, 2 for 100 dB of decay, held 20 dB down, 1 for 100 dB of release.
    let zone = held(&[(33, -2400), (34, -1200), (35, -3600), (36, 1200), (37, 200), (38, 0)]);
    let sound = note(&one(steady(), &[zone]), 60, 100, 96_000, 48_000);
    let s = |seconds: f64| (seconds * 48_000.0) as usize;
    let near = |found: usize, wanted: usize, within: usize| assert!(found.abs_diff(wanted) <= within, "{found} for {wanted}");
    assert_eq!(reaches(&sound, 0, 1e-9, true), s(0.25) + 1, "to the sample: the attack's own first is nothing");
    near(reaches(&sound, 0, FULL * 0.25, true), s(0.375), 1);
    near(reaches(&sound, 0, FULL * 0.5, true), s(0.5), 1);
    near(reaches(&sound, 0, FULL * 0.99999, true), s(0.75), 2);
    near(reaches(&sound, s(0.76), FULL * 0.9999, false), s(0.875), 3);
    near(reaches(&sound, s(0.875), FULL * 10f64.powf(-0.5), false), s(1.075), 3);
    near(reaches(&sound, s(0.875), FULL * 0.10001, false), s(1.275), 3);
    assert!((loudness(&sound[s(1.3)..s(2.0)]) / FULL - 0.1).abs() < 1e-4);
    near(reaches(&sound, s(2.0), FULL * 0.01, false), s(2.2), 2);
    // 80 dB more and it's over.
    near(sound.iter().rposition(|v| *v != 0.0).unwrap(), s(2.8), 2);
    // Let go in the attack, it falls from where it was.
    let sound = note(&one(steady(), &[held(&[(34, 0), (38, 0)])]), 60, 100, s(0.5), s(1.0));
    near(reaches(&sound, s(0.5), FULL * 0.05, false), s(0.7), 2);
    assert!(sound.iter().all(|v| f64::from(*v) < FULL * 0.501));
    // An octave up, 100 timecents a key makes the hold and the decay half as long.
    let sound = note(&one(steady(), &[held(&[(35, -1200), (36, 1200), (37, 1000), (39, 100), (40, 100)])]), 72, 100, s(2.0), 0);
    near(reaches(&sound, s(0.01), FULL * 0.9999, false), s(0.251), 4);
    near(reaches(&sound, s(0.01), FULL * 0.1, false), s(0.251 + 0.2), 4);
    near(sound.iter().rposition(|v| *v != 0.0).unwrap(), s(1.251), 4);
}

/// How strong a frequency comes through a zone's filter, in decibels against its level far below.
fn response(zone: Z, velocity: u8, at: &[f64]) -> Vec<f64> {
    let mut click = vec![0i16; 48_000];
    // After the attack, which comes after the filter and would take some of it away.
    click[2000] = 16_384;
    let mut p = player(&one(wav(click, (0, 0)), &[zone]));
    p.start(0, 60, velocity);
    let sound = on(&mut p, 0, 24_000).0;
    let low = strength(&sound, 5.0);
    at.iter().map(|f| decibels(strength(&sound, *f), low)).collect()
}

#[test]
fn the_filter_is_where_and_as_sharp_as_its_told() {
    let hertz = |cents: i32| 440.0 * (f64::from(cents - 6900) / 1200.0).exp2();
    let open = |gens: &[(usize, i32)]| {
        let mut zone = held(gens);
        zone.gens.push((id::SAMPLE_MODES, 0));
        zone
    };
    for cents in [6000, 8400, 10_800] {
        let f = hertz(cents);
        let flat = response(open(&[(id::FILTER, cents)]), 100, &[f / 8.0, f, f * 4.0]);
        // No peak: 3 dB down at its place, and 12 dB less for each octave above.
        assert!(flat[0].abs() < 0.05 && (flat[1] + 3.01).abs() < 0.05, "{flat:?}");
        assert!((-34.0..-23.5).contains(&flat[2]), "{flat:?}");
        for peak in [60, 200, 400] {
            let high = response(open(&[(id::FILTER, cents), (id::RESONANCE, peak)]), 100, &[f]);
            let wanted = f64::from(peak) / 10.0 - 3.01;
            assert!((high[0] - wanted).abs() < 0.2, "{high:?} for {wanted} at {f}");
        }
    }
    // Wide open, it isn't there at all.
    assert!(response(open(&[]), 100, &[15_000.0])[0].abs() < 0.001);
    // Velocity closes it, by 2,400 cents at the very softest.
    let mut zone = open(&[(id::FILTER, 9600)]);
    zone.mods = vec![(0x0502, 48, 0, 0, 0)];
    let softly = response(zone.clone(), 31, &[hertz(9600 - 1800)]);
    assert!((softly[0] + 3.01).abs() < 0.05, "{softly:?}");
    assert!((response(zone, 127, &[hertz(9600)])[0] + 3.01).abs() < 0.05);
}

#[test]
fn the_modulation_envelope_moves_pitch_and_filter() {
    // 0.5 s of hold, then 1 s for the whole way down, held at 40%: an octave up, and then 480 cents.
    let zone = held(&[(id::MOD_ENV_PITCH, 1200), (27, -1200), (28, 0), (29, 600), (30, 0), (38, 4000)]);
    let sound = note(&one(sine(100), std::slice::from_ref(&zone)), 60, 100, 96_000, 48_000);
    let at = |seconds: f64| cents(hertz(&sound[(seconds * 48_000.0) as usize - 960..][..1920]), 480.0);
    for (seconds, wanted) in [(0.3, 1200.0), (0.75, 900.0), (1.0, 600.0), (1.5, 480.0), (1.9, 480.0), (2.2, 240.0), (2.6, 0.0)] {
        assert!((at(seconds) - wanted).abs() < 4.0, "{} for {wanted} at {seconds}", at(seconds));
    }
    // Its attack is quick to rise: past nine tenths at two thirds of the way.
    let sound = note(&one(sine(100), &[held(&[(id::MOD_ENV_PITCH, 1200), (26, 0)])]), 60, 100, 72_000, 0);
    let early = cents(hertz(&sound[31_000..33_000]), 480.0);
    assert!((1200.0 * (1.0 + 40.0 / 96.0 * (2f64 / 3.0).log10()) - early).abs() < 4.0, "{early}");
    // A filter held two octaves up by it lets through what it would have stopped.
    let through = |more: &[(usize, i32)]| {
        let mut gens = vec![(id::FILTER, 6000)];
        gens.extend(more);
        loudness(&note(&one(sine(100), &[held(&gens)]), 60, 100, 48_000, 0)[24_000..])
    };
    assert!(decibels(through(&[(id::MOD_ENV_FILTER, 4800)]), through(&[])) > 8.0);
}

#[test]
fn the_slow_waves_keep_their_rates_depths_and_waits() {
    // 5 turns a second, 100 cents either way, after half a second.
    let rate = (1200.0 * (5f64 / 8.1758).log2()).round() as i32;
    for (depth, speed, wait) in [(id::VIB_LFO_PITCH, id::VIB_LFO_RATE, id::VIB_LFO_DELAY), (id::MOD_LFO_PITCH, id::MOD_LFO_RATE, id::MOD_LFO_DELAY)] {
        let sound = note(&one(sine(20), &[held(&[(depth, 100), (speed, rate), (wait, -1200)])]), 60, 100, 96_000, 0);
        let at = |sample: usize| cents(hertz(&sound[sample - 240..sample + 240]), 2400.0);
        assert!(at(12_000).abs() < 0.5 && at(23_000).abs() < 0.5);
        for turn in 0..7 {
            let from = 24_000 + turn * 9600;
            let found = [at(from + 2400), at(from + 4800), at(from + 7200), at(from + 1200)];
            for (found, wanted) in found.into_iter().zip([97.5, 0.0, -97.5, 50.0]) {
                assert!((found - wanted).abs() < 3.0, "{found} for {wanted} in turn {turn}");
            }
        }
    }
    // 6 dB of tremolo either way.
    let sound = note(&one(steady(), &[held(&[(id::MOD_LFO_VOLUME, 60), (id::MOD_LFO_RATE, rate)])]), 60, 100, 96_000, 0);
    let (most, least) = sound[9600..].iter().fold((0f32, 1f32), |(a, b), s| (a.max(*s), b.min(*s)));
    assert!((decibels(most.into(), FULL) - 6.0).abs() < 0.2 && (decibels(least.into(), FULL) + 6.0).abs() < 0.2, "{most} {least}");
    // The modulation wheel gives 50 cents of vibrato to a sound with none.
    let mut p = player(&one(sine(20), &[held(&[(id::VIB_LFO_RATE, rate)])]));
    p.control(Control::Controller(1, 127));
    p.start(0, 60, 100);
    let sound = on(&mut p, 0, 9600).0;
    assert!((cents(hertz(&sound[2160..2640]), 2400.0) - 48.5).abs() < 2.0);
}

#[test]
fn modulators_are_replaced_added_and_bent_as_the_specification_says() {
    use crate::soundfont::modulators::{ready, together};
    let level = |inst: Set, preset: Set, velocity: u8, wheel: u8| {
        let mut p = player(&bank(&file(&[steady()], &[inst], vec![(0, 0, preset)])));
        p.control(Control::Controller(1, wheel));
        p.start(0, 60, velocity);
        decibels(loudness(&on(&mut p, 0, 9600).0[4800..]), FULL)
    };
    let plain = || set(vec![(0, Z::default())]);
    let with = |all: &[(u16, u16, i16, u16, u16)], own: &[(u16, u16, i16, u16, u16)]| {
        let mut zone = held(&[]);
        zone.mods.extend(own);
        let mut first = Z::default();
        first.mods.extend(all);
        Set { all: first, zones: vec![(0, zone)] }
    };
    let close = |found: f64, wanted: f64| assert!((found - wanted).abs() < 0.02, "{found} for {wanted}");
    // The wheel, straight, to 12.8 dB of quiet; the zone's own in place of one for all; and a preset's added on.
    close(level(with(&[(0x0081, 48, 128, 0, 0)], &[]), plain(), 100, 64), -6.4);
    close(level(with(&[(0x0081, 48, 128, 0, 0)], &[(0x0081, 48, 64, 0, 0)]), plain(), 100, 64), -3.2);
    let mut more = Z::default();
    more.mods.push((0x0081, 48, 64, 0, 0));
    close(level(with(&[(0x0081, 48, 128, 0, 0)], &[]), set(vec![(0, more)]), 100, 64), -9.6);
    // By a second source; as a switch; and both ways made one.
    close(level(with(&[(0x0081, 48, 128, 0x0002, 0)], &[]), plain(), 32, 64), -1.6);
    close(level(with(&[(0x0C81, 48, 100, 0, 0)], &[]), plain(), 100, 63), 0.0);
    close(level(with(&[(0x0C81, 48, 100, 0, 0)], &[]), plain(), 100, 64), -10.0);
    close(level(with(&[(0x0281, 48, 100, 0, 2)], &[]), plain(), 100, 32), -5.0);
    // Links to others, and what isn't allowed, do nothing.
    close(level(with(&[(0x007F, 48, 500, 0, 0), (0x0086, 48, 500, 0, 0), (0x0081, 0x8001, 500, 0, 0), (0x0081, 48, 500, 0, 1), (0x2081, 48, 500, 0, 0)], &[]), plain(), 100, 127), 0.0);
    // The standard ten, and no more for a sound with none.
    assert_eq!(ready(&together([&[], &[]], [&[], &[]])).count(), 10);
    // A channel's pressure and a key's change notes already sounding.
    let mut zone = held(&[]);
    zone.mods.extend([(0x000D, 48, 128, 0, 0), (0x000A, 48, 256, 0, 0)]);
    let mut p = player(&one(steady(), &[zone]));
    p.start(0, 60, 100);
    on(&mut p, 0, 4800);
    p.control(Control::Pressure(64));
    close(decibels(loudness(&on(&mut p, 0, 9600).0[4800..]), FULL), -6.4);
    p.control(Control::KeyPressure(61, 127));
    p.control(Control::KeyPressure(60, 64));
    close(decibels(loudness(&on(&mut p, 0, 9600).0[4800..]), FULL), -19.2);
}

#[test]
fn a_class_stops_itself_and_pedals_hold() {
    let hats = [held(&[(43, keys(42, 42)), (id::CLASS, 1)]), held(&[(43, keys(46, 46)), (id::CLASS, 1)]), held(&[(43, keys(46, 46)), (id::CLASS, 1)]), held(&[(43, keys(49, 49))])];
    let mut p = player(&one(steady(), &hats));
    p.start(0, 46, 100);
    p.start(1, 49, 100);
    assert!(loudness(&on(&mut p, 0, 4800).0[2400..]) > FULL * 1.9, "a note's own zones spare each other");
    p.start(2, 42, 100);
    let cut = on(&mut p, 0, 4800).0;
    assert!(cut[960..].iter().all(|s| *s == 0.0) && cut.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01), "gone in 20 ms with no click");
    assert!(on(&mut p, 1, 100).0[99] > 0.2 && on(&mut p, 2, 4800).0[4799] > 0.2);

    let mut p = player(&one(steady(), &[held(&[])]));
    let sounds = |p: &mut Player, place: usize| on(p, place, 1200).0[1199] != 0.0;
    p.start(0, 60, 100);
    p.control(Control::Controller(66, 127));
    p.start(1, 62, 100);
    p.release(0);
    p.release(1);
    assert!(sounds(&mut p, 0) && !sounds(&mut p, 1), "the middle pedal holds only what was down");
    p.control(Control::Controller(64, 127));
    p.control(Control::Controller(66, 0));
    p.start(1, 62, 100);
    p.release(1);
    assert!(sounds(&mut p, 0) && sounds(&mut p, 1));
    p.start(2, 62, 100);
    assert!(sounds(&mut p, 2) && !sounds(&mut p, 1), "struck again");
    p.control(Control::Controller(64, 0));
    assert!(!sounds(&mut p, 0) && sounds(&mut p, 2));
    p.control(Control::Controller(64, 127));
    p.release(2);
    p.control(Control::Controller(121, 0));
    assert!(!sounds(&mut p, 2), "every controller put back");
    p.start(3, 64, 100);
    p.control(Control::Controller(120, 0));
    assert!(!sounds(&mut p, 3));
    assert_eq!(p.in_use, 0);
}

#[test]
fn loops_are_clean_and_one_can_end_when_its_let_go() {
    // Three semitones and a bit up, so every turn falls between samples: what isn't the note is far below it, until
    // near the highest a sample can hold.
    for (turn, most) in [(100, -85.0), (23, -75.0), (12, -70.0), (7, -70.0), (5, -55.0), (4, -38.0)] {
        let sound = note(&one(sine(turn), &[held(&[(id::FINE_TUNE, 37)])]), 63, 100, 52_800, 0);
        let sound = &sound[4800..];
        let f = f64::from(RATE) / f64::from(turn) * (337f64 / 1200.0).exp2();
        // The sine and the cosine that together are nearest to it.
        let [mut ss, mut cc, mut sc, mut ys, mut yc] = [0.0; 5];
        for (i, y) in sound.iter().enumerate() {
            let (s, c) = (TAU * f * i as f64 / f64::from(RATE)).sin_cos();
            (ss, cc, sc, ys, yc) = (ss + s * s, cc + c * c, sc + s * c, ys + f64::from(*y) * s, yc + f64::from(*y) * c);
        }
        let all = ss * cc - sc * sc;
        let (a, b) = ((ys * cc - yc * sc) / all, (yc * ss - ys * sc) / all);
        let rest: Vec<f32> = sound.iter().enumerate().map(|(i, s)| {
            let turn = TAU * f * i as f64 / f64::from(RATE);
            (f64::from(*s) - a * turn.sin() - b * turn.cos()) as f32
        }).collect();
        let below = decibels(loudness(&rest), loudness(sound));
        assert!(below < most, "{below} for {turn} samples to a turn");
    }
    // At its own rate a sample comes out just as it is, through the loop too.
    let w = sine(100);
    let data: Vec<f32> = w.data.iter().map(|s| f32::from(*s) / 32_768.0 * ROOM).collect();
    let sound = note(&one(w, &[held(&[])]), 60, 100, 6000, 0);
    for (i, s) in sound.iter().enumerate().skip(100) {
        let wanted = data[if i < 1800 { i } else { 800 + (i - 800) % 1000 }];
        assert!((s - wanted).abs() < 2e-5, "{s} for {wanted} at {i}");
    }
    // Mode 3 plays on past the loop when it's let go: here, up to a higher level. Mode 1 doesn't; mode 0 never loops.
    let steps = || wav([vec![8192; 600], vec![16_384; 600]].concat(), (100, 500));
    let at = |mode: i32, down: usize, sample: usize| f64::from(note(&one(steps(), &[held(&[(id::SAMPLE_MODES, mode), (38, 6000)])]), 60, 100, down, 3000)[sample]) / f64::from(ROOM);
    assert!((at(3, 5000, 4990) - 0.25).abs() < 0.01 && (at(3, 5000, 5600) - 0.5).abs() < 0.01 && at(3, 5000, 7000) == 0.0);
    assert!((at(1, 5000, 5600) - 0.25).abs() < 0.01 && (at(0, 5000, 1000) - 0.5).abs() < 0.01 && at(0, 5000, 1300) == 0.0);
    // The generators move the loop and the ends.
    let moved = note(&one(steps(), &[held(&[(id::LOOP_START[0], 600), (id::LOOP_END[0], 600)])]), 60, 100, 3000, 0);
    assert!((f64::from(moved[2900]) / f64::from(ROOM) - 0.5).abs() < 0.01);
    assert!((f64::from(note(&one(steps(), &[held(&[(id::START[0], 700), (id::SAMPLE_MODES, 0)])]), 60, 100, 400, 0)[200]) / f64::from(ROOM) - 0.5).abs() < 0.01);
}

#[test]
fn the_window_lists_the_sounds_and_chooses_any() {
    let presets = vec![(128, 0, set(vec![(0, z(&[(id::COARSE_TUNE, 1)]))])), (0, 4, set(vec![(0, Z::default())])), (3, 4, set(vec![(0, z(&[(id::COARSE_TUNE, 2)]))])), (0, 9, set(vec![]))];
    let b = bank(&file(&[sine(100)], &[set(vec![(0, held(&[]))])], presets));
    let listed: Vec<(u16, u8, String)> = b.sounds().into_iter().map(|s| (s.bank, s.program, s.name)).collect();
    assert_eq!(listed, [(0, 4, "Sound 0 4".into()), (3, 4, "Sound 3 4".into()), (128, 0, "Sound 128 0".into())]);
    let semitones = |p: &mut Player| {
        p.start(0, 60, 100);
        let sound = on(p, 0, 9600).0;
        if loudness(&sound) == 0.0 { None } else { Some((cents(hertz(&sound), 480.0) / 100.0).round() as i32) }
    };
    let mut p = player(&b);
    assert_eq!(semitones(&mut p), None, "there's no first sound");
    for (bank, program, wanted) in [(0, 4, Some(0)), (3, 4, Some(2)), (128, 0, Some(1)), (7, 4, Some(0)), (0, 9, None)] {
        p.control(choose(bank, program));
        assert_eq!((semitones(&mut p), p.has_key(60)), (wanted, wanted.is_some()));
    }
    // As MIDI chooses: the bank waits for the program.
    p.control(choose(0, 4));
    p.control(Control::Controller(0, 3));
    assert_eq!(semitones(&mut p), Some(0));
    p.control(Control::Program(4));
    assert_eq!(semitones(&mut p), Some(2));
    // A drum channel has the kits, and the first for one that isn't there.
    let mut p = Player::new(b, true);
    p.control(Control::Program(40));
    assert_eq!(semitones(&mut p), Some(1));
}

/// A font with everything in it moving, in stereo.
fn rich() -> Arc<Bank> {
    let zone = |pan: i32, tune: i32| {
        let mut zone = z(&[
            (id::SAMPLE_MODES, 1), (id::PAN, pan), (id::FINE_TUNE, tune), (id::FILTER, 8000), (id::RESONANCE, 80), (id::MOD_LFO_PITCH, 10), (id::VIB_LFO_PITCH, 15),
            (id::MOD_ENV_FILTER, 3000), (id::MOD_LFO_FILTER, 200), (id::MOD_LFO_VOLUME, 10), (28, 1200), (29, 500), (34, -7000), (36, 4000), (37, 100), (38, 0),
        ]);
        zone.mods = vec![(0x0081, 8, 1000, 0, 0)];
        zone
    };
    let drums = [z(&[(43, keys(42, 42)), (id::CLASS, 1)]), z(&[(43, keys(46, 46)), (id::CLASS, 1)]), z(&[])];
    let instruments = [set(vec![(0, zone(-500, 3)), (1, zone(500, -4))]), set(drums.iter().map(|d| (0, d.clone())).collect())];
    bank(&file(&[sine(100), sine(99)], &instruments, vec![(0, 0, set(vec![(0, Z::default())])), (128, 0, set(vec![(1, Z::default())]))]))
}

fn busy() -> SongData {
    let mut notes = Vec::new();
    let mut controls = vec![ControlData { part: 0, tick: 0, control: Control::Controller(91, 90) }, ControlData { part: 0, tick: 0, control: Control::Controller(93, 60) }];
    for i in 0..160u32 {
        let n = i as u8;
        for (part, key, length) in [(0, 40 + n % 37, 300), (0, 80 - n % 31, 90), (1, 38 + n % 12, 10)] {
            notes.push(NoteData { part, key, velocity: 40 + n % 80, start: i * 24, length });
        }
        for (number, value) in [(1, n), (10, 127 - n % 100), (11, 90 + n % 30), (64, (n % 16) * 8)] {
            controls.push(ControlData { part: 0, tick: i * 24 + 7, control: Control::Controller(number, value & 127) });
        }
        controls.push(ControlData { part: 0, tick: i * 24 + 11, control: Control::Bend((i as i16 % 30 - 15) * 500) });
    }
    SongData { beat: 480, notes, controls, ..SongData::default() }
}

fn both(bank: &Arc<Bank>) -> Vec<Part> {
    vec![Part::new(Player::new(bank.clone(), false)), Part::new(Player::new(bank.clone(), true))]
}

#[test]
fn blocks_of_any_size_give_the_same_sound_and_ask_for_no_memory() {
    let (b, song) = (rich(), busy());
    let sounds: Vec<(Vec<f32>, Vec<f32>)> = [64, 333, 1024]
        .into_iter()
        .map(|block| {
            let (mut engine, mut remote) = remote::engine(both(&b), RATE);
            remote.set_song(&song);
            remote.play();
            let (mut left, mut right) = (vec![0.0; 400_000], vec![0.0; 400_000]);
            for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
                assert_eq!(memory_asked(|| engine.render(l, r)), 0);
            }
            assert!(engine.silent(), "the reverb's echo is over too");
            (left, right)
        })
        .collect();
    assert!(loudness(&sounds[0].0) > 0.01);
    assert!(sounds[0] == sounds[1] && sounds[0] == sounds[2]);
}

#[test]
fn reverb_and_chorus_are_sent_what_the_sound_and_the_controllers_say() {
    let play = |zone: &[(usize, i32)], controls: &[(u8, u8)]| {
        let controls = controls.iter().map(|(n, v)| ControlData { part: 0, tick: 0, control: Control::Controller(*n, *v) }).collect();
        let song = SongData { beat: 480, notes: vec![NoteData { part: 0, key: 60, velocity: 100, start: 0, length: 480 }], controls, ..SongData::default() };
        let b = one(sine(100), &[held(zone)]);
        render(&song, vec![Part::new(Player::new(b, false))], RATE).0
    };
    // What's left 0.2 s after the note's end is only the reverb's. Twice as much sent is twice as much.
    let tail = |sound: &[f32]| loudness(sound.get(28_800..38_400).unwrap_or(&[]));
    let dry = play(&[], &[]);
    assert!(dry.len() < 25_000);
    let (half, whole) = (play(&[(id::REVERB, 500)], &[]), play(&[(id::REVERB, 1000)], &[]));
    assert!(tail(&whole) > loudness(&dry) * 0.02, "{} {}", tail(&whole), loudness(&dry));
    assert!((tail(&whole) / tail(&half) - 2.0).abs() < 1e-3);
    // Controller 91 sends up to 20%.
    assert!((tail(&whole) / tail(&play(&[], &[(91, 64)])) - 10.0).abs() < 1e-2);
    // It falls about 60 dB in 1.4 s, and never grows.
    let at = |seconds: f64| loudness(&whole[(seconds * 48_000.0) as usize..][..4800]);
    let fall = decibels(at(0.7), at(1.4));
    assert!((20.0..45.0).contains(&fall), "{fall}");
    println!("a steady note's reverb and chorus, all sent: {:.1} dB and {:.1} dB", decibels(loudness(&whole[12_000..24_000].iter().zip(&dry[12_000..24_000]).map(|(a, b)| a - b).collect::<Vec<_>>()), loudness(&dry[12_000..24_000])), {
        let wet = play(&[(id::CHORUS, 1000)], &[]);
        decibels(loudness(&wet[12_000..24_000].iter().zip(&dry[12_000..24_000]).map(|(a, b)| a - b).collect::<Vec<_>>()), loudness(&dry[12_000..24_000]))
    });
    let chorus = play(&[(id::CHORUS, 1000)], &[]);
    assert!(loudness(&chorus[12_000..24_000].iter().zip(&dry[12_000..24_000]).map(|(a, b)| a - b).collect::<Vec<_>>()) > loudness(&dry[12_000..24_000]) * 0.2);
}

/// Random numbers that are the same each run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(sides)) as u32
    }
}

/// Plays a little of everything, and has nothing that isn't a number come of it. (The engine sees to what's too loud.)
fn try_all(b: &Arc<Bank>, dice: &mut Dice) {
    for drums in [false, true] {
        let mut p = Player::new(b.clone(), drums);
        p.set_rate(44_100.0);
        let (mut left, mut right, mut sends) = (vec![0.0; 300], vec![0.0; 300], Sends::new());
        for round in 0..12 {
            match dice.roll(5) {
                0 => p.control(Control::Program(dice.roll(128) as u8)),
                1 => p.control(Control::Bend(dice.roll(16_384) as i16 - 8192)),
                2 => p.control(Control::Pressure(dice.roll(128) as u8)),
                _ => p.control(Control::Controller(dice.roll(128) as u8, dice.roll(128) as u8)),
            }
            p.start(round % 5, dice.roll(128) as u8, 1 + dice.roll(127) as u8);
            for place in 0..5 {
                left.fill(0.0);
                right.fill(0.0);
                p.render_with_sends(place, &mut left, &mut right, &mut sends);
                assert!(left.iter().chain(&right).all(|s| s.is_finite()));
                assert!(p.level(place).is_finite());
            }
            assert!(sends.reverb.iter().chain(&sends.chorus).all(|s| s.is_finite()));
            p.release(dice.roll(5) as usize);
        }
        (0..5).for_each(|place| p.stop(place));
        assert_eq!(p.in_use, 0);
    }
}

#[test]
fn damaged_files_are_refused_or_play_something_harmless() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let zones = [held(&[(id::FILTER, 8000), (id::CLASS, 3)]), held(&[(43, keys(0, 90)), (id::START[0], 5)])];
    let made = file(&[sine(20), steady()], &[set(vec![(0, zones[0].clone()), (1, zones[1].clone())])], vec![(0, 0, set(vec![(0, z(&[(id::PAN, 20)]))])), (128, 0, set(vec![(0, Z::default())]))]);
    for whole in [tiny(), made.clone()] {
        for n in (0..whole.len()).step_by(whole.len() / 60) {
            if let Ok(font) = SoundFont::read(&whole[..n]) {
                try_all(&ready(Arc::new(font)), &mut dice);
            }
        }
        // The end of the file is where everything but the samples is.
        let from = whole.len() - 900;
        for _ in 0..400 {
            let mut bad = whole.clone();
            for _ in 0..=dice.roll(6) {
                let at = from + dice.roll(900) as usize;
                bad[at] = dice.roll(256) as u8;
            }
            if let Ok(font) = SoundFont::read(&bad) {
                try_all(&ready(Arc::new(font)), &mut dice);
            }
        }
    }
}

#[test]
fn every_setting_at_its_ends_stays_a_number() {
    let mut dice = Dice(77);
    for round in 0..300 {
        let wild = |dice: &mut Dice| [-32_768, -12_000, -1, 0, 1, 1000, 13_500, 32_767][dice.roll(8) as usize];
        let mut zone = z(&[(id::SAMPLE_MODES, round % 4)]);
        for gen_ in (0..=40).chain(45..=58).filter(|g| *g != 53) {
            if dice.roll(3) == 0 {
                zone.gens.push((gen_, wild(&mut dice)));
            }
        }
        for _ in 0..dice.roll(12) {
            zone.mods.push((dice.roll(0x1000) as u16, dice.roll(60) as u16, wild(&mut dice) as i16, dice.roll(0x1000) as u16, (dice.roll(2) * 2) as u16));
        }
        let w = Wav { rate: [0, 1, 48_000, u32::MAX][dice.roll(4) as usize], root: dice.roll(256) as u8, correction: -99, ..sine(9) };
        try_all(&one(w, &[zone]), &mut dice);
    }
}

#[test]
fn a_crowd_of_layers_makes_room_for_itself() {
    let mut p = player(&one(steady(), &vec![held(&[(38, 2000)]); 8]));
    for place in 0..128 {
        p.start(place, 30 + (place % 64) as u8, 100);
        for at in 0..=place {
            on(&mut p, at, 480);
        }
        assert!(loudness(&on(&mut p, place, 480).0) > 0.1, "note {place} sounds");
    }
    assert!(p.in_use <= STRANDS);
    assert_eq!(loudness(&on(&mut p, 0, 10).0), 0.0, "the first has gone");
    (0..128).for_each(|place| p.stop(place));
    let mut free = 0;
    let mut at = p.free;
    while at != NONE {
        (free, at) = (free + 1, p.strands[usize::from(at)].next);
    }
    assert_eq!((free, p.in_use), (STRANDS, 0));
}

/// Makes the cost's figures, and the time a big SoundFont takes to make ready. In a release build.
#[test]
#[ignore = "by hand"]
fn what_it_costs() {
    for (name, b) in [("plain mono, no filter", one(sine(100), &[held(&[])])), ("stereo, with filter, envelopes, waves and sends", rich())] {
        for voices in [64, 128] {
            let controls = [91, 93].map(|n| ControlData { part: 0, tick: 0, control: Control::Controller(n, 64) });
            let notes = (0..voices).map(|n| NoteData { part: 0, key: n % 100 + 20, velocity: 90, start: 0, length: 48_000 }).collect();
            let song = SongData { beat: 480, notes, controls: controls[if name.starts_with("plain") { 2.. } else { 0.. }].to_vec(), ..SongData::default() };
            let (mut engine, mut remote) = remote::engine(both(&b), RATE);
            remote.set_song(&song);
            remote.play();
            let (mut left, mut right) = (vec![0.0; 480], vec![0.0; 480]);
            (0..10).for_each(|_| engine.render(&mut left, &mut right));
            let mut worst = std::time::Duration::ZERO;
            let began = std::time::Instant::now();
            for _ in 0..1000 {
                let block = std::time::Instant::now();
                engine.render(&mut left, &mut right);
                worst = worst.max(block.elapsed());
            }
            assert_eq!(engine.sounding(), usize::from(voices));
            println!("{name}, {voices} notes: {:.2}% of a core; the longest 10 ms block took {:.2} ms", began.elapsed().as_secs_f64() * 10.0, worst.as_secs_f64() * 1000.0);
        }
    }
    let zones: Vec<(usize, Z)> = (0..100u8).map(|k| (0, held(&[(43, keys(k, k))]))).collect();
    let bytes = file(&[steady()], &[set(zones)], (0..256).map(|n| (n / 128, n % 128, set(vec![(0, Z::default())]))).collect());
    let font = Arc::new(SoundFont::read(&bytes).unwrap());
    let began = std::time::Instant::now();
    let b = ready(font);
    println!("{} sounds of 100 zones each made ready in {:?}; a strand is {} bytes", b.sounds().len(), began.elapsed(), size_of::<Strand>());
}

/// Noise, which packs badly, and is the same each time.
fn noise(seed: u32, count: usize) -> Vec<i16> {
    let mut now = seed;
    let next = |_| {
        now = now.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (now >> 16) as i16 / 3
    };
    (0..count).map(next).collect()
}

/// A SoundFont with a little of everything, for packing it and taking it apart: sounds that share instruments and
/// samples, zones for all of them, modulators, samples read from a little way in and past their ends, a pair of which
/// only one side's played, two that are the same, and some that only the last sound (0:99) uses. The last sample but
/// one is followed by nothing, so what's read past it runs into the end.
pub fn varied() -> Vec<u8> {
    let mut quick = sine(50);
    quick.rate = 22_050;
    quick.root = 72;
    let wavs = [sine(109), wav(noise(7, 9000), (2000, 8000)), steady(), wav(noise(9, 3000), (0, 0)), quick, wav(vec![900; 480], (10, 400)), wav(vec![900; 480], (10, 400)), wav(noise(11, 30_000), (5, 900)), wav(noise(13, 4000), (3000, 4090))];
    let looped = (54, 1);
    let velocity = |low: u8, high: u8| (44, keys(low, high));
    let instruments = [
        Set { all: Z { gens: vec![(38, 1200), looped], mods: vec![(0x0502, 48, 480, 0, 0)] }, zones: vec![(0, z(&[(43, keys(0, 63))])), (4, z(&[(43, keys(64, 127)), (51, 12)]))] },
        set(vec![(1, z(&[looped, velocity(0, 90), (0, 300), (2, 70), (17, -500)])), (2, z(&[velocity(91, 127), (1, 60), looped, (8, 9000)]))]),
        set((35..60u8).map(|k| (3, z(&[(43, keys(k, k)), (52, i32::from(k)), (0, i32::from(k) * 10)]))).collect()),
        set(vec![(7, z(&[looped]))]),
        set(vec![(5, z(&[looped, (43, keys(0, 60))])), (6, z(&[looped, (43, keys(61, 127))])), (8, z(&[looped, (12, 0), (1, 200)]))]),
    ];
    let presets = vec![
        (0, 0, set(vec![(0, Z::default())])),
        (0, 5, Set { all: Z { gens: vec![(48, 60)], mods: vec![(0x0081, 5, 100, 0, 0)] }, zones: vec![(0, z(&[(43, keys(0, 80))])), (1, z(&[(52, 7)]))] }),
        (8, 5, set(vec![(1, z(&[(51, -12)]))])),
        (0, 30, set(vec![(4, Z::default())])),
        (128, 0, set(vec![(2, Z::default())])),
        (0, 99, set(vec![(3, Z::default()), (0, Z::default())])),
    ];
    let mut bytes = file(&wavs, &instruments, presets);
    // The first noise is the left of a pair, whose right no zone has.
    let at = bytes.windows(4).rposition(|w| w == b"shdr").unwrap() + 8;
    bytes[at + 46 + 42..at + 46 + 46].copy_from_slice(&[3, 0, 4, 0]);
    bytes[at + 3 * 46 + 42..at + 3 * 46 + 46].copy_from_slice(&[1, 0, 2, 0]);
    bytes
}

/// The same SoundFont with a third byte to each sample.
pub fn with_low(bytes: &[u8]) -> Vec<u8> {
    let places = super::super::Places::find(&mut std::io::Cursor::new(bytes)).unwrap().unwrap();
    let low: Vec<u8> = (0..places.count()).map(|i| (i * 37 % 251) as u8).collect();
    let extra = chunk(b"sm24", &low);
    let at = places.samples.end as usize;
    let mut out = [&bytes[..at], &extra, &bytes[at..]].concat();
    for size_at in [4, places.samples.start as usize - 16] {
        let size = u32::from_le_bytes(out[size_at..size_at + 4].try_into().unwrap()) + extra.len() as u32;
        out[size_at..size_at + 4].copy_from_slice(&size.to_le_bytes());
    }
    out
}

/// Two SoundFonts playing a sound on every few keys at three velocities, with the wheel turned: whether every sample
/// made is the same.
pub fn sound_alike(a: &Arc<Bank>, b: &Arc<Bank>, sound: (u16, u8)) -> bool {
    let song = SongData {
        beat: 480,
        notes: (0..60u32).map(|i| NoteData { part: 0, key: (24 + i * 7 % 80) as u8, velocity: [40, 90, 127][i as usize % 3], start: i * 60, length: 200 }).collect(),
        controls: vec![ControlData { part: 0, tick: 900, control: Control::Controller(1, 100) }],
        end: 4800,
        ..Default::default()
    };
    let hear = |bank: &Arc<Bank>| {
        let (mut engine, mut remote) = remote::engine(vec![crate::midi_play::sounds::one(Some(bank), sound.0, sound.1)], RATE);
        remote.set_song(&song);
        remote.play();
        let mut out = Vec::new();
        for _ in 0..500 {
            let (mut left, mut right) = ([0.0; 480], [0.0; 480]);
            engine.render(&mut left, &mut right);
            out.extend(left.into_iter().chain(right));
        }
        out
    };
    let (a, b) = (hear(a), hear(b));
    assert!(a.iter().any(|v| v.abs() > 0.001), "{sound:?} is silent");
    a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits())
}
