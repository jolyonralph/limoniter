//! What the Synthesizer tab looks like: what's the same on both pages here, and the rest in the files beside it.

mod analogue;
mod envelope;
mod field;
mod full;
mod operators;
pub(crate) mod piano;
mod picture;
mod simple;

use crate::fm::patch::Synth;
use super::{Act, From, Page, SynthTab};
use super::recorder::{Recorder, State as Recording};
use crate::i18n::{tf, tr};
use crate::midi_learn::Kind;
use crate::theme;
use eframe::egui::{self, Align, Button, Id, Key, Layout, RichText, ScrollArea, TextEdit, Ui, Vec2, vec2};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

const LIST: f32 = 186.0;
const PIANO: f32 = 78.0;
/// Narrower than this, and the list makes room for the sound.
const NARROW: f32 = 920.0;

/// A value being typed.
struct Typing {
    id: Id,
    place: usize,
    text: String,
    fresh: bool,
}

/// What the screen needs to remember from one frame to the next.
#[derive(Default)]
pub struct State {
    typing: Option<Typing>,
    /// The setting being dragged and where its control has got to, from 0 to 1.
    dragging: Option<(usize, f64)>,
    /// The operator a new join is being dragged from.
    joining: Option<usize>,
    /// Where an envelope's point was taken hold of.
    grip: Vec2,
    places: Option<operators::Places>,
    /// There's no room for the list of sounds beside the sound.
    narrow: bool,
    /// How much wider each envelope shown is drawn, by its first setting.
    zoom: BTreeMap<usize, f32>,
    /// For a picture, the menu of arrangements opened.
    pub(super) show_arrangements: bool,
    pictures: picture::Pictures,
    /// The computer's keys that are down, and what each plays.
    computer: BTreeMap<Key, u8>,
}

impl SynthTab {
    /// `away` is for when something over the tab wants the speakers and the keyboards.
    pub fn draw(&mut self, ui: &mut Ui, away: bool) {
        let down = ui.input(|i| i.pointer.any_down());
        if !away {
            self.in_front(down);
        }
        self.look_at_sound();
        // Knobs and keys are looked at as often as the screen's drawn, and nothing else wakes it for them.
        let lively = self.is_sounding() || self.still_falling() || self.learner.busy();
        ui.ctx().request_repaint_after(Duration::from_millis(if lively { 16 } else { 30 }));
        self.library.look();

        egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            self.ui.narrow = ui.available_width() < NARROW;
            self.header(ui);
            self.question(ui);
            let room = ui.available_size();
            let body = (room.y - PIANO - 18.0 - 18.0).max(120.0);
            let list = self.show_list && !self.ui.narrow;
            ui.allocate_ui_with_layout(vec2(room.x, body), Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if list {
                    ui.allocate_ui_with_layout(vec2(LIST, body), Layout::top_down(Align::Min), |ui| self.list(ui, body));
                }
                let size = vec2(ui.available_width(), body);
                ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                    ui.set_min_size(size);
                    match self.page {
                        Page::Simple => self.simple(ui),
                        Page::Full => self.full(ui),
                    }
                });
            });
            self.hint(ui);
            self.piano(ui, PIANO);
        });

        self.send();
        let busy = down || self.ui.typing.is_some() || self.ui.dragging.is_some();
        self.settle_when_still(busy);
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            self.synths(ui);
            ui.add_space(6.0);
            for (page, words, tip) in [(Page::Simple, tr("Simple"), tr("Six controls over any sound")), (Page::Full, tr("Full"), tr("Every part of the sound"))] {
                let on = self.page == page;
                if ui.add(Button::selectable(on, RichText::new(words).size(14.0)).frame_when_inactive(true)).on_hover_text(tip).clicked() {
                    self.page = page;
                }
            }
            ui.add_space(6.0);
            let mut name = self.now.name.clone();
            let edit = TextEdit::singleline(&mut name).id_salt("synth-name").desired_width(170.0).hint_text(tr("The sound's name"));
            if ui.add(edit).on_hover_text(tr("The sound's name")).changed() {
                self.rename_as_typed(&name);
            }
            if ui.add_enabled(self.can_undo(), Button::new(tr("Undo"))).clicked() {
                self.undo();
            }
            if ui.add_enabled(self.can_redo(), Button::new(tr("Redo"))).clicked() {
                self.redo();
            }
            if self.page == Page::Full {
                self.surprise_buttons(ui, false);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.available_width() > 60.0 {
                    self.sounds_button(ui);
                    self.mix_button(ui);
                    if ui.button(tr("Save")).on_hover_text(tr("Keeps the sound in a file of its own, in a folder of yours")).clicked() {
                        self.acts.push(Act::Save);
                    }
                    if ui.button(tr("Make samples\u{2026}")).on_hover_text(tr("Makes the sound into samples: for a song in the tracker, for the sample library, or as WAV files")).clicked() {
                        self.acts.push(Act::MakeSamples);
                    }
                    self.record_button(ui);
                }
            });
        });
    }

    /// Which synthesizer: buttons side by side, or a menu where there's no room.
    fn synths(&mut self, ui: &mut Ui) {
        let now = self.synth();
        let about = |synth| match synth {
            Synth::Fm => tr("Six operators that push each other's waves: bells, electric pianos, and most of what's bright"),
            Synth::Analogue => tr("Three oscillators, noise and a ladder filter: basses, leads and warm pads"),
        };
        let mut chosen = now;
        if self.ui.narrow {
            crate::fit::menu_button(ui, super::settings::synth_name(now), |ui| {
                for synth in Synth::ALL {
                    if ui.selectable_label(synth == now, super::settings::synth_name(synth)).on_hover_text(about(synth)).clicked() {
                        chosen = synth;
                        ui.close();
                    }
                }
            });
        } else {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for synth in Synth::ALL {
                    let button = Button::selectable(synth == now, RichText::new(super::settings::synth_name(synth)).size(14.0).strong()).frame_when_inactive(true);
                    if ui.add(button).on_hover_text(about(synth)).clicked() {
                        chosen = synth;
                    }
                }
            });
            ui.separator();
        }
        self.change_synth(chosen);
    }

    /// The name as it's being typed, with a space at its end left alone until something follows it.
    fn rename_as_typed(&mut self, name: &str) {
        self.now.name = name.chars().filter(|c| !c.is_control()).take(80).collect();
    }

    pub(super) fn surprise_buttons(&mut self, ui: &mut Ui, big: bool) {
        let words = RichText::new(tr("Surprise me"));
        let button = if big { Button::new(words.size(16.0).color(theme::strong_text())).min_size(vec2(150.0, 34.0)).fill(theme::selected()) } else { Button::new(words) };
        if ui.add(button).on_hover_text(tr("Makes a sound by chance, and listens to it first, so that it's always one that can be played")).clicked() {
            let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
            self.surprise(seed);
        }
        // Where there's no room for both, Undo goes back too.
        if !big && self.ui.narrow {
            return;
        }
        let back = Button::new(tr("The one before")).min_size(if big { vec2(0.0, 34.0) } else { Vec2::ZERO });
        if ui.add_enabled(self.can_go_back(), back).on_hover_text(tr("Back to the sound that was here before this one. Redo returns")).clicked() {
            self.go_back();
        }
    }

    /// The list of sounds: shown or not, or where there's no room for it, a menu.
    fn sounds_button(&mut self, ui: &mut Ui) {
        if self.ui.narrow {
            crate::fit::menu_button_kept_open(ui, tr("Sounds"), |ui| {
                ui.set_width(LIST + 14.0);
                self.list(ui, 420.0);
            });
        } else {
            ui.toggle_value(&mut self.show_list, tr("Sounds")).on_hover_text(tr("Shows the list of sounds, or makes room"));
        }
    }

    /// Records what's played: waiting for the first note, then how long it's been and how loud it is.
    fn record_button(&mut self, ui: &mut Ui) {
        let recorder = &self.playing.recorder;
        let (words, tip) = match recorder.state() {
            Recording::Off => (tr("Record").to_string(), tr("Records what you play, to keep as a sample. It begins at your first note")),
            Recording::Waiting => (tr("Waiting for a note").to_string(), tr("Press it again to give up")),
            Recording::Running => (tf!("Stop  {}", Recorder::time(recorder.seconds())), tr("Ends once the last note has died away")),
            Recording::Ending => (tf!("Ending  {}", Recorder::time(recorder.seconds())), tr("It's waiting for the last note to die away. Press it again to end now")),
        };
        // With no room for the words, the dot and the time do, and the rest's said as the pointer rests there.
        let short = ui.available_width() < 190.0;
        let time = Recorder::time(recorder.seconds());
        let words = match recorder.state() {
            _ if !short => words,
            Recording::Off => String::new(),
            Recording::Waiting => "\u{2026}".to_string(),
            Recording::Running | Recording::Ending => time,
        };
        let on = recorder.state() != Recording::Off;
        let level = recorder.level();
        let ready = on || self.playing.recorder.can_record();
        ui.horizontal(|ui| {
            let button = Button::selectable(on, RichText::new(format!("\u{25CF} {words}").trim_end()).color(if on { theme::problem_mark() } else { theme::text() })).frame_when_inactive(true);
            if ui.add_enabled(ready, button).on_hover_text(tip).clicked() {
                self.playing.recorder.press();
            }
            if !short && matches!(self.playing.recorder.state(), Recording::Running | Recording::Ending) {
                let (rect, _) = ui.allocate_exact_size(vec2(44.0, 8.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, theme::selected());
                // 48 decibels of it.
                let full = (1.0 + 20.0 * level.max(1e-6).log10() / 48.0).clamp(0.0, 1.0);
                ui.painter().rect_filled(rect.with_max_x(rect.left() + rect.width() * full), 2.0, if level > 1.0 { theme::problem_mark() } else { theme::accent() });
            }
        });
    }

    /// Always there to be pressed: what's stuck may not be a note that's known of.
    fn stop_button(&mut self, ui: &mut Ui) {
        let tip = tr("Silences the synthesizer at once: held notes, echoes and drums, and a pedal that's stuck. Esc does it too. Other music carries on");
        if ui.small_button(format!("\u{25A0} {}", tr("Stop all sound"))).on_hover_text(tip).clicked() {
            self.stop_all();
        }
    }

    /// The last half minute, to be looked at as a recording is.
    pub fn keep_last(&mut self) {
        if self.playing.recorder.keep_last() {
            self.acts.push(Act::Recorded);
        } else {
            self.said = Some((tr("Nothing's been played yet.").to_string(), true));
        }
    }

    /// How loud the keys and the drums are here.
    fn mix_button(&mut self, ui: &mut Ui) {
        let shown = tf!("Level {}%", (self.mix.level * 100.0).round());
        crate::fit::menu_button_kept_open(ui, shown, |ui| {
            ui.label(RichText::new(tr("How loud it is here. It isn't kept with the sound.")).color(theme::text_dim()));
            egui::Grid::new("synth-mix").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                for control in &super::settings::MIX {
                    ui.label(tr(control.name));
                    let mut at = self.place(control);
                    let was = at;
                    if control.kind == Kind::Switch {
                        let mut on = at >= 0.5;
                        ui.checkbox(&mut on, "");
                        at = f64::from(u8::from(on));
                    } else {
                        let mut value = control.value(at);
                        let slider = egui::Slider::new(&mut value, control.low..=control.high).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|t| Some(t.trim().trim_end_matches('%').parse::<f64>().ok()? / 100.0));
                        if ui.add(slider).changed() {
                            at = control.place(value);
                        }
                    }
                    if at != was {
                        self.move_to(control, at);
                    }
                    self.learner.assign_button(ui, control, at);
                    ui.end_row();
                }
            });
            ui.separator();
            if ui.button(tr("Keyboards and pads, in Settings\u{2026}")).clicked() {
                self.acts.push(Act::Settings);
                ui.close();
            }
        });
    }

    /// What's to become of changes that would be lost.
    fn question(&mut self, ui: &mut Ui) {
        let Some(waiting) = &self.waiting else { return };
        let words = tf!("{} has changes that aren't saved. Save them before {} takes its place?", self.title(), waiting.sheet.name);
        egui::Frame::new().fill(theme::selected()).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(words).color(theme::strong_text()));
                if ui.button(tr("Save")).clicked() {
                    // It goes on once it's saved.
                    self.acts.push(Act::Save);
                }
                if ui.button(tr("Don't save")).clicked() {
                    self.go_on();
                }
                if ui.button(tr("Cancel")).clicked() {
                    self.waiting = None;
                }
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, height: f32) {
        let buttons = 30.0;
        ScrollArea::vertical().id_salt("synth-sounds").max_height(height - buttons).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let from = self.origin().from;
            let heading = |ui: &mut Ui, words: &str| {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(words).size(11.5).color(theme::text_dim())).truncate());
            };
            let row = |ui: &mut Ui, on: bool, words: &str| ui.add(Button::selectable(on, words).truncate().min_size(vec2(ui.available_width(), 20.0)));
            let mut voice = None;
            let fm = self.synth() == Synth::Fm;
            if let Some(bank) = self.bank.as_ref().filter(|_| fm) {
                heading(ui, &bank.name);
                for (i, v) in bank.voices.iter().enumerate() {
                    if row(ui, from == From::Voice(self.banks, i), &format!("{}  {}", i + 1, v.name())).clicked() {
                        voice = Some(i);
                    }
                }
                ui.add_space(2.0);
                if ui.small_button(tr("Keep all of these")).on_hover_text(tr("Writes each as a sound of your own, in a folder with the file's name")).clicked() {
                    self.acts.push(Act::KeepBank);
                }
            }
            if let Some(i) = voice {
                self.choose_voice(i);
            }
            heading(ui, tr("Limoniter's"));
            let mut ours = None;
            for i in crate::fm::sounds::of(self.synth()) {
                if row(ui, from == From::Ours(i), crate::fm::sounds::ALL[i].name()).clicked() {
                    ours = Some(i);
                }
            }
            if let Some(i) = ours {
                self.choose_ours(i);
            }
            heading(ui, tr("Yours"));
            if self.library.groups.is_empty() {
                ui.add(egui::Label::new(RichText::new(tr("None yet. Save puts them here.")).color(theme::text_faint())).wrap());
            }
            let mut file = None;
            for group in &self.library.groups {
                if !group.name.is_empty() {
                    heading(ui, &group.name);
                }
                for (name, path) in &group.sounds {
                    if row(ui, self.path() == Some(path), name).clicked() {
                        file = Some(path.clone());
                    }
                }
            }
            if let Some(path) = file {
                self.choose_file(&path);
            }
        });
        ui.horizontal(|ui| {
            if self.synth() == Synth::Fm && ui.button(tr("DX7 file\u{2026}")).on_hover_text(tr("Opens a .syx file of sounds for Yamaha's DX7, to hear and pick from")).clicked() {
                self.acts.push(Act::OpenSyx);
            }
            crate::fit::menu_button(ui, tr("Folder"), |ui| {
                ui.label(RichText::new(super::library::folder().display().to_string()).color(theme::text_dim()));
                if ui.button(tr("Show your sounds' folder")).clicked() {
                    self.acts.push(Act::ShowFolder);
                    ui.close();
                }
                if ui.button(tr("Keep them somewhere else\u{2026}")).clicked() {
                    self.acts.push(Act::ChooseFolder);
                    ui.close();
                }
                if ui.button(tr("Look again")).clicked() {
                    self.library.look_again();
                    ui.close();
                }
            });
        });
    }

    /// One line on how things are: why there's no sound if there's none, what a knob's being learned for, what's just
    /// happened, and the keyboards.
    fn hint(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 18.0), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(18.0);
            let (words, trouble) = self.keyboards();
            ui.label(RichText::new(words).size(12.0).color(if trouble { theme::problem_mark() } else { theme::text_dim() }));
            if self.playing.recorder.state() == Recording::Off && self.playing.recorder.has_some() && ui.small_button(tr("Keep what I just played")).on_hover_text(tr("The last 30 seconds of it, to make a sample of, though it wasn't being recorded")).clicked() {
                self.keep_last();
            }
            self.stop_button(ui);
            if let Some(drum) = self.drum_shown() {
                ui.label(RichText::new(drum).size(12.0).color(theme::accent()));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(trouble) = self.playing.trouble.clone() {
                    if ui.small_button(tr("Try again")).clicked() {
                        self.try_again();
                    }
                    let words = tf!("No sound: {}", trouble);
                    ui.add(egui::Label::new(RichText::new(&words).size(12.0).color(theme::problem_mark())).truncate()).on_hover_text(&words);
                    return;
                }
                let (words, colour) = self.what_to_say();
                ui.add(egui::Label::new(RichText::new(&words).size(12.0).color(colour)).truncate()).on_hover_text(&words);
            });
        });
    }

    fn what_to_say(&self) -> (String, egui::Color32) {
        if let Some(asks) = self.learner.asks() {
            let said = if self.learner.said.is_empty() { asks } else { self.learner.said.clone() };
            return (said, theme::accent());
        }
        // Why nothing happens as a knob's turned: it isn't where its control is. Said while it is being turned.
        if self.playing.turned.is_some_and(|at| at.elapsed() < Duration::from_secs(3))
            && let Some((name, up)) = super::settings::controls().iter().find_map(|c| self.learner.waiting(c).map(|at| (c.name, at < self.place(c)))) {
            let words = if up { tf!("{}: turn the knob up until it passes where the control is.", tr(name)) } else { tf!("{}: turn the knob down until it passes where the control is.", tr(name)) };
            return (words, theme::accent());
        }
        if let Some((said, bad)) = &self.said {
            return (said.clone(), if *bad { theme::problem_mark() } else { theme::text() });
        }
        if !self.unmatched.is_empty() {
            return (tf!("Close to the DX7's, but not the same. {}", self.unmatched.join(" ")), theme::text_dim());
        }
        if !self.learner.said.is_empty() {
            return (self.learner.said.clone(), theme::text_dim());
        }
        (tr("Play it on a MIDI keyboard, on the computer's letters, or with the mouse.").to_string(), theme::text_faint())
    }

    fn keyboards(&self) -> (String, bool) {
        self.playing.inputs().map_or_else(|| (String::new(), false), crate::midi_in::Inputs::in_words)
    }

    #[cfg(test)]
    pub fn ui_is_idle(&self) -> bool {
        self.ui.typing.is_none() && self.ui.dragging.is_none() && self.ui.joining.is_none()
    }
}
