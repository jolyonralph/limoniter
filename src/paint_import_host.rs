//! The window's side of loading a picture into the Limonite Paint picture in front: the question asked when a picture
//! is opened, the box that converts it with a live preview, and putting the result in as one undo step.

use super::paint_import::{self, Colours, Converted, OnOpen, Options, Placing};
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::page::Page;
use crate::quantise::{Dither, Image};

/// Which of the two boxes is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Load it into this picture, open it as a new one, or cancel.
    Ask,
    /// The choices for converting it, and how it will look.
    Convert,
}

/// What the person chose in a frame of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reply {
    Stay,
    /// Load into this picture: on to the convert box.
    Load,
    /// Open as a new picture, as always.
    New,
    Cancel,
    /// Put the converted picture in.
    Apply,
}

/// A conversion made, for the options it was made with.
struct Shown {
    options: Options,
    converted: Converted,
    texture: Option<egui::TextureHandle>,
}

/// Where the picture being converted comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// A picture file, going into the Paint picture in front.
    File,
    /// The Paint picture in front itself, going into a new picture of another format.
    Picture,
}

pub(super) struct ImportBox {
    pub(super) source: Source,
    /// For a picture being converted: the page of the new format that it goes onto.
    pub(super) target: Option<Page>,
    path: PathBuf,
    name: String,
    /// The Paint tab the picture goes into, by its document's number.
    doc: u64,
    pub(super) stage: Stage,
    /// Whether to remember the answer.
    dont_ask: bool,
    image: Option<Image>,
    pub(super) options: Options,
    shown: Option<Shown>,
}

impl ImportBox {
    fn new(path: PathBuf, doc: u64, page: &Page) -> ImportBox {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        ImportBox { source: Source::File, target: None, path, name, doc, stage: Stage::Ask, dont_ask: false, image: None, options: Options::for_page(page), shown: None }
    }
}

impl ImportBox {
    /// The convert stage for Convert to: the picture in front, flattened, going onto a new page of another format.
    pub(super) fn for_picture(doc: u64, name: String, image: Image, target: Page, options: Options) -> ImportBox {
        ImportBox { source: Source::Picture, target: Some(target), path: PathBuf::new(), name, doc, stage: Stage::Convert, dont_ask: false, image: Some(image), options, shown: None }
    }
}

/// A "Load a palette…" button, and the loaded palette's name and size beside it. True when a palette was loaded
/// this frame. A file with no palette in it says so beside the button until another is chosen.
pub(super) fn load_palette_button(ui: &mut egui::Ui, loaded: &mut Option<(String, Vec<crate::paint::palette::Rgb>)>) -> bool {
    let problem_id = egui::Id::unique("paint-palette-load-problem");
    let mut done = false;
    let button = ui.button(tr("Load a palette\u{2026}")).on_hover_text(tr("GIMP, JASC, Photoshop and Microsoft palette files, an IFF picture's colours, or colours written as assembler, C or a copper list"));
    if button.clicked()
        && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Load a palette")).add_filter(tr("Palettes"), &["gpl", "pal", "act", "iff", "ilbm", "lbm", "s", "asm", "i", "c", "h", "txt"]).add_filter(tr("All files"), &["*"]).pick_file()
    {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&path).ok().and_then(|bytes| paint_import::read_palette_file(&bytes)) {
            Some(colours) => {
                *loaded = Some((name, colours));
                ui.data_mut(|d| {
                    d.remove::<String>(problem_id);
                });
                done = true;
            }
            None => {
                ui.data_mut(|d| d.insert_temp(problem_id, tf!("No palette was found in {name}.")));
            }
        }
    }
    if let Some(problem) = ui.data(|d| d.get_temp::<String>(problem_id)) {
        ui.label(egui::RichText::new(problem).color(ui.visuals().warn_fg_color));
    } else if let Some((name, colours)) = loaded {
        ui.label(egui::RichText::new(tf!("{name}: {} colours", colours.len())).color(theme::text_dim()));
    }
    done
}

fn placing_name(p: Placing) -> &'static str {
    tr(p.name())
}

fn dither_name(d: Dither) -> &'static str {
    tr(d.name())
}

impl Limoniter {
    /// Called as a file is opened: whether it is a picture to offer to Paint's picture in front (or to load into it
    /// without asking, if that is what Paint's Prefs say). True when the box has taken it on.
    pub(super) fn offer_picture_to_paint(&mut self, full: &Path) -> bool {
        if self.paint_import_skip || !self.paint_front() || !full.is_file() || !paint_import::is_importable(&full.to_string_lossy()) || self.paint_prefs.on_open == OnOpen::New {
            return false;
        }
        let Some(tab) = self.docs[self.active].paint.as_deref() else { return false };
        let mut b = ImportBox::new(full.to_path_buf(), self.docs[self.active].id, &tab.editor.page);
        if self.paint_prefs.on_open == OnOpen::Convert
            && let Err(e) = self.load_import_source(&mut b)
        {
            self.message("Limonite Paint", e);
            return true;
        }
        self.paint_import = Some(Box::new(b));
        true
    }

    /// Reads the picture to convert and moves the box on to the converting stage.
    fn load_import_source(&mut self, b: &mut ImportBox) -> Result<(), String> {
        let bytes = std::fs::read(&b.path).map_err(|e| tf!("Couldn't open {}.\n\n{e}", b.path.display()))?;
        b.image = Some(paint_import::read_source(&b.name, bytes).map_err(|e| tf!("Couldn't open {}.\n\n{e}", b.path.display()))?);
        b.stage = Stage::Convert;
        Ok(())
    }

    /// What the choice made in the box does.
    pub(super) fn paint_import_reply(&mut self, mut b: Box<ImportBox>, reply: Reply) {
        let remember = |app: &mut Limoniter, b: &ImportBox, choice: OnOpen| {
            if b.dont_ask {
                app.paint_prefs.on_open = choice;
                app.save_settings_if_changed();
            }
        };
        match reply {
            Reply::Stay => self.paint_import = Some(b),
            Reply::Cancel => {}
            Reply::Load => {
                remember(self, &b, OnOpen::Convert);
                match self.load_import_source(&mut b) {
                    Ok(()) => self.paint_import = Some(b),
                    Err(e) => self.message("Limonite Paint", e),
                }
            }
            Reply::New => {
                remember(self, &b, OnOpen::New);
                self.paint_import_skip = true;
                self.open_path(&b.path);
                self.paint_import_skip = false;
            }
            Reply::Apply if b.source == Source::Picture => {
                let (Some(mut page), Some(image)) = (b.target.take(), b.image.as_ref()) else { return };
                let made = paint_import::convert(&page, image, &b.name, &b.options);
                if let Some(background) = made.background {
                    page.background = background;
                }
                page.import_layer(made.layer, made.palette, true);
                self.open_paint_page(page, None);
                self.docs[self.active].untitled = b.name.clone();
            }
            Reply::Apply => {
                let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
                let Some(image) = b.image.as_ref() else { return };
                let Some(tab) = self.docs[at].paint.as_deref_mut() else { return };
                let page = &tab.editor.page;
                let made = paint_import::convert(page, image, &b.name, &b.options);
                if let Some(background) = made.background {
                    tab.editor.page.background = background;
                }
                tab.editor.import_layer(made.layer, made.palette, b.options.replace);
                self.active = at;
            }
        }
    }

    pub(super) fn paint_import_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_import.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let title = match (b.source, b.stage) {
            (Source::Picture, _) => tr("Convert to another format"),
            (_, Stage::Ask) => tr("Open a picture"),
            (_, Stage::Convert) => tr("Load a picture into this one"),
        };
        let mut open = true;
        let mut reply = Reply::Stay;
        let target = b.target.take();
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let page = target.as_ref().unwrap_or(&tab.editor.page);
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            reply = match b.stage {
                Stage::Ask => ask_ui(ui, &mut b),
                Stage::Convert => convert_ui(ui, &mut b, page),
            };
        });
        b.target = target;
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        self.paint_import_reply(b, reply);
    }
}

fn ask_ui(ui: &mut egui::Ui, b: &mut ImportBox) -> Reply {
    let mut reply = Reply::Stay;
    ui.label(tf!("Load {} into the picture you are painting, converting it to its size and colours, or open it as a picture of its own?", b.name));
    ui.add_space(6.0);
    ui.checkbox(&mut b.dont_ask, tr("Don't ask again")).on_hover_text(tr("The choice you make is kept. It can be changed under Prefs, When a picture is opened here"));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Load into this picture\u{2026}")).clicked() {
            reply = Reply::Load;
        }
        if ui.button(tr("Open as a new picture")).clicked() {
            reply = Reply::New;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}

/// The largest the preview is drawn, in points.
const PREVIEW: egui::Vec2 = egui::vec2(480.0, 300.0);

fn convert_ui(ui: &mut egui::Ui, b: &mut ImportBox, page: &Page) -> Reply {
    let mut reply = Reply::Stay;
    let indexed = page.is_indexed();
    let o = &mut b.options;
    let picture = b.source == Source::Picture;
    if picture {
        let (format, w, h) = (page.format.name, page.width, page.height);
        ui.label(tf!("The picture will be converted to {format}: {w} by {h} pixels."));
    } else {
        ui.label(tf!("{} will be converted to this picture's {} by {} pixels.", b.name, page.width, page.height));
    }
    ui.add_space(4.0);
    egui::Grid::new("paint-import-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Fit"));
        egui::ComboBox::from_id_salt("paint-import-fit").selected_text(placing_name(o.placing)).show_ui(ui, |ui| {
            for p in Placing::ALL {
                ui.selectable_value(&mut o.placing, p, placing_name(p));
            }
        });
        ui.end_row();
        if matches!(o.placing, Placing::Actual | Placing::Zoom) && paint_import::shapes_differ(page, o) {
            ui.label("");
            ui.checkbox(&mut o.keep_shape, tr("Keep its shape")).on_hover_text(tr("This machine's pixels (or the picture's) aren't square: its rows go one for one and its width is made to fit, so it looks the shape it should. Off, its pixels go one for one"));
            ui.end_row();
        }
        if indexed {
            ui.label(tr("Dither"));
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("paint-import-dither").selected_text(dither_name(o.dither)).show_ui(ui, |ui| {
                    for d in Dither::ALL {
                        ui.selectable_value(&mut o.dither, d, dither_name(d));
                    }
                });
                ui.add_enabled(o.dither != Dither::None, egui::Slider::new(&mut o.strength, 0.0..=1.0).text(tr("Strength")));
            });
            ui.end_row();
            // The picture made simpler before it's matched to the machine's colours, so there is less to dither.
            ui.label(tr("Adjust first")).on_hover_text(tr("Stronger colours, more contrast or fewer levels before the colours are matched leave less for the dither to do, so a picture with few colours is less messy"));
            ui.vertical(|ui| {
                let a = &mut o.adjust;
                ui.add(egui::Slider::new(&mut a.saturation, paint_import::Adjust::SATURATION).text(tr("Saturation")).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
                    .on_hover_text(tr("How colourful: over 100% pushes colours towards the machine's strong ones"));
                ui.add(egui::Slider::new(&mut a.contrast, paint_import::Adjust::CONTRAST).text(tr("Contrast")).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                ui.horizontal(|ui| {
                    let mut on = a.posterize >= 2;
                    if ui.checkbox(&mut on, tr("Posterize")).on_hover_text(tr("Each of red, green and blue cut to a few levels, so smooth shading becomes flat bands")).changed() {
                        a.posterize = if on { 4 } else { 0 };
                    }
                    if on {
                        ui.add(egui::Slider::new(&mut a.posterize, paint_import::Adjust::POSTERIZE).text(tr("levels")));
                    }
                });
                if !a.is_none() && ui.small_button(tr("As it is")).on_hover_text(tr("Back to the picture's own colours")).clicked() {
                    *a = paint_import::Adjust::NONE;
                }
            });
            ui.end_row();
            if let Some(machine) = paint_import::cell_machine(page) {
                use crate::retro_convert::Mode;
                if matches!(machine, paint_import::CellMachine::Retro(Mode::Spectrum | Mode::Timex)) {
                    ui.label(tr("Use BRIGHT"));
                    egui::ComboBox::from_id_salt("paint-import-bright").selected_text(tr(o.bright.name())).show_ui(ui, |ui| {
                        for br in crate::retro_convert::Bright::ALL {
                            ui.selectable_value(&mut o.bright, br, tr(br.name()));
                        }
                    });
                    ui.end_row();
                }
                if paint_import::has_background_choice(page) {
                    ui.label(tr("Background colour"));
                    ui.add_enabled_ui(page.layers.len() <= 1, |ui| {
                        egui::ComboBox::from_id_salt("paint-import-background")
                            .selected_text(match o.background {
                                Some(c) => tr(crate::c64_gfx::NAMES[usize::from(c & 15)]),
                                None => tr("Find the best"),
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut o.background, None, tr("Find the best"));
                                for (c, name) in crate::c64_gfx::NAMES.iter().enumerate() {
                                    ui.selectable_value(&mut o.background, Some(c as u8), tr(name));
                                }
                            });
                    })
                    .response
                    .on_disabled_hover_text(tr("The picture has other layers, which keep the background they have"));
                    ui.end_row();
                }
            }
            let cells = paint_import::cell_machine(page).is_some();
            if !cells {
            ui.label(tr("Palette"));
            ui.vertical(|ui| {
                let note = tr("A new palette changes the colours of the whole picture, every layer, because the picture is made of palette colours.");
                let from_source = paint_import::source_palette_fits(page, o);
                if from_source {
                    ui.radio_value(&mut o.colours, Colours::Source, tr("Keep the picture's palette")).on_hover_text(tr("The picture's own colours, as this machine keeps them"));
                } else if o.colours == Colours::Source {
                    o.colours = Colours::Keep;
                }
                ui.radio_value(&mut o.colours, Colours::Keep, if picture { tr("The colours the format starts with") } else { tr("Keep the current palette") }).on_hover_text(tr("The palette is left alone and the picture's colours are mapped onto it"));
                if page.format.fixed {
                    o.colours = Colours::Keep;
                    ui.add_enabled(false, egui::RadioButton::new(false, tr("Best palette for this picture"))).on_disabled_hover_text(tr("This machine's colours are fixed, so they can't be chosen"));
                } else {
                    ui.radio_value(&mut o.colours, Colours::Best, tr("Best palette for this picture")).on_hover_text(note);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(o.loaded.is_some(), |ui| {
                            ui.radio_value(&mut o.colours, Colours::Loaded, tr("A palette from a file")).on_hover_text(tr("Its colours from the first place, as this machine keeps them; any it has no room for are left out"));
                        });
                        if load_palette_button(ui, &mut o.loaded) {
                            o.colours = Colours::Loaded;
                        }
                    });
                    if paint_import::grey_fits(page) {
                        ui.radio_value(&mut o.colours, Colours::Grey, tr("Greyscale")).on_hover_text(tr("The picture made grey, with the best greys for it: black and white for one bitplane"));
                        if o.colours == Colours::Grey && paint_import::has_tints(page) {
                            ui.checkbox(&mut o.tints, tr("Nearly greys too, such as cream and brown")).on_hover_text(tr("This machine has few greys; its colours with little colour in them can be used where they suit the picture better"));
                        }
                    }
                    if o.colours == Colours::Best && page.layers.len() > 1 {
                        ui.checkbox(&mut o.keep_others, tr("Keep the colours the other layers use")).on_hover_text(tr("Those palette places stay as they are, so the other layers look the same. The picture has fewer colours of its own"));
                    }
                }
            });
            ui.end_row();
            }
        }
        if o.placing.leaves_border() {
            ui.label(tr("Border colour"));
            border_picker(ui, &mut o.border, page, b_palette(b_shown_palette(&b.shown), page));
            ui.end_row();
        }
        if !picture {
        ui.label(tr("Put it in"));
        ui.vertical(|ui| {
            ui.radio_value(&mut o.replace, false, tr("A new layer"));
            let locked = page.layers.get(page.current).is_some_and(|l| l.props.locked);
            if locked {
                o.replace = false;
            }
            ui.add_enabled_ui(!locked, |ui| ui.radio_value(&mut o.replace, true, tr("Replace the current layer")));
        });
        ui.end_row();
        }
    });
    ui.add_space(6.0);
    preview(ui, b, page);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(if picture { tr("Convert") } else { tr("OK") }).clicked() {
            reply = Reply::Apply;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}

/// The palette the border is chosen from: the one the conversion makes, or the picture's own.
fn b_shown_palette(shown: &Option<Shown>) -> Option<&Palette> {
    shown.as_ref().and_then(|s| s.converted.palette.as_ref())
}

fn b_palette<'a>(made: Option<&'a Palette>, page: &'a Page) -> &'a Palette {
    made.unwrap_or(&page.palette)
}

use crate::paint::palette::Palette;

/// A swatch for each palette colour, to choose the border from.
fn border_picker(ui: &mut egui::Ui, border: &mut u8, page: &Page, palette: &Palette) {
    let _ = page;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        ui.set_max_width(320.0);
        for i in 0..palette.len().min(256) {
            let [r, g, bl] = palette.get(i as u8);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(r, g, bl));
            if usize::from(*border) == i {
                ui.painter().rect_stroke(rect.expand(1.0), 0.0, egui::Stroke::new(2.0, ui.visuals().strong_text_color()), egui::StrokeKind::Outside);
            }
            if response.on_hover_text(tf!("Colour {i}")).clicked() {
                *border = i as u8;
            }
        }
    });
}

/// Makes the conversion again if the choices changed, and draws it at the picture's own size and pixel shape.
fn preview(ui: &mut egui::Ui, b: &mut ImportBox, page: &Page) {
    let Some(image) = b.image.as_ref() else { return };
    if b.shown.as_ref().is_none_or(|s| s.options != b.options) {
        let converted = paint_import::convert(page, image, &b.name, &b.options);
        let pixels = converted.shown(page);
        let colours = pixels.iter().map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).collect();
        let texture = ui.ctx().load_texture("paint-import-preview", egui::ColorImage { size: [page.width, page.height], source_size: egui::vec2(page.width as f32, page.height as f32), pixels: colours }, egui::TextureOptions::NEAREST);
        b.shown = Some(Shown { options: b.options.clone(), converted, texture: Some(texture) });
    }
    if let Some(texture) = b.shown.as_ref().and_then(|s| s.texture.as_ref()) {
        // The pixels are as wide as the machine makes them, so a picture on a machine with tall pixels is shown wide.
        let natural = egui::vec2(page.width as f32 * page.aspect, page.height as f32);
        let k = (PREVIEW.x / natural.x).min(PREVIEW.y / natural.y);
        // Whole-number steps where it can be, so that the pixels stay even.
        let k = if k >= 1.0 { k.floor() } else { k };
        let size = natural * k;
        // Where the picture is bigger than the page, scroll bars down the left and along the bottom choose which
        // part of it the page shows, and the preview can be dragged the same way.
        // With Resize, the picture can also be smaller than the page and moved about on it.
        let more = paint_import::overflow(page, image, &b.options);
        let scroll = paint_import::scrollable(page, image, &b.options);
        let inside = paint_import::inside(page, image, &b.options);
        let resizing = b.options.placing == Placing::Zoom;
        let bar = ui.spacing().interact_size.y;
        let mut anchor = b.options.anchor;
        let mut zoom = b.options.zoom;
        let mut dragged = egui::Vec2::ZERO;
        ui.horizontal(|ui| {
            if scroll[1] {
                ui.spacing_mut().slider_width = size.y;
                // A vertical slider's top is its largest value; the top of the bar is the top of the picture.
                let mut up = 1.0 - anchor[1];
                let says = if inside[1] { tr("Where the picture sits on the page, from top to bottom") } else { tr("Which part of the picture the page shows, from top to bottom") };
                if ui.add(egui::Slider::new(&mut up, 0.0..=1.0).vertical().show_value(false)).on_hover_text(says).changed() {
                    anchor[1] = 1.0 - up;
                }
            }
            let sense = if scroll[0] || scroll[1] { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
            let shown = ui.add(egui::Image::new((texture.id(), size)).sense(sense));
            if shown.dragged() {
                dragged = shown.drag_delta();
            }
            // The mouse wheel over the picture zooms it, while resizing.
            if resizing && shown.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
                let pinch = ui.input(|i| i.zoom_delta());
                if wheel != 0.0 || pinch != 1.0 {
                    zoom *= pinch * (wheel * 0.002).exp();
                }
            }
            crate::loupe::over(ui, &shown, texture.id(), [page.width, page.height], shown.rect);
            if resizing {
                // To the right of the picture: how big it is made, bigger upwards, by the same ratio each step.
                ui.vertical(|ui| {
                    ui.spacing_mut().slider_width = (size.y - 2.0 * bar).max(60.0);
                    ui.add(egui::Slider::new(&mut zoom, paint_import::ZOOM_RANGE).vertical().logarithmic(true).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)))
                        .on_hover_text(tr("How big the picture is made: 100% is its actual size. The mouse wheel over the picture does the same."));
                    if ui.add_enabled((zoom - 1.0).abs() > 0.001, egui::Button::new("1:1").small()).on_hover_text(tr("Back to its actual size")).clicked() {
                        zoom = 1.0;
                    }
                });
            }
        });
        if scroll[0] {
            ui.horizontal(|ui| {
                if scroll[1] {
                    ui.add_space(bar + ui.spacing().item_spacing.x);
                }
                ui.spacing_mut().slider_width = size.x;
                let says = if inside[0] { tr("Where the picture sits on the page, from left to right") } else { tr("Which part of the picture the page shows, from left to right") };
                ui.add(egui::Slider::new(&mut anchor[0], 0.0..=1.0).show_value(false)).on_hover_text(says);
            });
        }
        // Dragging the picture moves it under the page: to the right shows more of its left. A picture smaller than
        // the page just goes where it's dragged.
        for axis in 0..2 {
            if scroll[axis] && dragged[axis] != 0.0 {
                let way = if inside[axis] { -1.0 } else { 1.0 };
                anchor[axis] = (anchor[axis] - way * dragged[axis] / (more[axis] * k)).clamp(0.0, 1.0);
            }
        }
        b.options.anchor = anchor;
        b.options.zoom = zoom.clamp(*paint_import::ZOOM_RANGE.start(), *paint_import::ZOOM_RANGE.end());
    }
}

impl Limoniter {
    /// Convert to, once a format is chosen: the picture in front, flattened, goes on to the convert box with a new page
    /// of that format for its target. Nothing is opened until the box says OK.
    pub(super) fn start_convert_to(&mut self, doc: u64, format: crate::paint::format::Format) {
        let Some(at) = self.docs.iter().position(|d| d.id == doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let source = &tab.editor.page;
        let flat = source.flatten();
        let rgba = flat.rgb.iter().zip(&flat.alpha).flat_map(|(c, &a)| [c[0], c[1], c[2], a]).collect();
        let image = Image { width: flat.width, height: flat.height, rgba };
        let stem = self.docs[at].path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.docs[at].untitled.clone());
        let name = tf!("{stem} ({})", format.name);
        let target = crate::paint::editor::new_page(format);
        let mut options = Options::for_page(&target);
        // The picture is fitted as it looks, so its pixel shape and its palette come with it.
        options.source_aspect = source.aspect;
        if source.is_indexed() {
            options.source_palette = Some(source.palette.colours.clone());
        }
        options.colours = if paint_import::source_palette_fits(&target, &options) {
            Colours::Source
        } else if target.is_indexed() && !target.format.fixed {
            Colours::Best
        } else {
            Colours::Keep
        };
        self.paint_import = Some(Box::new(ImportBox::for_picture(doc, name, image, target, options)));
    }
}
