//! Paint's text: the fonts it can set type in, and the pixels a piece of text comes to. A font is either a bitmap
//! font (the Spectrum's, drawn exactly, at whole multiples of its size) or an outline font (the computer's own, the
//! ones Limoniter's windows use, or a file) drawn by the SVG renderer already in Limoniter at the size chosen.
//! What comes out is a coverage map of the text from 0 to 255 for every pixel; whether that becomes crisp pixels or
//! pixels blended into the palette is for the painter to say.

use resvg::usvg::fontdb;
use std::sync::{Arc, Mutex, OnceLock};

/// The bitmap fonts Limoniter has in its own data. The machines' other character sets are kept in files the person
/// provides (the C64's ROM), so only the Spectrum's, which Limoniter carries inside its emulator, is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitmapFont {
    Spectrum,
}

impl BitmapFont {
    pub fn name(self) -> &'static str {
        match self {
            BitmapFont::Spectrum => crate::i18n::tr("ZX Spectrum ROM (bitmap)"),
        }
    }

    fn glyph(self, c: char) -> [u8; 8] {
        match self {
            BitmapFont::Spectrum => crate::zx_screen::glyph(c),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Face {
    Bitmap(BitmapFont),
    /// A family the computer or Limoniter has, or one from a file (whose bytes are kept).
    Outline { family: String, file: Option<Arc<Vec<u8>>> },
}

impl PartialEq for Face {
    fn eq(&self, other: &Face) -> bool {
        match (self, other) {
            (Face::Bitmap(a), Face::Bitmap(b)) => a == b,
            (Face::Outline { family: a, file: fa }, Face::Outline { family: b, file: fb }) => a == b && fa.is_some() == fb.is_some(),
            _ => false,
        }
    }
}

/// A font as chosen in Choose Font.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSpec {
    pub face: Face,
    /// The height of a line's letters in pixels. A bitmap font takes whole multiples of its 8 pixels.
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Outline fonts only: edge pixels are blended with what is under them and put into the palette, rather than
    /// each pixel being either the colour or nothing.
    pub smooth: bool,
    /// Bitmap fonts on a picture with cells: the text goes at a character cell, snapped to 8x8 as PRINT AT puts it,
    /// rather than at any pixel.
    pub at_cells: bool,
    /// Bitmap fonts: each character written as PRINT writes it, its INK and its PAPER (the other button's colour), so
    /// that its cell takes both; otherwise only its INK, what is under the rest left as it is.
    pub print: bool,
}

impl Default for FontSpec {
    fn default() -> Self {
        FontSpec { face: Face::Bitmap(BitmapFont::Spectrum), size: 8, bold: false, italic: false, underline: false, smooth: false, at_cells: false, print: false }
    }
}

pub const LEAST_SIZE: i32 = 4;
pub const MOST_SIZE: i32 = 200;

impl FontSpec {
    pub fn is_bitmap(&self) -> bool {
        matches!(self.face, Face::Bitmap(_))
    }

    /// The size as this font takes it: a bitmap font a whole multiple of 8.
    pub fn fitted(&self, size: i32) -> i32 {
        if self.is_bitmap() { (size.clamp(8, 8 * 16) / 8) * 8 } else { size.clamp(LEAST_SIZE, MOST_SIZE) }
    }

    pub fn name(&self) -> String {
        match &self.face {
            Face::Bitmap(b) => b.name().to_string(),
            Face::Outline { family, .. } => family.clone(),
        }
    }
}

// ---------- The fonts there are ----------

/// The fonts of the computer and Limoniter's own, found once.
fn shared() -> &'static Arc<fontdb::Database> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // Limoniter's own windows' fonts, so they're here whatever the computer has.
        let own = eframe::egui::FontDefinitions::default();
        for name in ["Hack", "Ubuntu-Light"] {
            if let Some(data) = own.font_data.get(name) {
                db.load_font_data((*data.font).as_ref().to_vec());
            }
        }
        Arc::new(db)
    })
}

/// The families Limoniter's own windows are set in, first in the list.
pub const OWN_FAMILIES: [&str; 2] = ["Hack", "Ubuntu"];

/// What Choose Font lists: the bitmap fonts, then Limoniter's own, then every family the computer has.
pub fn font_list() -> Vec<Face> {
    let mut out = vec![Face::Bitmap(BitmapFont::Spectrum)];
    let db = shared();
    let mut families: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
    families.sort_by_key(|n| n.to_lowercase());
    families.dedup();
    for own in OWN_FAMILIES {
        if let Some(found) = families.iter().find(|n| n.starts_with(own)) {
            out.push(Face::Outline { family: found.clone(), file: None });
        }
    }
    for f in families {
        if !OWN_FAMILIES.iter().any(|o| f.starts_with(o)) {
            out.push(Face::Outline { family: f, file: None });
        }
    }
    out
}

/// A face from a font file (.ttf, .otf or a collection's first font), if it is one.
pub fn face_from_file(bytes: Vec<u8>) -> Option<Face> {
    let mut db = fontdb::Database::new();
    db.load_font_data(bytes.clone());
    let family = db.faces().next().and_then(|f| f.families.first().map(|(n, _)| n.clone()))?;
    Some(Face::Outline { family, file: Some(Arc::new(bytes)) })
}

fn database_of(file: &Option<Arc<Vec<u8>>>) -> Arc<fontdb::Database> {
    static LAST: Mutex<Option<(Arc<Vec<u8>>, Arc<fontdb::Database>)>> = Mutex::new(None);
    let Some(bytes) = file else { return shared().clone() };
    if let Ok(mut last) = LAST.lock() {
        if let Some((b, db)) = last.as_ref()
            && Arc::ptr_eq(b, bytes)
        {
            return db.clone();
        }
        let mut db = fontdb::Database::new();
        db.load_font_data(bytes.as_ref().clone());
        let db = Arc::new(db);
        *last = Some((bytes.clone(), db.clone()));
        return db;
    }
    shared().clone()
}

// ---------- The pixels of text ----------

/// How much of each pixel the text covers, 0 to 255, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub width: i32,
    pub height: i32,
    pub cover: Vec<u8>,
    /// A bitmap font's characters: the left, top and size of each one's square (for text written as PRINT does).
    pub boxes: Vec<(i32, i32, i32)>,
}

impl Bitmap {
    fn blank(width: i32, height: i32) -> Bitmap {
        let (width, height) = (width.max(1), height.max(1));
        Bitmap { width, height, cover: vec![0; (width * height) as usize], boxes: Vec::new() }
    }

    pub fn at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= self.width || y >= self.height { 0 } else { self.cover[(y * self.width + x) as usize] }
    }

    fn set(&mut self, x: i32, y: i32, v: u8) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            let i = (y * self.width + x) as usize;
            self.cover[i] = self.cover[i].max(v);
        }
    }
}

/// Text laid out: its pixels, the height of a line, and where the caret is (left, top and height of it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub bitmap: Bitmap,
    pub line_height: i32,
    pub caret: (i32, i32, i32),
    /// How many lines it came to once wrapped.
    pub lines: usize,
}

/// A line as shown: the characters `start..end` of the text, and whether it ended by itself (a new line or the end
/// of the text) rather than by wrapping at the page's edge.
struct Row {
    start: usize,
    end: usize,
    hard: bool,
}

/// The text set in this font on a page `max_width` pixels wide, with the caret before character number `caret`.
pub fn render(spec: &FontSpec, text: &str, max_width: i32, caret: usize) -> Rendered {
    let max_width = max_width.max(1);
    match &spec.face {
        Face::Bitmap(font) => render_bitmap(spec, *font, text, max_width, caret),
        Face::Outline { family, file } => render_outline(spec, family, file, text, max_width, caret),
    }
}

/// Which row the caret is in.
fn caret_row(rows: &[Row], caret: usize) -> usize {
    rows.iter().position(|r| r.start <= caret && (caret < r.end || (caret == r.end && r.hard))).unwrap_or(rows.len().saturating_sub(1))
}

/// The text's source lines (split at new lines) as `(first character, characters)`.
fn source_lines(text: &str) -> Vec<(usize, Vec<char>)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        out.push((at, chars));
        at += n + 1;
    }
    out
}

fn render_bitmap(spec: &FontSpec, font: BitmapFont, text: &str, max_width: i32, caret: usize) -> Rendered {
    let scale = (spec.fitted(spec.size) / 8).max(1);
    let cell = 8 * scale;
    let columns = ((max_width / cell).max(1)) as usize;
    let mut rows: Vec<Row> = Vec::new();
    let mut chars_of: Vec<Vec<char>> = Vec::new();
    for (first, chars) in source_lines(text) {
        let mut pos = 0;
        loop {
            let end = pos + take_for_line(&chars[pos..], columns);
            let hard = end == chars.len();
            rows.push(Row { start: first + pos, end: first + end, hard });
            let mut shown = chars[pos..end].to_vec();
            if !hard && shown.last() == Some(&' ') {
                shown.pop();
            }
            chars_of.push(shown);
            if hard {
                break;
            }
            pos = end;
        }
    }
    let widest = chars_of.iter().map(Vec::len).max().unwrap_or(0).max(1) as i32;
    let mut bitmap = Bitmap::blank(widest * cell, rows.len() as i32 * cell);
    for (r, chars) in chars_of.iter().enumerate() {
        let top = r as i32 * cell;
        for (c, &ch) in chars.iter().enumerate() {
            bitmap.boxes.push((c as i32 * cell, top, cell));
            let glyph = font.glyph(ch);
            for (gy, bits) in glyph.iter().enumerate() {
                // Italic leans each row over, the higher ones further.
                let lean = if spec.italic { ((7 - gy as i32) / 3) * scale } else { 0 };
                for gx in 0..8 {
                    if bits & (0x80 >> gx) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let (x, y) = (c as i32 * cell + gx * scale + sx + lean, top + gy as i32 * scale + sy);
                                bitmap.set(x, y, 255);
                                if spec.bold {
                                    bitmap.set(x + scale, y, 255);
                                }
                            }
                        }
                    }
                }
            }
        }
        if spec.underline && !chars.is_empty() {
            for x in 0..chars.len() as i32 * cell {
                for sy in 0..scale {
                    bitmap.set(x, top + 7 * scale + sy, 255);
                }
            }
        }
    }
    let row = caret_row(&rows, caret);
    let col = caret.saturating_sub(rows[row].start).min(chars_of[row].len());
    Rendered { bitmap, line_height: cell, caret: (col as i32 * cell, row as i32 * cell, cell), lines: rows.len() }
}

/// How many characters of `rest` go on a line that has room for `fit` of them: the whole of it if it fits, else up to
/// and including the last space that is within reach (the space stays at the end of its line), else, for a single word
/// wider than the line, as many as fit.
fn take_for_line(rest: &[char], fit: usize) -> usize {
    if rest.len() <= fit {
        return rest.len();
    }
    if rest[fit] == ' ' {
        return fit + 1;
    }
    match rest[..fit].iter().rposition(|&c| c == ' ') {
        Some(s) => s + 1,
        None => fit,
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Which of bold and italic the family really has; the rest are made by hand.
struct Looks {
    db: Arc<fontdb::Database>,
    real_bold: bool,
    real_italic: bool,
}

fn looks_of(family: &str, file: &Option<Arc<Vec<u8>>>) -> Looks {
    let db = database_of(file);
    let has = |weight: fontdb::Weight, style: fontdb::Style| {
        let query = fontdb::Query { families: &[fontdb::Family::Name(family)], weight, stretch: fontdb::Stretch::Normal, style };
        db.query(&query).and_then(|id| db.face(id)).is_some_and(|f| (weight != fontdb::Weight::BOLD || f.weight.0 >= 600) && (style == fontdb::Style::Normal || f.style != fontdb::Style::Normal))
    };
    let real_bold = has(fontdb::Weight::BOLD, fontdb::Style::Normal);
    let real_italic = has(fontdb::Weight::NORMAL, fontdb::Style::Italic);
    Looks { db, real_bold, real_italic }
}

struct Setting<'a> {
    spec: &'a FontSpec,
    family: &'a str,
    looks: &'a Looks,
}

impl Setting<'_> {
    fn baseline(&self) -> i32 {
        (f64::from(self.spec.size) * 0.95).round() as i32
    }

    fn line_height(&self) -> i32 {
        ((f64::from(self.spec.size) * 1.25).round() as i32).max(self.spec.size + 1)
    }

    fn tree(&self, text: &str, width: i32) -> Option<resvg::usvg::Tree> {
        let weight = if self.spec.bold && self.looks.real_bold { "bold" } else { "normal" };
        let style = if self.spec.italic && self.looks.real_italic { "italic" } else { "normal" };
        let underline = if self.spec.underline { " text-decoration=\"underline\"" } else { "" };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{h}\"><text x=\"0\" y=\"{y}\" font-family=\"'{family}'\" font-size=\"{size}\" font-weight=\"{weight}\" font-style=\"{style}\"{underline} xml:space=\"preserve\" fill=\"black\">{text}</text></svg>",
            h = self.line_height(),
            y = self.baseline(),
            family = self.family.replace('\'', ""),
            size = self.spec.size,
            text = escape(text)
        );
        let options = resvg::usvg::Options { fontdb: self.looks.db.clone(), ..resvg::usvg::Options::default() };
        resvg::usvg::Tree::from_str(&svg, &options).ok()
    }

    /// How far along the line the text reaches, with its last letter's own width: the right edge of the text followed
    /// by a bar, less the bar's.
    fn advance(&self, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let right = |s: &str| {
            let width = (s.chars().count() as i32 + 2) * self.spec.size * 2 + 64;
            self.tree(s, width).map_or(0.0, |t| t.root().bounding_box().right())
        };
        (right(&format!("{text}|")) - right("|")).round() as i32
    }

    fn rows(&self, text: &str, max_width: i32) -> Vec<Row> {
        let mut rows = Vec::new();
        for (first, chars) in source_lines(text) {
            let mut pos = 0;
            loop {
                let rest = &chars[pos..];
                let whole: String = rest.iter().collect();
                if rest.is_empty() || self.advance(&whole) <= max_width {
                    rows.push(Row { start: first + pos, end: first + chars.len(), hard: true });
                    break;
                }
                // The most letters that still fit, at least one so that the text always moves on.
                let (mut lo, mut hi) = (1usize, rest.len() - 1);
                while lo < hi {
                    let mid = (lo + hi).div_ceil(2);
                    let part: String = rest[..mid].iter().collect();
                    if self.advance(&part) <= max_width {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                }
                let take = take_for_line(rest, lo);
                rows.push(Row { start: first + pos, end: first + pos + take, hard: false });
                pos += take;
            }
        }
        rows
    }
}

fn render_outline(spec: &FontSpec, family: &str, file: &Option<Arc<Vec<u8>>>, text: &str, max_width: i32, caret: usize) -> Rendered {
    let looks = looks_of(family, file);
    let set = Setting { spec, family, looks: &looks };
    let rows = set.rows(text, max_width);
    let chars: Vec<char> = text.chars().collect();
    let line_h = set.line_height();
    let mut bitmap = Bitmap::blank(max_width, rows.len() as i32 * line_h);
    for (r, row) in rows.iter().enumerate() {
        let line: String = chars[row.start..row.end].iter().collect::<String>().trim_end().to_string();
        if line.trim().is_empty() && !spec.underline {
            continue;
        }
        let Some(tree) = set.tree(&line, max_width) else { continue };
        let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(max_width as u32, line_h as u32) else { continue };
        resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
        let top = r as i32 * line_h;
        let baseline = set.baseline();
        for y in 0..line_h {
            // Letters the font has no italic for are leant over by hand, about the baseline.
            let lean = if spec.italic && !looks.real_italic { (f64::from(baseline - y) * 0.2).round() as i32 } else { 0 };
            for x in 0..max_width {
                let a = pixmap.pixels()[(y * max_width + x) as usize].alpha();
                if a > 0 {
                    bitmap.set(x + lean, top + y, a);
                    if spec.bold && !looks.real_bold {
                        bitmap.set(x + lean + (spec.size / 16).max(1), top + y, a);
                    }
                }
            }
        }
    }
    let row = caret_row(&rows, caret);
    let before: String = chars[rows[row].start..caret.clamp(rows[row].start, rows[row].end)].iter().collect();
    let x = set.advance(&before).min(max_width);
    Rendered { bitmap, line_height: line_h, caret: (x, row as i32 * line_h, line_h), lines: rows.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spectrum(size: i32) -> FontSpec {
        FontSpec { size, ..FontSpec::default() }
    }

    fn hack(size: i32) -> FontSpec {
        FontSpec { face: Face::Outline { family: "Hack".into(), file: None }, size, ..FontSpec::default() }
    }

    fn ink(r: &Rendered) -> usize {
        r.bitmap.cover.iter().filter(|&&c| c > 0).count()
    }

    #[test]
    fn bitmap_letters_are_the_roms_own_pixels_at_whole_multiples() {
        let r = render(&spectrum(8), "A", 100, 1);
        let glyph = crate::zx_screen::glyph('A');
        for (y, bits) in glyph.iter().enumerate() {
            for x in 0..8 {
                assert_eq!(r.bitmap.at(x, y as i32) == 255, bits & (0x80 >> x) != 0, "{x},{y}");
            }
        }
        assert_eq!(r.caret, (8, 0, 8));
        let big = render(&spectrum(24), "A", 100, 0);
        assert_eq!((big.bitmap.width, big.bitmap.height), (24, 24));
        for y in 0..24 {
            for x in 0..24 {
                assert_eq!(big.bitmap.at(x, y), r.bitmap.at(x / 3, y / 3), "three times the size, pixel for pixel");
            }
        }
        assert_eq!(spectrum(8).fitted(13), 8, "only whole multiples");
        assert_eq!(spectrum(8).fitted(30), 24);
    }

    #[test]
    fn bitmap_text_wraps_at_the_page_s_edge_and_starts_lines_at_new_lines() {
        // 20 pixels is two letters wide.
        let r = render(&spectrum(8), "ABCDE\nF", 20, 5);
        assert_eq!(r.lines, 4, "AB, CD, E, F");
        assert_eq!(r.bitmap.height, 32);
        assert_eq!(render(&spectrum(8), "ABC", 20, 1).caret, (8, 0, 8));
        assert_eq!(render(&spectrum(8), "ABC", 20, 3).caret, (8, 8, 8), "after the last letter of a full row the caret is on the next");
        assert_eq!(render(&spectrum(8), "AB\n", 100, 3).caret, (0, 8, 8), "and after a new line");
    }

    #[test]
    fn a_sentence_wraps_between_words_and_only_a_word_wider_than_the_line_breaks() {
        // Six letters across.
        let r = render(&spectrum(8), "ab cdef gh", 48, 0);
        assert_eq!(r.lines, 3, "ab / cdef / gh");
        let row = |r: &Rendered, n: i32| -> Vec<u8> { (0..48).map(|x| r.bitmap.at(x, n * 8 + 3)).collect() };
        let alone = render(&spectrum(8), "cdef", 48, 0);
        assert_eq!(row(&r, 1), row(&alone, 0), "the second line starts with the word, not a space");
        // A word of eight letters has to be broken, and the rest goes on.
        let long = render(&spectrum(8), "abcdefghij kl", 48, 0);
        assert_eq!(long.lines, 3, "abcdef / ghij / kl");
        let outline = render(&hack(16), "Hello Hello Hello", 80, 0);
        let first = render(&hack(16), "Hello", 80, 0);
        assert!(outline.lines >= 2);
        let top = |r: &Rendered| -> Vec<u8> { (0..r.line_height).flat_map(|y| (0..80).map(move |x| (x, y))).map(|(x, y)| r.bitmap.at(x, y)).collect() };
        assert_eq!(top(&outline), top(&first), "the first outline line is a whole word");
        let giant = render(&hack(16), "Supercalifragilisticexpialidocious", 80, 0);
        assert!(giant.lines >= 2, "a word wider than the line still breaks");
    }

    #[test]
    fn bold_italic_and_underline_change_the_pixels() {
        let plain = render(&spectrum(8), "Hi", 100, 0);
        let bold = render(&FontSpec { bold: true, ..spectrum(8) }, "Hi", 100, 0);
        let italic = render(&FontSpec { italic: true, ..spectrum(8) }, "Hi", 100, 0);
        let under = render(&FontSpec { underline: true, ..spectrum(8) }, "Hi", 100, 0);
        assert!(ink(&bold) > ink(&plain));
        assert_ne!(italic.bitmap, plain.bitmap);
        assert_eq!(ink(&italic), ink(&plain), "leaning moves pixels without adding any");
        assert!((0..16).all(|x| under.bitmap.at(x, 7) == 255), "the line under the letters");
    }

    #[test]
    fn outline_text_is_drawn_at_its_size_and_wraps() {
        let r = render(&hack(16), "Hello", 400, 5);
        assert!(ink(&r) > 40, "letters were drawn");
        assert!(r.bitmap.cover.contains(&255) && r.bitmap.cover.iter().any(|&c| c > 0 && c < 255), "with soft edges, for the painter to cut or blend");
        assert!(r.caret.0 > 20 && r.caret.0 < 80, "the caret follows the letters: {:?}", r.caret);
        let wide = render(&hack(16), "Hello Hello Hello", 400, 0);
        let narrow = render(&hack(16), "Hello Hello Hello", 60, 0);
        assert_eq!(wide.lines, 1);
        assert!(narrow.lines >= 3, "{}", narrow.lines);
        let bigger = render(&hack(32), "Hello", 400, 0);
        assert!(ink(&bigger) > 3 * ink(&r));
    }

    #[test]
    fn outline_bold_and_italic_come_even_when_the_font_has_none() {
        let plain = render(&hack(24), "Hi", 200, 0);
        let bold = render(&FontSpec { bold: true, ..hack(24) }, "Hi", 200, 0);
        let italic = render(&FontSpec { italic: true, ..hack(24) }, "Hi", 200, 0);
        assert!(ink(&bold) > ink(&plain));
        assert_ne!(italic.bitmap, plain.bitmap);
    }

    #[test]
    fn the_list_has_the_bitmap_font_first_and_limoniters_own_after_it() {
        let list = font_list();
        assert_eq!(list[0], Face::Bitmap(BitmapFont::Spectrum));
        assert!(list.iter().any(|f| matches!(f, Face::Outline { family, .. } if family == "Hack")));
        assert!(face_from_file(b"not a font".to_vec()).is_none());
    }
}
