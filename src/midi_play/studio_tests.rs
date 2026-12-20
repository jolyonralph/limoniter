use super::*;
use crate::engine::remote::engine;
use crate::midi_file::tests::{file, tempo, track};

fn no_font() -> Fonts {
    Fonts { chosen: || None, ..Fonts::default() }
}

fn render(data: &SongData, parts: Vec<Part>) -> Vec<f32> {
    let (mut engine, mut remote) = engine(parts, 48_000);
    remote.set_song(data);
    remote.play();
    let mut out = Vec::new();
    let (mut left, mut right) = ([0.0; 480], [0.0; 480]);
    for _ in 0..150 {
        engine.render(&mut left, &mut right);
        out.extend(left.iter().chain(&right));
    }
    out
}

/// Two tracks that share a channel, whose sound and volume one of them sets; drums; and another channel.
fn four_tracks() -> MidiSong {
    let a = track(&[(0, tempo(400_000)), (0, vec![0xC0, 19]), (0, vec![0xB0, 7, 90]), (0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0]), (0, vec![0xB0, 10, 20]), (0, vec![0x90, 64, 90]), (96, vec![0x80, 64, 0])]);
    let b = track(&[(48, vec![0x90, 72, 100]), (96, vec![0x80, 72, 0])]);
    let c = track(&[(0, vec![0x99, 36, 110]), (48, vec![0x89, 36, 0]), (0, vec![0x99, 38, 110]), (48, vec![0x89, 38, 0])]);
    let d = track(&[(0, vec![0xC3, 40]), (24, vec![0x93, 55, 80]), (192, vec![0x83, 55, 0])]);
    MidiSong::read(&file(1, 96, &[a, b, c, d])).unwrap()
}

#[test]
fn a_plain_midi_file_sounds_as_it_does_in_its_preview() {
    let song = four_tracks();
    let data = super::super::song_data(&song, |_, _| true);
    let preview = render(&data, sounds::parts(&crate::engine::song::Song::new(&data, 48_000), None, super::super::DRUMS));
    let layout = Layout::new(&song);
    assert_eq!(layout.seats.len(), 4);
    let here = render(&layout.data(&song), parts(&layout.seats, &mut no_font(), None).0);
    let size = |sound: &[f32]| (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
    let apart: Vec<f32> = preview.iter().zip(&here).map(|(a, b)| a - b).collect();
    assert!(size(&preview) > 0.01);
    assert!(size(&apart) < size(&preview) * 0.02, "{} of {}", size(&apart), size(&preview));
}

#[test]
fn muted_tracks_are_left_out_and_solo_comes_before_mute() {
    let mut song = four_tracks();
    let heard = |song: &MidiSong| {
        let mut parts: Vec<u8> = Layout::new(song).data(song).notes.iter().map(|n| n.part).collect();
        parts.sort_unstable();
        parts.dedup();
        parts
    };
    assert_eq!(heard(&song), [0, 1, 2, 3]);
    song.tracks[1].mute = true;
    assert_eq!(heard(&song), [0, 2, 3]);
    song.tracks[3].solo = true;
    assert_eq!(heard(&song), [3]);
}

#[test]
fn more_tracks_than_there_are_parts_share_the_last() {
    let mut song = MidiSong::new();
    for _ in 0..80 {
        let t = song.add_track(1, false);
        let new = crate::midi_doc::edit::NewNote { channel: song.tracks[t].channel().unwrap(), key: 60, velocity: 90, start: 0, length: Some(10), release: 0 };
        song.edit(&[crate::midi_doc::edit::Edit::AddNote(t, new)]).unwrap();
    }
    let layout = Layout::new(&song);
    let made = parts(&layout.seats, &mut no_font(), None).0;
    assert!(layout.seats.len() < MAX_PARTS && made.len() == layout.seats.len() + 1);
    assert_eq!(layout.data(&song).notes.len(), 80, "none is lost");
    assert!(usize::from(layout.drums()) < made.len());
}

/// By hand: LIMONITER_FONTS names SoundFonts, with `|` between. Each is read and plays a track beside an FM one.
#[test]
#[ignore = "reads SoundFonts the person names"]
fn by_hand_real_fonts() {
    for path in std::env::var("LIMONITER_FONTS").unwrap().split('|').map(PathBuf::from) {
        let mut fonts = Fonts::default();
        let from = std::time::Instant::now();
        let bank = fonts.get(&path);
        let took = from.elapsed();
        let mut heard = 0;
        for program in [0, 33, 48, 73] {
            let mut song = four_tracks();
            song.tracks.truncate(1);
            song.tracks[0].setup.instrument = Instrument::Font(Arc::new(crate::midi_doc::setup::FontSound { path: path.clone(), bank: 0, program, name: String::new() }));
            let layout = Layout::new(&song);
            let (made, why) = parts(&layout.seats, &mut fonts, None);
            let sound = render(&layout.data(&song), made);
            heard += usize::from(sound.iter().any(|s| s.abs() > 0.001));
            assert!(sound.iter().all(|s| s.is_finite()));
            if let Some(why) = why {
                println!("  {program}: {why}");
            }
        }
        println!("{}: read in {took:?}, {}, {heard} of 4 sounds heard", path.display(), if bank.is_ok() { "fine" } else { "NOT READ" });
    }
}
