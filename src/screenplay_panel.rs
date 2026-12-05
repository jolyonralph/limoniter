//! The scene navigator and the characters' list of a screenplay in Fountain, shown in the Functions panel in place of
//! the functions: the scenes (with the sections and synopses between them) each a click from its place, and who speaks,
//! with their lines and words, a click on a name showing their scenes.

use crate::fountain::{self, Entry, Place, Speaker};
use crate::panels::{Action, DocView};
use crate::theme;
use eframe::egui::{self, RichText, Ui};

/// How long typing has to stop before the script is read again.
const PAUSE_SECONDS: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Scenes,
    Characters,
}

#[derive(Default)]
pub struct State {
    /// The document and version the lists are for.
    key: Option<(u64, u64)>,
    read_at: f64,
    places: Vec<Place>,
    speakers: Vec<Speaker>,
    /// Each scene's page and length (`p. 3, 5/8`), by its heading's line.
    lengths: Vec<(usize, String)>,
    /// The paper and breaks the lengths are counted with (Settings, Printing).
    pub options: crate::screenplay_pages::Options,
    options_read: Option<crate::screenplay_pages::Options>,
    tab: Tab,
    /// The character whose scenes are shown.
    chosen: Option<String>,
    filter: String,
}

impl State {
    /// Shows the characters, or the scenes (Tools, Screenplay).
    pub fn show_tab(&mut self, characters: bool) {
        self.tab = if characters { Tab::Characters } else { Tab::Scenes };
    }

    fn refresh(&mut self, doc: &DocView<'_>, now: f64) {
        let key = (doc.id, doc.text.version());
        if self.key == Some(key) && self.options_read == Some(self.options) {
            return;
        }
        // The same file being typed in waits for a pause; another one shows straight away.
        if self.key.is_some_and(|(id, _)| id == doc.id) && self.key != Some(key) && now - self.read_at < PAUSE_SECONDS {
            return;
        }
        let text = doc.text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n");
        let script = crate::screenplay::parse(&text);
        self.places = fountain::navigator(&script);
        self.speakers = fountain::speakers(&script);
        self.lengths = crate::screenplay_pages::scene_spans(&script, &self.options)
            .iter()
            .map(|span| (span.line, crate::i18n::tf!("p. {}, {}", span.page, span.length_text())))
            .collect();
        self.options_read = Some(self.options);
        self.key = Some(key);
        self.read_at = now;
    }
}

/// The panel's contents, for a Fountain document that isn't in hex and isn't too large to read.
pub fn show(ui: &mut Ui, state: &mut State, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    let now = ui.input(|i| i.time);
    state.refresh(doc, now);
    if state.key != Some((doc.id, doc.text.version())) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.tab, Tab::Scenes, crate::i18n::tr("Scenes"));
        ui.selectable_value(&mut state.tab, Tab::Characters, crate::i18n::tr("Characters"));
    });
    ui.add_space(2.0);
    match state.tab {
        Tab::Scenes => scenes(ui, state, actions),
        Tab::Characters => characters(ui, state, actions),
    }
}

fn scenes(ui: &mut Ui, state: &mut State, actions: &mut Vec<Action>) {
    ui.add(egui::TextEdit::singleline(&mut state.filter).hint_text(crate::i18n::tr("Filter")).desired_width(f32::INFINITY));
    ui.add_space(2.0);
    let filter = state.filter.to_lowercase();
    let shown: Vec<&Place> = state.places.iter().filter(|p| filter.is_empty() || p.text.to_lowercase().contains(&filter)).collect();
    if shown.is_empty() {
        let empty = if state.places.is_empty() { crate::i18n::tr("No scenes yet. A scene heading starts with INT. or EXT.") } else { crate::i18n::tr("Nothing matches.") };
        ui.label(RichText::new(empty).color(theme::text_faint()).size(12.5));
        return;
    }
    let row = ui.text_style_height(&egui::TextStyle::Body) + 3.0;
    egui::ScrollArea::vertical().id_salt("screenplay-scenes").auto_shrink([false, false]).show_rows(ui, row, shown.len(), |ui, range| {
        for place in &shown[range] {
            ui.horizontal(|ui| {
                let (text, indent) = match place.entry {
                    Entry::Section(depth) => (RichText::new(&place.text).strong().size(12.5), 0.0 + 8.0 * (depth as f32 - 1.0)),
                    Entry::Scene => (RichText::new(format!("{}  {}", place.number.as_deref().unwrap_or(""), place.text)).size(12.5), 10.0),
                    Entry::Synopsis => (RichText::new(&place.text).italics().size(12.0).color(theme::text_dim()), 22.0),
                };
                ui.add_space(indent);
                let length = (place.entry == Entry::Scene).then(|| state.lengths.iter().find(|(line, _)| *line == place.line)).flatten();
                if let Some((_, length)) = length {
                    // The length at the right, the heading truncated before it.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(length).size(11.5).color(theme::text_faint()));
                        let button = egui::Button::new(text.clone()).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(egui::vec2(ui.available_width(), 0.0));
                        if ui.add(button).on_hover_text(crate::i18n::tf!("Line {}", place.line + 1)).clicked() {
                            actions.push(Action::GoToLine(place.line));
                        }
                    });
                    return;
                }
                let button = egui::Button::new(text).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(egui::vec2(ui.available_width(), 0.0));
                if ui.vertical(|ui| ui.add(button)).inner.on_hover_text(crate::i18n::tf!("Line {}", place.line + 1)).clicked() {
                    actions.push(Action::GoToLine(place.line));
                }
            });
        }
    });
}

fn characters(ui: &mut Ui, state: &mut State, actions: &mut Vec<Action>) {
    if state.speakers.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Nobody speaks yet. A name in capitals with dialogue under it is a character.")).color(theme::text_faint()).size(12.5));
        return;
    }
    let State { speakers, chosen, .. } = state;
    egui::ScrollArea::vertical().id_salt("screenplay-characters").auto_shrink([false, false]).show(ui, |ui| {
        for speaker in speakers.iter() {
            let open = chosen.as_deref() == Some(speaker.name.as_str());
            let counts = crate::i18n::tf!("{} lines, {} words", speaker.lines, speaker.words);
            let button = egui::Button::new(RichText::new(format!("{}   {counts}", speaker.name)).size(12.5).strong()).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(egui::vec2(ui.available_width(), 0.0));
            if ui.add(button).clicked() {
                *chosen = if open { None } else { Some(speaker.name.clone()) };
            }
            if open {
                for (number, heading, line) in &speaker.scenes {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        let label = format!("{}  {heading}", number.as_deref().unwrap_or(""));
                        let button = egui::Button::new(RichText::new(label).size(12.0)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(egui::vec2(ui.available_width(), 0.0));
                        if ui.vertical(|ui| ui.add(button)).inner.on_hover_text(crate::i18n::tf!("Line {}", line + 1)).clicked() {
                            actions.push(Action::GoToLine(*line));
                        }
                    });
                }
            }
        }
    });
}

/// The characters as a list to copy: a name, its lines and its words on each row, with tabs between.
pub fn characters_text(speakers: &[Speaker]) -> String {
    speakers.iter().map(|s| format!("{}\t{}\t{}\n", s.name, s.lines, s.words)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_characters_copy_out_as_rows_with_tabs() {
        let script = crate::screenplay::parse("INT. A - DAY\n\nMARY\nOne two.\n\nTOM\nHi.\n");
        assert_eq!(characters_text(&fountain::speakers(&script)), "MARY\t1\t2\nTOM\t1\t1\n");
    }
}
