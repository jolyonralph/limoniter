//! The notes of a track that are in sight, found without looking at all the others.

use crate::midi_doc::{Note, Track};

/// How many notes go together.
const CHUNK: usize = 256;

/// For every so many of a track's notes, the last tick any of them sounds at.
#[derive(Default)]
pub struct Index(Vec<u64>);

/// Where a note is drawn to: one that never ends has a beat.
pub fn end_of(note: &Note, crotchet: u64) -> u64 {
    note.end.map_or(note.start.tick + crotchet, |e| e.at.tick)
}

impl Index {
    pub fn new(track: &Track, crotchet: u64) -> Index {
        Index(track.notes.chunks(CHUNK).map(|notes| notes.iter().map(|n| end_of(n, crotchet)).max().unwrap_or(0)).collect())
    }

    /// The notes that sound between two ticks, in the order they begin.
    pub fn between<'a>(&'a self, track: &'a Track, from: u64, to: u64, crotchet: u64) -> impl Iterator<Item = &'a Note> {
        let last = track.notes.partition_point(|n| n.start.tick <= to);
        let chunks = track.notes[..last].chunks(CHUNK).zip(&self.0).filter(move |(_, end)| **end >= from);
        chunks.flat_map(|(notes, _)| notes).filter(move |n| end_of(n, crotchet) >= from)
    }
}
