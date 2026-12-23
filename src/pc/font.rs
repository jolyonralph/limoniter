//! The PC's character sets: the CGA's 8x8 and the MDA's 9x14, all 256 of code page 437. The person's own character
//! ROM is used when they have one (IBM's 8K ROM holds the MDA's font in its first 4K and the CGA's thin and thick
//! fonts after it); otherwise Limoniter's own, drawn for it: the letters and figures from Limoniter's 8x8 font, the
//! box drawing, blocks and shades worked out line by line for each cell size so they join, and the rest (the symbols
//! below 32, the accented letters, the Greek and the mathematics) drawn here. The CGA's thick font is the thin one
//! doubled sideways, which is how IBM's own two relate; the MDA's letters are the 8x8 ones drawn taller.

/// A font: `height` rows a character, each row a byte (bit 7 the leftmost pixel); the MDA's ninth column is worked
/// out by the card (see `mda`).
#[derive(Clone, Debug)]
pub struct PcFont {
    pub height: usize,
    pub rows: Vec<u8>,
}

impl PcFont {
    pub fn glyph(&self, code: u8) -> &[u8] {
        let at = usize::from(code) * self.height;
        &self.rows[at..at + self.height]
    }
}

/// The CGA's fonts from an IBM character ROM (8K, the thick font at 1800h and the thin at 1000h) or a 2K dump of
/// one 8x8 font.
pub fn cga_from_rom(rom: &[u8], thin: bool) -> Option<PcFont> {
    match rom.len() {
        8192 => {
            let at = if thin { 0x1000 } else { 0x1800 };
            Some(PcFont { height: 8, rows: rom[at..at + 2048].to_vec() })
        }
        2048 => Some(PcFont { height: 8, rows: rom.to_vec() }),
        _ => None,
    }
}

/// The MDA's font from an IBM character ROM (8K or its first 4K): each character's top eight rows in the first 2K,
/// its last six in the next.
pub fn mda_from_rom(rom: &[u8]) -> Option<PcFont> {
    if rom.len() != 8192 && rom.len() != 4096 {
        return None;
    }
    let mut rows = Vec::with_capacity(256 * 14);
    for c in 0..256 {
        rows.extend_from_slice(&rom[c * 8..c * 8 + 8]);
        rows.extend_from_slice(&rom[0x800 + c * 8..0x800 + c * 8 + 6]);
    }
    Some(PcFont { height: 14, rows })
}

/// Limoniter's own 8x8, thin (as the CGA's jumper picks) or thick (the CGA's normal one).
pub fn own_cga(thick: bool) -> PcFont {
    let mut rows = Vec::with_capacity(2048);
    let base = own_8x8_table();
    for code in 0..=255u8 {
        let g = match box_glyph(code, 8, 8) {
            Some(g) => g.iter().map(|r| (r >> 8) as u8).collect::<Vec<u8>>(),
            None => {
                let g = base[usize::from(code)];
                if thick { g.iter().map(|r| r | (r >> 1)).collect() } else { g.to_vec() }
            }
        };
        rows.extend_from_slice(&g);
    }
    PcFont { height: 8, rows }
}

/// Limoniter's own 9x14 for the MDA: the eight columns the card's ROM holds (the ninth is the card's).
pub fn own_mda() -> PcFont {
    // Which of the 8x8's rows each of the 14 is drawn from (row 0 is a gap above the capitals).
    const FROM: [Option<usize>; 14] = [None, Some(0), Some(1), Some(1), Some(2), Some(2), Some(3), Some(3), Some(4), Some(5), Some(5), Some(6), Some(7), None];
    let mut rows = Vec::with_capacity(256 * 14);
    let base = own_8x8_table();
    for code in 0..=255u8 {
        match box_glyph(code, 9, 14) {
            Some(g) => rows.extend(g.iter().map(|r| (r >> 8) as u8)),
            None => {
                let g = base[usize::from(code)];
                rows.extend(FROM.iter().map(|f| f.map_or(0, |i| g[i])));
            }
        }
    }
    PcFont { height: 14, rows }
}

/// Limoniter's own 8x16, for the VGA's text modes (the EGA's 8x14 is the MDA's, `own_mda`).
pub fn own_vga() -> PcFont {
    // Which of the 8x8's rows each of the 16 is drawn from: two gap rows above the capitals, the body drawn taller.
    const FROM: [Option<usize>; 16] = [None, None, Some(0), Some(1), Some(1), Some(2), Some(2), Some(3), Some(3), Some(4), Some(4), Some(5), Some(5), Some(6), Some(7), None];
    let mut rows = Vec::with_capacity(256 * 16);
    let base = own_8x8_table();
    for code in 0..=255u8 {
        match box_glyph(code, 9, 16) {
            Some(g) => rows.extend(g.iter().map(|r| (r >> 8) as u8)),
            None => {
                let g = base[usize::from(code)];
                rows.extend(FROM.iter().map(|f| f.map_or(0, |i| g[i])));
            }
        }
    }
    PcFont { height: 16, rows }
}

/// Of a box drawing, block or shade character, the cell drawn at `width` by `height`: each row as 16 bits, the
/// leftmost pixel bit 15 (so a ninth column can be kept).
pub fn box_glyph(code: u8, width: usize, height: usize) -> Option<Vec<u16>> {
    let mut cell = vec![vec![false; width]; height];
    match code {
        0xB0..=0xB2 => {
            for (y, row) in cell.iter_mut().enumerate() {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = match code {
                        0xB0 => (x + 2 * (y & 1)) % 4 == 0,
                        0xB1 => (x + y) % 2 == 0,
                        _ => (x + 2 * (y & 1)) % 4 != 0,
                    };
                }
            }
        }
        0xDB..=0xDF => {
            for (y, row) in cell.iter_mut().enumerate() {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = match code {
                        0xDB => true,
                        0xDC => y >= height / 2,
                        0xDD => x < width / 2,
                        0xDE => x >= width / 2,
                        _ => y < height / 2,
                    };
                }
            }
        }
        0xB3..=0xDA => {
            let [up, down, left, right] = BOXES[usize::from(code - 0xB3)];
            draw_box(&mut cell, up, down, left, right);
        }
        _ => return None,
    }
    Some(cell.iter().map(|row| row.iter().enumerate().fold(0u16, |a, (x, p)| a | (u16::from(*p) << (15 - x)))).collect())
}

/// Up, down, left and right arms of B3h to DAh: 0 none, 1 single, 2 double.
const BOXES: [[u8; 4]; 40] = [
    [1, 1, 0, 0], [1, 1, 1, 0], [1, 1, 2, 0], [2, 2, 1, 0], [0, 2, 1, 0], [0, 1, 2, 0], [2, 2, 2, 0], [2, 2, 0, 0],
    [0, 2, 2, 0], [2, 0, 2, 0], [2, 0, 1, 0], [1, 0, 2, 0], [0, 1, 1, 0], [1, 0, 0, 1], [1, 0, 1, 1], [0, 1, 1, 1],
    [1, 1, 0, 1], [0, 0, 1, 1], [1, 1, 1, 1], [1, 1, 0, 2], [2, 2, 0, 1], [2, 0, 0, 2], [0, 2, 0, 2], [2, 0, 2, 2],
    [0, 2, 2, 2], [2, 2, 0, 2], [0, 0, 2, 2], [2, 2, 2, 2], [1, 0, 2, 2], [2, 0, 1, 1], [0, 1, 2, 2], [0, 2, 1, 1],
    [2, 0, 0, 1], [1, 0, 0, 2], [0, 1, 0, 2], [0, 2, 0, 1], [2, 2, 1, 1], [1, 1, 2, 2], [1, 0, 1, 0], [0, 1, 0, 1],
];

/// Draws the arms: a double arm as a band three pixels wide with its middle taken out, reaching through the centre
/// when a double arm crosses it; a single arm stops at the near line of a double line that runs right across, and
/// otherwise reaches its far line.
fn draw_box(cell: &mut [Vec<bool>], up: u8, down: u8, left: u8, right: u8) {
    let h = cell.len() as i32;
    let w = cell[0].len() as i32;
    let cx = (w - 1) / 2;
    let cy = (h - 1) / 2;
    let set = |cell: &mut [Vec<bool>], x: i32, y: i32, v: bool| {
        if x >= 0 && y >= 0 && x < w && y < h {
            cell[y as usize][x as usize] = v;
        }
    };
    let vertical_double = up == 2 || down == 2;
    let horizontal_double = left == 2 || right == 2;
    // Doubles first: every band, then every middle carved, so crossing doubles keep their gaps.
    let mut carves = Vec::new();
    for (arm, dir) in [(up, -1), (down, 1)] {
        if arm != 2 {
            continue;
        }
        let reach = if horizontal_double { 1 } else { 0 };
        let (from, to) = if dir < 0 { (0, cy + reach) } else { (cy - reach, h - 1) };
        for y in from..=to {
            set(cell, cx - 1, y, true);
            set(cell, cx, y, true);
            set(cell, cx + 1, y, true);
        }
        let (cf, ct) = if dir < 0 { (0, cy) } else { (cy, h - 1) };
        carves.extend((cf..=ct).map(|y| (cx, y)));
    }
    for (arm, dir) in [(left, -1), (right, 1)] {
        if arm != 2 {
            continue;
        }
        let reach = if vertical_double { 1 } else { 0 };
        let (from, to) = if dir < 0 { (0, cx + reach) } else { (cx - reach, w - 1) };
        for x in from..=to {
            set(cell, x, cy - 1, true);
            set(cell, x, cy, true);
            set(cell, x, cy + 1, true);
        }
        let (cf, ct) = if dir < 0 { (0, cx) } else { (cx, w - 1) };
        carves.extend((cf..=ct).map(|x| (x, cy)));
    }
    for (x, y) in carves {
        set(cell, x, y, false);
    }
    // Then the singles.
    let across_h = left == 2 && right == 2;
    let across_v = up == 2 && down == 2;
    for (arm, dir) in [(up, -1), (down, 1)] {
        if arm != 1 {
            continue;
        }
        let reach = if across_h { -1 } else if horizontal_double { 1 } else { 0 };
        let (from, to) = if dir < 0 { (0, cy + reach) } else { (cy - reach, h - 1) };
        for y in from..=to {
            set(cell, cx, y, true);
        }
    }
    for (arm, dir) in [(left, -1), (right, 1)] {
        if arm != 1 {
            continue;
        }
        let reach = if across_v { -1 } else if vertical_double { 1 } else { 0 };
        let (from, to) = if dir < 0 { (0, cx + reach) } else { (cx - reach, w - 1) };
        for x in from..=to {
            set(cell, x, cy, true);
        }
    }
}

/// The glyphs drawn here, eight rows each: the symbols, the letters a raw 8x8 doesn't have, the Greek and the
/// mathematics.
const DRAWN: &[(u8, [u8; 8])] = &[
    (0x01, [0x3C, 0x42, 0xA5, 0x81, 0xA5, 0x99, 0x42, 0x3C]),
    (0x02, [0x3C, 0x7E, 0xDB, 0xFF, 0xDB, 0xE7, 0x7E, 0x3C]),
    (0x03, [0x44, 0xEE, 0xFE, 0xFE, 0x7C, 0x38, 0x10, 0x00]),
    (0x04, [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0x00]),
    (0x05, [0x38, 0x7C, 0x38, 0xFE, 0xFE, 0x10, 0x38, 0x00]),
    (0x06, [0x10, 0x38, 0x7C, 0xFE, 0xFE, 0x10, 0x38, 0x00]),
    (0x07, [0x00, 0x00, 0x18, 0x3C, 0x3C, 0x18, 0x00, 0x00]),
    (0x08, [0xFF, 0xFF, 0xE7, 0xC3, 0xC3, 0xE7, 0xFF, 0xFF]),
    (0x09, [0x00, 0x3C, 0x66, 0x42, 0x42, 0x66, 0x3C, 0x00]),
    (0x0A, [0xFF, 0xC3, 0x99, 0xBD, 0xBD, 0x99, 0xC3, 0xFF]),
    (0x0B, [0x0F, 0x03, 0x05, 0x39, 0x48, 0x48, 0x30, 0x00]),
    (0x0C, [0x38, 0x44, 0x44, 0x38, 0x10, 0x7C, 0x10, 0x00]),
    (0x0D, [0x1C, 0x12, 0x10, 0x10, 0x70, 0xF0, 0x60, 0x00]),
    (0x0E, [0x3F, 0x21, 0x3F, 0x21, 0x23, 0x67, 0xE6, 0xC0]),
    (0x0F, [0x10, 0x54, 0x38, 0xEE, 0x38, 0x54, 0x10, 0x00]),
    (0x10, [0x80, 0xE0, 0xF8, 0xFE, 0xF8, 0xE0, 0x80, 0x00]),
    (0x11, [0x02, 0x0E, 0x3E, 0xFE, 0x3E, 0x0E, 0x02, 0x00]),
    (0x12, [0x10, 0x38, 0x7C, 0x10, 0x7C, 0x38, 0x10, 0x00]),
    (0x13, [0x24, 0x24, 0x24, 0x24, 0x24, 0x00, 0x24, 0x00]),
    (0x14, [0x3E, 0x4A, 0x4A, 0x3A, 0x0A, 0x0A, 0x0A, 0x00]),
    (0x15, [0x1C, 0x20, 0x18, 0x24, 0x18, 0x04, 0x38, 0x00]),
    (0x16, [0x00, 0x00, 0x00, 0x00, 0x7E, 0x7E, 0x7E, 0x00]),
    (0x17, [0x10, 0x38, 0x7C, 0x10, 0x7C, 0x38, 0x10, 0xFE]),
    (0x18, [0x10, 0x38, 0x7C, 0x10, 0x10, 0x10, 0x10, 0x00]),
    (0x19, [0x10, 0x10, 0x10, 0x10, 0x7C, 0x38, 0x10, 0x00]),
    (0x1A, [0x00, 0x08, 0x0C, 0xFE, 0x0C, 0x08, 0x00, 0x00]),
    (0x1B, [0x00, 0x20, 0x60, 0xFE, 0x60, 0x20, 0x00, 0x00]),
    (0x1C, [0x00, 0x00, 0x40, 0x40, 0x40, 0x7E, 0x00, 0x00]),
    (0x1D, [0x00, 0x24, 0x66, 0xFF, 0x66, 0x24, 0x00, 0x00]),
    (0x1E, [0x00, 0x10, 0x38, 0x7C, 0xFE, 0xFE, 0x00, 0x00]),
    (0x1F, [0x00, 0xFE, 0xFE, 0x7C, 0x38, 0x10, 0x00, 0x00]),
    (0x7F, [0x00, 0x10, 0x28, 0x44, 0x82, 0x82, 0xFE, 0x00]),
    (0x91, [0x00, 0x00, 0x6C, 0x12, 0x7E, 0x90, 0x6E, 0x00]),
    (0x92, [0x3E, 0x50, 0x90, 0xFE, 0x90, 0x90, 0x9E, 0x00]),
    (0x9B, [0x10, 0x38, 0x54, 0x50, 0x54, 0x38, 0x10, 0x00]),
    (0x9D, [0x44, 0x44, 0x28, 0x7C, 0x10, 0x7C, 0x10, 0x00]),
    (0x9E, [0xE0, 0x90, 0x90, 0xE4, 0x8E, 0x84, 0x86, 0x00]),
    (0x9F, [0x0C, 0x12, 0x10, 0x7C, 0x10, 0x10, 0x90, 0x60]),
    (0xA6, [0x38, 0x04, 0x3C, 0x44, 0x3C, 0x00, 0x7C, 0x00]),
    (0xA7, [0x38, 0x44, 0x44, 0x44, 0x38, 0x00, 0x7C, 0x00]),
    (0xA8, [0x10, 0x00, 0x10, 0x20, 0x40, 0x44, 0x38, 0x00]),
    (0xA9, [0x00, 0x00, 0x00, 0x7E, 0x40, 0x40, 0x00, 0x00]),
    (0xAA, [0x00, 0x00, 0x00, 0x7E, 0x02, 0x02, 0x00, 0x00]),
    (0xAB, [0x40, 0xC4, 0x48, 0x50, 0x2C, 0x42, 0x84, 0x0E]),
    (0xAC, [0x40, 0xC4, 0x48, 0x50, 0x2A, 0x4E, 0x82, 0x02]),
    (0xAD, [0x10, 0x00, 0x10, 0x10, 0x10, 0x10, 0x10, 0x00]),
    (0xAE, [0x00, 0x12, 0x24, 0x48, 0x24, 0x12, 0x00, 0x00]),
    (0xAF, [0x00, 0x48, 0x24, 0x12, 0x24, 0x48, 0x00, 0x00]),
    (0xE0, [0x00, 0x00, 0x34, 0x48, 0x48, 0x48, 0x34, 0x00]),
    (0xE1, [0x38, 0x44, 0x44, 0x78, 0x44, 0x44, 0x78, 0x40]),
    (0xE2, [0x7C, 0x40, 0x40, 0x40, 0x40, 0x40, 0x40, 0x00]),
    (0xE3, [0x00, 0x00, 0x7E, 0x24, 0x24, 0x24, 0x24, 0x00]),
    (0xE4, [0x7C, 0x40, 0x20, 0x10, 0x20, 0x40, 0x7C, 0x00]),
    (0xE5, [0x00, 0x00, 0x3E, 0x48, 0x48, 0x48, 0x30, 0x00]),
    (0xE6, [0x00, 0x00, 0x44, 0x44, 0x44, 0x7A, 0x40, 0x80]),
    (0xE7, [0x00, 0x00, 0x7C, 0x10, 0x10, 0x10, 0x0C, 0x00]),
    (0xE8, [0x10, 0x38, 0x54, 0x54, 0x54, 0x38, 0x10, 0x00]),
    (0xE9, [0x38, 0x44, 0x44, 0x7C, 0x44, 0x44, 0x38, 0x00]),
    (0xEA, [0x38, 0x44, 0x44, 0x44, 0x28, 0x28, 0x6C, 0x00]),
    (0xEB, [0x18, 0x20, 0x18, 0x24, 0x44, 0x44, 0x38, 0x00]),
    (0xEC, [0x00, 0x00, 0x6C, 0x92, 0x92, 0x6C, 0x00, 0x00]),
    (0xED, [0x02, 0x04, 0x3C, 0x4A, 0x52, 0x3C, 0x40, 0x80]),
    (0xEE, [0x00, 0x00, 0x3C, 0x40, 0x78, 0x40, 0x3C, 0x00]),
    (0xEF, [0x00, 0x38, 0x44, 0x44, 0x44, 0x44, 0x44, 0x00]),
    (0xF0, [0x00, 0x7C, 0x00, 0x7C, 0x00, 0x7C, 0x00, 0x00]),
    (0xF1, [0x10, 0x10, 0x7C, 0x10, 0x10, 0x00, 0x7C, 0x00]),
    (0xF2, [0x20, 0x10, 0x08, 0x10, 0x20, 0x00, 0x7C, 0x00]),
    (0xF3, [0x08, 0x10, 0x20, 0x10, 0x08, 0x00, 0x7C, 0x00]),
    (0xF4, [0x0C, 0x12, 0x12, 0x10, 0x10, 0x10, 0x10, 0x10]),
    (0xF5, [0x10, 0x10, 0x10, 0x10, 0x10, 0x90, 0x90, 0x60]),
    (0xF6, [0x00, 0x10, 0x00, 0x7C, 0x00, 0x10, 0x00, 0x00]),
    (0xF7, [0x00, 0x32, 0x4C, 0x00, 0x32, 0x4C, 0x00, 0x00]),
    (0xF8, [0x30, 0x48, 0x48, 0x30, 0x00, 0x00, 0x00, 0x00]),
    (0xF9, [0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00]),
    (0xFA, [0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00]),
    (0xFB, [0x0E, 0x08, 0x08, 0x08, 0x48, 0x28, 0x18, 0x00]),
    (0xFC, [0x58, 0x64, 0x44, 0x44, 0x00, 0x00, 0x00, 0x00]),
    (0xFD, [0x30, 0x48, 0x10, 0x20, 0x78, 0x00, 0x00, 0x00]),
    (0xFE, [0x00, 0x00, 0x3C, 0x3C, 0x3C, 0x3C, 0x00, 0x00]),
];

/// The accented letters: the code, the letter under the accent and the accent (two rows above a small letter; for
/// a capital, the capital is drawn five rows high below it).
const ACCENTED: &[(u8, char, [u8; 2])] = &[
    (0x81, 'u', DIAERESIS),
    (0x82, 'e', ACUTE),
    (0x83, 'a', CIRCUMFLEX),
    (0x84, 'a', DIAERESIS),
    (0x85, 'a', GRAVE),
    (0x86, 'a', RING),
    (0x88, 'e', CIRCUMFLEX),
    (0x89, 'e', DIAERESIS),
    (0x8A, 'e', GRAVE),
    (0x8B, 'i', DIAERESIS),
    (0x8C, 'i', CIRCUMFLEX),
    (0x8D, 'i', GRAVE),
    (0x8E, 'A', DIAERESIS),
    (0x8F, 'A', RING),
    (0x90, 'E', ACUTE),
    (0x93, 'o', CIRCUMFLEX),
    (0x94, 'o', DIAERESIS),
    (0x95, 'o', GRAVE),
    (0x96, 'u', CIRCUMFLEX),
    (0x97, 'u', GRAVE),
    (0x98, 'y', DIAERESIS),
    (0x99, 'O', DIAERESIS),
    (0x9A, 'U', DIAERESIS),
    (0xA0, 'a', ACUTE),
    (0xA1, 'i', ACUTE),
    (0xA2, 'o', ACUTE),
    (0xA3, 'u', ACUTE),
    (0xA4, 'n', TILDE),
    (0xA5, 'N', TILDE),
];
const DIAERESIS: [u8; 2] = [0x28, 0x00];
const ACUTE: [u8; 2] = [0x08, 0x10];
const GRAVE: [u8; 2] = [0x20, 0x10];
const CIRCUMFLEX: [u8; 2] = [0x10, 0x28];
const RING: [u8; 2] = [0x10, 0x10];
const TILDE: [u8; 2] = [0x34, 0x58];

/// The CP437 code's glyph as Limoniter's own 8x8 draws it, for every code but the box drawing.
fn own_8x8_table() -> Vec<[u8; 8]> {
    let font = crate::lfont::own_8x8();
    let from_font = |c: char| -> Option<[u8; 8]> {
        let g = font.find_char(c)?;
        let mut rows = [0u8; 8];
        for (y, row) in rows.iter_mut().enumerate() {
            for x in 0..8.min(font.width) {
                if g.pixels.get(y * font.width + x).copied().unwrap_or(0) != 0 {
                    *row |= 0x80 >> x;
                }
            }
        }
        Some(rows)
    };
    let mut table = vec![[0u8; 8]; 256];
    for code in 0x20..0x7Fu8 {
        table[usize::from(code)] = from_font(code as char).unwrap_or([0; 8]);
    }
    if let Some(pound) = from_font('£') {
        table[0x9C] = pound;
    }
    for (code, rows) in DRAWN {
        table[usize::from(*code)] = *rows;
    }
    for (code, letter, accent) in ACCENTED {
        let base = from_font(*letter).unwrap_or([0; 8]);
        let mut g = [0u8; 8];
        g[0] = accent[0];
        g[1] = accent[1];
        if letter.is_ascii_uppercase() {
            for (to, from) in [(2, 0), (3, 1), (4, 3), (5, 5), (6, 6)] {
                g[to] = base[from];
            }
        } else {
            g[2..].copy_from_slice(&base[2..]);
        }
        table[usize::from(*code)] = g;
    }
    // The cedillas: C and c with a hook below.
    for (code, letter) in [(0x80u8, 'C'), (0x87, 'c')] {
        let mut g = from_font(letter).unwrap_or([0; 8]);
        g[7] = 0x30;
        table[usize::from(code)] = g;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(g: &[u16], width: usize) -> Vec<String> {
        g.iter().map(|r| (0..width).map(|x| if r & (0x8000 >> x) != 0 { '#' } else { '.' }).collect()).collect()
    }

    #[test]
    fn box_drawing_joins() {
        // ╔ at 8x8: outer lines meet at the corner, the inner corner one pixel in.
        assert_eq!(
            picture(&box_glyph(0xC9, 8, 8).unwrap(), 8),
            ["........", "........", "..######", "..#.....", "..#.####", "..#.#...", "..#.#...", "..#.#..."]
        );
        // ┼ crosses at the centre.
        assert_eq!(picture(&box_glyph(0xC5, 8, 8).unwrap(), 8)[3], "########");
        // ╬: four inner corners.
        let p = picture(&box_glyph(0xCE, 8, 8).unwrap(), 8);
        assert_eq!(&p[1..6], ["..#.#...", "###.####", "........", "###.####", "..#.#..."]);
        // A horizontal line in the MDA's cell reaches the ninth column, so it joins its neighbour.
        assert_eq!(box_glyph(0xC4, 9, 14).unwrap()[6], 0xFF80);
    }

    #[test]
    fn fonts_have_every_character() {
        let cga = own_cga(true);
        assert_eq!(cga.rows.len(), 2048);
        assert!(cga.glyph(b'A').iter().any(|r| *r != 0));
        // Thick doubles the strokes.
        let thin = own_cga(false);
        assert_eq!(cga.glyph(b'I')[1], thin.glyph(b'I')[1] | thin.glyph(b'I')[1] >> 1);
        let mda = own_mda();
        assert_eq!(mda.rows.len(), 256 * 14);
        let blank: Vec<u8> = (1..=255u8).filter(|c| *c != 0x20 && *c != 0xFF && mda.glyph(*c).iter().all(|r| *r == 0)).collect();
        assert!(blank.is_empty(), "drawn as nothing: {blank:02X?}");
        // An IBM-shaped ROM is read as its layout says.
        let mut rom = vec![0u8; 8192];
        rom[0x41 * 8] = 0x11;
        rom[0x800 + 0x41 * 8 + 5] = 0x22;
        rom[0x1800 + 0x41 * 8] = 0x33;
        assert_eq!(mda_from_rom(&rom).unwrap().glyph(0x41)[0], 0x11);
        assert_eq!(mda_from_rom(&rom).unwrap().glyph(0x41)[13], 0x22);
        assert_eq!(cga_from_rom(&rom, false).unwrap().glyph(0x41)[0], 0x33);
    }
}
