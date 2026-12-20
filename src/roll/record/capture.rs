//! What's played, made into notes and controllers at their places in the song. It knows nothing of the song or the
//! engine: it's given each key with the place that was being heard, in order, and each jump.

use super::clock::Spot;
use crate::engine::instrument::Control;
use std::collections::{BTreeMap, BTreeSet};

/// A key that's played: whose, and its channel and number there.
pub type Slot = (u16, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    /// What's sounded may be another key, for a pad, and for the drums' track.
    On { slot: Slot, key: u8, velocity: u8, drum: bool },
    Off { slot: Slot, release: u8 },
    Control { by: u16, control: Control, drum: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// By `engine::live::now`.
    pub at: u64,
    pub did: Did,
}

/// A note as it was played, in ticks of the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Played {
    pub key: u8,
    pub velocity: u8,
    pub release: u8,
    pub drum: bool,
    pub start: f64,
    pub end: f64,
    pub run: u64,
}

/// A controller, by what it is and not its value.
pub type Which = (u8, u8);

pub fn which(control: Control) -> Which {
    match control {
        Control::Controller(number, _) => (0, number),
        Control::Bend(_) => (1, 0),
        Control::Pressure(_) => (2, 0),
        Control::KeyPressure(key, _) => (3, key),
        Control::Program(_) => (4, 0),
        Control::Setting(..) => (5, 0),
    }
}

/// Whether it's one to be recorded. Not a sound being chosen, which would take the track's own away, nor what's sent
/// in pairs that have to stay in order, nor "all notes off".
pub fn recorded(control: Control) -> bool {
    match control {
        Control::Controller(number, _) => !matches!(number, 0 | 6 | 32 | 38 | 96..=101 | 120..),
        Control::Bend(_) | Control::Pressure(_) | Control::KeyPressure(..) => true,
        Control::Program(_) | Control::Setting(..) => false,
    }
}

/// The controller with nobody touching it, for those that spring back or are let go of: the pedals, the wheels and
/// how hard the keys are pressed. A knob stays where it's left.
pub fn at_rest(control: Control) -> Option<Control> {
    Some(match control {
        Control::Controller(number @ (1 | 64..=69), _) => Control::Controller(number, 0),
        Control::Bend(_) => Control::Bend(0),
        Control::Pressure(_) => Control::Pressure(0),
        Control::KeyPressure(key, _) => Control::KeyPressure(key, 0),
        _ => return None,
    })
}

fn is_switch(control: Control) -> bool {
    matches!(control, Control::Controller(64..=69, _))
}

/// A controller that's held for less than this before it's moved again needn't be written.
const BRIEF: u64 = 3_000_000;
/// And a bend this small, a fifth of a hundredth of a semitone, only if it's where the wheel comes to rest.
const SLIGHT: i32 = 8;
const RESTS: u64 = 30_000_000;

/// Leaves out what nobody could hear or see.
#[derive(Clone, Copy, Debug)]
struct Thin {
    last: Option<(u64, Control)>,
    /// One that's written if it stays.
    waiting: Option<(u64, f64, Control)>,
}

impl Thin {
    fn slight(&self, control: Control) -> bool {
        matches!((self.last, control), (Some((_, Control::Bend(was))), Control::Bend(is)) if is != 0 && i32::from(is).abs() < 8191 && (i32::from(is) - i32::from(was)).abs() < SLIGHT)
    }

    fn due(&mut self, now: u64, all: bool) -> Option<(f64, Control)> {
        let (at, tick, control) = self.waiting?;
        let wait = if self.slight(control) { RESTS } else { BRIEF };
        if !all && now.saturating_sub(at) < wait {
            return None;
        }
        self.waiting = None;
        if self.last.is_some_and(|l| l.1 == control) {
            return None;
        }
        self.last = Some((at, control));
        Some((tick, control))
    }

    /// Takes one, and gives what's to be written.
    fn add(&mut self, at: u64, tick: f64, control: Control) -> [Option<(f64, Control)>; 2] {
        let before = self.due(at, false);
        self.waiting = Some((at, tick, control));
        let soon = self.last.is_some_and(|l| at.saturating_sub(l.0) < BRIEF) && !is_switch(control);
        let now = if soon || self.slight(control) { None } else { self.due(at, true) };
        [before, now]
    }
}

#[derive(Clone, Copy, Debug)]
struct Down {
    key: u8,
    velocity: u8,
    drum: bool,
    start: f64,
    /// How long before the song began it was struck, in ticks.
    early: f64,
    run: u64,
}

/// What's held and turned now, and by whom.
#[derive(Clone, Default)]
pub struct Hands {
    keys: BTreeSet<Slot>,
    turned: BTreeMap<(bool, Which), (u16, Control)>,
}

impl Hands {
    pub fn feel(&mut self, did: Did) {
        match did {
            Did::On { slot, .. } => _ = self.keys.insert(slot),
            Did::Off { slot, .. } => _ = self.keys.remove(&slot),
            Did::Control { by, control, drum } => {
                let Some(rest) = at_rest(control) else { return };
                if rest == control {
                    self.turned.remove(&(drum, which(control)));
                } else {
                    self.turned.insert((drum, which(control)), (by, control));
                }
            }
        }
    }

    /// The pedals and wheels that aren't at rest, and whether they're the drums'.
    pub fn turned(&self) -> Vec<(bool, Control)> {
        self.turned.iter().map(|((drum, _), (_, control))| (*drum, *control)).collect()
    }

    pub fn holders(&self) -> BTreeSet<u16> {
        self.keys.iter().map(|slot| slot.0).chain(self.turned.values().map(|t| t.0)).collect()
    }

    /// What lets go of all that somebody holds, for when their keyboard's gone.
    pub fn let_go(&self, by: u16) -> Vec<Did> {
        let keys = self.keys.iter().filter(|slot| slot.0 == by).map(|slot| Did::Off { slot: *slot, release: 64 });
        let turned = self.turned.iter().filter(|(_, (whose, _))| *whose == by).filter_map(|((drum, _), (_, control))| Some(Did::Control { by, control: at_rest(*control)?, drum: *drum }));
        keys.chain(turned).collect()
    }
}

#[derive(Default)]
pub struct Capture {
    /// A key struck this little before a beginning, in ticks, belongs to its first beat.
    near: f64,
    run: Option<u64>,
    down: BTreeMap<Slot, Down>,
    pub notes: Vec<Played>,
    /// Their ticks, whether they're the drums', and what they are.
    pub controls: Vec<(f64, bool, Control)>,
    thin: BTreeMap<(bool, Which), Thin>,
    hands: Hands,
    /// What was held when this run began, to be written once something's played in it.
    carried: bool,
    /// Where the run began.
    began: f64,
    /// The first note struck in this run.
    pub first: Option<f64>,
}

impl Capture {
    /// With what's held already.
    pub fn new(near: f64, hands: &Hands) -> Capture {
        Capture { near, hands: hands.clone(), carried: true, ..Capture::default() }
    }

    /// The song begins afresh, so it isn't known where it is.
    pub fn forget_run(&mut self) {
        self.run = None;
    }

    /// The song's heard to be here, if that's not known from anything that's been played.
    pub fn begin(&mut self, run: u64, tick: f64) {
        if self.run.is_none() {
            (self.run, self.began) = (Some(run), tick);
        }
    }

    pub fn add(&mut self, event: Event, spot: Spot) {
        let (run, tick, early) = match spot {
            Spot::Song { run, tick } => (run, tick, 0.0),
            Spot::Early { run, tick, by } => (run, tick, by),
        };
        self.begin(run, tick);
        // In the count-in, what counts is only where the pedals have got to when the song begins.
        let heard = match event.did {
            Did::On { .. } => true,
            Did::Off { slot, .. } => self.down.contains_key(&slot),
            Did::Control { control, .. } => recorded(control),
        };
        if heard && early <= 0.0 {
            self.carry(event.at);
        }
        self.hands.feel(event.did);
        match event.did {
            Did::On { slot, key, velocity, drum } => {
                // A key that's struck again without having been let go.
                self.let_go(slot, tick, early, 64);
                self.down.insert(slot, Down { key, velocity, drum, start: tick, early, run });
                if early <= self.near {
                    self.first = Some(self.first.unwrap_or(tick).min(tick));
                }
            }
            Did::Off { slot, release } => self.let_go(slot, tick, early, release),
            Did::Control { control, drum, .. } => {
                if recorded(control) && early <= 0.0 {
                    self.put(event.at, tick, drum, control);
                }
            }
        }
    }

    fn put(&mut self, at: u64, tick: f64, drum: bool, control: Control) {
        let thin = self.thin.entry((drum, which(control))).or_insert(Thin { last: None, waiting: None });
        self.controls.extend(thin.add(at, tick, control).into_iter().flatten().map(|(tick, control)| (tick, drum, control)));
    }

    /// Writes what was held already when the run began.
    fn carry(&mut self, at: u64) {
        if std::mem::take(&mut self.carried) {
            let began = self.began;
            for (drum, control) in self.hands.turned() {
                if recorded(control) {
                    self.put(at, began, drum, control);
                }
            }
        }
    }

    fn let_go(&mut self, slot: Slot, tick: f64, early: f64, release: u8) {
        let Some(down) = self.down.remove(&slot) else { return };
        let end = if early > 0.0 {
            // Over before the song began: it's the first beat's if it was struck near it.
            if down.early > self.near {
                return;
            }
            down.start + (down.early - early).max(1.0)
        } else {
            tick
        };
        self.write(down, end, release);
    }

    fn write(&mut self, down: Down, end: f64, release: u8) {
        self.notes.push(Played { key: down.key, velocity: down.velocity, release, drum: down.drum, start: down.start, end: end.max(down.start), run: down.run });
    }

    /// The song has jumped, having been heard up to `end`. Going round a loop, a key struck just before and still down
    /// was meant for the beat that begins it again.
    pub fn jump(&mut self, at: u64, end: f64, to: Option<(u64, f64)>, round: bool) {
        if !self.down.is_empty() {
            self.carry(at);
        }
        for (slot, down) in std::mem::take(&mut self.down) {
            match to {
                Some((run, tick)) if round && end - down.start < self.near => _ = self.down.insert(slot, Down { start: tick, early: 0.0, run, ..down }),
                _ if down.early > self.near && end <= down.start => {}
                _ => self.write(down, end, 64),
            }
        }
        self.rest(at, end);
        if let Some((run, tick)) = to {
            (self.run, self.began) = (Some(run), tick);
            self.first = self.down.values().map(|_| tick).next();
        }
        self.carried = true;
    }

    /// Lets go of every pedal and wheel that this run has moved, at a place.
    fn rest(&mut self, at: u64, end: f64) {
        self.settle(at, true);
        for ((drum, _), thin) in std::mem::take(&mut self.thin) {
            if let Some((_, last)) = thin.last
                && let Some(rest) = at_rest(last).filter(|r| *r != last)
            {
                self.controls.push((end, drum, rest));
            }
        }
    }

    /// The controllers that have stayed where they are long enough to be written; or all of them.
    pub fn settle(&mut self, now: u64, all: bool) {
        for ((drum, _), thin) in &mut self.thin {
            self.controls.extend(thin.due(now, all).map(|(tick, control)| (tick, *drum, control)));
        }
    }

    /// It's over: what's down is let go here. Nothing's left if the song never began.
    pub fn finish(&mut self, at: u64, spot: Option<Spot>) {
        match spot {
            Some(Spot::Song { tick, .. }) => self.jump(at, tick, None, false),
            _ => {
                self.down.clear();
                self.thin.clear();
            }
        }
    }

    pub fn run(&self) -> Option<u64> {
        self.run
    }

    /// For drawing: the notes whose keys are still down.
    pub fn down(&self) -> impl Iterator<Item = (u8, f64, u8, bool)> {
        self.down.values().map(|d| (d.key, d.start, d.velocity, d.drum))
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.controls.is_empty()
    }
}
