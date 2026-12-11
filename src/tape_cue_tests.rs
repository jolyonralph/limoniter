use super::*;

const RATE: u32 = 44_100;

/// Music that's a tone of `hz` all the way through, at `level`, read from wherever it's asked for.
fn tone(hz: f32, level: f32) -> impl FnMut(f64, usize) -> Vec<[f32; 2]> {
    move |start, frames| {
        (0..frames)
            .map(|i| {
                let t = start + i as f64 / f64::from(RATE);
                let v = ((t * f64::from(hz) * std::f64::consts::TAU).sin() as f32) * level;
                [v, v]
            })
            .collect()
    }
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

#[test]
fn a_clunk_is_short_and_firm_and_no_two_variants_are_the_same() {
    for kind in [Clunk::Engage, Clunk::Release] {
        let sounds: Vec<Vec<f32>> = (0..CLUNK_VARIANTS).map(|v| clunk(kind, v, RATE)).collect();
        for s in &sounds {
            let seconds = s.len() as f32 / RATE as f32;
            let loudest = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            match kind {
                Clunk::Engage => assert!((0.06..=0.12).contains(&seconds) && (loudest - 0.45).abs() < 0.01, "{seconds} s, {loudest}"),
                Clunk::Release => assert!((0.03..=0.08).contains(&seconds) && (loudest - 0.22).abs() < 0.01, "{seconds} s, {loudest}"),
            }
            // It dies away: the last tenth is much quieter than the first.
            let tenth = s.len() / 10;
            assert!(rms(&s[s.len() - tenth..]) < rms(&s[..tenth]) * 0.2);
            assert!(s.last().unwrap().abs() < 0.01, "no click at its end");
        }
        assert!(sounds.windows(2).all(|w| w[0] != w[1]), "the variants differ");
        assert_eq!(clunk(kind, 4, RATE), sounds[1], "and come round again");
    }
    // A release is lighter than an engage.
    assert!(rms(&clunk(Clunk::Release, 0, RATE)) < rms(&clunk(Clunk::Engage, 0, RATE)));
    // Its thump is low: most of its first 30 ms is below a few hundred hertz (its slope is gentle).
    let engage = clunk(Clunk::Engage, 0, RATE);
    let steps: f32 = engage.windows(2).take(RATE as usize / 33).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (RATE as f32 / 33.0);
    assert!(steps < rms(&engage[..RATE as usize / 33]) * 0.6, "{steps}");
}

#[test]
fn clunks_are_mixed_over_the_music_when_they_are_due() {
    let mut effects = Effects::default();
    effects.play(vec![0.5; 10], 0);
    effects.play(vec![0.25; 4], 6);
    let mut out = vec![0.1; 16];
    effects.mix(&mut out);
    assert!((out[0] - 0.6).abs() < 1e-6 && (out[1] - 0.6).abs() < 1e-6, "over what was there");
    assert!((out[12] - 0.85).abs() < 1e-6, "the second from its sixth frame: {}", out[12]);
    assert!(effects.busy());
    let mut more = vec![0.0; 24];
    effects.mix(&mut more);
    assert!((more[0] - 0.75).abs() < 1e-6, "both carry on: {}", more[0]);
    assert!(!effects.busy() && more[8..].iter().all(|s| *s == 0.0), "and then are gone");
}

#[test]
fn a_fragment_is_sped_up_reversed_for_rewind_and_faded_at_its_ends() {
    let window: Vec<[f32; 2]> = (0..400).map(|i| [i as f32 / 400.0; 2]).collect();
    let forward = fragment(&window, 100, false, 10);
    let backward = fragment(&window, 100, true, 10);
    assert_eq!((forward.len(), backward.len()), (100, 100));
    // Four times as fast: each frame is four on in the window.
    assert!((forward[50][0] - 200.0 / 400.0).abs() < 0.01, "{}", forward[50][0]);
    assert!(forward[20..80].windows(2).all(|w| w[1][0] > w[0][0]), "forwards, rising");
    assert!(backward[20..80].windows(2).all(|w| w[1][0] < w[0][0]), "backwards, falling");
    // Faded in and out, so two overlapping ones crossfade.
    assert_eq!(forward[0][0], 0.0);
    assert!(forward[99][0].abs() < 0.03);
    let flat: Vec<[f32; 2]> = vec![[1.0; 2]; 400];
    let (a, b) = (fragment(&flat, 100, false, 10), fragment(&flat, 100, false, 10));
    for k in 0..10 {
        let sum = a[90 + k][0] + b[k][0];
        assert!((sum - 1.0).abs() < 0.16, "the overlap adds to about one: {sum}");
    }
}

/// A cue winding for `seconds`, from `position`, the motor already at speed if `spun`.
fn wind(direction: i8, seconds: f32, position: f64, spun: bool, read: &mut Reader) -> (Cue, Vec<f32>) {
    let mut cue = Cue::new(direction, position, 3600.0, RATE, 7);
    cue.motor_level = 0.0;
    if spun {
        cue.motor = 1.0;
    }
    let mut out = vec![0.0; (seconds * RATE as f32) as usize * 2];
    for chunk in out.chunks_mut(512) {
        cue.render(chunk, read);
    }
    (cue, out)
}

#[test]
fn winding_plays_short_fragments_crossfaded_and_moves_the_tape_22_times_as_fast() {
    // A 400 Hz tone, which sped up three to five times stays in the band.
    let mut music = tone(400.0, 0.8);
    let (cue, out) = wind(1, 1.0, 100.0, true, &mut music);
    // About 22 seconds of tape in one second (the motor's wobble is small).
    assert!((cue.position - 100.0 - 22.0).abs() < 22.0 * 0.03, "{}", cue.position);
    // Fragments of 30 to 70 ms, three to five times as fast at full speed, each from further along the tape.
    assert!(cue.made.len() > 15, "{}", cue.made.len());
    for (frames, speed, _) in &cue.made {
        let ms = *frames as f32 * 1000.0 / RATE as f32;
        assert!((29.0..=71.0).contains(&ms), "{ms} ms");
        assert!((2.9..=5.2).contains(speed), "{speed}×");
    }
    let lengths: Vec<usize> = cue.made.iter().map(|m| m.0).collect();
    assert!(lengths.windows(2).any(|w| w[0] != w[1]), "lengths vary");
    assert!(cue.made.iter().zip(cue.made.iter().skip(1)).all(|(a, b)| b.2 > a.2), "forwards along the tape");
    // Crossfaded: no step between samples bigger than the tone's own steps (with a little room).
    let left: Vec<f32> = out.iter().step_by(2).copied().collect();
    let own_step = (std::f32::consts::TAU * 400.0 * 5.2 / RATE as f32) * 0.8 * CUE_LEVEL;
    let worst = left.windows(2).skip(2000).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst <= own_step * 1.3, "{worst} against {own_step}");
    // About 30% of the music's level, once the filters have settled.
    let ratio = rms(&left[RATE as usize / 4..]) / (0.8 / std::f32::consts::SQRT_2);
    assert!((0.2..=0.4).contains(&ratio), "{ratio}");
}

#[test]
fn rewinding_goes_back_and_plays_its_fragments_backwards() {
    let mut asked = Vec::new();
    let mut music = |start: f64, frames: usize| {
        asked.push(start);
        vec![[0.0f32; 2]; frames]
    };
    let (cue, _) = wind(-1, 0.5, 200.0, true, &mut music);
    assert!((cue.position - (200.0 - 11.0)).abs() < 11.0 * 0.05, "{}", cue.position);
    assert!(asked.windows(2).all(|w| w[1] < w[0]), "each from further back");
    // A rising ramp of music, rewound: each fragment's samples fall.
    let ramp: Vec<[f32; 2]> = (0..1000).map(|i| [i as f32 / 1000.0; 2]).collect();
    let heard = fragment(&ramp, 200, true, 8);
    assert!(heard[10][0] > heard[190][0]);
    // Rewinding to the start stops there, and lets the key up.
    let (cue, _) = wind(-1, 1.0, 5.0, true, &mut |_, frames| vec![[0.0; 2]; frames]);
    assert_eq!(cue.position, 0.0);
    assert!(cue.at_end && !cue.engaged);
}

#[test]
fn the_pitch_rises_as_the_motor_comes_up_to_speed_and_it_runs_down_when_let_go() {
    let mut music = tone(1000.0, 0.5);
    let (mut cue, _) = wind(1, 0.6, 10.0, false, &mut music);
    let speeds: Vec<f32> = cue.made.iter().map(|m| m.1).collect();
    let early: f32 = speeds[..3].iter().sum::<f32>() / 3.0;
    let late: f32 = speeds[speeds.len() - 3..].iter().sum::<f32>() / 3.0;
    assert!(early < 2.0 && late > 2.5, "{early} then {late}");
    assert!(cue.motor > 0.85);
    // Let go: it winds down quickly and is over.
    cue.release();
    let before = cue.position;
    let mut out = vec![0.0; RATE as usize * 2];
    cue.render(&mut out, &mut music);
    assert!(cue.finished());
    assert!(cue.position - before < 22.0 * 0.15, "it coasts only a little: {}", cue.position - before);
    // Rewind's motor sounds different from fast forward's.
    let motor = |direction: i8| {
        let mut cue = Cue::new(direction, 100.0, 3600.0, RATE, 3);
        cue.motor = 1.0;
        let mut out = vec![0.0; 8192];
        cue.render(&mut out, &mut |_, frames| vec![[0.0; 2]; frames]);
        out
    };
    let (rewind, forward) = (motor(-1), motor(1));
    assert!(rms(&rewind) > 0.002 && rms(&forward) > 0.002, "the whir and hiss are there");
    assert!(rms(&rewind) < 0.05, "and quiet");
    let crossings = |s: &[f32]| s.iter().step_by(2).collect::<Vec<_>>().windows(2).filter(|w| (*w[0] < 0.0) != (*w[1] < 0.0)).count();
    assert_ne!(crossings(&rewind), crossings(&forward));
}

#[test]
fn the_cue_sound_is_heard_through_a_band_from_400_hz_to_7_khz() {
    let through = |hz: f32| {
        let mut band = Band::new(RATE);
        let out: Vec<f32> = (0..RATE as usize / 2).map(|i| band.run([(i as f32 / RATE as f32 * hz * std::f32::consts::TAU).sin(); 2])[0]).collect();
        rms(&out[RATE as usize / 8..])
    };
    let middle = (through(1000.0) + through(2000.0) + through(3000.0)) / 3.0;
    assert!(middle > 0.6, "{middle}");
    assert!(through(100.0) < middle * 0.1, "{}", through(100.0));
    assert!(through(12_000.0) < middle * 0.15, "{}", through(12_000.0));
    assert!(through(20_000.0) < through(12_000.0));
}
