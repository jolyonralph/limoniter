//! The window's side of gradient backdrops and of backdrops for each panel: the gradient editor (shape, angle or
//! centre, two to four colours, with a live preview), the row that chooses a picture, a gradient or "same as the
//! editor's" for one panel (used by the Project settings box and the Themes box), and the Themes box's Panels part.
//! What they keep is `backdrop_gradient` (the gradient), `panel_pictures` (a project) and `panel_backdrops` (a theme).

use super::*;
use crate::backdrop_gradient::{BackdropGradient, FEWEST_STOPS, MOST_STOPS};
use crate::panel_backdrops::{SAME_AS_EDITOR, Which};
use crate::panel_pictures::Picture;
use crate::theme::DocumentTheme;
use eframe::egui::Color32;

/// What a panel's backdrop is at present, for the choice row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    None,
    Picture,
    Gradient,
    Editor,
}

fn mode_of(picture: &Option<Picture>) -> Mode {
    match picture {
        None => Mode::None,
        Some(p) if p.file == SAME_AS_EDITOR => Mode::Editor,
        Some(p) if crate::backdrop_gradient::is_gradient(&p.file) => Mode::Gradient,
        Some(_) => Mode::Picture,
    }
}

/// The editor for one gradient: the shape, the angle or centre, the colours with their places, and a button to make
/// it from the theme's own colours. `back` and `accent` are those colours. Shown live as it's changed; true if it was.
pub(super) fn gradient_editor(ui: &mut Ui, salt: &str, g: &mut BackdropGradient, back: Color32, accent: Color32) -> bool {
    let mut changed = false;
    ui.push_id(salt, |ui| {
        // The preview: the gradient itself, at the proportions of a panel beside the text.
        let key = g.to_text();
        let id = ui.scope_id().with("gradient-preview");
        let cached = ui.ctx().data_mut(|d| d.get_temp::<(String, egui::TextureHandle)>(id));
        let texture = match cached {
            Some((text, texture)) if text == key => texture,
            _ => {
                let image = g.render(160, 64);
                let texture = ui.ctx().load_texture("backdrop-gradient-preview", egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.rgba), egui::TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(id, (key, texture.clone())));
                texture
            }
        };
        ui.add(egui::Image::new((texture.id(), egui::vec2(240.0, 96.0))).corner_radius(3.0));
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Shape:"));
            changed |= ui.selectable_value(&mut g.radial, false, crate::i18n::tr("Linear")).changed();
            changed |= ui.selectable_value(&mut g.radial, true, crate::i18n::tr("Radial")).changed();
        });
        if g.radial {
            changed |= ui.add(egui::Slider::new(&mut g.centre[0], 0..=100).suffix("%").text(crate::i18n::tr("Centre across"))).changed();
            changed |= ui.add(egui::Slider::new(&mut g.centre[1], 0..=100).suffix("%").text(crate::i18n::tr("Centre down"))).changed();
        } else {
            changed |= ui.add(egui::Slider::new(&mut g.angle, 0..=359).suffix("\u{00B0}").text(crate::i18n::tr("Angle"))).on_hover_text(crate::i18n::tr("0 runs upwards, 90 to the right, 180 downwards, 270 to the left")).changed();
        }
        let mut remove = None;
        let count = g.stops.len();
        for (i, (colour, at)) in g.stops.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                changed |= crate::colour_edit::colour_button_rgb(ui, colour).changed();
                changed |= ui.add(egui::Slider::new(at, 0..=100).suffix("%")).changed();
                if ui.add_enabled(count > FEWEST_STOPS, egui::Button::new("\u{00D7}")).on_hover_text(crate::i18n::tr("Takes this colour out")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            g.stops.remove(i);
            changed = true;
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(g.stops.len() < MOST_STOPS, egui::Button::new(crate::i18n::tr("Add a colour"))).clicked() {
                // In the widest gap, in the colour the gradient has there.
                let tidy = g.tidy();
                let mut edges = vec![0];
                edges.extend(tidy.stops.iter().map(|(_, at)| *at));
                edges.push(100);
                let (gap, _) = edges.windows(2).enumerate().max_by_key(|(_, w)| w[1] - w[0]).map(|(i, w)| (w[0] + (w[1] - w[0]) / 2, i)).unwrap_or((50, 0));
                let probe = BackdropGradient { radial: false, angle: 90, ..tidy };
                let colour = probe.colour_at(gap as f32 / 100.0, 0.5, 1.0, 1.0).map(|v| v.round().clamp(0.0, 255.0) as u8);
                g.stops.push((colour, gap));
                changed = true;
            }
            ui.label(crate::i18n::tr("From the theme's colours:"));
            for (label, three) in [("Two", false), ("Three", true)] {
                if ui.button(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr("Makes a gradient from this theme's background and accent colours")).clicked() {
                    *g = BackdropGradient::from_colours(back, accent, three);
                    changed = true;
                }
            }
        });
    });
    changed
}

/// One panel's backdrop, as a row of choices (none, a picture, a gradient, and for a theme "same as the editor's"), then
/// what the choice needs: the gradient editor, and how strongly it shows. `back` and `accent` make a new gradient.
/// True if it changed.
#[allow(clippy::too_many_arguments)]
pub(super) fn backdrop_choice(ui: &mut Ui, label: &str, salt: &str, picture: &mut Option<Picture>, state: &mut super::picture_theme_host::BackdropEditor, folder: Option<&std::path::Path>, offer_editor: bool, back: Color32, accent: Color32) -> bool {
    let mut changed = false;
    let now = mode_of(picture);
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr(label));
        for (mode, name) in [(Mode::None, "None"), (Mode::Picture, "Picture\u{2026}"), (Mode::Gradient, "Gradient\u{2026}")] {
            if ui.selectable_label(now == mode, crate::i18n::tr(name)).clicked() {
                clicked = Some(mode);
            }
        }
        if offer_editor && ui.selectable_label(now == Mode::Editor, crate::i18n::tr("Same as the editor's")).on_hover_text(crate::i18n::tr("Shows the editor's own backdrop behind this panel too")).clicked() {
            clicked = Some(Mode::Editor);
        }
    });
    // Picking "Picture" again asks for another; the others change only when they're not already the choice.
    if let Some(wanted) = clicked.filter(|w| *w != now || *w == Mode::Picture) {
        let strength = picture.as_ref().map_or(40, |p| p.strength);
        match wanted {
            Mode::None => {
                *picture = None;
                changed = true;
            }
            Mode::Picture => {
                if let Some(file) = super::picture_theme_host::pick_backdrop_picture(state, folder) {
                    *picture = Some(Picture { file, strength });
                    changed = true;
                }
            }
            Mode::Gradient => {
                *picture = Some(Picture { file: BackdropGradient::from_colours(back, accent, true).to_text(), strength });
                changed = true;
            }
            Mode::Editor => {
                *picture = Some(Picture { file: SAME_AS_EDITOR.to_string(), strength });
                changed = true;
            }
        }
    }
    if let Some(p) = picture {
        if crate::backdrop_gradient::is_gradient(&p.file) {
            let mut g = BackdropGradient::from_text(&p.file).unwrap_or_default();
            if gradient_editor(ui, salt, &mut g, back, accent) {
                p.file = g.to_text();
                changed = true;
            }
        } else if p.file != SAME_AS_EDITOR {
            let file = p.file.clone();
            super::picture_theme_host::open_picture_button(ui, state, &file, folder);
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Strength:"));
            changed |= ui.add(egui::Slider::new(&mut p.strength, 0..=100).suffix("%")).changed();
        });
    }
    changed
}

/// The Themes box's Panels part: a backdrop for each panel. True if the theme changed.
pub(super) fn panels_section(ui: &mut Ui, theme: &mut DocumentTheme, state: &mut super::picture_theme_host::BackdropEditor, folder: Option<&std::path::Path>) -> bool {
    let mut changed = false;
    // Open at once for a theme that has some, so they can be seen.
    let has_some = !theme.panels.is_empty();
    egui::CollapsingHeader::new(crate::i18n::tr("Backdrops for panels")).id_salt("panel-backdrops-section").default_open(has_some).show(ui, |ui| {
        ui.label(RichText::new(crate::i18n::tr("A picture or a gradient quietly behind each panel at the side, held back where it would make the panel's text hard to read. A project's own panel pictures come first.")).color(theme::text_faint()).small());
        let has_editor = theme.backdrop.is_some();
        for which in Which::ALL {
            ui.add_space(4.0);
            let (back, accent) = (theme::window(), theme::accent());
            changed |= backdrop_choice(ui, which.label(), &format!("panel-backdrop-{}", which.key()), theme.panels.get_mut(which), state, folder, has_editor, back, accent);
        }
    });
    changed
}

impl Limoniter {
    /// For the pictures: a theme with a gradient behind the editor and a different one behind each panel (the last
    /// of them a built-in example picture), put in front, with the Project, Functions and AI agents panels open.
    /// `value` holds "light" for the light one and "plain" for no backdrops at all.
    pub(super) fn panel_backdrops_screenshot_step(&mut self, value: &str) {
        let light = value.contains("light");
        let mut theme = if light { crate::theme::limoniter_light_document() } else { crate::theme::limoniter_dark_document() };
        theme.name = "Panel backdrops".into();
        theme.window_theme = Some(if light { crate::theme::limoniter_light_window() } else { crate::theme::limoniter_dark_window() }.name);
        if !value.contains("plain") {
            let (back, accent) = (theme.editor_back, theme.caret);
            theme.backdrop = Some(crate::backdrop::Backdrop { strength: 60, ..crate::backdrop::Backdrop::new(&BackdropGradient::from_colours(back, accent, true).to_text()) });
            let (window, window_accent) = (if light { Color32::from_rgb(240, 238, 232) } else { Color32::from_rgb(33, 36, 44) }, accent);
            let stops = |colours: &[([u8; 3], i32)]| colours.to_vec();
            theme.panels.project = Some(Picture { file: BackdropGradient::from_colours(window, window_accent, true).to_text(), strength: 70 });
            theme.panels.functions = Some(Picture { file: BackdropGradient { radial: true, angle: 0, centre: [30, 20], stops: stops(&[([200, 90, 60], 0), ([60, 70, 160], 100)]) }.to_text(), strength: 55 });
            theme.panels.agents = Some(Picture { file: BackdropGradient { radial: false, angle: 200, centre: [50, 50], stops: stops(&[([40, 160, 140], 0), ([60, 80, 200], 40), ([180, 60, 160], 75), ([230, 170, 60], 100)]) }.to_text(), strength: 60 });
            theme.panels.others = Some(Picture { file: format!("{}{}", crate::backdrop::BUILT_IN, crate::picture_examples::EXAMPLES[0].picture), strength: 40 });
        }
        self.themes.documents.retain(|t| t.name != "Panel backdrops");
        self.themes.documents.push(std::rc::Rc::new(theme));
        if let Some(doc) = self.docs.get_mut(self.active) {
            doc.theme_override = Some("Panel backdrops".into());
        }
        self.panels.project = true;
        self.panels.functions = true;
        self.panels.stacked = false;
        self.agents_screenshot_step("");
    }
}
