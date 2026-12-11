//! The window's side of online layers and place search: the layer chooser menu and the list of places a search found.
//! The table and the choices are in `geo_layers`, the search in `geo_search`.

use crate::geo_layers::{Kind, Keys, Ready, Selection, LAYERS};
use crate::geo_search::{self, Place, Status};
use crate::i18n::{tf, tr};
use eframe::egui::{self, Button, RichText, Ui};

/// What the chooser did this frame.
#[derive(Default)]
pub struct Chosen {
    /// The choice changed (to be remembered for the file).
    pub changed: bool,
    /// "Use for new files" was pressed.
    pub make_default: bool,
}

fn needs_text(ready: Ready) -> Option<String> {
    match ready {
        Ready::Yes => None,
        Ready::Needs(need) => Some(tf!("needs {}", tr(need.label))),
    }
}

/// The Layers menu: the base layer (or none, which shows the offline coastlines), then overlays each with an opacity
/// and a place in the order. Layers that need a key are greyed, and say so, until Settings has one.
pub fn menu(ui: &mut Ui, selection: &mut Selection, keys: &Keys) -> Chosen {
    let mut chosen = Chosen::default();
    crate::fit::menu_button_kept_open(ui, tr("Layers"), |ui| {
        ui.set_min_width(300.0);
        ui.label(RichText::new(tr("Base layer")).strong());
        if ui.radio(selection.base.is_none(), tr("None (the built-in coastlines)")).clicked() {
            selection.base = None;
            chosen.changed = true;
        }
        let map = selection.map;
        for layer in LAYERS.iter().filter(|l| l.kind == Kind::Base && l.proj == map) {
            let ready = layer.ready(keys);
            let on = selection.base.as_deref() == Some(layer.id);
            let label = match needs_text(ready) {
                Some(why) => format!("{} ({why})", layer.name),
                None => layer.name.to_string(),
            };
            let response = ui.add_enabled(ready == Ready::Yes, egui::RadioButton::new(on, label)).on_hover_text(hover(layer));
            if response.clicked() {
                selection.base = Some(layer.id.to_string());
                chosen.changed = true;
            }
        }
        ui.separator();
        ui.label(RichText::new(tr("Overlays")).strong());
        for layer in LAYERS.iter().filter(|l| l.kind == Kind::Overlay && l.proj == map) {
            let ready = layer.ready(keys);
            let mut on = selection.has_overlay(layer.id);
            let label = match needs_text(ready) {
                Some(why) => format!("{} ({why})", layer.name),
                None => layer.name.to_string(),
            };
            ui.horizontal(|ui| {
                if ui.add_enabled(ready == Ready::Yes, egui::Checkbox::new(&mut on, label)).on_hover_text(hover(layer)).changed() {
                    selection.set_overlay(layer.id, on);
                    chosen.changed = true;
                }
            });
            if on && let Some(at) = selection.overlays.iter().position(|(id, _)| id == layer.id) {
                ui.horizontal(|ui| {
                    ui.add_space(22.0);
                    chosen.changed |= ui.add(egui::Slider::new(&mut selection.overlays[at].1, 0.0..=1.0).show_value(false).custom_formatter(|v, _| format!("{:.0}%", v * 100.0))).on_hover_text(tr("Opacity")).changed();
                    if ui.add_enabled(at > 0, Button::new("\u{25B2}")).on_hover_text(tr("Move down (towards the base)")).clicked() {
                        selection.overlays.swap(at, at - 1);
                        chosen.changed = true;
                    }
                    if ui.add_enabled(at + 1 < selection.overlays.len(), Button::new("\u{25BC}")).on_hover_text(tr("Move up (over the others)")).clicked() {
                        selection.overlays.swap(at, at + 1);
                        chosen.changed = true;
                    }
                });
            }
        }
        ui.separator();
        if ui.button(tr("Use this choice for files with none of their own")).clicked() {
            chosen.make_default = true;
        }
        ui.label(RichText::new(tr("Keys for layers that need one are typed into Settings, under Maps.")).small().color(crate::theme::text_faint()));
    });
    chosen
}

fn hover(layer: &crate::geo_layers::Layer) -> String {
    let zooms = if layer.min_zoom > 0 { tf!("Zoom {} to {}", layer.min_zoom, layer.max_zoom) } else { tf!("Zoom up to {}", layer.max_zoom) };
    format!("{zooms}\n{}: {}", tr("Licence"), tr(layer.licence))
}

/// What a result asks for.
pub enum Pick {
    Go(Place),
    Add(Place),
}

/// The state of a search and what it found, under the toolbar. `Some(pick)` when a result's button was pressed;
/// `close` is set when the list is dismissed.
pub fn results(ui: &mut Ui, status: &Status, places: &[Place], close: &mut bool) -> Option<Pick> {
    let mut pick = None;
    match status {
        Status::Queued(wait) => {
            ui.label(RichText::new(tf!("Searching waits for the one-request-a-second limit ({} s)", wait.as_secs() + 1)).color(crate::theme::text_faint()));
        }
        Status::Searching => {
            ui.label(RichText::new(tr("Searching\u{2026}")).color(crate::theme::text_faint()));
        }
        Status::Failed(why) => {
            ui.label(RichText::new(tf!("The search failed: {}", why)).color(crate::theme::rainbow_mistake()));
        }
        Status::Idle | Status::Found { .. } => {}
    }
    if places.is_empty() && !matches!(status, Status::Found { .. }) {
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        if places.is_empty() {
            ui.label(RichText::new(tr("Nothing found.")).color(crate::theme::text_faint()));
        }
        if ui.small_button("\u{2715}").on_hover_text(tr("Close the results")).clicked() {
            *close = true;
        }
        if ui.add(Button::new(RichText::new(geo_search::CREDIT).small()).frame(false)).on_hover_text(tr("Place search by Nominatim: open OpenStreetMap's copyright page")).clicked() {
            let _ = crate::platform::open_web_page(geo_search::CREDIT_LINK);
        }
    });
    egui::ScrollArea::vertical().max_height(130.0).id_salt("geo-search-results").show(ui, |ui| {
        for place in places {
            ui.horizontal(|ui| {
                if ui.small_button(tr("Go")).on_hover_text(tr("Zoom the map to this place")).clicked() {
                    pick = Some(Pick::Go(place.clone()));
                }
                if ui.small_button(tr("Add point")).on_hover_text(tr("Add this place as a point feature")).clicked() {
                    pick = Some(Pick::Add(place.clone()));
                }
                ui.add(egui::Label::new(place.name.as_str()).truncate()).on_hover_text(format!("{}\n{:.5}, {:.5}", place.name, place.lat, place.lon));
                if !place.kind.is_empty() {
                    ui.label(RichText::new(&place.kind).small().color(crate::theme::text_faint()));
                }
            });
        }
    });
    pick
}
