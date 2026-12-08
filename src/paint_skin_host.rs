//! LimAmp skins in Limonite Paint: a `.wsz` (or LimAmp's own skin, or the skin in use) opened as a skin, with the
//! Sheets panel beside the canvas (the thirteen sheets with a thumbnail, the sprites' boxes switch, the live preview of
//! LimAmp's three windows, the playlist's and the visualiser's colours, the skin's name and maker, Save as .wsz and Use
//! in LimAmp). Choosing a sheet puts it on the canvas at its real size, in true colour, to paint with every tool of
//! Paint; each sheet keeps its own steps of undo while the skin is open. The model, the sprite table, the preview's
//! drawing and the `.wsz` writer are `paint::skin_edit`.

use super::paint_screen::PaintTab;
use super::*;
use crate::i18n::{tf, tr};
use crate::limamp_skin::{Image, Sheet, Skin, Sprite};
use crate::paint::page::Page;
use crate::paint::select::Selection;
use crate::paint::skin_edit::{self, Named, Placed, SkinProject};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use std::collections::HashMap;

/// How wide the Sheets panel is.
const PANEL_WIDTH: f32 = 316.0;

/// What the tab asks of the program, which holds the files.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SkinAsk {
    /// Save as a `.wsz`, asking where.
    SaveAs,
    /// Save, then switch LimAmp to the skin.
    Use,
}

/// A skin open in a Paint tab.
pub(super) struct SkinEdit {
    pub(super) project: SkinProject,
    pub(super) current: Sheet,
    /// The pages of the sheets that have been painted on and are put by (the one in hand is the tab's page).
    stash: HashMap<Sheet, Page>,
    /// The sprites' boxes are drawn on the sheet.
    pub(super) show_sprites: bool,
    /// The preview is also shown twice as big, in a window of its own (it is wider than the panel).
    big: bool,
    /// Where the panel was last drawn (it must keep out of the toolbox).
    pub(super) drawn: Option<Rect>,
    /// The sprites of the sheet in hand.
    pub(super) sprites: Vec<Named>,
    /// The sprite under the mouse, on the canvas or in the preview.
    pub(super) hover: Option<usize>,
    thumbs: HashMap<Sheet, (u64, egui::TextureHandle)>,
    preview: Option<(u64, egui::TextureHandle)>,
    placed: Vec<Placed>,
    /// A hash of the sheet in hand as last put into the project.
    seen: u64,
    pub(super) ask: Option<SkinAsk>,
    /// A word on what just happened.
    note: String,
}

impl SkinEdit {
    pub(super) fn new(project: SkinProject) -> SkinEdit {
        let current = Sheet::Main;
        SkinEdit { project, current, stash: HashMap::new(), show_sprites: true, big: false, sprites: skin_edit::sprites_of(current), hover: None, thumbs: HashMap::new(), preview: None, placed: Vec::new(), seen: 0, ask: None, note: String::new(), drawn: None }
    }
}

fn hash_of(rgb: &[[u8; 3]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in rgb {
        h = (h ^ u64::from(c[0]) | u64::from(c[1]) << 8 | u64::from(c[2]) << 16).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn colour_image(image: &Image) -> egui::ColorImage {
    let bytes: Vec<u8> = image.px.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    egui::ColorImage::from_rgba_unmultiplied([image.w, image.h], &bytes)
}

impl PaintTab {
    /// A tab for a skin: the first sheet in hand.
    pub(super) fn skin_open(&mut self, project: SkinProject) {
        let mut edit = SkinEdit::new(project);
        let page = skin_edit::page_of(&edit.project.images[&edit.current]);
        edit.seen = 0;
        self.editor.page = page;
        self.editor.selection = None;
        self.editor.view.fit = true;
        self.editor.refresh_all();
        self.flat = crate::paint::flatten::flatten_shown(&self.editor.page);
        self.texture = None;
        self.skin = Some(Box::new(edit));
    }

    /// Where the Sheets panel goes, beside the tools (as the Tiles panel does).
    pub(super) fn skin_rect(&self, full: Rect, toolbox: Option<Rect>, side: Option<Rect>) -> Option<Rect> {
        self.skin.as_ref()?;
        let right = side.or(toolbox)?.min.x;
        let top = toolbox?.min.y;
        Some(Rect::from_min_max(pos2(right - PANEL_WIDTH, top), pos2(right, full.max.y)))
    }

    /// The sheet in hand put into the project, when it has changed.
    pub(super) fn skin_sync(&mut self) {
        let Some(skin) = self.skin.as_deref_mut() else { return };
        if self.flat.width != self.editor.page.width || self.flat.height != self.editor.page.height {
            return;
        }
        // A picture being placed shows in the preview as it is moved: it is laid over the sheet for now.
        let mut rgb = std::borrow::Cow::Borrowed(&self.flat.rgb);
        if let Some(pixels) = self.editor.placed_pixels() {
            let width = self.flat.width as i32;
            let laid = rgb.to_mut();
            for ((x, y), ink) in pixels {
                if x >= 0 && y >= 0 && x < width && y < self.flat.height as i32
                    && let Some(c) = laid.get_mut((y * width + x) as usize)
                {
                    *c = match ink {
                        crate::paint::page::Ink::Rgb(c) => c,
                        crate::paint::page::Ink::Index(i) => self.editor.page.palette.get(i),
                    };
                }
            }
        }
        let h = hash_of(&rgb);
        if h != skin.seen {
            skin.seen = h;
            let image = Image { w: self.flat.width, h: self.flat.height, px: rgb.iter().map(|c| [c[0], c[1], c[2], 255]).collect() };
            skin.project.images.insert(skin.current, image);
        }
    }

    /// The whole project as it is now, the sheet in hand and the sheets put by included.
    pub(super) fn skin_project(&mut self) -> Option<SkinProject> {
        self.skin_sync();
        self.skin.as_ref().map(|s| s.project.clone())
    }

    /// Takes another sheet in hand: the one that was is put by with its steps, the new one comes from there or is made.
    pub(super) fn skin_switch(&mut self, to: Sheet) {
        self.skin_sync();
        let Some(skin) = self.skin.as_deref_mut() else { return };
        if skin.current == to {
            return;
        }
        self.editor.cancel();
        self.editor.selection = None;
        let next = skin.stash.remove(&to).unwrap_or_else(|| skin_edit::page_of(&skin.project.images[&to]));
        let old = std::mem::replace(&mut self.editor.page, next);
        skin.stash.insert(skin.current, old);
        skin.current = to;
        skin.sprites = skin_edit::sprites_of(to);
        skin.hover = None;
        skin.seen = 0;
        self.editor.view.fit = true;
        self.editor.refresh_all();
        self.flat = crate::paint::flatten::flatten_shown(&self.editor.page);
        self.texture = None;
    }

    /// Selects a sprite's rectangle in its sheet (changing sheet first when it is on another).
    pub(super) fn skin_select(&mut self, s: Sprite) {
        self.skin_switch(s.sheet);
        let (w, h) = (self.editor.page.width, self.editor.page.height);
        let (x, y) = (i32::from(s.x), i32::from(s.y));
        self.editor.selection = Some(Selection::rectangle(w, h, (x, y), (x + i32::from(s.w) - 1, y + i32::from(s.h) - 1)));
        self.editor.refresh_all();
    }

    /// The sheet in hand made LimAmp's own again (its steps of undo are gone).
    fn skin_reset_sheet(&mut self) {
        let Some(skin) = self.skin.as_deref_mut() else { return };
        let own = Skin::own();
        let Some(image) = own.sheets.get(&skin.current) else { return };
        self.editor.cancel();
        self.editor.selection = None;
        self.editor.page = skin_edit::page_of(image);
        skin.project.from_file.retain(|s| *s != skin.current);
        skin.seen = 0;
        self.editor.refresh_all();
        self.flat = crate::paint::flatten::flatten_shown(&self.editor.page);
        self.texture = None;
    }

    /// The sprite under a page pixel (the smallest, where boxes overlap).
    fn skin_sprite_at(&self, p: (i32, i32)) -> Option<usize> {
        let skin = self.skin.as_deref()?;
        skin.sprites.iter().enumerate().filter(|(_, n)| p.0 >= i32::from(n.sprite.x) && p.1 >= i32::from(n.sprite.y) && p.0 < i32::from(n.sprite.x + n.sprite.w) && p.1 < i32::from(n.sprite.y + n.sprite.h)).min_by_key(|(_, n)| u32::from(n.sprite.w) * u32::from(n.sprite.h)).map(|(i, _)| i)
    }

    /// The mouse over the page: names the sprite under it, and Alt and a click selects it. Says whether it took the click.
    pub(super) fn skin_pointer(&mut self, at: Option<(i32, i32)>, pressed: [bool; 2], alt: bool) -> bool {
        if self.skin.is_none() {
            return false;
        }
        let hit = at.and_then(|p| self.skin_sprite_at(p));
        let Some(skin) = self.skin.as_deref_mut() else { return false };
        if self.active.is_none() {
            skin.hover = hit;
        }
        if alt
            && pressed[0]
            && self.active.is_none()
            && let Some(i) = hit
        {
            let s = skin.sprites[i].sprite;
            self.skin_select(s);
            return true;
        }
        false
    }

    /// The sprites' boxes over the sheet, and the name of the one under the mouse.
    pub(super) fn skin_overlay(&self, ui: &egui::Ui, full: Rect) {
        let Some(skin) = self.skin.as_deref() else { return };
        let Some(view) = self.views.first() else { return };
        let painter = ui.painter_at(view.clip.intersect(full));
        let area = |s: Sprite| Rect::from_min_size(pos2(view.origin.x + f32::from(s.x) * view.sx, view.origin.y + f32::from(s.y) * view.sy), vec2(f32::from(s.w) * view.sx, f32::from(s.h) * view.sy));
        if skin.show_sprites {
            for (i, n) in skin.sprites.iter().enumerate() {
                let r = area(n.sprite);
                let (c, w) = if skin.hover == Some(i) { (Color32::from_rgb(255, 80, 200), 2.0) } else { (Color32::from_rgba_unmultiplied(255, 220, 40, 150), 1.0) };
                painter.rect_stroke(r, 0.0, Stroke::new(w, c), StrokeKind::Outside);
            }
        }
        if let Some(i) = skin.hover {
            let n = &skin.sprites[i];
            let r = area(n.sprite);
            painter.rect_stroke(r, 0.0, Stroke::new(2.0, Color32::from_rgb(255, 80, 200)), StrokeKind::Outside);
            let text = format!("{}  {}\u{D7}{}", n.label, n.sprite.w, n.sprite.h);
            let font = egui::FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
            let at = pos2(r.min.x, (r.min.y - galley.size().y - 6.0).max(view.clip.min.y + 2.0));
            painter.rect_filled(Rect::from_min_size(at - vec2(3.0, 1.0), galley.size() + vec2(6.0, 2.0)), 3.0, Color32::from_black_alpha(220));
            painter.galley(at, galley, Color32::WHITE);
        }
    }

    /// The thumbnails and the preview, made again where a sheet has changed.
    fn skin_pictures(&mut self, ctx: &egui::Context) {
        self.skin_sync();
        let Some(skin) = self.skin.as_deref_mut() else { return };
        let mut key: u64 = 0;
        for s in Sheet::ALL {
            let Some(image) = skin.project.images.get(&s) else { continue };
            let h = hash_of(&image.px.iter().map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>());
            key = key.rotate_left(7) ^ h;
            if skin.thumbs.get(&s).is_none_or(|(old, _)| *old != h) {
                let tex = ctx.load_texture(format!("skin-sheet-{s:?}-{}", self.name), colour_image(image), egui::TextureOptions::LINEAR);
                skin.thumbs.insert(s, (h, tex));
            }
        }
        key ^= hash_of(&[skin.project.pl.normal, skin.project.pl.current, skin.project.pl.normal_bg, skin.project.pl.selected_bg]) ^ hash_of(&skin.project.vis);
        if skin.preview.as_ref().is_none_or(|(old, _)| *old != key) {
            let (image, placed) = skin_edit::compose_preview(&skin.project.to_skin());
            skin.placed = placed;
            let tex = ctx.load_texture(format!("skin-preview-{}", self.name), colour_image(&image), egui::TextureOptions::NEAREST);
            skin.preview = Some((key, tex));
        }
    }

    /// The Sheets panel.
    pub(super) fn skin_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        self.skin_pictures(ui.ctx());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        // Nothing in it may spill over the toolbox beside it.
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(6)).stroke(Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
        let shown = frame.show(&mut child, |ui| {
            ui.set_min_size(rect.size() - vec2(14.0, 14.0));
            ui.set_max_size(rect.size() - vec2(14.0, 14.0));
            egui::ScrollArea::vertical().id_salt("paint-skin-panel").auto_shrink([false, false]).show(ui, |ui| self.skin_panel_inside(ui));
        });
        if let Some(skin) = self.skin.as_deref_mut() {
            skin.drawn = Some(shown.response.rect);
        }
        self.skin_big_preview(ui.ctx());
    }

    /// The preview twice as big, in a window of its own that can go anywhere.
    fn skin_big_preview(&mut self, ctx: &egui::Context) {
        let Some(skin) = self.skin.as_deref_mut() else { return };
        if !skin.big {
            return;
        }
        let mut open = true;
        let mut chosen = None;
        crate::fit::Dialog::new(tr("Skin preview")).id(egui::Id::unique(("paint-skin-big-preview", &self.name))).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            chosen = skin_preview(ui, skin, 2.0);
        });
        skin.big = open;
        if let Some(s) = chosen {
            self.skin_select(s);
        }
    }

    fn skin_panel_inside(&mut self, ui: &mut egui::Ui) {
        let Some(mut skin) = self.skin.take() else { return };
        ui.label(egui::RichText::new(tr("LimAmp skin")).strong());
        ui.horizontal(|ui| {
            ui.label(tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut skin.project.name).desired_width(90.0).id_salt("paint-skin-name"));
            ui.label(tr("Maker"));
            ui.add(egui::TextEdit::singleline(&mut skin.project.maker).desired_width(90.0).id_salt("paint-skin-maker"));
        });
        ui.horizontal(|ui| {
            if ui.button(tr("Save as .wsz\u{2026}")).on_hover_text(tr("Saves the skin as a classic skin file, with its name and maker in a readme")).clicked() {
                skin.ask = Some(SkinAsk::SaveAs);
            }
            if ui.button(tr("Use in LimAmp")).on_hover_text(tr("Saves the skin and switches LimAmp to it at once")).clicked() {
                skin.ask = Some(SkinAsk::Use);
            }
        });
        if !skin.note.is_empty() {
            ui.label(egui::RichText::new(skin.note.clone()).small().color(crate::theme::text_dim()));
        }
        ui.separator();
        ui.label(egui::RichText::new(tr("Sheets")).strong());
        let mut go = None;
        for s in Sheet::ALL {
            let selected = skin.current == s;
            let (w, h) = skin.project.images.get(&s).map_or((0, 0), |i| (i.w, i.h));
            let own = !skin.project.from_file.contains(&s);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(96.0, 30.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, Color32::from_gray(24));
                if let Some((_, tex)) = skin.thumbs.get(&s) {
                    let scale = (r.width() / w.max(1) as f32).min(r.height() / h.max(1) as f32);
                    let size = vec2(w as f32 * scale, h as f32 * scale);
                    ui.painter().image(tex.id(), Rect::from_center_size(r.center(), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let name = skin_edit::sheet_name(s);
                let detail = if own { tf!("{w}\u{D7}{h}, LimAmp's own") } else { tf!("{w}\u{D7}{h}") };
                let resp = ui.selectable_label(selected, format!("{name}\n{detail}")).on_hover_text(s.file());
                if resp.clicked() {
                    go = Some(s);
                }
            });
        }
        if let Some(s) = go {
            self.skin = Some(skin);
            self.skin_switch(s);
            skin = self.skin.take().unwrap_or_else(|| Box::new(SkinEdit::new(SkinProject::new_own())));
        }
        if !skin.project.from_file.contains(&skin.current) {
            ui.label(egui::RichText::new(tr("This sheet is LimAmp's own, drawn in code: paint over it to make it the skin's.")).small().color(crate::theme::text_dim()));
        }
        let mut reset = false;
        if ui.button(tr("Make this sheet LimAmp's own again")).on_hover_text(tr("Replaces the sheet with the one LimAmp draws for itself; the sheet's steps of undo are lost")).clicked() {
            reset = true;
        }
        ui.separator();
        ui.checkbox(&mut skin.show_sprites, tr("Show the sprites")).on_hover_text(tr("Draws each sprite's box on the sheet; point at one to see its name, Alt and a click selects it"));
        if let Some(i) = skin.hover.and_then(|i| skin.sprites.get(i)) {
            ui.label(egui::RichText::new(i.label.clone()).strong().color(crate::theme::accent()));
        } else {
            ui.label(egui::RichText::new(tr("Point at a sprite to see its name")).small().color(crate::theme::text_dim()));
        }
        let mut chosen = None;
        egui::CollapsingHeader::new(tf!("Sprites of this sheet ({})", skin.sprites.len())).id_salt("paint-skin-sprites").show(ui, |ui| {
            for (i, n) in skin.sprites.iter().enumerate() {
                let r = ui.selectable_label(skin.hover == Some(i), format!("{}  ({}, {})  {}\u{D7}{}", n.label, n.sprite.x, n.sprite.y, n.sprite.w, n.sprite.h));
                if r.hovered() {
                    skin.hover = Some(i);
                }
                if r.clicked() {
                    chosen = Some(n.sprite);
                }
            }
        });
        let mut put = false;
        if ui.add_enabled(self.editor.selection.is_some() && self.can_place(), egui::Button::new(tr("Put a picture on this sprite\u{2026}"))).on_hover_text(tr("Select a sprite first (click it in the preview or the list, or Alt-click it on the sheet). The picture is fitted inside it and held with handles to move, scale and turn; Enter keeps it, Esc takes it away")).clicked() {
            put = true;
        }
        ui.separator();
        // The live preview.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("Preview")).strong());
            ui.checkbox(&mut skin.big, tr("Double size")).on_hover_text(tr("Shows the preview twice as big in a window of its own"));
        });
        // At its own size, or smaller where the panel is narrower.
        let fit = (ui.available_width() / skin_edit::PREVIEW_SIZE.0 as f32).min(1.0);
        if let Some(s) = skin_preview(ui, &skin, fit) {
            chosen = Some(s);
        }
        ui.label(egui::RichText::new(tr("Click a part to go to its sprite")).small().color(crate::theme::text_dim()));
        ui.separator();
        // The colour files.
        egui::CollapsingHeader::new(tr("Colours")).id_salt("paint-skin-colours").default_open(true).show(ui, |ui| {
            ui.label(egui::RichText::new(tr("Playlist text (pledit.txt)")).small());
            let pl = &mut skin.project.pl;
            for (label, c) in [(tr("Normal"), &mut pl.normal), (tr("Current"), &mut pl.current), (tr("Normal background"), &mut pl.normal_bg), (tr("Selected background"), &mut pl.selected_bg)] {
                ui.horizontal(|ui| {
                    crate::colour_edit::colour_button_rgb(ui, c);
                    ui.label(label);
                });
            }
            ui.horizontal(|ui| {
                ui.label(tr("Font"));
                ui.add(egui::TextEdit::singleline(&mut skin.project.font).desired_width(120.0).id_salt("paint-skin-font"));
            });
            ui.label(egui::RichText::new(tr("Visualiser (viscolor.txt): background, dots, the analyser from the top, the scope, the peak")).small());
            // As many to a row as the panel has room for.
            let per_row = ((ui.available_width() + 3.0) / (ui.spacing().interact_size.x + 3.0)).floor().max(1.0) as usize;
            egui::Grid::new("paint-skin-vis").spacing(vec2(3.0, 3.0)).show(ui, |ui| {
                for (i, c) in skin.project.vis.iter_mut().enumerate() {
                    crate::colour_edit::colour_button_rgb(ui, c).on_hover_text(tf!("Colour {i}"));
                    if i % per_row == per_row - 1 {
                        ui.end_row();
                    }
                }
            });
        });
        self.skin = Some(skin);
        if put
            && let Err(e) = self.place_on_sprite()
            && let Some(skin) = self.skin.as_deref_mut()
        {
            skin.note = e;
        }
        if reset {
            self.skin_reset_sheet();
        }
        if let Some(s) = chosen {
            self.skin_select(s);
        }
    }
}

/// The preview of LimAmp's windows drawn from the skin at `scale`; pointing at a part names it, and a click on one
/// gives its sprite.
fn skin_preview(ui: &mut egui::Ui, skin: &SkinEdit, scale: f32) -> Option<Sprite> {
    let (_, tex) = skin.preview.as_ref()?;
    let size = vec2(skin_edit::PREVIEW_SIZE.0 as f32, skin_edit::PREVIEW_SIZE.1 as f32) * scale;
    let resp = ui.add(egui::Image::new((tex.id(), size)).sense(Sense::click()));
    let p = resp.hover_pos().or(resp.interact_pointer_pos())?;
    let (x, y) = (((p.x - resp.rect.min.x) / scale) as i32, ((p.y - resp.rect.min.y) / scale) as i32);
    let hit = skin_edit::sprite_at(&skin.placed, x, y)?;
    let named = skin_edit::all_sprites().into_iter().find(|n| n.sprite.sheet == hit.sprite.sheet && n.sprite.x == hit.sprite.x && n.sprite.y == hit.sprite.y);
    let label = named.map_or_else(|| tr("A sprite").to_string(), |n| n.label);
    let sheet = skin_edit::sheet_name(hit.sprite.sheet);
    let clicked = resp.clicked();
    resp.on_hover_text(tf!("{label} ({sheet})"));
    clicked.then_some(hit.sprite)
}

// ---------------------------------------------------------------------------------------------------------------
// The program's part: opening, saving, using

impl Limoniter {
    /// A `.wsz` opened as a skin in Paint.
    pub(super) fn open_skin_file(&mut self, path: &Path) -> bool {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let name = full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&full).map_err(|e| e.to_string()).and_then(|b| SkinProject::from_wsz(b, &name)) {
            Ok(project) => {
                self.paint_open_skin(project, Some(full.clone()));
                self.note_recent_file(&full);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't open {}.\n\n{e}", full.display()));
                false
            }
        }
    }

    /// A skin opened in a tab of its own.
    pub(super) fn paint_open_skin(&mut self, project: SkinProject, path: Option<PathBuf>) {
        let first = skin_edit::page_of(&project.images[&Sheet::Main]);
        let name = project.name.clone();
        let has_path = path.is_some();
        self.open_paint_page(first, path);
        if !has_path {
            self.docs[self.active].untitled = name;
        }
        if let Some(tab) = self.paint_tab() {
            tab.skin_open(project);
        }
    }

    /// File, New, LimAmp skin: LimAmp's own skin, or the one in use.
    pub(super) fn paint_new_skin(&mut self, in_use: bool) {
        let project = if in_use { self.limamp_skin_project() } else { SkinProject::new_own() };
        self.paint_open_skin(project, None);
    }

    /// What the skin tab asked for.
    pub(super) fn paint_skin_ask(&mut self, index: usize, ask: SkinAsk) {
        match ask {
            SkinAsk::SaveAs => {
                self.paint_skin_save_as(index);
            }
            SkinAsk::Use => {
                let path = self.docs[index].path.clone().filter(|p| is_wsz(p));
                let done = match path {
                    Some(p) => self.paint_skin_write(index, &p),
                    None => self.paint_skin_save_as(index),
                };
                if done && let Some(p) = self.docs[index].path.clone() {
                    self.limamp_use_skin(&p);
                }
            }
        }
    }

    /// What a picture of a skin in Paint can be told to do first: `new`, `use` or a `.wsz`, then `;main.bmp` (a sheet in
    /// hand), `;sprites` or `;nosprites`, and `;select=` and a sprite's number in the sheet.
    pub(super) fn paint_skin_screenshot_step(&mut self, value: &str) {
        let mut parts = value.split(';');
        match parts.next().unwrap_or("new") {
            "new" => self.paint_new_skin(false),
            "use" => self.paint_new_skin(true),
            path => {
                self.open_skin_file(Path::new(path));
            }
        }
        for part in parts {
            let Some(tab) = self.paint_tab() else { return };
            match part {
                "sprites" | "nosprites" => {
                    if let Some(s) = tab.skin.as_deref_mut() {
                        s.show_sprites = part == "sprites";
                    }
                }
                other => {
                    if let Some(n) = other.strip_prefix("select=").and_then(|n| n.parse::<usize>().ok()) {
                        let sprite = tab.skin.as_deref().and_then(|s| s.sprites.get(n)).map(|n| n.sprite);
                        if let Some(sprite) = sprite {
                            tab.skin_select(sprite);
                        }
                    } else if let Some(sheet) = Sheet::ALL.into_iter().find(|s| s.file() == other) {
                        tab.skin_switch(sheet);
                    }
                }
            }
        }
    }

    pub(super) fn paint_is_skin(&self, index: usize) -> bool {
        self.docs.get(index).and_then(|d| d.paint.as_deref()).is_some_and(|t| t.skin.is_some())
    }

    /// Save as for a skin: where, as a `.wsz`.
    pub(super) fn paint_skin_save_as(&mut self, index: usize) -> bool {
        let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).or_else(|| self.docs[index].paint.as_deref().and_then(|t| t.skin.as_deref()).map(|s| s.project.name.clone())).unwrap_or_else(|| tr("skin").to_string());
        let dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save skin")).set_file_name(format!("{stem}.wsz")).add_filter(tr("LimAmp and Winamp classic skin (.wsz)"), &["wsz"]);
        match dialog.save_file() {
            Some(path) => {
                let path = if path.extension().is_none() { path.with_extension("wsz") } else { path };
                self.paint_skin_write(index, &path)
            }
            None => false,
        }
    }

    /// Writes the skin as a `.wsz`.
    pub(super) fn paint_skin_write(&mut self, index: usize, path: &Path) -> bool {
        let Some(project) = self.docs[index].paint.as_deref_mut().and_then(|t| t.skin_project()) else { return false };
        match crate::codec::write_file(path, &project.wsz_bytes()) {
            Ok(()) => {
                if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                    tab.editor.mark_saved();
                    if let Some(s) = tab.skin.as_deref_mut() {
                        s.note = tf!("Saved {}", path.display());
                    }
                }
                self.docs[index].path = Some(path.to_path_buf());
                self.docs[index].disk_stamp = super::file_stamp(path);
                self.note_recent_file(path);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }
}

pub(super) fn is_wsz(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wsz"))
}

#[cfg(test)]
#[path = "paint_skin_tests.rs"]
mod tests;
