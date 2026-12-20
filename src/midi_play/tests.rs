use super::*;
use crate::engine::song::What as Happens;
use crate::engine::tests::memory_asked;
use crate::midi_file::tests::{file, tempo, track};


fn song(format: u16, time: u16, tracks: &[Vec<u8>]) -> MidiSong {
    MidiSong::read(&file(format, time, tracks)).unwrap()
}

fn data(song: &MidiSong) -> SongData {
    song_data(song, |_, _| true)
}

/// Each note's part, key, first sample and the one it's let go at, at 48,000 a second.
fn notes(data: &SongData) -> Vec<(u8, u8, u64, u64)> {
    let song = Song::new(data, 48_000);
    song.events.iter().filter_map(|e| if let Happens::Note { key, end, .. } = e.what { Some((e.part, key, e.at, end)) } else { None }).collect()
}

fn player(song: MidiSong) -> Player {
    Player::new(song, &Choices::default(), 48_000, false).unwrap()
}

fn run(player: &mut Player, frames: usize, block: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    out.chunks_mut(block * 2).for_each(|b| player.render(b));
    out
}

fn loudness(sound: &[f32]) -> f32 {
    (sound.iter().map(|s| s * s).sum::<f32>() / sound.len().max(1) as f32).sqrt()
}

#[test]
fn notes_fall_on_their_exact_samples_through_tempo_changes_in_any_track() {
    // Nothing here is on a module's row. The tempo halves at tick 96, said by the second track.
    let a = track(&[(0, tempo(500_000)), (1, vec![0x90, 60, 100]), (1, vec![0x80, 60, 0]), (95, vec![0x92, 61, 100]), (96, vec![0x82, 61, 0])]);
    let b = track(&[(96, tempo(1_000_000)), (7, vec![0x90, 62, 100]), (3, vec![0x80, 62, 0])]);
    assert_eq!(notes(&data(&song(1, 96, &[a, b]))), [(0, 60, 250, 500), (2, 61, 24_500, 72_500), (0, 62, 27_500, 29_000)]);
}

#[test]
fn film_time_goes_by_the_clock_whatever_the_tempo() {
    let t = || track(&[(0, tempo(123)), (100, vec![0x90, 60, 100]), (1000, vec![0x80, 60, 0])]);
    // 25 frames of 40 ticks: a thousandth of a second each.
    assert_eq!(notes(&data(&song(0, 0xE728, &[t()]))), [(0, 60, 4800, 52_800)]);
    // 29.97 frames of 100: 3,000 ticks in 1.001 seconds.
    assert_eq!(notes(&data(&song(0, 0xE364, &[t()]))), [(0, 60, 1602, 17_618)]);
}

#[test]
fn a_type_2_files_songs_follow_one_another_each_with_its_own_tempo() {
    let a = track(&[(0, tempo(250_000)), (0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0])]);
    let b = track(&[(0, vec![0x90, 62, 100]), (96, vec![0x80, 62, 0])]);
    assert_eq!(notes(&data(&song(2, 96, &[a, b]))), [(0, 60, 0, 12_000), (0, 62, 12_000, 36_000)]);
}

#[test]
fn an_unended_note_stops_where_a_synthesizer_would() {
    let end = |events: &[(u32, Vec<u8>)], other: &[(u32, Vec<u8>)]| notes(&data(&song(1, 480, &[track(events), track(other)])))[0].3 / 50;
    let on = || (0, vec![0x90, 60, 100]);
    // To the end of the song; its key struck again; let go by another track; all the channel's notes told to stop.
    assert_eq!(end(&[on()], &[(900, vec![0x91, 1, 1]), (1, vec![0x81, 1, 1])]), 901);
    assert_eq!(end(&[on(), (70, vec![0x90, 60, 1]), (5, vec![0x80, 60, 1])], &[]), 70);
    assert_eq!(end(&[on()], &[(80, vec![0x80, 60, 0]), (500, vec![0xB0, 7, 1])]), 80);
    assert_eq!(end(&[on(), (90, vec![0xB0, 123, 0])], &[(800, vec![0xB0, 7, 1])]), 90);
}

#[test]
fn tracks_are_switched_off_and_heard_alone_and_ports_kept_apart() {
    let a = track(&[(0, vec![0xFF, 3, 1, b'A']), (0, vec![0x90, 60, 100]), (960, vec![0x80, 60, 0])]);
    let b = track(&[(0, vec![0xFF, 0x21, 1, 1]), (0, vec![0xB0, 7, 100]), (0, vec![0x90, 62, 100]), (960, vec![0x80, 62, 0])]);
    let both = song(1, 96, &[a, b]);
    let d = data(&both);
    assert_eq!((d.notes[0].part, d.notes[1].part, d.controls[0].part), (0, 16, 16));
    // A track that's off still sets its channel's volume.
    let less = song_data(&both, |t, _| t == 0);
    assert_eq!((less.notes.len(), less.controls.len(), less.end), (1, 1, d.end));
    let mut rows = rows(&both);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["A", "Track 2"]);
    rows[1].solo = true;
    assert_eq!(silent(&rows), [true, false]);
    rows[1].mute = true;
    assert_eq!(silent(&rows), [true, true]);
    let mut p = player(both);
    assert!(loudness(&run(&mut p, 2000, 500)) > 0.001);
    p.set_rows(rows);
    run(&mut p, 30_000, 500);
    assert_eq!(p.engine.sounding(), 0);
    assert!(!p.ended());
    // All in one track: its channels are what's switched.
    let one = song(0, 96, &[track(&[(0, vec![0x90, 60, 100]), (0, vec![0x99, 36, 100])])]);
    assert_eq!(super::rows(&one).iter().map(|r| r.channel).collect::<Vec<_>>(), [Some(0), Some(9)]);
}

/// Several sounds, drums, bends, the pedal, and a change of program and tempo.
fn busy() -> MidiSong {
    let mut events = vec![(0, tempo(400_000)), (0, vec![0xC0, 48]), (0, vec![0xC1, 0]), (0, vec![0xB1, 64, 127])];
    for i in 0..40u8 {
        events.push((7, vec![0x90, 50 + i % 24, 60 + i]));
        events.push((0, vec![0x91, 72 - i % 12, 90]));
        events.push((5, vec![0x99, 36 + i % 12, 100]));
        events.push((3, vec![0xE0, 0, i * 3]));
        events.push((11, vec![0x80, 50 + i % 24, 0]));
        events.push((0, vec![0x81, 72 - i % 12, 0]));
        if i % 10 == 9 {
            events.push((0, vec![0xB1, 64, 0]));
            events.push((1, vec![0xB1, 64, 127]));
            events.push((0, tempo(300_000 + u32::from(i) * 10_000)));
            events.push((0, vec![0xC0, i * 3]));
            events.push((0, vec![0xB0, 10, i * 3]));
        }
    }
    song(0, 96, &[track(&events)])
}

#[test]
fn the_block_size_makes_no_difference() {
    let sounds: Vec<Vec<f32>> = [64, 333, 1024, 5000].into_iter().map(|block| run(&mut player(busy()), 200_000, block)).collect();
    assert!(loudness(&sounds[0]) > 0.01);
    assert!(sounds.iter().all(|s| *s == sounds[0]));
}

#[test]
fn the_sound_thread_asks_for_no_memory() {
    let mut p = player(busy());
    let mut out = vec![0.0; 960];
    p.render(&mut out);
    assert_eq!(memory_asked(|| (0..400).for_each(|_| p.render(&mut out))), 0);
}

#[test]
fn a_note_sounds_at_its_pitch_for_its_length_and_bends() {
    // An organ's A, with the wheel right up half way through and a range of 12 semitones.
    let t = track(&[(0, vec![0xC0, 16]), (0, vec![0xB0, 101, 0]), (0, vec![0xB0, 100, 0]), (0, vec![0xB0, 6, 12]), (0, vec![0x90, 69, 100]), (96, vec![0xE0, 127, 127]), (96, vec![0x80, 69, 0])]);
    let out = run(&mut player(song(0, 96, &[t])), 96_000, 480);
    let left: Vec<f32> = out.iter().step_by(2).copied().collect();
    // How strong a frequency is in half a second or so, against the whole.
    let strength = |from: usize, hertz: f64| {
        let part = &left[from..from + 19_200];
        let (mut s, mut c) = (0.0, 0.0);
        for (i, v) in part.iter().enumerate() {
            let turn = std::f64::consts::TAU * hertz * i as f64 / 48_000.0;
            s += f64::from(*v) * turn.sin();
            c += f64::from(*v) * turn.cos();
        }
        s.hypot(c) / 19_200.0 / f64::from(loudness(part))
    };
    assert!(strength(2400, 440.0) > 0.4 && strength(2400, 460.0) < 0.02, "{}", strength(2400, 440.0));
    assert!(strength(26_400, 880.0) > 0.4 && strength(26_400, 440.0) < 0.02, "{}", strength(26_400, 880.0));
    // Let go at a second, and gone 0.15 s after.
    assert!(loudness(&left[47_000..48_000]) > 0.01);
    assert!(left[48_000 + 7300..].iter().all(|s| *s == 0.0));
}

#[test]
fn the_pedal_holds_a_note_until_its_up() {
    let t = |pedal: u8| song(0, 96, &[track(&[(0, vec![0xC0, 16]), (0, vec![0xB0, 64, pedal]), (0, vec![0x90, 60, 100]), (24, vec![0x80, 60, 0]), (96, vec![0xB0, 64, 0]), (96, vec![0xB0, 7, 1])])]);
    let at = |pedal, from: usize| loudness(&run(&mut player(t(pedal)), 60_000, 1000)[from * 2..(from + 2000) * 2]);
    assert!(at(127, 24_000) > 0.01 && at(0, 24_000) == 0.0);
    assert_eq!(at(127, 40_000), 0.0);
}

#[test]
fn it_seeks_loops_and_ends() {
    let t = || song(0, 96, &[track(&[(0, vec![0xC0, 16]), (0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0]), (0, vec![0x90, 72, 100]), (96, vec![0x80, 72, 0])])]);
    let mut p = player(t());
    assert!(!p.ended() && (p.time(), p.seconds()) == (0.0, 1.0));
    p.seek(0.5);
    assert_eq!(p.time(), 0.5);
    let half = run(&mut p, 24_000, 777);
    assert_eq!(p.time(), 1.0);
    // Only the second note, from its first sample (the wave itself begins at nothing).
    assert!(half[2] != 0.0);
    run(&mut p, 24_000, 777);
    assert!(p.ended());
    p.seek(0.0);
    assert!(!p.ended());
    p.set_looping(true);
    run(&mut p, 48_000 * 3 + 12_000, 480);
    assert!((p.time() - 0.25).abs() < 1e-9 && !p.ended());
    // Written out: once, three times round, and for a length of time.
    let frames = |length| render(player(t()), &[], length, 3600.0).len() / 2;
    let once = frames(Length::Once);
    assert!((48_000..48_000 + 7300).contains(&once), "{once}");
    assert_eq!(frames(Length::Loops(3)), once + 96_000);
    assert_eq!(frames(Length::Loops(1)), once);
    assert_eq!(frames(Length::Seconds(2.5)), 120_000);
    assert_eq!(render(player(t()), &[true], Length::Once, 3600.0).iter().filter(|s| **s != 0.0).count(), 0);
    assert_eq!(render(player(t()), &[], Length::Once, 0.25).len(), 24_000);
}

#[test]
fn a_soundfont_is_used_where_it_has_the_program() {
    let font = crate::soundfont::player::ready(Arc::new(crate::soundfont::SoundFont::read(&crate::soundfont::tests::tiny()).unwrap()));
    let t = track(&[(0, vec![0xC0, 5]), (0, vec![0x90, 60, 100]), (0, vec![0x90, 76, 100]), (0, vec![0xC1, 80]), (0, vec![0x91, 62, 100]), (96, vec![0x80, 60, 0]), (0, vec![0x80, 76, 0]), (0, vec![0x81, 62, 0])]);
    let d = data(&song(0, 96, &[t]));
    let heard = |font: Option<&Arc<crate::soundfont::player::Bank>>| crate::engine::remote::render(&d, sounds::parts(&Song::new(&d, 48_000), font, DRUMS), 48_000).0;
    let (with, without) = (heard(Some(&font)), heard(None));
    assert!(loudness(&with) > 0.001 && loudness(&without) > 0.001);
    assert_ne!(with, without);
}

/// As loud as the module made from the same file, near enough that switching between them is no surprise.
#[test]
fn its_about_as_loud_as_the_module() {
    let bytes = busy().bytes();
    let module = Arc::new(crate::midi_song::import(&bytes, "x.mid", &Choices::default()).unwrap().song);
    let mut old = vec![0.0; 4 * 48_000 * 2];
    crate::tracker::play::Player::new(module, 48_000).render(&mut old);
    let new = run(&mut player(busy()), 4 * 48_000, 1024);
    let ratio = loudness(&new) / loudness(&old);
    assert!((0.6..1.6).contains(&ratio), "{ratio}");
}

/// For listening and timing by hand: LIMONITER_MIDI names a file, and the sound goes beside it as a WAV.
#[test]
#[ignore = "by hand"]
fn write_a_file_as_sound() {
    let path = std::env::var("LIMONITER_MIDI").unwrap();
    let song = MidiSong::open(std::path::Path::new(&path)).unwrap();
    println!("{:?} {} tracks, {} notes", song.damage, song.tracks.len(), song.tracks.iter().map(|t| t.notes.len()).sum::<usize>());
    let began = std::time::Instant::now();
    let out = render(Player::new(song, &Choices::default(), 44_100, false).unwrap(), &[], Length::Once, 600.0);
    println!("{} s of sound in {:?}, loudness {}", out.len() / 88_200, began.elapsed(), loudness(&out));
    std::fs::write(format!("{path}.wav"), crate::music_export::wav(&out, 44_100)).unwrap();
}

#[test]
fn a_song_that_leaves_the_pedal_down_still_ends() {
    let t = track(&[(0, vec![0xC0, 16]), (0, vec![0xB0, 64, 127]), (0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0])]);
    let out = render(player(song(0, 96, &[t])), &[], Length::Once, 20.0);
    assert!((24_000..40_000).contains(&(out.len() / 2)), "{}", out.len() / 2);
}

/// From the file chosen to the sound saved: its own sounds, the made ones for what it hasn't, and its reverb's end.
#[test]
fn the_soundfont_chosen_plays_the_whole_file() {
    let path = std::env::temp_dir().join(format!("limoniter-midi-play-{}.sf2", std::process::id()));
    std::fs::write(&path, crate::soundfont::tests::tiny()).unwrap();
    let choices = Choices { soundfont: Some(path.clone()), ..Choices::default() };
    let sound = |program: u8, reverb: u8, choices: &Choices| {
        let t = track(&[(0, vec![0xC0, program]), (0, vec![0xB0, 91, reverb]), (0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0])]);
        render(Player::new(song(0, 96, &[t]), choices, 48_000, false).unwrap(), &[], Length::Once, 20.0)
    };
    let (own, made) = (sound(5, 0, &choices), sound(40, 0, &choices));
    let wet = sound(5, 127, &choices);
    std::fs::remove_file(path).unwrap();
    assert!(loudness(&own) > 0.01 && own != sound(5, 0, &Choices::default()));
    assert!(made == sound(40, 0, &Choices::default()), "it has no program 41");
    assert!(wet.len() > own.len() + 48_000 && wet.len() < own.len() + 48_000 * 6);
}

#[test]
fn the_sounds_of_a_big_soundfont_come_in_as_it_plays() {
    let font = crate::soundfont::player::ready(Arc::new(crate::soundfont::SoundFont::read(&crate::soundfont::tests::tiny()).unwrap()));
    let long = || song(0, 96, &[track(&[(0, vec![0xC0, 5]), (0, vec![0x90, 60, 100]), (960, vec![0x80, 60, 0])])]);
    let hear = |late: bool| {
        let mut player = Player::new(long(), &Choices::default(), 48_000, true).unwrap();
        let data = song_data(&long(), |_, _| true);
        player.late = late.then(|| Arc::new(Mutex::new(Some(sounds::parts(&Song::new(&data, 48_000), Some(&font), DRUMS)))));
        let mut out = vec![0f32; 48_000];
        player.render(&mut out[..960]);
        assert!(player.late.is_none());
        player.render(&mut out[960..]);
        out
    };
    let (own, its) = (hear(false), hear(true));
    assert!(own.iter().any(|v| v.abs() > 0.001) && own != its);
}
