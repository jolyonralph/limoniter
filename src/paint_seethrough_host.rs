//! The small box that asks what to do with a picture's see-through places when it is saved: flatten them onto a colour
//! of the palette, keep them see-through where the file can, or save a sprite with a one-bit mask beside it. It shows
//! what each choice makes. The choice is kept with the picture, so Save doesn't ask again; Save As does.
//! The sums are `paint::seethrough`.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::files::{self, FileKind};
use crate::paint::page::Page;
use crate::paint::palette::Rgb;
use crate::paint::seethrough::{self, Choice, Handling};
use egui::{Color32, Sense, Stroke, StrokeKind, vec2};

/// The box while it is open.
pub(super) struct SeeBox {
    /// The Paint tab, by its document's number, and the file about to be written.
    doc: u64,
    path: PathBuf,
    kind: FileKind,
    choice: Choice,
    /// The pictures shown, and the choice they were made for.
    shown: Option<(Choice, egui::TextureHandle, Option<egui::TextureHandle>)>,
}

/// The side the preview is shrunk to fit.
const SIDE: usize = 160;

/// Red, green, blue as a preview pixel: the grey squares of the checkerboard where it is clear.
fn preview_image(rgb: &[Rgb], solid: &[bool], width: usize, height: usize) -> egui::ColorImage {
    let k = width.max(height).div_ceil(SIDE).max(1);
    let (w, h) = (width.div_ceil(k), height.div_ceil(k));
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let at = (y * k).min(height - 1) * width + (x * k).min(width - 1);
            pixels.push(if solid[at] {
                Color32::from_rgb(rgb[at][0], rgb[at][1], rgb[at][2])
            } else if (x / 4 + y / 4) % 2 == 0 {
                Color32::from_gray(204)
            } else {
                Color32::from_gray(153)
            });
        }
    }
    egui::ColorImage::new([w, h], pixels)
}

fn mask_image(solid: &[bool], inverted: bool, width: usize, height: usize) -> egui::ColorImage {
    let rgb: Vec<Rgb> = solid.iter().map(|&s| if s != inverted { [255, 255, 255] } else { [0, 0, 0] }).collect();
    preview_image(&rgb, &vec![true; solid.len()], width, height)
}

/// What the PNG of this choice is: with the clear places as a tRNS entry when it can be, or with alpha.
pub(super) fn png_for(page: &Page, choice: Option<&Choice>) -> Result<Vec<u8>, String> {
    match choice {
        Some(c) if c.handling == Handling::Keep => seethrough::keep_png(page, c.index).unwrap_or_else(|| files::png_bytes(page)),
        _ => files::png_bytes(page),
    }
}

impl Limoniter {
    /// Before a save: opens the box when the picture has see-through places and the choice hasn't been made (or Save As
    /// asks again). True when the box was opened, and the save waits for it.
    pub(super) fn paint_see_through_asked(&mut self, index: usize, path: &Path, force: bool) -> bool {
        let Some(tab) = self.docs[index].paint.as_deref_mut() else { return false };
        let name = path.to_string_lossy();
        let page = &tab.editor.page;
        let Some(kind) = FileKind::of_name(&name).or(Some(FileKind::OpenRaster)) else { return false };
        if !seethrough::asks(kind) || crate::paint::cell_files::CellFile::of_name(&name, page.format.id).is_some() || crate::paint::cell_files::is_cell_name(&name) {
            return false;
        }
        if std::mem::take(&mut tab.see_just_asked) || (!force && tab.see_through.is_some()) || !files::has_transparency(page) {
            return false;
        }
        let background = if page.is_indexed() { tab.editor.bg } else { 0 };
        let mut choice = tab.see_through.unwrap_or(Choice::first(kind, background));
        if choice.handling == Handling::Keep && !seethrough::can_keep(kind) {
            choice.handling = Handling::Flatten;
        }
        let doc = self.docs[index].id;
        self.paint_see = Some(Box::new(SeeBox { doc, path: path.to_path_buf(), kind, choice, shown: None }));
        true
    }

    pub(super) fn paint_see_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_see.take() else { return };
        let Some(index) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[index].paint.as_deref() else { return };
        let page = &tab.editor.page;
        // The pictures, made again only when the choice changes.
        if b.shown.as_ref().map(|s| s.0) != Some(b.choice) {
            let made = seethrough::prepare(page, &b.choice, b.kind);
            let (rgb, solid) = seethrough::preview(&made.page);
            let main = preview_image(&rgb, &solid, page.width, page.height);
            let mask = made.mask.as_ref().map(|m| mask_image(m, b.choice.inverted, page.width, page.height));
            let load = |name: &str, image| ctx.load_texture(name, image, egui::TextureOptions::NEAREST);
            b.shown = Some((b.choice, load("paint-see-main", main), mask.map(|m| load("paint-see-mask", m))));
        }
        let (mut save, mut cancel, mut open) = (false, false, true);
        let colours = page.palette.colours.clone();
        let stem = b.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mask_name = seethrough::mask_name(&stem, b.kind);
        let top = colours.len().saturating_sub(1).min(255) as u8;
        crate::fit::Dialog::new(tr("See-through places")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(tr("Some places of this picture have nothing on them. What should the file have there?"));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(330.0);
                    let c = &mut b.choice;
                    ui.radio_value(&mut c.handling, Handling::Flatten, tr("Flatten onto a colour of the palette"));
                    if c.handling == Handling::Flatten {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
                            for (i, col) in colours.iter().enumerate().take(256) {
                                let (rect, r) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::click());
                                ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(col[0], col[1], col[2]));
                                if usize::from(c.colour) == i {
                                    ui.painter().rect_stroke(rect, 0.0, Stroke::new(2.0, Color32::from_rgb(255, 210, 0)), StrokeKind::Inside);
                                }
                                if r.clicked() {
                                    c.colour = i as u8;
                                }
                                r.on_hover_text(tf!("Colour {i}"));
                            }
                        });
                    }
                    let can = seethrough::can_keep(b.kind);
                    ui.add_enabled_ui(can, |ui| {
                        ui.radio_value(&mut c.handling, Handling::Keep, tr("Keep them see-through")).on_disabled_hover_text(tr("This kind of file can't hold see-through places"));
                    });
                    if c.handling == Handling::Keep && b.kind == FileKind::Iff {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut c.colour_key, false, tr("A mask plane"));
                            ui.selectable_value(&mut c.colour_key, true, tr("A transparent colour"));
                            if c.colour_key {
                                ui.add(egui::DragValue::new(&mut c.index).range(0..=top));
                            }
                        });
                    }
                    ui.radio_value(&mut c.handling, Handling::Sprite, tr("Save as a sprite and a mask"));
                    if c.handling == Handling::Sprite {
                        ui.horizontal(|ui| {
                            ui.label(tr("See-through places are colour"));
                            ui.add(egui::DragValue::new(&mut c.index).range(0..=top));
                        });
                        ui.checkbox(&mut c.inverted, tr("Invert the mask")).on_hover_text(tr("Set where the picture is see-through, for machines that AND with the opposite sense"));
                        ui.label(egui::RichText::new(tf!("The mask is saved beside it as {mask_name}: a set bit is a solid pixel.")).weak());
                    }
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    if let Some((_, main, mask)) = &b.shown {
                        ui.label(tr("What is saved"));
                        ui.image((main.id(), main.size_vec2()));
                        if let Some(m) = mask {
                            ui.label(tr("The mask"));
                            ui.image((m.id(), m.size_vec2()));
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Save")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().egui_wants_keyboard_input() {
                    save = true;
                }
                if ui.button(tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if save {
            if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                tab.see_through = Some(b.choice);
                tab.see_just_asked = true;
            }
            self.paint_write_asking(index, &b.path, true);
        } else if open && !cancel && !escape {
            self.paint_see = Some(b);
        }
    }
}

/// The mask of a sprite written beside it, as `name_mask.png` (or `.iff`), in the same folder.
pub(super) fn write_mask(path: &Path, kind: FileKind, page: &Page, solid: &[bool], inverted: bool) -> Result<(), String> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = seethrough::mask_file(kind, page.width, page.height, solid, inverted)?;
    crate::codec::write_file(&path.with_file_name(seethrough::mask_name(&stem, kind)), &bytes).map_err(|e| e.to_string())
}
