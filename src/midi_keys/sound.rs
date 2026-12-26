//! What the keys play in *Try it*: one of the FM synthesizer's sounds, one of the SoundFont's chosen for MIDI files, or
//! the plain tone.

use super::{BRIGHTNESS, CONTROLS, KEYS, Panel, SPACE};
use crate::engine::drums::Drums;
use crate::engine::instrument::{Part, Sine};
use crate::fm::{self, Fm, Quality};
use crate::i18n::{tf, tr};
use crate::midi_song::{Reading, load_apart};
use crate::soundfont::player::{self, Bank, Player};
use crate::theme;
use eframe::egui::{self, RichText, Ui};
use std::path::PathBuf;
use std::sync::Arc;

/// The SoundFont, once it's been wanted here.
pub(super) struct Font {
    path: PathBuf,
    /// Nothing if it couldn't be read.
    bank: Option<Arc<Bank>>,
    sounds: Vec<player::Sound>,
    /// It's still being read.
    reading: Option<Reading>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Keys {
    Plain,
    /// A sound of the FM synthesizer's, by its place among them.
    Fm(usize),
    /// A bank and program of the SoundFont.
    Font(u16, u8),
}

pub(super) struct Choice {
    /// Where the SoundFont chosen is.
    pub font_at: fn() -> Option<PathBuf>,
    pub font: Option<Font>,
    /// Until one is chosen, it's the SoundFont's first if there is one.
    chosen: Option<Keys>,
    /// One that's been picked, to be used once it's known that it can be read.
    coming: Option<(PathBuf, Reading)>,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice { font_at: || crate::midi_song::chosen().soundfont, font: None, chosen: None, coming: None }
    }
}

impl Choice {
    /// Reads the SoundFont if it hasn't been, or another has been chosen since. What's wrong with it, if it can't be.
    fn look(&mut self) -> Result<(), String> {
        let path = (self.font_at)();
        if self.font.as_ref().map(|f| &f.path) == path.as_ref() {
            return Ok(());
        }
        // Another's sounds aren't these.
        if self.font.take().is_some() && matches!(self.chosen, Some(Keys::Font(..))) {
            self.chosen = None;
        }
        let Some(path) = path else { return Ok(()) };
        let reading = load_apart(&path);
        self.font = Some(Font { path, bank: None, sounds: Vec::new(), reading: Some(reading) });
        self.read().unwrap_or(Ok(()))
    }

    /// What's come of reading the SoundFont, the first time it's asked once that's over.
    fn read(&mut self) -> Option<Result<(), String>> {
        let font = self.font.as_mut()?;
        let read = font.reading.as_ref()?.get()?.clone();
        font.reading = None;
        Some(read.map(|bank| {
            font.sounds = bank.sounds();
            font.bank = Some(bank);
        }))
    }

    /// The SoundFont that's still being read, if one is.
    pub(super) fn is_reading(&self) -> Option<&PathBuf> {
        self.coming.as_ref().map(|(path, _)| path).or_else(|| self.font.as_ref().filter(|f| f.reading.is_some()).map(|f| &f.path))
    }

    /// What the keys play, with the SoundFont as it was last read.
    pub fn now(&self) -> Keys {
        let sounds = self.font.as_ref().map_or(&[][..], |f| &f.sounds);
        match self.chosen {
            Some(Keys::Plain) => Keys::Plain,
            Some(Keys::Fm(sound)) if sound < fm::sounds::ALL.len() => Keys::Fm(sound),
            Some(Keys::Font(bank, program)) if sounds.iter().any(|s| (s.bank, s.program) == (bank, program)) => Keys::Font(bank, program),
            _ => sounds.first().map_or(Keys::Plain, |s| Keys::Font(s.bank, s.program)),
        }
    }

    pub fn name(&self) -> String {
        match (self.now(), &self.font) {
            (Keys::Font(bank, program), Some(font)) => font.sounds.iter().find(|s| (s.bank, s.program) == (bank, program)).map_or(String::new(), |s| s.name.clone()),
            (Keys::Fm(sound), _) => fm::sounds::ALL[sound].name().to_string(),
            _ => tr("A plain tone").to_string(),
        }
    }
}

impl Panel {
    fn look_at_font(&mut self) {
        if let Err(e) = self.keys.look() {
            self.trouble = Some(e);
        }
    }

    /// The engine's parts for what's chosen.
    pub(super) fn parts(&mut self) -> Vec<Part> {
        // A SoundFont may be big, so it's left alone while nothing of it is wanted.
        if !matches!(self.keys.now(), Keys::Fm(_)) {
            self.look_at_font();
        }
        let bank = self.keys.font.as_ref().and_then(|f| f.bank.clone());
        let keys = match (self.keys.now(), bank) {
            (Keys::Font(..), Some(bank)) => Part::new(Player::new(bank, false)),
            (Keys::Fm(_), _) => Part::new(Fm::new(fm::sounds::patches(), Quality::Live)),
            _ => Part::new(Sine::held()),
        };
        vec![keys, Part::new(Drums::new())]
    }

    /// Gives the engine the sound, and every control's value, which is then that sound's.
    pub(super) fn send_all(&mut self) {
        if let Some(sound) = &mut self.sound {
            match self.keys.now() {
                Keys::Font(bank, program) => sound.speakers.remote.control(KEYS, player::choose(bank, program)),
                Keys::Fm(one) => sound.speakers.remote.control(KEYS, fm::patch::choose(one)),
                Keys::Plain => true,
            };
        }
        for which in 0..CONTROLS.len() {
            self.send(which);
        }
    }

    /// Changes the sound, as it plays if it is.
    pub(super) fn choose(&mut self, keys: Option<Keys>) {
        let before = self.keys.now();
        self.keys.chosen = keys;
        self.use_sets();
        if let Keys::Fm(_) = self.keys.now() {
            // Each is heard first as it was made.
            self.values[BRIGHTNESS..=SPACE].fill(0.5);
            if let Keys::Fm(_) = before {
                // The same instrument: the notes sounding go on as they are.
                self.send_all();
                return;
            }
        }
        if self.sound.is_some() {
            let parts = self.parts();
            if let Some(sound) = &self.sound {
                sound.speakers.remote.set_parts(parts);
            }
            self.send_all();
        }
    }

    /// Asks for a SoundFont, for the keys and for MIDI files.
    fn choose_font_button(&mut self, ui: &mut Ui) {
        if ui.button(tr("Choose a SoundFont\u{2026}")).clicked()
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Choose a SoundFont")).add_filter("SoundFont", &["sf2"]).pick_file()
        {
            self.take_font(path);
        }
    }

    /// Whoever has just chosen a sound wants to hear it.
    fn hear_it(&mut self) {
        if self.sound.is_none() {
            self.try_it();
        }
    }

    /// Uses a SoundFont from now on, if it can be read.
    fn take_font(&mut self, path: PathBuf) {
        let reading = load_apart(&path);
        self.keys.coming = Some((path, reading));
        self.look_at_reading();
    }

    /// Sees whether a SoundFont has been read, and has the keys play it if so.
    pub(super) fn look_at_reading(&mut self) {
        if let Some(read) = self.keys.read() {
            if let Err(e) = read {
                self.trouble = Some(e);
            }
            if self.sound.is_some() {
                self.choose(self.keys.chosen);
            } else {
                self.use_sets();
            }
        }
        let Some((path, read)) = self.keys.coming.as_ref().and_then(|(path, reading)| Some((path.clone(), reading.get()?.clone()))) else { return };
        self.keys.coming = None;
        match read {
            Ok(_) => {
                self.trouble = None;
                crate::midi_song::choose(crate::midi_song::Choices { soundfont: Some(path), ..crate::midi_song::chosen() });
                self.hear_it();
            }
            Err(e) => self.trouble = Some(e),
        }
    }

    /// What the keys play, and the SoundFont it's from.
    pub(super) fn draw_sound(&mut self, ui: &mut Ui) {
        self.look_at_reading();
        if let Some(path) = self.keys.is_reading() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tf!("Loading {}\u{2026} Its sounds come in when it's ready.", name));
            });
        }
        let path = (self.keys.font_at)();
        let read = self.keys.font.as_ref().map(|f| &f.path) == path.as_ref();
        let wanted = !matches!(self.keys.now(), Keys::Fm(_));
        if !read && wanted && self.sound.is_some() {
            // Another has been chosen, or none, while this one's played.
            self.choose(self.keys.chosen);
        } else if !read && self.keys.font.is_some() {
            self.look_at_font();
            self.use_sets();
        }
        let mut keys = self.keys.now();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("The keys play"));
            // It may be big, so it's read only when it's wanted.
            let shown = if path.is_none() || self.keys.font.is_some() || self.keys.chosen.is_some() { self.keys.name() } else { tr("The SoundFont's first sound").to_string() };
            egui::ComboBox::from_id_salt("midi-keys-sound").width(220.0).height(360.0).selected_text(shown).show_ui(ui, |ui| {
                self.look_at_font();
                keys = self.keys.now();
                ui.selectable_value(&mut keys, Keys::Plain, tr("A plain tone"));
                let heading = |ui: &mut Ui, words: &str| {
                    ui.add_space(4.0);
                    ui.label(RichText::new(words).color(theme::text_dim()));
                };
                for (synth, words) in [(fm::patch::Synth::Fm, tr("FM synthesizer")), (fm::patch::Synth::Analogue, tr("Analogue synthesizer"))] {
                    heading(ui, words);
                    for i in fm::sounds::of(synth) {
                        ui.selectable_value(&mut keys, Keys::Fm(i), fm::sounds::ALL[i].name());
                    }
                }
                if self.keys.font.as_ref().is_some_and(|f| !f.sounds.is_empty()) {
                    heading(ui, tr("SoundFont"));
                }
                for s in self.keys.font.iter().flat_map(|f| &f.sounds) {
                    let number = s.program + 1;
                    let place = match s.bank {
                        0 => number.to_string(),
                        128 => tf!("drum kit {}", number),
                        bank => tf!("{}, bank {}", number, bank),
                    };
                    ui.selectable_value(&mut keys, Keys::Font(s.bank, s.program), format!("{} ({place})", s.name));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            self.choose_font_button(ui);
            let Some(path) = &path else {
                ui.label(RichText::new(tr("Gives the keys real instruments. MIDI files play with them too.")).color(theme::text_dim()));
                return;
            };
            if ui.button(tr("No SoundFont")).on_hover_text(tr("The keys have the plain tone and the FM synthesizer, and Limoniter makes the instruments for MIDI files")).clicked() {
                crate::midi_song::choose(crate::midi_song::Choices { soundfont: None, ..crate::midi_song::chosen() });
            }
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(tf!("SoundFont: {}", name)).color(theme::text_dim()));
        });
        if keys != self.keys.now() {
            self.choose(Some(keys));
            self.hear_it();
        }
    }
}
