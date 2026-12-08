//! A font laid out as one picture to paint on: every glyph a cell of a grid (16 across by default), so that all of
//! Paint's tools work across the whole set, and the sheet read back into glyphs when it's saved. The grid can follow a
//! machine's code order (the Spectrum's, the C64's screen codes, ATASCII's internal order) or the font's own.
#![allow(dead_code)]

use crate::font_map::{self, Machine};
use crate::lfont::{Font, Glyph, Key};
use std::collections::HashSet;

/// What a page of Paint knows about the font it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo {
    /// The font's name, cell and kind; its glyphs are as the sheet was made (the pixels are on the page).
    pub font: Font,
    /// Each cell's glyph (a free cell has the key a new glyph would get).
    pub cells: Vec<Key>,
    pub columns: usize,
    /// The machine whose order the grid follows, by id; none for the font's own.
    pub machine: Option<&'static str>,
    /// The code of each cell on that machine.
    pub codes: Vec<Option<u8>>,
    /// The glyphs the font had, which are kept even when painted blank.
    pub had: HashSet<Key>,
}

/// How many cells a font's sheet has before the machine or the font says otherwise.
pub const COLUMNS: usize = 16;

impl SheetInfo {
    /// A sheet of `font`, in the machine's order if one is given, else the font's own followed by `extra` free cells.
    pub fn new(font: Font, machine: Option<&'static Machine>, extra: usize) -> SheetInfo {
        let had: HashSet<Key> = font.glyphs.iter().map(|g| g.key.clone()).collect();
        let mut cells = Vec::new();
        let mut codes = Vec::new();
        match machine {
            Some(m) => {
                let c = font_map::compile(&font, m, None);
                for code in m.codes() {
                    // A code with a glyph shows it; one without shows what the machine's map says it is.
                    let key = match c.slots.get(&code) {
                        Some(g) => font.glyphs[*g].key.clone(),
                        None => match m.char_of(code) {
                            Some(ch) => Key::Char(ch),
                            None => Key::Name(format!("{}-{code}", m.id)),
                        },
                    };
                    if cells.contains(&key) {
                        continue;
                    }
                    cells.push(key);
                    codes.push(Some(code));
                }
                // Glyphs the machine has no place for stay at the end, so that saving keeps them.
                for g in &font.glyphs {
                    if !cells.contains(&g.key) {
                        cells.push(g.key.clone());
                        codes.push(None);
                    }
                }
            }
            None => {
                for g in &font.glyphs {
                    cells.push(g.key.clone());
                    codes.push(None);
                }
                for n in 0..extra {
                    cells.push(Key::Name(format!("glyph{}", font.glyphs.len() + n)));
                    codes.push(None);
                }
            }
        }
        SheetInfo { font, cells, columns: COLUMNS, machine: machine.map(|m| m.id), codes, had }
    }

    pub fn rows(&self) -> usize {
        self.cells.len().div_ceil(self.columns)
    }

    pub fn width(&self) -> usize {
        self.columns * self.font.width
    }

    pub fn height(&self) -> usize {
        self.rows() * self.font.height
    }

    /// The pixels of the whole sheet, row by row.
    pub fn pixels(&self) -> Vec<u8> {
        let (cw, ch, w) = (self.font.width, self.font.height, self.width());
        let mut out = vec![0u8; w * self.height()];
        for (i, key) in self.cells.iter().enumerate() {
            let Some(g) = self.font.find(key) else { continue };
            let (ox, oy) = ((i % self.columns) * cw, (i / self.columns) * ch);
            for y in 0..ch {
                for x in 0..cw {
                    out[(oy + y) * w + ox + x] = g.pixels[y * cw + x];
                }
            }
        }
        out
    }

    /// The cell a sheet's pixel is in.
    pub fn cell_at(&self, x: usize, y: usize) -> Option<usize> {
        let i = (y / self.font.height) * self.columns + x / self.font.width;
        (x < self.width() && i < self.cells.len()).then_some(i)
    }

    /// The font as the sheet's pixels now have it: the glyphs it had (even blank), and the free cells that were drawn on.
    pub fn read_back(&self, pixels: &[u8]) -> Font {
        let (cw, ch, w) = (self.font.width, self.font.height, self.width());
        let mut out = self.font.clone();
        out.glyphs.clear();
        for (i, key) in self.cells.iter().enumerate() {
            let (ox, oy) = ((i % self.columns) * cw, (i / self.columns) * ch);
            let mut p = vec![0u8; cw * ch];
            for y in 0..ch {
                for x in 0..cw {
                    p[y * cw + x] = pixels.get((oy + y) * w + ox + x).copied().unwrap_or(0);
                }
            }
            let mut pins = self.font.find(key).map(|g| g.pins.clone()).unwrap_or_default();
            // A named glyph in a machine's order keeps its place there.
            if let (Key::Name(_), Some(m), Some(Some(code))) = (key, self.machine, self.codes.get(i))
                && !pins.iter().any(|(id, _)| id == m)
            {
                pins.push((m.to_string(), *code));
            }
            if self.had.contains(key) || p.iter().any(|v| *v != 0) {
                out.glyphs.push(Glyph { key: key.clone(), pixels: p, pins });
            }
        }
        out
    }

    /// A short label for a cell: its character, or its name, and its code on the machine.
    pub fn cell_label(&self, i: usize) -> String {
        let Some(key) = self.cells.get(i) else { return String::new() };
        let what = match key {
            Key::Char(c) => format!("{c} (U+{:04X})", *c as u32),
            Key::Name(n) => n.clone(),
        };
        match self.codes.get(i).copied().flatten() {
            Some(code) => format!("{what}, code {code}"),
            None => what,
        }
    }
}

/// A change to a glyph, for a chosen few or the whole set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    FlipAcross,
    FlipDown,
    Turn,
    ShiftLeft,
    ShiftRight,
    ShiftUp,
    ShiftDown,
    Invert,
    Bold,
    Italic,
    Outline,
    Shadow,
    Underline,
}

impl Op {
    pub const ALL: [Op; 13] = [Op::FlipAcross, Op::FlipDown, Op::Turn, Op::ShiftLeft, Op::ShiftRight, Op::ShiftUp, Op::ShiftDown, Op::Invert, Op::Bold, Op::Italic, Op::Outline, Op::Shadow, Op::Underline];

    pub fn name(self) -> &'static str {
        match self {
            Op::FlipAcross => "Flip across",
            Op::FlipDown => "Flip down",
            Op::Turn => "Turn",
            Op::ShiftLeft => "Shift left",
            Op::ShiftRight => "Shift right",
            Op::ShiftUp => "Shift up",
            Op::ShiftDown => "Shift down",
            Op::Invert => "Invert",
            Op::Bold => "Bold",
            Op::Italic => "Italic",
            Op::Outline => "Outline",
            Op::Shadow => "Shadow",
            Op::Underline => "Underline",
        }
    }
}

impl SheetInfo {
    /// The cells a rectangle of the sheet (left, top, right, bottom, the last two not included) touches.
    pub fn cells_in(&self, (x0, y0, x1, y1): (i32, i32, i32, i32)) -> Vec<usize> {
        let (cw, ch) = (self.font.width as i32, self.font.height as i32);
        let mut out = Vec::new();
        for i in 0..self.cells.len() {
            let (cx, cy) = ((i % self.columns) as i32 * cw, (i / self.columns) as i32 * ch);
            if cx < x1 && cx + cw > x0 && cy < y1 && cy + ch > y0 {
                out.push(i);
            }
        }
        out
    }

    /// Changes the glyphs in these cells in the sheet's pixels. A square cell can be turned; others can't (false).
    pub fn apply(&self, pixels: &mut [u8], cells: &[usize], op: Op) -> bool {
        use crate::lfont as l;
        let (cw, ch, w) = (self.font.width, self.font.height, self.width());
        if op == Op::Turn && cw != ch {
            return false;
        }
        for &i in cells {
            let (ox, oy) = ((i % self.columns) * cw, (i / self.columns) * ch);
            let p: Vec<u8> = (0..ch).flat_map(|y| (0..cw).map(move |x| (x, y))).map(|(x, y)| pixels[(oy + y) * w + ox + x]).collect();
            let q = match op {
                Op::FlipAcross => l::flip_across(&p, cw, ch),
                Op::FlipDown => l::flip_down(&p, cw, ch),
                Op::Turn => l::turn(&p, cw, ch),
                Op::ShiftLeft => l::shift(&p, cw, ch, -1, 0),
                Op::ShiftRight => l::shift(&p, cw, ch, 1, 0),
                Op::ShiftUp => l::shift(&p, cw, ch, 0, -1),
                Op::ShiftDown => l::shift(&p, cw, ch, 0, 1),
                Op::Invert => l::invert(&p, self.font.most_colour()),
                Op::Bold => l::bold(&p, cw, ch, self.font.depth),
                Op::Italic => l::italic(&p, cw, ch),
                Op::Outline => l::outline(&p, cw, ch),
                Op::Shadow => l::shadow(&p, cw, ch),
                Op::Underline => l::underline(&p, cw, ch),
            };
            for y in 0..ch {
                for x in 0..cw {
                    pixels[(oy + y) * w + ox + x] = q[y * cw + x];
                }
            }
        }
        true
    }
}

/// Everything one set of glyphs needs to be a picture's format: size and colours.
pub fn colours_for(font: &Font) -> usize {
    1usize << font.depth
}

#[cfg(test)]
#[path = "font_sheet_tests.rs"]
mod tests;
