//! The Tags editor, drawn in the sound preview and in the sound editor's Tags window: the usual fields by name, every
//! other field under its own id, the pictures with their kinds and sizes, and what can be done to each. It changes the
//! `Tags` it is given and says what the window should do (open a picture in Paint, save, revert).

use crate::i18n::{tf, tr};
use crate::sound_tags::{self as st, Container, Field, PICTURE_KINDS, Picture, Std, Tags};
use crate::theme;
use eframe::egui::{self, RichText, Ui};
use std::collections::HashMap;

/// What the editor asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A new square picture of this many pixels in Paint, joined to the tags.
    NewInPaint(u32),
    /// The picture opened in Paint, joined to the tags.
    EditInPaint(usize),
    Revert,
    SaveTags,
}

/// What a frame of the editor did.
#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    pub acts: Vec<Act>,
    /// A box was clicked into, or something was added or taken away: what is typed next is a new step of undo.
    pub fresh: bool,
}

/// What the editor remembers between frames.
pub struct TagsUi {
    add_id: String,
    add_value: String,
    new_size: u32,
    textures: HashMap<u64, egui::TextureHandle>,
    /// A word on what just happened (a picture saved, a picture that couldn't be read).
    pub note: String,
}

impl Default for TagsUi {
    fn default() -> TagsUi {
        TagsUi { add_id: String::new(), add_value: String::new(), new_size: 500, textures: HashMap::new(), note: String::new() }
    }
}

/// A picture file's bytes as a PNG or JPEG for the tags: those two as they are, any other picture made PNG.
pub fn picture_from_file(name: &str, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if st::media_type_of(&bytes).is_some() {
        return Ok(bytes);
    }
    let page = crate::paint::files::load(name, bytes)?;
    crate::paint::files::png_bytes(&page)
}

/// A blank white square for a new picture in Paint, as a PNG.
pub fn blank_square(size: u32) -> Result<Vec<u8>, String> {
    let n = size.clamp(1, 4096) as usize;
    crate::paint::files::rgba_png(n, n, &vec![255u8; n * n * 4])
}

fn sample_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ bytes.len() as u64;
    let step = (bytes.len() / 256).max(1);
    for b in bytes.iter().step_by(step).chain(bytes.iter().rev().take(32)) {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn size_text(n: usize) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / f64::from(1 << 20)) } else if n >= 1024 { format!("{:.1} KB", n as f64 / 1024.0) } else { format!("{n} bytes") }
}

impl TagsUi {
    fn thumbnail(&mut self, ui: &Ui, p: &Picture) -> Option<egui::TextureHandle> {
        let key = sample_hash(&p.bytes);
        if let Some(t) = self.textures.get(&key) {
            return Some(t.clone());
        }
        let small = crate::cover_art::small(&crate::sound::Picture { media_type: p.media_type.clone(), bytes: p.bytes.clone() }, 96)?;
        let image = egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba);
        let texture = ui.ctx().load_texture(format!("tag-picture-{key}"), image, egui::TextureOptions::LINEAR);
        if self.textures.len() > 24 {
            self.textures.clear();
        }
        self.textures.insert(key, texture.clone());
        Some(texture)
    }
}

/// A one-line box that notes when it is clicked into and when its text changes. Its id is its own (`salt`), not
/// its place among what's drawn before it: typing the first letter into an empty field makes the field, which
/// changed what came before it, and a box known by its place lost the keys after one letter.
fn line(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, text: &mut String, width: f32, hint: &str, out: &mut Outcome) -> bool {
    let r = ui.add(egui::TextEdit::singleline(text).id_salt(("tag-field", salt)).desired_width(width).hint_text(hint));
    if r.gained_focus() {
        out.fresh = true;
    }
    r.changed()
}

/// Draws the editor. `dirty` says the tags differ from what they were; `can_save` that Save tags can do something.
pub fn show(ui: &mut Ui, tags: &mut Tags, state: &mut TagsUi, dirty: bool, can_save: bool) -> Outcome {
    let mut out = Outcome::default();
    let container = tags.container;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(container.label())).strong());
        if matches!(container, Container::Mp3 | Container::Wav | Container::Aiff) {
            let mut v = tags.id3_out;
            egui::ComboBox::from_id_salt("tags-id3-version").selected_text(if v == 3 { "ID3v2.3" } else { "ID3v2.4" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut v, 3, "ID3v2.3");
                ui.selectable_value(&mut v, 4, "ID3v2.4");
            });
            if v != tags.id3_out {
                tags.id3_out = v;
                out.changed = true;
                out.fresh = true;
            }
        }
        if ui.add_enabled(dirty, egui::Button::new(tr("Revert"))).on_hover_text(tr("Put the tags back as they were when you started")).clicked() {
            out.acts.push(Act::Revert);
            out.fresh = true;
        }
        if ui.add_enabled(can_save, egui::Button::new(tr("Save tags"))).on_hover_text(tr("Save the file, with these tags and the sound as it is")).clicked() {
            out.acts.push(Act::SaveTags);
        }
    });
    ui.add_space(4.0);
    pictures_section(ui, tags, state, &mut out);
    ui.add_space(8.0);

    // The usual fields.
    let claimed = tags.claimed();
    egui::Grid::new("tags-usual").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        for std in Std::ALL {
            if matches!(std, Std::TrackTotal | Std::DiscTotal) || !std.offered(container) {
                continue;
            }
            ui.label(RichText::new(tr(std.label())).color(theme::text_dim()));
            let width = (ui.available_width() - 18.0).max(60.0);
            match std {
                Std::Track | Std::Disc => {
                    let total = if std == Std::Track { Std::TrackTotal } else { Std::DiscTotal };
                    ui.horizontal(|ui| {
                        let mut n = st::shown(&tags.get(std));
                        if line(ui, std.label(), &mut n, 52.0, "", &mut out) {
                            tags.set(std, &st::unshown(&n));
                            out.changed = true;
                        }
                        ui.label(tr("of"));
                        let mut t = st::shown(&tags.get(total));
                        if line(ui, total.label(), &mut t, 52.0, "", &mut out) {
                            tags.set(total, &st::unshown(&t));
                            out.changed = true;
                        }
                    });
                }
                Std::Genre => {
                    ui.horizontal(|ui| {
                        let mut text = st::shown(&tags.get(std));
                        if line(ui, std.label(), &mut text, (width - 28.0).max(40.0), "", &mut out) {
                            tags.set(std, &st::unshown(&text));
                            out.changed = true;
                        }
                        crate::fit::menu_button(ui, "\u{25BE}", |ui| {
                            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                                for g in st::GENRES {
                                    if ui.button(g).clicked() {
                                        tags.set(std, g);
                                        out.changed = true;
                                        out.fresh = true;
                                        ui.close();
                                    }
                                }
                            });
                        })
                        .response
                        .on_hover_text(tr("The list of genres"));
                    });
                }
                _ if std.long() => {
                    let mut text = st::shown(&tags.get(std));
                    let r = ui.add(egui::TextEdit::multiline(&mut text).id_salt(("tag-field", std.label())).desired_rows(2).desired_width(width));
                    if r.gained_focus() {
                        out.fresh = true;
                    }
                    if r.changed() {
                        tags.set(std, &st::unshown(&text));
                        out.changed = true;
                    }
                }
                _ => {
                    let mut text = st::shown(&tags.get(std));
                    if line(ui, std.label(), &mut text, width, "", &mut out) {
                        tags.set(std, &st::unshown(&text));
                        out.changed = true;
                    }
                }
            }
            ui.end_row();
        }
    });

    // Everything else, under its own id.
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Other fields")).strong());
    let mut remove = None;
    let others: Vec<usize> = (0..tags.fields.len()).filter(|i| !claimed.contains(i)).collect();
    if others.is_empty() {
        ui.label(RichText::new(tr("None.")).color(theme::text_faint()));
    }
    egui::Grid::new("tags-other").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
        for i in others {
            let field = &mut tags.fields[i];
            ui.label(RichText::new(&field.id).monospace().color(theme::text_dim()));
            if field.binary.is_some() {
                ui.label(RichText::new(&field.value).color(theme::text_faint()));
            } else {
                let mut text = st::shown(&field.value);
                if line(ui, ("other", field.id.clone(), i), &mut text, (ui.available_width() - 48.0).max(60.0), "", &mut out) {
                    field.value = st::unshown(&text);
                    out.changed = true;
                }
            }
            if ui.small_button("\u{D7}").on_hover_text(tr("Remove this field")).clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        tags.fields.remove(i);
        out.changed = true;
        out.fresh = true;
    }
    ui.horizontal(|ui| {
        line(ui, "add-id", &mut state.add_id, 90.0, tr("Field id"), &mut out);
        line(ui, "add-value", &mut state.add_value, (ui.available_width() - 70.0).max(60.0), tr("Its text"), &mut out);
        let id = st::normal_id(container, &state.add_id);
        if ui.add_enabled(!id.is_empty(), egui::Button::new(tr("Add"))).on_hover_text(tr("Add a field under this id")).clicked() {
            let mut f = Field::new(&id, &st::unshown(&state.add_value));
            if id.starts_with("COMM:") || id.starts_with("USLT:") {
                f.lang = "eng".into();
            }
            tags.fields.push(f);
            state.add_id.clear();
            state.add_value.clear();
            out.changed = true;
            out.fresh = true;
        }
    });
    out
}

/// The pictures: each with its kind, size and description, and what can be done to it.
fn pictures_section(ui: &mut Ui, tags: &mut Tags, state: &mut TagsUi, out: &mut Outcome) {
    let container = tags.container;
    ui.label(RichText::new(tr("Pictures")).strong());
    if !container.pictures() {
        ui.label(RichText::new(tr("This kind of file can't hold pictures.")).color(theme::text_faint()));
        return;
    }
    if tags.pictures.is_empty() {
        ui.label(RichText::new(tr("None.")).color(theme::text_faint()));
    }
    let mut remove = None;
    for i in 0..tags.pictures.len() {
        ui.separator();
        let texture = state.thumbnail(ui, &tags.pictures[i]);
        ui.horizontal(|ui| {
            match &texture {
                Some(t) => {
                    ui.add(egui::Image::new((t.id(), t.size_vec2())));
                }
                None => {
                    ui.label(RichText::new(tr("(can't be shown)")).color(theme::text_faint()));
                }
            }
            ui.vertical(|ui| {
                let p = &mut tags.pictures[i];
                let mut kind = p.kind.min(20);
                egui::ComboBox::from_id_salt(("tags-picture-kind", i)).selected_text(tr(PICTURE_KINDS[usize::from(kind)])).show_ui(ui, |ui| {
                    for (k, name) in PICTURE_KINDS.iter().enumerate() {
                        ui.selectable_value(&mut kind, k as u8, tr(name));
                    }
                });
                if kind != p.kind {
                    p.kind = kind;
                    out.changed = true;
                    out.fresh = true;
                }
                let shape = match p.size() {
                    Some((w, h)) => format!("{w} \u{D7} {h}"),
                    None => tr("size unknown").to_string(),
                };
                let format = if p.is_png() { "PNG" } else if p.is_jpeg() { "JPEG" } else { &p.media_type };
                ui.label(RichText::new(format!("{shape}, {format}, {}", size_text(p.bytes.len()))).color(theme::text_dim()));
                if line(ui, ("picture", i), &mut p.description, ui.available_width().max(60.0), tr("Description"), out) {
                    out.changed = true;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Edit in Limonite Paint")).on_hover_text(tr("Open the picture in Paint, joined to the tags: Paint's Save puts it back")).clicked() {
                out.acts.push(Act::EditInPaint(i));
            }
            let side = crate::cover_art::FOR_TAGS;
            let ready = tags.pictures[i].is_jpeg() && tags.pictures[i].size().is_some_and(|(w, h)| w.min(h) as usize == side);
            let scale = ui
                .add_enabled(!ready, egui::Button::new(tf!("Scale to {side} px")))
                .on_hover_text(tf!("Make the picture {side} pixels on its shorter side ({side} \u{D7} {side} when it's square), as a JPEG made the way music players read best"))
                .on_disabled_hover_text(tf!("It's already a JPEG {side} pixels on its shorter side"));
            if scale.clicked() {
                let p = &tags.pictures[i];
                let was = p.bytes.len();
                match crate::cover_art::for_tags(&crate::sound::Picture { media_type: p.media_type.clone(), bytes: p.bytes.clone() }, side) {
                    Ok((w, h, bytes)) => {
                        state.note = tf!("Scaled to {w} \u{D7} {h}: {} became {}", size_text(was), size_text(bytes.len()));
                        let p = &mut tags.pictures[i];
                        p.bytes = bytes.into();
                        p.media_type = "image/jpeg".into();
                        out.changed = true;
                        out.fresh = true;
                    }
                    Err(e) => state.note = tf!("Couldn't scale the picture: {e}"),
                }
            }
            if ui.button(tr("Save the picture\u{2026}")).on_hover_text(tr("Save the picture as a file")).clicked() && !cfg!(test) {
                let p = &tags.pictures[i];
                let ending = if p.is_jpeg() { "jpg" } else { "png" };
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the picture")).set_file_name(format!("cover.{ending}")).add_filter(tr("Picture"), &[ending]).save_file() {
                    state.note = match std::fs::write(&path, &p.bytes[..]) {
                        Ok(()) => tf!("Saved {}", path.display()),
                        Err(e) => tf!("Couldn't save {}: {e}", path.display()),
                    };
                }
            }
            if ui.button(tr("Remove")).on_hover_text(tr("Take this picture out of the tags")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        tags.pictures.remove(i);
        out.changed = true;
        out.fresh = true;
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Add from a file\u{2026}")).on_hover_text(tr("A PNG or JPEG is kept as it is; any other picture is made a PNG")).clicked() && !cfg!(test) {
            let file = crate::sys_dialogs::file_dialog().set_title(tr("Add a picture")).add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm", "pcx", "ico"]).pick_file();
            if let Some(path) = file {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| picture_from_file(&name, b)) {
                    Ok(bytes) => {
                        let kind = if tags.pictures.iter().any(|p| p.kind == 3) { 0 } else { 3 };
                        if let Some(p) = Picture::from_bytes(kind, bytes) {
                            tags.pictures.push(p);
                            out.changed = true;
                            out.fresh = true;
                            state.note.clear();
                        }
                    }
                    Err(e) => state.note = tf!("Couldn't use {}: {e}", path.display()),
                }
            }
        }
        if ui.button(tr("New in Limonite Paint\u{2026}")).on_hover_text(tr("A new square picture to paint, joined to the tags")).clicked() {
            out.acts.push(Act::NewInPaint(state.new_size));
        }
        ui.add(egui::DragValue::new(&mut state.new_size).range(16..=4096).suffix(" px")).on_hover_text(tr("The size of the new picture, square"));
    });
    if !state.note.is_empty() {
        ui.label(RichText::new(&state.note).color(theme::text_faint()));
    }
}
