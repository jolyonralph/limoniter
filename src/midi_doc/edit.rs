//! Changing a song, and undoing it. A step holds each note and point it touched as it was before and as it is after,
//! so undoing puts back exactly what was there, down to its place among others at its tick.

use super::tracks::Turn;
use super::{ENDS, End, Id, MidiSong, Note, POINTS, Place, Point, STARTS, Track, What};
use crate::engine::instrument::Control;
use std::collections::{BTreeMap, HashMap, HashSet};

/// A note as it's wanted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NewNote {
    pub channel: u8,
    pub key: u8,
    /// 1 to 127.
    pub velocity: u8,
    pub start: u64,
    /// None never ends, as some files have it.
    pub length: Option<u64>,
    /// How fast the key is let go. 64 is usual.
    pub release: u8,
}

impl From<&Note> for NewNote {
    fn from(n: &Note) -> NewNote {
        NewNote { channel: n.channel, key: n.key, velocity: n.velocity, start: n.start.tick, length: n.end.map(|e| e.at.tick - n.start.tick), release: n.end.map_or(64, |e| e.velocity) }
    }
}

/// One thing to do; the first number is the track's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    AddNote(usize, NewNote),
    ChangeNote(usize, Id, NewNote),
    RemoveNote(usize, Id),
    AddPoint(usize, u64, What),
    ChangePoint(usize, Id, u64, What),
    RemovePoint(usize, Id),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Note(Note),
    Point(Point),
}

/// Each thing touched, by its track and number: as it was and as it is.
#[derive(Clone, Debug, Default)]
pub struct Step {
    things: BTreeMap<(usize, Id), (Option<Item>, Option<Item>)>,
    /// What's been done to whole tracks, after those.
    pub(super) turns: Vec<Turn>,
}

impl Step {
    pub(super) fn is_empty(&self) -> bool {
        self.things.is_empty() && self.turns.is_empty()
    }
}

/// The last tick a note or point can be put at: the engine counts no further.
const LAST: u64 = u32::MAX as u64;

/// The things in one track, by number.
type Found = HashMap<Id, Item>;

/// Only those wanted: a track may have a hundred thousand.
fn found(track: &Track, wanted: &HashSet<Id>) -> Found {
    let notes = track.notes.iter().filter(|n| wanted.contains(&n.id)).map(|n| (n.id, Item::Note(*n)));
    notes.chain(track.points.iter().filter(|p| wanted.contains(&p.id)).map(|p| (p.id, Item::Point(*p)))).collect()
}

impl Edit {
    /// The track it's in, and what it changes if that's there already.
    fn whose(&self) -> (usize, Option<Id>) {
        match *self {
            Edit::AddNote(t, _) | Edit::AddPoint(t, ..) => (t, None),
            Edit::ChangeNote(t, id, _) | Edit::RemoveNote(t, id) | Edit::ChangePoint(t, id, ..) | Edit::RemovePoint(t, id) => (t, Some(id)),
        }
    }
}

/// A note as wanted, staying in its place among others wherever its tick is the same as before.
fn made(id: Id, to: NewNote, was: Option<Note>) -> Option<Note> {
    let until = to.start.checked_add(to.length.unwrap_or(0))?;
    if to.channel > 15 || to.key > 127 || !(1..=127).contains(&to.velocity) || to.release > 127 || until > LAST {
        return None;
    }
    let kept = |at: Option<Place>, tick: u64, order: i64| at.filter(|at| at.tick == tick).unwrap_or(Place { tick, order });
    let old = was.and_then(|n| n.end);
    let start = kept(was.map(|n| n.start), to.start, STARTS);
    let end = to.length.map(|_| {
        let mut at = kept(old.map(|e| e.at), until, ENDS);
        if at.tick == start.tick {
            // A note of no length mustn't end before it begins.
            at.order = at.order.max(start.order);
        }
        End { at, velocity: to.release, as_on: to.release == 64 && old.is_some_and(|e| e.as_on) }
    });
    Some(Note { id, channel: to.channel, key: to.key, velocity: to.velocity, start, end })
}

pub(super) fn fits(what: What) -> bool {
    match what {
        What::Tempo(beat) => (1..=0xFF_FFFF).contains(&beat),
        What::Control { channel, control } => {
            channel < 16
                && match control {
                    Control::Controller(a, b) | Control::KeyPressure(a, b) => a < 128 && b < 128,
                    Control::Pressure(a) | Control::Program(a) => a < 128,
                    Control::Bend(by) => (-8192..=8191).contains(&by),
                    // An instrument's own, which a MIDI file has no way to say.
                    Control::Setting(..) => false,
                }
        }
    }
}

/// Whether `late` is to come after `early` at the same tick: it sets the same thing again, or it's the program that
/// a bank is chosen for.
fn follows(early: What, late: What) -> bool {
    match (early, late) {
        (What::Tempo(_), What::Tempo(_)) => true,
        (What::Control { channel: a, control: early }, What::Control { channel: b, control: late }) if a == b => match (early, late) {
            (Control::Controller(a, _), Control::Controller(b, _)) | (Control::KeyPressure(a, _), Control::KeyPressure(b, _)) => a == b,
            (Control::Controller(0 | 32, _), Control::Program(_)) => true,
            _ => std::mem::discriminant(&early) == std::mem::discriminant(&late),
        },
        _ => false,
    }
}

impl MidiSong {
    /// Does all of these as one step of undo, or none if any can't be done: a note or point that isn't there, or a
    /// number out of range. Gives the new things' numbers, in order.
    pub fn edit(&mut self, edits: &[Edit]) -> Option<Vec<Id>> {
        let (step, ids) = self.step_for(edits)?;
        if !step.is_empty() {
            self.take_up(step);
        }
        Some(ids)
    }

    /// The same, joined to the last step: for a drag, whose many moves are undone as one.
    pub fn edit_more(&mut self, edits: &[Edit]) -> Option<Vec<Id>> {
        // What's just been saved, or come back to, is a place to undo to.
        if self.unchanged() || !self.redo.is_empty() || self.undo.is_empty() {
            return self.edit(edits);
        }
        if self.undo.last().is_some_and(|last| !last.turns.is_empty()) {
            return self.edit(edits);
        }
        let (step, ids) = self.step_for(edits)?;
        let mut last = self.undo.pop()?;
        self.put(&step, true);
        for (key, (before, after)) in step.things {
            last.things.entry(key).and_modify(|e| e.1 = after).or_insert((before, after));
        }
        last.things.retain(|_, (before, after)| before != after);
        // Kept even if it has all come back to where it was, so that the next move doesn't join the step before.
        self.undo.push(last);
        Some(ids)
    }

    pub(super) fn take_up(&mut self, mut step: Step) {
        self.redo.clear();
        // The file's own state was among the steps undone, and they're gone.
        if self.source_at.is_some_and(|at| at > self.undo.len()) {
            self.source_at = None;
        }
        self.put(&step, true);
        step.turns.iter_mut().for_each(|turn| self.turn(turn));
        self.undo.push(step);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(mut step) = self.undo.pop() else { return false };
        step.turns.iter_mut().rev().for_each(|turn| self.turn(turn));
        self.put(&step, false);
        self.redo.push(step);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(mut step) = self.redo.pop() else { return false };
        self.put(&step, true);
        step.turns.iter_mut().for_each(|turn| self.turn(turn));
        self.undo.push(step);
        true
    }

    /// Works out what a list of edits would do, doing nothing yet.
    pub(super) fn step_for(&mut self, edits: &[Edit]) -> Option<(Step, Vec<Id>)> {
        let mut tracks: HashMap<usize, Found> = HashMap::new();
        let mut step = Step::default();
        let mut ids = Vec::new();
        let mut next_id = self.next_id;
        let mut wanted: HashMap<usize, HashSet<Id>> = HashMap::new();
        for (t, id) in edits.iter().map(Edit::whose) {
            wanted.entry(t).or_default().extend(id);
        }
        for edit in edits {
            let (t, id) = edit.whose();
            let track = self.tracks.get(t)?;
            let here = tracks.entry(t).or_insert_with(|| found(track, &wanted[&t]));
            let is = id.map(|id| here.get(&id).copied());
            let id = id.unwrap_or_else(|| {
                next_id += 1;
                ids.push(next_id);
                next_id
            });
            let to = match (*edit, is) {
                (Edit::AddNote(_, to), None) => Some(Item::Note(made(id, to, None)?)),
                (Edit::ChangeNote(_, _, to), Some(Some(Item::Note(was)))) => Some(Item::Note(made(id, to, Some(was))?)),
                (Edit::AddPoint(_, tick, what), None) => Some(Item::Point(placed(track, id, tick, what)?)),
                (Edit::ChangePoint(_, _, tick, what), Some(Some(Item::Point(was)))) if was.at.tick == tick => fits(what).then_some(Some(Item::Point(Point { what, ..was })))?,
                (Edit::ChangePoint(_, _, tick, what), Some(Some(Item::Point(_)))) => Some(Item::Point(placed(track, id, tick, what)?)),
                (Edit::RemoveNote(..), Some(Some(Item::Note(_)))) | (Edit::RemovePoint(..), Some(Some(Item::Point(_)))) => None,
                _ => return None,
            };
            match to {
                Some(item) => here.insert(id, item),
                None => here.remove(&id),
            };
            step.things.entry((t, id)).and_modify(|e| e.1 = to).or_insert((is.flatten(), to));
        }
        step.things.retain(|_, (before, after)| before != after);
        self.next_id = next_id;
        Some((step, ids))
    }

    /// Puts a step's things as they are after it, or as they were before.
    fn put(&mut self, step: &Step, after: bool) {
        let mut tracks: BTreeMap<usize, HashMap<Id, Option<Item>>> = BTreeMap::new();
        for (&(t, id), (was, is)) in &step.things {
            tracks.entry(t).or_default().insert(id, if after { *is } else { *was });
        }
        for (t, items) in tracks {
            let track = &mut self.tracks[t];
            track.notes.retain(|n| !items.contains_key(&n.id));
            track.points.retain(|p| !items.contains_key(&p.id));
            for item in items.into_values().flatten() {
                match item {
                    Item::Note(n) => track.notes.push(n),
                    Item::Point(p) => track.points.push(p),
                }
            }
            track.sort();
        }
    }
}

/// A new point in its place: after what it's to take over from at its tick, or else before everything but ends.
fn placed(track: &Track, id: Id, tick: u64, what: What) -> Option<Point> {
    if !fits(what) || tick > LAST {
        return None;
    }
    let from = track.points.partition_point(|p| p.at.tick < tick);
    let order = track.points[from..].iter().take_while(|p| p.at.tick == tick).filter(|p| p.id != id && follows(p.what, what)).map(|p| p.at.order).max();
    Some(Point { id, at: Place { tick, order: order.map_or(POINTS, |order| order + 1) }, what })
}
