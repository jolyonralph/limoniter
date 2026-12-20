//! A MIDI keyboard in the two trackers. While a tracker's tab is the one in front, its instruments are played through
//! the sound engine with touch, several at once, and over the song if that's playing; and with Edit on, what's played
//! is worked out here to be written. Each tracker does its own writing (`tracker_host`, `chip_host`).
//!
//! The keyboards and the speakers are had and let go as the synthesizer's tab does (`synth::playing`): only one
//! program can have a keyboard on many systems, and Settings' own page wants them too.

use crate::tracker::play::Heard;
use crate::chiptrack::ChipSong;
use crate::engine::instrument::Part;
use crate::engine::remote::Remote;
use crate::engine::speakers::Speakers;
use crate::i18n::{tf, tr};
use crate::midi_in::{Hold, Inputs, Message, Plan as Lines, Playing as Joined, Status, Way as Goes};
use crate::midi_learn::{Change, Control, Learner};
use crate::tracker::sounder::{PADS, Plan};
use eframe::egui;
use egui::{RichText, Ui};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const KEYS: u8 = 0;
const PADS_PART: u8 = 1;
/// Notes begun within this of the first are its chord.
const CHORD: Duration = Duration::from_millis(80);
/// The instruments are handed to the engine again when they've been left alone this long: not at every step of a drag.
const SETTLED: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 150 });
/// A knob left alone this long has finished its turn, and the next is another undo step.
const TURN_OVER: Duration = Duration::from_millis(800);
/// The pads' first note by General MIDI, and how many are listed until a keyboard's own have been learned.
const FIRST_PAD: u8 = 36;
const PADS_LISTED: u8 = 16;
const SUSTAIN: u8 = 64;

pub const INSTRUMENT: Control = Control::fader("instrument", "Instrument", 0.0, 1.0);
pub const VOLUME: Control = Control::fader("volume", "Its volume", 0.0, 64.0);
pub const STEP: Control = Control::fader("step", "Edit step", 0.0, 16.0);
pub const OCTAVE: Control = Control::fader("octave", "Octave", 0.0, 1.0);

/// What a song's written for, which settles the notes it has and what can be written with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Amiga,
    Pc,
    Chip,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Amiga => "amiga",
            Kind::Pc => "pc",
            Kind::Chip => "chip",
        }
    }

    /// The note a pad plays until it's given another: the one a sample is heard at as it was recorded, or for a chip,
    /// the octave the computer's keys begin in.
    fn pad_note(self) -> u8 {
        match self {
            Kind::Amiga => 13,
            Kind::Pc => 49,
            Kind::Chip => 37,
        }
    }

    pub fn has_note_off(self) -> bool {
        self != Kind::Amiga
    }

    pub fn note_name(self, note: u8) -> String {
        // An Amiga song's first note is ProTracker's C-1, and the others' C-0.
        ChipSong::note_name(note + if self == Kind::Amiga { 12 } else { 0 })
    }
}

/// What's written as a keyboard is played, and what its pads play. Kept in a file of its own beside the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub volume: bool,
    pub chords: bool,
    pub offs: bool,
    /// Over a playing song, a note goes in the row nearest to when it's struck, and not the one that was being heard.
    pub nearest: bool,
    /// The pads given an instrument (from 1; 0 for none) and a note of the song's, by the pad's number.
    pub pads: BTreeMap<(Kind, u8), (u8, u8)>,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices { volume: true, chords: true, offs: false, nearest: true, pads: BTreeMap::new() }
    }
}

impl Choices {
    pub fn to_text(&self) -> String {
        let mut text = format!("volume={}\nchords={}\noffs={}\nnearest={}\n", u8::from(self.volume), u8::from(self.chords), u8::from(self.offs), u8::from(self.nearest));
        for ((kind, pad), (instrument, note)) in &self.pads {
            text += &format!("pad={},{pad},{instrument},{note}\n", kind.word());
        }
        text
    }

    pub fn from_text(text: &str) -> Choices {
        let mut choices = Choices::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "volume" => choices.volume = value.trim() != "0",
                "chords" => choices.chords = value.trim() != "0",
                "offs" => choices.offs = value.trim() == "1",
                "nearest" => choices.nearest = value.trim() != "0",
                "pad" => {
                    let mut parts = value.trim().split(',');
                    let kind = parts.next().and_then(|word| [Kind::Amiga, Kind::Pc, Kind::Chip].into_iter().find(|k| k.word() == word));
                    let mut number = || parts.next().and_then(|n| n.parse::<u8>().ok());
                    if let (Some(kind), Some(pad), Some(instrument), Some(note)) = (kind, number().filter(|p| *p < 128), number(), number().filter(|n| (1..=96).contains(n))) {
                        choices.pads.insert((kind, pad), (instrument, note));
                    }
                }
                _ => {}
            }
        }
        choices
    }

    fn file() -> Option<std::path::PathBuf> {
        if cfg!(test) { None } else { crate::settings::data_folder().map(|folder| folder.join("tracker-keyboard.txt")) }
    }

    fn own() -> Option<Choices> {
        std::fs::read_to_string(Choices::file()?).ok().map(|text| Choices::from_text(&text))
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = Choices::file() else { return Ok(()) };
        let write = || path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, self.to_text()));
        write().map_err(|e| tf!("Couldn't keep that choice: {}", e))
    }
}

/// What the tab in front has to be played.
pub struct Song<'a> {
    pub kind: Kind,
    /// The instrument the keys play, from 1, and how many there are.
    pub instrument: usize,
    pub instruments: usize,
    /// The song's note that the keyboard's middle C (60) is, and the highest there is.
    pub middle: u8,
    pub highest: u8,
    pub volumes: Vec<u8>,
    pub smooth: bool,
    /// Goes up when the instruments sound otherwise than they did.
    pub sounds: u64,
    /// The two parts for the engine: the keys' and the pads'.
    pub parts: &'a dyn Fn(Plan, Plan) -> Result<Vec<Part>, String>,
}

impl Song<'_> {
    /// What a song's own notes have added to them to be the player's: an Amiga song's begin three octaves up.
    fn raised(&self) -> u8 {
        if self.kind == Kind::Amiga { 36 } else { 0 }
    }
}

enum Way {
    #[cfg_attr(test, allow(dead_code))] // A test never opens a sound device.
    Speakers(Speakers),
    #[cfg(test)]
    Test(Remote),
}

struct Sound {
    // Before the speakers, so the keyboards leave the engine while it's there to let go of their notes.
    _joined: Joined,
    way: Way,
    sounds: u64,
    told: [Plan; 2],
}

impl Sound {
    fn remote(&mut self) -> &mut Remote {
        match &mut self.way {
            Way::Speakers(speakers) => &mut speakers.remote,
            #[cfg(test)]
            Way::Test(remote) => remote,
        }
    }
}

/// A note as the tab is to hear of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Struck {
    pub by: (String, u8, u8),
    pub instrument: u8,
    /// The song's own number for the note.
    pub note: u8,
    pub velocity: u8,
    pub at: Instant,
}

/// What a keyboard has done.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    Struck(Struck),
    /// Let go of, with the pedal too.
    LetGo { by: (String, u8, u8), at: Instant },
    /// A knob has put a control somewhere, from 0 to 1. The number is the undo step it's part of.
    Turned(Control, f64, u64),
    /// Something to be said: there's no such note, or nothing for a pad to play.
    Said(String),
}

/// Where something's to be written: the position, the row and the track; and the undo step it's part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub position: usize,
    pub row: usize,
    pub track: usize,
    pub with: u64,
    /// The cursor moves on after it: the first note of a chord, entered with the song stopped.
    pub moves_on: bool,
}

struct Written {
    by: (String, u8, u8),
    at: Instant,
    place: Place,
}

struct Chord {
    began: Instant,
    playing: bool,
    first: Place,
    used: Vec<usize>,
}

#[derive(Default)]
pub struct Midi {
    drawn: bool,
    asked: bool,
    sound: Option<Sound>,
    inputs: Option<Inputs>,
    hold: Option<Hold>,
    trouble: Option<String>,
    learner: Option<Learner>,
    pub choices: Choices,
    /// The window about it is open.
    pub open: bool,
    /// What the pads play until they're given something, in the order they were taught in Settings.
    learned_pads: Vec<u8>,
    /// Written notes whose keys are still down.
    held: Vec<Written>,
    chord: Option<Chord>,
    /// The pedals that are down, and the keys let go of while they are.
    pedals: Vec<(String, u8)>,
    waiting: Vec<(String, u8, u8)>,
    /// Where the knob of a control that goes in steps is.
    steps_at: BTreeMap<&'static str, f64>,
    /// Those turned in this frame, which the tab hasn't been told of yet.
    just_turned: Vec<&'static str>,
    turn: Option<(&'static str, Instant, u64)>,
    changing: Option<(u64, Instant)>,
    last_pad: Option<(u8, Instant)>,
    /// For tests: the engine, which nothing else runs.
    #[cfg(test)]
    pub engine: Option<crate::engine::player::Engine>,
    silent: bool,
    /// For a picture: the keyboard that isn't there, until it's been played.
    pretend: Option<crate::midi_in::MadeUp>,
}

fn another() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Midi {
    /// No speakers are asked for, and no keyboards of the system's: for a picture or a test.
    pub fn silent(&mut self) {
        if !self.silent {
            self.silent = true;
            self.inputs = Some(Inputs::made_up(&crate::midi_in::MadeUp::default()));
        }
    }

    pub fn made_up(&mut self, inputs: Inputs) {
        self.let_go();
        self.silent = true;
        self.inputs = Some(inputs);
    }

    pub fn play_for_picture(&mut self, keyboard: crate::midi_in::MadeUp) {
        self.pretend = Some(keyboard);
    }

    /// At the start of each frame: lets everything go if the tab wasn't drawn in the last.
    pub fn before_frame(&mut self) {
        if !std::mem::take(&mut self.drawn) {
            self.let_go();
        }
    }

    /// Gives up the speakers and the keyboards.
    pub fn let_go(&mut self) {
        (self.sound, self.hold, self.chord, self.changing) = (None, None, None, None);
        (self.asked, self.trouble) = (false, None);
        self.held.clear();
        self.pedals.clear();
        self.waiting.clear();
        if let Some(learner) = self.learner.as_mut().filter(|l| l.busy()) {
            learner.stop();
        }
        #[cfg(test)]
        {
            self.engine = None;
        }
    }

    #[cfg(test)]
    pub fn is_holding(&self) -> bool {
        self.hold.is_some()
    }

    /// The keyboards that can be played now.
    fn ready(&self) -> Vec<String> {
        let shown = self.inputs.as_ref().filter(|_| self.hold.is_some()).map(Inputs::shown).unwrap_or_default();
        shown.into_iter().filter(|s| s.status == Status::Open).map(|s| s.name).collect()
    }

    /// What the line at the foot of the tab says of it: which keyboard plays, or why one that's there can't, and then
    /// it's true.
    pub fn words(&self) -> Option<(String, bool)> {
        let shown = self.inputs.as_ref().filter(|_| self.hold.is_some()).map(Inputs::shown).unwrap_or_default();
        let wrong = shown.iter().filter(|s| s.on).find_map(|s| match &s.status {
            Status::Trouble(why) => Some(format!("{}: {why}", s.name)),
            _ => None,
        });
        if let Some(wrong) = wrong {
            return Some((wrong, true));
        }
        let ready = self.ready();
        let first = ready.first()?;
        Some(match self.trouble.as_ref().filter(|w| !w.is_empty()) {
            Some(why) => (format!("{first}: {why}"), true),
            None => (tf!("{} plays the instrument chosen", first), false),
        })
    }

    /// The plans for the keys and for the pads, as things are.
    fn plans(&self, song: &Song) -> [Plan; 2] {
        let up = song.raised();
        let keys = Plan {
            instrument: song.instrument.min(255) as u8,
            shift: i16::from(song.middle) + i16::from(up) - 60,
            range: (1 + up, song.highest + up),
            smooth: song.smooth,
            cuts: self.choices.offs && song.kind.has_note_off(),
            pads: None,
            volumes: song.volumes.clone(),
        };
        let mut pads = Box::new([(0, 0); PADS]);
        for (pad, plays) in pads.iter_mut().enumerate() {
            let (instrument, note) = self.pad(song, pad as u8);
            *plays = (instrument, note + up);
        }
        [keys.clone(), Plan { pads: Some(pads), ..keys }]
    }

    /// What a pad plays: what it's been given, or else the instruments in order, at the note each was recorded at.
    fn pad(&self, song: &Song, pad: u8) -> (u8, u8) {
        self.choices.pads.get(&(song.kind, pad)).copied().unwrap_or_else(|| {
            let place = if self.learned_pads.is_empty() { pad.checked_sub(FIRST_PAD).map(usize::from) } else { self.learned_pads.iter().position(|p| *p == pad) };
            let instrument = place.map(|p| p + 1).filter(|n| *n <= song.instruments).unwrap_or(0);
            (instrument as u8, song.kind.pad_note())
        })
    }

    /// The tab is in front: takes what it needs, tells the engine what's changed, and gives what's been played since
    /// the last frame.
    pub fn in_front(&mut self, song: &Song, dragging: bool, place: impl Fn(&Control) -> f64) -> Vec<Did> {
        self.drawn = true;
        if self.hold.is_none() {
            let (inputs, book) = match &self.inputs {
                Some(inputs) if self.silent => (inputs.clone(), self.learner.take().map(|l| l.book).unwrap_or_default()),
                _ => crate::midi_keys::own_inputs(),
            };
            let mut learner = Learner::new(book, &["tracker"]);
            learner.touch_routes();
            self.learner = Some(learner);
            if let Some(own) = Choices::own() {
                self.choices = own;
            }
            self.hold = Some(inputs.hold());
            self.inputs = Some(inputs);
        }
        let (Some(inputs), Some(learner)) = (self.inputs.clone(), &mut self.learner) else { return Vec::new() };
        let mut did = Vec::new();
        self.just_turned.clear();
        if let Err(why) = learner.settle(&inputs, dragging) {
            did.push(Did::Said(why));
        }
        self.learned_pads.clear();
        for pad in inputs.shown().iter().filter_map(|s| learner.book.keyboards.get(&s.name)).flat_map(|k| &k.pads) {
            if !self.learned_pads.contains(&pad.drum) {
                self.learned_pads.push(pad.drum);
            }
        }
        self.look_after_sound(&inputs, song);
        if let Some(keyboard) = self.pretend.take_if(|k| k.is_open("1")) {
            for message in [[0x90, 60, 100], [0x90, 64, 80], [0x90, 67, 110], [0x99, 37, 120]] {
                keyboard.send("1", &message);
            }
        }
        for (keyboard, message, at) in inputs.heard_when() {
            self.hear(&inputs, song, &keyboard, message, at, &place, &mut did);
        }
        did
    }

    fn look_after_sound(&mut self, inputs: &Inputs, song: &Song) {
        let plans = self.plans(song);
        // The speakers are only wanted for a keyboard that's there.
        if !self.asked && !self.ready().is_empty() {
            self.asked = true;
            self.trouble = None;
            match self.open(inputs, song, &plans) {
                Ok(sound) => self.sound = Some(sound),
                Err(why) => self.trouble = Some(why),
            }
        }
        let Some(sound) = &mut self.sound else { return };
        let lost = match &sound.way {
            Way::Speakers(speakers) => {
                speakers.remote.tidy();
                speakers.blocks.lost()
            }
            #[cfg(test)]
            Way::Test(_) => false,
        };
        if lost {
            self.sound = None;
            self.trouble = Some(tr("The sound device stopped.").to_string());
            return;
        }
        if sound.sounds != song.sounds {
            if self.changing.is_none_or(|(sounds, _)| sounds != song.sounds) {
                self.changing = Some((song.sounds, Instant::now()));
            }
            if self.changing.is_some_and(|(_, since)| since.elapsed() >= SETTLED) {
                self.changing = None;
                let [keys, pads] = plans.clone();
                match (song.parts)(keys, pads) {
                    Ok(parts) => {
                        sound.remote().set_parts(parts);
                        (sound.sounds, sound.told) = (song.sounds, plans);
                    }
                    Err(why) => self.trouble = Some(why),
                }
            }
            return;
        }
        for (part, plan) in [KEYS, PADS_PART].into_iter().zip(plans) {
            for change in plan.changes(&sound.told[usize::from(part)]) {
                // With no room, the rest go in the next frame.
                if !sound.remote().control(part, change) {
                    return;
                }
                sound.told[usize::from(part)].obey(change);
            }
        }
    }

    fn open(&mut self, inputs: &Inputs, song: &Song, plans: &[Plan; 2]) -> Result<Sound, String> {
        let [keys, pads] = plans.clone();
        let parts = (song.parts)(keys, pads)?;
        #[cfg(test)]
        let way = {
            let (engine, remote) = crate::engine::remote::engine(parts, 48_000);
            self.engine = Some(engine);
            Way::Test(remote)
        };
        #[cfg(not(test))]
        let way = if self.silent { return Err(String::new()) } else { Way::Speakers(Speakers::open(parts, None)?) };
        let lines = match &way {
            Way::Speakers(speakers) => speakers.remote.lines(),
            #[cfg(test)]
            Way::Test(remote) => remote.lines(),
        };
        Ok(Sound { _joined: inputs.play(lines, None, Lines::Play { keys: KEYS, drums: PADS_PART }), way, sounds: song.sounds, told: plans.clone() })
    }

    #[allow(clippy::too_many_arguments)]
    fn hear(&mut self, inputs: &Inputs, song: &Song, keyboard: &str, message: Message, at: Instant, place: &impl Fn(&Control) -> f64, did: &mut Vec<Did>) {
        let by = |channel, key| (keyboard.to_string(), channel, key);
        match message {
            Message::NoteOn { channel, key, velocity } => match inputs.routes(keyboard).way(channel, key) {
                Goes::Kept => {}
                Goes::Pad(pad) => {
                    self.last_pad = Some((pad.drum, Instant::now()));
                    match self.pad(song, pad.drum) {
                        (0, _) => did.push(Did::Said(tf!("Pad {} has no instrument yet: give it one in the MIDI keyboard window.", crate::sound_pitch::midi_name(pad.drum.into())))),
                        (instrument, note) => did.push(Did::Struck(Struck { by: by(channel, key), instrument, note, velocity: pad.velocity(velocity), at })),
                    }
                }
                Goes::Key => {
                    let note = i16::from(song.middle) + i16::from(key) - 60;
                    if (1..=i16::from(song.highest)).contains(&note) {
                        did.push(Did::Struck(Struck { by: by(channel, key), instrument: song.instrument as u8, note: note as u8, velocity, at }));
                    } else {
                        let (low, high) = (song.kind.note_name(1), song.kind.note_name(song.highest));
                        did.push(Did::Said(if note < 1 { tf!("That key is too low: the song's notes go from {} to {}.", low, high) } else { tf!("That key is too high: the song's notes go from {} to {}.", low, high) }));
                    }
                }
            },
            Message::NoteOff { channel, key, .. } => {
                if self.pedals.contains(&(keyboard.to_string(), channel)) {
                    self.waiting.push(by(channel, key));
                } else {
                    did.push(Did::LetGo { by: by(channel, key), at });
                }
            }
            Message::Controller { channel, number: SUSTAIN, value } => {
                let pedal = (keyboard.to_string(), channel);
                self.pedals.retain(|p| *p != pedal);
                if value >= 64 {
                    self.pedals.push(pedal);
                } else {
                    let (up, still) = std::mem::take(&mut self.waiting).into_iter().partition(|(k, c, _)| k == keyboard && *c == channel);
                    self.waiting = still;
                    did.extend(Vec::into_iter(up).map(|by| Did::LetGo { by, at }));
                }
            }
            _ => {}
        }
        let Some(learner) = &mut self.learner else { return };
        let (steps, turned) = (&self.steps_at, &self.just_turned);
        let place = |control: &Control| steps.get(control.id).copied().filter(|at| turned.contains(&control.id) || same_step(song, control, *at, place(control))).unwrap_or_else(|| place(control));
        let controls = controls(song.kind);
        for (control, change) in learner.hear(keyboard, message, controls, place) {
            let Change::To(to) = change else { continue };
            self.steps_at.insert(control.id, to);
            self.just_turned.push(control.id);
            let with = match self.turn {
                Some((id, last, with)) if id == control.id && last.elapsed() < TURN_OVER => with,
                _ => another(),
            };
            self.turn = Some((control.id, Instant::now(), with));
            did.push(Did::Turned(control, to, with));
        }
    }

    // ---------- Where it's written ----------

    /// Where a note that's been struck goes. With the song playing that's `heard`, its position and row as it was
    /// struck; or else the cursor's. The notes of a chord go across the tracks, if that's chosen. None if it's a
    /// note more than there are tracks.
    pub fn place(&mut self, struck: &Struck, heard: Option<(usize, usize)>, cursor: (usize, usize, usize), tracks: usize) -> Option<Place> {
        let playing = heard.is_some();
        let (position, row) = heard.unwrap_or((cursor.0, cursor.1));
        let across = |from: usize| (0..tracks).map(move |i| (from + i) % tracks);
        let chord = self.chord.as_mut().filter(|c| self.choices.chords && c.playing == playing && struck.at.saturating_duration_since(c.began) < CHORD);
        // A track whose key is still down keeps its note, if there's another to be had.
        let free = |track: &usize, held: &[Written]| !held.iter().any(|w| w.place.track == *track);
        let place = if let Some(chord) = chord {
            let unused = |track: &usize| !chord.used.contains(track);
            let track = across(chord.first.track).find(|t| unused(t) && (!playing || free(t, &self.held))).or_else(|| across(chord.first.track).find(unused))?;
            chord.used.push(track);
            Place { track, moves_on: false, ..chord.first }
        } else {
            let track = if playing && self.choices.chords { across(cursor.2).find(|t| free(t, &self.held)).unwrap_or(cursor.2) } else { cursor.2 };
            let place = Place { position, row, track, with: another(), moves_on: !playing };
            self.chord = Some(Chord { began: struck.at, playing, first: place, used: vec![track] });
            place
        };
        self.held.retain(|w| w.place.track != place.track && w.by != struck.by);
        self.held.push(Written { by: struck.by.clone(), at: struck.at, place });
        Some(place)
    }

    /// The row something done while `heard` was heard goes in: that one, or if it's past the middle of it, the next.
    pub fn row_for(&self, heard: &Heard, after: impl Fn(usize, usize) -> (usize, usize)) -> (usize, usize) {
        let on = if self.choices.nearest && heard.length > 0.0 { (heard.since / heard.length).round().clamp(0.0, 4.0) as usize } else { 0 };
        (0..on).fold((heard.position, heard.row), |(position, row), _| after(position, row))
    }

    /// Where the note off for a key that's been let go belongs, if its note was written: in the row it's let go in, or
    /// the nearest, but always after its own note. `after` gives the row after one.
    pub fn off_place(&mut self, by: &(String, u8, u8), let_go: Instant, heard: Option<Heard>, cursor: (usize, usize), after: impl Fn(usize, usize) -> (usize, usize)) -> Option<Place> {
        let at = self.held.iter().position(|w| w.by == *by)?;
        let Written { place: note, at: struck, .. } = self.held.remove(at);
        let own = (note.position, note.row);
        let (mut position, mut row) = heard.as_ref().map_or(cursor, |h| self.row_for(h, &after));
        if let Some(heard) = &heard {
            // A note struck late in a row may have gone in the one after, which this mustn't come before. A note held
            // for most of a pattern that goes round may end just there.
            let short = let_go.saturating_duration_since(struck).as_secs_f64() < heard.length * 1.5;
            if (position, row) == own || short && after(position, row) == own {
                (position, row) = after(own.0, own.1);
            }
        }
        (self.choices.offs && (position, row) != (note.position, note.row)).then_some(Place { position, row, ..note })
    }

    // ---------- Its window ----------

    /// The window about it. True if Settings is asked for.
    pub fn window(&mut self, ctx: &egui::Context, song: &Song, name_of: &dyn Fn(usize) -> String, place: impl Fn(&Control) -> f64) -> bool {
        let (mut open, mut settings) = (self.open, false);
        if !open {
            return false;
        }
        let before = self.choices.clone();
        crate::fit::Dialog::new(tr("MIDI keyboard")).open(&mut open).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).default_width(430.0).show(ctx, |ui| {
            ui.set_max_width(430.0);
            self.keyboards_shown(ui);
            ui.separator();
            ui.strong(tr("With Edit on, what you play is written"));
            ui.checkbox(&mut self.choices.volume, if song.kind == Kind::Amiga { tr("How hard you play, as the note's volume (where its step has no other effect)") } else { tr("How hard you play, as the note's volume") });
            ui.checkbox(&mut self.choices.chords, tr("A chord's notes side by side in the tracks"));
            ui.add_enabled_ui(song.kind.has_note_off(), |ui| {
                ui.checkbox(&mut self.choices.offs, tr("A note off when you let a key go")).on_disabled_hover_text(tr("An Amiga song has no note off. A sound without a loop ends by itself, and one with a loop goes on to the track's next note."));
            });
            ui.checkbox(&mut self.choices.nearest, tr("Notes go to the nearest row")).on_hover_text(tr("One struck just before a row goes in that row. Without this, notes go in the row that's being heard, however late in it they're struck"));
            let words = if self.choices.nearest { tr("With the song playing, notes go in the row nearest to when you play them. Otherwise they go in at the cursor.") } else { tr("With the song playing, notes go in the row you hear. Otherwise they go in at the cursor.") };
            ui.label(RichText::new(words).color(super::theme::text_dim()));
            ui.separator();
            ui.strong(tr("Pads"));
            self.pads_shown(ui, song, name_of);
            ui.separator();
            ui.strong(tr("Knobs"));
            if let Some(learner) = &mut self.learner {
                egui::Grid::new("tracker-knobs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    for control in controls(song.kind) {
                        ui.label(tr(control.name));
                        learner.assign_button(ui, control, place(control));
                        ui.end_row();
                    }
                });
                if let Some(asks) = learner.asks() {
                    ui.label(RichText::new(asks).color(super::theme::accent()));
                }
            }
            ui.separator();
            settings = ui.button(tr("MIDI keyboards in Settings\u{2026}")).clicked();
        });
        if self.choices != before
            && let Err(why) = self.choices.save()
        {
            self.trouble = Some(why);
        }
        self.open = open;
        settings
    }

    fn keyboards_shown(&self, ui: &mut Ui) {
        let Some(inputs) = &self.inputs else { return };
        let shown = inputs.shown();
        if let Some(why) = inputs.trouble() {
            ui.label(why);
        } else if shown.is_empty() {
            ui.label(tr("Plug a MIDI keyboard in and it plays the instrument chosen. There's nothing to switch on."));
        }
        for one in shown {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&one.name);
                let ready = one.on && one.status == Status::Open;
                ui.label(if !one.on { tr("Not ticked in Settings").to_string() } else if ready { tr("Ready to play").to_string() } else { one.status.words() });
            });
        }
        if let Some(why) = self.trouble.as_ref().filter(|w| !w.is_empty()) {
            ui.label(RichText::new(why).color(super::theme::accent()));
        }
    }

    fn pads_shown(&mut self, ui: &mut Ui, song: &Song, name_of: &dyn Fn(usize) -> String) {
        let pads: Vec<u8> = if self.learned_pads.is_empty() { (FIRST_PAD..FIRST_PAD + PADS_LISTED).collect() } else { self.learned_pads.clone() };
        let hit = self.last_pad.filter(|(_, at)| at.elapsed() < Duration::from_millis(400)).map(|(pad, _)| pad);
        egui::ScrollArea::vertical().id_salt("tracker-pads").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("tracker-pads").num_columns(4).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                for (i, &pad) in pads.iter().enumerate() {
                    let words = tf!("Pad {} ({})", i + 1, crate::sound_pitch::midi_name(pad.into()));
                    let label = ui.label(if hit == Some(pad) { RichText::new(words).strong().color(super::theme::accent()) } else { RichText::new(words) });
                    if hit == Some(pad) {
                        label.scroll_to_me(None);
                    }
                    let (mut instrument, mut note) = self.pad(song, pad);
                    let was = (instrument, note);
                    ui.add(egui::DragValue::new(&mut instrument).range(0..=song.instruments.min(255)).speed(0.1).custom_formatter(|n, _| if n < 1.0 { tr("None").to_string() } else { format!("{n:02}") })).on_hover_text(tr("The instrument it plays"));
                    ui.add(egui::DragValue::new(&mut note).range(1..=song.highest).speed(0.1).custom_formatter(|n, _| song.kind.note_name(n as u8)).custom_parser(|text| (1..=song.highest).find(|n| song.kind.note_name(*n).replace('-', "").eq_ignore_ascii_case(&text.trim().replace('-', ""))).map(f64::from))).on_hover_text(tr("The note it plays"));
                    let name = if instrument > 0 { name_of(instrument.into()) } else { String::new() };
                    ui.add(egui::Label::new(RichText::new(name).color(super::theme::text_dim())).truncate());
                    if (instrument, note) != was {
                        self.choices.pads.insert((song.kind, pad), (instrument, note));
                    }
                    ui.end_row();
                }
            });
        });
        ui.horizontal(|ui| {
            let given = self.choices.pads.keys().any(|(kind, _)| *kind == song.kind);
            if ui.add_enabled(given, egui::Button::new(tr("Pads play the instruments in order"))).clicked() {
                self.choices.pads.retain(|(kind, _), _| *kind != song.kind);
            }
        });
    }

    #[cfg(test)]
    pub fn learner(&mut self) -> Option<&mut Learner> {
        self.learner.as_mut()
    }
}

fn controls(kind: Kind) -> &'static [Control] {
    const ALL: [Control; 4] = [INSTRUMENT, OCTAVE, STEP, VOLUME];
    // A chip's instruments have their volume in a table of their own.
    if kind == Kind::Chip { &ALL[..3] } else { &ALL }
}

/// Whether a knob's place and a control's come to the same step of it: then the control is where the knob is.
fn same_step(song: &Song, control: &Control, a: f64, b: f64) -> bool {
    let steps = match control.id {
        "instrument" => song.instruments.saturating_sub(1) as f64,
        "volume" => 64.0,
        "step" => 16.0,
        _ => if song.kind == Kind::Amiga { 2.0 } else { 7.0 },
    };
    (a * steps).round() == (b * steps).round()
}
