//! OctaMED songs, made here byte by byte; and, when asked, real ones out of a folder.

use super::play::Player;
use super::{Format, Fx, Loop, NOTE_CUT, Vol, load, load_med, pc_format};
use std::sync::Arc;

struct Made {
    bytes: Vec<u8>,
}

impl Made {
    fn word(&mut self, at: usize, v: u16) {
        self.bytes[at..at + 2].copy_from_slice(&v.to_be_bytes());
    }
    fn long(&mut self, at: usize, v: usize) {
        self.bytes[at..at + 4].copy_from_slice(&(v as u32).to_be_bytes());
    }
    /// Puts something at the end, on an even byte, and says where.
    fn put(&mut self, what: &[u8]) -> usize {
        if self.bytes.len() % 2 == 1 {
            self.bytes.push(0);
        }
        let at = self.bytes.len();
        self.bytes.extend_from_slice(what);
        at
    }
}

/// What a song here is made from: its blocks as they're kept in the file, and its instruments' types and bytes.
struct Plan<'a> {
    version: u8,
    flags: u8,
    flags2: u8,
    tempo: u16,
    speed: u8,
    blocks: &'a [Vec<u8>],
    instruments: &'a [(i16, Vec<u8>)],
}

impl Default for Plan<'_> {
    fn default() -> Self {
        Plan { version: 0, flags: 0x20, flags2: 0, tempo: 33, speed: 6, blocks: &[], instruments: &[] }
    }
}

const SONG: usize = 52;

fn made(plan: &Plan) -> Made {
    let mut m = Made { bytes: vec![0; SONG + 788] };
    m.bytes[..4].copy_from_slice(&[b'M', b'M', b'D', b'0' + plan.version]);
    m.long(8, SONG);
    let blocks: Vec<usize> = plan.blocks.iter().map(|b| m.put(b)).collect();
    let instruments: Vec<usize> = plan.instruments.iter().map(|(kind, data)| {
        let at = m.put(&(data.len() as u32).to_be_bytes());
        m.put(&kind.to_be_bytes());
        m.put(data);
        at
    }).collect();
    for (header, places) in [(16, blocks), (24, instruments)] {
        let at = m.put(&vec![0; places.len() * 4]);
        m.long(header, at);
        for (i, &place) in places.iter().enumerate() {
            m.long(at + i * 4, place);
        }
    }
    m.word(SONG + 504, plan.blocks.len() as u16);
    m.word(SONG + 506, plan.blocks.len() as u16);
    if plan.version < 2 {
        for i in 0..plan.blocks.len() {
            m.bytes[SONG + 508 + i] = i as u8;
        }
    }
    m.word(SONG + 764, plan.tempo);
    m.bytes[SONG + 767] = plan.flags;
    m.bytes[SONG + 768] = plan.flags2;
    m.bytes[SONG + 769] = plan.speed;
    m.bytes[SONG + 770..SONG + 787].fill(64);
    m.bytes[SONG + 787] = plan.instruments.len() as u8;
    for i in 0..plan.instruments.len() {
        m.bytes[SONG + i * 8 + 6] = 64;
    }
    let length = m.bytes.len();
    m.long(4, length);
    m
}

/// A block of the first version: 64 rows of four tracks, with these cells (row, track, its three bytes).
fn block0(cells: &[(usize, usize, [u8; 3])]) -> Vec<u8> {
    let mut b = vec![0; 2 + 64 * 4 * 3];
    b[..2].copy_from_slice(&[4, 63]);
    for &(row, track, cell) in cells {
        let at = 2 + (row * 4 + track) * 3;
        b[at..at + 3].copy_from_slice(&cell);
    }
    b
}

/// A block of the later ones: 16 rows of four tracks.
fn block1(cells: &[(usize, usize, [u8; 4])]) -> Vec<u8> {
    let mut b = vec![0; 8 + 16 * 4 * 4];
    b[..4].copy_from_slice(&[0, 4, 0, 15]);
    for &(row, track, cell) in cells {
        let at = 8 + (row * 4 + track) * 4;
        b[at..at + 4].copy_from_slice(&cell);
    }
    b
}

fn square(length: usize) -> Vec<u8> {
    (0..length).map(|i| if i / 16 % 2 == 0 { 0x60 } else { 0xA0 }).collect()
}

fn seconds(m: &Made) -> f64 {
    Player::duration(&Arc::new(load(&m.bytes, "x").unwrap())).unwrap()
}

#[test]
fn an_octamed_song_is_known_and_read() {
    // Note 13 (C-2) with instrument 1 at volume 40, in decimal; then instrument 33, whose top bits are the note's.
    let blocks = [block0(&[(0, 0, [13, 0x1C, 0x40]), (1, 2, [0x40 | 25, 0x10, 0]), (2, 1, [1, 0x1F, 0xF1])])];
    let mut m = made(&Plan { blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
    m.word(SONG, 4);
    m.word(SONG + 2, 8);
    assert_eq!(pc_format(&m.bytes[..64]), Some(Format::Med));
    let song = load(&m.bytes, "x.med").unwrap();
    assert_eq!((song.format, song.channels, song.orders.as_slice(), song.speed, song.tempo), (Format::Med, 4, &[0][..], 6, 125));
    let cell = |row: usize, c: usize| song.patterns[0].cells[row * 4 + c];
    assert_eq!((cell(0, 0).note, cell(0, 0).instrument, cell(0, 0).fx), (49, 1, Fx::SetVolume(40)));
    assert_eq!((cell(1, 2).note, cell(1, 2).instrument), (61, 33));
    assert_eq!(cell(2, 1).fx, Fx::Again(8));
    assert_eq!(song.note_name(49), "C-2");
    let sample = &song.samples[0];
    assert_eq!((sample.data.len(), sample.loop_kind, sample.loop_start, sample.loop_end), (64, Loop::Forward, 8, 24));
    assert!((seconds(&m) - 7.68).abs() < 0.01);
}

#[test]
fn a_tempo_means_what_the_songs_kind_says() {
    let blocks = [block0(&[])];
    let length = |flags: u8, flags2: u8, tempo: u16| seconds(&made(&Plan { flags, flags2, tempo, blocks: &blocks, ..Plan::default() }));
    let at = |bpm: f64| 64.0 * 6.0 * 2.5 / bpm;
    assert!((length(0x20, 0, 66) - at(250.0)).abs() < 0.01);
    assert!((length(0x20, 0, 132) - at(500.0)).abs() < 0.01, "past what other trackers have");
    assert!((length(0x20, 0, 6) - at(122.31)).abs() < 0.01, "SoundTracker's speeds");
    assert!((length(0x60, 0, 8) - at(110.0)).abs() < 0.01, "eight channels");
    assert!((length(0x20, 0x20 | 7, 140) - at(280.0)).abs() < 0.01, "beats a minute, of eight rows");
}

#[test]
fn volumes_and_stops_are_read_either_way() {
    let cells = [(0, 0, [13, 1, 0x0C, 0x20]), (1, 0, [0x80, 0, 0, 0]), (2, 0, [0, 0, 0x0F, 0xFF]), (3, 0, [0, 0, 0x2E, 0xF0]), (4, 0, [0, 0, 0x0F, 0xFE])];
    let blocks = [block1(&cells)];
    let plan = |flags: u8| made(&Plan { version: 1, flags, blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
    let decimal = load(&plan(0x20).bytes, "x").unwrap();
    let hex = load(&plan(0x30).bytes, "x").unwrap();
    assert_eq!((decimal.patterns[0].cells[0].fx, hex.patterns[0].cells[0].fx), (Fx::SetVolume(20), Fx::SetVolume(32)));
    assert_eq!((hex.patterns[0].cells[4].note, hex.patterns[0].cells[8].fx, hex.patterns[0].cells[12].fx), (NOTE_CUT, Fx::NoteCut(0), Fx::Pan(0)));
    assert!((seconds(&plan(0x20)) - 5.0 * 0.12).abs() < 0.01, "FFE is the end");
}

#[test]
fn an_instrument_of_three_octaves_plays_the_right_one() {
    // 10 samples of the highest octave, 20 of the one below and 40 of the lowest.
    let data: Vec<u8> = (0..70).map(|i| if i < 10 { 1 } else if i < 30 { 2 } else { 3 }).collect();
    let blocks = [block0(&[(0, 0, [1, 0x10, 0]), (1, 0, [25, 0x10, 0]), (2, 0, [49, 0x10, 0])])];
    let song = load(&made(&Plan { blocks: &blocks, instruments: &[(2, data)], ..Plan::default() }).bytes, "x").unwrap();
    assert_eq!(song.samples.iter().map(|s| (s.data.len(), s.data[0] >> 8)).collect::<Vec<_>>(), [(10, 1), (20, 2), (40, 3)]);
    let plays = |note: u8| song.resolve(1, note + 36);
    assert_eq!((plays(1).0, plays(25).0, plays(49).0), (Some(2), Some(1), Some(0)));
    // As the other trackers hold it: an instrument for each, and the notes as they're played.
    let plain = load_med::plain(&song);
    let cells = &plain.patterns[0].cells;
    assert!(plain.instruments.is_empty() && plain.samples.len() == 3, "{}", plain.samples.len());
    for (row, note) in [(0, 1), (1, 25), (2, 49)] {
        let (sample, played) = plays(note);
        let now = cells[row * 4];
        assert_eq!((plain.samples[usize::from(now.instrument) - 1].data.len(), now.note), (song.samples[sample.unwrap()].data.len(), played));
    }
}

#[test]
fn wide_and_two_sided_samples_are_read() {
    let wide: Vec<u8> = [1000i16, -1000, 2000, -2000].iter().flat_map(|v| v.to_be_bytes()).collect();
    // The left side whole and then the right; the length is one side's.
    let both: Vec<u8> = [1000i16, 1000, 3000, -1000].iter().flat_map(|v| v.to_be_bytes()).collect();
    let mut m = made(&Plan { blocks: &[block0(&[])], instruments: &[(0x10, wide), (0x30, both)], ..Plan::default() });
    let list = u32::from_be_bytes(m.bytes[24..28].try_into().unwrap()) as usize;
    let second = u32::from_be_bytes(m.bytes[list + 4..list + 8].try_into().unwrap()) as usize;
    m.long(second, 4);
    let song = load(&m.bytes, "x").unwrap();
    assert_eq!((song.samples[0].data.as_slice(), song.samples[1].data.as_slice(), song.samples[0].bits), (&[1000, -1000, 2000, -2000][..], &[2000, 0][..], 16));
}

#[test]
fn slides_run_on_every_tick_unless_the_song_says_not() {
    let blocks = [block0(&[(0, 0, [13, 0x10, 0]), (1, 0, [0, 0x0D, 0x02])])];
    let level = |flags: u8| {
        let mut m = made(&Plan { flags, blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
        m.word(SONG + 2, 32);
        let mut player = Player::new(Arc::new(load(&m.bytes, "x").unwrap()), 48_000);
        let mut out = vec![0.0; 2 * 48_000 * 24 / 100];
        player.render(&mut out);
        out[out.len() - 4000..].iter().fold(0.0f32, |most, v| most.max(v.abs()))
    };
    // Down by 2 on six ticks, or on five.
    let (every, five) = (level(0), level(0x20));
    assert!((every / five - 52.0 / 54.0).abs() < 0.005, "{every} {five}");
}

#[test]
fn a_late_song_goes_by_its_sections() {
    let blocks = [block1(&[]), block1(&[]), block1(&[])];
    let mut m = made(&Plan { version: 3, flags2: 0x80, blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
    // Two lists: blocks 2 then 0, with a mark that isn't a block between them; and block 1 twice, stopping before the
    // second. The song plays the second list and then the first.
    let stop = m.put(&[0, 1, 1, 0, 0xFF, 0xFF, 0, 0]);
    let mut lists = Vec::new();
    for (blocks, commands) in [(&[2u16, 0x8000, 0][..], 0), (&[1, 1][..], 0), (&[0, 1][..], stop)] {
        let at = m.put(&[0; 42]);
        m.long(at + 32, commands);
        m.word(at + 40, blocks.len() as u16);
        for block in blocks {
            m.put(&block.to_be_bytes());
        }
        lists.push(at);
    }
    let table = m.put(&[0; 12]);
    for (i, at) in lists.into_iter().enumerate() {
        m.long(table + i * 4, at);
    }
    let order = m.put(&[0, 1, 0, 0, 0, 2]);
    let pans = m.put(&[0xF0, 0, 16, 0]);
    m.long(SONG + 508, table);
    m.long(SONG + 512, order);
    m.word(SONG + 520, 4);
    m.word(SONG + 522, 3);
    m.long(SONG + 524, pans);
    m.word(SONG + 506, 3);
    let length = m.bytes.len();
    m.long(4, length);
    let song = load(&m.bytes, "x").unwrap();
    assert_eq!(song.orders, [1, 1, 2, 0, 0]);
    assert_eq!((song.pans.as_slice(), song.echo), (&[0, 128, 255, 128][..], None));
    // An echo of a tenth of a second at a quarter, from side to side.
    m.bytes[SONG + 508 + 28..SONG + 508 + 32].copy_from_slice(&[2, 2, 0, 100]);
    assert_eq!(load(&m.bytes, "x").unwrap().echo, Some(super::Echo { crossed: true, halvings: 2, milliseconds: 100 }));
}

#[test]
fn an_echo_comes_back_on_the_other_side() {
    let blocks = [block0(&[(0, 0, [13, 0x10, 0])])];
    let mut song = load(&made(&Plan { blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() }).bytes, "x").unwrap();
    song.pans[0] = 0;
    song.echo = Some(super::Echo { crossed: true, halvings: 1, milliseconds: 100 });
    let mut player = Player::new(Arc::new(song), 10_000);
    let mut out = vec![0.0f32; 2 * 2500];
    player.render(&mut out);
    let most = |from: usize, side: usize| out[from * 2..(from + 500) * 2].iter().skip(side).step_by(2).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(most(0, 0) > 0.05 && most(0, 1) == 0.0);
    assert!(most(1000, 0) == 0.0 && (most(1000, 1) / most(0, 0) - 0.5).abs() < 0.02, "{} {}", most(1000, 1), most(0, 0));
    assert!((most(2000, 0) / most(0, 0) - 0.25).abs() < 0.02);
}

#[test]
fn it_opens_in_the_tracker_as_it_sounds() {
    let blocks = [block0(&[(0, 0, [13, 0x1C, 0x40]), (1, 0, [0, 0x01, 0x05]), (2, 0, [0, 0x04, 0x4C])])];
    let m = made(&Plan { flags: 0, tempo: 66, blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
    let (module, said) = super::doc::Module::open(&m.bytes, "x.med").unwrap();
    assert!(said.unwrap().contains("OctaMED"));
    assert_eq!((module.speed, module.tempo), (6, 250));
    let again = module.to_song().unwrap();
    assert_eq!((again.patterns[0].cells[0].note, again.patterns[0].cells[0].fx), (49, Fx::SetVolume(40)));
    // Five on six ticks is six on five; twice twelve is more than there's room for.
    assert_eq!((again.patterns[0].cells[4].fx, again.patterns[0].cells[8].fx, again.patterns[0].cells[0].vol), (Fx::PortaUp(6), Fx::Vibrato(0x4F), Vol::Pan(68)));
}

#[test]
fn a_long_block_is_made_into_shorter_ones() {
    let mut block = vec![0; 8 + 600 * 4 * 4];
    block[..4].copy_from_slice(&[0, 4, 2, 87]);
    block[8 + 599 * 16..8 + 599 * 16 + 2].copy_from_slice(&[13, 1]);
    // The second block goes back to itself, which is the fourth pattern now.
    let blocks = [block, block1(&[(3, 0, [0, 0, 0x0B, 1])])];
    let m = made(&Plan { version: 1, blocks: &blocks, instruments: &[(0, square(64))], ..Plan::default() });
    let plain = load_med::plain(&load(&m.bytes, "x").unwrap());
    assert_eq!((plain.orders.as_slice(), plain.patterns.iter().map(|p| p.rows).collect::<Vec<_>>()), (&[0, 1, 2, 3][..], vec![256, 256, 88, 16]));
    assert_eq!((plain.patterns[2].cells[87 * 4].note, plain.patterns[3].cells[12].fx), (49, Fx::Jump(3)));
    assert!((Player::duration(&Arc::new(plain)).unwrap() - seconds(&m)).abs() < 0.01);
}

/// A synth sound: its programs, their speeds, and its waveforms.
fn synth(volume: &[u8], waves: &[u8], speeds: [u8; 2], forms: &[&[i8]]) -> Vec<u8> {
    let mut b = vec![0; 272 + forms.len() * 4];
    b[8..10].copy_from_slice(&(volume.len() as u16).to_be_bytes());
    b[10..12].copy_from_slice(&(waves.len() as u16).to_be_bytes());
    b[12..14].copy_from_slice(&speeds);
    b[14..16].copy_from_slice(&(forms.len() as u16).to_be_bytes());
    b[16..16 + volume.len()].copy_from_slice(volume);
    b[144..144 + waves.len()].copy_from_slice(waves);
    for (i, form) in forms.iter().enumerate() {
        let at = b.len() as u32 + 6;
        b[272 + i * 4..276 + i * 4].copy_from_slice(&at.to_be_bytes());
        b.extend(((form.len() / 2) as u16).to_be_bytes());
        b.extend(form.iter().map(|&v| v as u8));
    }
    b
}

#[test]
fn a_synth_sounds_programs_change_it_as_it_plays() {
    let forms: [&[i8]; 2] = [&[100, 100, -100, -100], &[50, -50]];
    // Volume 64, then after three steps down by 8 a step; waveform 0, an arpeggio of 0 and 12, then waveform 1.
    let sound = synth(&[64, 0xF1, 3, 0xF2, 8, 0xFF], &[0, 0xFC, 0, 12, 0xFD, 1, 0xFF], [1, 2], &forms);
    let song = load(&made(&Plan { blocks: &[block0(&[(0, 0, [37, 0x10, 0])])], instruments: &[(-1, sound)], ..Plan::default() }).bytes, "x").unwrap();
    let synth = song.instruments[0].synth.as_ref().unwrap();
    assert_eq!((synth.count, song.samples.iter().map(|s| s.data.len()).collect::<Vec<_>>()), (2, vec![4, 2]));
    // Two octaves lower than a sample's, so that C-4 plays them as they are.
    assert_eq!(song.resolve(1, 37 + 36), (Some(0), 49));
    let mut state = super::med_synth::State::new(synth);
    let played: Vec<_> = (0..7).map(|_| state.tick(synth, |_, _| 0)).map(|n| ((n.level * 64.0) as i32, n.wave, n.semitones as i32)).collect();
    assert_eq!(played, [(64, 0, 0), (64, 0, 0), (64, 0, 0), (64, 0, 12), (64, 1, 0), (56, 1, 12), (48, 1, 0)]);
    let out = {
        let mut player = Player::new(Arc::new(song), 48_000);
        let mut out = vec![0.0; 9600];
        player.render(&mut out);
        out
    };
    assert!(out.iter().any(|v| v.abs() > 0.05), "it's heard");
}

#[test]
fn a_synth_sound_is_recorded_for_other_trackers() {
    let forms: [&[i8]; 1] = [&[100, 100, 100, 100, -100, -100, -100, -100]];
    let open = |volume: &[u8]| {
        let sound = synth(volume, &[0, 0xFF], [1, 1], &forms);
        let m = made(&Plan { blocks: &[block0(&[(0, 0, [37, 0x10, 0])])], instruments: &[(-1, sound)], ..Plan::default() });
        load_med::plain(&load(&m.bytes, "x").unwrap()).samples[0].clone()
    };
    let steady = open(&[32, 0xFF]);
    assert_eq!((steady.loop_kind, steady.loop_end - steady.loop_start, steady.base_rate), (Loop::Forward, 32, 33_452.0));
    let loudest = steady.data[steady.loop_start..].iter().max().unwrap();
    assert!((12_600..=12_800).contains(loudest), "{loudest}");
    // One that falls to nothing in 16 ticks of a fiftieth of a second ends there.
    let falls = open(&[0xF2, 4, 64, 0xFF]);
    let ticks = falls.data.len() as f64 / 33_452.0 * 50.0;
    assert!(falls.loop_kind == Loop::None && (15.9..18.0).contains(&ticks), "{ticks}");
}

#[test]
fn a_damaged_song_is_refused_or_read_but_never_a_crash() {
    let blocks = [block1(&[(0, 0, [13, 1, 0x0C, 0x20])]), block1(&[])];
    let m = made(&Plan { version: 1, blocks: &blocks, instruments: &[(2, square(70)), (0x30, square(64)), (-1, square(300))], ..Plan::default() });
    for end in (0..m.bytes.len()).step_by(3) {
        let _ = load(&m.bytes[..end], "x.med");
    }
    let mut seed = 12345u32;
    for _ in 0..4000 {
        let mut b = m.bytes.clone();
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = 4 + (seed >> 8) as usize % (b.len() - 4);
            b[at] = seed as u8;
        }
        if let Ok(song) = load(&b, "x.med") {
            let mut player = Player::new(Arc::new(song), 8000);
            player.render(&mut vec![0.0; 2000]);
        }
    }
}

/// Reads and plays every song in the folder LIMONITER_MED names, and puts the first minute of each in
/// LIMONITER_MED_OUT as 48 kHz floats, for setting beside another player's.
#[test]
#[ignore = "needs real songs"]
fn real_songs_are_read_and_played() {
    let folder = std::env::var("LIMONITER_MED").unwrap();
    let out = std::env::var("LIMONITER_MED_OUT").ok();
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("med"))).collect();
    files.sort();
    assert!(!files.is_empty());
    std::thread::scope(|scope| {
        for file in &files {
            let out = &out;
            scope.spawn(move || {
                let bytes = std::fs::read(file).unwrap();
                let name = file.file_name().unwrap().to_string_lossy().into_owned();
                let song = Arc::new(load(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}")));
                let (module, _) = super::doc::Module::open(&bytes, &name).unwrap();
                let made = Player::duration(&Arc::new(module.to_song().unwrap()));
                println!("{name}|{}|{:?}|{:?}|{}", song.channels, Player::duration(&song), made, song.samples.iter().filter(|s| !s.data.is_empty()).count());
                if let Some(out) = out {
                    for (kind, song) in [("song", song), ("xm", Arc::new(module.to_song().unwrap()))] {
                        let mut sound = vec![0.0f32; 2 * 48_000 * 60];
                        Player::new(song, 48_000).render(&mut sound);
                        let bytes: Vec<u8> = sound.iter().flat_map(|v| v.to_le_bytes()).collect();
                        std::fs::write(std::path::Path::new(out).join(format!("{name}.{kind}.f32")), bytes).unwrap();
                    }
                }
            });
        }
    });
}
