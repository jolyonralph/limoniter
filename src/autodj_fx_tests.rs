use super::*;
use crate::autodj_measure::Ending;
use crate::autodj_store::{Analysis, Loudness, Shape, Silence, Sure, Times};

const RATE: u32 = 44_100;

/// A tone's size (its peak) over a stretch, found by correlating with the tone itself.
fn size_of(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let ph = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
        re += f64::from(*v) * w * ph.cos();
        im += f64::from(*v) * w * ph.sin();
    }
    2.0 * (re * re + im * im).sqrt() / (x.len() as f64 * 0.5)
}

fn tone(hz: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * f64::from(RATE)) as usize).map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32).collect()
}

fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|v| [*v, *v]).collect()
}

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks(2).map(|f| f[0]).collect()
}

/// The size a flat-gained or killed equaliser gives a tone, once it has settled.
fn through_eq(hz: f64, gains: [f32; 3]) -> f64 {
    let mut eq = Eq3::new(RATE);
    eq.restart();
    let mut x = stereo(&tone(hz, 1.0));
    eq.run(&mut x, |_| gains);
    let l = left(&x);
    size_of(&l[RATE as usize / 2..], hz)
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}

#[test]
fn a_flat_equaliser_changes_no_tone_but_its_phase() {
    for hz in [60.0, 150.0, 400.0, 1000.0, 3000.0, 8000.0] {
        let size = through_eq(hz, [1.0; 3]);
        assert!((db(size) - db(0.5)).abs() < 0.2, "{hz} Hz is {:.2} dB out", db(size) - db(0.5));
    }
}

#[test]
fn each_band_can_be_held_right_down_without_touching_the_others() {
    // The bass killed: a kick's 60 and 80 Hz are gone (more than 28 dB), a voice's 1 kHz and a hat's 8 kHz stay.
    for hz in [60.0, 80.0] {
        assert!(db(through_eq(hz, [0.0, 1.0, 1.0])) < db(0.5) - 28.0, "{hz} Hz not held down: {:.1} dB", db(through_eq(hz, [0.0, 1.0, 1.0])) - db(0.5));
    }
    for hz in [1000.0, 8000.0] {
        assert!((db(through_eq(hz, [0.0, 1.0, 1.0])) - db(0.5)).abs() < 0.5);
    }
    assert!(db(through_eq(1000.0, [1.0, 0.0, 1.0])) < db(0.5) - 30.0, "mids killed");
    assert!((db(through_eq(60.0, [1.0, 0.0, 1.0])) - db(0.5)).abs() < 1.0, "the bass is left");
    assert!(db(through_eq(10_000.0, [1.0, 1.0, 0.0])) < db(0.5) - 30.0, "highs killed");
    assert!((db(through_eq(1000.0, [1.0, 1.0, 0.0])) - db(0.5)).abs() < 1.0, "the middle is left");
}

#[test]
fn an_equaliser_comes_in_and_goes_out_slowly_and_costs_nothing_while_out() {
    let mut eq = Eq3::new(RATE);
    assert!(eq.idle());
    let mut x = stereo(&tone(1000.0, 0.1));
    let before = x.clone();
    eq.run(&mut x, |_| [1.0; 3]);
    assert_eq!(x, before, "left out, it doesn't touch the sound");
    eq.engage(true);
    assert!(!eq.idle());
    let mut y = stereo(&tone(1000.0, 1.0));
    eq.run(&mut y, |_| [1.0; 3]);
    eq.engage(false);
    let mut z = stereo(&tone(1000.0, 1.0));
    eq.run(&mut z, |_| [1.0; 3]);
    assert!(eq.idle(), "and after a second it has let go");
    assert!(z.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).all(|w| (w[1] - w[0]).abs() < 0.2), "no click either way");
}

#[test]
fn the_bass_swap_never_has_both_basses_in() {
    let moves = Moves { from: 100.0, to: 116.0, swap: 108.0 };
    let (mut together, mut seen_out, mut seen_in) = (0.0f32, false, false);
    let mut t = 99.0;
    while t < 117.0 {
        let (o, i) = (moves.out_gains(t, 1.0), moves.in_gains(t, 1.0));
        together = together.max(o[0].min(i[0]));
        seen_out |= o[0] == 1.0 && i[0] == 0.0;
        seen_in |= o[0] == 0.0 && i[0] == 1.0;
        t += 0.0005;
    }
    assert!(together < 1e-6, "the two basses were in together by {together}");
    assert!(seen_out && seen_in, "one deck's bass, then the other's");
    assert_eq!(moves.in_gains(100.0, 1.0)[0], 0.0, "the incoming bass is held down from the start");
    assert_eq!(moves.out_gains(100.0, 1.0)[0], 1.0);
    assert_eq!(moves.out_gains(107.99, 1.0)[0], 1.0, "and the outgoing one plays until the swap");
    assert!(moves.in_gains(116.0, 1.0).iter().all(|g| *g == 1.0), "everything is open at the end");
}

// ---- Designing a transition ----

fn track(file: &str, length: f64, ending: Ending, bpm: Option<f64>) -> Analysis {
    let mut a = Analysis {
        file: file.to_string(),
        loudness: Loudness { version: 1, integrated: Sure::new(-14.0, 95), blocks: 100, true_peak: Sure::new(-1.0, 95) },
        silence: Silence { version: 1, length, made: false, start: Sure::new(0.0, 90), end: Sure::new(length - 1.0, 90) },
        shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending, ending_at: Sure::new(length - 12.0, 85) },
        ..Analysis::default()
    };
    if let Some(bpm) = bpm {
        let period = 60.0 / bpm;
        let beats: Vec<f64> = (0..).map(|i| 0.3 + i as f64 * period).take_while(|t| *t < length - 1.0).collect();
        a.later.bars = Times { version: 1, at: beats.iter().step_by(4).copied().collect(), confidence: 90 };
        a.later.beats = Times { version: 1, at: beats, confidence: 90 };
        a.later.rhythm.bpm = Sure::new(bpm, 90);
    }
    a
}

fn choice(mode: Mode) -> Choice {
    Choice { mode, ..Choice::default() }
}

fn planned(mode: Mode, out: &Analysis, inc: &Analysis) -> Plan {
    crate::autodj::plan(&choice(mode), crate::autodj::Track { analysis: Some(out), seconds: None }, crate::autodj::Track { analysis: Some(inc), seconds: None }, false).unwrap()
}

#[test]
fn a_beatmatched_transition_swaps_the_bass_on_a_bar_in_its_middle() {
    let (a, b) = (track("a", 200.0, Ending::FadeOut, Some(124.0)), track("b", 200.0, Ending::FadeOut, Some(120.0)));
    let plan = planned(Mode::Dj, &a, &b);
    assert!(plan.beat.is_some());
    let fx = design(&choice(Mode::Dj), &plan, Some(&a), Some(&b), 1.0);
    let moves = fx.moves.expect("beatmatched, so the bass is swapped");
    assert_eq!(fx.effect, None, "the bass swap is all it does");
    let bar = Grid::of(&a).unwrap().bars.iter().any(|x| (x - moves.swap).abs() < 1e-9);
    assert!(bar, "on a bar of the outgoing track");
    let middle = (plan.mix_at + plan.out_end) / 2.0;
    assert!((moves.swap - middle).abs() < 2.1, "swap {} in a blend of {} to {}", moves.swap, plan.mix_at, plan.out_end);
    assert!(moves.swap > plan.mix_at + 1.0 && moves.swap < plan.out_end - 1.0);
    assert_eq!((moves.from, moves.to), (plan.mix_at, plan.out_end));
}

#[test]
fn smooth_radio_album_and_off_never_get_any_of_it() {
    let (a, b) = (track("a", 200.0, Ending::Abrupt, Some(124.0)), track("b", 200.0, Ending::FadeOut, Some(90.0)));
    for mode in [Mode::Off, Mode::Radio, Mode::Smooth, Mode::Album] {
        let plan = planned(mode, &a, &b);
        assert_eq!(design(&choice(mode), &plan, Some(&a), Some(&b), 1.0), Fx::default(), "{mode:?}");
    }
}

#[test]
fn a_natural_ending_a_hand_set_transition_and_unknown_tracks_are_left_alone() {
    let (a, b) = (track("a", 200.0, Ending::Decay, Some(124.0)), track("b", 200.0, Ending::FadeOut, Some(124.0)));
    for mode in [Mode::Dj, Mode::Crazy] {
        // Mixed out before its last sound rings away: the bass swap, but never an effect or a trick on it.
        let plan = planned(mode, &a, &b);
        assert!(plan.beat.is_some(), "{plan:?}");
        let fx = design(&choice(mode), &plan, Some(&a), Some(&b), 1.0);
        assert!(fx.moves.is_some() && fx.effect.is_none(), "{fx:?}");
        assert_eq!(crazy_plan(&choice(mode), plan, &a, &b), None);
        // With Keep songs whole, a decay is never worked on at all.
        let whole = Choice { whole: true, ..choice(mode) };
        let plan = crate::autodj::plan(&whole, crate::autodj::Track { analysis: Some(&a), seconds: None }, crate::autodj::Track { analysis: Some(&b), seconds: None }, false).unwrap();
        assert_eq!(design(&whole, &plan, Some(&a), Some(&b), 1.0), Fx::default(), "a decay kept whole is never worked on");
    }
    let (a, b) = (track("a", 200.0, Ending::Abrupt, Some(124.0)), track("b", 200.0, Ending::FadeOut, Some(80.0)));
    let plan = planned(Mode::Dj, &a, &b);
    assert!(design(&choice(Mode::Dj), &plan, Some(&a), Some(&b), 1.0).effect.is_some());
    assert_eq!(design(&choice(Mode::Dj), &plan, Some(&a), None, 1.0), Fx::default(), "nothing known of the next");
    let mut set = a.clone();
    set.by_hand.push(crate::autodj_store::Hand { kind: crate::autodj::Kind::Crossfade, length: 5.0, at: None }.line());
    let plan = planned(Mode::Dj, &set, &b);
    assert_eq!(design(&choice(Mode::Dj), &plan, Some(&set), Some(&b), 1.0), Fx::default(), "the person's word is used as it is");
}

#[test]
fn an_abrupt_end_with_a_beat_echoes_without_one_it_rings_and_unmatched_songs_sweep() {
    let slow = track("b", 200.0, Ending::FadeOut, Some(80.0));
    let abrupt = track("a", 200.0, Ending::Abrupt, Some(124.0));
    let plan = planned(Mode::Dj, &abrupt, &slow);
    assert!(plan.beat.is_none(), "too far apart to match");
    let fx = design(&choice(Mode::Dj), &plan, Some(&abrupt), Some(&slow), 1.0);
    assert_eq!(fx.effect, Some(Effect::Echo));
    assert!((fx.period - 60.0 / 124.0).abs() < 1e-3 && fx.tail > 2.0 && fx.tail <= 4.0);
    let beatless = track("a", 200.0, Ending::Abrupt, None);
    let plan = planned(Mode::Dj, &beatless, &slow);
    assert_eq!(design(&choice(Mode::Dj), &plan, Some(&beatless), Some(&slow), 1.0).effect, Some(Effect::Reverb));
    let fading = track("a", 200.0, Ending::FadeOut, Some(124.0));
    let plan = planned(Mode::Dj, &fading, &slow);
    assert_eq!(design(&choice(Mode::Dj), &plan, Some(&fading), Some(&slow), 1.0).effect, Some(Effect::Sweep));
}

/// Names of two tracks that Crazy plays this trick between.
fn pair_with(trick: Trick) -> (Analysis, Analysis) {
    for n in 0..2000 {
        let (a, b) = (track(&format!("a{n}.flac"), 200.0, Ending::FadeOut, Some(124.0)), track("b.flac", 200.0, Ending::FadeOut, Some(120.0)));
        if trick_for(&a, &b) == Some(trick) {
            return (a, b);
        }
    }
    panic!("no pair found")
}

#[test]
fn crazy_does_a_trick_on_a_bar_now_and_then_and_dj_the_rest_of_the_time() {
    let mut tricks = 0;
    for n in 0..200 {
        let (a, b) = (track(&format!("song {n}.flac"), 200.0, Ending::FadeOut, Some(124.0)), track("next.flac", 200.0, Ending::FadeOut, Some(120.0)));
        let plan = planned(Mode::Crazy, &a, &b);
        let dj = planned(Mode::Dj, &a, &b);
        if trick_for(&a, &b).is_some() {
            tricks += 1;
            assert_eq!(plan.kind, crate::autodj::Kind::Overlap);
            assert!(!plan.fade_out && plan.fade_in == 0.0, "the new track comes in at full on the beat");
            let g = Grid::of(&a).unwrap();
            assert!(g.bars.iter().any(|x| (x - plan.mix_at).abs() < 1e-9), "on a bar: {}", plan.mix_at);
            assert!(matches!(design(&choice(Mode::Crazy), &plan, Some(&a), Some(&b), 1.0).effect, Some(Effect::Trick(_))));
            assert!(plan.out_end - plan.mix_at <= 2.6);
        } else {
            assert_eq!(plan, dj, "the rest of the time it is DJ");
        }
    }
    assert!((50..=110).contains(&tricks), "about two in five: {tricks} of 200");
    // The same two songs always get the same luck.
    let (a, b) = pair_with(Trick::Brake);
    assert_eq!(trick_for(&a, &b), Some(Trick::Brake));
    assert_eq!(planned(Mode::Crazy, &a, &b), planned(Mode::Crazy, &a, &b));
}

// ---- The effects at work ----

fn plan_for(mix_at: f64, out_end: f64) -> Plan {
    Plan { kind: crate::autodj::Kind::Crossfade, mix_at, out_end, fade_out: true, in_start: 0.0, fade_in: out_end - mix_at, confidence: 90, beat: None, why: None }
}

#[test]
fn echo_repeats_the_last_bar_on_the_beat_and_dies_away() {
    let period = 0.5;
    let (mix_at, out_end) = (0.0, 8.0);
    let fx = Fx { moves: None, effect: Some(Effect::Echo), period, tail: 4.0 };
    let mut rig = Rig::new(&fx, &plan_for(mix_at, out_end), RATE, 1.0, &[]).expect("a rig");
    // One click on each beat of the track going out; only the last bar is sent to the echo.
    let n = (out_end * f64::from(RATE)) as usize;
    let mut a = vec![0.0f32; n * 2];
    for beat in 0..16 {
        a[(beat as f64 * period * f64::from(RATE)) as usize * 2] = 0.8;
    }
    let ga = vec![0.0f32; n];
    let gb = vec![0.0f32; n];
    let b = vec![0.0f32; n * 2];
    let mut mixed = Vec::new();
    rig.mix(&a, &b, &ga, &gb, mix_at, false, &mut mixed);
    // The track has gone (its gain is nothing here, so only the echo is heard). The tail rings on.
    let tail = (4.0 * f64::from(RATE)) as usize;
    let zeros = vec![0.0f32; tail * 2];
    rig.mix(&zeros, &zeros, &vec![0.0; tail], &vec![0.0; tail], out_end, true, &mut mixed);
    assert_eq!(rig.tail_left(), 0);
    // Clicks heard: the echo of the first beat of the last bar (at 6.0) comes back at 6.5, and the repeats of it after.
    let peaks: Vec<(f64, f32)> = mixed.iter().enumerate().filter(|(_, f)| f[0].abs() > 0.02).map(|(i, f)| (i as f64 / f64::from(RATE), f[0].abs())).collect();
    assert!(peaks.iter().all(|(t, _)| *t >= 6.0 + period - 0.002), "nothing is heard before the first repeat: {:?}", peaks.first());
    // Each repeat lands on a beat of the grid.
    let mut starts: Vec<f64> = Vec::new();
    for (t, _) in &peaks {
        if starts.last().is_none_or(|s| t - s > 0.1) {
            starts.push(*t);
        }
    }
    assert!(starts.len() >= 5, "repeats heard: {}", starts.len());
    for s in &starts {
        let off = (s / period).fract().min(1.0 - (s / period).fract()) * period;
        assert!(off < 0.003, "a repeat at {s} is {off} s off the beat");
    }
    // Louder at the first repeat than the last, and quiet by the end of the tail.
    let level = |from: f64, to: f64| peaks.iter().filter(|(t, _)| *t >= from && *t < to).map(|(_, v)| *v).fold(0.0, f32::max);
    assert!(level(6.4, 6.6) > level(8.4, 8.6) && level(8.4, 8.6) > level(10.9, 12.0));
    assert!(level(11.0, 12.0) < 0.05);
}

/// A tone of `hz`, and how many times a second it crosses zero going up, over a stretch.
fn rate_of(x: &[f32]) -> f64 {
    let ups = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    ups as f64 / (x.len() as f64 / f64::from(RATE))
}

fn run_trick(trick: Trick, x: &[f32], seconds: f64) -> Vec<f32> {
    // The first two seconds of the sound have already been played; the trick begins after them.
    let lead = 2 * RATE as usize;
    let recent: Vec<[f32; 2]> = x.as_chunks::<2>().0[..lead].to_vec();
    let x = &x[lead * 2..];
    let fx = Fx { moves: None, effect: Some(Effect::Trick(trick)), period: seconds / trick.beats(), tail: 0.0 };
    let mut plan = plan_for(0.0, seconds);
    plan.fade_out = false;
    plan.fade_in = 0.0;
    let mut rig = Rig::new(&fx, &plan, RATE, 1.0, &recent).expect("a rig");
    let n = x.len() / 2;
    let mut mixed = Vec::new();
    rig.mix(x, &vec![0.0; n * 2], &vec![1.0; n], &vec![0.0; n], 0.0, false, &mut mixed);
    mixed.iter().map(|f| f[0]).collect()
}

#[test]
fn a_brake_slows_the_track_to_a_stop_falling_in_pitch() {
    let x = stereo(&tone(1000.0, 5.0));
    let y = run_trick(Trick::Brake, &x, 2.0);
    let at = |from: f64, to: f64| &y[(from * f64::from(RATE)) as usize..(to * f64::from(RATE)) as usize];
    let (early, middle, late) = (rate_of(at(0.0, 0.3)), rate_of(at(0.8, 1.1)), rate_of(at(1.5, 1.7)));
    assert!(early > 850.0, "starts at its own pitch: {early}");
    assert!(middle < early * 0.65 && late < middle * 0.6, "falls: {early} {middle} {late}");
    assert!(at(2.0, 3.0).iter().all(|v| v.abs() < 1e-6), "and it is stopped");
    assert!(y.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2), "no click");
}

#[test]
fn a_spinback_runs_the_track_backwards_slowing_to_a_stop() {
    // A rising ramp: played backwards it falls.
    let ramp: Vec<f32> = (0..5 * RATE as usize).flat_map(|i| [i as f32 / (5.0 * RATE as f32), i as f32 / (5.0 * RATE as f32)]).collect();
    let y = run_trick(Trick::Spinback, &ramp, 1.2);
    let step = |s: f64| y[(s * f64::from(RATE)) as usize + 1] - y[(s * f64::from(RATE)) as usize];
    assert!(step(0.002) > 0.0, "forwards before the pull");
    assert!(step(0.2) < 0.0 && step(0.4) < 0.0 && step(0.7) < 0.0, "then backwards");
    assert!(y[(0.45 * f64::from(RATE)) as usize] < y[(0.1 * f64::from(RATE)) as usize], "and it has gone back past where it began");
    assert!(y[(1.2 * f64::from(RATE)) as usize..].iter().all(|v| v.abs() < 1e-6), "silent after");
    assert!(y.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05), "no click");
}

#[test]
fn a_scratch_rocks_the_track_back_and_forth_and_comes_back_to_where_it_was() {
    let ramp: Vec<f32> = (0..5 * RATE as usize).flat_map(|i| [i as f32 / (5.0 * RATE as f32), i as f32 / (5.0 * RATE as f32)]).collect();
    let y = run_trick(Trick::Scratch, &ramp, 1.0);
    let falling = y.windows(2).filter(|w| w[1] < w[0]).count();
    assert!(falling > RATE as usize / 8, "it goes backwards for a good while: {falling}");
    // Near its end it's at the track's own place again, so it can be cut cleanly.
    let end = (0.95 * f64::from(RATE)) as usize;
    assert!((y[end] - ramp[(end + 2 * RATE as usize) * 2]).abs() < 0.01, "back where the track is: {} against {}", y[end], ramp[(end + 2 * RATE as usize) * 2]);
    assert!(y.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05), "no click");
}

#[test]
fn a_sweep_filters_the_old_track_down_as_the_new_one_opens_up() {
    let fx = Fx { moves: None, effect: Some(Effect::Sweep), period: 0.5, tail: 0.0 };
    let plan = plan_for(0.0, 8.0);
    let mut rig = Rig::new(&fx, &plan, RATE, 1.0, &[]).expect("a rig");
    let n = 8 * RATE as usize;
    // The old track is a bass and a hiss of a high tone; the new one the same.
    let both: Vec<f32> = (0..n).map(|i| 0.3 * ((i as f32 * 0.0089).sin() + (i as f32 * 0.9).sin())).collect();
    let x = stereo(&both);
    let mut mixed = Vec::new();
    rig.mix(&x, &x, &vec![1.0; n], &vec![1.0; n], 0.0, false, &mut mixed);
    let l: Vec<f32> = mixed.iter().map(|f| f[0]).collect();
    // The high tone (6.2 kHz) of the old track is there at first and gone by the end; the new one's low tone (62 Hz) is
    // held down at first and open by the end. Their sum is what's heard, so look at the tones separately.
    let high = |from: f64| size_of(&l[(from * f64::from(RATE)) as usize..((from + 0.5) * f64::from(RATE)) as usize], 0.9 * f64::from(RATE) / std::f64::consts::TAU);
    let low = |from: f64| size_of(&l[(from * f64::from(RATE)) as usize..((from + 0.5) * f64::from(RATE)) as usize], 0.0089 * f64::from(RATE) / std::f64::consts::TAU);
    assert!(high(0.2) > high(4.0) * 2.0 && high(4.0) > 0.0, "the old high tone is filtered away (while the new one's is opened up, so it is a mix): {} {}", high(0.2), high(4.0));
    assert!(low(0.2) < low(7.0), "the new low tone opens up: {} {}", low(0.2), low(7.0));
    assert!(l.iter().all(|v| v.is_finite()));
}

#[test]
fn a_reverb_tail_rings_on_then_stops_and_is_not_louder_than_what_made_it() {
    let fx = Fx { moves: None, effect: Some(Effect::Reverb), period: 0.0, tail: REVERB_TAIL };
    let mut rig = Rig::new(&fx, &plan_for(0.0, 4.0), RATE, 1.0, &[]).expect("a rig");
    let n = 4 * RATE as usize;
    let x = stereo(&tone(300.0, 4.0));
    let mut mixed = Vec::new();
    rig.mix(&x, &vec![0.0; n * 2], &vec![0.0; n], &vec![0.0; n], 0.0, false, &mut mixed);
    let tail = (REVERB_TAIL * f64::from(RATE)) as usize;
    let z = vec![0.0f32; tail * 2];
    rig.mix(&z, &z, &vec![0.0; tail], &vec![0.0; tail], 4.0, true, &mut mixed);
    let l: Vec<f32> = mixed.iter().map(|f| f[0]).collect();
    let at = |s: f64| l[(s * f64::from(RATE)) as usize..((s + 0.1) * f64::from(RATE)) as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(at(4.1) > 0.01, "it rings on");
    assert!(at(5.6) < at(4.1) && at(5.6) < 0.1, "and dies away");
    assert!(l.iter().all(|v| v.abs() < 0.6), "never louder than the tone that made it");
}
