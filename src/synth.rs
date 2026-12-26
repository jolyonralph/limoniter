//! The synthesizer's own tab: one sound of the synthesizer (`fm`), FM or analogue, shown as six simple controls or in full, played
//! from a MIDI keyboard, the computer's keys or the mouse for as long as the tab is the one in front.
//!
//! The sound itself is kept here as a `Sheet`, and every way of changing it changes only that: the screen, a knob, a
//! file, undo. `playing` sends the engine whatever differs from what it was last sent.

pub mod arrange;
pub mod file;
pub mod library;
pub mod looper;
pub mod playing;
pub mod recorder;
pub mod sampler;
pub mod settings;
pub mod surprise;
pub mod syx;
pub(crate) mod ui;

#[cfg(test)]
mod tests;

use crate::fm::patch::{self, Patch, Synth};
use crate::i18n::{tf, tr};
use crate::midi_learn::Learner;
use playing::Playing;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How many changes can be undone.
const UNDO: usize = 500;
/// A knob that has been still for this long has finished its change.
const STILL: Duration = Duration::from_millis(600);

/// Which of the lists a sound was chosen from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum From {
    /// None: it was made up.
    #[default]
    Nowhere,
    Ours(usize),
    File,
    /// A voice of the DX7 file opened so many files in.
    Voice(usize, usize),
}

/// Where a sound came from, and how it was then: what tells whether it's been changed since.
#[derive(Clone, Debug, Default)]
struct Origin {
    from: From,
    path: Option<PathBuf>,
    /// The sound and its name as they were opened or last saved. A made-up one has never been.
    saved: Option<(Patch, String)>,
    /// What its file said that this Limoniter doesn't know.
    rest: Vec<String>,
}

/// The sound in the tab, and all that undo brings back.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub patch: Patch,
    pub name: String,
    /// Which `Origin` it has.
    origin: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Simple,
    Full,
}

/// What the Full page shows beside the operators or the oscillators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Operator,
    Filter,
    /// The analogue synthesizer's envelope.
    Loudness,
    Pitch,
    Waves,
    Routes,
    Whole,
}

/// What the tab asks the program to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Save,
    OpenSyx,
    /// The box that makes samples of the sound.
    MakeSamples,
    /// What's been recorded is to be looked at, and kept.
    Recorded,
    /// Settings, at MIDI keyboards.
    Settings,
    ShowFolder,
    ChooseFolder,
    /// Writes every voice of the DX7 file as a sound of the person's own.
    KeepBank,
}

/// How loud the keys and the drums are here: not a part of the sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub level: f32,
    pub pan: f32,
    pub mute: bool,
    pub drum_level: f32,
    pub drum_pan: f32,
}

impl Default for Mix {
    fn default() -> Mix {
        Mix { level: 1.0, pan: 0.0, mute: false, drum_level: 1.0, drum_pan: 0.0 }
    }
}

/// Another sound, waiting to hear what's to become of the changes to this one.
pub struct Waiting {
    sheet: Sheet,
    origin: Origin,
}

pub struct SynthTab {
    now: Sheet,
    origins: Vec<Origin>,
    /// The last sheet put in the history, which is `now` but while something's being dragged.
    settled: Sheet,
    past: VecDeque<Sheet>,
    future: Vec<Sheet>,
    /// When a knob of a keyboard last moved something.
    knob_moved: Option<Instant>,

    pub page: Page,
    pub section: Section,
    /// The operator chosen, from 0.
    pub chosen: usize,
    pub show_list: bool,
    pub library: library::Library,
    pub bank: Option<syx::Bank>,
    banks: usize,
    /// What couldn't be matched in the DX7 voice last chosen.
    pub unmatched: Vec<String>,
    pub waiting: Option<Waiting>,
    /// The sound each synthesizer had when another was chosen, to come back to.
    kept: [Option<(Sheet, Origin)>; Synth::ALL.len()],
    pub acts: Vec<Act>,
    /// The last thing to tell the person, and whether it's bad news.
    pub said: Option<(String, bool)>,

    pub learner: Learner,
    pub playing: Playing,
    pub mix: Mix,
    /// How many recordings there have been, to name the next.
    pub takes: usize,
    /// Where knobs last put settings that go in steps, which can't say so themselves.
    steps_at: BTreeMap<usize, f64>,
    /// The C that the computer's Z key plays, as octaves of MIDI's.
    pub octave: u8,
    /// The keys down, by what's holding each.
    held: BTreeSet<(Held, u8)>,
    ui: ui::State,
}

/// What's holding a key down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    Midi,
    Computer,
    Mouse,
    /// A sound being heard as it's chosen.
    Trial,
}

impl Default for SynthTab {
    fn default() -> SynthTab {
        SynthTab::ours(0)
    }
}

impl SynthTab {
    fn with(sheet: Sheet, origin: Origin) -> SynthTab {
        SynthTab {
            settled: sheet.clone(),
            now: sheet,
            origins: vec![origin],
            past: VecDeque::new(),
            future: Vec::new(),
            knob_moved: None,
            page: Page::Simple,
            section: Section::Operator,
            chosen: 0,
            show_list: true,
            library: library::Library::default(),
            bank: None,
            banks: 0,
            unmatched: Vec::new(),
            waiting: None,
            kept: Default::default(),
            acts: Vec::new(),
            said: None,
            learner: playing::no_learner(),
            playing: Playing::default(),
            mix: Mix::default(),
            takes: 0,
            steps_at: BTreeMap::new(),
            octave: 4,
            held: BTreeSet::new(),
            ui: ui::State::default(),
        }
    }

    /// With one of the synthesizer's own sounds.
    pub fn ours(which: usize) -> SynthTab {
        let (sheet, origin) = ours(which);
        SynthTab::with(sheet, origin)
    }

    /// With a sound's file.
    pub fn opened(read: file::Read, path: PathBuf) -> SynthTab {
        let (sheet, origin) = opened(read, path);
        SynthTab::with(sheet, origin)
    }

    pub fn patch(&self) -> &Patch {
        &self.now.patch
    }

    pub fn name(&self) -> &str {
        &self.now.name
    }

    #[cfg(test)]
    pub fn rename(&mut self, name: &str) {
        self.now.name = file::one_line(name);
    }

    pub fn path(&self) -> Option<&Path> {
        self.origin().path.as_deref()
    }

    /// What the file of this sound said that isn't understood, to be written back.
    pub fn rest(&self) -> &[String] {
        &self.origin().rest
    }

    fn origin(&self) -> &Origin {
        &self.origins[self.now.origin]
    }

    /// Whether it isn't as it was opened or last saved.
    pub fn is_modified(&self) -> bool {
        self.origin().saved.as_ref().is_none_or(|(patch, name)| (patch, name) != (&self.now.patch, &self.now.name))
    }

    pub fn title(&self) -> String {
        match self.path().and_then(Path::file_name) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => format!("{}.{}", if self.now.name.is_empty() { tr("Sound") } else { &self.now.name }, file::ENDING),
        }
    }

    pub fn mark_saved(&mut self, path: &Path) {
        self.settle();
        let origin = &mut self.origins[self.now.origin];
        (origin.path, origin.from) = (Some(path.to_path_buf()), From::File);
        origin.saved = Some((self.now.patch.clone(), self.now.name.clone()));
    }

    pub fn status_words(&self) -> String {
        if self.synth() == Synth::Analogue {
            let on = (0..patch::OSCS).filter(|i| self.now.patch.get(patch::osc(*i, patch::O_LEVEL)) > 0.0).count();
            return tf!("{} \u{b7} oscillators: {} \u{b7} notes: {}", self.now.name, on, self.playing.voices());
        }
        let heard = (0..patch::OPS).filter(|i| self.now.patch.get(patch::op(*i, patch::HEARD)) > 0.0).count();
        tf!("{} \u{b7} operators heard: {} \u{b7} notes: {}", self.now.name, heard, self.playing.voices())
    }

    pub fn set(&mut self, place: usize, value: f32) {
        self.now.patch.set(place, value);
    }

    // Undo.

    /// Puts what's changed in the history as one change.
    pub fn settle(&mut self) {
        if self.now != self.settled {
            let before = std::mem::replace(&mut self.settled, self.now.clone());
            self.past.push_back(before);
            if self.past.len() > UNDO {
                self.past.pop_front();
            }
            self.future.clear();
        }
        self.knob_moved = None;
    }

    /// At the end of each frame: whatever's changed is one change once nothing's being dragged, turned or typed.
    pub fn settle_when_still(&mut self, busy: bool) {
        if !busy && self.knob_moved.is_none_or(|at| at.elapsed() >= STILL) {
            self.settle();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty() || self.now != self.settled
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some(before) = self.past.pop_back() {
            self.future.push(std::mem::replace(&mut self.settled, before));
            self.go_to_settled();
        }
    }

    pub fn redo(&mut self) {
        self.settle();
        if let Some(after) = self.future.pop() {
            self.past.push_back(std::mem::replace(&mut self.settled, after));
            self.go_to_settled();
        }
    }

    fn go_to_settled(&mut self) {
        if self.settled.origin != self.now.origin {
            self.playing.afresh();
            self.unmatched.clear();
        }
        self.now = self.settled.clone();
        self.steps_at.clear();
        self.waiting = None;
    }

    /// Whether there was another sound before this one.
    pub fn can_go_back(&self) -> bool {
        self.past.iter().any(|s| s.origin != self.now.origin)
    }

    /// Back to the sound that was here before this one, as it was left. Undo's own way there, so Redo comes back.
    pub fn go_back(&mut self) {
        if self.can_go_back() {
            let here = self.now.origin;
            while self.now.origin == here {
                self.undo();
            }
        }
    }

    // Another sound.

    /// Takes another sound in place of this one. Changes to a sound that has a file are asked about first; anything
    /// else that was here can be had back by undo.
    fn take(&mut self, sheet: Sheet, origin: Origin) {
        if self.path().is_some() && self.is_modified() {
            self.waiting = Some(Waiting { sheet, origin });
        } else {
            self.take_now(sheet, origin);
        }
    }

    fn take_now(&mut self, mut sheet: Sheet, origin: Origin) {
        self.settle();
        sheet.origin = self.origins.len();
        self.origins.push(origin);
        self.now = sheet;
        self.settle();
        self.steps_at.clear();
        self.said = None;
        self.unmatched.clear();
        self.playing.afresh();
        self.playing.wants_trial = true;
    }

    /// Forgets what was here before, as nobody saw it.
    pub fn begin_here(&mut self) {
        self.past.clear();
        self.future.clear();
    }

    /// Goes on to the sound that was waiting, this one's changes having been saved or given up.
    pub fn go_on(&mut self) {
        if let Some(waiting) = self.waiting.take() {
            self.take_now(waiting.sheet, waiting.origin);
        }
    }

    /// Which synthesizer the sound here is one of.
    pub fn synth(&self) -> Synth {
        self.now.patch.synth()
    }

    /// Another synthesizer, with the sound it had when it was last here. Undo goes back.
    pub fn change_synth(&mut self, to: Synth) {
        if to == self.synth() {
            return;
        }
        self.kept[self.synth() as usize] = Some((self.now.clone(), self.origin().clone()));
        let (sheet, origin) = self.kept[to as usize].clone().unwrap_or_else(|| ours(crate::fm::sounds::first_of(to)));
        self.take(sheet, origin);
    }

    pub fn choose_ours(&mut self, which: usize) {
        let (sheet, origin) = ours(which);
        self.take(sheet, origin);
    }

    /// Reads a sound of the person's own.
    pub fn choose_file(&mut self, path: &Path) {
        match file::load(path) {
            Ok(read) => {
                let said = file::missing(&read);
                let (sheet, origin) = opened(read, path.to_path_buf());
                self.take(sheet, origin);
                self.said = said.map(|s| (s, true));
            }
            Err(why) => self.said = Some((why, true)),
        }
    }

    pub fn set_bank(&mut self, bank: syx::Bank) {
        self.said = bank.trouble().map(|t| (t, true));
        self.bank = Some(bank);
        self.banks += 1;
        self.show_list = true;
    }

    pub fn choose_voice(&mut self, which: usize) {
        let Some(voice) = self.bank.as_ref().and_then(|b| b.voices.get(which)) else { return };
        let (patch, unmatched) = voice.patch();
        let sheet = Sheet { patch: patch.clone(), name: voice.name(), origin: 0 };
        // It's in the DX7's file, so it's nothing to be lost until it's changed.
        let origin = Origin { from: From::Voice(self.banks, which), saved: Some((patch, voice.name())), ..Origin::default() };
        self.take(sheet, origin);
        if self.waiting.is_none() {
            self.unmatched = unmatched;
        }
    }

    pub fn surprise(&mut self, seed: u64) {
        let patch = surprise::make(self.synth(), seed);
        let times = self.origins.iter().filter(|o| o.saved.is_none()).count() + 1;
        self.take(Sheet { patch, name: tf!("Surprise {}", times), origin: 0 }, Origin::default());
    }

    /// One of the DX7's arrangements of the operators.
    pub fn arrange(&mut self, which: usize) {
        arrange::apply(&mut self.now.patch, which);
        self.settle();
    }
}

fn ours(which: usize) -> (Sheet, Origin) {
    let which = which.min(crate::fm::sounds::ALL.len() - 1);
    let (patch, name) = (crate::fm::sounds::patches()[which].clone(), crate::fm::sounds::ALL[which].name().to_string());
    (Sheet { patch: patch.clone(), name: name.clone(), origin: 0 }, Origin { from: From::Ours(which), saved: Some((patch, name)), ..Origin::default() })
}

fn opened(read: file::Read, path: PathBuf) -> (Sheet, Origin) {
    let sheet = Sheet { patch: read.patch.clone(), name: read.name.clone(), origin: 0 };
    (sheet, Origin { from: From::File, path: Some(path), saved: Some((read.patch, read.name)), rest: read.rest })
}
