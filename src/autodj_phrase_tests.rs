use super::*;
use crate::autodj_made::{self as made, Song};

fn song(bpm: f64, sections: Vec<(usize, f32)>) -> Song {
    Song { bpm, tonic: 9, minor: true, sections, lead_in: 0.4 }
}

/// How far the phrase marks are from where the made song's phrase boundaries really are (bars counted from `phase`),
/// as the share of true boundaries found within a tenth of a second.
fn found_share(a: &Analysis, truth: &[f64]) -> (usize, usize) {
    let found = phrases_of(a);
    let hit = truth.iter().filter(|t| found.iter().any(|p| (p.at - **t).abs() < 0.1)).count();
    (hit, truth.len())
}

#[test]
fn phrases_of_sixteen_bars_are_found_on_the_bars_where_the_energy_changes() {
    let s = song(124.0, vec![(16, 0.3), (32, 1.0), (16, 0.25), (32, 1.0), (16, 0.3)]);
    let dir = made::folder("phrases16");
    let a = made::analysed(&dir, "sixteen.wav", &s.render());
    let bars = s.bars();
    let truth: Vec<f64> = (0..bars.len()).step_by(16).map(|b| bars[b]).collect();
    let phrases = phrases_of(&a);
    println!("PHRASEFIGURES 16: {} phrases of {:?} bars, confidence {:?}; real boundaries found {:?}", phrases.len(), phrases.first().map(|p| p.bars), phrases.first().map(|p| p.confidence), found_share(&a, &truth));
    assert_eq!(a.later.phrases.version, VERSION);
    assert!(phrases.iter().all(|p| p.bars == 16), "{phrases:?}");
    assert!(phrases[0].confidence >= 50, "{phrases:?}");
    let (hit, all) = found_share(&a, &truth);
    assert!(hit + 1 >= all.min(7), "{hit} of {all} real boundaries");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn eight_and_thirty_two_bar_phrases_are_told_from_sixteen() {
    for (length, name) in [(8usize, "eight"), (32, "thirty-two")] {
        let (low, high) = (0.3, 1.0);
        let count = if length == 8 { 16 } else { 4 };
        let sections = (0..count).map(|i| (length, if i % 2 == 0 { low } else { high })).collect();
        let s = song(128.0, sections);
        let dir = made::folder(name);
        let a = made::analysed(&dir, "song.wav", &s.render());
        let phrases = phrases_of(&a);
        println!("PHRASEFIGURES {length}: {} phrases of {:?} bars, confidence {:?}", phrases.len(), phrases.first().map(|p| p.bars), phrases.first().map(|p| p.confidence));
        assert!(!phrases.is_empty() && phrases.iter().all(|p| p.bars as usize == length), "{length}: {phrases:?}");
        assert!(phrases[0].confidence >= 40, "{length}: {phrases:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn sections_are_named_by_how_loud_and_busy_they_are() {
    let s = song(124.0, vec![(16, 0.3), (32, 1.0), (16, 0.25), (32, 1.0), (16, 0.3)]);
    let dir = made::folder("sections");
    let a = made::analysed(&dir, "sections.wav", &s.render());
    let bars = s.bars();
    let mid = |from: usize, to: usize| (bars[from] + bars[to - 1]) / 2.0;
    let named: Vec<(&str, Option<Section>)> = vec![("intro", section_at(&a, mid(0, 16)).map(|s| s.0)), ("drop", section_at(&a, mid(16, 48)).map(|s| s.0)), ("breakdown", section_at(&a, mid(48, 64)).map(|s| s.0)), ("drop", section_at(&a, mid(64, 96)).map(|s| s.0)), ("outro", section_at(&a, mid(96, 112)).map(|s| s.0))];
    println!("PHRASEFIGURES sections: {named:?} from {:?}", a.later.sections.marks);
    assert_eq!(a.later.sections.version, VERSION);
    for (want, got) in &named {
        assert_eq!(got.map(Section::word), Some(*want), "{named:?}");
    }
    assert!(a.later.sections.marks.iter().all(|m| m.confidence >= 25), "{:?}", a.later.sections.marks);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_song_that_does_not_change_has_no_sections_and_phrases_it_is_not_sure_of() {
    let s = song(124.0, vec![(96, 0.8)]);
    let dir = made::folder("steady");
    let a = made::analysed(&dir, "steady.wav", &s.render());
    let phrases = phrases_of(&a);
    println!("PHRASEFIGURES steady: {} phrases, confidence {:?}, {} sections", phrases.len(), phrases.first().map(|p| p.confidence), a.later.sections.marks.len());
    assert!(a.later.sections.marks.is_empty(), "{:?}", a.later.sections.marks);
    assert!(phrases.iter().all(|p| p.confidence < 25), "{phrases:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_track_with_no_bars_or_too_few_has_no_phrases() {
    let curve = Curve { version: 1, step: 0.1, values: vec![-14.0; 600] };
    let none = analyse(&[], 0, false, 0.0, &curve, &[]);
    assert!(none.0.is_empty() && none.1.is_empty());
    let few: Vec<f64> = (0..8).map(|b| f64::from(b) * 2.0).collect();
    let none = analyse(&few, 90, false, 0.0, &curve, &vec![1.0; 600]);
    assert!(none.0.is_empty() && none.1.is_empty(), "eight bars are no phrase");
}

#[test]
fn section_words_and_the_reading_helpers_agree_with_the_file() {
    for s in Section::ALL {
        assert_eq!(Section::from_word(s.word()), Some(s));
    }
    let mut a = Analysis::default();
    a.later.phrases.marks = vec![Mark { at: 0.5, what: "16".into(), confidence: 80 }, Mark { at: 31.0, what: "16".into(), confidence: 80 }];
    a.later.sections.marks = vec![Mark { at: 0.5, what: "intro".into(), confidence: 70 }, Mark { at: 31.0, what: "drop".into(), confidence: 60 }];
    a.curve = Curve { version: 1, step: 0.5, values: vec![-20.0, -20.0, -10.0, -10.0, -70.0, -10.0] };
    assert_eq!(phrases_of(&a).len(), 2);
    assert_eq!(section_at(&a, 10.0), Some((Section::Intro, 70)));
    assert_eq!(section_at(&a, 40.0), Some((Section::Drop, 60)));
    assert_eq!(section_at(&a, 0.1), None);
    assert_eq!(loudness_between(&a, 0.0, 1.0), Some(-20.0));
    assert_eq!(loudness_between(&a, 1.0, 3.0), Some(-10.0), "silence in the curve is not counted");
    // The text of the file keeps them.
    assert_eq!(Analysis::from_text(&a.to_text()).unwrap().later.sections, a.later.sections);
}
