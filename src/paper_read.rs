//! Reading a listing printed by the machine itself, from a picture of the page: the ZX Printer's and the
//! Alphacom's, other printers that print the machine's own letters, and photos of the screen. The characters are
//! the machine's font on a fixed grid, so each cell is matched against the font rather than read by a general
//! reader.
//!
//! The steps: the paper is evened out (scans are uneven, faint and yellowed); box lines are taken away; the text's
//! slant is found from how sharp its rows (and, in a column of short lines, its columns) become; the columns'
//! pitch from where the cells' edges are emptiest and how the ink repeats, chosen by how well the font fits; the
//! rows from the gaps between them, with a pitch fitted across them; the printer's
//! dot size (across and down) and the print's blur are those that explain the ink best; and each cell is compared
//! with every letter of the font, sampled at the centre of each of the font's dots. At a scan's resolution a
//! printer's dot is only a pixel or so, so nothing is turned to black and white before matching: grey levels are
//! compared and a shift of up to a dot is allowed. Black and white is only used to find the rows and where the text
//! starts and ends.
// The Paper tab, which uses these, comes after; until then only the tests do.
#![cfg_attr(not(test), allow(dead_code))]

/// A picture in shades of grey, 0 black to 255 white: what the reader reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grey {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Grey {
    /// From red, green and blue bytes, three a pixel, weighted as the eye sees brightness.
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Grey {
        let count = width as usize * height as usize;
        let mut pixels: Vec<u8> = rgb.as_chunks::<3>().0.iter().take(count).map(|p| ((u32::from(p[0]) * 77 + u32::from(p[1]) * 150 + u32::from(p[2]) * 29 + 128) >> 8) as u8).collect();
        pixels.resize(count, 255);
        Grey { width, height, pixels }
    }

    /// The part inside `[left, top, right, bottom]`, cut to the picture.
    pub fn crop(&self, rect: [u32; 4]) -> Grey {
        let (left, top) = (rect[0].min(self.width), rect[1].min(self.height));
        let (right, bottom) = (rect[2].clamp(left, self.width), rect[3].clamp(top, self.height));
        let mut pixels = Vec::with_capacity(((right - left) * (bottom - top)) as usize);
        for y in top..bottom {
            let start = (y * self.width + left) as usize;
            pixels.extend_from_slice(&self.pixels[start..start + (right - left) as usize]);
        }
        Grey { width: right - left, height: bottom - top, pixels }
    }
}

/// Which machine printed a listing: it gives the font and how many characters a row holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Spectrum,
    C64,
}

impl Machine {
    pub const ALL: [Machine; 2] = [Machine::Spectrum, Machine::C64];

    pub fn name(self) -> &'static str {
        match self {
            Machine::Spectrum => "ZX Spectrum",
            Machine::C64 => "Commodore 64",
        }
    }

    /// How many characters its listings have a row, as its own printer and screen wrap them.
    pub fn columns(self) -> usize {
        match self {
            Machine::Spectrum => 32,
            Machine::C64 => 40,
        }
    }
}

/// One of a font's characters: its code in the machine, the character a listing writes for it, and its dots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub code: u8,
    pub ch: char,
    pub bits: [u8; 8],
    /// A glyph learnt from a printer's own print (see `learn`): how much ink each of its 64 dots had, from 0 to
    /// `LEARNT_TOP` in 255 steps. It stands beside the ROM's glyph of the same character, which stays as a fallback.
    pub learnt: Option<[u8; 64]>,
}

/// A machine's font as the reader matches it: every character that can be told apart, space first.
#[derive(Clone, Debug)]
pub struct Font {
    pub machine: Machine,
    pub glyphs: Vec<Glyph>,
}

impl Font {
    /// The Spectrum's font from its ROM (at 0x3D00, codes 0x20 to 0x7F) and its block graphics (0x81 to 0x8F),
    /// each written as Limoniter's Spectrum listings write it: £ for 0x60, ↑ for 0x5E, © for 0x7F.
    pub fn spectrum() -> Font {
        let set = crate::charset::known("zx-spectrum");
        let rom = rustzx_core::zx::roms::ROM_48K;
        let mut glyphs = Vec::new();
        for code in 0x20u8..=0x8F {
            let bits: [u8; 8] = match code {
                0x20..=0x7F => std::array::from_fn(|row| rom[0x3D00 + usize::from(code - 0x20) * 8 + row]),
                // Block graphics: bit 0 is the top right quarter, bit 1 the top left, bit 2 the bottom right, bit 3
                // the bottom left.
                _ => std::array::from_fn(|row| {
                    let n = code - 0x80;
                    let (right, left) = if row < 4 { (n & 1, n & 2) } else { (n & 4, n & 8) };
                    (if left != 0 { 0xF0 } else { 0 }) | if right != 0 { 0x0F } else { 0 }
                }),
            };
            let Some(ch) = set.entry(0, code).and_then(|e| e.unicode) else {
                continue;
            };
            glyphs.push(Glyph { code, ch, bits, learnt: None });
        }
        Font::without_twins(Machine::Spectrum, glyphs)
    }

    /// The C64's upper case and graphics set, from its 4096-byte character ROM (or the first 2048 bytes of it), as
    /// `crate::c64_chars` reads one. Its screen codes 0 to 127 are written as Limoniter's C64 screen codes are.
    /// Reversed characters aren't read yet.
    pub fn c64(chargen: &[u8]) -> Option<Font> {
        let set = crate::c64_chars::rom_set(chargen, false)?;
        let codes = crate::charset::known("screen-c64");
        let mut glyphs: Vec<Glyph> = Vec::new();
        for code in 0u8..128 {
            let Some(ch) = codes.entry(0, code).and_then(|e| e.unicode) else {
                continue;
            };
            let ch = if ch == '\u{A0}' { ' ' } else { ch };
            glyphs.push(Glyph { code, ch, bits: set[usize::from(code)], learnt: None });
        }
        // Space first, as the reader expects.
        let space = glyphs.iter().position(|g| g.ch == ' ')?;
        let first = glyphs.remove(space);
        glyphs.insert(0, first);
        Some(Font::without_twins(Machine::C64, glyphs))
    }

    /// Keeps the first of any characters that look the same, as no reading could tell them apart.
    fn without_twins(machine: Machine, glyphs: Vec<Glyph>) -> Font {
        let mut kept: Vec<Glyph> = Vec::new();
        for glyph in glyphs {
            if !kept.iter().any(|k| k.bits == glyph.bits) {
                kept.push(glyph);
            }
        }
        Font { machine, glyphs: kept }
    }
}

/// What was read from a box: its printed rows, top to bottom.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub lines: Vec<ReadLine>,
    /// How many characters a row holds, as the grid was fitted.
    pub columns: usize,
    /// The text's slant, in degrees (clockwise is positive).
    pub angle: f32,
    /// The size of a character cell, in pixels across and down.
    pub cell: [f32; 2],
    /// Where the cells were found, so that cells a person has confirmed can be learnt from (`learn`).
    pub grid: Option<Grid>,
}

/// One printed row: its text with the spaces after its last character left off, and each of its cells (one a
/// column, all of them). `rect` is `[left, top, right, bottom]` in the box's pixels.
#[derive(Clone, Debug, Default)]
pub struct ReadLine {
    pub text: String,
    pub chars: Vec<ReadChar>,
    pub rect: [f32; 4],
}

/// One cell: the character read, how sure the reader is (0 to 1), where it is, and the runner-up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadChar {
    pub ch: char,
    pub sure: f32,
    pub rect: [f32; 4],
    pub second: Option<char>,
    /// The characters the cell could be, likeliest first, each with how much worse it fits than the best one: the
    /// logarithm of how many times more of the cell it leaves unexplained (0 for the best). Only the likelier few
    /// are kept (`CHOICES`, `CHOICE_RANGE`); the check of the machine's BASIC (`paper_fix`) weighs them.
    pub choices: Vec<(char, f32)>,
    /// What the reader read here, when the check of the machine's BASIC put another character in its place.
    pub was: Option<char>,
}

/// How many of a cell's likeliest characters are kept, and how much worse than the best (as `choices` counts it)
/// the last may fit. A printer's own glyphs can fit their characters many times worse than the ROM's of others, so
/// the range is wide: the BASIC's check weighs them.
pub const CHOICES: usize = 16;
pub const CHOICE_RANGE: f32 = 8.0;

/// How many choices a cell keeps, and within how much worse (`CHOICES`, `CHOICE_RANGE`; tests can change them).
pub(crate) fn choice_limits() -> (usize, f32) {
    (knob("choices", CHOICES as f32) as usize, knob("choice-range", CHOICE_RANGE))
}

/// A character read less surely than this is a doubt, for a person to check.
pub const DOUBT: f32 = 0.5;

/// A picture with its paper evened out, as an eye would want it: black ink on white, however faint, yellowed or
/// uneven the scan was. For pictures sent to an assistant to read.
pub fn evened_picture(image: &Grey) -> Grey {
    let page = even_out(image);
    Grey { width: image.width, height: image.height, pixels: page.ink.iter().map(|v| (255.0 - v.min(1.0) * 255.0).round() as u8).collect() }
}

/// The most ink a learnt glyph's dot is kept as having (a dot can be a little darker than full ink).
pub const LEARNT_TOP: f32 = 1.6;

/// A setting of the reader. Tests can change them through `LIMONITER_PAPER_KNOBS` (`name=value,…`), to tune the
/// reader against real scans without building it again; otherwise each is as written where it's used.
pub(crate) fn knob(name: &str, default: f32) -> f32 {
    #[cfg(test)]
    {
        static KNOBS: std::sync::OnceLock<Vec<(String, f32)>> = std::sync::OnceLock::new();
        let knobs = KNOBS.get_or_init(|| {
            std::env::var("LIMONITER_PAPER_KNOBS").unwrap_or_default().split(',').filter_map(|pair| pair.split_once('=')).filter_map(|(n, v)| Some((n.trim().to_string(), v.trim().parse().ok()?))).collect()
        });
        if let Some((_, value)) = knobs.iter().find(|(n, _)| n == name) {
            return *value;
        }
    }
    let _ = name;
    default
}

/// Samples a dot, along each direction: shifts are tried in steps of a quarter of a dot.
const Q: usize = 4;

/// The box with its paper evened out: 0 is paper, about 1 is full ink.
struct Page {
    width: usize,
    height: usize,
    ink: Vec<f32>,
}

impl Page {
    /// Ink at a point, between pixel centres; nothing outside the picture.
    fn at(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (ax, ay) = (fx - x0, fy - y0);
        let get = |x: f32, y: f32| -> f32 {
            if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
                return 0.0;
            }
            self.ink[y as usize * self.width + x as usize]
        };
        let top = get(x0, y0) * (1.0 - ax) + get(x0 + 1.0, y0) * ax;
        let bottom = get(x0, y0 + 1.0) * (1.0 - ax) + get(x0 + 1.0, y0 + 1.0) * ax;
        top * (1.0 - ay) + bottom * ay
    }
}

/// The value at a fraction (0 to 1) of the way through some values, after sorting them.
fn percentile(values: &mut [f32], fraction: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let at = ((values.len() - 1) as f32 * fraction).round() as usize;
    values.select_nth_unstable_by(at, f32::total_cmp);
    values[at]
}

/// A value for each block of a grid, spread smoothly over every pixel by bilinear interpolation.
fn spread(blocks: &[f32], across: usize, down: usize, size: usize, width: usize, height: usize) -> Vec<f32> {
    let mut out = vec![0.0; width * height];
    for y in 0..height {
        let fy = ((y as f32 + 0.5) / size as f32 - 0.5).clamp(0.0, (down - 1) as f32);
        let (y0, ay) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(down - 1);
        for x in 0..width {
            let fx = ((x as f32 + 0.5) / size as f32 - 0.5).clamp(0.0, (across - 1) as f32);
            let (x0, ax) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(across - 1);
            let top = blocks[y0 * across + x0] * (1.0 - ax) + blocks[y0 * across + x1] * ax;
            let bottom = blocks[y1 * across + x0] * (1.0 - ax) + blocks[y1 * across + x1] * ax;
            out[y * width + x] = top * (1.0 - ay) + bottom * ay;
        }
    }
    out
}

/// A value for each block of the picture, from the pixels in it.
fn by_blocks(width: usize, height: usize, size: usize, f: impl Fn(&mut Vec<f32>) -> f32, values: &[f32]) -> (Vec<f32>, usize, usize) {
    let (across, down) = (width.div_ceil(size).max(1), height.div_ceil(size).max(1));
    let mut blocks = vec![0.0; across * down];
    let mut buffer = Vec::with_capacity(size * size);
    for by in 0..down {
        for bx in 0..across {
            buffer.clear();
            for y in by * size..((by + 1) * size).min(height) {
                buffer.extend_from_slice(&values[y * width + bx * size..y * width + ((bx + 1) * size).min(width)]);
            }
            blocks[by * across + bx] = f(&mut buffer);
        }
    }
    (blocks, across, down)
}

/// The paper's brightness found block by block (the brighter part of each block), lifted where a block is all
/// ink, and taken away; then the ink scaled by how dark it is nearby, so faint stretches read like dark ones.
fn even_out(image: &Grey) -> Page {
    let (width, height) = (image.width as usize, image.height as usize);
    let grey: Vec<f32> = image.pixels.iter().map(|&p| f32::from(p)).collect();
    let size = 24;
    let (blocks, across, down) = by_blocks(width, height, size, |b| percentile(b, knob("paper", 0.8)), &grey);
    // A block covered by ink (a box line, a dark patch) takes the paper of its brightest neighbour.
    let lifted: Vec<f32> = (0..across * down)
        .map(|i| {
            let (bx, by) = (i % across, i / across);
            let mut most = blocks[i];
            for ny in by.saturating_sub(1)..=(by + 1).min(down - 1) {
                for nx in bx.saturating_sub(1)..=(bx + 1).min(across - 1) {
                    most = most.max(blocks[ny * across + nx]);
                }
            }
            0.5 * (most + blocks[i])
        })
        .collect();
    let paper = spread(&lifted, across, down, size, width, height);
    let dark: Vec<f32> = grey.iter().zip(&paper).map(|(g, p)| (p - g).max(0.0)).collect();
    // How dark the ink is: overall, then nearby where there's enough ink to say.
    let mut all = dark.clone();
    let overall = percentile(&mut all, 0.97).max(24.0);
    let size = 48;
    let (levels, across, down) = by_blocks(
        width,
        height,
        size,
        |b| {
            let inked = b.iter().filter(|&&d| d > 0.4 * overall).count();
            if inked * 20 < b.len() { overall } else { percentile(b, 0.97).clamp(0.45 * overall, 1.3 * overall) }
        },
        &dark,
    );
    let level = spread(&levels, across, down, size, width, height);
    let ink = dark.iter().zip(&level).map(|(d, l)| (d / l).min(1.6)).collect();
    Page { width, height, ink }
}

/// Ink taken as black and white, with long straight runs (a box's lines, which are longer than any character
/// can make) taken out of both it and the page.
fn binary_without_lines(page: &mut Page, cell_guess: f32) -> Vec<bool> {
    let (width, height) = (page.width, page.height);
    let threshold = knob("black", 0.45);
    let mut on: Vec<bool> = page.ink.iter().map(|&v| v > threshold).collect();
    let mut line = vec![false; width * height];
    let across = (3.0 * cell_guess).max(24.0) as usize;
    let down = (4.0 * cell_guess).max(30.0) as usize;
    for y in 0..height {
        let mut x = 0;
        while x < width {
            if on[y * width + x] {
                let start = x;
                while x < width && on[y * width + x] {
                    x += 1;
                }
                if x - start >= across {
                    (start..x).for_each(|i| line[y * width + i] = true);
                }
            }
            x += 1;
        }
    }
    for x in 0..width {
        let mut y = 0;
        while y < height {
            if on[y * width + x] {
                let start = y;
                while y < height && on[y * width + x] {
                    y += 1;
                }
                if y - start >= down {
                    (start..y).for_each(|i| line[i * width + x] = true);
                }
            }
            y += 1;
        }
    }
    // A line's soft edges go with it.
    let mut wide = line.clone();
    for y in 0..height {
        for x in 0..width {
            if line[y * width + x] {
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-2, 0), (2, 0), (0, -2), (0, 2)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < width && (ny as usize) < height && page.ink[ny as usize * width + nx as usize] > 0.2 {
                        wide[ny as usize * width + nx as usize] = true;
                    }
                }
            }
        }
    }
    for i in 0..width * height {
        if wide[i] {
            on[i] = false;
            page.ink[i] = 0.0;
        }
    }
    on
}

/// How sharp the rows are with the text turned by an angle: the sum of the squared counts of ink across.
fn row_sharpness(points: &[(f32, f32)], angle: f32, height: usize) -> f32 {
    let (sin, cos) = angle.to_radians().sin_cos();
    let reach = points.iter().map(|p| p.0.abs()).fold(0.0, f32::max) * sin.abs() + 2.0;
    let offset = reach.ceil();
    let mut bins = vec![0.0f32; height + 2 * offset as usize + 4];
    for &(x, y) in points {
        let v = -x * sin + y * cos + offset;
        let (at, part) = (v.floor(), v - v.floor());
        let at = at.max(0.0) as usize;
        if at + 1 < bins.len() {
            bins[at] += 1.0 - part;
            bins[at + 1] += part;
        }
    }
    bins.iter().map(|b| b * b).sum()
}

/// Adds a point of ink to a profile at `at` (in bins), spread as a small bell, so that how sharp a profile is
/// doesn't depend on where in its bins the points happen to fall (at no slant every pixel's centre falls half way
/// between two bins).
fn splat(bins: &mut [f32], at: f32) {
    const SPREAD: [f32; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];
    let base = at.floor();
    for d in SPREAD {
        let bin = base + d;
        if bin < 0.0 || bin as usize >= bins.len() {
            continue;
        }
        let distance = bin + 0.5 - at;
        bins[bin as usize] += (-distance * distance / (2.0 * 0.7 * 0.7)).exp();
    }
}

/// How sharp the columns are with the text turned by an angle: the sum of the squared counts of ink down. A fixed
/// pitch lines a listing's characters up in columns, and a column of a listing is taller than it's wide, so its
/// columns say more about a small slant than its rows do when the rows are short.
fn column_sharpness(points: &[(f32, f32)], angle: f32, width: usize) -> f32 {
    let (sin, cos) = angle.to_radians().sin_cos();
    let reach = points.iter().map(|p| p.1.abs()).fold(0.0, f32::max) * sin.abs() + 2.0;
    let offset = reach.ceil();
    let mut bins = vec![0.0f32; width + 2 * offset as usize + 4];
    for &(x, y) in points {
        splat(&mut bins, x * cos + y * sin + offset);
    }
    bins.iter().map(|b| b * b).sum()
}

/// The text's slant, within three degrees: where its rows, and its columns, are sharpest (each as a share of its
/// sharpest, so neither counts for more because there's more of it).
fn slant(on: &[bool], width: usize, height: usize) -> f32 {
    let points: Vec<(f32, f32)> = (0..width * height).filter(|&i| on[i]).map(|i| ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5)).collect();
    if points.len() < 20 {
        return 0.0;
    }
    // A small slant moves a row's far end by its length, and a column's foot by its height: where the text is much
    // taller than its rows are long (a column of short lines), its columns say more about the slant than its rows.
    let (x_low, x_high) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (y_low, y_high) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let tall = (y_high - y_low) / (x_high - x_low).max(1.0);
    let columns = if tall >= knob("slant-tall", 2.5) { knob("slant-columns", 1.0) * tall.min(4.0) } else { 0.0 };
    let best = |from: f32, to: f32, step: f32| -> f32 {
        let mut angles = Vec::new();
        let mut angle = from;
        while angle <= to + 1e-4 {
            angles.push(angle);
            angle += step;
        }
        let rows: Vec<f32> = angles.iter().map(|&a| row_sharpness(&points, a, height)).collect();
        let cols: Vec<f32> = if columns > 0.0 { angles.iter().map(|&a| column_sharpness(&points, a, width)).collect() } else { vec![0.0; angles.len()] };
        let (top_r, top_c) = (rows.iter().cloned().fold(f32::MIN, f32::max).max(1e-6), cols.iter().cloned().fold(f32::MIN, f32::max).max(1e-6));
        let (low_r, low_c) = (rows.iter().cloned().fold(f32::MAX, f32::min), cols.iter().cloned().fold(f32::MAX, f32::min));
        // Each as how many times sharper it is than at the worst angle tried, so a measure that hardly changes (short
        // rows, a few columns) counts for little; or (mode 1) as how far it is from its worst to its best.
        let log = knob("slant-mode", 2.0) > 1.5;
        let score = |k: usize| {
            if log {
                (rows[k].max(1e-6) / low_r.max(1e-6)).ln() + if columns > 0.0 { columns * (cols[k].max(1e-6) / low_c.max(1e-6)).ln() } else { 0.0 }
            } else {
                (rows[k] - low_r) / (top_r - low_r).max(1e-6) + columns * (cols[k] - low_c) / (top_c - low_c).max(1e-6)
            }
        };
        (0..angles.len()).max_by(|a, b| score(*a).total_cmp(&score(*b))).map_or(0.0, |k| angles[k])
    };
    let rough = best(-3.0, 3.0, 0.1);
    best(rough - 0.1, rough + 0.1, 0.01)
}

/// Where the grid of character cells lies, in the text's own frame (turned by the slant): `u` across, `v` down.
/// A printer's dots needn't be an eighth of its cell: some print the font's eight dots narrower or wider than the
/// pitch from one character to the next, and taller or shorter than they're wide, so the dots' spacing is kept
/// apart from the cells', and each glyph is placed by its middle.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grid {
    sin: f32,
    cos: f32,
    columns: usize,
    /// From one of a glyph's dots to the next, across and down.
    dot: [f32; 2],
    rows: Vec<RowPlace>,
    /// The print's blur the reading found (see `template`), so the box can be read again as it was.
    #[serde(default = "usual_blur")]
    blur: [f32; 2],
}

fn usual_blur() -> [f32; 2] {
    [0.3, 0.2]
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct RowPlace {
    /// Where the middle of the row's first cell is across, and the pitch from one cell to the next.
    first: f32,
    pitch: f32,
    /// Where the middle of the row's glyphs is down: between their fourth and fifth rows of dots.
    middle: f32,
}

impl Grid {
    fn to_picture(&self, u: f32, v: f32) -> (f32, f32) {
        (u * self.cos - v * self.sin, u * self.sin + v * self.cos)
    }

    /// A cell's corners in the picture, as `[left, top, right, bottom]`.
    fn cell_rect(&self, row: usize, column: usize) -> [f32; 4] {
        let place = self.rows[row];
        let middle = place.first + column as f32 * place.pitch;
        let (u0, u1) = (middle - place.pitch / 2.0, middle + place.pitch / 2.0);
        let (v0, v1) = (place.middle - 4.0 * self.dot[1], place.middle + 4.0 * self.dot[1]);
        let corners = [self.to_picture(u0, v0), self.to_picture(u1, v0), self.to_picture(u0, v1), self.to_picture(u1, v1)];
        [
            corners.iter().map(|c| c.0).fold(f32::MAX, f32::min),
            corners.iter().map(|c| c.1).fold(f32::MAX, f32::min),
            corners.iter().map(|c| c.0).fold(f32::MIN, f32::max),
            corners.iter().map(|c| c.1).fold(f32::MIN, f32::max),
        ]
    }
}

/// How much ink lies along a direction, in bins of a pixel: across the text (`across` true) or down it.
fn profile(page: &Page, on: &[bool], sin: f32, cos: f32, across: bool, from: f32, length: usize, within: Option<(f32, f32)>) -> Vec<f32> {
    let mut bins = vec![0.0f32; length + 2];
    for y in 0..page.height {
        for x in 0..page.width {
            let i = y * page.width + x;
            if !on[i] && page.ink[i] < 0.2 {
                continue;
            }
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (u, v) = (px * cos + py * sin, -px * sin + py * cos);
            if let Some((low, high)) = within
                && (v < low || v > high)
            {
                continue;
            }
            let at = if across { u } else { v } - from;
            if at < 0.0 {
                continue;
            }
            let (bin, part) = (at.floor() as usize, at - at.floor());
            if bin + 1 < bins.len() {
                let weight = page.ink[i].min(1.0);
                bins[bin] += weight * (1.0 - part);
                bins[bin + 1] += weight * part;
            }
        }
    }
    bins
}

/// The strength and phase of a period in a profile: how strongly the profile repeats every `period` bins, and
/// where (in bins, from 0 to the period) its repeats peak.
fn fourier(profile: &[f32], period: f32) -> (f32, f32) {
    let (mut re, mut im) = (0.0f32, 0.0f32);
    for (i, &p) in profile.iter().enumerate() {
        let angle = std::f32::consts::TAU * (i as f32 + 0.5) / period;
        re += p * angle.cos();
        im += p * angle.sin();
    }
    let phase = im.atan2(re).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * period;
    ((re * re + im * im).sqrt(), phase)
}

/// The period at which a profile repeats most strongly, between two lengths.
fn best_period(profile: &[f32], low: f32, high: f32) -> (f32, f32) {
    let mean = profile.iter().sum::<f32>() / profile.len().max(1) as f32;
    let centred: Vec<f32> = profile.iter().map(|p| p - mean).collect();
    let mut best = (0.0, low, 0.0);
    let steps = 400;
    for k in 0..=steps {
        let period = low * (high / low).powf(k as f32 / steps as f32);
        let (strength, phase) = fourier(&centred, period);
        if strength > best.0 {
            best = (strength, period, phase);
        }
    }
    // Then finer, around the best.
    let (mut strength, mut period, mut phase) = best;
    let step = period * ((high / low).ln() / steps as f32);
    for k in -20..=20 {
        let p = best.1 + step * k as f32 / 10.0;
        let (s, ph) = fourier(&centred, p);
        if s > strength {
            (strength, period, phase) = (s, p, ph);
        }
    }
    (period, phase)
}

/// A glyph as the print shows it: its dots spread by the print's blur, `blur` being how much of a dot's ink
/// reaches the dots beside it across and above and below it.
fn template(bits: &[u8; 8], blur: [f32; 2]) -> [f32; 64] {
    let dot = |r: i32, c: i32| -> f32 {
        if (0..8).contains(&r) && (0..8).contains(&c) && bits[r as usize] & (0x80 >> c) != 0 { 1.0 } else { 0.0 }
    };
    std::array::from_fn(|k| {
        let (r, c) = ((k / 8) as i32, (k % 8) as i32);
        let mut sum = 0.0;
        for dr in -1..=1i32 {
            for dc in -1..=1i32 {
                let weight = if dr == 0 { 1.0 } else { blur[1] } * if dc == 0 { 1.0 } else { blur[0] };
                sum += weight * dot(r - dr, c - dc);
            }
        }
        sum.min(1.0)
    })
}

/// The templates of a font, with their sums for quick fitting, and how rare each character is in a listing.
struct Templates {
    dots: Vec<[f32; 64]>,
    sum: Vec<f32>,
    squares: Vec<f32>,
    rarity: Vec<f32>,
    /// How faint and how strong the ink may be taken to be, and how dark the paper, in a cell.
    strength: (f32, f32),
    paper: (f32, f32),
}

impl Templates {
    fn new(font: &Font, blur: [f32; 2]) -> Templates {
        let dots: Vec<[f32; 64]> = font.glyphs.iter().map(|g| g.learnt.map_or_else(|| template(&g.bits, blur), |bytes| bytes.map(|b| f32::from(b) / 255.0 * LEARNT_TOP))).collect();
        let sum = dots.iter().map(|t| t.iter().sum()).collect();
        let squares = dots.iter().map(|t| t.iter().map(|v| v * v).sum()).collect();
        let rarity = font.glyphs.iter().map(|g| rarity(g.ch)).collect();
        Templates { dots, sum, squares, rarity, strength: (knob("faintest", 0.5), knob("strongest", 1.8)), paper: (knob("paper-low", -0.1), knob("paper-high", 0.3)) }
    }
}

/// How unlikely a character is in a BASIC listing, as a cost: letters, digits and BASIC's own signs cost nothing,
/// signs that turn up now and then a little, and the rest (block graphics, `~`, `|`) more. A cell that matches a
/// rare character only a little better than a common one reads as the common one, and is marked unsure.
fn rarity(ch: char) -> f32 {
    if ch.is_ascii_alphanumeric() || " \"$,;:()=+-*/.<>".contains(ch) {
        0.0
    } else if "!#%&'?@[]_£↑©^".contains(ch) {
        10f32.ln()
    } else {
        100f32.ln()
    }
}

/// A cell's ink sampled every quarter of a dot round its middle, each sample the ink over a dot's area.
struct CellSamples {
    values: Vec<f32>,
}

/// How far, in dots, the samples go past a cell's dots, for the shifts.
const PAD: usize = 1;
const SIDE: usize = (8 + 2 * PAD) * Q;

impl CellSamples {
    fn new(page: &Page, grid: &Grid, row: usize, column: usize) -> CellSamples {
        let place = grid.rows[row];
        let [sx, sy] = grid.dot;
        let middle = place.first + column as f32 * place.pitch;
        let mut values = vec![0.0; SIDE * SIDE];
        for a in 0..SIDE {
            let v = place.middle + (a as f32 / Q as f32 - PAD as f32 - 3.5) * sy;
            for b in 0..SIDE {
                let u = middle + (b as f32 / Q as f32 - PAD as f32 - 3.5) * sx;
                let mut sum = 0.0;
                for (du, dv) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                    let (x, y) = grid.to_picture(u + du * sx, v + dv * sy);
                    sum += page.at(x, y);
                }
                values[a * SIDE + b] = sum * 0.25;
            }
        }
        CellSamples { values }
    }

    /// The cell's 64 dots, shifted by quarters of a dot.
    fn dots(&self, shift: (i32, i32)) -> [f32; 64] {
        std::array::from_fn(|k| {
            let (r, c) = (k / 8, k % 8);
            let a = ((r + PAD) * Q) as i32 + shift.1;
            let b = ((c + PAD) * Q) as i32 + shift.0;
            self.values[a as usize * SIDE + b as usize]
        })
    }
}

/// How a cell was matched by one glyph: the misfit left, and the shift that left least.
#[derive(Clone, Copy, Debug)]
struct Fit {
    misfit: f32,
    shift: (i32, i32),
}

/// The least misfit of a template to samples, the ink's strength and the paper's level kept within reason.
fn fit(samples: &[f32; 64], sum_s: f32, squares_s: f32, t: &[f32; 64], sum_t: f32, squares_t: f32, bounds: &Templates) -> f32 {
    let n = 64.0;
    let dot: f32 = samples.iter().zip(t).map(|(s, t)| s * t).sum();
    let variance_t = squares_t - sum_t * sum_t / n;
    let mut strength = if variance_t > 1e-6 { (dot - sum_s * sum_t / n) / variance_t } else { 0.0 };
    if sum_t > 0.0 {
        strength = strength.clamp(bounds.strength.0, bounds.strength.1);
    }
    let paper = ((sum_s - strength * sum_t) / n).clamp(bounds.paper.0, bounds.paper.1);
    let misfit = squares_s + strength * strength * squares_t + n * paper * paper - 2.0 * strength * dot - 2.0 * paper * sum_s + 2.0 * strength * paper * sum_t;
    misfit.max(0.0)
}

/// The best fit of every glyph to a cell, over shifts of up to `reach` quarters of a dot each way, in steps.
fn match_cell(samples: &CellSamples, templates: &Templates, reach: i32, step: i32) -> Vec<Fit> {
    let mut fits = vec![Fit { misfit: f32::MAX, shift: (0, 0) }; templates.dots.len()];
    let reach = reach.min((PAD * Q) as i32);
    let mut dy = -reach;
    while dy <= reach {
        let mut dx = -reach;
        while dx <= reach {
            let s = samples.dots((dx, dy));
            let sum_s: f32 = s.iter().sum();
            let squares_s: f32 = s.iter().map(|v| v * v).sum();
            for (g, fitted) in fits.iter_mut().enumerate() {
                let misfit = fit(&s, sum_s, squares_s, &templates.dots[g], templates.sum[g], templates.squares[g], templates);
                if misfit < fitted.misfit {
                    *fitted = Fit { misfit, shift: (dx, dy) };
                }
            }
            dx += step;
        }
        dy += step;
    }
    fits
}

/// A cell's result: the best glyph and the next best, by index into the font, with their fits and costs (the
/// misfit, with a rare character's cost added).
#[derive(Clone, Copy, Debug)]
struct Cell {
    best: usize,
    second: usize,
    fit: Fit,
    cost: f32,
    second_cost: f32,
}

/// Ranks a cell's fits, a rare character's cost counted in units of the scan's typical misfit (`noise`, a sample).
fn rank(fits: &[Fit], templates: &Templates, noise: f32) -> Cell {
    let weight = knob("rarity", 4.0) * noise;
    let cost = |g: usize| fits[g].misfit + weight * templates.rarity[g];
    let mut order: Vec<usize> = (0..fits.len()).collect();
    order.sort_by(|a, b| cost(*a).total_cmp(&cost(*b)));
    Cell { best: order[0], second: order[1], fit: fits[order[0]], cost: cost(order[0]), second_cost: cost(order[1]) }
}

/// Reads every cell of some rows, each with all its glyphs' fits.
fn read_rows(page: &Page, grid: &Grid, rows: &[usize], templates: &Templates, reach: i32, step: i32) -> Vec<Vec<Vec<Fit>>> {
    rows.iter().map(|&r| (0..grid.columns).map(|c| match_cell(&CellSamples::new(page, grid, r, c), templates, reach, step)).collect()).collect()
}

/// The typical misfit a sample of the cells that aren't blank, for sureness and for weighing rare characters.
fn noise_of(fits: &[Vec<Vec<Fit>>]) -> f32 {
    let mut misfits: Vec<f32> = fits.iter().flatten().filter_map(|f| {
        let best = (0..f.len()).min_by(|a, b| f[*a].misfit.total_cmp(&f[*b].misfit))?;
        (best != 0).then(|| f[best].misfit / 64.0)
    }).collect();
    median(&mut misfits).max(0.002)
}

/// How well a grid explains some rows: the sum over their cells of the best glyph's misfit. The dots' spacing and
/// the print's blur are chosen by this, as the right ones leave the least unexplained.
fn total_misfit(page: &Page, grid: &Grid, rows: &[usize], templates: &Templates) -> f32 {
    read_rows(page, grid, rows, templates, 4, 2).iter().flatten().map(|f| f.iter().map(|f| f.misfit).fold(f32::MAX, f32::min)).sum()
}

/// The peaks of how well cells' edges stand out against their middles in a profile of ink across (from `first` to
/// `last`, the text's ink), best first: each pitch at which the edges stand
/// out more than at the pitches either side, and at least `share` as well as at the best, as (pitch, where the
/// edges are, how well), at most `most` of them.
fn edge_peaks(profile: &[f32], first: usize, last: usize, low: f32, high: f32, share: f32, most: usize) -> Vec<(f32, f32, f32)> {
    let (from, to) = (first as f32, last as f32 + 1.0);
    if to - from < 3.0 * low {
        return Vec::new();
    }
    let at = |x: f32| -> f32 {
        let (i, part) = (x.floor(), x - x.floor());
        let i = i.max(0.0) as usize;
        profile.get(i).copied().unwrap_or(0.0) * (1.0 - part) + profile.get(i + 1).copied().unwrap_or(0.0) * part
    };
    let mean = profile[first..=last.min(profile.len() - 1)].iter().sum::<f32>() / (last + 1 - first) as f32;
    if mean <= 0.0 {
        return Vec::new();
    }
    let mut each: Vec<(f32, f32, f32)> = Vec::new();
    let mut pitch = low;
    while pitch <= high.min((to - from) / 3.0) {
        let mut best: Option<(f32, f32, f32)> = None;
        let mut phase = 0.0;
        while phase < pitch {
            let (mut edge, mut middle, mut count) = (0.0, 0.0, 0);
            let mut x = from - pitch + phase;
            while x + pitch <= to + pitch {
                if x + pitch / 2.0 >= from && x + pitch / 2.0 <= to {
                    edge += at(x) + at(x + pitch);
                    middle += 2.0 * at(x + pitch / 2.0);
                    count += 2;
                }
                x += pitch;
            }
            if count >= 6 {
                let contrast = (middle - edge) / (count as f32 * mean);
                if best.is_none_or(|b| contrast > b.2) {
                    best = Some((pitch, (from - pitch + phase).rem_euclid(pitch), contrast));
                }
            }
            phase += 0.25;
        }
        each.extend(best);
        pitch *= 1.002;
    }
    let top = each.iter().map(|e| e.2).fold(f32::MIN, f32::max);
    // A peak is the best within 4% either side.
    let mut peaks: Vec<(f32, f32, f32)> = (0..each.len())
        .filter(|&k| each[k].2 >= share * top && each.iter().all(|e| (e.0 / each[k].0 - 1.0).abs() > 0.04 || e.2 <= each[k].2))
        .map(|k| each[k])
        .collect();
    peaks.sort_by(|a, b| b.2.total_cmp(&a.2));
    peaks.truncate(most);
    peaks
}

/// How much of the ink of some rows' cells the font leaves unexplained, as a fraction: small when the grid lies
/// where the print's cells are.
fn unexplained(page: &Page, grid: &Grid, rows: &[usize], templates: &Templates) -> f32 {
    let (mut misfit, mut ink) = (0.0, 0.0);
    for &row in rows {
        for column in 0..grid.columns {
            let samples = CellSamples::new(page, grid, row, column);
            let energy: f32 = samples.dots((0, 0)).iter().map(|v| v * v).sum();
            if energy < 0.5 {
                continue;
            }
            misfit += match_cell(&samples, templates, 4, 2).iter().map(|f| f.misfit).fold(f32::MAX, f32::min);
            ink += energy;
        }
    }
    if ink > 0.0 { misfit / ink } else { f32::MAX }
}

/// The middle value of some values (none gives 0).
fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() { 0.0 } else { percentile(values, 0.5) }
}

/// Reads a box: a picture of one column of a listing, printed in `font`, `columns` characters a row if known (the
/// machine's own width is tried first when it isn't).
pub fn read(image: &Grey, font: &Font, columns: Option<usize>) -> Reading {
    let mut page = even_out(image);
    let (width, height) = (page.width, page.height);
    let wanted = columns.unwrap_or(font.machine.columns()).max(1);
    let on = binary_without_lines(&mut page, width as f32 / wanted as f32);
    if on.iter().filter(|&&b| b).count() < 12 {
        return Reading { columns: wanted, ..Reading::default() };
    }
    let angle = slant(&on, width, height);
    let (sin, cos) = angle.to_radians().sin_cos();

    // Rows: the ink's profile down the text, its pitch, and each row's own middle.
    let corners = [(0.0, 0.0), (width as f32, 0.0), (0.0, height as f32), (width as f32, height as f32)];
    let v_low = corners.iter().map(|(x, y)| -x * sin + y * cos).fold(f32::MAX, f32::min);
    let v_high = corners.iter().map(|(x, y)| -x * sin + y * cos).fold(f32::MIN, f32::max);
    let u_low = corners.iter().map(|(x, y)| x * cos + y * sin).fold(f32::MAX, f32::min);
    let u_high = corners.iter().map(|(x, y)| x * cos + y * sin).fold(f32::MIN, f32::max);
    let down = profile(&page, &on, sin, cos, false, v_low, (v_high - v_low).ceil() as usize, None);
    let most_down = down.iter().cloned().fold(0.0, f32::max);
    let (Some(top), Some(bottom)) = (down.iter().position(|&d| d > 0.05 * most_down), down.iter().rposition(|&d| d > 0.05 * most_down)) else {
        return Reading { columns: wanted, angle, ..Reading::default() };
    };

    // Columns first: the ink's profile across, within the text.
    let band = (v_low + top as f32, v_low + bottom as f32 + 1.0);
    let across = profile(&page, &on, sin, cos, true, u_low, (u_high - u_low).ceil() as usize, Some(band));
    let strongest = across.iter().cloned().fold(0.0, f32::max);
    let Some(first) = across.iter().position(|&a| a > 0.08 * strongest) else {
        return Reading { columns: wanted, angle, ..Reading::default() };
    };
    let last = across.iter().rposition(|&a| a > 0.08 * strongest).unwrap_or(first);
    let extent = (last - first + 1) as f32;
    // The pitch from how the ink repeats; when the text fills the width it's given, the width fixes it better.
    let free = repeat_period(&across, 4.0, 30.0).unwrap_or(extent / wanted as f32);
    // The font's own ink peaks a little way into each cell; the grid starts that much before the ink's peaks.
    let (font_middle_across, font_middle_down) = font_middles(font);
    let given = columns;
    // The columns and rows a pitch near `guess` gives: the columns, the pitch, where the first cell starts and each
    // row's middle.
    let layout = |guess: f32, spread: f32| -> Option<(usize, f32, f32, Vec<f32>)> {
        let (columns, pitch, phase) = match given {
            Some(columns) if extent >= (columns as f32 - 1.5) * guess => {
                let guess = extent / (columns as f32 - 0.25);
                let (pitch, phase) = best_period(&across, guess * 0.93, guess * 1.07);
                (columns, pitch, phase)
            }
            _ => {
                let (pitch, phase) = best_period(&across, guess * (1.0 - spread), guess * (1.0 + spread));
                let used = ((extent / pitch) + 0.25).round().max(1.0) as usize;
                (given.unwrap_or(font.machine.columns()).max(used), pitch, phase)
            }
        };
        let start = phase - font_middle_across * pitch / 8.0;
        let mut left = start + ((first as f32 - start) / pitch).floor() * pitch;
        // More cells of ink than columns: the window of columns with the most ink.
        let cells_used = ((last as f32 - left) / pitch).floor() as usize + 1;
        if cells_used > columns {
            let ink_in = |k: usize| -> f32 {
                let from = (left + k as f32 * pitch).max(0.0) as usize;
                let to = ((left + (k + columns) as f32 * pitch) as usize).min(across.len());
                across[from.min(to)..to].iter().sum()
            };
            let best = (0..=cells_used - columns).max_by(|a, b| ink_in(*a).total_cmp(&ink_in(*b))).unwrap_or(0);
            left += best as f32 * pitch;
        }
        // Rows: their pitch can't be much less than a cell's width (a glyph is about as tall as it's wide, or taller)
        // nor more than a few times it.
        let rows = find_rows(&down, pitch)?;
        Some((columns, pitch, left, rows))
    };
    let grid_of = |(columns, pitch, left, rows): &(usize, f32, f32, Vec<f32>), ratio: f32| -> Grid {
        let base = pitch / 8.0;
        Grid {
            sin,
            cos,
            columns: *columns,
            dot: [base, base * ratio],
            rows: rows.iter().map(|&middle| RowPlace { first: u_low + left + pitch / 2.0, pitch: *pitch, middle: v_low + middle - (font_middle_down - 4.0) * base }).collect(),
            blur: usual_blur(),
        }
    };
    // A glyph's own strokes can make the ink repeat at a fraction of the pitch, and short rows tell little; so a few
    // likely pitches are tried (the repeat found, twice and half as much again, what the machine's width makes of
    // the text's extent and of the box's own width), and the one whose cells the font explains best is taken.
    let candidates: Vec<f32> = {
        let mut list: Vec<f32> = Vec::new();
        let tries = if knob("pitch-search", 1.0) > 0.5 { vec![free, 2.0 * free, 1.5 * free, extent / (wanted as f32 - 0.25), (u_high - u_low) / (wanted as f32 + 1.0)] } else { vec![free] };
        for guess in tries {
            if (4.0..=40.0).contains(&guess) && !list.iter().any(|g| (g / guess - 1.0).abs() < 0.04) {
                list.push(guess);
            }
        }
        list
    };
    // The cells' edges: a listing's characters leave the edges of their cells all but empty (the font keeps a column
    // of paper each side), so every pitch at which the ink across is emptiest at the cells' edges and fullest in
    // their middles is likely, and so is every pitch the ink's repeat gives that doesn't make the text wider than
    // the machine's rows: the font's fit chooses among them.
    // The first `edged` layouts have their cells' edges where the ink is least; the others are only guesses, and must
    // fit clearly better to be taken.
    let mut edged = 0;
    let layouts: Vec<(usize, f32, f32, Vec<f32>)> = if knob("pitch-edges", 1.0) > 0.5 {
        let peaks = edge_peaks(&across, first, last, (extent / (wanted as f32 + 1.5)).max(4.0), 30.0, knob("edge-share", 0.4), 4);
        #[cfg(test)]
        if knob("verbose", 0.0) > 0.5 {
            eprintln!("edge peaks {peaks:?}");
        }
        // Each pitch found from the edges is placed as the ink's repeat places it, within a hundredth of it.
        let mut all: Vec<(usize, f32, f32, Vec<f32>)> = peaks.iter().filter_map(|p| layout(p.0, 0.01)).collect();
        edged = all.len();
        all.extend(candidates.iter().filter(|&&g| extent / g <= wanted as f32 + 1.0).filter_map(|&guess| layout(guess, 0.05)));
        all
    } else {
        candidates.iter().filter_map(|&guess| layout(guess, 0.05)).collect()
    };
    let chosen = if layouts.len() > 1 {
        let templates = Templates::new(font, usual_blur());
        let quality = |l: &(usize, f32, f32, Vec<f32>)| -> f32 {
            let count = l.3.len();
            let sample: Vec<usize> = if count <= 4 { (0..count).collect() } else { (0..4).map(|k| k * count / 4 + count / 8).collect() };
            [1.0, 1.25, 1.5].iter().map(|&ratio| unexplained(&page, &grid_of(l, ratio), &sample, &templates)).fold(f32::MAX, f32::min)
        };
        let guess = knob("guess-cost", 1.15);
        let scores: Vec<f32> = layouts.iter().enumerate().map(|(k, l)| quality(l) * if k < edged { 1.0 } else { guess }).collect();
        #[cfg(test)]
        if knob("verbose", 0.0) > 0.5 {
            eprintln!("pitches tried {:?}", layouts.iter().zip(&scores).map(|(l, q)| (l.1, *q)).collect::<Vec<_>>());
        }
        (0..layouts.len()).min_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap_or(0)
    } else {
        0
    };
    let Some(picked) = layouts.get(chosen) else {
        return Reading { columns: wanted, angle, ..Reading::default() };
    };
    let (columns, pitch, rows) = (picked.0, picked.1, picked.3.clone());
    let row_pitch = if rows.len() > 1 { (rows[rows.len() - 1] - rows[0]) / (rows.len() - 1) as f32 } else { 12.0 };
    #[cfg(test)]
    if knob("verbose", 0.0) > 0.5 {
        eprintln!("slant {angle:.2}, {} rows {row_pitch:.2} apart", rows.len());
    }

    // The dots' spacing and the print's blur: those that leave the least misfit, tried on rows spread through the
    // box. The rows' middles are where their ink is, less how far below the middle the font's ink lies on average.
    let base = pitch / 8.0;
    let mut grid = grid_of(picked, 1.0);
    let count = grid.rows.len();
    let sample: Vec<usize> = if count <= 8 { (0..count).collect() } else { (0..8).map(|k| k * count / 8 + count / 16).collect() };
    let mut blur = [knob("blur-across", 0.3), knob("blur-down", 0.2)];
    let mut templates = Templates::new(font, blur);
    let score = |grid: &Grid, templates: &Templates| total_misfit(&page, grid, &sample, templates);
    let mut best = score(&grid, &templates);
    let try_dot = |grid: &mut Grid, templates: &Templates, best: &mut f32, dot: [f32; 2]| {
        let mut trial = grid.clone();
        trial.dot = dot;
        let s = score(&trial, templates);
        if s < *best {
            *best = s;
            *grid = trial;
        }
    };
    for ratio in [0.9, 1.15, 1.3, 1.45, 1.6] {
        try_dot(&mut grid, &templates, &mut best, [base, base * ratio]);
    }
    let down_dot = grid.dot[1];
    for factor in [0.9, 0.95, 1.05, 1.1, 1.15, 1.2] {
        try_dot(&mut grid, &templates, &mut best, [base * factor, down_dot]);
    }
    let [across_dot, down_dot] = grid.dot;
    for factor in [0.95, 1.05] {
        try_dot(&mut grid, &templates, &mut best, [across_dot, down_dot * factor]);
    }
    for trial in [[0.15, 0.1], [0.45, 0.3], [0.3, 0.35], [0.45, 0.2]] {
        let candidate = Templates::new(font, trial);
        let s = score(&grid, &candidate);
        if s < best {
            (best, blur, templates) = (s, trial, candidate);
        }
    }
    let _ = best;
    grid.blur = blur;

    // A first reading places each row exactly; then the last reading.
    let all: Vec<usize> = (0..count).collect();
    let first_fits = read_rows(&page, &grid, &all, &templates, 4, 2);
    let noise = noise_of(&first_fits);
    let first: Vec<Vec<Cell>> = first_fits.iter().map(|row| row.iter().map(|f| rank(f, &templates, noise)).collect()).collect();
    place_rows(&mut grid, &first, font);
    align_columns(&mut grid, &first, font);
    let mut fits = read_rows(&page, &grid, &all, &templates, 4, 1);
    let noise = noise_of(&fits);
    #[cfg(test)]
    if knob("verbose", 0.0) > 0.5 {
        eprintln!("rows {count}, pitch {pitch:.3}, dot {:.3} by {:.3}, blur {blur:?}, noise {noise:.4}", grid.dot[0], grid.dot[1]);
    }
    // Rows at the top and bottom that the font can't explain (what's left of a ruled line, the foot of a title, the
    // edge of a picture) aren't the listing's.
    let unlike = |row: &[Vec<Fit>]| row_unlike(row, noise);
    let junk = knob("junk", 4.0);
    let (mut from, mut to) = (0, fits.len());
    while to - from > 1 && unlike(&fits[from]) > junk {
        from += 1;
    }
    while to - from > 1 && unlike(&fits[to - 1]) > junk {
        to -= 1;
    }
    #[cfg(test)]
    if knob("verbose", 0.0) > 0.5 {
        eprintln!("rows' misfits {:?}, kept {from}..{to}", fits.iter().map(|r| (unlike(r) * 10.0).round() / 10.0).collect::<Vec<_>>());
    }
    if (from, to) != (0, fits.len()) {
        fits = fits[from..to].to_vec();
        grid.rows = grid.rows[from..to].to_vec();
    }
    let lines = fits.iter().enumerate().map(|(r, row)| line_of(&grid, r, &row.iter().map(|f| rank(f, &templates, noise)).collect::<Vec<_>>(), row, font, noise)).collect();
    Reading { lines, columns, angle, cell: [pitch, row_pitch], grid: Some(grid) }
}

/// Reads a box again on the grid an earlier reading of it found (`Reading::grid`), with another font: one with
/// glyphs learnt from this print beside the ROM's. Only the cells are matched again.
pub fn reread(image: &Grey, font: &Font, grid: &Grid) -> Reading {
    let mut page = even_out(image);
    let pitch = grid.rows.first().map_or(8.0, |r| r.pitch);
    let _ = binary_without_lines(&mut page, pitch);
    let templates = Templates::new(font, grid.blur);
    let all: Vec<usize> = (0..grid.rows.len()).collect();
    let fits = read_rows(&page, grid, &all, &templates, 4, 1);
    let noise = noise_of(&fits);
    let lines = fits.iter().enumerate().map(|(r, row)| line_of(grid, r, &row.iter().map(|f| rank(f, &templates, noise)).collect::<Vec<_>>(), row, font, noise)).collect();
    let row_pitch = if grid.rows.len() > 1 { (grid.rows[grid.rows.len() - 1].middle - grid.rows[0].middle) / (grid.rows.len() - 1) as f32 } else { 12.0 };
    Reading { lines, columns: grid.columns, angle: grid.sin.atan2(grid.cos).to_degrees(), cell: [pitch, row_pitch], grid: Some(grid.clone()) }
}

/// How often a profile repeats, between `low` and `high` bins: the shortest lag at which it repeats, with its
/// multiples, nearly as strongly as at any, so a letter's two strokes aren't taken for two cells. Lags are tried
/// in tenths of a bin, as a pitch of 13.3 pixels lines up with whole pixels only every third row.
fn repeat_period(profile: &[f32], low: f32, high: f32) -> Option<f32> {
    const FINE: usize = 10;
    let n = profile.len();
    if n < 4 {
        return None;
    }
    let mean = profile.iter().sum::<f32>() / n as f32;
    let fine: Vec<f32> = (0..(n - 1) * FINE + 1)
        .map(|k| {
            let (i, part) = (k / FINE, (k % FINE) as f32 / FINE as f32);
            (profile[i] * (1.0 - part) + profile[(i + 1).min(n - 1)] * part) - mean
        })
        .collect();
    // Each lag's correlation is an average over the stretch the profile overlaps itself, so a short box's longer
    // lags aren't counted down for overlapping less; past half the profile there's too little to go on.
    let longest = ((4.0 * high) as usize * FINE).min(fine.len() / 2);
    let correlation: Vec<f32> = (0..=longest).map(|lag| fine.iter().zip(&fine[lag..]).map(|(a, b)| a * b).sum::<f32>() / (fine.len() - lag) as f32).collect();
    let comb = |lag: usize| -> f32 { (1..=4).filter(|k| k * lag <= longest).map(|k| correlation[k * lag]).sum() };
    let (from, to) = ((low * FINE as f32) as usize, ((high * FINE as f32) as usize).min(longest));
    if from + 2 >= to {
        return None;
    }
    let scores: Vec<f32> = (from..=to).map(comb).collect();
    let top = scores.iter().cloned().fold(f32::MIN, f32::max);
    if top <= 0.0 {
        return None;
    }
    let first = (1..scores.len() - 1)
        .find(|&k| scores[k] >= 0.85 * top && scores[k] >= scores[k - 1] && scores[k] >= scores[k + 1])
        .or_else(|| (0..scores.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b])))?;
    Some((from + first) as f32 / FINE as f32)
}

/// Where a font's ink lies on average, in dots from a cell's top left corner: across (as the strongest repeat
/// every 8 dots peaks) and down (the middle of the ink of its letters and digits).
fn font_middles(font: &Font) -> (f32, f32) {
    let mut columns = [0.0f32; 8];
    let (mut rows, mut total) = (0.0f32, 0.0f32);
    for glyph in font.glyphs.iter().filter(|g| g.ch.is_ascii_alphanumeric() && g.learnt.is_none()) {
        for (r, bits) in glyph.bits.iter().enumerate() {
            for (c, column) in columns.iter_mut().enumerate() {
                if bits & (0x80 >> c) != 0 {
                    *column += 1.0;
                    rows += r as f32 + 0.5;
                    total += 1.0;
                }
            }
        }
    }
    let (_, phase) = fourier(&columns, 8.0);
    (phase, if total > 0.0 { rows / total } else { 4.0 })
}

/// How far apart the bands of ink down the text are: runs of rows with more than a twentieth of the most ink
/// nearby, their middles, and the typical distance between them, counting a distance that spans a blank row as
/// two. Bands taller than most (two rows run together) are left out.
fn band_spacing(down: &[f32]) -> Option<f32> {
    let bands: Vec<(f32, usize)> = ink_bands(down)
        .into_iter()
        .map(|(top, bottom)| {
            let (start, end) = (top as usize, bottom as usize);
            let sum: f32 = down[start..end].iter().sum();
            let middle = down[start..end].iter().enumerate().map(|(k, d)| (start + k) as f32 * d).sum::<f32>() / sum.max(1e-6) + 0.5;
            (middle, end - start)
        })
        .collect();
    let mut heights: Vec<f32> = bands.iter().map(|b| b.1 as f32).collect();
    let typical = median(&mut heights);
    let middles: Vec<f32> = bands.iter().filter(|b| b.1 as f32 <= 1.5 * typical).map(|b| b.0).collect();
    let mut steps: Vec<f32> = middles.windows(2).map(|w| w[1] - w[0]).collect();
    if steps.is_empty() {
        return None;
    }
    let rough = median(&mut steps.clone());
    let (mut length, mut count) = (0.0, 0.0);
    for step in steps.drain(..) {
        let times = (step / rough).round().max(1.0);
        if (step / times - rough).abs() < 0.25 * rough {
            length += step;
            count += times;
        }
    }
    (count > 0.0).then_some(length / count)
}

/// The ink down the text as a logarithm, so a gap between rows shows as plainly beside a row of one character as
/// beside a full one. Above and below the text it's the text's own average, so the margins aren't gaps.
fn log_profile(down: &[f32]) -> Vec<f32> {
    let strongest = down.iter().cloned().fold(0.0, f32::max);
    let (Some(first), Some(last)) = (down.iter().position(|&d| d > 0.05 * strongest), down.iter().rposition(|&d| d > 0.05 * strongest)) else {
        return vec![0.0; down.len()];
    };
    let mut logs: Vec<f32> = down.iter().map(|d| -(d + 1.0).ln()).collect();
    let inside = logs[first..=last].iter().sum::<f32>() / (last - first + 1) as f32;
    for (i, value) in logs.iter_mut().enumerate() {
        if i < first || i > last {
            *value = inside;
        }
    }
    logs
}

/// How much of a gap there is at each point down the text: 1 where there's no ink at all, falling to 0 where
/// there's half as much as the most nearby. Above and below the text is no gap, or the margins would be taken for
/// the biggest gaps of all.
fn gaps_between_rows(down: &[f32]) -> Vec<f32> {
    let reach = 20;
    let strongest = down.iter().cloned().fold(0.0, f32::max);
    let (Some(first), Some(last)) = (down.iter().position(|&d| d > 0.05 * strongest), down.iter().rposition(|&d| d > 0.05 * strongest)) else {
        return vec![0.0; down.len()];
    };
    (0..down.len())
        .map(|i| {
            if i < first || i > last {
                return 0.0;
            }
            let most = down[i.saturating_sub(reach)..(i + reach + 1).min(down.len())].iter().cloned().fold(0.0, f32::max);
            if most <= 0.0 { 0.0 } else { (1.0 - down[i] / (0.5 * most)).max(0.0) }
        })
        .collect()
}

/// The middles of the rows, from the profile of ink down the text: a pitch fitted across them, then each row's own
/// middle found near where the pitch puts it.
pub fn find_rows(down: &[f32], cell_width: f32) -> Option<Vec<f32>> {
    let strongest = down.iter().cloned().fold(0.0, f32::max);
    if strongest <= 0.0 {
        return None;
    }
    // The pitch, from the gaps between rows rather than the ink in them: rows printed close together (eight dots
    // apart on a ZX Printer) leave gaps of a pixel or two, and how much ink each row has varies far more than
    // that. Three views are taken: how the ink's logarithm repeats (a gap stands out as plainly beside a row of one
    // character as beside a full one), how the gaps themselves repeat, and how far apart the bands of ink are. A
    // blank row, or rows faded in turn, can make one view find twice the pitch; a glyph's own strokes can make one
    // find half. So the shortest pitch another view agrees with (as a whole multiple of it) is taken, within what
    // a cell's width allows.
    let (low, high) = ((0.8 * cell_width).max(5.0), (3.2 * cell_width).min(down.len() as f32 / 2.0).max(6.0));
    let logs = log_profile(down);
    let gaps = gaps_between_rows(down);
    let mut views: Vec<f32> = [repeat_period(&logs, low, high), gaps.iter().any(|&g| g > 0.0).then(|| repeat_period(&gaps, low, high)).flatten(), band_spacing(down)]
        .into_iter()
        .flatten()
        .filter(|p| (low * 0.95..=high * 1.05).contains(p))
        .collect();
    views.sort_by(f32::total_cmp);
    let agrees = |short: f32, other: f32| {
        let times = (other / short).round();
        times >= 1.0 && (other / short - times).abs() < 0.08 * times
    };
    let rough = (0..views.len()).find(|&k| (0..views.len()).any(|j| j != k && agrees(views[k], views[j]))).map(|k| views[k]).or_else(|| views.first().copied())?;
    let (pitch, gap) = best_period(&logs, rough * 0.94, rough * 1.06);
    #[cfg(test)]
    if knob("verbose", 0.0) > 1.5 {
        eprintln!("row views {views:?}, rough {rough:.2}, pitch {pitch:.3}, gap {gap:.2}");
    }
    let phase = (gap + pitch / 2.0) % pitch;
    // Rows where the pitch puts them, kept where there's ink; then each one's own middle.
    let half = pitch / 2.0;
    let ink_near = |middle: f32| -> f32 {
        let from = (middle - half).max(0.0) as usize;
        let to = ((middle + half) as usize).min(down.len());
        let base = down[from..to].iter().cloned().fold(f32::MAX, f32::min).min(0.15 * strongest);
        down[from..to].iter().map(|d| (d - base).max(0.0)).sum()
    };
    let mut middles = Vec::new();
    let mut middle = phase;
    while middle < down.len() as f32 + half {
        middles.push(middle);
        middle += pitch;
    }
    let inks: Vec<f32> = middles.iter().map(|&m| ink_near(m)).collect();
    let typical = {
        let mut sums: Vec<f32> = inks.iter().copied().filter(|&s| s > 0.0).collect();
        percentile(&mut sums, 0.75)
    };
    // The text starts and ends with rows holding a little ink, more than specks above and below it would make;
    // every row between counts, a row of spaces too.
    let enough = |sum: f32| sum > 0.05 * typical && sum > 1.5;
    let first = inks.iter().position(|&i| enough(i))?;
    let last = inks.iter().rposition(|&i| enough(i))?;
    #[cfg(test)]
    if knob("verbose", 0.0) > 1.5 {
        eprintln!("row inks {:?}, typical {typical:.1}, rows {first}..={last}", inks.iter().map(|i| i.round()).collect::<Vec<_>>());
    }
    // Each row where the pitch puts it: a row's own ink moves with what's printed in it (capitals, descenders, a
    // row of only a quote mark), so the first reading places each row exactly instead.
    Some(middles[first..=last].to_vec())
}

/// The bands of ink down the text, as `[top, bottom]` in the profile's bins: runs with more than a twentieth of the
/// most ink nearby.
fn ink_bands(down: &[f32]) -> Vec<(f32, f32)> {
    let reach = 20;
    let on: Vec<bool> = (0..down.len()).map(|i| down[i] > 0.0 && down[i] > 0.05 * down[i.saturating_sub(reach)..(i + reach + 1).min(down.len())].iter().cloned().fold(0.0, f32::max)).collect();
    let mut bands = Vec::new();
    let mut i = 0;
    while i < down.len() {
        if on[i] {
            let start = i;
            while i < down.len() && on[i] {
                i += 1;
            }
            bands.push((start as f32, i as f32));
        } else {
            i += 1;
        }
    }
    bands
}

/// How unlike the font a row's cells are: the middle misfit of its cells that aren't blank, in units of the scan's
/// typical misfit (`noise`). Rows of text are about 1; a row read between two printed rows is several times that.
fn row_unlike(row: &[Vec<Fit>], noise: f32) -> f32 {
    let mut each: Vec<f32> = row
        .iter()
        .filter_map(|f| {
            let best = (0..f.len()).min_by(|a, b| f[*a].misfit.total_cmp(&f[*b].misfit))?;
            (best != 0).then(|| f[best].misfit / 64.0 / noise.max(1e-6))
        })
        .collect();
    if each.is_empty() { 0.0 } else { median(&mut each) }
}

/// Each row's exact place from its first reading: the shifts its surely read cells wanted, down (their middle
/// value) and across (a straight line through them, as a printer's head can drift).
fn place_rows(grid: &mut Grid, cells: &[Vec<Cell>], font: &Font) {
    let quarter = 1.0 / Q as f32;
    let mut offsets = Vec::new();
    let mut found: Vec<Option<(f32, f32, f32)>> = Vec::new();
    for row in cells {
        let sure: Vec<(usize, &Cell)> = row.iter().enumerate().filter(|(_, c)| c.best != 0 && font.glyphs[c.best].bits.iter().any(|&b| b != 0) && c.second_cost > 1.2 * c.cost).collect();
        if sure.len() < 3 {
            found.push(None);
            continue;
        }
        let mut downs: Vec<f32> = sure.iter().map(|(_, c)| c.fit.shift.1 as f32 * quarter).collect();
        let down = median(&mut downs);
        // A line across, by least squares after the middle value takes out wild ones.
        let mut acrosses: Vec<f32> = sure.iter().map(|(_, c)| c.fit.shift.0 as f32 * quarter).collect();
        let middle = median(&mut acrosses);
        let points: Vec<(f32, f32)> = sure.iter().map(|(k, c)| (*k as f32, c.fit.shift.0 as f32 * quarter)).filter(|p| (p.1 - middle).abs() <= 0.5).collect();
        let n = points.len() as f32;
        let (sx, sy) = (points.iter().map(|p| p.0).sum::<f32>(), points.iter().map(|p| p.1).sum::<f32>());
        let sxx = points.iter().map(|p| p.0 * p.0).sum::<f32>();
        let sxy = points.iter().map(|p| p.0 * p.1).sum::<f32>();
        let spread = n * sxx - sx * sx;
        let slope = if n >= 8.0 && spread > 1e-3 { ((n * sxy - sx * sy) / spread).clamp(-0.05, 0.05) } else { 0.0 };
        let offset = if n > 0.0 { (sy - slope * sx) / n } else { middle };
        found.push(Some((offset, slope, down)));
        offsets.push(offset);
    }
    // A row with too few surely read cells to place it (a short row, a row of spaces) moves as the nearest rows
    // that could be placed did, as a printer's paper creeps rather than jumps.
    let typical = median(&mut offsets);
    let placed: Vec<usize> = (0..found.len()).filter(|&k| found[k].is_some()).collect();
    let [across, down_dot] = grid.dot;
    for (k, place) in grid.rows.iter_mut().enumerate() {
        let (offset, slope, down) = found[k].unwrap_or_else(|| {
            let before = placed.iter().rev().find(|&&p| p < k).and_then(|&p| found[p]);
            let after = placed.iter().find(|&&p| p > k).and_then(|&p| found[p]);
            match (before, after) {
                (Some(a), Some(b)) => (0.5 * (a.0 + b.0), 0.0, 0.5 * (a.2 + b.2)),
                (Some(a), None) | (None, Some(a)) => (a.0, 0.0, a.2),
                (None, None) => (typical, 0.0, 0.0),
            }
        });
        place.first += offset * across;
        place.pitch += slope * across;
        place.middle += down * down_dot;
    }
}

/// When no row fills the width, the grid could start a column or more out (a box's line or a speck beside the
/// text can widen what looks like text). The machine's way of listing says which way: the Spectrum prints line
/// numbers right-aligned in four columns, so the numbers read should end in the fourth; Commodore machines print
/// them at the left, so the first column can't be blank in every row.
fn align_columns(grid: &mut Grid, cells: &[Vec<Cell>], font: &Font) {
    let texts: Vec<Vec<char>> = cells.iter().map(|row| row.iter().map(|c| font.glyphs[c.best].ch).collect()).collect();
    let used = texts.iter().map(|t| t.iter().rposition(|&c| c != ' ').map_or(0, |p| p + 1)).max().unwrap_or(0);
    let lead = texts.iter().map(|t| t.iter().position(|&c| c != ' ').unwrap_or(t.len())).min().unwrap_or(0);
    if used == 0 {
        return;
    }
    let room = grid.columns.saturating_sub(used) as i32;
    // A shift of the grid by whole columns: positive moves it left (the text was read too far left).
    let shift = match font.machine {
        Machine::Spectrum => {
            let ends_at = |text: &[char], end: usize| -> bool {
                // Digits ending at `end`, a space after them, and only spaces before.
                text.get(end).is_some_and(char::is_ascii_digit) && text.get(end + 1) == Some(&' ') && {
                    let start = (0..=end).rev().take_while(|&i| text[i].is_ascii_digit()).last().unwrap_or(end);
                    text[..start].iter().all(|&c| c == ' ')
                }
            };
            // A shift of `s` puts what was read at column `3 - s` into the fourth column.
            let count = |s: i32| texts.iter().filter(|t| ends_at(t, (3 - s) as usize)).count();
            let best = (-(lead.min(3) as i32)..=room.min(3)).max_by_key(|&s| (count(s), std::cmp::Reverse(s.abs()))).unwrap_or(0);
            if count(best) > count(0) { best } else { 0 }
        }
        Machine::C64 => -(lead as i32),
    };
    for place in &mut grid.rows {
        place.first -= shift as f32 * place.pitch;
    }
}

/// The characters a cell could be, likeliest first, with how much worse each fits than the best (see
/// `ReadChar::choices`). A character with more than one glyph (the ROM's and one learnt) counts its best. Rarity
/// isn't counted here: the check of the BASIC knows better where a character may stand.
fn choices_of(fits: &[Fit], font: &Font, noise: f32) -> Vec<(char, f32)> {
    // As for sureness, a fit better than this is as good as perfect: a clean print's best fits are all but exact.
    let floor = 0.05 * noise * 64.0;
    let mut each: Vec<(char, f32)> = Vec::with_capacity(fits.len());
    for (fit, glyph) in fits.iter().zip(&font.glyphs) {
        let misfit = fit.misfit.max(floor);
        match each.iter_mut().find(|(c, _)| *c == glyph.ch) {
            Some(seen) => seen.1 = seen.1.min(misfit),
            None => each.push((glyph.ch, misfit)),
        }
    }
    each.sort_by(|a, b| a.1.total_cmp(&b.1));
    let best = each.first().map_or(floor, |b| b.1);
    let (most, range) = choice_limits();
    each.into_iter().map(|(c, m)| (c, (m / best).ln())).take_while(|(_, worse)| *worse <= range).take(most).collect()
}

/// A row's cells as a line: each character with its sureness, from how many times better its best fit was than
/// the next (a blank cell, or a clean print, fits its best far better than anything else). A cell no glyph fits
/// well (a user-defined graphic, a smudge) reads as `?` with no sureness.
fn line_of(grid: &Grid, row: usize, cells: &[Cell], fits: &[Vec<Fit>], font: &Font, noise: f32) -> ReadLine {
    let chars: Vec<ReadChar> = cells
        .iter()
        .enumerate()
        .map(|(c, cell)| {
            let ratio = cell.second_cost / cell.cost.max(0.05 * noise * 64.0);
            let mut sure = 1.0 - (-(ratio - 1.0).max(0.0) / knob("sureness", 0.8)).exp();
            let (mut ch, mut second) = (font.glyphs[cell.best].ch, Some(font.glyphs[cell.second].ch));
            if cell.fit.misfit / 64.0 > knob("unknown", 8.0) * noise && cell.best != 0 {
                second = Some(ch);
                ch = '?';
                sure = 0.0;
            }
            ReadChar { ch, sure, rect: grid.cell_rect(row, c), second, choices: fits.get(c).map(|f| choices_of(f, font, noise)).unwrap_or_default(), was: None }
        })
        .collect();
    let text: String = chars.iter().map(|c| c.ch).collect::<String>().trim_end().to_string();
    let first = grid.cell_rect(row, 0);
    let last = grid.cell_rect(row, grid.columns.saturating_sub(1));
    let rect = [first[0].min(last[0]), first[1].min(last[1]), first[2].max(last[2]), first[3].max(last[3])];
    ReadLine { text, chars, rect }
}

/// What the reader has learnt of one character as a printer printed it: the mean of its dots' ink over the cells a
/// person confirmed, and how many cells that was.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Learnt {
    pub ch: char,
    pub dots: Vec<f32>,
    pub count: u32,
}

/// The fewest cells a character is learnt from: one cell's specks and slips would be taken as the print's own.
pub const LEARN_AT_LEAST: u32 = 2;

/// Learns characters from cells of a reading that a person has confirmed or corrected, as `(row, column,
/// character)`: each is sampled where the reader found its grid, shifted to where the ROM's glyph of that character
/// fits it best, and the samples of each character averaged. Cells nobody confirmed must never be given: learning
/// from the reader's own guesses drifts (an `o` takes in the `c`s and `d`s it was mistaken for).
pub fn learn(image: &Grey, reading: &Reading, font: &Font, cells: &[(usize, usize, char)]) -> Vec<Learnt> {
    let Some(grid) = &reading.grid else {
        return Vec::new();
    };
    let page = even_out(image);
    let templates = Templates::new(font, [0.3, 0.2]);
    let mut sums: Vec<(char, [f32; 64], u32)> = Vec::new();
    for &(row, column, ch) in cells {
        if ch == ' ' || row >= grid.rows.len() || column >= grid.columns {
            continue;
        }
        let Some(glyph) = font.glyphs.iter().position(|g| g.ch == ch && g.learnt.is_none()) else {
            continue;
        };
        let samples = CellSamples::new(&page, grid, row, column);
        let mut best = (f32::MAX, (0, 0));
        for dy in -(Q as i32)..=Q as i32 {
            for dx in -(Q as i32)..=Q as i32 {
                let s = samples.dots((dx, dy));
                let (sum_s, squares_s) = (s.iter().sum::<f32>(), s.iter().map(|v| v * v).sum::<f32>());
                let misfit = fit(&s, sum_s, squares_s, &templates.dots[glyph], templates.sum[glyph], templates.squares[glyph], &templates);
                if misfit < best.0 {
                    best = (misfit, (dx, dy));
                }
            }
        }
        let dots = samples.dots(best.1);
        match sums.iter_mut().find(|s| s.0 == ch) {
            Some(entry) => {
                entry.1.iter_mut().zip(&dots).for_each(|(a, b)| *a += b);
                entry.2 += 1;
            }
            None => sums.push((ch, dots, 1)),
        }
    }
    sums.into_iter().map(|(ch, sum, count)| Learnt { ch, dots: sum.iter().map(|v| (v / count as f32).clamp(0.0, LEARNT_TOP)).collect(), count }).collect()
}

/// How well a learnt glyph's dots (as `Learnt::dots` has them) fit each of a font's own glyphs (not ones learnt),
/// as each character's least misfit over shifts of up to a dot: a glyph learnt from cells read as one character
/// should look more like that character than any other.
pub(crate) fn resemblance(font: &Font, dots: &[f32]) -> Vec<(char, f32)> {
    let own = Font { machine: font.machine, glyphs: font.glyphs.iter().filter(|g| g.learnt.is_none()).cloned().collect() };
    let templates = Templates::new(&own, usual_blur());
    let at = |r: i32, c: i32| -> f32 { if (0..8).contains(&r) && (0..8).contains(&c) { dots.get((r * 8 + c) as usize).copied().unwrap_or(0.0) } else { 0.0 } };
    let mut best: Vec<(char, f32)> = own.glyphs.iter().map(|g| (g.ch, f32::MAX)).collect();
    for dy in -1..=1 {
        for dx in -1..=1 {
            let s: [f32; 64] = std::array::from_fn(|k| at(k as i32 / 8 + dy, k as i32 % 8 + dx));
            let (sum_s, squares_s) = (s.iter().sum::<f32>(), s.iter().map(|v| v * v).sum::<f32>());
            for (g, entry) in best.iter_mut().enumerate() {
                let misfit = fit(&s, sum_s, squares_s, &templates.dots[g], templates.sum[g], templates.squares[g], &templates);
                entry.1 = entry.1.min(misfit);
            }
        }
    }
    best
}

/// Folds newly learnt characters into those learnt before, each character's dots averaged by how many cells they
/// came from.
pub fn merge_learnt(into: &mut Vec<Learnt>, more: Vec<Learnt>) {
    for new in more {
        match into.iter_mut().find(|l| l.ch == new.ch) {
            Some(old) => {
                let total = (old.count + new.count) as f32;
                for (a, b) in old.dots.iter_mut().zip(&new.dots) {
                    *a = (*a * old.count as f32 + b * new.count as f32) / total;
                }
                old.count += new.count;
            }
            None => into.push(new),
        }
    }
}

impl Font {
    /// This font with glyphs learnt from a printer's own print added beside the ROM's (which stay, as the fallback).
    /// A character learnt from fewer than `LEARN_AT_LEAST` cells isn't used.
    pub fn with_learnt(&self, learnt: &[Learnt]) -> Font {
        let mut font = self.clone();
        for each in learnt.iter().filter(|l| l.count >= LEARN_AT_LEAST && l.dots.len() == 64 && l.ch != ' ') {
            let Some(base) = self.glyphs.iter().find(|g| g.ch == each.ch && g.learnt.is_none()) else {
                continue;
            };
            let bytes: [u8; 64] = std::array::from_fn(|k| (each.dots[k] / LEARNT_TOP * 255.0).round().clamp(0.0, 255.0) as u8);
            // Its bits (for the reader's row placing) are the dots that are more ink than not.
            let bits: [u8; 8] = std::array::from_fn(|r| (0..8).fold(0u8, |acc, c| if each.dots[r * 8 + c] > 0.5 { acc | (0x80 >> c) } else { acc }));
            font.glyphs.push(Glyph { code: base.code, ch: each.ch, bits, learnt: Some(bytes) });
        }
        font
    }
}

#[cfg(test)]
#[path = "paper_read_tests.rs"]
pub(crate) mod tests;
