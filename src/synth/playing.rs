//! The tab's end of the sound engine and the MIDI keyboards: had while the tab is the one in front and let go when
//! it isn't, as Settings' own page wants them too and many systems let only one have a keyboard.

use super::{Held, Mix, SynthTab};
use crate::engine::drums::Drums;
use crate::engine::instrument::{Control as Order, Part};
use crate::engine::remote::Remote;
use crate::engine::speakers::Speakers;
use crate::fm::patch::{self, COUNT, Patch};
use crate::fm::{Fm, Quality};
use crate::i18n::tr;
use crate::midi_in::{DRUM_CHANNEL, Hold, Inputs, Message, Plan, Playing as Joined};
use crate::midi_learn::{Book, Change, Control, Kind, Learner};
use std::time::{Duration, Instant};

/// The engine's parts.
pub const KEYS: u8 = 0;
pub const DRUMS: u8 = 1;
/// What knobs are learned under: the synthesizer's, and what's shared with Settings' page whatever the keys play.
const SETS: [&str; 2] = ["synth", "try-it"];
const SHARED: &[&str] = &["level", "pan", "mute", "drum-level", "drum-pan"];
/// How long a drum's name is shown.
const DRUM_SHOWN: Duration = Duration::from_millis(700);
/// The note that's played as a sound is chosen, and for how long.
const TRIAL: (u8, u8) = (60, 96);
const TRIAL_LASTS: Duration = Duration::from_millis(450);

pub fn no_learner() -> Learner {
    Learner::new(Book::default(), &SETS)
}

/// The engine, through the speakers or in a test.
enum Way {
    Speakers(Speakers),
    #[cfg(test)]
    Test(Remote),
}

struct Sound {
    // Before the speakers, so the keyboards leave the engine while it's there to let go of their notes.
    _joined: Option<Joined>,
    way: Way,
    /// The sound as the engine has been told it, and how loud.
    sent: Patch,
    mix: Option<Mix>,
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

#[derive(Default)]
pub struct Playing {
    /// The tab was drawn in the last frame.
    drawn: bool,
    /// It has asked for the speakers since it came to the front, so it doesn't ask again in every frame.
    asked: bool,
    sound: Option<Sound>,
    inputs: Option<Inputs>,
    hold: Option<Hold>,
    /// Why there's no sound.
    pub trouble: Option<String>,
    /// The next changes are another sound's, and the notes sounding are to be left as they are.
    afresh: bool,
    /// A sound's been chosen, and is to be heard if nothing is being played.
    pub wants_trial: bool,
    trial: Option<Instant>,
    /// When a knob of a keyboard last moved.
    pub turned: Option<Instant>,
    /// The drum last hit.
    pub drum: Option<(u8, Instant)>,
    /// For a picture: no speakers are asked for, and this is what's sounding.
    pub pretend: Option<Vec<f32>>,
    /// The keyboard that isn't there, for a picture.
    pub made_up: Option<crate::midi_in::MadeUp>,
    pub recorder: super::recorder::Recorder,
}

impl Playing {
    pub fn afresh(&mut self) {
        self.afresh = true;
    }

    /// The notes sounding.
    pub fn voices(&self) -> usize {
        match self.sound.as_ref().map(|s| &s.way) {
            Some(Way::Speakers(speakers)) => speakers.remote.voices(),
            #[cfg(test)]
            Some(Way::Test(remote)) => remote.voices(),
            None => 0,
        }
    }

    pub fn inputs(&self) -> Option<&Inputs> {
        self.inputs.as_ref()
    }

    #[cfg(test)]
    pub fn has_sound(&self) -> bool {
        self.sound.is_some() || self.pretend.is_some()
    }

    /// The newest samples, to draw; false if there's nothing to be heard.
    pub fn lately(&mut self, out: &mut [f32]) -> bool {
        if let Some(pretend) = &self.pretend {
            let n = out.len().min(pretend.len());
            out[..n].copy_from_slice(&pretend[..n]);
        } else if let Some(sound) = &mut self.sound {
            sound.remote().lately(out);
        } else {
            return false;
        }
        out.iter().any(|s| s.abs() > 1e-5)
    }

    #[cfg(test)]
    pub fn test(&mut self, inputs: &Inputs) -> crate::engine::player::Engine {
        let (mut engine, remote) = crate::engine::remote::engine(parts(&Patch::default()), 48_000);
        engine.keep(self.recorder.tape(48_000));
        let joined = inputs.play(remote.lines(), None, Plan::Play { keys: KEYS, drums: DRUMS });
        self.inputs = Some(inputs.clone());
        self.sound = Some(Sound { _joined: Some(joined), way: Way::Test(remote), sent: Patch::default(), mix: None });
        (self.asked, self.drawn) = (true, true);
        engine
    }

    #[cfg(test)]
    pub fn is_holding(&self) -> bool {
        self.hold.is_some()
    }
}

fn parts(patch: &Patch) -> Vec<Part> {
    vec![Part::new(Fm::new([patch.clone()].into(), Quality::Live)), Part::new(Drums::new())]
}

impl SynthTab {
    /// At the start of each frame: lets everything go if the tab wasn't drawn in the last.
    pub fn before_frame(&mut self) {
        if !std::mem::take(&mut self.playing.drawn) {
            self.let_go();
        }
    }

    /// Gives up the speakers and the keyboards.
    pub fn let_go(&mut self) {
        let playing = &mut self.playing;
        playing.recorder.interrupted();
        if playing.hold.is_some() {
            self.library.look_again();
        }
        (playing.sound, playing.hold, playing.trial) = (None, None, None);
        playing.asked = false;
        playing.trouble = None;
        playing.wants_trial = false;
        if self.learner.busy() {
            self.learner.stop();
        }
        self.held.clear();
    }

    /// Asks for the speakers again.
    pub fn try_again(&mut self) {
        self.playing.asked = false;
    }

    /// The tab is in front: takes what it needs, and what's arrived since the last frame.
    pub fn in_front(&mut self, now_dragging: bool) {
        self.playing.drawn = true;
        if self.playing.hold.is_none() {
            // Settings may have taught it something since.
            let inputs = match &self.playing.inputs {
                Some(inputs) if cfg!(test) || self.playing.made_up.is_some() => inputs.clone(),
                _ => {
                    let (inputs, book) = crate::midi_keys::own_inputs();
                    self.learner = Learner::new(book, &SETS);
                    inputs
                }
            };
            self.learner.use_sets(&SETS, SHARED);
            self.learner.touch_routes();
            self.playing.hold = Some(inputs.hold());
            self.playing.inputs = Some(inputs);
        }
        let Some(inputs) = self.playing.inputs.clone() else { return };
        if !std::mem::replace(&mut self.playing.asked, true) && self.playing.pretend.is_none() {
            self.playing.trouble = None;
            let recorder = &mut self.playing.recorder;
            match Speakers::open_with(parts(&self.now.patch), None, |engine, rate| engine.keep(recorder.tape(rate))) {
                Ok(speakers) => {
                    let joined = inputs.play(speakers.remote.lines(), None, Plan::Play { keys: KEYS, drums: DRUMS });
                    self.playing.sound = Some(Sound { _joined: Some(joined), way: Way::Speakers(speakers), sent: self.now.patch.clone(), mix: None });
                    self.playing.afresh = false;
                }
                Err(why) => self.playing.trouble = Some(why),
            }
        }
        for (keyboard, message) in inputs.heard() {
            self.hear(&keyboard, message);
        }
        if let Err(why) = self.learner.settle(&inputs, now_dragging) {
            self.said = Some((why, true));
        }
        if let Some(Sound { way: Way::Speakers(speakers), .. }) = &self.playing.sound {
            speakers.remote.tidy();
            if speakers.blocks.lost() {
                self.playing.recorder.interrupted();
                self.playing.sound = None;
                self.held.clear();
                self.playing.trouble = Some(tr("The sound device stopped.").to_string());
            }
        }
    }

    /// Sends the engine whatever has changed, and looks after the note that's played as a sound is chosen.
    pub fn send(&mut self) {
        self.send_changes();
        self.look_after_recording();
        // While it's being recorded, nothing's played but what the person plays.
        if std::mem::take(&mut self.playing.wants_trial) && !self.playing.recorder.is_on() && self.held.is_empty() && self.playing.voices() == 0 {
            self.press(Held::Trial, TRIAL.0, TRIAL.1);
            self.playing.trial = Some(Instant::now());
        }
        if self.playing.trial.is_some_and(|at| at.elapsed() >= TRIAL_LASTS) {
            self.release(Held::Trial, TRIAL.0);
            self.playing.trial = None;
        }
    }

    fn send_changes(&mut self) {
        let (want, mix) = (&self.now.patch, &self.mix);
        let afresh = &mut self.playing.afresh;
        let Some(sound) = &mut self.playing.sound else {
            *afresh = false;
            return;
        };
        if sound.mix.as_ref() != Some(mix) {
            let remote = sound.remote();
            let sent = remote.level(KEYS, mix.level) && remote.pan(KEYS, mix.pan) && remote.mute(KEYS, mix.mute) && remote.level(DRUMS, mix.drum_level) && remote.pan(DRUMS, mix.drum_pan);
            if sent {
                sound.mix = Some(mix.clone());
            }
        }
        if *afresh {
            if !sound.remote().control(KEYS, patch::afresh()) {
                return;
            }
            *afresh = false;
        }
        for place in 0..COUNT {
            let value = want.get(place);
            if sound.sent.get(place) != value {
                // With no room, the rest go in the next frame.
                if !sound.remote().control(KEYS, patch::change(place, value)) {
                    return;
                }
                sound.sent.set(place, value);
            }
        }
    }

    /// Takes what's been recorded since the last frame, and has it looked at once it's done.
    fn look_after_recording(&mut self) {
        if self.playing.recorder.look_after() {
            self.acts.push(super::Act::Recorded);
        }
    }

    /// The keys' level against the drums', to mix the two as they were heard.
    pub fn drums_to_keys(&self) -> f32 {
        let Mix { level, mute, drum_level, .. } = self.mix;
        if mute || level < 0.01 { drum_level } else { (drum_level / level).min(8.0) }
    }

    /// For a picture or a test: no speakers are asked for, and no real keyboards.
    pub fn silent_for_picture(&mut self) {
        let keyboard = crate::midi_in::MadeUp::default();
        keyboard.plug("1", "SMK-25 II");
        self.playing.inputs = Some(Inputs::made_up(&keyboard));
        self.playing.made_up = Some(keyboard);
        self.playing.pretend = Some(Vec::new());
        // What a picture's told to show is there before its first frame, and isn't to be let go of.
        self.playing.drawn = true;
    }

    /// A chord held on the keyboard that isn't there, with two knobs learned, or a third being learned.
    pub fn play_for_picture(&mut self, learning: bool) {
        let controls = super::settings::controls();
        let learn = |tab: &mut SynthTab, which: usize, knob: u8| {
            if let Some(control) = controls.iter().find(|c| super::settings::place_of(c.id) == Some(which)) {
                tab.learner.learn(*control);
                (62..66).for_each(|value| tab.hear("SMK-25 II", Message::Controller { channel: 0, number: knob, value }));
            }
        };
        learn(self, patch::BRIGHTNESS, 30);
        learn(self, patch::CUTOFF, 31);
        (66..90).for_each(|value| self.hear("SMK-25 II", Message::Controller { channel: 0, number: 30, value }));
        for (key, velocity) in [(60, 96), (64, 90), (67, 100)] {
            self.hear("SMK-25 II", Message::NoteOn { channel: 0, key, velocity });
        }
        self.playing.pretend = Some(super::surprise::play(&self.now.patch, 60).0.split_off(16_000));
        if learning && let Some(control) = controls.iter().find(|c| super::settings::place_of(c.id) == Some(patch::SPACE)) {
            self.learner.learn(*control);
        }
    }

    /// A riff or a held note played through an engine with no speakers, and recorded: while it's still going on if it's
    /// "waiting", "recording" or "ending" that's to be seen, and to its end if not.
    pub fn record_for_picture(&mut self, what: &str) {
        let (mut engine, mut remote) = crate::engine::remote::engine(parts(&self.now.patch), 48_000);
        engine.keep(self.playing.recorder.tape(48_000));
        let recorder = &mut self.playing.recorder;
        recorder.press();
        if what.contains("waiting") {
            return;
        }
        let going_on = ["recording", "ending"].iter().any(|w| what.contains(w));
        let keys: &[u8] = if what.contains("note") { &[57] } else { &[60, 64, 67, 72, 67, 64, 60] };
        let mut run = |seconds: f64, recorder: &mut super::recorder::Recorder| {
            for _ in 0..(seconds * 100.0) as usize {
                engine.render(&mut [0.0; 480], &mut [0.0; 480]);
            }
            recorder.look_after();
        };
        for key in keys {
            remote.note_on(KEYS, *key, 100);
            run(if keys.len() == 1 { 3.0 } else { 0.3 }, recorder);
            if !going_on {
                remote.note_off(KEYS, *key);
            }
        }
        if !what.contains("recording") {
            recorder.press();
        }
        for _ in 0..if going_on { 0 } else { 20 } {
            run(1.0, recorder);
        }
    }

    pub fn arrangements_for_picture(&mut self) {
        self.ui.show_arrangements = true;
    }

    /// The question of what's to become of changes, for a picture.
    pub fn ask_for_picture(&mut self) {
        self.now.name = "Evening bells".to_string();
        self.mark_saved(std::path::Path::new("/Sounds/Evening bells.limfm"));
        self.set(patch::BRIGHTNESS, 0.7);
        self.choose_ours(3);
    }

    /// A key of the screen's or the computer's goes down.
    pub fn press(&mut self, by: Held, key: u8, velocity: u8) {
        if self.held.insert((by, key)) {
            // It's to have every change made before it.
            self.send_changes();
            if let Some(sound) = &mut self.playing.sound {
                sound.remote().note_on(KEYS, key, velocity);
            }
        }
    }

    pub fn release(&mut self, by: Held, key: u8) {
        if self.held.remove(&(by, key))
            && let Some(sound) = &mut self.playing.sound
        {
            sound.remote().note_off(KEYS, key);
        }
    }

    pub fn release_all(&mut self, by: Held) {
        for key in self.held_by(by) {
            self.release(by, key);
        }
    }

    /// Silences it at once: the notes held and dying away, the drums, the echoes and the reverb. Bends, wheels and
    /// pedals are put back too, as one that's stuck is often why this is wanted.
    pub fn stop_all(&mut self) {
        self.held.clear();
        (self.playing.trial, self.playing.wants_trial) = (None, false);
        if let Some(sound) = &mut self.playing.sound {
            sound.remote().control(KEYS, Order::Controller(121, 0));
            sound.remote().control(KEYS, Order::Pressure(0));
            sound.remote().panic();
        }
    }

    pub fn held_by(&self, by: Held) -> Vec<u8> {
        self.held.iter().filter(|(b, _)| *b == by).map(|(_, key)| *key).collect()
    }

    pub fn is_held(&self, key: u8) -> bool {
        self.held.iter().any(|(by, k)| *k == key && *by != Held::Trial)
    }

    /// Whether anything of it can be heard now.
    pub fn is_sounding(&self) -> bool {
        self.playing.voices() > 0
    }

    /// Something from a keyboard. Its notes have gone to the engine already: here they're shown, and its knobs move
    /// what they've been given.
    pub fn hear(&mut self, keyboard: &str, message: Message) {
        match message {
            Message::NoteOn { channel, key, .. } => match self.learner.book.keyboards.get(keyboard).and_then(|k| k.pad(channel, key)).map(|p| p.drum).or((channel == DRUM_CHANNEL).then_some(key)) {
                Some(drum) => self.playing.drum = Some((drum, Instant::now())),
                None => drop(self.held.insert((Held::Midi, key))),
            },
            Message::Controller { .. } => self.playing.turned = Some(Instant::now()),
            Message::NoteOff { key, .. } => drop(self.held.remove(&(Held::Midi, key))),
            _ => {}
        }
        let controls = super::settings::controls();
        let (patch, mix, steps) = (&self.now.patch, &self.mix, &self.steps_at);
        let place = |control: &Control| where_is(patch, mix, steps, control);
        for (control, change) in self.learner.hear(keyboard, message, controls, place) {
            let before = where_is(&self.now.patch, &self.mix, &self.steps_at, &control);
            let to = match change {
                Change::To(to) => to,
                Change::Set(on) => f64::from(u8::from(on)),
                Change::Pressed => if before >= 0.5 { 0.0 } else { 1.0 },
            };
            self.move_to(&control, to);
        }
    }

    /// Puts a control somewhere, from 0 to 1.
    pub fn move_to(&mut self, control: &Control, to: f64) {
        if let Some(place) = super::settings::place_of(control.id) {
            self.now.patch.set(place, super::settings::value_at(place, to));
            if patch::SETTINGS[place].kind == patch::Kind::Step {
                self.steps_at.insert(place, to);
            }
            self.knob_moved = Some(Instant::now());
            return;
        }
        let value = control.value(to) as f32;
        match control.id {
            "level" => self.mix.level = value,
            "pan" => self.mix.pan = value,
            "mute" => self.mix.mute = value >= 0.5,
            "drum-level" => self.mix.drum_level = value,
            "drum-pan" => self.mix.drum_pan = value,
            _ => {}
        }
    }

    /// Where a control is now, from 0 to 1.
    pub fn place(&self, control: &Control) -> f64 {
        where_is(&self.now.patch, &self.mix, &self.steps_at, control)
    }

    /// The name of the drum a pad has just played.
    pub fn drum_shown(&self) -> Option<&'static str> {
        self.playing.drum.filter(|(_, at)| at.elapsed() < DRUM_SHOWN).map(|(drum, _)| crate::engine::drums::name(drum))
    }
}

fn where_is(patch: &Patch, mix: &Mix, steps: &std::collections::BTreeMap<usize, f64>, control: &Control) -> f64 {
    let Some(place) = super::settings::place_of(control.id) else {
        return control.place(f64::from(match control.id {
            "level" => mix.level,
            "pan" => mix.pan,
            "mute" => f32::from(u8::from(mix.mute)),
            "drum-level" => mix.drum_level,
            _ => mix.drum_pan,
        }));
    };
    let value = patch.get(place);
    if control.kind == Kind::Switch {
        return f64::from(value);
    }
    // A knob passing over a setting that goes in steps is where it is, not where the step is.
    steps.get(&place).copied().filter(|at| super::settings::value_at(place, *at) == value).unwrap_or_else(|| super::settings::at(place, value))
}
