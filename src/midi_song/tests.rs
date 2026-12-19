use super::*;
use crate::midi_file::tests::{file, tempo, track};
use crate::tracker::play::Player;

fn bytes(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
    file(0, 96, &[track(events)])
}

fn choices(target: Target) -> Choices {
    Choices { options: Options { target, rows_per_beat: 4, ..Options::default() }, ..Choices::default() }
}

fn render(song: Song, seconds: f64) -> Vec<f32> {
    let mut player = Player::new(Arc::new(song), 22_050);
    let mut out = vec![0.0; (22_050.0 * seconds) as usize * 2];
    player.render(&mut out);
    out
}

fn loudness(out: &[f32]) -> f32 {
    out.iter().map(|x| x.abs()).sum::<f32>() / out.len() as f32
}

fn scale() -> Vec<u8> {
    let mut ev = vec![(0, tempo(500_000))];
    for k in [60u8, 62, 64, 65, 67] {
        ev.push((0, vec![0x90, k, 100]));
        ev.push((96, vec![0x80, k, 0]));
    }
    bytes(&ev)
}

#[test]
fn a_scale_becomes_notes_in_the_right_rows_and_plays() {
    let imported = import(&scale(), "scale.mid", &choices(Target::Pc16)).unwrap();
    let song = imported.song.clone();
    assert_eq!(song.format, Format::Xm);
    assert_eq!((song.speed, song.tempo), (6, 120));
    assert_eq!(song.orders, vec![0]);
    let p = &song.patterns[0];
    assert_eq!(p.rows, 20);
    for (i, k) in [60u8, 62, 64, 65, 67].iter().enumerate() {
        let c = song.cell(p, i * 4, 0);
        assert_eq!(c.note, k - 11, "row {}", i * 4);
        assert_eq!(c.instrument, 1);
        assert!(matches!(c.vol, Vol::Set(v) if v > 20));
    }
    // The notes end where the next begins, and the last is let go of.
    assert_eq!(song.cell(p, 3, 0).note, 0);
    assert!(!song.instruments.is_empty());
    assert!(imported.song.message.contains("made by Limoniter"));
    let out = render(song, 2.0);
    assert!(loudness(&out) > 0.005, "{}", loudness(&out));
}

#[test]
fn it_plays_for_as_long_as_the_music_says() {
    let song = import(&scale(), "scale.mid", &choices(Target::Pc16)).unwrap().song;
    // Five beats at 120 beats a minute: 2.5 seconds.
    let seconds = Player::duration(&Arc::new(song)).unwrap();
    assert!((seconds - 2.5).abs() < 0.1, "{seconds}");
}

#[test]
fn tempo_changes_are_speed_and_tempo_effects() {
    let b = bytes(&[(0, tempo(500_000)), (0, vec![0x90, 60, 100]), (384, vec![0x80, 60, 0]), (0, tempo(250_000)), (0, vec![0x90, 62, 100]), (96, vec![0x80, 62, 0])]);
    let song = import(&b, "t.mid", &choices(Target::Pc8)).unwrap().song;
    let found: Vec<Fx> = (0..song.patterns[0].rows).flat_map(|r| (0..song.channels).map(move |c| (r, c))).filter(|&(r, c)| r == 16 && song.cell(&song.patterns[0], r, c).fx != Fx::None).map(|(r, c)| song.cell(&song.patterns[0], r, c).fx).collect();
    assert_eq!(found, vec![Fx::Tempo(240)]);
    // 16 rows at 120 beats a minute (2 seconds) and 4 at 240 (a quarter of a second).
    let seconds = Player::duration(&Arc::new(song)).unwrap();
    assert!((seconds - 2.25).abs() < 0.1, "{seconds}");
}

#[test]
fn drums_and_chords_use_instruments_of_their_own() {
    let b = bytes(&[
        (0, vec![0x99, 36, 110]),
        (0, vec![0x99, 42, 80]),
        (0, vec![0x90, 60, 100]),
        (0, vec![0x90, 64, 100]),
        (0, vec![0x90, 67, 100]),
        (96, vec![0x80, 60, 0]),
        (0, vec![0x80, 64, 0]),
        (0, vec![0x80, 67, 0]),
    ]);
    let song = import(&b, "d.mid", &choices(Target::Pc8)).unwrap().song;
    // Five notes at row 0 on five tracks; a kick, a hat, and the piano's chord.
    let row0: Vec<Cell> = (0..song.channels).map(|c| song.cell(&song.patterns[0], 0, c)).filter(|c| c.note != 0).collect();
    assert_eq!(row0.len(), 5);
    assert_eq!(song.instruments.len(), 3);
    let names: Vec<&str> = song.instruments.iter().map(|i| i.name.as_str()).collect();
    assert!(names.iter().any(|n| n.starts_with("Kick")), "{names:?}");
    // Drums play at one note whatever the key was.
    let drum_notes: Vec<u8> = row0.iter().filter(|c| !song.instruments[usize::from(c.instrument) - 1].name.starts_with("Piano")).map(|c| c.note).collect();
    assert_eq!(drum_notes, vec![49, 49]);
    assert!(loudness(&render(song, 0.5)) > 0.005);
}

#[test]
fn the_amiga_targets_make_a_module_with_8_bit_samples_and_four_tracks() {
    let song = import(&scale(), "s.mid", &choices(Target::Amiga4)).unwrap().song;
    assert_eq!((song.format, song.channels), (Format::Mod, 4));
    assert!(song.instruments.is_empty());
    assert!(song.samples.iter().all(|s| s.bits == 8 && s.data.iter().all(|v| v % 256 == 0)));
    assert!(song.patterns.iter().all(|p| p.rows == 64));
    assert_eq!(song.cell(&song.patterns[0], 0, 0).instrument, 1);
    let out = render(song, 1.0);
    assert!(loudness(&out) > 0.005);
}

#[test]
fn a_chord_wider_than_the_amiga_loses_inner_notes_and_says_so() {
    let mut ev = Vec::new();
    for k in [40u8, 47, 52, 56, 59, 64, 71] {
        ev.push((0, vec![0x90, k, 100]));
    }
    ev.push((96, vec![0x80, 40, 0]));
    for k in [47u8, 52, 56, 59, 64, 71] {
        ev.push((0, vec![0x80, k, 0]));
    }
    let imported = import(&bytes(&ev), "c.mid", &choices(Target::Amiga4)).unwrap();
    let placed: usize = (0..4).filter(|&c| imported.song.cell(&imported.song.patterns[0], 0, c).note != 0).count();
    assert_eq!(placed, 4);
    assert!(imported.song.message.contains("Left out to fit 4 tracks"), "{}", imported.song.message);
}

#[test]
fn a_soundfont_gives_the_instruments_and_a_missing_program_is_made() {
    let dir = std::env::temp_dir().join(format!("limoniter-midi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.sf2");
    std::fs::write(&path, crate::soundfont::tests::tiny()).unwrap();
    let b = bytes(&[(0, vec![0xC0, 5]), (0, vec![0x90, 60, 100]), (0, vec![0x90, 76, 100]), (96, vec![0x80, 60, 0]), (0, vec![0x80, 76, 0]), (0, vec![0xC1, 80]), (0, vec![0x91, 62, 100]), (96, vec![0x81, 62, 0])]);
    let c = Choices { soundfont: Some(path.clone()), ..choices(Target::Pc16) };
    let imported = import(&b, "f.mid", &c).unwrap();
    let song = &imported.song;
    // Program 5 is in the font: two samples (keys below and above 72), looped and tuned; program 80 isn't, so it's made.
    assert_eq!(song.instruments.len(), 2);
    assert_eq!(song.instruments[0].name, "Test Sine");
    let first = &song.samples[0];
    assert_eq!((first.data.len(), first.loop_kind), (400, Loop::Forward));
    assert_eq!(first.relative, 0);
    assert_eq!(song.samples[1].relative, -1);
    assert!(imported.song.message.contains("SoundFont"));
    assert!(loudness(&render(imported.song.clone(), 1.0)) > 0.005);
    // The Amiga takes the same font in 8 bits.
    let amiga = Choices { soundfont: Some(path), ..choices(Target::Amiga8) };
    let song = import(&b, "f.mid", &amiga).unwrap().song;
    assert!(song.samples.iter().all(|s| s.bits == 8));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_damaged_file_still_makes_what_was_read_and_nothing_panics() {
    let whole = scale();
    let cut = &whole[..whole.len() - 7];
    let imported = import(cut, "x.mid", &choices(Target::Pc8)).unwrap();
    assert!(imported.song.message.contains("stopped") || imported.song.message.contains("cut short"));
    for n in (0..whole.len()).step_by(3) {
        let _ = import(&whole[..n], "x.mid", &choices(Target::Pc8));
    }
    assert!(import(&bytes(&[]), "empty.mid", &choices(Target::Pc8)).is_err());
}

#[test]
fn the_choices_are_kept_as_text() {
    let c = Choices { options: Options { target: Target::Amiga8, rows_per_beat: 8, quantise: 0.5, channels: 0b101 }, soundfont: Some(PathBuf::from("/x/y.sf2")), as_module: true };
    assert_eq!(from_text(&to_text(&c)), c);
    assert_eq!(from_text("nonsense"), Choices::default());
}

#[test]
fn the_tracker_loads_a_midi_file_like_any_module() {
    let song = crate::tracker::load(&scale(), "x.mid").unwrap();
    assert_eq!(song.format, Format::Xm);
    let rmi = {
        let inner = scale();
        let mut r = b"RIFF".to_vec();
        r.extend((inner.len() as u32 + 12).to_le_bytes());
        r.extend(b"RMIDdata");
        r.extend((inner.len() as u32).to_le_bytes());
        r.extend(inner);
        r
    };
    assert!(crate::tracker::load(&rmi, "x.rmi").is_ok());
}
