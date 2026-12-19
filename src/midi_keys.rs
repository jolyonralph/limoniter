//! Settings, Sound, MIDI keyboards: which inputs are used, what arrives from them, and *Try it*, which plays them
//! with the FM synthesizer's sounds, a SoundFont's or a plain tone on the keys and drums on the pads. It has a few
//! controls for knobs to be learned on. The inputs and the speakers are let go when its page is left.

use crate::engine::drums;
use crate::engine::instrument::{Control as Say, SINE_ATTACK, SINE_RELEASE};
use crate::engine::speakers::Speakers;
use crate::fm::patch;
use crate::i18n::{tf, tr};
use crate::midi_in::{Hold, Inputs, MadeUp, Message, Plan, Playing, Status};
use crate::midi_learn::{Book, Change, Control, How, Kind, Learner};
use crate::theme;
use eframe::egui::{self, Button, Context, Key, Label, Response, RichText, Sense, Ui, vec2};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

mod sound;

use sound::{Choice, Keys};

/// The engine's parts.
const KEYS: u8 = 0;
const DRUMS: u8 = 1;
/// How many of the last things to arrive are shown.
const LINES: usize = 5;
/// How long a light stays on.
const LIT: Duration = Duration::from_millis(150);
/// What the learned knobs are kept under: these, and the FM synthesizer's own.
const SET: &str = "try-it";
const SYNTH_SET: &str = "synth";

const LEVEL: usize = 0;
const PAN: usize = 1;
const ATTACK: usize = 2;
const RELEASE: usize = 3;
const MUTE: usize = 4;
const DRUM_LEVEL: usize = 5;
const DRUM_PAN: usize = 6;
// The FM synthesizer's simple controls, which take the place of the attack and the release. Those are kept by the same
// names, so a knob given to one works the other until it's given its own.
const BRIGHTNESS: usize = 7;
const BITE: usize = 8;
const FM_ATTACK: usize = 9;
const FM_RELEASE: usize = 10;
const WIDTH: usize = 11;
const SPACE: usize = 12;

/// The controls shown, as the keys play the FM synthesizer or anything else, and the ones that are always there.
const USUAL: &[usize] = &[LEVEL, PAN, ATTACK, RELEASE, MUTE, DRUM_LEVEL, DRUM_PAN];
const SYNTH: &[usize] = &[LEVEL, PAN, BRIGHTNESS, BITE, FM_ATTACK, FM_RELEASE, WIDTH, SPACE, MUTE, DRUM_LEVEL, DRUM_PAN];
const SHARED: &[&str] = &["level", "pan", "mute", "drum-level", "drum-pan"];

const CONTROLS: [Control; 13] = [
    Control::fader("level", "Level", 0.0, 1.5),
    Control::fader("pan", "Pan", -1.0, 1.0),
    Control::ratio("attack", "Attack", 0.001, 2.0),
    Control::ratio("release", "Release", 0.01, 4.0),
    Control::switch("mute", "Mute the keys"),
    Control::fader("drum-level", "Drums' level", 0.0, 1.5),
    Control::fader("drum-pan", "Drums' pan", -1.0, 1.0),
    Control::fader("brightness", "Brightness", 0.0, 1.0),
    Control::fader("bite", "Bite", 0.0, 1.0),
    Control::fader("attack", "Attack", 0.0, 1.0),
    Control::fader("release", "Release", 0.0, 1.0),
    Control::fader("width", "Width", 0.0, 1.0),
    Control::fader("space", "Space", 0.0, 1.0),
];

fn control_names() -> [&'static str; 13] {
    [
        tr("Level"),
        tr("Pan"),
        tr("Attack"),
        tr("Release"),
        tr("Mute the keys"),
        tr("Drums' level"),
        tr("Drums' pan"),
        tr("Brightness"),
        tr("Bite"),
        tr("Attack"),
        tr("Release"),
        tr("Width"),
        tr("Space"),
    ]
}

/// The FM synthesizer's setting that one of its controls moves, and what it does.
fn synth_setting(which: usize) -> Option<(usize, &'static str)> {
    Some(match which {
        BRIGHTNESS => (patch::BRIGHTNESS, tr("From dull to bright")),
        BITE => (patch::BITE, tr("How much brighter a note is as it's struck")),
        FM_ATTACK => (patch::SIMPLE_ATTACK, tr("How slowly a note comes in")),
        FM_RELEASE => (patch::SIMPLE_RELEASE, tr("How long a note goes on after the key is let go")),
        WIDTH => (patch::WIDTH, tr("From all in the middle to spread from side to side")),
        SPACE => (patch::SPACE, tr("From close by to a big hall")),
        _ => return None,
    })
}

struct Sound {
    // Before the speakers, so the keyboards leave the engine while it's there to let go of their notes.
    _playing: Playing,
    speakers: Speakers,
}

pub struct Panel {
    /// Made when the page is first shown, so that nobody who doesn't look here has MIDI started for them.
    inputs: Option<Inputs>,
    learner: Learner,
    hold: Option<Hold>,
    sound: Option<Sound>,
    /// A key or pad has been pressed while *Try it* was off, so nothing was heard.
    unheard: bool,
    /// What the keys play.
    keys: Choice,
    trouble: Option<String>,
    values: [f64; 13],
    /// What has arrived, the newest last, and when each keyboard last sent something.
    lines: VecDeque<String>,
    lit: BTreeMap<String, Instant>,
    drawn: bool,
    /// The row of the pad just hit is to be brought into sight.
    look_at_pad: bool,
    /// For a picture, the controls are.
    look_at_controls: bool,
    /// For a picture, the keyboards that aren't there.
    pretend: Option<MadeUp>,
}

impl Default for Panel {
    fn default() -> Panel {
        let values = [1.0, 0.0, 0.005, 0.06, 0.0, 1.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5];
        Panel { inputs: None, learner: Learner::new(Book::default(), &[SET]), hold: None, sound: None, unheard: false, keys: Choice::default(), trouble: None, values, lines: VecDeque::new(), lit: BTreeMap::new(), drawn: false, look_at_pad: false, look_at_controls: false, pretend: None }
    }
}

impl Panel {
    /// Whether it has the speakers.
    pub fn sounding(&self) -> bool {
        self.sound.is_some()
    }

    /// Stops the sound, and goes on showing what arrives.
    pub fn stop(&mut self) {
        self.sound = None;
    }

    /// At the start of each frame: lets everything go if its page wasn't drawn in the last, and has Escape end
    /// learning before it closes Settings.
    pub fn before_frame(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.drawn) {
            (self.sound, self.unheard) = (None, false);
            self.hold = None;
            if self.learner.busy() {
                self.learner.stop();
            }
        } else if self.learner.busy() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.learner.stop();
        }
    }

    fn inputs(&mut self) -> Inputs {
        if let Some(inputs) = &self.inputs {
            return inputs.clone();
        }
        let (inputs, book) = own_inputs();
        self.learner = Learner::new(book, &[SET]);
        self.use_sets();
        self.inputs = Some(inputs.clone());
        inputs
    }

    /// The controls shown.
    fn shown(&self) -> &'static [usize] {
        if matches!(self.keys.now(), Keys::Fm(_)) { SYNTH } else { USUAL }
    }

    /// Has the knobs learned for what the keys play now.
    fn use_sets(&mut self) {
        if matches!(self.keys.now(), Keys::Fm(_)) {
            self.learner.use_sets(&[SYNTH_SET, SET], SHARED);
        } else {
            self.learner.use_sets(&[SET], &[]);
        }
    }

    fn try_it(&mut self) {
        self.sound = None;
        let inputs = self.inputs();
        self.trouble = None;
        self.unheard = false;
        match Speakers::open(self.parts(), None) {
            Ok(speakers) => {
                let playing = inputs.play(speakers.remote.lines(), None, Plan::Play { keys: KEYS, drums: DRUMS });
                self.sound = Some(Sound { _playing: playing, speakers });
                self.send_all();
            }
            Err(e) => self.trouble = Some(e),
        }
    }

    /// Gives the engine a control's value.
    fn send(&mut self, which: usize) {
        let now = self.keys.now();
        let plain = now == Keys::Plain;
        let Some(sound) = &mut self.sound else { return };
        let remote = &mut sound.speakers.remote;
        let value = self.values[which] as f32;
        match which {
            LEVEL => remote.level(KEYS, value),
            PAN => remote.pan(KEYS, value),
            ATTACK if plain => remote.control(KEYS, Say::Setting(SINE_ATTACK, value)),
            RELEASE if plain => remote.control(KEYS, Say::Setting(SINE_RELEASE, value)),
            MUTE => remote.mute(KEYS, value >= 0.5),
            DRUM_LEVEL => remote.level(DRUMS, value),
            DRUM_PAN => remote.pan(DRUMS, value),
            _ if matches!(now, Keys::Fm(_)) => synth_setting(which).is_none_or(|(setting, _)| remote.control(KEYS, patch::change(setting, value))),
            _ => true,
        };
    }

    /// Takes what has arrived since the last frame.
    fn listen(&mut self, inputs: &Inputs) {
        for (keyboard, message) in inputs.heard() {
            self.take(&keyboard, message);
        }
        if let Some(sound) = &self.sound {
            sound.speakers.remote.tidy();
            if sound.speakers.blocks.lost() {
                self.sound = None;
                self.trouble = Some(tr("The sound device stopped.").to_string());
            }
        }
    }

    fn take(&mut self, keyboard: &str, message: Message) {
        self.lit.insert(keyboard.to_string(), Instant::now());
        self.unheard |= self.sound.is_none() && matches!(message, Message::NoteOn { .. });
        // A key coming up again says nothing new, and would push what does off the list.
        if !matches!(message, Message::NoteOff { .. }) {
            if self.lines.len() == LINES {
                self.lines.pop_front();
            }
            self.lines.push_back(message.words());
        }
        let pads = self.learner.book.keyboards.get(keyboard).map(|k| k.pads.len());
        let values = self.values;
        let shown = self.shown();
        let controls: Vec<Control> = shown.iter().map(|which| CONTROLS[*which]).collect();
        let which = |c: &Control| shown.iter().copied().find(|which| CONTROLS[*which].id == c.id);
        let place = |c: &Control| which(c).map_or(0.0, |i| c.place(values[i]));
        for (control, change) in self.learner.hear(keyboard, message, &controls, place) {
            let Some(which) = which(&control) else { continue };
            self.values[which] = match change {
                Change::To(place) => control.value(place),
                Change::Set(on) => f64::from(u8::from(on)),
                Change::Pressed => 1.0 - self.values[which],
            };
            self.send(which);
        }
        self.look_at_pad |= self.learner.busy() && matches!(message, Message::NoteOn { .. }) && self.learner.learning().is_none();
        // A pad that's just been found plays its drum at once. The keyboard's own way to it opens with this frame.
        if self.learner.book.keyboards.get(keyboard).map(|k| k.pads.len()) != pads
            && let (Some((_, channel, key)), Message::NoteOn { .. }) = (self.learner.pad_shown.clone(), message)
            && let Some(drum) = self.learner.book.keyboards.get(keyboard).and_then(|k| k.pad(channel, key)).map(|p| p.drum)
        {
            self.hit(drum);
        }
    }

    fn hit(&mut self, drum: u8) {
        if let Some(sound) = &mut self.sound {
            sound.speakers.remote.note_on(DRUMS, drum, 100);
            sound.speakers.remote.note_off(DRUMS, drum);
        }
    }

    /// Tells the keyboards' own threads what's been learned, and saves it: a level being dragged, once it's let go.
    fn settle(&mut self, inputs: &Inputs, dragging: bool) {
        if self.learner.take_changed() {
            let shown = inputs.shown();
            for name in self.learner.book.keyboards.keys().chain(shown.iter().map(|s| &s.name)) {
                self.learner.set_routes(name, &inputs.routes(name));
            }
            for (name, keyboard) in &self.learner.book.keyboards {
                inputs.set_on(name, !keyboard.off);
            }
        }
        if !dragging && let Err(e) = self.learner.book.save() {
            self.trouble = Some(e);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        self.drawn = true;
        let inputs = self.inputs();
        if self.hold.is_none() {
            self.hold = Some(inputs.hold());
        }
        self.listen(&inputs);
        self.settle(&inputs, ui.input(|i| i.pointer.any_down()));
        ui.ctx().request_repaint_after(Duration::from_millis(if self.lit.is_empty() && self.sound.is_none() { 250 } else { 15 }));
        ui.add(dim(tr("Music keyboards, pads and knobs that send MIDI. Plug one in and it's here within a couple of seconds. Limoniter keeps them only while something here uses them, as many systems let one program at a time have each.")));
        ui.add_space(4.0);
        self.draw_inputs(ui, &inputs);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let on = self.sound.is_some();
            if ui.add(Button::selectable(on, tr("Try it")).frame_when_inactive(true)).on_hover_text(tr("Plays what you press on the keys and the pads")).clicked() {
                if on {
                    (self.sound, self.unheard) = (None, false);
                } else {
                    self.try_it();
                }
            }
            let words = match (on, self.keys.now()) {
                (false, _) if self.unheard => tr("This is off, so the keys and pads make no sound. Click it to hear them.").to_string(),
                (false, _) => tr("Then play, to hear the keys and pads.").to_string(),
                (true, Keys::Plain) => tr("Play: the keys are a plain tone, and the pads are drums.").to_string(),
                (true, Keys::Font(..) | Keys::Fm(_)) => tf!("Play: the keys are {}, and the pads are drums.", self.keys.name()),
            };
            ui.label(RichText::new(words).color(if on || self.unheard { theme::accent() } else { theme::text_dim() }));
        });
        self.draw_sound(ui);
        if let Some(trouble) = &self.trouble {
            ui.add(Label::new(RichText::new(trouble).color(theme::problem_mark())).wrap());
        }
        ui.add_space(4.0);
        ui.label(tr("What arrives"));
        if self.lines.is_empty() {
            ui.add(dim(tr("Nothing yet. Press a key, hit a pad or turn a knob.")));
        }
        for (i, line) in self.lines.iter().enumerate() {
            let newest = i + 1 == self.lines.len();
            ui.add(Label::new(RichText::new(line).color(if newest { theme::text() } else { theme::text_faint() })).truncate());
        }
        // Room for them all from the start, so what's below doesn't move as they come.
        for _ in self.lines.len().max(1)..LINES {
            ui.label("");
        }
        ui.add_space(6.0);
        self.draw_controls(ui);
        ui.add_space(6.0);
        self.draw_pads(ui);
    }

    fn draw_inputs(&mut self, ui: &mut Ui, inputs: &Inputs) {
        if let Some(trouble) = inputs.trouble() {
            ui.add(Label::new(RichText::new(trouble).color(theme::problem_mark())).wrap());
        }
        let shown = inputs.shown();
        if shown.is_empty() && inputs.trouble().is_none() {
            ui.label(tr("No MIDI keyboard is plugged in."));
        }
        for input in shown {
            let lit = self.lit.get(&input.name).is_some_and(|at| at.elapsed() < LIT);
            ui.horizontal_wrapped(|ui| {
                let mut on = input.on;
                if ui.checkbox(&mut on, &input.name).on_hover_text(tr("Whether Limoniter uses it")).changed() {
                    self.learner.book.keyboard(&input.name).off = !on;
                    self.learner.touch();
                }
                light(ui, lit);
                let colour = if matches!(input.status, Status::Trouble(_)) { theme::problem_mark() } else { theme::text_dim() };
                ui.add(Label::new(RichText::new(input.status.words()).color(colour)).wrap());
            });
        }
    }

    fn draw_controls(&mut self, ui: &mut Ui) {
        ui.label(tr("Controls"));
        let plain = self.keys.now() == Keys::Plain;
        let mut changed = None;
        let grid = egui::Grid::new("midi-controls").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
            for (which, control) in self.shown().iter().map(|which| (*which, &CONTROLS[*which])) {
                ui.label(control_names()[which]);
                // The plain tone's own: a SoundFont's sounds come with theirs.
                let works = plain || !matches!(which, ATTACK | RELEASE);
                let value = &mut self.values[which];
                let response = if control.kind == Kind::Switch {
                    let mut on = *value >= 0.5;
                    let response = ui.checkbox(&mut on, "");
                    *value = f64::from(u8::from(on));
                    response
                } else {
                    let slider = egui::Slider::new(value, control.low..=control.high).logarithmic(control.by_ratio);
                    ui.add_enabled(works, match which {
                        ATTACK | RELEASE => slider.suffix(" s").fixed_decimals(3),
                        LEVEL | DRUM_LEVEL => slider.custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|t| Some(t.trim().trim_end_matches('%').parse::<f64>().ok()? / 100.0)),
                        PAN | DRUM_PAN => slider.fixed_decimals(2),
                        _ => slider.custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|t| Some(t.trim().trim_end_matches('%').parse::<f64>().ok()? / 100.0)),
                    })
                    .on_disabled_hover_text(tr("Only for the plain tone: a SoundFont's sounds have their own"))
                };
                if response.changed() {
                    changed = Some(which);
                }
                if let Some((_, about)) = synth_setting(which) {
                    response.on_hover_text(format!("{about}. {}", tr("50% is the sound as it was made.")));
                }
                self.learner.assign_button(ui, control, control.place(self.values[which]));
                ui.end_row();
            }
        });
        if self.look_at_controls {
            grid.response.scroll_to_me(Some(egui::Align::Center));
        }
        if let Some(which) = changed {
            self.send(which);
        }
        // Its room is always there, so that what's below doesn't move as it comes and goes.
        let pads = self.learner.busy() && self.learner.learning().is_none();
        let words = match self.learner.asks().filter(|_| !pads) {
            Some(asks) if self.learner.said.is_empty() => asks,
            _ => self.learner.said.clone(),
        };
        ui.add(dim(if words.is_empty() { " " } else { &words }));
    }

    fn draw_pads(&mut self, ui: &mut Ui) {
        let pads_asking = self.learner.busy() && self.learner.learning().is_none();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Pads"));
            if pads_asking {
                ui.label(RichText::new(self.learner.asks().unwrap_or_default()).color(theme::accent()));
                if self.learner.wants_a_key() && ui.button(tr("Skip")).on_hover_text(tr("On to the pads, if this keyboard has no keys")).clicked() {
                    self.learner.skip_key();
                }
                if ui.button(if self.learner.wants_a_key() { tr("Stop") } else { tr("Done") }).clicked() {
                    self.learner.stop();
                }
            } else {
                if ui.button(tr("Set up the pads")).on_hover_text(tr("Hit each pad in turn, and choose its drum")).clicked() {
                    self.learner.set_up_pads();
                }
                ui.label(RichText::new(tr("Pads on channel 10 play drums without this.")).color(theme::text_dim()));
            }
        });
        let keyboards: Vec<String> = self.learner.book.keyboards.iter().filter(|(_, k)| !k.pads.is_empty()).map(|(name, _)| name.clone()).collect();
        let mut changed = false;
        let mut forget = None;
        let mut hear = None;
        let look = std::mem::take(&mut self.look_at_pad);
        for name in &keyboards {
            if keyboards.len() > 1 {
                ui.label(RichText::new(name).color(theme::text_dim()));
            }
            egui::Grid::new(("midi-pads", name)).num_columns(5).spacing([8.0, 4.0]).show(ui, |ui| {
                for text in [tr("Pad, channel"), tr("Drum"), tr("Level"), tr("Touch"), ""] {
                    ui.label(RichText::new(text).color(theme::text_dim()));
                }
                ui.end_row();
                for pad in &mut self.learner.book.keyboard(name).pads {
                    let shown = self.learner.pad_shown.as_ref().is_some_and(|(k, channel, key)| (k, *channel, *key) == (name, pad.channel, pad.key));
                    let words = format!("{} {}, {}", if shown { "\u{25b6}" } else { "  " }, crate::sound_pitch::midi_name(pad.key.into()), pad.channel + 1);
                    let row = ui.label(if shown { RichText::new(words).strong() } else { RichText::new(words) });
                    if shown && look {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    row.on_hover_text(tf!("The pad that sends note {} on channel {}", pad.key, pad.channel + 1));
                    let before = pad.drum;
                    egui::ComboBox::from_id_salt(("midi-drum", pad.channel, pad.key)).width(140.0).selected_text(drums::name(pad.drum)).show_ui(ui, |ui| {
                        for drum in drums::ALL {
                            ui.selectable_value(&mut pad.drum, drum, drums::name(drum));
                        }
                    });
                    if pad.drum != before {
                        (changed, hear) = (true, Some(pad.drum));
                    }
                    for (part, tip) in [(&mut pad.level, tr("How loud it is")), (&mut pad.answers, tr("How much louder a harder hit is. At 0% every hit is as loud as the next"))] {
                        let mut hundredths = (*part * 100.0).round() as i32;
                        if ui.add(egui::DragValue::new(&mut hundredths).range(0..=100).suffix("%")).on_hover_text(tip).changed() {
                            *part = hundredths as f32 / 100.0;
                            changed = true;
                        }
                    }
                    if ui.small_button("\u{2715}").on_hover_text(tr("Forget this pad: it plays as a key does")).clicked() {
                        forget = Some((name.clone(), pad.channel, pad.key));
                    }
                    ui.end_row();
                }
            });
            // Said once for all of them, by the pad last hit if that's one, or the first.
            let pads = &self.learner.book.keyboards[name].pads;
            let last = self.learner.pad_shown.as_ref().filter(|(k, ..)| k == name).map(|(_, channel, key)| (*channel, *key));
            if let Some(words) = last.into_iter().chain(pads.iter().map(|p| (p.channel, p.key))).find_map(|(channel, key)| self.learner.same_as_a_key(name, channel, key)) {
                ui.add(Label::new(RichText::new(words).color(theme::problem_mark())).wrap());
            }
        }
        if let Some((name, channel, key)) = forget {
            self.learner.forget_pad(&name, channel, key);
        }
        if changed {
            self.learner.touch();
        }
        if let Some(drum) = hear {
            self.hit(drum);
        }
    }

    /// For a picture: a keyboard that isn't there, with a few things learned and played on it.
    pub fn made_up(&mut self, what: &str) {
        let driver = MadeUp::default();
        driver.plug("1", "SMK-25 II");
        driver.plug("2", "Stage piano");
        driver.take("2", true);
        let inputs = Inputs::made_up(&driver);
        let hold = inputs.hold();
        self.inputs = Some(inputs.clone());
        for _ in 0..200 {
            if driver.is_open("1") && inputs.shown().iter().any(|s| s.status == Status::Open) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let say = |panel: &mut Panel, bytes: &[u8]| {
            driver.send("1", bytes);
            panel.listen(&inputs);
        };
        if what == "fm" {
            self.choose(Some(Keys::Fm(0)));
            for (knob, which) in (30..).zip([BRIGHTNESS, BITE, FM_ATTACK, FM_RELEASE]) {
                self.learner.learn(CONTROLS[which]);
                (62..66).for_each(|v| say(self, &[0xB0, knob, v]));
            }
            (66..94).for_each(|v| say(self, &[0xB0, 30, v]));
            self.look_at_controls = true;
            (self.drawn, self.hold, self.pretend) = (true, Some(hold), Some(driver));
            return;
        }
        self.learner.learn(CONTROLS[LEVEL]);
        (60..64).for_each(|v| say(self, &[0xB0, 74, v]));
        self.learner.learn(CONTROLS[RELEASE]);
        [1, 1, 1, 127].iter().for_each(|v| say(self, &[0xB0, 71, *v]));
        self.values[LEVEL] = 1.2;
        (64..70).for_each(|v| say(self, &[0xB0, 74, v]));
        self.learner.set_up_pads();
        say(self, &[0x90, 60, 90]);
        for key in 36..if what == "pads" { 44 } else { 39 } {
            say(self, &[if what == "pads" { 0x90 } else { 0x99 }, key, 100]);
        }
        if what != "pads" {
            self.learner.stop();
        }
        if what == "learning" {
            self.learner.learn(CONTROLS[PAN]);
        }
        self.drawn = true;
        (self.hold, self.pretend) = (Some(hold), Some(driver));
    }
}

/// The system's MIDI inputs with those the person has unticked left alone, and what's known of each.
pub fn own_inputs() -> (Inputs, Book) {
    let (inputs, book) = (Inputs::system(), Book::own());
    for (name, keyboard) in &book.keyboards {
        inputs.set_on(name, !keyboard.off);
    }
    (inputs, book)
}

fn dim(text: &str) -> Label {
    Label::new(RichText::new(text).color(theme::text_dim())).wrap()
}

/// Filled when something has just arrived, and a ring when not, so it doesn't go by colour alone.
fn light(ui: &mut Ui, lit: bool) -> Response {
    let (place, response) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    let painter = ui.painter();
    if lit {
        painter.circle_filled(place.center(), 5.0, theme::accent());
    } else {
        painter.circle_stroke(place.center(), 4.5, egui::Stroke::new(1.0, theme::text_faint()));
    }
    response.on_hover_text(tr("It fills when something arrives"))
}

impl Learner {
    /// The button beside a control that gives it a knob, slider, pad or button of a keyboard, and then says which it
    /// has. `place` is where the control is now, from 0 to 1.
    pub fn assign_button(&mut self, ui: &mut Ui, control: &Control, place: f64) {
        let fader = control.kind == Kind::Fader;
        ui.horizontal(|ui| {
            if self.learning().is_some_and(|c| c.id == control.id) {
                let words = if fader { tr("Turn a knob now\u{2026}") } else { tr("Press a pad or button now\u{2026}") };
                if ui.add(Button::selectable(true, words)).on_hover_text(tr("Click to cancel")).clicked() {
                    self.stop();
                }
                return;
            }
            let learned = self.learned(control.id);
            let Some((_, entry)) = learned.first() else {
                let tip = if fader { tr("Click, then turn the knob or move the slider that's to work this") } else { tr("Click, then press the pad or button that's to work this") };
                if ui.button(tr("Assign controller")).on_hover_text(tip).clicked() {
                    self.learn(*control);
                }
                return;
            };
            let button = ui.button(entry.source.short()).on_hover_ui(|ui| {
                for (keyboard, entry) in &learned {
                    ui.label(format!("{keyboard}: {}", entry.source.words()));
                }
                ui.label(tr("Click to assign another. Right-click for how it works."));
            });
            if button.clicked() {
                self.learn(*control);
            }
            self.menu(&button, control);
            if ui.small_button("\u{2715}").on_hover_text(tr("Take the controller off this")).clicked() {
                self.forget(control.id);
            }
            if let Some(at) = self.waiting(control) {
                let words = if (at < place) != entry.backwards { tr("turn it up") } else { tr("turn it down") };
                ui.label(RichText::new(words).color(theme::accent())).on_hover_text(tr("The knob isn't where the control is. Turn it until it passes that, and it takes hold."));
            }
        });
    }

    /// How the knob a control has is understood.
    fn menu(&mut self, response: &Response, control: &Control) {
        crate::fit::context_menu(response, |ui| {
            let fader = control.kind == Kind::Fader;
            for (keyboard, entry) in self.learned(control.id) {
                ui.label(RichText::new(format!("{keyboard}: {}", entry.source.words())).color(theme::text_dim()));
                let (mut how, mut backwards) = (entry.how, entry.backwards);
                let note = matches!(entry.source, crate::midi_learn::Source::Note { .. });
                for one in if fader { How::KNOB.as_slice() } else { &How::BUTTON } {
                    ui.radio_value(&mut how, *one, how_name(*one));
                }
                if fader && !note {
                    ui.checkbox(&mut backwards, tr("The other way round"));
                }
                if (how, backwards) != (entry.how, entry.backwards) {
                    self.set_how(&keyboard, control.id, how, backwards);
                }
                if fader {
                    ui.separator();
                    ui.label(RichText::new(tf!("When a knob on {} isn't where its control is:", keyboard)).color(theme::text_dim()));
                    let mut jump = self.book.keyboard(&keyboard).jump;
                    ui.radio_value(&mut jump, false, tr("Wait until the knob passes it"));
                    ui.radio_value(&mut jump, true, tr("Jump to the knob"));
                    if jump != self.book.keyboard(&keyboard).jump {
                        self.book.keyboard(&keyboard).jump = jump;
                        self.touch();
                    }
                }
            }
        });
    }
}

fn how_name(how: How) -> &'static str {
    match how {
        How::Place => tr("A knob with ends: it sends where it is"),
        How::Wrap => tr("Endless: 1 is a step up, 127 a step down"),
        How::Sign => tr("Endless: 1 is a step up, 65 a step down"),
        How::Around64 => tr("Endless: 65 is a step up, 63 a step down"),
        How::Press => tr("Each press does it once"),
        How::Follow => tr("On only while it's held"),
    }
}

#[cfg(test)]
#[path = "midi_keys_tests.rs"]
mod tests;
