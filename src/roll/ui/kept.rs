//! The window that asks whether the song's SoundFonts are to be kept in its file, and the line that shows how far saving
//! such a song has come.

use super::super::RollTab;
use crate::i18n::{tf, tr};
use crate::midi_doc::inside::file_name;
use crate::midi_doc::setup::Keep;
use crate::roll::keeping::About;
use crate::{fit, theme};
use eframe::egui::{self, Button, Context, Key, RichText, Ui, vec2};

/// How much of what a SoundFont says of itself is shown.
const COMMENT: usize = 900;

/// A size in words, in thousands as the file's folder gives it.
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => tf!("{} KB", bytes.div_ceil(1000)),
        1_000_000..10_000_000 => tf!("{} MB", format!("{:.1}", bytes as f64 / 1e6)),
        10_000_000..1_000_000_000 => tf!("{} MB", (bytes as f64 / 1e6).round()),
        _ => tf!("{} GB", format!("{:.2}", bytes as f64 / 1e9)),
    }
}

impl RollTab {
    pub(super) fn saving_bar(&mut self, ui: &mut Ui) {
        let Some((words, progress)) = self.saving_words() else { return };
        egui::Frame::new().fill(theme::selected()).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(words).color(theme::strong_text()));
                ui.add(egui::ProgressBar::new(progress).desired_width(200.0).show_percentage());
                if ui.button(tr("Cancel")).clicked() {
                    self.stop_saving();
                }
            });
        });
    }

    pub(super) fn keeping_window(&mut self, ctx: &Context) {
        if !self.keeping.open {
            self.forget_sizes();
            return;
        }
        let sizes = self.sizes();
        let (mut open, mut save) = (true, None);
        let mut keep = self.keep();
        fit::Dialog::new(tr("SoundFonts in the song")).open(&mut open).collapsible(false).resizable(false).default_width(470.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.label(tr("Keep SoundFonts in the song, so that it plays the same where nobody has them:"));
            ui.add_space(4.0);
            for (i, one) in Keep::ALL.into_iter().enumerate() {
                let (words, tip) = match one {
                    Keep::No => (tr("No"), tr("The song names each by where it is, and finds it there")),
                    Keep::Used => (tr("Only the sounds it uses"), tr("Every sound the song plays comes out the same. Its other sounds aren't there to choose from")),
                    Keep::Whole => (tr("Whole SoundFonts"), tr("They can be saved as files again, just as they were")),
                };
                ui.horizontal(|ui| {
                    ui.radio_value(&mut keep, one, words).on_hover_text(tip);
                    let (size, colour) = match &sizes.of[i] {
                        None => (tr("working it out\u{2026}").to_string(), theme::text_faint()),
                        Some(Ok((size, true))) => (size_words(*size), theme::text_dim()),
                        Some(Ok((size, false))) => (tf!("about {}", size_words(*size)), theme::text_dim()),
                        Some(Err(why)) => (why.clone(), theme::problem_mark()),
                    };
                    ui.add(egui::Label::new(RichText::new(size).color(colour)).truncate());
                });
            }
            ui.add_space(6.0);
            ui.separator();
            for font in &sizes.fonts {
                about(ui, font);
                if font.came && ui.add_enabled(!self.is_saving(), Button::new(tr("Save this SoundFont as .sf2\u{2026}"))).clicked() {
                    save = self.playing.fonts.inside.fonts().iter().position(|k| k.about.path == font.path);
                }
                ui.add_space(4.0);
            }
            ui.separator();
            ui.label(RichText::new(tr("A SoundFont that somebody else made may have terms about passing it on. Look at what it says above, or where it came from, before giving the song to anyone with it inside.")).color(theme::text_dim()));
            ui.add_space(4.0);
            if ui.add(Button::new(tr("Done")).min_size(vec2(80.0, 26.0))).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.keeping.open = false;
            }
        });
        self.keeping.open &= open;
        self.set_keep(keep);
        self.acts.extend(save.map(super::Act::SaveFont));
    }
}

fn about(ui: &mut Ui, font: &About) {
    ui.add(egui::Label::new(RichText::new(file_name(&font.path)).strong()).truncate()).on_hover_text(font.path.to_string_lossy());
    let place = match (font.kept, font.here) {
        (None, false) if font.came => tr("It came in the song, and it's nowhere else on this computer."),
        (Some(true), _) => tr("It's in the song's file."),
        (Some(false), true) => tr("Some of its sounds are in the song's file, and the whole of it is on this computer."),
        (Some(false), false) => tr("Some of its sounds are in the song's file. The rest of it isn't here."),
        (None, true) => tr("It's on this computer, and not in the song's file."),
        (None, false) => tr("It isn't on this computer, so it can't be kept in the song."),
    };
    let missing = font.kept.is_none() && !font.here && !font.came;
    ui.label(RichText::new(tf!("{} Sounds of it the song uses: {}.", place, font.sounds)).color(if missing { theme::problem_mark() } else { theme::text_dim() }));
    let words = &font.words;
    if !words.copyright.is_empty() {
        ui.label(tf!("Copyright: {}", words.copyright));
    }
    if !words.author.is_empty() {
        ui.label(tf!("Made by: {}", words.author));
    }
    if !words.comment.is_empty() {
        let short: String = words.comment.chars().take(COMMENT).collect();
        let short = if short.len() < words.comment.len() { format!("{short}\u{2026}") } else { short };
        egui::ScrollArea::vertical().id_salt(&font.path).max_height(90.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(short).size(12.0));
        });
    }
    if words.copyright.is_empty() && words.comment.is_empty() && !missing {
        ui.label(RichText::new(tr("It says nothing of its copyright.")).color(theme::text_dim()));
    }
}
