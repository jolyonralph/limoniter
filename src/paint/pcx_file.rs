//! ZSoft PC Paintbrush pictures (.pcx) as Limonite Paint reads and writes them: 1 bit (black and white), 2 bits (CGA's
//! four colours, with the CGA palette byte), 1 bit in 4 planes (EGA and VGA's sixteen colours), 8 bits with the 256
//! colours at the end of the file, and 24-bit colour (8 bits in 3 planes). Versions 0 to 5 are read; version 2 (with
//! the header's palette) and 5 (with the trailing palette) are written.
//!
//! The header is 128 bytes: 0x0A, the version, the packing (1, run-length), the bits for a pixel in one plane, the
//! corners of the picture, the DPI across and down, a 16-colour palette, a reserved byte, the planes, the bytes in a
//! row of one plane (even), the palette's kind and the size of the screen it was drawn on. Rows are packed one plane
//! after the other, and a run never crosses a row: a byte with its top two bits set says that the next byte comes
//! that many times (the low six bits, 1 to 63), any other byte is itself, and a lone byte of 0xC0 or more is written
//! as a run of one.
//!
//! CGA's pictures keep no RGB palette. The high half of the header's first palette byte is the background colour
//! (0 to 15) and the top bits of the fourth byte say which palette it is: bit 7 for the cyan, magenta and white one,
//! bit 6 for high intensity, bit 5 for the unofficial cyan, red and white one (mode 5).

use super::flatten;
use super::format::{self, Format, Kind};
use super::page::{Page, Surface};
use super::palette::{Palette, Rgb};
use crate::i18n::tr;

/// What a decoded file holds before it is made into a page.
struct Decoded {
    width: usize,
    height: usize,
    /// Palette indexes, or empty for a 24-bit picture.
    index: Vec<u8>,
    rgb: Vec<Rgb>,
    /// The colours of the file (for 2 bits in CGA's way, the four the palette byte says).
    palette: Vec<Rgb>,
    /// How many colours the pixels can name: 2, 4, 16 or 256.
    depth_colours: usize,
    /// Whether the palette is CGA's (the byte), and the background and the preset it makes.
    cga: Option<(Rgb, &'static str)>,
    aspect: f32,
}

fn le16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn put16(out: &mut [u8], at: usize, v: usize) {
    out[at..at + 2].copy_from_slice(&(v.min(0xFFFF) as u16).to_le_bytes());
}

/// The colours CGA's sixteen are (as the presets have them).
fn cga16() -> Vec<Rgb> {
    format::preset("pc-cga-160").map(|f| f.palette).unwrap_or_default()
}

/// The run-length packing of one row of one plane.
fn pack_row(row: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < row.len() {
        let b = row[i];
        let mut n = 1;
        while i + n < row.len() && row[i + n] == b && n < 63 {
            n += 1;
        }
        if n > 1 || b >= 0xC0 {
            out.push(0xC0 | n as u8);
        }
        out.push(b);
        i += n;
    }
}

/// The bytes of a plane's row, `bits` bits for each pixel (1, 2, 4 or 8), the leftmost in the top bits.
fn pack_pixels(values: impl Iterator<Item = u8>, bits: usize, bytes: usize) -> Vec<u8> {
    let mut row = vec![0u8; bytes];
    for (x, v) in values.enumerate() {
        let at = x * bits;
        row[at / 8] |= (v & ((1u16 << bits) - 1) as u8) << (8 - bits - at % 8);
    }
    row
}

/// The PCX of a picture, kept in the kind its colours need: 1 bit, CGA's 2 bits, EGA's 4 planes, 256 colours or 24-bit.
pub fn pcx_bytes(page: &Page) -> Result<Vec<u8>, String> {
    let flat = flatten::flatten(page);
    let (w, h) = (page.width, page.height);
    if w == 0 || h == 0 || w > 65535 || h > 65535 {
        return Err(tr("This picture's size can't be kept in a PCX file.").to_string());
    }
    let colours = if page.is_indexed() { page.palette.len() } else { 0 };
    let (bits, planes) = match colours {
        0 => (8, 3),
        1..=2 => (1, 1),
        3..=4 => (2, 1),
        5..=16 => (1, 4),
        _ => (8, 1),
    };
    let row_bytes = ((w * bits).div_ceil(8) + 1) & !1;
    let mut head = vec![0u8; 128];
    head[0] = 0x0A;
    head[1] = if bits == 8 && planes == 1 { 5 } else { 2 };
    head[2] = 1;
    head[3] = bits as u8;
    put16(&mut head, 8, w - 1);
    put16(&mut head, 10, h - 1);
    let vdpi = 100.0f32;
    put16(&mut head, 12, (vdpi / page.aspect.clamp(0.05, 20.0)).round() as usize);
    put16(&mut head, 14, vdpi as usize);
    head[65] = planes as u8;
    put16(&mut head, 66, row_bytes);
    head[68] = 1;
    put16(&mut head, 70, w);
    put16(&mut head, 72, h);
    let pal: Vec<Rgb> = if page.is_indexed() { page.palette.colours.clone() } else { Vec::new() };
    let cga_style = colours == 4 && page.format.id.starts_with("pc-cga-") && page.format.id != "pc-cga-640" && page.format.id != "pc-cga-composite";
    if cga_style {
        let cga = cga16();
        let nearest = (0..16).min_by_key(|&i| dist(cga[i], pal[0])).unwrap_or(0);
        head[16] = (nearest as u8) << 4;
        let mode5 = page.format.id.starts_with("pc-cga-5");
        let palette1 = page.format.id.starts_with("pc-cga-1-");
        let intensity = pal[1].contains(&0xFF);
        head[19] = (u8::from(palette1) << 7) | (u8::from(intensity) << 6) | (u8::from(mode5) << 5);
    } else {
        for (i, c) in pal.iter().take(16).enumerate() {
            head[16 + i * 3..19 + i * 3].copy_from_slice(c);
        }
    }
    let mut out = head;
    for y in 0..h {
        let line = y * w..(y + 1) * w;
        match (bits, planes) {
            (8, 3) => {
                for p in 0..3 {
                    pack_row(&pack_pixels(flat.rgb[line.clone()].iter().map(|c| c[p]), 8, row_bytes), &mut out);
                }
            }
            (1, 4) => {
                for p in 0..4 {
                    pack_row(&pack_pixels(flat.index[line.clone()].iter().map(|&i| i >> p & 1), 1, row_bytes), &mut out);
                }
            }
            _ => pack_row(&pack_pixels(flat.index[line].iter().copied(), bits, row_bytes), &mut out),
        }
    }
    if bits == 8 && planes == 1 {
        out.push(0x0C);
        for i in 0..256 {
            out.extend_from_slice(&pal.get(i).copied().unwrap_or([0, 0, 0]));
        }
    }
    Ok(out)
}

fn dist(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).pow(2)).sum()
}

/// Whether the bytes are a PCX file Paint reads.
pub fn looks_like(bytes: &[u8]) -> bool {
    header_ok(bytes).is_some()
}

struct Head {
    version: u8,
    bits: usize,
    planes: usize,
    width: usize,
    height: usize,
    row: usize,
}

fn header_ok(b: &[u8]) -> Option<Head> {
    if b.len() < 129 || b[0] != 0x0A || !matches!(b[1], 0 | 2..=5) || b[2] != 1 {
        return None;
    }
    let (x0, y0, x1, y1) = (le16(b, 4), le16(b, 6), le16(b, 8), le16(b, 10));
    let head = Head { version: b[1], bits: usize::from(b[3]), planes: usize::from(b[65]), width: x1.checked_sub(x0)? + 1, height: y1.checked_sub(y0)? + 1, row: le16(b, 66) };
    let kind = matches!((head.bits, head.planes), (1, 1..=4) | (2 | 4, 1) | (8, 1 | 3));
    (kind && head.row * 8 >= head.width * head.bits && head.width * head.height <= 16384 * 16384).then_some(head)
}

/// The header's palette as colours, with the levels a very old file kept in the top two bits spread out.
fn header_palette(b: &[u8], n: usize) -> Vec<Rgb> {
    let raw: Vec<Rgb> = (0..n).map(|i| [b[16 + i * 3], b[17 + i * 3], b[18 + i * 3]]).collect();
    let coarse = raw.iter().flatten().all(|v| v & 0x3F == 0) && raw.iter().flatten().any(|&v| v != 0);
    if coarse { raw.iter().map(|c| c.map(|v| (v >> 6) * 85)).collect() } else { raw }
}

fn decode_pcx(b: &[u8]) -> Result<Decoded, String> {
    let h = header_ok(b).ok_or_else(|| tr("This isn't a PCX picture of a kind Paint knows.").to_string())?;
    let (w, ht) = (h.width, h.height);
    let line = h.row * h.planes;
    let mut data = Vec::with_capacity(line * ht);
    let mut at = 128;
    while data.len() < line * ht && at < b.len() {
        let c = b[at];
        at += 1;
        if c >= 0xC0 {
            let v = b.get(at).copied().unwrap_or(0);
            at += 1;
            data.extend(std::iter::repeat_n(v, usize::from(c & 0x3F)));
        } else {
            data.push(c);
        }
    }
    data.resize(line * ht, 0);
    let pixel = |row: &[u8], x: usize, bits: usize| -> u8 {
        let at = x * bits;
        (row[at / 8] >> (8 - bits - at % 8)) & ((1u16 << bits) - 1) as u8
    };
    let (mut index, mut rgb) = (Vec::new(), Vec::new());
    for y in 0..ht {
        let rows = &data[y * line..(y + 1) * line];
        let plane = |p: usize| &rows[p * h.row..(p + 1) * h.row];
        match (h.bits, h.planes) {
            (8, 3) => rgb.extend((0..w).map(|x| [plane(0)[x], plane(1)[x], plane(2)[x]])),
            (1, n) => index.extend((0..w).map(|x| (0..n).fold(0u8, |v, p| v | pixel(plane(p), x, 1) << p))),
            (bits, _) => index.extend((0..w).map(|x| pixel(plane(0), x, bits))),
        }
    }
    let depth_colours = match (h.bits, h.planes) {
        (8, 3) => 0,
        (8, _) => 256,
        (b, p) => 1 << (b * p),
    };
    let mut cga = None;
    let palette = match depth_colours {
        256 => {
            let at = b.len().checked_sub(769).filter(|&a| a >= 128 && b[a] == 0x0C);
            match at {
                Some(a) => b[a + 1..].chunks(3).map(|c| [c[0], c[1], c[2]]).collect(),
                None => (0..=255u8).map(|i| [i, i, i]).collect(),
            }
        }
        2 => {
            let p = header_palette(b, 2);
            if h.version >= 2 && h.version != 3 && p[0] != p[1] { p } else { vec![[0, 0, 0], [255, 255, 255]] }
        }
        4 => {
            let flags = b[19];
            let cga_style = h.version != 0 && b[17] == 0 && b[18] == 0 && b[20] == 0 && b[21] == 0 && flags & 0x1F == 0 && (b[16] & 0x0F == 0);
            if cga_style {
                let bright = flags & 0x40 != 0;
                let id = match (flags & 0x80 != 0, flags & 0x20 != 0, bright) {
                    (_, true, false) => "pc-cga-5-low",
                    (_, true, true) => "pc-cga-5-high",
                    (true, _, false) => "pc-cga-1-low",
                    (true, _, true) => "pc-cga-1-high",
                    (false, _, false) => "pc-cga-0-low",
                    (false, _, true) => "pc-cga-0-high",
                };
                let mut colours = format::preset(id).map(|f| f.palette).unwrap_or_default();
                colours[0] = cga16()[usize::from(b[16] >> 4)];
                cga = Some((colours[0], id));
                colours
            } else {
                let p = header_palette(b, 4);
                if h.version >= 2 { p } else { vec![[0, 0, 0], [0, 170, 170], [170, 0, 170], [170, 170, 170]] }
            }
        }
        0 => Vec::new(),
        _ => if h.version == 0 || h.version == 3 { cga16() } else { header_palette(b, 16) },
    };
    let (hd, vd) = (le16(b, 12), le16(b, 14));
    let aspect = if hd > 0 && vd > 0 && (0.2..5.0).contains(&(vd as f32 / hd as f32)) { vd as f32 / hd as f32 } else { 1.0 };
    Ok(Decoded { width: w, height: ht, index, rgb, palette, depth_colours, cga, aspect })
}

/// The preset of a machine that a picture of this size and depth is a picture of, where there is one.
fn preset_for(d: &Decoded) -> Option<&'static str> {
    Some(match (d.width, d.height, d.depth_colours) {
        (720, 348, 2) => "pc-hercules-white",
        (720, 348, 16) => "pc-hercules-incolor",
        (640, 200, 2) => "pc-cga-640",
        (640, 200, 4) => "pc-tandy-640",
        (640, 200, 16) => "pc-amstrad-pc1512",
        (320, 200, 4) => d.cga?.1,
        (320, 200, 16) => "pc-ega-320",
        (320, 200, 256) => "pc-vga-13h",
        (160, 200, 16) => "pc-tandy-160",
        (160, 100, 16) => "pc-cga-160",
        (640, 350, 16) => "pc-ega-640",
        (640, 350, 4) => "pc-ega-mono",
        (640, 400, 2) => "pc-olivetti-m24",
        (640, 480, 2) => "pc-vga-11h",
        (640, 480, 16) => "pc-vga-12h",
        (640, 480, 256) => "pc-svga",
        (320, 240, 256) => "pc-vga-modex",
        _ => return None,
    })
}

/// A PCX file as a one-layer picture: of the machine's preset where its size and colours match one, else of a custom
/// page with the file's palette (or true colour).
pub fn decode(bytes: &[u8]) -> Result<Page, String> {
    let d = decode_pcx(bytes)?;
    let (w, h) = (d.width, d.height);
    let solid = |page: &mut Page, surface: Surface| {
        page.layers[0].surface = surface;
        page.layers[0].mask.fill(255);
    };
    if d.depth_colours == 0 {
        let mut f = Format::custom(w, h, 256);
        f.kind = Kind::TrueColour;
        let mut page = Page::new(f);
        page.aspect = d.aspect;
        solid(&mut page, Surface::Rgb(d.rgb));
        return Ok(page);
    }
    let preset = preset_for(&d).and_then(format::preset).filter(|f| f.palette.len() == d.depth_colours);
    let mut page;
    match preset {
        Some(f) => {
            page = super::editor::new_page(f);
            if !page.format.fixed {
                for (i, c) in d.palette.iter().enumerate().take(page.palette.len()) {
                    page.palette.set(i as u8, *c);
                }
            } else if let Some((background, _)) = d.cga {
                page.palette.set(0, background);
            }
        }
        None => {
            let mut colours = d.palette.clone();
            colours.resize(d.depth_colours.max(2), [0, 0, 0]);
            let mut f = Format::custom(w, h, colours.len());
            f.palette = colours.clone();
            f.depth = 8;
            page = Page::new(f);
            page.palette = Palette::new(colours, 8);
            page.aspect = d.aspect;
        }
    }
    solid(&mut page, Surface::Indexed(d.index));
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;

    /// A picture of this preset (or custom, with this many colours) with a pattern in it.
    fn patterned(page: &mut Page) {
        let n = page.palette.len().max(2);
        let (w, h) = (page.width, page.height);
        let v: Vec<u8> = (0..w * h).map(|i| ((i / 3 + i / w) % n) as u8).collect();
        page.layers[0].surface = Surface::Indexed(v);
    }

    fn indexes(page: &Page) -> Vec<u8> {
        flatten::flatten(page).index
    }

    fn round(id: &str) -> (Page, Page, Vec<u8>) {
        let mut page = new_page(format::preset(id).unwrap());
        patterned(&mut page);
        let bytes = pcx_bytes(&page).unwrap();
        let back = decode(&bytes).unwrap();
        (page, back, bytes)
    }

    #[test]
    fn a_one_bit_picture_round_trips_as_a_hercules_page() {
        let (page, back, bytes) = round("pc-hercules-white");
        assert_eq!((bytes[0], bytes[1], bytes[2], bytes[3], bytes[65]), (0x0A, 2, 1, 1, 1));
        assert_eq!(back.format.id, "pc-hercules-white");
        assert_eq!(indexes(&back), indexes(&page));
    }

    #[test]
    fn cga_keeps_its_palette_byte_and_background() {
        let mut page = new_page(format::preset("pc-cga-1-high").unwrap());
        patterned(&mut page);
        page.palette.set(0, [0, 0, 170]);
        let bytes = pcx_bytes(&page).unwrap();
        assert_eq!((bytes[3], bytes[65]), (2, 1));
        assert_eq!(bytes[16] >> 4, 1, "blue is the background");
        assert_eq!(bytes[19] & 0xE0, 0xC0, "palette 1 and high intensity");
        let back = decode(&bytes).unwrap();
        assert_eq!(back.format.id, "pc-cga-1-high");
        assert_eq!(back.palette.colours[0], [0, 0, 170]);
        assert_eq!(indexes(&back), indexes(&page));
        let mode5 = new_page(format::preset("pc-cga-5-low").unwrap());
        assert_eq!(decode(&pcx_bytes(&mode5).unwrap()).unwrap().format.id, "pc-cga-5-low");
    }

    #[test]
    fn ega_in_four_planes_round_trips_with_its_palette() {
        let mut page = new_page(format::preset("pc-ega-640").unwrap());
        patterned(&mut page);
        page.palette.set(3, [255, 85, 255]);
        let bytes = pcx_bytes(&page).unwrap();
        assert_eq!((bytes[3], bytes[65], u16::from_le_bytes([bytes[66], bytes[67]])), (1, 4, 80));
        let back = decode(&bytes).unwrap();
        assert_eq!(back.format.id, "pc-ega-640");
        assert_eq!(back.palette.colours, page.palette.colours);
        assert_eq!(indexes(&back), indexes(&page));
    }

    #[test]
    fn a_256_colour_picture_keeps_its_palette_at_the_end() {
        let (page, back, bytes) = round("pc-vga-13h");
        assert_eq!((bytes[1], bytes[3], bytes[65]), (5, 8, 1));
        assert_eq!(bytes[bytes.len() - 769], 0x0C);
        assert_eq!(back.format.id, "pc-vga-13h");
        assert_eq!(back.palette.colours, page.palette.colours);
        assert_eq!(indexes(&back), indexes(&page));
    }

    #[test]
    fn a_picture_of_no_machine_comes_back_as_a_custom_page() {
        let mut page = new_page(Format::custom(37, 11, 8));
        patterned(&mut page);
        let back = decode(&pcx_bytes(&page).unwrap()).unwrap();
        assert_eq!((back.format.id, back.width, back.height, back.palette.len()), ("custom", 37, 11, 16));
        assert_eq!(indexes(&back), indexes(&page));
    }

    #[test]
    fn true_colour_is_written_in_three_planes() {
        let mut f = Format::custom(5, 3, 256);
        f.kind = Kind::TrueColour;
        let mut page = Page::new(f);
        page.layers[0].surface = Surface::Rgb((0..15).map(|i| [i * 10, 255 - i, i]).collect());
        let bytes = pcx_bytes(&page).unwrap();
        assert_eq!((bytes[3], bytes[65]), (8, 3));
        let back = decode(&bytes).unwrap();
        assert_eq!(flatten::flatten(&back).rgb, flatten::flatten(&page).rgb);
    }

    #[test]
    fn the_run_length_packing_is_the_one_paintbrush_writes() {
        let mut out = Vec::new();
        pack_row(&[1, 1, 1, 7, 0xC5, 0xC5, 9], &mut out);
        assert_eq!(out, [0xC3, 1, 7, 0xC2, 0xC5, 9]);
        let mut long = Vec::new();
        pack_row(&[4; 70], &mut long);
        assert_eq!(long, [0xFF, 4, 0xC7, 4]);
        let mut lone = Vec::new();
        pack_row(&[0xC0], &mut lone);
        assert_eq!(lone, [0xC1, 0xC0]);
    }

    #[test]
    fn dpi_and_screen_size_are_written() {
        let (_, _, bytes) = round("pc-hercules-white");
        let f = |at| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        assert_eq!((f(8), f(10), f(70), f(72)), (719, 347, 720, 348));
        assert!(f(12) > f(14), "a Hercules pixel is narrower, so there are more of them to the inch across");
    }

    #[test]
    fn a_small_hand_made_file_is_read() {
        // 4x2, one bit in one plane, version 5, rows "1010" and "0111" in the top bits, packed.
        let mut b = vec![0u8; 128];
        b[0] = 0x0A;
        b[1] = 5;
        b[2] = 1;
        b[3] = 1;
        b[8] = 3;
        b[10] = 1;
        b[65] = 1;
        b[66] = 2;
        b.extend_from_slice(&[0xA0, 0x00, 0x70, 0x00]);
        let page = decode(&b).unwrap();
        assert_eq!((page.width, page.height), (4, 2));
        assert_eq!(indexes(&page), [1, 0, 1, 0, 0, 1, 1, 1]);
        // 2 bits, CGA: background 3, palette 0 low. Pixels 0,1,2,3.
        let mut c = vec![0u8; 128];
        c[0] = 0x0A;
        c[1] = 3;
        c[2] = 1;
        c[3] = 2;
        c[8] = 3;
        c[65] = 1;
        c[66] = 2;
        c[16] = 3 << 4;
        c.extend_from_slice(&[0b00011011, 0]);
        let page = decode(&c).unwrap();
        assert_eq!(indexes(&page), [0, 1, 2, 3]);
        assert_eq!(page.palette.colours[0], cga16()[3]);
        assert_eq!(page.palette.colours[2], [170, 0, 0]);
    }

    #[test]
    fn what_isnt_a_pcx_is_refused() {
        assert!(!looks_like(b"hello"));
        assert!(decode(&[0x0A; 200]).is_err());
    }
}
