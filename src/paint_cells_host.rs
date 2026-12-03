//! A cell machine's picture on the screen: the Bitmap and Cell colours rows at the top of the Layers panel, each with
//! an eye (hiding the cell colours shows the raw bitmap, hiding the bitmap shows the attributes), and the menu of a cell
//! that Ctrl and the right button open while the Paint cell colours tool is in hand.

use super::egui;
use super::paint_screen::{Hit, PaintTab};
use crate::i18n::tr;
use crate::paint::editor::Tool;
use crate::paint::raster::Pt;
use egui::{Align2, FontId, Pos2, Rect, Sense, Stroke, vec2};

/// An eye as the Layers panel draws them: open, or struck through when what it stands for is hidden.
fn eye(ui: &egui::Ui, at: Rect, shown: bool) {
    let tint = if shown { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let c = ui.painter();
    c.circle_stroke(at.center(), 6.0, Stroke::new(1.5, tint));
    if shown {
        c.circle_filled(at.center(), 2.5, tint);
    } else {
        c.line_segment([at.center() + vec2(-6.0, 6.0), at.center() + vec2(6.0, -6.0)], Stroke::new(1.5, tint));
    }
}

impl PaintTab {
    /// The rows of a cell page's two parts, above its layers: the Cell colours and the Bitmap, each with an eye.
    pub(super) fn cell_rows(&mut self, ui: &mut egui::Ui) {
        if !self.editor.page.format.cells.is_some_and(|c| c.keeps_bits()) {
            return;
        }
        let rows = [(Hit::CellColoursEye, tr("Cell colours"), self.editor.cell_colours_shown(), tr("Show or hide the cells' colours: hidden, the raw bitmap shows, set bits black and clear bits white, and painting sets bits (left button) and clears them (right)")), (Hit::BitmapEye, tr("Bitmap"), self.editor.bitmap_shown(), tr("Show or hide the cells' bitmap: hidden, each cell shows as its PAPER with its INK in the middle"))];
        for (hit, name, shown, hover) in rows {
            let (row, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            if r.hovered() {
                ui.painter().rect_filled(row, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let at = Rect::from_min_size(row.min + vec2(2.0, 1.0), vec2(20.0, 20.0));
            eye(ui, at, shown);
            ui.painter().text(row.min + vec2(28.0, 11.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), if shown { ui.visuals().text_color() } else { ui.visuals().weak_text_color() });
            self.hits.push((hit, at));
            if r.clicked() {
                if hit == Hit::CellColoursEye {
                    self.editor.show_cell_colours(!shown);
                } else {
                    self.editor.show_bitmap(!shown);
                }
            }
            r.on_hover_text(hover);
        }
        ui.separator();
    }

    /// Whether a press is Ctrl and the right button on a cell while the Paint cell colours tool is in hand: then the
    /// cell's menu opens there in place of painting.
    pub(super) fn cell_menu_press(&mut self, at: Pt, screen: Pos2, right: bool, ctrl: bool) -> bool {
        if !(right && ctrl && self.editor.tool == Tool::CellColours) || self.editor.page.cell_at(at).is_none() {
            return false;
        }
        self.cell_menu = Some((at, screen));
        true
    }

    /// The menu of the cell Ctrl and the right button were pressed on, while it is open.
    pub(super) fn cell_menu_window(&mut self, ctx: &egui::Context) {
        let Some((at, place)) = self.cell_menu else { return };
        let multicolour = self.editor.page.format.cells.is_some_and(|c| c.background);
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique("paint-cell-menu")).order(egui::Order::Foreground).fixed_pos(place).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(220.0);
                for (n, label, enabled) in [(0, tr("Invert the cell's pixels  (x)"), true), (1, tr("Swap INK and PAPER, keeping the look  (X)"), !multicolour)] {
                    if ui.add_enabled(enabled, egui::Button::new(label).frame(false)).clicked() {
                        chosen = Some(n);
                    }
                }
            });
        });
        self.box_rect = Some(area.response.rect);
        let clicked_away = ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p)) && !area.response.hovered();
        match chosen {
            Some(0) => {
                self.editor.invert_cells(Some(at));
                self.cell_menu = None;
            }
            Some(_) => {
                self.editor.swap_cells(Some(at));
                self.cell_menu = None;
            }
            None if clicked_away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) => self.cell_menu = None,
            None => {}
        }
    }
}

impl super::Limoniter {
    /// A screenshot step: the cell machine's picture in front (opened in Paint if it is the file in front) with the
    /// Layers panel open; `how` is "bitmap" for its cell colours hidden, "attrs" for its bitmap hidden, "tool" for the
    /// Paint cell colours tool in hand and "menu" for a cell's menu open, joined by "+".
    pub(super) fn paint_cells_step(&mut self, how: &str) {
        if !self.paint_front()
            && let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone())
        {
            self.open_paint_file(&path);
        }
        let Some(tab) = self.paint_tab() else { return };
        tab.editor.view.layers_open = true;
        for part in how.split('+') {
            match part {
                "bitmap" => tab.editor.show_cell_colours(false),
                "attrs" => tab.editor.show_bitmap(false),
                "tool" | "menu" => tab.editor.toggle_cell_tool(),
                // The cell grid, which shows each cell's palette bank on a machine with banks.
                "grid" if !tab.editor.view.cell_grid => tab.editor.toggle_cell_grid(),
                _ => {}
            }
            if part == "menu" {
                tab.cell_menu = Some(((60, 40), egui::pos2(300.0, 260.0)));
            }
        }
    }
}
