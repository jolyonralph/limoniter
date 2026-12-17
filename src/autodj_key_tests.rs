use super::*;
use crate::autodj_made::{self as made, Timbre};

/// Feeds a made sound (the same on both sides) to a key meter, as the analysis thread does.
fn heard(x: &[f32]) -> Heard {
    let mut meter = KeyMeter::new(made::RATE);
    let stereo: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
    for block in stereo.chunks(4096) {
        meter.push(block);
    }
    meter.finish()
}

#[test]
fn camelot_keys_are_where_the_wheel_puts_them() {
    // C major is 8B and A minor 8A; the wheel goes round the circle of fifths.
    assert_eq!(Camelot::from_pitch(0, false), Camelot { number: 8, minor: false });
    assert_eq!(Camelot::from_pitch(9, true), Camelot { number: 8, minor: true });
    assert_eq!(Camelot::from_pitch(7, false).name(), "9B");
    assert_eq!(Camelot::from_pitch(4, true).name(), "9A");
    for key in Camelot::all() {
        assert_eq!(Camelot::parse(&key.name()), Some(key));
        assert_eq!(Camelot::from_pitch(key.tonic(), key.minor), key, "{}", key.name());
    }
    assert_eq!(Camelot::from_pitch(9, true).words(), "A minor");
    assert_eq!(Camelot::from_pitch(3, false).words(), "Eb major");
    // The tags' own spellings read as the same keys.
    assert_eq!(Camelot::parse("Am"), Some(Camelot::from_pitch(9, true)));
    assert_eq!(Camelot::parse("F# minor"), Some(Camelot::from_pitch(6, true)));
}

#[test]
fn the_key_of_chords_in_each_of_the_24_keys_is_found() {
    let (mut exact, mut mixes, mut total) = (0, 0, 0);
    let mut missed = Vec::new();
    let mut confidences = Vec::new();
    for timbre in [Timbre::Soft, Timbre::Bright] {
        for key in Camelot::all() {
            let x = made::progression(key.tonic(), key.minor, 40.0, 2.0, timbre);
            let h = heard(&x);
            confidences.push(h.overall.map_or(0, |o| o.1));
            total += 1;
            let found = h.overall.map(|(k, _)| k);
            if found == Some(key) {
                exact += 1;
            }
            if found.is_some_and(|k| k.distance(key) <= 0.1 + 1e-9) {
                mixes += 1;
            } else {
                missed.push((key.name(), found.map(Camelot::name)));
            }
        }
    }
    confidences.sort_unstable();
    println!("KEYFIGURES chords: {exact} of {total} exact, {mixes} of {total} the key or one that mixes with it; missed {missed:?}; confidence from {} to {}, middle {}", confidences[0], confidences[confidences.len() - 1], confidences[confidences.len() / 2]);
    assert!(exact * 100 >= total * 85, "{exact} of {total}");
    assert!(mixes * 100 >= total * 95, "{mixes} of {total}");
}

#[test]
fn the_key_of_scales_ending_on_the_tonic_is_found() {
    let (mut exact, mut mixes, mut total) = (0, 0, 0);
    for key in Camelot::all() {
        let x = made::scale(key.tonic(), key.minor, 40.0, Timbre::Soft);
        let found = heard(&x).overall.map(|(k, _)| k);
        total += 1;
        exact += usize::from(found == Some(key));
        mixes += usize::from(found.is_some_and(|k| k.distance(key) <= 0.1 + 1e-9));
    }
    println!("KEYFIGURES scales: {exact} of {total} exact, {mixes} of {total} the key or one that mixes with it");
    assert!(mixes * 100 >= total * 85, "{mixes} of {total}");
}

#[test]
fn drums_over_the_chords_do_not_hide_the_key() {
    let (mut exact, mut mixes, mut total) = (0, 0, 0);
    for key in Camelot::all() {
        let mut x = made::progression(key.tonic(), key.minor, 40.0, 2.0, Timbre::Soft);
        let mut seed = 7;
        let mut t = 0.0;
        while t < 39.0 {
            made::kick(&mut x, t, 0.8);
            made::hat(&mut x, t + 0.25, 0.3, &mut seed);
            t += 0.5;
        }
        total += 1;
        let found = heard(&x).overall.map(|(k, _)| k);
        exact += usize::from(found == Some(key));
        mixes += usize::from(found.is_some_and(|k| k.distance(key) <= 0.1 + 1e-9));
    }
    println!("KEYFIGURES chords with drums: {exact} of {total} exact, {mixes} of {total} the key or one that mixes with it");
    assert!(mixes * 100 >= total * 85, "{mixes} of {total}");
}

#[test]
fn a_key_change_makes_a_second_section_where_it_happens() {
    let first = made::progression(0, false, 48.0, 2.0, Timbre::Soft);
    let second = made::progression(4, false, 48.0, 2.0, Timbre::Soft);
    let x: Vec<f32> = first.into_iter().chain(second).collect();
    let h = heard(&x);
    println!("KEYFIGURES change: {:?}", h.sections);
    assert_eq!(h.sections.len(), 2, "{:?}", h.sections);
    assert_eq!((h.sections[0].1, h.sections[1].1), (Camelot::from_pitch(0, false), Camelot::from_pitch(4, false)));
    assert!((h.sections[1].0 - 48.0).abs() <= 8.0, "the change is found at {} s", h.sections[1].0);
    assert!(h.sections.iter().all(|s| s.2 >= SURE), "and sure: {:?}", h.sections);
    // One steady key is one section, not several.
    let steady = heard(&made::progression(2, true, 90.0, 2.0, Timbre::Soft));
    assert_eq!(steady.sections.len(), 1, "{:?}", steady.sections);
}

#[test]
fn noise_and_drums_and_silence_have_no_sure_key() {
    let mut x = vec![0.0f32; 44_100 * 40];
    let mut seed = 99u32;
    for v in &mut x {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *v = ((seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * 0.3;
    }
    let noise = heard(&x);
    assert!(noise.marks().iter().all(|m| m.confidence < SURE), "noise: {:?}", noise.sections);
    let mut drums = vec![0.0f32; 44_100 * 40];
    let mut t = 0.0;
    while t < 39.0 {
        made::kick(&mut drums, t, 0.9);
        t += 0.5;
    }
    let beats = heard(&drums);
    assert!(beats.sections.iter().all(|s| s.2 < SURE), "drums alone: {:?}", beats.sections);
    let quiet = heard(&vec![0.0f32; 44_100 * 30]);
    assert!(quiet.sections.is_empty() && quiet.overall.is_none() && quiet.marks().is_empty());
    println!("KEYFIGURES noise: {:?}; drums: {:?}", noise.overall, beats.overall);
}

#[test]
fn a_tempo_change_by_the_stretcher_keeps_the_key() {
    // A chord progression played 6% faster and 6% slower through the stretcher is in the same key.
    let key = Camelot::from_pitch(2, true);
    let x = made::progression(key.tonic(), key.minor, 40.0, 2.0, Timbre::Soft);
    for ratio in [1.0 / 1.06, 1.06] {
        let stretched = crate::sound_pitch::stretch(std::slice::from_ref(&x), ratio, f64::from(made::RATE));
        let found = heard(&stretched[0]).overall.map(|(k, _)| k);
        assert_eq!(found, Some(key), "at a ratio of {ratio}");
    }
}

#[test]
fn a_key_set_by_hand_is_sure_and_replaces_the_heard_one() {
    let mut a = Analysis::default();
    a.later.keys.marks = vec![Mark { at: 0.0, what: "8A".into(), confidence: 70 }, Mark { at: 60.0, what: "9A".into(), confidence: 30 }, Mark { at: 90.0, what: "10A".into(), confidence: 80 }];
    a.silence.length = 120.0;
    assert_eq!(a.key_at(10.0), Some((Camelot { number: 8, minor: true }, 70)));
    assert_eq!(a.key_at(70.0), None, "a section that isn't sure says nothing");
    assert_eq!(a.key_at(100.0).map(|k| k.0.number), Some(10));
    assert_eq!(a.key_overall().map(|k| k.0.number), Some(8), "the longest sure section");
    a.set_key_by_hand(Some(Camelot { number: 3, minor: false }));
    assert_eq!(a.key_at(10.0), Some((Camelot { number: 3, minor: false }, 100)));
    assert_eq!(a.by_hand, vec!["key 3B".to_string()]);
    a.set_key_by_hand(None);
    assert!(a.by_hand.is_empty() && a.key_at(10.0).is_some());
}

#[test]
fn the_analysis_writes_the_keys_with_their_own_version_and_reads_them_back() {
    let dir = made::folder("keyfile");
    let x = made::progression(7, false, 40.0, 2.0, Timbre::Soft);
    let a = made::analysed(&dir, "g-major.wav", &x);
    assert_eq!(a.later.keys.version, VERSION);
    let found = a.key_overall().map(|k| k.0).expect("a key");
    assert!(found.distance(Camelot::from_pitch(7, false)) <= 0.1 + 1e-9, "{:?}", a.later.keys);
    let back = Analysis::from_text(&a.to_text()).unwrap();
    assert_eq!(back.later.keys, a.later.keys);
    // A file kept with an older key analyser is listened to again for the keys alone.
    let mut old = a.clone();
    old.later.keys.version = 0;
    let outdated = old.outdated();
    assert!(outdated.keys && !outdated.beats && !outdated.loudness, "{outdated:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shelf_keeps_a_key_set_by_hand_in_the_data_file_and_takes_it_out_again() {
    let dir = made::folder("keyshelf");
    let store = dir.join("autodj");
    let shelf = crate::autodj_store::Shelf::new(Some(store.clone()));
    let mut a = Analysis { hash: "cd34".into(), file: "/music/a song.flac".into(), ..Analysis::default() };
    a.by_hand = vec!["start 0.5".into()];
    a.later.keys.marks = vec![Mark { at: 0.0, what: "8A".into(), confidence: 80 }];
    shelf.put("/music/a song.flac", a);
    let key = Camelot { number: 5, minor: false };
    assert!(shelf.set_key("/music/a song.flac", Some(key)));
    assert_eq!(shelf.peek("/music/a song.flac").unwrap().key_at(1.0), Some((key, 100)));
    let on_disk = Analysis::from_text(&std::fs::read_to_string(store.join("cd34.txt")).unwrap()).unwrap();
    assert_eq!(on_disk.by_hand, vec!["start 0.5".to_string(), "key 5B".to_string()]);
    assert_eq!(on_disk.later.keys.marks.len(), 1, "what was heard is not touched");
    assert!(shelf.set_key("/music/a song.flac", None));
    let on_disk = Analysis::from_text(&std::fs::read_to_string(store.join("cd34.txt")).unwrap()).unwrap();
    assert_eq!(on_disk.by_hand, vec!["start 0.5".to_string()]);
    assert!(!shelf.set_key("/music/not analysed.flac", Some(key)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_that_could_be_two_is_less_sure_than_one_that_cannot() {
    // C major (index 0) fits well. With nothing close behind it, it is sure; with its relative minor (A minor, index 21)
    // a hair behind it is less so, though the two mix with the same tracks; with a key that does not mix (F sharp
    // major, index 6) a hair behind, it is not sure at all.
    let mut r = [0.0f32; 24];
    r[0] = 0.8;
    let clear = confidence(0, &r);
    r[21] = 0.79;
    let relative = confidence(0, &r);
    r[21] = 0.0;
    r[6] = 0.79;
    let far = confidence(0, &r);
    println!("KEYFIGURES a tie: {clear} when clear, {relative} against the relative minor, {far} against a key that does not mix");
    assert!(clear == 100 && relative < clear && relative >= 40, "{clear} {relative}");
    assert!(far < relative, "{far} {relative}");
}
