//! A song as the engine plays it: what happens, in order, each thing with its exact sample. The window makes it from
//! notes in ticks and a tempo map, so the sound thread only has to compare numbers.

use super::instrument::Control;

pub type Tick = u32;

/// The usual tempo when none is given: 120 beats a minute, in millionths of a second to the beat.
pub const USUAL_TEMPO: u32 = 500_000;

/// Where each tick falls, through every change of tempo. Worked out in whole numbers from the last change, so nothing
/// drifts however long the song is. A file timed in film frames fits too: a beat of one second, with that many ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    beat: u32,
    rate: u32,
    changes: Vec<Change>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    tick: Tick,
    /// Millionths of a second to the beat from here on.
    tempo: u32,
    /// The time to here, in millionths of a second times the ticks in a beat (which keeps it whole).
    time: u64,
}

impl TempoMap {
    /// `beat` is the ticks in a beat, `rate` the samples in a second. Of two changes at one tick, the later wins.
    pub fn new(beat: u32, tempos: &[(Tick, u32)], rate: u32) -> TempoMap {
        let mut sorted = tempos.to_vec();
        sorted.sort_by_key(|(tick, _)| *tick);
        let mut changes = vec![Change { tick: 0, tempo: USUAL_TEMPO, time: 0 }];
        for (tick, tempo) in sorted {
            let last = changes[changes.len() - 1];
            let change = Change { tick, tempo: tempo.max(1), time: last.time + u64::from(tick - last.tick) * u64::from(last.tempo) };
            if last.tick == tick {
                changes.pop();
            }
            changes.push(change);
        }
        TempoMap { beat: beat.max(1), rate: rate.max(1), changes }
    }

    pub fn beat(&self) -> u32 {
        self.beat
    }

    /// The sample a tick falls on, to the nearest.
    pub fn sample(&self, tick: Tick) -> u64 {
        let from = self.changes[self.changes.partition_point(|c| c.tick <= tick) - 1];
        let time = u128::from(from.time) + u128::from(tick - from.tick) * u128::from(from.tempo);
        let whole = u128::from(self.beat) * 1_000_000;
        ((time * u128::from(self.rate) + whole / 2) / whole) as u64
    }

    /// The last tick that has begun by a sample.
    pub fn tick_begun(&self, sample: u64) -> Tick {
        let (mut begun, mut not) = (0, Tick::MAX);
        while begun < not {
            let middle = begun + (not - begun).div_ceil(2);
            if self.sample(middle) <= sample { begun = middle } else { not = middle - 1 }
        }
        begun
    }

    /// Where a sample is in ticks, with the part between, for showing.
    pub fn tick(&self, sample: u64) -> f64 {
        let time = sample as f64 * f64::from(self.beat) * 1e6 / f64::from(self.rate);
        let from = self.changes[self.changes.partition_point(|c| c.time as f64 <= time).max(1) - 1];
        f64::from(from.tick) + (time - from.time as f64) / f64::from(from.tempo)
    }
}

/// A note as the window knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteData {
    pub part: u8,
    pub key: u8,
    pub velocity: u8,
    pub start: Tick,
    pub length: Tick,
}

/// A controller, the bend wheel and so on, as the window knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlData {
    pub part: u8,
    pub tick: Tick,
    pub control: Control,
}

/// A whole song as the window knows it, in any order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongData {
    /// Ticks in a beat.
    pub beat: u32,
    pub tempos: Vec<(Tick, u32)>,
    pub notes: Vec<NoteData>,
    pub controls: Vec<ControlData>,
    /// Where it ends, if that's after its last note.
    pub end: Tick,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Control(Control),
    /// `end` is the sample the note is let go at.
    Note { key: u8, velocity: u8, end: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub at: u64,
    pub tick: Tick,
    pub part: u8,
    pub what: What,
}

/// A song ready to play at one sample rate.
pub struct Song {
    pub tempo: TempoMap,
    pub events: Vec<Event>,
    pub end: u64,
    pub has_controls: bool,
}

impl Song {
    pub fn new(data: &SongData, rate: u32) -> Song {
        let tempo = TempoMap::new(data.beat, &data.tempos, rate);
        let mut events = Vec::with_capacity(data.notes.len() + data.controls.len());
        // Controllers go in first and the sort keeps ties in order, so a note hears the ones at its own tick.
        for c in &data.controls {
            events.push(Event { at: tempo.sample(c.tick), tick: c.tick, part: c.part, what: What::Control(c.control) });
        }
        let mut end = tempo.sample(data.end);
        for n in &data.notes {
            let at = tempo.sample(n.start);
            // A note of no length still sounds (drums are often written so).
            let until = tempo.sample(n.start.saturating_add(n.length)).max(at + 1);
            end = end.max(until);
            events.push(Event { at, tick: n.start, part: n.part, what: What::Note { key: n.key, velocity: n.velocity, end: until } });
        }
        events.sort_by_key(|e| e.tick);
        Song { tempo, events, end, has_controls: !data.controls.is_empty() }
    }

    /// The end of a note that began at `tick`, if the song has it. Of several alike, the one ending at `end` if
    /// there is one.
    pub fn note_end(&self, part: u8, key: u8, tick: Tick, end: u64) -> Option<u64> {
        let mut found = None;
        for e in &self.events[self.events.partition_point(|e| e.tick < tick)..] {
            if e.tick != tick {
                break;
            }
            if let What::Note { key: k, end: until, .. } = e.what
                && (e.part, k) == (part, key)
            {
                if until == end {
                    return Some(end);
                }
                found = found.or(Some(until));
            }
        }
        found
    }
}
