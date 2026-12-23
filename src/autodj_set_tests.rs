use super::*;
use crate::autodj::Mode;
use crate::autodj_store::{Analysis, Hand, Shelf, hand_lines};
use crate::autodj::Kind;

/// A folder of the test's own, emptied first.
fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-djset-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entry(file: &str) -> Entry {
    Entry { file: file.to_string(), seconds: Some(200.4), title: format!("Title of {file}") }
}

/// A set with every kind of thing in it, over four tracks in `dir`.
fn full(dir: &Path) -> Set {
    let f = |n: &str| n.split('/').fold(dir.to_path_buf(), |p, s| p.join(s)).to_string_lossy().into_owned();
    let mut hands = HashMap::new();
    hands.insert(f("b.mp3"), vec!["transition crossfade 6.0 at 190.0".to_string(), "gain -2.5 dB".to_string()]);
    hands.insert(f("c.mp3"), vec!["tempo 124.000".to_string(), "downbeat 0.310".to_string(), "key 8A".to_string()]);
    Set {
        entries: ["a.mp3", "b.mp3", "c.mp3", "sub/d.mp3"].iter().map(|n| entry(&f(n))).collect(),
        choice: Choice { mode: Mode::Club, level: false, whole: true, smooth: Some(5.0), tempo: 10.0 },
        ends: Ends { start: Some(f("a.mp3")), end: Some(f("sub/d.mp3")) },
        wishes: Wishes { pins: vec![(f("c.mp3"), 2)], groups: vec![vec![f("b.mp3"), f("c.mp3")]], shape: Shape::BuildAndWind, ..Default::default() },
        hands,
    }
}

#[test]
fn a_set_written_and_read_back_holds_the_order_the_choice_the_rules_and_every_setting_by_hand() {
    let dir = temp("round");
    let set = full(&dir);
    let text = write(&set, &dir);
    let read = parse(&text, &dir);
    let files: Vec<String> = read.tracks.iter().map(|t| t.file.clone()).collect();
    let wanted: Vec<String> = set.entries.iter().map(|e| e.file.clone()).collect();
    assert_eq!(files, wanted, "the order, made whole again from the set's folder");
    assert_eq!(read.choice, Some(set.choice));
    assert_eq!(read.version, VERSION);
    assert_eq!(read.ends(&files), set.ends);
    assert_eq!(read.wishes(&files), set.wishes);
    let mut hands = read.hands(&files);
    hands.sort();
    let mut was: Vec<(String, Vec<String>)> = set.hands.clone().into_iter().collect();
    was.sort();
    assert_eq!(hands, was);
}

#[test]
fn paths_inside_the_sets_folder_are_written_relative_and_the_set_moves_with_its_music() {
    let dir = temp("relative");
    let elsewhere = temp("elsewhere");
    let outside = elsewhere.join("far.mp3").to_string_lossy().into_owned();
    let mut set = full(&dir);
    set.entries.push(entry(&outside));
    let text = write(&set, &dir);
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(lines[..4], ["a.mp3", "b.mp3", "c.mp3", "sub/d.mp3"]);
    assert_eq!(lines[4], outside, "a file outside the folder keeps its whole path");
    // The folder and its music moved together: the same text, read from a new place, finds the same tracks.
    let moved = temp("moved");
    let read = parse(&text, &moved);
    assert_eq!(read.tracks[1].file, moved.join("b.mp3").to_string_lossy());
    assert_eq!(read.tracks[3].file, moved.join("sub").join("d.mp3").to_string_lossy());
}

#[test]
fn a_file_missing_where_the_set_says_is_found_by_name_below_the_sets_folder_and_the_rest_are_said() {
    let dir = temp("found");
    std::fs::create_dir_all(dir.join("new place/deeper")).unwrap();
    std::fs::create_dir_all(dir.join("other")).unwrap();
    std::fs::write(dir.join("new place/deeper/Song One.mp3"), b"x").unwrap();
    std::fs::write(dir.join("other/Song Two.MP3"), b"x").unwrap();
    std::fs::write(dir.join("here.mp3"), b"x").unwrap();
    // Two files of one name: the one whose folders match the old path better is taken.
    std::fs::create_dir_all(dir.join("x/album")).unwrap();
    std::fs::create_dir_all(dir.join("y/other album")).unwrap();
    std::fs::write(dir.join("x/album/01.mp3"), b"x").unwrap();
    std::fs::write(dir.join("y/other album/01.mp3"), b"x").unwrap();
    let old = |n: &str| n.split('/').fold(dir.clone(), |p, s| p.join(s)).to_string_lossy().into_owned();
    let asked = vec![old("here.mp3"), old("old place/Song One.mp3"), old("song two.mp3"), old("gone/Never.mp3"), old("album/01.mp3")];
    let (found, missing) = locate(&asked, &dir);
    assert_eq!(found[0], asked[0], "a file where the set says stays");
    assert_eq!(found[1], old("new place/deeper/Song One.mp3"));
    assert_eq!(found[2], old("other/Song Two.MP3"), "the name is matched whatever the case");
    assert_eq!(found[3], asked[3], "a missing track keeps its place in the list");
    assert_eq!(found[4], old("x/album/01.mp3"));
    assert_eq!(missing, vec![asked[3].clone()]);
}

#[test]
fn a_plain_player_and_older_limoniter_read_the_set_as_a_playlist_in_order() {
    let dir = temp("older");
    let set = full(&dir);
    let text = write(&set, &dir);
    assert!(text.starts_with("#EXTM3U\n") && text.contains("#EXTINF:200,Title of "));
    assert_eq!(plain_files(&text, &dir), set.entries.iter().map(|e| e.file.clone()).collect::<Vec<_>>());
    assert!(is_set(&text));
    assert!(!is_set("#EXTM3U\n#EXTINF:1,x\na.mp3\n"));
}

#[test]
fn lines_from_a_newer_version_and_nonsense_are_skipped_not_refused() {
    let dir = temp("newer");
    let text = "#EXTM3U\n#LIMONITER-DJ version 7\n#LIMONITER-DJ choice mode=dj sparkle=yes tempo=6.0\n#LIMONITER-DJ swirl 3 4\n#LIMONITER-DJ hand wobble 12\n#LIMONITER-DJ hand tempo banana\n#LIMONITER-DJ hand tempo 120\n#LIMONITER-DJ pin zero\n#LIMONITER-DJ\n#LIMONITER-DJX start\n#EXTINF:1,a\na.mp3\n#LIMONITER-DJ end\n#EXTINF:1,b\nb.mp3\n";
    let read = parse(text, &dir);
    assert_eq!(read.version, 7);
    assert_eq!(read.choice.map(|c| c.mode), Some(Mode::Dj));
    assert_eq!(read.tracks.len(), 2);
    assert_eq!(read.tracks[0].hands, vec!["tempo 120.000".to_string()], "what is understood is kept, and the nonsense dropped");
    assert!(!read.tracks[0].start && read.tracks[0].pin.is_none(), "an unknown word or a bad number does nothing");
    assert!(read.tracks[1].end);
}

#[test]
fn a_hand_made_set_with_a_start_that_is_also_the_end_or_a_pin_on_the_start_is_eased() {
    let dir = temp("eased");
    let text = "#LIMONITER-DJ start\n#LIMONITER-DJ end\n#LIMONITER-DJ pin 1\na.mp3\n#LIMONITER-DJ pin 2\nb.mp3\n";
    let read = parse(text, &dir);
    let files: Vec<String> = read.tracks.iter().map(|t| t.file.clone()).collect();
    let ends = read.ends(&files);
    assert_eq!(ends.start.as_deref(), Some(files[0].as_str()));
    assert_eq!(ends.end, None, "a track can't both start and end");
    assert_eq!(read.wishes(&files).pins, vec![(files[1].clone(), 1)], "the start isn't also pinned");
}

#[test]
fn settings_are_laid_quietly_where_the_track_has_none_and_asked_about_where_they_differ() {
    let hands = vec![
        ("/m/a.mp3".to_string(), vec!["tempo 124.000".to_string(), "key 8A".to_string(), "gain -1.0 dB".to_string()]),
        ("/m/b.mp3".to_string(), vec!["tempo 90.000".to_string()]),
    ];
    let mine = |f: &str| match f {
        "/m/a.mp3" => vec!["tempo 62.000".to_string(), "gain -1.0 dB".to_string()],
        _ => Vec::new(),
    };
    let p = plan(&hands, &mine);
    assert_eq!(p.quiet, vec![("/m/a.mp3".to_string(), vec!["key 8A".to_string()]), ("/m/b.mp3".to_string(), vec!["tempo 90.000".to_string()])]);
    assert_eq!(p.differ, vec![Difference { file: "/m/a.mp3".into(), set: "tempo 124.000".into(), mine: "tempo 62.000".into() }]);
    let same = plan(&hands[..1], &|_| hands[0].1.clone());
    assert!(same.quiet.is_empty() && same.differ.is_empty(), "the same settings need nothing");
}

#[test]
fn every_kind_of_setting_by_hand_reads_back_the_same_from_a_track_and_a_set() {
    let mut a = Analysis::default();
    a.set_transition_by_hand(Some(Hand { kind: Kind::Overlap, length: 3.0, at: Some(100.0) }));
    a.by_hand.push("gain -2 dB".to_string());
    a.set_rhythm_by_hand("tempo", Some(62.0));
    a.set_rhythm_by_hand("downbeat", Some(0.31));
    a.set_key_by_hand(Some(crate::autodj_order::Camelot { number: 3, minor: false }));
    let lines = hand_lines(&a);
    assert_eq!(lines, ["transition overlap 3.0 at 100.0", "gain -2.0 dB", "tempo 62.000", "downbeat 0.310", "key 3B"]);
    // Laid on a track on a shelf and on one that has never been analysed, then read from the shelf and the disk.
    let store = temp("kinds-store");
    let shelf = Shelf::new(Some(store.clone()));
    let music = temp("kinds-music");
    let on_shelf = music.join("on shelf.wav").to_string_lossy().into_owned();
    let on_disk = music.join("on disk.wav").to_string_lossy().into_owned();
    std::fs::write(&on_shelf, b"RIFF one").unwrap();
    std::fs::write(&on_disk, b"RIFF two").unwrap();
    shelf.put(&on_shelf, Analysis { hash: "ab12".into(), file: on_shelf.clone(), ..Analysis::default() });
    assert!(shelf.lay_by_hand(&on_shelf, &lines));
    assert!(shelf.lay_by_hand(&on_disk, &lines));
    assert_eq!(shelf.hand_known(&on_shelf), lines);
    assert_eq!(shelf.hand_known(&on_disk), lines, "from the data file, through the index");
    assert!(!shelf.lay_by_hand(&music.join("missing.wav").to_string_lossy(), &lines), "no file, nowhere to put them");
    // A shelf that has never seen the file reads the same from the disk.
    assert_eq!(Shelf::new(Some(store)).hand_known(&on_disk), lines);
}
