//! The window's side of Picture, Shared palette: its box (the pictures, the machine, the fixed colours, the palette and
//! each picture converted to it), the palette made on a thread, and what is done with it: applied to the open
//! pictures, the file pictures opened as new ones, the palette saved.

use super::paint_import::{self, Colours, Options, Placing};
use super::paint_shared_palette::{self as shared, Target, Words};
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::format::Format;
use crate::paint::palette::{Palette, Rgb};
use crate::quantise::{Dither, Image};
use std::sync::{Arc, mpsc};

/// How large a picture's preview is made (its longer side, in pixels) and drawn.
const PREVIEW_SIDE: usize = 192;
const THUMB_SIDE: f32 = 40.0;

struct Pic {
    /// Tells the pictures apart while the box is open.
    id: u64,
    name: String,
    /// The Paint tab it is, by its document's number; None for a file.
    doc: Option<u64>,
    image: Arc<Image>,
    weight: u8,
    /// The picture's own palette, for the colours that are kept.
    colours: Option<Vec<Rgb>>,
    thumb: Option<egui::TextureHandle>,
}

/// What a result was made from.
#[derive(Clone, PartialEq)]
struct Key {
    pictures: Vec<(u64, u8)>,
    format: &'static str,
    colours: usize,
    fixed: Vec<Rgb>,
    dither: Dither,
    strength: u32,
}

struct Made {
    key: Key,
    palette: Palette,
    previews: Vec<shared::Preview>,
}

struct Shown {
    made: Made,
    textures: Vec<egui::TextureHandle>,
}

pub(super) struct SharedBox {
    pictures: Vec<Pic>,
    next_id: u64,
    format: Format,
    planes: u8,
    colours: usize,
    keep_background: bool,
    keep_first: usize,
    dither: Dither,
    strength: f32,
    placing: Placing,
    job: Option<(Key, mpsc::Receiver<Made>)>,
    shown: Option<Shown>,
    /// What the last thing done said.
    note: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Stay,
    Close,
    AddOpen(u64),
    AddFiles,
    Apply,
    OpenNew,
    Save(Save),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Save {
    Gpl,
    Pal,
    Act,
    Hex,
    Ase,
    Source,
}

impl SharedBox {
    fn new() -> SharedBox {
        let format = crate::paint::format::preset("amiga-lores-pal").unwrap_or_else(|| Format::custom(320, 256, 32));
        let mut b = SharedBox { pictures: Vec::new(), next_id: 1, format, planes: 4, colours: 16, keep_background: true, keep_first: 0, dither: Dither::FloydSteinberg, strength: 0.8, placing: Placing::Inside, job: None, shown: None, note: String::new() };
        b.set_format(b.format.clone());
        b
    }

    /// Chooses the machine's format, keeping the number of colours where it still fits.
    fn set_format(&mut self, format: Format) {
        let most = shared::most_colours(&format);
        self.colours = self.colours.clamp(2, most);
        if format.depth_choosable() {
            self.planes = self.planes.clamp(1, format.max_planes);
            self.colours = 1 << self.planes;
        }
        self.format = format;
        self.keep_first = self.keep_first.min(self.colours.saturating_sub(1));
    }

    fn count(&self) -> usize {
        if self.format.depth_choosable() { 1usize << self.planes } else { self.colours }.clamp(2, shared::most_colours(&self.format))
    }

    /// How many colours are fixed.
    fn fixed_count(&self) -> usize {
        self.keep_first.max(usize::from(self.keep_background)).min(self.count().saturating_sub(1))
    }

    fn target(&self) -> Target {
        let reference = self.pictures.iter().find_map(|p| p.colours.as_ref());
        let fixed = (0..self.fixed_count())
            .map(|i| match reference {
                Some(c) => c.get(i).copied().unwrap_or([0, 0, 0]),
                None if i == 0 => [0, 0, 0],
                None => self.format.palette.get(i).copied().unwrap_or([0, 0, 0]),
            })
            .collect();
        Target { format: self.format.clone(), colours: self.count(), fixed }
    }

    fn key(&self) -> Key {
        Key { pictures: self.pictures.iter().map(|p| (p.id, p.weight)).collect(), format: self.format.id, colours: self.count(), fixed: self.target().fixed, dither: self.dither, strength: self.strength.to_bits() }
    }

    fn add(&mut self, name: String, doc: Option<u64>, image: Image, colours: Option<Vec<Rgb>>) {
        let id = self.next_id;
        self.next_id += 1;
        self.pictures.push(Pic { id, name, doc, image: Arc::new(image), weight: 1, colours, thumb: None });
    }

    /// Starts making the palette and the previews again if the choices changed, and takes the result when it is in.
    fn keep_up(&mut self, ctx: &egui::Context) {
        if let Some((_, rx)) = &self.job
            && let Ok(made) = rx.try_recv()
        {
            let textures = made.previews.iter().enumerate().map(|(i, p)| texture_of(ctx, &format!("shared-palette-{i}"), p.width, p.height, &p.rgb)).collect();
            self.shown = Some(Shown { made, textures });
            self.job = None;
        }
        let key = self.key();
        let current = self.shown.as_ref().map(|s| &s.made.key) == Some(&key);
        let running = self.job.as_ref().map(|(k, _)| k) == Some(&key);
        if current || running || self.job.is_some() || self.pictures.is_empty() {
            return;
        }
        let target = self.target();
        let pictures: Vec<(Arc<Image>, u8)> = self.pictures.iter().map(|p| (p.image.clone(), p.weight)).collect();
        let (dither, strength) = (self.dither, self.strength);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let sent = key.clone();
        std::thread::spawn(move || {
            let refs: Vec<(&Image, u8)> = pictures.iter().map(|(i, w)| (i.as_ref(), *w)).collect();
            let palette = shared::make(&refs, &target);
            let previews = pictures.iter().map(|(i, _)| shared::preview(i, &palette, dither, strength, PREVIEW_SIDE)).collect();
            let _ = tx.send(Made { key: sent, palette, previews });
            ctx.request_repaint();
        });
        self.job = Some((key, rx));
    }
}

fn texture_of(ctx: &egui::Context, name: &str, w: usize, h: usize, rgb: &[Rgb]) -> egui::TextureHandle {
    let pixels = rgb.iter().map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).collect();
    ctx.load_texture(name, egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels }, egui::TextureOptions::NEAREST)
}

impl Limoniter {
    /// Opens the box, with the Paint picture in front in its list and its format chosen.
    pub(super) fn open_paint_shared(&mut self) {
        let mut b = SharedBox::new();
        if let Some(tab) = self.docs[self.active].paint.as_deref() {
            let page = &tab.editor.page;
            if page.is_indexed() && shared::usable(&page.format) {
                b.colours = page.palette.len();
                b.set_format(page.format.clone());
                b.planes = page.plane_count().clamp(1, page.format.max_planes.max(1));
                b.set_format(page.format.clone());
            }
            if page.is_indexed() || page.format.kind == crate::paint::format::Kind::TrueColour {
                b.add(self.docs[self.active].untitled.clone(), Some(self.docs[self.active].id), shared::image_of(page), page.is_indexed().then(|| page.palette.colours.clone()));
            }
        }
        self.paint_shared = Some(Box::new(b));
    }

    /// The Paint pictures that are open, by their document's number and name.
    pub(super) fn paint_names(&self) -> Vec<(u64, String)> {
        self.docs.iter().filter(|d| d.paint.is_some()).map(|d| (d.id, d.path.as_deref().and_then(|p| p.file_name()).map_or_else(|| d.untitled.clone(), |n| n.to_string_lossy().into_owned()))).collect()
    }

    pub(super) fn paint_shared_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_shared.take() else { return };
        b.keep_up(ctx);
        let open_pictures: Vec<(u64, String)> = self.paint_names().into_iter().filter(|(id, _)| !b.pictures.iter().any(|p| p.doc == Some(*id))).collect();
        let mut open = true;
        let mut reply = Reply::Stay;
        crate::fit::Dialog::new(tr("Shared palette")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 120.0).max(240.0)).show(ui, |ui| reply = shared_ui(ui, &mut b, &open_pictures));
        });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Close;
        }
        match reply {
            Reply::Stay => {}
            Reply::Close => return,
            Reply::AddOpen(doc) => {
                if let Some(d) = self.docs.iter().find(|d| d.id == doc)
                    && let Some(tab) = d.paint.as_deref()
                {
                    let page = &tab.editor.page;
                    let name = d.path.as_deref().and_then(|p| p.file_name()).map_or_else(|| d.untitled.clone(), |n| n.to_string_lossy().into_owned());
                    b.add(name, Some(doc), shared::image_of(page), page.is_indexed().then(|| page.palette.colours.clone()));
                }
            }
            Reply::AddFiles => {
                if let Some(paths) = crate::sys_dialogs::file_dialog().set_title(tr("Pictures for the shared palette")).add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "bmp", "webp", "gif", "iff", "ilbm", "lbm", "ora"]).add_filter(tr("All files"), &["*"]).pick_files() {
                    let mut failed = Vec::new();
                    for path in paths {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| paint_import::read_source(&name, bytes)) {
                            Ok(image) => b.add(name, None, image, None),
                            Err(e) => failed.push(format!("{name}: {e}")),
                        }
                    }
                    if !failed.is_empty() {
                        b.note = failed.join("\n");
                    }
                }
            }
            Reply::Apply => b.note = self.apply_shared_palette(&b),
            Reply::OpenNew => b.note = self.open_shared_as_new(&b),
            Reply::Save(kind) => b.note = save_palette(&b, kind),
        }
        self.paint_shared = Some(b);
    }

    /// Each Paint picture in the list remapped to the palette, as one undo step each; what couldn't be is said.
    pub(super) fn apply_shared_palette(&mut self, b: &SharedBox) -> String {
        let Some(shown) = b.shown.as_ref().filter(|s| s.made.key == b.key()) else { return tr("The palette is still being made.").to_string() };
        let (mut done, mut notes) = (0, Vec::new());
        for pic in b.pictures.iter().filter(|p| p.doc.is_some()) {
            let Some(d) = self.docs.iter_mut().find(|d| Some(d.id) == pic.doc) else { continue };
            let Some(tab) = d.paint.as_deref_mut() else { continue };
            if let Some(why) = shared::why_not(&tab.editor.page, shown.made.palette.len()) {
                notes.push(format!("{}: {}", pic.name, why));
                continue;
            }
            let (palette, surfaces) = shared::applied(&tab.editor.page, &shown.made.palette, b.dither, b.strength);
            tab.editor.remap_to("Shared palette", palette, surfaces);
            done += 1;
        }
        let mut out = tf!("The palette was applied to {done} pictures.");
        for n in notes {
            out.push('\n');
            out.push_str(&n);
        }
        out
    }

    /// The file pictures converted into new Paint pictures of the target's format.
    fn open_shared_as_new(&mut self, b: &SharedBox) -> String {
        let Some(shown) = b.shown.as_ref().filter(|s| s.made.key == b.key()) else { return tr("The palette is still being made.").to_string() };
        let mut made = 0;
        for pic in b.pictures.iter().filter(|p| p.doc.is_none()) {
            let page = shared_page(&b.format, b.planes, &shown.made.palette, &pic.image, &pic.name, b.dither, b.strength, b.placing);
            self.open_paint_page(page, None);
            made += 1;
        }
        if made == 0 { tr("There are no file pictures in the list.").to_string() } else { tf!("{made} new pictures were opened.") }
    }
}

/// A new picture of the format with the palette, the image converted onto it.
#[allow(clippy::too_many_arguments)]
fn shared_page(format: &Format, planes: u8, palette: &Palette, image: &Image, name: &str, dither: Dither, strength: f32, placing: Placing) -> crate::paint::page::Page {
    let format = if format.depth_choosable() { format.with_planes(planes.max(1)) } else { format.clone() };
    let mut page = crate::paint::page::Page::new(format);
    page.palette = palette.clone();
    let mut o = Options::for_page(&page);
    o.colours = Colours::Keep;
    o.dither = dither;
    o.strength = strength;
    o.placing = placing;
    o.border = 0;
    let converted = paint_import::convert(&page, image, name, &o);
    page.layers[0].surface = converted.layer.surface;
    page
}

/// Writes the palette in the form asked for, and says what came of it.
fn save_palette(b: &SharedBox, kind: Save) -> String {
    let Some(shown) = b.shown.as_ref().filter(|s| s.made.key == b.key()) else { return tr("The palette is still being made.").to_string() };
    let colours = &shown.made.palette.colours;
    let (title, name, ext, label) = match kind {
        Save::Gpl => (tr("Save the palette as a GIMP palette"), "shared.gpl", "gpl", tr("GIMP palette")),
        Save::Pal => (tr("Save the palette as a Paint Shop Pro palette"), "shared.pal", "pal", tr("Paint Shop Pro palette")),
        Save::Act => (tr("Save the palette as a Photoshop colour table"), "shared.act", "act", tr("Photoshop colour table")),
        Save::Hex => (tr("Save the palette as a Lospec palette"), "shared.hex", "hex", tr("Lospec palette")),
        Save::Ase => (tr("Save the palette as Adobe swatches"), "shared.ase", "ase", tr("Adobe swatches")),
        Save::Source => (tr("Save the palette as assembler source"), "palette.s", "s", tr("Assembler source")),
    };
    let Some(path) = crate::sys_dialogs::file_dialog().set_title(title).set_file_name(name).add_filter(label, &[ext]).save_file() else { return String::new() };
    let bytes: Vec<u8> = match kind {
        Save::Gpl => shared::gpl("Shared palette", colours).into_bytes(),
        Save::Pal => shared::jasc(colours).into_bytes(),
        Save::Act => shared::act(colours),
        Save::Hex => crate::paint::palette_formats::hex(colours).into_bytes(),
        Save::Ase => crate::paint::palette_formats::ase("Shared palette", colours, None),
        Save::Source => shared::source("palette", colours, Words::of(&b.format)).into_bytes(),
    };
    match std::fs::write(&path, bytes) {
        Ok(()) => tf!("Saved {}.", path.display()),
        Err(e) => tf!("Couldn't save {}.\n\n{e}", path.display()),
    }
}

fn swatches(ui: &mut egui::Ui, palette: &Palette, fixed: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        ui.set_max_width(480.0);
        for (i, c) in palette.colours.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
            if i < fixed {
                ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.5, ui.visuals().strong_text_color()), egui::StrokeKind::Inside);
            }
            let fixed_note = if i < fixed { tr(" (kept)") } else { "" };
            response.on_hover_text(format!("{} {i}: #{:02x}{:02x}{:02x}{fixed_note}", tr("Colour"), c[0], c[1], c[2]));
        }
    });
}

fn shared_ui(ui: &mut egui::Ui, b: &mut SharedBox, open_pictures: &[(u64, String)]) -> Reply {
    let mut reply = Reply::Stay;
    // ---- The pictures ----
    ui.strong(tr("Pictures"));
    let mut remove = None;
    for (n, pic) in b.pictures.iter_mut().enumerate() {
        if pic.thumb.is_none() {
            let side = THUMB_SIDE as usize * 2;
            let (w, h) = (pic.image.width.max(1), pic.image.height.max(1));
            let k = (side as f32 / w.max(h) as f32).min(1.0);
            let (tw, th) = (((w as f32 * k).round() as usize).max(1), ((h as f32 * k).round() as usize).max(1));
            let pixels = crate::quantise::scale(&pic.image, tw, th, 1.0, crate::quantise::Fit::Stretch, crate::quantise::Filter::Lanczos);
            let rgb: Vec<Rgb> = pixels.iter().map(|c| c.map(|v| v.round().clamp(0.0, 255.0) as u8)).collect();
            pic.thumb = Some(texture_of(ui.ctx(), &format!("shared-thumb-{}", pic.id), tw, th, &rgb));
        }
        ui.horizontal(|ui| {
            if let Some(t) = &pic.thumb {
                let size = t.size_vec2();
                ui.add_sized([THUMB_SIDE, THUMB_SIDE], egui::Image::new((t.id(), size * (THUMB_SIDE / size.x.max(size.y)))));
            }
            ui.vertical(|ui| {
                let kind = if pic.doc.is_some() { tr("open picture") } else { tr("file") };
                ui.label(format!("{}  ({}\u{D7}{}, {kind})", pic.name, pic.image.width, pic.image.height));
                ui.horizontal(|ui| {
                    ui.label(tr("Weight"));
                    ui.add(egui::Slider::new(&mut pic.weight, 1..=shared::MOST_WEIGHT)).on_hover_text(tr("A picture of a greater weight gets more of the colours"));
                    if ui.button(tr("Remove")).clicked() {
                        remove = Some(n);
                    }
                });
            });
        });
    }
    if let Some(n) = remove {
        b.pictures.remove(n);
    }
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!open_pictures.is_empty(), |ui| {
            crate::fit::menu_button(ui, tr("Add an open picture"), |ui| {
                for (doc, name) in open_pictures {
                    if ui.button(name).clicked() {
                        reply = Reply::AddOpen(*doc);
                        ui.close();
                    }
                }
            });
        });
        if ui.button(tr("Add files\u{2026}")).clicked() {
            reply = Reply::AddFiles;
        }
    });
    ui.separator();
    // ---- The target ----
    ui.strong(tr("Target"));
    egui::Grid::new("paint-shared-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Machine"));
        let mut chosen = None;
        egui::ComboBox::from_id_salt("paint-shared-format").width(380.0).selected_text(b.format.name).show_ui(ui, |ui| {
            for f in Format::presets().into_iter().filter(shared::usable) {
                if ui.selectable_label(f.id == b.format.id, format!("{}: {}", f.group, f.name)).clicked() {
                    chosen = Some(f);
                }
            }
        });
        if let Some(f) = chosen {
            b.set_format(f);
        }
        ui.end_row();
        ui.label(tr("Colours"));
        let most = shared::most_colours(&b.format);
        if b.format.depth_choosable() {
            let top = b.format.max_planes;
            egui::ComboBox::from_id_salt("paint-shared-planes").selected_text(paint_new_host::depth_label(b.planes.clamp(1, top))).show_ui(ui, |ui| {
                for p in 1..=top {
                    ui.selectable_value(&mut b.planes, p, paint_new_host::depth_label(p));
                }
            });
            b.colours = 1 << b.planes;
        } else {
            ui.add(egui::Slider::new(&mut b.colours, 2..=most));
        }
        ui.end_row();
        ui.label(tr("Fixed colours"));
        ui.vertical(|ui| {
            ui.checkbox(&mut b.keep_background, tr("Keep colour 0 as the background")).on_hover_text(tr("The first colour of the first open picture stays as it is (black without one)"));
            let most_kept = b.count().saturating_sub(1);
            b.keep_first = b.keep_first.min(most_kept);
            ui.add(egui::Slider::new(&mut b.keep_first, 0..=most_kept).text(tr("Keep the first colours"))).on_hover_text(tr("For sprites or a shared screen: the first colours of the first open picture stay as they are"));
        });
        ui.end_row();
        ui.label(tr("Dither"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("paint-shared-dither").selected_text(tr(b.dither.name())).show_ui(ui, |ui| {
                for d in Dither::ALL {
                    ui.selectable_value(&mut b.dither, d, tr(d.name())).on_hover_text(tr(d.note()));
                }
            });
            ui.add_enabled(b.dither != Dither::None, egui::Slider::new(&mut b.strength, 0.0..=1.0).text(tr("Strength")));
        });
        ui.end_row();
        ui.label(tr("New pictures"));
        egui::ComboBox::from_id_salt("paint-shared-placing").selected_text(tr(b.placing.name())).show_ui(ui, |ui| {
            // Resize needs a picture to zoom and move by hand, so it's for converting one picture.
            for p in Placing::ALL.into_iter().filter(|&p| p != Placing::Zoom) {
                ui.selectable_value(&mut b.placing, p, tr(p.name()));
            }
        });
        ui.end_row();
    });
    ui.separator();
    // ---- The palette and the previews ----
    ui.strong(tr("Palette"));
    if b.pictures.len() < 2 {
        ui.weak(tr("Add two or more pictures to share a palette between them."));
    }
    let fixed = b.fixed_count();
    let current = b.shown.as_ref().is_some_and(|s| s.made.key == b.key());
    if let Some(s) = &b.shown {
        swatches(ui, &s.made.palette, fixed);
        ui.horizontal_wrapped(|ui| {
            for (pic, (texture, preview)) in b.pictures.iter().zip(s.textures.iter().zip(&s.made.previews)) {
                if !s.made.key.pictures.iter().any(|(id, _)| *id == pic.id) {
                    continue;
                }
                ui.vertical(|ui| {
                    let natural = texture.size_vec2();
                    let k = 160.0 / natural.x.max(natural.y);
                    let shown = ui.add(egui::Image::new((texture.id(), natural * k)).sense(egui::Sense::hover()));
                    crate::loupe::over(ui, &shown, texture.id(), [preview.width, preview.height], shown.rect);
                    ui.label(format!("{}\n{}", pic.name, tf!("Average error {:.1}", preview.error * 100.0)));
                });
            }
        });
    }
    if !current && !b.pictures.is_empty() {
        ui.weak(tr("Making the palette\u{2026}"));
    }
    ui.separator();
    // ---- Then ----
    ui.horizontal_wrapped(|ui| {
        let has = |f: &dyn Fn(&Pic) -> bool| b.pictures.iter().any(f);
        let (open_ones, file_ones) = (has(&|p| p.doc.is_some()), has(&|p| p.doc.is_none()));
        if ui.add_enabled(current && open_ones, egui::Button::new(tr("Apply to the open pictures"))).on_hover_text(tr("Each open picture is remapped to the palette, as one step you can undo")).clicked() {
            reply = Reply::Apply;
        }
        if ui.add_enabled(current && file_ones, egui::Button::new(tr("Open as new pictures"))).on_hover_text(tr("The pictures from files, converted into new pictures of the machine's format")).clicked() {
            reply = Reply::OpenNew;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Save the palette"));
        for (label, kind) in [(".gpl", Save::Gpl), (".pal", Save::Pal), (".act", Save::Act), (".hex", Save::Hex), (".ase", Save::Ase), (tr("Assembler source"), Save::Source)] {
            if ui.add_enabled(current, egui::Button::new(label)).clicked() {
                reply = Reply::Save(kind);
            }
        }
    });
    if !b.note.is_empty() {
        ui.label(&b.note);
    }
    ui.add_space(4.0);
    if ui.button(tr("Close")).clicked() {
        reply = Reply::Close;
    }
    reply
}

#[cfg(test)]
impl SharedBox {
    pub(super) fn picture_count(&self) -> usize {
        self.pictures.len()
    }

    pub(super) fn first_doc(&self) -> Option<u64> {
        self.pictures.first().and_then(|p| p.doc)
    }

    pub(super) fn add_open(&mut self, doc: u64, docs: &mut [Document]) {
        let d = docs.iter().find(|d| d.id == doc).unwrap();
        let page = &d.paint.as_deref().unwrap().editor.page;
        self.add(d.untitled.clone(), Some(doc), shared::image_of(page), Some(page.palette.colours.clone()));
    }

    pub(super) fn is_ready(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| s.made.key == self.key())
    }

    pub(super) fn palette(&self) -> Option<&Palette> {
        self.shown.as_ref().map(|s| &s.made.palette)
    }
}
