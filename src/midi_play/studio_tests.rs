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
    let here = render(&layout.data(&song, &|_| false), parts(&layout.seats, &mut no_font(), None).0);
    let size = |sound: &[f32]| (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
    let apart: Vec<f32> = preview.iter().zip(&here).map(|(a, b)| a - b).collect();
    assert!(size(&preview) > 0.01);
    assert!(size(&apart) < size(&preview) * 0.02, "{} of {}", size(&apart), size(&preview));
}

#[test]
fn muted_tracks_are_left_out_and_solo_comes_before_mute() {
    let mut song = four_tracks();
    let heard = |song: &MidiSong| {
        let mut parts: Vec<u8> = Layout::new(song).data(song, &|_| false).notes.iter().map(|n| n.part).collect();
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
    assert_eq!(layout.data(&song, &|_| false).notes.len(), 80, "none is lost");
    assert!(usize::from(layout.drums()) < made.len());
}

/// By hand: LIMONITER_FONTS names SoundFonts, with `|` between. Each is read and plays a track beside an FM one.
#[test]
#[ignore = "reads SoundFonts the person names"]
fn by_hand_real_fonts() {
    for path in std::env::var("LIMONITER_FONTS").unwrap().split('|').map(PathBuf::from) {
        let mut fonts = Fonts::default();
        let from = std::time::Instant::now();
        // The window's thread waits for no more than the first of these.
        let mut bank = fonts.get(&path, None);
        let held = from.elapsed();
        while bank.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            bank = fonts.get(&path, None);
        }
        let (took, bank) = (from.elapsed(), bank.unwrap());
        let mut heard = 0;
        for program in [0, 33, 48, 73] {
            let mut song = four_tracks();
            song.tracks.truncate(1);
            song.tracks[0].setup.instrument = Instrument::Font(Arc::new(crate::midi_doc::setup::FontSound { path: path.clone(), bank: 0, program, name: String::new() }));
            let layout = Layout::new(&song);
            let (made, why) = parts(&layout.seats, &mut fonts, None);
            let sound = render(&layout.data(&song, &|_| false), made);
            heard += usize::from(sound.iter().any(|s| s.abs() > 0.001));
            assert!(sound.iter().all(|s| s.is_finite()));
            if let Some(why) = why {
                println!("  {program}: {why}");
            }
        }
        println!("{}: read in {took:?} with the window held for {held:?}, {}, {heard} of 4 sounds heard", path.display(), if bank.is_ok() { "fine" } else { "NOT READ" });
    }
}

#[test]
fn the_sounds_a_song_asks_for_are_all_it_can_play() {
    let font = PathBuf::from("chosen.sf2");
    let ask = |tracks: &[Vec<u8>]| {
        let song = MidiSong::read(&file(1, 96, tracks)).unwrap();
        let mut song = song.clone();
        song.tracks[0].mute = true;
        let mut asked = asked(&song, &Layout::new(&song), Some(&font));
        assert!(asked.len() <= 1);
        asked.pop().map_or_else(Vec::new, |a| a.1.into_iter().collect::<Vec<_>>())
    };
    let note = |channel: u8| [(0, vec![0x90 | channel, 60, 100]), (96, vec![0x80 | channel, 60, 0])];
    let with = |first: Vec<(u32, Vec<u8>)>, channel: u8| track(&[first, note(channel).to_vec()].concat());
    // A piano, if nothing says; just what's said, if it is; and a kit on the drums' channel.
    assert_eq!(ask(&[with(vec![], 0)]), [(0, 0)]);
    assert_eq!(ask(&[with(vec![(0, vec![0xC0, 19])], 0)]), [(0, 19)]);
    assert_eq!(ask(&[with(vec![(0, vec![0xC9, 8])], 9)]), [(128, 8)]);
    assert_eq!(ask(&[with(vec![(0, vec![0xB0, 0, 8]), (0, vec![0xC0, 5])], 0)]), [(8, 5)]);
    // One that's set by another track on the channel, and every pair that going round could make.
    assert_eq!(ask(&[with(vec![], 0), track(&[(0, vec![0xC0, 7]), (200, vec![0xB0, 0, 1]), (0, vec![0xC0, 9])])]), [(0, 7), (0, 9), (1, 7), (1, 9)]);
    // Two tracks on a channel may each be the first to have a note.
    assert_eq!(ask(&[track(&[(96, vec![0xC0, 7])]), with(vec![], 0)]), [(0, 0), (0, 7)]);
}

#[test]
fn a_song_plays_while_its_soundfont_is_read() {
    let path = PathBuf::from("slow.sf2");
    let sound = crate::midi_doc::setup::FontSound { path: path.clone(), bank: 0, program: 5, name: String::new() };
    let seats = [Seat { instrument: Instrument::Font(Arc::new(sound)), drums: false }];
    let began = std::time::Instant::now();
    let reading = read_apart(|| {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        Ok(crate::soundfont::player::ready(Arc::new(crate::soundfont::SoundFont::read(&crate::soundfont::tests::tiny()).unwrap())))
    });
    assert!(began.elapsed() < std::time::Duration::from_millis(1000), "it was waited for");
    let mut fonts = no_font();
    fonts.read.push(Slot { path: path.clone(), from: Where::File(path.clone()), read: reading, seen: false });
    let note = SongData { beat: 96, notes: vec![crate::engine::song::NoteData { part: 0, key: 60, velocity: 100, start: 0, length: 96 }], end: 96, ..Default::default() };
    // Something's heard, nothing's said to be wrong, and the track can say it's loading.
    let (made, trouble) = parts(&seats, &mut fonts, None);
    let before = render(&note, made);
    assert!(before.iter().any(|v| v.abs() > 0.001) && trouble.is_none() && fonts.is_reading(&path));
    fonts.look();
    assert_eq!(fonts.arrived, 0);
    _ = fonts.read[0].read.wait();
    fonts.look();
    fonts.look();
    assert!(fonts.arrived == 1 && !fonts.is_reading(&path));
    let after = render(&note, parts(&seats, &mut fonts, None).0);
    assert!(after.iter().any(|v| v.abs() > 0.001) && after != before);
    // One that goes wrong in a way nobody thought of still comes to an end.
    assert!(read_apart(|| panic!("for the test")).wait().is_err());
}
