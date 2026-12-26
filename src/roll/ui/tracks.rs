//! The list of tracks: each one's name, what it plays, whether it's heard, and for the chosen one how loud and where.

use super::super::instruments::{family_name, program_name, words};
use super::super::samples::Pick;
use super::super::{Act, RollTab};
use super::colour;
use crate::fm;
use crate::i18n::{tf, tr};
use crate::midi_doc::setup::{FmSound, FontSound, Instrument, Keep, LOUDEST, Setup};
use crate::midi_doc::inside::file_name;
use crate::synth::file;
use crate::{fit, theme};
use eframe::egui::{self, Align, Button, CursorIcon, Key, Layout, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a track's menus and buttons ask for. It's done after they're all drawn.
enum Ask {
    Choose(usize),
    Mute(usize, bool),
    Solo(usize, bool),
    Mix(usize, f32, f32, egui::Id),
    Instrument(usize, Instrument),
    Program(usize, u8),
    OwnSound(usize, PathBuf),
    Sampled(usize, Pick),
    Act(Act),
    Rename(usize),
    Move(usize, usize),
    Split(usize),
    Remove(usize),
    Add(bool),
    Keeping,
}

/// Several to a menu, so that none is longer than the screen.
fn list<T>(ui: &mut Ui, all: &[(T, String)], mut each: impl FnMut(&mut Ui, &(T, String))) {
    if all.len() <= 24 {
        all.iter().for_each(|one| each(ui, one));
        return;
    }
    for some in all.chunks(20) {
        fit::menu_button(ui, tf!("{} to {}", some[0].1, some[some.len() - 1].1), |ui| some.iter().for_each(|one| each(ui, one)));
    }
}

impl RollTab {
    pub(super) fn track_list(&mut self, ui: &mut Ui, height: f32) {
        let shown = self.tracks_shown();
        let mut asks = Vec::new();
        let mut tops = Vec::new();
        let frame = egui::Frame::new().fill(theme::ribbon()).corner_radius(5.0).inner_margin(6.0);
        frame.show(ui, |ui| {
            ui.set_min_size(vec2(super::TRACKS - 12.0, height - 12.0));
            ui.set_max_width(super::TRACKS - 12.0);
            let keeps = self.plays_fonts();
            ScrollArea::vertical().max_height(height - 12.0 - if keeps { 58.0 } else { 30.0 }).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (place, t) in shown.iter().enumerate() {
                    let rect = self.track_row(ui, *t, place, &shown, &mut asks);
                    tops.push(rect);
                }
            });
            ui.horizontal(|ui| {
                if ui.button(tr("+ Track")).on_hover_text(tr("Add a track of notes")).clicked() {
                    asks.push(Ask::Add(false));
                }
                if ui.button(tr("+ Drums")).on_hover_text(tr("Add a track of drums, named down the side")).clicked() {
                    asks.push(Ask::Add(true));
                }
            });
            if keeps {
                let words = match self.keep() {
                    Keep::No => tr("SoundFonts: not in the song"),
                    Keep::Used => tr("SoundFonts: the sounds used"),
                    Keep::Whole => tr("SoundFonts: in the song"),
                };
                let button = Button::new(RichText::new(words).size(12.0)).truncate().min_size(vec2(ui.available_width(), 20.0));
                if ui.add(button).on_hover_text(tr("Whether the song's file has its SoundFonts in it, so that it plays the same anywhere")).clicked() {
                    asks.push(Ask::Keeping);
                }
            }
        });
        self.drag_track(ui, &shown, &tops, &mut asks);
        asks.into_iter().for_each(|ask| self.do_as_asked(ask));
    }

    fn do_as_asked(&mut self, ask: Ask) {
        match ask {
            Ask::Choose(t) => self.choose_track(t),
            Ask::Mute(t, on) => self.set_mute(t, on),
            Ask::Solo(t, on) => self.set_solo(t, on),
            Ask::Mix(t, level, pan, by) => {
                let more = self.more_of(by);
                self.set_mix(t, level, pan, more);
            }
            Ask::Instrument(t, instrument) => {
                self.choose_track(t);
                self.set_instrument(t, instrument);
            }
            Ask::Program(t, program) => {
                self.choose_track(t);
                self.set_program(t, program);
            }
            Ask::OwnSound(t, path) => {
                self.choose_track(t);
                self.use_sound_file(&path);
            }
            Ask::Sampled(t, pick) => {
                self.choose_track(t);
                self.use_samples(&pick);
            }
            Ask::Act(act) => self.acts.push(act),
            Ask::Rename(t) => self.ui.naming = Some((t, self.song.tracks[t].name(), false)),
            Ask::Move(from, to) => self.move_track(from, to),
            Ask::Split(t) => self.split_track(t),
            Ask::Remove(t) => self.remove_track(t),
            Ask::Add(drums) => self.add_track(drums),
            Ask::Keeping => self.keeping.open = true,
        }
    }

    /// Gives the chosen track a sound from a .limfm, which the song then keeps whole.
    pub fn use_sound_file(&mut self, path: &Path) {
        match file::load(path) {
            Ok(read) => {
                self.said = file::missing(&read).map(|words| (words, true));
                self.set_instrument(self.track, Instrument::Fm(Arc::new(FmSound { name: read.name, patch: read.patch, rest: read.rest })));
            }
            Err(why) => self.said = Some((why, true)),
        }
    }

    /// Lists a SoundFont's sounds in the menu from now on, and gives the chosen track the first that suits it.
    pub fn use_font(&mut self, path: PathBuf) {
        self.playing.fonts.forget_failures();
        self.font_coming = Some((path, Some(self.track)));
        self.look_at_font();
    }

    /// The tracks have moved, so the SoundFont that's being read isn't known to be for any of them.
    pub(in super::super) fn lose_track_coming(&mut self) {
        if let Some((_, track)) = &mut self.font_coming {
            *track = None;
        }
    }

    /// Whether the SoundFont that was picked has been read.
    pub(in super::super) fn look_at_font(&mut self) {
        let Some((path, track)) = self.font_coming.clone() else { return };
        let Some(read) = self.playing.fonts.get(&path, None) else { return };
        self.font_coming = None;
        match read {
            Ok(bank) => {
                self.font_chosen = Some(path.clone());
                let Some(track) = track else { return };
                let drums = self.is_drums(track);
                let sounds = bank.sounds();
                let Some(sound) = sounds.iter().find(|s| (s.bank == 128) == drums).or(sounds.first()) else {
                    self.said = Some((tr("That SoundFont has no sounds in it.").to_string(), true));
                    return;
                };
                let font = FontSound { path: path.clone(), bank: sound.bank, program: sound.program, name: sound.name.clone() };
                self.said = Some((tf!("{} plays this track now. Its other sounds are in the instrument menu, under SoundFont.", font.name), false));
                self.set_instrument(track, Instrument::Font(Arc::new(font)));
            }
            Err(why) => self.said = Some((why, true)),
        }
    }

    /// What's shown of a track's instrument.
    pub(in super::super) fn instrument_words(&self, t: usize) -> String {
        let track = &self.song.tracks[t];
        let program = track.program().map_or(0, |p| p.3);
        let words = words(&track.setup.instrument, self.is_drums(t), program);
        let coming = self.font_coming.as_ref().filter(|(_, track)| *track == Some(t)).map(|(path, _)| path);
        if let Some(path) = coming {
            return tf!("Loading {}\u{2026}", file_name(path));
        }
        let fonts = &self.playing.fonts;
        let reading = match &track.setup.instrument {
            Instrument::Font(sound) => fonts.is_reading(&sound.path),
            Instrument::Song => fonts.for_programs().is_some_and(|path| fonts.is_reading(&path)),
            _ => false,
        };
        if reading { tf!("Loading: {}", words) } else { words }
    }

    /// Dragging a track by its number to another's place.
    fn drag_track(&mut self, ui: &Ui, shown: &[usize], rows: &[egui::Rect], asks: &mut Vec<Ask>) {
        let Some(from) = self.ui.moving else { return };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let Some(to) = rows.iter().position(|r| at.y < r.bottom() + 2.0).or(rows.len().checked_sub(1)) else { return };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if shown[to] != from {
            let y = if shown[to] > from { rows[to].bottom() + 2.0 } else { rows[to].top() - 2.0 };
            ui.painter().hline(rows[to].x_range(), y, Stroke::new(2.0, theme::accent()));
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.ui.moving = None;
            asks.push(Ask::Move(from, shown[to]));
        }
    }

    fn track_row(&mut self, ui: &mut Ui, t: usize, place: usize, shown: &[usize], asks: &mut Vec<Ask>) -> egui::Rect {
        let chosen = t == self.track;
        let (mute, solo) = (self.song.tracks[t].mute, self.song.tracks[t].solo);
        let others_alone = !solo && self.song.tracks.iter().any(|t| t.solo);
        let heard = !mute && !others_alone;
        let frame = egui::Frame::new().fill(if chosen { theme::selected() } else { theme::window() }).stroke(Stroke::new(1.0, if chosen { theme::accent() } else { theme::border() })).corner_radius(4.0).inner_margin(egui::Margin::symmetric(5, 4));
        let back = ui.interact(ui.available_rect_before_wrap().intersect(self.ui.rows.get(&t).copied().unwrap_or(egui::Rect::NOTHING)), ui.make_persistent_id(("roll-track", t)), Sense::click());
        let response = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            ui.horizontal(|ui| {
                // Its number, on its colour: the handle it's moved by.
                let (rect, handle) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click_and_drag());
                let ink = colour(t);
                ui.painter().rect_filled(rect, 3.0, if heard { ink } else { theme::mix(theme::window(), ink, 0.35) });
                let on = if ink.r() as u32 * 3 + ink.g() as u32 * 6 + ink.b() as u32 > 1400 { egui::Color32::BLACK } else { egui::Color32::WHITE };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, place + 1, egui::FontId::proportional(11.5), on);
                if handle.drag_started() && shown.len() > 1 {
                    self.ui.moving = Some(t);
                }
                if handle.clicked() {
                    asks.push(Ask::Choose(t));
                }
                handle.on_hover_cursor(CursorIcon::Grab).on_hover_text(tr("Drag to move it up or down the list"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    fit::menu_button(ui, "\u{22EE}", |ui| self.track_menu(ui, t, place, shown, asks)).response.on_hover_text(tr("More for this track"));
                    let mut letter = |on: bool, words: &str, tip: &str, fill| {
                        let text = RichText::new(words).size(11.5).strong();
                        let button = if on { Button::new(text.color(egui::Color32::BLACK)).fill(fill) } else { Button::new(text.color(theme::text_dim())) };
                        ui.add(button.min_size(vec2(19.0, 18.0))).on_hover_text(tip).clicked()
                    };
                    if letter(solo, tr("S"), tr("Solo: only this track is heard, and others with S"), egui::Color32::from_rgb(0xE8, 0xC0, 0x3A)) {
                        asks.push(Ask::Solo(t, !solo));
                    }
                    if letter(mute, tr("M"), tr("Mute: this track isn't heard"), egui::Color32::from_rgb(0xE0, 0x7A, 0x5A)) {
                        asks.push(Ask::Mute(t, !mute));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.track_name_box(ui, t, heard, asks));
                });
            });
            let words = self.instrument_words(t);
            let button = Button::new(RichText::new(tf!("{} \u{25BE}", words)).size(12.0)).truncate().min_size(vec2(ui.available_width(), 20.0));
            let button = ui.add_sized(vec2(ui.available_width(), 20.0), button).on_hover_text(tf!("What plays this track: {}", words));
            if chosen && std::mem::take(&mut self.ui.open_menu) {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
            }
            fit::popup_menu(&button, |ui| self.instrument_menu(ui, t, asks));
            if chosen {
                self.level_and_pan(ui, t, asks);
            }
        });
        let rect = response.response.rect;
        self.ui.rows.insert(t, rect);
        if back.clicked() {
            asks.push(Ask::Choose(t));
        }
        rect
    }

    fn track_name_box(&mut self, ui: &mut Ui, t: usize, heard: bool, asks: &mut Vec<Ask>) {
        if let Some((naming, text, focused)) = &mut self.ui.naming
            && *naming == t
        {
            let response = ui.add(TextEdit::singleline(text).desired_width(ui.available_width()));
            if !std::mem::replace(focused, true) {
                response.request_focus();
            }
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            if response.lost_focus() || cancelled {
                let text = text.clone();
                self.ui.naming = None;
                if !cancelled {
                    self.rename_track(t, &text);
                }
            }
            return;
        }
        let name = self.track_name(t);
        let text = RichText::new(&name).size(13.0).color(if heard { theme::strong_text() } else { theme::text_faint() });
        let response = ui.add(egui::Label::new(text).truncate().selectable(false).sense(Sense::click())).on_hover_text(tf!("{}. Double-click to name it", name));
        if response.double_clicked() {
            asks.push(Ask::Rename(t));
        } else if response.clicked() {
            asks.push(Ask::Choose(t));
        }
    }

    fn level_and_pan(&mut self, ui: &mut Ui, t: usize, asks: &mut Vec<Ask>) {
        let Setup { level, pan, .. } = self.song.tracks[t].setup;
        let wide = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut slider = |value: f32, range: std::ops::RangeInclusive<f32>, usual: f32, name: &str, words: String, tip: String| {
                let mut new = value;
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.spacing_mut().slider_width = wide;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(10.5).color(theme::text_dim()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(words).size(10.5).color(theme::text_dim())));
                    });
                    let response = ui.add(egui::Slider::new(&mut new, range).show_value(false)).on_hover_text(tip);
                    if response.double_clicked() {
                        new = usual;
                    }
                    (new != value).then_some((new, response.id))
                })
                .inner
            };
            let percent = tf!("{}%", (level * 100.0).round());
            if let Some((new, by)) = slider(level, 0.0..=LOUDEST, 1.0, tr("Level"), percent, tr("How loud the track is. Double-click for 100%").to_string()) {
                asks.push(Ask::Mix(t, (new * 100.0).round() / 100.0, pan, by));
            }
            let side = (pan * 100.0).round();
            let words = if side == 0.0 { tr("Middle").to_string() } else if side < 0.0 { tf!("Left {}", -side) } else { tf!("Right {}", side) };
            if let Some((new, by)) = slider(pan, -1.0..=1.0, 0.0, tr("Pan"), words, tr("Where the track is, left to right. Double-click for the middle").to_string()) {
                asks.push(Ask::Mix(t, level, (new * 100.0).round() / 100.0, by));
            }
        });
    }

    fn track_menu(&self, ui: &mut Ui, t: usize, place: usize, shown: &[usize], asks: &mut Vec<Ask>) {
        let mut item = |on: bool, words: &str, ask: Ask| {
            if ui.add_enabled(on, Button::new(words)).clicked() {
                asks.push(ask);
                ui.close();
            }
        };
        item(true, tr("Rename\u{2026}"), Ask::Rename(t));
        item(place > 0, tr("Move up"), Ask::Move(t, shown[place.saturating_sub(1)]));
        item(place + 1 < shown.len(), tr("Move down"), Ask::Move(t, shown[(place + 1).min(shown.len() - 1)]));
        item(self.song.tracks[t].channels().count_ones() > 1, tr("Split into a track for each channel"), Ask::Split(t));
        item(shown.len() > 1, tr("Remove the track"), Ask::Remove(t));
    }

    /// Everything a track can be played with. The General MIDI sounds come first, as any program can play those.
    fn instrument_menu(&mut self, ui: &mut Ui, t: usize, asks: &mut Vec<Ask>) {
        ui.set_min_width(230.0);
        let now = self.song.tracks[t].setup.instrument.clone();
        let program = self.song.tracks[t].program().map(|p| p.3);
        let drums = self.song.tracks[t].channel() == Some(crate::midi_doc::tracks::DRUMS);
        let heading = |ui: &mut Ui, words: &str| ui.label(RichText::new(words).size(11.0).color(theme::text_dim()));
        let mut choose = |ui: &mut Ui, on: bool, words: &str, ask: Ask| {
            if ui.selectable_label(on, words).clicked() {
                asks.push(ask);
                ui.close();
            }
        };
        heading(ui, tr("Kept in a MIDI file"));
        if drums {
            choose(ui, now == Instrument::Song, tr("Drum kit"), Ask::Instrument(t, Instrument::Song));
        } else {
            if now != Instrument::Song {
                choose(ui, false, tr("What the song asks for"), Ask::Instrument(t, Instrument::Song));
            }
            fit::menu_button(ui, tr("General MIDI"), |ui| {
                for family in 0..16u8 {
                    fit::menu_button(ui, family_name(family), |ui| {
                        for p in family * 8..family * 8 + 8 {
                            let on = now == Instrument::Song && program == Some(p);
                            choose(ui, on, &format!("{}  {}", p + 1, program_name(p)), Ask::Program(t, p));
                        }
                    });
                }
            });
        }
        ui.separator();
        heading(ui, tr("Kept in a Limoniter song (.limsong)"));
        fit::menu_button(ui, tr("Synthesizer"), |ui| {
            let patches = fm::sounds::patches();
            let named = |name: &str| matches!(&now, Instrument::Fm(sound) if sound.name == name);
            for synth in fm::patch::Synth::ALL {
                fit::menu_button(ui, crate::synth::settings::synth_name(synth), |ui| {
                    for i in fm::sounds::of(synth) {
                        let name = fm::sounds::ALL[i].name();
                        let new = FmSound { name: name.to_string(), patch: patches[i].clone(), rest: Vec::new() };
                        choose(ui, named(name), name, Ask::Instrument(t, Instrument::Fm(Arc::new(new))));
                    }
                });
            }
            self.library.look();
            for group in &self.library.groups {
                ui.separator();
                heading(ui, if group.name.is_empty() { tr("Yours") } else { &group.name });
                for (name, path) in &group.sounds {
                    choose(ui, named(name), name, Ask::OwnSound(t, path.clone()));
                }
            }
            ui.separator();
            choose(ui, false, tr("From a file\u{2026}"), Ask::Act(Act::OpenSound));
        });
        fit::menu_button(ui, tr("SoundFont"), |ui| self.font_menu(ui, t, drums, &now, &mut choose));
        fit::menu_button(ui, tr("Samples"), |ui| self.samples_menu(ui, t, &now, &mut choose));
        fit::menu_button(ui, tr("Made by Limoniter"), |ui| {
            for family in 0..16u8 {
                let on = matches!(now, Instrument::Made(p) if p >> 3 == family);
                choose(ui, on, family_name(family), Ask::Instrument(t, Instrument::Made(family * 8)));
            }
            ui.separator();
            choose(ui, now == Instrument::MadeDrums, tr("Drum kit"), Ask::Instrument(t, Instrument::MadeDrums));
        });
    }

    /// The sounds of the sample library by folder, and the instruments of the module last opened for them.
    fn samples_menu(&mut self, ui: &mut Ui, t: usize, now: &Instrument, choose: &mut impl FnMut(&mut Ui, bool, &str, Ask)) {
        let named = |name: &str| matches!(now, Instrument::Sampled(sound) if sound.name == name);
        self.samples.look();
        let heading = |ui: &mut Ui, words: &str| ui.label(RichText::new(words).size(11.0).color(theme::text_dim()));
        if let Some((name, _, instruments)) = &self.samples.module {
            heading(ui, name);
            list(ui, instruments, |ui, (n, name)| choose(ui, named(name), &format!("{n}  {name}"), Ask::Sampled(t, Pick::Module(*n))));
            ui.separator();
        }
        heading(ui, tr("Your sample library"));
        for (folder, sounds) in &self.samples.library {
            let mut all = |ui: &mut Ui| list(ui, sounds, |ui, (file, name)| choose(ui, named(name), name, Ask::Sampled(t, Pick::Library(file.clone()))));
            if folder.is_empty() { all(ui) } else { _ = fit::menu_button(ui, folder, all) }
        }
        if self.samples.library.is_empty() {
            ui.label(RichText::new(tr("Nothing yet")).color(theme::text_dim()));
        }
        ui.separator();
        choose(ui, false, tr("From a module or a sound file\u{2026}"), Ask::Act(Act::OpenSamples));
    }

    /// The sounds of the SoundFont this track has, or else of the one for MIDI files.
    fn font_menu(&mut self, ui: &mut Ui, t: usize, drums: bool, now: &Instrument, choose: &mut impl FnMut(&mut Ui, bool, &str, Ask)) {
        let path = match now {
            Instrument::Font(sound) => Some(sound.path.clone()),
            _ => self.font_chosen.clone().or_else(|| self.playing.fonts.for_programs()),
        };
        if let Some(path) = path {
            ui.label(RichText::new(file_name(&path)).size(11.0).color(theme::text_dim()));
            let folder = self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
            match self.playing.fonts.get(&path, folder.as_deref()) {
                None => _ = ui.label(tr("Loading\u{2026}")),
                Some(Err(why)) => _ = ui.label(RichText::new(why).color(theme::problem_mark())),
                Some(Ok(bank)) => {
                    // A track of drums most likely wants a kit, so those are first for it.
                    let mut sounds = bank.sounds();
                    sounds.sort_by_key(|s| ((s.bank == 128) != drums, s.bank, s.program));
                    // Several to a menu, so that none is longer than the screen.
                    for some in sounds.chunks(16) {
                        let title = if sounds.len() <= 16 { None } else { Some(tf!("{} to {}", some[0].name, some[some.len() - 1].name)) };
                        let mut list = |ui: &mut Ui| {
                            for sound in some {
                                let on = matches!(now, Instrument::Font(f) if f.path == path && (f.bank, f.program) == (sound.bank, sound.program));
                                let new = FontSound { path: path.clone(), bank: sound.bank, program: sound.program, name: sound.name.clone() };
                                choose(ui, on, &sound.name, Ask::Instrument(t, Instrument::Font(Arc::new(new))));
                            }
                        };
                        match title {
                            Some(title) => _ = fit::menu_button(ui, title, list),
                            None => list(ui),
                        }
                    }
                }
            }
            ui.separator();
        }
        choose(ui, false, tr("Choose a SoundFont\u{2026}"), Ask::Act(Act::ChooseFont));
        if let Some(path) = match now { Instrument::Font(sound) => Some(sound.path.clone()), _ => self.playing.fonts.for_programs() }
            && let Some(at) = self.playing.fonts.inside.fonts().iter().position(|k| k.about.path == path)
        {
            choose(ui, false, tr("Save this SoundFont as .sf2\u{2026}"), Ask::Act(Act::SaveFont(at)));
        }
        if self.plays_fonts() {
            choose(ui, false, tr("Keep SoundFonts in the song\u{2026}"), Ask::Keeping);
        }
    }
}
