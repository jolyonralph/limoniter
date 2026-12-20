//! Whole tracks put in, taken out, moved, named and set up, all of which can be undone.

use super::edit::{Edit, Step};
use super::setup::{Instrument, Keep, Setup};
use super::{End, GAP, MidiSong, Note, POINTS, Place, Point, Raw, Track, What, meta};
use crate::engine::instrument::Control;

/// Something done to a whole track. Doing it makes it its own opposite, so it's done again to undo it.
#[derive(Clone, Debug)]
pub enum Turn {
    /// A track to be put in at a place, or with none, the one there to be taken out.
    Track(usize, Option<Box<Track>>),
    Move(usize, usize),
    Setup(usize, Box<Setup>),
    Others(usize, Vec<Raw>),
    Format(u16),
    Keep(Keep),
}

/// The channel General MIDI has for drums, counted from 0.
pub const DRUMS: u8 = 9;

fn is_signature(raw: &Raw) -> bool {
    meta(&raw.bytes).is_some_and(|(kind, data)| kind == 0x58 && data.len() >= 2)
}

impl Track {
    /// The channel its notes are on: its first note's, or if it has none, the first one anything in it is for.
    pub fn channel(&self) -> Option<u8> {
        self.notes.first().map(|n| n.channel).or_else(|| {
            self.points.iter().find_map(|p| match p.what {
                What::Control { channel, .. } => Some(channel),
                What::Tempo(_) => None,
            })
        })
    }

    /// The channels its notes are on, a bit for each.
    pub fn channels(&self) -> u16 {
        self.notes.iter().fold(0, |all, n| all | 1 << n.channel)
    }

    /// The program it begins with, as its own events have it.
    pub fn program(&self) -> Option<(super::Id, u64, u8, u8)> {
        self.points.iter().find_map(|p| match p.what {
            What::Control { channel, control: Control::Program(program) } => Some((p.id, p.at.tick, channel, program)),
            _ => None,
        })
    }
}

impl MidiSong {
    /// A song with nothing in it yet but a tempo, a time signature and a track for a piano.
    pub fn new() -> MidiSong {
        let mut song = MidiSong {
            format: 1,
            time: 480,
            tracks: Vec::new(),
            damage: Vec::new(),
            header_extra: Vec::new(),
            strange: Vec::new(),
            riff: None,
            running: false,
            protected: None,
            keep: Keep::No,
            midi_font: None,
            rest: Vec::new(),
            next_id: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            source: Vec::new(),
            source_at: Some(0),
        };
        let mut first = song.made_track("", None);
        first.points.push(Point { id: song.id(), at: Place { tick: 0, order: POINTS }, what: What::Tempo(crate::engine::song::USUAL_TEMPO) });
        first.others.push(Raw { id: song.id(), at: Place { tick: 0, order: POINTS - GAP }, bytes: signature(4, 4) });
        let second = song.made_track("", Some(0));
        song.tracks = vec![first, second];
        song
    }

    pub(super) fn id(&mut self) -> super::Id {
        self.next_id += 1;
        self.next_id
    }

    /// An empty track, with a program on its channel so that the channel's known in any MIDI file.
    fn made_track(&mut self, name: &str, channel: Option<u8>) -> Track {
        let mut track = Track::default();
        if !name.is_empty() {
            track.others.push(Raw { id: self.id(), at: Place { tick: 0, order: POINTS - 2 * GAP }, bytes: name_event(name) });
        }
        if let Some(channel) = channel {
            track.points.push(Point { id: self.id(), at: Place { tick: 0, order: POINTS }, what: What::Control { channel, control: Control::Program(0) } });
        }
        track.end = Some(Raw { id: self.id(), at: Place { tick: 0, order: i64::MAX }, bytes: vec![0xFF, 0x2F, 0] });
        track
    }

    pub(super) fn turn(&mut self, turn: &mut Turn) {
        match turn {
            Turn::Track(at, put @ Some(_)) => {
                if let Some(track) = put.take() {
                    self.tracks.insert((*at).min(self.tracks.len()), *track);
                }
            }
            Turn::Track(at, out) => *out = Some(Box::new(self.tracks.remove(*at))),
            Turn::Move(from, to) => {
                let track = self.tracks.remove(*from);
                self.tracks.insert(*to, track);
                std::mem::swap(from, to);
            }
            Turn::Setup(t, setup) => std::mem::swap(&mut self.tracks[*t].setup, setup),
            Turn::Others(t, others) => std::mem::swap(&mut self.tracks[*t].others, others),
            Turn::Format(format) => std::mem::swap(&mut self.format, format),
            Turn::Keep(keep) => std::mem::swap(&mut self.keep, keep),
        }
    }

    /// Whether its SoundFonts are to be kept in its file, which can be undone like anything else that's in it.
    pub fn set_keep(&mut self, keep: Keep) {
        if keep != self.keep {
            self.do_turns(vec![Turn::Keep(keep)]);
        }
    }

    fn do_turns(&mut self, turns: Vec<Turn>) {
        let mut step = Step::default();
        step.turns = turns;
        self.take_up(step);
    }

    /// A track that's only there for the tempo and the like, as most files begin with: nothing to show as a track.
    pub fn is_conductor(&self, t: usize) -> bool {
        t == 0 && self.format == 1 && self.tracks.len() > 1 && self.tracks[0].channel().is_none()
    }

    /// A channel nothing uses yet, or if they all are, the one least used.
    pub fn free_channel(&self) -> u8 {
        let mut uses = [0usize; 16];
        for track in &self.tracks {
            let channels = track.channels() | track.channel().map_or(0, |c| 1 << c);
            (0..16).filter(|c| channels & 1 << c != 0).for_each(|c| uses[c] += 1);
        }
        (0..16u8).filter(|c| *c != DRUMS).min_by_key(|c| uses[usize::from(*c)]).unwrap_or(0)
    }

    /// Puts in an empty track. A file of one track (type 0) becomes the kind that has several.
    pub fn add_track(&mut self, at: usize, drums: bool) -> usize {
        let at = at.min(self.tracks.len());
        let channel = if drums { DRUMS } else { self.free_channel() };
        let track = self.made_track("", Some(channel));
        let mut turns = vec![Turn::Track(at, Some(Box::new(track)))];
        if self.format == 0 {
            turns.push(Turn::Format(1));
        }
        self.do_turns(turns);
        at
    }

    /// Takes out a track, but for the tempos and time signatures in it, which are the whole song's. The last one that
    /// has anything to play can't be.
    pub fn remove_track(&mut self, t: usize) -> bool {
        if t >= self.tracks.len() || self.is_conductor(t) || (0..self.tracks.len()).all(|i| i == t || self.is_conductor(i)) {
            return false;
        }
        let track = &self.tracks[t];
        let mut turns = vec![Turn::Track(t, None)];
        let tempos: Vec<Point> = track.points.iter().filter(|p| matches!(p.what, What::Tempo(_))).copied().collect();
        let signatures: Vec<Raw> = track.others.iter().filter(|r| is_signature(r)).cloned().collect();
        if self.format != 2 && !(tempos.is_empty() && signatures.is_empty()) {
            let heir = if t == 0 { 1 } else { 0 };
            let mut kept = self.tracks[heir].clone();
            kept.points.extend(tempos);
            kept.others.extend(signatures);
            kept.sort();
            turns.extend([Turn::Track(0, None), Turn::Track(0, Some(Box::new(kept)))]);
        }
        self.do_turns(turns);
        true
    }

    pub fn move_track(&mut self, from: usize, to: usize) -> bool {
        let there = |t: usize| t < self.tracks.len() && !self.is_conductor(t);
        if from == to || !there(from) || !there(to) {
            return false;
        }
        self.do_turns(vec![Turn::Move(from, to)]);
        true
    }

    /// Names a track. `None` was the same already.
    pub fn name_track(&mut self, t: usize, name: &str) -> bool {
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        let Some(track) = self.tracks.get(t) else { return false };
        if track.name() == name {
            return false;
        }
        let mut others = track.others.clone();
        let is = others.iter().position(|r| meta(&r.bytes).is_some_and(|(kind, _)| kind == 3));
        match is {
            Some(at) if name.is_empty() => drop(others.remove(at)),
            Some(at) => others[at].bytes = name_event(&name),
            None => others.insert(0, Raw { id: self.id(), at: Place { tick: 0, order: POINTS - 2 * GAP }, bytes: name_event(&name) }),
        }
        others.sort_by_key(|r| (r.at, r.id));
        self.do_turns(vec![Turn::Others(t, others)]);
        true
    }

    /// Changes what a track is played with. With `more` it's joined to the step before, if that was the same track's:
    /// for a slider, whose many moves are undone as one.
    pub fn set_up(&mut self, t: usize, setup: Setup, more: bool) -> bool {
        let Some(track) = self.tracks.get_mut(t) else { return false };
        if track.setup == setup {
            return false;
        }
        let joins = matches!(self.undo.last().map(|s| &s.turns[..]), Some([Turn::Setup(last, _)]) if *last == t);
        if more && joins && self.redo.is_empty() && self.source_at != Some(self.undo.len()) {
            track.setup = setup;
        } else {
            self.do_turns(vec![Turn::Setup(t, Box::new(setup))]);
        }
        true
    }

    /// Has the song ask for a General MIDI program on a track, and the track play what's asked for. One step.
    pub fn set_program(&mut self, t: usize, program: u8) -> bool {
        let Some(track) = self.tracks.get(t) else { return false };
        let edit = match track.program() {
            Some((id, tick, channel, _)) => Edit::ChangePoint(t, id, tick, What::Control { channel, control: Control::Program(program) }),
            None => Edit::AddPoint(t, 0, What::Control { channel: track.channel().unwrap_or_else(|| self.free_channel()), control: Control::Program(program) }),
        };
        let setup = Setup { instrument: Instrument::Song, ..track.setup.clone() };
        let other = track.setup != setup;
        let Some((mut step, _)) = self.step_for(&[edit]) else { return false };
        if other {
            step.turns.push(Turn::Setup(t, Box::new(setup)));
        } else if step.is_empty() {
            return false;
        }
        self.take_up(step);
        true
    }

    /// What saving as a MIDI file would leave out: the tracks with an instrument of their own, and those whose level
    /// or pan has been moved.
    pub fn left_out(&self) -> (Vec<usize>, Vec<usize>) {
        let of = |which: fn(&Setup) -> bool| (0..self.tracks.len()).filter(|t| which(&self.tracks[*t].setup)).collect();
        (of(|s| s.instrument != Instrument::Song), of(|s| s.level != 1.0 || s.pan != 0.0))
    }

    /// Puts each channel of a track in a track of its own, the first staying where it is. How many there are now.
    pub fn split_track(&mut self, t: usize) -> usize {
        let Some(track) = self.tracks.get(t) else { return 0 };
        let channels: Vec<u8> = (0..16).filter(|c| track.channels() & 1 << c != 0).collect();
        let Some((first, rest)) = channels.split_first().filter(|(_, rest)| !rest.is_empty()) else { return 1 };
        let whole = track.clone();
        // What's for a channel with no notes stays with the first.
        let of = |channel: u8| -> (Vec<Note>, Vec<Point>) {
            let mine = |p: &Point| match p.what {
                What::Control { channel: c, .. } => c == channel || channel == *first && !rest.contains(&c),
                What::Tempo(_) => channel == *first,
            };
            (whole.notes.iter().filter(|n| n.channel == channel).copied().collect(), whole.points.iter().filter(|p| mine(p)).copied().collect())
        };
        let mut turns = vec![Turn::Track(t, None)];
        for (i, channel) in channels.iter().enumerate() {
            let (notes, points) = of(*channel);
            let part = if i == 0 { Track { notes, points, ..whole.clone() } } else { Track { notes, points, end: whole.end.clone(), setup: whole.setup.clone(), mute: whole.mute, solo: whole.solo, ..Track::default() } };
            turns.push(Turn::Track(t + i, Some(Box::new(part))));
        }
        if self.format == 0 {
            turns.push(Turn::Format(1));
        }
        let count = channels.len();
        self.do_turns(turns);
        count
    }

    /// The time signatures: the tick each begins at, the beats in a bar, and what note a beat is.
    pub fn signatures(&self) -> Vec<(u64, u8, u32)> {
        let mut all: Vec<(u64, u8, u32)> = Vec::new();
        for raw in self.tracks.iter().flat_map(|t| &t.others).filter(|r| is_signature(r)) {
            if let Some((_, &[count, power, ..])) = meta(&raw.bytes)
                && count > 0
                && power < 8
            {
                all.push((raw.at.tick, count, 1 << power));
            }
        }
        all.sort_by_key(|s| s.0);
        all
    }

    /// Sets the time signature that's in force at a tick, or the first.
    pub fn set_signature(&mut self, at: u64, count: u8, note: u32) {
        let mut found: Option<(usize, usize, u64)> = None;
        for (t, track) in self.tracks.iter().enumerate() {
            for (i, raw) in track.others.iter().enumerate().filter(|(_, r)| is_signature(r) && r.at.tick <= at) {
                if found.is_none_or(|(.., tick)| raw.at.tick >= tick) {
                    found = Some((t, i, raw.at.tick));
                }
            }
        }
        let bytes = signature(count, note);
        let t = found.map_or(0, |f| f.0);
        let mut others = self.tracks[t].others.clone();
        match found {
            Some((_, i, _)) if others[i].bytes == bytes => return,
            Some((_, i, _)) => others[i].bytes = bytes,
            None => {
                others.push(Raw { id: self.id(), at: Place { tick: 0, order: POINTS - GAP }, bytes });
                others.sort_by_key(|r| (r.at, r.id));
            }
        }
        self.do_turns(vec![Turn::Others(t, others)]);
    }

    /// The tempo in force at a tick: its track, its number, its place and what it is. None is 120 beats a minute.
    pub fn tempo_at(&self, at: u64) -> Option<(usize, super::Id, u64, u32)> {
        let mut found: Option<(usize, super::Id, u64, u32)> = None;
        for (t, track) in self.tracks.iter().enumerate() {
            for p in track.points.iter().take_while(|p| p.at.tick <= at) {
                if let What::Tempo(beat) = p.what
                    && found.is_none_or(|f| p.at.tick >= f.2)
                {
                    found = Some((t, p.id, p.at.tick, beat));
                }
            }
        }
        found
    }
}

fn name_event(name: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 3];
    super::put_vlq(&mut bytes, name.len() as u64);
    bytes.extend(name.as_bytes());
    bytes
}

pub(super) fn signature(count: u8, note: u32) -> Vec<u8> {
    vec![0xFF, 0x58, 4, count, note.max(1).ilog2() as u8, 24, 8]
}

impl End {
    /// Whether the file has it as a note-on of no velocity.
    pub(super) fn written_as_on(self) -> bool {
        self.as_on
    }
}
