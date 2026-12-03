//! What Paint's grid, symmetry, text and ellipse turning look like on the page, and their requesters: the Grid box
//! (cell size and offset, and Adjust), the Symmetry box (point or tile, cyclic or mirror, order, tile size, and
//! Place) and Choose Font (the list, size, bold, italic, underline, how edges are drawn, and a sample). The things
//! themselves are `paint::aids`, `paint::text` and `paint::editor`; this only shows them.

use super::paint_screen::{PaintTab, Xf};
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::aids::{Adjust, GridKind, Kind, MOST_ORDER};
use crate::paint::text::{self, Face, FontSpec};
use egui::{Color32, Rect, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BoxKind {
    Grid,
    Symmetry,
    Font,
    /// Which bitplane to copy this one to, and which two to swap.
    PlanesCopy,
    PlanesSwap,
}

/// The requester that is open on a Paint tab.
pub(super) enum ToolBox {
    Grid,
    Symmetry,
    Font(Box<FontBox>),
    Colour(Box<ColourBox>),
    Planes(PlanesBox),
    Ham(Box<super::paint_ham_host::HamBox>),
    /// Any colour for the foreground or background, where the picture can show any.
    Free(Box<FreeColourBox>),
}

/// Choosing a colour outside the palette, for one button.
pub(super) struct FreeColourBox {
    button: crate::paint::editor::Button,
    colour: Color32,
}

/// The box that asks which bitplanes to copy or swap: from `a` to `b`, or `a` with `b`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PlanesBox {
    pub(super) swap: bool,
    pub(super) a: u8,
    pub(super) b: u8,
}

/// Changing a colour of the palette: the picture shows it as it's chosen, Keep it makes it one step, Put it back
/// (or Esc) leaves the palette as it was.
pub(super) struct ColourBox {
    index: u8,
    before: crate::paint::palette::Palette,
    colour: Color32,
}

/// Choose Font's working copy: Ok puts it into use, Cancel gives it up.
pub(super) struct FontBox {
    faces: Vec<Face>,
    pub(super) spec: FontSpec,
    filter: String,
    /// What the last try at a font file said, if it went wrong.
    message: Option<String>,
    sample: Option<(FontSpec, text::Rendered)>,
}

impl FontBox {
    fn new(spec: FontSpec) -> FontBox {
        let mut faces = text::font_list();
        // A font from a file that is in use is kept in the list, so it can be chosen again.
        if !faces.contains(&spec.face) {
            faces.insert(1, spec.face.clone());
        }
        FontBox { faces, spec, filter: String::new(), message: None, sample: None }
    }
}

const SAMPLE_WIDTH: i32 = 360;

impl PaintTab {
    pub(super) fn open_box(&mut self, kind: BoxKind) {
        self.tool_box = match (kind, self.tool_box.take()) {
            // Asking again for the box that is open closes it.
            (BoxKind::Grid, Some(ToolBox::Grid)) | (BoxKind::Symmetry, Some(ToolBox::Symmetry)) | (BoxKind::Font, Some(ToolBox::Font(_))) => None,
            (BoxKind::Grid, _) => Some(ToolBox::Grid),
            (BoxKind::Symmetry, _) => Some(ToolBox::Symmetry),
            (BoxKind::PlanesCopy | BoxKind::PlanesSwap, _) => {
                let a = self.editor.working_plane();
                let b = if a == 0 { 1 } else { 0 };
                Some(ToolBox::Planes(PlanesBox { swap: kind == BoxKind::PlanesSwap, a, b }))
            }
            (BoxKind::Font, _) => Some(ToolBox::Font(Box::new(FontBox::new(self.editor.aids.font.clone())))),
        };
        if self.tool_box.is_none() {
            self.box_rect = None;
        }
    }

    /// Opens the box that chooses any colour for a button, starting from the colour it paints now.
    pub(super) fn open_free_colour_box(&mut self, button: crate::paint::editor::Button) {
        if let Some(ToolBox::Colour(b)) = &self.tool_box {
            self.editor.restore_palette(&b.before.clone());
        }
        let [r, g, b] = match self.editor.ink(button) {
            crate::paint::page::Ink::Rgb(c) => c,
            crate::paint::page::Ink::Index(i) => self.editor.page.palette.get(i),
        };
        self.tool_box = Some(ToolBox::Free(Box::new(FreeColourBox { button, colour: Color32::from_rgb(r, g, b) })));
    }

    /// Opens the box that changes colour `index` of the palette (a double-click on it).
    pub(super) fn open_colour_box(&mut self, index: u8) {
        // A tile map's pens have their colours set only under Colours in the Tiles panel: it's shown instead.
        if self.editor.page.tile_map().is_some_and(|t| t.pens) {
            self.tiles_view.show_colours = true;
            return;
        }
        if let Some(ToolBox::Colour(b)) = &self.tool_box {
            self.editor.restore_palette(&b.before.clone());
        }
        let before = self.editor.page.palette.clone();
        let [r, g, b] = before.get(index);
        self.tool_box = Some(ToolBox::Colour(Box::new(ColourBox { index, before, colour: Color32::from_rgb(r, g, b) })));
    }

    // ---------- On the page ----------

    /// The aids over one view of the page: the grid's lines, the symmetry's centre, the caret of text being typed, the
    /// cell being dragged out for the grid, and the handle of an ellipse that can be turned.
    /// With palette banks, each cell's bank as a small number in its corner, where the cells are big enough on the
    /// screen to hold one. A cell of only the backdrop has none.
    fn paint_cell_banks(&self, painter: &egui::Painter, xf: &Xf, rule: &crate::paint::format::CellRule) {
        let page = &self.editor.page;
        let seen = self.shown_indices();
        let (w, h) = (page.width, page.height);
        if rule.banks.is_none() || page.plane.is_some() || seen.len() != w * h || (rule.width as f32 * xf.sx) < 14.0 || (rule.height as f32 * xf.sy) < 12.0 {
            return;
        }
        let backdrop = rule.background.then_some(page.background);
        let view = painter.clip_rect();
        let font = egui::FontId::proportional(9.0);
        for cy in 0..h.div_ceil(rule.height) {
            for cx in 0..w.div_ceil(rule.width) {
                let (x0, y0) = (cx * rule.width, cy * rule.height);
                let corner = pos2(xf.origin.x + x0 as f32 * xf.sx, xf.origin.y + y0 as f32 * xf.sy);
                if !view.expand(16.0).contains(corner) {
                    continue;
                }
                let cell: Vec<u8> = (y0..(y0 + rule.height).min(h)).flat_map(|y| (x0..(x0 + rule.width).min(w)).map(move |x| seen[y * w + x])).collect();
                let Some(bank) = crate::paint::banks::cell_bank(rule, backdrop, &cell) else { continue };
                let text = bank.to_string();
                painter.text(corner + vec2(2.0, 2.0), egui::Align2::LEFT_TOP, &text, font.clone(), Color32::BLACK);
                painter.text(corner + vec2(1.0, 1.0), egui::Align2::LEFT_TOP, &text, font.clone(), Color32::from_rgb(120, 200, 255));
            }
        }
    }

    pub(super) fn paint_aids(&self, painter: &egui::Painter, xf: &Xf) {
        let e = &self.editor;
        let (pw, ph) = (e.page.width as i32, e.page.height as i32);
        let at = |x: f32, y: f32| pos2(xf.origin.x + x * xf.sx, xf.origin.y + y * xf.sy);
        let faint = Stroke::new(1.0, Color32::from_rgba_unmultiplied(140, 140, 140, 110));
        let g = e.aids.grid;
        if g.show && g.kind == GridKind::Isometric {
            if xf.sx >= 2.0 && xf.sy >= 2.0 && g.w as f32 / 2.0 * xf.sx >= 5.0 {
                for ((x0, y0), (x1, y1)) in g.iso_lines(pw, ph) {
                    painter.line_segment([at(x0, y0), at(x1, y1)], faint);
                }
            }
        } else if g.show && xf.sx >= 2.0 && xf.sy >= 2.0 && g.w as f32 * xf.sx >= 5.0 && g.h as f32 * xf.sy >= 5.0 {
            for x in g.columns(0, pw + 1) {
                painter.line_segment([at(x as f32, 0.0), at(x as f32, ph as f32)], faint);
            }
            for y in g.rows(0, ph + 1) {
                painter.line_segment([at(0.0, y as f32), at(pw as f32, y as f32)], faint);
            }
        }
        if let (true, Some(rule)) = (e.view.cell_grid, e.page.format.cells) {
            let (cw, ch) = (rule.width as i32, rule.height as i32);
            // Cells too small on the screen to tell apart are left out.
            if cw as f32 * xf.sx >= 3.0 && ch as f32 * xf.sy >= 3.0 {
                let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 200, 255, 90));
                for x in (cw..pw).step_by(cw as usize) {
                    painter.line_segment([at(x as f32, 0.0), at(x as f32, ph as f32)], edge);
                }
                for y in (ch..ph).step_by(ch as usize) {
                    painter.line_segment([at(0.0, y as f32), at(pw as f32, y as f32)], edge);
                }
                self.paint_cell_banks(painter, xf, &rule);
            }
            for r in e.page.stroke_clashes() {
                let c = Rect::from_two_pos(at(r.x0 as f32, r.y0 as f32), at(r.x1 as f32, r.y1 as f32));
                painter.rect_stroke(c, 0.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Inside);
                painter.rect_stroke(c, 0.0, Stroke::new(1.0, Color32::from_rgb(255, 120, 60)), egui::StrokeKind::Inside);
            }
        }
        if let Adjust::Dragging(a, b) = e.aids.adjust {
            let r = Rect::from_two_pos(at(a.0 as f32, a.1 as f32), at(b.0 as f32 + 1.0, b.1 as f32 + 1.0));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Middle);
        }
        let s = e.aids.symmetry;
        if s.on {
            let tint = Color32::from_rgb(255, 220, 60);
            if s.kind == Kind::Tile {
                let line = Stroke::new(1.0, Color32::from_rgba_unmultiplied(80, 200, 255, 140));
                let mut x = s.tile_w.max(1);
                while x < pw {
                    painter.line_segment([at(x as f32, 0.0), at(x as f32, ph as f32)], line);
                    x += s.tile_w.max(1);
                }
                let mut y = s.tile_h.max(1);
                while y < ph {
                    painter.line_segment([at(0.0, y as f32), at(pw as f32, y as f32)], line);
                    y += s.tile_h.max(1);
                }
            } else {
                let c = at(s.centre.0 as f32 + 0.5, s.centre.1 as f32 + 0.5);
                for (colour, d) in [(Color32::BLACK, 1.0), (tint, 0.0)] {
                    let o = vec2(d, d);
                    painter.line_segment([c + o - vec2(7.0, 0.0), c + o + vec2(7.0, 0.0)], Stroke::new(1.0, colour));
                    painter.line_segment([c + o - vec2(0.0, 7.0), c + o + vec2(0.0, 7.0)], Stroke::new(1.0, colour));
                    painter.circle_stroke(c + o, 4.0, Stroke::new(1.0, colour));
                }
            }
        }
        if let Some(t) = &e.aids.text {
            let (x, y, h) = t.caret_at;
            let (a, b) = (at(x as f32, y as f32), at(x as f32, (y + h) as f32));
            painter.line_segment([a + vec2(1.0, 1.0), b + vec2(1.0, 1.0)], Stroke::new(1.0, Color32::BLACK));
            painter.line_segment([a, b], Stroke::new(1.0, Color32::WHITE));
        }
        if let Some(h) = e.ellipse_handle() {
            let c = at(h.0 as f32 + 0.5, h.1 as f32 + 0.5);
            painter.circle_filled(c, 5.0, Color32::from_rgb(255, 220, 60));
            painter.circle_stroke(c, 5.0, Stroke::new(1.0, Color32::BLACK));
        }
    }

    // ---------- The requesters ----------

    /// Shows the open requester, if any, and notes where it is so that a click in it doesn't paint.
    pub(super) fn tool_boxes(&mut self, ctx: &egui::Context) {
        let Some(open_box) = self.tool_box.take() else {
            self.box_rect = None;
            return;
        };
        let mut open = true;
        let mut keep = Some(open_box);
        let mut rect = None;
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        match keep.as_mut() {
            Some(ToolBox::Grid) => {
                let mut done = false;
                rect = crate::fit::Dialog::new(tr("Grid")).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 120.0)).show(ctx, |ui| done = self.grid_ui(ui)).map(|r| r.response.rect);
                open &= !done;
            }
            Some(ToolBox::Symmetry) => {
                let mut done = false;
                rect = crate::fit::Dialog::new(tr("Symmetry")).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 120.0)).show(ctx, |ui| done = self.symmetry_ui(ui)).map(|r| r.response.rect);
                open &= !done;
            }
            Some(ToolBox::Font(font)) => {
                let mut reply = FontReply::Stay;
                rect = crate::fit::Dialog::new(tr("Choose font")).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 80.0)).show(ctx, |ui| font_ui(ui, font, &mut reply)).map(|r| r.response.rect);
                match reply {
                    FontReply::Stay => {}
                    FontReply::Ok => {
                        self.editor.set_font(font.spec.clone());
                        open = false;
                    }
                    FontReply::Cancel => open = false,
                }
            }
            Some(ToolBox::Colour(b)) => {
                let mut reply = FontReply::Stay;
                rect = crate::fit::Dialog::new(tr("Change colour")).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 80.0)).show(ctx, |ui| reply = self.colour_ui(ui, b)).map(|r| r.response.rect);
                match reply {
                    FontReply::Stay => {}
                    FontReply::Ok => {
                        self.editor.keep_palette(&b.before);
                        // Kept: nothing to put back when the box closes.
                        b.before = self.editor.page.palette.clone();
                        open = false;
                    }
                    FontReply::Cancel => open = false,
                }
            }
            Some(ToolBox::Planes(b)) => {
                let mut reply = FontReply::Stay;
                let title = if b.swap { tr("Swap bitplanes") } else { tr("Copy bitplane") };
                let count = self.editor.page.plane_count();
                rect = crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 120.0)).show(ctx, |ui| reply = planes_ui(ui, b, count)).map(|r| r.response.rect);
                match reply {
                    FontReply::Stay => {}
                    FontReply::Ok => {
                        if b.swap {
                            self.editor.swap_planes(b.a, b.b);
                        } else {
                            self.editor.copy_plane(b.a, b.b);
                        }
                        open = false;
                    }
                    FontReply::Cancel => open = false,
                }
            }
            Some(ToolBox::Free(b)) => {
                let mut reply = FontReply::Stay;
                let title = if b.button == crate::paint::editor::Button::Left { tr("Foreground colour") } else { tr("Background colour") };
                rect = crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 120.0)).show(ctx, |ui| {
                    // A HAM6 picture's colours are 4 bits a channel, so the box keeps to them; true colour has all.
                    let options = crate::colour_edit::Options::new(crate::colour_edit::Alpha::Opaque).levels(self.editor.page.palette.depth);
                    crate::colour_edit::colour_picker_options(ui, &mut b.colour, &options, &[]);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Use it")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().egui_wants_keyboard_input() {
                            reply = FontReply::Ok;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            reply = FontReply::Cancel;
                        }
                    });
                }).map(|r| r.response.rect);
                match reply {
                    FontReply::Stay => {}
                    FontReply::Ok => {
                        self.editor.set_rgb(b.button, [b.colour.r(), b.colour.g(), b.colour.b()]);
                        open = false;
                    }
                    FontReply::Cancel => open = false,
                }
            }
            Some(ToolBox::Ham(b)) => {
                use super::paint_ham_host::Reply;
                let mut reply = Reply::Stay;
                rect = crate::fit::Dialog::new(b.title()).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(200.0, 120.0)).show(ctx, |ui| reply = self.ham_ui(ui, b)).map(|r| r.response.rect);
                match reply {
                    Reply::Stay => {}
                    Reply::Ok => {
                        self.ham_apply(b);
                        open = false;
                    }
                    Reply::Cancel => open = false,
                }
            }
            None => {}
        }
        if escape && !crate::colour_edit::was_open(ctx) {
            open = false;
        }
        if !open && let Some(ToolBox::Colour(b)) = &keep {
            self.editor.restore_palette(&b.before);
        }
        if open {
            self.tool_box = keep;
            self.box_rect = rect;
        } else {
            self.box_rect = None;
        }
    }

    /// The colour box of one palette colour, changing the picture as the colour is chosen.
    fn colour_ui(&mut self, ui: &mut egui::Ui, b: &mut ColourBox) -> FontReply {
        let i = b.index;
        let mut reply = FontReply::Stay;
        ui.label(tf!("Colour {i}: every pixel of this colour changes with it."));
        if b.before.is_locked(i) {
            ui.label(tr("The machine fixes this colour, so it can't be changed."));
            if ui.button(tr("Close")).clicked() {
                reply = FontReply::Cancel;
            }
            return reply;
        }
        // In the machine's own steps where it keeps fewer bits (0 to 15 for the Amiga's OCS).
        let options = crate::colour_edit::Options::new(crate::colour_edit::Alpha::Opaque).levels(b.before.depth);
        // And only the colours the mode can show, where it has a set to pick from (the CPC's 27, EGA's 64).
        let pool = b.before.pool.clone();
        if crate::colour_edit::colour_picker_options(ui, &mut b.colour, &options, &pool) {
            self.editor.preview_palette_colour(&b.before, i, [b.colour.r(), b.colour.g(), b.colour.b()]);
        }
        let kept = self.editor.page.palette.get(i);
        if kept != [b.colour.r(), b.colour.g(), b.colour.b()] {
            let hex = format!("#{:02X}{:02X}{:02X}", kept[0], kept[1], kept[2]);
            ui.label(egui::RichText::new(tf!("The machine keeps it as {hex}")).weak());
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Keep it")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().egui_wants_keyboard_input() {
                reply = FontReply::Ok;
            }
            if ui.button(tr("Put it back")).clicked() {
                reply = FontReply::Cancel;
            }
        });
        reply
    }

    /// Gives whether the box is done with.
    fn grid_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut done = false;
        let (pw, ph) = (self.editor.page.width as i32, self.editor.page.height as i32);
        let g = &mut self.editor.aids.grid;
        ui.checkbox(&mut g.show, tr("Show the grid"));
        ui.checkbox(&mut g.on, tr("Snap points to the grid"));
        ui.horizontal(|ui| {
            ui.label(tr("Kind"));
            ui.selectable_value(&mut g.kind, GridKind::Square, tr("Square"));
            ui.selectable_value(&mut g.kind, GridKind::Isometric, tr("Isometric"));
        });
        let iso = g.kind == GridKind::Isometric;
        egui::Grid::new("paint-grid-box").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(if iso { tr("Diamond width") } else { tr("Cell width") });
            ui.add(egui::DragValue::new(&mut g.w).range(1..=pw.max(1)).suffix(" px"));
            ui.end_row();
            // An isometric diamond is always half as high as it is wide, so it has no height of its own to set.
            if !iso {
                ui.label(tr("Cell height"));
                ui.add(egui::DragValue::new(&mut g.h).range(1..=ph.max(1)).suffix(" px"));
                ui.end_row();
            }
            ui.label(tr("Offset across"));
            ui.add(egui::DragValue::new(&mut g.x).range(0..=g.w.max(1) - 1).suffix(" px"));
            ui.end_row();
            ui.label(tr("Offset down"));
            ui.add(egui::DragValue::new(&mut g.y).range(0..=g.h.max(1) - 1).suffix(" px"));
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Adjust")).on_hover_text(tr("Then drag out one cell on the page: where you start is a corner of the grid.")).clicked() {
                self.editor.adjust_grid();
                done = true;
            }
            if ui.button(tr("Close")).clicked() {
                done = true;
            }
        });
        done
    }

    /// Gives whether the box is done with.
    fn symmetry_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut done = false;
        let (pw, ph) = (self.editor.page.width as i32, self.editor.page.height as i32);
        let s = &mut self.editor.aids.symmetry;
        ui.checkbox(&mut s.on, tr("Draw with symmetry"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.kind, Kind::Point, tr("Point"));
            ui.selectable_value(&mut s.kind, Kind::Tile, tr("Tile"));
        });
        ui.separator();
        let mut place = false;
        if s.kind == Kind::Point {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.mirror, false, tr("Cyclic"));
                ui.selectable_value(&mut s.mirror, true, tr("Mirror"));
            });
            ui.add(egui::Slider::new(&mut s.order, 1..=MOST_ORDER).text(tr("Order")));
            let (x, y) = s.centre;
            ui.label(tf!("Centre at {x}, {y}"));
            place = ui.button(tr("Place")).on_hover_text(tr("Then click the page where the centre goes.")).clicked();
        } else {
            egui::Grid::new("paint-symmetry-tile").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Tile width"));
                ui.add(egui::DragValue::new(&mut s.tile_w).range(1..=pw.max(1)).suffix(" px"));
                ui.end_row();
                ui.label(tr("Tile height"));
                ui.add(egui::DragValue::new(&mut s.tile_h).range(1..=ph.max(1)).suffix(" px"));
                ui.end_row();
            });
        }
        ui.add_space(4.0);
        if place {
            self.editor.place_centre();
            done = true;
        }
        if ui.button(tr("Close")).clicked() {
            done = true;
        }
        done
    }
}

enum FontReply {
    Stay,
    Ok,
    Cancel,
}

/// The two plane pickers and the buttons of the box that copies or swaps bitplanes.
fn planes_ui(ui: &mut egui::Ui, b: &mut PlanesBox, count: u8) -> FontReply {
    let mut reply = FontReply::Stay;
    let (first, second) = if b.swap { (tr("Swap"), tr("with")) } else { (tr("Copy"), tr("to")) };
    ui.horizontal(|ui| {
        ui.label(first);
        for (id, value) in [("paint-plane-a", &mut b.a), ("paint-plane-b", &mut b.b)] {
            egui::ComboBox::from_id_salt(id).selected_text(tf!("Bitplane {value}")).show_ui(ui, |ui| {
                for p in 0..count {
                    ui.selectable_value(value, p, tf!("Bitplane {p}"));
                }
            });
            if id == "paint-plane-a" {
                ui.label(second);
            }
        }
    });
    if b.swap {
        ui.label(tr("The palette's colours move with them, so that the picture looks the same. If a colour is locked, only the pixels move."));
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let different = b.a != b.b;
        if ui.add_enabled(different, egui::Button::new(tr("OK"))).clicked() {
            reply = FontReply::Ok;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = FontReply::Cancel;
        }
    });
    reply
}

fn font_ui(ui: &mut egui::Ui, b: &mut FontBox, reply: &mut FontReply) {
    ui.set_min_width(380.0);
    ui.horizontal(|ui| {
        ui.label(tr("Find"));
        ui.add(egui::TextEdit::singleline(&mut b.filter).desired_width(160.0));
        if ui.button(tr("Choose a font file\u{2026}")).clicked() {
            let picked = crate::sys_dialogs::file_dialog().set_title(tr("Choose a font file")).add_filter(tr("Font files"), &["ttf", "otf", "ttc"]).pick_file();
            if let Some(path) = picked {
                match std::fs::read(&path).ok().and_then(text::face_from_file) {
                    Some(face) => {
                        b.faces.insert(1, face.clone());
                        b.spec.face = face;
                        b.message = None;
                    }
                    None => b.message = Some(tf!("{} isn't a font Paint can use.", path.display())),
                }
            }
        }
    });
    if let Some(m) = &b.message {
        ui.colored_label(ui.visuals().error_fg_color, m.as_str());
    }
    let wanted = b.filter.trim().to_lowercase();
    let shown: Vec<usize> = (0..b.faces.len()).filter(|&i| wanted.is_empty() || b.faces[i].clone_name().to_lowercase().contains(&wanted)).collect();
    egui::ScrollArea::vertical().id_salt("paint-font-list").max_height(170.0).auto_shrink([false, false]).show_rows(ui, ui.text_style_height(&egui::TextStyle::Body) + 4.0, shown.len(), |ui, range| {
        for &i in &shown[range] {
            let selected = b.faces[i] == b.spec.face;
            if ui.selectable_label(selected, b.faces[i].clone_name()).clicked() {
                b.spec.face = b.faces[i].clone();
                b.spec.size = b.spec.fitted(b.spec.size);
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(tr("Size"));
        if b.spec.is_bitmap() {
            let mut times = b.spec.size / 8;
            egui::ComboBox::from_id_salt("paint-font-size").selected_text(format!("\u{D7}{times}")).show_ui(ui, |ui| {
                for n in 1..=8 {
                    ui.selectable_value(&mut times, n, format!("\u{D7}{n}  ({} px)", n * 8));
                }
            });
            b.spec.size = times * 8;
        } else {
            ui.add(egui::DragValue::new(&mut b.spec.size).range(text::LEAST_SIZE..=text::MOST_SIZE).suffix(" px"));
        }
        ui.toggle_value(&mut b.spec.bold, tr("Bold"));
        ui.toggle_value(&mut b.spec.italic, tr("Italic"));
        ui.toggle_value(&mut b.spec.underline, tr("Underline"));
    });
    if b.spec.is_bitmap() {
        // The Spectrum's own ways with its letters: PRINT AT's places, and PRINT's PAPER behind each letter.
        ui.horizontal(|ui| {
            ui.checkbox(&mut b.spec.at_cells, tr("At a cell, as PRINT AT")).on_hover_text(tr("The text snaps to the 8\u{D7}8 character cells; off, it goes at any pixel"));
            ui.checkbox(&mut b.spec.print, tr("Written as PRINT does")).on_hover_text(tr("Each letter in INK on its square of PAPER (the other button's colour), and on a Spectrum its cells take those colours; off, only its INK, what is under the rest left as it is"));
        });
    }
    ui.add_enabled_ui(!b.spec.is_bitmap(), |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut b.spec.smooth, false, tr("Crisp")).on_hover_text(tr("Every pixel is the colour or nothing, as pixel art wants."));
            ui.selectable_value(&mut b.spec.smooth, true, tr("Smoothed into the palette")).on_hover_text(tr("Edges are blended with what is under them, using the palette's nearest colours."));
        });
    });
    ui.add_space(4.0);
    sample_ui(ui, b);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Ok")).clicked() {
            *reply = FontReply::Ok;
        }
        if ui.button(tr("Cancel")).clicked() {
            *reply = FontReply::Cancel;
        }
    });
}

/// The sample of the font as it will come out, in black on white.
fn sample_ui(ui: &mut egui::Ui, b: &mut FontBox) {
    if b.sample.as_ref().is_none_or(|(spec, _)| *spec != b.spec) {
        let rendered = text::render(&b.spec, tr("Paint text 0123"), SAMPLE_WIDTH, 0);
        b.sample = Some((b.spec.clone(), rendered));
    }
    let Some((_, r)) = &b.sample else { return };
    let (w, h) = (r.bitmap.width.min(SAMPLE_WIDTH), r.bitmap.height.min(120));
    let (area, _) = ui.allocate_exact_size(vec2(SAMPLE_WIDTH as f32, h as f32 + 8.0), egui::Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 2.0, Color32::WHITE);
    for y in 0..h {
        for x in 0..w {
            let c = r.bitmap.at(x, y);
            let shown = if b.spec.smooth || b.spec.is_bitmap() { c } else if c >= 128 { 255 } else { 0 };
            if shown > 0 {
                let dot = Rect::from_min_size(area.min + vec2(4.0 + x as f32, 4.0 + y as f32), vec2(1.0, 1.0));
                painter.rect_filled(dot, 0.0, Color32::from_black_alpha(shown));
            }
        }
    }
}

impl Face {
    fn clone_name(&self) -> String {
        match self {
            Face::Bitmap(f) => f.name().to_string(),
            Face::Outline { family, file } => if file.is_some() { format!("{family} (file)") } else { family.clone() },
        }
    }
}
