//! A MIDI song to work on, with nothing lost: each track's notes, its controllers and tempos as points, and everything
//! else as the bytes it came as, all in their places. A file that hasn't been changed is saved as the very same bytes.
//! A changed one is packed again, so it may be laid out differently, but says the same: every event, known or not, at
//! the same tick and in the same order. (`midi_file` is the other reader, for making a module: it keeps only what a
//! tracker can use.)
//!
//! Undo keeps what changed, not copies of the song.

use crate::engine::instrument::Control;
use crate::soundfont::packed::Fail;
use crate::midi_file::{Division, be16, be32, be32_le, text_of, vlq};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub mod edit;
pub mod inside;
pub mod sampled;
pub mod setup;
pub mod text;
pub mod tracks;

/// What a note or point is known by for as long as the song is open, whatever's done to it.
pub type Id = u32;

/// Where something is: its tick, and which comes first of several at one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub tick: u64,
    order: i64,
}

/// What's read from a file is numbered from 0 in its track, with gaps for what's put in between. At one tick, what's put in by hand goes round that: notes
/// end first, then controllers change, and notes begin last, so each note hears what's set for it.
const ENDS: i64 = -2 * GAP * GAP;
const POINTS: i64 = -GAP * GAP;
const STARTS: i64 = i64::MAX;
const GAP: i64 = 1 << 20;

/// How a note ended in the file, or is to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub at: Place,
    /// How fast the key was let go.
    pub velocity: u8,
    /// Written as a note-on of no velocity, as many files do, which has no letting-go speed (64 stands for it).
    as_on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub id: Id,
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
    pub start: Place,
    /// None for a note the file never ends.
    pub end: Option<End>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Control { channel: u8, control: Control },
    /// Millionths of a second to a beat.
    Tempo(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub id: Id,
    pub at: Place,
    pub what: What,
}

/// An event kept as it came: text, system exclusive, a note's end with no note, something unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    id: Id,
    pub at: Place,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// In the order they begin.
    pub notes: Vec<Note>,
    pub points: Vec<Point>,
    pub others: Vec<Raw>,
    /// The end of track mark. A few files have none.
    end: Option<Raw>,
    /// Bytes after that mark, which nothing plays.
    tail: Vec<u8>,
    /// What a MIDI file can't say of it, and a .limsong can.
    pub setup: setup::Setup,
    /// For listening, so no part of undo, though a .limsong keeps them.
    pub mute: bool,
    pub solo: bool,
}

/// What's round the song in an .rmi file.
#[derive(Clone, Debug, PartialEq)]
struct Riff {
    /// Its other parts, before the song and after.
    before: Vec<u8>,
    after: Vec<u8>,
    /// How many of the last bytes are past the end it gives itself.
    outside: usize,
}

#[derive(Clone, Debug)]
pub struct MidiSong {
    /// 0, 1 or 2, as it came.
    pub format: u16,
    /// The time division as the file has it: see `division`.
    time: u16,
    pub tracks: Vec<Track>,
    /// What's wrong with a damaged file, whose readable part this is. It can't be saved over the original.
    pub damage: Vec<String>,
    header_extra: Vec<u8>,
    /// Parts of the file that aren't tracks, each with how many tracks come before it.
    strange: Vec<(usize, Vec<u8>)>,
    riff: Option<Riff>,
    /// Whether it leaves out a status byte that's the same as the last.
    running: bool,
    /// The damaged file it came from.
    protected: Option<PathBuf>,
    /// Whether its SoundFonts are to be kept in its file.
    pub keep: setup::Keep,
    /// The SoundFont kept there that plays what the song's own programs ask for, by its path.
    pub midi_font: Option<PathBuf>,
    /// What a .limsong says of the song that this Limoniter doesn't know, to be written back.
    rest: Vec<String>,

    next_id: Id,
    undo: Vec<edit::Step>,
    redo: Vec<edit::Step>,
    /// The file's bytes (none if it isn't a MIDI file), and how many steps had been made when the song was just that.
    source: Vec<u8>,
    source_at: Option<usize>,
}

impl Track {
    /// Its name, as the file gives it.
    pub fn name(&self) -> String {
        self.others.iter().find_map(|r| meta(&r.bytes).filter(|(kind, _)| *kind == 3)).map_or_else(String::new, |(_, text)| text_of(text))
    }

    /// The tick its last event is at, its end mark included.
    pub fn last_tick(&self) -> u64 {
        let notes = self.notes.iter().map(|n| n.end.map_or(n.start.tick, |e| e.at.tick)).max();
        let last = [self.points.last().map(|p| p.at.tick), self.others.last().map(|r| r.at.tick), self.end.as_ref().map(|r| r.at.tick)];
        last.into_iter().flatten().chain(notes).max().unwrap_or(0)
    }

    /// Every event but the end mark, in order.
    fn events(&self) -> Vec<(u64, Event<'_>)> {
        // A note's two ends share its number, so the last of these says which is which.
        let mut all: Vec<((Place, Id, bool), Event<'_>)> = Vec::with_capacity(self.notes.len() * 2 + self.points.len() + self.others.len());
        for n in &self.notes {
            all.push(((n.start, n.id, false), Event::three(0x90 | n.channel, n.key, n.velocity)));
            if let Some(end) = n.end {
                let event = if end.as_on { Event::three(0x90 | n.channel, n.key, 0) } else { Event::three(0x80 | n.channel, n.key, end.velocity) };
                all.push(((end.at, n.id, true), event));
            }
        }
        all.extend(self.points.iter().map(|p| ((p.at, p.id, false), p.what.event())));
        all.extend(self.others.iter().map(|r| ((r.at, r.id, false), Event::Long(&r.bytes))));
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|((at, _, _), event)| (at.tick, event)).collect()
    }
}

/// A meta event's number and what's in it.
pub fn meta(bytes: &[u8]) -> Option<(u8, &[u8])> {
    let [0xFF, kind, ..] = *bytes else { return None };
    let mut at = 2;
    vlq(bytes, &mut at)?;
    Some((kind, &bytes[at..]))
}

enum Event<'a> {
    Short([u8; 6], usize),
    Long(&'a [u8]),
}

impl Event<'_> {
    fn three(a: u8, b: u8, c: u8) -> Event<'static> {
        Event::Short([a, b, c, 0, 0, 0], 3)
    }

    fn bytes(&self) -> &[u8] {
        match self {
            Event::Short(bytes, n) => &bytes[..*n],
            Event::Long(bytes) => bytes,
        }
    }
}

impl What {
    fn event(self) -> Event<'static> {
        match self {
            What::Control { channel, control } => match control {
                Control::KeyPressure(key, value) => Event::three(0xA0 | channel, key, value),
                Control::Controller(number, value) => Event::three(0xB0 | channel, number, value),
                Control::Program(number) => Event::Short([0xC0 | channel, number, 0, 0, 0, 0], 2),
                Control::Pressure(value) => Event::Short([0xD0 | channel, value, 0, 0, 0, 0], 2),
                Control::Bend(by) => {
                    let value = (i32::from(by) + 8192).clamp(0, 16_383);
                    Event::three(0xE0 | channel, (value & 127) as u8, (value >> 7) as u8)
                }
                // Never in a song (`edit::fits`), as no file can hold one: an empty text stands for it.
                Control::Setting(..) => Event::three(0xFF, 1, 0),
            },
            What::Tempo(beat) => {
                let [_, a, b, c] = beat.to_be_bytes();
                Event::Short([0xFF, 0x51, 3, a, b, c], 6)
            }
        }
    }
}

/// The longest wait between two events that a file can hold.
const LONGEST_WAIT: u64 = 0x0FFF_FFFF;

fn put_vlq(out: &mut Vec<u8>, value: u64) {
    for shift in [21, 14, 7] {
        if value >> shift != 0 {
            out.push((value >> shift) as u8 & 0x7F | 0x80);
        }
    }
    out.push(value as u8 & 0x7F);
}

/// Whether it had to put an event of its own in, after which no status can be left out.
fn put_wait(out: &mut Vec<u8>, mut wait: u64) -> bool {
    let long = wait > LONGEST_WAIT;
    // Only an edit can leave a longer wait than a file can hold: an empty text in the middle of it makes two.
    while wait > LONGEST_WAIT {
        put_vlq(out, LONGEST_WAIT);
        out.extend([0xFF, 1, 0]);
        wait -= LONGEST_WAIT;
    }
    put_vlq(out, wait);
    long
}

// Reading.

/// One track's events as they come, each with its tick and its bytes with nothing left out, and why it stopped if
/// that was too soon.
struct Scan {
    events: Vec<(u64, Vec<u8>)>,
    end: Option<(u64, Vec<u8>)>,
    tail: Vec<u8>,
    running: bool,
    why: Option<(usize, &'static str)>,
}

fn scan(b: &[u8]) -> Scan {
    let mut found = Scan { events: Vec::new(), end: None, tail: Vec::new(), running: false, why: None };
    let (mut at, mut tick, mut last) = (0, 0u64, 0u8);
    while at < b.len() {
        match next_event(b, &mut at, &mut last, &mut found.running) {
            Ok((wait, bytes)) => {
                tick += u64::from(wait);
                if bytes.starts_with(&[0xFF, 0x2F]) {
                    found.end = Some((tick, bytes));
                    found.tail = b[at..].to_vec();
                    break;
                }
                found.events.push((tick, bytes));
            }
            Err(why) => {
                found.why = Some((at, why));
                break;
            }
        }
    }
    found
}

fn next_event(b: &[u8], at: &mut usize, last: &mut u8, running: &mut bool) -> Result<(u32, Vec<u8>), &'static str> {
    use crate::i18n::tr;
    let cut = || tr("the file ends inside an event");
    let wait = vlq(b, at).ok_or_else(|| tr("the time before an event is cut short"))?;
    let from = *at;
    let first = *b.get(from).ok_or_else(cut)?;
    let status = if first & 0x80 != 0 {
        *at += 1;
        first
    } else if *last != 0 {
        *running = true;
        *last
    } else {
        return Err(tr("a data byte comes with no status before it"));
    };
    if status < 0xF0 {
        *last = status;
        let count = if matches!(status >> 4, 0xC | 0xD) { 1 } else { 2 };
        let data = b.get(*at..*at + count).ok_or_else(cut)?;
        if data.iter().any(|d| d & 0x80 != 0) {
            return Err(tr("a data byte has its top bit set"));
        }
        *at += count;
        return Ok((wait, [&[status], data].concat()));
    }
    // System messages that shouldn't be in a file, but might be, have this many bytes after them.
    let mut length = match status {
        0xF1 | 0xF3 => 1,
        0xF2 => 2,
        _ => 0,
    };
    if status == 0xFF {
        if b.len() <= *at {
            return Err(tr("the file ends inside a meta event"));
        }
        *at += 1;
        length = vlq(b, at).ok_or_else(|| tr("a meta event's length is cut short"))? as usize;
    } else if matches!(status, 0xF0 | 0xF7) {
        length = vlq(b, at).ok_or_else(|| tr("a system exclusive message's length is cut short"))? as usize;
    }
    if b.len() - *at < length {
        return Err(match status {
            0xFF => tr("a meta event runs past the end"),
            0xF0 | 0xF7 => tr("a system exclusive message runs past the end"),
            _ => cut(),
        });
    }
    *at += length;
    Ok((wait, b[from..*at].to_vec()))
}

/// Which end belongs to which beginning, for one key of one channel: pairs of places in the list, and the ends left
/// over. `list` says of each whether it begins a note.
///
/// Where notes overlap, the first begun is the first ended. But if the key's never all let go from some point on, an
/// end is missing, and each end is then taken for the latest note, so only the note that lost its end is left without.
fn pair(list: &[bool]) -> (Vec<(usize, Option<usize>)>, Vec<usize>) {
    let (mut pairs, mut left_over) = (Vec::new(), Vec::new());
    let mut from = 0;
    while from < list.len() {
        if !list[from] {
            left_over.push(from);
            from += 1;
            continue;
        }
        let mut down = 0usize;
        let all_up = (from..list.len()).find(|&i| {
            if list[i] { down += 1 } else { down -= 1 }
            down == 0
        });
        let to = all_up.map_or(list.len(), |i| i + 1);
        let mut open = std::collections::VecDeque::new();
        for (i, &begins) in list.iter().enumerate().take(to).skip(from) {
            if begins {
                open.push_back(i);
            } else if let Some(start) = if all_up.is_some() { open.pop_front() } else { open.pop_back() } {
                pairs.push((start, Some(i)));
            }
        }
        pairs.extend(open.into_iter().map(|start| (start, None)));
        from = to;
    }
    (pairs, left_over)
}

fn track_of(scan: Scan, next_id: &mut Id) -> Track {
    let mut id = || {
        *next_id += 1;
        *next_id
    };
    let mut track = Track { tail: scan.tail, ..Track::default() };
    let place = |i: usize| Place { tick: scan.events[i].0, order: i as i64 * GAP };
    // The places in the track of each key's beginnings and ends.
    let mut keys: BTreeMap<(u8, u8), Vec<usize>> = BTreeMap::new();
    for (i, (_, bytes)) in scan.events.iter().enumerate() {
        let channel = bytes[0] & 15;
        let control = |control| Some(What::Control { channel, control });
        let what = match (bytes[0] >> 4, &bytes[1..]) {
            (0x8 | 0x9, [key, _]) => {
                keys.entry((channel, *key)).or_default().push(i);
                continue;
            }
            (0xA, [key, value]) => control(Control::KeyPressure(*key, *value)),
            (0xB, [number, value]) => control(Control::Controller(*number, *value)),
            (0xC, [number]) => control(Control::Program(*number)),
            (0xD, [value]) => control(Control::Pressure(*value)),
            (0xE, [low, high]) => control(Control::Bend((i16::from(*high) << 7 | i16::from(*low)) - 8192)),
            (0xF, [0x51, 3, a, b, c]) if bytes[0] == 0xFF => Some(What::Tempo(u32::from_be_bytes([0, *a, *b, *c]))),
            _ => None,
        };
        match what {
            Some(what) => track.points.push(Point { id: id(), at: place(i), what }),
            None => track.others.push(Raw { id: id(), at: place(i), bytes: bytes.clone() }),
        }
    }
    for ((channel, key), list) in keys {
        let begins = |i: usize| scan.events[i].1[0] >> 4 == 9 && scan.events[i].1[2] > 0;
        let (pairs, left_over) = pair(&list.iter().map(|&i| begins(i)).collect::<Vec<_>>());
        for (start, end) in pairs {
            let end = end.map(|e| {
                let bytes = &scan.events[list[e]].1;
                let as_on = bytes[0] >> 4 == 9;
                End { at: place(list[e]), velocity: if as_on { 64 } else { bytes[2] }, as_on }
            });
            let start = list[start];
            track.notes.push(Note { id: id(), channel, key, velocity: scan.events[start].1[2], start: place(start), end });
        }
        track.others.extend(left_over.into_iter().map(|i| Raw { id: id(), at: place(list[i]), bytes: scan.events[list[i]].1.clone() }));
    }
    track.end = scan.end.map(|(tick, bytes)| Raw { id: id(), at: Place { tick, order: i64::MAX }, bytes });
    track.sort();
    track
}

/// Writes a file whole or not at all: beside where it's to be, and then in its place. `named` is what it's called if
/// that can't be done.
pub fn write_over(target: &Path, named: &Path, write: impl FnOnce(&mut std::fs::File) -> Result<(), Fail>) -> Result<(), Fail> {
    let mut beside = target.to_path_buf().into_os_string();
    beside.push(format!(".{}.saving", std::process::id()));
    let beside = PathBuf::from(beside);
    let written = std::fs::File::create(&beside).map_err(Fail::from).and_then(|mut file| write(&mut file)).and_then(|()| {
        if let Ok(old) = std::fs::metadata(target) {
            std::fs::set_permissions(&beside, old.permissions())?;
        }
        Ok(std::fs::rename(&beside, target)?)
    });
    written.map_err(|why| {
        let _ = std::fs::remove_file(&beside);
        match why {
            Fail::Wrong(e) => Fail::Wrong(crate::i18n::tf!("{} couldn't be saved: {e}", named.display())),
            Fail::Stopped => Fail::Stopped,
        }
    })
}

impl Track {
    fn sort(&mut self) {
        self.notes.sort_by_key(|n| (n.start, n.id));
        self.points.sort_by_key(|p| (p.at, p.id));
        self.others.sort_by_key(|r| (r.at, r.id));
    }
}

impl MidiSong {
    /// Reads a file, remembering which it is if it's damaged.
    pub fn open(path: &Path) -> Result<MidiSong, String> {
        let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?;
        let mut song = MidiSong::read(&bytes)?;
        if !song.damage.is_empty() {
            song.protected = Some(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        }
        Ok(song)
    }

    pub fn read(bytes: &[u8]) -> Result<MidiSong, String> {
        use crate::i18n::{tf, tr};
        let mut damage = Vec::new();
        let (riff, body) = if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"RMID") {
            let (riff, from, to) = unwrap(bytes).ok_or_else(|| tr("This RIFF file has no MIDI data in it.").to_string())?;
            if to > bytes.len() {
                damage.push(tf!("The MIDI data is cut short: the file ends {} bytes early.", to - bytes.len()));
            }
            (Some(riff), &bytes[from..to.min(bytes.len())])
        } else {
            (None, bytes)
        };
        if !body.starts_with(b"MThd") {
            return Err(tr("This isn't a MIDI file: it doesn't start \u{201C}MThd\u{201D}.").into());
        }
        let (Some(header), Some(format), Some(count), Some(time)) = (be32(body, 4), be16(body, 8), be16(body, 10), be16(body, 12)) else {
            return Err(tr("The MIDI file's header is cut short.").into());
        };
        if time & 0x7FFF == 0 || (time & 0x8000 != 0 && time & 0xFF == 0) {
            return Err(tr("The MIDI file's time division is zero.").into());
        }
        let mut p = 8 + (header as usize).max(6);
        let Some(extra) = body.get(14..p) else { return Err(tr("The MIDI file's header is cut short.").into()) };
        let mut song = MidiSong {
            format,
            time,
            tracks: Vec::new(),
            damage: Vec::new(),
            header_extra: extra.to_vec(),
            strange: Vec::new(),
            riff,
            running: false,
            protected: None,
            keep: setup::Keep::No,
            midi_font: None,
            rest: Vec::new(),
            next_id: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            source: bytes.to_vec(),
            source_at: Some(0),
        };
        while p < body.len() {
            let size = be32(body, p + 4).map(|size| size as usize);
            let end = size.and_then(|size| p.checked_add(8)?.checked_add(size)).unwrap_or(usize::MAX);
            let number = song.tracks.len() + 1;
            // A track past the number the header gives isn't played, but is kept.
            if size.is_none() || &body[p..p + 4] != b"MTrk" || number > usize::from(count) {
                let end = end.min(body.len());
                song.strange.push((song.tracks.len(), body[p..end].to_vec()));
                p = end;
                continue;
            }
            let cut = end > body.len();
            if cut {
                damage.push(tf!("Track {} is cut short: the file ends {} bytes early.", number, end - body.len()));
            }
            let found = scan(&body[p + 8..end.min(body.len())]);
            if let Some((at, why)) = &found.why {
                damage.push(tf!("Track {} stopped at byte {}: {}", number, at, why));
            }
            let damaged = cut || found.why.is_some();
            song.running |= found.running;
            let mut track = track_of(found, &mut song.next_id);
            if damaged && track.end.is_none() {
                // The readable part is to be a whole track.
                song.next_id += 1;
                track.end = Some(Raw { id: song.next_id, at: Place { tick: track.last_tick(), order: i64::MAX }, bytes: vec![0xFF, 0x2F, 0] });
            }
            song.tracks.push(track);
            p = end.min(body.len());
        }
        if song.tracks.is_empty() {
            return Err(tr("The MIDI file has no tracks.").into());
        }
        if song.tracks.len() < usize::from(count) {
            damage.push(tf!("The header says {} tracks; {} were found.", count, song.tracks.len()));
        }
        song.damage = damage;
        Ok(song)
    }

    pub fn division(&self) -> Division {
        if self.time & 0x8000 == 0 {
            return Division::Ticks(self.time);
        }
        let fps = match (self.time >> 8) as u8 as i8 {
            -24 => 24.0,
            -25 => 25.0,
            -29 => 29.97,
            _ => 30.0,
        };
        Division::Smpte { fps, ticks: self.time as u8 }
    }

    // Writing.

    /// Whether it's just what its file says.
    pub fn unchanged(&self) -> bool {
        self.source_at == Some(self.undo.len())
    }

    /// The song as a file: the very bytes it came as if it hasn't been changed. A damaged one is its readable part.
    pub fn bytes(&self) -> Vec<u8> {
        if self.unchanged() && self.damage.is_empty() && !self.source.is_empty() { self.source.clone() } else { self.packed() }
    }

    /// Saves it as a MIDI file, all or nothing. A damaged file's readable part can't be saved over the file itself.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let bytes = self.bytes();
        self.write_whole(path, &bytes)?;
        self.saved_as(bytes);
        Ok(())
    }

    /// The same as a .limsong.
    pub fn save_text(&mut self, path: &Path) -> Result<(), String> {
        self.write_whole(path, self.text().as_bytes())?;
        self.saved_as(Vec::new());
        Ok(())
    }

    /// What's open is the new file now, which is whole. The damaged one stays protected.
    fn saved_as(&mut self, source: Vec<u8>) {
        self.damage.clear();
        self.source = source;
        self.source_at = Some(self.undo.len());
    }

    fn write_whole(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let written = write_over(&self.target(path)?, path, |file| Ok(std::io::Write::write_all(file, bytes)?));
        written.map_err(|why| match why {
            Fail::Wrong(why) => why,
            Fail::Stopped => String::new(),
        })
    }

    /// The file it'd be saved in. A link is followed, so the file it leads to is what's compared and what's replaced.
    fn target(&self, path: &Path) -> Result<PathBuf, String> {
        let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if self.protected.as_ref().is_some_and(|p| *p == target) {
            return Err(crate::i18n::tr("This file is damaged, and only part of it could be read. Save it under another name, so that the original is kept.").into());
        }
        Ok(target)
    }

    /// More that's been found wrong with the file it's from.
    pub fn harmed(&mut self, path: &Path, wrong: Vec<String>) {
        self.damage.extend(wrong);
        if !self.damage.is_empty() {
            self.protected = Some(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        }
    }

    /// All that's needed to save it with SoundFonts in it, which may take long enough to be done on another thread.
    /// What's to be in it comes from `wants`; `midi_font` is the one that plays what the song's own programs ask for.
    pub fn save_with_fonts(&self, path: &Path, wants: Vec<inside::Want>, midi_font: Option<&Path>, inside: &inside::Inside, filed: Option<std::sync::Arc<inside::Filed>>) -> Result<inside::Job, String> {
        Ok(inside::Job { text: self.text_with_fonts(midi_font), keep: self.keep, wants, path: path.to_path_buf(), target: self.target(path)?, inside: inside.clone(), filed })
    }

    /// Once that's done. If the song's been changed since, it still has changes to save.
    pub fn saved_with_fonts(&mut self, text: &str, midi_font: Option<&Path>) {
        if self.text_with_fonts(midi_font) == text {
            self.saved_as(Vec::new());
        } else {
            (self.source_at, self.source) = (None, Vec::new());
        }
    }

    fn packed(&self) -> Vec<u8> {
        let mut out = b"MThd".to_vec();
        out.extend((6 + self.header_extra.len() as u32).to_be_bytes());
        out.extend(self.format.to_be_bytes());
        out.extend((self.tracks.len() as u16).to_be_bytes());
        out.extend(self.time.to_be_bytes());
        out.extend(&self.header_extra);
        for i in 0..=self.tracks.len() {
            // Some of the tracks before it may have been taken out since.
            for (_, bytes) in self.strange.iter().filter(|(before, _)| (*before).min(self.tracks.len()) == i) {
                out.extend(bytes);
            }
            if let Some(track) = self.tracks.get(i) {
                let body = self.packed_track(track);
                out.extend(b"MTrk");
                out.extend((body.len() as u32).to_be_bytes());
                out.extend(body);
            }
        }
        match &self.riff {
            Some(riff) => wrap(riff, &out),
            None => out,
        }
    }

    fn packed_track(&self, track: &Track) -> Vec<u8> {
        let mut out = Vec::new();
        let (mut tick, mut last) = (0, 0);
        for (at, event) in track.events() {
            if put_wait(&mut out, at - tick) {
                last = 0;
            }
            tick = at;
            let bytes = event.bytes();
            let status = bytes[0];
            if status < 0xF0 && status == last && self.running {
                out.extend(&bytes[1..]);
            } else {
                out.extend(bytes);
            }
            // A status can't be left out after anything that isn't a channel's.
            last = if status < 0xF0 { status } else { 0 };
        }
        if let Some(end) = &track.end {
            // Notes may have been put after it.
            put_wait(&mut out, end.at.tick.saturating_sub(tick));
            out.extend(&end.bytes);
            out.extend(&track.tail);
        }
        out
    }
}

/// An .rmi file's wrapper, and where the song in it begins and should end.
fn unwrap(bytes: &[u8]) -> Option<(Riff, usize, usize)> {
    let mut p = 12;
    loop {
        let (id, size) = (bytes.get(p..p + 4)?, be32_le(bytes, p + 4)? as usize);
        let from = p + 8;
        let to = from.checked_add(size)?;
        let next = to.checked_add(size & 1)?;
        if id == b"data" {
            let whole = (be32_le(bytes, 4)? as usize).checked_add(8)?;
            let after = bytes.get(next..).unwrap_or(&[]).to_vec();
            let outside = bytes.len().saturating_sub(whole).min(after.len());
            return Some((Riff { before: bytes[12..p].to_vec(), after, outside }, from, to));
        }
        p = next;
    }
}

fn wrap(riff: &Riff, song: &[u8]) -> Vec<u8> {
    let mut body = b"RMID".to_vec();
    body.extend(&riff.before);
    body.extend(b"data");
    body.extend((song.len() as u32).to_le_bytes());
    body.extend(song);
    if song.len() % 2 == 1 {
        body.push(0);
    }
    body.extend(&riff.after);
    let mut out = b"RIFF".to_vec();
    out.extend(((body.len() - riff.outside) as u32).to_le_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests;
