//! The analogue synthesizer: its waves, its ladder, and one note at a time.

use super::*;

fn analogue(settings: &[(usize, f32)]) -> Patch {
    let base = [(SYNTH, 1.0), (DRIFT, 0.0), (TOUCHED, 0.0), (CUTOFF, 20_000.0), (amp_envelope(RELEASE), 0.03), (osc(0, O_LEVEL), 1.0)];
    with(Patch::usual(), &[&base, settings].concat())
}

#[test]
fn the_oscillators_are_in_tune_and_have_their_own_harmonics() {
    for key in [28, 69, 100] {
        let sound = left(&analogue(&[]), key, 96_000);
        assert!(cents(frequency(&sound[4096..], hertz(key)), hertz(key)).abs() < 0.2, "{key}");
        assert!(astray(&sound[8192..8192 + 65_536], hertz(key)) < -55.0, "{key}: {}", astray(&sound[8192..8192 + 65_536], hertz(key)));
    }
    let tuned = left(&analogue(&[(osc(0, O_SEMITONES), 12.0), (osc(0, O_FINE), 50.0)]), 57, 96_000);
    assert!(cents(frequency(&tuned[4096..], 440.0 * (50f64 / 1200.0).exp2()), 440.0 * (50f64 / 1200.0).exp2()).abs() < 0.2);
    // A saw has them all, an even pulse the odd ones, and a pulse a quarter wide every one but the fourth. Quiet, so
    // that the ladder rounds nothing.
    let of = |shape: Shape, wide: f32| -> [f64; 5] {
        let s = spectrum(&left(&analogue(&[(osc(0, O_WAVE), shape as usize as f32), (osc(0, O_PULSE), wide), (osc(0, O_LEVEL), 0.05)]), 45, 40_960)[8192..]);
        std::array::from_fn(|h| height(&s, 110.0 * (h + 1) as f64))
    };
    let near = |a: f64, b: f64| (a / b - 1.0).abs() < 0.03;
    let saw = of(Shape::Saw, 0.5);
    assert!((1..5).all(|h| near(saw[0] / saw[h], (h + 1) as f64)), "{saw:?}");
    let square = of(Shape::Pulse, 0.5);
    assert!(square[1] < square[0] * 1e-3 && near(square[0] / square[2], 3.0), "{square:?}");
    let narrow = of(Shape::Pulse, 0.25);
    assert!(narrow[3] < narrow[0] * 1e-3 && narrow[1] > narrow[0] * 0.5, "{narrow:?}");
    let triangle = of(Shape::Triangle, 0.5);
    assert!(near(triangle[0] / triangle[2], 9.0), "{triangle:?}");
}

#[test]
fn the_ladder_takes_24_decibels_an_octave() {
    let loud = |cutoff: f32| {
        let s = spectrum(&left(&analogue(&[(osc(0, O_WAVE), Shape::Sine as usize as f32), (osc(0, O_LEVEL), 0.1), (CUTOFF, cutoff)]), 69, 40_960)[8192..]);
        20.0 * height(&s, 440.0).log10()
    };
    let open = loud(20_000.0);
    // Four stages, each of them 1 / (1 + x²) in power.
    for octaves in 0..4 {
        let x = 2f64.powi(octaves);
        let (got, want) = (loud(440.0 / x as f32) - open, -40.0 * (1.0 + x * x).log10());
        assert!((got - want).abs() < 0.5, "{octaves}: {got} for {want}");
    }
}

#[test]
fn with_all_its_resonance_it_whistles_in_tune_and_no_louder() {
    for key in [48, 60, 84] {
        let patch = analogue(&[(osc(0, O_LEVEL), 0.0), (CUTOFF, 261.626), (FOLLOW, 1.0), (RESONANCE, 1.0)]);
        let sound = left(&patch, key, 48_000 * 4);
        let late = &sound[96_000..96_000 + 65_536];
        assert!((0.05..0.6).contains(&peak(late)), "{key}: {}", peak(late));
        assert!(cents(frequency(late, hertz(key)), hertz(key)).abs() < 12.0, "{key}: {}", cents(frequency(late, hertz(key)), hertz(key)));
    }
    // And with a little less it dies away.
    let quiet = left(&analogue(&[(osc(0, O_LEVEL), 0.0), (CUTOFF, 500.0), (RESONANCE, 0.8)]), 60, 96_000);
    assert!(peak(&quiet[48_000..]) < 1e-3, "{}", peak(&quiet[48_000..]));
}

/// Plays through the engine: a key down, or up, and so many samples after.
fn keys(patch: &Patch, what: &[(u8, bool, usize)]) -> (Vec<Vec<f32>>, usize) {
    let (mut engine, mut remote) = engine(vec![Part::new(fm(patch))], RATE);
    let parts = what
        .iter()
        .map(|(key, down, samples)| {
            assert!(if *down { remote.note_on(0, *key, 100) } else { remote.note_off(0, *key) });
            let (mut l, mut r) = (vec![0f32; *samples], vec![0f32; *samples]);
            engine.render(&mut l, &mut r);
            l
        })
        .collect();
    (parts, engine.sounding())
}

#[test]
fn one_note_at_a_time_goes_back_to_the_key_thats_still_down() {
    for patch in [analogue(&[(MONO, 1.0)]), plain(&[(MONO, 1.0), (op_envelope(0, RELEASE), 0.03)])] {
        let long = 24_000;
        let (parts, left_over) = keys(&patch, &[(57, true, long), (64, true, long), (69, true, long), (64, false, long), (69, false, long), (57, false, long)]);
        for (part, key) in parts.iter().zip([57, 64, 69, 69, 57]) {
            let s = spectrum(&part[4096..4096 + 16_384]);
            assert!(height(&s, hertz(key)) > 0.03, "{key}");
            for other in [57, 64, 69].into_iter().filter(|o| *o != key && (hertz(*o) / hertz(key)).fract() != 0.0) {
                assert!(height(&s, hertz(other)) < height(&s, hertz(key)) * 0.02, "{other} under {key}");
            }
        }
        assert!(peak(&parts[5][12_000..]) < 1e-4 && left_over == 0, "it ends, and holds nothing: {left_over}");
        // Joined with no gap and no click.
        let jump = |s: &[f32]| s.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0f32, f32::max);
        let usual = parts.iter().take(5).map(|p| jump(&p[8000..])).fold(0f32, f32::max);
        assert!(parts.iter().take(5).skip(1).all(|p| jump(&p[..2000]) < usual * 1.6 + 0.0012));
    }
}

#[test]
fn it_ends_with_a_pedal_and_when_everythings_let_go() {
    let patch = analogue(&[(MONO, 1.0), (GLIDE, 0.05)]);
    let (mut engine, mut remote) = engine(vec![Part::new(fm(&patch))], RATE);
    let run = |engine: &mut Engine| {
        let (mut l, mut r) = (vec![0f32; 24_000], vec![0f32; 24_000]);
        engine.render(&mut l, &mut r);
        peak(&l[18_000..])
    };
    remote.control(0, Control::Controller(64, 127));
    [50, 57].into_iter().for_each(|k| assert!(remote.note_on(0, k, 100)));
    assert!(run(&mut engine) > 0.05);
    [50, 57].into_iter().for_each(|k| assert!(remote.note_off(0, k)));
    assert!(run(&mut engine) > 0.05, "the pedal has it");
    remote.control(0, Control::Controller(64, 0));
    assert!(run(&mut engine) < 1e-4 && engine.sounding() == 0);
    [50, 57].into_iter().for_each(|k| assert!(remote.note_on(0, k, 100)));
    run(&mut engine);
    remote.control(0, Control::Controller(123, 0));
    assert!(run(&mut engine) < 1e-4);
}

#[test]
fn a_synced_oscillator_keeps_the_firsts_pitch_and_folds_little_back() {
    for (key, semitones, shape) in [(45, 7.3, Shape::Saw), (57, 17.6, Shape::Saw), (57, 16.4, Shape::Pulse), (69, 11.0, Shape::Triangle)] {
        let patch = analogue(&[(osc(0, O_LEVEL), 0.0), (osc(1, O_LEVEL), 0.3), (osc(1, O_WAVE), shape as usize as f32), (osc(1, O_SEMITONES), semitones), (SYNC, 1.0)]);
        let sound = left(&patch, key, 96_000);
        let late = &sound[8192..8192 + 65_536];
        assert!(peak(late) > 0.03 && peak(late) < 0.9);
        let off = astray(late, hertz(key));
        println!("{key} {shape:?}: {off:.1} dB astray");
        assert!(off < -38.0, "{key} {shape:?}: {off}");
        // Without it, it's nowhere near the first's pitch.
        let free = left(&with(patch, &[(SYNC, 0.0)]), key, 96_000);
        assert!(astray(&free[8192..8192 + 65_536], hertz(key)) > -10.0, "{key} {shape:?}");
    }
}
