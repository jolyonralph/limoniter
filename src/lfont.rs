//! Limoniter's font file (`.lfont`) and the font behind the character set editor. A font's glyphs are keyed by what
//! they are, not where they sit: a Unicode character (`U+0041`, `U+00A3`, or one of the old machines' block graphics
//! in *Symbols for Legacy Computing*) or a name for a glyph that is no character (a game's brick, ladder, heart). Where
//! each lands on a machine is for that machine's map to say (see `font_map`). A glyph may also pin the code it
//! wants on a machine (`pin spectrum 144`).
//!
//! The file is text: a header (`name`, `size`, `depth`, `multicolour`, `licence`, `palette`), then each glyph as
//! `glyph U+0041` or `glyph name:heart` and a row of pixels per line. One-bit glyphs draw with `.` and `#`; deeper ones
//! with a hex digit a pixel (`.` is 0), and 8-bit ones with two digits a pixel.
#![allow(dead_code)]

use std::collections::BTreeMap;

/// What a glyph is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Char(char),
    Name(String),
}

impl Key {
    /// The key as the file writes it.
    pub fn text(&self) -> String {
        match self {
            Key::Char(c) => format!("U+{:04X}", *c as u32),
            Key::Name(n) => format!("name:{n}"),
        }
    }

    pub fn parse(text: &str) -> Option<Key> {
        let text = text.trim();
        if let Some(name) = text.strip_prefix("name:") {
            let name = name.trim();
            return (!name.is_empty()).then(|| Key::Name(name.to_string()));
        }
        let hex = text.strip_prefix("U+").or_else(|| text.strip_prefix("u+"))?;
        char::from_u32(u32::from_str_radix(hex, 16).ok()?).map(Key::Char)
    }

    /// What it's called on screen.
    pub fn label(&self) -> String {
        match self {
            Key::Char(c) => crate::charset::char_name(*c),
            Key::Name(n) => n.clone(),
        }
    }

    pub fn character(&self) -> Option<char> {
        match self {
            Key::Char(c) => Some(*c),
            Key::Name(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub key: Key,
    /// A colour number a pixel, row by row.
    pub pixels: Vec<u8>,
    /// Codes this glyph asks for on a machine (by the machine's id).
    pub pins: Vec<(String, u8)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    pub name: String,
    /// The cell, in the font's own pixels (a C64 multicolour character is 4 across: each pixel two screen pixels wide).
    pub width: usize,
    pub height: usize,
    /// Bits a pixel: 1, 2, 4 or 8.
    pub depth: u8,
    pub multicolour: bool,
    pub licence: String,
    /// Colours of the pixel values, when the font has its own (the Next's 9-bit palette, shown as 8-bit RGB).
    pub palette: Vec<[u8; 3]>,
    pub glyphs: Vec<Glyph>,
}

/// The font Limoniter carries: drawn for Limoniter, in the public domain.
const OWN_8X8: &str = include_str!("../data/fonts/limoniter-8x8.lfont");

pub fn own_8x8() -> Font {
    Font::from_text(OWN_8X8).unwrap_or_else(|_| Font::blank("Limoniter 8x8", 8, 8, 1))
}

impl Font {
    pub fn blank(name: &str, width: usize, height: usize, depth: u8) -> Font {
        Font { name: name.to_string(), width: width.max(1), height: height.max(1), depth: normal_depth(depth), multicolour: false, licence: String::new(), palette: Vec::new(), glyphs: Vec::new() }
    }

    pub fn glyph_blank(&self, key: Key) -> Glyph {
        Glyph { key, pixels: vec![0; self.width * self.height], pins: Vec::new() }
    }

    pub fn find(&self, key: &Key) -> Option<&Glyph> {
        self.glyphs.iter().find(|g| &g.key == key)
    }

    pub fn find_char(&self, c: char) -> Option<&Glyph> {
        self.find(&Key::Char(c))
    }

    pub fn find_index(&self, key: &Key) -> Option<usize> {
        self.glyphs.iter().position(|g| &g.key == key)
    }

    /// Adds a glyph, or replaces the one with its key.
    pub fn put(&mut self, glyph: Glyph) {
        match self.find_index(&glyph.key) {
            Some(i) => self.glyphs[i] = glyph,
            None => self.glyphs.push(glyph),
        }
    }

    pub fn most_colour(&self) -> u8 {
        ((1u16 << self.depth) - 1).min(255) as u8
    }

    /// Bytes a glyph takes packed (see `pack`).
    pub fn glyph_bytes(&self) -> usize {
        match self.depth {
            1 => self.width.div_ceil(8) * self.height,
            2 => self.width.div_ceil(4) * self.height,
            4 => self.width.div_ceil(2) * self.height,
            _ => self.width * self.height,
        }
    }

    /// A glyph's pixels packed as the machines keep them: a row at a time, the left pixel in the top bits, each row
    /// padded to whole bytes.
    pub fn pack(&self, glyph: &Glyph) -> Vec<u8> {
        let per = 8 / usize::from(self.depth);
        let row_bytes = self.width.div_ceil(per);
        let mut out = vec![0u8; row_bytes * self.height];
        for y in 0..self.height {
            for x in 0..self.width {
                let v = glyph.pixels.get(y * self.width + x).copied().unwrap_or(0) & self.most_colour();
                let shift = 8 - usize::from(self.depth) * (x % per + 1);
                out[y * row_bytes + x / per] |= v << shift;
            }
        }
        out
    }

    /// The pixels of a packed glyph (the reverse of `pack`; short data reads as clear).
    pub fn unpack(&self, bytes: &[u8]) -> Vec<u8> {
        let per = 8 / usize::from(self.depth);
        let row_bytes = self.width.div_ceil(per);
        let mut out = vec![0u8; self.width * self.height];
        for y in 0..self.height {
            for x in 0..self.width {
                let b = bytes.get(y * row_bytes + x / per).copied().unwrap_or(0);
                let shift = 8 - usize::from(self.depth) * (x % per + 1);
                out[y * self.width + x] = (b >> shift) & self.most_colour();
            }
        }
        out
    }

    // ---------- The file ----------

    pub fn to_text(&self) -> String {
        let mut s = String::from("limoniter-font 1\n");
        s += &format!("name: {}\nsize: {}x{}\ndepth: {}\n", self.name, self.width, self.height, self.depth);
        if self.multicolour {
            s += "multicolour: yes\n";
        }
        if !self.licence.is_empty() {
            s += &format!("licence: {}\n", self.licence);
        }
        if !self.palette.is_empty() {
            let list: Vec<String> = self.palette.iter().map(|c| format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])).collect();
            s += &format!("palette: {}\n", list.join(" "));
        }
        for g in &self.glyphs {
            s += &format!("\nglyph {}\n", g.key.text());
            for (machine, code) in &g.pins {
                s += &format!("pin {machine} {code}\n");
            }
            for y in 0..self.height {
                let row: String = (0..self.width).map(|x| pixel_text(self.depth, g.pixels.get(y * self.width + x).copied().unwrap_or(0))).collect::<Vec<_>>().join(if self.depth == 8 { " " } else { "" });
                s += &row;
                s.push('\n');
            }
        }
        s
    }

    pub fn from_text(text: &str) -> Result<Font, String> {
        let mut lines = text.lines().map(str::trim_end).peekable();
        match lines.next().map(str::trim) {
            Some(first) if first.starts_with("limoniter-font") => {}
            _ => return Err("This isn't a Limoniter font file (it should start with limoniter-font 1).".to_string()),
        }
        let mut font = Font::blank("", 8, 8, 1);
        let mut sized = false;
        let mut current: Option<(Glyph, usize)> = None;
        let mut deferred: Vec<(usize, String)> = Vec::new();
        let mut number = 1;
        for line in lines {
            number += 1;
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') && current.is_none() {
                continue;
            }
            if let Some(rest) = t.strip_prefix("glyph ") {
                if let Some((g, _)) = current.take() {
                    font.glyphs.push(g);
                }
                let key = Key::parse(rest).ok_or_else(|| format!("Line {number}: the glyph's key isn't U+ and a number, or name: and a name."))?;
                if sized && font.glyphs.iter().any(|g| g.key == key) {
                    return Err(format!("Line {number}: the glyph {rest} comes twice."));
                }
                current = Some((font.glyph_blank(key), 0));
                continue;
            }
            if let Some((glyph, rows)) = current.as_mut() {
                if let Some(pin) = t.strip_prefix("pin ") {
                    let mut it = pin.split_whitespace();
                    let (Some(machine), Some(code)) = (it.next(), it.next().and_then(|c| c.parse::<u8>().ok())) else {
                        return Err(format!("Line {number}: a pin is the machine's id and a code, such as pin spectrum 144."));
                    };
                    glyph.pins.push((machine.to_string(), code));
                    continue;
                }
                if *rows >= font.height {
                    return Err(format!("Line {number}: more rows than the font's {} for the glyph.", font.height));
                }
                let values = parse_row(font.depth, t, font.width).ok_or_else(|| format!("Line {number}: a row of this font is {} pixels of {} bits.", font.width, font.depth))?;
                glyph.pixels[*rows * font.width..(*rows + 1) * font.width].copy_from_slice(&values);
                *rows += 1;
                continue;
            }
            // The header.
            let Some((name, value)) = t.split_once(':') else {
                deferred.push((number, t.to_string()));
                continue;
            };
            let value = value.trim();
            match name.trim() {
                "name" => font.name = value.to_string(),
                "size" => {
                    let (w, h) = value.split_once('x').ok_or_else(|| format!("Line {number}: the size is width x height, such as 8x8."))?;
                    font.width = w.trim().parse().map_err(|_| format!("Line {number}: the width isn't a number."))?;
                    font.height = h.trim().parse().map_err(|_| format!("Line {number}: the height isn't a number."))?;
                    if !(1..=64).contains(&font.width) || !(1..=64).contains(&font.height) {
                        return Err(format!("Line {number}: a cell is 1 to 64 pixels each way."));
                    }
                    sized = true;
                }
                "depth" => {
                    let d: u8 = value.parse().map_err(|_| format!("Line {number}: the depth isn't a number."))?;
                    if ![1, 2, 4, 8].contains(&d) {
                        return Err(format!("Line {number}: the depth is 1, 2, 4 or 8 bits."));
                    }
                    font.depth = d;
                }
                "multicolour" | "multicolor" => font.multicolour = matches!(value, "yes" | "true" | "on"),
                "licence" | "license" => font.licence = value.to_string(),
                "palette" => {
                    font.palette = value
                        .split_whitespace()
                        .filter_map(|h| (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten())
                        .map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
                        .collect();
                }
                _ => {}
            }
        }
        if let Some((g, _)) = current.take() {
            font.glyphs.push(g);
        }
        Ok(font)
    }

    // ---------- Whole-font changes ----------

    /// The font with each glyph made by `f` from its pixels (the cell may change size).
    pub fn mapped(&self, name: &str, width: usize, height: usize, f: impl Fn(&Font, &Glyph) -> Vec<u8>) -> Font {
        let mut out = self.clone();
        out.name = name.to_string();
        out.width = width;
        out.height = height;
        out.glyphs = self.glyphs.iter().map(|g| Glyph { key: g.key.clone(), pixels: f(self, g), pins: g.pins.clone() }).collect();
        out
    }

    /// The font in another cell, depth and kind: a cell of half the width takes pairs of pixels together, one of
    /// twice the height doubles each row, and any other is padded or cropped from the top left.
    pub fn fitted(&self, width: usize, height: usize, depth: u8, multicolour: bool) -> Font {
        let depth = normal_depth(depth);
        let (w, h) = (width.max(1), height.max(1));
        let most = ((1u16 << depth) - 1) as u8;
        let mut out = self.clone();
        out.width = w;
        out.height = h;
        out.depth = depth;
        out.multicolour = multicolour;
        if depth != self.depth {
            out.palette.clear();
        }
        out.glyphs = self
            .glyphs
            .iter()
            .map(|g| {
                let mut p = vec![0u8; w * h];
                for y in 0..h {
                    let sy = if h == self.height * 2 { y / 2 } else { y };
                    if sy >= self.height {
                        continue;
                    }
                    for x in 0..w {
                        let v = if self.width == w * 2 { g.pixels[sy * self.width + x * 2].max(g.pixels[sy * self.width + x * 2 + 1]) } else if x < self.width { g.pixels[sy * self.width + x] } else { 0 };
                        p[y * w + x] = v.min(most);
                    }
                }
                Glyph { key: g.key.clone(), pixels: p, pins: g.pins.clone() }
            })
            .collect();
        out
    }

    /// A variant of the whole set: bold, italic, outlined, shadowed or double height.
    pub fn variant(&self, how: Variant) -> Font {
        let (w, h) = (self.width, self.height);
        let name = format!("{} {}", self.name, how.word());
        match how {
            Variant::Bold => self.mapped(&name, w, h, |f, g| bold(&g.pixels, w, h, f.depth)),
            Variant::Italic => self.mapped(&name, w, h, |_, g| italic(&g.pixels, w, h)),
            Variant::Outline => self.mapped(&name, w, h, |_, g| outline(&g.pixels, w, h)),
            Variant::Shadow => self.mapped(&name, w, h, |_, g| shadow(&g.pixels, w, h)),
            Variant::DoubleHeight => self.mapped(&name, w, h * 2, |_, g| (0..h * 2).flat_map(|y| g.pixels[(y / 2) * w..(y / 2 + 1) * w].to_vec()).collect()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Bold,
    Italic,
    Outline,
    Shadow,
    DoubleHeight,
}

impl Variant {
    pub const ALL: [Variant; 5] = [Variant::Bold, Variant::Italic, Variant::Outline, Variant::Shadow, Variant::DoubleHeight];

    pub fn word(self) -> &'static str {
        match self {
            Variant::Bold => "Bold",
            Variant::Italic => "Italic",
            Variant::Outline => "Outline",
            Variant::Shadow => "Shadow",
            Variant::DoubleHeight => "Double height",
        }
    }
}

fn normal_depth(depth: u8) -> u8 {
    match depth {
        0 | 1 => 1,
        2 => 2,
        3 | 4 => 4,
        _ => 8,
    }
}

fn pixel_text(depth: u8, v: u8) -> String {
    match depth {
        1 => if v == 0 { "." } else { "#" }.to_string(),
        8 => format!("{v:02X}"),
        _ => if v == 0 { ".".to_string() } else { format!("{v:X}") },
    }
}

fn parse_row(depth: u8, text: &str, width: usize) -> Option<Vec<u8>> {
    let v: Vec<u8> = if depth == 8 {
        text.split_whitespace().map(|t| u8::from_str_radix(t, 16).ok()).collect::<Option<_>>()?
    } else {
        text.chars()
            .map(|c| match c {
                '.' => Some(0),
                '#' if depth == 1 => Some(1),
                c => c.to_digit(16).filter(|d| *d < (1 << depth)).map(|d| d as u8),
            })
            .collect::<Option<_>>()?
    };
    (v.len() == width).then_some(v)
}

// ---------- Changes to one glyph's pixels (width w, height h) ----------

pub fn flip_across(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).map(move |x| p[y * w + (w - 1 - x)])).collect()
}

pub fn flip_down(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    (0..h).flat_map(|y| p[(h - 1 - y) * w..(h - y) * w].to_vec()).collect()
}

/// Turned a quarter clockwise; the result is h across and w down.
pub fn turn(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    (0..w).flat_map(|y| (0..h).map(move |x| p[(h - 1 - x) * w + y])).collect()
}

/// Moved by (dx, dy), the edges wrapping round.
pub fn shift(p: &[u8], w: usize, h: usize, dx: i32, dy: i32) -> Vec<u8> {
    let mut out = vec![0; w * h];
    for y in 0..h {
        for x in 0..w {
            let nx = (x as i32 + dx).rem_euclid(w as i32) as usize;
            let ny = (y as i32 + dy).rem_euclid(h as i32) as usize;
            out[ny * w + nx] = p[y * w + x];
        }
    }
    out
}

/// Ink and paper swapped (for more colours, each value taken from the top).
pub fn invert(p: &[u8], most: u8) -> Vec<u8> {
    p.iter().map(|v| most - (*v).min(most)).collect()
}

/// Smeared one pixel to the right where the pixel is on.
pub fn bold(p: &[u8], w: usize, h: usize, _depth: u8) -> Vec<u8> {
    let mut out = p.to_vec();
    for y in 0..h {
        for x in 1..w {
            if p[y * w + x - 1] != 0 && out[y * w + x] == 0 {
                out[y * w + x] = p[y * w + x - 1];
            }
        }
    }
    out
}

/// Sheared: the upper rows moved right, one pixel for each three rows up from the bottom, those that fit.
pub fn italic(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0; w * h];
    for y in 0..h {
        let by = ((h - 1 - y) / 3) as i32 - if h > 6 { 1 } else { 0 };
        for x in 0..w {
            let nx = x as i32 + by.max(0);
            if nx >= 0 && (nx as usize) < w {
                out[y * w + nx as usize] = p[y * w + x];
            }
        }
    }
    out
}

/// Only the edge of what's drawn: a pixel with a clear pixel (or the cell's edge) beside it keeps; the inside clears.
pub fn outline(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && p[y as usize * w + x as usize] != 0;
    let mut out = vec![0; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if on(x, y) && !(on(x - 1, y) && on(x + 1, y) && on(x, y - 1) && on(x, y + 1)) {
                out[y as usize * w + x as usize] = p[y as usize * w + x as usize];
            }
        }
    }
    out
}

/// A copy of what's drawn one pixel down and right, behind it.
pub fn shadow(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = p.to_vec();
    for y in 0..h.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            if p[y * w + x] != 0 && out[(y + 1) * w + x + 1] == 0 {
                out[(y + 1) * w + x + 1] = p[y * w + x];
            }
        }
    }
    out
}

/// The bottom row drawn in the glyph's ink.
pub fn underline(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = p.to_vec();
    let ink = p.iter().copied().find(|v| *v != 0).unwrap_or(1);
    for x in 0..w {
        out[(h - 1) * w + x] = ink;
    }
    out
}

/// Which characters the font has, as a map for a quick look.
pub fn characters(font: &Font) -> BTreeMap<char, usize> {
    font.glyphs.iter().enumerate().filter_map(|(i, g)| g.key.character().map(|c| (c, i))).collect()
}

#[cfg(test)]
#[path = "lfont_tests.rs"]
mod tests;
