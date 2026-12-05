//! The feature editor, a side panel of the GeoJSON map: the selected feature's properties as rows (edit, add,
//! remove, rename, types kept), simplestyle with colour buttons, what the geometry is (type, vertices, length and
//! area, said to be a spherical approximation), its vertices with editable coordinates, its id and its raw JSON;
//! and, with several features selected, properties set on all of them at once. Nothing is changed here: the panel
//! returns `Action`s for the host to put into the text.

use crate::geo_actions::Action;
use crate::geo_calc as calc;
use crate::geo_draw::Draw;
use crate::geo_edit::{self as ed, Prop};
use crate::geo_ops::{self as ops, Geom};
use crate::geojson::{Geo, Shape};
use crate::i18n::{tf, tr};
use crate::json_spans::Ty;
use crate::theme;
use eframe::egui::{self, DragValue, RichText, TextEdit, Ui};
use std::collections::HashMap;

#[derive(Default)]
pub struct EditorState {
    edits: HashMap<egui::Id, String>,
    new_key: String,
    new_value: String,
    bulk_key: String,
    bulk_value: String,
    raw: Option<(usize, u64, String)>,
    colour: Option<(String, [u8; 3])>,
}

/// A one-line text box that keeps what's typed until it is left; gives back the text once it was changed and left.
fn field(ui: &mut Ui, state: &mut HashMap<egui::Id, String>, source: impl std::hash::Hash + std::fmt::Debug, current: &str, width: f32) -> Option<String> {
    let id = egui::Id::unique((ui.scope_id(), source));
    let mut buf = state.get(&id).cloned().unwrap_or_else(|| current.to_string());
    // add_sized, so the width holds inside a Grid, whose column would otherwise shrink the box to its content.
    let response = ui.add_sized([width, ui.spacing().interact_size.y], TextEdit::singleline(&mut buf).id(id).desired_width(width));
    if response.has_focus() {
        state.insert(id, buf.clone());
    }
    if response.lost_focus() {
        state.remove(&id);
        let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if buf != current && !cancelled {
            return Some(buf);
        }
    }
    None
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    match t.len() {
        6 => Some([u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?]),
        3 => {
            let d = |i: usize| u8::from_str_radix(&t[i..=i], 16).ok().map(|v| v * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        _ => None,
    }
}

fn prop<'a>(props: &'a [Prop], key: &str) -> Option<&'a Prop> {
    props.iter().find(|p| p.key == key)
}

/// Draws the panel. `props` are the properties of every feature (index by feature), `text_version` changes when
/// the text does, `raw_of` gives a feature's text.
#[allow(clippy::too_many_arguments, reason = "what a panel over the map's data needs")]
pub fn show(ui: &mut Ui, st: &mut EditorState, geo: &Geo, props: &[Vec<Prop>], draw: &mut Draw, places: usize, version: u64, raw_of: &dyn Fn(usize) -> Option<String>, id_of: &dyn Fn(usize) -> Option<String>) -> Vec<Action> {
    let mut out = Vec::new();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let chosen: Vec<usize> = draw.selection.iter().copied().filter(|i| *i < geo.features.len()).collect();
        match chosen.len() {
            0 => {
                ui.label(RichText::new(tr("Feature editor")).strong());
                ui.label(RichText::new(tr("Click a feature on the map to edit it here. Shift-click or drag a box with Shift to pick several.")).color(theme::text_faint()));
            }
            1 => one(ui, st, geo, props, draw, chosen[0], places, version, raw_of, id_of, &mut out),
            n => many(ui, st, geo, props, &chosen, n, &mut out),
        }
    });
    // A colour chosen is written once the mouse is up.
    if st.colour.is_some()
        && !ui.input(|i| i.pointer.any_down())
        && let Some((key, rgb)) = st.colour.take()
    {
        let features: Vec<usize> = draw.selection.iter().copied().collect();
        out.push(Action::SetProp { features, key, literal: format!("\"{}\"", hex(rgb)) });
    }
    out
}

#[allow(clippy::too_many_arguments, reason = "what the panel for one feature needs")]
fn one(ui: &mut Ui, st: &mut EditorState, geo: &Geo, props: &[Vec<Prop>], draw: &mut Draw, i: usize, places: usize, version: u64, raw_of: &dyn Fn(usize) -> Option<String>, id_of: &dyn Fn(usize) -> Option<String>, out: &mut Vec<Action>) {
    let f = &geo.features[i];
    let mine: &[Prop] = props.get(i).map_or(&[], Vec::as_slice);
    ui.label(RichText::new(f.label()).strong().size(15.0));
    ui.label(RichText::new(tf!("{} \u{2013} feature {}", f.kind, i + 1)).color(theme::text_faint()));
    ui.add_space(4.0);

    // ----- Properties -----
    ui.label(RichText::new(tr("Properties")).strong());
    let mut remove: Option<String> = None;
    // The name box fits a usual property name; the value box takes the rest of the panel, less the remove button.
    let room = ui.available_width();
    let name_width = (room * 0.32).clamp(90.0, 150.0);
    let value_width = (room - name_width - 72.0).max(80.0);
    egui::Grid::new(("geo-props", i)).num_columns(3).spacing([4.0, 3.0]).show(ui, |ui| {
        for p in mine {
            let key = p.key.clone();
            if let Some(to) = field(ui, &mut st.edits, ("k", i, &key), &key, name_width)
                && !to.is_empty()
            {
                out.push(Action::RenameProp { features: vec![i], key: key.clone(), to });
            }
            match p.ty {
                Ty::Bool => {
                    let mut on = p.text == "true";
                    if ui.checkbox(&mut on, "").changed() {
                        out.push(Action::SetProp { features: vec![i], key: key.clone(), literal: on.to_string() });
                    }
                }
                _ => {
                    if let Some(new) = field(ui, &mut st.edits, ("v", i, &key), &p.text, value_width) {
                        match ed::literal_typed(p.ty, &new) {
                            Ok(literal) => out.push(Action::SetProp { features: vec![i], key: key.clone(), literal }),
                            Err(message) => {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("geo-note"), message));
                            }
                        }
                    }
                }
            }
            if ui.small_button("\u{2715}").on_hover_text(tr("Remove this property")).clicked() {
                remove = Some(key);
            }
            ui.end_row();
        }
    });
    if let Some(key) = remove {
        out.push(Action::RemoveProp { features: vec![i], key });
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.new_key).hint_text(tr("name")).desired_width(80.0));
        ui.add(TextEdit::singleline(&mut st.new_value).hint_text(tr("value")).desired_width(100.0));
        if ui.add_enabled(!st.new_key.trim().is_empty(), egui::Button::new(tr("Add"))).clicked()
            && let Ok(literal) = ed::literal_typed(Ty::Null, &st.new_value)
        {
            out.push(Action::SetProp { features: vec![i], key: st.new_key.trim().to_string(), literal });
            st.new_key.clear();
            st.new_value.clear();
        }
    });

    // ----- Style -----
    ui.add_space(6.0);
    egui::CollapsingHeader::new(RichText::new(tr("Style (simplestyle)")).strong()).default_open(true).show(ui, |ui| {
        egui::Grid::new(("geo-style", i)).num_columns(2).spacing([6.0, 3.0]).show(ui, |ui| {
            for (key, label, default) in [("stroke", "Line colour", [0x55, 0x55, 0x55]), ("fill", "Fill colour", [0x55, 0x55, 0x55]), ("marker-color", "Marker colour", [0x7e, 0x7e, 0x7e])] {
                ui.label(tr(label));
                let mut rgb = prop(mine, key).and_then(|p| parse_hex(&p.text)).unwrap_or(default);
                if crate::colour_edit::colour_button_rgb(ui, &mut rgb).changed() {
                    st.colour = Some((key.to_string(), rgb));
                }
                ui.end_row();
            }
            for (key, label, default, max) in [("stroke-width", "Line width", 2.0, 30.0), ("stroke-opacity", "Line opacity", 1.0, 1.0), ("fill-opacity", "Fill opacity", 0.6, 1.0)] {
                ui.label(tr(label));
                let mut v = prop(mine, key).and_then(|p| p.text.parse::<f64>().ok()).unwrap_or(default);
                let r = ui.add(DragValue::new(&mut v).range(0.0..=max).speed(if max > 1.0 { 0.1 } else { 0.01 }).max_decimals(2));
                if r.drag_stopped() || r.lost_focus() {
                    out.push(Action::SetProp { features: vec![i], key: key.to_string(), literal: ed::fmt_num(v, 2) });
                }
                ui.end_row();
            }
            ui.label(tr("Marker size"));
            let now = prop(mine, "marker-size").map_or("medium".to_string(), |p| p.text.clone());
            egui::ComboBox::from_id_salt(("geo-msize", i)).selected_text(now.clone()).show_ui(ui, |ui| {
                for s in ["small", "medium", "large"] {
                    if ui.selectable_label(now == s, s).clicked() {
                        out.push(Action::SetProp { features: vec![i], key: "marker-size".into(), literal: format!("\"{s}\"") });
                    }
                }
            });
            ui.end_row();
        });
    });

    // ----- Geometry -----
    egui::CollapsingHeader::new(RichText::new(tr("Geometry")).strong()).default_open(true).show(ui, |ui| {
        let positions: usize = f.shapes.iter().map(|s| match s {
            Shape::Point(_) => 1,
            Shape::Line(l) => l.len(),
            Shape::Polygon(r) => r.iter().map(|x| x.len() - 1).sum(),
        }).sum();
        ui.label(tf!("Type: {}", f.kind));
        ui.label(tf!("Parts: {}, vertices: {}", f.shapes.len(), positions));
        if positions <= 200_000
            && let Some(g) = Geom::of(f)
        {
            let (len, area) = ops::measure(&g);
            if len > 0.0 {
                ui.label(tf!("Length: {}", calc::length_text(len)));
            }
            if area > 0.0 {
                ui.label(tf!("Area: {}", calc::area_text(area)));
            }
            if let Some(c) = ops::centroid(&g) {
                ui.label(tf!("Centre: {}, {}", ed::fmt_num(c[1], 6), ed::fmt_num(c[0], 6)));
            }
        }
        if let Some(b) = f.bbox {
            ui.label(tf!("Box: {}, {} to {}, {}", ed::fmt_num(b[1], 5), ed::fmt_num(b[0], 5), ed::fmt_num(b[3], 5), ed::fmt_num(b[2], 5)));
        }
        ui.label(RichText::new(tr("Lengths and areas are on a sphere of mean radius 6371 km, within about 0.3 percent of the WGS84 ellipsoid.")).small().color(theme::text_faint()));
    });

    // ----- Vertices -----
    let positions: usize = f.shapes.iter().map(|s| match s {
        Shape::Point(_) => 1,
        Shape::Line(l) => l.len(),
        Shape::Polygon(r) => r.iter().map(Vec::len).sum(),
    }).sum();
    egui::CollapsingHeader::new(RichText::new(tr("Vertices")).strong()).show(ui, |ui| {
        if positions > 300 {
            ui.label(RichText::new(tr("Too many to list; drag them on the map.")).color(theme::text_faint()));
            return;
        }
        for (s, shape) in f.shapes.iter().enumerate() {
            let rings: Vec<&[[f64; 2]]> = match shape {
                Shape::Point(p) => vec![std::slice::from_ref(p)],
                Shape::Line(l) => vec![&l[..]],
                Shape::Polygon(r) => r.iter().map(|x| &x[..x.len() - 1]).collect(),
            };
            for (r, ring) in rings.into_iter().enumerate() {
                for (k, p) in ring.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let picked = draw.vertex == Some((i, s, r, k));
                        if ui.selectable_label(picked, format!("{}.{}.{}", s + 1, r + 1, k + 1)).clicked() {
                            draw.vertex = Some((i, s, r, k));
                        }
                        let mut lon_lat = *p;
                        let mut moved = false;
                        for (n, label) in [(1, "lat"), (0, "lon")] {
                            ui.label(RichText::new(label).small().color(theme::text_faint()));
                            let resp = ui.add(DragValue::new(&mut lon_lat[n]).speed(0.00001).max_decimals(places.max(1)).range(if n == 1 { -90.0..=90.0 } else { -540.0..=540.0 }));
                            moved |= resp.drag_stopped() || resp.lost_focus();
                        }
                        if moved && lon_lat != *p {
                            out.push(Action::MoveVertex { feature: i, shape: s, ring: r, index: k, to: lon_lat });
                        }
                        if !matches!(shape, Shape::Point(_)) && ui.small_button("\u{2715}").on_hover_text(tr("Delete this vertex")).clicked() {
                            out.push(Action::DeleteVertex { feature: i, shape: s, ring: r, index: k });
                        }
                    });
                }
            }
        }
    });

    // ----- Id and raw JSON -----
    egui::CollapsingHeader::new(RichText::new(tr("Id and raw JSON")).strong()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Id"));
            let current = id_of(i).unwrap_or_default();
            if let Some(new) = field(ui, &mut st.edits, ("id", i), &current, 140.0) {
                let literal = if new.trim().is_empty() { None } else if crate::json_spans::is_number(new.trim()) { Some(new.trim().to_string()) } else { Some(crate::json_spans::escape(&new)) };
                if let Some(literal) = literal {
                    out.push(Action::SetId { feature: i, literal });
                }
            }
        });
        let fresh = !matches!(&st.raw, Some((n, v, _)) if *n == i && *v == version);
        if fresh {
            st.raw = raw_of(i).map(|t| (i, version, t));
        }
        if let Some((_, _, text)) = st.raw.as_mut() {
            ui.add(TextEdit::multiline(text).code_editor().desired_rows(6).desired_width(f32::INFINITY));
            if ui.button(tr("Apply this JSON")).clicked() {
                out.push(Action::ReplaceFeature { feature: i, text: text.clone() });
            }
        }
    });
}

fn many(ui: &mut Ui, st: &mut EditorState, geo: &Geo, props: &[Vec<Prop>], chosen: &[usize], n: usize, out: &mut Vec<Action>) {
    ui.label(RichText::new(tf!("{n} features selected")).strong().size(15.0));
    let (mut len, mut area) = (0.0, 0.0);
    for i in chosen {
        if let Some(g) = Geom::of(&geo.features[*i]) {
            let (l, a) = ops::measure(&g);
            len += l;
            area += a;
        }
    }
    if len > 0.0 {
        ui.label(tf!("Total length: {}", calc::length_text(len)));
    }
    if area > 0.0 {
        ui.label(tf!("Total area: {}", calc::area_text(area)));
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Properties of all of them")).strong());
    // The names used, and on how many of the selected.
    let mut counts: Vec<(String, usize)> = Vec::new();
    for i in chosen {
        for p in props.get(*i).map_or(&[][..], Vec::as_slice) {
            match counts.iter_mut().find(|(k, _)| *k == p.key) {
                Some(c) => c.1 += 1,
                None => counts.push((p.key.clone(), 1)),
            }
        }
    }
    for (k, c) in &counts {
        if ui.selectable_label(st.bulk_key == *k, format!("{k}  ({c}/{n})")).clicked() {
            st.bulk_key.clone_from(k);
        }
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut st.bulk_key).hint_text(tr("name")).desired_width(80.0));
        ui.add(TextEdit::singleline(&mut st.bulk_value).hint_text(tr("value")).desired_width(100.0));
    });
    let key_ok = !st.bulk_key.trim().is_empty();
    ui.horizontal(|ui| {
        if ui.add_enabled(key_ok, egui::Button::new(tr("Set on all"))).clicked() {
            // A number if it looks like one, text otherwise: the same for all of them.
            if let Ok(literal) = ed::literal_typed(Ty::Null, &st.bulk_value) {
                out.push(Action::SetProp { features: chosen.to_vec(), key: st.bulk_key.trim().to_string(), literal });
            }
        }
        if ui.add_enabled(key_ok, egui::Button::new(tr("Remove from all"))).clicked() {
            out.push(Action::RemoveProp { features: chosen.to_vec(), key: st.bulk_key.trim().to_string() });
        }
        if ui.add_enabled(key_ok && !st.bulk_value.trim().is_empty(), egui::Button::new(tr("Rename to value"))).on_hover_text(tr("Renames the property named on the left to the name in the value box")).clicked() {
            out.push(Action::RenameProp { features: chosen.to_vec(), key: st.bulk_key.trim().to_string(), to: st.bulk_value.trim().to_string() });
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Style of all of them")).strong());
    ui.horizontal(|ui| {
        for (key, label) in [("stroke", "Line"), ("fill", "Fill"), ("marker-color", "Marker")] {
            ui.label(tr(label));
            let mut rgb = [0x55, 0x55, 0x55];
            if crate::colour_edit::colour_button_rgb(ui, &mut rgb).changed() {
                st.colour = Some((key.to_string(), rgb));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_and_write_as_hex() {
        assert_eq!(parse_hex("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex("f80"), Some([255, 136, 0]));
        assert_eq!(parse_hex("nope"), None);
        assert_eq!(hex([1, 2, 255]), "#0102ff");
    }
}
