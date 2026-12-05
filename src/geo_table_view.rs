//! The feature table tab of the GeoJSON map: every feature as a row, the properties as columns. Click a header to
//! sort, type in the filter box (`name:text` for one column), double-click a cell to edit it, right-click a header
//! to rename or delete the column, and add a column. A click on a row selects the feature on the map. The data is
//! `geo_table::Table`; changes come out as `Action`s.

use crate::geo_actions::Action;
use crate::geo_draw::Draw;
use crate::geo_edit as ed;
use crate::geo_table::{Table, number_text};
use crate::geojson::Geo;
use crate::i18n::{tf, tr};
use crate::json_spans::Ty;
use crate::theme;
use eframe::egui::{self, RichText, Sense, TextEdit, Ui, vec2};

#[derive(Default)]
pub struct TableState {
    pub filter: String,
    pub sort: Option<(usize, bool)>,
    /// The column the statistics are about.
    pub stat_col: Option<usize>,
    editing: Option<(usize, usize, String, bool)>,
    new_name: String,
    new_value: String,
    renaming: Option<(String, String)>,
}

pub struct Shown {
    pub actions: Vec<Action>,
    /// The feature clicked, and whether Shift was down.
    pub clicked: Option<(usize, bool)>,
}

const ROW_H: f32 = 22.0;
const COL_W: f32 = 120.0;

pub fn show(ui: &mut Ui, st: &mut TableState, table: &Table, geo: &Geo, draw: &Draw) -> Shown {
    let mut out = Shown { actions: Vec::new(), clicked: None };
    let all: Vec<usize> = (0..geo.features.len()).collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Filter"));
        ui.add(TextEdit::singleline(&mut st.filter).hint_text(tr("text, or name:text")).desired_width(150.0));
        ui.separator();
        ui.add(TextEdit::singleline(&mut st.new_name).hint_text(tr("new column")).desired_width(90.0));
        ui.add(TextEdit::singleline(&mut st.new_value).hint_text(tr("starting value")).desired_width(90.0));
        let name = st.new_name.trim().to_string();
        let taken = table.columns.contains(&name);
        if ui.add_enabled(!name.is_empty() && !taken, egui::Button::new(tr("Add column"))).on_hover_text(tr("Adds the property to every feature that lacks it")).clicked()
            && let Ok(literal) = ed::literal_typed(Ty::Null, &st.new_value)
        {
            let lacking: Vec<usize> = all.iter().copied().filter(|r| table.rows.get(*r).is_none_or(|row| !row.iter().any(|p| p.key == name))).collect();
            out.actions.push(Action::SetProp { features: lacking, key: name, literal });
            st.new_name.clear();
            st.new_value.clear();
        }
    });
    let rows = table.view(&st.filter, st.sort);
    if table.columns.is_empty() {
        ui.label(RichText::new(tr("No feature has properties yet. Add a column to start.")).color(theme::text_faint()));
    }
    // Statistics for a number column.
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tf!("{} of {} features", rows.len(), geo.features.len())).color(theme::text_faint()));
        if let Some(c) = st.stat_col
            && let Some(name) = table.columns.get(c)
        {
            match table.stats(c, &rows) {
                Some(s) => {
                    ui.label(tf!("{name}: {} numbers, sum {}, min {}, max {}, mean {}, median {}", s.count, number_text(s.sum), number_text(s.min), number_text(s.max), number_text(s.mean), number_text(s.median)));
                }
                None => {
                    ui.label(tf!("{name}: no numbers", name = name));
                }
            }
        } else {
            ui.label(RichText::new(tr("Click a column's name for its statistics (sorts too).")).color(theme::text_faint()));
        }
    });
    ui.separator();

    let first_w = 36.0;
    let total_w = first_w + COL_W * table.columns.len() as f32;
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_min_width(total_w);
        // Header.
        ui.horizontal(|ui| {
            ui.add_sized([first_w, ROW_H], egui::Label::new(RichText::new("#").color(theme::text_faint())));
            for (c, name) in table.columns.iter().enumerate() {
                let arrow = match st.sort {
                    Some((s, false)) if s == c => " \u{25B2}",
                    Some((s, true)) if s == c => " \u{25BC}",
                    _ => "",
                };
                let r = ui.add_sized([COL_W, ROW_H], egui::Button::new(RichText::new(format!("{name}{arrow}")).strong()).frame(false));
                if r.clicked() {
                    st.sort = match st.sort {
                        Some((s, false)) if s == c => Some((c, true)),
                        Some((s, true)) if s == c => None,
                        _ => Some((c, false)),
                    };
                    st.stat_col = Some(c);
                }
                crate::fit::context_menu(&r, |ui| {
                    if ui.button(tr("Rename column")).clicked() {
                        st.renaming = Some((name.clone(), name.clone()));
                        ui.close();
                    }
                    if ui.button(tr("Delete column")).clicked() {
                        out.actions.push(Action::RemoveProp { features: all.clone(), key: name.clone() });
                        ui.close();
                    }
                });
            }
        });
        if let Some((old, new)) = st.renaming.as_mut() {
            let mut done = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.label(tf!("Rename {old} to"));
                let r = ui.add(TextEdit::singleline(new).desired_width(120.0));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = true;
                }
                if ui.button(tr("Rename")).clicked() {
                    done = true;
                }
                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
            });
            if done {
                let (old, new) = (old.clone(), new.trim().to_string());
                if !new.is_empty() && new != old {
                    out.actions.push(Action::RenameProp { features: all.clone(), key: old, to: new });
                }
                st.renaming = None;
            } else if cancel {
                st.renaming = None;
            }
        }
        egui::ScrollArea::vertical().id_salt("geo-table-rows").auto_shrink([false, false]).show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for k in range {
                let r = rows[k];
                let selected = draw.selection.contains(&r);
                let (rect, _) = ui.allocate_exact_size(vec2(total_w, ROW_H), Sense::hover());
                if selected {
                    ui.painter().rect_filled(rect, 0.0, theme::accent().gamma_multiply(0.25));
                }
                let mut x = rect.left();
                let label = ui.put(egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(first_w, ROW_H)), egui::Label::new(RichText::new((r + 1).to_string()).color(theme::text_faint())).sense(Sense::click()));
                if label.clicked() {
                    out.clicked = Some((r, ui.input(|i| i.modifiers.shift)));
                }
                x += first_w;
                for c in 0..table.columns.len() {
                    let cell_rect = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(COL_W, ROW_H));
                    x += COL_W;
                    let cell = table.cells[r].get(c).and_then(|p| p.as_ref());
                    if st.editing.as_ref().is_some_and(|(er, ec, _, _)| *er == r && *ec == c) {
                        let (_, _, text, fresh) = st.editing.as_mut().expect("editing");
                        let resp = ui.put(cell_rect, TextEdit::singleline(text).desired_width(COL_W - 4.0));
                        if *fresh {
                            resp.request_focus();
                            *fresh = false;
                        }
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if enter || (resp.lost_focus() && !esc) {
                            let new = text.clone();
                            let ty = cell.map_or(Ty::Null, |p| p.ty);
                            if cell.is_none_or(|p| p.text != new) {
                                match ed::literal_typed(ty, &new) {
                                    Ok(literal) => out.actions.push(Action::SetProp { features: vec![r], key: table.columns[c].clone(), literal }),
                                    Err(message) => {
                                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("geo-note"), message));
                                    }
                                }
                            }
                            st.editing = None;
                        } else if esc {
                            st.editing = None;
                        }
                        continue;
                    }
                    let shown = cell.map_or(String::new(), |p| match p.ty {
                        Ty::Number => p.text.clone(),
                        _ => p.text.clone(),
                    });
                    let colour = match cell.map(|p| p.ty) {
                        Some(Ty::Number) => theme::accent(),
                        Some(Ty::Bool | Ty::Null) => theme::text_dim(),
                        _ => theme::text(),
                    };
                    let resp = ui.put(cell_rect, egui::Label::new(RichText::new(shown.chars().take(60).collect::<String>()).color(colour)).truncate().sense(Sense::click()));
                    if resp.double_clicked() {
                        st.editing = Some((r, c, cell.map_or(String::new(), |p| p.text.clone()), true));
                    } else if resp.clicked() {
                        out.clicked = Some((r, ui.input(|i| i.modifiers.shift)));
                    }
                }
            }
        });
    });
    out
}
