//! Which place of the song was being heard at a moment. The sound thread says where the song is at the start of each
//! block, and when that block will be heard; a key's moment is looked up among those, however late the window is.

use crate::engine::remote::{Going, Place};
use crate::engine::song::TempoMap;
use std::collections::VecDeque;

/// The tempo map it all goes by counts millionths of a second.
pub const MILLIONTHS: u32 = 1_000_000;
/// How long the places gone by are kept, in billionths of a second: a key may be told of late.
const KEPT: u64 = 5_000_000_000;
/// Blocks come a little early or late, though the sound is steady: each moves the reckoning this much of the way.
const SMOOTHED: f64 = 1.0 / 16.0;
/// But further out than this, and the sound has really been broken off.
const BROKEN: f64 = 15e6;
/// A key struck this long before the song was heard to begin may be meant for its first beat.
const SOON: u64 = 2_000_000_000;

/// A tick so many billionths of a second after another, through every change of tempo, or before it. Before the song
/// begins it's less than 0.
pub fn after(tempo: &TempoMap, tick: f64, nanos: f64) -> f64 {
    let at = micros(tempo, tick) + nanos / 1000.0;
    if at < 0.0 { at / tempo.sample(1).max(1) as f64 } else { tempo.tick(at as u64) }
}

/// Where a tick is, in millionths of a second, with the part between.
pub fn micros(tempo: &TempoMap, tick: f64) -> f64 {
    let whole = tick.max(0.0).floor();
    let (from, to) = (tempo.sample(whole as u32), tempo.sample((whole as u32).saturating_add(1)));
    from as f64 + (to - from) as f64 * (tick - whole)
}

/// What was being heard at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// The song, in its `run`th stretch without a jump, at this tick.
    Song { run: u64, tick: f64 },
    /// It was about to begin at a tick, this many ticks later: the count-in, or the speakers' own delay.
    Early { run: u64, tick: f64, by: f64 },
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    from: u64,
    /// In a count-in, when the song begins.
    begins: u64,
    at: u64,
    tick: f64,
    going: Going,
    run: u64,
}

/// A jump: the moment it's heard, and the run and the tick that begin there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub at: u64,
    pub run: u64,
    /// None if it stops there.
    pub to: Option<f64>,
}

#[derive(Default)]
pub struct Clock {
    anchors: VecDeque<Anchor>,
    run: u64,
}

impl Clock {
    /// Takes what the sound thread has told, with its samples in a second.
    pub fn add(&mut self, place: Place, rate: u32) {
        let nanos = |samples: f64| samples * 1e9 / f64::from(rate.max(1));
        let last = self.anchors.back().copied();
        if place.jumped {
            self.run += 1;
        }
        let mut from = place.heard;
        if let Some(last) = last.filter(|l| !place.jumped && l.going == place.going) {
            let gone = if place.going == Going::CountIn { last.at as f64 - place.at as f64 } else { place.at as f64 - last.at as f64 };
            let due = last.from as f64 + nanos(gone);
            let out = from as f64 - due;
            if out.abs() < BROKEN {
                from = (due + out * SMOOTHED) as u64;
            }
        }
        let begins = from + if place.going == Going::CountIn { nanos(place.at as f64) as u64 } else { 0 };
        self.anchors.push_back(Anchor { from, begins, at: place.at, tick: place.tick, going: place.going, run: self.run });
    }

    pub fn spot(&self, at: u64, tempo: &TempoMap) -> Option<Spot> {
        let i = self.anchors.partition_point(|a| a.from <= at);
        if let Some(a) = i.checked_sub(1).map(|i| self.anchors[i])
            && a.going == Going::Playing
        {
            return Some(Spot::Song { run: a.run, tick: after(tempo, a.tick, (at - a.from) as f64).max(0.0) });
        }
        let coming = self.anchors.iter().skip(i.saturating_sub(1)).find(|a| a.going != Going::Stopped && a.begins > at)?;
        let wait = coming.begins - at;
        // However long the count-in is, what's played in it is early.
        if coming.going == Going::Playing && wait > SOON {
            return None;
        }
        // The song itself is the next run after its count-in.
        let run = coming.run + u64::from(coming.going == Going::CountIn);
        Some(Spot::Early { run, tick: coming.tick, by: coming.tick - after(tempo, coming.tick, -(wait as f64)) })
    }

    /// The seconds until a count-in is over, if one's going on.
    pub fn counting(&self, now: u64) -> Option<f64> {
        self.anchors.back().filter(|a| a.going == Going::CountIn && a.begins > now).map(|a| (a.begins - now) as f64 / 1e9)
    }

    /// The jumps after one run, up to a moment.
    pub fn jumps(&self, run: u64, until: u64) -> Vec<Jump> {
        let mut last = run;
        let mut found = Vec::new();
        for a in self.anchors.iter().take_while(|a| a.from <= until).filter(|a| a.going != Going::CountIn) {
            if a.run > last {
                last = a.run;
                found.push(Jump { at: a.from, run: a.run, to: (a.going == Going::Playing).then_some(a.tick) });
            }
        }
        found
    }

    /// The run being made now, which may not be heard yet.
    pub fn newest_run(&self) -> u64 {
        self.run
    }

    /// Forgets what's long gone by.
    pub fn tidy(&mut self, now: u64) {
        while self.anchors.len() > 1 && self.anchors[1].from + KEPT < now {
            self.anchors.pop_front();
        }
    }

    /// The engine's gone, and another will begin again from nothing.
    pub fn clear(&mut self) {
        self.anchors.clear();
        self.run += 1;
    }
}
