use super::*;
use crate::autodj::{plan, Mode, Track};
use crate::autodj_made::{self as made, Song};
use crate::autodj_store::Curve;
use std::sync::OnceLock;

struct Songs {
    /// A minor, 128 BPM: phrases of 16 bars, an outro to leave from.
    a: Analysis,
    /// E minor (9A, next to A's 8A), 126 BPM.
    b: Analysis,
    /// F sharp major (2B, as far from A's key as a key gets), 127 BPM.
    c: Analysis,
    /// A minor, loud to the very end.
    d: Analysis,
    /// E minor, whose first 64 bars are very quiet.
    e: Analysis,
    dir: std::path::PathBuf,
}

fn song(bpm: f64, tonic: usize, minor: bool, sections: Vec<(usize, f32)>) -> Song {
    Song { bpm, tonic, minor, sections, lead_in: 0.4 }
}

fn songs() -> &'static Songs {
    static SONGS: OnceLock<Songs> = OnceLock::new();
    SONGS.get_or_init(|| {
        let dir = made::folder("choose");
        let shape = vec![(16, 0.3), (32, 1.0), (16, 0.25), (16, 1.0), (16, 0.3)];
        let make = |name: &str, s: Song| {
            let mut a = made::analysed(&dir, name, &s.render());
            // The made sounds are mastered as music is: their loudness is as the tests say.
            a.loudness.integrated = crate::autodj_store::Sure::new(-14.0, 90);
            a.loudness.true_peak = crate::autodj_store::Sure::new(-1.0, 90);
            // Nobody sings in them: the voices are laid on by the tests that want them.
            a.later.vocals = Curve::default();
            a.later.vocal_confidence = 0;
            a
        };
        Songs {
            a: make("a.wav", song(128.0, 9, true, shape.clone())),
            b: make("b.wav", song(126.0, 4, true, shape.clone())),
            c: make("c.wav", song(127.0, 6, false, shape)),
            d: make("d.wav", song(128.0, 9, true, vec![(16, 0.3), (32, 1.0), (48, 1.0)])),
            e: make("e.wav", song(126.0, 4, true, vec![(64, 0.15), (32, 0.9)])),
            dir,
        }
    })
}

fn club() -> Choice {
    Choice { mode: Mode::Club, ..Choice::default() }
}

fn make_plan(choice: &Choice, out: &Analysis, inc: &Analysis) -> Plan {
    plan(choice, Track { analysis: Some(out), seconds: None }, Track { analysis: Some(inc), seconds: None }, true).expect("a plan")
}

#[test]
fn the_made_songs_are_heard_as_they_were_made() {
    let s = songs();
    for (name, a, key, bpm) in [("a", &s.a, Camelot { number: 8, minor: true }, 128.0), ("b", &s.b, Camelot { number: 9, minor: true }, 126.0), ("c", &s.c, Camelot { number: 2, minor: false }, 127.0)] {
        assert_eq!(a.key_overall().map(|k| k.0), Some(key), "{name}: {:?}", a.later.keys);
        let grid = Grid::of(a).expect("a grid");
        println!("CHOOSEFIGURES {name}: grid confidence {} bars {} (confidence {}), tempo confidence {}", grid.confidence, grid.bars.len(), grid.bars_confidence, grid.bpm_confidence);
        assert!((grid.bpm - bpm).abs() < 0.6 && grid.confidence >= 60 && !grid.bars.is_empty(), "{name}: {:.2} BPM, confidence {}", grid.bpm, grid.confidence);
        let phrases = phrases_of(a);
        assert!(phrases.len() >= 4 && phrases.iter().all(|p| p.bars == 16), "{name}: {phrases:?}");
        println!("CHOOSEFIGURES {name}: key {} ({}%), {:.2} BPM, {} phrases of 16 bars at {}%, sections {:?}", key.name(), a.key_overall().map_or(0, |k| k.1), grid.bpm, phrases.len(), phrases[0].confidence, a.later.sections.marks.iter().map(|m| (m.what.as_str(), m.at.round())).collect::<Vec<_>>());
    }
}

#[test]
fn club_plays_a_long_blend_from_a_phrase_to_a_phrase_when_everything_fits() {
    let s = songs();
    let smooth = make_plan(&Choice { mode: Mode::Smooth, ..Choice::default() }, &s.a, &s.b);
    println!("CHOOSEFIGURES smooth {smooth:?}; chooser {:?}", choose(&club(), smooth, &s.a, &s.b, s.a.silence.length, 1.0));
    let started = std::time::Instant::now();
    let p = make_plan(&club(), &s.a, &s.b);
    let took = started.elapsed();
    let why = p.why.expect("the chooser made it");
    println!("CHOOSEFIGURES a to b: {why:?}; mix at {:.2}, out end {:.2}, in start {:.2}; chosen in {took:?}", p.mix_at, p.out_end, p.in_start);
    assert_eq!(why.pick, Pick::Long, "{why:?}");
    assert!(why.bars == 16 || why.bars == 32, "{why:?}");
    assert!(why.on_phrase && why.rhythm.unwrap() >= 60 && why.key.unwrap() >= 85 && why.energy.unwrap() >= 85 && why.quality.unwrap() >= 85, "{why:?}");
    assert_eq!(why.vocals, None, "not known until the vocal analysis");
    // It leaves on a phrase of A's and comes in on a bar of B's (its first phrase from where its sound starts).
    assert!(phrases_of(&s.a).iter().any(|ph| (ph.at - p.mix_at).abs() < 0.05), "mix at {} is not a phrase boundary of a", p.mix_at);
    assert!(Grid::of(&s.b).unwrap().bars.iter().any(|b| (b - p.in_start).abs() < 0.05));
    assert!(p.in_start < 5.0, "it comes in at the start of b, not part way: {}", p.in_start);
    assert!(p.beat.is_some_and(|b| b.bars && (b.speed - 1.0).abs() <= 0.06));
    assert!(p.out_end <= s.a.sound_end().value + 0.1 && p.kind == Kind::Crossfade && p.fade_out);
    assert!((p.out_end - p.mix_at) > 20.0, "a long blend, {} s", p.out_end - p.mix_at);
    assert!(took < std::time::Duration::from_millis(200), "the planner can afford it: {took:?}");
    // Smooth and DJ never make such a plan.
    assert!(make_plan(&Choice { mode: Mode::Dj, ..Choice::default() }, &s.a, &s.b).why.is_none());
}

#[test]
fn keys_that_clash_are_not_blended_for_long_and_the_fall_back_says_so() {
    let s = songs();
    let p = make_plan(&club(), &s.a, &s.c);
    let why = p.why.expect("the fall back is explained");
    println!("CHOOSEFIGURES a to c (clashing keys): {why:?}; beat {:?}", p.beat);
    assert_eq!(why.pick, Pick::Dj, "DJ's blend, which does not mind keys, is the next best: {why:?}");
    assert!(p.beat.is_some() && why.tried > 0);
    assert_eq!(why.held, Some(Held::Key), "the best blend was turned down for the clash: {why:?}");
    assert_eq!(why.keys.map(|k| (k.0.name(), k.1.name())), Some(("8A".to_string(), "2B".to_string())));
    let words = crate::autodj_tab::why_text(&p).unwrap();
    assert!(words.contains("DJ's blend") && words.contains("keys clash (8A into 2B)"), "{words}");
}

#[test]
fn two_voices_at_once_are_not_blended() {
    let s = songs();
    let (mut a, mut b) = (s.a.clone(), s.b.clone());
    assert_eq!(vocal_at(&a, 10.0), None, "unknown until the vocals are analysed");
    let singing = |a: &Analysis| Curve { version: crate::autodj_vocal::VERSION, step: 0.5, values: vec![1.0; (a.silence.length * 2.0) as usize + 4] };
    a.later.vocals = singing(&a);
    a.later.vocal_confidence = 70;
    // One track's voice alone is no clash (and the other's being unknown is no clash either).
    let alone = make_plan(&club(), &a, &b);
    assert_eq!(alone.why.map(|w| w.pick), Some(Pick::Long), "{:?}", alone.why);
    assert_eq!(alone.why.unwrap().vocals, None);
    b.later.vocals = singing(&b);
    b.later.vocal_confidence = 70;
    assert_eq!(vocal_at(&b, 10.0), Some(1.0));
    let both = make_plan(&club(), &a, &b);
    println!("CHOOSEFIGURES both singing throughout: {:?}", both.why);
    assert_ne!(both.why.map(|w| w.pick), Some(Pick::Long), "{:?}", both.why);
    // Where one is silent for the blend, it's fine again, and it scores the better for it.
    let mut quiet_in = b.clone();
    quiet_in.later.vocals.values = vec![0.0; b.later.vocals.values.len()];
    let fine = make_plan(&club(), &a, &quiet_in);
    assert_eq!(fine.why.map(|w| w.pick), Some(Pick::Long));
    assert!(fine.why.unwrap().vocals.unwrap() >= 95, "{:?}", fine.why);
    // The reader is careful with what it is given.
    a.later.vocals.values = vec![f32::NAN, 7.0, -1.0];
    assert_eq!(vocal_at(&a, 0.0), None);
    assert_eq!(vocal_at(&a, 0.5), Some(1.0));
    assert_eq!(vocal_at(&a, 1.0), Some(0.0));
    assert_eq!(vocal_at(&a, 99.0), None);
    assert_eq!(vocal_at(&a, -1.0), None);
}

#[test]
fn a_blend_into_a_much_quieter_start_scores_lower_for_energy_than_one_that_goes_on() {
    let s = songs();
    let goes_on = make_plan(&club(), &s.d, &s.b);
    let drops = make_plan(&club(), &s.d, &s.e);
    println!("CHOOSEFIGURES loud ending into a normal start: {:?}; into a very quiet one: {:?}", goes_on.why, drops.why);
    assert_eq!(goes_on.why.map(|w| w.pick), Some(Pick::Long));
    assert!(goes_on.why.unwrap().energy.unwrap() >= 90);
    // Into the quiet one it may play or may not, but where it plays it does not claim the energy goes on.
    match drops.why {
        Some(w) if w.pick == Pick::Long || w.pick == Pick::Blend => assert!(w.energy.unwrap() < goes_on.why.unwrap().energy.unwrap(), "{w:?}"),
        _ => {}
    }
}

#[test]
fn a_blend_over_a_very_quiet_part_or_with_no_known_tempo_is_left_to_the_fade() {
    let s = songs();
    let mut quiet = s.a.clone();
    let from = (quiet.silence.length - 200.0).max(0.0);
    for (i, v) in quiet.curve.values.iter_mut().enumerate() {
        if i as f64 * quiet.curve.step > from {
            *v = -62.0;
        }
    }
    let p = make_plan(&club(), &quiet, &s.b);
    println!("CHOOSEFIGURES over a very quiet part: {:?}", p.why);
    assert_ne!(p.why.map(|w| w.pick), Some(Pick::Long), "{:?}", p.why);
    // With no beat grid at all it's Smooth's plan, not made up.
    let mut gridless = s.a.clone();
    gridless.later.beats = Default::default();
    gridless.later.bars = Default::default();
    let fade = make_plan(&club(), &gridless, &s.b);
    let smooth = make_plan(&Choice { mode: Mode::Smooth, ..Choice::default() }, &gridless, &s.b);
    assert_eq!((fade.mix_at, fade.out_end, fade.beat, fade.why), (smooth.mix_at, smooth.out_end, None, None));
}

#[test]
fn a_transition_set_by_hand_is_not_the_choosers() {
    let s = songs();
    let mut a = s.a.clone();
    a.set_transition_by_hand(Some(crate::autodj_store::Hand { kind: Kind::Crossfade, length: 5.0, at: Some(100.0) }));
    let p = make_plan(&club(), &a, &s.b);
    assert!(p.why.is_none() && p.beat.is_none() && (p.mix_at - 100.0).abs() < 1e-6, "{p:?}");
}

#[test]
fn the_longest_blend_fits_inside_keep_songs_whole() {
    let s = songs();
    let whole = Choice { whole: true, ..club() };
    let p = make_plan(&whole, &s.a, &s.b);
    let smooth = make_plan(&Choice { mode: Mode::Smooth, whole: true, ..Choice::default() }, &s.a, &s.b);
    println!("CHOOSEFIGURES keep songs whole: {:?}; mix {:.1} to {:.1} (smooth {:.1} to {:.1})", p.why.map(|w| w.pick), p.mix_at, p.out_end, smooth.mix_at, smooth.out_end);
    assert!(p.mix_at >= smooth.mix_at - 1e-6 && p.out_end <= smooth.out_end + 0.1, "{p:?} against {smooth:?}");
}

#[test]
fn club_is_a_mode_that_is_kept_and_named() {
    assert_eq!(Mode::from_word("club"), Some(Mode::Club));
    assert!(Mode::ALL.contains(&Mode::Club) && !Mode::Club.label().is_empty() && !Mode::Club.about().is_empty());
    let mut choices = crate::autodj::Choices::default();
    let list = crate::limamp::ListRef::Own("club night".into());
    choices.set(&list, Choice { mode: Mode::Club, tempo: 10.0, ..Choice::default() });
    assert_eq!(crate::autodj::Choices::from_text(&choices.to_text()).of(&list).mode, Mode::Club);
}

#[test]
fn a_club_transition_rendered_starts_on_a_phrase_with_the_beats_lined_up() {
    let s = songs();
    let (fa, fb) = (made::wav_file_on(&s.dir, "left.wav", &song(128.0, 9, true, vec![(16, 0.3), (32, 1.0), (16, 0.25), (16, 1.0), (16, 0.3)]).render(), [1.0, 0.0]), made::wav_file_on(&s.dir, "right.wav", &song(126.0, 4, true, vec![(16, 0.3), (32, 1.0), (16, 0.25), (16, 1.0), (16, 0.3)]).render(), [0.0, 1.0]));
    let (a, b) = (made::analysed_file(&fa), made::analysed_file(&fb));
    let shelf = crate::autodj_store::Shelf::new(None);
    shelf.put(&fa, a.clone());
    shelf.put(&fb, b.clone());
    let choice = Choice { level: false, ..club() };
    let p = make_plan(&choice, &a, &b);
    let why = p.why.expect("chosen");
    assert_eq!(why.pick, Pick::Long, "{why:?}");
    let mut out: Vec<[f32; 2]> = Vec::new();
    let mixed = crate::theme_audio::render_mix(&[fa.clone(), fb.clone()], choice, &crate::theme_audio::real_opener(), &shelf, made::RATE, 400.0, &|| false, &mut |_| {}, &mut |piece| out.extend_from_slice(piece)).expect("mixed");
    if let Some(dir) = std::env::var_os("LIMONITER_TEST_WAV_DIR") {
        let frames: Vec<f32> = out.iter().flat_map(|f| *f).collect();
        let _ = std::fs::write(std::path::Path::new(&dir).join("club-blend.wav"), crate::music_export::wav(&frames, made::RATE));
    }
    println!("CLUBFIGURES plan {p:?}; mixed {:?}", mixed.starts);
    // b is first heard where the plan starts it: the first thing on the right is within a bar of the plan's start (it
    // comes in quietly: its bass is held down until the swap, and its mids open over the first half of the blend).
    let rate = f64::from(made::RATE);
    let right_from = out.iter().position(|f| f[1].abs() > 0.01).map(|i| i as f64 / rate).expect("b is heard");
    let bar = 4.0 * 60.0 / 128.0;
    assert!(right_from >= p.mix_at - 0.05 && right_from - p.mix_at < bar, "b first heard at {right_from} for a plan from {}", p.mix_at);
    // The beats of each side during the middle of the blend, found by the beat tracker on each side alone.
    let (from, to) = (p.mix_at + 0.2 * (p.out_end - p.mix_at), p.mix_at + 0.8 * (p.out_end - p.mix_at));
    let side = |k: usize| {
        let mut meter = crate::autodj_beats::BeatMeter::new(made::RATE);
        let (i, j) = ((from * rate) as usize, (to * rate) as usize);
        let frames: Vec<f32> = out[i..j].iter().flat_map(|f| [f[k], f[k]]).collect();
        for block in frames.chunks(4096) {
            meter.push(block);
        }
        meter.finish().beats
    };
    let (left, right) = (side(0), side(1));
    assert!(left.len() > 30 && right.len() > 30, "{} and {} beats", left.len(), right.len());
    let near = right.iter().filter(|t| left.iter().any(|l| (*l - **t).abs() < 0.03)).count();
    let offsets: Vec<i32> = right.iter().map(|t| left.iter().map(|l| t - l).min_by(|x, y| x.abs().total_cmp(&y.abs())).unwrap_or(9.0)).map(|d| (d * 1000.0).round() as i32).collect();
    println!("CLUBFIGURES offsets of b's beats from a's (ms): {offsets:?}");
    println!("CLUBFIGURES beats of b within 30 ms of a's: {near} of {} over {:.0} s", right.len(), to - from);
    // (85%, not more: the bass swap takes each side's kick away for half the blend, which the beat tracker on one side
    // alone finds harder; without the swap it was 37 of 39.)
    assert!(near * 100 >= right.len() * 85, "{near} of {}", right.len());
    // And what it first plays of b is a bar of b's, which began as a phrase of a's did: mix_at is a phrase start of a.
    assert!(phrases_of(&a).iter().any(|ph| (ph.at - p.mix_at).abs() < 0.05));
}

#[test]
fn a_rated_transition_is_played_again_or_avoided_as_its_stars_say() {
    let s = songs();
    let mut b = s.b.clone();
    if b.hash.is_empty() {
        b.hash = "b0".repeat(32);
    }
    let same = |x: &Plan, y: &Plan| (x.mix_at - y.mix_at).abs() < 0.05 && (x.in_start - y.in_start).abs() < 0.05 && (x.out_end - y.out_end).abs() < 0.05;
    let first = make_plan(&club(), &s.a, &b);
    assert!(first.why.is_some());
    // One star: that transition isn't played again, and another way of going is found.
    let mut a = s.a.clone();
    a.set_rating(&b.hash, &first, Some(1));
    let other = make_plan(&club(), &a, &b);
    assert!(!same(&first, &other), "{first:?} came again");
    // Three stars leave it to the scores, so it is the same as with none.
    a.set_rating(&b.hash, &first, Some(3));
    assert!(same(&make_plan(&club(), &a, &b), &first));
    // The second way rated five stars and the first two: the second is played from now on.
    a.set_rating(&b.hash, &first, Some(2));
    a.set_rating(&b.hash, &other, Some(5));
    let liked = make_plan(&club(), &a, &b);
    assert!(same(&liked, &other), "{liked:?} against {other:?}");
    // The ratings are of this pair only: going into another track is as it was.
    assert!(same(&make_plan(&club(), &a, &s.d), &make_plan(&club(), &s.a, &s.d)));
}
