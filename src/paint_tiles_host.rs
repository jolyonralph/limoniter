//! Tile maps in Limonite Paint: a tile map (`.ltm`, or CharPad's `.ctm`) opened as a picture whose layers are its
//! map layers (see `paint::page::tiles`), the Tiles panel beside the Layers panel (the tile set and characters, the
//! map tools, the switch that says whether painting a shared tile changes it everywhere, and the tile operations),
//! the New tile map box, saving as the tile map editor saves, and the Export box that writes the tile map editor's
//! source and binary files. A tile double-clicked in the tile set opens on its own, big, to paint (`open_tile_view`);
//! the map can show its tiles' edges and shade every other tile (display only); and tile sets are saved and loaded
//! on their own (see `tile_set`).

use super::paint_screen::PaintTab;
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::page::{MapTool, Page, TileTurn};
use crate::tile_map::{CHAR, Colouring, Mode, Part, Project};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

/// How wide the Tiles panel is.
const PANEL_WIDTH: f32 = 236.0;
/// The characters' grid, so many across.
const CHAR_COLUMNS: usize = 16;

/// What the Tiles panel keeps between frames: its pictures of the tile set and the characters (and what they were
/// drawn from, to know when to draw them again), the map tool's button held, and the Export box.
#[derive(Default)]
pub(super) struct TilesView {
    key: Option<Project>,
    tiles: Option<egui::TextureHandle>,
    tile_columns: usize,
    chars: Option<egui::TextureHandle>,
    held: Option<usize>,
    pub(super) export_open: bool,
    /// The Tiles panel is to show its Colours section (a pen double-clicked in the toolbox).
    pub(super) show_colours: bool,
    /// The page pixel under the mouse, while it's over the page.
    pub(super) hover: Option<(i32, i32)>,
    note: String,
    /// The tile open on its own to paint, and the map page put by meanwhile.
    pub(super) editing: Option<TileEdit>,
    /// The map shows its tiles' edges, and every other tile darker (Paint's Prefs keep them).
    pub(super) grid: bool,
    pub(super) shade: bool,
    /// The Load tile set box.
    pub(super) load: Option<Box<LoadBox>>,
}

/// A tile open on its own: the map's page, kept as it was, and where the map was in view.
pub(super) struct TileEdit {
    pub(super) tile: usize,
    map_page: Box<Page>,
    zoom: f32,
    pan: (f32, f32),
}

/// The Load tile set box: what was read, the tile size it's taken as, Replace or Add, and what that would do.
pub(super) struct LoadBox {
    name: String,
    pub(super) source: crate::tile_set::Source,
    /// Whether the file records its tile size (a picture or raw characters ask for it).
    recorded: bool,
    pub(super) size: (usize, usize),
    pub(super) add: bool,
    /// What the choices above make: the differences from the map, and the tile set fitted (or why it can't be).
    worked: Option<((usize, usize), bool, Vec<String>, Result<(Vec<crate::tile_map::Char>, Vec<crate::tile_map::Tile>, String), String>)>,
}

/// How dark the shaded tiles are: 30% darker.
const SHADE: u8 = 77;

/// The New tile map box: the machine and mode, the tiles' size in characters and the map's in tiles.
pub(super) struct NewTilesBox {
    mode: Mode,
    tile_size: (usize, usize),
    map_size: (usize, usize),
}

impl Default for NewTilesBox {
    fn default() -> Self {
        NewTilesBox { mode: Mode::C64Multicolour, tile_size: (2, 2), map_size: (40, 25) }
    }
}

/// A tile map file's project, by its ending or its first bytes: CharPad's .ctm (with its version), or the tile map
/// editor's own text.
pub(super) fn read_tile_map(path: &Path, bytes: &[u8]) -> Result<(Project, Option<u8>), String> {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ending == "ctm" || bytes.starts_with(b"CTM") {
        let (project, version) = crate::tile_ctm::read(bytes)?;
        Ok((project, Some(version)))
    } else {
        Ok((Project::from_text(&String::from_utf8_lossy(bytes))?, None))
    }
}

/// Whether a file's name is a tile map's.
pub(super) fn is_tile_map_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ltm") || e.eq_ignore_ascii_case("ctm"))
}

/// A page for a tile map, or why it can't have one (too big to show).
pub(super) fn tile_page(project: Project) -> Result<Page, String> {
    let (w, h) = (project.map_size.0 * project.tile_size.0 * CHAR, project.map_size.1 * project.tile_size.1 * CHAR);
    if w * h * project.layers.len().max(1) > crate::paint::page::MOST_TILE_PIXELS {
        return Err(tf!("The map is {w} \u{D7} {h} pixels, too big to paint on. The tile map and level editor (Tools) opens it."));
    }
    Ok(Page::from_tile_map(project))
}

/// The bytes a tile map is saved as by its file's ending, as the tile map editor saves it, and what CharPad's file
/// had to leave out.
pub(super) fn tile_map_bytes(project: &Project, path: &Path, ctm_version: u8) -> Result<(Vec<u8>, Vec<String>), String> {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ending == "ctm" { crate::tile_ctm::write(project, ctm_version) } else { Ok((project.to_text().into_bytes(), Vec::new())) }
}

impl Limoniter {
    /// A tile map file opened in Paint (or brought to the front, if it already is).
    pub(super) fn open_tile_page(&mut self, path: &Path) -> bool {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(i) = self.docs.iter().position(|d| d.paint.is_some() && d.path.as_deref().is_some_and(|p| same_path(p, &full))) {
            self.active = i;
            return true;
        }
        let read = std::fs::read(&full).map_err(|e| e.to_string()).and_then(|bytes| read_tile_map(&full, &bytes)).and_then(|(project, version)| Ok((tile_page(project)?, version)));
        match read {
            Ok((mut page, version)) => {
                if let Some(tm) = page.tile_map_mut() {
                    if let Some(v) = version {
                        tm.ctm_version = v;
                    }
                    if let Some(stem) = full.file_stem() {
                        tm.label = crate::quantise::identifier(&stem.to_string_lossy().to_lowercase());
                    }
                }
                self.open_paint_page(page, Some(full.clone()));
                self.note_recent_file(&full);
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't open {}.\n\n{e}", full.display()));
                false
            }
        }
    }

    /// Saves a tile map page as a tile map, when the name's ending is a tile map's: None for anything else, which
    /// is saved as a picture.
    pub(super) fn paint_write_tiles(&mut self, index: usize, path: &Path) -> Option<bool> {
        let tab = self.docs[index].paint.as_deref()?;
        if !is_tile_map_name(path) {
            return None;
        }
        let page = &tab.editor.page;
        let version = page.tile_map()?.ctm_version;
        let project = page.tile_project()?;
        let result = tile_map_bytes(&project, path, version).and_then(|(bytes, notes)| crate::codec::write_file(path, &bytes).map(|()| notes).map_err(|e| e.to_string()));
        Some(match result {
            Ok(notes) => {
                if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                    tab.editor.mark_saved();
                }
                self.docs[index].path = Some(path.to_path_buf());
                self.note_recent_file(path);
                if !notes.is_empty() {
                    self.message("Limonite Paint", notes.join(" "));
                }
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        })
    }

    /// Save As for a tile map page: its own files first (CharPad's only for the C64's modes), then the pictures.
    pub(super) fn paint_save_tiles_as(&mut self, index: usize) -> Option<bool> {
        let page = &self.docs[index].paint.as_deref()?.editor.page;
        let c64 = page.tile_map()?.project.mode.c64();
        let stem = self.docs[index].path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| tr("Tile map").to_string(), |s| s.to_string_lossy().into_owned());
        let ending = self.docs[index].path.as_deref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_lowercase()).filter(|e| e == "ctm" && c64).unwrap_or_else(|| "ltm".into());
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save the tile map")).set_file_name(format!("{stem}.{ending}")).add_filter(tr("Tile map"), &["ltm"]);
        if c64 {
            dialog = dialog.add_filter(tr("CharPad project"), &["ctm"]);
        }
        let dialog = dialog.add_filter(tr("OpenRaster picture (keeps layers)"), &["ora"]).add_filter(tr("PNG picture"), &["png"]).add_filter(tr("IFF ILBM picture (Amiga)"), &["iff", "lbm", "ilbm"]).add_filter(tr("BMP picture"), &["bmp"]);
        Some(match dialog.save_file() {
            Some(path) => self.paint_write_asking(index, &path, true),
            None => false,
        })
    }

    /// File, New tile map: the box.
    pub(super) fn open_new_tiles_box(&mut self) {
        self.paint_new_tiles = Some(Box::<NewTilesBox>::default());
    }

    /// A new tile map, opened in Paint.
    pub(super) fn open_new_tile_map(&mut self, mode: Mode, tile_size: (usize, usize), map_size: (usize, usize)) {
        match tile_page(Project::blank(mode, tile_size, map_size)) {
            Ok(page) => self.open_paint_page(page, None),
            Err(e) => self.message("Limonite Paint", e),
        }
    }

    pub(super) fn paint_new_tiles_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_new_tiles.take() else { return };
        let mut open = true;
        let mut made = false;
        let mut cancel = false;
        crate::fit::Dialog::new(tr("New tile map")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::Grid::new("paint-new-tiles").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Drawn in"));
                egui::ComboBox::from_id_salt("paint-new-tiles-mode").selected_text(tr(b.mode.name())).width(320.0).show_ui(ui, |ui| {
                    for m in Mode::ALL {
                        ui.selectable_value(&mut b.mode, m, tr(m.name()));
                    }
                });
                ui.end_row();
                ui.label(tr("Tiles"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut b.tile_size.0).range(1..=16));
                    ui.label("\u{D7}");
                    ui.add(egui::DragValue::new(&mut b.tile_size.1).range(1..=16));
                    ui.label(tr("characters"));
                });
                ui.end_row();
                ui.label(tr("Map"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut b.map_size.0).range(1..=1024));
                    ui.label("\u{D7}");
                    ui.add(egui::DragValue::new(&mut b.map_size.1).range(1..=1024));
                    ui.label(tr("tiles"));
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                made = ui.button(tr("Make")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if made {
            self.open_new_tile_map(b.mode, b.tile_size, b.map_size);
        } else if open && !cancel && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.paint_new_tiles = Some(b);
        }
    }
}

impl PaintTab {
    /// Where the Tiles panel goes: beside the Layers panel (or the Toolbox), for a tile map's page.
    pub(super) fn tiles_rect(&self, full: Rect, toolbox: Option<Rect>, side: Option<Rect>) -> Option<Rect> {
        self.editor.page.tile_map()?;
        let right = side.or(toolbox)?.min.x;
        let top = toolbox?.min.y;
        Some(Rect::from_min_max(pos2(right - PANEL_WIDTH, top), pos2(right, full.max.y)))
    }

    /// The map tool's presses, drags and releases on the page, when one is in hand. Says whether it took the pointer.
    pub(super) fn tile_pointer(&mut self, at: Option<(i32, i32)>, pointer: Option<(i32, i32)>, pressed: [bool; 2], down: [bool; 2], painting: bool, alt: bool) -> bool {
        self.tiles_view.hover = at;
        // Alt and a click chooses the character (and tile) clicked, without painting.
        if alt
            && !painting
            && self.tiles_view.held.is_none()
            && (pressed[0] || pressed[1])
            && let Some((x, y)) = at
        {
            let layer = self.editor.page.current;
            if let Some(tm) = self.editor.page.tile_map_mut()
                && let Some((_, t, c)) = tm.under(layer, x, y)
            {
                tm.choose_painted(t, c);
                return true;
            }
        }
        // Painting a tile with Paint's tools chooses it (and the character), so that its colours are the ones shown.
        if !painting
            && (pressed[0] || pressed[1])
            && let Some((x, y)) = at
        {
            let layer = self.editor.page.current;
            if let Some(tm) = self.editor.page.tile_map_mut()
                && tm.tool.is_none()
                && let Some((_, t, c)) = tm.under(layer, x, y)
            {
                tm.choose_painted(t, c);
            }
        }
        if painting || self.editor.page.tile_map().and_then(|t| t.tool).is_none() {
            self.tiles_view.held = None;
            return false;
        }
        if self.tiles_view.held.is_none() {
            for (n, &press) in pressed.iter().enumerate() {
                if press
                    && let Some((x, y)) = at
                {
                    self.editor.page.map_press(x, y, n == 1);
                    self.tiles_view.held = Some(n);
                    self.editor.refresh_all();
                    break;
                }
            }
        } else if let Some(n) = self.tiles_view.held {
            if down[n] {
                if let Some((x, y)) = pointer {
                    self.editor.page.map_drag(x, y);
                    self.editor.refresh_all();
                }
            } else {
                self.editor.page.map_release();
                self.tiles_view.held = None;
                self.editor.page_changed();
            }
        }
        true
    }

    /// The block selected on the map, and where the tile placed would go, over the page.
    pub(super) fn tile_overlay(&self, ui: &egui::Ui, full: Rect) {
        let Some(tm) = self.editor.page.tile_map() else { return };
        let Some(view) = self.views.first() else { return };
        let (tw, th) = tm.tile_pixels();
        let painter = ui.painter_at(view.clip.intersect(full));
        let area = |(x, y, w, h): (usize, usize, usize, usize)| {
            let min = pos2(view.origin.x + (x * tw) as f32 * view.sx, view.origin.y + (y * th) as f32 * view.sy);
            Rect::from_min_size(min, vec2((w * tw) as f32 * view.sx, (h * th) as f32 * view.sy))
        };
        let faint = Stroke::new(1.0, Color32::from_white_alpha(48));
        if self.tiles_view.editing.is_some() {
            // A tile on its own: its characters' edges, faintly.
            let (w, h) = (self.editor.page.width, self.editor.page.height);
            let at = |x: usize, y: usize| pos2(view.origin.x + x as f32 * view.sx, view.origin.y + y as f32 * view.sy);
            for x in (0..=w).step_by(CHAR) {
                painter.line_segment([at(x, 0), at(x, h)], faint);
            }
            for y in (0..=h).step_by(CHAR) {
                painter.line_segment([at(0, y), at(w, y)], faint);
            }
            // The character under the mouse, outlined (its cell in the Colours grid is marked too).
            if let Some((x, y)) = self.tiles_view.hover
                && x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
            {
                let (cx, cy) = (x as usize / CHAR * CHAR, y as usize / CHAR * CHAR);
                painter.rect_stroke(Rect::from_min_max(at(cx, cy), at(cx + CHAR, cy + CHAR)), 0.0, Stroke::new(2.0, crate::theme::accent()), StrokeKind::Inside);
            }
            return;
        }
        if self.tiles_view.grid || self.tiles_view.shade {
            // Only the tiles in view; drawn over the page, never into it.
            let (mw, mh) = tm.project.map_size;
            let clip = view.clip.intersect(full);
            let place = |p: egui::Pos2| (((p.x - view.origin.x) / view.sx / tw as f32).floor().max(0.0) as usize, ((p.y - view.origin.y) / view.sy / th as f32).floor().max(0.0) as usize);
            let (x0, y0) = place(clip.min);
            let (x1, y1) = place(clip.max);
            let (x1, y1) = ((x1 + 1).min(mw), (y1 + 1).min(mh));
            if self.tiles_view.shade {
                for y in y0..y1 {
                    for x in x0..x1 {
                        if (x + y) % 2 == 1 {
                            painter.rect_filled(area((x, y, 1, 1)), 0.0, Color32::from_black_alpha(SHADE));
                        }
                    }
                }
            }
            if self.tiles_view.grid && x0 < x1 && y0 < y1 {
                let whole = area((x0, y0, x1 - x0, y1 - y0));
                for x in x0..=x1 {
                    let px = area((x, 0, 0, 0)).min.x;
                    painter.line_segment([pos2(px, whole.min.y), pos2(px, whole.max.y)], faint);
                }
                for y in y0..=y1 {
                    let py = area((0, y, 0, 0)).min.y;
                    painter.line_segment([pos2(whole.min.x, py), pos2(whole.max.x, py)], faint);
                }
            }
        }
        if let Some(sel) = tm.selection {
            painter.rect_stroke(area(sel), 0.0, Stroke::new(2.0, crate::theme::accent()), StrokeKind::Inside);
        }
        if tm.tool == Some(MapTool::Place)
            && let Some((mx, my)) = tm.place_at(self.editor.pointer.0, self.editor.pointer.1)
            && ui.rect_contains_pointer(full)
        {
            painter.rect_stroke(area((mx, my, tm.brush.width, tm.brush.height)), 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        }
    }

    /// The tile set and characters drawn as pictures again, if they've changed.
    fn update_tile_pictures(&mut self, ctx: &egui::Context) {
        let Some(tm) = self.editor.page.tile_map() else { return };
        let p = &tm.project;
        if let Some(k) = &self.tiles_view.key
            && k.mode == p.mode
            && k.colouring == p.colouring
            && k.backgrounds == p.backgrounds
            && k.colours == p.colours
            && k.palette == p.palette
            && k.tile_size == p.tile_size
            && k.chars == p.chars
            && k.tiles == p.tiles
            && self.tiles_view.tiles.is_some()
        {
            return;
        }
        let key = Project { layers: Vec::new(), ..p.clone() };
        let (tw, th) = tm.tile_pixels();
        let columns = (2048 / tw).max(1);
        let rows = p.tiles.len().div_ceil(columns).clamp(1, 8192 / th);
        let mut pixels = vec![Color32::TRANSPARENT; columns * tw * rows * th];
        for t in 0..p.tiles.len().min(columns * rows) {
            let (ox, oy) = ((t % columns) * tw, (t / columns) * th);
            for (i, c) in p.tile_rgba(t).into_iter().enumerate() {
                pixels[(oy + i / tw) * columns * tw + ox + i % tw] = c;
            }
        }
        let char_rows = p.chars.len().div_ceil(CHAR_COLUMNS).clamp(1, 8192 / CHAR);
        let mut char_pixels = vec![Color32::TRANSPARENT; CHAR_COLUMNS * CHAR * char_rows * CHAR];
        for c in 0..p.chars.len().min(CHAR_COLUMNS * char_rows) {
            let colours = if p.colouring == Colouring::Char { p.chars[c].colours } else { p.colours_for(tm.tile, c) };
            let (ox, oy) = ((c % CHAR_COLUMNS) * CHAR, (c / CHAR_COLUMNS) * CHAR);
            for (i, colour) in p.char_rgba(c, colours).into_iter().enumerate() {
                char_pixels[(oy + i / CHAR) * CHAR_COLUMNS * CHAR + ox + i % CHAR] = colour;
            }
        }
        let options = egui::TextureOptions::NEAREST;
        let tiles = egui::ColorImage::new([columns * tw, rows * th], pixels);
        let chars = egui::ColorImage::new([CHAR_COLUMNS * CHAR, char_rows * CHAR], char_pixels);
        let v = &mut self.tiles_view;
        match &mut v.tiles {
            Some(t) => t.set(tiles, options),
            None => v.tiles = Some(ctx.load_texture("paint-tile-set", tiles, options)),
        }
        match &mut v.chars {
            Some(t) => t.set(chars, options),
            None => v.chars = Some(ctx.load_texture("paint-tile-chars", chars, options)),
        }
        v.tile_columns = columns;
        v.key = Some(key);
    }

    /// A tile's place in the tile set's picture.
    fn tile_uv(&self, tile: usize) -> Option<Rect> {
        let tm = self.editor.page.tile_map()?;
        let tex = self.tiles_view.tiles.as_ref()?;
        let (tw, th) = tm.tile_pixels();
        let size = tex.size_vec2();
        let columns = self.tiles_view.tile_columns.max(1);
        let (col, row) = (tile % columns, tile / columns);
        let max = pos2(((col + 1) * tw) as f32, ((row + 1) * th) as f32);
        (max.y <= size.y + 0.5).then(|| Rect::from_min_max(pos2((col * tw) as f32 / size.x, (row * th) as f32 / size.y), pos2(max.x / size.x, max.y / size.y)))
    }

    /// A change to the tile map from the panel, as one step, and the page drawn again.
    fn tiles_step(&mut self, name: &str, f: impl FnOnce(&mut crate::paint::page::TileMap)) {
        if self.editor.page.change_tiles(name, f) {
            self.editor.page_changed();
        }
    }

    /// The Tiles panel.
    pub(super) fn tiles_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        self.update_tile_pictures(ui.ctx());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::same(6)).stroke(Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
        frame.show(&mut child, |ui| {
            ui.set_min_size(rect.size() - vec2(14.0, 14.0));
            ui.set_max_size(rect.size() - vec2(14.0, 14.0));
            egui::ScrollArea::vertical().id_salt("paint-tiles-panel").auto_shrink([false, false]).show(ui, |ui| self.tiles_panel_inside(ui));
        });
    }

    fn tiles_panel_inside(&mut self, ui: &mut egui::Ui) {
        let Some(tm) = self.editor.page.tile_map() else { return };
        let (tool, shared, tile, selected) = (tm.tool, tm.shared, tm.tile, tm.selection.is_some());
        let (count, chars, mode) = (tm.project.tiles.len(), tm.project.chars.len(), tm.project.mode);
        let editing = self.tiles_view.editing.as_ref().map(|e| e.tile);
        ui.label(egui::RichText::new(tr("Tiles")).strong());
        ui.label(egui::RichText::new(tr(mode.name())).small().color(crate::theme::text_dim()));
        // The map tools, or Paint's own tools painting pixels; a tile on its own is only painted.
        let mut chosen = tool;
        if let Some(t) = editing {
            ui.label(egui::RichText::new(tf!("Painting tile {t} on its own")).strong().color(crate::theme::accent()));
            // Only painting, and picking a character (as Alt and a click does).
            if chosen.is_some_and(|t| t != MapTool::Pick) {
                chosen = None;
            }
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut chosen, None, tr("Paint")).on_hover_text(tr("Paint's tools paint pixels into the characters under them"));
                ui.selectable_value(&mut chosen, Some(MapTool::Pick), tr("Pick")).on_hover_text(tr("Click a character of the tile to choose it, for its colours (Alt and a click does too)"));
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut chosen, None, tr("Paint")).on_hover_text(tr("Paint's tools paint pixels into the characters under them"));
                for t in MapTool::ALL {
                    ui.selectable_value(&mut chosen, Some(t), tr(t.name())).on_hover_text(tr(t.tip()));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.tiles_view.grid, tr("Tile grid")).on_hover_text(tr("Faint lines on the tiles' edges, over the map"));
                ui.checkbox(&mut self.tiles_view.shade, tr("Shade alternate tiles")).on_hover_text(tr("Every other tile shown 30% darker, as a chequerboard (only shown, never painted)"));
            });
        }
        let mut everywhere = shared;
        ui.checkbox(&mut everywhere, tr("Change shared tiles everywhere")).on_hover_text(tr("On: painting a tile changes every place that uses it. Off: the places painted get their own characters and tile first"));
        if let Some(tm) = self.editor.page.tile_map_mut() {
            tm.tool = chosen;
            tm.shared = everywhere;
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(selected, egui::Button::new(tr("Copy block")).small()).on_hover_text(tr("The block selected on the map becomes what's placed")).clicked() {
                self.editor.page.copy_map_block();
            }
            if ui.add_enabled(selected, egui::Button::new(tr("Clear block")).small()).on_hover_text(tr("Tile 0 in the block selected")).clicked() && self.editor.page.clear_map_block() {
                self.editor.page_changed();
            }
        });
        ui.separator();
        // What's under the mouse on the map, on the current layer.
        let layer = self.editor.page.current;
        let under = self.tiles_view.hover.and_then(|(x, y)| self.editor.page.tile_map()?.under(layer, x, y));
        let words = match under {
            Some(((mx, my), t, c)) => tf!("Under the mouse: tile {t}, character {c} (at {mx}, {my})"),
            None => tr("Point at the map to see its tile here.").to_string(),
        };
        ui.label(egui::RichText::new(words).small().color(crate::theme::text_dim()));
        // The tile set, a click choosing one.
        ui.label(tf!("Tile set: {count} tiles"));
        let thumb = {
            let (tw, th) = self.editor.page.tile_map().map_or((16, 16), |t| t.tile_pixels());
            let s = (28.0 / tw.max(th) as f32).clamp(0.5, 4.0);
            vec2(tw as f32 * s, th as f32 * s)
        };
        let per_row = ((ui.available_width() / (thumb.x + 2.0)) as usize).max(1);
        let mut clicked = None;
        let mut opened = None;
        egui::ScrollArea::vertical().id_salt("paint-tile-set").max_height(170.0).show(ui, |ui| {
            let rows = count.div_ceil(per_row);
            let (area, response) = ui.allocate_exact_size(vec2(per_row as f32 * (thumb.x + 2.0), rows as f32 * (thumb.y + 2.0)), Sense::click());
            let id = self.tiles_view.tiles.as_ref().map(|t| t.id());
            let mut mesh = id.map(egui::Mesh::with_texture);
            for t in 0..count {
                let r = Rect::from_min_size(area.min + vec2((t % per_row) as f32 * (thumb.x + 2.0), (t / per_row) as f32 * (thumb.y + 2.0)), thumb);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                match (self.tile_uv(t), &mut mesh) {
                    (Some(uv), Some(m)) => m.add_rect_with_uv(r, uv, Color32::WHITE),
                    _ => {
                        ui.painter().rect_filled(r, 0.0, Color32::from_rgb(255, 0, 255));
                    }
                }
            }
            if let Some(m) = mesh {
                ui.painter().add(egui::Shape::mesh(m));
            }
            let chosen = Rect::from_min_size(area.min + vec2((tile % per_row) as f32 * (thumb.x + 2.0), (tile / per_row) as f32 * (thumb.y + 2.0)), thumb);
            ui.painter().rect_stroke(chosen, 0.0, Stroke::new(2.0, crate::theme::accent()), StrokeKind::Outside);
            // The tile under the mouse on the map.
            if let Some((_, t, _)) = under.filter(|u| u.1 < count) {
                let r = Rect::from_min_size(area.min + vec2((t % per_row) as f32 * (thumb.x + 2.0), (t / per_row) as f32 * (thumb.y + 2.0)), thumb);
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, ui.visuals().strong_text_color()), StrokeKind::Outside);
            }
            if let Some(p) = response.hover_pos() {
                let (col, row) = (((p.x - area.min.x) / (thumb.x + 2.0)) as usize, ((p.y - area.min.y) / (thumb.y + 2.0)) as usize);
                let t = row * per_row + col;
                if col < per_row && t < count {
                    let response = response.on_hover_text(tf!("Tile {t} (double-click to paint it on its own)"));
                    if response.double_clicked() {
                        opened = Some(t);
                    } else if response.clicked() {
                        clicked = Some(t);
                    }
                }
            }
        });
        if let Some(t) = opened {
            self.open_tile_view(t);
            return;
        }
        if let Some(t) = clicked
            && let Some(tm) = self.editor.page.tile_map_mut()
        {
            tm.choose(t);
            if editing.is_none() && (tm.tool.is_none() || tm.tool == Some(MapTool::Select)) {
                tm.tool = Some(MapTool::Place);
            }
        }
        // The chosen tile's number and operations.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tf!("Chosen: tile {tile}")).strong());
            if editing.is_none() && ui.small_button(tr("New tile")).on_hover_text(tr("A copy of the chosen tile with characters of its own, in the first tile the map doesn't use, chosen to place")).clicked() {
                match self.editor.page.new_tile() {
                    Ok(t) => {
                        self.editor.page_changed();
                        self.tiles_view.note = tf!("Tile {t} made from tile {tile}.");
                    }
                    Err(why) => self.tiles_view.note = why,
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, how, tip) in [
                ("\u{2194}", TileTurn::FlipAcross, "Flip the tile left to right"),
                ("\u{2195}", TileTurn::FlipDown, "Flip the tile top to bottom"),
                ("\u{21BB}", TileTurn::Rotate, "Turn the tile a quarter clockwise (a square tile without wide pixels)"),
                ("Invert", TileTurn::Invert, "Swap the tile's set and clear pixels"),
            ] {
                if ui.small_button(tr(label)).on_hover_text(tr(tip)).clicked() {
                    self.tiles_step(label, |tm| {
                        tm.turn_tile(how);
                    });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(tr("Own characters")).on_hover_text(tr("Gives this tile copies of its characters, so painting it changes no other tile")).clicked() {
                let mut made = 0;
                self.tiles_step("Own characters", |tm| made = tm.project.own_chars(tm.tile));
                self.tiles_view.note = tf!("{made} characters added for tile {tile}.");
            }
            if ui.small_button(tr("Tidy")).on_hover_text(tr("Takes out characters no tile uses, and makes those just like another one")).clicked() {
                let mut gone = 0;
                self.tiles_step("Tidy characters", |tm| gone = tm.project.tidy_chars());
                self.tiles_view.note = tf!("{gone} characters taken out.");
            }
        });
        self.tile_colours(ui);
        ui.separator();
        // The characters, small; a click chooses one, whose colours are set when each character has its own.
        ui.label(tf!("Characters: {chars}"));
        let own_char = self.editor.page.tile_map().map_or(0, |t| t.char);
        let mut picked_char = None;
        if let Some(tex) = &self.tiles_view.chars {
            let cell = ((ui.available_width() - 4.0) / CHAR_COLUMNS as f32).floor().clamp(4.0, 16.0);
            let rows = chars.div_ceil(CHAR_COLUMNS);
            let texture = tex.size_vec2();
            egui::ScrollArea::vertical().id_salt("paint-tile-chars").max_height(150.0).show(ui, |ui| {
                let (area, response) = ui.allocate_exact_size(vec2(CHAR_COLUMNS as f32 * cell, rows as f32 * cell), Sense::click());
                let mut mesh = egui::Mesh::with_texture(tex.id());
                for c in 0..chars {
                    let (cx, cy) = ((c % CHAR_COLUMNS) as f32, (c / CHAR_COLUMNS) as f32);
                    let r = Rect::from_min_size(area.min + vec2(cx * cell, cy * cell), vec2(cell, cell));
                    if !ui.is_rect_visible(r) || (cy + 1.0) * CHAR as f32 > texture.y + 0.5 {
                        continue;
                    }
                    let uv = Rect::from_min_size(pos2(cx * CHAR as f32 / texture.x, cy * CHAR as f32 / texture.y), vec2(CHAR as f32 / texture.x, CHAR as f32 / texture.y));
                    mesh.add_rect_with_uv(r, uv, Color32::WHITE);
                }
                ui.painter().add(egui::Shape::mesh(mesh));
                let chosen = Rect::from_min_size(area.min + vec2((own_char % CHAR_COLUMNS) as f32 * cell, (own_char / CHAR_COLUMNS) as f32 * cell), vec2(cell, cell));
                ui.painter().rect_stroke(chosen, 0.0, Stroke::new(1.5, crate::theme::accent()), StrokeKind::Outside);
                if let Some(p) = response.hover_pos() {
                    let c = ((p.y - area.min.y) / cell) as usize * CHAR_COLUMNS + ((p.x - area.min.x) / cell) as usize;
                    if c < chars && response.on_hover_text(tf!("Character {c} (click to choose it, for its colours)")).clicked() {
                        picked_char = Some(c);
                    }
                }
            });
        }
        if let Some(c) = picked_char
            && let Some(tm) = self.editor.page.tile_map_mut()
        {
            tm.char = c;
        }
        if !self.tiles_view.note.is_empty() {
            ui.label(egui::RichText::new(&self.tiles_view.note).small().color(crate::theme::text_dim()));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Export\u{2026}")).on_hover_text(tr("The tile map as source or binary files, as the tile map and level editor writes them")).clicked() {
                self.close_tile_view();
                self.tiles_view.export_open = true;
            }
            if ui.button(tr("Load tile set\u{2026}")).on_hover_text(tr("Characters and tiles from a tile set, another tile map, a PNG sheet or raw characters, in place of these or after them")).clicked() {
                self.load_tile_set_asked();
            }
            if ui.button(tr("Save tile set\u{2026}")).on_hover_text(tr("The characters and tiles without the map: as a tile set (.lts), a PNG sheet, or raw characters (.bin, .64c)")).clicked() {
                self.save_tile_set_asked();
            }
        });
    }

    /// The Export box: which parts, in which form, to the clipboard, a source file or binary files.
    pub(super) fn tile_export_window(&mut self, ctx: &egui::Context) {
        if !self.tiles_view.export_open {
            return;
        }
        self.close_tile_view();
        let Some(project) = self.editor.page.tile_project() else {
            self.tiles_view.export_open = false;
            return;
        };
        let mut open = true;
        let mut note = None;
        let Some(tm) = self.editor.page.tile_map_mut() else { return };
        crate::fit::Dialog::new(tr("Export the tile map")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for part in Part::ALL {
                    let mut on = tm.parts.contains(&part);
                    if ui.checkbox(&mut on, tr(part.name())).on_hover_text(tr(part.tip())).changed() {
                        if on {
                            tm.parts.push(part);
                        } else {
                            tm.parts.retain(|p| *p != part);
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("paint-tile-form").selected_text(tr(tm.form.name())).width(230.0).show_ui(ui, |ui| {
                    for form in crate::table_gen::Form::ALL {
                        ui.selectable_value(&mut tm.form, form, tr(form.name()));
                    }
                });
                ui.label(tr("Label"));
                ui.add(egui::TextEdit::singleline(&mut tm.label).desired_width(100.0));
            });
            ui.checkbox(&mut tm.big_endian, tr("Big-endian")).on_hover_text(tr("Words high byte first, as the 68000 has them; otherwise low byte first (Z80, 6502, x86)"));
            ui.horizontal(|ui| {
                let source = || project.source(&tm.label, &tm.parts, tm.form, 1000);
                if ui.button(tr("Copy")).on_hover_text(tr("In the form chosen, to the clipboard")).clicked() {
                    ui.ctx().copy_text(crate::i18n::comments(&source()));
                    note = Some(tr("Copied to the clipboard.").to_string());
                }
                if ui.button(tr("Save as source\u{2026}")).on_hover_text(tr("In the form chosen, as a file")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the tile map's source")).set_file_name(format!("{}.{}", tm.label, source_ending(tm.form))).save_file()
                {
                    note = Some(match crate::codec::write_file(&path, crate::i18n::comments(&source()).as_bytes()) {
                        Ok(()) => tf!("Saved {}.", path.display()),
                        Err(e) => tf!("Couldn't save {}.\n\n{e}", path.display()),
                    });
                }
                if ui.button(tr("Binary files\u{2026}")).on_hover_text(tr("Each part as a file of its own, into a folder")).clicked()
                    && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(tr("Save the binary files into a folder")).pick_folder()
                {
                    note = Some(match write_binaries(&project, &tm.label, &tm.parts, tm.big_endian, &folder) {
                        Ok(n) => tf!("Saved {n} files in {}.", folder.display()),
                        Err(e) => e,
                    });
                }
            });
            if !self.tiles_view.note.is_empty() {
                ui.label(egui::RichText::new(&self.tiles_view.note).small().color(crate::theme::text_dim()));
            }
        });
        if let Some(n) = note {
            self.tiles_view.note = n;
        }
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.tiles_view.export_open = false;
        }
    }
}

impl PaintTab {
    /// Whether a tile is open on its own.
    pub(super) fn tile_view_open(&self) -> bool {
        self.tiles_view.editing.is_some()
    }

    /// The map's page: the one shown, or the one put by while a tile is open on its own.
    pub(super) fn map_page(&self) -> &Page {
        self.tiles_view.editing.as_ref().map_or(&self.editor.page, |e| &e.map_page)
    }

    /// A tile opened on its own, big, to paint with all of Paint's tools: a page of just that tile (in a map of one
    /// place, with the whole tile set), every change going into the map's tile set as its own step.
    pub(super) fn open_tile_view(&mut self, tile: usize) {
        self.close_tile_view();
        let Some(tm) = self.editor.page.tile_map() else { return };
        if tile >= tm.project.tiles.len() {
            return;
        }
        let name = tm.project.layers.first().map(|l| l.name.clone()).unwrap_or_default();
        let one = Project { map_size: (1, 1), layers: vec![crate::tile_map::Layer { name, cells: vec![tile as u16], shown: true }], ..tm.project.clone() };
        let shared = tm.shared;
        let mut page = Page::from_tile_map(one);
        page.palette = self.editor.page.palette.clone();
        if let Some(sub) = page.tile_map_mut() {
            sub.shared = shared;
            sub.choose(tile);
            sub.tool = None;
        }
        self.editor.cancel();
        self.editor.selection = None;
        let map_page = std::mem::replace(&mut self.editor.page, page);
        let v = &mut self.editor.view;
        self.tiles_view.editing = Some(TileEdit { tile, map_page: Box::new(map_page), zoom: v.zoom, pan: v.pan });
        v.fit = true;
        self.tiles_view.held = None;
        self.editor.refresh_all();
    }

    /// What was painted on the tile open on its own put into the map's tile set, as a step of the map's.
    pub(super) fn sync_tile_view(&mut self) {
        let Some(edit) = &mut self.tiles_view.editing else { return };
        let Some(sub) = self.editor.page.tile_map() else { return };
        let Some(real) = edit.map_page.tile_map() else { return };
        let same = |s: &Project, r: &Project| s.chars == r.chars && s.tiles == r.tiles && s.palette == r.palette && s.colours == r.colours && s.backgrounds == r.backgrounds && s.colouring == r.colouring;
        let new = Project { layers: real.project.layers.clone(), map_size: real.project.map_size, ctm: real.project.ctm, ..sub.project.clone() };
        let palette = self.editor.page.palette.clone();
        // While the tile is being painted, the map shows the stroke as it goes; the step is made when it ends.
        if self.editor.page.stroke_open() {
            if !same(&sub.project, &real.project) {
                edit.map_page.show_tiles_for_now(new);
            }
            return;
        }
        edit.map_page.tile_stroke_gone();
        let Some(real) = edit.map_page.tile_map() else { return };
        if same(&sub.project, &real.project) {
            return;
        }
        edit.map_page.change_tiles("Paint the tile", |tm| tm.project = new);
        edit.map_page.palette = palette;
    }

    /// Back to the map from a tile open on its own, the map in view as it was.
    pub(super) fn close_tile_view(&mut self) {
        self.sync_tile_view();
        let Some(edit) = self.tiles_view.editing.take() else { return };
        self.editor.cancel();
        self.editor.selection = None;
        let sub = std::mem::replace(&mut self.editor.page, *edit.map_page);
        if let (Some(from), Some(tm)) = (sub.tile_map(), self.editor.page.tile_map_mut()) {
            tm.shared = from.shared;
            tm.choose(from.tile);
        }
        let v = &mut self.editor.view;
        (v.zoom, v.pan, v.fit) = (edit.zoom, edit.pan, false);
        self.tiles_view.held = None;
        self.editor.refresh_all();
    }

    /// Where the button back to the map goes, at the top of the canvas, while a tile is open on its own.
    pub(super) fn tile_close_rect(&self, visible: Rect) -> Option<Rect> {
        self.tiles_view.editing.as_ref()?;
        let size = vec2(300.0, 40.0);
        Some(Rect::from_center_size(pos2(visible.center().x, visible.min.y + 12.0 + size.y / 2.0), size))
    }

    /// The button back to the map.
    pub(super) fn tile_close_button(&mut self, ui: &mut egui::Ui, rect: Option<Rect>) {
        let Some(rect) = rect else { return };
        let text = egui::RichText::new(tr("\u{2190} Close tile, return to map")).size(17.0).strong();
        let button = egui::Button::new(text).fill(crate::theme::accent()).corner_radius(6.0);
        if ui.put(rect, button).on_hover_text(tr("Back to the map, as it was (Esc)")).clicked() {
            self.close_tile_view();
        }
    }

    /// Load tile set: the file asked for, then the box.
    fn load_tile_set_asked(&mut self) {
        let Some(path) = crate::sys_dialogs::file_dialog()
            .set_title(tr("Load a tile set"))
            .add_filter(tr("Tile sets, tile maps, PNG sheets and raw characters"), &["lts", "ltm", "ctm", "png", "bin", "chr", "64c"])
            .add_filter(tr("Any file"), &["*"])
            .pick_file()
        else {
            return;
        };
        if let Err(why) = self.start_tile_set_load(&path) {
            self.tiles_view.note = why;
        }
    }

    /// A tile set file read, and the Load tile set box opened for it.
    pub(super) fn start_tile_set_load(&mut self, path: &Path) -> Result<(), String> {
        self.close_tile_view();
        let map = self.editor.page.tile_map().map(|t| t.project.tile_size).ok_or_else(String::new)?;
        let kind = crate::tile_set::Kind::of(path).ok_or_else(|| tr("Tile sets are loaded from .lts, .ltm, .ctm, .png, .bin, .chr and .64c files.").to_string())?;
        let bytes = std::fs::read(path).map_err(|e| tf!("Couldn't read {}.\n\n{e}", path.display()))?;
        let source = crate::tile_set::read(kind, &bytes).map_err(|e| tf!("Couldn't load {}.\n\n{e}", path.display()))?;
        let recorded = crate::tile_set::recorded_size(&source);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.tiles_view.load = Some(Box::new(LoadBox { name, size: recorded.unwrap_or(map), recorded: recorded.is_some(), source, add: false, worked: None }));
        Ok(())
    }

    /// What the Load tile set box's choices make, worked out again when they change.
    fn work_out_load(&mut self) {
        let Some(map) = self.editor.page.tile_map().map(|t| t.project.clone()) else { return };
        let Some(b) = self.tiles_view.load.as_deref_mut() else { return };
        if b.worked.as_ref().is_some_and(|w| w.0 == b.size && w.1 == b.add) {
            return;
        }
        let differences = crate::tile_set::differences(&b.source, &map, b.size);
        let fitted = crate::tile_set::convert(&b.source, &map, b.size).and_then(|(chars, tiles)| {
            let mut trial = map.clone();
            let note = crate::tile_set::apply(&mut trial, chars.clone(), tiles.clone(), b.add)?;
            Ok((chars, tiles, note))
        });
        b.worked = Some((b.size, b.add, differences, fitted));
    }

    /// The tile set in the box loaded into the map, as one step. Says what was done, or why it wasn't.
    pub(super) fn finish_tile_set_load(&mut self) -> Result<String, String> {
        self.work_out_load();
        let Some(b) = self.tiles_view.load.take() else { return Err(String::new()) };
        let Some((_, add, _, fitted)) = b.worked else { return Err(String::new()) };
        let (chars, tiles, _) = fitted?;
        let mut done = Err(String::new());
        self.editor.page.change_tiles("Load tile set", |tm| done = crate::tile_set::apply(&mut tm.project, chars, tiles, add));
        if done.is_ok() {
            self.editor.page_changed();
        }
        done
    }

    /// The Load tile set box: what doesn't match the map, the tile size where the file doesn't say, Replace or Add.
    pub(super) fn tile_set_window(&mut self, ctx: &egui::Context) {
        if self.tiles_view.load.is_none() {
            return;
        }
        self.work_out_load();
        let Some(b) = self.tiles_view.load.as_deref_mut() else { return };
        let mut open = true;
        let (mut load, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Load a tile set")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(egui::RichText::new(&b.name).strong());
            if !b.recorded {
                ui.horizontal(|ui| {
                    ui.label(tr("Its tiles are"));
                    ui.add(egui::DragValue::new(&mut b.size.0).range(1..=16));
                    ui.label("\u{D7}");
                    ui.add(egui::DragValue::new(&mut b.size.1).range(1..=16));
                    ui.label(tr("characters"));
                });
            }
            let (differences, fitted) = match &b.worked {
                Some((_, _, d, f)) => (d.clone(), f.as_ref().map(|(_, t, note)| (t.len(), note.clone())).map_err(Clone::clone)),
                None => (Vec::new(), Err(String::new())),
            };
            if differences.is_empty() {
                ui.label(tr("It matches the map."));
            } else {
                ui.label(egui::RichText::new(tr("\u{26A0} This tile set doesn't match the map:")).strong().color(crate::theme::rainbow_mistake()));
                for d in &differences {
                    ui.label(format!("\u{2022} {d}"));
                }
            }
            ui.add_space(4.0);
            ui.radio_value(&mut b.add, false, tr("Replace the map's tile set"));
            ui.radio_value(&mut b.add, true, tr("Add after the last tile used"));
            match &fitted {
                Ok((_, note)) => {
                    ui.label(egui::RichText::new(note).small().color(crate::theme::text_dim()));
                }
                Err(why) if !why.is_empty() => {
                    ui.label(egui::RichText::new(tf!("It doesn't fit: {why}")).color(crate::theme::rainbow_mistake()));
                }
                Err(_) => {}
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = if differences.is_empty() { tr("Load") } else { tr("Load anyway") };
                load = ui.add_enabled(fitted.is_ok(), egui::Button::new(label)).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if load {
            self.tiles_view.note = match self.finish_tile_set_load() {
                Ok(note) => note,
                Err(why) => why,
            };
        } else if !open || cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.tiles_view.load = None;
        }
    }

    /// Save tile set: where, and as what (by the name's ending).
    fn save_tile_set_asked(&mut self) {
        self.close_tile_view();
        let Some(tm) = self.editor.page.tile_map() else { return };
        let c64 = tm.project.mode.c64();
        let mut dialog = crate::sys_dialogs::file_dialog()
            .set_title(tr("Save the tile set"))
            .set_file_name(format!("{}.lts", tm.label))
            .add_filter(tr("Tile set"), &["lts"])
            .add_filter(tr("PNG sheet of the tiles"), &["png"])
            .add_filter(tr("Raw characters"), &["bin", "chr"]);
        if c64 {
            dialog = dialog.add_filter(tr("C64 character set with its load address (.64c)"), &["64c"]);
        }
        let Some(path) = dialog.save_file() else { return };
        self.tiles_view.note = match self.save_tile_set(&path) {
            Ok(()) => tf!("Saved {}.", path.display()),
            Err(why) => why,
        };
    }

    /// The tile set saved as the name's ending says (a tile set file if it says nothing Paint knows).
    pub(super) fn save_tile_set(&mut self, path: &Path) -> Result<(), String> {
        self.close_tile_view();
        let project = self.editor.page.tile_project().ok_or_else(String::new)?;
        let (path, kind) = match crate::tile_set::Kind::of(path).filter(|k| *k != crate::tile_set::Kind::TileMap) {
            Some(kind) => (path.to_path_buf(), kind),
            None => (path.with_extension("lts"), crate::tile_set::Kind::Lts),
        };
        let bytes = crate::tile_set::file_bytes(&project, kind)?;
        crate::codec::write_file(&path, &bytes).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()))
    }
}

impl PaintTab {
    /// The Tiles panel's Colours: how colouring goes (the same everywhere, each tile its own, each character its
    /// own), the colours shared by every character (the C64's backgrounds and multicolours), and the chosen tile's
    /// or character's own, each limited to the machine's colours and each change one step, shown on the map at once.
    /// For the C64's modes and the Spectrum's; the modes of so many bits take their colours from the palette.
    fn tile_colours(&mut self, ui: &mut egui::Ui) {
        use crate::tile_map_editor::{c64_choice, spectrum_choice};
        let Some(tm) = self.editor.page.tile_map() else { return };
        let mode = tm.project.mode;
        if !mode.c64() && mode != Mode::Spectrum {
            return;
        }
        use crate::paint::page::{own_colour_slots, shared_colour_slots};
        let (was_colouring, was_backgrounds, was_own) = (tm.project.colouring, tm.project.backgrounds, tm.own_colours());
        let (tile, char) = (tm.tile, tm.char);
        let (mut colouring, mut backgrounds, mut own) = (was_colouring, was_backgrounds, was_own);
        ui.separator();
        let heading = ui.label(egui::RichText::new(tr("Colours")).strong());
        // A pen double-clicked in the toolbox: here is where its colour is set.
        if std::mem::take(&mut self.tiles_view.show_colours) {
            heading.scroll_to_me(Some(egui::Align::Min));
        }
        egui::ComboBox::from_id_salt("paint-tile-colouring").selected_text(tr(colouring.name())).show_ui(ui, |ui| {
            for c in Colouring::ALL {
                ui.selectable_value(&mut colouring, c, tr(c.name()));
            }
        });
        // The colours every character shares.
        let shared = shared_colour_slots(mode);
        if !shared.is_empty() {
            ui.label(egui::RichText::new(tr("Shared by every character")).small().strong());
            for &(slot, label) in shared {
                ui.label(egui::RichText::new(tr(label)).small());
                c64_choice(ui, ("paint-tile-bg", slot), &mut backgrounds[slot]);
            }
        }
        // Each character its own: the chosen tile's characters, laid out as the tile is, each with its colours.
        let mut char_change = None;
        if was_colouring == Colouring::Char {
            char_change = self.char_colour_grid(ui);
        }
        // The chosen tile's own (or everyone's, when they're the same everywhere): whose they are, and how another
        // is chosen.
        let (whose, how) = match was_colouring {
            Colouring::Project => (tr("Colours used everywhere").to_string(), None),
            Colouring::Tile => (tf!("Tile {tile}'s colours"), Some(tr("Choose a tile in the tile set, or paint on one, to set its colours."))),
            Colouring::Char => (String::new(), None),
        };
        if !whose.is_empty() {
            ui.add_space(2.0);
            ui.label(egui::RichText::new(whose).small().strong());
        }
        if let Some(how) = how {
            ui.label(egui::RichText::new(how).small().color(crate::theme::text_dim()));
        }
        if was_colouring == Colouring::Char {
            // Set in the grid above.
        } else if mode.c64() {
            for &(slot, label) in own_colour_slots(mode) {
                ui.label(egui::RichText::new(tr(label)).small());
                if mode == Mode::C64Multicolour {
                    // One colour of its own, 0 to 7, and whether it's multicolour (colour RAM's bit 3).
                    let (mut colour, mut multi) = (own[slot] & 7, own[slot] & 8 != 0);
                    ui.horizontal(|ui| {
                        small_colour(ui, ("paint-tile-own", slot), &mut colour, Palette8::C64Eight, tr(label));
                        ui.checkbox(&mut multi, tr("Multicolour")).on_hover_text(tr("On, the characters show all four pens, their pixels twice as wide; off, they're hires, showing only Background and Character colour (colour RAM's bit 3)"));
                    });
                    own[slot] = (own[slot] & !15) | colour | if multi { 8 } else { 0 };
                } else {
                    c64_choice(ui, ("paint-tile-own", slot), &mut own[slot]);
                }
            }
            // ECM: which background a character shows is the top two bits of its number.
            if mode == Mode::C64Ecm && was_colouring == Colouring::Char {
                let bg = (char >> 6) & 3;
                ui.label(egui::RichText::new(tf!("Its background is ${:04X}, from its number (characters {} to {})", 0xD021 + bg, bg * 64, bg * 64 + 63)).small().color(crate::theme::text_dim()));
            }
        } else {
            let attribute = own[0];
            let (mut ink, mut paper, mut bright, mut flash) = (attribute & 7, (attribute >> 3) & 7, attribute & 0x40 != 0, attribute & 0x80 != 0);
            ui.horizontal(|ui| {
                ui.label(tr("Ink"));
                spectrum_choice(ui, "paint-tile-ink", &mut ink, bright);
            });
            ui.horizontal(|ui| {
                ui.label(tr("Paper"));
                spectrum_choice(ui, "paint-tile-paper", &mut paper, bright);
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut bright, tr("Bright"));
                ui.checkbox(&mut flash, tr("Flash"));
            });
            own[0] = ink | (paper << 3) | if bright { 0x40 } else { 0 } | if flash { 0x80 } else { 0 };
        }
        let note = crate::paint::page::hardware_note(mode);
        if !note.is_empty() {
            ui.label(egui::RichText::new(tr(note)).small().color(crate::theme::text_dim()));
        }
        let mut changed = false;
        if colouring != was_colouring {
            changed |= self.editor.page.change_tiles("Colouring", |tm| tm.project.colouring = colouring);
        } else if backgrounds != was_backgrounds {
            changed |= self.editor.page.change_tiles("Shared colours", |tm| tm.project.backgrounds = backgrounds);
        } else if own != was_own {
            changed |= self.editor.page.change_tiles("Colours", |tm| tm.set_own_colours(own));
        } else if let Some((c, colours)) = char_change {
            changed |= self.editor.page.change_tiles("Character colours", |tm| tm.set_char_colours(c, colours));
        }
        if changed {
            self.editor.page_changed();
        }
    }
}

impl PaintTab {
    /// The chosen tile's characters, laid out as the tile is, each with its number and every colour of its own
    /// (as many as the mode gives a character); the chosen character, and the one under the mouse on a tile open on
    /// its own, marked. A click on a number chooses that character. Gives the character whose colours were changed,
    /// and to what.
    fn char_colour_grid(&mut self, ui: &mut egui::Ui) -> Option<(usize, crate::tile_map::Colours)> {
        use crate::paint::page::own_colour_slots;
        let tm = self.editor.page.tile_map()?;
        let p = &tm.project;
        let (mode, tile, chosen) = (p.mode, tm.tile, tm.char);
        let (tw, _) = p.tile_size;
        let cells: Vec<usize> = p.tiles.get(tile)?.cells.iter().map(|&c| usize::from(c)).collect();
        let colours: Vec<crate::tile_map::Colours> = cells.iter().map(|&c| p.chars.get(c).map_or(p.colours, |ch| ch.colours)).collect();
        let pointed = self.tiles_view.editing.as_ref().and(self.tiles_view.hover).and_then(|(x, y)| tm.under(0, x, y)).map(|u| u.2);
        ui.add_space(2.0);
        ui.label(egui::RichText::new(tf!("Tile {tile}'s characters, each with its own colours")).small().strong());
        ui.label(egui::RichText::new(tr("Click a number to choose that character. A character's colours are the same in every tile that uses it.")).small().color(crate::theme::text_dim()));
        let mut change = None;
        let mut picked = None;
        egui::Grid::new("paint-char-colours").num_columns(tw).spacing([6.0, 6.0]).show(ui, |ui| {
            for (k, &c) in cells.iter().enumerate() {
                let mut now = colours[k];
                let frame = egui::Frame::new().inner_margin(egui::Margin::same(2)).corner_radius(3.0).stroke(if c == chosen {
                    Stroke::new(2.0, crate::theme::accent())
                } else if Some(c) == pointed {
                    Stroke::new(1.5, ui.visuals().strong_text_color())
                } else {
                    Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                });
                frame.show(ui, |ui| {
                    ui.vertical(|ui| {
                        let number = ui.selectable_label(c == chosen, egui::RichText::new(format!("#{c}")).small());
                        if number.on_hover_text(tf!("Character {c}: click to choose it")).clicked() {
                            picked = Some(c);
                        }
                        let hover = |what: &str| tf!("Character {c}'s {what}. Changing it changes every tile that uses character {c}.");
                        if mode == Mode::Spectrum {
                            let a = now[0];
                            let (mut ink, mut paper, mut bright, mut flash) = (a & 7, (a >> 3) & 7, a & 0x40 != 0, a & 0x80 != 0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(tr("INK")).small());
                                small_colour(ui, ("paint-char-ink", k), &mut ink, Palette8::Spectrum(bright), &hover(tr("INK")));
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(tr("PAPER")).small());
                                small_colour(ui, ("paint-char-paper", k), &mut paper, Palette8::Spectrum(bright), &hover(tr("PAPER")));
                            });
                            ui.checkbox(&mut bright, egui::RichText::new(tr("BRIGHT")).small()).on_hover_text(hover(tr("BRIGHT")));
                            ui.checkbox(&mut flash, egui::RichText::new(tr("FLASH")).small()).on_hover_text(hover(tr("FLASH")));
                            now[0] = ink | (paper << 3) | if bright { 0x40 } else { 0 } | if flash { 0x80 } else { 0 };
                        } else if mode == Mode::C64Multicolour {
                            // One colour of its own, 0 to 7, and whether it's multicolour (colour RAM's bit 3).
                            let (mut colour, mut multi) = (now[0] & 7, now[0] & 8 != 0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("11").small().monospace());
                                small_colour(ui, ("paint-char-own", k, 0), &mut colour, Palette8::C64Eight, &hover(tr("11 Character colour (colour RAM)")));
                            });
                            ui.checkbox(&mut multi, egui::RichText::new(tr("Multicolour")).small()).on_hover_text(tf!("Character {c}: on, it shows all four pens, its pixels twice as wide; off, it's hires, showing only Background and Character colour (colour RAM's bit 3). Every tile using character {c} changes with it."));
                            now[0] = (now[0] & !15) | colour | if multi { 8 } else { 0 };
                        } else {
                            for &(slot, label) in own_colour_slots(mode) {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(label.split(' ').next().unwrap_or("")).small().monospace());
                                    small_colour(ui, ("paint-char-own", k, slot), &mut now[slot], Palette8::C64, &hover(tr(label)));
                                });
                            }
                        }
                    });
                });
                if now != colours[k] && change.is_none() {
                    change = Some((c, now));
                }
                if (k + 1) % tw == 0 {
                    ui.end_row();
                }
            }
        });
        if let Some(c) = picked
            && let Some(tm) = self.editor.page.tile_map_mut()
        {
            tm.char = c;
        }
        change
    }
}

/// Which colours a small colour button offers.
#[derive(Clone, Copy)]
enum Palette8 {
    /// The C64's sixteen.
    C64,
    /// The C64's first eight: multicolour text's Character colour.
    C64Eight,
    /// The Spectrum's eight, bright or not.
    Spectrum(bool),
}

/// A small colour button: the colour as a swatch, and the machine's colours to choose from.
fn small_colour(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &mut u8, kind: Palette8, hover: &str) {
    const SPECTRUM: [&str; 8] = ["black", "blue", "red", "magenta", "green", "cyan", "yellow", "white"];
    let count: u8 = if matches!(kind, Palette8::C64) { 16 } else { 8 };
    let colour = |i: u8| match kind {
        Palette8::C64 => crate::tile_map::c64_colour(i),
        Palette8::C64Eight => crate::tile_map::c64_colour(i & 7),
        Palette8::Spectrum(bright) => crate::zx_screen::colour(i & 7, bright),
    };
    let name = |i: u8| match kind {
        Palette8::C64 => tf!("{i}: {}", tr(crate::c64_gfx::NAMES[usize::from(i & 15)])),
        Palette8::C64Eight => tf!("{i}: {}", tr(crate::c64_gfx::NAMES[usize::from(i & 7)])),
        Palette8::Spectrum(_) => tr(SPECTRUM[usize::from(i & 7)]).to_string(),
    };
    let current = *value % count;
    let shown = egui::RichText::new("\u{25A0}").size(16.0).color(colour(current));
    egui::ComboBox::from_id_salt(id)
        .width(34.0)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for i in 0..count {
                ui.selectable_value(value, i, egui::RichText::new(tf!("\u{25A0} {}", name(i))).color(colour(i)));
            }
        })
        .response
        .on_hover_text(format!("{} ({})", hover, name(current)));
}

impl PaintTab {
    /// On a tile map painted with pens: the pens shown in the colours they have in the character under the mouse
    /// (or the chosen one), and the foreground and background kept to pens there are.
    pub(super) fn keep_pens(&mut self) {
        use crate::paint::editor::Button as Pen;
        if self.editor.page.tile_map().is_none() {
            return;
        }
        // The toolbox is drawn every frame: nothing else to do when they change.
        self.editor.page.show_pens(self.tiles_view.hover);
        let n = self.editor.page.palette.len();
        if n == 0 {
            return;
        }
        let last = (n - 1).min(255) as u8;
        if usize::from(self.editor.fg) >= n || self.editor.fg_rgb.is_some() {
            self.editor.set_colour(Pen::Left, self.editor.fg.min(last));
        }
        if usize::from(self.editor.bg) >= n || self.editor.bg_rgb.is_some() {
            self.editor.set_colour(Pen::Right, self.editor.bg.min(last));
        }
    }

    /// The toolbox's palette on a tile map painted with pens: a row for each pen, its colour (in the character
    /// under the mouse, or the chosen one) and its bits and name. Left and right buttons choose the foreground and
    /// background pen; a pen's colour is set only under Colours in the Tiles panel (a double-click goes there).
    pub(super) fn pen_strip(&mut self, ui: &mut egui::Ui, area: Rect) {
        use super::paint_screen::Hit;
        use crate::paint::editor::Button as Pen;
        let Some(tm) = self.editor.page.tile_map() else { return };
        let mode = tm.project.mode;
        let layer = self.editor.page.current;
        let (t, c) = self.tiles_view.hover.and_then(|(x, y)| tm.under(layer, x, y)).map_or((tm.tile, tm.char), |(_, t, c)| (t, c));
        let pens = crate::paint::page::pens_of(mode);
        let unused: Vec<Option<String>> = (0..pens.len()).map(|i| tm.pen_unused(t, c, i as u8)).collect();
        let painter = ui.painter_at(area);
        let row = 20.0;
        for (i, &(bits, short, long)) in pens.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(area.min.x, area.min.y + i as f32 * (row + 2.0)), vec2(area.width(), row));
            if rect.max.y > area.max.y {
                break;
            }
            let pen = i as u8;
            let r = ui.interact(rect, ui.scope_id().with(("paint-pen", i)), Sense::click());
            let swatch = Rect::from_min_size(rect.min, vec2(22.0, row));
            painter.rect_filled(swatch, 0.0, self.colour_of(crate::paint::page::Ink::Index(pen)));
            if self.editor.fg == pen {
                painter.rect_stroke(swatch, 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
                painter.rect_stroke(swatch.shrink(2.0), 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
            }
            if self.editor.bg == pen {
                let m = Rect::from_min_size(swatch.right_top() + vec2(-6.0, 1.0), vec2(5.0, 5.0));
                painter.rect_filled(m, 0.0, Color32::BLACK);
                painter.rect_stroke(m, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
            }
            let text = if r.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
            painter.text(pos2(swatch.max.x + 3.0, rect.min.y + 1.0), egui::Align2::LEFT_TOP, bits, egui::FontId::monospace(9.0), text);
            painter.text(pos2(swatch.max.x + 3.0, rect.max.y - 1.0), egui::Align2::LEFT_BOTTOM, tr(short), egui::FontId::proportional(9.5), text);
            self.hits.push((Hit::Swatch(pen), rect));
            let mut hover = tf!("{}: left-click to paint with it, right-click for the background pen. Its colour is set under Colours in the Tiles panel (double-click to go there).", tr(long));
            if let Some(why) = &unused[i] {
                painter.rect_filled(swatch, 0.0, ui.visuals().panel_fill.gamma_multiply(0.75));
                painter.line_segment([swatch.left_bottom(), swatch.right_top()], Stroke::new(1.0, ui.visuals().weak_text_color()));
                hover = format!("{why}. {hover}");
            }
            if r.double_clicked() {
                self.tiles_view.show_colours = true;
            } else if r.clicked() {
                self.editor.set_colour(Pen::Left, pen);
            }
            if r.secondary_clicked() {
                self.editor.set_colour(Pen::Right, pen);
            }
            r.on_hover_text(hover);
        }
    }
}

/// The parts as binary files, into a folder, as the tile map editor writes them. Says how many.
pub(super) fn write_binaries(project: &Project, label: &str, parts: &[Part], big_endian: bool, folder: &Path) -> Result<usize, String> {
    let files = project.binaries(label, parts, big_endian);
    for (name, bytes) in &files {
        let path = folder.join(name);
        crate::codec::write_file(&path, bytes).map_err(|e| tf!("Couldn't save {}.\n\n{e}", path.display()))?;
    }
    Ok(files.len())
}

/// The usual ending of a source file in a form.
fn source_ending(form: crate::table_gen::Form) -> &'static str {
    use crate::table_gen::Form;
    match form {
        Form::Basic => "bas",
        Form::C | Form::Arduino => "c",
        Form::Rust => "rs",
        Form::Go => "go",
        Form::Pascal => "pas",
        Form::Java => "java",
        Form::CSharp => "cs",
        Form::Kotlin => "kt",
        Form::Swift => "swift",
        Form::Php => "php",
        Form::Python => "py",
        Form::JavaScript => "js",
        Form::Lua => "lua",
        Form::AmigaE => "e",
        Form::Fortran => "f90",
        Form::Forth => "fs",
        Form::Json => "json",
        Form::Csv => "csv",
        Form::Nasm | Form::Masm => "asm",
        _ => "s",
    }
}
