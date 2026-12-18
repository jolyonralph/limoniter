use super::*;
use crate::autodj_measure::Ending;
use crate::autodj_store::{Loudness, Shape, Silence, Sure};
use std::collections::HashMap;

fn analysed(file: &str, length: f64) -> Analysis {
    Analysis {
        file: file.to_string(),
        loudness: Loudness { version: 1, integrated: Sure::new(-14.0, 95), blocks: 100, true_peak: Sure::new(-1.0, 95) },
        silence: Silence { version: 1, length, made: false, start: Sure::new(0.5, 90), end: Sure::new(length - 1.0, 90) },
        shape: Shape { version: 1, fade_in: Sure::new(0.0, 85), ending: Ending::FadeOut, ending_at: Sure::new(length - 12.0, 85) },
        ..Analysis::default()
    }
}

fn tracks(names: &[&str]) -> Vec<(String, String, String, Option<f64>)> {
    names.iter().map(|n| (format!("/music/{n}.flac"), (*n).to_string(), "Band".to_string(), Some(100.0))).collect()
}

fn smooth() -> Choice {
    Choice { mode: Mode::Smooth, ..Choice::default() }
}

fn model_of(names: &[&str], playing: Option<(&str, f64)>, view: Option<DjView>, choice: Choice, known: &HashMap<String, Analysis>) -> Model {
    let lookup = |f: &str| known.get(f).cloned().map(Arc::new);
    build(Inputs { tracks: tracks(names), playing: playing.map(|(n, p)| (format!("/music/{n}.flac"), p)), view, choice, analysis: &lookup, listen: &|_| crate::autodj_store::Listen::Done, transport_playing: true })
}

fn known(names: &[&str]) -> HashMap<String, Analysis> {
    names.iter().map(|n| (format!("/music/{n}.flac"), analysed(&format!("/music/{n}.flac"), 100.0))).collect()
}

#[test]
fn the_tab_lists_the_playlist_and_follows_the_track_playing() {
    let all = known(&["a", "b", "c"]);
    let first = model_of(&["a", "b", "c"], Some(("a", 12.0)), None, smooth(), &all);
    assert_eq!(first.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["a", "b", "c"], "the list LimAmp plays, in its order");
    assert_eq!(first.current, Some(0));
    assert_eq!(first.links.len(), 2, "a transition between each pair");
    // The track changes: the tab follows, and the decks take turns.
    let second = model_of(&["a", "b", "c"], Some(("b", 3.0)), None, smooth(), &all);
    assert_eq!(second.current, Some(1));
    assert_eq!((first.decks[0].row, first.decks[1].row), (Some(0), Some(1)), "a on deck A with b cued on B");
    assert_eq!((second.decks[1].row, second.decks[0].row), (Some(1), Some(2)), "b on deck B with c cued on A");
    assert!(second.decks[1].audible && !second.decks[0].audible);
    // The counter of the 1970s look reads where the mix is: the tracks before, and how far into this one.
    assert!((second.mix_time - 103.0).abs() < 1e-9, "{}", second.mix_time);
    // Nothing playing: nothing on the decks.
    let none = model_of(&["a", "b"], None, None, smooth(), &all);
    assert_eq!(none.current, None);
    assert!(none.decks.iter().all(|d| d.row.is_none()));
}

#[test]
fn the_transitions_are_planned_as_the_engine_plans_them_and_not_at_all_with_auto_dj_off() {
    let all = known(&["a", "b"]);
    let m = model_of(&["a", "b"], Some(("a", 0.0)), None, smooth(), &all);
    let a = all.values().find(|a| a.file.ends_with("a.flac")).unwrap();
    let b = all.values().find(|a| a.file.ends_with("b.flac")).unwrap();
    let engine = autodj::plan(&smooth(), autodj::Track { analysis: Some(a), seconds: Some(100.0) }, autodj::Track { analysis: Some(b), seconds: None }, true).unwrap();
    assert_eq!(m.links[0].plan, Some(engine));
    assert!(m.links[0].analysed && m.links[0].hand.is_none());
    let off = model_of(&["a", "b"], Some(("a", 0.0)), None, Choice::default(), &all);
    assert!(off.links[0].plan.is_none() && off.next.is_none(), "Auto DJ off plans nothing");
    // Not yet listened to: the transition can't be changed by hand.
    let unknown = model_of(&["a", "b"], Some(("a", 0.0)), None, smooth(), &HashMap::new());
    assert!(!unknown.links[0].analysed);
}

#[test]
fn a_transition_set_by_hand_shows_as_set_and_is_what_the_plan_is() {
    let mut all = known(&["a", "b"]);
    let file = "/music/a.flac".to_string();
    let hand = Hand { kind: Kind::Overlap, length: 3.0, at: Some(80.0) };
    all.get_mut(&file).unwrap().set_transition_by_hand(Some(hand));
    let m = model_of(&["a", "b"], Some(("a", 0.0)), None, smooth(), &all);
    assert_eq!(m.links[0].hand, Some(hand));
    let plan = m.links[0].plan.unwrap();
    assert_eq!((plan.kind, plan.mix_at, plan.fade_out, plan.confidence), (Kind::Overlap, 80.0, false, 100), "{plan:?}");
    // Set back to automatic: the by-hand line goes, the plan is Auto DJ's own again.
    all.get_mut(&file).unwrap().set_transition_by_hand(None);
    assert!(all[&file].by_hand.is_empty());
    let back = model_of(&["a", "b"], Some(("a", 0.0)), None, smooth(), &all);
    assert!(back.links[0].hand.is_none() && back.links[0].plan.unwrap().kind == Kind::Crossfade);
}

#[test]
fn the_crossfader_is_where_the_engine_has_it_and_the_decks_follow_the_transition() {
    let all = known(&["a", "b", "c"]);
    let plan = autodj::Plan { kind: Kind::Crossfade, mix_at: 88.0, out_end: 99.0, fade_out: true, in_start: 0.5, fade_in: 11.0, confidence: 85, beat: None, why: None };
    let view = |progress: f32, deck: u8| DjView {
        fx: Default::default(),
        deck,
        file: "/music/b.flac".into(),
        position: 5.0,
        length: Some(100.0),
        next: None,
        going: Some(("/music/a.flac".into(), plan, progress)),
        out_position: 93.0,
        out_length: Some(100.0),
        crossfader: if deck == 1 { progress } else { 1.0 - progress },
    };
    for progress in [0.0, 0.25, 0.5, 1.0] {
        let m = model_of(&["a", "b", "c"], None, Some(view(progress, 1)), smooth(), &all);
        assert_eq!(m.crossfader, progress, "A to B: from the first deck's side to the second's");
        assert_eq!(m.going, Some(progress));
        assert_eq!((m.decks[0].row, m.decks[1].row), (Some(0), Some(1)));
        assert!(m.decks[0].audible && m.decks[1].audible, "both are heard in a transition");
        assert_eq!(m.decks[0].mix_out, Some((88.0, 99.0)), "the one going out shows where its transition is");
        assert_eq!(m.decks[0].position, 93.0);
        assert!(m.next.is_none(), "no next one while one goes on");
    }
    // The next transition goes B to A: the fader runs the other way.
    let m = model_of(&["a", "b", "c"], None, Some(view(0.75, 0)), smooth(), &all);
    assert!((m.crossfader - 0.25).abs() < 1e-6);
    // Between transitions it rests on the deck playing, with the next one's plan and its countdown.
    let resting = DjView { going: None, next: Some(("/music/c.flac".into(), plan, 83.0)), crossfader: 1.0, ..view(0.0, 1) };
    let m = model_of(&["a", "b", "c"], None, Some(resting), smooth(), &all);
    assert_eq!((m.crossfader, m.going), (1.0, None));
    let next = m.next.expect("coming");
    assert_eq!((next.from, next.seconds), (1, 83.0));
    assert_eq!(m.decks[0].row, Some(2), "c is cued on the other deck");
    assert_eq!(m.decks[1].mix_out, Some((88.0, 99.0)));
    assert!(m.decks[1].mix_in.is_some(), "the mix-in point is where the sound starts");
}

#[test]
fn the_dial_has_seven_stops_and_only_the_built_modes_can_be_chosen() {
    let stops = dial_stops();
    assert_eq!(stops.iter().map(|(n, _)| *n).collect::<Vec<_>>(), ["Off", "Radio", "Smooth", "DJ", "Club", "Album", "Crazy"]);
    assert!(stops.iter().all(|(_, m)| m.is_some()), "every mode's stop works now");
    for mode in Mode::ALL {
        assert_eq!(stops[stop_of(mode)].1, Some(mode));
    }
    // Round the dial, left to right, over 270 degrees.
    assert!((dial_angle(0).to_degrees() + 135.0).abs() < 1e-3 && (dial_angle(6).to_degrees() - 135.0).abs() < 1e-3);
    assert!((dial_angle(3)).abs() < 1e-6, "the middle stop is upright");
    assert!(later_words("Club").contains("Club"));
}

#[test]
fn changing_a_transition_keeps_what_the_person_did_not_change() {
    let crossfade = Hand { kind: Kind::Crossfade, length: 6.0, at: None };
    assert_eq!(with_kind(crossfade, Kind::Gapless).length, 0.0);
    assert_eq!(with_kind(with_kind(crossfade, Kind::Gapless), Kind::Overlap).length, 2.0, "from gapless a usual length");
    assert_eq!(with_kind(crossfade, Kind::Overlap).length, 6.0);
    assert_eq!(with_length(crossfade, 1).length, 6.5);
    assert_eq!(with_length(crossfade, -100).length, LEAST_LENGTH);
    assert_eq!(with_length(crossfade, 1000).length, MOST_LENGTH);
    assert_eq!(with_length(Hand { kind: Kind::Gapless, length: 0.0, at: None }, 3).length, 0.0);
    assert_eq!(with_start(crossfade, 88.0, 1, 100.0).at, Some(89.0));
    assert_eq!(with_start(Hand { at: Some(99.5), ..crossfade }, 88.0, 3, 100.0).at, Some(100.0), "no later than the track ends");
    assert_eq!(with_start(Hand { at: Some(0.5), ..crossfade }, 88.0, -3, 100.0).at, Some(0.0));
    // The start of an editor on Auto DJ's own plan is that plan.
    let link = Link { plan: Some(autodj::Plan { kind: Kind::Overlap, mix_at: 90.0, out_end: 93.5, fade_out: false, in_start: 0.0, fade_in: 0.0, confidence: 70, beat: None, why: None }), hand: None, analysed: true, says: Default::default(), ..Link::default() };
    assert_eq!(hand_of(&link), Hand { kind: Kind::Overlap, length: 3.5, at: None });
    assert_eq!(hand_of(&Link::default()).kind, Kind::Crossfade, "with no plan, a usual crossfade to start from");
}

#[test]
fn the_demo_mix_is_in_the_middle_of_a_transition() {
    let m = demo(smooth());
    assert_eq!(m.rows.len(), 5);
    assert!(m.going.is_some() && m.crossfader > 0.0 && m.crossfader < 1.0);
    assert!(m.decks.iter().all(|d| d.audible && d.row.is_some()));
    assert!(m.links.iter().all(|l| l.plan.is_some()));
}

#[test]
fn every_transition_says_what_it_will_do_and_the_summary_follows_the_mode() {
    // Tracks with no beats found: DJ can only fade, and says so.
    let all = known(&["a", "b", "c"]);
    let dj = model_of(&["a", "b", "c"], None, None, Choice { mode: Mode::Dj, ..Choice::default() }, &all);
    assert!(dj.links[0].says.words.ends_with("no beat was found in a or b"), "{}", dj.links[0].says.words);
    assert_eq!(dj.summary, "DJ: 0 of 2 transitions beatmatched, 2 fade (no beats found)");
    // The same list in Smooth, and with Auto DJ off: the line is for the mode, at once.
    let smooth_model = model_of(&["a", "b", "c"], None, None, smooth(), &all);
    assert_eq!(smooth_model.summary, "Smooth: 2 crossfades");
    assert!(smooth_model.links[1].says.words.starts_with("Crossfade, "), "{}", smooth_model.links[1].says.words);
    let off = model_of(&["a", "b", "c"], None, None, Choice::default(), &all);
    assert!(off.summary.starts_with("Auto DJ is off"), "{}", off.summary);
    assert_eq!(off.links[0].says.fate, crate::autodj_says::Fate::Off);
    // A transition set by hand says so.
    let mut by_hand = known(&["a", "b"]);
    by_hand.get_mut("/music/a.flac").unwrap().set_transition_by_hand(Some(Hand { kind: Kind::Overlap, length: 3.0, at: Some(50.0) }));
    let m = model_of(&["a", "b"], None, None, smooth(), &by_hand);
    assert!(m.links[0].says.words.starts_with("Set by hand: "), "{}", m.links[0].says.words);
    assert!(m.summary.ends_with("1 set by hand"), "{}", m.summary);
}

#[test]
fn each_song_says_how_far_it_is_listened_to_and_the_summary_says_how_many_are() {
    use crate::autodj_store::Listen;
    let all = known(&["a"]);
    let lookup = |f: &str| all.get(f).cloned().map(Arc::new);
    let listen = |f: &str| match f {
        "/music/b.flac" => Listen::Listening(0.4),
        "/music/c.flac" => Listen::Failed,
        "/music/d.flac" => Listen::Waiting,
        _ => Listen::Idle,
    };
    let m = build(Inputs { tracks: tracks(&["a", "b", "c", "d", "e"]), playing: None, view: None, choice: smooth(), analysis: &lookup, listen: &listen, transport_playing: false });
    assert_eq!(m.rows.iter().map(|r| r.listen).collect::<Vec<_>>(), [Listen::Done, Listen::Listening(0.4), Listen::Failed, Listen::Waiting, Listen::Idle]);
    assert_eq!(m.listened, 1);
    assert!(m.summary.ends_with("Analysing 1 of 5 tracks"), "{}", m.summary);
    assert!(m.links[0].says.words.contains("Crossfade"), "{}", m.links[0].says.words);
    assert_eq!(m.links[1].says.fate, crate::autodj_says::Fate::NotYet, "the second isn't listened to, so its transition is a plain one: {:?}", m.links[1].says);
}

#[test]
fn the_demo_mix_has_a_line_for_every_mode_and_says_what_dj_club_and_crazy_do() {
    for mode in [Mode::Radio, Mode::Smooth, Mode::Dj, Mode::Club, Mode::Album, Mode::Crazy] {
        let m = demo(Choice { mode, ..Choice::default() });
        assert_eq!(m.links.len(), 4);
        assert!(m.links.iter().all(|l| !l.says.words.is_empty()), "{mode:?}");
        assert!(m.summary.starts_with(&mode.label()), "{}", m.summary);
    }
    let dj = demo(Choice { mode: Mode::Dj, ..Choice::default() });
    assert!(dj.links[0].says.words.starts_with("Beatmatched blend, "), "{}", dj.links[0].says.words);
}

#[test]
fn the_time_bar_counts_the_mix_with_the_transitions_overlaps_taken_off() {
    let row = |file: &str, seconds: Option<f64>| Row { file: file.into(), title: file.into(), seconds, ..Row::default() };
    let plan = |mix_at: f64, in_start: f64| Plan { kind: Kind::Crossfade, mix_at, out_end: mix_at + 8.0, fade_out: true, in_start, fade_in: 4.0, confidence: 2, beat: None, why: None };
    let link = |p: Option<Plan>| Link { plan: p, ..Link::default() };
    // a is 200 s, into b at 190; b is 300 s, into c at 290; c (100 s) is heard from 2 s, its dead air trimmed. The
    // list's last link (back to the start, when it repeats) is left out of the total.
    let mut m = Model {
        rows: vec![row("a", Some(200.0)), row("b", Some(300.0)), row("c", Some(100.0))],
        links: vec![link(Some(plan(190.0, 0.0))), link(Some(plan(290.0, 2.0))), link(Some(plan(95.0, 0.0)))],
        ..Model::default()
    };
    assert_eq!(m.times(), Times { total: 190.0 + 290.0 + 98.0, left: None, unknown: 0 });
    // Twelve seconds into b, on deck B: what's left is the rest of b to its mix point, then c.
    m.current = Some(1);
    m.decks[1] = DeckModel { row: Some(1), position: 12.0, audible: true, ..DeckModel::default() };
    assert_eq!(m.times().left, Some(290.0 - 12.0 + 98.0));
    // With Auto DJ off there are no plans: the tracks play end to end.
    for l in &mut m.links {
        l.plan = None;
    }
    assert_eq!(m.times(), Times { total: 600.0, left: Some(300.0 - 12.0 + 100.0), unknown: 0 });
    // A track whose length isn't known counts as nothing, and is counted as unknown.
    m.rows[2].seconds = None;
    assert_eq!(m.times().unknown, 1);
    assert_eq!(m.times().total, 500.0);
}

#[test]
fn the_time_bar_shows_hours_minutes_and_seconds() {
    assert_eq!(clock(0.0), "00:00:00");
    assert_eq!(clock(59.6), "00:01:00");
    assert_eq!(clock(3723.0), "01:02:03");
    assert_eq!(clock(100.0 * 3600.0), "100:00:00");
    assert_eq!(clock(-5.0), "00:00:00");
}
