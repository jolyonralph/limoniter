//! What the piano roll looks like: the bar along the top and the line along the bottom here, and the rest in the files
//! beside it.

mod grid;
mod kept;
mod notes;
mod record;
mod strip;
mod tracks;

pub use grid::Drag;

use super::time::Snap;
use super::{Act, RollTab, Tool};
use crate::i18n::{tf, tr};
use crate::midi_doc::Id;
use crate::theme;
use eframe::egui::{self, Align, Button, Color32, Key, Layout, RichText, Ui, vec2};
use std::collections::BTreeMap;
use std::time::Duration;

const TRACKS: f32 = 224.0;
const STRIP: f32 = 76.0;
/// Narrower than this, and the list of tracks makes room for the notes.
const NARROW: f32 = 760.0;

/// What the screen needs to remember from one frame to the next.
pub struct State {
    pub drag: Option<Drag>,
    /// The computer's keys that are down, and what each plays.
    pub computer: BTreeMap<Key, u8>,
    /// A track being named: which, what's typed, and whether the box has had the keyboard yet.
    naming: Option<(usize, String, bool)>,
    /// A track being dragged to another's place.
    moving: Option<usize>,
    /// The place was in sight in the last frame, so it's followed as it plays.
    in_sight: bool,
    /// A slider or number that's being dragged has already made its step.
    sliding: Option<egui::Id>,
    hide_tracks: bool,
    /// The chosen track's instrument menu is to open: for a picture.
    pub open_menu: bool,
    /// The velocity being set in the strip: the notes as they're to be.
    striking: Option<BTreeMap<Id, u8>>,
    /// The pitch a note being dragged was last heard at.
    pub sounded: Option<u8>,
    /// Where the notes and their velocities were last drawn, for bringing some into sight.
    pub area: egui::Rect,
    pub strip: egui::Rect,
    /// Where each track's row was, so that a click on it can be had underneath its buttons.
    rows: BTreeMap<usize, egui::Rect>,
    /// How many shapes the notes took.
    #[cfg_attr(not(test), allow(dead_code))]
    pub shapes: usize,
}

impl Default for State {
    fn default() -> State {
        State {
            drag: None,
            computer: BTreeMap::new(),
            naming: None,
            moving: None,
            in_sight: false,
            sliding: None,
            hide_tracks: false,
            open_menu: false,
            striking: None,
            sounded: None,
            area: egui::Rect::ZERO,
            strip: egui::Rect::ZERO,
            rows: BTreeMap::new(),
            shapes: 0,
        }
    }
}

/// The colour a track's notes have, by its place in the list. Its number and name are always there too.
fn colour(t: usize) -> Color32 {
    if t == 0 { theme::accent() } else { [theme::tag_5, theme::tag_4, theme::tag_6, theme::tag_3, theme::tag_1, theme::tag_2][(t - 1) % 6]() }
}

impl RollTab {
    /// `away` is for when something over the tab wants the speakers and the keyboards.
    pub fn draw(&mut self, ui: &mut Ui, away: bool) {
        self.look_again();
        self.look_at_saving();
        if !away {
            self.in_front();
        }
        // A keyboard's keys are looked at as often as the screen's drawn, and nothing else wakes it for them.
        ui.ctx().request_repaint_after(Duration::from_millis(if self.is_lively() { 16 } else { 40 }));
        egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 4 }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            self.header(ui);
            self.question(ui);
            self.saving_bar(ui);
            self.takes_bar(ui);
            let room = ui.available_size();
            let body = (room.y - 22.0).max(120.0);
            let list = !self.ui.hide_tracks && room.x >= NARROW;
            ui.allocate_ui_with_layout(vec2(room.x, body), Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if list {
                    ui.allocate_ui_with_layout(vec2(TRACKS, body), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(vec2(TRACKS, body));
                        self.track_list(ui, body);
                    });
                }
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), body), egui::Sense::hover());
                self.roll(ui, rect);
            });
            self.hint(ui);
        });
        if !ui.input(|i| i.pointer.any_down()) {
            self.ui.sliding = None;
        }
        self.keeping_window(ui.ctx());
        if !away {
            self.send();
        }
    }

    /// Whether a thing being dragged has made its step already, so that the rest of the drag is joined to it.
    fn more_of(&mut self, id: egui::Id) -> bool {
        self.ui.sliding.replace(id) == Some(id)
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let size = vec2(30.0, 26.0);
            if ui.add(Button::new("\u{23EE}").min_size(size)).on_hover_text(tr("To the beginning (Home)")).clicked() {
                self.go_to(0);
                self.bring_into_sight(0);
            }
            let (sign, tip) = if self.is_playing() { ("\u{23F9}", tr("Stop (Space)")) } else { ("\u{25B6}", tr("Play from here (Space)")) };
            let play = Button::new(RichText::new(sign).size(15.0).color(if self.is_playing() { theme::strong_text() } else { theme::accent() })).min_size(vec2(40.0, 26.0));
            let play = if self.is_playing() { play.fill(theme::selected()) } else { play };
            if ui.add(play).on_hover_text(tip).clicked() {
                self.play_or_stop();
            }
            self.record_buttons(ui);
            let mut on = self.is_looping();
            if ui.add(Button::selectable(on, tr("Loop")).frame_when_inactive(true).min_size(vec2(0.0, 26.0))).on_hover_text(tr("Goes round what's marked on the ruler, or the whole song. Drag along the ruler to mark some of it")).clicked() {
                on = !on;
                self.set_looping(on);
            }
            self.clock(ui);
            self.tempo_and_signature(ui);
            ui.add_space(4.0);
            for (tool, words, tip) in [(Tool::Select, tr("Select"), tr("Click notes to choose them and drag to move them, or drag round some. Double-click adds one")), (Tool::Draw, tr("Draw"), tr("Click to add a note, and drag for its length"))] {
                if ui.add(Button::selectable(self.tool == tool, words).frame_when_inactive(true).min_size(vec2(0.0, 26.0))).on_hover_text(tip).clicked() {
                    self.tool = tool;
                }
            }
            egui::ComboBox::from_id_salt("roll-snap").width(78.0).selected_text(tf!("Snap {}", self.snap.words())).show_ui(ui, |ui| {
                for snap in Snap::ALL {
                    if ui.selectable_value(&mut self.snap, snap, snap.words()).changed() {
                        self.length = None;
                    }
                }
            }).response.on_hover_text(tr("What notes are moved and stretched by. Hold Alt to go between"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let room = ui.available_width();
                if room > 50.0 && ui.button(tr("Save")).clicked() {
                    self.acts.push(Act::Save);
                }
                if room > 170.0 {
                    if ui.add_enabled(self.can_redo(), Button::new(tr("Redo"))).clicked() {
                        self.redo();
                    }
                    if ui.add_enabled(self.can_undo(), Button::new(tr("Undo"))).clicked() {
                        self.undo();
                    }
                }
                if room > 400.0 && ui.button(tr("Make a module\u{2026}")).on_hover_text(tr("A song for the tracker, with these notes and instruments")).clicked() {
                    self.acts.push(Act::MakeModule);
                }
                if room > 290.0 {
                    let words = if self.ui.hide_tracks { tr("Show tracks") } else { tr("Hide tracks") };
                    if ui.button(words).clicked() {
                        self.ui.hide_tracks = !self.ui.hide_tracks;
                    }
                }
                if room > 540.0 {
                    let mut level = self.playing.level * 100.0;
                    ui.spacing_mut().slider_width = 70.0;
                    let slider = egui::Slider::new(&mut level, 0.0..=150.0).show_value(false);
                    if ui.add(slider).on_hover_text(tf!("How loud it all is: {}%", level.round())).changed() {
                        self.playing.level = level / 100.0;
                    }
                    ui.label(RichText::new(tr("Level")).color(theme::text_dim()));
                }
            });
        });
    }

    /// Where the song is: bar, beat and ticks, and the time.
    fn clock(&mut self, ui: &mut Ui) {
        let at = self.position().max(0.0) as u64;
        let words = self.bars.words(at);
        let seconds = self.seconds(at);
        let time = format!("{}:{:04.1}", (seconds / 60.0) as u64, seconds % 60.0);
        egui::Frame::new().fill(theme::field()).corner_radius(4.0).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let text = |words: String, colour| egui::Label::new(RichText::new(words).monospace().size(14.0).color(colour)).selectable(false);
            ui.allocate_ui(vec2(82.0, 18.0), |ui| ui.add_sized(vec2(82.0, 18.0), text(words, theme::strong_text()))).response.on_hover_text(tr("Bar, beat and ticks"));
            ui.add_sized(vec2(54.0, 18.0), text(time, theme::text_dim()));
        });
    }

    fn tempo_and_signature(&mut self, ui: &mut Ui) {
        let (was, can) = self.tempo();
        let mut bpm = (was * 100.0).round() / 100.0;
        let number = egui::DragValue::new(&mut bpm).range(5.0..=999.0).speed(0.25).max_decimals(2).suffix(tr(" bpm")).update_while_editing(false);
        let response = ui.add_enabled(can, number).on_hover_text(tr("The tempo here: drag it, or click to type"));
        if response.changed() {
            let more = self.more_of(response.id);
            self.set_tempo(bpm, more && response.dragged());
        }
        if !can {
            return;
        }
        let mark = *self.bars.mark(self.position() as u64);
        crate::fit::menu_button(ui, format!("{}/{}", mark.count, mark.note), |ui| {
            for (count, note) in [(2, 4), (3, 4), (4, 4), (5, 4), (6, 4), (7, 4), (2, 2), (3, 8), (6, 8), (7, 8), (9, 8), (12, 8)] {
                if ui.selectable_label((count, note) == (mark.count, mark.note), format!("{count}/{note}")).clicked() {
                    self.set_signature(count, note);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tr("The time signature here"));
    }

    /// What's to become of what a MIDI file can't hold.
    fn question(&mut self, ui: &mut Ui) {
        let Some(words) = self.asks.clone() else { return };
        egui::Frame::new().fill(theme::selected()).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(words).color(theme::strong_text()));
                // A song of our own only ever asks about SoundFonts.
                let choices = if self.save_to.as_deref().is_some_and(super::is_song_file) {
                    [
                        (tr("Keep them in the song"), tr("Saves it with them inside"), Some(Act::KeepFonts)),
                        (tr("Save without them"), tr("They stay here until the song's closed"), Some(Act::SaveAnyway)),
                        (tr("Cancel"), "", None),
                    ]
                } else {
                    [
                        (tr("Save as a Limoniter song\u{2026}"), tr("A .limsong, which holds everything"), Some(Act::SaveAsSong)),
                        (tr("Save the MIDI file anyway"), tr("What's left out stays here until the song's closed"), Some(Act::SaveAnyway)),
                        (tr("Cancel"), "", None),
                    ]
                };
                for (words, tip, act) in choices {
                    let button = ui.button(words);
                    let button = if tip.is_empty() { button } else { button.on_hover_text(tip) };
                    if button.clicked() {
                        self.asks = None;
                        self.acts.extend(act);
                    }
                }
            });
        });
    }

    /// One line on how things are: why there's no sound if there's none, what's chosen, and the keyboards.
    fn hint(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 18.0), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(18.0);
            let (words, trouble) = self.playing.inputs().map_or_else(|| (String::new(), false), crate::midi_in::Inputs::in_words);
            let keyboards = egui::Label::new(RichText::new(words).size(12.0).color(if trouble { theme::problem_mark() } else { theme::text_dim() })).sense(egui::Sense::click());
            if ui.add(keyboards).on_hover_text(tr("They play the chosen track's instrument, and their pads its drums. Click for Settings")).clicked() {
                self.acts.push(Act::Settings);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let small = |words: &str, colour| egui::Label::new(RichText::new(words).size(12.0).color(colour)).truncate();
                if let Some(trouble) = self.playing.trouble.clone() {
                    if ui.small_button(tr("Try again")).clicked() {
                        self.try_again();
                    }
                    let words = tf!("No sound: {}", trouble);
                    ui.add(small(&words, theme::problem_mark())).on_hover_text(&words);
                    return;
                }
                let (words, colour) = self.what_to_say();
                ui.add(small(&words, colour)).on_hover_text(&words);
            });
        });
    }

    fn what_to_say(&self) -> (String, Color32) {
        if let Some(words) = self.recording_words() {
            return (words, theme::strong_text());
        }
        if let Some(words) = &self.playing.missing {
            return (words.clone(), theme::problem_mark());
        }
        if let Some((said, true)) = &self.said {
            return (said.clone(), theme::problem_mark());
        }
        let notes = self.picked_notes();
        if let [only] = notes[..] {
            let length = only.end.map_or_else(|| tr("never ended").to_string(), |e| self.length_words(e.at.tick - only.start.tick));
            return (tf!("{} at {}, length {}, velocity {}", self.key_words(only.key), self.bars.words(only.start.tick + self.offset()), length, only.velocity), theme::text());
        }
        if !notes.is_empty() {
            let (low, high) = super::span(&notes);
            let hard = notes.iter().map(|n| n.velocity);
            let (soft, hard) = (hard.clone().min().unwrap_or(0), hard.max().unwrap_or(0));
            let velocity = if soft == hard { hard.to_string() } else { tf!("{} to {}", soft, hard) };
            return (tf!("{} notes chosen: {} to {}, velocity {}", notes.len(), self.key_words(low), self.key_words(high), velocity), theme::text());
        }
        if let Some((said, _)) = &self.said {
            return (said.clone(), theme::text());
        }
        (tf!("Double-click to add a note. Play it on a MIDI keyboard, the keys at the side, or the computer's letters: Z is C{}.", self.octave), theme::text_faint())
    }

    /// A length in beats, as nearly as it's worth saying.
    fn length_words(&self, ticks: u64) -> String {
        let beats = ticks as f64 / self.bars.crotchet as f64;
        tf!("{} beats", (beats * 1000.0).round() / 1000.0)
    }

    /// What a key's called: a note, or on a track of drums, the drum.
    fn key_words(&self, key: u8) -> String {
        if self.is_drums(self.track) { crate::engine::drums::name(key).to_string() } else { crate::sound_pitch::midi_name(key.into()) }
    }

    fn seconds(&self, tick: u64) -> f64 {
        self.shown.tempo.as_ref().map_or(0.0, |t| t.sample(u32::try_from(tick).unwrap_or(u32::MAX)) as f64 / 1e6)
    }
}
