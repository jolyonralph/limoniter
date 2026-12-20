//! Recording what's played on the synthesizer: from the first note until the last has died away, or the half minute
//! that's always held. It's taken from the engine's `tape`, so it's all there and nothing else is in it.

use crate::engine::tape::{Noted, PARTS, Tape};
use crate::i18n::{tf, tr};
use std::sync::Arc;

/// The longest that's recorded, in seconds.
pub const LONGEST: u32 = 300;
/// The engine's part that the drums are.
const DRUMS: u8 = super::playing::DRUMS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    /// Until the first note.
    Waiting,
    Running,
    /// Until the last note has died away.
    Ending,
}

/// What was recorded: the keys and the drums by themselves, two sides of each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Take {
    pub rate: u32,
    pub sides: [Vec<f32>; PARTS * 2],
    /// Where each key and drum went down and was let go of, from the start of this.
    pub notes: Vec<Noted>,
    /// Why it's not all that was wanted, if it isn't.
    pub said: Option<String>,
}

impl Take {
    pub fn frames(&self) -> usize {
        self.sides[0].len()
    }

    /// Whether there are drums in it.
    pub fn has_drums(&self) -> bool {
        self.notes.iter().any(|n| n.part == DRUMS && n.on)
    }

    pub fn has_keys(&self) -> bool {
        self.notes.iter().any(|n| n.part != DRUMS && n.on)
    }

    /// Both sides of it, with the drums as loud as they're asked for.
    pub fn mix(&self, drums: f32) -> [Vec<f32>; 2] {
        let [left, right, drums_left, drums_right] = &self.sides;
        let with = |keys: &[f32], beside: &[f32]| if drums == 0.0 { keys.to_vec() } else { keys.iter().zip(beside).map(|(k, d)| k + d * drums).collect() };
        [with(left, drums_left), with(right, drums_right)]
    }

    /// The first key struck in a stretch of it, or else the last that was down when it began.
    pub fn key_in(&self, from: usize, to: usize) -> Option<u8> {
        let mut keys = self.notes.iter().filter(|n| n.on && n.part != DRUMS && (n.at as usize) < to);
        let mut before = None;
        // A handle put by hand on a note is hardly ever at its very first sample.
        let near = from.saturating_sub(self.rate as usize / 50);
        keys.by_ref().find(|n| (n.at as usize) >= near || { before = Some(n.key); false }).map(|n| n.key).or(before)
    }

    /// If a stretch of it is one key held, which, and where it's let go of. Only a key by itself can be looped as a
    /// held note is.
    pub fn one_held(&self, from: usize, to: usize) -> Option<(u8, usize)> {
        let near = from.saturating_sub(self.rate as usize / 50);
        let mut struck = self.notes.iter().filter(|n| n.on && (n.at as usize) < to);
        let only = struck.next()?;
        if struck.next().is_some() || only.part == DRUMS || (only.at as usize) < near {
            return None;
        }
        let off = self.notes.iter().find(|n| !n.on && n.key == only.key && n.at > only.at).map_or(to, |n| n.at as usize);
        Some((only.key, off.min(to)))
    }
}

#[derive(Default)]
pub struct Recorder {
    tape: Option<Arc<Tape>>,
    state: State,
    /// How many notes there had been when it began to wait.
    noted: u64,
    /// The first sample of it, and the next to be read, as the tape counts them.
    from: u64,
    next: u64,
    take: Take,
    done: Option<Take>,
    level: f32,
}

impl Recorder {
    /// The tape for an engine to write to: the one there is already, unless the rate's another.
    pub fn tape(&mut self, rate: u32) -> Arc<Tape> {
        self.tape.take_if(|t| t.rate != rate);
        self.tape.get_or_insert_with(|| Arc::new(Tape::new(rate))).clone()
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn is_on(&self) -> bool {
        self.state != State::Off
    }

    pub fn can_record(&self) -> bool {
        self.tape.is_some()
    }

    /// Whether anything's been played that can still be kept.
    pub fn has_some(&self) -> bool {
        self.tape.as_ref().is_some_and(|t| t.noted() > 0)
    }

    pub fn seconds(&self) -> f64 {
        self.take.frames() as f64 / f64::from(self.take.rate.max(1))
    }

    /// Minutes and seconds.
    pub fn time(seconds: f64) -> String {
        format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60)
    }

    /// How loud it is, for a meter: 1 is as loud as a file can hold.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// The button: begins, gives up waiting, ends when the sound does, or ends now.
    pub fn press(&mut self) {
        let Some(tape) = &self.tape else { return };
        match self.state {
            State::Off => {
                (self.noted, self.level) = (tape.noted(), 0.0);
                self.take = Take { rate: tape.rate, ..Take::default() };
                tape.keep_all(true);
                self.state = State::Waiting;
            }
            State::Waiting => self.off(),
            State::Running => self.state = State::Ending,
            State::Ending => self.finish(None),
        }
    }

    fn off(&mut self) {
        if let Some(tape) = &self.tape {
            tape.keep_all(false);
        }
        self.state = State::Off;
    }

    /// Ends with what there is.
    fn finish(&mut self, said: Option<String>) {
        self.off();
        if let Some(tape) = &self.tape {
            let end = self.from + self.take.frames() as u64;
            self.take.notes = notes(tape, self.noted, self.from, end);
        }
        let take = std::mem::take(&mut self.take);
        if take.frames() > 0 {
            self.done = Some(Take { said, ..take });
        }
    }

    /// The sound is being given up, as the tab's been left or the speakers have gone. What was recorded is kept.
    pub fn interrupted(&mut self) {
        match self.state {
            State::Off => {}
            State::Waiting => self.off(),
            State::Running | State::Ending => {
                self.gather();
                if self.is_on() {
                    self.finish(Some(tr("It ended when the synthesizer gave up the speakers.").to_string()));
                }
            }
        }
    }

    /// Each frame: takes what's been made since the last. True once there's a take to be had.
    pub fn look_after(&mut self) -> bool {
        self.gather();
        self.done.is_some()
    }

    pub fn taken(&mut self) -> Option<Take> {
        self.done.take()
    }

    fn gather(&mut self) {
        let Some(tape) = self.tape.clone().filter(|_| self.is_on()) else { return };
        if self.state == State::Waiting {
            let Some(first) = tape.notes(self.noted).into_iter().find(|n| n.on) else { return };
            (self.from, self.next, self.state) = (first.at, first.at, State::Running);
        }
        let quiet = tape.quiet_from();
        let mut to = tape.written();
        let most = self.from + u64::from(tape.rate) * u64::from(LONGEST);
        let over = to >= most;
        to = to.min(most);
        // With no note left, what was made after the last of them is nothing.
        let ended = self.state == State::Ending && quiet.is_some();
        if let Some(quiet) = quiet.filter(|_| ended) {
            to = to.min(quiet.max(self.next));
        }
        let before = self.take.frames();
        if !tape.read(self.next, to, &mut self.take.sides) {
            self.take.sides.iter_mut().for_each(|s| s.truncate(before));
            self.finish(Some(tr("The computer was held up for so long that some of the sound was lost. This is what there was until then.").to_string()));
            return;
        }
        self.next = to;
        // The meter falls by itself, and goes up at once.
        let loudest = self.take.sides.iter().flat_map(|s| &s[before..]).fold(0.0f32, |m, s| m.max(s.abs()));
        self.level = loudest.max(self.level * 0.88);
        if over {
            self.finish(Some(tf!("It ended at {} minutes, which is the longest that's recorded.", LONGEST / 60)));
        } else if ended {
            self.finish(None);
        }
    }

    /// The last half minute as a take, from the first note in it. False if there isn't any.
    pub fn keep_last(&mut self) -> bool {
        let Some(tape) = self.tape.clone().filter(|_| !self.is_on()) else { return false };
        let to = tape.written();
        let mut from = tape.oldest();
        // A note that was there already is cut into; otherwise it starts with the first.
        let all = tape.notes(0);
        let down = all.iter().filter(|n| n.at < from).fold(0i32, |n, k| if k.on { n + 1 } else { n - 1 }) > 0;
        if let Some(first) = all.iter().find(|n| n.on && n.at >= from).filter(|_| !down) {
            from = first.at;
        }
        let mut take = Take { rate: tape.rate, ..Take::default() };
        if !tape.read(from, to, &mut take.sides) {
            return false;
        }
        if let Some(quiet) = tape.quiet_from() {
            let frames = (quiet.max(from) - from) as usize;
            take.sides.iter_mut().for_each(|s| s.truncate(frames));
        }
        take.notes = notes(&tape, 0, from, to);
        if take.frames() == 0 || take.notes.is_empty() && take.sides.iter().flatten().all(|s| s.abs() < 1e-4) {
            return false;
        }
        self.done = Some(take);
        true
    }

    /// How long is always held, in seconds.
    #[cfg(test)]
    pub fn held() -> u32 {
        crate::engine::tape::HELD
    }
}

/// The notes of a stretch of the tape, counted from its start.
fn notes(tape: &Tape, after: u64, from: u64, to: u64) -> Vec<Noted> {
    tape.notes(after).into_iter().filter(|n| (from..to).contains(&n.at)).map(|n| Noted { at: n.at - from, ..n }).collect()
}

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
