use super::*;
use crate::engine::player::Engine;
use crate::midi_in::{Inputs, MadeUp};
use crate::synth::{Held, SynthTab};

const RATE: usize = 48_000;

fn tab() -> (SynthTab, Engine) {
    let mut tab = SynthTab::default();
    let engine = tab.playing.test(&Inputs::made_up(&MadeUp::default()));
    (tab, engine)
}

/// Plays on as the window draws, sixty times a second. Gives both sides of what went to the speakers.
fn run(tab: &mut SynthTab, engine: &mut Engine, seconds: f64) -> [Vec<f32>; 2] {
    let mut heard = [Vec::new(), Vec::new()];
    for _ in 0..(seconds * 60.0).round() as usize {
        let (mut left, mut right) = ([0.0; 800], [0.0; 800]);
        engine.render(&mut left, &mut right);
        heard[0].extend(left);
        heard[1].extend(right);
        tab.send();
        tab.acts.clear();
    }
    heard
}

fn state(tab: &SynthTab) -> State {
    tab.playing.recorder.state()
}

#[test]
fn it_waits_for_the_first_note_and_ends_when_the_last_has_died_away() {
    let (mut tab, mut engine) = tab();
    run(&mut tab, &mut engine, 0.5);
    tab.playing.recorder.press();
    run(&mut tab, &mut engine, 3.0);
    assert_eq!(state(&tab), State::Waiting);
    // Another sound chosen isn't heard by itself while it waits.
    tab.choose_ours(1);
    run(&mut tab, &mut engine, 1.0);
    assert_eq!((state(&tab), tab.is_sounding()), (State::Waiting, false));
    tab.press(Held::Mouse, 64, 100);
    let mut heard = run(&mut tab, &mut engine, 1.0);
    assert_eq!(state(&tab), State::Running);
    assert!(tab.playing.recorder.level() > 0.0 && (tab.playing.recorder.seconds() - 1.0).abs() < 0.05);
    // A silence in the middle is kept, however long.
    tab.release(Held::Mouse, 64);
    let more = run(&mut tab, &mut engine, 20.0);
    heard.iter_mut().zip(more).for_each(|(a, b)| a.extend(b));
    tab.press(Held::Mouse, 67, 100);
    let more = run(&mut tab, &mut engine, 0.5);
    heard.iter_mut().zip(more).for_each(|(a, b)| a.extend(b));
    tab.playing.recorder.press();
    let more = run(&mut tab, &mut engine, 0.5);
    heard.iter_mut().zip(more).for_each(|(a, b)| a.extend(b));
    assert_eq!(state(&tab), State::Ending, "the key's still down");
    tab.release(Held::Mouse, 67);
    let more = run(&mut tab, &mut engine, 20.0);
    heard.iter_mut().zip(more).for_each(|(a, b)| a.extend(b));
    assert_eq!(state(&tab), State::Off);
    let take = tab.playing.recorder.taken().unwrap();
    assert!(take.said.is_none());
    let n = take.frames();
    assert!(n > RATE * 22 && n < RATE * 42, "{n}");
    // It's what was heard, from the first sample of the first note, and only nothing's left out at the end.
    let mix = take.mix(1.0);
    for side in 0..2 {
        assert!(mix[side][..n] == heard[side][..n]);
        assert!(heard[side][n..].iter().all(|s| *s == 0.0));
    }
    assert_eq!(take.notes.iter().map(|n| (n.key, n.on)).collect::<Vec<_>>(), [(64, true), (64, false), (67, true), (67, false)]);
    assert_eq!((take.notes[0].at, take.key_in(0, n), take.key_in(RATE * 2, n)), (0, Some(64), Some(67)));
    assert_eq!((take.one_held(0, n), take.one_held(0, RATE * 2)), (None, Some((64, RATE))));
}

#[test]
fn pressed_again_it_ends_at_once_or_gives_up_waiting() {
    let (mut tab, mut engine) = tab();
    tab.playing.recorder.press();
    tab.playing.recorder.press();
    assert_eq!((state(&tab), tab.playing.recorder.taken()), (State::Off, None));
    tab.playing.recorder.press();
    tab.press(Held::Mouse, 60, 100);
    run(&mut tab, &mut engine, 1.0);
    tab.playing.recorder.press();
    tab.playing.recorder.press();
    let take = tab.playing.recorder.taken().unwrap();
    assert_eq!((take.frames(), state(&tab)), (RATE, State::Off));
    // The tab's left while it records: what there was is kept, and it says why it ended.
    tab.playing.recorder.press();
    tab.press(Held::Mouse, 62, 100);
    run(&mut tab, &mut engine, 1.0);
    tab.let_go();
    let take = tab.playing.recorder.taken().unwrap();
    assert!(take.frames() == RATE && take.said.is_some());
}

#[test]
fn the_longest_is_told_of_and_whats_there_is_kept() {
    let (mut tab, mut engine) = tab();
    tab.playing.recorder.press();
    tab.press(Held::Mouse, 60, 100);
    let mut seconds = 0;
    while tab.playing.recorder.is_on() {
        // A slow window, still well within what's held.
        let (mut left, mut right) = (vec![0.0; RATE * 10], vec![0.0; RATE * 10]);
        engine.render(&mut left, &mut right);
        tab.send();
        seconds += 10;
        assert!(seconds <= LONGEST + 10);
    }
    let take = tab.playing.recorder.taken().unwrap();
    assert_eq!(take.frames(), RATE * LONGEST as usize);
    assert!(take.said.unwrap().contains('5'));
    // A window held up for longer than that loses some, and says so.
    tab.playing.recorder.press();
    tab.press(Held::Computer, 62, 100);
    run(&mut tab, &mut engine, 2.0);
    let (mut left, mut right) = (vec![0.0; RATE * 40], vec![0.0; RATE * 40]);
    engine.render(&mut left, &mut right);
    tab.send();
    let take = tab.playing.recorder.taken().unwrap();
    assert!(take.said.is_some() && take.frames() == RATE * 2);
}

#[test]
fn the_last_half_minute_can_be_kept_without_having_pressed_record() {
    let (mut tab, mut engine) = tab();
    run(&mut tab, &mut engine, 1.0);
    assert!(!tab.playing.recorder.has_some() && !tab.playing.recorder.keep_last());
    let mut heard = Vec::new();
    for key in [60, 64, 67] {
        tab.press(Held::Mouse, key, 100);
        heard.extend(run(&mut tab, &mut engine, 0.5)[0].clone());
        tab.release(Held::Mouse, key);
    }
    heard.extend(run(&mut tab, &mut engine, 0.1)[0].clone());
    assert!(tab.playing.recorder.keep_last());
    let take = tab.playing.recorder.taken().unwrap();
    assert!(take.frames() <= heard.len() && take.frames() > heard.len() - 100 && take.mix(1.0)[0][..] == heard[..take.frames()]);
    assert_eq!(take.notes.iter().filter(|n| n.on).count(), 3);
    // Left alone for minutes, it's still there; and another tab's been in front.
    run(&mut tab, &mut engine, 60.0);
    tab.let_go();
    assert!(tab.playing.recorder.keep_last());
    assert_eq!(tab.playing.recorder.taken().unwrap().notes[0].key, 60);
    // Played for longer than that, it's the last half minute.
    let mut engine = tab.playing.test(&Inputs::made_up(&MadeUp::default()));
    for key in 40..80 {
        tab.press(Held::Mouse, key, 100);
        run(&mut tab, &mut engine, 0.9);
        tab.release(Held::Mouse, key);
        run(&mut tab, &mut engine, 0.1);
    }
    assert!(tab.playing.recorder.keep_last());
    let take = tab.playing.recorder.taken().unwrap();
    let held = RATE * Recorder::held() as usize;
    assert!((held - RATE..=held).contains(&take.frames()), "{}", take.frames());
    assert!(take.notes[0].key >= 50 && take.notes.last().unwrap().key == 79);
}

#[test]
fn drums_can_be_left_out_and_are_as_loud_as_they_were_against_the_keys() {
    let (mut tab, mut engine) = tab();
    (tab.mix.level, tab.mix.drum_level) = (0.5, 1.0);
    assert_eq!(tab.drums_to_keys(), 2.0);
    tab.mix.mute = true;
    assert_eq!(tab.drums_to_keys(), 1.0);
    let take = Take { rate: 10, sides: [vec![0.1; 4], vec![0.2; 4], vec![0.25; 4], vec![0.5; 4]], notes: vec![Noted { at: 0, part: DRUMS, key: 38, on: true }], said: None };
    assert_eq!(take.mix(0.0), [vec![0.1; 4], vec![0.2; 4]]);
    assert_eq!(take.mix(2.0), [vec![0.6; 4], vec![1.2; 4]]);
    assert!(take.has_drums() && !take.has_keys() && take.key_in(0, 4).is_none() && take.one_held(0, 4).is_none());
    run(&mut tab, &mut engine, 0.1);
}
