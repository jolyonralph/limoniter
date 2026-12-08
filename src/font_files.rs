//! A font's files: raw bytes (a row a byte, as the machines keep a set), the C64's `.prg` and `.64c` with their load
//! address, the Next's 4-bit tiles, Game Boy and NES CHR (two bitplanes), Linux's PSF (1 and 2) and the X BDF, and
//! source in any of the table generator's forms. Raw files hold the glyphs in the machine's order when a machine is
//! given (see `font_map`), or the font's own.
#![allow(dead_code)]

use crate::font_map::{self, Machine};
use crate::lfont::{Font, Glyph, Key};

/// What a font can be saved as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    Lfont,
    Raw,
    Prg,
    Chr2,
    Psf1,
    Psf2,
    Bdf,
}

impl Export {
    pub const ALL: [Export; 7] = [Export::Lfont, Export::Raw, Export::Prg, Export::Chr2, Export::Psf1, Export::Psf2, Export::Bdf];

    pub fn name(self) -> &'static str {
        match self {
            Export::Lfont => "Limoniter font (.lfont)",
            Export::Raw => "Raw bytes (.bin, .ch8, .udg, .chr, .fnt)",
            Export::Prg => "C64 program with load address (.prg, .64c)",
            Export::Chr2 => "Game Boy and NES tiles (.chr)",
            Export::Psf1 => "Linux console font (.psf, 1)",
            Export::Psf2 => "Linux console font (.psf, 2)",
            Export::Bdf => "X bitmap font (.bdf)",
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Export::Lfont => "lfont",
            Export::Raw => "bin",
            Export::Prg => "prg",
            Export::Chr2 => "chr",
            Export::Psf1 | Export::Psf2 => "psf",
            Export::Bdf => "bdf",
        }
    }
}

/// The packed glyphs: in a machine's order (its first region, the font's glyphs at their codes) or the font's own.
pub fn raw_bytes(font: &Font, machine: Option<&'static Machine>, base: Option<&[u8]>) -> Vec<u8> {
    match machine {
        Some(m) => font_map::compile(font, m, base).region_bytes(font, 0, base),
        None => font.glyphs.iter().flat_map(|g| font.pack(g)).collect(),
    }
}

/// The bytes with a two-byte load address in front, as the C64's .prg and .64c have.
pub fn prg_bytes(font: &Font, machine: Option<&'static Machine>, load: u16) -> Vec<u8> {
    let mut out = load.to_le_bytes().to_vec();
    out.extend(raw_bytes(font, machine, None));
    out
}

/// Game Boy and NES tiles: 16 bytes for an 8x8 tile, the low bits of each row then the high bits (two bitplanes).
pub fn chr2_bytes(font: &Font, machine: Option<&'static Machine>) -> Result<Vec<u8>, String> {
    if !font.width.is_multiple_of(8) || !font.height.is_multiple_of(8) || font.depth > 2 {
        return Err(crate::i18n::tr("Game Boy and NES tiles are 8\u{D7}8 pixels of at most 4 colours.").to_string());
    }
    let order: Vec<Option<&Glyph>> = match machine {
        Some(m) => {
            let c = font_map::compile(font, m, None);
            (0..m.regions[0].count).map(|i| c.slots.get(&m.regions[0].first.wrapping_add(i as u8)).map(|g| &font.glyphs[*g])).collect()
        }
        None => font.glyphs.iter().map(Some).collect(),
    };
    let mut out = Vec::new();
    for g in order {
        for ty in 0..font.height / 8 {
            for tx in 0..font.width / 8 {
                let (mut lo, mut hi) = ([0u8; 8], [0u8; 8]);
                if let Some(g) = g {
                    for y in 0..8 {
                        for x in 0..8 {
                            let v = g.pixels[(ty * 8 + y) * font.width + tx * 8 + x];
                            lo[y] |= (v & 1) << (7 - x);
                            hi[y] |= ((v >> 1) & 1) << (7 - x);
                        }
                    }
                }
                out.extend(lo);
                out.extend(hi);
            }
        }
    }
    Ok(out)
}

/// Glyphs from Game Boy / NES tiles.
pub fn chr2_font(bytes: &[u8]) -> Font {
    let mut font = Font::blank("Tiles", 8, 8, 2);
    for (n, tile) in bytes.as_chunks::<16>().0.iter().enumerate() {
        let mut pixels = vec![0u8; 64];
        for y in 0..8 {
            for x in 0..8 {
                pixels[y * 8 + x] = ((tile[y] >> (7 - x)) & 1) | (((tile[8 + y] >> (7 - x)) & 1) << 1);
            }
        }
        font.glyphs.push(Glyph { key: Key::Name(format!("tile{n}")), pixels, pins: Vec::new() });
    }
    font
}

fn one_bit(font: &Font) -> Result<(), String> {
    if font.depth != 1 {
        return Err(crate::i18n::tr("This kind of file holds one-bit glyphs only.").to_string());
    }
    Ok(())
}

/// The glyph characters, in the order the font has them, each as UTF-8 for a PSF's table.
fn psf_table(font: &Font, ending: &[u8]) -> Vec<u8> {
    let mut t = Vec::new();
    for g in &font.glyphs {
        if let Key::Char(c) = g.key {
            let mut b = [0u8; 4];
            t.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        }
        t.extend_from_slice(ending);
    }
    t
}

pub fn psf_bytes(font: &Font, version: u8) -> Result<Vec<u8>, String> {
    one_bit(font)?;
    let glyphs: Vec<u8> = font.glyphs.iter().flat_map(|g| font.pack(g)).collect();
    let n = font.glyphs.len() as u32;
    if version == 1 {
        if font.width != 8 || (n != 256 && n != 512) {
            return Err(crate::i18n::tr("PSF 1 holds 256 or 512 glyphs, 8 pixels wide.").to_string());
        }
        // The table is two bytes a code unit (UCS-2), FFFF ending a glyph's entry.
        let mut out = vec![0x36, 0x04, if n == 512 { 3 } else { 2 }, font.height as u8];
        out.extend(glyphs);
        for g in &font.glyphs {
            if let Key::Char(c) = g.key
                && (c as u32) < 0xFFFF
            {
                out.extend((c as u32 as u16).to_le_bytes());
            }
            out.extend([0xFF, 0xFF]);
        }
        Ok(out)
    } else {
        let mut out = vec![0x72, 0xb5, 0x4a, 0x86];
        for v in [0u32, 32, 1, n, font.glyph_bytes() as u32, font.height as u32, font.width as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(glyphs);
        out.extend(psf_table(font, &[0xFF]));
        Ok(out)
    }
}

pub fn psf_font(bytes: &[u8]) -> Result<Font, String> {
    let bad = || crate::i18n::tr("This isn't a PSF font file.").to_string();
    let (header, n, width, height, has_table, wide_table) = if bytes.starts_with(&[0x36, 0x04]) {
        let n = if bytes.get(2).copied().unwrap_or(0) & 1 == 1 { 512 } else { 256 };
        (4usize, n, 8usize, usize::from(*bytes.get(3).ok_or_else(bad)?), bytes.get(2).copied().unwrap_or(0) & 6 != 0, true)
    } else if bytes.starts_with(&[0x72, 0xb5, 0x4a, 0x86]) && bytes.len() >= 32 {
        let u = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        (u(8), u(16), u(28), u(24), u(12) & 1 == 1, false)
    } else {
        return Err(bad());
    };
    if width == 0 || height == 0 || width > 64 || height > 64 {
        return Err(bad());
    }
    let mut font = Font::blank("PSF font", width, height, 1);
    let size = font.glyph_bytes();
    let body = bytes.get(header..header + n * size).ok_or_else(bad)?;
    // The characters each glyph stands for, from the table if it has one, else the code itself.
    let mut chars: Vec<Option<char>> = (0..n).map(|i| char::from_u32(i as u32).filter(|c| !c.is_control())).collect();
    if has_table {
        let table = &bytes[header + n * size..];
        chars = vec![None; n];
        if wide_table {
            let units: Vec<u16> = table.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            for (i, entry) in units.split(|u| *u == 0xFFFF).take(n).enumerate() {
                chars[i] = entry.first().and_then(|u| char::from_u32(u32::from(*u)));
            }
        } else {
            for (i, entry) in table.split(|b| *b == 0xFF).take(n).enumerate() {
                chars[i] = std::str::from_utf8(entry.split(|b| *b == 0xFE).next().unwrap_or(&[])).ok().and_then(|s| s.chars().next());
            }
        }
    }
    for (i, chunk) in body.chunks_exact(size).enumerate() {
        let key = match chars[i] {
            Some(c) if font.find_char(c).is_none() => Key::Char(c),
            _ => Key::Name(format!("glyph{i}")),
        };
        font.glyphs.push(Glyph { key, pixels: font.unpack(chunk), pins: Vec::new() });
    }
    Ok(font)
}

pub fn bdf_bytes(font: &Font) -> Result<Vec<u8>, String> {
    one_bit(font)?;
    let mut s = String::from("STARTFONT 2.1\n");
    s += &format!("FONT -limoniter-{}-medium-r-normal--{}-{}-75-75-c-{}-iso10646-1\n", font.name.replace(' ', "_"), font.height, font.height * 10, font.width * 10);
    s += &format!("SIZE {} 75 75\nFONTBOUNDINGBOX {} {} 0 0\n", font.height, font.width, font.height);
    let chars: Vec<&Glyph> = font.glyphs.iter().filter(|g| g.key.character().is_some()).collect();
    s += &format!("CHARS {}\n", chars.len());
    for g in chars {
        let c = g.key.character().unwrap_or(' ');
        s += &format!("STARTCHAR U+{:04X}\nENCODING {}\nSWIDTH 500 0\nDWIDTH {} 0\nBBX {} {} 0 0\nBITMAP\n", c as u32, c as u32, font.width, font.width, font.height);
        let row_bytes = font.width.div_ceil(8);
        for row in font.pack(g).chunks(row_bytes) {
            s += &row.iter().map(|b| format!("{b:02X}")).collect::<String>();
            s.push('\n');
        }
        s += "ENDCHAR\n";
    }
    s += "ENDFONT\n";
    Ok(s.into_bytes())
}

pub fn bdf_font(text: &str) -> Result<Font, String> {
    let mut font = Font::blank("BDF font", 8, 8, 1);
    let (mut width, mut height) = (8usize, 8usize);
    let mut encoding: Option<u32> = None;
    let mut rows: Option<Vec<Vec<u8>>> = None;
    let mut glyphs: Vec<(u32, Vec<Vec<u8>>)> = Vec::new();
    let mut seen_box = false;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("FONTBOUNDINGBOX") if !seen_box => {
                let v: Vec<usize> = it.filter_map(|t| t.parse().ok()).collect();
                if v.len() >= 2 {
                    width = v[0];
                    height = v[1];
                    seen_box = true;
                }
            }
            Some("ENCODING") => encoding = it.next().and_then(|t| t.parse().ok()),
            Some("BITMAP") => rows = Some(Vec::new()),
            Some("ENDCHAR") => {
                if let (Some(e), Some(r)) = (encoding.take(), rows.take()) {
                    glyphs.push((e, r));
                }
            }
            Some(hex) if rows.is_some() => {
                let bytes: Option<Vec<u8>> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
                if let (Some(b), Some(r)) = (bytes, rows.as_mut()) {
                    r.push(b);
                }
            }
            _ => {}
        }
    }
    if !seen_box || width == 0 || height == 0 || width > 64 || height > 64 {
        return Err(crate::i18n::tr("This isn't a BDF font file, or its glyphs have no common size.").to_string());
    }
    font.width = width;
    font.height = height;
    for (e, r) in glyphs {
        let Some(c) = char::from_u32(e).filter(|c| !c.is_control()) else { continue };
        let mut packed: Vec<u8> = r.into_iter().flat_map(|mut row| {
            row.resize(width.div_ceil(8), 0);
            row
        }).collect();
        packed.resize(font.glyph_bytes(), 0);
        if font.find_char(c).is_none() {
            font.glyphs.push(Glyph { key: Key::Char(c), pixels: font.unpack(&packed), pins: Vec::new() });
        }
    }
    Ok(font)
}

/// The font's bytes as source in one of the table generator's forms.
pub fn source(font: &Font, machine: Option<&'static Machine>, label: &str, form: crate::table_gen::Form) -> String {
    let values: Vec<i64> = raw_bytes(font, machine, None).into_iter().map(i64::from).collect();
    let base = if form == crate::table_gen::Form::Basic { crate::table_gen::Base::Decimal } else { crate::table_gen::Base::Hex };
    crate::table_gen::write(&values, crate::table_gen::Size::Byte, false, base, font.glyph_bytes().clamp(8, 16), label, form)
}

/// A font from a file by its ending or first bytes, for the files that carry the key of each glyph.
pub fn read(bytes: &[u8], name: &str) -> Result<Font, String> {
    let ending = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if bytes.starts_with(b"limoniter-font") {
        return Font::from_text(&String::from_utf8_lossy(bytes));
    }
    if bytes.starts_with(&[0x36, 0x04]) || bytes.starts_with(&[0x72, 0xb5, 0x4a, 0x86]) {
        return psf_font(bytes);
    }
    if bytes.starts_with(b"STARTFONT") {
        return bdf_font(&String::from_utf8_lossy(bytes));
    }
    if ending == "chr" && bytes.len().is_multiple_of(16) && !bytes.is_empty() {
        return Ok(chr2_font(bytes));
    }
    Err(crate::i18n::tr("Limoniter doesn't know this as a font file.").to_string())
}

#[cfg(test)]
#[path = "font_files_tests.rs"]
mod tests;
