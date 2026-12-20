//! A song's own file, `.limsong`: text, with every event a line, so that nothing a MIDI file has is lost, and what
//! each track is played with, which a MIDI file can't say. Events stand in the order they happen. A note's line has
//! its length, and its end comes before anything else at its tick; where it came later than that in the song, the end
//! has a line of its own, with the mark that the note's line has in place of a length.

use super::edit::{NewNote, fits};
use super::sampled::Sampled;
use super::setup::{FmSound, FontSound, Instrument, Keep, LOUDEST};
use super::{ENDS, End, GAP, Id, MidiSong, Note, Place, Point, Raw, Track, What, next_event, put_vlq, tracks};
use crate::engine::instrument::Control;
use crate::i18n::{tf, tr};
use crate::midi_file::Division;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const ENDING: &str = "limsong";
const FIRST: &str = "Limoniter song";
/// Far more than a song needs: anything bigger is something else.
pub(super) const MOST: u64 = 1 << 28;
/// The last tick there's any sense in. A MIDI file may go past where the engine stops counting.
const LAST: u64 = 1 << 48;
const ABOUT: &str = "# A line that begins with a number is something that happens, and the number is when, in ticks.
# note: channel, key, how hard it's struck, how long it is, and how fast it's let go where the song says.
";

/// Said near the top of one with SoundFonts in its file, for whoever opens that with something else.
const FONTS: &str = "# The SoundFonts it plays are in this file too. Limoniter 0.25 and later open it.
";

/// The kinds of text a MIDI file has names for.
const WORDS: [&str; 7] = ["text", "copyright", "name", "instrument", "lyric", "marker", "cue"];
const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

fn key_name(key: u8) -> String {
    format!("{}{}", NAMES[usize::from(key % 12)], i16::from(key / 12) - 1)
}

fn key_of(name: &str) -> Option<u8> {
    let octave = name.find(|c: char| c == '-' || c.is_ascii_digit())?;
    let note = NAMES.iter().position(|n| n.eq_ignore_ascii_case(&name[..octave]))? as i32;
    u8::try_from(name[octave..].parse::<i32>().ok()?.checked_add(1)?.checked_mul(12)?.checked_add(note)?).ok().filter(|k| *k < 128)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let byte = |b: &str| u8::from_str_radix(b, 16).ok().filter(|_| b.len() == 2 && b.bytes().all(|c| c.is_ascii_hexdigit()));
    text.split_whitespace().map(byte).collect()
}

fn text_event(kind: u8, words: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, kind];
    put_vlq(&mut bytes, words.len() as u64);
    bytes.extend(words.as_bytes());
    bytes
}

/// An event kept as it came, in words where they say just the same.
fn raw_words(bytes: &[u8]) -> String {
    if let [0xFF, 0x58, 4, count, power @ 0..=7, 24, 8] = *bytes {
        return format!("signature {count}/{}", 1 << power);
    }
    if let Some((kind @ 1..=7, words)) = super::meta(bytes)
        && let Ok(words) = std::str::from_utf8(words)
        && !words.contains(char::is_control)
        && text_event(kind, words) == bytes
    {
        return format!("{} {words}", WORDS[usize::from(kind) - 1]);
    }
    format!("raw {}", hex(bytes))
}

fn unraw(word: &str, rest: &str) -> Option<Vec<u8>> {
    if let Some(kind) = WORDS.iter().position(|w| *w == word) {
        return Some(text_event(kind as u8 + 1, rest));
    }
    match word {
        "signature" => {
            let (count, note) = rest.split_once('/')?;
            let note: u32 = note.trim().parse().ok()?;
            (note.is_power_of_two() && note <= 128).then_some(())?;
            Some(tracks::signature(count.trim().parse().ok()?, note))
        }
        // Only one whole event, or the MIDI file it's saved in would be damaged.
        "raw" => unhex(rest).filter(|bytes| {
            let whole = [&[0], &bytes[..]].concat();
            let mut at = 0;
            bytes.first().is_some_and(|b| b & 0x80 != 0) && !bytes.starts_with(&[0xFF, 0x2F]) && next_event(&whole, &mut at, &mut 0, &mut false).is_ok() && at == whole.len()
        }),
        _ => None,
    }
}

fn what_words(what: What) -> String {
    match what {
        What::Tempo(beat) => format!("tempo {beat}"),
        What::Control { channel, control } => {
            let channel = channel + 1;
            match control {
                Control::Controller(number, value) => format!("control {channel} {number} {value}"),
                Control::Bend(by) => format!("bend {channel} {by}"),
                Control::Pressure(value) => format!("pressure {channel} {value}"),
                Control::KeyPressure(key, value) => format!("key-pressure {channel} {} {value}", key_name(key)),
                Control::Program(program) => format!("program {channel} {program}"),
                // Never in a song (`edit::fits`).
                Control::Setting(..) => "text ".to_string(),
            }
        }
    }
}

/// The numbers, or a key's name, that come after a word.
struct Words<'a>(std::str::SplitWhitespace<'a>);

impl Words<'_> {
    fn number<T: std::str::FromStr>(&mut self) -> Option<T> {
        self.0.next()?.parse().ok()
    }

    fn channel(&mut self) -> Option<u8> {
        self.number::<u8>().filter(|c| (1..=16).contains(c)).map(|c| c - 1)
    }

    fn key(&mut self) -> Option<u8> {
        key_of(self.0.next()?)
    }

    fn over(mut self) -> Option<()> {
        self.0.next().is_none().then_some(())
    }
}

fn unwhat(word: &str, rest: &str) -> Option<What> {
    let mut words = Words(rest.split_whitespace());
    if word == "tempo" {
        // A file may have a tempo of nothing, which is passed over.
        let beat = words.number().filter(|beat| *beat <= 0xFF_FFFF)?;
        return words.over().map(|()| What::Tempo(beat));
    }
    let what = {
        let channel = words.channel()?;
        let control = match word {
            "control" => Control::Controller(words.number()?, words.number()?),
            "bend" => Control::Bend(words.number()?),
            "pressure" => Control::Pressure(words.number()?),
            "key-pressure" => Control::KeyPressure(words.key()?, words.number()?),
            "program" => Control::Program(words.number()?),
            _ => return None,
        };
        What::Control { channel, control }
    };
    words.over()?;
    fits(what).then_some(what)
}

enum Event<'a> {
    Start(&'a Note),
    End(&'a Note, End),
    Point(&'a Point),
    Raw(&'a Raw),
}

/// A track's events in order, as they'd be in a MIDI file.
fn in_order(track: &Track) -> Vec<((Place, Id, bool), Event<'_>)> {
    let mut all: Vec<_> = track.notes.iter().map(|n| ((n.start, n.id, false), Event::Start(n))).collect();
    all.extend(track.notes.iter().filter_map(|n| n.end.map(|e| ((e.at, n.id, true), Event::End(n, e)))));
    all.extend(track.points.iter().map(|p| ((p.at, p.id, false), Event::Point(p))));
    all.extend(track.others.iter().map(|r| ((r.at, r.id, false), Event::Raw(r))));
    all.sort_by_key(|(at, _)| *at);
    all
}

/// The notes whose ends need lines of their own: all but those at the start of their tick, in the order their notes
/// began, and those that come straight after the beginning of a note with no length.
fn marked(all: &[((Place, Id, bool), Event)]) -> HashSet<Id> {
    let mut marked = HashSet::new();
    let mut began: HashMap<Id, usize> = HashMap::new();
    let mut tick = None;
    // The last end taken for granted at this tick, while there's been nothing else at it.
    let mut last = Some(0);
    for (i, ((place, id, _), event)) in all.iter().enumerate() {
        if tick.replace(place.tick) != Some(place.tick) {
            last = Some(0);
        }
        let Event::End(note, _) = event else {
            if matches!(event, Event::Start(_)) {
                began.insert(*id, i);
            }
            last = None;
            continue;
        };
        let start = began.get(id).copied().unwrap_or(usize::MAX);
        let follows = note.start.tick == place.tick && start.checked_add(1) == Some(i);
        if note.start.tick < place.tick && last.is_some_and(|last| start >= last) {
            last = Some(start);
        } else if !follows {
            marked.insert(*id);
            last = None;
        }
    }
    marked
}

/// `earlier` are the tracks before it: samples that one of those has already aren't written twice.
fn write_track(out: &mut String, track: &Track, earlier: &[Track]) {
    out.push_str("\n[track]\n");
    let setup = &track.setup;
    match &setup.instrument {
        Instrument::Song => {}
        Instrument::Made(program) => _ = writeln!(out, "instrument = made {program}"),
        Instrument::MadeDrums => out.push_str("instrument = made drums\n"),
        Instrument::Font(font) => {
            _ = writeln!(out, "instrument = soundfont {} {} {}", font.bank, font.program, crate::synth::file::one_line(&font.name));
            _ = writeln!(out, "soundfont = {}", font.path.display());
        }
        Instrument::Fm(sound) => {
            _ = writeln!(out, "instrument = fm {}", crate::synth::file::one_line(&sound.name));
            // Its own file's lines, but for the two that say what it is and its name.
            for line in crate::synth::file::write(&sound.patch, &sound.name, &sound.rest).lines().skip(2).filter(|l| !l.is_empty()) {
                _ = writeln!(out, "fm: {line}");
            }
        }
        Instrument::Sampled(sound) => {
            let kind = if sound.cuts { "cut-samples" } else { "samples" };
            _ = writeln!(out, "instrument = {kind} {}", crate::synth::file::one_line(&sound.name));
            match earlier.iter().position(|t| t.setup.instrument == setup.instrument) {
                Some(same) => _ = writeln!(out, "sample: track {}", same + 1),
                None => sound.lines().lines().for_each(|line| _ = writeln!(out, "sample: {line}")),
            }
        }
    }
    if setup.level != 1.0 {
        _ = writeln!(out, "level = {}", setup.level);
    }
    if setup.pan != 0.0 {
        _ = writeln!(out, "pan = {}", setup.pan);
    }
    for (on, word) in [(track.mute, "mute"), (track.solo, "solo")] {
        if on {
            _ = writeln!(out, "{word} = yes");
        }
    }
    if !track.tail.is_empty() {
        _ = writeln!(out, "tail = {}", hex(&track.tail));
    }
    setup.rest.iter().for_each(|line| _ = writeln!(out, "{line}"));

    let all = in_order(track);
    let marked = marked(&all);
    let mut marks: HashMap<Id, usize> = HashMap::new();
    let release = |end: &End| if end.written_as_on() { String::new() } else { format!(" {}", end.velocity) };
    for ((place, id, _), event) in &all {
        let tick = place.tick;
        _ = match event {
            Event::Start(n) => {
                let (length, let_go) = match &n.end {
                    None => ("held".to_string(), String::new()),
                    Some(_) if marked.contains(id) => {
                        let mark = marks.len() + 1;
                        marks.insert(*id, mark);
                        (format!("@{mark}"), String::new())
                    }
                    Some(end) => ((end.at.tick - tick).to_string(), release(end)),
                };
                writeln!(out, "{tick} note {} {} {} {length}{let_go}", n.channel + 1, key_name(n.key), n.velocity)
            }
            Event::End(_, end) => match marks.get(id) {
                Some(mark) => writeln!(out, "{tick} end @{mark}{}", release(end)),
                None => Ok(()),
            },
            Event::Point(p) => writeln!(out, "{tick} {}", what_words(p.what)),
            Event::Raw(r) => writeln!(out, "{tick} {}", raw_words(&r.bytes)),
        };
    }
    if let Some(end) = &track.end {
        let odd = if end.bytes == [0xFF, 0x2F, 0] { String::new() } else { format!(" {}", hex(&end.bytes)) };
        _ = writeln!(out, "{} finish{odd}", end.at.tick);
    }
}

/// A note whose end has yet to come, by its mark.
type Open<'a> = HashMap<&'a str, usize>;

struct Reader<'a> {
    song: MidiSong,
    open: Open<'a>,
    /// How many lines of this track have been events.
    events: i64,
    fm: Vec<&'a str>,
    /// The lines of a track's samples, and what they're called and whether they're cut.
    sample: Vec<&'a str>,
    sampled: Option<(&'a str, bool)>,
}

impl<'a> Reader<'a> {
    fn track(&mut self) -> Option<&mut Track> {
        self.song.tracks.last_mut()
    }

    /// Says what its FM sound is, once all its lines are known.
    fn finish_track(&mut self) -> Option<()> {
        self.open.clear();
        self.events = 0;
        let lines = std::mem::take(&mut self.fm);
        self.finish_samples()?;
        let track = self.song.tracks.last_mut()?;
        if let Instrument::Fm(sound) = &mut track.setup.instrument {
            let read = crate::synth::file::read(&format!("Limoniter FM sound 1\n{}", lines.join("\n"))).ok()?;
            *sound = Arc::new(FmSound { name: sound.name.clone(), patch: read.patch, rest: read.rest });
        }
        track.sort();
        Some(())
    }

    /// Says what its samples are, which are written there or are an earlier track's.
    fn finish_samples(&mut self) -> Option<()> {
        let lines = std::mem::take(&mut self.sample);
        let Some((name, cuts)) = self.sampled.take() else { return Some(()) };
        let sound = match lines.first().and_then(|l| l.strip_prefix("track ")) {
            Some(same) => {
                let same = same.parse::<usize>().ok()?.checked_sub(1).filter(|s| s + 1 < self.song.tracks.len())?;
                self.song.tracks[same].setup.instrument.clone()
            }
            None => Instrument::Sampled(Arc::new(Sampled::of_lines(name, &lines, cuts)?)),
        };
        self.track()?.setup.instrument = sound;
        Some(())
    }

    /// Something of the whole song's, or of the track's. Nothing if this Limoniter doesn't know it.
    fn setting(&mut self, name: &str, said: &'a str) -> Option<()> {
        let Some(track) = self.song.tracks.last_mut() else {
            match name {
                "type" => self.song.format = said.parse().ok()?,
                "ticks" => self.song.time = said.parse().ok().filter(|t| (1..0x8000).contains(t))?,
                "frames" => {
                    let mut words = Words(said.split_whitespace());
                    let (fps, ticks): (i8, u8) = (words.number()?, words.number()?);
                    (fps > 0 && ticks > 0).then_some(())?;
                    self.song.time = u16::from_be_bytes([(-fps) as u8, ticks]);
                }
                "running" => self.song.running = said == "yes",
                "soundfonts" => self.song.keep = [("used", Keep::Used), ("whole", Keep::Whole)].iter().find(|(word, _)| *word == said)?.1,
                "midi-soundfont" => self.song.midi_font = Some(PathBuf::from(said)),
                "header" => self.song.header_extra = unhex(said)?,
                "strange" => {
                    let (before, bytes) = said.split_once(' ')?;
                    self.song.strange.push((before.parse().ok()?, unhex(bytes)?));
                }
                _ => return None,
            }
            return Some(());
        };
        let setup = &mut track.setup;
        match name {
            "instrument" => {
                let (kind, rest) = said.split_once(' ').unwrap_or((said, ""));
                setup.instrument = match (kind, rest) {
                    ("made", "drums") => Instrument::MadeDrums,
                    ("made", program) => Instrument::Made(program.parse().ok().filter(|p| *p < 128)?),
                    ("soundfont", _) => {
                        let mut words = rest.splitn(3, ' ');
                        let (bank, program) = (words.next()?.parse().ok()?, words.next()?.parse().ok().filter(|p| *p < 128)?);
                        Instrument::Font(Arc::new(FontSound { path: PathBuf::new(), bank, program, name: words.next().unwrap_or("").to_string() }))
                    }
                    ("fm", name) => Instrument::Fm(Arc::new(FmSound { name: name.to_string(), patch: crate::fm::patch::Patch::usual(), rest: Vec::new() })),
                    ("samples" | "cut-samples", name) => {
                        self.sampled = Some((name, kind == "cut-samples"));
                        Instrument::Song
                    }
                    _ => return None,
                };
            }
            "soundfont" => {
                let Instrument::Font(font) = &mut setup.instrument else { return None };
                Arc::make_mut(font).path = PathBuf::from(said);
            }
            "level" => setup.level = said.parse().ok().filter(|l| (0.0..=LOUDEST).contains(l))?,
            "pan" => setup.pan = said.parse().ok().filter(|p| (-1.0..=1.0).contains(p))?,
            "mute" => track.mute = said == "yes",
            "solo" => track.solo = said == "yes",
            "tail" => track.tail = unhex(said)?,
            _ => return None,
        }
        Some(())
    }

    fn event(&mut self, tick: u64, word: &str, rest: &'a str) -> Option<()> {
        (tick <= LAST).then_some(())?;
        let id = self.song.id();
        let place = Place { tick, order: self.events * GAP };
        self.events += 1;
        let track = self.song.tracks.last_mut()?;
        match word {
            "note" => {
                let mut words = Words(rest.split_whitespace());
                let (channel, key, velocity) = (words.channel()?, words.key()?, words.number()?);
                let length = words.0.next()?;
                let release: Option<u8> = match words.0.next() {
                    Some(release) => Some(release.parse().ok()?),
                    None => None,
                };
                words.over()?;
                let mark = length.strip_prefix('@');
                let length = if length == "held" || mark.is_some() { None } else { Some(length.parse().ok()?) };
                (matches!(velocity, 1..=127) && release.is_none_or(|r| r < 128)).then_some(())?;
                let end = match length {
                    None => None,
                    Some(0) => Some(place),
                    Some(length) => Some(Place { tick: tick.checked_add(length).filter(|t| *t <= LAST)?, order: ENDS }),
                };
                let end = end.map(|at| End { at, velocity: release.unwrap_or(64), as_on: release.is_none() });
                let note = Note { id, channel, key, velocity, start: place, end };
                if let Some(mark) = mark {
                    self.open.insert(mark, track.notes.len());
                }
                track.notes.push(note);
            }
            "end" => {
                let mut words = Words(rest.split_whitespace());
                let mark = words.0.next()?.strip_prefix('@')?;
                let release: Option<u8> = words.0.next().map(|r| r.parse().ok().filter(|r| *r < 128)).map_or(Some(None), |r| r.map(Some))?;
                words.over()?;
                let note = &mut track.notes[*self.open.get(mark)?];
                (note.start.tick <= tick).then_some(())?;
                self.open.remove(mark);
                note.end = Some(End { at: place, velocity: release.unwrap_or(64), as_on: release.is_none() });
            }
            "finish" => {
                let bytes = if rest.is_empty() { vec![0xFF, 0x2F, 0] } else { unhex(rest).filter(|b| b.starts_with(&[0xFF, 0x2F]))? };
                track.end = Some(Raw { id, at: Place { tick, order: i64::MAX }, bytes });
            }
            _ => match unwhat(word, rest) {
                Some(what) => track.points.push(Point { id, at: place, what }),
                None => track.others.push(Raw { id, at: place, bytes: unraw(word, rest)? }),
            },
        }
        Some(())
    }

    /// One line; false if it's an event that can't be understood.
    fn line(&mut self, line: &'a str) -> bool {
        if line.trim().is_empty() || line.starts_with('#') {
            return true;
        }
        if line.trim() == "[track]" {
            let whole = self.song.tracks.is_empty() || self.finish_track().is_some();
            self.song.tracks.push(Track::default());
            return whole;
        }
        if line.starts_with(|c: char| c.is_ascii_digit()) {
            let Some((tick, rest)) = line.split_once(' ') else { return false };
            let (word, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            return tick.parse().ok().and_then(|tick| self.event(tick, word, rest)).is_some();
        }
        if let Some(fm) = line.strip_prefix("fm:") {
            self.fm.push(fm.trim());
            return true;
        }
        if let Some(sample) = line.strip_prefix("sample:") {
            self.sample.push(sample.trim());
            return true;
        }
        let known = line.split_once('=').and_then(|(name, said)| self.setting(name.trim(), said.trim()));
        if known.is_none() {
            // A newer Limoniter's, or a mistake: it's kept as it is.
            let kept = line.to_string();
            match self.track() {
                Some(track) => track.setup.rest.push(kept),
                None => self.song.rest.push(kept),
            }
        }
        true
    }
}

/// Whether some bytes begin as a song of this kind does.
pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes).starts_with(FIRST.as_bytes())
}

impl MidiSong {
    /// The song as a .limsong. The wrapper of an .rmi file isn't a part of it.
    pub fn text(&self) -> String {
        self.text_as("", None)
    }

    /// The text of one whose SoundFonts are in its file with it, and which of them is for the song's own programs.
    pub fn text_with_fonts(&self, midi_font: Option<&Path>) -> String {
        self.text_as(FONTS, midi_font)
    }

    fn text_as(&self, more: &str, midi_font: Option<&Path>) -> String {
        let mut out = format!("{FIRST} 1\n{more}{ABOUT}type = {}\n", self.format);
        match self.keep {
            Keep::No => {}
            Keep::Used => out.push_str("soundfonts = used\n"),
            Keep::Whole => out.push_str("soundfonts = whole\n"),
        }
        if let Some(path) = midi_font {
            _ = writeln!(out, "midi-soundfont = {}", path.display());
        }
        _ = match self.division() {
            Division::Ticks(ticks) => writeln!(out, "ticks = {ticks}"),
            Division::Smpte { ticks, .. } => writeln!(out, "frames = {} {ticks}", ((self.time >> 8) as u8 as i8).unsigned_abs()),
        };
        if self.running {
            out.push_str("running = yes\n");
        }
        if !self.header_extra.is_empty() {
            _ = writeln!(out, "header = {}", hex(&self.header_extra));
        }
        self.strange.iter().for_each(|(before, bytes)| _ = writeln!(out, "strange = {before} {}", hex(bytes)));
        self.rest.iter().for_each(|line| _ = writeln!(out, "{line}"));
        self.tracks.iter().enumerate().for_each(|(t, track)| write_track(&mut out, track, &self.tracks[..t]));
        out
    }

    /// Reads a .limsong. Like a damaged MIDI file, one with lines that can't be understood can't be saved over.
    pub fn read_text(text: &str) -> Result<MidiSong, String> {
        let mut lines = text.trim_start_matches('\u{feff}').split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
        if !lines.next().is_some_and(|first| first.starts_with(FIRST)) {
            return Err(tr("This isn't one of Limoniter's songs: its first line doesn't say so.").to_string());
        }
        let song = MidiSong { tracks: Vec::new(), next_id: 0, ..MidiSong::new() };
        let mut reader = Reader { song, open: HashMap::new(), events: 0, fm: Vec::new(), sample: Vec::new(), sampled: None };
        let mut wrong = Vec::new();
        for (i, line) in lines.enumerate() {
            if !reader.line(line) {
                wrong.push(i + 2);
            }
        }
        let last = reader.finish_track().is_some();
        let mut song = reader.song;
        if song.tracks.is_empty() {
            return Err(tr("This song has no tracks.").to_string());
        }
        if !last && wrong.is_empty() {
            song.damage.push(tr("The last track's instrument can't be understood.").to_string());
        }
        if let Some(first) = wrong.first() {
            song.damage.push(if wrong.len() == 1 { tf!("Line {} can't be understood.", first) } else { tf!("{} lines can't be understood, the first of them line {}.", wrong.len(), first) });
        }
        Ok(song)
    }

    pub fn open_text(path: &Path) -> Result<MidiSong, String> {
        let wrong = |e: std::io::Error| tf!("{} couldn't be read ({}).", path.display(), e);
        if std::fs::metadata(path).map_err(wrong)?.len() > MOST {
            return Err(tf!("{} is too big to be a song.", path.display()));
        }
        let bytes = std::fs::read(path).map_err(wrong)?;
        let mut song = MidiSong::read_text(&String::from_utf8_lossy(&bytes)).map_err(|why| format!("{}: {why}", path.display()))?;
        if !song.damage.is_empty() {
            song.protected = Some(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        }
        Ok(song)
    }

    /// How many lines say something this Limoniter doesn't know. They're kept.
    pub fn unknown_lines(&self) -> usize {
        let fm = |t: &Track| match &t.setup.instrument {
            Instrument::Fm(sound) => sound.rest.iter().filter(|l| !l.starts_with('#')).count(),
            _ => 0,
        };
        self.rest.len() + self.tracks.iter().map(|t| t.setup.rest.len() + fm(t)).sum::<usize>()
    }
}

// Notes on the clipboard.

const CLIP: &str = "Limoniter notes";

/// Notes as text: each as in a .limsong, timed from the first, with the ticks in a beat on the first line.
pub fn notes_text(notes: &[NewNote], beat: u32) -> String {
    let from = notes.iter().map(|n| n.start).min().unwrap_or(0);
    let mut out = format!("{CLIP} {beat}\n");
    for n in notes {
        let length = n.length.map_or_else(|| "held".to_string(), |l| l.to_string());
        _ = writeln!(out, "{} note {} {} {} {length} {}", n.start - from, n.channel + 1, key_name(n.key), n.velocity, n.release);
    }
    out
}

/// The notes in such a text, and the ticks in a beat they're timed by.
pub fn notes_of(text: &str) -> Option<(u32, Vec<NewNote>)> {
    let mut lines = text.lines();
    let beat = lines.next()?.strip_prefix(CLIP)?.trim().parse().ok().filter(|b| *b > 0)?;
    let note = |line: &str| {
        let mut words = Words(line.split_whitespace());
        let start = words.number()?;
        (words.0.next()? == "note").then_some(())?;
        let (channel, key, velocity) = (words.channel()?, words.key()?, words.number()?);
        let length = words.0.next()?;
        let length = if length == "held" { None } else { Some(length.parse().ok()?) };
        Some(NewNote { channel, key, velocity, start, length, release: words.number()? })
    };
    let notes: Vec<NewNote> = lines.filter(|l| !l.trim().is_empty()).map(note).collect::<Option<_>>()?;
    (!notes.is_empty()).then_some((beat, notes))
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
