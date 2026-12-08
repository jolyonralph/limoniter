//! The window's side of placing another picture on a Limonite Paint page: Layer, Place a picture (a file chosen, or one
//! dropped on the canvas), Edit, Paste as a new layer, and the Sheets panel's "Put a picture on this sprite". The
//! picture's brush is made by `paint_place`; the editor holds it in Free transform and keeps it as a layer.

use super::paint_import;
use super::paint_place::{self, Fitting};
use super::paint_screen::PaintTab;
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::raster::Pt;
use crate::quantise::Image;

/// The pictures the file box lists first.
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm", "lbm", "pcx", "tga", "ico", "tif", "tiff"];

/// A picture chosen with a file box.
fn choose_picture(title: &str) -> Option<PathBuf> {
    crate::sys_dialogs::file_dialog().set_title(title).add_filter(tr("Pictures"), PICTURES).add_filter(tr("All files"), &["*"]).pick_file()
}

/// A picture file read, with the name its layer takes (the file's, without the extension).
fn read_picture(path: &Path) -> Result<(String, Image), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| tf!("Couldn't open {}.\n\n{e}", path.display()))?;
    let image = paint_import::read_source(&name, bytes).map_err(|e| tf!("Couldn't open {}.\n\n{e}", path.display()))?;
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or(name);
    Ok((stem, image))
}

impl PaintTab {
    /// The page pixel in the middle of what the window shows of the page.
    pub(super) fn view_centre(&self) -> Pt {
        let (w, h) = (self.editor.page.width as i32, self.editor.page.height as i32);
        let Some(v) = self.views.first() else { return (w / 2, h / 2) };
        let page = egui::Rect::from_min_size(v.origin, egui::vec2(w as f32 * v.sx, h as f32 * v.sy));
        let shown = v.clip.intersect(page);
        let at = if shown.is_positive() { shown.center() } else { page.center() };
        let p = v.page_pt(at);
        (p.0.clamp(0, w - 1), p.1.clamp(0, h - 1))
    }

    /// Holds a picture in Free transform to be kept as a layer: inside the selection's box when there is a selection
    /// (as `fitting` says), else at its own size round `at` (the middle of the view when it isn't given). False when
    /// there was nothing in the picture to place.
    pub(super) fn place_image(&mut self, name: &str, image: &Image, fitting: Fitting, at: Option<Pt>) -> bool {
        let within = if at.is_none() { self.editor.selection.as_ref().map(|s| s.bounds) } else { None };
        let centre = at.unwrap_or_else(|| self.view_centre());
        let fitting = if within.is_none() && fitting == Fitting::Fill { Fitting::Own } else { fitting };
        match paint_place::prepare(&self.editor.page, image, name, fitting, within, centre) {
            Some(p) => {
                self.editor.begin_placed(name, p.brush, p.at);
                true
            }
            None => false,
        }
    }

    /// Whether a picture can be placed on this page now.
    pub(super) fn can_place(&self) -> bool {
        let page = &self.editor.page;
        page.tiles.is_none() && page.plane.is_none()
    }

    /// The Sheets panel's "Put a picture on this sprite": a picture is chosen and fitted inside the sprite's box.
    pub(super) fn place_on_sprite(&mut self) -> Result<(), String> {
        let Some(path) = choose_picture(tr("Put a picture on this sprite")) else { return Ok(()) };
        let (name, image) = read_picture(&path)?;
        if !self.place_image(&name, &image, Fitting::Inside, None) {
            return Err(tf!("There is nothing to see in {}.", path.display()));
        }
        Ok(())
    }
}

impl Limoniter {
    /// Layer, Place a picture: a file is chosen and held in Free transform.
    pub(super) fn paint_place_dialog(&mut self, fitting: Fitting) {
        let Some(path) = choose_picture(tr("Place a picture")) else { return };
        self.paint_place_file(&path, fitting, None);
    }

    /// A picture file placed on the picture in front (at a page pixel, when it was dropped there).
    pub(super) fn paint_place_file(&mut self, path: &Path, fitting: Fitting, at: Option<Pt>) -> bool {
        let result = read_picture(path).and_then(|(name, image)| match self.paint_tab() {
            Some(tab) if tab.can_place() => {
                if tab.place_image(&name, &image, fitting, at) {
                    Ok(())
                } else {
                    Err(tf!("There is nothing to see in {}.", path.display()))
                }
            }
            _ => Err(tr("A picture can't be placed on this one.").to_string()),
        });
        match result {
            Ok(()) => true,
            Err(e) => {
                self.message("Limonite Paint", e);
                false
            }
        }
    }

    /// Edit, Paste as a new layer: the clipboard's picture (if the system has one) placed.
    pub(super) fn paint_paste_as_layer(&mut self, system: Option<(usize, usize, Vec<u8>)>) -> bool {
        let Some((width, height, rgba)) = system else { return false };
        let image = Image { width, height, rgba };
        let name = tr("Pasted picture");
        match self.paint_tab() {
            Some(tab) if tab.can_place() => tab.place_image(name, &image, Fitting::Inside, None),
            _ => false,
        }
    }

    /// A picture file dropped on Paint's canvas is placed where it was dropped. False when Paint isn't in front, the
    /// pointer isn't over the page's canvas or the file isn't a picture, so that it opens as a file does.
    pub(super) fn drop_on_paint(&mut self, ctx: &egui::Context, dropped: &[PathBuf]) -> bool {
        if !self.paint_front() || self.paint_import_skip {
            return false;
        }
        let Some(path) = dropped.iter().find(|p| p.is_file() && paint_import::is_importable(&p.to_string_lossy())) else { return false };
        let Some(pointer) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        let Some(tab) = self.paint_tab() else { return false };
        if !tab.can_place() || tab.chrome.iter().any(|r| r.contains(pointer)) {
            return false;
        }
        let Some(view) = tab.views.iter().find(|v| v.clip.contains(pointer)) else { return false };
        let at = view.page_pt(pointer);
        self.paint_place_file(&path.clone(), Fitting::Own, Some(at))
    }
}

impl Limoniter {
    /// What a picture of Paint can be told to do first: a picture file placed on the picture in front, as `file`, then
    /// `;fill`, or `;at=` and a page pixel as `x,y`. A skin's sprite is selected first with `;select=` and its number.
    pub(super) fn paint_place_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split(';');
        let path = PathBuf::from(parts.next().unwrap_or_default());
        let (mut fitting, mut at) = (Fitting::Inside, None);
        for part in parts {
            if part == "fill" {
                fitting = Fitting::Fill;
            } else if let Some(n) = part.strip_prefix("select=").and_then(|n| n.parse::<usize>().ok()) {
                if let Some(tab) = self.paint_tab() {
                    let sprite = tab.skin.as_deref().and_then(|s| s.sprites.get(n)).map(|n| n.sprite);
                    if let Some(sprite) = sprite {
                        tab.skin_select(sprite);
                    }
                }
            } else if let Some(v) = part.strip_prefix("at=") {
                let n: Vec<i32> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                if let [x, y] = n[..] {
                    at = Some((x, y));
                }
            }
        }
        self.paint_place_file(&path, fitting, at);
    }
}
