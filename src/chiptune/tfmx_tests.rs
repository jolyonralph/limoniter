use super::*;

/// Where a song is among those there are, from its number in the file, where some have nothing.
pub(super) fn place_of(file: &TfmxFile, song: &str) -> usize {
    let number: usize = song.parse().unwrap();
    let [start, end, tempo] = [0, 1, 2].map(|n| word(&file.music, 0x100 + n * 0x40 + number * 2));
    file.songs.iter().position(|s| *s == (start, end, tempo)).unwrap()
}

/// Our registers for real songs, tick by tick, to set beside what the original routines write: a list of music, samples,
/// song, ticks and where to put them, in the file LIMONITER_TFMX names.
#[test]
#[ignore = "needs songs"]
fn songs_to_compare() {
    let list = std::fs::read_to_string(std::env::var("LIMONITER_TFMX").unwrap()).unwrap();
    for line in list.lines() {
        let [music, samples, song, ticks, out] = line.split('|').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let read = |path: &str| crate::amiga_crunch::contents(&std::fs::read(path).unwrap()).into_owned();
        let file = Arc::new(TfmxFile::read(&joined(&read(music), &read(samples))).unwrap());
        let mut sequencer = Sequencer::new(file.clone(), 0);
        let song = place_of(&file, song);
        (sequencer.song, sequencer.looping) = (song, true);
        sequencer.begin();
        let mut text = String::new();
        let mut at = 0.0;
        for tick in 0..ticks.parse::<usize>().unwrap() {
            let Some(length) = sequencer.tick(&mut Vec::new()) else { break };
            text += &format!("{tick} {at:.4} {:X}", sequencer.registers().iter().take(4).enumerate().map(|(n, (_, on))| u8::from(*on) << n).sum::<u8>());
            for (r, _) in sequencer.registers() {
                text += &format!(" {:X}:{:X}:{:X}:{:X}", r.start, r.words, r.period, r.volume);
            }
            text += "\n";
            at += length;
        }
        std::fs::write(out, text).unwrap();
    }
}

/// The same songs' sound: raw stereo floats at 48,000 a second, for their seconds.
#[test]
#[ignore = "needs songs"]
fn sounds_to_compare() {
    let list = std::fs::read_to_string(std::env::var("LIMONITER_TFMX").unwrap()).unwrap();
    for line in list.lines() {
        let [music, samples, song, ticks, out] = line.split('|').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let read = |path: &str| crate::amiga_crunch::contents(&std::fs::read(path).unwrap()).into_owned();
        let whole = joined(&read(music), &read(samples));
        let song = place_of(&TfmxFile::read(&whole).unwrap(), song);
        let mut player = crate::chiptune::open(&whole, "").unwrap().player(song, 48_000, Default::default()).unwrap();
        let mut sound = vec![0f32; ticks.parse::<usize>().unwrap() * 960 * 2];
        player.render(&mut sound);
        std::fs::write(format!("{out}.f32"), sound.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
    }
}

/// A song of one track and voice: its steps, pattern and macro as hexadecimal, and 256 bytes of samples counting up.
pub(super) fn made(steps: &str, pattern: &str, program: &str, first_kind: bool) -> (Vec<u8>, Vec<u8>) {
    let hex = |text: &str| -> Vec<u8> {
        let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(16)).collect();
        digits.chunks(2).map(|two| (two[0] << 4 | two[1]) as u8).collect()
    };
    let mut music = b"TFMX-SONG ".to_vec();
    music.resize(0x1000, 0);
    let steps = hex(steps);
    music[0x141] = (steps.len() / 16 - 1) as u8;
    if !first_kind {
        for (n, place) in [0x800u32, 0x400, 0x600].into_iter().enumerate() {
            music[0x1D0 + n * 4..][..4].copy_from_slice(&place.to_be_bytes());
        }
    }
    music[0x800..][..steps.len()].copy_from_slice(&steps);
    for (table, lines) in [(0x400, hex(pattern)), (0x600, hex(program))] {
        let place = music.len() as u32;
        music.extend(lines);
        for n in 0..128 {
            music[table + n * 4..][..4].copy_from_slice(&place.to_be_bytes());
        }
    }
    (music, (0..=255).collect())
}

pub(super) const ONE_STEP: &str = "0000 ff00 ff00 ff00 ff00 ff00 ff00 ff00";
const ONE_NOTE: &str = "1800f000 f3400000 f4000000";

/// What the first voice is told, each tick from the one its macro begins in: where, how long, pitch, volume, and whether
/// it's on.
fn heard(song: &(Vec<u8>, Vec<u8>), ticks: usize) -> Vec<(u32, u16, u16, u8, bool)> {
    let mut sequencer = Sequencer::new(Arc::new(TfmxFile::read(&joined(&song.0, &song.1)).unwrap()), 0);
    sequencer.looping = true;
    (0..ticks + 1).map(|_| {
        sequencer.tick(&mut Vec::new());
        let (r, on) = sequencer.registers()[0];
        (r.start, r.words, r.period, r.volume, on)
    }).skip(1).collect()
}

/// Each expected line is what the original routine told the chip for the same song.
#[test]
fn a_macro_plays_as_the_original_routine_played_it() {
    let song = made(ONE_STEP, ONE_NOTE, "00000000 02000100 03000040 0d000014 08000000 01000000 11ff0002 0f010100 0b010001 04000000 08010000 04000010 07000000", false);
    let told = heard(&song, 5);
    assert_eq!(told[0], (0x100, 0x40, 0x1AC, 0x41, false));
    assert_eq!(told[1], (0x102, 0x40, 0x1AC, 0x41, true));
    assert_eq!(told[2], (0x104, 0x40, 0x1AA, 0x41, true));
    assert_eq!(told[3], (0x106, 0x40, 0x1A8, 0x40, true));
    assert_eq!(told[4], (0x108, 0x40, 0x1A6, 0x40, true));
}

#[test]
fn vibrato_goes_up_for_half_its_first_half() {
    let song = made(ONE_STEP, ONE_NOTE, "00000000 02000100 03000040 0d000014 08000000 01000000 0c050003 04000000 04000010 07000000", false);
    let pitches: Vec<u16> = heard(&song, 14).iter().map(|t| t.2).skip(1).collect();
    assert_eq!(pitches, [0x1AC, 0x1AC, 0x1AD, 0x1AC, 0x1AC, 0x1AB, 0x1AA, 0x1AA, 0x1AA, 0x1AB, 0x1AC, 0x1AC, 0x1AD]);
}

#[test]
fn a_macro_set_up_straight_on_waits_only_afterwards() {
    let song = made(ONE_STEP, ONE_NOTE, "00010000 02000100 04000002 03000040 0d000014 08000000 04000001 03000020 01000000 04000002 02000300 07000000", false);
    let told = heard(&song, 11);
    assert_eq!(told[1], (0x100, 0x40, 0x1AC, 0x41, false));
    assert_eq!(told[5], (0x100, 0x40, 0x1AC, 0x41, false));
    assert_eq!(told[6], (0x100, 0x20, 0x1AC, 0x41, true));
    assert_eq!(told[8], (0x100, 0x20, 0x1AC, 0x41, true));
    assert_eq!(told[9], (0x300, 0x20, 0x1AC, 0x41, true));
}

#[test]
fn a_huge_slide_wraps_as_the_registers_did() {
    // Turrican II's laser: the pitch goes everywhere, in eleven bits.
    let song = made(ONE_STEP, ONE_NOTE, "00000000 02000100 03000040 0e000000 09200000 01000000 0b013776 092f0000 04000020 07000000", false);
    let pitches: Vec<u16> = heard(&song, 8).iter().map(|t| t.2).collect();
    assert_eq!(pitches[1..], [0x10E, 0x48F, 0x6BC, 0x53D, 0x7B7, 0x2D7, 0x456]);
}

#[test]
fn a_test_of_the_note_jumps_when_its_higher() {
    let play = |against: &str| heard(&made(ONE_STEP, "1200f000 f3400000 f4000000", &format!("00000000 02000100 03000040 0d000014 08000000 01000000 04000000 1c{against}000a 02000500 07000000 02000700 07000000"), false), 5)[4].0;
    assert_eq!([play("11"), play("12"), play("13")], [0x700, 0x500, 0x500]);
}

#[test]
fn the_first_kind_sweeps_once_and_stops() {
    let program = "00000000 02000100 03000040 0d000014 08000000 01000000 11040002 04000020 07000000";
    let starts = |first_kind| heard(&made(ONE_STEP, ONE_NOTE, program, first_kind), 9).iter().map(|t| t.0).skip(1).collect::<Vec<_>>();
    assert_eq!(starts(true), [0x102; 8]);
    assert_eq!(starts(false), [0x102, 0x104, 0x106, 0x108, 0x10A, 0x108, 0x106, 0x104]);
}

#[test]
fn seven_voices_have_a_tick_of_their_own_length() {
    let tick = |setting: &str| {
        let song = made(&format!("effe 0003 ff00 {setting} ff00 ff00 ff00 ff00 {ONE_STEP}"), ONE_NOTE, "07000000", false);
        let mut sequencer = Sequencer::new(Arc::new(TfmxFile::read(&joined(&song.0, &song.1)).unwrap()), 0);
        sequencer.tick(&mut Vec::new()).unwrap()
    };
    let plain = tick("0000");
    assert!((plain - 0.0202).abs() < 0.0001, "{plain}");
    assert!((tick("0010") / plain - 1.16).abs() < 1e-9);
    assert!((tick("00ee") / plain - 0.82).abs() < 1e-9);
    // It goes no faster than this.
    assert!((tick("00a9") / plain - 0.68).abs() < 1e-9);
}

#[test]
fn a_song_is_as_long_as_its_steps() {
    // A pattern of sixteen rows, twice, at the slowest count of one tick a row.
    let row = "1800f000 f30f0000 f0000000";
    let song = made(&format!("{ONE_STEP} {ONE_STEP}"), row, "07000000", false);
    let file = Arc::new(TfmxFile::read(&joined(&song.0, &song.1)).unwrap());
    let seconds = file.info().songs[0].seconds.unwrap();
    assert!((seconds / 0.0202 - 33.0).abs() < 1.5, "{seconds}");
}

#[test]
fn the_samples_beside_the_music_are_found() {
    let song = made(ONE_STEP, ONE_NOTE, "00000000 02000000 03000040 0d000014 08000000 01000000 07000000", false);
    let folder = std::env::temp_dir().join(format!("limoniter-tfmx-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let music = folder.join("mdat.Made Up");
    std::fs::write(&music, &song.0).unwrap();
    // The music alone says what's in it, and why it can't be played.
    let alone = crate::chiptune::open(&song.0, "mdat.Made Up").unwrap();
    assert_eq!(alone.info.songs.len(), 1);
    assert!(alone.player(0, 48_000, Default::default()).err().unwrap().contains("smpl"));
    assert!(with_samples(&music, &song.0).is_none());
    std::fs::write(folder.join("SMPL.made up"), &song.1).unwrap();
    let whole = crate::chiptune::with_its_samples(Some(&music), song.0.clone());
    assert!(is_whole(&whole));
    let mut player = crate::chiptune::open(&whole, "mdat.Made Up").unwrap().player(0, 48_000, Default::default()).unwrap();
    let mut sound = vec![0f32; 9600];
    player.render(&mut sound);
    assert!(sound.iter().any(|v| v.abs() > 0.01));
    // Its first voice is on the left.
    assert!(sound.as_chunks::<2>().0.iter().all(|[_, right]| *right == 0.0));
    // LimAmp and Audioscapes open it by its path.
    let mut source = crate::theme_audio::open_file(&music, 48_000, None).unwrap();
    sound.fill(0.0);
    source.render(&mut sound);
    assert!(sound.iter().any(|v| v.abs() > 0.01));
    std::fs::remove_file(folder.join("SMPL.made up")).unwrap();
    std::fs::remove_file(&music).unwrap();
    std::fs::remove_dir(&folder).unwrap();
}

#[test]
fn names_say_what_it_is() {
    for name in ["mdat.turrican", "MDAT.Apydia_1.pp", "PowerPacker \u{203A} MDAT.Apydia_1.pp", "song.mdat", "song.tfx"] {
        assert!(named_as_music(name) && crate::chiptune::recognised(&[], name) && crate::theme_music::is_chip(std::path::Path::new(name)), "{name}");
    }
    // TeX's font measurements aren't music, nor are the samples a song.
    assert!(!named_as_music("cmr10.tfm") && !named_as_music("smpl.turrican"));
}

#[test]
fn a_broken_file_is_refused_or_played_but_never_panics() {
    let song = made(ONE_STEP, ONE_NOTE, "00000000 02000000 03000040 0d000014 08000000 01000000 1a000003 05000000 07000000", false);
    let whole = joined(&song.0, &song.1);
    let mut seed = 1u32;
    for _ in 0..400 {
        let mut bytes = whole.clone();
        for _ in 0..12 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = seed as usize % bytes.len();
            bytes[at] = (seed >> 24) as u8;
        }
        bytes.truncate(bytes.len() - (seed >> 8) as usize % 64);
        if let Ok(file) = TfmxFile::read(&bytes) {
            let file = Arc::new(file);
            for song in 0..file.songs.len().min(3) {
                let mut sequencer = Sequencer::new(file.clone(), song);
                sequencer.looping = true;
                for _ in 0..200 {
                    sequencer.tick(&mut Vec::new());
                }
            }
        }
    }
}

#[test]
fn a_voice_with_nothing_to_play_is_silent() {
    let level = |program: &str, samples: &[u8]| {
        let song = made(ONE_STEP, ONE_NOTE, program, false);
        let mut player = crate::chiptune::open(&joined(&song.0, samples), "").unwrap().player(0, 48_000, Default::default()).unwrap();
        let mut sound = vec![0f32; 9600];
        player.render(&mut sound);
        sound.iter().fold(0.0f32, |most, v| most.max(v.abs()))
    };
    let samples = [0x7F, 0x80].repeat(400);
    // Round the first two bytes, which the original clears; from a place never set; and from one that's been.
    assert_eq!(level("00000000 02000000 03000001 0d000014 08000000 01000000 07000000", &samples), 0.0);
    assert_eq!(level("00000000 03000040 0d000014 08000000 01000000 07000000", &samples), 0.0);
    assert!(level("00000000 02000004 03000040 0d000014 08000000 01000000 07000000", &samples) > 0.05);
}
