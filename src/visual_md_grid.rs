//! The grid a table is drawn as while the caret is in it: each cell is its own text (as it's written in the file,
//! so what's typed is what's seen), with lines between, and the selection and caret in the cell they're in. It also
//! says which cell a click is in, for a table that isn't being edited and is drawn as the preview draws it.

use crate::rich_view::{Look, text_format};
use crate::theme;
use crate::visual_md_table::Table;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, text::CCursor};
use std::sync::Arc;

/// Room round the text in a cell.
pub const PAD_X: f32 = 6.0;
pub const PAD_Y: f32 = 4.0;
const MIN_WIDTH: f32 = 48.0;

/// A table's cells laid out for a width.
pub struct Grid {
    pub widths: Vec<f32>,
    /// One for each drawn row (the line of dashes isn't drawn).
    pub heights: Vec<f32>,
    pub galleys: Vec<Vec<Arc<egui::Galley>>>,
    /// How each column is lined up, as the line of dashes says.
    pub aligns: Vec<crate::visual_md_table::Align>,
    pub width: f32,
    pub height: f32,
}

pub fn layout(ctx: &egui::Context, table: &Table, room: f32) -> Grid {
    let galley = |text: &str, header: bool, wrap: f32| {
        let mut job = egui::text::LayoutJob::single_section(text.to_string(), text_format(Look { strong: header, ..Look::default() }, crate::preview::TABLE_SIZE, false));
        job.wrap.max_width = wrap;
        ctx.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let cell_text = |visible: usize, column: usize| -> String { table.rows[table.row_of_visible(visible)].cells.get(column).map(|cell| cell.text.clone()).unwrap_or_default() };
    let rows = table.visible_rows();
    let mut widths: Vec<f32> = (0..table.columns).map(|column| (0..rows).map(|row| galley(&cell_text(row, column), row == 0, f32::INFINITY).size().x.ceil()).fold(0.0, f32::max) + 2.0 * PAD_X + 2.0).map(|w| w.max(MIN_WIDTH)).collect();
    let total: f32 = widths.iter().sum();
    if total > room && room > 0.0 {
        let factor = room / total;
        for width in &mut widths {
            *width = (*width * factor).max(MIN_WIDTH.min(room / table.columns as f32));
        }
    }
    let galleys: Vec<Vec<Arc<egui::Galley>>> = (0..rows).map(|row| (0..table.columns).map(|column| galley(&cell_text(row, column), row == 0, (widths[column] - 2.0 * PAD_X).max(10.0))).collect()).collect();
    let row_height = ctx.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(crate::preview::TABLE_SIZE)));
    let heights: Vec<f32> = galleys.iter().map(|row| row.iter().map(|g| g.size().y).fold(row_height, f32::max) + 2.0 * PAD_Y).collect();
    Grid { width: widths.iter().sum(), height: heights.iter().sum(), widths, heights, galleys, aligns: (0..table.columns).map(|c| table.aligns.get(c).copied().unwrap_or(crate::visual_md_table::Align::None)).collect() }
}

impl Grid {
    /// How far a cell's text is moved along from the cell's left edge (past the room round it), for the column's alignment.
    pub fn offset(&self, row: usize, column: usize) -> f32 {
        use crate::visual_md_table::Align;
        let room = (self.widths[column] - 2.0 * PAD_X).max(0.0);
        let spare = (room - self.galleys[row][column].size().x).max(0.0);
        match self.aligns[column] {
            Align::Right => spare,
            Align::Centre => spare / 2.0,
            _ => 0.0,
        }
    }

    /// Where a cell is, from the grid's top left.
    pub fn cell_rect(&self, row: usize, column: usize) -> Rect {
        let x: f32 = self.widths[..column].iter().sum();
        let y: f32 = self.heights[..row].iter().sum();
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(self.widths[column], self.heights[row]))
    }

    /// The row and column at a point from the grid's top left (the nearest, for a point outside), and how many
    /// characters into that cell's text it is.
    pub fn hit(&self, point: Pos2) -> (usize, usize, usize) {
        let mut y = 0.0;
        let mut row = self.heights.len() - 1;
        for (number, height) in self.heights.iter().enumerate() {
            if point.y < y + height {
                row = number;
                break;
            }
            y += height;
        }
        let mut x = 0.0;
        let mut column = self.widths.len() - 1;
        for (number, width) in self.widths.iter().enumerate() {
            if point.x < x + width {
                column = number;
                break;
            }
            x += width;
        }
        let galley = &self.galleys[row][column];
        let inside = Vec2::new(point.x - x - PAD_X - self.offset(row, column), point.y - y - PAD_Y);
        let at: usize = galley.cursor_from_pos(inside).index.into();
        (row, column, at)
    }
}

/// Which row and column a point is on in a table drawn as the preview draws it (from the table's top left).
pub fn preview_hit(ctx: &egui::Context, rows: &[Vec<Vec<crate::preview::Span>>], room: f32, point: Pos2) -> (usize, usize) {
    let (galleys, widths) = crate::preview::table_galleys(ctx, rows, room);
    let spacing = ctx.global_style().spacing.item_spacing.y;
    let mut y = 0.0;
    let mut row = galleys.len().saturating_sub(1);
    for (number, cells) in galleys.iter().enumerate() {
        y += cells.iter().map(|g| g.size().y).fold(0.0, f32::max) + crate::preview::TABLE_ROW_MARGIN * 2.0 + spacing;
        if point.y < y {
            row = number;
            break;
        }
    }
    let mut x = 0.0;
    let mut column = widths.len().saturating_sub(1);
    for (number, width) in widths.iter().enumerate() {
        x += width + crate::preview::TABLE_GAP;
        if point.x < x {
            column = number;
            break;
        }
    }
    (row, column)
}

/// Draws the grid with its top left at `origin`. `selection` is the lower and higher end of what's selected and `caret`
/// is where the caret is, each as a line and a character along it.
#[allow(clippy::too_many_arguments)]
pub fn paint(painter: &egui::Painter, grid: &Grid, table: &Table, origin: Pos2, selection: Option<((usize, usize), (usize, usize))>, caret: Option<(usize, usize)>, selection_colour: Color32, caret_colour: Color32) {
    let line_stroke = Stroke::new(1.0, theme::border());
    let outer = Rect::from_min_size(origin, Vec2::new(grid.width, grid.height));
    painter.rect_filled(Rect::from_min_size(origin, Vec2::new(grid.width, grid.heights[0])), 0.0, theme::ruler_back());
    for row in 0..grid.heights.len() {
        let line = table.first_line + table.row_of_visible(row);
        for column in 0..grid.widths.len() {
            let rect = grid.cell_rect(row, column).translate(origin.to_vec2());
            let galley = &grid.galleys[row][column];
            let text_at = rect.min + Vec2::new(PAD_X + grid.offset(row, column), PAD_Y);
            let content = table.rows[table.row_of_visible(row)].cells.get(column).map(|cell| cell.content);
            if let (Some(((from_line, from_col), (to_line, to_col))), Some((start, end))) = (selection, content)
                && line >= from_line
                && line <= to_line
            {
                let from = if line == from_line { from_col.max(start) } else { start };
                let to = if line == to_line { to_col.min(end) } else { end };
                if to > from {
                    for piece in crate::rich_view::text_rects(galley, from - start, to - start) {
                        painter.rect_filled(piece.translate(text_at.to_vec2()), 0.0, selection_colour);
                    }
                }
            }
            painter.galley(text_at, galley.clone(), theme::text());
            if let (Some((caret_line, caret_col)), Some((start, end))) = (caret, content)
                && caret_line == line
                && caret_col >= start.min(end)
                && caret_col <= end.max(start)
                && cell_holds(table, line - table.first_line, column, caret_col)
            {
                let at = galley.pos_from_cursor(CCursor::new(caret_col.saturating_sub(start)));
                let top = text_at + at.min.to_vec2();
                painter.rect_filled(Rect::from_min_max(Pos2::new(top.x - 0.75, top.y), Pos2::new(top.x + 0.75, top.y + at.height().max(14.0))), 0.0, caret_colour);
            }
        }
    }
    // The lines between.
    let mut y = origin.y;
    painter.hline(outer.x_range(), y, line_stroke);
    for height in &grid.heights {
        y += height;
        painter.hline(outer.x_range(), y, line_stroke);
    }
    let mut x = origin.x;
    painter.vline(x, outer.y_range(), line_stroke);
    for width in &grid.widths {
        x += width;
        painter.vline(x, outer.y_range(), line_stroke);
    }
}

/// Whether a place in a row's line is in this cell and not the one next to it (where two meet, the caret is in the first).
fn cell_holds(table: &Table, row: usize, column: usize, col: usize) -> bool {
    let cells = &table.rows[row].cells;
    cells.iter().position(|cell| col <= cell.raw.1).unwrap_or(cells.len().saturating_sub(1)) == column
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual_md_table::read;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |_| {});
        ctx
    }

    #[test]
    fn columns_are_lined_up_as_the_line_of_dashes_says_and_clicks_agree() {
        let ctx = context();
        let lines: Vec<String> = ["| Left | Middle | Right |", "|:-----|:------:|------:|", "| a | b | c |"].map(String::from).to_vec();
        let table = read(0, &lines).unwrap();
        let grid = layout(&ctx, &table, 800.0);
        // The header row is the widest in each column, so it has nothing spare; the short row below has.
        assert!(grid.offset(1, 0) < 0.01, "left stays at the left");
        let (middle, right) = (grid.offset(1, 1), grid.offset(1, 2));
        assert!(middle > 5.0, "centred: {middle}");
        // Right-aligned is all of the spare room, and centred is half of what's spare in its own column.
        let spare = |column: usize| grid.widths[column] - 2.0 * PAD_X - grid.galleys[1][column].size().x;
        assert!((right - spare(2)).abs() < 0.01 && (middle - spare(1) / 2.0).abs() < 0.01);
        // A click on the letter of a right-aligned cell lands on that letter, not on the start of the cell.
        let rect = grid.cell_rect(1, 2);
        let letter = Pos2::new(rect.min.x + PAD_X + right + 2.0, rect.center().y);
        assert_eq!(grid.hit(letter), (1, 2, 0));
        let past = Pos2::new(rect.max.x - 1.0, rect.center().y);
        assert_eq!(grid.hit(past), (1, 2, 1), "after the letter");
        // Every cell has room: the grid is as wide as its columns.
        assert!((grid.width - grid.widths.iter().sum::<f32>()).abs() < 0.01);
        assert_eq!(grid.heights.len(), 2, "the line of dashes isn't drawn");
    }
}
