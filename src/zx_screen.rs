//! The ZX Spectrum's screen as the machine keeps it, for the parts of Limoniter that read or make one (Paint's
//! Spectrum pictures, the picture converter, the Ripper): 256x192 pixels, each 8x8 cell with one INK and one PAPER
//! colour (and BRIGHT and FLASH); where each pixel row's bytes are; the Spectrum's colours; and the 48K ROM's letters.
//! A .scr is 6144 bytes of bitmap in the Spectrum's order, then 768 of attributes. Also the points of a line and of
//! an ellipse, which several of the pixel editors draw with, and a PNG read into red, green, blue and alpha.

use eframe::egui::Color32;

pub const BITMAP: usize = 6144;
pub const SCR: usize = BITMAP + 768;

/// Where a pixel row starts in the bitmap: a third of the screen at a time, and within it each character row's
/// first pixel row, then their second, and so on.
pub fn row_offset(y: usize) -> usize {
    ((y & 0xC0) << 5) | ((y & 7) << 8) | ((y & 0x38) << 2)
}

/// A Spectrum colour (0 to 7: black, blue, red, magenta, green, cyan, yellow, white), normal or bright.
pub fn colour(index: u8, bright: bool) -> Color32 {
    let level = if bright { 0xFF } else { 0xD7 };
    let on = |bit: u8| if index & bit != 0 { level } else { 0 };
    Color32::from_rgb(on(2), on(4), on(1))
}

/// A character's eight rows in the 48K ROM's font, as PRINT draws it: space to ©, with £ for ` and © for 127.
pub fn glyph(c: char) -> [u8; 8] {
    let code = match c {
        '£' => 0x60,
        '©' => 0x7F,
        ' '..='\u{7F}' => c as usize,
        _ => b'?' as usize,
    };
    let rom = rustzx_core::zx::roms::ROM_48K;
    let at = 0x3D00 + (code - 32) * 8;
    std::array::from_fn(|row| rom[at + row])
}

/// A screen: a pixel set or not, and each cell's attribute (ink, paper << 3, BRIGHT 64, FLASH 128).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub pixels: Vec<bool>,
    pub attributes: Vec<u8>,
}

impl Default for Screen {
    fn default() -> Self {
        // Black ink on white paper, as the Spectrum starts.
        Screen { pixels: vec![false; 256 * 192], attributes: vec![0x38; 768] }
    }
}

impl Screen {
    /// From a .scr: with or without a +3DOS header, and a bitmap without attributes in black on white.
    pub fn from_scr(bytes: &[u8]) -> Option<Screen> {
        let data = if bytes.starts_with(b"PLUS3DOS") && bytes.len() >= 128 + BITMAP { &bytes[128..] } else { bytes };
        if data.len() < BITMAP {
            return None;
        }
        let mut screen = Screen::default();
        for y in 0..192 {
            for x in 0..256 {
                screen.pixels[y * 256 + x] = data[row_offset(y) + x / 8] & (0x80 >> (x % 8)) != 0;
            }
        }
        if let Some(attributes) = data.get(BITMAP..SCR) {
            screen.attributes.copy_from_slice(attributes);
        }
        Some(screen)
    }

    pub fn to_scr(&self) -> Vec<u8> {
        let mut bytes = vec![0u8; SCR];
        for y in 0..192 {
            for x in 0..256 {
                if self.pixels[y * 256 + x] {
                    bytes[row_offset(y) + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
        bytes[BITMAP..].copy_from_slice(&self.attributes);
        bytes
    }

    /// The colour a pixel shows (FLASH shown as it is first, without swapping); for the tests that compare screens.
    #[cfg(test)]
    pub fn shown(&self, x: usize, y: usize) -> Color32 {
        let attribute = self.attributes[(y / 8) * 32 + x / 8];
        let bright = attribute & 64 != 0;
        if self.pixels[y * 256 + x] { colour(attribute & 7, bright) } else { colour((attribute >> 3) & 7, bright) }
    }

    /// A picture brought in as the picture converter makes it for the Spectrum, as it starts.
    pub fn from_image(image: &crate::quantise::Image) -> Screen {
        crate::retro_convert::convert(image, &crate::retro_convert::Settings::default()).spectrum_screen().unwrap_or_default()
    }
}

/// The points of a line, Bresenham's way.
pub(crate) fn line_points((x0, y0): (i32, i32), (x1, y1): (i32, i32)) -> Vec<(i32, i32)> {
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let (mut x, mut y, mut error) = (x0, y0, dx + dy);
    let mut points = Vec::new();
    loop {
        points.push((x, y));
        if x == x1 && y == y1 {
            break;
        }
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
    }
    points
}

/// The points of an ellipse's edge round (cx, cy) with radii rx and ry, by the midpoint way.
pub(crate) fn ellipse_points((cx, cy): (i32, i32), rx: i32, ry: i32) -> Vec<(i32, i32)> {
    if rx == 0 || ry == 0 {
        return line_points((cx - rx, cy - ry), (cx + rx, cy + ry));
    }
    let mut points = Vec::new();
    let mut four = |x: i32, y: i32| {
        points.extend([(cx + x, cy + y), (cx - x, cy + y), (cx + x, cy - y), (cx - x, cy - y)]);
    };
    let (a2, b2) = (i64::from(rx * rx), i64::from(ry * ry));
    let (mut x, mut y) = (0i64, i64::from(ry));
    // The flatter part, stepping across, then the steeper, stepping down.
    let mut d = b2 - a2 * i64::from(ry) + a2 / 4;
    while b2 * x <= a2 * y {
        four(x as i32, y as i32);
        if d < 0 {
            d += b2 * (2 * x + 3);
        } else {
            d += b2 * (2 * x + 3) + a2 * (2 - 2 * y);
            y -= 1;
        }
        x += 1;
    }
    let mut d = b2 * (2 * x + 1) * (2 * x + 1) / 4 + a2 * (y - 1) * (y - 1) - a2 * b2;
    while y >= 0 {
        four(x as i32, y as i32);
        if d > 0 {
            d += a2 * (3 - 2 * y);
        } else {
            d += b2 * (2 * x + 2) + a2 * (3 - 2 * y);
            x += 1;
        }
        y -= 1;
    }
    points
}

/// The points along a filled ellipse's rows: each row's y and its first and last x.
pub(crate) fn ellipse_rows((cx, cy): (i32, i32), rx: i32, ry: i32) -> Vec<(i32, i32, i32)> {
    if ry == 0 {
        return vec![(cy, cx - rx, cx + rx)];
    }
    (-ry..=ry)
        .map(|dy| {
            let t = f64::from(dy) / f64::from(ry);
            let half = (f64::from(rx) * (1.0 - t * t).max(0.0).sqrt()).round() as i32;
            (cy + dy, cx - half, cx + half)
        })
        .collect()
}

/// A PNG's size and its pixels as red, green, blue and alpha.
pub fn read_png(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or(crate::i18n::tr("The picture is too big."))?];
    let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    let (width, height) = (info.width as usize, info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer[..width * height * 4].to_vec(),
        png::ColorType::Rgb => buffer[..width * height * 3].chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buffer[..width * height * 2].chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => buffer[..width * height].iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
    };
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests;
