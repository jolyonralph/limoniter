//! The Import options of a MIDI file's preview: the target (which sets the tracks), rows to a beat, how strongly notes
//! are moved to the rows, which MIDI channels are taken, and the SoundFont instruments come from. The choices are
//! remembered (`midi_song`), and the song is made again as they change. And beside it, while a song plays as it's
//! written, its tracks, to switch off or hear alone.

use super::{Limoniter, theme};
use crate::i18n::tr;
use crate::midi_arrange::Target;
use crate::midi_song::{self, Choices};
use eframe::egui::{self, RichText, Ui};

/// The channels a file plays on, found once for each version of it.
#[derive(Default)]
pub struct Seen {
    key: (u64, u64),
    channels: Vec<(u8, usize)>,
}

const ROWS: [u8; 9] = [0, 2, 3, 4, 6, 8, 12, 16, 24];

fn rows_label(rows: u8) -> String {
    if rows == 0 { tr("Chosen by the music").to_string() } else { crate::i18n::tf!("{} rows to a beat", rows) }
}

impl Limoniter {
    /// Whether the file in front is a MIDI file.
    pub(super) fn front_is_midi(&self) -> bool {
        let doc = &self.docs[self.active];
        crate::midi_file::named_as_midi(&doc.name()) || (doc.hex_mode && crate::midi_file::looks_like(&doc.hex.read(0, 16)))
    }

    /// The tracks of the MIDI song that's playing: each can be switched off, or heard alone.
    pub(super) fn midi_tracks_button(&mut self, ui: &mut Ui) {
        let Some(music) = &mut self.music else { return };
        let Some(mut rows) = music.midi_rows() else { return };
        let before = rows.clone();
        crate::fit::menu_button_kept_open(ui, tr("Tracks"), |ui| {
            egui::Grid::new("midi-tracks").num_columns(3).show(ui, |ui| {
                for row in &mut rows {
                    ui.label(&row.name);
                    ui.checkbox(&mut row.mute, tr("Mute"));
                    ui.checkbox(&mut row.solo, tr("Solo"));
                    ui.end_row();
                }
            });
        })
        .response
        .on_hover_text(tr("Switch tracks off, or hear some alone"));
        if rows != before {
            music.set_midi_rows(rows);
        }
    }

    /// The Import options menu, beside Play, for a MIDI file.
    pub(super) fn midi_options_button(&mut self, ui: &mut Ui) {
        if !self.front_is_midi() {
            return;
        }
        if ui.button(tr("Edit in the piano roll")).on_hover_text(tr("See and change its notes, tracks and instruments, and hear it as you work")).clicked() {
            self.pending_command = Some(super::Command::EditInRoll);
        }
        let key = {
            let doc = &self.docs[self.active];
            (doc.id, if doc.hex_mode { doc.hex.version() } else { doc.text.version() })
        };
        if self.midi_seen.key != key || self.midi_seen.channels.is_empty() {
            let bytes = self.front_bytes();
            self.midi_seen = Seen { key, channels: midi_song::channel_summary(&bytes) };
        }
        let before = midi_song::chosen();
        let mut c = before.clone();
        let seen = self.midi_seen.channels.clone();
        crate::fit::menu_button_kept_open(ui, tr("Import options\u{2026}"), |ui| {
            ui.label(RichText::new(tr("The tracker opens a MIDI file as a module, made with these choices. The channels and instruments are for Play too.")).color(theme::text_faint()));
            ui.separator();
            ui.label(tr("Play"));
            ui.radio_value(&mut c.as_module, false, tr("The MIDI file as it's written")).on_hover_text(tr("Every note at its exact time and for its exact length, with nothing left out"));
            ui.radio_value(&mut c.as_module, true, tr("The module it's made into")).on_hover_text(tr("What the tracker would open, with its patterns shown as they play"));
            ui.separator();
            ui.label(tr("Made for"));
            for t in Target::ALL {
                ui.radio_value(&mut c.options.target, t, tr(t.label()));
            }
            ui.separator();
            egui::ComboBox::from_id_salt("midi-rows").selected_text(rows_label(c.options.rows_per_beat)).show_ui(ui, |ui| {
                for r in ROWS {
                    ui.selectable_value(&mut c.options.rows_per_beat, r, rows_label(r));
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr("Quantising"));
                let mut percent = (c.options.quantise * 100.0).round();
                if ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix("%")).on_hover_text(tr("100% puts every note on a row; less keeps some of how it was played, with note delays")).changed() {
                    c.options.quantise = percent / 100.0;
                }
            });
            ui.separator();
            ui.label(tr("MIDI channels"));
            ui.horizontal_wrapped(|ui| {
                for &(ch, notes) in &seen {
                    let mut on = c.options.channels & (1 << (ch - 1)) != 0;
                    let label = if ch == 10 { crate::i18n::tf!("{} (drums, {} notes)", ch, notes) } else { crate::i18n::tf!("{} ({} notes)", ch, notes) };
                    if ui.checkbox(&mut on, label).changed() {
                        c.options.channels = if on { c.options.channels | (1 << (ch - 1)) } else { c.options.channels & !(1 << (ch - 1)) };
                    }
                }
            });
            ui.separator();
            ui.label(tr("Instruments"));
            let font = c.soundfont.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(match &font {
                Some(name) => crate::i18n::tf!("SoundFont: {}", name),
                None => tr("No SoundFont: Limoniter makes the instruments").to_string(),
            }).color(theme::text_dim()));
            ui.horizontal(|ui| {
                if ui.button(tr("Choose a SoundFont\u{2026}")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Choose a SoundFont")).add_filter("SoundFont", &["sf2"]).pick_file()
                {
                    c.soundfont = Some(path);
                }
                if ui.add_enabled(font.is_some(), egui::Button::new(tr("No SoundFont"))).clicked() {
                    c.soundfont = None;
                }
            });
        });
        if c != before {
            midi_song::choose(Choices { ..c });
            // The song is made again, and what was playing stops.
            self.preview_of = None;
            let id = self.docs[self.active].id;
            if self.music.as_ref().is_some_and(|m| m.is_for(id)) {
                self.music = None;
            }
        }
    }
}
