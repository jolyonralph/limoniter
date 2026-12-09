//! A screenplay laid out as industry-standard pages: Courier 12 (ten characters to the inch, six lines to the inch),
//! the margins and indents Final Draft uses, page numbers at the top right, a title page, and pages broken the way
//! screenwriting programs break them (dialogue split between sentences with (MORE) at the foot and NAME (CONT'D) at
//! the head of the next page, no scene heading or character name left alone at a page's foot, and so on).
//!
//! Everything here is counted in character cells and lines, so a page is exactly what a typewriter would have made.
//! The cell is 7.2 points wide (a tenth of an inch) and the line 12 points tall (a sixth of an inch). A column is
//! counted from the paper's left edge, a row from its top edge.

use crate::screenplay::{Kind, Script};

/// How wide one character is, in points.
pub const CELL_W: f32 = 7.2;
/// How tall one line is, in points.
pub const ROW_H: f32 = 12.0;
/// The rows above the text: a one inch top margin.
pub const TOP_ROWS: usize = 6;
/// Where the page number's line sits: half an inch down.
pub const NUMBER_ROW: usize = 3;
/// Where the right margin is, in columns (7.5 inches).
pub const RIGHT_EDGE: usize = 75;
/// Where a revision's `*` goes: 7.75 inches from the left, in the margin.
pub const STAR_COL: usize = 77;

/// The paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    Letter,
    A4,
}

impl Paper {
    /// Its width and height in points.
    pub fn size(self) -> (f32, f32) {
        match self {
            Paper::Letter => (612.0, 792.0),
            Paper::A4 => (595.28, 841.89),
        }
    }

    /// How many lines the whole page is tall.
    pub fn rows(self) -> usize {
        (self.size().1 / ROW_H) as usize
    }

    /// How many lines of script fit on a page: all but an inch at the top and an inch at the bottom.
    pub fn body_rows(self) -> usize {
        ((self.size().1 - 144.0) / ROW_H) as usize
    }
}

/// What a person can choose about the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub paper: Paper,
    /// Put (CONT'D) after a name when the same character speaks again after some action.
    pub contd: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { paper: Paper::Letter, contd: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// One character with its emphasis.
pub type Cell = (char, Style);

/// A stretch of text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

/// A line of text put at a place on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// From the page's top, in lines.
    pub row: usize,
    /// From the page's left edge, in characters.
    pub col: usize,
    pub runs: Vec<Run>,
    /// The script element it came from, so a cursor can be matched with its page.
    pub element: Option<usize>,
}

impl Placed {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The number printed at the top right: none on the title page and the first page.
    pub number: Option<usize>,
    /// The page's number as a locked script gives it (`12`, `12A`), when it has one.
    pub label: Option<String>,
    /// The latest revision that changed something on the page, if any did: its colour and date head the page.
    pub revision: Option<crate::screenplay_revise::Revision>,
    pub title_page: bool,
    pub lines: Vec<Placed>,
}

impl Page {
    /// The page as rows of plain characters, as a typewriter would have typed it (emphasis can't show).
    pub fn rows_text(&self, rows: usize, width: usize) -> Vec<String> {
        let mut grid: Vec<Vec<char>> = vec![vec![' '; width]; rows];
        for line in &self.lines {
            let Some(row) = grid.get_mut(line.row) else { continue };
            for (i, c) in line.text().chars().enumerate() {
                if let Some(slot) = row.get_mut(line.col + i) {
                    *slot = c;
                }
            }
        }
        grid.into_iter().map(|row| row.into_iter().collect::<String>().trim_end().to_string()).collect()
    }
}

/// A place on the pages: the page (an index into `Pages::pages`), the row and the column of a character cell.
pub type Spot = (usize, usize, usize);

impl Page {
    /// The page as rows of plain characters like `rows_text`, without what the program added round the script (the
    /// page's number, a revision's heading, the stars in the margin), which isn't the script's text.
    pub fn script_rows(&self, rows: usize, width: usize) -> Vec<String> {
        let mut grid: Vec<Vec<char>> = vec![vec![' '; width]; rows];
        for line in self.lines.iter().filter(|l| l.element.is_some() || self.title_page) {
            let Some(row) = grid.get_mut(line.row) else { continue };
            for (i, c) in line.text().chars().enumerate() {
                if let Some(slot) = row.get_mut(line.col + i) {
                    *slot = c;
                }
            }
        }
        grid.into_iter().map(|row| row.into_iter().collect::<String>().trim_end().to_string()).collect()
    }
}

/// One scene as a schedule counts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneSpan {
    /// Its heading's index in `Script::elements`, and the line of the source it's on.
    pub element: usize,
    pub line: usize,
    pub number: Option<String>,
    pub heading: String,
    /// The script page it starts on, counting from 1.
    pub page: usize,
    /// Its length in eighths of a page.
    pub eighths: usize,
}

impl SceneSpan {
    /// The length as schedules write it: `5/8`, `2`, `1 3/8`.
    pub fn length_text(&self) -> String {
        eighths_text(self.eighths)
    }
}

/// Eighths of a page as schedules write them.
pub fn eighths_text(eighths: usize) -> String {
    let (whole, part) = (eighths / 8, eighths % 8);
    match (whole, part) {
        (0, p) => format!("{p}/8"),
        (w, 0) => w.to_string(),
        (w, p) => format!("{w} {p}/8"),
    }
}

/// A script's pages.
#[derive(Clone, Debug, Default)]
pub struct Pages {
    pub paper: Paper,
    /// All the pages, the title page first if there is one.
    pub pages: Vec<Page>,
    pub scenes: Vec<SceneSpan>,
    pub has_title_page: bool,
    /// (source line, page index into `pages`) for each element, in order.
    placed: Vec<(usize, usize)>,
}

impl Pages {
    /// How many pages of script there are, not counting the title page.
    pub fn script_pages(&self) -> usize {
        self.pages.len() - usize::from(self.has_title_page)
    }

    /// The running time in minutes, at a page a minute.
    pub fn minutes(&self) -> usize {
        self.script_pages()
    }

    /// Only the pages that `keep` says yes to, with the scenes that are on them (for printing a range). The title page
    /// is kept if `keep` says yes to it.
    pub fn select(&self, keep: impl Fn(&Page) -> bool) -> Pages {
        let offset = usize::from(self.has_title_page);
        let mut at: Vec<Option<usize>> = vec![None; self.pages.len()];
        let mut pages = Vec::new();
        for (i, page) in self.pages.iter().enumerate() {
            if keep(page) {
                at[i] = Some(pages.len());
                pages.push(page.clone());
            }
        }
        let has_title_page = self.has_title_page && at.first().copied().flatten().is_some();
        let scenes = self
            .scenes
            .iter()
            .filter_map(|scene| {
                let now = at.get(scene.page.checked_sub(1)? + offset).copied().flatten()?;
                Some(SceneSpan { page: now + 1 - usize::from(has_title_page), ..scene.clone() })
            })
            .collect();
        Pages { paper: self.paper, pages, scenes, has_title_page, placed: Vec::new() }
    }

    /// Whether a page is one a range asks for. The title page goes with the first page of the script.
    pub fn in_range(page: &Page, spans: &crate::page_range::Spans) -> bool {
        let key = match &page.label {
            Some(label) => crate::page_range::key_of_label(label),
            None => (page.number.map_or(1, |n| n as u64), 0),
        };
        spans.includes(key)
    }

    /// The text between two places on the pages (in either order, both ends included), as plain text: each row
    /// as it is on the page, pages apart by a blank line. Blank rows at the start and the end are left off.
    pub fn text_between(&self, a: Spot, b: Spot) -> String {
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        let rows = self.paper.rows();
        let mut out: Vec<String> = Vec::new();
        for (page, sheet) in self.pages.iter().enumerate().take(to.0 + 1).skip(from.0) {
            let grid = sheet.script_rows(rows, 90);
            let first = if page == from.0 { from.1 } else { 0 };
            let last = if page == to.0 { to.1 } else { grid.len().saturating_sub(1) };
            if page > from.0 {
                out.push(String::new());
            }
            for (row, text) in grid.iter().enumerate().take(last + 1).skip(first) {
                let chars: Vec<char> = text.chars().collect();
                let start = if page == from.0 && row == from.1 { from.2.min(chars.len()) } else { 0 };
                let end = if page == to.0 && row == to.1 { (to.2 + 1).min(chars.len()) } else { chars.len() };
                let piece: String = chars[start.min(end)..end].iter().collect();
                out.push(piece.trim_end().to_string());
            }
        }
        out.join("\n").trim_matches('\n').to_string()
    }

    /// The word at a place, as the start and end columns of the run of letters, digits and marks round it.
    pub fn word_at(&self, (page, row, col): Spot) -> Option<(usize, usize)> {
        let text: Vec<char> = self.pages.get(page)?.script_rows(self.paper.rows(), 90).get(row)?.chars().collect();
        let word = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
        if !text.get(col).is_some_and(|c| word(*c)) {
            return None;
        }
        let start = (0..col).rev().take_while(|i| word(text[*i])).last().unwrap_or(col);
        let end = (col..text.len()).take_while(|i| word(text[*i])).last().unwrap_or(col);
        Some((start, end))
    }

    /// The index in `pages` of the page that holds the element at or before a line of the source.
    pub fn page_at_line(&self, line: usize) -> Option<usize> {
        let before = self.placed.partition_point(|(l, _)| *l <= line);
        before.checked_sub(1).map(|i| self.placed[i].1)
    }
}

/// The scenes with their pages and lengths: what the scene navigator shows.
pub fn scene_spans(script: &Script, options: &Options) -> Vec<SceneSpan> {
    layout(script, options).scenes
}

// ---- Text and emphasis ----

/// A script's text as cells: notes and boneyards taken out, emphasis read (`***bold italic***`, `**bold**`,
/// `*italic*`, `_underline_`, and a backslash to write a mark itself).
pub fn cells(text: &str) -> Vec<Cell> {
    cells_all(&strip_hidden(text))
}

/// The same with notes left in, for files that keep them (Final Draft's).
pub fn cells_all(text: &str) -> Vec<Cell> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    emphasis(&chars, Style::default(), &mut out);
    out
}

/// The same as runs of text.
pub fn runs(text: &str) -> Vec<Run> {
    runs_of(&cells(text))
}

pub fn runs_of(cells: &[Cell]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (c, style) in cells {
        match out.last_mut() {
            Some(last) if last.style == *style => last.text.push(*c),
            _ => out.push(Run { text: c.to_string(), style: *style }),
        }
    }
    out
}

fn strip_hidden(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let note = rest.find("[[");
        let yard = rest.find("/*");
        let (at, close) = match (note, yard) {
            (Some(n), Some(y)) if y < n => (y, "*/"),
            (Some(n), _) => (n, "]]"),
            (None, Some(y)) => (y, "*/"),
            (None, None) => break,
        };
        out.push_str(&rest[..at]);
        match rest[at + 2..].find(close) {
            Some(end) => rest = &rest[at + 2 + end + 2..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn starts(chars: &[char], at: usize, mark: &str) -> bool {
    mark.chars().enumerate().all(|(i, m)| chars.get(at + i) == Some(&m))
}

fn emphasis(chars: &[char], style: Style, out: &mut Vec<Cell>) {
    const MARKS: [(&str, bool, bool, bool); 4] = [("***", true, true, false), ("**", true, false, false), ("*", false, true, false), ("_", false, false, true)];
    let n = chars.len();
    let mut i = 0;
    'next: while i < n {
        let c = chars[i];
        if c == '\\' && i + 1 < n && matches!(chars[i + 1], '*' | '_' | '\\') {
            out.push((chars[i + 1], style));
            i += 2;
            continue;
        }
        if matches!(c, '*' | '_') {
            for (mark, bold, italic, underline) in MARKS {
                let len = mark.len();
                if !starts(chars, i, mark) || i + len >= n || chars[i + len].is_whitespace() || (underline && i > 0 && chars[i - 1].is_alphanumeric()) {
                    continue;
                }
                let mut j = i + len + 1;
                while j + len <= n {
                    if starts(chars, j, mark) && !chars[j - 1].is_whitespace() && chars[j - 1] != '\\' {
                        let inner = Style { bold: style.bold || bold, italic: style.italic || italic, underline: style.underline || underline };
                        emphasis(&chars[i + len..j], inner, out);
                        i = j + len;
                        continue 'next;
                    }
                    j += 1;
                }
            }
        }
        out.push((c, style));
        i += 1;
    }
}

/// Text with its emphasis marks put back, as Fountain writes it.
pub fn marked(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let escaped: String = run.text.chars().flat_map(|c| if matches!(c, '*' | '_' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        let trimmed = escaped.trim_matches(' ');
        if trimmed.is_empty() || run.style == Style::default() {
            out.push_str(&escaped);
            continue;
        }
        let lead = &escaped[..escaped.len() - escaped.trim_start_matches(' ').len()];
        let tail = &escaped[escaped.trim_end_matches(' ').len()..];
        let mark = match (run.style.bold, run.style.italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            (false, false) => "",
        };
        let under = if run.style.underline { "_" } else { "" };
        out.push_str(&format!("{lead}{under}{mark}{trimmed}{mark}{under}{tail}"));
    }
    out
}

fn upper(cells: Vec<Cell>) -> Vec<Cell> {
    cells
        .into_iter()
        .map(|(c, s)| {
            let mut up = c.to_uppercase();
            match (up.next(), up.next()) {
                (Some(u), None) => (u, s),
                _ => (c, s),
            }
        })
        .collect()
}

fn plain_len(cells: &[Cell]) -> usize {
    cells.len()
}

/// Breaks cells into lines at most `width` wide, at spaces, with a line break where the text has one.
fn wrap(cells: &[Cell], width: usize) -> Vec<Vec<Cell>> {
    let width = width.max(1);
    let mut out: Vec<Vec<Cell>> = Vec::new();
    for hard in cells.split(|c| c.0 == '\n') {
        if hard.is_empty() {
            out.push(Vec::new());
            continue;
        }
        let mut line: Vec<Cell> = Vec::new();
        let mut started = false;
        for word in hard.split(|c| c.0 == ' ') {
            if started && line.len() + 1 + word.len() > width {
                while line.last().is_some_and(|c| c.0 == ' ') {
                    line.pop();
                }
                out.push(std::mem::take(&mut line));
                line.extend_from_slice(word);
            } else {
                if started {
                    let before = line.last().map(|c| c.1).unwrap_or_default();
                    let after = word.first().map(|c| c.1).unwrap_or(before);
                    line.push((' ', if before == after { before } else { Style::default() }));
                }
                line.extend_from_slice(word);
            }
            started = true;
            while line.len() > width {
                let rest = line.split_off(width);
                out.push(std::mem::replace(&mut line, rest));
            }
        }
        out.push(line);
    }
    out
}

/// Where the sentences of some text end: for each, where the first part stops and where the rest begins. A sentence
/// ends at a full stop, question mark or exclamation mark (with any closing quotes or brackets) before a space, and
/// at a line break.
fn sentence_breaks(cells: &[Cell]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let c = cells[i].0;
        let mut end = None;
        if c == '\n' {
            end = Some(i);
        } else if matches!(c, '.' | '?' | '!') {
            let mut j = i + 1;
            while j < cells.len() && matches!(cells[j].0, '"' | '\'' | ')' | ']' | '\u{201D}' | '\u{2019}' | '.') {
                j += 1;
            }
            if j < cells.len() && cells[j].0 == ' ' {
                end = Some(j);
                i = j;
            }
        }
        if let Some(head_end) = end {
            let mut start = head_end;
            while start < cells.len() && matches!(cells[start].0, ' ' | '\n') {
                start += 1;
            }
            if start < cells.len() && head_end > 0 {
                out.push((head_end, start));
            }
        }
        i += 1;
    }
    out
}

// ---- Rows on a page ----

/// One line of a page's body: the pieces put on it (usually one; two for dual dialogue; a scene number each side).
type Row = Vec<Piece>;

#[derive(Clone, Debug)]
struct Piece {
    col: usize,
    cells: Vec<Cell>,
    element: usize,
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
    Centre,
}

/// A column, a width and how lines sit in it.
#[derive(Clone, Copy)]
struct Geo {
    col: usize,
    width: usize,
    align: Align,
}

// Final Draft's usual indents, in tenths of an inch from the paper's left edge.
const ACTION: Geo = Geo { col: 15, width: 60, align: Align::Left };
const CENTRED: Geo = Geo { col: 15, width: 60, align: Align::Centre };
const TRANSITION: Geo = Geo { col: 55, width: 16, align: Align::Right };

/// Where the three parts of a speech go: the name, the parenthetical and the dialogue.
#[derive(Clone, Copy)]
struct Frame {
    name: Geo,
    paren: Geo,
    dialogue: Geo,
}

const NORMAL: Frame = Frame {
    name: Geo { col: 37, width: 35, align: Align::Left },
    paren: Geo { col: 31, width: 25, align: Align::Left },
    dialogue: Geo { col: 25, width: 35, align: Align::Left },
};
const DUAL_LEFT: Frame = Frame {
    name: Geo { col: 21, width: 22, align: Align::Left },
    paren: Geo { col: 18, width: 22, align: Align::Left },
    dialogue: Geo { col: 15, width: 28, align: Align::Left },
};
const DUAL_RIGHT: Frame = Frame {
    name: Geo { col: 53, width: 22, align: Align::Left },
    paren: Geo { col: 50, width: 22, align: Align::Left },
    dialogue: Geo { col: 47, width: 28, align: Align::Left },
};

fn lay(cells: &[Cell], geo: Geo, element: usize) -> Vec<Row> {
    wrap(cells, geo.width)
        .into_iter()
        .map(|line| {
            let n = plain_len(&line);
            let col = match geo.align {
                Align::Left => geo.col,
                Align::Right => (geo.col + geo.width).saturating_sub(n).max(geo.col),
                Align::Centre => geo.col + geo.width.saturating_sub(n) / 2,
            };
            vec![Piece { col, cells: line, element }]
        })
        .collect()
}

#[derive(Clone)]
struct Part {
    element: usize,
    kind: Kind,
    cells: Vec<Cell>,
}

#[derive(Clone)]
struct Speech {
    element: usize,
    name: Vec<Cell>,
    contd: bool,
    parts: Vec<Part>,
}

fn contd_cells(name: &[Cell]) -> Vec<Cell> {
    let mut out = name.to_vec();
    let text: String = name.iter().map(|c| c.0).collect::<String>().to_uppercase();
    if !text.contains("CONT'D") && !text.contains("CONT\u{2019}D") {
        out.extend(" (CONT'D)".chars().map(|c| (c, Style::default())));
    }
    out
}

impl Speech {
    fn rows(&self, frame: &Frame, more: bool) -> Vec<Row> {
        let name = if self.contd { contd_cells(&self.name) } else { self.name.clone() };
        let mut rows = lay(&name, frame.name, self.element);
        rows.extend(self.body_rows(frame));
        if more {
            rows.extend(lay(&"(MORE)".chars().map(|c| (c, Style::default())).collect::<Vec<_>>(), frame.name, self.element));
        }
        rows
    }

    fn body_rows(&self, frame: &Frame) -> Vec<Row> {
        let mut rows = Vec::new();
        for part in &self.parts {
            let geo = if part.kind == Kind::Parenthetical { frame.paren } else { frame.dialogue };
            rows.extend(lay(&part.cells, geo, part.element));
        }
        rows
    }

    /// The ways this speech can be broken across pages, the smallest first part first: each is the part to leave and
    /// the part to carry over. Breaks go between sentences, never straight after a parenthetical, and leave at least
    /// two lines each side.
    fn splits(&self, frame: &Frame) -> Vec<(Speech, Speech)> {
        let mut out = Vec::new();
        let mut candidates: Vec<(Vec<Part>, Vec<Part>)> = Vec::new();
        for (p, part) in self.parts.iter().enumerate() {
            if part.kind != Kind::Dialogue {
                continue;
            }
            for (head_end, tail_start) in sentence_breaks(&part.cells) {
                let mut head: Vec<Part> = self.parts[..p].to_vec();
                head.push(Part { cells: part.cells[..head_end].to_vec(), ..part.clone() });
                let mut tail = vec![Part { cells: part.cells[tail_start..].to_vec(), ..part.clone() }];
                tail.extend_from_slice(&self.parts[p + 1..]);
                candidates.push((head, tail));
            }
            if p + 1 < self.parts.len() {
                candidates.push((self.parts[..=p].to_vec(), self.parts[p + 1..].to_vec()));
            }
        }
        for (head, tail) in candidates {
            let head = Speech { parts: head, ..self.clone() };
            let tail = Speech { parts: tail, contd: true, ..self.clone() };
            if head.body_rows(frame).len() >= 2 && tail.body_rows(frame).len() >= 2 && tail.parts.iter().any(|p| p.kind == Kind::Dialogue) {
                out.push((head, tail));
            }
        }
        out.sort_by_key(|(head, _)| head.body_rows(frame).len());
        out
    }
}

enum Unit {
    /// Lines that stay together.
    Block { scene: Option<usize>, before: usize, rows: Vec<Row>, keep_next: bool },
    /// Action, which splits between sentences.
    Action { scene: Option<usize>, element: usize, cells: Vec<Cell> },
    Speech { scene: Option<usize>, speech: Speech },
    Dual { scene: Option<usize>, left: Speech, right: Speech },
    Break,
    /// A locked page's number: a new page begins here, with that number.
    Mark(String),
}

fn dual_rows(left: &Speech, right: &Speech) -> Vec<Row> {
    let (l, r) = (left.rows(&DUAL_LEFT, false), right.rows(&DUAL_RIGHT, false));
    (0..l.len().max(r.len()))
        .map(|i| {
            let mut row = l.get(i).cloned().unwrap_or_default();
            row.extend(r.get(i).cloned().unwrap_or_default());
            row
        })
        .collect()
}

// ---- Building the units from the script ----

fn base_name(name: &str) -> String {
    name.split('(').next().unwrap_or(name).trim().to_uppercase()
}

fn build(script: &Script, options: &Options) -> (Vec<Unit>, Vec<SceneSpan>) {
    let mut units = Vec::new();
    let mut scenes: Vec<SceneSpan> = Vec::new();
    let els = &script.elements;
    let mut last_speaker: Option<String> = None;
    let mut action_since = false;
    let mut i = 0;
    let mut speeches: Vec<(Speech, bool, Option<usize>)> = Vec::new();
    let flush = |speeches: &mut Vec<(Speech, bool, Option<usize>)>, units: &mut Vec<Unit>| {
        let mut taken = std::mem::take(speeches).into_iter().peekable();
        while let Some((speech, _, scene)) = taken.next() {
            if taken.peek().is_some_and(|(_, dual, _)| *dual) {
                let (right, _, _) = taken.next().unwrap_or_else(|| unreachable!());
                units.push(Unit::Dual { scene, left: speech, right });
            } else {
                units.push(Unit::Speech { scene, speech });
            }
        }
    };
    while i < els.len() {
        let e = &els[i];
        let scene = scenes.len().checked_sub(1);
        if let Some(label) = crate::screenplay_revise::page_label(e) {
            flush(&mut speeches, &mut units);
            units.push(Unit::Mark(label));
            i += 1;
            continue;
        }
        if !e.kind.printed() {
            i += 1;
            continue;
        }
        if e.kind != Kind::Character && !(matches!(e.kind, Kind::Parenthetical | Kind::Dialogue) && !speeches.is_empty()) {
            flush(&mut speeches, &mut units);
        }
        match e.kind {
            Kind::SceneHeading => {
                last_speaker = None;
                action_since = false;
                let text = cells(&e.text);
                let heading: String = text.iter().map(|c| c.0).collect::<String>().to_uppercase();
                scenes.push(SceneSpan { element: i, line: e.line, number: e.scene_number.clone(), heading, page: 0, eighths: 0 });
                let mut rows = lay(&upper(text), ACTION, i);
                if let (Some(number), Some(first)) = (&e.scene_number, rows.first_mut()) {
                    let digits: Vec<Cell> = number.chars().map(|c| (c, Style::default())).collect();
                    first.push(Piece { col: 10, cells: digits.clone(), element: i });
                    first.push(Piece { col: RIGHT_EDGE + 1, cells: digits, element: i });
                }
                units.push(Unit::Block { scene: Some(scenes.len() - 1), before: 2, rows, keep_next: true });
            }
            Kind::Action | Kind::Lyrics => {
                if last_speaker.is_some() {
                    action_since = true;
                }
                let mut text = cells(&e.text);
                if e.kind == Kind::Lyrics {
                    for c in &mut text {
                        c.1.italic = true;
                    }
                }
                units.push(Unit::Action { scene, element: i, cells: text });
            }
            Kind::Centered => {
                if last_speaker.is_some() {
                    action_since = true;
                }
                units.push(Unit::Block { scene, before: 1, rows: lay(&cells(&e.text), CENTRED, i), keep_next: false });
            }
            Kind::Transition => {
                last_speaker = None;
                action_since = false;
                units.push(Unit::Block { scene, before: 1, rows: lay(&upper(cells(&e.text)), TRANSITION, i), keep_next: false });
            }
            Kind::PageBreak => units.push(Unit::Break),
            Kind::Character => {
                let base = base_name(&e.text);
                let contd = options.contd && action_since && last_speaker.as_deref() == Some(base.as_str());
                last_speaker = Some(base);
                action_since = false;
                speeches.push((Speech { element: i, name: upper(cells(&e.text)), contd, parts: Vec::new() }, e.dual, scene));
            }
            Kind::Parenthetical | Kind::Dialogue => {
                let part = Part { element: i, kind: e.kind, cells: cells(&e.text) };
                match speeches.last_mut() {
                    Some((speech, _, _)) => speech.parts.push(part),
                    None => {
                        let geo = if e.kind == Kind::Parenthetical { NORMAL.paren } else { NORMAL.dialogue };
                        units.push(Unit::Block { scene, before: 1, rows: lay(&part.cells, geo, i), keep_next: false });
                    }
                }
            }
            Kind::Section(_) | Kind::Synopsis | Kind::Note => {}
        }
        i += 1;
    }
    flush(&mut speeches, &mut units);
    (units, scenes)
}

// ---- Breaking pages ----

struct Builder {
    body: usize,
    pages: Vec<Vec<Placed>>,
    cur: Vec<Placed>,
    used: usize,
    scene_rows: Vec<usize>,
    scene_page: Vec<Option<usize>>,
    element_page: Vec<(usize, usize)>,
    lines: Vec<usize>,
    seen: Vec<bool>,
    /// The numbers of the pages already made, parallel to `pages`; set only in a locked script.
    labels: Vec<Option<String>>,
    /// The number of the page being filled.
    cur_label: Option<String>,
    /// The number the last mark gave, which pages that run on from it are lettered after.
    base: Option<String>,
    /// How many pages have run on from `base`.
    extra: usize,
    /// Whether anything has been put on the page of the last mark.
    since_mark: bool,
}

enum Outcome {
    Done,
    More(Unit),
}

impl Builder {
    fn left(&self) -> usize {
        self.body.saturating_sub(self.used)
    }

    fn flip(&mut self) {
        if !self.cur.is_empty() || self.used > 0 {
            self.pages.push(std::mem::take(&mut self.cur));
            self.labels.push(self.cur_label.take());
            // In a locked script the page that follows a full one is its A-page.
            if let Some(base) = &self.base {
                self.extra += 1;
                self.cur_label = Some(format!("{base}{}", crate::screenplay_revise::extra_page_letters(self.extra)));
            }
        }
        self.used = 0;
    }

    /// A locked page's own number starts a new page. A page whose text has all gone is kept, as OMITTED.
    fn mark(&mut self, label: &str) {
        if self.base.is_some() && !self.since_mark {
            self.omit();
        }
        self.flip();
        self.base = Some(label.to_string());
        self.cur_label = Some(label.to_string());
        self.extra = 0;
        self.since_mark = false;
    }

    /// Makes a page of the number being filled that says OMITTED.
    fn omit(&mut self) {
        let text = "OMITTED";
        self.pages.push(vec![Placed { row: TOP_ROWS + 2, col: 15 + (60 - text.len()) / 2, runs: plain(text, Style::default()), element: None }]);
        self.labels.push(self.cur_label.take());
        self.cur_label = None;
        self.used = 0;
        self.cur.clear();
    }

    fn put(&mut self, before: usize, rows: &[Row], scene: Option<usize>) {
        self.since_mark = true;
        let before = if self.used == 0 { 0 } else { before };
        self.used += before;
        let mut counted = before;
        for row in rows {
            if self.used >= self.body {
                self.flip();
            }
            for piece in row {
                let page = self.pages.len();
                if let Some(seen) = self.seen.get_mut(piece.element)
                    && !*seen
                {
                    *seen = true;
                    self.element_page.push((self.lines[piece.element], page));
                }
                if let Some(s) = scene
                    && self.scene_page[s].is_none()
                {
                    self.scene_page[s] = Some(page);
                }
                self.cur.push(Placed { row: TOP_ROWS + self.used, col: piece.col, runs: runs_of(&piece.cells), element: Some(piece.element) });
            }
            self.used += 1;
            counted += 1;
        }
        if let Some(s) = scene {
            self.scene_rows[s] += counted;
        }
    }

    /// The least that must go on a page along with what comes before it, if that's a scene heading.
    fn minimum(&self, unit: &Unit) -> usize {
        match unit {
            Unit::Block { before, rows, .. } => before + rows.len(),
            Unit::Action { cells, .. } => 1 + action_splits(cells).first().map_or_else(|| wrap(cells, ACTION.width).len(), |(h, _)| wrap(h, ACTION.width).len()),
            Unit::Speech { speech, .. } => 1 + speech.splits(&NORMAL).first().map_or_else(|| speech.rows(&NORMAL, false).len(), |(h, _)| h.rows(&NORMAL, true).len()),
            Unit::Dual { left, right, .. } => 1 + dual_rows(left, right).len(),
            Unit::Break | Unit::Mark(_) => 0,
        }
    }

    fn place(&mut self, unit: Unit, next: Option<&Unit>) -> Outcome {
        let empty = self.used == 0;
        match unit {
            Unit::Break => {
                self.flip();
                Outcome::Done
            }
            Unit::Mark(label) => {
                self.mark(&label);
                Outcome::Done
            }
            Unit::Block { scene, before, rows, keep_next } => {
                let gap = if empty { 0 } else { before };
                let extra = if keep_next { next.map_or(0, |n| self.minimum(n)) } else { 0 };
                if gap + rows.len() + extra <= self.left() || empty {
                    self.put(before, &rows, scene);
                    Outcome::Done
                } else {
                    self.flip();
                    Outcome::More(Unit::Block { scene, before, rows, keep_next })
                }
            }
            Unit::Action { scene, element, cells } => {
                let gap = if empty { 0 } else { 1 };
                let rows = lay(&cells, ACTION, element);
                if gap + rows.len() <= self.left() {
                    self.put(1, &rows, scene);
                    return Outcome::Done;
                }
                let best = action_splits(&cells).into_iter().rev().find(|(head, _)| gap + wrap(head, ACTION.width).len() <= self.left());
                if let Some((head, tail)) = best {
                    self.put(1, &lay(&head, ACTION, element), scene);
                    self.flip();
                    return Outcome::More(Unit::Action { scene, element, cells: tail });
                }
                if empty {
                    self.put(1, &rows, scene);
                    Outcome::Done
                } else {
                    self.flip();
                    Outcome::More(Unit::Action { scene, element, cells })
                }
            }
            Unit::Speech { scene, speech } => {
                let gap = if empty { 0 } else { 1 };
                let rows = speech.rows(&NORMAL, false);
                if gap + rows.len() <= self.left() {
                    self.put(1, &rows, scene);
                    return Outcome::Done;
                }
                let best = speech.splits(&NORMAL).into_iter().rev().find(|(head, _)| gap + head.rows(&NORMAL, true).len() <= self.left());
                if let Some((head, tail)) = best {
                    self.put(1, &head.rows(&NORMAL, true), scene);
                    self.flip();
                    return Outcome::More(Unit::Speech { scene, speech: tail });
                }
                if empty {
                    self.put(1, &rows, scene);
                    Outcome::Done
                } else {
                    self.flip();
                    Outcome::More(Unit::Speech { scene, speech })
                }
            }
            Unit::Dual { scene, left, right } => {
                let rows = dual_rows(&left, &right);
                if (if empty { 0 } else { 1 }) + rows.len() <= self.left() || empty {
                    self.put(1, &rows, scene);
                    Outcome::Done
                } else {
                    self.flip();
                    Outcome::More(Unit::Dual { scene, left, right })
                }
            }
        }
    }
}

fn action_splits(cells: &[Cell]) -> Vec<(Vec<Cell>, Vec<Cell>)> {
    sentence_breaks(cells)
        .into_iter()
        .filter_map(|(h, t)| {
            let (head, tail) = (cells[..h].to_vec(), cells[t..].to_vec());
            (wrap(&head, ACTION.width).len() >= 2 && wrap(&tail, ACTION.width).len() >= 2).then_some((head, tail))
        })
        .collect()
}

fn plain(text: &str, style: Style) -> Vec<Run> {
    vec![Run { text: text.to_string(), style }]
}

/// The title page, from the script's title keys.
fn title_page(script: &Script, options: &Options) -> Option<Page> {
    // The keys that hold the script's books (revisions, locking) aren't part of the page.
    if script.title.iter().all(|(k, _)| crate::screenplay_revise::is_hidden_key(k)) {
        return None;
    }
    let rows_total = options.paper.rows();
    let mut page = Page { title_page: true, ..Page::default() };
    let find = |names: &[&str]| script.title.iter().find(|(k, _)| names.iter().any(|n| k.eq_ignore_ascii_case(n))).map(|(_, v)| v.clone());
    let centred = |page: &mut Page, row: &mut usize, text: &str, style: Style| {
        for line in text.lines() {
            let line = line.trim();
            let width = line.chars().count();
            let col = 15 + 60usize.saturating_sub(width) / 2;
            page.lines.push(Placed { row: *row, col, runs: runs(line).into_iter().map(|r| Run { style: Style { bold: r.style.bold || style.bold, italic: r.style.italic || style.italic, underline: r.style.underline || style.underline }, ..r }).collect(), element: None });
            *row += 1;
        }
    };
    let mut row = TOP_ROWS + 16;
    if let Some(title) = find(&["title"]) {
        centred(&mut page, &mut row, &title.to_uppercase(), Style { underline: true, ..Style::default() });
        row += 2;
    }
    if let Some(credit) = find(&["credit"]) {
        centred(&mut page, &mut row, &credit, Style::default());
        row += 1;
    }
    if let Some(author) = find(&["author", "authors"]) {
        centred(&mut page, &mut row, &author, Style::default());
        row += 2;
    }
    if let Some(source) = find(&["source"]) {
        centred(&mut page, &mut row, &source, Style::default());
    }
    // Contact and the rest at the foot, left; the draft's date at the foot, right.
    let mut foot: Vec<String> = Vec::new();
    for (key, value) in &script.title {
        let k = key.to_lowercase();
        if matches!(k.as_str(), "title" | "credit" | "author" | "authors" | "source" | "draft date" | "format") || value.trim().is_empty() || crate::screenplay_revise::is_hidden_key(&k) {
            continue;
        }
        foot.extend(value.lines().map(|l| l.trim().to_string()));
    }
    let date = find(&["draft date"]);
    let count = foot.len().max(date.as_ref().map_or(0, |d| d.lines().count()));
    let first = (TOP_ROWS + options.paper.body_rows()).saturating_sub(count);
    for (at, line) in (first..).zip(&foot) {
        page.lines.push(Placed { row: at, col: 15, runs: runs(line), element: None });
    }
    if let Some(date) = date {
        for (at, line) in (first..).zip(date.lines()) {
            let line = line.trim();
            page.lines.push(Placed { row: at, col: (RIGHT_EDGE).saturating_sub(line.chars().count()).max(15), runs: runs(line), element: None });
        }
    }
    page.lines.retain(|l| l.row < rows_total);
    Some(page)
}

/// Lays a script out as pages.
pub fn layout(script: &Script, options: &Options) -> Pages {
    // A locked script's new scenes are numbered, and the ones that were deleted show as OMITTED.
    let numbered = crate::screenplay_revise::numbered(script);
    let script = &numbered;
    let (units, mut scenes) = build(script, options);
    let mut b = Builder {
        body: options.paper.body_rows(),
        pages: Vec::new(),
        cur: Vec::new(),
        used: 0,
        scene_rows: vec![0; scenes.len()],
        scene_page: vec![None; scenes.len()],
        element_page: Vec::new(),
        lines: script.elements.iter().map(|e| e.line).collect(),
        seen: vec![false; script.elements.len()],
        labels: Vec::new(),
        cur_label: None,
        base: None,
        extra: 0,
        since_mark: false,
    };
    let mut units: Vec<Unit> = units;
    let mut queue: std::collections::VecDeque<Unit> = units.drain(..).collect();
    while let Some(mut unit) = queue.pop_front() {
        loop {
            match b.place(unit, queue.front()) {
                Outcome::Done => break,
                Outcome::More(rest) => unit = rest,
            }
        }
    }
    if b.base.is_some() && !b.since_mark {
        b.omit();
    }
    b.flip();
    let mut body_pages = std::mem::take(&mut b.pages);
    let labels = std::mem::take(&mut b.labels);
    if body_pages.is_empty() {
        body_pages.push(Vec::new());
    }
    let title = title_page(script, options);
    let offset = usize::from(title.is_some());
    let mut pages: Vec<Page> = title.into_iter().collect();
    let revisions = crate::screenplay_revise::revisions(script);
    for (n, lines) in body_pages.into_iter().enumerate() {
        let label = labels.get(n).cloned().flatten();
        let number = (n >= 1).then_some(n + 1);
        let mut lines = lines;
        // The page's revision is the latest of those that touched it; its changes are starred.
        let page_rank = lines.iter().filter_map(|l| l.element).filter_map(|e| script.elements[e].revision.as_deref()).filter_map(|name| crate::screenplay_revise::rank(&revisions, name)).max();
        let mut stars: Vec<Placed> = Vec::new();
        if let Some(rank) = page_rank {
            for line in &lines {
                let revised = line.element.and_then(|e| script.elements[e].revision.as_deref()).is_some_and(|name| crate::screenplay_revise::rank(&revisions, name) == Some(rank));
                if revised && !stars.iter().any(|s| s.row == line.row) {
                    stars.push(Placed { row: line.row, col: STAR_COL, runs: plain("*", Style::default()), element: None });
                }
            }
        }
        lines.extend(stars);
        // A locked page's number is its label; the first page has none printed, as ever.
        let shown = match (&label, number) {
            (Some(label), _) if !(n == 0 && label == "1") => Some(label.clone()),
            (Some(_), _) => None,
            (None, number) => number.map(|n| n.to_string()),
        };
        let mut head_end = RIGHT_EDGE;
        if let Some(shown) = shown {
            let text = format!("{shown}.");
            head_end = RIGHT_EDGE - text.len() - 2;
            lines.insert(0, Placed { row: NUMBER_ROW, col: RIGHT_EDGE - text.len(), runs: plain(&text, Style::default()), element: None });
        }
        let revision = page_rank.map(|r| revisions[r].clone());
        if let Some(revision) = &revision {
            let text = revision.header();
            lines.insert(0, Placed { row: NUMBER_ROW, col: head_end.saturating_sub(text.chars().count()).max(15), runs: plain(&text, Style::default()), element: None });
        }
        pages.push(Page { number, label, revision, title_page: false, lines });
    }
    let eighth = options.paper.body_rows() as f32 / 8.0;
    for (s, scene) in scenes.iter_mut().enumerate() {
        scene.page = b.scene_page[s].map_or(1, |p| p + 1);
        scene.eighths = ((b.scene_rows[s] as f32 / eighth).ceil() as usize).max(1);
    }
    let mut placed: Vec<(usize, usize)> = b.element_page.iter().map(|(line, page)| (*line, page + offset)).collect();
    placed.sort();
    Pages { paper: options.paper, pages, scenes, has_title_page: offset == 1, placed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenplay::{Element, parse};

    fn text(rows: &[String]) -> String {
        rows.join("\n")
    }

    fn body(pages: &Pages, n: usize) -> Vec<String> {
        pages.pages[n].rows_text(pages.paper.rows(), 90)
    }

    fn el(kind: Kind, text: &str, line: usize) -> Element {
        Element::new(kind, text, line)
    }

    /// A long speech: sentences of known length, so the break falls where a test expects it.
    fn long_speech(sentences: usize) -> String {
        (1..=sentences).map(|n| format!("This is sentence number {n} of the speech.")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn text_is_copied_from_between_two_places_without_the_pages_own_marks() {
        let script = parse("INT. KITCHEN - DAY\n\nMary pours the tea.\n\nMARY\nIt is cold.\n\nCUT TO:\n");
        let pages = layout(&script, &Options::default());
        let rows = body(&pages, 0);
        let at = |needle: &str| rows.iter().position(|r| r.contains(needle)).unwrap();
        let (heading, tea, cold) = (at("INT. KITCHEN"), at("Mary pours"), at("It is cold."));
        // Whole rows, from the first character of one to past the end of another.
        let all = pages.text_between((0, heading, 0), (0, cold, 89));
        assert_eq!(all, format!("{}\n\n{}\n\n{}\n{}", rows[heading].trim_end(), rows[tea].trim_end(), rows[at("MARY")].trim_end(), rows[cold].trim_end()));
        // The ends can be partial and the order doesn't matter.
        let col = rows[tea].find("pours").unwrap();
        assert_eq!(pages.text_between((0, tea, col), (0, tea, col + 4)), "pours");
        assert_eq!(pages.text_between((0, tea, col + 4), (0, tea, col)), "pours");
        assert_eq!(pages.word_at((0, tea, col + 2)), Some((col, col + 4)));
        assert_eq!(pages.word_at((0, tea, 3)), None, "no word in the margin");
        // A second page's number is not part of the text.
        let mut long = Script::default();
        for n in 0..80 {
            long.elements.push(el(Kind::Action, &format!("Action {n}."), n));
        }
        let many = layout(&long, &Options::default());
        assert!(many.pages.len() >= 2);
        let copied = many.text_between((0, 0, 0), (many.pages.len() - 1, many.paper.rows() - 1, 89));
        assert!(!copied.lines().any(|l| l.trim() == "2."), "{copied}");
        assert!(copied.contains("Action 0.") && copied.contains("Action 79."));
    }

    #[test]
    fn a_range_of_pages_keeps_its_scenes_and_the_title_page_only_if_asked() {
        let mut text = String::from("Title: T\n\n");
        for n in 1..=60 {
            text += &format!("INT. ROOM {n} - DAY\n\nSomething happens in room {n}.\n\n");
        }
        let pages = layout(&parse(&text), &Options::default());
        assert!(pages.has_title_page && pages.script_pages() >= 4);
        let spans = crate::page_range::Spans::parse("2-3").unwrap().unwrap();
        let some = pages.select(|p| Pages::in_range(p, &spans));
        assert_eq!(some.pages.len(), 2);
        assert!(!some.has_title_page, "the title page goes with page 1");
        let from_one = crate::page_range::Spans::parse("1").unwrap().unwrap();
        assert!(pages.select(|p| Pages::in_range(p, &from_one)).has_title_page);
        assert!(!some.scenes.is_empty() && some.scenes.iter().all(|s| s.page >= 1 && s.page <= 2));
        let with = pages.select(|p| p.title_page || p.number == Some(2));
        assert!(with.has_title_page && with.pages.len() == 2);
        assert!(with.scenes.iter().all(|s| s.page == 1));
    }

    #[test]
    fn the_margins_are_final_drafts() {
        let script = parse("INT. KITCHEN - DAY\n\nMary pours the tea.\n\nMARY\n(softly)\nIt is cold.\n\nCUT TO:\n");
        let pages = layout(&script, &Options::default());
        let rows = body(&pages, 0);
        let find = |needle: &str| rows.iter().find(|r| r.contains(needle)).unwrap().find(needle).unwrap();
        assert_eq!(find("INT. KITCHEN"), 15);
        assert_eq!(find("Mary pours"), 15);
        assert_eq!(find("MARY"), 37);
        assert_eq!(find("(softly)"), 31);
        assert_eq!(find("It is cold."), 25);
        let transition = rows.iter().find(|r| r.contains("CUT TO:")).unwrap();
        assert_eq!(transition.len(), 71, "transitions end at 7.1 inches");
    }

    #[test]
    fn page_numbers_start_on_the_second_page_at_the_top_right() {
        let mut script = Script::default();
        for n in 0..60 {
            script.elements.push(el(Kind::Action, &format!("Action number {n}."), n));
        }
        let pages = layout(&script, &Options::default());
        assert!(pages.pages.len() >= 3);
        assert_eq!(pages.pages[0].number, None);
        assert!(!body(&pages, 0)[NUMBER_ROW].contains('.'));
        let second = body(&pages, 1);
        assert_eq!(second[NUMBER_ROW].trim(), "2.");
        assert_eq!(second[NUMBER_ROW].len(), RIGHT_EDGE);
    }

    #[test]
    fn a_page_holds_fifty_four_lines_on_letter_and_fifty_eight_on_a4() {
        assert_eq!(Paper::Letter.body_rows(), 54);
        assert_eq!(Paper::A4.body_rows(), 58);
        let mut script = Script::default();
        for n in 0..200 {
            script.elements.push(el(Kind::Action, "One line.", n));
        }
        // An action line and the blank before it make two lines, so 27 fit on a page.
        let pages = layout(&script, &Options::default());
        assert_eq!(pages.script_pages(), 8);
        let a4 = layout(&script, &Options { paper: Paper::A4, ..Options::default() });
        assert_eq!(a4.script_pages(), 7);
    }

    #[test]
    fn the_page_count_of_a_known_script() {
        // Each scene is a heading (two blank lines before) and an action of three lines: 2 + 1 + 1 + 3 = 7 lines, or 5
        // at the top of a page. Eight of them make exactly the 54 lines of a page, so 17 scenes take three pages.
        let mut text = String::new();
        for n in 1..=17 {
            text += &format!("INT. ROOM {n} - DAY\n\nOne.\nTwo.\nThree.\n\n");
        }
        let pages = layout(&parse(&text), &Options::default());
        assert_eq!(pages.script_pages(), 3);
        assert_eq!(pages.minutes(), 3);
        assert_eq!(pages.scenes.len(), 17);
        assert_eq!(pages.scenes[0].page, 1);
        assert_eq!(pages.scenes[7].page, 1);
        assert_eq!(pages.scenes[8].page, 2);
        assert_eq!(pages.scenes[16].page, 3);
    }

    #[test]
    fn a_long_speech_breaks_between_sentences_with_more_and_contd() {
        let mut script = Script::default();
        for n in 0..8 {
            script.elements.push(el(Kind::Action, "Action here.", n));
        }
        // Eight actions fill 16 lines; a speech of about 40 lines has to break near the foot.
        script.elements.push(el(Kind::Character, "MARY", 20));
        script.elements.push(el(Kind::Dialogue, &long_speech(30), 21));
        let pages = layout(&script, &Options::default());
        assert!(pages.script_pages() >= 2);
        let first = body(&pages, 0);
        let more = first.iter().rposition(|r| r.contains("(MORE)")).expect("(MORE) at the foot of the first page");
        assert_eq!(first[more].find("(MORE)"), Some(37));
        assert_eq!(first.iter().rposition(|r| !r.is_empty()), Some(more), "(MORE) is the last line");
        let last_said = first[more - 1].trim();
        assert!(last_said.ends_with("speech."), "the break is between sentences: {last_said:?}");
        let second = body(&pages, 1);
        let head = second.iter().find(|r| !r.is_empty() && !r.trim().ends_with("2.")).unwrap();
        assert_eq!(head.trim(), "MARY (CONT'D)");
        assert_eq!(head.find("MARY"), Some(37));
        // Nothing is lost or repeated.
        let all: String = (0..pages.pages.len()).map(|p| text(&body(&pages, p))).collect::<Vec<_>>().join(" ");
        let words = all.split_whitespace().filter(|w| *w == "sentence").count();
        assert_eq!(words, 30);
    }

    #[test]
    fn a_scene_heading_is_never_last_on_a_page() {
        // 26 lines of action fill 52 with their blank lines; a heading would need three more.
        let mut script = Script::default();
        for n in 0..26 {
            script.elements.push(el(Kind::Action, "Line.", n));
        }
        script.elements.push(el(Kind::SceneHeading, "INT. HOUSE - NIGHT", 40));
        script.elements.push(el(Kind::Action, "Dark.", 41));
        let pages = layout(&script, &Options::default());
        let first = body(&pages, 0);
        assert!(!first.iter().any(|r| r.contains("INT. HOUSE")), "the heading went to the next page with its action");
        let second = body(&pages, 1);
        assert_eq!(second.iter().find(|r| !r.trim().is_empty() && !r.contains("2.")).unwrap().trim(), "INT. HOUSE - NIGHT");
        assert_eq!(pages.scenes[0].page, 2);
    }

    #[test]
    fn a_character_name_is_never_alone_at_the_foot() {
        let mut script = Script::default();
        for n in 0..27 {
            script.elements.push(el(Kind::Action, "Line.", n));
        }
        // 53 lines used: a name and a line of dialogue need three more.
        script.elements.push(el(Kind::Character, "JOHN", 40));
        script.elements.push(el(Kind::Dialogue, "Short words.", 41));
        let pages = layout(&script, &Options::default());
        assert!(!body(&pages, 0).iter().any(|r| r.contains("JOHN")));
        assert!(body(&pages, 1).iter().any(|r| r.contains("JOHN")));
    }

    #[test]
    fn a_parenthetical_stays_with_its_dialogue() {
        let mut script = Script::default();
        script.elements.push(el(Kind::Character, "ANN", 0));
        script.elements.push(el(Kind::Dialogue, &long_speech(2), 1));
        script.elements.push(el(Kind::Parenthetical, "(angrily)", 2));
        script.elements.push(el(Kind::Dialogue, &long_speech(30), 3));
        let pages = layout(&script, &Options::default());
        for p in 0..pages.pages.len() {
            let rows = body(&pages, p);
            let used: Vec<&String> = rows.iter().filter(|r| !r.is_empty() && !r.trim().ends_with('.') || r.contains("angrily")).collect();
            if let Some(at) = used.iter().position(|r| r.contains("(angrily)")) {
                assert!(used.get(at + 1).is_some_and(|next| !next.contains("(MORE)")), "the parenthetical isn't left at a page's foot");
            }
        }
    }

    #[test]
    fn a_page_break_forces_a_new_page() {
        let pages = layout(&parse("One.\n\n===\n\nTwo.\n"), &Options::default());
        assert_eq!(pages.script_pages(), 2);
        assert!(body(&pages, 0).iter().any(|r| r.contains("One.")));
        assert!(body(&pages, 1).iter().any(|r| r.contains("Two.")));
        assert!(!body(&pages, 1).iter().any(|r| r.contains("One.")));
    }

    #[test]
    fn the_same_character_after_action_gets_contd() {
        let script = parse("INT. ROOM - DAY\n\nMARY\nHello.\n\nShe waits.\n\nMARY\nAgain.\n\nJOHN\nWhat?\n\nMARY\nNothing.\n");
        let rows = body(&layout(&script, &Options::default()), 0);
        let names: Vec<&str> = rows.iter().map(|r| r.trim()).filter(|r| r.starts_with("MARY") || r.starts_with("JOHN")).collect();
        assert_eq!(names, ["MARY", "MARY (CONT'D)", "JOHN", "MARY"]);
        let off = layout(&script, &Options { contd: false, ..Options::default() });
        assert!(!body(&off, 0).iter().any(|r| r.contains("CONT'D")));
    }

    #[test]
    fn scene_numbers_show_on_both_sides() {
        let rows = body(&layout(&parse("INT. ROOM - DAY #12A#\n\nHi.\n"), &Options::default()), 0);
        let heading = rows.iter().find(|r| r.contains("INT. ROOM")).unwrap();
        assert!(heading.starts_with("          12A"));
        assert!(heading.trim_end().ends_with("12A"));
    }

    #[test]
    fn emphasis_is_read_and_written_back() {
        let r = runs("a *b* **c** ***d*** _e_ \\*f\\*");
        let styles: Vec<(String, bool, bool, bool)> = r.iter().map(|r| (r.text.clone(), r.style.bold, r.style.italic, r.style.underline)).collect();
        assert!(styles.contains(&("b".into(), false, true, false)));
        assert!(styles.contains(&("c".into(), true, false, false)));
        assert!(styles.contains(&("d".into(), true, true, false)));
        assert!(styles.contains(&("e".into(), false, false, true)));
        assert!(r.last().unwrap().text.ends_with("*f*"));
        assert_eq!(marked(&r), "a *b* **c** ***d*** _e_ \\*f\\*");
        // A snake_case name isn't underlined, and notes aren't printed.
        assert_eq!(runs("my_var_name [[note]]x")[0].style, Style::default());
        assert_eq!(runs("a [[note]]b").iter().map(|r| r.text.as_str()).collect::<String>(), "a b");
    }

    #[test]
    fn dual_dialogue_sits_side_by_side() {
        let mut script = Script::default();
        script.elements.push(el(Kind::Character, "BRICK", 0));
        script.elements.push(el(Kind::Dialogue, "Screw retirement.", 1));
        let mut steel = el(Kind::Character, "STEEL", 3);
        steel.dual = true;
        let mut said = el(Kind::Dialogue, "Screw retirement too.", 4);
        said.dual = true;
        script.elements.push(steel);
        script.elements.push(said);
        let rows = body(&layout(&script, &Options::default()), 0);
        let names = rows.iter().find(|r| r.contains("BRICK")).unwrap();
        assert!(names.contains("STEEL"), "both names on one line: {names:?}");
        assert!(names.find("BRICK").unwrap() < names.find("STEEL").unwrap());
        let dialogue = rows.iter().find(|r| r.contains("Screw retirement.")).unwrap();
        assert!(dialogue.contains("Screw retirement too"));
    }

    #[test]
    fn the_title_page_comes_first_and_isnt_counted() {
        let script = parse("Title: Big Fish\nCredit: Written by\nAuthor: John August\nContact: john@example.com\nDraft date: 1 May 2026\n\nINT. ROOM - DAY\n\nHi.\n");
        let pages = layout(&script, &Options::default());
        assert!(pages.has_title_page);
        assert_eq!(pages.pages.len(), 2);
        assert_eq!(pages.script_pages(), 1);
        let first = body(&pages, 0);
        assert!(first.iter().any(|r| r.contains("BIG FISH")));
        assert!(first.iter().any(|r| r.contains("John August")));
        assert!(first.iter().any(|r| r.contains("john@example.com")));
        assert!(first.iter().any(|r| r.contains("1 May 2026")));
        assert_eq!(pages.pages[1].number, None, "the first page of the script has no number either");
    }

    #[test]
    fn scenes_have_lengths_in_eighths() {
        let mut text = String::from("INT. A - DAY\n\n");
        text += &"One line.\n\n".repeat(10);
        text += "INT. B - DAY\n\nShort.\n";
        let pages = layout(&parse(&text), &Options::default());
        let a = &pages.scenes[0];
        // 1 heading + 10 actions of two lines: 21 lines of 6.75 per eighth is 4 eighths.
        assert_eq!(a.eighths, 4);
        assert_eq!(a.length_text(), "4/8");
        assert_eq!(eighths_text(11), "1 3/8");
        assert_eq!(eighths_text(16), "2");
        assert_eq!(pages.scenes[1].page, 1);
        assert_eq!(pages.page_at_line(0), Some(0));
    }
}
