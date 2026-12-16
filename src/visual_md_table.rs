//! Tables edited as grids. A table is lines of text in the file; this reads those lines into rows and cells (each
//! cell knowing where it is in its line), and makes the edits the right-click menu and the keys ask for: rows and
//! columns put in, taken out and moved, columns aligned. Each edit re-writes only that table's lines, and keeps the
//! way the table was written: pipes lined up with padding, or just a space each side of what's in a cell. Typing in a
//! cell isn't here: it is an ordinary edit of that cell's line.

use crate::text_buffer::TextBuffer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Centre,
    Right,
}

/// A cell: where it is in its line (characters), and what's in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Between the pipes either side.
    pub raw: (usize, usize),
    /// What's in it with the spaces round it taken off. An empty cell's is where typing would start.
    pub content: (usize, usize),
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub indent: usize,
    pub cells: Vec<Cell>,
}

/// A table as it's written. `rows[0]` is the header and `rows[1]` the line of dashes under it.
#[derive(Clone, Debug)]
pub struct Table {
    pub first_line: usize,
    pub rows: Vec<Row>,
    pub aligns: Vec<Align>,
    /// Whether the pipes are lined up with padding.
    pub padded: bool,
    pub lead: bool,
    pub trail: bool,
    pub columns: usize,
}

/// What an edit of a table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    RowAbove(usize),
    RowBelow(usize),
    DeleteRow(usize),
    ColumnLeft(usize),
    ColumnRight(usize),
    DeleteColumn(usize),
    MoveColumn(usize, bool),
    Align(usize, Align),
}

/// Where the pipes are in a line, as characters, and whether it starts and ends with one. A pipe after a backslash is
/// part of a cell's text.
fn pipes(chars: &[char], indent: usize) -> Vec<usize> {
    let mut found = Vec::new();
    let mut at = indent;
    while at < chars.len() {
        match chars[at] {
            '\\' => at += 1,
            '|' => found.push(at),
            _ => {}
        }
        at += 1;
    }
    found
}

fn read_row(text: &str) -> (Row, bool, bool) {
    let chars: Vec<char> = text.chars().collect();
    let indent = chars.iter().take_while(|c| **c == ' ' || **c == '\t').count();
    let bars = pipes(&chars, indent);
    let lead = bars.first() == Some(&indent);
    // The stretches between the pipes; and what's after the last pipe, which is a cell too unless it's empty.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut start = if lead { indent + 1 } else { indent };
    for bar in if lead { &bars[1..] } else { &bars[..] } {
        spans.push((start, *bar));
        start = bar + 1;
    }
    let rest_empty = chars[start.min(chars.len())..].iter().all(|c| c.is_whitespace());
    let trail = rest_empty && !bars.is_empty() && (!spans.is_empty() || !lead);
    if !rest_empty {
        spans.push((start, chars.len()));
    }
    let cells = spans
        .into_iter()
        .map(|(from, to)| {
            let mut a = from;
            let mut b = to;
            while a < b && chars[a].is_whitespace() {
                a += 1;
            }
            while b > a && chars[b - 1].is_whitespace() {
                b -= 1;
            }
            let content = if a == b {
                let at = if to - from >= 2 { from + 1 } else { from };
                (at, at)
            } else {
                (a, b)
            };
            Cell { raw: (from, to), content, text: chars[a..b].iter().collect() }
        })
        .collect();
    (Row { text: text.to_string(), indent, cells }, lead, trail)
}

fn align_of(text: &str) -> Option<Align> {
    let t = text.trim();
    let (left, right) = (t.starts_with(':'), t.ends_with(':') && t.len() > 1);
    let dashes = t.trim_start_matches(':').trim_end_matches(':');
    if dashes.is_empty() || !dashes.chars().all(|c| c == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Align::Centre,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    })
}

/// Reads a table from its lines, or says that it's not one this can edit as a grid (a table inside a quote, say).
pub fn read(first_line: usize, lines: &[String]) -> Option<Table> {
    if lines.len() < 2 {
        return None;
    }
    let mut rows = Vec::new();
    let (mut lead, mut trail) = (true, true);
    for (number, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with('>') {
            return None;
        }
        let (row, l, t) = read_row(line);
        if number == 0 {
            if row.cells.is_empty() || !line.contains('|') {
                return None;
            }
            (lead, trail) = (l, t);
        }
        rows.push(row);
    }
    let aligns: Option<Vec<Align>> = rows[1].cells.iter().map(|cell| align_of(&cell.text)).collect();
    let aligns = aligns?;
    if aligns.is_empty() {
        return None;
    }
    let columns = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    let mut table = Table { first_line, rows, aligns, padded: false, lead, trail, columns };
    table.padded = table.looks_padded();
    Some(table)
}

impl Table {
    /// Whether the pipes are lined up, with room round what's in the cells that's more than a space.
    fn looks_padded(&self) -> bool {
        let first: Vec<(usize, usize)> = self.rows[0].cells.iter().map(|c| c.raw).collect();
        if self.rows.iter().any(|row| row.indent != self.rows[0].indent || row.cells.iter().map(|c| c.raw).collect::<Vec<_>>() != first) {
            return false;
        }
        self.rows.iter().enumerate().any(|(number, row)| number != 1 && row.cells.iter().any(|cell| cell.raw.1 - cell.raw.0 > (cell.content.1 - cell.content.0) + 2)) || self.rows[1].cells.iter().any(|cell| cell.raw.1 - cell.raw.0 > cell.text.chars().count() + 2)
    }

    pub fn last_line(&self) -> usize {
        self.first_line + self.rows.len() - 1
    }

    /// How many rows are drawn: all but the line of dashes.
    pub fn visible_rows(&self) -> usize {
        self.rows.len() - 1
    }

    /// The row of the table, from the drawn row's number.
    pub fn row_of_visible(&self, visible: usize) -> usize {
        if visible == 0 { 0 } else { visible + 1 }
    }

    /// The drawn row a row of the table is.
    pub fn visible_of_row(&self, row: usize) -> usize {
        row.saturating_sub(1)
    }

    /// The row and cell a place in the text is in (the line of dashes counts as the header), or None if it isn't in the table.
    pub fn locate(&self, line: usize, col: usize) -> Option<(usize, usize)> {
        if line < self.first_line || line > self.last_line() {
            return None;
        }
        let row = line - self.first_line;
        let cells = &self.rows[row].cells;
        let cell = cells.iter().position(|cell| col <= cell.raw.1).unwrap_or(cells.len().saturating_sub(1));
        let row = if row == 1 { 0 } else { row };
        Some((row, cell.min(self.columns.saturating_sub(1))))
    }

    /// Where typing goes in a cell: the end of what's there.
    pub fn cell_end(&self, row: usize, cell: usize) -> (usize, usize) {
        let line = self.first_line + row;
        match self.rows[row].cells.get(cell.min(self.rows[row].cells.len().saturating_sub(1))) {
            Some(cell) => (line, cell.content.1),
            None => (line, self.rows[row].text.chars().count()),
        }
    }

    /// Where a cell's text begins.
    pub fn cell_start(&self, row: usize, cell: usize) -> (usize, usize) {
        let line = self.first_line + row;
        match self.rows[row].cells.get(cell.min(self.rows[row].cells.len().saturating_sub(1))) {
            Some(cell) => (line, cell.content.0),
            None => (line, 0),
        }
    }

    pub fn cell(&self, row: usize, cell: usize) -> Option<&Cell> {
        self.rows.get(row)?.cells.get(cell)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Writing a table out again

/// The line of dashes for a cell that is this wide (counting the colons).
fn marker(align: Align, width: usize) -> String {
    let width = width.max(match align {
        Align::None => 1,
        Align::Left | Align::Right => 2,
        Align::Centre => 3,
    });
    match align {
        Align::None => "-".repeat(width),
        Align::Left => format!(":{}", "-".repeat(width - 1)),
        Align::Right => format!("{}:", "-".repeat(width - 1)),
        Align::Centre => format!(":{}:", "-".repeat(width - 2)),
    }
}

/// What a table is made of while it's being changed: for a padded table what's in each cell, for another table each
/// cell as it's written between its pipes (spaces and all).
struct Grid {
    cells: Vec<Vec<String>>,
    aligns: Vec<Align>,
    /// How wide each column was written (for a padded table), so that a column no edit touched keeps its width.
    widths: Vec<Option<usize>>,
}

impl Grid {
    fn of(table: &Table) -> Self {
        let cells = table
            .rows
            .iter()
            .map(|row| {
                let mut line: Vec<String> = row.cells.iter().map(|cell| if table.padded { cell.text.clone() } else { cell_raw(row, cell) }).collect();
                line.resize(table.columns, if table.padded { String::new() } else { "  ".to_string() });
                line
            })
            .collect();
        let mut aligns = table.aligns.clone();
        aligns.resize(table.columns, Align::None);
        let widths = (0..table.columns).map(|c| table.rows[0].cells.get(c).filter(|_| table.padded).map(|cell| (cell.raw.1 - cell.raw.0).saturating_sub(2))).collect();
        Self { cells, aligns, widths }
    }

    fn blank_cell(padded: bool) -> String {
        if padded { String::new() } else { "  ".to_string() }
    }
}

fn cell_raw(row: &Row, cell: &Cell) -> String {
    row.text.chars().skip(cell.raw.0).take(cell.raw.1 - cell.raw.0).collect()
}

/// Writes the grid as lines. A row of an unpadded table that hasn't changed is its old text, whatever it was.
fn write(table: &Table, grid: &Grid, was: &[Option<usize>]) -> Vec<String> {
    let indent: String = table.rows[0].text.chars().take(table.rows[0].indent).collect();
    let columns = grid.aligns.len();
    // As wide as what's in the column, and no narrower than the dashes need or than it was.
    let widths: Vec<usize> = (0..columns).map(|c| grid.cells.iter().enumerate().filter(|(r, _)| *r != 1).map(|(_, row)| row[c].chars().count()).max().unwrap_or(0).max(3).max(grid.widths.get(c).copied().flatten().unwrap_or(0))).collect();
    grid.cells
        .iter()
        .enumerate()
        .map(|(number, row)| {
            if let Some(Some(old)) = was.get(number) {
                let original = &table.rows[*old];
                if !table.padded && original.cells.len() == row.len() && original.cells.iter().zip(row).all(|(cell, now)| cell_raw(original, cell) == *now) {
                    return original.text.clone();
                }
            }
            let parts: Vec<String> = row
                .iter()
                .enumerate()
                .map(|(c, text)| match (table.padded, number) {
                    (true, 1) => format!(" {} ", marker(grid.aligns[c], widths[c])),
                    (true, _) => format!(" {text:<width$} ", width = widths[c]),
                    (false, _) => text.clone(),
                })
                .collect();
            format!("{indent}{}{}{}", if table.lead { "|" } else { "" }, parts.join("|"), if table.trail { "|" } else { "" })
        })
        .collect()
}

/// The dashes for a column of a table that isn't padded: as long as what they were, with the colons for the alignment.
fn loose_marker(old: &str, align: Align) -> String {
    let lead: String = old.chars().take_while(|c| c.is_whitespace()).collect();
    let trail: String = old.chars().rev().take_while(|c| c.is_whitespace()).collect::<Vec<_>>().into_iter().rev().collect();
    let inner = old.trim();
    format!("{lead}{}{trail}", marker(align, inner.chars().count()))
}

/// The lines a table becomes after an edit, and the row and cell (of the new table) the caret should go to. None if
/// the edit can't be made (the header can't be taken out, nor the last column).
pub fn edit(table: &Table, op: Op) -> Option<(Vec<String>, (usize, usize))> {
    let mut grid = Grid::of(table);
    let padded = table.padded;
    let columns = grid.aligns.len();
    // Which old row each new row is, for keeping the lines that haven't changed.
    let mut was: Vec<Option<usize>> = (0..grid.cells.len()).map(Some).collect();
    let blank_row = || vec![Grid::blank_cell(padded); columns];
    let focus = match op {
        Op::RowAbove(row) => {
            if row < 2 || row >= grid.cells.len() {
                return None;
            }
            grid.cells.insert(row, blank_row());
            was.insert(row, None);
            (row, 0)
        }
        Op::RowBelow(row) => {
            if row >= grid.cells.len() || row == 1 {
                return None;
            }
            let at = if row == 0 { 2 } else { row + 1 };
            grid.cells.insert(at, blank_row());
            was.insert(at, None);
            (at, 0)
        }
        Op::DeleteRow(row) => {
            if row < 2 || row >= grid.cells.len() {
                return None;
            }
            grid.cells.remove(row);
            was.remove(row);
            (row.min(grid.cells.len() - 1), 0)
        }
        Op::ColumnLeft(column) | Op::ColumnRight(column) => {
            if column >= columns {
                return None;
            }
            let at = if matches!(op, Op::ColumnLeft(_)) { column } else { column + 1 };
            for (number, row) in grid.cells.iter_mut().enumerate() {
                row.insert(at, if number == 1 && !padded { " --- ".to_string() } else { Grid::blank_cell(padded) });
            }
            grid.aligns.insert(at, Align::None);
            grid.widths.insert(at, None);
            was.iter_mut().for_each(|w| *w = None);
            (0, at)
        }
        Op::DeleteColumn(column) => {
            if column >= columns || columns < 2 {
                return None;
            }
            for row in &mut grid.cells {
                row.remove(column);
            }
            grid.aligns.remove(column);
            grid.widths.remove(column);
            was.iter_mut().for_each(|w| *w = None);
            (0, column.min(columns - 2))
        }
        Op::MoveColumn(column, right) => {
            let other = if right { column + 1 } else { column.checked_sub(1)? };
            if column >= columns || other >= columns {
                return None;
            }
            for row in &mut grid.cells {
                row.swap(column, other);
            }
            grid.aligns.swap(column, other);
            grid.widths.swap(column, other);
            was.iter_mut().for_each(|w| *w = None);
            (0, other)
        }
        Op::Align(column, align) => {
            if column >= columns {
                return None;
            }
            grid.aligns[column] = align;
            if !padded {
                grid.cells[1][column] = loose_marker(&grid.cells[1][column], align);
            }
            (0, column)
        }
    };
    Some((write(table, &grid, &was), focus))
}

/// Makes an edit of the table in the text, as one step to undo, and puts the caret in the cell the edit points to
/// (`keep` is the row and cell it was in, for edits that leave it where it was).
pub fn apply(buffer: &mut TextBuffer, table: &Table, op: Op, keep: Option<(usize, usize)>) -> bool {
    let Some((lines, focus)) = edit(table, op) else { return false };
    let (top, bottom) = (table.first_line, table.last_line());
    buffer.replace_lines(top, bottom, lines.clone());
    let fresh: Vec<String> = (top..top + lines.len()).map(|line| buffer.line(line).to_string()).collect();
    if let Some(new) = read(top, &fresh) {
        let (row, cell) = match op {
            Op::Align(..) | Op::DeleteColumn(_) => keep.map_or(focus, |(row, cell)| (row, cell.min(new.columns.saturating_sub(1)))),
            Op::ColumnLeft(_) | Op::ColumnRight(_) | Op::MoveColumn(..) => (keep.map_or(0, |k| k.0), focus.1),
            _ => focus,
        };
        let (line, col) = new.cell_end(row.min(new.rows.len() - 1), cell);
        buffer.move_caret_to_char(line, col);
    }
    true
}

/// Moves the caret to a cell, which is what Tab, Shift+Tab and Enter do; Tab and Enter in the last cell add a row.
pub fn go(buffer: &mut TextBuffer, table: &Table, from: (usize, usize), step: Step) {
    let last_visible = table.visible_rows() - 1;
    let columns = table.columns;
    let visible = table.visible_of_row(from.0);
    let target = match step {
        Step::Next | Step::Forward => {
            if from.1 + 1 < columns {
                Some((visible, from.1 + 1))
            } else if visible < last_visible {
                Some((visible + 1, 0))
            } else {
                None
            }
        }
        Step::Previous | Step::Backward => {
            if from.1 > 0 {
                Some((visible, from.1 - 1))
            } else if visible > 0 {
                Some((visible - 1, columns - 1))
            } else if step == Step::Backward {
                None
            } else {
                Some((0, 0))
            }
        }
        Step::Down => (visible < last_visible).then_some((visible + 1, from.1)),
    };
    match target {
        Some((v, cell)) => {
            let row = table.row_of_visible(v);
            let (line, col) = if step == Step::Forward { table.cell_start(row, cell) } else { table.cell_end(row, cell) };
            buffer.move_caret_to_char(line, col);
        }
        None if matches!(step, Step::Forward | Step::Backward) => {}
        None => {
            let column = if step == Step::Down { from.1 } else { 0 };
            if apply(buffer, table, Op::RowBelow(table.rows.len() - 1), None) {
                // The new row's first cell, or the same column for Enter.
                let line = table.last_line() + 1;
                let fresh = read(table.first_line, &(table.first_line..=line).map(|l| buffer.line(l).to_string()).collect::<Vec<_>>());
                if let Some(new) = fresh {
                    let (l, c) = new.cell_end(new.rows.len() - 1, column);
                    buffer.move_caret_to_char(l, c);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
    Down,
    /// Like Next and Previous, for the arrow keys: they go to the start of the next cell or the end of the one before,
    /// and stay put at the ends of the table rather than adding a row.
    Forward,
    Backward,
}

/// Text for a cell: a pipe is written as `\|` and a line break is a space, so that what's put in a cell stays in it.
pub fn for_cell(text: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in text.chars() {
        match c {
            '\r' => {}
            '\n' => out.push(' '),
            '|' if !escaped => out.push_str("\\|"),
            other => out.push(other),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Table {
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        read(4, &lines).expect("a table")
    }

    fn after(text: &str, op: Op) -> String {
        edit(&table(text), op).expect("an edit").0.join("\n")
    }

    const PADDED: &str = "| Name  | Age | City     |\n| ----- | --- | -------- |\n| Alice | 30  | London   |\n| Bob   | 4   | Paris    |";
    const LOOSE: &str = "| Name | Age |\n|---|:-:|\n| Alice | 30 |\n|Bob|4|";

    #[test]
    fn cells_know_their_places_in_the_line() {
        let t = table("| a | bb |\n|---|---|\n| c |  |");
        assert_eq!(t.columns, 2);
        assert_eq!(t.rows[0].cells[0].content, (2, 3));
        assert_eq!(t.rows[0].cells[1].content, (6, 8));
        assert_eq!(t.rows[0].cells[1].text, "bb");
        // An empty cell's place is after the space that begins it.
        assert_eq!(t.rows[2].cells[1].content, (6, 6));
        assert_eq!(t.locate(4, 3), Some((0, 0)));
        assert_eq!(t.locate(6, 8), Some((2, 1)));
        assert_eq!(t.locate(5, 1), Some((0, 0)), "the line of dashes counts as the header");
        assert_eq!(t.locate(9, 0), None);
        assert_eq!(t.cell_end(2, 0), (6, 3));
    }

    #[test]
    fn pipes_after_a_backslash_belong_to_the_cell() {
        let t = table("| a \\| b | c |\n|---|---|\n| x | y \\\\| z |");
        assert_eq!(t.rows[0].cells.len(), 2);
        assert_eq!(t.rows[0].cells[0].text, "a \\| b");
        assert_eq!(t.rows[2].cells.len(), 3, "an escaped backslash doesn't escape the pipe");
        assert_eq!(for_cell("a|b\\|c\nd"), "a\\|b\\|c d");
    }

    #[test]
    fn a_padded_table_and_a_loose_one_are_told_apart() {
        assert!(table(PADDED).padded);
        assert!(!table(LOOSE).padded);
        assert!(!table("| a | b |\n| - | - |\n| c | d |").padded);
        assert!(!table("| a | bbb |\n|---|---|\n| cc | d |").padded, "pipes that don't line up are not padding");
    }

    #[test]
    fn a_row_goes_in_with_the_table_padded_again() {
        let text = after(PADDED, Op::RowBelow(2));
        assert_eq!(text, "| Name  | Age | City     |\n| ----- | --- | -------- |\n| Alice | 30  | London   |\n|       |     |          |\n| Bob   | 4   | Paris    |");
        let text = after(PADDED, Op::RowAbove(3));
        assert_eq!(text.lines().count(), 5);
        assert!(text.lines().nth(3).unwrap().chars().all(|c| c == '|' || c == ' '), "{text}");
        // Below the header it goes under the line of dashes.
        let text = after(PADDED, Op::RowBelow(0));
        assert_eq!(text.lines().nth(2).unwrap(), "|       |     |          |");
        // The header can't have a row put above it, nor be taken out.
        assert!(edit(&table(PADDED), Op::RowAbove(0)).is_none());
        assert!(edit(&table(PADDED), Op::DeleteRow(0)).is_none());
    }

    #[test]
    fn a_loose_table_keeps_the_lines_that_didnt_change() {
        let text = after(LOOSE, Op::RowBelow(2));
        assert_eq!(text, "| Name | Age |\n|---|:-:|\n| Alice | 30 |\n|  |  |\n|Bob|4|");
        let text = after(LOOSE, Op::DeleteRow(3));
        assert_eq!(text, "| Name | Age |\n|---|:-:|\n| Alice | 30 |");
    }

    #[test]
    fn a_row_taken_out_leaves_the_rest() {
        let text = after(PADDED, Op::DeleteRow(2));
        assert_eq!(text, "| Name  | Age | City     |\n| ----- | --- | -------- |\n| Bob   | 4   | Paris    |");
    }

    #[test]
    fn columns_go_in_come_out_and_move() {
        let text = after(PADDED, Op::ColumnRight(0));
        assert_eq!(text.lines().next().unwrap(), "| Name  |     | Age | City     |");
        assert_eq!(text.lines().nth(1).unwrap(), "| ----- | --- | --- | -------- |");
        let text = after(PADDED, Op::ColumnLeft(0));
        assert_eq!(text.lines().next().unwrap(), "|     | Name  | Age | City     |");
        let text = after(PADDED, Op::DeleteColumn(1));
        assert_eq!(text, "| Name  | City     |\n| ----- | -------- |\n| Alice | London   |\n| Bob   | Paris    |");
        let text = after(PADDED, Op::MoveColumn(0, true));
        assert_eq!(text.lines().next().unwrap(), "| Age | Name  | City     |");
        assert_eq!(text.lines().nth(2).unwrap(), "| 30  | Alice | London   |");
        assert!(edit(&table(PADDED), Op::MoveColumn(0, false)).is_none());
        assert!(edit(&table(PADDED), Op::MoveColumn(2, true)).is_none());
        assert!(edit(&table("| a |\n|---|\n| b |"), Op::DeleteColumn(0)).is_none(), "the last column stays");
    }

    #[test]
    fn a_loose_table_gets_loose_columns() {
        let text = after(LOOSE, Op::ColumnRight(1));
        assert_eq!(text, "| Name | Age |  |\n|---|:-:| --- |\n| Alice | 30 |  |\n|Bob|4|  |");
        let text = after(LOOSE, Op::DeleteColumn(0));
        assert_eq!(text, "| Age |\n|:-:|\n| 30 |\n|4|");
    }

    #[test]
    fn alignment_is_in_the_line_of_dashes() {
        let text = after(PADDED, Op::Align(1, Align::Right));
        assert_eq!(text.lines().nth(1).unwrap(), "| ----- | --: | -------- |");
        let text = after(PADDED, Op::Align(2, Align::Centre));
        assert_eq!(text.lines().nth(1).unwrap(), "| ----- | --- | :------: |");
        let text = after(PADDED, Op::Align(0, Align::Left));
        assert_eq!(text.lines().nth(1).unwrap(), "| :---- | --- | -------- |");
        // Taking it off again.
        let t = table(&after(LOOSE, Op::Align(1, Align::None)));
        assert_eq!(t.aligns, vec![Align::None, Align::None]);
        assert_eq!(after(LOOSE, Op::Align(0, Align::Right)).lines().nth(1).unwrap(), "|--:|:-:|");
        // Only the dashes change.
        assert_eq!(after(PADDED, Op::Align(0, Align::None)), PADDED);
    }

    #[test]
    fn escaped_pipes_and_other_text_survive_an_edit() {
        let src = "| a \\| b | `c` |\n|---|---|\n| **x** | y |";
        let text = after(src, Op::RowBelow(2));
        assert!(text.contains("| a \\| b | `c` |"));
        assert!(text.contains("| **x** | y |"));
        let text = after(src, Op::ColumnLeft(0));
        assert!(text.starts_with("|  | a \\| b | `c` |"), "{text}");
    }

    #[test]
    fn a_table_without_outer_pipes_stays_that_way() {
        let src = "a | b\n--|--\nc | d";
        let t = table(src);
        assert!(!t.lead && !t.trail);
        assert_eq!(t.columns, 2);
        let text = after(src, Op::RowBelow(2));
        assert_eq!(text.lines().nth(3).unwrap(), "  |  ");
        assert_eq!(text.lines().next().unwrap(), "a | b");
    }

    #[test]
    fn what_isnt_a_table_to_edit_is_refused() {
        assert!(read(0, &["> | a |".to_string(), "> |---|".to_string()]).is_none());
        assert!(read(0, &["| a |".to_string(), "| b |".to_string()]).is_none(), "no line of dashes");
        assert!(read(0, &["no pipes".to_string(), "--".to_string()]).is_none());
    }

    #[test]
    fn edits_in_the_buffer_are_one_step_and_the_caret_goes_to_the_cell() {
        let mut buffer = TextBuffer::default();
        buffer.set_content(format!("intro\n\n{PADDED}\n\nafter").split('\n').map(str::to_string).collect());
        let lines: Vec<String> = (2..6).map(|l| buffer.line(l).to_string()).collect();
        let t = read(2, &lines).unwrap();
        assert!(apply(&mut buffer, &t, Op::RowBelow(3), None));
        assert_eq!(buffer.line_count(), 9);
        assert_eq!(buffer.line(6).to_string(), "|       |     |          |");
        assert_eq!(buffer.line(0).to_string(), "intro");
        assert_eq!(buffer.line(7).to_string(), "");
        assert_eq!(buffer.line(8).to_string(), "after");
        assert_eq!(buffer.caret_char_position(), (6, 2), "in the new row's first cell");
        buffer.undo();
        assert_eq!(buffer.line_count(), 8);
        assert_eq!(buffer.line(5).to_string(), "| Bob   | 4   | Paris    |");
    }

    #[test]
    fn tab_steps_through_cells_and_adds_a_row_at_the_end() {
        let mut buffer = TextBuffer::default();
        buffer.set_content("| a | b |\n|---|---|\n| c | d |".split('\n').map(str::to_string).collect());
        let model = |b: &TextBuffer| read(0, &(0..b.line_count()).map(|l| b.line(l).to_string()).collect::<Vec<_>>()).unwrap();
        let t = model(&buffer);
        go(&mut buffer, &t, (0, 0), Step::Next);
        assert_eq!(buffer.caret_char_position(), (0, 7), "the end of the next cell");
        let t = model(&buffer);
        go(&mut buffer, &t, (0, 1), Step::Next);
        assert_eq!(buffer.caret_char_position(), (2, 3), "the next row's first cell, past the line of dashes");
        let t = model(&buffer);
        go(&mut buffer, &t, (2, 0), Step::Previous);
        assert_eq!(buffer.caret_char_position(), (0, 7));
        let t = model(&buffer);
        go(&mut buffer, &t, (2, 0), Step::Down);
        assert_eq!(buffer.line_count(), 4, "Enter in the last row adds one");
        assert_eq!(buffer.caret_char_position().0, 3);
        let t = model(&buffer);
        go(&mut buffer, &t, (3, 1), Step::Next);
        assert_eq!(buffer.line_count(), 5, "and so does Tab in the last cell");
        assert_eq!(buffer.caret_char_position().0, 4);
    }
}
