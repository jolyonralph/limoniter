use super::*;
use crate::autodj_made::{self as made, Song};
use crate::autodj_rules::Rules;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn files(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("/music/pairs-{i}.mp3")).collect()
}

struct Songs {
    /// A minor, 128 BPM; E minor (next door, 126 BPM); F sharp major (as far off as a key gets, 127 BPM).
    a: Arc<Analysis>,
    b: Arc<Analysis>,
    c: Arc<Analysis>,
}

fn songs() -> &'static Songs {
    static SONGS: OnceLock<Songs> = OnceLock::new();
    SONGS.get_or_init(|| {
        let dir = made::folder("pairs");
        let shape = vec![(16, 0.3), (32, 1.0), (16, 0.25), (16, 1.0), (16, 0.3)];
        let make = |name: &str, bpm: f64, tonic: usize, minor: bool| {
            let s = Song { bpm, tonic, minor, sections: shape.clone(), lead_in: 0.4 };
            let mut a = made::analysed(&dir, name, &s.render());
            a.loudness.integrated = crate::autodj_store::Sure::new(-14.0, 90);
            a.loudness.true_peak = crate::autodj_store::Sure::new(-1.0, 90);
            a.later.vocals = crate::autodj_store::Curve::default();
            a.later.vocal_confidence = 0;
            Arc::new(a)
        };
        Songs { a: make("a.wav", 128.0, 9, true), b: make("b.wav", 126.0, 4, true), c: make("c.wav", 127.0, 6, false) }
    })
}

#[test]
fn a_start_and_an_end_are_kept_apart_and_forgotten_when_the_track_is_gone() {
    let f = files(4);
    let ends = Ends::default().with_start(&f[1]).unwrap();
    assert!(Ends::default().is_empty() && !ends.is_empty());
    // The same track can't be both: refused, in words, and nothing changes.
    let why = ends.with_end(&f[1]).unwrap_err();
    assert!(why.contains("can't both start and end"), "{why}");
    let ends = ends.with_end(&f[3]).unwrap();
    assert!(ends.with_start(&f[3]).is_err());
    assert_eq!(ends.kept_in(&f), ends);
    // A track taken out of the playlist is just forgotten.
    assert_eq!(ends.kept_in(&f[..3]), Ends { start: Some(f[1].clone()), end: None });
    assert!(ends.kept_in(&f[2..3]).is_empty());
    // A swap passes a mark to the track that takes its place.
    assert_eq!(ends.swapped(&f[1], &f[2]), Ends { start: Some(f[2].clone()), end: Some(f[3].clone()) });
    assert_eq!(ends.swapped(&f[1], &f[3]), Ends { start: Some(f[3].clone()), end: Some(f[1].clone()) });
}

#[test]
fn the_choices_file_keeps_starts_and_ends_and_an_old_one_still_reads() {
    let mut choices = crate::autodj::Choices::default();
    let own = crate::limamp::ListRef::Own("Friday".into());
    let aud = crate::limamp::ListRef::Audioscape("Night".into());
    choices.set(&own, Choice { mode: Mode::Club, ..Choice::default() });
    choices.set_ends(&own, Ends { start: Some("/m/a.mp3".into()), end: Some("/m/b.mp3".into()) });
    choices.set_ends(&aud, Ends { start: None, end: Some("/m/c d.mp3".into()) });
    let text = choices.to_text();
    let back = crate::autodj::Choices::from_text(&text);
    assert_eq!(back, choices);
    assert_eq!(back.ends_of(&own).start.as_deref(), Some("/m/a.mp3"));
    assert_eq!(back.ends_of(&aud), Ends { start: None, end: Some("/m/c d.mp3".into()) });
    // The new lines start with a word the older reader doesn't know, so it skips them; the old lines are as they were.
    let (ends, rest): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| l.starts_with("ends\t"));
    assert_eq!(ends.len(), 2);
    assert_eq!(rest, ["own\tFriday\tclub\tyes\tno\tauto\t6.0"]);
    // A file written before the starts and ends existed reads as it did, with none.
    let old = crate::autodj::Choices::from_text("own\tFriday\tclub\tyes\tno\tauto\t6.0\naudioscape\tNight\tsmooth\tyes\tyes\t4.0\t10.0\n");
    assert_eq!(old.all.len(), 2);
    assert!(old.ends.is_empty() && old.ends_of(&own).is_empty());
    // A start that is also the end (made by hand) loses the end; a playlist forgotten or renamed takes its ends along.
    let odd = crate::autodj::Choices::from_text("ends\town\tX\t/a\t/a\n");
    assert_eq!(odd.ends_of(&crate::limamp::ListRef::Own("X".into())), Ends { start: Some("/a".into()), end: None });
    let mut renamed = back.clone();
    renamed.renamed(&own, &crate::limamp::ListRef::Own("Saturday".into()));
    assert!(renamed.ends_of(&own).is_empty() && !renamed.ends_of(&crate::limamp::ListRef::Own("Saturday".into())).is_empty());
    renamed.forget(&aud);
    assert!(renamed.ends_of(&aud).is_empty());
}

#[test]
fn the_change_in_cost_of_a_swap_is_what_the_transitions_around_both_places_say() {
    // A made, lopsided cost (one way costs more than the other), so that a mistake in which way round shows.
    let cost = |a: usize, b: usize| ((a * 7 + b * 3) % 11) as f64 + if a < b { 0.5 } else { 0.0 } + (a as f64 - b as f64).abs() * 0.1;
    let order: Vec<usize> = vec![3, 0, 5, 1, 4, 2, 6];
    for i in 0..order.len() {
        for j in 0..order.len() {
            let mut swapped = order.clone();
            swapped.swap(i, j);
            let by_hand = path_cost(&swapped, &cost) - path_cost(&order, &cost);
            let got = swap_delta(&order, i, j, &cost);
            assert!((by_hand - got).abs() < 1e-9, "swap {i} and {j}: {by_hand} against {got} (neighbours, and the two ends, count once)");
        }
    }
}

#[test]
fn pair_scores_come_from_the_chooser_where_the_beats_are_sure_and_from_the_distances_where_they_are_not() {
    let s = songs();
    let f = vec!["/music/pairs-a.wav".to_string(), "/music/pairs-b.wav".to_string(), "/music/pairs-c.wav".to_string(), "/music/pairs-none.wav".to_string()];
    let analyses = vec![Some(s.a.clone()), Some(s.b.clone()), Some(s.c.clone()), None];
    let started = Instant::now();
    let scores = Scores::build(&f, &analyses, &|| false);
    println!("PAIRSFIGURES four tracks in {:?}", started.elapsed());
    // a into b: what Club's own chooser says of the pair, turned round.
    let club = Choice { mode: Mode::Club, ..Choice::default() };
    let plan = crate::autodj::plan(&club, Track { analysis: Some(&s.a), seconds: None }, Track { analysis: Some(&s.b), seconds: None }, false).unwrap();
    let score = plan.why.expect("the chooser made it").score;
    assert!((scores.cost(0, 1) - CHOOSER_SCALE * (1.0 - f64::from(score) / 100.0)).abs() < 1e-4, "{} for score {score}", scores.cost(0, 1));
    // A key that clashes goes worse than one next door.
    assert!(scores.cost(0, 2) > scores.cost(0, 1) + 0.3, "{} against {}", scores.cost(0, 2), scores.cost(0, 1));
    // A track with no analysis is ordered by what little is known (nothing: the middling cost of an unknown).
    let unknown = traits_cost(&Traits::of(Some(&s.a)), &Traits::default());
    assert!((scores.cost(0, 3) - unknown).abs() < 1e-4 && scores.cost(0, 3) > 1.0);
    assert!(!scores.analysed[3] && scores.analysed[0]);
    // The scores of a made pair are the same the second time, from the store.
    let again = Scores::build(&f, &analyses, &|| false);
    assert!((again.cost(0, 1) - scores.cost(0, 1)).abs() < 1e-9 && (again.cost(2, 0) - scores.cost(2, 0)).abs() < 1e-9);
}

#[test]
fn a_changed_analysis_is_not_scored_from_the_store() {
    let s = songs();
    let f = vec!["/music/pairs-x.wav".to_string(), "/music/pairs-y.wav".to_string()];
    let before = Scores::build(&f, &[Some(s.a.clone()), Some(s.b.clone())], &|| false);
    let cached = Scores::build(&f, &[Some(s.a.clone()), Some(s.b.clone())], &|| false);
    assert!((before.cost(0, 1) - cached.cost(0, 1)).abs() < 1e-9);
    // The second track's analysis is replaced (as when it is analysed again, or the person corrects its key).
    let after = Scores::build(&f, &[Some(s.a.clone()), Some(s.c.clone())], &|| false);
    assert!(after.cost(0, 1) > before.cost(0, 1) + 0.3, "{} against {}", after.cost(0, 1), before.cost(0, 1));
}

#[test]
fn two_hundred_tracks_are_ordered_in_a_few_seconds() {
    let s = songs();
    let n = 200;
    let f: Vec<String> = (0..n).map(|i| format!("/music/pairs-long-{i}.wav")).collect();
    // A mix of the made songs and tracks with no analysis, in no particular order.
    let analyses: Vec<Option<Arc<Analysis>>> = (0..n).map(|i| [Some(s.a.clone()), Some(s.b.clone()), Some(s.c.clone()), None][(i * 7 + i / 3) % 4].clone()).collect();
    let started = Instant::now();
    let scores = Scores::build(&f, &analyses, &|| false);
    let scored = started.elapsed();
    let suggestion = crate::autodj_order::suggest_rules(&f, &scores, &Rules::default(), SEARCH_TIME);
    let took = started.elapsed();
    println!("PAIRSFIGURES 200 tracks: pair scores in {scored:?}, with the search {took:?}");
    assert_eq!(suggestion.new.len(), n);
    assert_eq!(suggestion.new[0], f[0]);
    assert!(took < Duration::from_secs(12), "{took:?}");
    // The second time the pairs are in the store.
    let again = Instant::now();
    let _ = Scores::build(&f, &analyses, &|| false);
    println!("PAIRSFIGURES the same again in {:?}", again.elapsed());
    assert!(again.elapsed() < scored.max(Duration::from_millis(400)));
    let cost = |a: usize, b: usize| scores.cost(a, b);
    let order: Vec<usize> = suggestion.new.iter().map(|x| f.iter().position(|y| y == x).unwrap()).collect();
    let plain: Vec<usize> = (0..n).collect();
    assert!(path_cost(&order, &cost) < path_cost(&plain, &cost), "the order is better than the playlist's own");
}

#[test]
fn stars_count_for_more_than_the_scores_and_suggest_an_order_says_so() {
    // The cost moves towards what the stars say, and only that way.
    for cost in [0.2, 1.3, 2.5] {
        assert!(rated_cost(cost, Some(5)) <= cost.min(0.2) && rated_cost(cost, Some(4)) <= cost && rated_cost(cost, Some(3)) == cost && rated_cost(cost, None) == cost);
        assert!(rated_cost(cost, Some(1)) >= cost.max(2.3) && rated_cost(cost, Some(2)) >= cost);
    }
    let s = songs();
    let f = vec!["/music/pairs-ra.wav".to_string(), "/music/pairs-rb.wav".to_string(), "/music/pairs-rc.wav".to_string()];
    let with_hash = |x: &Arc<Analysis>, h: &str| Arc::new(Analysis { hash: h.repeat(32), ..(**x).clone() });
    let (a, b, c) = (with_hash(&s.a, "a1"), with_hash(&s.b, "b1"), with_hash(&s.c, "c1"));
    let plain = Scores::build(&f, &[Some(a.clone()), Some(b.clone()), Some(c.clone())], &|| false);
    let first = crate::autodj_order::suggest_rules(&f, &plain, &Rules::default(), Duration::from_millis(300));
    assert_eq!(first.new, f, "a into b, which goes with it, then c");
    // Going from a into c (whose key clashes) was heard and loved; c into b too.
    let club = Choice { mode: Mode::Club, ..Choice::default() };
    let plan = |x: &Analysis, y: &Analysis| crate::autodj::plan(&club, Track { analysis: Some(x), seconds: None }, Track { analysis: Some(y), seconds: None }, false).unwrap();
    let mut loved_a = (*a).clone();
    loved_a.set_rating(&c.hash, &plan(&a, &c), Some(5));
    let mut loved_c = (*c).clone();
    loved_c.set_rating(&b.hash, &plan(&c, &b), Some(5));
    let rated = Scores::build(&f, &[Some(Arc::new(loved_a)), Some(b.clone()), Some(Arc::new(loved_c))], &|| false);
    assert_eq!((rated.stars(0, 2), rated.stars(2, 1), rated.stars(0, 1)), (Some(5), Some(5), None));
    println!("PAIRSFIGURES rated: a to b {:.3}, a to c {:.3} (was {:.3}), c to b {:.3} (was {:.3})", rated.cost(0, 1), rated.cost(0, 2), plain.cost(0, 2), rated.cost(2, 1), plain.cost(2, 1));
    assert!(rated.cost(0, 2) < plain.cost(0, 2) && rated.cost(0, 2) <= rated_cost(f64::MAX, Some(5)) + 1e-6);
    let again = crate::autodj_order::suggest_rules(&f, &rated, &Rules::default(), Duration::from_millis(300));
    assert_eq!(again.new, vec![f[0].clone(), f[2].clone(), f[1].clone()]);
    let moved = again.moves.iter().find(|m| m.file == f[2]).expect("c moved");
    assert!(moved.why.iter().any(|w| w.contains("you rated going into it from pairs-ra 5 stars")), "{:?}", moved.why);
}
