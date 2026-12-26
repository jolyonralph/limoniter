//! The sounds that come with it, the simple controls, and everything a player does.

use super::*;

fn quick(settings: &[(usize, f32)]) -> Patch {
    plain(&[(op_envelope(0, RELEASE), 0.02)].into_iter().chain(settings.iter().copied()).collect::<Vec<_>>())
}

fn loud(f: &mut Fm, place: usize, samples: usize) -> f32 {
    let (mut l, mut r) = (vec![0f32; samples], vec![0f32; samples]);
    f.render(place, &mut l, &mut r);
    peak(&l[samples / 2..])
}

#[test]
fn pedals_hold_notes() {
    let mut f = fm(&quick(&[]));
    let down = |f: &mut Fm, number, on| f.control(Control::Controller(number, if on { 127 } else { 0 }));
    down(&mut f, 64, true);
    f.start(0, 60, 100);
    f.release(0);
    assert!(loud(&mut f, 0, 9600) > 0.1);
    down(&mut f, 64, false);
    assert!(loud(&mut f, 0, 9600) < 1e-4);
    // The middle one holds only what was down as it was pressed.
    f.start(0, 60, 100);
    down(&mut f, 66, true);
    f.start(1, 62, 100);
    f.release(0);
    f.release(1);
    assert!(loud(&mut f, 0, 9600) > 0.1 && loud(&mut f, 1, 9600) < 1e-4);
    down(&mut f, 66, false);
    assert!(loud(&mut f, 0, 9600) < 1e-4);
}

#[test]
fn the_wheels_do_what_wheels_do() {
    let bent = |controls: &[Control], by: f64| {
        let mut f = fm(&Patch::default());
        controls.iter().for_each(|c| f.control(*c));
        let want = 440.0 * (by / 1200.0).exp2();
        assert!(cents(frequency(&note(&mut f, (69, 100), 96_000, 0).0, want), want).abs() < 0.05, "{by}");
    };
    bent(&[Control::Bend(4096)], 100.0);
    bent(&[Control::Bend(-2048)], -50.0);
    // A range of one semitone, as a song may ask.
    let range = [(101, 0), (100, 0), (6, 1)].map(|(n, v)| Control::Controller(n, v));
    bent(&[range[0], range[1], range[2], Control::Bend(4096)], 50.0);
    // The volume and the pan.
    let of = |controls: &[(u8, u8)]| {
        let mut f = fm(&Patch::default());
        controls.iter().for_each(|(n, v)| f.control(Control::Controller(*n, *v)));
        let (l, r) = note(&mut f, (69, 100), 4800, 0);
        (peak(&l[2400..]), peak(&r[2400..]))
    };
    assert!((of(&[(7, 50)]).0 - 0.0625).abs() < 1e-3 && (of(&[(11, 0)]).0) < 1e-6);
    assert!(of(&[(10, 0)]).1 < 1e-5 && of(&[(10, 127)]).0 < 1e-5 && of(&[(10, 64)]) == of(&[]));
}

#[test]
fn routes_take_anything_anywhere() {
    let sends = |from: Source, by: Source, to: usize, amount: f32| [(route(2, FROM), from as usize as f32), (route(2, BY), by as usize as f32), (route(2, TO), to as f32), (route(2, AMOUNT), amount)];
    let level = |patch: &Patch, key, velocity, controls: &[Control]| {
        let mut f = fm(patch);
        controls.iter().for_each(|c| f.control(*c));
        f64::from(peak(&note(&mut f, (key, velocity), 9600, 0).0[4800..]))
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.003, "{a} and not {b}");
    near(level(&plain(&sends(Source::Velocity, Source::Nothing, VOLUME, 0.5)), 69, 127, &[]), 0.5);
    near(level(&plain(&sends(Source::Velocity, Source::Nothing, op(0, LEVEL), -1.0)), 69, 64, &[]), 0.25 * (1.0 - 64.0 / 127.0));
    let wheel = plain(&sends(Source::Velocity, Source::Wheel, VOLUME, 0.5));
    near(level(&wheel, 69, 127, &[]), 0.25);
    near(level(&wheel, 69, 127, &[Control::Controller(1, 127)]), 0.5);
    let pressed = plain(&sends(Source::Pressure, Source::Nothing, VOLUME, 0.5));
    near(level(&pressed, 69, 100, &[Control::Pressure(127)]), 0.5);
    near(level(&pressed, 69, 100, &[Control::KeyPressure(69, 127)]), 0.5);
    near(level(&pressed, 69, 100, &[Control::KeyPressure(70, 127)]), 0.25);
    // A tremolo goes up and down as often as its slow wave does.
    let shake = left(&with(plain(&sends(Source::Lfo1, Source::Nothing, VOLUME, 0.4)), &[(lfo(0, LFO_RATE), 10.0)]), 69, 48_000);
    let strong: Vec<f64> = shake.chunks(480).map(rms).collect();
    let middle = strong.iter().sum::<f64>() / strong.len() as f64;
    // It starts on its way up, so the first of the ten isn't seen.
    assert_eq!(strong.windows(2).filter(|w| w[0] < middle && w[1] >= middle).count(), 9);
    // One slow wave's speed by another, and one to a simple control, are heard too.
    for to in [lfo(0, LFO_RATE), BRIGHTNESS, joins(0, 0), op(0, RATIO)] {
        let base = with(plain(&sends(Source::Lfo2, Source::Nothing, to, 0.3)), &[(route(0, FROM), 1.0), (route(0, TO), VOLUME as f32), (route(0, AMOUNT), 0.3)]);
        assert!(left(&base, 60, 24_000) != left(&with(base.clone(), &[(route(2, AMOUNT), 0.0)]), 60, 24_000), "{}", name(to));
    }
}

#[test]
fn a_note_glides_from_the_last() {
    let heard = |settings: &[(usize, f32)], held: bool| {
        let mut f = fm(&quick(settings));
        f.start(0, 57, 100);
        loud(&mut f, 0, 4800);
        if !held {
            f.release(0);
            loud(&mut f, 0, 9600);
        }
        f.start(1, 69, 100);
        let (mut l, mut r) = (vec![0f32; 48_000], vec![0f32; 48_000]);
        f.render(1, &mut l, &mut r);
        // Half way there, and after.
        (frequency(&l[23_000..25_000], 311.0), frequency(&l[40_000..], 440.0))
    };
    let (middle, end) = heard(&[(GLIDE, 1.0)], false);
    assert!(cents(middle, 440.0) < -500.0 && cents(middle, 440.0) > -700.0, "{middle}");
    assert!(cents(end, 440.0) < -10.0);
    assert!(cents(heard(&[(GLIDE, 0.5)], true).1, 440.0).abs() < 0.05);
    let legato = [(GLIDE, 1.0), (LEGATO, 1.0)];
    assert!(cents(heard(&legato, true).0, 440.0) < -500.0);
    assert!(cents(heard(&legato, false).1, 440.0).abs() < 0.05);
}

#[test]
fn choosing_a_sound_leaves_the_notes_sounding_as_they_are() {
    let mut f = Fm::new(Arc::new([plain(&[]), plain(&[(op(0, RATIO), 2.0)])]), Quality::Live);
    f.start(0, 57, 100);
    let run = |f: &mut Fm, place| {
        let (mut l, mut r) = (vec![0f32; 48_000], vec![0f32; 48_000]);
        f.render(place, &mut l, &mut r);
        l
    };
    run(&mut f, 0);
    f.control(choose(1));
    assert!(cents(frequency(&run(&mut f, 0), 220.0), 220.0).abs() < 0.05);
    f.start(1, 57, 100);
    assert!(cents(frequency(&run(&mut f, 1), 440.0), 440.0).abs() < 0.05);
    // The wheel still moves both.
    f.control(Control::Bend(8191));
    run(&mut f, 0);
    assert!((cents(frequency(&run(&mut f, 0), 246.9), 220.0) - 200.0).abs() < 0.5);
    // One that isn't there changes nothing, nor does a keyboard's button.
    f.control(choose(7));
    f.control(Control::Program(0));
    f.start(2, 57, 100);
    assert!(loud(&mut f, 2, 4800) > 0.1);
}

#[test]
fn copies_are_kept_to_what_there_is_room_for() {
    let mut f = fm(&plain(&[(UNISON, 8.0)]));
    for place in 0..SLOTS {
        f.start(place, 40 + (place % 60) as u8, 100);
    }
    let copies: usize = f.voices.iter().map(|v| v.copies).sum();
    assert_eq!(f.desk.stacks, copies);
    assert!(f.voices[0].copies == 8 && f.voices[SLOTS - 1].copies == 1 && copies <= STACKS + SLOTS);
    (0..SLOTS).for_each(|place| assert!(loud(&mut f, place, 960) > 0.01, "{place}"));
    (0..SLOTS).for_each(|place| f.stop(place));
    assert_eq!(f.desk.stacks, 0);
}

/// Plays one note through the engine, held for a while and then let go, and gives both sides.
fn through_the_engine(patch: &Patch, changes: &[(usize, f32)], held: usize, after: usize) -> (Vec<f32>, Vec<f32>, Engine) {
    let (mut engine, mut remote) = engine(vec![Part::new(fm(patch))], RATE);
    changes.iter().for_each(|(s, v)| assert!(remote.control(0, change(*s, *v))));
    remote.note_on(0, 60, 100);
    let (mut l, mut r) = (vec![0f32; held + after], vec![0f32; held + after]);
    engine.render(&mut l[..held], &mut r[..held]);
    remote.note_off(0, 60);
    engine.render(&mut l[held..], &mut r[held..]);
    (l, r, engine)
}

#[test]
fn echoes_come_when_set_and_end() {
    let patch = quick(&[(ECHO, 0.5), (ECHO_TIME, 0.25), (ECHO_AGAIN, 0.5), (ECHO_TONE, 20_000.0)]);
    let (l, _, engine) = through_the_engine(&patch, &[], 2400, 48_000 * 8);
    let at = |ms: usize| f64::from(peak(&l[ms * 48..(ms + 40) * 48]));
    assert!(at(10) > 0.2 && at(150) < 1e-4);
    assert!((at(260) / at(10) - 0.5).abs() < 0.03 && (at(510) / at(10) - 0.25).abs() < 0.03, "{} {} {}", at(10), at(260), at(510));
    assert!(engine.silent(), "it isn't run for ever");

    // Panic stops them, without a click, and what was there doesn't come back.
    let (mut engine, mut remote) = super::engine(vec![Part::new(fm(&patch))], RATE);
    let run = |engine: &mut Engine, n: usize| {
        let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
        engine.render(&mut l, &mut r);
        l
    };
    remote.note_on(0, 45, 100);
    run(&mut engine, 24_000);
    assert!(!engine.silent());
    remote.panic();
    let ending = run(&mut engine, 4800);
    let steps = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(steps(&ending) < 0.02 && peak(&ending[2400..]) < 1e-4, "{} {}", steps(&ending), peak(&ending[2400..]));
    // Nor does changing the instrument while there's an echo click.
    remote.note_on(0, 45, 100);
    run(&mut engine, 24_000);
    remote.set_parts(vec![Part::new(fm(&quick(&[])))]);
    let ending = run(&mut engine, 4800);
    assert!(steps(&ending) < 0.02 && peak(&ending[2400..]) < 1e-4);
    run(&mut engine, 4800);
    remote.tidy();
    assert!(engine.silent());
}

#[test]
fn the_simple_controls_half_way_leave_a_sound_as_it_is() {
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        let as_it_is = left(patch, 55, 12_000);
        // The two places of a knob's 128 that are nearest to half.
        for near in [63.0 / 127.0, 64.0 / 127.0] {
            let all = [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE].map(|c| (c, near));
            assert!(left(&with(patch.clone(), &all), 55, 12_000) == as_it_is, "{}", sound.id);
        }
    }
}

#[test]
fn the_simple_controls_do_what_they_say_to_every_sound() {
    let half = |s: &[f32], part: f32| s.chunks(240).position(|c| peak(c) > peak(s) * part).unwrap_or(0);
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        let id = sound.id;
        let at = |control: usize, value: f32| left(&with(patch.clone(), &[(control, value)]), 52, 48_000);
        let three = |control: usize, what: &dyn Fn(&[f32]) -> f64| [0.0, 0.5, 1.0].map(|v| what(&at(control, v)));
        let bright = three(BRIGHTNESS, &|s| centre(&s[..16_384]));
        assert!(bright[0] < bright[1] * 0.97 && bright[2] > bright[1] * 1.03, "{id} brightness {bright:?}");
        // The bite is in the beginning, and the rest is as it was.
        let start = if half(&at(BITE, 0.5), 0.5) > 4 { 1024 } else { 0 };
        let bite = three(BITE, &|s| centre(&s[start..start + 4096]));
        assert!(bite[0] < bite[1] && bite[2] > bite[1] * 1.03, "{id} bite {bite:?}");
        // Alone, as copies don't meet in the same way twice.
        // One that takes its time gets longer to show it.
        let long = if half(&at(SIMPLE_ATTACK, 0.5), 0.5) > 20 { 192_000 } else { 48_000 };
        let slow = [0.0, 0.5, 1.0].map(|v| half(&left(&with(patch.clone(), &[(SIMPLE_ATTACK, v)]), 52, long), 0.5) as f64);
        assert!(slow[0] <= slow[1] && slow[2] > slow[1] + 5.0, "{id} attack {slow:?}");
        let tail = [0.0, 0.5, 1.0].map(|v| {
            let (l, _) = note(&mut fm(&with(patch.clone(), &[(SIMPLE_RELEASE, v)])), (52, 100), 12_000, 48_000 * 25);
            l[12_000..].iter().rposition(|s| s.abs() > 3e-3).unwrap_or(0)
        });
        assert!(tail[0] < tail[1] && tail[1] < tail[2], "{id} release {tail:?}");
        let wide = [0.0, 0.5, 1.0].map(|v| {
            let (l, r, _) = through_the_engine(patch, &[(WIDTH, v), (SPACE, 0.0), (route(0, AMOUNT), 0.0)], 24_000, 0);
            let side: Vec<f32> = l.iter().zip(&r).map(|(l, r)| l - r).collect();
            rms(&side) / rms(&l)
        });
        // One whose sides have nothing in common already is as wide as can be.
        assert!(wide[0] < 1e-4 && (wide[2] > wide[1] + 0.05 || wide[1] > 1.0), "{id} width {wide:?}");
        let space = [0.0, 0.5, 1.0].map(|v| {
            let (l, _, _) = through_the_engine(&with(patch.clone(), &[(CHORUS, 0.0)]), &[(SPACE, v), (SIMPLE_RELEASE, 0.0)], 24_000, 72_000);
            rms(&l[48_000..])
        });
        assert!(space[0] < space[1].max(1e-5) && space[2] > space[1] * 1.2, "{id} space {space:?}");
    }
}

#[test]
fn the_sounds_are_in_tune_and_as_loud_as_one_another() {
    let mut ids = std::collections::BTreeSet::new();
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        assert!(ids.insert(sound.id) && !sound.name().is_empty());
        for key in [40, 60, 76] {
            let (l, r) = note(&mut fm(patch), (key, 100), 65_536, 48_000 * 12);
            let id = sound.id;
            let best = l.chunks(4800).map(rms).fold(0.0, f64::max);
            assert!((0.05..0.21).contains(&best) && peak(&l).max(peak(&r)) < 0.4, "{id} at {key}: {best}, {}", peak(&l));
            // Its own pitch is there, and stands out from what's a little off it.
            let both: Vec<f32> = l[..65_536].iter().zip(&r).map(|(l, r)| l + r).collect();
            let s = spectrum(&both);
            let within = |from: f64, to: f64| s[(hertz(key) * from * 65_536.0 / 48_000.0) as usize..(hertz(key) * to * 65_536.0 / 48_000.0) as usize].iter().map(|s| s * s).sum::<f64>();
            assert!(within(0.95, 1.05) > 20.0 * (within(0.85, 0.92) + within(1.08, 1.15)), "{id} at {key}");
            assert!(peak(&l[l.len() - 4800..]) < 1e-3, "{id} at {key} ends");
        }
    }
}

#[test]
fn live_and_exported_are_the_same_sound() {
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        let of = |quality| spectrum(&note(&mut Fm::new(Arc::new([patch.clone()]), quality), (64, 100), 32_768, 0).0);
        let (live, export) = (of(Quality::Live), of(Quality::Export));
        let (mut all, mut off) = (0.0, 0.0);
        // What can be heard, to 16,000.
        for (a, b) in live.iter().zip(&export).take(10_900) {
            all += a * a;
            off += (a - b).powi(2);
        }
        let off = 10.0 * (off / all).log10();
        println!("{}: {off:.0} dB between the two", sound.id);
        assert!(off < -30.0, "{}: {off}", sound.id);
    }
}
