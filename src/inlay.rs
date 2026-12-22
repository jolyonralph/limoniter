//! Inlay hints, drawn inside the line where a language server says they belong (the type after `let x`, the name of
//! a parameter before its argument). The text isn't changed: a hint takes some cells of the line's width, and the
//! columns after it are drawn further right, so the cursor, selection and clicks have to skip over it. This
//! module keeps the hints, works out how far each column moves, and draws and describes them.

use crate::lsp;
use crate::theme;
use eframe::egui::{self, Align2, FontId, Rect, pos2, vec2};
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// What a hint is about, as the protocol numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Other,
    Type,
    Parameter,
}

/// Where Ctrl+click on a hint goes: the definition of the type it names, say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub line: usize,
    /// In UTF-16 units, as the server counts.
    pub units: usize,
}

/// One hint, with its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub line: usize,
    /// The server's column, in UTF-16 units.
    pub units: usize,
    /// The column it's drawn before, as the editor counts them (tabs widened), once placed.
    pub col: usize,
    pub label: String,
    pub kind: Kind,
    pub pad_left: bool,
    pub pad_right: bool,
    pub tooltip: Option<String>,
    pub target: Option<Target>,
    /// A fingerprint of the line's text when the hint was placed: if the line has since changed, the hint is
    /// left out until the server has been asked again, as it would be in the wrong place.
    pub hash: u64,
}

impl Hint {
    /// Whether the cursor at the hint's own column sits before it (after a name that a type follows) rather than
    /// after it (before an argument that a name leads).
    pub fn caret_before(&self) -> bool {
        self.kind == Kind::Type || (self.pad_left && !self.pad_right)
    }

    /// How many cells of the line it takes.
    pub fn cells(&self) -> usize {
        cells_for(&self.label)
    }
}

/// The cells a hint's words take: its characters in a smaller face, and room round them.
pub fn cells_for(label: &str) -> usize {
    (label.chars().count() as f32 * SMALL + 0.8).ceil() as usize
}

/// How much smaller than the text a hint's face is.
pub const SMALL: f32 = 0.85;

/// A fingerprint of a line's text.
pub fn line_hash(line: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    line.hash(&mut hasher);
    hasher.finish()
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(_) => value.get("value").and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

/// The hints in a server's answer, sorted by place, not yet placed in columns.
pub fn parse(result: &Value) -> Vec<Hint> {
    let mut hints: Vec<Hint> = result
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|h| {
                    let line = h.pointer("/position/line")?.as_u64()? as usize;
                    let units = h.pointer("/position/character")?.as_u64()? as usize;
                    let mut target = None;
                    let mut part_tips = Vec::new();
                    let label = match h.get("label")? {
                        Value::String(text) => text.clone(),
                        Value::Array(parts) => {
                            for part in parts {
                                if target.is_none()
                                    && let Some(place) = part.get("location").map(lsp::locations).and_then(|l| l.into_iter().next())
                                {
                                    target = Some(Target { path: place.path, line: place.line, units: place.units });
                                }
                                if let Some(tip) = part.get("tooltip").and_then(text_of) {
                                    part_tips.push(tip);
                                }
                            }
                            parts.iter().filter_map(|p| p.get("value").and_then(Value::as_str)).collect()
                        }
                        _ => return None,
                    };
                    let label = label.trim().to_string();
                    if label.is_empty() {
                        return None;
                    }
                    let tooltip = h.get("tooltip").and_then(text_of).or_else(|| (!part_tips.is_empty()).then(|| part_tips.join("\n")));
                    let kind = match h.get("kind").and_then(Value::as_u64) {
                        Some(1) => Kind::Type,
                        Some(2) => Kind::Parameter,
                        _ => Kind::Other,
                    };
                    Some(Hint {
                        line,
                        units,
                        col: 0,
                        label,
                        kind,
                        pad_left: h.get("paddingLeft").and_then(Value::as_bool).unwrap_or(false),
                        pad_right: h.get("paddingRight").and_then(Value::as_bool).unwrap_or(false),
                        tooltip,
                        target,
                        hash: 0,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    hints.sort_by_key(|h| (h.line, h.units));
    hints
}

/// Gives each hint its column and the fingerprint of its line. `line_text` says what a line holds; hints on lines
/// past the end are dropped.
pub fn place(hints: &mut Vec<Hint>, line_text: &dyn Fn(usize) -> Option<String>) {
    hints.retain_mut(|hint| {
        let Some(text) = line_text(hint.line) else { return false };
        let chars = lsp::from_utf16(&text, hint.units);
        hint.col = crate::text_buffer::visual_len(&text.chars().take(chars).collect::<String>());
        hint.hash = line_hash(&text);
        true
    });
    hints.sort_by_key(|h| (h.line, h.col));
}

/// The hints on a line, as a slice of the sorted list.
pub fn on_line(hints: &[Hint], line: usize) -> (usize, &[Hint]) {
    let from = hints.partition_point(|h| h.line < line);
    let to = hints.partition_point(|h| h.line <= line);
    (from, &hints[from..to])
}

/// One hint's effect on its line: the column it comes before, the cells it takes, and which hint it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    pub col: usize,
    pub cells: usize,
    pub caret_before: bool,
    pub index: usize,
}

/// What the hints on a line do to it, as long as the line is as it was when they were placed.
pub fn shifts(hints: &[Hint], line: usize, text: &str) -> Vec<Shift> {
    let (from, on) = on_line(hints, line);
    if on.is_empty() || on[0].hash != line_hash(text) {
        return Vec::new();
    }
    on.iter().enumerate().map(|(i, h)| Shift { col: h.col, cells: h.cells(), caret_before: h.caret_before(), index: from + i }).collect()
}

/// How many cells a column moves right, for a character drawn there.
pub fn glyph_cells(shifts: &[Shift], col: usize) -> usize {
    shifts.iter().filter(|s| s.col <= col).map(|s| s.cells).sum()
}

/// How many cells the cursor at a column moves right: one that sits at a hint's own column stands before it or
/// after it as the hint's kind says.
pub fn caret_cells(shifts: &[Shift], col: usize) -> usize {
    shifts.iter().filter(|s| s.col < col || (s.col == col && !s.caret_before)).map(|s| s.cells).sum()
}

/// Where a point `cells` across the line (a fraction, from the line's first column) is: the column the cursor
/// goes to, and the hint it's over, if it's over one. Over a hint the cursor goes to the hint's own column.
pub fn column_at(shifts: &[Shift], cells: f32) -> (usize, Option<usize>) {
    let mut before = 0usize;
    for s in shifts {
        let start = (s.col + before) as f32;
        if cells < start - 0.5 {
            break;
        }
        let end = start + s.cells as f32;
        if cells < end {
            return (s.col, Some(s.index));
        }
        before += s.cells;
    }
    ((cells - before as f32).round().max(0.0) as usize, None)
}

/// The rectangle each hint on a row takes, for hover and clicking: its left edge `x` is the line's first column.
pub fn spots(shifts: &[Shift], x: f32, y: f32, cell: egui::Vec2) -> Vec<(Rect, usize)> {
    let mut before = 0usize;
    shifts
        .iter()
        .map(|s| {
            let left = x + (s.col + before) as f32 * cell.x;
            before += s.cells;
            (Rect::from_min_size(pos2(left, y), vec2(s.cells as f32 * cell.x, cell.y)), s.index)
        })
        .collect()
}

/// Draws a hint in the rectangle `spot`: its words faint, on a small rounded patch.
pub fn paint(painter: &egui::Painter, spot: Rect, hint: &Hint, font: &FontId) {
    let patch = Rect::from_min_max(spot.min + vec2(1.0, 2.0), spot.max - vec2(1.0, 2.0));
    painter.rect_filled(patch, 3.0, theme::text_faint().gamma_multiply(0.2));
    let small = FontId::monospace((font.size * SMALL).round());
    painter.text(patch.center(), Align2::CENTER_CENTER, &hint.label, small, theme::text_faint());
}

/// The words a hint's hover shows: its tooltip if the server gave one, else the label.
pub fn describe(hint: &Hint) -> String {
    hint.tooltip.clone().unwrap_or_else(|| hint.label.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hint(line: usize, col: usize, label: &str, kind: Kind) -> Hint {
        Hint { line, units: col, col, label: label.into(), kind, pad_left: false, pad_right: false, tooltip: None, target: None, hash: 0 }
    }

    #[test]
    fn a_servers_answer_keeps_places_kinds_tooltips_and_locations() {
        let result = json!([
            { "position": { "line": 3, "character": 9 }, "label": [{ "value": ": " }, { "value": "Vec<u8>", "location": { "uri": "file:///w/a.rs", "range": { "start": { "line": 7, "character": 4 }, "end": { "line": 7, "character": 7 } } } }], "kind": 1, "paddingLeft": true, "tooltip": { "kind": "markdown", "value": "a list of bytes" } },
            { "position": { "line": 1, "character": 2 }, "label": "count:", "kind": 2, "paddingRight": true }
        ]);
        let hints = parse(&result);
        assert_eq!(hints.len(), 2);
        assert_eq!((hints[0].line, hints[0].units, hints[0].kind), (1, 2, Kind::Parameter), "sorted by place");
        assert!(!hints[0].caret_before() && hints[1].caret_before());
        assert_eq!(hints[1].label, ": Vec<u8>", "the parts joined, trimmed");
        assert_eq!(hints[1].tooltip.as_deref(), Some("a list of bytes"));
        assert_eq!(hints[1].target, Some(Target { path: PathBuf::from("/w/a.rs"), line: 7, units: 4 }));
    }

    #[test]
    fn columns_move_over_a_hint_and_come_back_from_a_point() {
        // "let x = 1;" with a type hint after x (column 5) of 4 cells, and a name before the 1 (column 8).
        let shifts = [Shift { col: 5, cells: 4, caret_before: true, index: 0 }, Shift { col: 8, cells: 3, caret_before: false, index: 1 }];
        assert_eq!(glyph_cells(&shifts, 4), 0);
        assert_eq!(glyph_cells(&shifts, 5), 4, "the character at the hint's column comes after it");
        assert_eq!(caret_cells(&shifts, 5), 0, "but the cursor there is before a type hint");
        assert_eq!(caret_cells(&shifts, 8), 7, "but after a name that leads an argument (and the type hint before it)");
        assert_eq!(caret_cells(&shifts, 9), 7);
        // Clicking on the text before, on a hint, and after both.
        assert_eq!(column_at(&shifts, 2.2), (2, None));
        assert_eq!(column_at(&shifts, 6.0), (5, Some(0)), "over the first hint: its own column");
        assert_eq!(column_at(&shifts, 9.2), (5, None), "just after it, the character at column 5");
        assert_eq!(column_at(&shifts, 13.0), (8, Some(1)));
        assert_eq!(column_at(&shifts, 21.0), (14, None));
    }

    #[test]
    fn hints_are_placed_in_columns_and_left_out_when_their_line_changes() {
        let mut hints = vec![hint(0, 2, ": u8", Kind::Type), hint(5, 0, "x:", Kind::Parameter)];
        // UTF-16 columns: the é takes one unit and one character; the tab takes four columns.
        hints[0].units = 2;
        place(&mut hints, &|line| (line == 0).then(|| "\tx = 1".to_string()));
        assert_eq!(hints.len(), 1, "a hint past the end of the file goes");
        assert_eq!(hints[0].col, crate::text_buffer::visual_len("\tx"), "after the tab and the x");
        let kept = shifts(&hints, 0, "\tx = 1");
        assert_eq!(kept.len(), 1);
        assert!(shifts(&hints, 0, "\tx = 12").is_empty(), "the line has changed: no hint");
        assert!(shifts(&hints, 1, "").is_empty());
    }
}
