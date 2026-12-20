//! Recording what's played into the song: the keys of a MIDI keyboard, of the computer's and of the screen's, each at
//! the place that was being heard as it went down (`record::clock`), made into notes and controllers
//! (`record::capture`), and written in the song here as it goes, so that little is ever waiting to be lost. Each
//! recording, or each pass round a loop, is one step of undo.
//!
//! What's played with nothing recording is remembered for a while too, so that it can be kept after all.

pub mod capture;
pub mod choices;
pub mod clock;

#[cfg(test)]
mod tests;

use super::RollTab;
use crate::engine::instrument::Control;
use crate::engine::live;
use crate::engine::player::CLICKS;
use crate::engine::song::{NoteData, SongData};
use crate::i18n::{tf, tr};
use crate::midi_doc::edit::{Edit, NewNote};
use crate::midi_doc::{Id, What};
use crate::midi_in::{DRUM_CHANNEL, Inputs, Message, Status, Way};
use crate::synth::Held;
use capture::{Capture, Did, Event, Hands, Which, which};
use choices::{Choices, Metronome};
use clock::{Clock, Jump, Spot, after, micros};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

/// Whose the keys are that aren't a MIDI keyboard's.
const COMPUTER: u16 = u16::MAX;
const MOUSE: u16 = u16::MAX - 1;
/// How often what's been played is written in the song. Each time the engine has to have the song again.
const WRITTEN_EVERY: u64 = 200_000_000;
/// How far past its end a song may be recorded, in millionths of a second, and the most clicks in it.
const PAST_THE_END: f64 = 3600e6;
const MOST_CLICKS: usize = 40_000;
/// How much of what's played is remembered, and the silence that ends one go at it, when the song isn't playing.
const REMEMBERED: usize = 50_000;
const REMEMBERED_FOR: u64 = 600_000_000_000;
const PAUSE: u64 = 3_000_000_000;

/// A note or a point of a take, for putting back.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Thing {
    Note(NewNote),
    Point(u64, What),
}

#[derive(Clone, Debug)]
struct Item {
    track: usize,
    /// Those it's had, each time it's been put in the song. Undo may bring back any of them.
    ids: Vec<Id>,
    thing: Thing,
}

impl Item {
    fn new(track: usize, thing: Thing) -> Item {
        Item { track, ids: Vec::new(), thing }
    }

    fn remove(&self, id: Id) -> Edit {
        match self.thing {
            Thing::Note(_) => Edit::RemoveNote(self.track, id),
            Thing::Point(..) => Edit::RemovePoint(self.track, id),
        }
    }

    fn add(&self) -> Edit {
        match self.thing {
            Thing::Note(note) => Edit::AddNote(self.track, note),
            Thing::Point(tick, what) => Edit::AddPoint(self.track, tick, what),
        }
    }
}

type Take = Vec<Item>;

struct Recording {
    track: usize,
    /// The pads', if it has one to go to.
    drums: Option<usize>,
    capture: Capture,
    /// Each pass is a take, and those so far.
    taking: bool,
    takes: Vec<Take>,
    /// What this pass has written.
    pass: Take,
    /// The song as this pass last left it: if it's still that, more's joined to the same step.
    version: Option<u64>,
    written: u64,
    /// What this pass has been played over, for the track and for the drums.
    over: [Option<(f64, f64)>; 2],
    /// How far each controller has been written in this pass.
    reach: BTreeMap<(bool, Which), u64>,
    notes: usize,
    passes: usize,
    /// A pad was struck, and there's no track for it.
    nowhere: bool,
}

/// What was played with nothing recording.
#[derive(Clone, Copy, Debug)]
enum Kept {
    Event(Event, Option<Spot>),
    Jump { jump: Jump, end: f64, round: bool },
}

impl Kept {
    fn at(&self) -> u64 {
        match self {
            Kept::Event(event, _) => event.at,
            Kept::Jump { jump, .. } => jump.at,
        }
    }

    fn struck(&self) -> bool {
        matches!(self, Kept::Event(Event { did: Did::On { .. }, .. }, _))
    }
}

/// What the engine was last given, besides the song: whether there are clicks, whether it goes on past its end, and
/// what's left out of it.
pub type Given = (bool, bool, Option<u64>, usize);

#[derive(Default)]
pub struct State {
    pub choices: Choices,
    asked_for: bool,
    clock: Clock,
    keyboards: Vec<String>,
    /// What the computer's keys and the screen's have done since the last look.
    queue: Vec<Event>,
    /// What's held and turned, whether or not it's being recorded.
    hands: Hands,
    on: Option<Recording>,
    memory: VecDeque<Kept>,
    /// The stretch of the song that was last heard, with nothing recording.
    heard_run: Option<u64>,
    /// The last recording's, to choose from.
    takes: Vec<Take>,
}

impl RollTab {
    pub fn is_recording(&self) -> bool {
        self.record.on.is_some()
    }

    /// Takes up what was chosen the last time, in any song.
    pub(super) fn take_up_choices(&mut self) {
        if !std::mem::replace(&mut self.record.asked_for, true)
            && let Some(own) = Choices::own()
        {
            self.record.choices = own;
        }
    }

    pub(super) fn choose_recording(&mut self, choices: Choices) {
        if choices != self.record.choices {
            self.record.choices = choices;
            if let Err(why) = self.record.choices.save() {
                self.said = Some((why, true));
            }
        }
    }

    fn near(&self) -> f64 {
        self.bars.crotchet as f64 / 4.0
    }

    /// Where pads' notes go: the track that's chosen if it has drums, or the one that plays them.
    fn drum_track(&self) -> Option<usize> {
        if self.is_drums(self.track) {
            return Some(self.track);
        }
        self.shown.layout.tracks.get(usize::from(self.shown.layout.drums())).copied()
    }

    fn recording(&self, taking: bool) -> Recording {
        Recording {
            track: self.track,
            drums: self.drum_track(),
            capture: Capture::new(self.near(), &self.record.hands),
            taking,
            takes: Vec::new(),
            pass: Vec::new(),
            version: None,
            written: 0,
            over: [None; 2],
            reach: BTreeMap::new(),
            notes: 0,
            passes: 0,
            nowhere: false,
        }
    }

    /// Begins to record on the chosen track, or stops recording, with the song playing on.
    pub fn record_or_not(&mut self) {
        if self.is_recording() {
            return self.finish_recording();
        }
        if !self.can_sound() {
            self.said = Some((tr("There's nothing to play the song through, so nothing can be recorded with it.").to_string(), true));
            return;
        }
        // What was played before this isn't part of it.
        self.listen();
        self.record.takes.clear();
        self.record.memory.clear();
        self.said = None;
        self.record.on = Some(self.recording(self.record.choices.takes && self.looping));
        if self.is_playing() { self.send() } else { self.begin(self.record.choices.count_in) }
    }

    /// Writes what's still to be written, with the keys that are down let go here. The song isn't stopped by this.
    pub fn finish_recording(&mut self) {
        if !self.is_recording() {
            return;
        }
        self.listen();
        let now = self.now();
        let spot = self.spot(now);
        if let Some(on) = &mut self.record.on {
            on.capture.finish(now, spot);
        }
        self.write(true);
        self.end_pass();
        let Some(on) = self.record.on.take() else { return };
        self.said = Some(if on.nowhere {
            (tr("Pads need a track of drums to be recorded on. + Drums adds one.").to_string(), true)
        } else if on.notes == 0 && on.passes == 0 {
            (tr("Nothing was played, so nothing was recorded.").to_string(), false)
        } else if on.takes.len() > 1 {
            (tf!("Takes recorded: {}. The last is in the song.", on.takes.len()), false)
        } else {
            (tf!("Notes recorded: {}. Undo takes them out again.", on.notes), false)
        });
        if on.takes.len() > 1 {
            self.record.takes = on.takes;
        }
        self.record.heard_run = None;
    }

    // Listening.

    fn now(&self) -> u64 {
        self.shifted(live::now())
    }

    /// The person's own correction.
    fn shifted(&self, at: u64) -> u64 {
        at.saturating_add_signed(i64::from(self.record.choices.later) * 1_000_000)
    }

    fn spot(&self, at: u64) -> Option<Spot> {
        self.record.clock.spot(at, self.shown.tempo.as_ref()?)
    }

    /// A key of the computer's or the screen's, at this moment.
    pub(super) fn played_here(&mut self, by: Held, key: u8, velocity: Option<u8>) {
        let by = match by {
            Held::Computer => COMPUTER,
            Held::Mouse => MOUSE,
            Held::Midi | Held::Trial => return,
        };
        let slot = (by, 0, key);
        let did = velocity.map_or(Did::Off { slot, release: 64 }, |velocity| Did::On { slot, key, velocity, drum: false });
        self.record.queue.push(Event { at: live::now(), did });
    }

    /// What a keyboard's message is, as the engine has played it.
    fn did(inputs: &Inputs, name: &str, by: u16, message: Message) -> Option<Did> {
        let routes = inputs.routes(name);
        let control = |channel: u8, control| Some(Did::Control { by, control, drum: channel == DRUM_CHANNEL });
        match message {
            Message::NoteOn { channel, key, velocity } => {
                let slot = (by, channel, key);
                let (drum, key, velocity) = match routes.way(channel, key) {
                    Way::Kept => return None,
                    Way::Key => (false, key, velocity),
                    Way::Pad(pad) => (true, pad.drum, pad.velocity(velocity)),
                };
                (velocity > 0).then_some(Did::On { slot, key, velocity, drum })
            }
            Message::NoteOff { channel, key } => Some(Did::Off { slot: (by, channel, key), release: 64 }),
            // A pad's pressure is its own affair.
            Message::KeyPressure { channel, key, value } if routes.way(channel, key) == Way::Key => control(channel, Control::KeyPressure(key, value)),
            Message::Controller { channel, number, value } if !routes.controller_kept(channel, number) || (number, value < 64) == (64, true) => control(channel, Control::Controller(number, value)),
            Message::Pressure { channel, value } => control(channel, Control::Pressure(value)),
            Message::Bend { channel, by } => control(channel, Control::Bend(by)),
            _ => None,
        }
    }

    /// Takes in what's been played since the last look, and where the song was then.
    pub(super) fn listen(&mut self) {
        if let Some(remote) = self.playing.remote() {
            let rate = remote.rate();
            while let Some(place) = remote.place() {
                self.record.clock.add(place, rate);
            }
        }
        let mut events = std::mem::take(&mut self.record.queue);
        if let Some(inputs) = self.playing.inputs.clone() {
            for (name, message, at) in inputs.heard_when() {
                self.hear(message);
                let by = self.record.keyboards.iter().position(|k| *k == name).unwrap_or_else(|| {
                    self.record.keyboards.push(name.clone());
                    self.record.keyboards.len() - 1
                }) as u16;
                let at = u64::try_from(at.duration_since(live::began()).as_nanos()).unwrap_or(u64::MAX);
                events.extend(RollTab::did(&inputs, &name, by, message).map(|did| Event { at, did }));
            }
            events.extend(self.gone(&inputs, &events));
        }
        events.sort_by_key(|e| e.at);
        for event in events {
            let event = Event { at: self.shifted(event.at), ..event };
            self.jump_until(event.at);
            self.take(event);
        }
        let now = self.now();
        self.jump_until(now);
        if let Some(Spot::Song { run, tick }) = self.spot(now) {
            match &mut self.record.on {
                Some(on) => on.capture.begin(run, tick),
                None => self.record.heard_run = Some(run),
            }
        }
        self.record.clock.tidy(now);
        if let Some(on) = &mut self.record.on {
            on.capture.settle(now, false);
            if !on.capture.is_empty() && now.saturating_sub(on.written) >= WRITTEN_EVERY {
                self.write(false);
            }
        }
        while self.record.memory.len() > REMEMBERED || self.record.memory.front().is_some_and(|k| k.at() + REMEMBERED_FOR < now) {
            self.record.memory.pop_front();
        }
    }

    /// Lets go of what a keyboard held that has been pulled out.
    fn gone(&mut self, inputs: &Inputs, coming: &[Event]) -> Vec<Event> {
        let mut hands = self.record.hands.clone();
        coming.iter().for_each(|e| hands.feel(e.did));
        let mut held: BTreeSet<u16> = hands.holders();
        held.retain(|by| usize::from(*by) < self.record.keyboards.len());
        if held.is_empty() {
            return Vec::new();
        }
        let shown = inputs.shown();
        let gone = |by: &u16| !shown.iter().any(|s| s.name == self.record.keyboards[usize::from(*by)] && s.status == Status::Open);
        let gone: Vec<u16> = held.into_iter().filter(gone).collect();
        if gone.is_empty() {
            return Vec::new();
        }
        self.held.retain(|h| h.0 != Held::Midi);
        let at = live::now();
        gone.into_iter().flat_map(|by| hands.let_go(by)).map(|did| Event { at, did }).collect()
    }

    fn take(&mut self, event: Event) {
        self.record.hands.feel(event.did);
        let spot = self.spot(event.at);
        match (&mut self.record.on, spot) {
            (Some(on), Some(spot)) => on.capture.add(event, spot),
            // A moment before the engine has begun to count, or after it has stopped.
            (Some(_), None) => {}
            (None, _) => {
                if let Some(Spot::Song { run, .. } | Spot::Early { run, .. }) = spot {
                    self.record.heard_run = Some(run);
                }
                self.record.memory.push_back(Kept::Event(event, spot));
            }
        }
    }

    /// Goes through the song's jumps that have been heard by a moment.
    fn jump_until(&mut self, until: u64) {
        let run = match &self.record.on {
            Some(on) => on.capture.run(),
            None => self.record.heard_run,
        };
        let Some(run) = run else { return };
        for jump in self.record.clock.jumps(run, until) {
            let Some(Spot::Song { tick, .. }) = self.spot(jump.at.saturating_sub(1)) else {
                // It was only just about to begin.
                continue;
            };
            let crotchet = self.bars.crotchet as f64;
            let round = self.loop_range().filter(|(from, to)| jump.to.is_some_and(|t| (t - *from as f64).abs() < 1.0) && (tick - *to as f64).abs() < crotchet);
            let end = round.map_or(tick, |(_, to)| to as f64);
            if let Some(on) = &mut self.record.on {
                on.capture.jump(jump.at, end, jump.to.map(|to| (jump.run, to)), round.is_some());
                self.write(true);
                self.end_pass();
            } else {
                self.record.memory.push_back(Kept::Jump { jump, end, round: round.is_some() });
                self.record.heard_run = jump.to.map(|_| jump.run);
            }
            if jump.to.is_some() {
                self.turn_again();
            }
        }
    }

    /// The song's own controllers have just been put back as they are at the place it's jumped to. What's still held or
    /// turned by hand is heard again.
    fn turn_again(&mut self) {
        let (keys, drums) = self.plan();
        let turned: Vec<(bool, Control)> = self.record.hands.turned();
        if let Some(remote) = self.playing.remote() {
            for (drum, control) in turned {
                remote.control(if drum { drums } else { keys }, control);
            }
        }
    }

    // Writing.

    /// Writes what's been played in the song, as part of this pass's step. Without `all`, a note that's been moved on
    /// to a place the song has yet to come to waits, or it would be heard twice.
    fn write(&mut self, all: bool) {
        let Some(mut on) = self.record.on.take() else { return };
        self.write_for(&mut on, all);
        self.record.on = Some(on);
    }

    fn write_for(&mut self, on: &mut Recording, all: bool) {
        // The engine's put its controllers where the song has them each time it's given it, so it has them all.
        on.capture.settle(self.now(), true);
        let quantise = self.record.choices.quantise && self.snap != super::time::Snap::Off;
        let place = |tick: f64| if quantise { self.snap.nearest(&self.bars, tick) } else { tick.round().max(0.0) as u64 };
        let (run, here) = (self.record.clock.newest_run(), self.position());
        let ready = |n: &capture::Played| all || !quantise || n.run != run || (place(n.start) as f64) < here;
        let (notes, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut on.capture.notes).into_iter().partition(ready);
        on.capture.notes = waiting;
        let controls = std::mem::take(&mut on.capture.controls);
        if notes.is_empty() && controls.is_empty() {
            return;
        }
        let ours: HashSet<Id> = on.pass.iter().flat_map(|i| i.ids.iter().copied()).collect();
        let targets = [Some(on.track), on.drums];
        let mut add: Vec<Item> = Vec::new();
        for n in &notes {
            let Some(track) = targets[usize::from(n.drum)].filter(|t| *t < self.song.tracks.len()) else {
                on.nowhere = true;
                continue;
            };
            let over = &mut on.over[usize::from(n.drum)];
            *over = Some(over.map_or((n.start, n.end), |(a, b)| (a.min(n.start), b.max(n.end))));
            let offset = self.shown.offsets[track];
            let start = place(n.start);
            let length = if quantise { (n.end - n.start).round() as u64 } else { (n.end.round() as u64).saturating_sub(start) };
            let note = NewNote { channel: self.channel_of(track), key: n.key, velocity: n.velocity.clamp(1, 127), start: start.saturating_sub(offset), length: Some(length.max(1)), release: n.release };
            add.push(Item::new(track, Thing::Note(note)));
        }
        let mut gone: HashSet<Id> = HashSet::new();
        let mut edits: Vec<Edit> = Vec::new();
        // A controller takes the place of what it did before, as far as it's been moved now. Of two at a tick, the last.
        let mut points: BTreeMap<(bool, Which, u64), Control> = BTreeMap::new();
        for (tick, drum, control) in controls {
            points.insert((drum, which(control), tick.round().max(0.0) as u64), control);
        }
        for (&(drum, what, tick), &control) in &points {
            let Some(track) = targets[usize::from(drum)].filter(|t| *t < self.song.tracks.len()) else { continue };
            let (offset, channel) = (self.shown.offsets[track], self.channel_of(track));
            let tick = tick.saturating_sub(offset);
            let from = on.reach.insert((drum, what), tick).unwrap_or(tick);
            let under = |p: &&crate::midi_doc::Point| (from..=tick).contains(&p.at.tick) && matches!(p.what, What::Control { channel: c, control } if c == channel && which(control) == what);
            for p in self.song.tracks[track].points.iter().filter(under) {
                if !ours.contains(&p.id) && gone.insert(p.id) {
                    edits.push(Edit::RemovePoint(track, p.id));
                }
            }
            add.push(Item::new(track, Thing::Point(tick, What::Control { channel, control })));
        }
        if add.is_empty() {
            return;
        }
        // The takes before this one make way for it.
        for item in on.takes.iter().flatten() {
            if let Some(id) = self.there(item)
                && gone.insert(id)
            {
                edits.push(item.remove(id));
            }
        }
        if self.record.choices.replace {
            for (track, over) in targets.iter().zip(on.over) {
                if let (Some(track), Some((from, to))) = (*track, over) {
                    let offset = self.shown.offsets[track];
                    let (from, to) = ((from.round() as u64).saturating_sub(offset), (to.round() as u64).saturating_sub(offset));
                    for n in self.song.tracks[track].notes.iter().filter(|n| n.start.tick < to && !ours.contains(&n.id) && !gone.contains(&n.id)) {
                        if n.start.tick >= from {
                            edits.push(Edit::RemoveNote(track, n.id));
                        } else if n.end.is_none_or(|e| e.at.tick > from) {
                            edits.push(Edit::ChangeNote(track, n.id, NewNote { length: Some(from - n.start.tick), ..NewNote::from(n) }));
                        }
                    }
                }
            }
        }
        edits.extend(add.iter().map(Item::add));
        let more = on.version == Some(self.version);
        let Some(ids) = self.edit(&edits, more) else { return };
        add.iter_mut().zip(ids).for_each(|(item, id)| item.ids.push(id));
        on.notes += add.iter().filter(|i| matches!(i.thing, Thing::Note(_))).count();
        on.pass.extend(add);
        (on.version, on.written) = (Some(self.version), self.now());
    }

    /// The next thing played begins a new step, and a new take.
    fn end_pass(&mut self) {
        let Some(on) = &mut self.record.on else { return };
        let pass = std::mem::take(&mut on.pass);
        on.passes += usize::from(!pass.is_empty());
        if on.taking && !pass.is_empty() {
            on.takes.push(pass);
        }
        (on.version, on.over) = (None, [None; 2]);
        on.reach.clear();
    }

    /// The channel a track's new notes are on.
    fn channel_of(&self, t: usize) -> u8 {
        self.song.tracks[t].channel().unwrap_or_else(|| self.song.free_channel())
    }

    /// Which of an item's ids is in the song, if it's there.
    fn there(&self, item: &Item) -> Option<Id> {
        let track = self.song.tracks.get(item.track)?;
        match item.thing {
            Thing::Note(_) => track.notes.iter().map(|n| n.id).find(|id| item.ids.contains(id)),
            Thing::Point(..) => track.points.iter().map(|p| p.id).find(|id| item.ids.contains(id)),
        }
    }

    // Takes.

    /// How many there are to choose from, and which of them is in the song.
    pub(super) fn takes(&self) -> Option<(usize, Option<usize>)> {
        let takes = &self.record.takes;
        (!takes.is_empty()).then(|| (takes.len(), takes.iter().position(|take| take.iter().any(|item| self.there(item).is_some()))))
    }

    pub(super) fn choose_take(&mut self, which: usize) {
        let Some((count, now)) = self.takes() else { return };
        if which >= count || now == Some(which) {
            return;
        }
        let mut edits = Vec::new();
        if let Some(now) = now {
            // Whatever's been done to it since goes with it.
            let mut take = std::mem::take(&mut self.record.takes[now]);
            take.retain(|item| self.there(item).is_some());
            for item in &mut take {
                let Some(id) = self.there(item) else { continue };
                edits.push(item.remove(id));
                let track = &self.song.tracks[item.track];
                match &mut item.thing {
                    Thing::Note(note) => track.notes.iter().filter(|n| n.id == id).for_each(|n| *note = NewNote::from(n)),
                    Thing::Point(tick, what) => track.points.iter().filter(|p| p.id == id).for_each(|p| (*tick, *what) = (p.at.tick, p.what)),
                }
            }
            self.record.takes[now] = take;
        }
        edits.extend(self.record.takes[which].iter().map(Item::add));
        if let Some(ids) = self.edit(&edits, false) {
            self.record.takes[which].iter_mut().zip(ids).for_each(|(item, id)| item.ids.push(id));
            self.picked.clear();
        }
    }

    /// The one that's in the song stays in it.
    pub(super) fn forget_takes(&mut self) {
        self.record.takes.clear();
    }

    // What's just been played.

    pub(super) fn has_played(&self) -> bool {
        !self.is_recording() && self.record.memory.iter().any(Kept::struck)
    }

    /// Writes what was last played with nothing recording: where it was played, if the song was playing, or else at the
    /// place the song's played from.
    pub fn keep_played(&mut self) {
        if self.is_recording() {
            return;
        }
        self.listen();
        let memory: Vec<Kept> = self.record.memory.iter().copied().collect();
        let Some(last) = memory.iter().rposition(Kept::struck) else {
            self.said = Some((tr("Nothing's been played that isn't in the song already.").to_string(), false));
            return;
        };
        let with_song = matches!(memory[last], Kept::Event(_, Some(_)));
        let mut capture = Capture::new(self.near(), &Hands::default());
        let now = self.now();
        if with_song {
            let from = memory[..last].iter().rposition(|k| matches!(k, Kept::Jump { jump, .. } if jump.to.is_none())).map_or(0, |i| i + 1);
            // Round a loop, the last time each part of it was gone through.
            let round = memory[from..].iter().any(|k| matches!(k, Kept::Jump { round: true, .. }));
            let pass = self.loop_range().filter(|_| round).zip(self.shown.tempo.as_ref()).map(|((a, b), tempo)| ((micros(tempo, b as f64) - micros(tempo, a as f64)) * 1000.0) as u64);
            let since = pass.map_or(0, |pass| (memory[last].at() + 1).saturating_sub(pass));
            let mut over = false;
            for kept in &memory[from..] {
                match *kept {
                    Kept::Event(event, Some(spot)) if event.at >= since => capture.add(event, spot),
                    Kept::Event(..) => {}
                    Kept::Jump { jump, end, round } => {
                        capture.jump(jump.at, end, jump.to.map(|to| (jump.run, to)), round);
                        over = jump.to.is_none();
                        if over {
                            break;
                        }
                    }
                }
            }
            if !over {
                capture.finish(now, self.spot(now));
            }
        } else {
            // Back to where there was a silence.
            let (mut down, mut from, mut before) = (0i32, 0, None);
            for (i, kept) in memory[..=last].iter().enumerate() {
                let Kept::Event(event, None) = kept else {
                    (down, from, before) = (0, i + 1, None);
                    continue;
                };
                if down <= 0 && before.is_some_and(|at| event.at > at + PAUSE) {
                    (down, from) = (0, i);
                }
                down += match event.did {
                    Did::On { .. } => 1,
                    Did::Off { .. } => -1,
                    Did::Control { .. } => 0,
                };
                before = Some(event.at);
            }
            let played = &memory[from..];
            let (Some(first), Some(tempo)) = (played.iter().find(|k| k.struck()).map(Kept::at), self.shown.tempo.as_ref()) else { return };
            let (place, began) = (self.place as f64, self.place as f64);
            let tick = |at: u64| Spot::Song { run: 0, tick: after(tempo, place, at as f64 - first as f64).max(began) };
            for kept in played {
                if let Kept::Event(event, None) = kept {
                    capture.add(*event, tick(event.at));
                }
            }
            capture.finish(now, Some(tick(now)));
        }
        self.record.on = Some(Recording { capture, ..self.recording(false) });
        self.write(true);
        let Some(on) = self.record.on.take() else { return };
        self.record.memory.clear();
        self.said = Some(if on.nowhere && on.notes == 0 {
            (tr("Pads need a track of drums to be recorded on. + Drums adds one.").to_string(), true)
        } else {
            (tf!("Notes kept: {}. Undo takes them out again.", on.notes), false)
        });
    }

    // What the engine's to have.

    pub(super) fn given(&self) -> Given {
        let recording = self.record.on.as_ref();
        let clicks = match self.record.choices.metronome {
            Metronome::Off => false,
            Metronome::Recording => recording.is_some(),
            Metronome::Always => true,
        };
        let first = recording.filter(|_| self.record.choices.replace).and_then(|on| on.capture.first).map(f64::to_bits);
        let takes = recording.filter(|on| on.taking).map_or(0, |on| on.pass.len() + on.takes.iter().map(Vec::len).sum::<usize>());
        (clicks, recording.is_some(), first, takes)
    }

    /// The song for the engine: with the metronome, with room past its end to record in, and without what the recording
    /// is taking the place of.
    pub(super) fn song_to_hear(&self) -> SongData {
        let (clicks, open, _, _) = self.given();
        let mut hushed: HashSet<Id> = HashSet::new();
        if let Some(on) = &self.record.on {
            if on.taking {
                hushed.extend(on.takes.iter().flatten().chain(&on.pass).flat_map(|i| i.ids.iter().copied()));
            }
            if let Some(first) = on.capture.first.filter(|_| self.record.choices.replace) {
                let ours: HashSet<Id> = on.pass.iter().flat_map(|i| i.ids.iter().copied()).collect();
                for t in [Some(on.track), on.drums].into_iter().flatten().filter(|t| *t < self.song.tracks.len()) {
                    let first = (first.round() as u64).saturating_sub(self.shown.offsets[t]);
                    hushed.extend(self.song.tracks[t].notes.iter().filter(|n| n.start.tick >= first && !ours.contains(&n.id)).map(|n| n.id));
                }
            }
        }
        let mut data = self.shown.layout.data(&self.song, &|id| hushed.contains(&id));
        let mut end = self.shown.end.max(self.loop_range().map_or(0, |r| r.1));
        if let Some(tempo) = self.shown.tempo.as_ref().filter(|_| open) {
            end = tempo.tick((micros(tempo, end.max(self.place) as f64) + PAST_THE_END) as u64) as u64;
            data.end = data.end.max(u32::try_from(end).unwrap_or(u32::MAX));
        }
        if clicks {
            data.notes.extend(self.clicks(end));
        }
        data
    }

    /// The part that clicks: the one after the pads'.
    fn click_part(&self) -> u8 {
        self.shown.layout.seats.len() as u8 + 1
    }

    fn clicks(&self, end: u64) -> Vec<NoteData> {
        let part = self.click_part();
        let mut all = Vec::new();
        let mut bar = 0;
        while bar < end && all.len() < MOST_CLICKS {
            let (from, to, _) = self.bars.bar(bar);
            let beat = self.bars.mark(from).beat;
            for (i, tick) in (from..to).step_by(beat as usize).enumerate().take_while(|(_, tick)| *tick < end) {
                let (key, velocity) = CLICKS[usize::from(i != 0)];
                let Ok(start) = u32::try_from(tick) else { return all };
                all.push(NoteData { part, key, velocity, start, length: 1 });
            }
            bar = to;
        }
        all
    }

    /// Plays from the place, after so many bars of counting, whose beats fall where the song's own would have.
    pub(super) fn count_in(&mut self, bars: u8) {
        let Some(tempo) = &self.shown.tempo else { return };
        let mark = *self.bars.mark(self.place);
        let into = self.place.saturating_sub(self.bars.bar(self.place).0);
        let (part, at) = (self.click_part(), self.place as f64);
        let beat = (micros(tempo, at + mark.beat as f64) - micros(tempo, at)) / 1e6;
        let left = (mark.beat - into % mark.beat) % mark.beat;
        let first = (into.div_ceil(mark.beat) % u64::from(mark.count.max(1))) as u8;
        let Some(remote) = self.playing.remote() else { return };
        let each = (beat * f64::from(remote.rate())).round().max(1.0);
        let wait = (each * left as f64 / mark.beat as f64).round();
        remote.count_in(part, (mark.count, first), each as u64 * u64::from(mark.count) * u64::from(bars), each as u32, wait as u32);
    }

    /// The song's about to begin from somewhere else, or with other speakers.
    pub(super) fn forget_heard(&mut self) {
        if self.record.heard_run.take().is_some() {
            let jump = Jump { at: self.now(), run: 0, to: None };
            self.record.memory.push_back(Kept::Jump { jump, end: self.place as f64, round: false });
        }
        self.record.clock.clear();
        if let Some(on) = &mut self.record.on {
            on.capture.forget_run();
        }
    }

    // For the screen.

    /// For a picture: 0 is being recorded, and any other number is so many takes to choose from.
    pub(super) fn picture_of_recording(&mut self, takes: usize) {
        let place = self.place as f64;
        let crotchet = self.bars.crotchet as f64;
        let mut on = self.recording(takes > 0);
        for take in 0..takes.max(1) {
            for i in 0..4u8 {
                let start = place + f64::from(i) * crotchet * 0.97 + take as f64 * 9.0;
                on.capture.notes.push(capture::Played { key: 60 + i * 2 + take as u8, velocity: 70 + i * 12, release: 64, drum: false, start, end: start + crotchet * 0.8, run: 0 });
            }
            if takes > 0 {
                self.record.on = Some(on);
                self.write(true);
                self.end_pass();
                let Some(back) = self.record.on.take() else { return };
                on = back;
            }
        }
        if takes > 0 {
            self.record.takes = on.takes;
        } else {
            on.written = u64::MAX;
            self.place += 4 * self.bars.crotchet;
            self.record.on = Some(on);
        }
    }

    /// The notes being played into the song that aren't in it yet: key, beginning, end and velocity.
    pub(super) fn coming_notes(&self) -> Vec<(u8, f64, f64, u8)> {
        let Some(on) = &self.record.on else { return Vec::new() };
        let here = self.position();
        let drums = on.drums == Some(on.track);
        let mine = |drum: bool| !drum || drums;
        let done = on.capture.notes.iter().filter(|n| mine(n.drum)).map(|n| (n.key, n.start, n.end, n.velocity));
        done.chain(on.capture.down().filter(|d| mine(d.3)).map(|(key, start, velocity, _)| (key, start, here.max(start), velocity))).collect()
    }

    /// What recording is doing, if it's on.
    pub(super) fn recording_words(&self) -> Option<String> {
        let on = self.record.on.as_ref()?;
        let name = self.track_name(on.track.min(self.song.tracks.len() - 1));
        if let Some(wait) = self.record.clock.counting(live::now()) {
            let beat = self.shown.tempo.as_ref().map_or(0.5, |t| (micros(t, (self.place + self.bars.mark(self.place).beat) as f64) - micros(t, self.place as f64)) / 1e6);
            return Some(tf!("Recording on {} in {}\u{2026}", name, (wait / beat.max(0.01)).ceil().max(1.0)));
        }
        let takes = on.takes.len() + 1;
        Some(if on.taking { tf!("Recording take {} on {}. Space stops.", takes, name) } else { tf!("Recording on {}. Space stops.", name) })
    }
}
