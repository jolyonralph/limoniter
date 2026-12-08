//! The sound editor's Correct to a key box: the key and scale, how strongly and how fast the notes are pulled, how much
//! vibrato to keep, the pitch of A, guessing the key from the melody, and hearing it before it is applied. The pitch
//! view on the wave is in `sound_autotune_overlay.rs`; the sums are in `sound_autotune.rs`.

use crate::i18n::{tf, tr};
use crate::sound_autotune::{Frame, KeyGuess, Params, Scale, Track, analyse, guess_key, plan};
use crate::sound_pitch::note_names;
use eframe::egui::{self, Ui};
use std::sync::Mutex;

/// What the last correction used, offered again for the next (in memory, for the session).
static LAST: Mutex<Option<Params>> = Mutex::new(None);

pub fn last_used() -> Params {
    LAST.lock().ok().and_then(|l| *l).unwrap_or_default()
}

pub fn remember(p: Params) {
    if let Ok(mut l) = LAST.lock() {
        *l = Some(p);
    }
}

pub struct AutotuneBox {
    pub params: Params,
    /// The pitch found in the selection (frame 0 is the selection's start).
    pub track: Track,
    /// What the key guess said, as words.
    pub guess: Option<String>,
    cache: Option<(Params, Vec<Option<Frame>>)>,
}

/// What the box asks of the screen.
#[derive(Default)]
pub struct AutotuneAct {
    pub hear: bool,
}

impl AutotuneBox {
    /// Opens over a stretch of sound (its mix), finding the pitch in it.
    pub fn new(mono: &[f32], rate: f64, params: Params) -> AutotuneBox {
        let track = analyse(mono, rate, &mut |_| {});
        AutotuneBox { params, track, guess: None, cache: None }
    }

    /// Sets the key and scale from the melody's pitches.
    pub fn guess_key(&mut self) {
        match guess_key(&self.track, self.params.ref_hz) {
            Some(g) => {
                self.params.key = g.key;
                self.params.scale = g.scale();
                self.guess = Some(Self::say(&g));
            }
            None => self.guess = Some(tr("There is no pitch to go on.").to_string()),
        }
    }

    fn say(g: &KeyGuess) -> String {
        let how = if g.sure() > 0.75 {
            tr("quite sure")
        } else if g.sure() > 0.5 {
            tr("fairly sure")
        } else {
            tr("not very sure")
        };
        let relative = if g.minor {
            tf!("the relative major is {}", KeyGuess { key: (g.key + 3) % 12, minor: false, ..*g }.name())
        } else {
            tf!("the relative minor is {}", KeyGuess { key: (g.key + 9) % 12, minor: true, ..*g }.name())
        };
        tf!("The key looks like {} ({}, {:.0}%; {}).", g.name(), how, g.sure() * 100.0, relative)
    }

    /// The target and shift of each frame, as the box is set now.
    pub fn plan(&mut self) -> &[Option<Frame>] {
        if self.cache.as_ref().is_none_or(|(p, _)| *p != self.params) {
            self.cache = Some((self.params, plan(&self.track, &self.params)));
        }
        self.cache.as_ref().map_or(&[][..], |(_, f)| f.as_slice())
    }

    pub fn show(&mut self, ui: &mut Ui) -> AutotuneAct {
        let mut act = AutotuneAct::default();
        let names = note_names();
        ui.horizontal(|ui| {
            egui::ComboBox::from_label(tr("Key")).selected_text(names[self.params.key as usize % 12]).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut self.params.key, i as u8, *n);
                }
            });
            egui::ComboBox::from_label(tr("Scale")).selected_text(tr(self.params.scale.label())).show_ui(ui, |ui| {
                for s in Scale::ALL {
                    ui.selectable_value(&mut self.params.scale, s, tr(s.label()));
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.button(tr("Guess the key")).on_hover_text(tr("Sets the key from the pitches in the melody")).clicked() {
                self.guess_key();
            }
            if let Some(g) = &self.guess {
                ui.label(egui::RichText::new(g).small().weak());
            }
        });
        ui.separator();
        let mut strength = f64::from(self.params.strength) * 100.0;
        ui.horizontal(|ui| {
            ui.label(tr("Strength"));
            ui.add(egui::Slider::new(&mut strength, 0.0..=100.0).suffix(" %"));
        });
        self.params.strength = (strength / 100.0) as f32;
        ui.horizontal(|ui| {
            ui.label(tr("Speed"));
            ui.add(egui::Slider::new(&mut self.params.speed_ms, 0.0..=400.0).suffix(" ms"));
        });
        ui.label(egui::RichText::new(tr("0 ms snaps hard, like a robot; more is gentler.")).small().weak());
        ui.horizontal(|ui| {
            ui.label(tr("Keep vibrato narrower than"));
            ui.add(egui::DragValue::new(&mut self.params.keep_cents).range(0.0..=100.0).speed(0.5).suffix(format!(" {}", tr("cents"))));
        });
        ui.horizontal(|ui| {
            ui.label(tr("Reference: A ="));
            ui.add(egui::DragValue::new(&mut self.params.ref_hz).range(380.0..=480.0).speed(0.1).suffix(" Hz"));
            if ui.small_button("440").clicked() {
                self.params.ref_hz = 440.0;
            }
        });
        ui.separator();
        if ui.button(tr("Hear it")).on_hover_text(tr("Plays the selection corrected, before it is applied")).clicked() {
            act.hear = true;
        }
        ui.label(egui::RichText::new(tr("The pitch found is drawn on the wave, with the note it will be pulled to and the notes of the scale.")).small().weak());
        act
    }
}
