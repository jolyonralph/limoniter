//! A picture file's own structure, format by format, for `image_meta`: the summary (format, size, colour depth),
//! sections of the format's own fields and tables (chunks, segments, frames, palettes), the raw metadata blocks
//! for `image_tags`, and any pictures it carries.
//!
//! This file holds what every format shares, the dispatch by signature, and JPEG, PNG and GIF. The others are in
//! `image_format_web` (WebP, HEIF/AVIF, TIFF, PSD, ICO) and `image_format_old` (BMP, TGA, PCX, QOI, PNM, IFF ILBM and
//! the other machines' pictures). A palette is a table with a "Colour" column of `#RRGGBB` cells, which the window
//! draws as swatches.

use crate::i18n::{tf, tr};
use crate::image_meta::{Payloads, Section, Table};

/// The summary rows, the format's sections, the metadata blocks found, and pictures carried inside.
pub type Structure = (Vec<(String, String)>, Vec<Section>, Payloads, Vec<(String, Vec<u8>)>);

/// What a format reader fills in.
#[derive(Default)]
pub struct Out {
    pub summary: Vec<(String, String)>,
    pub sections: Vec<Section>,
    pub payloads: Payloads,
    pub embedded: Vec<(String, Vec<u8>)>,
}

/// The facts every picture format has, shown first and in this order.
#[derive(Default)]
pub struct Basics {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub colour: String,
    pub channels: Option<u32>,
    pub bits_channel: Option<String>,
    pub bits_pixel: Option<u32>,
    pub planes: Option<String>,
    pub palette: Option<usize>,
    pub alpha: Option<String>,
    pub grey: Option<bool>,
    pub dpi: Option<(f64, f64)>,
    pub compression: String,
    pub scan: String,
    pub frames: Option<usize>,
    pub space: String,
}

pub fn t(s: &str) -> String {
    tr(s).to_string()
}

pub fn row(section: &mut Section, key: &str, value: impl Into<String>) {
    section.rows.push((t(key), value.into()));
}

pub fn section(title: &str) -> Section {
    Section { title: t(title), ..Section::default() }
}

pub fn table(title: &str, columns: &[&str]) -> Table {
    Table { title: t(title), columns: columns.iter().map(|c| t(c)).collect(), rows: Vec::new() }
}

pub fn be16(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 2).map_or(0, |s| u32::from(u16::from_be_bytes([s[0], s[1]])))
}
pub fn be32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}
pub fn le16(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 2).map_or(0, |s| u32::from(u16::from_le_bytes([s[0], s[1]])))
}
pub fn le32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
pub fn at(b: &[u8], i: usize) -> u32 {
    b.get(i).copied().map_or(0, u32::from)
}

/// Text of bytes read as Latin-1.
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// Text of bytes read as UTF-8, lossily.
pub fn utf8(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

pub fn hex_colour(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// A palette as a table: swatches in the "Colour" column.
pub fn palette_table(title: &str, colours: &[[u8; 3]], alpha: &[u8]) -> Table {
    let mut tb = if alpha.is_empty() { table(title, &["Index", "Colour", "Red", "Green", "Blue"]) } else { table(title, &["Index", "Colour", "Red", "Green", "Blue", "Alpha"]) };
    for (i, c) in colours.iter().enumerate() {
        let mut r = vec![i.to_string(), hex_colour(c[0], c[1], c[2]), c[0].to_string(), c[1].to_string(), c[2].to_string()];
        if !alpha.is_empty() {
            r.push(alpha.get(i).copied().unwrap_or(255).to_string());
        }
        tb.rows.push(r);
    }
    tb
}

pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8))
}

pub fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// zlib data inflated, to at most `limit` bytes.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, limit).ok()
}

/// A decimal number as short as it reads well.
pub fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn size_text(n: usize) -> String {
    if n >= 1 << 20 {
        format!("{:.2} MB ({n} bytes)", n as f64 / 1_048_576.0)
    } else if n >= 1024 {
        format!("{:.1} KB ({n} bytes)", n as f64 / 1024.0)
    } else {
        format!("{n} bytes")
    }
}

/// Fills in the summary from the facts known.
pub fn basics(out: &mut Out, b: Basics) {
    let s = &mut out.summary;
    let mut add = |k: &str, v: String| s.push((t(k), v));
    add("Format", b.format);
    if b.width > 0 && b.height > 0 {
        add("Size", tf!("{} \u{D7} {} pixels", b.width, b.height));
        let mp = f64::from(b.width) * f64::from(b.height) / 1e6;
        add("Megapixels", format!("{mp:.2}"));
        let g = gcd(b.width, b.height).max(1);
        let (w, h) = (b.width / g, b.height / g);
        add("Aspect ratio", if w > 99 || h > 99 { format!("{:.3}:1", f64::from(b.width) / f64::from(b.height)) } else { format!("{w}:{h}") });
    }
    if !b.colour.is_empty() {
        add("Colour type", b.colour);
    }
    if let Some(c) = b.channels {
        add("Channels", c.to_string());
    }
    if let Some(c) = b.bits_channel {
        add("Bits per channel", c);
    }
    if let Some(c) = b.bits_pixel {
        add("Bits per pixel", c.to_string());
    }
    if let Some(c) = b.planes {
        add("Bit planes", c);
    }
    if let Some(c) = b.palette {
        add("Palette", tf!("{} colours", c));
    }
    if let Some(c) = b.alpha {
        add("Alpha", c);
    }
    if let Some(g) = b.grey {
        add("Greyscale", t(if g { "Yes" } else { "No" }));
    }
    if let Some((x, y)) = b.dpi.filter(|(x, y)| *x >= 1.0 && *y >= 1.0) {
        let dpi = |v: f64| if (v - v.round()).abs() < 0.05 { format!("{}", v.round()) } else { format!("{v:.2}") };
        add("Resolution", if (x - y).abs() < 0.5 { format!("{} DPI", dpi(x)) } else { format!("{} \u{D7} {} DPI", dpi(x), dpi(y)) });
        if b.width > 0 {
            let (w, h) = (f64::from(b.width) / x, f64::from(b.height) / y);
            add("Print size", format!("{:.2} \u{D7} {:.2} in ({:.1} \u{D7} {:.1} cm)", w, h, w * 2.54, h * 2.54));
        }
    }
    if !b.compression.is_empty() {
        add("Compression", b.compression);
    }
    if !b.scan.is_empty() {
        add("Scan", b.scan);
    }
    if let Some(f) = b.frames.filter(|f| *f > 1) {
        add("Frames", f.to_string());
    }
    if !b.space.is_empty() {
        add("Colour space", b.space);
    }
}

/// Facts that need the pixels: how many colours are used, and whether any pixel is see-through. Counted for pictures
/// up to 8 million pixels.
pub fn pixel_facts(rgba: &[u8]) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    if rgba.len() > 8_000_000 * 4 {
        return facts;
    }
    let mut seen = std::collections::HashSet::new();
    let mut clear = 0usize;
    let mut partial = 0usize;
    for p in rgba.as_chunks::<4>().0 {
        seen.insert([p[0], p[1], p[2], p[3]]);
        if p[3] == 0 {
            clear += 1;
        } else if p[3] < 255 {
            partial += 1;
        }
    }
    facts.push((t("Unique colours"), seen.len().to_string()));
    let total = rgba.len() / 4;
    facts.push((t("Pixels using alpha"), if clear + partial == 0 { t("None: every pixel is opaque") } else { tf!("{} fully transparent, {} partly, of {}", clear, partial, total) }));
    facts
}

/// Everything about a picture file, by the format its first bytes say it is.
pub fn structure(name: &str, bytes: &[u8]) -> Structure {
    let mut out = Out::default();
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let brand = bytes.get(4..8).unwrap_or(&[]);
    if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg(bytes, &mut out);
    } else if bytes.starts_with(b"\x89PNG\r\n\x1A\n") {
        png(bytes, &mut out);
    } else if bytes.starts_with(b"GIF8") {
        gif(bytes, &mut out);
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        crate::image_format_web::webp(bytes, &mut out);
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") || bytes.starts_with(b"II+\0") || bytes.starts_with(b"MM\0+") {
        crate::image_format_web::tiff(bytes, &mut out);
    } else if brand == b"ftyp" {
        crate::image_format_web::heif(bytes, &mut out);
    } else if bytes.starts_with(b"8BPS") {
        crate::image_format_web::psd(bytes, &mut out);
    } else if (bytes.starts_with(&[0, 0, 1, 0]) || bytes.starts_with(&[0, 0, 2, 0])) && bytes.len() >= 6 && (bytes[4] | bytes[5]) != 0 {
        // An icon names at least one picture: a Targa file (which starts the same way) has a colour map's start there.
        crate::image_format_web::ico(bytes, &mut out);
    } else if bytes.starts_with(b"BM") && bytes.len() > 26 {
        crate::image_format_old::bmp(bytes, &mut out);
    } else if bytes.starts_with(b"qoif") {
        crate::image_format_old::qoi(bytes, &mut out);
    } else if bytes.len() > 3 && bytes[0] == b'P' && (b'1'..=b'7').contains(&bytes[1]) && bytes[2].is_ascii_whitespace() {
        crate::image_format_old::pnm(bytes, &mut out);
    } else if bytes.starts_with(b"FORM") && matches!(bytes.get(8..12), Some(b"ILBM" | b"PBM ")) {
        crate::image_format_old::ilbm(bytes, &mut out);
    } else if ext == "pcx" && bytes.first() == Some(&0x0A) {
        crate::image_format_old::pcx(bytes, &mut out);
    } else if matches!(ext, "tga" | "icb" | "vda" | "vst") || bytes.ends_with(b"TRUEVISION-XFILE.\0") {
        crate::image_format_old::tga(bytes, &mut out);
    } else {
        crate::image_format_old::other(name, bytes, &mut out);
    }
    (out.summary, out.sections, out.payloads, out.embedded)
}

// ---------------------------------------------------------------------------------------------------- JPEG

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const STD_LUMINANCE: [u32; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

fn jpeg_marker_name(m: u8) -> String {
    match m {
        0xD8 => "SOI: start of image".into(),
        0xD9 => "EOI: end of image".into(),
        0xC0 => "SOF0: baseline DCT".into(),
        0xC1 => "SOF1: extended sequential DCT".into(),
        0xC2 => "SOF2: progressive DCT".into(),
        0xC3 => "SOF3: lossless".into(),
        0xC4 => "DHT: Huffman tables".into(),
        0xC5..=0xC7 => format!("SOF{}: differential", m - 0xC0),
        0xC8 => "JPG: reserved".into(),
        0xC9 => "SOF9: extended sequential, arithmetic".into(),
        0xCA => "SOF10: progressive, arithmetic".into(),
        0xCB => "SOF11: lossless, arithmetic".into(),
        0xCC => "DAC: arithmetic conditioning".into(),
        0xCD..=0xCF => format!("SOF{}: differential, arithmetic", m - 0xC0),
        0xD0..=0xD7 => format!("RST{}: restart", m - 0xD0),
        0xDA => "SOS: start of scan".into(),
        0xDB => "DQT: quantisation tables".into(),
        0xDC => "DNL: number of lines".into(),
        0xDD => "DRI: restart interval".into(),
        0xDE => "DHP: hierarchical progression".into(),
        0xDF => "EXP: expand reference".into(),
        0xE0..=0xEF => format!("APP{}: application data", m - 0xE0),
        0xF0..=0xFD => format!("JPG{}: extension", m - 0xF0),
        0xFE => "COM: comment".into(),
        0x01 => "TEM: temporary".into(),
        _ => "reserved".into(),
    }
}

fn is_sof(m: u8) -> bool {
    (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC)
}

fn sampling_name(comps: &[(u32, u32, u32, u32)]) -> String {
    if comps.len() == 1 {
        return t("None (one component)");
    }
    if comps.len() >= 3 && comps[1..3].iter().all(|c| c.1 == 1 && c.2 == 1) {
        let named = match (comps[0].1, comps[0].2) {
            (1, 1) => "4:4:4",
            (2, 1) => "4:2:2",
            (2, 2) => "4:2:0",
            (1, 2) => "4:4:0",
            (4, 1) => "4:1:1",
            (4, 2) => "4:1:0",
            _ => "",
        };
        if !named.is_empty() {
            return named.to_string();
        }
    }
    comps.iter().map(|c| format!("{}\u{D7}{}", c.1, c.2)).collect::<Vec<_>>().join(", ")
}

fn jpeg(bytes: &[u8], out: &mut Out) {
    let mut segs = table("Segments", &["Offset", "Marker", "Name", "Length", "Notes"]);
    let mut frame = section("JPEG frame");
    let mut comps_table = table("Components", &["Id", "Name", "Sampling (h \u{D7} v)", "Quantisation table"]);
    let mut quant: Vec<(u32, Table, u32)> = Vec::new();
    let mut huff = table("Huffman tables", &["Class", "Id", "Code lengths used", "Symbols", "Codes of each length (1 to 16)"]);
    let mut scans = table("Scans", &["Offset", "Components", "Spectral start\u{2013}end", "Approximation (high, low)", "Data (bytes)", "Restarts"]);
    let mut jfif = section("JFIF");
    let mut jfxx = section("JFXX");
    let mut adobe = section("Adobe");
    let mut comments = section("Comments");
    let mut mpf = section("Multi-picture (MPF)");
    let mut jumbf_parts: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut icc_parts: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut xmp_ext: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut b = Basics { format: t("JPEG"), ..Basics::default() };
    let mut sof_kind = String::new();
    let mut restart = 0;
    let mut precision = 0;
    let mut ncomp = 0;
    let mut adobe_transform = None;
    let mut jfif_dpi = None;
    let mut comp_list: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut progressive = false;
    let mut scan_count = 0;
    let mut pos = 2;
    let mut eoi = None;
    segs.rows.push(vec!["0".into(), "FFD8".into(), jpeg_marker_name(0xD8), "-".into(), String::new()]);
    let mut capped = false;
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let m = bytes[pos];
        let off = pos - 1;
        pos += 1;
        if m == 0x00 {
            continue;
        }
        if m == 0xD9 {
            segs.rows.push(vec![off.to_string(), "FFD9".into(), jpeg_marker_name(m), "-".into(), String::new()]);
            eoi = Some(pos);
            break;
        }
        if m == 0x01 || (0xD0..=0xD7).contains(&m) {
            continue;
        }
        let len = be16(bytes, pos) as usize;
        if len < 2 || pos + len > bytes.len() {
            segs.rows.push(vec![off.to_string(), format!("FF{m:02X}"), jpeg_marker_name(m), len.to_string(), t("Cut short or damaged: the file ends or the length is wrong")]);
            break;
        }
        let data = &bytes[pos + 2..pos + len];
        let data_at = pos + 2;
        let mut note = String::new();
        match m {
            m if is_sof(m) => {
                precision = at(data, 0);
                b.height = be16(data, 1);
                b.width = be16(data, 3);
                ncomp = at(data, 5);
                progressive = matches!(m, 0xC2 | 0xC6 | 0xCA | 0xCE);
                sof_kind = jpeg_marker_name(m).split(": ").nth(1).unwrap_or("").to_string();
                comp_list.clear();
                for i in 0..ncomp as usize {
                    let o = 6 + i * 3;
                    let hv = at(data, o + 1);
                    comp_list.push((at(data, o), hv >> 4, hv & 15, at(data, o + 2)));
                }
                note = format!("{} \u{D7} {}, {} bit, {} components", b.width, b.height, precision, ncomp);
            }
            0xDB => {
                let mut o = 0;
                while o < data.len() {
                    let pq = at(data, o) >> 4;
                    let id = at(data, o) & 15;
                    o += 1;
                    let n = if pq == 0 { 64 } else { 128 };
                    if o + n > data.len() {
                        break;
                    }
                    let mut raster = [0u32; 64];
                    for (i, z) in ZIGZAG.iter().enumerate() {
                        raster[*z] = if pq == 0 { at(data, o + i) } else { be16(data, o + i * 2) };
                    }
                    let sum: u32 = raster.iter().sum();
                    let mut tb = table(&format!("Quantisation table {id} ({} bit)", if pq == 0 { 8 } else { 16 }), &["0", "1", "2", "3", "4", "5", "6", "7"]);
                    for r in 0..8 {
                        tb.rows.push((0..8).map(|c| raster[r * 8 + c].to_string()).collect());
                    }
                    quant.push((id, tb, sum));
                    note += &format!("table {id} ");
                    o += n;
                }
            }
            0xC4 => {
                let mut o = 0;
                while o + 17 <= data.len() {
                    let class = at(data, o) >> 4;
                    let id = at(data, o) & 15;
                    let counts: Vec<u32> = (0..16).map(|i| at(data, o + 1 + i)).collect();
                    let total: u32 = counts.iter().sum();
                    let used = counts.iter().rposition(|c| *c > 0).map_or(0, |p| p + 1);
                    huff.rows.push(vec![t(if class == 0 { "DC" } else { "AC" }), id.to_string(), used.to_string(), total.to_string(), counts.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")]);
                    note += &format!("{} {id} ", if class == 0 { "DC" } else { "AC" });
                    o += 17 + total as usize;
                }
            }
            0xDD => {
                restart = be16(data, 0);
                note = format!("every {restart} MCUs");
            }
            0xDA => {
                scan_count += 1;
                let n = at(data, 0) as usize;
                let tail = 1 + n * 2;
                let ids: Vec<String> = (0..n).map(|i| at(data, 1 + i * 2).to_string()).collect();
                let (ss, se, ah) = (at(data, tail), at(data, tail + 1), at(data, tail + 2));
                // The entropy-coded data after it, to the next marker.
                let start = pos + len;
                let mut j = start;
                let mut rst = 0;
                while j + 1 < bytes.len() {
                    if bytes[j] == 0xFF {
                        let nx = bytes[j + 1];
                        if nx == 0 || nx == 0xFF {
                            j += if nx == 0 { 2 } else { 1 };
                            continue;
                        }
                        if (0xD0..=0xD7).contains(&nx) {
                            rst += 1;
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                }
                if j + 1 >= bytes.len() {
                    j = bytes.len();
                }
                scans.rows.push(vec![off.to_string(), ids.join(", "), format!("{ss}\u{2013}{se}"), format!("{}, {}", ah >> 4, ah & 15), (j - start).to_string(), rst.to_string()]);
                note = format!("{} bytes of data", j - start);
                if segs.rows.len() < 5000 {
                    segs.rows.push(vec![off.to_string(), format!("FF{m:02X}"), jpeg_marker_name(m), len.to_string(), note]);
                }
                pos = j;
                continue;
            }
            0xFE => {
                let text = latin1(data);
                note = text.chars().take(60).collect();
                let shown = utf8(data).trim_end_matches('\0').to_string();
                row(&mut comments, "Comment", shown.clone());
                out.payloads.texts.push((t("JPEG COM"), t("Comment"), shown));
            }
            0xE0 if data.starts_with(b"JFIF\0") => {
                row(&mut jfif, "Version", format!("{}.{:02}", at(data, 5), at(data, 6)));
                let unit = at(data, 7);
                let (xd, yd) = (be16(data, 8), be16(data, 10));
                row(&mut jfif, "Density", format!("{xd} \u{D7} {yd} {}", t(match unit { 0 => "(pixel aspect ratio)", 1 => "dots per inch", 2 => "dots per cm", _ => "(unknown unit)" })));
                if unit == 1 {
                    jfif_dpi = Some((f64::from(xd), f64::from(yd)));
                } else if unit == 2 {
                    jfif_dpi = Some((f64::from(xd) * 2.54, f64::from(yd) * 2.54));
                }
                let (tw, th) = (at(data, 12), at(data, 13));
                row(&mut jfif, "Thumbnail", if tw * th == 0 { t("None") } else { format!("{tw} \u{D7} {th} {}", t("pixels, RGB")) });
                note = "JFIF".into();
            }
            0xE0 if data.starts_with(b"JFXX\0") => {
                let code = at(data, 5);
                row(&mut jfxx, "Extension", match code { 0x10 => t("Thumbnail in JPEG"), 0x11 => t("Thumbnail, one byte a pixel with a palette"), 0x13 => t("Thumbnail, three bytes a pixel"), _ => format!("0x{code:02X}") });
                if code == 0x10 && data.len() > 6 {
                    row(&mut jfxx, "Thumbnail size", size_text(data.len() - 6));
                    out.embedded.push((t("JFXX thumbnail"), data[6..].to_vec()));
                }
                note = "JFXX".into();
            }
            0xE1 if data.starts_with(b"Exif\0\0") => {
                out.payloads.exif.push(data[6..].to_vec());
                note = "Exif".into();
            }
            0xE1 if data.starts_with(b"http://ns.adobe.com/xap/1.0/\0") => {
                out.payloads.xmp.push(utf8(&data[29..]).trim_end_matches('\0').to_string());
                note = "XMP".into();
            }
            0xE1 if data.starts_with(b"http://ns.adobe.com/xmp/extension/\0") => {
                // 32 bytes of GUID, the whole length, this part's place in it.
                let base = 35;
                xmp_ext.push((be32(data, base + 36), data.get(base + 40..).unwrap_or(&[]).to_vec()));
                note = "Extended XMP".into();
            }
            0xE2 if data.starts_with(b"ICC_PROFILE\0") => {
                icc_parts.push((at(data, 12), data.get(14..).unwrap_or(&[]).to_vec()));
                note = format!("ICC profile part {} of {}", at(data, 12), at(data, 13));
            }
            0xE2 if data.starts_with(b"MPF\0") => {
                mpf_read(bytes, data, data_at + 4, &mut mpf, out);
                note = "MPF".into();
            }
            0xED if data.starts_with(b"Photoshop 3.0\0") => {
                out.payloads.photoshop.push(data[14..].to_vec());
                note = "Photoshop resources".into();
            }
            0xEB if data.len() > 8 && &data[..2] == b"JP" => {
                // JUMBF: common identifier, box instance number, packet sequence number, then box data.
                jumbf_parts.push((be16(data, 2), be32(data, 4), data[8..].to_vec()));
                note = "JUMBF".into();
            }
            0xEE if data.starts_with(b"Adobe") => {
                row(&mut adobe, "Version", be16(data, 5).to_string());
                row(&mut adobe, "Flags 0", format!("0x{:04X}", be16(data, 7)));
                row(&mut adobe, "Flags 1", format!("0x{:04X}", be16(data, 9)));
                let tr_ = at(data, 11);
                adobe_transform = Some(tr_);
                row(&mut adobe, "Colour transform", t(match tr_ { 0 => "0: none (RGB or CMYK)", 1 => "1: YCbCr", 2 => "2: YCCK", _ => "unknown" }));
                note = "Adobe".into();
            }
            0xE0..=0xEF => {
                note = data.iter().take_while(|&&c| c != 0 && c.is_ascii_graphic()).take(30).map(|&c| c as char).collect();
            }
            _ => {}
        }
        if segs.rows.len() < 5000 {
            segs.rows.push(vec![off.to_string(), format!("FF{m:02X}"), jpeg_marker_name(m), len.to_string(), note]);
        } else if !capped {
            capped = true;
            segs.rows.push(vec![String::new(), String::new(), t("More segments follow, not listed"), String::new(), String::new()]);
        }
        pos += len;
    }
    // Pieces put together.
    if !icc_parts.is_empty() {
        icc_parts.sort_by_key(|p| p.0);
        out.payloads.icc = Some(icc_parts.into_iter().flat_map(|p| p.1).collect());
    }
    if !xmp_ext.is_empty() {
        xmp_ext.sort_by_key(|p| p.0);
        out.payloads.xmp.push(utf8(&xmp_ext.into_iter().flat_map(|p| p.1).collect::<Vec<_>>()));
    }
    if !jumbf_parts.is_empty() {
        jumbf_parts.sort_by_key(|p| (p.0, p.1));
        let mut joined: Vec<(u32, Vec<u8>)> = Vec::new();
        for (en, z, data) in jumbf_parts {
            match joined.iter_mut().find(|j| j.0 == en) {
                // Later parts repeat the box's length and type.
                Some(j) if z > 1 => j.1.extend_from_slice(data.get(8..).unwrap_or(&[])),
                _ => joined.push((en, data)),
            }
        }
        out.payloads.jumbf = joined.into_iter().map(|j| j.1).collect();
    }
    // Frame section.
    row(&mut frame, "Process", if sof_kind.is_empty() { t("No frame header found") } else { sof_kind.clone() });
    row(&mut frame, "Precision", tf!("{} bits per sample", precision));
    row(&mut frame, "Components", ncomp.to_string());
    if restart > 0 {
        row(&mut frame, "Restart interval", tf!("{} MCUs", restart));
    }
    row(&mut frame, "Scans", scan_count.to_string());
    let sub = sampling_name(&comp_list);
    row(&mut frame, "Chroma subsampling", sub.clone());
    let rgb_ids = comp_list.len() == 3 && comp_list.iter().map(|c| c.0).eq([u32::from(b'R'), u32::from(b'G'), u32::from(b'B')]);
    for (i, c) in comp_list.iter().enumerate() {
        let name = match comp_list.len() {
            1 => "Y",
            3 if rgb_ids || adobe_transform == Some(0) => ["R", "G", "B"][i],
            3 => ["Y", "Cb", "Cr"][i],
            4 => ["C", "M", "Y", "K"][i],
            _ => "",
        };
        comps_table.rows.push(vec![c.0.to_string(), name.to_string(), format!("{} \u{D7} {}", c.1, c.2), c.3.to_string()]);
    }
    if let Some((_, _, sum)) = quant.iter().find(|q| q.0 == 0) {
        let std_sum: u32 = STD_LUMINANCE.iter().sum();
        let s = f64::from(*sum) * 100.0 / f64::from(std_sum);
        let q = if s <= 100.0 { (200.0 - s) / 2.0 } else { 5000.0 / s };
        row(&mut frame, "Estimated quality", format!("{:.0} {}", q.clamp(1.0, 100.0), t("(of 100, on the common libjpeg scale; estimated from the luminance table)")));
    }
    let trailing = eoi.map_or(0, |e| bytes.len().saturating_sub(e));
    // Summary.
    b.colour = match (ncomp, adobe_transform) {
        (1, _) => t("Greyscale"),
        (3, Some(0)) => t("RGB"),
        (3, _) if rgb_ids => t("RGB"),
        (3, _) => t("YCbCr"),
        (4, Some(2)) => t("YCCK (CMYK)"),
        (4, _) => t("CMYK"),
        _ => String::new(),
    };
    b.channels = Some(ncomp);
    b.bits_channel = Some(precision.to_string());
    b.bits_pixel = Some(precision * ncomp);
    b.grey = Some(ncomp == 1);
    b.dpi = jfif_dpi;
    b.compression = if sof_kind.contains("arithmetic") { t("JPEG, arithmetic coding") } else if sof_kind.contains("lossless") { t("JPEG lossless") } else { t("JPEG DCT, Huffman coding") };
    b.scan = t(if progressive { "Progressive" } else { "Baseline (sequential)" });
    if ncomp >= 3 {
        b.compression += &format!(", {sub}");
    }
    basics(out, b);
    if trailing > 0 {
        out.summary.push((t("Data after the end"), size_text(trailing)));
    }
    frame.tables.push(comps_table);
    out.sections.push(frame);
    for s in [jfif, jfxx, adobe, comments] {
        if !s.rows.is_empty() {
            out.sections.push(s);
        }
    }
    if !mpf.rows.is_empty() || !mpf.tables.is_empty() {
        out.sections.push(mpf);
    }
    if !quant.is_empty() {
        let mut s = section("Quantisation tables");
        s.tables = quant.into_iter().map(|q| q.1).collect();
        out.sections.push(s);
    }
    if !huff.rows.is_empty() {
        let mut s = section("Huffman tables");
        s.tables.push(huff);
        out.sections.push(s);
    }
    if !scans.rows.is_empty() {
        let mut s = section("Scans");
        s.tables.push(scans);
        out.sections.push(s);
    }
    let mut s = section("Marker segments");
    if trailing > 0 {
        row(&mut s, "Data after the end of the picture", size_text(trailing) + t(" (another picture, a trailer or padding)").as_str());
    }
    s.tables.push(segs);
    out.sections.push(s);
}

/// The multi-picture format's index: what each picture is, and where. `tiff_at` is where its TIFF header is in the file.
fn mpf_read(file: &[u8], data: &[u8], tiff_at: usize, sec: &mut Section, out: &mut Out) {
    let tiff = &data[4..];
    let le = tiff.starts_with(b"II");
    let r16 = |i: usize| if le { le16(tiff, i) } else { be16(tiff, i) };
    let r32 = |i: usize| if le { le32(tiff, i) } else { be32(tiff, i) };
    let ifd = r32(4) as usize;
    let count = r16(ifd) as usize;
    let mut entries_at = 0;
    let mut n = 0;
    for i in 0..count.min(20) {
        let e = ifd + 2 + i * 12;
        match r16(e) {
            0xB000 => row(sec, "MPF version", latin1(tiff.get(e + 8..e + 12).unwrap_or(&[]))),
            0xB001 => n = r32(e + 8) as usize,
            0xB002 => entries_at = r32(e + 8) as usize,
            _ => {}
        }
    }
    row(sec, "Pictures", n.to_string());
    let mut tb = table("Pictures in the file", &["#", "Type", "Size", "Offset in file", "Holds"]);
    for i in 0..n.min(32) {
        let e = entries_at + i * 16;
        let attr = r32(e);
        let (size, off) = (r32(e + 4) as usize, r32(e + 8) as usize);
        let kind = match attr & 0x00FF_FFFF {
            0x030000 => "Baseline MP primary image",
            0x010001 => "Large thumbnail (class 1)",
            0x010002 => "Large thumbnail (class 2)",
            0x020001 => "Multi-frame image (panorama)",
            0x020002 => "Multi-frame image (disparity)",
            0x020003 => "Multi-frame image (multi-angle)",
            0 => "Undefined",
            _ => "Other",
        };
        let abs = if i == 0 { 0 } else { tiff_at + off };
        let is_jpeg = file.get(abs..abs + 2) == Some(&[0xFF, 0xD8]);
        let holds = if i == 0 { t("This picture") } else if is_jpeg { t("A JPEG") } else { t("Not found at that place") };
        tb.rows.push(vec![(i + 1).to_string(), t(kind), size_text(size), abs.to_string(), holds]);
        if i > 0 && size > 0 && is_jpeg && let Some(pic) = file.get(abs..abs + size) {
            out.embedded.push((format!("MPF {} ({})", i + 1, t(kind)), pic.to_vec()));
        }
    }
    sec.tables.push(tb);
}

// ---------------------------------------------------------------------------------------------------- PNG

fn png_colour_name(ct: u32) -> &'static str {
    match ct {
        0 => "Greyscale",
        2 => "Truecolour (RGB)",
        3 => "Indexed (palette)",
        4 => "Greyscale with alpha",
        6 => "Truecolour with alpha (RGBA)",
        _ => "Unknown",
    }
}

fn png(bytes: &[u8], out: &mut Out) {
    let mut chunks = table("Chunks", &["#", "Offset", "Type", "Length", "CRC", "Kind", "Safe to copy"]);
    let mut ihdr = section("IHDR: image header");
    let mut more = section("Colour, size and time");
    let mut texts = table("Text", &["Chunk", "Keyword", "Language", "Text"]);
    let mut frames = table("Frames", &["#", "Sequence", "Width", "Height", "x", "y", "Delay (ms)", "Dispose", "Blend"]);
    let mut anim = section("Animation (APNG)");
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut b = Basics { format: t("PNG"), ..Basics::default() };
    let (mut ct, mut depth, mut interlace) = (0u32, 0u32, 0u32);
    let mut pos = 8;
    let mut n = 0;
    let mut bad = 0;
    let mut ended = false;
    let mut idat = 0usize;
    let mut srgb = false;
    let mut icc_name = String::new();
    let mut anim_frames = 0;
    let mut total_ms = 0f64;
    while pos + 12 <= bytes.len() {
        let len = be32(bytes, pos) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        if pos + 12 + len > bytes.len() {
            chunks.rows.push(vec![(n + 1).to_string(), pos.to_string(), latin1(kind), len.to_string(), t("Cut short"), String::new(), String::new()]);
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        let crc = be32(bytes, pos + 8 + len);
        let good = crc32(&bytes[pos + 4..pos + 8 + len]) == crc;
        if !good {
            bad += 1;
        }
        let name = latin1(kind);
        n += 1;
        if chunks.rows.len() < 5000 {
            chunks.rows.push(vec![n.to_string(), pos.to_string(), name.clone(), len.to_string(), format!("{crc:08X} ({})", t(if good { "good" } else { "BAD" })), t(if kind[0] & 0x20 == 0 { "Critical" } else { "Ancillary" }), t(if kind[3] & 0x20 != 0 { "Yes" } else { "No" })]);
        }
        match name.as_str() {
            "IHDR" => {
                b.width = be32(data, 0);
                b.height = be32(data, 4);
                depth = at(data, 8);
                ct = at(data, 9);
                interlace = at(data, 12);
                row(&mut ihdr, "Width", b.width.to_string());
                row(&mut ihdr, "Height", b.height.to_string());
                row(&mut ihdr, "Bit depth", depth.to_string());
                row(&mut ihdr, "Colour type", format!("{ct}: {}", t(png_colour_name(ct))));
                row(&mut ihdr, "Compression method", if at(data, 10) == 0 { t("0: deflate") } else { at(data, 10).to_string() });
                row(&mut ihdr, "Filter method", if at(data, 11) == 0 { t("0: adaptive, five filter types") } else { at(data, 11).to_string() });
                row(&mut ihdr, "Interlace method", t(match interlace { 0 => "0: none", 1 => "1: Adam7", _ => "unknown" }));
            }
            "PLTE" => palette = data.as_chunks::<3>().0.to_vec(),
            "tRNS" => {
                trns = data.to_vec();
                match ct {
                    0 => row(&mut more, "Transparent grey", be16(data, 0).to_string()),
                    2 => row(&mut more, "Transparent colour", format!("{}, {}, {}", be16(data, 0), be16(data, 2), be16(data, 4))),
                    _ => row(&mut more, "Transparency (tRNS)", tf!("{} palette entries have alpha", data.len())),
                }
            }
            "gAMA" => row(&mut more, "Gamma (gAMA)", format!("{} ({})", num(f64::from(be32(data, 0)) / 1e5), t("file gamma; 0.45455 is sRGB's"))),
            "cHRM" => {
                let v: Vec<String> = (0..8).map(|i| num(f64::from(be32(data, i * 4)) / 1e5)).collect();
                row(&mut more, "Chromaticities (cHRM)", format!("white {}, {}; red {}, {}; green {}, {}; blue {}, {}", v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]));
            }
            "sRGB" => {
                srgb = true;
                row(&mut more, "sRGB", t(match at(data, 0) { 0 => "Perceptual", 1 => "Relative colorimetric", 2 => "Saturation", 3 => "Absolute colorimetric", _ => "Unknown intent" }));
            }
            "cICP" => {
                let prim = match at(data, 0) { 1 => "BT.709", 5 => "BT.601 (625)", 6 => "BT.601 (525)", 9 => "BT.2020", 11 => "DCI-P3", 12 => "Display P3", _ => "other" };
                let tfn = match at(data, 1) { 1 => "BT.709", 8 => "linear", 13 => "sRGB", 16 => "PQ (HDR10)", 18 => "HLG", _ => "other" };
                let mx = match at(data, 2) { 0 => "identity (RGB)", 1 => "BT.709", 6 => "BT.601", 9 => "BT.2020 non-constant", _ => "other" };
                row(&mut more, "Colour (cICP)", format!("primaries {} ({prim}), transfer {} ({tfn}), matrix {} ({mx}), {} range", at(data, 0), at(data, 1), at(data, 2), if at(data, 3) == 1 { "full" } else { "limited" }));
            }
            "mDCv" => {
                let p: Vec<String> = (0..6).map(|i| num(f64::from(be16(data, i * 2)) * 0.00002)).collect();
                row(&mut more, "Mastering display (mDCv)", format!("primaries ({}, {}) ({}, {}) ({}, {}), white ({}, {}), luminance {} to {} cd/m\u{B2}", p[0], p[1], p[2], p[3], p[4], p[5], num(f64::from(be16(data, 12)) * 0.00002), num(f64::from(be16(data, 14)) * 0.00002), num(f64::from(be32(data, 20)) * 0.0001), num(f64::from(be32(data, 16)) * 0.0001)));
            }
            "cLLi" => row(&mut more, "Light level (cLLi)", format!("max content {} cd/m\u{B2}, max frame average {} cd/m\u{B2}", num(f64::from(be32(data, 0)) * 0.0001), num(f64::from(be32(data, 4)) * 0.0001))),
            "sBIT" => row(&mut more, "Significant bits (sBIT)", data.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")),
            "bKGD" => row(&mut more, "Background (bKGD)", match ct { 3 => format!("palette entry {}", at(data, 0)), 0 | 4 => format!("grey {}", be16(data, 0)), _ => format!("{}, {}, {}", be16(data, 0), be16(data, 2), be16(data, 4)) }),
            "hIST" => row(&mut more, "Histogram (hIST)", tf!("{} entries", len / 2)),
            "pHYs" => {
                let (x, y, unit) = (be32(data, 0), be32(data, 4), at(data, 8));
                row(&mut more, "Pixel size (pHYs)", format!("{x} \u{D7} {y} {}", if unit == 1 { t("pixels per metre") } else { t("(aspect ratio only)") }));
                if unit == 1 {
                    b.dpi = Some((f64::from(x) * 0.0254, f64::from(y) * 0.0254));
                }
            }
            "tIME" => row(&mut more, "Last modified (tIME)", format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", be16(data, 0), at(data, 2), at(data, 3), at(data, 4), at(data, 5), at(data, 6))),
            "iCCP" => {
                let end = data.iter().position(|&c| c == 0).unwrap_or(0);
                icc_name = latin1(&data[..end]);
                row(&mut more, "Colour profile (iCCP)", icc_name.clone());
                if let Some(p) = data.get(end + 2..).and_then(|z| inflate(z, 16 << 20)) {
                    out.payloads.icc = Some(p);
                }
            }
            "eXIf" => out.payloads.exif.push(data.strip_prefix(b"Exif\0\0").unwrap_or(data).to_vec()),
            "caBX" => out.payloads.jumbf.push(data.to_vec()),
            "tEXt" | "zTXt" | "iTXt" => {
                let end = data.iter().position(|&c| c == 0).unwrap_or(data.len());
                let key = latin1(&data[..end]);
                let rest = data.get(end + 1..).unwrap_or(&[]);
                let (lang, text) = match name.as_str() {
                    "tEXt" => (String::new(), latin1(rest)),
                    "zTXt" => (String::new(), latin1(&inflate(rest.get(1..).unwrap_or(&[]), 16 << 20).unwrap_or_default())),
                    _ => {
                        let compressed = at(rest, 0) == 1;
                        let r = rest.get(2..).unwrap_or(&[]);
                        let l_end = r.iter().position(|&c| c == 0).unwrap_or(r.len());
                        let lang = latin1(&r[..l_end]);
                        let r = r.get(l_end + 1..).unwrap_or(&[]);
                        let t_end = r.iter().position(|&c| c == 0).unwrap_or(r.len());
                        let body = r.get(t_end + 1..).unwrap_or(&[]);
                        (lang, if compressed { utf8(&inflate(body, 16 << 20).unwrap_or_default()) } else { utf8(body) })
                    }
                };
                if key == "XML:com.adobe.xmp" {
                    out.payloads.xmp.push(text.clone());
                }
                out.payloads.texts.push((format!("PNG {name}"), key.clone(), text.clone()));
                texts.rows.push(vec![name.clone(), key, lang, text]);
            }
            "acTL" => {
                anim_frames = be32(data, 0);
                let loops = be32(data, 4);
                row(&mut anim, "Frames", anim_frames.to_string());
                row(&mut anim, "Plays", if loops == 0 { t("Forever") } else { loops.to_string() });
            }
            "fcTL" => {
                let (numer, den) = (be16(data, 20), be16(data, 22));
                let ms = f64::from(numer) * 1000.0 / if den == 0 { 100.0 } else { f64::from(den) };
                total_ms += ms;
                frames.rows.push(vec![(frames.rows.len() + 1).to_string(), be32(data, 0).to_string(), be32(data, 4).to_string(), be32(data, 8).to_string(), be32(data, 12).to_string(), be32(data, 16).to_string(), num(ms), t(match at(data, 24) { 0 => "None", 1 => "Background", 2 => "Previous", _ => "?" }), t(if at(data, 25) == 0 { "Source" } else { "Over" })]);
            }
            "IDAT" => idat += len,
            "IEND" => ended = true,
            _ => {}
        }
        pos += 12 + len;
        if ended {
            break;
        }
    }
    let trailing = bytes.len().saturating_sub(pos);
    row(&mut ihdr, "Chunks", n.to_string());
    row(&mut ihdr, "Compressed picture data (IDAT)", size_text(idat));
    row(&mut ihdr, "CRC check", if bad == 0 { t("Every chunk's checksum is good") } else { tf!("{} chunks have a bad checksum", bad) });
    if !ended {
        row(&mut ihdr, "IEND", t("Missing: the file is cut short"));
    }
    if trailing > 0 && ended {
        row(&mut ihdr, "Data after IEND", size_text(trailing));
    }
    let channels = match ct {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    b.colour = t(png_colour_name(ct));
    b.channels = Some(channels);
    b.bits_channel = Some(depth.to_string());
    b.bits_pixel = Some(if ct == 3 { depth } else { channels * depth });
    b.planes = (ct == 3 || ct == 0).then(|| if ct == 3 { tf!("{} (indexed, up to {} colours)", depth, 1u32 << depth.min(8)) } else { depth.to_string() });
    b.palette = (ct == 3).then_some(palette.len());
    b.alpha = Some(if matches!(ct, 4 | 6) { t("Yes, a full channel") } else if !trns.is_empty() { t("Yes, from the tRNS chunk") } else { t("No") });
    b.grey = Some(matches!(ct, 0 | 4));
    b.compression = t("Deflate");
    b.scan = t(if interlace == 1 { "Interlaced (Adam7)" } else { "Not interlaced" });
    b.frames = (anim_frames > 1).then_some(anim_frames as usize);
    b.space = if !icc_name.is_empty() {
        icc_name
    } else if srgb {
        "sRGB".into()
    } else {
        String::new()
    };
    basics(out, b);
    if anim_frames > 0 {
        row(&mut anim, "Total time of one play", format!("{} ms", num(total_ms)));
        anim.tables.push(frames);
    }
    out.sections.push(ihdr);
    if !more.rows.is_empty() {
        out.sections.push(more);
    }
    if !palette.is_empty() {
        let mut s = section("PLTE: palette");
        s.tables.push(palette_table("Palette", &palette, &trns));
        out.sections.push(s);
    }
    if anim_frames > 0 {
        out.sections.push(anim);
    }
    if !texts.rows.is_empty() {
        let mut s = section("Text chunks");
        s.tables.push(texts);
        out.sections.push(s);
    }
    let mut s = section("Chunks");
    s.tables.push(chunks);
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- GIF

fn gif_blocks(bytes: &[u8], mut pos: usize) -> (Vec<u8>, usize) {
    let mut data = Vec::new();
    while let Some(&n) = bytes.get(pos) {
        pos += 1;
        if n == 0 {
            break;
        }
        data.extend_from_slice(bytes.get(pos..pos + n as usize).unwrap_or(&[]));
        pos += n as usize;
    }
    (data, pos)
}

fn gif(bytes: &[u8], out: &mut Out) {
    let version = latin1(bytes.get(3..6).unwrap_or(&[]));
    let (w, h) = (le16(bytes, 6), le16(bytes, 8));
    let packed = at(bytes, 10);
    let bg = at(bytes, 11);
    let aspect = at(bytes, 12);
    let gct_size = if packed & 0x80 != 0 { 2usize << (packed & 7) } else { 0 };
    let mut lsd = section("Logical screen");
    row(&mut lsd, "Version", version.clone());
    row(&mut lsd, "Screen", format!("{w} \u{D7} {h}"));
    row(&mut lsd, "Colour resolution", tf!("{} bits per primary", ((packed >> 4) & 7) + 1));
    row(&mut lsd, "Global colour table", if gct_size > 0 { format!("{}{}", tf!("{} colours", gct_size), if packed & 8 != 0 { t(", sorted") } else { String::new() }) } else { t("None") });
    if gct_size > 0 {
        row(&mut lsd, "Background colour", tf!("index {}", bg));
    }
    row(&mut lsd, "Pixel aspect ratio", if aspect == 0 { t("Not given (square)") } else { num((f64::from(aspect) + 15.0) / 64.0) });
    let mut pos = 13;
    let mut palette = Vec::new();
    if gct_size > 0 {
        palette = bytes.get(13..13 + gct_size * 3).unwrap_or(&[]).as_chunks::<3>().0.to_vec();
        pos += gct_size * 3;
    }
    let mut frames = table("Frames", &["#", "Offset", "x", "y", "Width", "Height", "Delay (ms)", "Dispose", "Transparent index", "Colour table", "Interlaced"]);
    let mut exts = table("Extensions", &["Offset", "Kind", "Size", "Content"]);
    let mut loops = None;
    let (mut delay, mut dispose, mut trans) = (0u32, 0u32, None);
    let mut total = 0u32;
    let mut any_trans = false;
    let mut any_local = false;
    let mut any_interlace = false;
    let mut count = 0usize;
    let mut comments = section("Comments");
    while pos < bytes.len() {
        match bytes[pos] {
            0x21 => {
                let label = at(bytes, pos + 1);
                let start = pos;
                match label {
                    0xF9 => {
                        let p = at(bytes, pos + 3);
                        dispose = (p >> 2) & 7;
                        delay = le16(bytes, pos + 4) * 10;
                        trans = (p & 1 == 1).then(|| at(bytes, pos + 6));
                        let (_, p2) = gif_blocks(bytes, pos + 2);
                        pos = p2;
                        exts.rows.push(vec![start.to_string(), t("Graphic control"), "4".into(), format!("delay {delay} ms, dispose {dispose}{}", trans.map_or(String::new(), |i| format!(", transparent index {i}")))]);
                    }
                    0xFE => {
                        let (data, p2) = gif_blocks(bytes, pos + 2);
                        let text = latin1(&data);
                        out.payloads.texts.push((t("GIF comment"), t("Comment"), text.clone()));
                        row(&mut comments, "Comment", text.clone());
                        exts.rows.push(vec![start.to_string(), t("Comment"), data.len().to_string(), text.chars().take(80).collect()]);
                        pos = p2;
                    }
                    0xFF => {
                        let idlen = at(bytes, pos + 2) as usize;
                        let id = latin1(bytes.get(pos + 3..pos + 3 + idlen).unwrap_or(&[]));
                        let (data, p2) = gif_blocks(bytes, pos + 3 + idlen);
                        let mut note = String::new();
                        if id.starts_with("NETSCAPE") && data.first() == Some(&1) {
                            let l = le16(&data, 1);
                            loops = Some(l);
                            note = if l == 0 { t("Loops forever") } else { tf!("Loops {} times", l) };
                        } else if id.starts_with("XMP Data") {
                            let text = utf8(&data);
                            let cut = text.find("</x:xmpmeta>").map_or(text.len(), |i| i + 12);
                            let end = text[cut..].find("?>").map_or(cut, |i| cut + i + 2);
                            out.payloads.xmp.push(text[..end.min(text.len())].to_string());
                            note = "XMP".into();
                        } else if id.starts_with("ICCRGBG") {
                            out.payloads.icc = Some(data.clone());
                            note = t("ICC profile");
                        }
                        exts.rows.push(vec![start.to_string(), format!("{} ({id})", t("Application")), data.len().to_string(), note]);
                        pos = p2;
                    }
                    0x01 => {
                        let (data, p2) = gif_blocks(bytes, pos + 2);
                        exts.rows.push(vec![start.to_string(), t("Plain text"), data.len().to_string(), latin1(&data).chars().take(80).collect()]);
                        pos = p2;
                    }
                    _ => {
                        let (data, p2) = gif_blocks(bytes, pos + 2);
                        exts.rows.push(vec![start.to_string(), format!("0x{label:02X}"), data.len().to_string(), String::new()]);
                        pos = p2;
                    }
                }
            }
            0x2C => {
                count += 1;
                let (x, y, fw, fh) = (le16(bytes, pos + 1), le16(bytes, pos + 3), le16(bytes, pos + 5), le16(bytes, pos + 7));
                let p = at(bytes, pos + 9);
                let lct = if p & 0x80 != 0 { 2usize << (p & 7) } else { 0 };
                let il = p & 0x40 != 0;
                any_interlace |= il;
                any_local |= lct > 0;
                any_trans |= trans.is_some();
                total += delay;
                if frames.rows.len() < 3000 {
                    frames.rows.push(vec![count.to_string(), pos.to_string(), x.to_string(), y.to_string(), fw.to_string(), fh.to_string(), delay.to_string(), t(match dispose { 0 => "Unspecified", 1 => "Keep", 2 => "Background", 3 => "Previous", _ => "?" }), trans.map_or("-".into(), |i| i.to_string()), if lct > 0 { tf!("Local, {} colours", lct) } else { t("Global") }, t(if il { "Yes" } else { "No" })]);
                }
                pos += 10 + lct * 3;
                // The LZW minimum code size, then the data's blocks.
                let (_, p2) = gif_blocks(bytes, pos + 1);
                pos = p2;
                delay = 0;
                dispose = 0;
                trans = None;
            }
            _ => break,
        }
    }
    let mut b = Basics { format: format!("GIF ({version})"), width: w, height: h, ..Basics::default() };
    b.colour = t("Indexed (palette)");
    b.channels = Some(1);
    let depth = if gct_size > 0 { gct_size.trailing_zeros() } else { 8 };
    b.bits_channel = Some(depth.to_string());
    b.bits_pixel = Some(depth);
    b.planes = Some(tf!("{} (up to {} colours a frame)", depth, 1u32 << depth));
    b.palette = (gct_size > 0).then_some(gct_size);
    b.alpha = Some(t(if any_trans { "Yes, one transparent colour" } else { "No" }));
    b.grey = Some(false);
    b.compression = t("LZW");
    b.scan = t(if any_interlace { "Interlaced" } else { "Not interlaced" });
    b.frames = Some(count);
    basics(out, b);
    if count > 1 {
        let again = loops.map_or(String::new(), |l| format!(", {}", if l == 0 { t("loops forever") } else { tf!("loops {} times", l) }));
        out.summary.push((t("Animation"), format!("{total} ms{again}")));
    }
    out.sections.push(lsd);
    if !palette.is_empty() {
        let mut s = section("Global colour table");
        s.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(s);
    }
    let mut s = section("Frames");
    row(&mut s, "Frames", count.to_string());
    if any_local {
        row(&mut s, "Local colour tables", t("Some frames have their own"));
    }
    s.tables.push(frames);
    out.sections.push(s);
    if !comments.rows.is_empty() {
        out.sections.push(comments);
    }
    if !exts.rows.is_empty() {
        let mut s = section("Extensions");
        s.tables.push(exts);
        out.sections.push(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn tiny_png(extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1A\n".to_vec();
        let mut chunk = |kind: &str, data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.as_bytes().to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc32(&body).to_be_bytes());
        };
        chunk("IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        for (k, d) in extra {
            chunk(k, d);
        }
        chunk("IEND", &[]);
        out
    }

    #[test]
    fn crc_of_iend_is_the_known_value() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn png_text_and_chunks_are_listed() {
        let mut text = b"parameters\0".to_vec();
        text.extend_from_slice(b"a cat\nSteps: 20, Sampler: Euler");
        let png = tiny_png(&[("tEXt", text), ("pHYs", vec![0, 0, 0x0B, 0x13, 0, 0, 0x0B, 0x13, 1])]);
        let (summary, sections, payloads, _) = structure("a.png", &png);
        assert!(summary.iter().any(|(k, v)| k == "Size" && v.contains("2 \u{D7} 2")));
        assert!(summary.iter().any(|(k, v)| k == "Resolution" && v == "72 DPI"));
        assert_eq!(payloads.texts[0].1, "parameters");
        assert!(payloads.texts[0].2.contains("Steps: 20"));
        let chunks = sections.iter().find(|s| s.title == "Chunks").unwrap();
        assert_eq!(chunks.tables[0].rows.len(), 4);
        assert!(chunks.tables[0].rows[1][4].contains("good"));
    }

    #[test]
    fn a_bad_png_crc_is_said() {
        let mut png = tiny_png(&[]);
        png[29] ^= 1;
        let (_, sections, ..) = structure("a.png", &png);
        assert!(sections[0].rows.iter().any(|(k, v)| k == "CRC check" && v.contains("bad")));
    }

    fn jpeg_bytes() -> Vec<u8> {
        let mut j = vec![0xFF, 0xD8];
        j.extend_from_slice(&[0xFF, 0xE0, 0, 16]);
        j.extend_from_slice(b"JFIF\0\x01\x02\x01\0\x48\0\x48\0\0");
        j.extend_from_slice(&[0xFF, 0xFE, 0, 8]);
        j.extend_from_slice(b"hello\0");
        j.extend_from_slice(&[0xFF, 0xE1, 0, 14]);
        j.extend_from_slice(b"Exif\0\0II*\0\x08\0");
        j.extend_from_slice(&[0xFF, 0xDB, 0, 67, 0]);
        j.extend((0..64).map(|i| STD_LUMINANCE[ZIGZAG[i]] as u8));
        j.extend_from_slice(&[0xFF, 0xC0, 0, 17, 8, 0, 8, 0, 16, 3, 1, 0x22, 0, 2, 0x11, 0, 3, 0x11, 0]);
        j.extend_from_slice(&[0xFF, 0xDA, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0, 0x12, 0x34, 0xFF, 0xD9]);
        j
    }

    #[test]
    fn jpeg_structure_is_read() {
        let (summary, sections, payloads, _) = structure("a.jpg", &jpeg_bytes());
        let get = |k: &str| summary.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(get("Size"), "16 \u{D7} 8 pixels");
        assert_eq!(get("Resolution"), "72 DPI");
        assert!(get("Compression").contains("4:2:0"));
        assert_eq!(payloads.exif.len(), 1);
        assert_eq!(payloads.texts[0].2, "hello");
        let frame = sections.iter().find(|s| s.title == "JPEG frame").unwrap();
        assert!(frame.rows.iter().any(|(k, v)| k == "Estimated quality" && v.starts_with("50")));
        let segs = sections.iter().find(|s| s.title == "Marker segments").unwrap();
        assert_eq!(segs.tables[0].rows.len(), 8);
    }

    #[test]
    fn gif_frames_are_listed() {
        let mut g = b"GIF89a".to_vec();
        g.extend_from_slice(&[2, 0, 2, 0, 0x80, 0, 0, 255, 0, 0, 0, 255, 0]);
        g.extend_from_slice(&[0x21, 0xFF, 11]);
        g.extend_from_slice(b"NETSCAPE2.0");
        g.extend_from_slice(&[3, 1, 0, 0, 0]);
        for _ in 0..2 {
            g.extend_from_slice(&[0x21, 0xF9, 4, 0x05, 10, 0, 0, 0]);
            g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0x44, 0x01, 0]);
        }
        g.extend_from_slice(&[0x21, 0xFE, 2, b'h', b'i', 0, 0x3B]);
        let (summary, sections, payloads, _) = structure("a.gif", &g);
        assert!(summary.iter().any(|(k, v)| k == "Frames" && v == "2"));
        assert!(summary.iter().any(|(k, v)| k == "Animation" && v.contains("200 ms")));
        assert_eq!(payloads.texts[0].2, "hi");
        assert!(sections.iter().any(|s| s.title == "Global colour table"));
    }
}
