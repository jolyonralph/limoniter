//! What each MIDI keyboard's knobs and pads have been taught, kept by the keyboard's name in a file of its own beside
//! the settings (`midi-keyboards.json`): an older Limoniter drops from the settings what it doesn't know. For the
//! same reason whatever isn't understood here is kept, and written back as it was.

use crate::i18n::{tf, tr};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What moves a control.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A controller, 0 to 127.
    Knob { channel: u8, number: u8 },
    /// Two of them, `number` and the one 32 further on, that say one thing to 14 bits. Most send the coarser first.
    Fine { channel: u8, number: u8, low_first: bool },
    /// A parameter chosen by number (NRPN), and whether it has the finer half.
    Parameter { channel: u8, number: u16, fine: bool },
    /// A pad or a key.
    Note { channel: u8, key: u8 },
}

impl Source {
    pub fn channel(&self) -> u8 {
        match self {
            Source::Knob { channel, .. } | Source::Fine { channel, .. } | Source::Parameter { channel, .. } | Source::Note { channel, .. } => *channel,
        }
    }

    /// Whether they're the same knob, however well its messages are understood.
    pub fn same(&self, other: &Source) -> bool {
        use Source::*;
        self.channel() == other.channel()
            && match (self, other) {
                (Knob { number: a, .. }, Knob { number: b, .. }) | (Fine { number: a, .. }, Fine { number: b, .. }) => a == b,
                (Knob { number: a, .. }, Fine { number: b, .. }) | (Fine { number: b, .. }, Knob { number: a, .. }) => *a == *b || *a == *b + 32,
                (Parameter { number: a, .. }, Parameter { number: b, .. }) => a == b,
                (Note { key: a, .. }, Note { key: b, .. }) => a == b,
                _ => false,
            }
    }

    pub fn words(&self) -> String {
        let on = self.channel() + 1;
        match self {
            Source::Knob { number, .. } => tf!("controller {} on channel {}", number, on),
            Source::Fine { number, .. } => tf!("controllers {} and {} on channel {}", number, number + 32, on),
            Source::Parameter { number, .. } => tf!("parameter {} on channel {}", number, on),
            Source::Note { key, .. } => tf!("the pad or key {} ({}) on channel {}", crate::sound_pitch::midi_name((*key).into()), key, on),
        }
    }

    /// The same, for a button.
    pub fn short(&self) -> String {
        match self {
            Source::Knob { number, .. } | Source::Fine { number, .. } => tf!("Controller {}", number),
            Source::Parameter { number, .. } => tf!("Parameter {}", number),
            Source::Note { key, .. } => tf!("Pad or key {}", crate::sound_pitch::midi_name((*key).into())),
        }
    }

    fn write(&self, to: &mut Map<String, Value>) {
        to.insert("channel".into(), json!(self.channel() + 1));
        match self {
            Source::Knob { number, .. } => to.insert("controller".into(), json!(number)),
            Source::Fine { number, low_first, .. } => {
                to.insert("low_first".into(), json!(low_first));
                to.insert("controller14".into(), json!(number))
            }
            Source::Parameter { number, fine, .. } => {
                to.insert("fine".into(), json!(fine));
                to.insert("nrpn".into(), json!(number))
            }
            Source::Note { key, .. } => to.insert("note".into(), json!(key)),
        };
    }

    fn read(from: &mut Map<String, Value>) -> Option<Source> {
        let channel = channel(from)?;
        let mut flag = |name| from.remove(name).and_then(|v| v.as_bool()).unwrap_or(false);
        let (low_first, fine) = (flag("low_first"), flag("fine"));
        let mut number = |name, most| from.remove(name).and_then(|v| v.as_u64()).filter(|n| *n <= most);
        if let Some(n) = number("controller", 127) {
            Some(Source::Knob { channel, number: n as u8 })
        } else if let Some(n) = number("controller14", 31) {
            Some(Source::Fine { channel, number: n as u8, low_first })
        } else if let Some(n) = number("nrpn", 16383) {
            Some(Source::Parameter { channel, number: n as u16, fine })
        } else {
            number("note", 127).map(|n| Source::Note { channel, key: n as u8 })
        }
    }
}

/// Channels are 1 to 16 in the file, as on the keyboards.
fn channel(from: &mut Map<String, Value>) -> Option<u8> {
    from.remove("channel").and_then(|v| v.as_u64()).filter(|c| (1..=16).contains(c)).map(|c| c as u8 - 1)
}

/// What a knob's numbers mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Where it is.
    Place,
    /// Steps from an endless knob: up from 1, and down from 127.
    Wrap,
    /// Steps: up from 1, and down from 65.
    Sign,
    /// Steps: up from 65, and down from 63.
    Around64,
    /// A button: each press does it once.
    Press,
    /// A switch is on for as long as the button is.
    Follow,
}

impl How {
    pub const KNOB: [How; 4] = [How::Place, How::Wrap, How::Sign, How::Around64];
    pub const BUTTON: [How; 2] = [How::Press, How::Follow];

    fn key(self) -> &'static str {
        match self {
            How::Place => "place",
            How::Wrap => "steps-127",
            How::Sign => "steps-65",
            How::Around64 => "steps-63",
            How::Press => "press",
            How::Follow => "follow",
        }
    }

    /// The steps a number means, if this kind of knob sends steps.
    pub fn steps(self, value: u8) -> Option<i32> {
        let value = i32::from(value);
        match self {
            How::Wrap => Some(if value < 64 { value } else { value - 128 }),
            How::Sign => Some(if value < 64 { value } else { 64 - value }),
            How::Around64 => Some(value - 64),
            How::Place | How::Press | How::Follow => None,
        }
    }
}

/// One knob or pad and its control.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub control: String,
    pub source: Source,
    pub how: How,
    pub backwards: bool,
    pub(super) rest: Map<String, Value>,
}

impl Entry {
    pub fn new(control: &str, source: Source, how: How) -> Entry {
        Entry { control: control.to_string(), source, how, backwards: false, rest: Map::new() }
    }

    fn read(value: &Value) -> Option<Entry> {
        let mut rest = value.as_object()?.clone();
        let source = Source::read(&mut rest)?;
        let control = rest.remove("control")?.as_str()?.to_string();
        let how = rest.remove("how")?;
        let how = [How::KNOB.as_slice(), &How::BUTTON].concat().into_iter().find(|h| how.as_str() == Some(h.key()))?;
        let backwards = rest.remove("backwards").and_then(|v| v.as_bool()).unwrap_or(false);
        Some(Entry { control, source, how, backwards, rest })
    }

    fn write(&self) -> Value {
        let mut map = self.rest.clone();
        map.insert("control".into(), json!(self.control));
        self.source.write(&mut map);
        map.insert("how".into(), json!(self.how.key()));
        map.insert("backwards".into(), json!(self.backwards));
        Value::Object(map)
    }
}

/// A pad and its drum.
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub channel: u8,
    pub key: u8,
    /// General MIDI's number for it. A sample of the person's own may come to be named beside it: `rest` keeps that.
    pub drum: u8,
    /// 0 to 1.
    pub level: f32,
    /// How much louder a harder hit is, 0 to 1.
    pub answers: f32,
    pub(super) rest: Map<String, Value>,
}

impl Pad {
    pub fn new(channel: u8, key: u8, drum: u8) -> Pad {
        Pad { channel, key, drum, level: 1.0, answers: 1.0, rest: Map::new() }
    }

    fn read(value: &Value) -> Option<Pad> {
        let mut rest = value.as_object()?.clone();
        let channel = channel(&mut rest)?;
        let mut number = |name| rest.remove(name).and_then(|v| v.as_u64()).filter(|n| *n < 128).map(|n| n as u8);
        let (key, drum) = (number("note")?, number("drum")?);
        let mut part = |name| rest.remove(name).and_then(|v| v.as_f64()).map_or(1.0, |v| v.clamp(0.0, 100.0) as f32 / 100.0);
        let (level, answers) = (part("level"), part("velocity"));
        Some(Pad { channel, key, drum, level, answers, rest })
    }

    fn write(&self) -> Value {
        let mut map = self.rest.clone();
        map.insert("channel".into(), json!(self.channel + 1));
        map.insert("note".into(), json!(self.key));
        map.insert("drum".into(), json!(self.drum));
        map.insert("level".into(), json!((self.level * 100.0).round() as u32));
        map.insert("velocity".into(), json!((self.answers * 100.0).round() as u32));
        Value::Object(map)
    }
}

/// All that's known of one keyboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyboard {
    /// Not ticked in Settings.
    pub off: bool,
    /// A knob whose place isn't the control's takes it there at once, and doesn't wait till it passes it.
    pub jump: bool,
    pub pads: Vec<Pad>,
    /// What its knobs move, for each thing that has controls.
    pub sets: BTreeMap<String, Vec<Entry>>,
    /// Pads and knobs, by set, that a newer Limoniter wrote.
    odd_pads: Vec<Value>,
    odd: BTreeMap<String, Vec<Value>>,
    pub(super) rest: Map<String, Value>,
}

impl Keyboard {
    pub fn pad(&self, channel: u8, key: u8) -> Option<&Pad> {
        self.pads.iter().find(|p| (p.channel, p.key) == (channel, key))
    }

    fn read(value: &Value) -> Keyboard {
        let mut k = Keyboard { rest: value.as_object().cloned().unwrap_or_default(), ..Keyboard::default() };
        let mut flag = |name| k.rest.remove(name).and_then(|v| v.as_bool()).unwrap_or(false);
        (k.off, k.jump) = (flag("off"), flag("jump"));
        for pad in k.rest.remove("pads").as_ref().and_then(Value::as_array).into_iter().flatten() {
            match Pad::read(pad) {
                Some(pad) => k.pads.push(pad),
                None => k.odd_pads.push(pad.clone()),
            }
        }
        for (set, entries) in k.rest.remove("sets").as_ref().and_then(Value::as_object).into_iter().flatten() {
            for entry in entries.as_array().into_iter().flatten() {
                match Entry::read(entry) {
                    Some(entry) => k.sets.entry(set.clone()).or_default().push(entry),
                    None => k.odd.entry(set.clone()).or_default().push(entry.clone()),
                }
            }
        }
        k
    }

    fn write(&self) -> Value {
        let mut map = self.rest.clone();
        map.insert("off".into(), json!(self.off));
        map.insert("jump".into(), json!(self.jump));
        map.insert("pads".into(), self.pads.iter().map(Pad::write).chain(self.odd_pads.iter().cloned()).collect());
        let mut sets: BTreeMap<&String, Vec<Value>> = self.sets.iter().map(|(set, entries)| (set, entries.iter().map(Entry::write).collect())).collect();
        for (set, entries) in &self.odd {
            sets.entry(set).or_default().extend(entries.iter().cloned());
        }
        map.insert("sets".into(), Value::Object(sets.into_iter().map(|(set, entries)| (set.clone(), Value::Array(entries))).collect()));
        Value::Object(map)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    pub keyboards: BTreeMap<String, Keyboard>,
    /// Written in since it was read or saved.
    pub changed: bool,
    path: Option<PathBuf>,
    /// There was a file and it couldn't be read: it's put aside, not written over.
    damaged: bool,
    pub(super) rest: Map<String, Value>,
}

impl Book {
    /// The person's own, or in a test, one that's kept nowhere.
    pub fn own() -> Book {
        match crate::settings::data_folder().filter(|_| !cfg!(test)) {
            Some(folder) => Book::at(&folder.join("midi-keyboards.json")),
            None => Book::default(),
        }
    }

    pub fn at(path: &Path) -> Book {
        let mut book = match std::fs::read_to_string(path) {
            Ok(text) => Book::read(&text).unwrap_or(Book { damaged: true, ..Book::default() }),
            // None yet, which is no trouble; or one that can't be read, which is.
            Err(e) => Book { damaged: e.kind() != std::io::ErrorKind::NotFound, ..Book::default() },
        };
        book.path = Some(path.to_path_buf());
        book
    }

    pub fn read(text: &str) -> Option<Book> {
        let mut rest = match serde_json::from_str(text).ok()? {
            Value::Object(map) => map,
            _ => return None,
        };
        let keyboards = rest.remove("keyboards");
        let keyboards = keyboards.as_ref().and_then(Value::as_object).into_iter().flatten().map(|(name, k)| (name.clone(), Keyboard::read(k))).collect();
        Some(Book { keyboards, rest, ..Book::default() })
    }

    pub fn write(&self) -> String {
        let mut map = self.rest.clone();
        map.insert("keyboards".into(), Value::Object(self.keyboards.iter().map(|(name, k)| (name.clone(), k.write())).collect()));
        serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default() + "\n"
    }

    /// A keyboard's page, begun if it has none.
    pub fn keyboard(&mut self, name: &str) -> &mut Keyboard {
        self.keyboards.entry(name.to_string()).or_default()
    }

    /// Saves it, if it's been written in. A file that stops half way leaves the old one as it was.
    pub fn save(&mut self) -> Result<(), String> {
        if !self.changed {
            return Ok(());
        }
        self.changed = false;
        let Some(path) = &self.path else { return Ok(()) };
        let save = || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            if self.damaged {
                std::fs::rename(path, path.with_extension("json.damaged"))?;
            }
            let new = path.with_extension("json.new");
            std::fs::write(&new, self.write())?;
            std::fs::rename(&new, path)
        };
        save().map_err(|e: std::io::Error| tf!("{} couldn't be saved ({}).", tr("What the MIDI keyboards have learned"), e))?;
        self.damaged = false;
        Ok(())
    }
}
