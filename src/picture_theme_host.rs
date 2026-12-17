//! The window's side of themes made from a picture: the box that finds a picture's colours and makes a dark and a
//! light theme from them, and the sliders that turn a picture into a backdrop (used there and in the Themes box).

use super::*;
use crate::backdrop::{Backdrop, Fit};
use crate::picture_theme::{Choice, Swatch};
use crate::quantise::Image;
use crate::theme::DocumentTheme;
use eframe::egui::{Color32, Sense};
use std::rc::Rc;
use std::sync::Arc;

/// The longest side a picture kept with a theme is: more than a screen needs.
const KEPT_LONGEST: usize = 2048;

/// The backdrop's picture worked on at the small size the box shows it at, which also tells how much of the picture
/// the text can stand.
#[derive(Default)]
pub(super) struct Preview {
    key: Option<(Backdrop, Color32, Color32)>,
    texture: Option<egui::TextureHandle>,
    pub limit: f32,
    pub used: f32,
}

impl Preview {
    /// Works the picture again if anything it depends on has changed.
    fn update(&mut self, ctx: &Context, source: &Image, b: &Backdrop, back: Color32, text: Color32) {
        let key = (b.clone(), back, text);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let small = crate::backdrop::limited(source, 640);
        let done = crate::backdrop::process(&small, 256, 160, b, back, text);
        let image = egui::ColorImage::from_rgba_unmultiplied([done.width, done.height], &done.rgba);
        self.texture = Some(ctx.load_texture("backdrop-preview", image, egui::TextureOptions::LINEAR));
        self.limit = done.limit;
        self.used = done.used;
        self.key = Some(key);
    }
}

/// The sliders and choices that make a picture a backdrop, with a small preview of the result and where the limit
/// of readability is. True if anything changed.
pub(super) fn backdrop_controls(ui: &mut Ui, b: &mut Backdrop, preview: &mut Preview, source: Option<&Image>, back: Color32, text: Color32, gradient: bool) -> bool {
    let mut changed = false;
    if let Some(source) = source {
        preview.update(ui.ctx(), source, b, back, text);
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let slider = |ui: &mut Ui, value: &mut i32, range: std::ops::RangeInclusive<i32>, label: &str| {
                let response = ui.add(egui::Slider::new(value, range).suffix("%").text(crate::i18n::tr(label)));
                response.changed()
            };
            // Strength has a mark where the text stops being readable on the picture.
            let strength = ui.add(egui::Slider::new(&mut b.strength, 0..=100).suffix("%").text(crate::i18n::tr("Strength")));
            changed |= strength.changed();
            if b.keep_readable && source.is_some() && preview.limit < 1.0 {
                let width = ui.spacing().slider_width;
                let x = strength.rect.left() + 8.0 + (width - 16.0) * preview.limit;
                ui.painter().vline(x, strength.rect.y_range(), egui::Stroke::new(2.0, theme::rainbow_mistake()));
            }
            changed |= slider(ui, &mut b.brightness, -100..=100, "Brightness");
            changed |= slider(ui, &mut b.contrast, -100..=100, "Contrast");
            changed |= slider(ui, &mut b.saturation, -100..=100, "Saturation");
            // A gradient is smooth already and always covers the whole view, so Blur, Zoom and placing don't apply.
            if !gradient {
                changed |= slider(ui, &mut b.blur, 0..=100, "Blur");
            }
            changed |= slider(ui, &mut b.tint, 0..=100, "Tint towards the background");
            if !gradient {
                changed |= slider(ui, &mut b.zoom, 100..=400, "Zoom");
            }
            changed |= ui.checkbox(&mut b.keep_readable, crate::i18n::tr("Keep the writing readable")).on_hover_text(crate::i18n::tr("Holds the picture back until the text has at least 4.5 to 1 contrast against every part of it")).changed();
            if b.keep_readable && source.is_some() {
                let text = if preview.limit >= 1.0 {
                    crate::i18n::tr("The writing is readable at any strength.").to_string()
                } else {
                    let (limit, used) = ((preview.limit * 100.0).floor() as i32, (preview.used * 100.0).round() as i32);
                    if used < b.strength { crate::i18n::tf!("The picture is held back to {used}% so that the writing stays readable (the red mark).") } else { crate::i18n::tf!("The writing stays readable up to {limit}%, marked in red.") }
                };
                ui.label(RichText::new(text).color(theme::text_faint()).small());
            }
        });
        ui.vertical(|ui| {
            if let Some(texture) = &preview.texture {
                ui.add(egui::Image::new((texture.id(), egui::vec2(256.0, 160.0))));
            }
            if gradient {
                ui.label(RichText::new(crate::i18n::tr("A gradient is stretched over the whole editor.")).color(theme::text_faint()).small());
                changed |= ui.checkbox(&mut b.behind_panels, crate::i18n::tr("Behind panels too")).on_hover_text(crate::i18n::tr("Shows through the line number margin as well")).changed();
                return;
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Fit:"));
                egui::ComboBox::from_id_salt("backdrop-fit").selected_text(crate::i18n::tr(b.fit.label())).show_ui(ui, |ui| {
                    for fit in Fit::ALL {
                        changed |= ui.selectable_value(&mut b.fit, fit, crate::i18n::tr(fit.label())).changed();
                    }
                });
            });
            ui.label(crate::i18n::tr("Position:"));
            egui::Grid::new("backdrop-position").spacing([2.0, 2.0]).show(ui, |ui| {
                for place in 0..9u8 {
                    let on = b.position == place;
                    let button = egui::Button::new(if on { "\u{25CF}" } else { "\u{25CB}" }).min_size(egui::vec2(24.0, 20.0));
                    if ui.add(button).on_hover_text(crate::i18n::tr(crate::backdrop::POSITION_LABELS[usize::from(place)])).clicked() {
                        b.position = place;
                        changed = true;
                    }
                    if place % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
            changed |= ui.checkbox(&mut b.follows_file, crate::i18n::tr("Moves through the picture as you move through the file")).on_hover_text(crate::i18n::tr("A picture taller than the editor shows its top at the top of the file and its bottom at the end")).changed();
            ui.add_enabled_ui(!b.follows_file, |ui| {
                changed |= ui.checkbox(&mut b.stays_put, crate::i18n::tr("Stays put when the text scrolls")).changed();
            });
            changed |= ui.checkbox(&mut b.behind_panels, crate::i18n::tr("Behind panels too")).on_hover_text(crate::i18n::tr("Shows through the line number margin as well")).changed();
        });
    });
    changed
}

/// The box that makes themes from a picture.
pub(super) struct PictureBox {
    pub name: String,
    pub picture: Option<Arc<Image>>,
    /// The name the picture will be kept under.
    pub file: String,
    pub swatches: Vec<Swatch>,
    pub choice: Choice,
    /// The colour clicked, to give a part to.
    pub picked: Option<usize>,
    pub dark: bool,
    pub light: bool,
    /// Whether it's shown in the editor as the dark theme or the light one.
    pub preview_light: bool,
    /// Whether a window theme is made too, named as the document theme and linked to it. Off unless asked for.
    pub window: bool,
    /// Without a window theme of its own, whether the document theme is linked to the window theme nearest the one
    /// that would have been made. Off unless asked for.
    pub nearest: bool,
    /// Whether the window themes made are linked to the LimAmp skin that matches them (on at first), and whether
    /// that skin is a file with a slice of the picture behind its body (off at first).
    pub skin_matches: bool,
    pub skin_picture: bool,
    /// Where the skin files are written; LimAmp's skins folder unless a test says otherwise.
    pub skin_folder: Option<std::path::PathBuf>,
    pub backdrop: Option<Backdrop>,
    pub preview: Preview,
    thumb: Option<egui::TextureHandle>,
    pub problem: String,
    /// Where the picture is kept; the themes folder unless a test says otherwise.
    pub folder: Option<std::path::PathBuf>,
    /// A picture just dropped or chosen, to read next frame.
    pub incoming: Option<std::path::PathBuf>,
    /// The folder the themes go into, or none for the root. The same folder holds the window theme.
    pub theme_folder: Option<String>,
}

impl Default for PictureBox {
    fn default() -> Self {
        PictureBox {
            name: String::new(),
            picture: None,
            file: String::new(),
            swatches: Vec::new(),
            choice: Choice::default(),
            picked: None,
            dark: true,
            light: true,
            preview_light: false,
            window: false,
            nearest: false,
            skin_matches: true,
            skin_picture: false,
            skin_folder: None,
            backdrop: None,
            preview: Preview::default(),
            thumb: None,
            problem: String::new(),
            folder: None,
            incoming: None,
            theme_folder: None,
        }
    }
}

impl PictureBox {
    /// Takes a picture in: finds its colours, names the theme for it, and shows it as the backdrop.
    pub fn take(&mut self, name: &str, image: Image) {
        let image = crate::backdrop::limited(&image, KEPT_LONGEST);
        self.forget();
        self.swatches = crate::picture_theme::find_colours(&image);
        self.choice = Choice::default();
        self.picked = None;
        self.file = crate::backdrop::picture_file_name(&image);
        let picture = Arc::new(image);
        crate::backdrop::set_in_memory(&self.file, Some(picture.clone()));
        if self.name.is_empty() || self.name == crate::picture_theme::name_from_file("") {
            self.name = crate::picture_theme::name_from_file(name);
        }
        self.backdrop = Some(Backdrop::new(&self.file));
        self.picture = Some(picture);
        self.thumb = None;
        self.problem.clear();
    }

    /// Reads a picture from a file.
    pub fn read(&mut self, path: &std::path::Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| crate::quantise::read_picture(&name, &bytes)) {
            Ok(image) => {
                self.name.clear();
                self.take(&name, image);
            }
            Err(problem) => self.problem = problem,
        }
    }

    /// Takes a picture from the clipboard, if it holds one.
    pub fn paste(&mut self) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(image) => {
                let rgba = image.bytes.into_owned();
                self.name.clear();
                self.take(crate::i18n::tr("Pasted picture"), Image { width: image.width, height: image.height, rgba });
            }
            Err(_) => self.problem = crate::i18n::tr("The clipboard has no picture on it.").to_string(),
        }
    }

    /// Stops showing the picture (in the editor) that was being made from.
    pub fn forget(&mut self) {
        if !self.file.is_empty() {
            crate::backdrop::set_in_memory(&self.file, None);
        }
    }

    /// The colours for dark or light.
    pub fn made(&self, light: bool) -> crate::picture_theme::Made {
        crate::picture_theme::make_colours(&self.swatches, light, self.choice)
    }

    /// The document theme as the person would get it, with its backdrop.
    pub fn document(&self, light: bool) -> DocumentTheme {
        let (_, mut document) = crate::picture_theme::themes_from(&self.name, &self.made(light));
        document.backdrop = self.backdrop.clone();
        document
    }
}

impl Limoniter {
    /// Themes, New from a picture: opens the box, which asks for a picture first.
    pub(super) fn open_picture_theme(&mut self) {
        // The folder chosen in the Themes box is the one to start with.
        let folder = if let Dialog::Themes(state) = &self.dialog { state.folder.clone().filter(|f| self.themes.folders.exists(f)) } else { None };
        self.dialog = Dialog::PictureTheme(Box::new(PictureBox { theme_folder: folder, ..PictureBox::default() }));
    }

    /// A picture dropped on the box is taken for the theme. True if the box was there to take it.
    pub(super) fn drop_on_picture_theme(&mut self, paths: &[PathBuf]) -> bool {
        let Dialog::PictureTheme(state) = &mut self.dialog else { return false };
        if let Some(path) = paths.iter().find(|p| p.is_file()) {
            state.incoming = Some(path.clone());
        }
        true
    }

    pub(super) fn picture_theme_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::PictureTheme(state) = &mut self.dialog else { return false };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut make = false;
        if let Some(path) = state.incoming.take() {
            state.read(&path);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::V)) && !ctx.egui_wants_keyboard_input() {
            state.paste();
        }
        let most = (ctx.content_rect().height() - 80.0).max(300.0);
        let folder_names = self.themes.folders.names();
        let taken: Vec<String> = self.themes.documents.iter().map(|t| t.name.clone()).collect();
        crate::fit::Dialog::new(crate::i18n::tr("New theme from a picture")).collapsible(false).resizable(true).default_width(900.0).max_height(most).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt("picture-theme").max_height(most - 120.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Choose a picture\u{2026}")).clicked()
                        && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a picture")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm"]).pick_file()
                    {
                        state.incoming = Some(path);
                    }
                    if ui.button(crate::i18n::tr("Paste a picture")).on_hover_text(crate::i18n::tr("Takes the picture on the clipboard")).clicked() {
                        state.paste();
                    }
                    ui.label(RichText::new(crate::i18n::tr("or drop a picture on this box")).color(theme::text_faint()));
                });
                if !state.problem.is_empty() {
                    ui.colored_label(theme::rainbow_mistake(), &state.problem);
                }
                let Some(picture) = state.picture.clone() else {
                    ui.add_space(8.0);
                    ui.label(crate::i18n::tr("Choose a picture and Limoniter makes a dark and a light theme from its colours, and can put the picture behind the text as a quiet backdrop."));
                    return;
                };
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Name:"));
                    ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(220.0));
                    ui.label(crate::i18n::tr("Folder:"));
                    let shown = state.theme_folder.clone().unwrap_or_else(|| crate::i18n::tr("Not in a folder").to_string());
                    egui::ComboBox::from_id_salt("picture-theme-folder").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.theme_folder, None, crate::i18n::tr("Not in a folder"));
                        for folder in &folder_names {
                            ui.selectable_value(&mut state.theme_folder, Some(folder.clone()), folder.as_str());
                        }
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("The folder for the new themes, in both the document and window lists"));
                });
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    if state.thumb.is_none() {
                        let small = crate::backdrop::limited(&picture, 320);
                        state.thumb = Some(ui.ctx().load_texture("picture-theme-thumb", egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba), egui::TextureOptions::LINEAR));
                    }
                    if let Some(thumb) = &state.thumb {
                        let size = thumb.size_vec2();
                        ui.add(egui::Image::new((thumb.id(), size * (160.0 / size.y).min(1.0))));
                    }
                    ui.vertical(|ui| {
                        ui.label(crate::i18n::tr("The picture's colours. Click one to give it a part."));
                        ui.horizontal_wrapped(|ui| {
                            let background = state.choice.background.unwrap_or_else(|| crate::picture_theme::default_background(&state.swatches, state.preview_light));
                            let accent = state.choice.accent.unwrap_or_else(|| crate::picture_theme::default_accent(&state.swatches));
                            for (i, swatch) in state.swatches.iter().enumerate() {
                                let (rect, response) = ui.allocate_exact_size(egui::vec2(46.0, 34.0), Sense::click());
                                let colour = Color32::from_rgb(swatch.rgb[0], swatch.rgb[1], swatch.rgb[2]);
                                ui.painter().rect_filled(rect, 4.0, colour);
                                let edge = if state.picked == Some(i) { egui::Stroke::new(3.0, theme::accent()) } else { egui::Stroke::new(1.0, theme::border()) };
                                ui.painter().rect_stroke(rect, 4.0, edge, egui::StrokeKind::Inside);
                                let ink = if crate::picture_theme::luminance(swatch.rgb) > 0.4 { Color32::BLACK } else { Color32::WHITE };
                                let mark = match (i == background, i == accent) {
                                    (true, true) => "B A",
                                    (true, false) => "B",
                                    (false, true) => "A",
                                    _ => "",
                                };
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, mark, egui::FontId::proportional(12.0), ink);
                                if response.on_hover_text(crate::i18n::tf!("{}% of the picture. B is the background and A the accent.", (swatch.share * 100.0).round() as i32)).clicked() {
                                    state.picked = if state.picked == Some(i) { None } else { Some(i) };
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            let picked = state.picked;
                            if ui.add_enabled(picked.is_some(), egui::Button::new(crate::i18n::tr("Use as the background"))).clicked() {
                                state.choice.background = picked;
                            }
                            if ui.add_enabled(picked.is_some(), egui::Button::new(crate::i18n::tr("Use as the accent"))).clicked() {
                                state.choice.accent = picked;
                            }
                            if ui.button(crate::i18n::tr("Shuffle")).on_hover_text(crate::i18n::tr("Another arrangement of the syntax colours")).clicked() {
                                state.choice.shuffle += 1;
                            }
                            if ui.button(crate::i18n::tr("Start again")).clicked() {
                                state.choice = Choice::default();
                                state.picked = None;
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut state.dark, crate::i18n::tr("Make a dark theme"));
                    ui.checkbox(&mut state.light, crate::i18n::tr("Make a light theme"));
                    ui.checkbox(&mut state.window, crate::i18n::tr("Also make a window theme")).on_hover_text(crate::i18n::tr("A window theme in the same colours, linked to the document theme, so the window changes to it whenever that theme is in front"));
                    if !state.window {
                        let nearest = self.themes.nearest_window(state, state.preview_light).map(|t| t.name.clone()).unwrap_or_default();
                        ui.checkbox(&mut state.nearest, crate::i18n::tf!("Use the closest window theme ({nearest})")).on_hover_text(crate::i18n::tr("Links the document theme to the window theme that looks most like the one these colours would make, so the window changes to it whenever that theme is in front"));
                    }
                    ui.label(RichText::new(crate::i18n::tr("Click a sample to see it in the editor behind this box.")).color(theme::text_faint()).small());
                });
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(state.window, |ui| {
                        ui.checkbox(&mut state.skin_matches, crate::i18n::tr("Make a LimAmp skin to match")).on_hover_text(crate::i18n::tr("Links each window theme to LimAmp's skin in the same colours, so LimAmp changes with the window"));
                        ui.add_enabled_ui(state.skin_matches, |ui| {
                            ui.checkbox(&mut state.skin_picture, crate::i18n::tr("Put the picture in the skin")).on_hover_text(crate::i18n::tr("Saves a skin file for each window theme, with a slice of the picture behind the main window's body, quietened so the writing stays readable"));
                        });
                    });
                    if !state.window {
                        ui.label(RichText::new(crate::i18n::tr("Needs a window theme.")).color(theme::text_faint()).small());
                    }
                });
                ui.columns(2, |columns| {
                    for (column, light) in columns.iter_mut().zip([false, true]) {
                        let document = state.document(light);
                        super::theme_host::document_sample(column, &document);
                        let response = column.interact(column.min_rect(), column.make_persistent_id(("picture-sample", light)), Sense::click());
                        if response.clicked() {
                            state.preview_light = light;
                        }
                        let shown = state.preview_light == light;
                        column.label(RichText::new(crate::i18n::tr(if light { "Light" } else { "Dark" })).strong().color(if shown { theme::accent() } else { theme::text_dim() }));
                    }
                });
                ui.add_space(6.0);
                let mut on = state.backdrop.is_some();
                if ui.checkbox(&mut on, crate::i18n::tr("Use the picture as a backdrop behind the text")).changed() {
                    state.backdrop = on.then(|| Backdrop::new(&state.file));
                }
                if let Some(mut backdrop) = state.backdrop.take() {
                    let document = state.document(state.preview_light);
                    backdrop_controls(ui, &mut backdrop, &mut state.preview, Some(&picture), document.editor_back, document.editor_text, false);
                    state.backdrop = Some(backdrop);
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let ready = state.picture.is_some() && (state.dark || state.light) && !state.name.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Make the theme"))).clicked() {
                    make = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        // The editor behind shows the theme being made.
        if let Dialog::PictureTheme(state) = &self.dialog {
            self.theme_preview = state.picture.is_some().then(|| Rc::new(state.document(state.preview_light)));
            // With a window theme asked for, the window shows it too; only made again when its colours change.
            // With the closest window theme asked for instead, the window shows that one.
            if state.picture.is_some() && !state.window && state.nearest {
                let near = self.themes.nearest_window(state, state.preview_light).cloned();
                if self.window_preview.as_ref().map(|w| &w.name) != near.as_ref().map(|w| &w.name) {
                    self.window_preview = near;
                }
            } else {
                let window = (state.picture.is_some() && state.window).then(|| {
                    let (mut window, _) = crate::picture_theme::themes_from(&state.name, &state.made(state.preview_light));
                    window.name.clone_from(&state.name);
                    window
                });
                if self.window_preview.as_deref() != window.as_ref() {
                    self.window_preview = window.map(Rc::new);
                }
            }
        }
        if make {
            self.make_picture_themes(&taken);
        } else if close {
            self.finish_picture_theme();
            self.close_dialog();
        }
        true
    }

    fn finish_picture_theme(&mut self) {
        if let Dialog::PictureTheme(state) = &mut self.dialog {
            state.forget();
        }
        self.theme_preview = None;
        self.window_preview = None;
    }

    /// Makes the themes the box has set up, saves the picture with them, and goes to the Themes box to see them.
    fn make_picture_themes(&mut self, _taken: &[String]) {
        let Dialog::PictureTheme(state) = &mut self.dialog else { return };
        let Some(picture) = state.picture.clone() else { return };
        let mut backdrop = state.backdrop.clone();
        if let Some(b) = &mut backdrop {
            let folder = state.folder.clone().or_else(crate::backdrop::folder);
            match folder.ok_or(crate::i18n::tr("Limoniter has no folder for themes' pictures.").to_string()).and_then(|folder| crate::backdrop::keep_picture(&folder, &picture)) {
                Ok(file) => b.file = file,
                Err(problem) => {
                    state.problem = problem;
                    return;
                }
            }
        }
        let base = state.name.trim().to_string();
        let kinds: Vec<bool> = [(state.dark, false), (state.light, true)].into_iter().filter(|(on, _)| *on).map(|(_, light)| light).collect();
        let mut first = None;
        for &light in &kinds {
            let label = if kinds.len() == 2 { format!("{base} {}", crate::i18n::tr(if light { "Light" } else { "Dark" })) } else { base.clone() };
            let name = self.themes.fresh_name(&label);
            let (mut window, mut document) = crate::picture_theme::themes_from(&name, &state.made(light));
            window.name.clone_from(&name);
            document.name.clone_from(&name);
            document.backdrop = backdrop.clone();
            first.get_or_insert(name.clone());
            // The window theme, when one is asked for, goes with this document theme; otherwise there's none.
            if state.window {
                document.window_theme = Some(name.clone());
                self.themes.folders.assign(crate::theme_folders::Kind::Window, &name, state.theme_folder.as_deref());
                if state.skin_matches {
                    let choice = skin_choice_for(&window, state.skin_picture.then_some(&*picture), state.skin_folder.clone().or_else(crate::limamp::skins_folder).as_deref());
                    self.themes.skins.set(crate::theme_skins::Kind::Window, &name, Some(choice));
                }
                self.themes.windows.push(Rc::new(window));
            } else if state.nearest {
                document.window_theme = self.themes.nearest_window(state, light).map(|t| t.name.clone());
            } else {
                document.window_theme = None;
            }
            self.themes.folders.assign(crate::theme_folders::Kind::Document, &name, state.theme_folder.as_deref());
            self.themes.documents.push(Rc::new(document));
        }
        self.finish_picture_theme();
        self.save_settings_if_changed();
        self.open_theme_box(theme_host::ThemePage::Documents);
        if let (Dialog::Themes(state), Some(name)) = (&mut self.dialog, first) {
            state.document = name;
        }
    }
}

/// The skin a new window theme brings: LimAmp's skin that matches the theme's colours, or (with a picture) a skin
/// file of those colours with a slice of the picture behind its body, saved in the folder and named after the theme.
/// If the file can't be written the matching skin is used instead.
pub(super) fn skin_choice_for(window: &crate::theme::WindowTheme, picture: Option<&Image>, folder: Option<&std::path::Path>) -> crate::theme_skins::Choice {
    let matched = || crate::theme_skins::Choice::Fixed(crate::limamp_look::Look::Matched.setting().unwrap_or_default());
    let (Some(picture), Some(folder)) = (picture, folder) else { return matched() };
    let palette = crate::limamp_skin::Palette::from_theme(&crate::limamp_look::colours_of(window));
    let skin = crate::picture_skin::skin_with_picture(&window.name, &palette, picture);
    match crate::picture_skin::save_wsz(&skin, folder) {
        Ok(path) => crate::theme_skins::Choice::File(path.to_string_lossy().into_owned()),
        Err(_) => matched(),
    }
}

impl theme_host::Themes {
    /// The window theme there is that looks most like the one the box's colours would make, dark or light.
    pub(super) fn nearest_window(&self, state: &PictureBox, light: bool) -> Option<&Rc<crate::theme::WindowTheme>> {
        let (made, _) = crate::picture_theme::themes_from("", &state.made(light));
        let found = crate::picture_theme::nearest_window(&made, self.windows.iter().map(|w| w.as_ref()))?;
        self.windows.iter().find(|w| std::ptr::eq(w.as_ref(), found))
    }

    /// A name no document theme and no window theme has, from what the person wrote.
    pub(super) fn fresh_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.documents.iter().any(|t| t.name == n) || self.windows.iter().any(|t| t.name == n);
        let mut name = wanted.to_string();
        let mut n = 2;
        while taken(&name) {
            name = format!("{wanted} {n}");
            n += 1;
        }
        name
    }
}

/// The part of the Themes box's document page about the backdrop. True if the theme changed.
pub(super) fn backdrop_section(ui: &mut Ui, theme: &mut DocumentTheme, state: &mut BackdropEditor, folder: Option<&std::path::Path>, tracks: &[String]) -> bool {
    let mut changed = false;
    if theme.backdrop.is_none() {
        if ui.button(crate::i18n::tr("Backdrop picture\u{2026}")).on_hover_text(crate::i18n::tr("Puts a picture quietly behind the text of this theme")).clicked()
            && let Some(file) = pick_backdrop_picture(state, folder)
        {
            theme.backdrop = Some(Backdrop::new(&file));
            changed = true;
        }
        ui.add_space(2.0);
        if ui.button(crate::i18n::tr("Backdrop gradient\u{2026}")).on_hover_text(crate::i18n::tr("Puts a gradient quietly behind the text of this theme, made from its background and accent colours to begin with")).clicked() {
            theme.backdrop = Some(Backdrop::new(&crate::backdrop_gradient::BackdropGradient::from_colours(theme.editor_back, theme.caret, true).to_text()));
            changed = true;
        }
        return changed;
    }
    let mut remove = false;
    let mut other = None;
    let mut gradient = None;
    egui::CollapsingHeader::new(crate::i18n::tr("Backdrop picture")).id_salt("backdrop-section").default_open(true).show(ui, |ui| {
        if let Some(b) = &mut theme.backdrop {
            state.selected = state.selected.min(b.more.len());
            let wanted = b.files()[state.selected].to_string();
            if state.source.as_ref().is_none_or(|(file, _)| *file != wanted) {
                state.source = crate::backdrop::load(&wanted, folder).ok().map(|image| (wanted.clone(), Arc::new(crate::backdrop::limited(&image, 1024))));
                state.preview = Preview::default();
            }
            let source = state.source.as_ref().map(|(_, image)| image.clone());
            changed |= pictures_row(ui, b, state, folder, tracks);
            changed |= backdrop_controls(ui, b, &mut state.preview, source.as_deref(), theme.editor_back, theme.editor_text, crate::backdrop_gradient::is_gradient(&wanted));
            if crate::backdrop_gradient::is_gradient(&wanted) {
                let mut g = crate::backdrop_gradient::BackdropGradient::from_text(&wanted).unwrap_or_default();
                if super::panel_backdrop_host::gradient_editor(ui, "editor-gradient", &mut g, theme.editor_back, theme.caret) {
                    let text = g.to_text();
                    if state.selected == 0 {
                        b.file = text;
                    } else if let Some(slot) = b.more.get_mut(state.selected - 1) {
                        *slot = text;
                    }
                    changed = true;
                }
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Choose another picture\u{2026}")).on_hover_text(crate::i18n::tr("Swaps the picture selected above for another")).clicked() {
                    other = pick_backdrop_picture(state, folder);
                }
                if ui.button(crate::i18n::tr("Use a gradient\u{2026}")).on_hover_text(crate::i18n::tr("Swaps the picture selected above for a gradient made from the theme's colours")).clicked() {
                    gradient = Some(crate::backdrop_gradient::BackdropGradient::from_colours(theme.editor_back, theme.caret, true).to_text());
                }
                if !crate::backdrop_gradient::is_gradient(&wanted) {
                    open_picture_button(ui, state, &wanted, folder);
                }
                if ui.button(crate::i18n::tr("Remove the backdrop")).clicked() {
                    remove = true;
                }
            });
        }
    });
    if let (Some(file), Some(b)) = (other.or(gradient), theme.backdrop.as_mut()) {
        if state.selected == 0 {
            b.file = file;
        } else if let Some(slot) = b.more.get_mut(state.selected - 1) {
            *slot = file;
        }
        changed = true;
    }
    if remove {
        theme.backdrop = None;
        changed = true;
    }
    changed
}

/// What the Themes box keeps for editing a backdrop.
#[derive(Default)]
pub(super) struct BackdropEditor {
    pub preview: Preview,
    pub source: Option<(String, Arc<Image>)>,
    pub problem: String,
    /// Which of the theme's pictures is shown in the preview, as a place in the list.
    pub selected: usize,
    /// Small pictures of the theme's pictures, by file name (none for one that couldn't be read).
    thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// A kept picture asked to be opened in a tab, left for the window to do.
    pub open: Option<std::path::PathBuf>,
}

/// The "Open the picture" button for a kept picture (`file`, in the themes folder): it opens in a tab like any file.
/// Greyed, with the reason, for a picture that comes with Limoniter or has gone from the folder.
pub(super) fn open_picture_button(ui: &mut Ui, state: &mut BackdropEditor, file: &str, folder: Option<&std::path::Path>) {
    let path = folder.filter(|_| !file.starts_with("builtin:")).map(|f| f.join(file));
    let there = path.as_ref().is_some_and(|p| p.is_file());
    let button = ui.add_enabled(there, egui::Button::new(crate::i18n::tr("Open the picture")));
    let button = if there {
        button.on_hover_text(crate::i18n::tr("Opens the picture Limoniter keeps for this in a tab, as a file"))
    } else if file.starts_with("builtin:") {
        button.on_disabled_hover_text(crate::i18n::tr("This picture comes with Limoniter and isn't a file."))
    } else {
        button.on_disabled_hover_text(crate::i18n::tr("The picture isn't in the themes folder any more."))
    };
    if button.clicked() {
        state.open = path;
    }
}

/// Asks for a picture and keeps it with the themes; its file name.
pub(super) fn pick_backdrop_picture(state: &mut BackdropEditor, folder: Option<&std::path::Path>) -> Option<String> {
    let path = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a picture")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm"]).pick_file()?;
    keep_backdrop_picture(state, &path, folder)
}

pub(super) fn keep_backdrop_picture(state: &mut BackdropEditor, path: &std::path::Path, folder: Option<&std::path::Path>) -> Option<String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| crate::quantise::read_picture(&name, &bytes)).and_then(|image| {
        let folder = folder.ok_or(crate::i18n::tr("Limoniter has no folder for themes' pictures.").to_string())?;
        crate::backdrop::keep_picture(folder, &crate::backdrop::limited(&image, KEPT_LONGEST))
    });
    match result {
        Ok(file) => {
            state.problem.clear();
            state.source = None;
            Some(file)
        }
        Err(problem) => {
            state.problem = problem;
            None
        }
    }
}

/// Adds pictures (chosen, or dropped) to a theme's backdrop. How many were added.
pub(super) fn add_backdrop_pictures(state: &mut BackdropEditor, b: &mut Backdrop, paths: &[PathBuf], folder: Option<&std::path::Path>) -> usize {
    let mut added = 0;
    for path in paths.iter().filter(|p| p.is_file()) {
        if let Some(file) = keep_backdrop_picture(state, path, folder)
            && b.add(&file)
        {
            added += 1;
            state.selected = b.more.len();
        }
    }
    added
}

/// The row of small pictures in order, the buttons that add, move and take out, and how the pictures take turns.
/// True if the backdrop changed.
fn pictures_row(ui: &mut Ui, b: &mut Backdrop, state: &mut BackdropEditor, folder: Option<&std::path::Path>, tracks: &[String]) -> bool {
    let mut changed = false;
    let files: Vec<String> = b.files().into_iter().map(str::to_string).collect();
    for file in &files {
        if !state.thumbs.contains_key(file) {
            let made = crate::backdrop::load(file, folder).ok().map(|image| {
                let small = crate::backdrop::limited(&image, 96);
                ui.ctx().load_texture("backdrop-thumb", egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba), egui::TextureOptions::LINEAR)
            });
            state.thumbs.insert(file.clone(), made);
        }
    }
    state.thumbs.retain(|file, _| files.contains(file));
    let missing = crate::backdrop_turns::missing(b);
    let mut moved = None;
    ui.horizontal_wrapped(|ui| {
        let mut rects = Vec::new();
        for (i, file) in files.iter().enumerate() {
            let size = egui::vec2(72.0, 46.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
            match state.thumbs.get(file).and_then(Option::as_ref) {
                Some(texture) => {
                    let fit = texture.size_vec2();
                    let k = (size.x / fit.x).max(size.y / fit.y);
                    let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2(size.x / (fit.x * k), size.y / (fit.y * k)));
                    ui.painter_at(rect).image(texture.id(), rect, uv, Color32::WHITE);
                }
                None => {
                    ui.painter().rect_filled(rect, 2.0, theme::text_faint().gamma_multiply(0.2));
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(18.0), theme::rainbow_mistake());
                }
            }
            let outline = if i == state.selected { egui::Stroke::new(2.0, ui.visuals().selection.bg_fill) } else { egui::Stroke::new(1.0, theme::text_faint()) };
            ui.painter().rect_stroke(rect, 2.0, outline, egui::StrokeKind::Inside);
            ui.painter().text(rect.left_top() + egui::vec2(3.0, 1.0), egui::Align2::LEFT_TOP, (i + 1).to_string(), egui::FontId::proportional(11.0), Color32::WHITE);
            let response = response.on_hover_text(crate::i18n::tr("Click to see it below; drag to move it in the order"));
            if response.clicked() {
                state.selected = i;
            }
            if b.turn == crate::backdrop::Turn::Tracks && !tracks.is_empty() {
                crate::fit::context_menu(&response, |ui| changed |= track_choices(ui, b, file, tracks));
            }
            if response.drag_stopped()
                && let Some(at) = response.interact_pointer_pos()
            {
                moved = Some((i, at.x));
            }
            rects.push(rect);
        }
        // A thumbnail let go over another takes that one's place.
        if let Some((from, x)) = moved {
            let to = rects.iter().position(|r| x < r.right()).unwrap_or(rects.len() - 1);
            if to != from {
                b.move_picture(from, to);
                state.selected = to;
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Add pictures\u{2026}")).on_hover_text(crate::i18n::tr("Adds more pictures to this theme, which take turns behind the text. You can also drop them here.")).clicked()
            && let Some(paths) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose pictures")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm"]).pick_files()
        {
            changed |= add_backdrop_pictures(state, b, &paths, folder) > 0;
        }
        if ui.button(crate::i18n::tr("Add a gradient")).on_hover_text(crate::i18n::tr("Adds a gradient, made from the theme's colours, to take its turn with the pictures")).clicked() {
            // A different one each time (the angle moves on), as the same gradient twice would be one entry.
            let angle = (135 + 45 * b.more.len() as i32) % 360;
            let g = crate::backdrop_gradient::BackdropGradient { angle, ..crate::backdrop_gradient::BackdropGradient::from_colours(theme::window(), theme::accent(), true) };
            if b.add(&g.to_text()) {
                state.selected = b.more.len();
                changed = true;
            }
        }
        let place = state.selected;
        if ui.add_enabled(place > 0, egui::Button::new("\u{25C0}")).on_hover_text(crate::i18n::tr("Moves the picture selected earlier in the order")).clicked() {
            b.move_picture(place, place - 1);
            state.selected = place - 1;
            changed = true;
        }
        if ui.add_enabled(place < b.more.len(), egui::Button::new("\u{25B6}")).on_hover_text(crate::i18n::tr("Moves the picture selected later in the order")).clicked() {
            b.move_picture(place, place + 1);
            state.selected = place + 1;
            changed = true;
        }
        if ui.add_enabled(!b.more.is_empty(), egui::Button::new("\u{00D7}")).on_hover_text(crate::i18n::tr("Takes the picture selected out of this theme (the file stays in the themes folder)")).clicked() {
            b.remove(place);
            state.selected = place.min(b.more.len());
            changed = true;
        }
    });
    if !missing.is_empty() {
        let names = missing.join(", ");
        ui.colored_label(theme::rainbow_mistake(), crate::i18n::tf!("These pictures have gone from the themes folder, so they're skipped: {names}"));
    }
    if !b.more.is_empty() {
        changed |= turn_controls(ui, b, !tracks.is_empty());
        if b.turn == crate::backdrop::Turn::Tracks && !tracks.is_empty() {
            let file = files[state.selected.min(files.len() - 1)].clone();
            let given = b.tracks.iter().filter(|(p, t)| *p == file && tracks.contains(t)).count();
            let label = if given == 0 { crate::i18n::tr("Goes with track\u{2026}").to_string() } else { crate::i18n::tf!("Goes with track\u{2026} ({given})") };
            crate::fit::menu_button_kept_open(ui, label, |ui| changed |= track_choices(ui, b, &file, tracks)).response.on_hover_text(crate::i18n::tr("Chooses the Audioscape tracks that show the picture selected above. A track has one picture; the others come at random."));
        }
    }
    changed
}

/// Check boxes for the Audioscape's tracks that show a picture. True if one changed.
fn track_choices(ui: &mut Ui, b: &mut Backdrop, picture: &str, tracks: &[String]) -> bool {
    let mut changed = false;
    for track in tracks {
        let mut on = b.tracks.iter().any(|(p, t)| p == picture && t == track);
        let name = std::path::Path::new(track).file_name().map_or_else(|| track.clone(), |n| n.to_string_lossy().into_owned());
        let other = b.tracks.iter().any(|(p, t)| p != picture && t == track);
        let label = if other { crate::i18n::tf!("{name} (has another picture now)") } else { name };
        if ui.checkbox(&mut on, label).changed() {
            b.set_track(picture, track, on);
            changed = true;
        }
    }
    changed
}

/// The ways the pictures can change that the box offers. Following the Audioscape's tracks is offered only to a theme
/// that has an Audioscape (or is already set to it).
pub(super) fn turn_choices(has_audioscape: bool, now: crate::backdrop::Turn) -> Vec<crate::backdrop::Turn> {
    use crate::backdrop::Turn;
    let mut choices = vec![Turn::Minutes(match now { Turn::Minutes(m) => m, _ => 10 }), Turn::EachStart, Turn::Stay];
    if has_audioscape || now == Turn::Tracks {
        choices.push(Turn::Tracks);
    }
    choices
}

/// How a tab's picture changes, for a backdrop with several.
fn turn_controls(ui: &mut Ui, b: &mut Backdrop, has_audioscape: bool) -> bool {
    use crate::backdrop::Turn;
    let mut changed = false;
    ui.label(RichText::new(crate::i18n::tr("Each tab takes the next picture when it opens in this theme, and then changes by its own clock.")).color(theme::text_faint()).small());
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Change the picture:"));
        let name = |t: Turn| match t {
            Turn::Minutes(_) => crate::i18n::tr("Every few minutes"),
            Turn::EachStart => crate::i18n::tr("Only when Limoniter starts"),
            Turn::Stay => crate::i18n::tr("Never"),
            Turn::Tracks => crate::i18n::tr("With the Audioscape's tracks"),
        };
        egui::ComboBox::from_id_salt("backdrop-turn").selected_text(name(b.turn)).show_ui(ui, |ui| {
            let choices = turn_choices(has_audioscape, b.turn);
            for turn in choices {
                let same = std::mem::discriminant(&turn) == std::mem::discriminant(&b.turn);
                if ui.selectable_label(same, name(turn)).clicked() && !same {
                    b.turn = turn;
                    changed = true;
                }
            }
        });
        if let Turn::Minutes(minutes) = &mut b.turn {
            changed |= ui.add(egui::DragValue::new(minutes).range(1..=120).suffix(crate::i18n::tr(" minutes"))).changed();
        }
    });
    changed |= ui.checkbox(&mut b.shuffle, crate::i18n::tr("Shuffle")).on_hover_text(crate::i18n::tr("Shows every picture once, in a mixed-up order, before any comes round again")).changed();
    changed |= ui.checkbox(&mut b.fade, crate::i18n::tr("Fade from one picture to the next")).changed();
    changed
}

#[cfg(test)]
#[path = "picture_theme_host_tests.rs"]
mod tests;
