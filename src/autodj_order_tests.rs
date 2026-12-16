use super::*;
use crate::autodj_store::{Curve, Mark, Sure, Tags};

fn files(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("/music/track{i}.mp3")).collect()
}

fn traits(tempo: f64, key: &str, energy: f64) -> Traits {
    Traits { tempo: Some(tempo), key: Camelot::parse(key), energy: Some(energy) }
}

#[test]
fn keys_are_read_as_tags_write_them() {
    let at = |text: &str| Camelot::parse(text).map(Camelot::name);
    assert_eq!(at("8A").as_deref(), Some("8A"));
    assert_eq!(at("11b").as_deref(), Some("11B"));
    assert_eq!(at("Am").as_deref(), Some("8A"));
    assert_eq!(at("A minor").as_deref(), Some("8A"));
    assert_eq!(at("C").as_deref(), Some("8B"));
    assert_eq!(at("C major").as_deref(), Some("8B"));
    assert_eq!(at("C#m").as_deref(), Some("12A"));
    assert_eq!(at("Db").as_deref(), Some("3B"));
    assert_eq!(at("Bbm").as_deref(), Some("3A"));
    assert_eq!(at("F# major").as_deref(), Some("2B"));
    assert_eq!(at("E").as_deref(), Some("12B"));
    assert_eq!(at("Em").as_deref(), Some("9A"));
    assert_eq!(at("13A"), None);
    assert_eq!(at("0B"), None);
    assert_eq!(at("open"), None);
    assert_eq!(at(""), None);
}

#[test]
fn keys_next_door_on_the_wheel_go_together() {
    let k = |t: &str| Camelot::parse(t).unwrap();
    assert_eq!(k("8A").distance(k("8A")), 0.0);
    assert!(k("8A").distance(k("9A")) < k("8A").distance(k("10A")));
    assert!(k("8A").distance(k("8B")) <= 0.1, "relative major");
    assert!(k("12A").distance(k("1A")) <= 0.1, "the wheel goes round");
    assert!(k("8A").distance(k("2B")) > k("8A").distance(k("10A")));
    assert!((k("8A").distance(k("3A")) - k("3A").distance(k("8A"))).abs() < 1e-12);
}

#[test]
fn what_is_known_is_read_in_one_place_measured_before_tags() {
    assert_eq!(Traits::of(None), Traits::default());
    let mut a = Analysis {
        tags: Tags { version: 1, bpm: Some(Sure::new(120.0, 20)), key: Some(("Am".into(), 20)), ..Tags::default() },
        curve: Curve { version: 1, step: 0.1, values: vec![-14.0, -16.0, -90.0, -f32::INFINITY, -15.0] },
        ..Analysis::default()
    };
    let t = Traits::of(Some(&a));
    assert_eq!(t.tempo, Some(120.0));
    assert_eq!(t.key.map(Camelot::name).as_deref(), Some("8A"));
    // Silence isn't part of the energy.
    assert!((t.energy.unwrap() + 15.0).abs() < 1e-6, "{:?}", t.energy);
    // A later phase's measurements win when they're sure enough.
    a.later.tempo.marks = vec![Mark { at: 0.0, what: "126.0".into(), confidence: 80 }];
    a.later.keys.marks = vec![Mark { at: 0.0, what: "9A".into(), confidence: 80 }];
    let t = Traits::of(Some(&a));
    assert_eq!(t.tempo, Some(126.0));
    assert_eq!(t.key.map(Camelot::name).as_deref(), Some("9A"));
    a.later.tempo.marks[0].confidence = 10;
    assert_eq!(Traits::of(Some(&a)).tempo, Some(120.0), "an unsure measurement doesn't beat a tag");
}

#[test]
fn like_tracks_are_put_together_and_the_first_stays_first() {
    let f = files(5);
    // Slow and quiet in one corner, fast and loud in the other, mixed up in the playlist.
    let t = [traits(120.0, "8A", -12.0), traits(170.0, "3B", -8.0), traits(122.0, "9A", -12.5), traits(168.0, "4B", -8.5), traits(124.0, "8A", -13.0)];
    let s = suggest(&f, &t);
    assert_eq!(s.old, f);
    assert_eq!(s.new[0], f[0]);
    let first_three: std::collections::HashSet<&String> = s.new[..3].iter().collect();
    assert!(first_three.contains(&f[2]) && first_three.contains(&f[4]), "{:?}", s.new);
    let last_two: std::collections::HashSet<&String> = s.new[3..].iter().collect();
    assert!(last_two.contains(&f[1]) && last_two.contains(&f[3]), "{:?}", s.new);
    // It's the same tracks.
    let mut sorted = s.new.clone();
    sorted.sort();
    assert_eq!(sorted, f);
    assert!(!s.is_same());
}

#[test]
fn every_move_says_where_from_where_to_and_why() {
    let f = files(5);
    let t = [traits(120.0, "8A", -12.0), traits(170.0, "3B", -8.0), traits(122.0, "9A", -12.5), traits(168.0, "4B", -8.5), traits(124.0, "8A", -13.0)];
    let s = suggest(&f, &t);
    assert!(!s.moves.is_empty());
    for m in &s.moves {
        assert_eq!(s.new[m.to - 1], m.file);
        assert_eq!(s.old[m.from - 1], m.file);
        assert_ne!(m.from, m.to);
        assert!(!m.why.is_empty());
        assert!(m.why.iter().any(|w| w.contains("tempo")) && m.why.iter().any(|w| w.contains("key")), "{:?}", m.why);
    }
    // A track that didn't move isn't in the list.
    let moved: Vec<&String> = s.moves.iter().map(|m| &m.file).collect();
    for (i, file) in s.new.iter().enumerate() {
        assert_eq!(moved.contains(&file), s.old[i] != *file);
    }
}

#[test]
fn nothing_known_changes_nothing() {
    let f = files(6);
    let s = suggest(&f, &vec![Traits::default(); 6]);
    assert!(s.is_same() && s.moves.is_empty());
    let s = suggest(&f, &[]);
    assert!(s.is_same());
    assert!(suggest(&[], &[]).is_same());
    assert!(suggest(&files(1), &[traits(100.0, "8A", -10.0)]).is_same());
}

#[test]
fn a_track_nothing_is_known_of_stays_by_its_old_neighbours() {
    let f = files(5);
    // The third is unknown; the others are two groups.
    let t = [traits(120.0, "8A", -12.0), traits(170.0, "3B", -8.0), Traits::default(), traits(122.0, "9A", -12.0), traits(168.0, "4B", -8.0)];
    let s = suggest(&f, &t);
    let at = s.new.iter().position(|x| *x == f[2]).unwrap();
    assert!(at > 0, "the first stays first");
    // It moves only as far as its neighbours make it.
    assert!((at as i32 - 2).abs() <= 2, "{:?}", s.new);
}

#[test]
fn double_time_counts_as_near() {
    assert!(tempo_distance(70.0, 140.0) < tempo_distance(70.0, 100.0));
    assert!(tempo_distance(120.0, 120.0) < tempo_distance(70.0, 140.0));
    assert!(tempo_distance(100.0, 160.0) >= 1.0 - 1e-9);
}
