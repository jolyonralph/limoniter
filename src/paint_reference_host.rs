//! The window's side of a reference picture in Limonite Paint (View, Reference picture): another picture drawn over the
//! page at an opacity, or under it where the page is see-through, moved and scaled with handles, turned off and on with
//! Ctrl+Shift+R. It is never painted into and never saved in the picture; a side file beside the picture's file
//! (`<file>.limref`) brings it back. The model and the side file's text are `paint::reference`.

use super::paint_screen::{PaintTab, Xf};
use super::*;
use crate::fit::Dialog;
use crate::i18n::{tf, tr};
use crate::paint::reference::Reference;
use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

/// What a Paint tab keeps of its reference picture.
#[derive(Default)]
pub(super) struct RefState {
    pub(super) reference: Option<Box<Reference>>,
    texture: Option<(u32, egui::TextureHandle)>,
    /// The Reference picture box is open.
    pub(super) open: bool,
    /// The picture was taken away: its side file goes too.
    removed: Option<PathBuf>,
    /// Why the last picture chosen couldn't be used.
    problem: String,
}

impl PaintTab {
    /// A picture file made the reference picture, fitted to the page.
    pub(super) fn reference_load(&mut self, path: &Path) -> Result<(), String> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = std::fs::read(path).map_err(|e| tf!("Couldn't open {}.\n\n{e}", path.display()))?;
        let image = super::paint_import::read_source(&name, bytes).map_err(|e| tf!("Couldn't open {}.\n\n{e}", path.display()))?;
        let page = &self.editor.page;
        let mut r = Reference::new(path.to_path_buf(), image, (page.width, page.height), page.aspect);
        // A new picture keeps the way the last was shown.
        if let Some(old) = self.refs.reference.as_deref() {
            (r.opacity, r.under) = (old.opacity, old.under);
        }
        self.refs.reference = Some(Box::new(r));
        self.refs.texture = None;
        self.refs.problem.clear();
        Ok(())
    }

    /// Turns the reference picture off and on (Ctrl+Shift+R). Without one, the box opens to choose it.
    pub(super) fn reference_toggle(&mut self) {
        match self.refs.reference.as_deref_mut() {
            Some(r) => {
                r.shown = !r.shown;
                r.touch();
            }
            None => self.refs.open = true,
        }
    }

    /// The screen's copy of the picture, made again when the picture is new.
    pub(super) fn reference_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        let r = self.refs.reference.as_deref()?;
        if !r.shown {
            return None;
        }
        if self.refs.texture.as_ref().is_none_or(|(n, _)| *n != r.revision) {
            let image = egui::ColorImage::from_rgba_unmultiplied([r.image.width, r.image.height], &r.image.rgba);
            let tex = ctx.load_texture(format!("{}-reference", self.name), image, egui::TextureOptions::LINEAR);
            self.refs.texture = Some((r.revision, tex));
        }
        self.refs.texture.as_ref().map(|(_, t)| t.id())
    }

    /// The reference picture drawn in a view: under the page's pixels (`under`) or over them.
    pub(super) fn reference_draw(&self, texture: Option<egui::TextureId>, painter: &egui::Painter, xf: &Xf, page: Rect, under: bool) {
        let Some(id) = texture else { return };
        let Some(r) = self.refs.reference.as_deref() else { return };
        if r.under != under {
            return;
        }
        let [x, y, w, h] = r.rect;
        let rect = Rect::from_min_size(pos2(xf.origin.x + x * xf.sx, xf.origin.y + y * xf.sy), vec2(w * xf.sx, h * xf.sy));
        // Away from the page it only shows while it is being lined up.
        let p = if r.adjusting { painter.clone() } else { painter.with_clip_rect(painter.clip_rect().intersect(page)) };
        let tint = Color32::from_white_alpha((u16::from(r.opacity.min(100)) * 255 / 100) as u8);
        p.image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }

    /// The outline and handles of the reference picture while it is being adjusted.
    pub(super) fn reference_overlay(&self, ui: &egui::Ui, full: Rect) {
        let Some(r) = self.refs.reference.as_deref().filter(|r| r.adjusting && r.shown) else { return };
        let Some(xf) = self.views.first() else { return };
        let painter = ui.painter_at(xf.clip.intersect(full));
        let to = |p: (f32, f32)| pos2(xf.origin.x + p.0 * xf.sx, xf.origin.y + p.1 * xf.sy);
        let c = r.corners();
        let outline = [to(c[0]), to(c[1]), to(c[3]), to(c[2]), to(c[0])];
        painter.add(egui::Shape::line(outline.to_vec(), Stroke::new(3.0, Color32::BLACK)));
        painter.add(egui::Shape::line(outline.to_vec(), Stroke::new(1.0, Color32::from_rgb(120, 220, 255))));
        for p in c {
            let h = Rect::from_center_size(to(p), vec2(8.0, 8.0));
            painter.rect_filled(h, 0.0, Color32::WHITE);
            painter.rect_stroke(h, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
        }
    }

    /// While the reference picture is being adjusted a press on the page takes hold of it rather than painting. Says
    /// whether the pointer is busy with it.
    pub(super) fn reference_pointer(&mut self, hover: Option<Pos2>, pos: Option<Pos2>, pressed: bool, down: bool, shift: bool) -> bool {
        let Some(xf) = self.views.first().copied() else { return false };
        let to_page = |p: Pos2| ((p.x - xf.origin.x) / xf.sx, (p.y - xf.origin.y) / xf.sy);
        let radius = 6.0 / xf.sx.min(xf.sy).max(0.01);
        let Some(r) = self.refs.reference.as_deref_mut() else { return false };
        if r.dragging() {
            if let (true, Some(p)) = (down, pos) {
                r.drag_to(to_page(p), shift);
            } else {
                r.end_drag();
            }
            return true;
        }
        if !r.adjusting || !r.shown || !pressed || self.active.is_some() {
            return false;
        }
        let Some(p) = hover else { return false };
        let at = to_page(p);
        match r.hit(at, radius) {
            Some(grip) => {
                r.begin_drag(grip, at);
                true
            }
            None => false,
        }
    }

    /// The Reference picture box.
    pub(super) fn reference_window(&mut self, ctx: &egui::Context) {
        if !self.refs.open {
            return;
        }
        let mut open = true;
        let mut load = false;
        let mut remove = false;
        let page = (self.editor.page.width, self.editor.page.height);
        let aspect = self.editor.page.aspect;
        let problem = self.refs.problem.clone();
        let mut changed = false;
        Dialog::new(tr("Reference picture")).open(&mut open).collapsible(false).resizable(false).anchor(Align2::LEFT_TOP, [70.0, 90.0]).show(ctx, |ui| {
            ui.label(tr("Another picture shown beside your work to trace, line up with or draw over. It is never painted into and never saved in the picture."));
            if ui.button(if self.refs.reference.is_some() { tr("Load another picture\u{2026}") } else { tr("Load a picture\u{2026}") }).clicked() {
                load = true;
            }
            if !problem.is_empty() {
                ui.label(egui::RichText::new(problem).color(ui.visuals().warn_fg_color));
            }
            let Some(r) = self.refs.reference.as_deref_mut() else { return };
            ui.label(egui::RichText::new(tf!("{}: {}\u{D7}{}", r.name, r.image.width, r.image.height)).color(crate::theme::text_dim()));
            changed |= ui.checkbox(&mut r.shown, tr("Show it (Ctrl+Shift+R)")).changed();
            ui.horizontal(|ui| {
                changed |= ui.radio_value(&mut r.under, false, tr("Over the page")).changed();
                changed |= ui.radio_value(&mut r.under, true, tr("Under the page, where it is see-through")).changed();
            });
            let mut opacity = i32::from(r.opacity);
            if ui.add(egui::Slider::new(&mut opacity, 0..=100).text(tr("Opacity")).suffix("%")).changed() {
                r.opacity = opacity as u8;
                changed = true;
            }
            changed |= ui.checkbox(&mut r.adjusting, tr("Move and scale it on the page")).on_hover_text(tr("Drag it to move it and its corners to scale it (Shift scales it freely). Painting waits while this is on")).changed();
            ui.horizontal(|ui| {
                if ui.button(tr("Fit to the page")).clicked() {
                    r.fit(page, aspect);
                    changed = true;
                }
                if ui.button(tr("Its own size")).clicked() {
                    r.actual(page, aspect);
                    changed = true;
                }
                if ui.button(tr("Take it away")).clicked() {
                    remove = true;
                }
            });
        });
        self.refs.open = open;
        if changed && let Some(r) = self.refs.reference.as_deref_mut() {
            r.touch();
        }
        if load && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Reference picture")).add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "iff", "ilbm", "lbm", "pcx", "tga", "ico"]).add_filter(tr("All files"), &["*"]).pick_file()
            && let Err(e) = self.reference_load(&path)
        {
            self.refs.problem = e;
        }
        if remove {
            self.reference_remove();
        }
    }

    /// The reference picture taken away, with its side file.
    pub(super) fn reference_remove(&mut self) {
        if let Some(r) = self.refs.reference.take() {
            self.refs.removed = r.saved_for.clone();
        }
        self.refs.texture = None;
    }
}

impl Limoniter {
    /// The side file beside each picture that has a reference picture is kept up to date; one taken away loses its file.
    pub(super) fn paint_reference_sync(&mut self) {
        for doc in &mut self.docs {
            let Some(tab) = doc.paint.as_deref_mut() else { continue };
            if let Some(gone) = tab.refs.removed.take() {
                let _ = std::fs::remove_file(Reference::side_file(&gone));
            }
            let Some(r) = tab.refs.reference.as_deref_mut() else { continue };
            let Some(file) = doc.path.clone() else { continue };
            if r.dirty || r.saved_for.as_deref() != Some(file.as_path()) {
                let text = r.to_text(file.parent());
                if std::fs::write(Reference::side_file(&file), text).is_ok() {
                    r.dirty = false;
                    r.saved_for = Some(file);
                }
            }
        }
    }

    /// A picture opened from a file brings back the reference picture its side file names, if the picture is still there.
    pub(super) fn paint_reference_restore(&mut self, file: &Path) {
        let Ok(text) = std::fs::read_to_string(Reference::side_file(file)) else { return };
        let Some(described) = Reference::parse(&text, file.parent()) else { return };
        let Ok(bytes) = std::fs::read(&described.0) else { return };
        let name = described.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(image) = super::paint_import::read_source(&name, bytes) else { return };
        if let Some(tab) = self.paint_tab() {
            tab.refs.reference = Some(Box::new(Reference::restored(described, image, file.to_path_buf())));
        }
    }

    /// What a picture of Paint can be told to do first: a picture file to show as the reference, then `;over`,
    /// `;under`, `;opacity=` and a number, and `;at=` with the left, top, width and height.
    pub(super) fn paint_reference_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split(';');
        let path = PathBuf::from(parts.next().unwrap_or_default());
        let Some(tab) = self.paint_tab() else { return };
        if tab.reference_load(&path).is_err() {
            return;
        }
        let Some(r) = tab.refs.reference.as_deref_mut() else { return };
        r.adjusting = false;
        for part in parts {
            match part {
                "over" => r.under = false,
                "under" => r.under = true,
                "adjust" => r.adjusting = true,
                other => {
                    if let Some(n) = other.strip_prefix("opacity=").and_then(|n| n.parse::<u8>().ok()) {
                        r.opacity = n.min(100);
                    } else if let Some(v) = other.strip_prefix("at=") {
                        let n: Vec<f32> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                        if let [x, y, w, h] = n[..] {
                            r.rect = [x, y, w, h];
                        }
                    }
                }
            }
        }
    }
}

