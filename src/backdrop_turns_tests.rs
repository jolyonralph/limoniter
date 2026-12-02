use super::*;
use crate::backdrop::{Backdrop, Turn};

fn several(n: usize) -> Backdrop {
    let mut b = Backdrop::new("a.png");
    for i in 1..n {
        b.add(&format!("{}.png", (b'a' + i as u8) as char));
    }
    b
}

fn all_there(_: &str) -> bool {
    true
}

#[test]
fn one_picture_text_is_what_it_always_was() {
    let b = Backdrop::new("one.png");
    assert!(!b.to_text().contains("backdrop_more"));
    assert!(!b.to_text().contains("backdrop_turn"));
    let values: HashMap<String, String> = b.to_text().lines().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(Backdrop::from_values(&values), Some(b));
}

#[test]
fn several_pictures_round_trip_and_an_old_reader_sees_the_first() {
    let mut b = several(3);
    b.turn = Turn::Minutes(25);
    b.shuffle = true;
    b.fade = false;
    let text = b.to_text();
    assert!(text.starts_with("backdrop = a.png\n"));
    let values: HashMap<String, String> = text.lines().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(Backdrop::from_values(&values), Some(b.clone()));
    // An older reader looks at `backdrop` and the settings it knows, and finds the first picture.
    let mut old = values.clone();
    old.retain(|k, _| !matches!(k.as_str(), "backdrop_more" | "backdrop_turn" | "backdrop_order" | "backdrop_fade"));
    let seen = Backdrop::from_values(&old).unwrap();
    assert_eq!(seen.file, "a.png");
    assert!(seen.more.is_empty());
    for turn in [Turn::EachStart, Turn::Stay] {
        b.turn = turn;
        let v: HashMap<String, String> = b.to_text().lines().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(Backdrop::from_values(&v).unwrap().turn, turn);
    }
}

#[test]
fn in_order_steps_go_round() {
    let order: Vec<usize> = (0..7).map(|s| sequence_at(3, false, 1, s)).collect();
    assert_eq!(order, [0, 1, 2, 0, 1, 2, 0]);
}

#[test]
fn shuffled_rounds_show_each_once_and_never_repeat_across_a_round() {
    for seed in 1..40u64 {
        let mut last = usize::MAX;
        for round in 0..6u64 {
            let mut seen: Vec<usize> = (0..4).map(|w| sequence_at(4, true, seed, round * 4 + w)).collect();
            assert_ne!(seen[0], last);
            last = seen[3];
            seen.sort_unstable();
            assert_eq!(seen, [0, 1, 2, 3]);
        }
    }
    // The same seed gives the same order; another seed (usually) another.
    assert_eq!(sequence_at(5, true, 9, 3), sequence_at(5, true, 9, 3));
}

#[test]
fn two_new_tabs_get_consecutive_pictures() {
    let b = several(3);
    let mut turns = Turns::default();
    assert_eq!(turns.show(1, &b, 0.0, &all_there), "a.png");
    assert_eq!(turns.show(2, &b, 5.0, &all_there), "b.png");
    assert_eq!(turns.show(3, &b, 6.0, &all_there), "c.png");
    assert_eq!(turns.show(4, &b, 7.0, &all_there), "a.png");
    // Looking again doesn't take another.
    assert_eq!(turns.show(2, &b, 8.0, &all_there), "b.png");
}

#[test]
fn each_tabs_timer_is_its_own() {
    let mut b = several(3);
    b.turn = Turn::Minutes(10);
    let mut turns = Turns::default();
    assert_eq!(turns.show(1, &b, 0.0, &all_there), "a.png");
    assert_eq!(turns.show(2, &b, 300.0, &all_there), "b.png");
    assert_eq!(turns.show(1, &b, 599.0, &all_there), "a.png");
    assert_eq!(turns.show(1, &b, 600.0, &all_there), "b.png");
    // Tab 2 took its picture 5 minutes later, so its turn is 5 minutes later too.
    assert_eq!(turns.show(2, &b, 600.0, &all_there), "b.png");
    assert_eq!(turns.show(2, &b, 900.0, &all_there), "c.png");
    // Tab 1's clock began again at 600.
    assert_eq!(turns.show(1, &b, 1199.0, &all_there), "b.png");
    assert_eq!(turns.show(1, &b, 1200.0, &all_there), "c.png");
}

#[test]
fn stay_and_start_never_move_on_by_themselves() {
    for turn in [Turn::Stay, Turn::EachStart] {
        let mut b = several(3);
        b.turn = turn;
        let mut turns = Turns::default();
        let first = turns.show(1, &b, 0.0, &all_there);
        assert_eq!(turns.show(1, &b, 100_000.0, &all_there), first);
    }
}

#[test]
fn a_run_that_starts_later_begins_further_on() {
    let mut b = several(3);
    b.turn = Turn::EachStart;
    let mut turns = Turns::with_start(4);
    assert_eq!(turns.show(1, &b, 0.0, &all_there), "b.png");
    assert_eq!(turns.show(2, &b, 0.0, &all_there), "c.png");
}

#[test]
fn next_moves_only_that_tab() {
    let b = several(3);
    let mut turns = Turns::default();
    turns.show(1, &b, 0.0, &all_there);
    turns.show(2, &b, 0.0, &all_there);
    turns.next(2, &b, 10.0);
    assert_eq!(turns.show(1, &b, 11.0, &all_there), "a.png");
    assert_eq!(turns.show(2, &b, 11.0, &all_there), "c.png");
}

#[test]
fn a_missing_picture_is_skipped() {
    let b = several(3);
    let mut turns = Turns::default();
    turns.show(1, &b, 0.0, &all_there);
    let no_b = |f: &str| f != "b.png";
    assert_eq!(turns.show(2, &b, 1.0, &no_b), "c.png");
    // None at all there: the first, which then shows as nothing.
    assert_eq!(turns.show(3, &b, 1.0, &|_: &str| false), "a.png");
}

#[test]
fn adding_removing_and_reordering() {
    let mut b = Backdrop::new("a.png");
    assert!(b.add("b.png"));
    assert!(b.add("c.png"));
    assert!(!b.add("b.png"));
    assert_eq!(b.files(), ["a.png", "b.png", "c.png"]);
    b.move_picture(2, 0);
    assert_eq!(b.files(), ["c.png", "a.png", "b.png"]);
    assert_eq!(b.file, "c.png");
    assert!(b.remove(0));
    assert_eq!(b.files(), ["a.png", "b.png"]);
    assert!(b.remove(1));
    assert_eq!(b.files(), ["a.png"]);
    // The last one stays: taking it out would be removing the backdrop.
    assert!(!b.remove(0));
}

#[test]
fn closing_a_tab_lets_go_of_its_turn() {
    let b = several(2);
    let mut turns = Turns::default();
    turns.show(1, &b, 0.0, &all_there);
    turns.show(2, &b, 0.0, &all_there);
    turns.forget_closed(&[2]);
    assert_eq!(turns.tabs.len(), 1);
}

#[test]
fn the_fade_starts_and_ends() {
    let mut b = several(2);
    assert_eq!(crate::backdrop::fade_length(Some(&b)), 1.0);
    b.fade = false;
    assert_eq!(crate::backdrop::fade_length(Some(&b)), 0.0);
    assert_eq!(crate::backdrop::fade_length(None), 0.3);
    assert_eq!(crate::backdrop::fade_share(10.0, 1.0, 10.0), 0.0);
    assert!((crate::backdrop::fade_share(10.0, 1.0, 10.5) - 0.5).abs() < 1e-6);
    assert_eq!(crate::backdrop::fade_share(10.0, 1.0, 12.0), 1.0);
    assert_eq!(crate::backdrop::fade_share(10.0, 0.0, 10.0), 1.0);
}

#[test]
fn the_tab_in_front_moves_on_with_next() {
    set_front(77);
    let b = several(2);
    assert_eq!(shown_in_front(&b, 0.0), "a.png");
    next_in_front(&b);
    assert_eq!(shown_in_front(&b, 1.0), "b.png");
    forget_closed(&[]);
}

fn tracked() -> (Backdrop, Vec<String>) {
    let mut b = several(3);
    b.turn = Turn::Tracks;
    b.set_track("c.png", "one.mod", true);
    (b, vec!["one.mod".to_string(), "two.mod".to_string(), "three.mod".to_string()])
}

#[test]
fn a_track_change_picks_the_picture_given_to_it() {
    let (b, tracks) = tracked();
    let mut turns = Turns::default();
    turns.track_heard(&b, Some("one.mod"), &tracks, &all_there);
    // Every tab follows, whatever its own cycle.
    assert_eq!(turns.show(1, &b, 0.0, &all_there), "c.png");
    assert_eq!(turns.show(2, &b, 99_999.0, &all_there), "c.png");
    // The same track again changes nothing.
    turns.track_heard(&b, Some("one.mod"), &tracks, &all_there);
    assert_eq!(turns.follow["a.png"].changes, 1);
}

#[test]
fn a_track_with_no_picture_picks_another_at_random_but_the_same_each_run() {
    let (b, tracks) = tracked();
    let run = || {
        let mut turns = Turns::default();
        let mut shown = Vec::new();
        let mut before = "a.png".to_string();
        for i in 0..12 {
            let track = ["two.mod", "three.mod"][i % 2];
            turns.track_heard(&b, Some(track), &tracks, &all_there);
            let now = turns.show(1, &b, 0.0, &all_there);
            assert_ne!(now, before, "the picture showing isn't picked again");
            before = now.clone();
            shown.push(now);
        }
        shown
    };
    let first = run();
    assert_eq!(first, run());
    assert!(first.iter().any(|f| f == "b.png") && first.iter().any(|f| f == "c.png"), "{first:?}");
}

#[test]
fn a_removed_tracks_mapping_is_ignored() {
    let (b, _) = tracked();
    let without = vec!["two.mod".to_string()];
    assert_eq!(b.picture_for_track("one.mod", &without), None);
    let all = vec!["one.mod".to_string()];
    assert_eq!(b.picture_for_track("one.mod", &all), Some("c.png"));
    // And a picture taken out of the theme gives its tracks up.
    let mut b = b;
    b.remove(2);
    assert_eq!(b.picture_for_track("one.mod", &all), None);
}

#[test]
fn a_track_has_one_picture_and_a_picture_has_several_tracks() {
    let (mut b, _) = tracked();
    b.set_track("b.png", "one.mod", true);
    assert_eq!(b.tracks, [("b.png".to_string(), "one.mod".to_string())]);
    b.set_track("b.png", "two.mod", true);
    assert_eq!(b.tracks.len(), 2);
    b.set_track("b.png", "two.mod", false);
    assert_eq!(b.tracks.len(), 1);
}

#[test]
fn track_mappings_are_saved_with_the_backdrop() {
    let (mut b, _) = tracked();
    b.set_track("b.png", "two.mod", true);
    let v: HashMap<String, String> = b.to_text().lines().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(Backdrop::from_values(&v), Some(b));
}
