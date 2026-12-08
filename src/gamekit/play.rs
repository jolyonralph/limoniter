//! Play in a tab: the reference simulator run at 50 ticks a second, keys read into its input, and a recording of
//! the inputs so a play can be replayed exactly.

use super::game::Game;
use super::play_sound::Audio;
use super::rules::{ABILITIES, Event};
use super::sim::{self, DOWN, JUMP, LEFT, Logged, RESTART, RIGHT, State, UP};
use serde::{Deserialize, Serialize};

pub const TICK: f64 = 1.0 / 50.0;

/// How many ticks the trace keeps (ticks where something happened).
pub const TRACE_KEPT: usize = 300;

/// What happened in one tick: the events and the rules that ran, what was played, and what changed.
#[derive(Clone, Debug)]
pub struct TickTrace {
    pub tick: u32,
    pub room: usize,
    pub input: u8,
    pub logged: Vec<Logged>,
    pub effects: Vec<sim::Effect>,
    /// Counters that changed: which, was, now.
    pub vars: Vec<(usize, i32, i32)>,
    /// Abilities that changed: which (an index into `ABILITIES`), was, now.
    pub abilities: Vec<(usize, i32, i32)>,
}

/// Something to keep an eye on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    Counter(usize),
    Ability(usize),
}

pub struct Play {
    pub state: State,
    /// Every tick's input since the start, while recording.
    pub recording: Vec<u8>,
    pub record: bool,
    pub paused: bool,
    /// A recording being replayed: its inputs and how far on.
    pub replay: Option<(Vec<u8>, usize)>,
    /// When the next tick is due, by the clock the window gives.
    due: Option<f64>,
    pub message: Option<(String, u32)>,
    pub border: Option<(u8, u32)>,
    /// The sounds played (named).
    pub heard: Vec<String>,
    /// What is heard: the sounds, the music, the volume.
    pub audio: Audio,
    /// The ticks where something happened, the last few hundred.
    pub trace: Vec<TickTrace>,
    pub watch: Vec<Watch>,
    /// Pause as soon as something watched changes.
    pub pause_on_watch: bool,
    /// What made it pause, in words, until it is carried on.
    pub stopped_by: Option<String>,
    /// A rule's line (0-based) the person clicked in the trace, to show in the rules.
    pub focus_line: Option<usize>,
    /// The side panel shows the rules, not the trace.
    pub show_rules: bool,
    /// The rules should scroll to `focus_line` when next drawn.
    pub scroll_to_focus: bool,
}

impl Play {
    pub fn new(g: &Game) -> Play {
        let mut state = State::new(g);
        state.log = true;
        Play { state, recording: Vec::new(), record: true, paused: false, replay: None, due: None, message: None, border: None, heard: Vec::new(), audio: Audio::new(), trace: Vec::new(), watch: Vec::new(), pause_on_watch: true, stopped_by: None, focus_line: None, show_rules: false, scroll_to_focus: false }
    }

    /// Plays from the game's folder: where the release's sound and music files are, and the music starts.
    pub fn start_audio(&mut self, g: &Game, folder: Option<std::path::PathBuf>) {
        self.audio.set_folder(folder);
        self.audio.play_music(g);
    }

    /// The counter or ability's value now.
    pub fn watched_value(&self, w: Watch) -> i32 {
        match w {
            Watch::Counter(i) => self.state.vars.get(i).copied().unwrap_or(0),
            Watch::Ability(i) => ABILITIES.get(i).map_or(0, |a| self.state.ability(*a)),
        }
    }

    /// Carries on after a pause.
    pub fn carry_on(&mut self) {
        self.paused = false;
        self.stopped_by = None;
    }

    /// One tick while paused (the key being held counts).
    pub fn step_once(&mut self, g: &Game, input: u8) {
        self.paused = true;
        self.stopped_by = None;
        self.tick(g, input);
        self.paused = true;
        self.due = None;
    }

    /// One tick with this input (a replay uses its own).
    pub fn tick(&mut self, g: &Game, input: u8) {
        let input = match &mut self.replay {
            Some((inputs, at)) => {
                let Some(i) = inputs.get(*at).copied() else {
                    self.paused = true;
                    return;
                };
                *at += 1;
                i
            }
            None => input,
        };
        if self.record && self.replay.is_none() {
            self.recording.push(input);
        }
        let vars_before = self.state.vars.clone();
        let abilities_before: Vec<i32> = ABILITIES.iter().map(|a| self.state.ability(*a)).collect();
        self.state.logged.clear();
        sim::step(g, &mut self.state, input);
        let effects = std::mem::take(&mut self.state.effects);
        for e in &effects {
            match e {
                sim::Effect::Message(m) => self.message = Some((m.clone(), 150)),
                sim::Effect::Border(c) => self.border = Some((*c, 10)),
                sim::Effect::Sound(n) => {
                    self.heard.push(n.clone());
                    if self.heard.len() > 8 {
                        self.heard.remove(0);
                    }
                    self.audio.sound(g, n);
                }
                sim::Effect::Music(n) => {
                    self.heard.push(n.clone());
                    if self.heard.len() > 8 {
                        self.heard.remove(0);
                    }
                    self.audio.play_music(g);
                }
            }
        }
        // The built-in events have a sound of their own (a land only when the release gave one), unless a rule played it.
        let built_in: Vec<&str> = self
            .state
            .logged
            .iter()
            .filter_map(|l| match l {
                Logged::Event(Event::Jumped) => Some("jump"),
                Logged::Event(Event::Died) => Some("die"),
                Logged::Event(Event::Landed) => Some("land"),
                _ => None,
            })
            .collect();
        for name in built_in {
            let by_rule = effects.iter().any(|e| matches!(e, sim::Effect::Sound(n) if n == name));
            if !by_rule && (name != "land" || self.audio.has_file(g, name)) {
                self.audio.sound(g, name);
            }
        }
        self.note_tick(input, &vars_before, &abilities_before, effects.clone());
        self.state.effects = effects;
        if let Some((_, n)) = &mut self.message {
            *n = n.saturating_sub(1);
        }
        if self.message.as_ref().is_some_and(|(_, n)| *n == 0) {
            self.message = None;
        }
        if let Some((_, n)) = &mut self.border {
            *n = n.saturating_sub(1);
        }
        if self.border.as_ref().is_some_and(|(_, n)| *n == 0) {
            self.border = None;
        }
    }

    /// Keeps what happened in the tick just run, and pauses if something watched changed.
    fn note_tick(&mut self, input: u8, vars_before: &[i32], abilities_before: &[i32], effects: Vec<sim::Effect>) {
        let vars: Vec<(usize, i32, i32)> = self.state.vars.iter().enumerate().filter(|(i, v)| vars_before.get(*i).is_some_and(|b| b != *v)).map(|(i, v)| (i, vars_before[i], *v)).collect();
        let abilities: Vec<(usize, i32, i32)> = ABILITIES.iter().enumerate().filter(|(i, a)| abilities_before.get(*i).copied() != Some(self.state.ability(**a))).map(|(i, a)| (i, abilities_before.get(i).copied().unwrap_or(0), self.state.ability(*a))).collect();
        let logged = std::mem::take(&mut self.state.logged);
        if self.pause_on_watch && !self.paused {
            let hit = self.watch.iter().any(|w| match w {
                Watch::Counter(i) => vars.iter().any(|(v, _, _)| v == i),
                Watch::Ability(i) => abilities.iter().any(|(a, _, _)| a == i),
            });
            if hit {
                self.paused = true;
                self.stopped_by = Some(crate::i18n::tr("A watched value changed").to_string());
            }
        }
        if logged.is_empty() && vars.is_empty() && abilities.is_empty() && effects.is_empty() {
            return;
        }
        self.trace.push(TickTrace { tick: self.state.tick, room: self.state.room, input, logged, effects, vars, abilities });
        if self.trace.len() > TRACE_KEPT {
            self.trace.remove(0);
        }
    }

    /// Runs the ticks due by `now` (seconds on the window's clock), at most a few if it fell behind.
    pub fn advance(&mut self, g: &Game, now: f64, input: u8) -> u32 {
        if self.paused {
            self.due = None;
            return 0;
        }
        let mut due = self.due.unwrap_or(now);
        if now - due > 0.1 {
            due = now;
        }
        let mut ran = 0;
        while due <= now && ran < 5 && !self.paused {
            due += TICK;
            // A key pressed counts once, not for every tick run to catch up.
            let step = if ran == 0 { input } else { input & !JUMP };
            self.tick(g, step);
            ran += 1;
        }
        self.due = Some(due);
        ran
    }

    pub fn restart_room(&mut self, g: &Game) {
        self.tick(g, RESTART);
    }

    /// Starts the game again, recording afresh.
    pub fn restart(&mut self, g: &Game) {
        self.fresh(g);
    }

    pub fn start_replay(&mut self, g: &Game, inputs: Vec<u8>) {
        self.fresh(g);
        self.replay = Some((inputs, 0));
    }

    /// The game from its start again; what was chosen to watch, hear and see stays.
    fn fresh(&mut self, g: &Game) {
        let mut next = Play::new(g);
        std::mem::swap(&mut next.audio, &mut self.audio);
        next.watch = std::mem::take(&mut self.watch);
        next.pause_on_watch = self.pause_on_watch;
        next.show_rules = self.show_rules;
        next.audio.play_music(g);
        *self = next;
    }

    pub fn recording_file(&self, g: &Game) -> Recording {
        Recording::new(&g.name, &self.recording)
    }
}

/// The keys: cursors or QAOP (up, down, left, right) and Space or Z to jump.
pub fn read_keys(ui: &eframe::egui::Ui) -> u8 {
    ui.input(keys_of)
}

/// The keys held in an input state.
pub fn keys_of(i: &eframe::egui::InputState) -> u8 {
    use eframe::egui::Key;
    let mut v = 0;
    if i.key_down(Key::ArrowLeft) || i.key_down(Key::O) {
        v |= LEFT;
    }
    if i.key_down(Key::ArrowRight) || i.key_down(Key::P) {
        v |= RIGHT;
    }
    if i.key_down(Key::ArrowUp) || i.key_down(Key::Q) {
        v |= UP;
    }
    if i.key_down(Key::ArrowDown) || i.key_down(Key::A) {
        v |= DOWN;
    }
    if i.key_down(Key::Space) || i.key_down(Key::Z) {
        v |= JUMP;
    }
    v
}

/// A play's inputs, kept as runs: `[input, how many ticks]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub format: String,
    pub game: String,
    pub runs: Vec<(u8, u32)>,
}

pub const RECORDING_FORMAT: &str = "limoniter-game-recording";

impl Recording {
    pub fn new(game: &str, inputs: &[u8]) -> Recording {
        let mut runs: Vec<(u8, u32)> = Vec::new();
        for i in inputs {
            match runs.last_mut() {
                Some((v, n)) if v == i => *n += 1,
                _ => runs.push((*i, 1)),
            }
        }
        Recording { format: RECORDING_FORMAT.into(), game: game.into(), runs }
    }

    pub fn inputs(&self) -> Vec<u8> {
        self.runs.iter().flat_map(|(v, n)| std::iter::repeat_n(*v, *n as usize)).collect()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default() + "\n"
    }

    pub fn from_text(text: &str) -> Result<Recording, String> {
        let r: Recording = serde_json::from_str(text).map_err(|e| crate::i18n::tf!("This isn't a recording: {e}"))?;
        if r.format != RECORDING_FORMAT {
            return Err(crate::i18n::tr("This isn't a game recording.").to_string());
        }
        Ok(r)
    }
}
