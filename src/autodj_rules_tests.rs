use super::*;
use crate::autodj_order::Traits;

fn files(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("/music/rules-{i}.mp3")).collect()
}

/// Tracks that differ only in loudness, one each, so that how they follow each other is a matter of loudness alone.
fn by_energy(es: &[f64]) -> (Vec<String>, Scores) {
    let f = files(es.len());
    let t: Vec<Traits> = es.iter().map(|e| Traits { energy: Some(*e), ..Traits::default() }).collect();
    let s = Scores::from_traits(&f, &t);
    (f, s)
}

fn run(f: &[String], s: &Scores, rules: &Rules) -> (Vec<String>, Vec<String>) {
    let made = crate::autodj_order::suggest_rules(f, s, rules, Duration::from_secs(2));
    (made.new, made.notes)
}

fn at(order: &[String], file: &str) -> usize {
    order.iter().position(|f| f == file).unwrap()
}

fn same_tracks(order: &[String], f: &[String]) {
    let mut sorted = order.to_vec();
    sorted.sort();
    let mut all = f.to_vec();
    all.sort();
    assert_eq!(sorted, all, "the same tracks");
}

#[test]
fn the_search_beats_going_to_the_nearest_track_each_time() {
    // Points on a line (a track's place is its loudness): the nearest-first order strands -21.2 at the end.
    let (f, scores) = by_energy(&[-20.0, -19.0, -21.2, -18.0, -17.0]);
    let pieces = Rules::default().resolve(&f);
    let search = Search::new(5, pieces, &scores, Shape::Steady, vec![None; 5]);
    let mut seq = search.greedy();
    let greedy = search.tracks(&seq);
    assert_eq!(greedy, [0, 1, 3, 4, 2]);
    let before = search.objective(&seq);
    search.improve(&mut seq, Duration::from_secs(2));
    let after = search.objective(&seq);
    println!("RULESFIGURES greedy {before:.3}, improved {after:.3} {:?}", search.tracks(&seq));
    assert!(after < before - 0.1);
    assert_eq!(search.tracks(&seq), [0, 2, 1, 3, 4]);
}

#[test]
fn the_start_and_the_end_stay_where_they_were_put() {
    let (f, scores) = by_energy(&[-20.0, -19.0, -21.2, -18.0, -17.0]);
    let rules = Rules { ends: Ends { start: Some(f[4].clone()), end: Some(f[1].clone()) }, ..Rules::default() };
    let (order, notes) = run(&f, &scores, &rules);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((order.first(), order.last()), (Some(&f[4]), Some(&f[1])), "{order:?}");
    same_tracks(&order, &f);
    // The nearest way between them is by the middle ones in turn: -17, -18, -20, -21.2, -19.
    let best = [[3, 0, 2], [0, 3, 2], [2, 0, 3], [3, 2, 0], [0, 2, 3], [2, 3, 0]].iter().map(|m| [4, m[0], m[1], m[2], 1].windows(2).map(|w| scores.cost(w[0], w[1])).sum::<f64>()).fold(f64::MAX, f64::min);
    let got: f64 = order.iter().map(|x| at(&f, x)).collect::<Vec<_>>().windows(2).map(|w| scores.cost(w[0], w[1])).sum();
    assert!((got - best).abs() < 1e-6, "{got} against {best}");
    // A start or end that isn't in the playlist is ignored: the first track stays first.
    let gone = Rules { ends: Ends { start: Some("/elsewhere".into()), end: Some("/also".into()) }, ..Rules::default() };
    assert_eq!(run(&f, &scores, &gone).0[0], f[0]);
}

#[test]
fn a_track_kept_in_its_place_stays_there_whatever_the_rest_do() {
    let (f, scores) = by_energy(&[-20.0, -10.0, -19.0, -9.0, -18.0, -8.0, -17.0, -7.0]);
    // The loud track 3 would be put with the other loud ones: kept at place 2 (the third), it is.
    let wishes = Wishes::default().with_pin(&f[7], 2, &Ends::default(), 8).unwrap().with_pin(&f[5], 5, &Ends::default(), 8).unwrap();
    let (order, notes) = run(&f, &scores, &Rules { wishes, ..Rules::default() });
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((order[2].as_str(), order[5].as_str()), (f[7].as_str(), f[5].as_str()), "{order:?}");
    assert_eq!(order[0], f[0], "the first stays first as ever");
    same_tracks(&order, &f);
    // The order is better than the playlist's own where the rules allow.
    let cost = |o: &[String]| o.windows(2).map(|w| scores.cost(at(&f, &w[0]), at(&f, &w[1]))).sum::<f64>();
    assert!(cost(&order) < cost(&f));
}

#[test]
fn tracks_kept_together_stay_back_to_back_in_their_order() {
    let (f, scores) = by_energy(&[-20.0, -10.0, -19.0, -9.0, -18.0, -8.0, -17.0, -7.0, -16.0, -6.0]);
    // Three tracks from all over the list: quiet, loud, quiet.
    let group = vec![f[8].clone(), f[1].clone(), f[2].clone()];
    let wishes = Wishes::default().with_group(&group).unwrap();
    let (order, notes) = run(&f, &scores, &Rules { wishes, ..Rules::default() });
    assert!(notes.is_empty(), "{notes:?}");
    let p = at(&order, &group[0]);
    assert_eq!(&order[p..p + 3], &group[..], "{order:?}");
    assert_eq!(order[0], f[0]);
    same_tracks(&order, &f);
    // Two groups, and one with the start track first in it: it is first, with the others after.
    let wishes = Wishes::default().with_group(&[f[0].clone(), f[5].clone()]).unwrap().with_group(&[f[3].clone(), f[9].clone()]).unwrap();
    let (order, notes) = run(&f, &scores, &Rules { wishes, ..Rules::default() });
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((order[0].as_str(), order[1].as_str()), (f[0].as_str(), f[5].as_str()));
    assert_eq!(at(&order, &f[9]), at(&order, &f[3]) + 1, "{order:?}");
}

#[test]
fn a_group_with_a_pinned_track_in_it_sits_round_that_place() {
    let (f, scores) = by_energy(&[-20.0, -10.0, -19.0, -9.0, -18.0, -8.0, -17.0, -7.0]);
    // The middle of three kept at the fourth place: the run takes the third to the fifth.
    let w = Wishes { pins: vec![(f[4].clone(), 3)], groups: vec![vec![f[6].clone(), f[4].clone(), f[1].clone()]], shape: Shape::Steady, ..Default::default() };
    let (order, notes) = run(&f, &scores, &Rules { wishes: w, ..Rules::default() });
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((order[2].as_str(), order[3].as_str(), order[4].as_str()), (f[6].as_str(), f[4].as_str(), f[1].as_str()), "{order:?}");
}

#[test]
fn rules_that_cant_all_be_met_are_eased_with_a_word_and_never_broken() {
    let (f, scores) = by_energy(&[-20.0, -10.0, -19.0, -9.0, -18.0, -8.0]);
    // A group that needs places 2 to 4 and a track kept at 3 that isn't in it: the track is in the way.
    let w = Wishes { pins: vec![(f[3].clone(), 2)], groups: vec![vec![f[1].clone(), f[2].clone(), f[4].clone()]], shape: Shape::Steady, ..Default::default() };
    let (order, notes) = run(&f, &scores, &Rules { wishes: w, ..Rules::default() });
    assert_eq!(order[2], f[3], "the pin is kept: {order:?}");
    // The group fits elsewhere (places 3 to 5), so nothing needed easing.
    assert!(notes.is_empty(), "{notes:?}");
    let p = at(&order, &f[1]);
    assert_eq!(&order[p..p + 3], &[f[1].clone(), f[2].clone(), f[4].clone()]);
    // Pins on both sides of a group that is pinned inside them, but too far apart for it: the group goes.
    let w = Wishes { pins: vec![(f[1].clone(), 1), (f[4].clone(), 5)], groups: vec![vec![f[1].clone(), f[2].clone(), f[4].clone()]], shape: Shape::Steady, ..Default::default() };
    let (order, notes) = run(&f, &scores, &Rules { wishes: w, ..Rules::default() });
    assert!(notes.iter().any(|n| n.contains("can't be kept together")), "{notes:?}");
    assert_eq!((order[1].as_str(), order[5].as_str()), (f[1].as_str(), f[4].as_str()), "the pins still hold: {order:?}");
    // A group too big for the room the pins leave.
    let w = Wishes { pins: vec![(f[1].clone(), 1), (f[3].clone(), 3)], groups: vec![vec![f[2].clone(), f[4].clone(), f[5].clone()]], shape: Shape::Steady, ..Default::default() };
    let (order, notes) = run(&f, &scores, &Rules { wishes: w, ..Rules::default() });
    assert!(notes.iter().any(|n| n.contains("doesn't fit")), "{notes:?}");
    assert_eq!((order[1].as_str(), order[3].as_str()), (f[1].as_str(), f[3].as_str()));
    same_tracks(&order, &f);
    // Two tracks kept at one place, and a pin on the start track elsewhere: the later wish gives way.
    let rules = Rules { ends: Ends { start: Some(f[5].clone()), end: None }, wishes: Wishes { pins: vec![(f[2].clone(), 3), (f[4].clone(), 3), (f[5].clone(), 2)], ..Wishes::default() }, frozen: 0 };
    let (order, notes) = run(&f, &scores, &rules);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!((order[0].as_str(), order[3].as_str()), (f[5].as_str(), f[2].as_str()), "{order:?}");
    // At the time of the asking, in words: kept places can't clash with the start or end, or each other.
    let ends = Ends { start: Some(f[0].clone()), end: Some(f[5].clone()) };
    assert!(Wishes::default().with_pin(&f[1], 0, &ends, 6).unwrap_err().contains("start or the end"));
    assert!(Wishes::default().with_pin(&f[0], 3, &ends, 6).unwrap_err().contains("already kept in its place"));
    let one = Wishes::default().with_pin(&f[1], 3, &ends, 6).unwrap();
    assert!(one.with_pin(&f[2], 3, &ends, 6).unwrap_err().contains("Place 4 is already kept for rules-1"));
    assert!(one.with_group(&[f[1].clone(), f[2].clone()]).is_ok(), "a group with a pinned track is for the search to settle");
    assert!(Wishes::default().with_group(&[f[1].clone()]).is_err());
    let g = Wishes::default().with_group(&[f[1].clone(), f[2].clone()]).unwrap();
    assert!(g.with_group(&[f[2].clone(), f[3].clone()]).is_err());
}

#[test]
fn only_what_comes_after_the_track_playing_is_put_in_a_new_order() {
    let (f, scores) = by_energy(&[-20.0, -10.0, -19.0, -9.0, -18.0, -8.0, -17.0, -7.0]);
    let rules = Rules { frozen: 3, ..Rules::default() };
    let (order, notes) = run(&f, &scores, &rules);
    assert!(notes.is_empty());
    assert_eq!(order[..3], f[..3], "what has played, and the track playing, stay");
    assert_ne!(order[3..], f[3..], "the rest is put in a better order");
    same_tracks(&order, &f);
    // A start that has been played already can't start it: said so.
    let rules = Rules { frozen: 3, ends: Ends { start: Some(f[5].clone()), end: Some(f[1].clone()) }, ..Rules::default() };
    let (order, notes) = run(&f, &scores, &rules);
    assert!(notes.iter().any(|n| n.contains("can't start the mix")) && notes.iter().any(|n| n.contains("can't end the mix")), "{notes:?}");
    assert_eq!(order[..3], f[..3]);
}

fn rank_of(order: &[String], f: &[String], es: &[f64]) -> Vec<f64> {
    order.iter().map(|x| es[at(f, x)]).collect()
}

#[test]
fn a_set_that_builds_up_rises() {
    let es = [-30.0, -12.0, -22.0, -9.0, -26.0, -15.0, -19.0, -7.0, -24.0, -11.0];
    let (f, scores) = by_energy(&es);
    let (order, _) = run(&f, &scores, &Rules { wishes: Wishes { shape: Shape::BuildUp, ..Wishes::default() }, ..Rules::default() });
    let e = rank_of(&order, &f, &es);
    println!("RULESFIGURES build up {e:?}");
    assert!(e.windows(2).all(|w| w[0] <= w[1]), "{e:?}");
}

#[test]
fn a_set_that_builds_up_and_winds_down_rises_then_falls() {
    let es = [-30.0, -12.0, -22.0, -9.0, -26.0, -15.0, -19.0, -7.0, -24.0, -11.0, -17.0, -28.0];
    let (f, scores) = by_energy(&es);
    let (order, _) = run(&f, &scores, &Rules { wishes: Wishes { shape: Shape::BuildAndWind, ..Wishes::default() }, ..Rules::default() });
    let e = rank_of(&order, &f, &es);
    println!("RULESFIGURES arc {e:?}");
    let peak = e.iter().position(|v| *v == -7.0).unwrap();
    assert!((6..=9).contains(&peak), "the peak is about two thirds through: {peak} in {e:?}");
    assert!(e[..=peak].windows(2).all(|w| w[0] <= w[1]), "rises: {e:?}");
    assert!(e[peak..].windows(2).all(|w| w[0] >= w[1]), "then falls: {e:?}");
    // Steady is no such thing.
    let (steady, _) = run(&f, &scores, &Rules::default());
    assert_ne!(steady, order);
}

#[test]
fn the_shapes_and_pins_and_groups_are_kept_with_the_playlist_and_an_old_file_still_reads() {
    let own = crate::limamp::ListRef::Own("Friday".into());
    let aud = crate::limamp::ListRef::Audioscape("Night".into());
    let mut c = crate::autodj::Choices::default();
    c.set(&own, crate::autodj::Choice { mode: crate::autodj::Mode::Club, ..Default::default() });
    let w = Wishes { pins: vec![("/m/a.mp3".into(), 3), ("/m/b c.mp3".into(), 0)], groups: vec![vec!["/m/d.mp3".into(), "/m/e.mp3".into(), "/m/f.mp3".into()]], shape: Shape::BuildAndWind, ..Default::default() };
    c.set_wishes(&own, w.clone());
    c.set_wishes(&aud, Wishes { shape: Shape::BuildUp, ..Wishes::default() });
    let text = c.to_text();
    assert_eq!(crate::autodj::Choices::from_text(&text), c);
    assert_eq!(c.wishes_of(&own), w);
    // Every new line starts with a word an older Limoniter doesn't know, and skips; the old line is as it was.
    let (new, old): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| ["pin\t", "group\t", "shape\t"].iter().any(|p| l.starts_with(p)));
    assert_eq!(old, ["own\tFriday\tclub\tyes\tno\tauto\t6.0"]);
    assert_eq!(new.len(), 5);
    // A file from before any of this reads as it did.
    let before = crate::autodj::Choices::from_text("own\tFriday\tclub\tyes\tno\tauto\t6.0\n");
    assert!(before.wishes.is_empty() && before.wishes_of(&own).is_empty());
    // Renamed with the playlist, forgotten with it.
    let mut c2 = c.clone();
    c2.renamed(&own, &crate::limamp::ListRef::Own("Sat".into()));
    assert!(c2.wishes_of(&own).is_empty() && !c2.wishes_of(&crate::limamp::ListRef::Own("Sat".into())).is_empty());
    c2.forget(&aud);
    assert!(c2.wishes_of(&aud).is_empty());
    // Tracks gone from the playlist are forgotten from the wishes.
    let f = vec!["/m/a.mp3".to_string(), "/m/d.mp3".to_string(), "/m/e.mp3".to_string()];
    let kept = w.kept_in(&f);
    assert_eq!(kept.pins, [("/m/a.mp3".to_string(), 3usize)].iter().filter(|(_, p)| *p < 3).cloned().collect::<Vec<_>>());
    assert_eq!(kept.groups, [vec!["/m/d.mp3".to_string(), "/m/e.mp3".to_string()]]);
}

#[test]
fn a_swap_or_move_hands_the_marks_on_or_lets_a_group_go_and_says_so() {
    let f = files(5);
    let w = Wishes { pins: vec![(f[1].clone(), 1)], groups: vec![vec![f[2].clone(), f[3].clone()]], shape: Shape::Steady, ..Default::default() };
    let (after, notes) = w.swapped(&f[1], &f[4]);
    assert_eq!(after.pins, [(f[4].clone(), 1)]);
    assert!(notes.is_empty() && after.groups.len() == 1);
    let (after, notes) = w.swapped(&f[2], &f[4]);
    assert!(after.groups.is_empty() && notes.len() == 1, "{notes:?}");
    let (after, notes) = w.moved(&f[1]);
    assert!(after.pins.is_empty() && notes.len() == 1);
}

#[test]
fn moving_a_track_is_tinted_by_what_it_does_to_the_transitions() {
    use crate::autodj_swap::{tints_move, Kind};
    // Four calm tracks, then a loud one: moving the loud one out of the last place is no good; putting a calm one
    // next to it is no better, and the places a pinned track would be shifted out of are not offered.
    let (f, scores) = by_energy(&[-12.0, -12.0, -12.0, -12.0, -3.0, -12.0]);
    let t = tints_move(&scores, &f, 1, &Rules::default());
    assert_eq!(t[1].kind, Kind::Chosen);
    // Moving a calm one to the end puts it after the loud one: better than the loud one coming after a calm one? No:
    // the loud one's two edges are kept either way, so nothing is gained or lost: green.
    assert!(t[3].delta.abs() < 1e-9 && t[3].heat == 0.0, "{:?}", t[3]);
    // Moving it between the loud one and what is before it takes the loud one's good edge away: worse.
    assert!(t[4].delta > 0.0 || t[4].delta.abs() < 1e-9);
    let rules = Rules { wishes: Wishes { pins: vec![(f[3].clone(), 3)], ..Wishes::default() }, ..Rules::default() };
    let t = tints_move(&scores, &f, 1, &rules);
    assert_eq!(t[3].kind, Kind::Fixed, "the pinned one is not moved");
    assert_eq!(t[5].kind, Kind::Fixed, "a place beyond the pinned one would shift it");
    assert_eq!(t[0].kind, Kind::Swap);
    // A track that is itself tied down can't be moved.
    let t = tints_move(&scores, &f, 3, &rules);
    assert!(t.iter().enumerate().all(|(i, x)| if i == 3 { x.kind == Kind::Chosen } else { x.kind == Kind::Fixed }));
}

#[test]
fn two_hundred_tracks_with_every_kind_of_rule_are_ordered_in_a_few_seconds_and_keep_to_them() {
    let n = 200;
    let es: Vec<f64> = (0..n).map(|i| -24.0 + ((i * 37) % 23) as f64).collect();
    let (f, scores) = by_energy(&es);
    let rules = Rules {
        ends: Ends { start: Some(f[17].clone()), end: Some(f[91].clone()) },
        wishes: Wishes { pins: vec![(f[5].clone(), 40), (f[6].clone(), 120), (f[7].clone(), 121)], groups: vec![vec![f[50].clone(), f[51].clone(), f[52].clone(), f[53].clone()], vec![f[60].clone(), f[70].clone()]], shape: Shape::BuildAndWind, ..Default::default() },
        frozen: 0,
    };
    let began = Instant::now();
    let made = crate::autodj_order::suggest_rules(&f, &scores, &rules, crate::autodj_pairs::SEARCH_TIME);
    let took = began.elapsed();
    println!("RULESFIGURES 200 tracks with every rule: {took:?}, notes {:?}", made.notes);
    assert!(took < Duration::from_secs(5), "{took:?}");
    let o = &made.new;
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    same_tracks(o, &f);
    assert_eq!((o[0].as_str(), o[n - 1].as_str()), (f[17].as_str(), f[91].as_str()));
    assert_eq!((at(o, &f[5]), at(o, &f[6]), at(o, &f[7])), (40, 120, 121));
    let p = at(o, &f[50]);
    assert_eq!(o[p..p + 4], f[50..54]);
    assert_eq!(at(o, &f[70]), at(o, &f[60]) + 1);
}

#[test]
fn the_thirds_cover_every_place_by_count_and_a_short_list_has_none() {
    for n in 3..40 {
        let mut seen = vec![0; n];
        for t in 0..3 {
            for p in third_places(t, n).unwrap() {
                seen[p] += 1;
                assert_eq!(third_of_place(p, n), Some(t));
            }
        }
        assert!(seen.iter().all(|c| *c == 1), "{n}: {seen:?}");
    }
    assert_eq!(third_places(0, 30), Some(0..10));
    assert_eq!(third_places(2, 30), Some(20..30));
    assert!(third_places(0, 2).is_none() && third_places(3, 30).is_none());
    let f = files(2);
    assert!(Wishes::default().with_third(&f[0], 0, &Ends::default(), 2).is_err());
    // A set that has shrunk below three forgets its thirds.
    let w = Wishes { thirds: vec![(f[0].clone(), 1)], ..Wishes::default() };
    assert!(w.kept_in(&f).thirds.is_empty());
}

#[test]
fn a_third_is_refused_for_the_start_the_end_a_kept_place_or_when_full() {
    let f = files(9);
    let ends = Ends { start: Some(f[0].clone()), end: Some(f[8].clone()) };
    let w = Wishes::default();
    assert!(w.with_third(&f[0], 1, &ends, 9).is_err());
    assert!(w.with_third(&f[8], 1, &ends, 9).is_err());
    let pinned = Wishes { pins: vec![(f[3].clone(), 3)], ..Wishes::default() };
    assert!(pinned.with_third(&f[3], 0, &ends, 9).unwrap_err().contains("kept at a place"));
    // Three places in a third: the fourth track is refused, and the same track can change its mind.
    let mut w = Wishes::default();
    for file in &f[1..4] {
        w = w.with_third(file, 2, &ends, 9).unwrap();
    }
    assert!(w.with_third(&f[4], 2, &ends, 9).unwrap_err().contains("full"));
    assert!(w.with_third(&f[1], 0, &ends, 9).is_ok());
    // A kept place takes over from a third.
    let p = w.with_pin(&f[1], 5, &Ends::default(), 9).unwrap();
    assert!(p.third_of(&f[1]).is_none() && p.pin_of(&f[1]) == Some(5));
}

#[test]
fn suggesting_an_order_keeps_tracks_in_their_thirds_with_thirty_tracks() {
    let n = 30;
    // Loudness running up the list, so that without a rule the tracks stay about where they are.
    let es: Vec<f64> = (0..n).map(|i| -30.0 + i as f64).collect();
    let (f, scores) = by_energy(&es);
    // The last track wants the first third, the first (not the start) the last third, a middle one stays middle, and a
    // kept group has a member kept in the last third.
    let rules = Rules {
        wishes: Wishes {
            thirds: vec![(f[29].clone(), 0), (f[3].clone(), 2), (f[15].clone(), 1), (f[12].clone(), 2)],
            groups: vec![vec![f[11].clone(), f[12].clone(), f[13].clone()]],
            ..Wishes::default()
        },
        ..Rules::default()
    };
    let (order, notes) = run(&f, &scores, &rules);
    assert!(notes.is_empty(), "{notes:?}");
    same_tracks(&order, &f);
    assert!(at(&order, &f[29]) < 10, "last track in the first third: {}", at(&order, &f[29]));
    assert!(at(&order, &f[3]) >= 20, "{}", at(&order, &f[3]));
    assert!((10..20).contains(&at(&order, &f[15])), "{}", at(&order, &f[15]));
    let g = at(&order, &f[12]);
    assert!(g >= 20 && at(&order, &f[11]) + 1 == g && at(&order, &f[13]) == g + 1, "the group goes with its member: {order:?}");
    // The start still comes first.
    let with_start = Rules { ends: Ends { start: Some(f[0].clone()), end: None }, ..rules };
    let (order, _) = run(&f, &scores, &with_start);
    assert_eq!(order[0], f[0]);
    assert!(at(&order, &f[29]) < 10);
}
