use super::*;
use crate::engine::drums::Drums;
use crate::engine::instrument::Part;
use crate::engine::player::Engine;
use crate::engine::remote::{Remote, engine};
use crate::engine::tests::memory_asked;
use crate::fm::{Fm, Quality};

/// A sound with chorus and reverb in it, and the drums.
fn parts() -> Vec<Part> {
    let patch = crate::fm::sounds::patches().iter().max_by(|a, b| a.get(crate::fm::patch::REVERB).total_cmp(&b.get(crate::fm::patch::REVERB))).unwrap().clone();
    vec![Part::new(Fm::new([patch].into(), Quality::Live)), Part::new(Drums::new())]
}

fn kept(rate: u32) -> (Engine, Remote, Arc<Tape>) {
    let (mut engine, remote) = engine(parts(), rate);
    let tape = Arc::new(Tape::new(rate));
    engine.keep(tape.clone());
    (engine, remote, tape)
}

/// Made in blocks of odd sizes, as speakers ask for them.
fn run(engine: &mut Engine, frames: usize) -> [Vec<f32>; 2] {
    let mut out = [vec![0.0; frames], vec![0.0; frames]];
    let [left, right] = &mut out;
    for (l, r) in left.chunks_mut(1731).zip(right.chunks_mut(1731)) {
        engine.render(l, r);
    }
    out
}

fn read(tape: &Tape, from: u64, to: u64) -> [Vec<f32>; 4] {
    let mut sides = Default::default();
    assert!(tape.read(from, to, &mut sides));
    sides
}

#[test]
fn what_is_kept_is_what_was_made_sample_for_sample() {
    let (mut engine, mut remote, tape) = kept(48_000);
    tape.keep_all(true);
    remote.note_on(0, 60, 90);
    remote.note_on(0, 67, 70);
    let mut heard = run(&mut engine, 20_000);
    remote.note_off(0, 60);
    let more = run(&mut engine, 30_000);
    heard.iter_mut().zip(more).for_each(|(a, b)| a.extend(b));
    let loudest = heard.iter().flatten().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!((0.01..0.9).contains(&loudest), "it's under the limiter: {loudest}");
    let [left, right, drums_left, drums_right] = read(&tape, 0, 50_000);
    assert!(left == heard[0] && right == heard[1]);
    assert!(drums_left.iter().chain(&drums_right).all(|s| *s == 0.0));
    let notes: Vec<_> = tape.notes(0);
    assert_eq!(notes, [Noted { at: 0, part: 0, key: 60, on: true }, Noted { at: 0, part: 0, key: 67, on: true }, Noted { at: 20_000, part: 0, key: 60, on: false }]);
}

#[test]
fn drums_are_by_themselves_and_the_tabs_levels_dont_matter() {
    let played = |mixed: bool| {
        let (mut engine, mut remote, tape) = kept(44_100);
        if mixed {
            assert!(remote.level(0, 0.2) && remote.pan(0, -1.0) && remote.mute(1, true) && remote.master_level(0.3));
        }
        remote.note_on(0, 60, 90);
        remote.note_on(1, 38, 110);
        let heard = run(&mut engine, 40_000);
        (read(&tape, 0, 40_000), heard)
    };
    let ((plain, heard), (mixed, _)) = (played(false), played(true));
    assert!(plain == mixed);
    assert!(plain[2].iter().any(|s| s.abs() > 0.01));
    // Together they're what was heard.
    let apart = (0..40_000).map(|i| (plain[0][i] + plain[2][i] - heard[0][i]).abs()).fold(0.0f32, f32::max);
    assert!(apart < 1e-5, "{apart}");
}

#[test]
fn it_holds_half_a_minute_and_long_silences_push_nothing_out() {
    let rate = 8000u32;
    let (mut engine, mut remote, tape) = kept(rate);
    let second = rate as usize;
    remote.note_on(0, 60, 100);
    run(&mut engine, second);
    remote.note_off(0, 60);
    run(&mut engine, 20 * second);
    let quiet = tape.quiet_from().expect("it's died away");
    let written = tape.written();
    assert!(written >= quiet && written - quiet <= u64::from(QUIET * rate) + 2048);
    run(&mut engine, 100 * second);
    assert_eq!((tape.written(), tape.quiet_from()), (written, Some(quiet)), "nobody's playing");
    assert_eq!(read(&tape, 0, 100)[0].len(), 100);
    // While it's being recorded, every silence counts.
    tape.keep_all(true);
    run(&mut engine, 5 * second);
    assert_eq!(tape.written(), written + 5 * u64::from(rate));
    // And round and round.
    remote.note_on(0, 72, 100);
    run(&mut engine, 40 * second);
    assert!(tape.quiet_from().is_none() || tape.quiet_from() > Some(quiet));
    assert!(!tape.read(0, 100, &mut Default::default()), "that's been written over");
    let (from, to) = (tape.oldest(), tape.written());
    assert_eq!(to - from, u64::from(HELD * rate));
    read(&tape, from, to);
}

#[test]
fn another_engine_goes_on_where_the_last_left_off() {
    let (mut engine, mut remote, tape) = kept(48_000);
    remote.note_on(0, 60, 100);
    run(&mut engine, 5000);
    drop((engine, remote));
    let (mut engine, mut remote) = crate::engine::remote::engine(parts(), 48_000);
    engine.keep(tape.clone());
    remote.note_on(0, 62, 100);
    run(&mut engine, 5000);
    assert_eq!((tape.written(), tape.notes(1)[0].at, tape.notes(1)[0].key), (10_000, 5000, 62));
}

#[test]
fn keeping_it_neither_allocates_nor_frees() {
    let (mut engine, mut remote, _tape) = kept(48_000);
    let (mut left, mut right) = (vec![0.0; 3000], vec![0.0; 3000]);
    for round in 0..200u8 {
        remote.note_on(round % 2, 36 + round % 40, 100);
        remote.note_off(0, 36 + (round + 30) % 40);
        assert_eq!(memory_asked(|| engine.render(&mut left, &mut right)), 0, "in round {round}");
    }
}
