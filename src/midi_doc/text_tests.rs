//! A song as text says all that a MIDI file does, and tracks come and go without loss.

use super::super::edit::Edit;
use super::super::setup::Setup;
use super::super::tests::{Dice, any_edit, list, random_file};
use super::*;

fn again(song: &MidiSong) -> MidiSong {
    let text = song.text();
    let read = MidiSong::read_text(&text).unwrap();
    assert!(read.damage.is_empty(), "{:?}\n{text}", read.damage);
    read
}

#[test]
fn every_event_of_thousands_of_random_songs_survives_as_text() {
    let mut d = Dice(0x51_AB12_3477);
    for round in 0..3000 {
        let (bytes, events) = random_file(&mut d);
        let mut song = MidiSong::read(&bytes).unwrap();
        assert_eq!(list(&again(&song).bytes()), events, "round {round}\n{}", song.text());
        for _ in 0..d.under(6) {
            let edit = any_edit(&song, &mut d);
            song.edit(&[edit]);
        }
        let read = again(&song);
        assert_eq!(list(&read.packed()), list(&song.packed()), "round {round}, edited\n{}", song.text());
        assert_eq!(read.text(), song.text());
    }
}

#[test]
fn what_a_track_is_played_with_is_kept_and_so_is_what_isnt_known() {
    let mut song = MidiSong::new();
    let patch = crate::fm::sounds::patches()[3].clone();
    song.add_track(2, false);
    song.add_track(3, true);
    let font = FontSound { path: PathBuf::from("/My sounds/Big = font.sf2"), bank: 8, program: 4, name: "Warm  pad".into() };
    for (t, instrument) in [(1, Instrument::Fm(Arc::new(FmSound { name: "Bell".into(), patch, rest: vec!["later = 4".into()] }))), (2, Instrument::Font(Arc::new(font))), (3, Instrument::MadeDrums)] {
        song.set_up(t, Setup { instrument, level: 0.35, pan: -0.1, rest: Vec::new() }, false);
        song.name_track(t, &format!("Track = {t} \u{e9}"));
    }
    song.tracks[2].mute = true;
    let read = again(&song);
    for (a, b) in song.tracks.iter().zip(&read.tracks) {
        assert_eq!((&a.setup, a.mute, a.solo, a.name()), (&b.setup, b.mute, b.solo, b.name()));
    }
    let text = song.text().replace("ticks = 480", "ticks = 480\nweather = fine").replace("mute = yes", "mute = yes\nsidechain = 4");
    let read = MidiSong::read_text(&text).unwrap();
    assert_eq!((read.unknown_lines(), read.damage.len()), (3, 0));
    assert!(read.text().contains("weather = fine") && read.text().contains("sidechain = 4") && read.text().contains("later = 4"));
}

#[test]
fn lines_that_cant_be_understood_are_said_and_the_file_is_safe() {
    let whole = MidiSong::new().text();
    for line in ["5 note 1 C4 200 4", "5 note 17 C4 90 4", "5 note 1 H4 90 4", "5 warble 3", "5 end @9", "5 raw 12 13", "5 raw FF 2F 00", "5 raw FF 03 09 41", "99999999999999999999 tempo 5", "5 bend 1 9000", "5 note 1 C4 90 4 5 6"] {
        let song = MidiSong::read_text(&format!("{whole}{line}\n")).unwrap();
        assert_eq!(song.damage.len(), 1, "{line}");
    }
    assert!(MidiSong::read_text("Limoniter song 1\n").is_err() && MidiSong::read_text("MThd").is_err());
    let path = std::env::temp_dir().join(format!("limoniter-song-{}.limsong", std::process::id()));
    std::fs::write(&path, format!("{whole}5 warble 3\n")).unwrap();
    let mut song = MidiSong::open_text(&path).unwrap();
    assert!(song.save_text(&path).is_err() && std::fs::read_to_string(&path).unwrap().contains("warble"));
    let _ = std::fs::remove_file(&path);
    // Cut short or spoilt anywhere, it never panics.
    let mut d = Dice(99);
    let (bytes, _) = random_file(&mut d);
    let text = MidiSong::read(&bytes).unwrap().text();
    for _ in 0..2000 {
        let mut b = text.clone().into_bytes();
        let at = d.under(b.len() as u64) as usize;
        if d.under(2) == 0 { b.truncate(at) } else { b[at] = d.under(128) as u8 }
        if let Ok(song) = MidiSong::read_text(&String::from_utf8_lossy(&b)) {
            let packed = song.packed();
            assert!(MidiSong::read(&packed).is_ok_and(|s| s.damage.is_empty()));
        }
    }
}

#[test]
fn keys_have_names_there_and_back() {
    assert!((0..128).all(|k| key_of(&key_name(k)) == Some(k)));
    assert_eq!((key_name(60), key_of("c#-1"), key_of("C10"), key_of("")), ("C4".to_string(), Some(1), None, None));
}

#[test]
fn notes_go_by_the_clipboard() {
    let note = NewNote { channel: 9, key: 38, velocity: 100, start: 960, length: Some(120), release: 64 };
    let (beat, notes) = notes_of(&notes_text(&[NewNote { start: 1440, length: None, ..note }, note], 480)).unwrap();
    assert_eq!((beat, notes), (480, vec![NewNote { start: 480, length: None, ..note }, NewNote { start: 0, ..note }]));
    assert!(notes_of("hello").is_none() && notes_of("Limoniter notes 480\nwhat").is_none() && notes_of("Limoniter notes 0\n").is_none());
}

#[test]
fn tracks_come_go_and_move_and_undo_puts_every_byte_back() {
    let mut d = Dice(7_777_777);
    for round in 0..600 {
        let (bytes, _) = random_file(&mut d);
        let mut song = MidiSong::read(&bytes).unwrap();
        let mut texts = vec![(song.format, song.text())];
        for _ in 0..12 {
            let (tracks, steps) = (song.tracks.len() as u64, song.undo.len());
            let (t, u) = (d.under(tracks) as usize, d.under(tracks) as usize);
            match d.under(8) {
                0 => _ = song.add_track(t, d.under(2) == 0),
                1 => _ = song.remove_track(t),
                2 => _ = song.move_track(t, u),
                3 => _ = song.name_track(t, ["", "Bass", "\u{e9}tude"][d.under(3) as usize]),
                4 => _ = song.split_track(t),
                5 => song.set_signature(d.under(1000), 3 + d.under(4) as u8, 4),
                6 => _ = song.set_up(t, Setup { level: d.under(100) as f32 / 50.0, ..Setup::default() }, d.under(2) == 0),
                _ => {
                    let edit = any_edit(&song, &mut d);
                    song.edit(&[edit]);
                }
            }
            if song.undo.len() > steps {
                texts.push((song.format, song.text()));
            } else {
                *texts.last_mut().unwrap() = (song.format, song.text());
            }
            assert!(song.format != 0 || song.tracks.len() == 1 || bytes[9] == 0 && bytes[11] > 1, "round {round}");
        }
        for (format, text) in texts.iter().rev().skip(1) {
            assert!(song.undo());
            assert_eq!((song.format, &song.text()), (*format, text), "round {round}");
        }
        assert!(!song.undo() && song.unchanged());
        assert_eq!(song.bytes(), bytes);
        for (_, text) in &texts[1..] {
            assert!(song.redo());
            assert_eq!(&song.text(), text, "round {round}, forward");
        }
    }
}

#[test]
fn a_track_taken_out_leaves_the_tempo_and_a_split_one_loses_nothing() {
    let mut song = MidiSong::new();
    assert!(song.is_conductor(0) && !song.remove_track(1), "there's always one to play");
    song.add_track(2, false);
    let note = |channel, start| NewNote { channel, key: 60, velocity: 90, start, length: Some(10), release: 64 };
    song.edit(&[Edit::AddNote(1, note(0, 0)), Edit::AddNote(1, note(3, 5)), Edit::AddPoint(1, 100, What::Tempo(400_000)), Edit::AddNote(1, note(9, 7))]).unwrap();
    let before = list(&song.packed()).concat().len();
    assert_eq!(song.split_track(1), 3);
    assert_eq!(song.tracks.iter().map(Track::channels).collect::<Vec<_>>(), [0, 1, 8, 1 << 9, 0]);
    assert_eq!(list(&song.packed()).concat().len(), before + 2, "two more end marks");
    assert!(song.remove_track(1));
    assert_eq!(song.tempo_at(200).map(|t| t.3), Some(400_000), "the tempo was the whole song's");
    assert_eq!((song.signatures(), song.free_channel()), (vec![(0, 4, 4)], 0));
    song.set_signature(50, 6, 8);
    assert_eq!(song.signatures(), vec![(0, 6, 8)]);
}

#[test]
fn a_slider_is_one_step_and_the_saved_state_is_a_place_to_come_back_to() {
    let mut song = MidiSong::new();
    let at = |level: f32| Setup { level, ..Setup::default() };
    song.set_up(1, at(0.9), false);
    (0..8).for_each(|i| _ = song.set_up(1, at(0.8 - i as f32 / 10.0), true));
    assert!(song.undo() && song.unchanged() && !song.can_undo());
    song.redo();
    song.saved_as(Vec::new());
    song.set_up(1, at(0.5), true);
    assert!(!song.unchanged());
    song.undo();
    assert!(song.unchanged());
    assert_eq!(song.left_out(), (vec![], vec![1]));
}
