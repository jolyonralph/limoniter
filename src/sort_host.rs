//! The Sort lines box (Edit, Lines, Sort lines): what to sort by, up to two further keys, how to compare, and which
//! lines. The sorting itself is in `line_tools`.

use super::*;
use crate::line_tools::{Compare, Delimiter, Part, SortSpec};

/// What one key looks at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Whole,
    Columns,
    Field,
}

/// One key as it's being typed.
#[derive(Clone, Debug)]
pub(super) struct KeyDraft {
    pub kind: Kind,
    pub from: String,
    pub to: String,
    /// Which of `Delimiter::NAMED`, or past the end for a typed one.
    pub delimiter: usize,
    pub typed: String,
    pub number: String,
}

impl KeyDraft {
    fn new() -> Self {
        KeyDraft { kind: Kind::Whole, from: "1".into(), to: "10".into(), delimiter: 0, typed: String::new(), number: "1".into() }
    }

    fn part(&self) -> Result<Part, String> {
        let count = |text: &str| text.trim().parse::<usize>().ok().filter(|n| *n >= 1);
        match self.kind {
            Kind::Whole => Ok(Part::Whole),
            Kind::Columns => match (count(&self.from), count(&self.to)) {
                (Some(from), Some(to)) if from <= to => Ok(Part::Columns { from, to }),
                (Some(_), Some(_)) => Err(crate::i18n::tr("The first column can't come after the last.").to_string()),
                _ => Err(crate::i18n::tr("Columns are counted from 1.").to_string()),
            },
            Kind::Field => {
                let delimiter = Delimiter::NAMED.get(self.delimiter).cloned().unwrap_or_else(|| Delimiter::Typed(self.typed.clone()));
                if matches!(&delimiter, Delimiter::Typed(text) if text.is_empty()) {
                    return Err(crate::i18n::tr("Type what separates the fields.").to_string());
                }
                count(&self.number).map(|number| Part::Field { delimiter, number }).ok_or_else(|| crate::i18n::tr("Fields are counted from 1.").to_string())
            }
        }
    }
}

pub(super) struct Draft {
    pub keys: [KeyDraft; 3],
    /// How many of the further keys are in use, 0 to 2.
    pub extra: usize,
    pub case_sensitive: bool,
    pub compare: u8,
    pub reversed: bool,
    pub keep_first: bool,
    /// The whole file rather than the selected lines.
    pub whole: bool,
    /// There's a selection to choose.
    pub selected: bool,
    pub error: String,
}

impl Draft {
    pub fn new(selected: bool) -> Self {
        Draft { keys: [KeyDraft::new(), KeyDraft::new(), KeyDraft::new()], extra: 0, case_sensitive: false, compare: 0, reversed: false, keep_first: false, whole: !selected, selected, error: String::new() }
    }

    /// What was asked for, or what's wrong with it.
    pub fn spec(&self) -> Result<SortSpec, String> {
        let keys = self.keys[..=self.extra].iter().map(KeyDraft::part).collect::<Result<Vec<_>, _>>()?;
        let compare = match self.compare {
            1 => Compare::Number,
            2 => Compare::Length,
            _ => Compare::Text { case_sensitive: self.case_sensitive },
        };
        Ok(SortSpec { keys, compare, reversed: self.reversed, keep_first: self.keep_first })
    }
}

pub(super) enum Outcome {
    Open,
    Cancel,
    Ok,
}

fn key_ui(ui: &mut Ui, key: &mut KeyDraft, id: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut key.kind, Kind::Whole, crate::i18n::tr("The whole line"));
        ui.radio_value(&mut key.kind, Kind::Columns, crate::i18n::tr("Columns"));
        ui.radio_value(&mut key.kind, Kind::Field, crate::i18n::tr("A field"));
    });
    match key.kind {
        Kind::Whole => {}
        Kind::Columns => {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("From column"));
                ui.add(egui::TextEdit::singleline(&mut key.from).desired_width(44.0));
                ui.label(crate::i18n::tr("to column"));
                ui.add(egui::TextEdit::singleline(&mut key.to).desired_width(44.0));
            });
        }
        Kind::Field => {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tr("Separated by"));
                let shown = Delimiter::NAMED.get(key.delimiter).map_or_else(|| crate::i18n::tr("Typed").to_string(), |d| crate::i18n::tr(d.name()).to_string());
                egui::ComboBox::from_id_salt(("sort-delimiter", id)).selected_text(shown).show_ui(ui, |ui| {
                    for (place, delimiter) in Delimiter::NAMED.iter().enumerate() {
                        ui.selectable_value(&mut key.delimiter, place, crate::i18n::tr(delimiter.name()));
                    }
                    ui.selectable_value(&mut key.delimiter, Delimiter::NAMED.len(), crate::i18n::tr("Typed"));
                });
                if key.delimiter >= Delimiter::NAMED.len() {
                    ui.add(egui::TextEdit::singleline(&mut key.typed).desired_width(60.0).hint_text(crate::i18n::tr("Separator")));
                }
                ui.label(crate::i18n::tr("Field number"));
                ui.add(egui::TextEdit::singleline(&mut key.number).desired_width(44.0));
            });
        }
    }
}

pub(super) fn window(ctx: &Context, draft: &mut Draft) -> Outcome {
    let mut outcome = Outcome::Open;
    let cancelled = ctx.input(|i| i.key_pressed(Key::Escape));
    crate::fit::Dialog::new(crate::i18n::tr("Sort lines")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
        crate::fit::Part::Body => {
            for index in 0..=draft.extra {
                ui.label(RichText::new(if index == 0 { crate::i18n::tr("Sort by") } else { crate::i18n::tr("Then by") }).strong());
                key_ui(ui, &mut draft.keys[index], index);
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                if draft.extra < 2 && ui.button(crate::i18n::tr("Add a further key")).clicked() {
                    draft.extra += 1;
                }
                if draft.extra > 0 && ui.button(crate::i18n::tr("Take off the last key")).clicked() {
                    draft.extra -= 1;
                }
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Compare")).strong());
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut draft.compare, 0, crate::i18n::tr("As text"));
                ui.radio_value(&mut draft.compare, 1, crate::i18n::tr("As numbers"));
                ui.radio_value(&mut draft.compare, 2, crate::i18n::tr("By length"));
            });
            if draft.compare == 0 {
                ui.checkbox(&mut draft.case_sensitive, crate::i18n::tr("Capitals and small letters are different"));
            } else if draft.compare == 1 {
                ui.label(RichText::new(crate::i18n::tr("Numbers at the start are compared as numbers, and what follows as text.")).color(theme::text_dim()));
            }
            ui.checkbox(&mut draft.reversed, crate::i18n::tr("Reversed"));
            ui.checkbox(&mut draft.keep_first, crate::i18n::tr("Keep only the first of lines with the same key"));
            ui.separator();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(draft.selected, |ui| ui.radio_value(&mut draft.whole, false, crate::i18n::tr("The selected lines")));
                ui.radio_value(&mut draft.whole, true, crate::i18n::tr("The whole file"));
            });
            if !draft.error.is_empty() {
                ui.colored_label(theme::rainbow_mistake(), draft.error.clone());
            }
        }
        crate::fit::Part::Buttons => {
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Sort")).clicked() {
                    match draft.spec() {
                        Ok(_) => outcome = Outcome::Ok,
                        Err(error) => draft.error = error,
                    }
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        }
    });
    if cancelled { Outcome::Cancel } else { outcome }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_turns_into_a_spec() {
        let mut draft = Draft::new(false);
        assert!(draft.whole, "no selection means the whole file");
        assert_eq!(draft.spec().unwrap(), SortSpec::default());
        draft.keys[0].kind = Kind::Field;
        draft.keys[0].delimiter = 1;
        draft.keys[0].number = "2".into();
        draft.extra = 1;
        draft.keys[1].kind = Kind::Columns;
        draft.keys[1].from = "2".into();
        draft.keys[1].to = "4".into();
        draft.compare = 1;
        draft.reversed = true;
        let spec = draft.spec().unwrap();
        assert_eq!(spec.keys, vec![Part::Field { delimiter: Delimiter::Comma, number: 2 }, Part::Columns { from: 2, to: 4 }]);
        assert_eq!(spec.compare, Compare::Number);
        assert!(spec.reversed && !spec.keep_first);
    }

    #[test]
    fn bad_numbers_are_said_not_guessed() {
        let mut draft = Draft::new(true);
        assert!(!draft.whole, "a selection is the default");
        draft.keys[0].kind = Kind::Columns;
        draft.keys[0].from = "5".into();
        draft.keys[0].to = "2".into();
        assert!(draft.spec().is_err());
        draft.keys[0].from = "0".into();
        assert!(draft.spec().is_err());
        draft.keys[0].kind = Kind::Field;
        draft.keys[0].delimiter = 9;
        assert!(draft.spec().is_err(), "a typed separator can't be empty");
        draft.keys[0].typed = "::".into();
        draft.keys[0].number = "x".into();
        assert!(draft.spec().is_err());
        draft.keys[0].number = "3".into();
        assert_eq!(draft.spec().unwrap().keys, vec![Part::Field { delimiter: Delimiter::Typed("::".into()), number: 3 }]);
    }
}
