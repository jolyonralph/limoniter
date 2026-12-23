//! Word wrap: how a line's cells fall onto rows of the screen.
//! This is only a way of drawing. It never touches the text, so no line ending is ever added,
//! and it only looks at the lines on screen, so it costs the same however large the file is.

use crate::inlay::Shift;
use crate::text_buffer::next_visual;

/// One row of the screen under word wrap: cells start..end of a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slot {
    pub line: usize,
    pub sub: usize,
    pub start: usize,
    pub end: usize,
    /// The line's last row, where a line ending and anything past the text belong.
    pub last: bool,
}

/// Where a blank row made room for AI completion's grey text starts: far beyond any real column.
const FILLER_START: usize = usize::MAX / 4;

impl Slot {
    /// A blank row under a line, making room for a later line of AI completion's grey text. It has a `sub` of its
    /// own so the line's number, fold mark and the like are left off, as for the second row of a wrapped line.
    pub fn filler(line: usize, number: usize, count: usize) -> Slot {
        Slot { line, sub: number, start: FILLER_START, end: FILLER_START + count, last: true }
    }

    /// Whether this is such a blank row (see `filler`).
    pub fn is_filler(&self) -> bool {
        self.sub > 0 && self.start == FILLER_START
    }

    /// The hints of a line that fall on this row, for working out where things on it are drawn: a hint at the row's
    /// first column starts the row, and one at the line's end belongs to its last row.
    pub fn row_shifts(&self, shifts: &[Shift]) -> Vec<Shift> {
        shifts.iter().filter(|s| s.col >= self.start && (self.last || s.col < self.end)).copied().collect()
    }

    /// Whether a cursor at this column is drawn on this row. A column on a break belongs to the next row.
    pub fn holds(&self, col: usize) -> bool {
        col >= self.start && (col < self.end || self.last)
    }
}

/// What the inlay hints do to a line, given its number and text: none where there are none.
pub type ShiftsAt<'a> = &'a dyn Fn(usize, &str) -> Vec<Shift>;

/// Where a line's rows have got to while they are worked out: the hint cells before the current character and
/// where the row being filled began.
struct Breaker<'a> {
    shifts: &'a [Shift],
    width: usize,
    starts: Vec<usize>,
    row_start: usize,
    /// The hint cells left of the row's first column: those that belong to rows before it.
    row_extra: usize,
    after_space: usize,
    extra: usize,
    taken: usize,
}

impl Breaker<'_> {
    fn before(&self, col: usize) -> usize {
        self.shifts.iter().filter(|s| s.col < col).map(|s| s.cells).sum()
    }

    /// Takes in the hints that come before the character at `column`. A hint is never split: one that doesn't fit
    /// goes to a row of its own, as a word does.
    fn hints_at(&mut self, column: usize) {
        while self.taken < self.shifts.len() && self.shifts[self.taken].col <= column {
            let cells = self.shifts[self.taken].cells;
            let (left, here) = (self.row_start + self.row_extra, column + self.extra);
            if here + cells > left + self.width && here > left {
                self.row_start = column;
                self.row_extra = self.before(column);
                self.starts.push(column);
            }
            self.extra += cells;
            self.taken += 1;
        }
    }
}

/// The column each of a line's rows starts at. Breaks after a space where it can, and wherever
/// it must if a word is wider than the row. A token is never split, and nor is an inlay hint, whose cells
/// count towards the row's width.
pub fn row_starts(line: &str, width: usize, shifts: &[Shift]) -> Vec<usize> {
    let mut b = Breaker { shifts, width: width.max(1), starts: vec![0], row_start: 0, row_extra: 0, after_space: 0, extra: 0, taken: 0 };
    let mut column = 0;
    for c in line.chars() {
        b.hints_at(column);
        let next = next_visual(column, c);
        if next + b.extra > b.row_start + b.row_extra + b.width && column > b.row_start {
            b.row_start = if b.after_space > b.row_start { b.after_space } else { column };
            b.row_extra = b.before(b.row_start);
            b.starts.push(b.row_start);
        }
        if c == ' ' || c == '\t' {
            b.after_space = next;
        }
        column = next;
    }
    b.hints_at(column);
    b.starts
}

/// The screen's rows, from a given row of a given line, until there are enough or the lines run out.
pub fn slots(line_at: &dyn Fn(usize) -> String, shifts_at: ShiftsAt, total: usize, top: usize, top_sub: usize, rows: usize, width: usize) -> Vec<Slot> {
    let mut out = Vec::with_capacity(rows + 1);
    let mut line = top;
    let mut skip = top_sub;
    while line < total && out.len() < rows {
        let text = line_at(line);
        let starts = row_starts(&text, width, &shifts_at(line, &text));
        let visual = text.chars().fold(0, next_visual);
        let first = skip.min(starts.len() - 1);
        for sub in first..starts.len() {
            if out.len() >= rows {
                break;
            }
            let last = sub + 1 == starts.len();
            out.push(Slot { line, sub, start: starts[sub], end: if last { visual } else { starts[sub + 1] }, last });
        }
        skip = 0;
        line += 1;
    }
    out
}

fn starts_of(line_at: &dyn Fn(usize) -> String, shifts_at: ShiftsAt, line: usize, width: usize) -> Vec<usize> {
    let text = line_at(line);
    row_starts(&text, width, &shifts_at(line, &text))
}

/// Moves a row position by a number of rows, stopping at either end of the document.
pub fn step(line_at: &dyn Fn(usize) -> String, shifts_at: ShiftsAt, total: usize, width: usize, mut line: usize, mut sub: usize, delta: isize) -> (usize, usize) {
    let last_line = total.saturating_sub(1);
    line = line.min(last_line);
    sub = sub.min(starts_of(line_at, shifts_at, line, width).len() - 1);
    if delta >= 0 {
        for _ in 0..delta {
            let count = starts_of(line_at, shifts_at, line, width).len();
            if sub + 1 < count {
                sub += 1;
            } else if line < last_line {
                line += 1;
                sub = 0;
            } else {
                break;
            }
        }
    } else {
        for _ in 0..delta.unsigned_abs() {
            if sub > 0 {
                sub -= 1;
            } else if line > 0 {
                line -= 1;
                sub = starts_of(line_at, shifts_at, line, width).len() - 1;
            } else {
                break;
            }
        }
    }
    (line, sub)
}

/// Which row of a line a column is on.
pub fn sub_of(line: &str, width: usize, shifts: &[Shift], col: usize) -> usize {
    row_starts(line, width, shifts).partition_point(|start| *start <= col).saturating_sub(1)
}

/// The start of the last character on a row that isn't the line's last: where End puts the cursor,
/// so that it stays on the row instead of appearing at the start of the next.
pub fn row_end_col(line: &str, end: usize) -> usize {
    let mut column = 0;
    let mut before = 0;
    for c in line.chars() {
        let next = next_visual(column, c);
        if next >= end {
            return column;
        }
        before = next;
        column = next;
    }
    before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_starts_t(line: &str, width: usize) -> Vec<usize> {
        row_starts(line, width, &[])
    }

    fn no_hints(_: usize, _: &str) -> Vec<Shift> {
        Vec::new()
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn lines_break_after_spaces_and_only_split_words_too_wide_for_a_row() {
        assert_eq!(row_starts_t("short", 10), [0]);
        assert_eq!(row_starts_t("", 10), [0]);
        assert_eq!(row_starts_t("one two three four", 8), [0, 8, 14]);
        assert_eq!(row_starts_t("abcdefghijklmnopqrst", 8), [0, 8, 16]);
        assert_eq!(row_starts_t("ab cdefghijklmn", 8), [0, 3, 11]);
        assert_eq!(row_starts_t("exactly8", 8), [0], "a line that just fits stays on one row");
    }

    #[test]
    fn every_cell_is_on_exactly_one_row_and_nothing_is_lost() {
        let text = "some words\twith a tab and averyveryveryverylongwordindeed plus more";
        for width in 1..40 {
            let starts = row_starts(text, width, &[]);
            assert_eq!(starts[0], 0);
            assert!(starts.windows(2).all(|pair| pair[0] < pair[1]), "width {width}: {starts:?}");
        }
    }

    #[test]
    fn a_wide_token_goes_whole_onto_a_row() {
        crate::text_buffer::set_source_view(true);
        crate::text_buffer::set_cell_profile(crate::charset::known("amiga-text"));
        let line = format!("abc{}d", crate::charset::raw_char(0x9B));
        assert_eq!(row_starts(&line, 5, &[]), [0, 3, 8], "[CSI] takes 5 cells and stays together");
        crate::text_buffer::set_cell_profile(crate::charset::utf8());
    }

    #[test]
    fn the_screen_is_filled_from_a_row_partway_through_a_line() {
        let text = lines(&["one two three four", "x", "y"]);
        let at = |i: usize| text[i].clone();
        let all = slots(&at, &no_hints, 3, 0, 0, 10, 8);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0], Slot { line: 0, sub: 0, start: 0, end: 8, last: false });
        assert_eq!(all[2], Slot { line: 0, sub: 2, start: 14, end: 18, last: true });
        assert_eq!(all[3].line, 1);
        let later = slots(&at, &no_hints, 3, 0, 1, 2, 8);
        assert_eq!((later[0].sub, later[1].sub), (1, 2));
        assert_eq!(later.len(), 2);
        let past = slots(&at, &no_hints, 3, 1, 99, 5, 8);
        assert_eq!(past[0].line, 1, "a row number that's gone out of date is corrected");
    }

    #[test]
    fn stepping_goes_through_rows_and_stops_at_the_ends() {
        let text = lines(&["one two three four", "x"]);
        let at = |i: usize| text[i].clone();
        assert_eq!(step(&at, &no_hints, 2, 8, 0, 0, 2), (0, 2));
        assert_eq!(step(&at, &no_hints, 2, 8, 0, 2, 1), (1, 0));
        assert_eq!(step(&at, &no_hints, 2, 8, 1, 0, 50), (1, 0));
        assert_eq!(step(&at, &no_hints, 2, 8, 1, 0, -1), (0, 2));
        assert_eq!(step(&at, &no_hints, 2, 8, 0, 1, -50), (0, 0));
    }

    #[test]
    fn a_column_on_a_break_belongs_to_the_next_row() {
        assert_eq!(sub_of("one two three four", 8, &[], 7), 0);
        assert_eq!(sub_of("one two three four", 8, &[], 8), 1);
        assert_eq!(sub_of("one two three four", 8, &[], 18), 2);
        let slot = Slot { line: 0, sub: 0, start: 0, end: 8, last: false };
        assert!(slot.holds(7) && !slot.holds(8));
        let last = Slot { line: 0, sub: 2, start: 14, end: 18, last: true };
        assert!(last.holds(18) && last.holds(40));
    }

    #[test]
    fn end_stays_on_the_row() {
        assert_eq!(row_end_col("one two three four", 8), 7);
        assert_eq!(row_end_col("abcdefgh", 8), 7);
    }

    fn hint(col: usize, cells: usize) -> Shift {
        Shift { col, cells, caret_before: true, index: 0 }
    }

    #[test]
    fn a_hints_cells_count_towards_the_rows_width() {
        // "one two three four" is 18 wide; a 4-cell hint before "three" pushes it on to the next row sooner.
        assert_eq!(row_starts("one two three", 10, &[]), [0, 8]);
        assert_eq!(row_starts("one two three", 10, &[hint(4, 4)]), [0, 4, 8], "the hint's room makes the second word wrap");
        // A hint that doesn't fit goes whole onto the next row; it's never split.
        assert_eq!(row_starts("abcdefghi", 10, &[hint(8, 5)]), [0, 8]);
        // A hint at the end of a line counts too.
        assert_eq!(row_starts("abcdefghi", 10, &[hint(9, 5)]), [0, 9]);
        // Hints early on the first row don't hold back a later row's text.
        let starts = row_starts("aaaa bbbb cccc dddd eeee", 12, &[hint(0, 3)]);
        assert!(starts.windows(2).all(|p| p[0] < p[1]) && starts[0] == 0, "{starts:?}");
    }

    #[test]
    fn a_row_keeps_the_hints_on_its_own_columns() {
        let shifts = [hint(2, 3), hint(6, 2), hint(12, 1)];
        let first = Slot { line: 0, sub: 0, start: 0, end: 6, last: false };
        let second = Slot { line: 0, sub: 1, start: 6, end: 12, last: false };
        let third = Slot { line: 0, sub: 2, start: 12, end: 15, last: true };
        assert_eq!(first.row_shifts(&shifts).len(), 1);
        assert_eq!(second.row_shifts(&shifts)[0].col, 6, "a hint at the first column starts the row");
        assert_eq!(third.row_shifts(&[hint(15, 2)]).len(), 1, "one at the line's end is on the last row");
        assert_eq!(first.row_shifts(&[hint(15, 2)]).len(), 0);
    }
}
