//! The window's side of the name maker (see `name_maker`): Words, Name maker. First names by sex and decade of birth,
//! surnames, full names and invented names; each can be copied, or put in the text at the cursor.

use super::*;
use crate::name_maker::{self as names, Book, Country, Kind, Rng, Sex, Style, Variety, Wanted};
use std::sync::Mutex;

struct Window {
    open: bool,
    wanted: Wanted,
    list: Vec<String>,
    rng: Option<Rng>,
    /// The choices changed, or "Make more" was pressed: a new list is made before the window is drawn.
    again: bool,
    /// A line under the list, for what the last copy or insert did.
    note: String,
}

impl Window {
    const fn new() -> Self {
        Window { open: false, wanted: Wanted { kind: Kind::Surname, sex: Sex::Either, decade: None, variety: Variety::Varied, style: Style::Soft, country: Country::UnitedStates, family: false, count: 10 }, list: Vec::new(), rng: None, again: true, note: String::new() }
    }
}

static WINDOW: Mutex<Window> = Mutex::new(Window::new());

/// The most names asked for at once.
const MOST: usize = 50;

impl Limoniter {
    pub(super) fn name_maker_command(&mut self) {
        let Ok(mut w) = WINDOW.lock() else { return };
        w.open = true;
        w.again = true;
        w.note.clear();
        let book = Book::packed();
        // The kind a person is likeliest to want, among those there's data for.
        if names::unavailable(book, &w.wanted).is_some() {
            w.wanted.kind = if book.has_first() { Kind::Full } else { Kind::Surname };
        }
    }

    /// Draws the name maker while it's open.
    pub(super) fn name_maker_window(&mut self, ctx: &egui::Context) {
        let Ok(mut w) = WINDOW.lock() else { return };
        if !w.open {
            return;
        }
        let book = Book::packed();
        let can_insert = self.docs.get(self.active).is_some_and(|d| !d.hex_mode && !d.placeholder && !d.text.read_only);
        let mut open = true;
        let (mut copy, mut insert): (Option<String>, Option<String>) = (None, None);
        let state = &mut *w;
        let before = state.wanted;
        let mut more = false;
        crate::fit::Dialog::new(crate::i18n::tr("Name maker")).open(&mut open).collapsible(false).resizable(true).default_size(egui::vec2(430.0, 560.0)).anchor(egui::Align2::RIGHT_TOP, [-40.0, 90.0]).show(ctx, |ui| {
            let wanted = &mut state.wanted;
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in [(Kind::First, "First names"), (Kind::Surname, "Surnames"), (Kind::Full, "Full names"), (Kind::Invented, "Invented names")] {
                    ui.selectable_value(&mut wanted.kind, kind, crate::i18n::tr(label));
                }
            });
            ui.separator();
            if matches!(wanted.kind, Kind::First | Kind::Full) {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("For:"));
                    for (sex, label) in [(Sex::Either, "Anyone"), (Sex::Female, "Women"), (Sex::Male, "Men")] {
                        ui.selectable_value(&mut wanted.sex, sex, crate::i18n::tr(label));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Country:"));
                    egui::ComboBox::from_id_salt("name-country").selected_text(crate::i18n::tr(wanted.country.label())).show_ui(ui, |ui| {
                        for country in Country::ALL {
                            ui.selectable_value(&mut wanted.country, country, crate::i18n::tr(country.label()));
                        }
                    });
                });
                // A decade the country has no names for would leave the list empty.
                let decades = book.decades(wanted.country);
                if wanted.decade.is_some_and(|d| !decades.contains(&d)) {
                    wanted.decade = None;
                }
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Born in the:"));
                    let shown = wanted.decade.map_or_else(|| crate::i18n::tr("any decade").to_string(), |d| format!("{d}s"));
                    egui::ComboBox::from_id_salt("name-decade").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut wanted.decade, None, crate::i18n::tr("any decade"));
                        for d in decades {
                            ui.selectable_value(&mut wanted.decade, Some(d), format!("{d}s"));
                        }
                    });
                });
            }
            if wanted.kind == Kind::Invented {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Sound:"));
                    egui::ComboBox::from_id_salt("name-style").selected_text(crate::i18n::tr(wanted.style.label())).show_ui(ui, |ui| {
                        for style in Style::ALL {
                            ui.selectable_value(&mut wanted.style, style, crate::i18n::tr(style.label()));
                        }
                    });
                    ui.checkbox(&mut wanted.family, crate::i18n::tr("with a family name"));
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Choose:"));
                    for (variety, label, tip) in [(Variety::Typical, "As people are named", "Common names come up most"), (Variety::Varied, "Varied", "Common names still come up more, but rarer ones often do"), (Variety::Even, "Any", "Every name as likely as any other")] {
                        ui.selectable_value(&mut wanted.variety, variety, crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(tip));
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("How many:"));
                ui.add(egui::DragValue::new(&mut wanted.count).range(1..=MOST));
                if ui.button(crate::i18n::tr("Make more")).clicked() {
                    more = true;
                }
            });
            ui.separator();
            if let Some(reason) = names::unavailable(book, wanted) {
                ui.label(egui::RichText::new(crate::i18n::tr(reason)).color(theme::rainbow_mistake()));
                if !book.has_first() {
                    ui.label(egui::RichText::new(crate::i18n::tr("The Social Security Administration's list wasn't available when they were packed. Surnames and invented names work.")).color(theme::text_faint()));
                }
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 60.0).show(ui, |ui| {
                for name in &state.list {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name.as_str()).size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(can_insert, |ui| {
                                if ui.small_button(crate::i18n::tr("Insert")).on_hover_text(crate::i18n::tr("Put this name in the text at the cursor")).clicked() {
                                    insert = Some(name.clone());
                                }
                            });
                            if ui.small_button(crate::i18n::tr("Copy")).clicked() {
                                copy = Some(name.clone());
                            }
                        });
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let empty = state.list.is_empty();
                ui.add_enabled_ui(!empty, |ui| {
                    if ui.button(crate::i18n::tr("Copy all")).on_hover_text(crate::i18n::tr("Copy the names, one to a line")).clicked() {
                        copy = Some(state.list.join("\n"));
                    }
                });
                ui.add_enabled_ui(!empty && can_insert, |ui| {
                    if ui.button(crate::i18n::tr("Insert all")).on_hover_text(crate::i18n::tr("Put the names in the text at the cursor, one to a line")).clicked() {
                        insert = Some(state.list.join("\n"));
                    }
                });
                if !state.note.is_empty() {
                    ui.label(egui::RichText::new(state.note.as_str()).color(theme::text_faint()));
                }
            });
            let source = if matches!(wanted.kind, Kind::First) && wanted.country != Country::UnitedStates {
                crate::i18n::tf!("Real first names: {source}.", source = wanted.country.source())
            } else if book.has_first() {
                crate::i18n::tr("Real names: US Social Security Administration (first names) and US Census Bureau (surnames), both public domain.").to_string()
            } else {
                crate::i18n::tr("Real surnames: US Census Bureau, public domain.").to_string()
            };
            ui.label(egui::RichText::new(source).size(11.5).color(theme::text_faint()));
        });
        if !open {
            w.open = false;
        }
        if w.wanted != before || more {
            w.again = true;
        }
        if w.again {
            w.again = false;
            let rng = w.rng.get_or_insert_with(Rng::from_clock);
            let mut taken = std::mem::replace(rng, Rng::new(0));
            let wanted = w.wanted;
            w.list = names::make(book, &mut taken, &wanted);
            w.rng = Some(taken);
            w.note.clear();
        }
        if let Some(text) = &copy {
            ctx.copy_text(text.clone());
            w.note = crate::i18n::tr("Copied.").to_string();
        }
        drop(w);
        if let Some(text) = insert
            && let Some(doc) = self.docs.get_mut(self.active)
            && !doc.hex_mode
            && !doc.text.read_only
        {
            doc.text.type_text(&text);
            self.pending_focus = true;
            if let Ok(mut w) = WINDOW.lock() {
                w.note = crate::i18n::tr("Put in the text.").to_string();
            }
        }
    }

    /// For pictures: the window open, with a list made from a fixed seed so that pictures match.
    pub(super) fn name_maker_screenshot_step(&mut self, step: &str) {
        let Ok(mut w) = WINDOW.lock() else { return };
        w.open = true;
        w.rng = Some(Rng::new(2026));
        w.wanted = match step {
            "name-maker-france" => Wanted { kind: Kind::First, country: Country::France, decade: Some(1960), count: 10, ..w.wanted },
            "name-maker-norway" => Wanted { kind: Kind::First, country: Country::Norway, count: 10, ..w.wanted },
            "name-maker-invented" => Wanted { kind: Kind::Invented, style: Style::Elvish, family: true, count: 8, ..w.wanted },
            _ => Wanted { kind: Kind::Surname, count: 10, ..w.wanted },
        };
        w.again = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_first_list_is_of_something_that_can_be_made() {
        let book = Book::packed();
        let w = Window::new();
        assert!(names::unavailable(book, &w.wanted).is_none());
        assert!(!names::make(book, &mut Rng::new(1), &w.wanted).is_empty());
    }
}
