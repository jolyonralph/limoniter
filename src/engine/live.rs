//! The roads MIDI keyboards play by: a ring for each, from the MIDI driver's own thread straight to the sound thread,
//! so a key never waits for the window. All the rings are made with the engine. A keyboard takes one when it's
//! plugged in and gives it up when it's pulled out, and then the engine lets go of everything it was holding.

use super::command::Command;
use super::instrument::Control;
use super::ring::{Receiver, Sender, Words, ring};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

/// The most keyboards played at once.
pub const LINES: usize = 16;
/// Room in each ring: far more than a keyboard can send in one block.
const ROOM: usize = 512;

/// Nobody has it.
const FREE: u8 = 0;
const TAKEN: u8 = 1;
/// Given up, and the engine still has to let go of its notes.
const GIVEN_UP: u8 = 2;

struct Line {
    sender: Sender,
    /// `FREE` to `TAKEN` is done by whoever takes it, `TAKEN` to `GIVEN_UP` by its one sender, and `GIVEN_UP` to
    /// `FREE` by the engine: so a ring never has two senders.
    state: AtomicU8,
}

/// Where a ring can be had, from any thread.
#[derive(Clone)]
pub struct Lines(Arc<[Line]>);

/// The sound thread's end of them all.
pub struct Keyboards {
    receivers: Vec<Receiver>,
    lines: Lines,
}

pub fn lines() -> (Lines, Keyboards) {
    let (senders, receivers): (Vec<Sender>, Vec<Receiver>) = (0..LINES).map(|_| ring(ROOM)).unzip();
    let lines = Lines(senders.into_iter().map(|sender| Line { sender, state: AtomicU8::new(FREE) }).collect());
    (lines.clone(), Keyboards { receivers, lines })
}

impl Lines {
    /// A ring of the caller's own, if one's free. With a clock, its notes are stamped, so their delay is measured.
    pub fn take(&self, clock: Option<Clock>) -> Option<Live> {
        let at = self.0.iter().position(|line| line.state.compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed).is_ok())?;
        Some(Live { sender: self.0[at].sender.again(), lines: self.clone(), at, clock })
    }
}

impl Keyboards {
    /// How many orders one has waiting, and whether it was given up after them.
    pub fn waiting(&self, at: usize) -> (usize, bool) {
        // The state first: once it's seen to be given up, everything sent before that can be seen too.
        let given_up = self.lines.0[at].state.load(Ordering::Acquire) == GIVEN_UP;
        (self.receivers[at].waiting(), given_up)
    }

    pub fn pop(&mut self, at: usize) -> Option<Words> {
        self.receivers[at].pop()
    }

    /// Its notes have been let go: someone else can have it.
    pub fn free(&self, at: usize) {
        self.lines.0[at].state.store(FREE, Ordering::Release);
    }
}

/// The time on the speakers' own clock, worked out from the computer's, for a thread that can't ask the speakers.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub then: Instant,
    /// What the speakers' clock said then, in billionths of a second.
    pub said: u64,
}

impl Clock {
    pub fn now(&self) -> u64 {
        self.said.saturating_add(u64::try_from(self.then.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }
}

/// What the moments things are heard and played at are counted from: the first time anybody asked.
pub fn began() -> Instant {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    *BEGAN.get_or_init(Instant::now)
}

/// Now, in billionths of a second since then: for a keyboard's thread and the speakers' alike.
pub fn now() -> u64 {
    #[cfg(test)]
    if let Some(now) = MADE_UP.get() {
        return now;
    }
    u64::try_from(began().elapsed().as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
thread_local! {
    static MADE_UP: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// A test says what time it is, for its own thread.
#[cfg(test)]
pub fn set_now(now: u64) {
    MADE_UP.set(Some(now));
}

/// One keyboard's end. Each order says whether there was room for it. Dropping it lets go of every note it holds.
pub struct Live {
    sender: Sender,
    lines: Lines,
    at: usize,
    clock: Option<Clock>,
}

impl Live {
    /// Which keyboard this is to the engine: 1 and up, as in `Answer::from`.
    pub fn number(&self) -> u8 {
        self.at as u8 + 1
    }

    pub fn note_on(&mut self, part: u8, key: u8, velocity: u8) -> bool {
        let stamp = self.clock.map_or(0, |clock| clock.now().max(1));
        self.sender.push(Command::NoteOn { part, key, velocity, stamp }.pack())
    }

    pub fn note_off(&mut self, part: u8, key: u8) -> bool {
        self.sender.push(Command::NoteOff { part, key }.pack())
    }

    pub fn control(&mut self, part: u8, control: Control) -> bool {
        self.sender.push(Command::Control { part, control }.pack())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.lines.0[self.at].state.store(GIVEN_UP, Ordering::Release);
    }
}
