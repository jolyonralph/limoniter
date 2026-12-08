//! A font made from an outline font (TrueType or OpenType, from the computer or a file): each character drawn at the
//! cell's size by the renderer Paint's text uses, and thresholded to pixels. The glyphs are keyed by their characters,
//! so the result maps to any machine.
#![allow(dead_code)]

use crate::lfont::{Font, Glyph, Key};
use crate::paint::text::{self, Face, FontSpec};

/// The size to set the face at so that a line of it fits the cell's height.
pub fn fitted_size(face: &Face, height: usize) -> i32 {
    let want = height as i32;
    for size in (text::LEAST_SIZE..=text::MOST_SIZE.min(want * 2)).rev() {
        let spec = FontSpec { face: face.clone(), size, ..FontSpec::default() };
        if text::render(&spec, "Hgy", 64, 0).line_height <= want {
            return size;
        }
    }
    text::LEAST_SIZE
}

/// The characters drawn into cells of `width` by `height`, a pixel on where at least `threshold` (0 to 255) is covered.
pub fn from_outline(face: &Face, width: usize, height: usize, chars: &[char], threshold: u8) -> Font {
    let size = fitted_size(face, height);
    let spec = FontSpec { face: face.clone(), size, ..FontSpec::default() };
    let mut font = Font::blank(&spec.name(), width, height, 1);
    for &c in chars {
        if c.is_control() {
            continue;
        }
        let r = text::render(&spec, &c.to_string(), (width as i32 * 4).max(16), 0);
        let mut pixels = vec![0u8; width * height];
        for y in 0..height {
            for x in 0..width {
                if r.bitmap.at(x as i32, y as i32) >= threshold.max(1) {
                    pixels[y * width + x] = 1;
                }
            }
        }
        font.glyphs.push(Glyph { key: Key::Char(c), pixels, pins: Vec::new() });
    }
    font
}

/// The printable ASCII characters and the Latin-1 ones after it, the usual starting set.
pub fn latin_chars() -> Vec<char> {
    (0x20u32..0x7F).chain(0xA1..=0xFF).filter_map(char::from_u32).collect()
}

#[cfg(test)]
#[path = "font_ttf_tests.rs"]
mod tests;
