use super::edit::{Edit, NewNote};
use super::*;
use crate::midi_file::tests::{file, tempo, track, vlq_bytes};

/// Random numbers that are the same each run.
pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn under(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
    fn seven(&mut self) -> u8 {
        self.under(128) as u8
    }
}

pub(super) type Listed = Vec<(u64, Vec<u8>)>;

/// Every event of each track of a well-made file, with its tick and its status written out: a reader that shares
/// nothing with the one being tested.
pub(super) fn list(bytes: &[u8]) -> Vec<Listed> {
    let mut b = bytes;
    if b.starts_with(b"RIFF") {
        let at = b.windows(4).position(|w| w == b"MThd").unwrap();
        b = &b[at..];
    }
    let number = |at: &mut usize, b: &[u8]| {
        let mut v = 0u64;
        loop {
            v = v << 7 | u64::from(b[*at] & 127);
            *at += 1;
            if b[*at - 1] < 128 {
                return v;
            }
        }
    };
    let count = usize::from(b[11]);
    let mut p = 8 + b[7] as usize;
    let mut tracks = Vec::new();
    while tracks.len() < count {
        let size = u32::from_be_bytes(b[p + 4..p + 8].try_into().unwrap()) as usize;
        let body = &b[p + 8..p + 8 + size];
        p += 8 + size;
        if !b[p - 8 - size..].starts_with(b"MTrk") {
            continue;
        }
        let (mut at, mut tick, mut status, mut out) = (0, 0, 0, Vec::new());
        while at < body.len() {
            tick += number(&mut at, body);
            if body[at] > 127 {
                status = body[at];
                at += 1;
            }
            let from = at;
            match status {
                0xFF => {
                    at += 1;
                    at += number(&mut at, body) as usize;
                }
                0xF0 | 0xF7 => at += number(&mut at, body) as usize,
                0xF1 | 0xF3 | 0xC0..=0xDF => at += 1,
                0xF2 | 0x80..=0xEF => at += 2,
                _ => {}
            }
            out.push((tick, [&[status], &body[from..at]].concat()));
            if out.last().unwrap().1[..] == [0xFF, 0x2F, 0] {
                break;
            }
        }
        tracks.push(out);
    }
    tracks
}

/// A whole random file, and what's in it. Few keys and channels, so that notes overlap, go unended and end twice.
pub(super) fn random_file(d: &mut Dice) -> (Vec<u8>, Vec<Listed>) {
    let mut tracks = Vec::new();
    let mut listed = Vec::new();
    for _ in 0..1 + d.under(4) {
        let (mut body, mut out, mut tick, mut last) = (Vec::new(), Vec::new(), 0, 0);
        let leaves_out = d.under(2) == 0;
        for _ in 0..d.under(60) {
            let wait = match d.under(10) {
                0..5 => 0,
                5..9 => d.under(200),
                _ => d.under(1 << 28),
            };
            tick += wait;
            // Now and then a number written longer than it need be.
            if wait < 128 && d.under(8) == 0 {
                body.push(0x80);
            }
            body.extend(vlq_bytes(wait as u32));
            let channel = [0, 1, 9][d.under(3) as usize];
            let key = 60 + d.under(3) as u8;
            let some: Vec<u8> = (0..d.under(200)).map(|_| d.under(256) as u8).collect();
            let long = |head: &[u8]| [head, &vlq_bytes(some.len() as u32), &some].concat();
            let event = match d.under(16) {
                0..4 => vec![0x90 | channel, key, d.seven()],
                4..6 => vec![0x80 | channel, key, d.seven()],
                6 => vec![0x90 | channel, key, 0],
                7 => vec![0xA0 | channel, key, d.seven()],
                8 => vec![0xB0 | channel, d.seven(), d.seven()],
                9 => vec![0xC0 | channel, d.seven()],
                10 => vec![0xD0 | channel, d.seven()],
                11 => vec![0xE0 | channel, d.seven(), d.seven()],
                12 => tempo(d.under(1 << 24) as u32),
                13 => long(&[0xFF, [1, 3, 0x21, 0x58, 0x51, 0x7F, 0x60][d.under(7) as usize]]),
                14 => long(&[[0xF0, 0xF7][d.under(2) as usize]]),
                _ => vec![0xF2, d.seven(), d.seven()],
            };
            if leaves_out && event[0] == last {
                body.extend(&event[1..]);
            } else {
                body.extend(&event);
            }
            last = if event[0] < 0xF0 { event[0] } else { 0 };
            out.push((tick, event));
        }
        if d.under(10) > 0 {
            body.extend([5, 0xFF, 0x2F, 0]);
            out.push((tick + 5, vec![0xFF, 0x2F, 0]));
        }
        tracks.push([b"MTrk", &(body.len() as u32).to_be_bytes()[..], &body].concat());
        listed.push(out);
    }
    (file(d.under(3) as u16, 1 + d.under(960) as u16, &tracks), listed)
}

#[test]
fn every_event_of_thousands_of_random_songs_survives_packing() {
    let mut d = Dice(0x1234_5678_9ABC);
    for n in 0..4000 {
        let (bytes, events) = random_file(&mut d);
        let song = MidiSong::read(&bytes).unwrap();
        assert_eq!(song.damage, Vec::<String>::new(), "song {n}");
        assert_eq!(song.bytes(), bytes, "song {n}: unchanged");
        let packed = song.packed();
        assert!(list(&packed) == events, "song {n}");
        let again = MidiSong::read(&packed).unwrap();
        assert_eq!(again.tracks, song.tracks, "song {n}");
        assert_eq!(again.packed(), packed);
    }
}

pub(super) fn any_edit(song: &MidiSong, d: &mut Dice) -> Edit {
    let t = d.under(song.tracks.len() as u64) as usize;
    let track = &song.tracks[t];
    let note = NewNote { channel: d.under(2) as u8, key: 60 + d.under(3) as u8, velocity: 1 + d.under(127) as u8, start: d.under(300), length: (d.under(9) > 0).then(|| d.under(100)), release: d.seven() };
    let what = match d.under(3) {
        0 => What::Tempo(1 + d.under(1 << 23) as u32),
        1 => What::Control { channel: 0, control: Control::Bend(d.under(16_384) as i16 - 8192) },
        _ => What::Control { channel: 1, control: Control::Controller(7, d.seven()) },
    };
    let some_note = (!track.notes.is_empty()).then(|| track.notes[d.under(track.notes.len() as u64) as usize]);
    let some_point = (!track.points.is_empty()).then(|| track.points[d.under(track.points.len() as u64) as usize]);
    match (d.under(6), some_note, some_point) {
        (0, Some(n), _) => Edit::RemoveNote(t, n.id),
        (1, Some(n), _) => Edit::ChangeNote(t, n.id, note),
        (2, _, Some(p)) => Edit::RemovePoint(t, p.id),
        (3, _, Some(p)) => Edit::ChangePoint(t, p.id, d.under(300), what),
        (4, ..) => Edit::AddPoint(t, d.under(300), what),
        _ => Edit::AddNote(t, note),
    }
}

/// How many of each event there are at each tick, whatever their order. Empty texts aren't counted: packing puts them
/// in a wait that's too long for a file, and they come and go with it.
fn counted(tracks: &[Listed]) -> BTreeMap<(usize, u64, Vec<u8>), i64> {
    let mut all = BTreeMap::new();
    for (t, track) in tracks.iter().enumerate() {
        for (tick, event) in track.iter().filter(|(_, e)| e[..2] != [0xFF, 0x2F] && *e != [0xFF, 1, 0]) {
            *all.entry((t, *tick, event.clone())).or_default() += 1;
        }
    }
    all
}

#[test]
fn random_edits_change_only_what_they_say_and_undo_to_the_same_bytes() {
    let mut d = Dice(0xFEED_F00D_CAFE);
    for n in 0..1500 {
        let (bytes, _) = random_file(&mut d);
        let mut song = MidiSong::read(&bytes).unwrap();
        let first = song.tracks.clone();
        for _ in 0..d.under(12) {
            let before = counted(&list(&song.packed()));
            let edit = any_edit(&song, &mut d);
            let (t, gone, come) = {
                let of = |song: &MidiSong, t: usize, id: Id| song.tracks[t].notes.iter().find(|n| n.id == id).map(|n| Item::Note(*n)).or_else(|| song.tracks[t].points.iter().find(|p| p.id == id).map(|p| Item::Point(*p)));
                let (t, id) = match edit {
                    Edit::AddNote(t, _) | Edit::AddPoint(t, ..) => (t, None),
                    Edit::ChangeNote(t, id, _) | Edit::RemoveNote(t, id) | Edit::ChangePoint(t, id, ..) | Edit::RemovePoint(t, id) => (t, Some(id)),
                };
                let gone = id.and_then(|id| of(&song, t, id));
                let new = song.edit(&[edit]).unwrap();
                (t, gone, id.or(new.first().copied()).and_then(|id| of(&song, t, id)))
            };
            let mut wanted = before;
            for (item, by) in [(gone, -1), (come, 1)] {
                for (tick, event) in item.map(events_of).unwrap_or_default() {
                    *wanted.entry((t, tick, event)).or_default() += by;
                }
            }
            wanted.retain(|_, n| *n != 0);
            let packed = song.packed();
            assert!(counted(&list(&packed)) == wanted, "song {n}: {edit:?}");
            // Read back, it's the same song.
            assert_eq!(MidiSong::read(&packed).unwrap().packed(), packed);
        }
        let last = song.tracks.clone();
        while song.undo() {}
        assert_eq!(song.tracks, first, "song {n}");
        assert!(song.unchanged());
        assert_eq!(song.bytes(), bytes);
        while song.redo() {}
        assert_eq!(song.tracks, last);
    }
}

#[derive(Clone, Copy)]
enum Item {
    Note(Note),
    Point(Point),
}

fn events_of(item: Item) -> Listed {
    let mut track = Track::default();
    match item {
        Item::Note(n) => track.notes.push(n),
        Item::Point(p) => track.points.push(p),
    }
    track.events().iter().map(|(tick, e)| (*tick, e.bytes().to_vec())).collect()
}

/// The notes of a one-track file: channel, key, start, length.
fn notes(events: &[(u32, Vec<u8>)]) -> Vec<(u8, u64, Option<u64>)> {
    let song = MidiSong::read(&file(0, 96, &[track(events)])).unwrap();
    assert!(song.damage.is_empty());
    assert_eq!(list(&song.packed()), list(&song.bytes()));
    song.tracks[0].notes.iter().map(|n| (n.key, n.start.tick, NewNote::from(n).length)).collect()
}

fn on(key: u8) -> Vec<u8> {
    vec![0x90, key, 100]
}

fn off(key: u8) -> Vec<u8> {
    vec![0x80, key, 64]
}

#[test]
fn awkward_notes_are_paired_as_they_would_be_played() {
    // Two at once on one key, overlapping: the first begun is the first ended.
    assert_eq!(notes(&[(0, on(60)), (50, on(60)), (10, off(60)), (40, off(60))]), [(60, 0, Some(60)), (60, 50, Some(50))]);
    // The same key twice at the very same tick.
    assert_eq!(notes(&[(0, on(60)), (0, on(60)), (10, off(60)), (0, off(60))]), [(60, 0, Some(10)), (60, 0, Some(10))]);
    // Struck again with no end between: only that one is left unended, not every one after it.
    assert_eq!(notes(&[(0, on(60)), (50, on(60)), (10, off(60)), (10, on(60)), (5, off(60))]), [(60, 0, None), (60, 50, Some(10)), (60, 70, Some(5))]);
    // Never ended, and an end with no note, which is kept as it is.
    assert_eq!(notes(&[(0, on(60)), (0, off(61))]), [(60, 0, None)]);
    // An end and a beginning at one tick, either way round, and a note of no length.
    assert_eq!(notes(&[(0, on(60)), (10, off(60)), (0, on(60)), (10, off(60))]), [(60, 0, Some(10)), (60, 10, Some(10))]);
    assert_eq!(notes(&[(0, on(60)), (0, off(60))]), [(60, 0, Some(0))]);
}

#[test]
fn each_kind_keeps_its_type_tracks_time_and_odd_parts() {
    let tracks = [track(&[(0, vec![0xFF, 3, 2, b'H', b'i']), (0, tempo(400_000))]), track(&[(0, on(60)), (5, vec![0x91, 62, 1]), (5, vec![0x81, 62, 3])])];
    for format in [0, 1, 2] {
        for time in [96, 0xE728, 0xE350] {
            let mut bytes = file(format, time, &tracks);
            // A longer header, a part that isn't a track between two, and loose bytes at the end.
            bytes.splice(14..14, [1, 2, 3]);
            bytes[7] = 9;
            let second = bytes.windows(4).rposition(|w| w == b"MTrk").unwrap();
            bytes.splice(second..second, *b"XFIH\0\0\0\x02ab");
            bytes.extend(b"end");
            let mut song = MidiSong::read(&bytes).unwrap();
            assert!(song.damage.is_empty(), "{:?}", song.damage);
            assert_eq!((song.format, song.tracks.len(), song.tracks[0].name().as_str()), (format, 2, "Hi"));
            assert_eq!(song.packed(), bytes);
            song.edit(&[Edit::AddNote(0, NewNote { channel: 0, key: 1, velocity: 2, start: 3, length: Some(4), release: 5 })]).unwrap();
            let again = MidiSong::read(&song.bytes()).unwrap();
            assert_eq!((again.format, again.time, &again.header_extra, &again.strange), (format, time, &song.header_extra, &song.strange));
        }
    }
    assert_eq!(MidiSong::read(&file(0, 0xE728, &tracks[..1])).unwrap().division(), Division::Smpte { fps: 25.0, ticks: 40 });
    assert!(MidiSong::read(&file(0, 0, &tracks[..1])).is_err());
    assert!(MidiSong::read(&file(0, 96, &[])).is_err());
}

#[test]
fn a_track_past_the_headers_count_and_bytes_past_the_end_mark_are_kept() {
    let mut first = track(&[(0, on(60)), (5, off(60))]);
    first.extend([9, 9]);
    let size = first.len() as u32 - 8;
    first[4..8].copy_from_slice(&size.to_be_bytes());
    let mut bytes = file(1, 96, &[first, track(&[(0, on(61))])]);
    bytes[11] = 1;
    let song = MidiSong::read(&bytes).unwrap();
    assert!(song.damage.is_empty());
    assert_eq!(song.tracks.len(), 1);
    assert_eq!(song.packed(), bytes);
}

#[test]
fn an_rmi_keeps_whats_round_the_song() {
    // An odd length, so it has a byte of padding; a part before and one after; and bytes past the end it gives.
    let inner = file(0, 96, &[track(&[(0, on(60)), (5, vec![0xC0, 1])])]);
    let inner = if inner.len().is_multiple_of(2) { file(0, 96, &[track(&[(0, on(60)), (5, vec![0xB0, 1, 1])])]) } else { inner };
    assert_eq!(inner.len() % 2, 1);
    let mut body = b"RMIDDISP\x02\0\0\0hidata".to_vec();
    body.extend((inner.len() as u32).to_le_bytes());
    body.extend(&inner);
    body.push(0);
    body.extend(b"LIST\x04\0\0\0INFO");
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(body);
    bytes.extend(b"loose");
    let mut song = MidiSong::read(&bytes).unwrap();
    assert!(song.damage.is_empty());
    assert_eq!(song.packed(), bytes);
    song.edit(&[Edit::RemoveNote(0, song.tracks[0].notes[0].id)]).unwrap();
    let changed = song.bytes();
    assert!(crate::midi_file::looks_like(&changed) && changed.ends_with(b"LIST\x04\0\0\0INFOloose"));
    assert_eq!(u32::from_le_bytes(changed[4..8].try_into().unwrap()) as usize, changed.len() - 8 - 5);
    let again = MidiSong::read(&changed).unwrap();
    assert!(again.damage.is_empty() && again.tracks[0].notes.is_empty() && again.riff == song.riff);
    // No song in it, or a song cut short.
    assert!(MidiSong::read(b"RIFF\x04\0\0\0RMID").is_err());
    assert!(!MidiSong::read(&bytes[..bytes.len() - 25]).unwrap().damage.is_empty());
}

#[test]
fn a_damaged_file_says_so_and_wont_be_saved_over_itself() {
    let dir = std::env::temp_dir().join(format!("limoniter-midi-doc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (path, other) = (dir.join("cut.mid"), dir.join("whole.mid"));
    let whole = file(1, 96, &[track(&[(0, on(60)), (10, off(60))]), track(&[(0, on(62)), (10, off(62))])]);
    let cut = &whole[..whole.len() - 6];
    std::fs::write(&path, cut).unwrap();
    let mut song = MidiSong::open(&path).unwrap();
    assert!(!song.damage.is_empty());
    assert!(song.save(&path).is_err());
    // By another name for the same place, too, and after an edit.
    song.edit(&[Edit::AddPoint(0, 0, What::Tempo(1))]).unwrap();
    assert!(song.save(&dir.join(".").join("cut.mid")).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&path, dir.join("link.mid")).unwrap();
        assert!(song.save(&dir.join("link.mid")).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), cut);
    song.save(&other).unwrap();
    // What's saved is whole, and the original is still not to be written over.
    let saved = MidiSong::open(&other).unwrap();
    assert!(saved.damage.is_empty(), "{:?}", saved.damage);
    assert_eq!(saved.tracks[1].notes.len(), 1);
    assert!(song.unchanged() && song.save(&path).is_err() && song.save(&other).is_ok());
    // No half-written file is left behind.
    let left = std::fs::read_dir(&dir).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains("saving")).count();
    assert_eq!(left, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn damage_of_any_kind_never_panics_and_is_never_silent() {
    let whole = file(1, 96, &[track(&[(0, tempo(400_000)), (0, on(60)), (50, off(60))]), track(&[(0, vec![0xF0, 2, 1, 0xF7]), (0, on(60))])]);
    for n in 0..whole.len() {
        if let Ok(song) = MidiSong::read(&whole[..n]) {
            assert!(!song.damage.is_empty(), "cut at {n}");
            assert!(MidiSong::read(&song.bytes()).unwrap().damage.is_empty(), "cut at {n}");
        }
    }
    let mut d = Dice(99);
    for _ in 0..20_000 {
        let mut bytes = if d.under(2) == 0 { whole.clone() } else { random_file(&mut d).0 };
        for _ in 0..1 + d.under(4) {
            let at = d.under(bytes.len() as u64) as usize;
            bytes[at] = d.under(256) as u8;
        }
        if let Ok(song) = MidiSong::read(&bytes) {
            let packed = song.packed();
            if song.damage.is_empty() {
                assert_eq!(song.bytes(), bytes);
            }
            assert_eq!(MidiSong::read(&packed).unwrap().packed(), packed);
        }
    }
}

#[test]
fn a_drag_is_one_step_and_saving_starts_another() {
    let bytes = file(0, 96, &[track(&[(0, on(60)), (10, vec![0x90, 60, 0])])]);
    let mut song = MidiSong::read(&bytes).unwrap();
    let id = song.tracks[0].notes[0].id;
    let at = |song: &MidiSong, start| NewNote { start, ..NewNote::from(&song.tracks[0].notes[0]) };
    for (i, start) in [20, 30, 40].into_iter().enumerate() {
        let edit = [Edit::ChangeNote(0, id, at(&song, start))];
        if i == 0 { song.edit(&edit) } else { song.edit_more(&edit) }.unwrap();
    }
    assert_eq!((song.tracks[0].notes[0].start.tick, song.undo.len()), (40, 1));
    // Its end is still written the way the file writes ends, with the end mark after it.
    assert_eq!(list(&song.bytes())[0], [(40, vec![0x90, 60, 100]), (50, vec![0x90, 60, 0]), (50, vec![0xFF, 0x2F, 0])]);
    assert!(song.undo() && !song.can_undo());
    assert_eq!(song.bytes(), bytes);
    // Dragged on after it was undone, and after a save: steps of their own.
    song.edit_more(&[Edit::ChangeNote(0, id, at(&song, 5))]).unwrap();
    assert!(!song.can_redo());
    song.source_at = Some(1);
    song.edit_more(&[Edit::ChangeNote(0, id, at(&song, 6))]).unwrap();
    assert_eq!(song.undo.len(), 2);
    // Going back past a save and changing something else: the saved state can't be come back to.
    song.undo();
    song.undo();
    song.edit(&[Edit::RemoveNote(0, id)]).unwrap();
    assert!(!song.unchanged());
    song.undo();
    assert!(!song.unchanged());
    // All or nothing.
    let good = Edit::AddPoint(0, 0, What::Tempo(9));
    for bad in [Edit::RemoveNote(0, 999), Edit::RemovePoint(0, id), Edit::RemoveNote(7, id), Edit::AddPoint(0, 0, What::Tempo(0)), Edit::ChangeNote(0, id, NewNote { velocity: 0, ..at(&song, 0) }), Edit::ChangeNote(0, id, at(&song, u64::MAX))] {
        let before = song.tracks.clone();
        assert!(song.edit(&[good, bad]).is_none(), "{bad:?}");
        assert_eq!(song.tracks, before);
    }
}

#[test]
fn whats_put_at_a_tick_goes_in_a_place_that_makes_sense() {
    let control = |control| What::Control { channel: 0, control };
    let mut song = MidiSong::read(&file(0, 96, &[track(&[(0, vec![0xB0, 7, 1]), (0, on(60)), (10, off(60)), (0, on(62)), (5, off(62))])])).unwrap();
    song.edit(&[
        Edit::AddPoint(0, 0, control(Control::Controller(7, 2))),
        Edit::AddPoint(0, 0, control(Control::Controller(0, 3))),
        Edit::AddPoint(0, 0, control(Control::Program(4))),
        Edit::AddNote(0, NewNote { channel: 0, key: 70, velocity: 9, start: 5, length: Some(5), release: 64 }),
        Edit::AddNote(0, NewNote { channel: 0, key: 70, velocity: 9, start: 10, length: Some(0), release: 64 }),
        Edit::AddPoint(0, 10, control(Control::Bend(0))),
    ])
    .unwrap();
    let events: Vec<_> = list(&song.bytes())[0].iter().map(|(t, e)| (*t, e[0], e[1])).collect();
    assert_eq!(
        events,
        [(0, 0xB0, 0), (0, 0xC0, 4), (0, 0xB0, 7), (0, 0xB0, 7), (0, 0x90, 60), (5, 0x90, 70), (10, 0x80, 70), (10, 0xE0, 0), (10, 0x80, 60), (10, 0x90, 62), (10, 0x90, 70), (10, 0x80, 70), (15, 0x80, 62), (15, 0xFF, 0x2F)]
    );
    // The new volume is the one that counts.
    assert_eq!(list(&song.bytes())[0][3].1, [0xB0, 7, 2]);
}
