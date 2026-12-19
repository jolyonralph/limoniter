//! The banks here are made by the tests: none of Yamaha's sounds are in Limoniter.

use super::*;
use crate::synth::surprise::listen;

/// A voice with one operator heard, at its loudest, and the name given.
fn plain(name: &str) -> [u8; 155] {
    let mut v = [0; 155];
    for i in 0..6 {
        let o = &mut v[i * 21..i * 21 + 21];
        o[..8].copy_from_slice(&[99, 99, 99, 99, 99, 99, 99, 0]);
        (o[BREAK], o[COARSE], o[TUNING]) = (39, 1, 7);
    }
    v[5 * 21 + OUTPUT] = 99;
    v[PITCH_RATE..PITCH_RATE + 4].fill(99);
    v[PITCH_LEVEL..PITCH_LEVEL + 4].fill(50);
    v[ALGORITHM] = 31;
    (v[KEY_SYNC], v[LFO_SPEED], v[LFO_KEY_SYNC], v[TRANSPOSE]) = (1, 35, 1, 24);
    for (to, from) in v[NAME..].iter_mut().zip(format!("{name:10}").bytes()) {
        *to = from;
    }
    v
}

fn pack(v: &[u8; 155]) -> [u8; 128] {
    let mut b = [0; 128];
    for i in 0..6 {
        let (o, to) = (&v[i * 21..i * 21 + 21], &mut b[i * 17..i * 17 + 17]);
        to[..11].copy_from_slice(&o[..11]);
        to[11] = o[LEFT_CURVE] | o[RIGHT_CURVE] << 2;
        to[12] = o[RATE_SCALING] | o[TUNING] << 3;
        to[13] = o[LFO_TOUCH] | o[VELOCITY] << 2;
        to[14] = o[OUTPUT];
        to[15] = o[FIXED_PITCH] | o[COARSE] << 1;
        to[16] = o[FINE_PITCH];
    }
    b[102..110].copy_from_slice(&v[126..134]);
    b[110] = v[ALGORITHM];
    b[111] = v[FEEDBACK] | v[KEY_SYNC] << 3;
    b[112..116].copy_from_slice(&v[137..141]);
    b[116] = v[LFO_KEY_SYNC] | v[LFO_SHAPE] << 1 | v[PITCH_TOUCH] << 4;
    b[117..].copy_from_slice(&v[144..]);
    b
}

fn dump(kind: u8, data: &[u8]) -> Vec<u8> {
    let sum = data.iter().fold(0u8, |s, b| s.wrapping_add(*b)).wrapping_neg() & 127;
    let mut out = vec![0xF0, 0x43, 0x00, kind, (data.len() >> 7) as u8, (data.len() & 127) as u8];
    out.extend(data);
    out.extend([sum, 0xF7]);
    out
}

fn one(v: &[u8; 155]) -> Vec<u8> {
    dump(0, v)
}

/// A bank of 32 made-up voices, for this and for the window's tests and pictures.
pub fn bank() -> Vec<u8> {
    dump(9, &(0..32).flat_map(|i| pack(&chance(i, &format!("MADE UP {}", i + 1)))).collect::<Vec<u8>>())
}

/// Any voice at all, within what the DX7 allows.
fn chance(seed: u32, name: &str) -> [u8; 155] {
    let mut v = plain(name);
    let mut n = seed.wrapping_mul(2_654_435_761) | 1;
    for (i, v) in v.iter_mut().enumerate().take(NAME) {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let most = if i < PITCH_RATE { OPERATOR_MOST[i % 21] } else { REST_MOST[i - PITCH_RATE] };
        *v = ((n >> 16) % (u32::from(most) + 1)) as u8;
    }
    v
}

fn voice(v: &[u8; 155]) -> (Patch, Vec<String>) {
    read(&one(v), "x").unwrap().voices[0].patch()
}

#[test]
fn a_bank_and_single_voices_say_the_same() {
    let bank = read(&bank(), "mine.syx").unwrap();
    assert_eq!((bank.voices.len(), bank.trouble()), (32, None));
    for (i, found) in bank.voices.iter().enumerate() {
        let name = format!("MADE UP {}", i + 1);
        let single = read(&one(&chance(i as u32, &name)), "x").unwrap();
        assert_eq!((&single.voices[0], found.name()), (found, name));
    }
    // Several in one file, with something else between them.
    let mut file = vec![0, 1, 2];
    file.extend(one(&plain("FIRST")));
    file.extend([0xF0, 0x41, 1, 2, 3, 0xF7]);
    file.extend(one(&plain("SECOND")));
    let names: Vec<String> = read(&file, "x").unwrap().voices.iter().map(Voice::name).collect();
    assert_eq!(names, ["FIRST", "SECOND"]);
}

#[test]
fn a_wrong_checksum_and_a_short_file_are_said() {
    let mut damaged = bank();
    damaged[500] ^= 1;
    let read_ = read(&damaged, "x").unwrap();
    assert!(read_.voices.len() == 32 && read_.trouble().unwrap().contains("checksum"));
    let mut two = one(&plain("WHOLE"));
    two.extend(&bank()[..3000]);
    let read_ = read(&two, "x").unwrap();
    assert!(read_.voices.len() == 1 && read_.trouble().unwrap().contains("cut short"));
    assert!(read(&bank()[..3000], "x").unwrap_err().contains("cut short"));
    for nothing in [&[][..], b"Limoniter", &[0xF0], &[0xF0, 0x43, 0, 9, 0x20, 0], &[0xF0, 0x41, 0x10, 0xF7]] {
        assert!(read(nothing, "x").is_err());
    }
}

#[test]
fn a_damaged_file_never_panics() {
    let whole = bank();
    let mut n = 5u32;
    let mut next = |under: usize| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 8) as usize % under
    };
    for _ in 0..400 {
        let mut bytes = whole.clone();
        for _ in 0..=next(30) {
            let at = next(bytes.len());
            match next(4) {
                0 => bytes.truncate(at.max(1)),
                1 => bytes.insert(at, next(256) as u8),
                _ => bytes[at] = next(128) as u8,
            }
        }
        for voice in read(&bytes, "x").map(|b| b.voices).unwrap_or_default() {
            let (patch, _) = voice.patch();
            assert!(!voice.name().is_empty());
            for (value, s) in patch.values().iter().zip(&SETTINGS) {
                assert!((s.low..=s.high).contains(value));
            }
        }
    }
}

#[test]
fn the_settings_are_the_dx7s() {
    let mut v = plain("TEST");
    // Operator 2, the fifth of the six as they're sent.
    let o = &mut v[4 * 21..5 * 21];
    (o[OUTPUT], o[COARSE], o[FINE_PITCH], o[TUNING]) = (89, 14, 50, 10);
    (o[BREAK], o[LEFT_DEPTH], o[RIGHT_DEPTH], o[LEFT_CURVE], o[RIGHT_CURVE]) = (27, 99, 33, 3, 0);
    o[..8].copy_from_slice(&[90, 50, 20, 60, 99, 80, 40, 0]);
    // Operator 3 is 100 hertz and a bit, whatever the key.
    let o = &mut v[3 * 21..4 * 21];
    (o[OUTPUT], o[FIXED_PITCH], o[COARSE], o[FINE_PITCH]) = (50, 1, 2, 30);
    (v[ALGORITHM], v[FEEDBACK], v[TRANSPOSE]) = (0, 7, 12);
    let (p, missed) = voice(&v);
    assert!(missed.is_empty(), "{missed:?}");
    let near = |place: usize, value: f32| assert!((p.get(place) - value).abs() < value.abs() * 0.01 + 0.001, "{}: {} and not {value}", name(place), p.get(place));
    // Ten steps of three quarters of a decibel down.
    near(op(1, LEVEL), 10f32.powf(-7.526 / 20.0));
    near(op(0, LEVEL), 1.0);
    near(op(1, RATIO), 21.0);
    near(op(1, FINE), 3.0);
    near(op(1, KEY_POINT), 48.0);
    near(op(1, KEY_BELOW), 24.0);
    near(op(1, KEY_ABOVE), -8.0);
    for (i, value) in [90.0, 50.0, 20.0, 60.0, 99.0, 80.0, 40.0, 0.0].into_iter().enumerate() {
        near(op_envelope(1, RATE_1 + i), value);
    }
    assert_eq!((p.get(op(2, FIXED)), p.get(op(1, FIXED))), (1.0, 0.0));
    near(op(2, HERTZ), 199.5);
    near(joins(1, 0), DEEPEST);
    near(joins(5, 5), DEEPEST / 2.0);
    assert_eq!((p.get(op(0, HEARD)), p.get(op(1, HEARD)), p.get(op(2, HEARD))), (0.5, 0.0, 0.5));
    near(TUNE, -12.0);
}

#[test]
fn a_voice_is_heard_at_its_pitch() {
    let (p, _) = voice(&plain("SINE"));
    let heard = listen(&p, 60);
    assert!(heard.loud > 0.01 && heard.out_of_tune.unwrap().abs() < 0.02 && heard.shrill < 1e-4, "{heard:?}");
    // Pushed by another it's brighter, and by itself at its most, brighter still but with a pitch.
    let mut v = plain("PUSHED");
    v[ALGORITHM] = 0;
    v[4 * 21 + OUTPUT] = 80;
    let mid = |v: &[u8; 155]| {
        let (patch, _) = voice(v);
        patch.get(op(1, LEVEL)) * patch.get(joins(1, 0))
    };
    // The DX7's own figures for an output of 80 and of 99: an index of 2.4 or so, and 13.
    assert!((2.2..2.7).contains(&mid(&v)), "{}", mid(&v));
    v[4 * 21 + OUTPUT] = 99;
    assert!((12.0..13.2).contains(&mid(&v)));
}

#[test]
fn a_pitch_envelope_goes_where_it_says() {
    let mut v = plain("SWOOP");
    v[PITCH_LEVEL..PITCH_LEVEL + 4].copy_from_slice(&[50, 50, 50, 18]);
    v[PITCH_RATE..PITCH_RATE + 4].copy_from_slice(&[99, 99, 99, 99]);
    let (p, _) = voice(&v);
    // It begins an octave down, and comes to the pitch as played.
    let semitones = |level: usize| p.get(PITCH_DEPTH) * (p.get(pitch_envelope(level)) / 99.0 - p.get(PITCH_CENTRE));
    assert!((semitones(LEVEL_4) + 12.0).abs() < 0.01 && semitones(LEVEL_1).abs() < 0.01);
    assert!(listen(&p, 60).out_of_tune.unwrap().abs() < 0.05);
    v[PITCH_LEVEL] = 99;
    v[PITCH_LEVEL + 3] = 0;
    assert!(voice(&v).1[0].contains("four octaves"));
}

#[test]
fn what_cant_be_matched_is_said() {
    let mut v = plain("ODD");
    v[KEY_SYNC] = 0;
    let o = &mut v[5 * 21..];
    (o[VELOCITY], o[RIGHT_CURVE], o[RIGHT_DEPTH]) = (7, 1, 50);
    assert_eq!(voice(&v).1.len(), 3);
    // An operator that makes nothing has nothing to miss.
    v[5 * 21 + OUTPUT] = 0;
    assert_eq!(voice(&v).1.len(), 1);
}

#[test]
fn the_slow_wave_shakes_the_pitch_and_the_level() {
    let mut v = plain("SHAKE");
    (v[LFO_PITCH], v[PITCH_TOUCH], v[LFO_LEVEL], v[LFO_SHAPE]) = (99, 7, 50, 4);
    v[5 * 21 + LFO_TOUCH] = 3;
    let (p, _) = voice(&v);
    assert!((5.5..6.5).contains(&p.get(lfo(0, LFO_RATE))), "{}", p.get(lfo(0, LFO_RATE)));
    assert_eq!(p.get(lfo(0, LFO_WAVE)), 0.0);
    let routes: Vec<(f32, usize)> = (0..ROUTES).filter(|r| p.get(route(*r, FROM)) == 1.0).map(|r| (p.get(route(r, AMOUNT)), p.get(route(r, TO)) as usize)).collect();
    assert_eq!(routes.len(), 3);
    assert!((routes[1].0 * 96.0 - 12.0).abs() < 0.01 && routes[1].1 == TUNE, "an octave each way");
    // At the top of the slow wave the level is what it was, and it only goes down from there.
    let level = p.get(op(0, LEVEL));
    assert!(routes[2].1 == op(0, LEVEL) && (level + routes[2].0 - 1.0).abs() < 1e-4 && routes[2].0 > 0.1);
}

/// Made-up voices are played to see that none is too loud, or anything but a number.
#[test]
fn any_voice_can_be_played() {
    for seed in 0..24 {
        let (p, _) = voice(&chance(seed, "ANY"));
        let heard = listen(&p, 48);
        assert!(heard.peak.is_finite() && heard.peak <= 1.0, "{seed}: {heard:?}");
    }
}
