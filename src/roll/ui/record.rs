//! The record button, the menu of how it's recorded, and the choosing of takes.

use super::super::RollTab;
use super::super::record::choices::{MOST_LATER, Metronome};
use super::super::time::Snap;
use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, Button, Color32, RichText, Ui, vec2};

impl RollTab {
    pub(super) fn record_buttons(&mut self, ui: &mut Ui) {
        let on = self.is_recording();
        ui.spacing_mut().item_spacing.x = 1.0;
        let sign = RichText::new("\u{23FA}").size(15.0).color(if on { Color32::WHITE } else { theme::problem_mark() });
        let button = Button::new(sign).min_size(vec2(32.0, 26.0));
        let button = if on { button.fill(recording()) } else { button };
        let tip = if on { tr("Stop recording, and play on (Shift+Space)").to_string() } else { tf!("Record what you play on {} (Shift+Space)", self.track_name(self.track)) };
        if ui.add(button).on_hover_text(tip).clicked() {
            self.record_or_not();
        }
        crate::fit::menu_button_kept_open(ui, "\u{23F7}", |ui| self.record_menu(ui)).response.on_hover_text(tr("How it's recorded"));
        ui.spacing_mut().item_spacing.x = 6.0;
    }

    fn record_menu(&mut self, ui: &mut Ui) {
        let mut c = self.record.choices.clone();
        ui.set_min_width(330.0);
        if ui.add_enabled(self.has_played(), Button::new(tr("Keep what I just played")).shortcut_text("Shift+Enter")).on_hover_text(tr("Puts it in the chosen track: where it was played, if the song was playing, or else from here")).clicked() {
            self.keep_played();
            ui.close();
        }
        ui.separator();
        // A slider and a number are hard to make out on a menu's own colour.
        let seen = theme::text_dim().gamma_multiply(0.35);
        let idle = &mut ui.visuals_mut().widgets.inactive;
        (idle.bg_fill, idle.weak_bg_fill) = (seen, seen);
        let row = |ui: &mut Ui, name: &str, choices: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(vec2(96.0, 20.0), left, |ui| {
                    ui.set_min_width(96.0);
                    ui.label(RichText::new(name).color(theme::text_dim()));
                });
                choices(ui);
            });
        };
        row(ui, tr("Count-in"), &mut |ui| {
            for (bars, words) in [(0, tr("None")), (1, tr("1 bar")), (2, tr("2 bars"))] {
                ui.selectable_value(&mut c.count_in, bars, words);
            }
        });
        row(ui, tr("Metronome"), &mut |ui| {
            for when in Metronome::ALL {
                ui.selectable_value(&mut c.metronome, when, when.words());
            }
        });
        row(ui, tr("How loud"), &mut |ui| {
            let mut loud = c.click * 100.0;
            if ui.add(egui::Slider::new(&mut loud, 0.0..=150.0).show_value(false)).on_hover_text(tr("The metronome and the count-in. Neither is ever in a file you export")).changed() {
                c.click = loud.round() / 100.0;
            }
        });
        ui.separator();
        row(ui, tr("New notes"), &mut |ui| {
            ui.selectable_value(&mut c.replace, false, tr("Are added")).on_hover_text(tr("To the notes that are there"));
            ui.selectable_value(&mut c.replace, true, tr("Replace")).on_hover_text(tr("From the first you play to the last, the track's other notes are taken out"));
        });
        row(ui, tr("Round a loop"), &mut |ui| {
            ui.selectable_value(&mut c.takes, false, tr("Adds up")).on_hover_text(tr("Each time round is added to the last"));
            ui.selectable_value(&mut c.takes, true, tr("Takes")).on_hover_text(tr("Each time round begins again, and you choose between them afterwards"));
        });
        row(ui, tr("Quantise"), &mut |ui| {
            ui.selectable_value(&mut c.quantise, false, tr("No")).on_hover_text(tr("Notes stay exactly where you played them"));
            if self.snap != Snap::Off {
                ui.selectable_value(&mut c.quantise, true, tf!("To {}, as you record", self.snap.words())).on_hover_text(tr("Notes are moved to the snap that's chosen"));
            }
        });
        row(ui, tr("Timing"), &mut |ui| {
            ui.add(egui::DragValue::new(&mut c.later).range(-MOST_LATER..=MOST_LATER).suffix(tr(" ms"))).on_hover_text(tr("If what you record always sounds late, try a number under 0, or if it's early, one over it. The speakers' own delay is allowed for already"));
        });
        self.choose_recording(c);
    }

    /// Which take is in the song, once there are some.
    pub(super) fn takes_bar(&mut self, ui: &mut Ui) {
        if self.is_recording() {
            return;
        }
        let Some((count, now)) = self.takes() else { return };
        egui::Frame::new().fill(theme::ribbon()).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Take")).color(theme::strong_text()));
                for take in 0..count {
                    let button = Button::selectable(now == Some(take), (take + 1).to_string()).frame_when_inactive(true).min_size(vec2(26.0, 22.0));
                    if ui.add(button).on_hover_text(tr("Puts this take in the song in place of the other")).clicked() {
                        self.choose_take(take);
                    }
                }
                if ui.button(tr("Done")).on_hover_text(tr("Keeps the one that's chosen, and forgets the others")).clicked() {
                    self.forget_takes();
                }
            });
        });
    }
}

/// A red that white can be read on, in either theme.
fn recording() -> Color32 {
    Color32::from_rgb(196, 43, 43)
}
