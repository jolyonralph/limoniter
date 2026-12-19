//! Knobs, sliders, buttons and pads of a MIDI keyboard joined to controls on the screen by turning them: apart from
//! any one window, so that whatever has controls can use it. A window names its controls (`Control`), keeps their
//! values itself, and gives what arrives to `Learner::hear`, which says what each message changes.
//!
//! What's learned is kept by the keyboard's name (`book`), in sets: one for each thing that has controls, and one for
//! a single sound of it if wanted, which is looked in first.

mod book;

pub use book::{Book, Entry, How, Pad, Source};

use crate::i18n::{tf, tr};
use crate::midi_in::{Message, PadSound, Routes};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Anywhere between two ends.
    Fader,
    /// On or off.
    Switch,
    /// Does something when it's pressed. Nothing in Settings is one; the synthesizer's window will have some.
    #[allow(dead_code)]
    Button,
}

/// Something on the screen that a knob or a pad can be given to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// What it's kept by: never shown, and never changed once there are people who have learned it.
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub low: f64,
    pub high: f64,
    /// Goes up by multiplying rather than adding, as suits times and pitches. Both ends must then be over 0.
    pub by_ratio: bool,
}

impl Control {
    pub const fn fader(id: &'static str, name: &'static str, low: f64, high: f64) -> Control {
        Control { id, name, kind: Kind::Fader, low, high, by_ratio: false }
    }

    pub const fn ratio(id: &'static str, name: &'static str, low: f64, high: f64) -> Control {
        Control { id, name, kind: Kind::Fader, low, high, by_ratio: true }
    }

    pub const fn switch(id: &'static str, name: &'static str) -> Control {
        Control { id, name, kind: Kind::Switch, low: 0.0, high: 1.0, by_ratio: false }
    }

    #[allow(dead_code)]
    pub const fn button(id: &'static str, name: &'static str) -> Control {
        Control { id, name, kind: Kind::Button, low: 0.0, high: 1.0, by_ratio: false }
    }

    /// The value at a place from 0 (the low end) to 1.
    pub fn value(&self, place: f64) -> f64 {
        let place = place.clamp(0.0, 1.0);
        // The ends exactly, with no rounding.
        if place == 1.0 {
            self.high
        } else if self.by_ratio {
            self.low * (self.high / self.low).powf(place)
        } else {
            self.low + (self.high - self.low) * place
        }
    }

    pub fn place(&self, value: f64) -> f64 {
        let place = if self.by_ratio { (value / self.low).ln() / (self.high / self.low).ln() } else { (value - self.low) / (self.high - self.low) };
        if place.is_finite() { place.clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// What a message did to a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// It's now at this place, from 0 to 1.
    To(f64),
    /// A switch is now on or off.
    Set(bool),
    /// A button was pressed, or a switch is to be changed over.
    Pressed,
}

/// What a keyboard has sent so far on each channel, for the messages that take two or more to say one thing.
#[derive(Clone)]
struct Channel {
    last: [u8; 128],
    /// The parameter chosen by controllers 99 and 98, if it was the last kind chosen.
    parameter: Option<(u8, u8)>,
    data: (u8, u8),
}

impl Default for Channel {
    fn default() -> Channel {
        Channel { last: [0; 128], parameter: None, data: (0, 0) }
    }
}

/// How far a message moves things, as its source has it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Moved {
    To(f64),
    By(i32),
}

impl Channel {
    fn hear(&mut self, number: u8, value: u8) {
        self.last[usize::from(number & 127)] = value;
        let (high, low) = self.parameter.unwrap_or((127, 127));
        match number {
            99 => (self.parameter, self.data) = (Some((value, low)), (0, 0)),
            98 => (self.parameter, self.data) = (Some((high, value)), (0, 0)),
            // Registered parameters, such as the bend wheel's range, aren't knobs.
            100 | 101 => self.parameter = None,
            6 => self.data = (value, 0),
            38 => self.data.1 = value,
            _ => {}
        }
    }

    /// The parameter chosen, if it's a real one: 127 and 127 mean none.
    fn chosen(&self) -> Option<u16> {
        self.parameter.filter(|p| *p != (127, 127)).map(|(high, low)| u16::from(high) << 7 | u16::from(low))
    }

    /// What this controller moves, if it's part of a parameter.
    fn is_parameter(&self, number: u8) -> Option<u16> {
        self.chosen().filter(|_| matches!(number, 6 | 38 | 96 | 97))
    }

    /// Where `source` has got to, if this controller (already heard) is part of it.
    fn moved(&self, source: &Source, number: u8) -> Option<Moved> {
        let seven = |n: u8| f64::from(self.last[usize::from(n & 127)]) / 127.0;
        let fourteen = |high: u8, low: u8| Moved::To(f64::from(u16::from(high) << 7 | u16::from(low)) / 16383.0);
        match *source {
            Source::Knob { number: n, .. } => (n == number && self.is_parameter(number).is_none()).then(|| Moved::To(seven(n))),
            Source::Fine { number: n, low_first, .. } => {
                let (high, low) = (self.last[usize::from(n & 31)], self.last[usize::from(n & 31) + 32]);
                match number {
                    // The finer half comes next, and starts again from nothing until it does.
                    _ if number == n => Some(fourteen(high, if low_first { low } else { 0 })),
                    _ if number == n + 32 => Some(fourteen(high, low)),
                    _ => None,
                }
            }
            Source::Parameter { number: n, fine, .. } => (self.is_parameter(number) == Some(n)).then(|| match number {
                96 => Moved::By(1),
                97 => Moved::By(-1),
                _ if fine => fourteen(self.data.0, self.data.1),
                _ => Moved::To(f64::from(self.data.0) / 127.0),
            }),
            Source::Note { .. } => None,
        }
    }
}

/// A knob and its control, as they are now.
#[derive(Clone, Debug, Default)]
struct Hand {
    /// Where the knob last was.
    last: Option<f64>,
    /// Where it last put the control. While the control's still there, the knob has hold of it.
    put: Option<f64>,
    /// The knob isn't where the control is, and hasn't passed it yet.
    waiting: bool,
}

/// What one source has sent since learning began.
#[derive(Clone, Debug)]
struct Trial {
    keyboard: String,
    channel: u8,
    number: u8,
    parameter: Option<u16>,
    values: Vec<u8>,
}

/// Messages from one knob before it's taken to be the one meant: one knocked in passing sends fewer.
const ENOUGH: usize = 3;
/// How many of its messages are looked at to tell what kind it is.
const LOOKED_AT: usize = 32;

#[derive(Debug)]
struct Learning {
    control: Control,
    /// The controls to be offered after this one.
    rest: Vec<Control>,
    /// Those learned in this go: a knob still turning mustn't be taken for the next control too.
    used: Vec<(String, Source)>,
    trials: Vec<Trial>,
}

/// A knob just learned, whose kind is still being guessed.
struct Guessing {
    keyboard: String,
    control: &'static str,
    values: VecDeque<u8>,
    left: usize,
}

#[derive(Debug, Default, PartialEq)]
enum PadSetup {
    #[default]
    No,
    /// Waiting for one of the keys, so it's known what channel they're on.
    Key,
    Pads,
}

pub struct Learner {
    pub book: Book,
    /// The sets in use, the one looked in first at the front. Learning puts things in the first, but for the controls
    /// in `shared`, which go in the last.
    sets: Vec<String>,
    shared: &'static [&'static str],
    channels: BTreeMap<(String, u8), Channel>,
    hands: BTreeMap<(String, &'static str), Hand>,
    learning: Option<Learning>,
    guessing: Option<Guessing>,
    pads: PadSetup,
    /// The channels each keyboard's keys are known to play on, a bit for each.
    keys_on: BTreeMap<String, u16>,
    /// The pad last hit or chosen, for the window to show.
    pub pad_shown: Option<(String, u8, u8)>,
    /// What's just happened, in words.
    pub said: String,
    /// Something's been learned or changed since it was last asked: the keyboards' routes want doing again.
    changed: bool,
}

impl Learner {
    pub fn new(book: Book, sets: &[&str]) -> Learner {
        Learner {
            book,
            sets: sets.iter().map(|s| s.to_string()).collect(),
            shared: &[],
            channels: BTreeMap::new(),
            hands: BTreeMap::new(),
            learning: None,
            guessing: None,
            pads: PadSetup::No,
            keys_on: BTreeMap::new(),
            pad_shown: None,
            said: String::new(),
            changed: true,
        }
    }

    /// Looks in other sets from now on, as what's being worked has changed. The `shared` controls are ones that are
    /// there whichever it is, and their knobs are kept in the last set.
    pub fn use_sets(&mut self, sets: &[&str], shared: &'static [&'static str]) {
        self.shared = shared;
        if self.sets != sets {
            self.stop();
            self.said.clear();
            self.hands.clear();
            self.guessing = None;
            self.sets = sets.iter().map(|s| s.to_string()).collect();
        }
    }

    /// Whether anything learned has changed since the last time this was asked.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Has the keyboards' routes done again, as something else may have set them since.
    pub fn touch_routes(&mut self) {
        self.changed = true;
    }

    /// Tells the keyboards' own threads what's been learned, and saves it: while something's being dragged, not yet.
    pub fn settle(&mut self, inputs: &crate::midi_in::Inputs, dragging: bool) -> Result<(), String> {
        if self.take_changed() {
            let shown = inputs.shown();
            for name in self.book.keyboards.keys().chain(shown.iter().map(|s| &s.name)) {
                self.set_routes(name, &inputs.routes(name));
            }
            for (name, keyboard) in &self.book.keyboards {
                inputs.set_on(name, !keyboard.off);
            }
        }
        if dragging { Ok(()) } else { self.book.save() }
    }

    /// The book's been written in, by the window or here.
    pub fn touch(&mut self) {
        self.book.changed = true;
        self.changed = true;
    }

    /// Takes a message from a keyboard, and says which control it changes. `place` is where a control is now, from 0
    /// to 1: it's asked afresh for every message, so each change is to be made before the next message is given.
    pub fn hear(&mut self, keyboard: &str, message: Message, controls: &[Control], place: impl Fn(&Control) -> f64) -> Vec<(Control, Change)> {
        if let Message::Controller { channel, number, value } = message {
            self.channels.entry((keyboard.to_string(), channel)).or_default().hear(number, value);
        }
        if let Message::NoteOn { channel, key, .. } = message
            && self.pad_hit(keyboard, channel, key)
        {
            return Vec::new();
        }
        if self.learning.is_some() {
            self.learn_from(keyboard, message);
            return Vec::new();
        }
        self.look_at_kind(keyboard, message);
        let mut changes = Vec::new();
        for control in controls {
            let Some(entry) = self.entry_in_use(keyboard, control.id).cloned() else { continue };
            if let Some(change) = self.change(keyboard, message, control, &entry, &place) {
                changes.push((*control, change));
            }
        }
        changes
    }

    /// What a control has been given on a keyboard: from the first set that says, unless a set before it has given
    /// the same knob to something else.
    fn entry_in_use(&self, keyboard: &str, control: &str) -> Option<&Entry> {
        let sets = &self.book.keyboards.get(keyboard)?.sets;
        let mut before: Vec<&Entry> = Vec::new();
        for set in &self.sets {
            let Some(entries) = sets.get(set) else { continue };
            if let Some(entry) = entries.iter().find(|e| e.control == control) {
                return (!before.iter().any(|b| b.source.same(&entry.source))).then_some(entry);
            }
            before.extend(entries);
        }
        None
    }

    fn change(&mut self, keyboard: &str, message: Message, control: &Control, entry: &Entry, place: &impl Fn(&Control) -> f64) -> Option<Change> {
        let jump = self.book.keyboards.get(keyboard).is_some_and(|k| k.jump);
        let hand = self.hands.entry((keyboard.to_string(), control.id)).or_default();
        let (number, value) = match (message, &entry.source) {
            (Message::NoteOn { channel, key, .. }, Source::Note { channel: c, key: k }) if (channel, key) == (*c, *k) => {
                return match (control.kind, entry.how) {
                    (Kind::Fader, _) => None,
                    (Kind::Switch, How::Follow) => Some(Change::Set(true)),
                    _ => Some(Change::Pressed),
                };
            }
            (Message::NoteOff { channel, key }, Source::Note { channel: c, key: k }) if (channel, key) == (*c, *k) => {
                return (control.kind == Kind::Switch && entry.how == How::Follow).then_some(Change::Set(false));
            }
            (Message::Controller { channel, number, value }, source) if source.channel() == channel => (number, value),
            _ => return None,
        };
        let channel = self.channels.get(&(keyboard.to_string(), entry.source.channel()))?;
        let moved = channel.moved(&entry.source, number)?;
        if control.kind != Kind::Fader {
            let on = match moved {
                Moved::To(to) => to >= 0.5,
                Moved::By(_) => true,
            };
            let now = f64::from(value);
            let before = hand.last.replace(now);
            if control.kind == Kind::Switch && entry.how == How::Follow {
                return Some(Change::Set(on));
            }
            // A button sends a high number as it's pressed. Some send nothing as it's let go, so the same number
            // again is another press, while a slider going by sends a different one each time.
            return (on && before.is_none_or(|b| b < 64.0 || b == now)).then_some(Change::Pressed);
        }
        let at = place(control);
        let steps = match (moved, entry.how) {
            (Moved::By(steps), _) => Some(steps),
            (Moved::To(_), how) => how.steps(value),
        };
        if let Some(steps) = steps {
            let steps = f64::from(if entry.backwards { -steps } else { steps });
            hand.waiting = false;
            return (steps != 0.0).then(|| Change::To((at + steps / 127.0).clamp(0.0, 1.0)));
        }
        let Moved::To(to) = moved else { return None };
        let to = if entry.backwards { 1.0 - to } else { to };
        let last = hand.last.replace(to);
        let has_hold = hand.put.is_some_and(|put| (put - at).abs() < 0.004);
        let near = (to - at).abs() < 1.5 / 127.0;
        let passed = last.is_some_and(|last| (last - at) * (to - at) <= 0.0);
        if jump || has_hold || near || passed {
            (hand.put, hand.waiting) = (Some(to), false);
            Some(Change::To(to))
        } else {
            (hand.put, hand.waiting) = (None, true);
            None
        }
    }

    /// The knob that's waiting to pass a control, if one is: where the knob is, from 0 to 1.
    pub fn waiting(&self, control: &Control) -> Option<f64> {
        self.hands.iter().filter(|((_, id), hand)| *id == control.id && hand.waiting).find_map(|(_, hand)| hand.last)
    }

    // Learning a knob.

    /// Waits for a knob or a button to be used, for this control.
    pub fn learn(&mut self, control: Control) {
        self.learn_each(&[control]);
    }

    /// The same for several, one after another.
    pub fn learn_each(&mut self, controls: &[Control]) {
        let Some((first, rest)) = controls.split_first() else { return };
        self.stop_pads();
        self.said.clear();
        self.learning = Some(Learning { control: *first, rest: rest.to_vec(), used: Vec::new(), trials: Vec::new() });
        // Buttons mustn't play as they're learned, and neither should a knob go on doing what it did.
        self.changed = true;
    }

    /// The control that's waiting for its knob.
    pub fn learning(&self) -> Option<&Control> {
        self.learning.as_ref().map(|l| &l.control)
    }

    /// On to the next control, leaving this one as it is.
    pub fn skip(&mut self) {
        if let Some(mut learning) = self.learning.take()
            && !learning.rest.is_empty()
        {
            learning.control = learning.rest.remove(0);
            learning.trials.clear();
            self.learning = Some(learning);
        }
        self.changed = true;
    }

    pub fn stop(&mut self) {
        self.learning = None;
        self.stop_pads();
        self.changed = true;
    }

    /// Whether it's waiting for anything, a knob or a pad.
    pub fn busy(&self) -> bool {
        self.learning.is_some() || self.pads != PadSetup::No
    }

    fn learn_from(&mut self, keyboard: &str, message: Message) {
        let Some(learning) = &mut self.learning else { return };
        let kind = learning.control.kind;
        let found = match message {
            Message::NoteOn { channel, key, .. } if kind != Kind::Fader => Some((Source::Note { channel, key }, Vec::new())),
            Message::NoteOn { .. } => {
                self.said = tf!("That was a key or a pad. {} wants a knob or a slider.", tr(learning.control.name));
                None
            }
            // Choosing a parameter says nothing by itself, and from 120 up they're orders, not knobs.
            Message::Controller { number: 98..=101 | 120.., .. } => None,
            Message::Controller { channel, number, value } => {
                let parameter = self.channels.get(&(keyboard.to_string(), channel)).and_then(|c| c.is_parameter(number));
                try_source(&mut learning.trials, keyboard, channel, number, parameter, value, kind)
            }
            _ => None,
        };
        let Some((source, values)) = found else { return };
        if learning.used.iter().any(|(k, used)| k == keyboard && used.same(&source)) {
            return;
        }
        let control = learning.control;
        learning.used.push((keyboard.to_string(), source.clone()));
        let one_controller = matches!(source, Source::Knob { .. });
        let how = match kind {
            Kind::Fader if one_controller => guess(&values),
            Kind::Fader => How::Place,
            _ => How::Press,
        };
        let shared = self.shared.contains(&control.id);
        let set = if shared { self.sets.last() } else { self.sets.first() }.cloned().unwrap_or_default();
        let sets = &mut self.book.keyboard(keyboard).sets;
        let before = self.sets.iter().filter_map(|set| sets.get(set)).flatten().any(|e| e.source.same(&source) && e.control != control.id);
        // One knob to a control, and one control to a knob. In a set that's looked in before this one, the knob would
        // still do what it did there.
        for one in self.sets.iter().take_while(|s| **s != set) {
            if let Some(entries) = sets.get_mut(one) {
                entries.retain(|e| e.control != control.id && !e.source.same(&source));
            }
        }
        let entries = sets.entry(set).or_default();
        entries.retain(|e| e.control != control.id && !e.source.same(&source));
        self.said = tf!("{} is moved by {}.", tr(control.name), source.words());
        if before {
            self.said += " ";
            self.said += tr("It doesn't move what it did before.");
        }
        entries.push(Entry::new(control.id, source, how));
        self.hands.remove(&(keyboard.to_string(), control.id));
        self.guessing = (kind == Kind::Fader && one_controller).then(|| Guessing { keyboard: keyboard.to_string(), control: control.id, values: values.into(), left: LOOKED_AT });
        self.touch();
        self.skip();
    }

    /// A knob that has just been learned goes on being looked at: an endless one may have been turned only one way.
    fn look_at_kind(&mut self, keyboard: &str, message: Message) {
        let (Some(guessing), Message::Controller { channel, number, value }) = (&mut self.guessing, message) else { return };
        if guessing.keyboard != keyboard {
            return;
        }
        let set = self.sets.first().map_or("", String::as_str);
        let entry = self.book.keyboards.get_mut(keyboard).and_then(|k| k.sets.get_mut(set)).and_then(|s| s.iter_mut().find(|e| e.control == guessing.control));
        let Some(entry) = entry else { return };
        if entry.source.same(&Source::Knob { channel, number }) {
            guessing.values.push_back(value);
            if guessing.values.len() > LOOKED_AT {
                guessing.values.pop_front();
            }
            let values = guessing.values.make_contiguous();
            // One known to be endless stays so, however it's turned, until it sends what no endless one would.
            let how = if entry.how == How::Place { guess(values) } else { steps_of(values) };
            guessing.left -= 1;
            let over = guessing.left == 0;
            if how != entry.how {
                entry.how = how;
                self.touch();
            }
            if over {
                self.guessing = None;
            }
        }
    }

    /// What a control has been given, on every keyboard that has something for it in the first set.
    pub fn learned(&self, control: &str) -> Vec<(String, Entry)> {
        self.book.keyboards.keys().filter_map(|name| Some((name.clone(), self.entry_in_use(name, control)?.clone()))).collect()
    }

    /// Changes how a knob is understood. The person's word is the last.
    pub fn set_how(&mut self, keyboard: &str, control: &str, how: How, backwards: bool) {
        let sets = &mut self.book.keyboard(keyboard).sets;
        let Some(set) = self.sets.iter().find(|set| sets.get(*set).is_some_and(|entries| entries.iter().any(|e| e.control == control))) else { return };
        if let Some(entry) = sets.get_mut(set).and_then(|entries| entries.iter_mut().find(|e| e.control == control)) {
            (entry.how, entry.backwards) = (how, backwards);
            self.guessing = None;
            self.hands.retain(|(_, id), _| *id != control);
            self.touch();
        }
    }

    /// Takes the knobs off a control.
    pub fn forget(&mut self, control: &str) {
        for keyboard in self.book.keyboards.values_mut() {
            for set in &self.sets {
                if let Some(entries) = keyboard.sets.get_mut(set) {
                    entries.retain(|e| e.control != control);
                }
            }
        }
        self.hands.retain(|(_, id), _| *id != control);
        self.touch();
    }

    // The pads.

    /// Waits for one of the keys, then for each pad to be hit.
    pub fn set_up_pads(&mut self) {
        self.learning = None;
        self.said.clear();
        self.pads = PadSetup::Key;
        self.changed = true;
    }

    /// What to do next, while pads or knobs are being set up.
    pub fn asks(&self) -> Option<String> {
        if let Some(control) = self.learning() {
            return Some(match control.kind {
                Kind::Fader => tf!("Turn the knob or move the slider for {}, both ways.", tr(control.name)),
                _ => tf!("Press the pad or button for {}.", tr(control.name)),
            });
        }
        match self.pads {
            PadSetup::No => None,
            PadSetup::Key => Some(tr("First play one of the keys, not a pad, so that Limoniter knows which is which.").to_string()),
            PadSetup::Pads => Some(tr("Now hit each pad in turn, and choose its drum below.").to_string()),
        }
    }

    pub fn wants_a_key(&self) -> bool {
        self.pads == PadSetup::Key
    }

    /// Goes on to the pads with no key played.
    pub fn skip_key(&mut self) {
        self.pads = PadSetup::Pads;
        self.changed = true;
    }

    fn stop_pads(&mut self) {
        self.pads = PadSetup::No;
    }

    /// A note while the pads are being set up; true if that's all it was.
    fn pad_hit(&mut self, keyboard: &str, channel: u8, key: u8) -> bool {
        let known = self.book.keyboards.get(keyboard).is_some_and(|k| k.pad(channel, key).is_some());
        if known {
            self.pad_shown = Some((keyboard.to_string(), channel, key));
        }
        match self.pads {
            PadSetup::No => false,
            PadSetup::Key => {
                self.keys_on.insert(keyboard.to_string(), 1 << channel);
                self.pads = PadSetup::Pads;
                self.changed = true;
                true
            }
            PadSetup::Pads => {
                if !known {
                    let pads = &mut self.book.keyboard(keyboard).pads;
                    let drum = if channel == crate::midi_in::DRUM_CHANNEL { key } else { next_drum(pads) };
                    pads.push(Pad::new(channel, key, drum));
                    self.pad_shown = Some((keyboard.to_string(), channel, key));
                    self.touch();
                }
                true
            }
        }
    }

    pub fn forget_pad(&mut self, keyboard: &str, channel: u8, key: u8) {
        self.book.keyboard(keyboard).pads.retain(|p| (p.channel, p.key) != (channel, key));
        self.touch();
    }

    /// What to say of a pad that sends just what a key does, if it's known that one can.
    pub fn same_as_a_key(&self, keyboard: &str, channel: u8, key: u8) -> Option<String> {
        let same = self.keys_on.get(keyboard).is_some_and(|channels| channels & 1 << channel != 0);
        same.then(|| {
            tf!(
                "The keys are on channel {} too, so the key {} plays this drum as well, and nothing the keyboard sends tells the two apart. If the keyboard can put its pads on another channel (10 is usual), do that and set them up again; or use its octave buttons to move the keys away.",
                channel + 1,
                crate::sound_pitch::midi_name(key.into())
            )
        })
    }

    // What the MIDI driver's thread is told.

    /// Sets down which of a keyboard's notes and controllers are spoken for.
    pub fn set_routes(&self, keyboard: &str, routes: &Routes) {
        // Made apart and then set down, so that nothing played meanwhile goes astray.
        let new = Routes::default();
        self.fill_routes(keyboard, &new);
        new.hush(self.pads != PadSetup::No || self.learning().is_some_and(|c| c.kind != Kind::Fader));
        routes.become_like(&new);
    }

    fn fill_routes(&self, keyboard: &str, routes: &Routes) {
        let Some(k) = self.book.keyboards.get(keyboard) else { return };
        for pad in &k.pads {
            routes.set_pad(pad.channel, pad.key, PadSound { drum: pad.drum, level: pad.level, answers: pad.answers });
        }
        // After the pads: one given to a button is the button's.
        for entry in self.sets.iter().filter_map(|set| k.sets.get(set)).flatten() {
            match entry.source {
                Source::Note { channel, key } => routes.keep_note(channel, key),
                Source::Knob { channel, number } => routes.keep_controller(channel, number),
                Source::Fine { channel, number, .. } => [number, number + 32].iter().for_each(|n| routes.keep_controller(channel, *n)),
                Source::Parameter { channel, .. } => [6, 38, 96, 97, 98, 99].iter().for_each(|n| routes.keep_controller(channel, *n)),
            }
        }
    }
}

/// The drum offered for the next pad: the most used ones first, and then any not given out yet.
fn next_drum(pads: &[Pad]) -> u8 {
    const FIRST: [u8; 16] = [36, 38, 42, 46, 41, 45, 50, 49, 39, 37, 51, 56, 54, 70, 62, 64];
    FIRST.into_iter().chain(crate::engine::drums::ALL).find(|drum| !pads.iter().any(|p| p.drum == *drum)).unwrap_or(36)
}

/// Adds a controller's message to what's been seen, and says if that's enough to know which knob is meant.
fn try_source(trials: &mut Vec<Trial>, keyboard: &str, channel: u8, number: u8, parameter: Option<u16>, value: u8, kind: Kind) -> Option<(Source, Vec<u8>)> {
    if kind != Kind::Fader {
        // A pedal or button going down; as it comes up it sends a low number.
        return (value >= 64).then_some((parameter.map_or(Source::Knob { channel, number }, |number| Source::Parameter { channel, number, fine: false }), Vec::new()));
    }
    let same = |t: &Trial, n: u8| t.keyboard == keyboard && t.channel == channel && t.number == n && t.parameter == parameter;
    let at = trials.iter().position(|t| same(t, number)).unwrap_or_else(|| {
        trials.push(Trial { keyboard: keyboard.to_string(), channel, number, parameter, values: Vec::new() });
        trials.len() - 1
    });
    trials[at].values.push(value);
    if trials[at].values.len() < ENOUGH {
        return None;
    }
    if let Some(number) = parameter {
        let fine = trials.iter().any(|t| same(t, 38));
        return Some((Source::Parameter { channel, number, fine }, Vec::new()));
    }
    // Controllers 0 to 31 may each have a finer half, 32 further on.
    let partner = match number {
        0..=31 => number + 32,
        32..=63 => number - 32,
        _ => 255,
    };
    let source = match trials.iter().position(|t| same(t, partner)) {
        Some(other) => {
            let (high, low) = if number < 32 { (at, other) } else { (other, at) };
            Source::Fine { channel, number: number % 32, low_first: low < high }
        }
        None => Source::Knob { channel, number },
    };
    Some((source, trials[at].values.clone()))
}

/// What kind of knob sends these. One with ends sends where it is, so hardly ever the same number twice running; an
/// endless one sends a step each time, mostly the smallest, in one of three ways of writing up and down.
fn guess(values: &[u8]) -> How {
    let twice = values.windows(2).filter(|w| w[0] == w[1]).count();
    if values.len() < ENOUGH || twice * 2 < values.len() - 1 { How::Place } else { steps_of(values) }
}

/// The way of writing steps that all of these fit, if one does.
fn steps_of(values: &[u8]) -> How {
    let all = |of: fn(u8) -> bool| values.iter().all(|v| of(*v));
    let any = |of: fn(u8) -> bool| values.iter().any(|v| of(*v));
    if all(|v| matches!(v, 49..=63 | 65..=79)) {
        How::Around64
    } else if all(|v| matches!(v, 1..=15 | 65..=79)) && any(|v| v >= 65) {
        How::Sign
    } else if all(|v| matches!(v, 1..=15 | 113..=127)) {
        How::Wrap
    } else {
        How::Place
    }
}

#[cfg(test)]
mod tests;
