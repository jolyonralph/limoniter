//! `image_format`'s readers for BMP, QOI, PNM, TGA, PCX, the Amiga's IFF ILBM and the other machines' pictures.

use crate::i18n::tf;
use crate::image_format::{at, basics, be16, be32, hex_colour, latin1, le16, le32, num, palette_table, row, section, size_text, t, table, utf8, Basics, Out};

// ---------------------------------------------------------------------------------------------------- BMP

pub fn bmp(bytes: &[u8], out: &mut Out) {
    let offset = le32(bytes, 10);
    let hsize = le32(bytes, 14) as usize;
    let mut hdr = section("BMP header");
    row(&mut hdr, "File size in header", size_text(le32(bytes, 2) as usize));
    row(&mut hdr, "Picture data starts at", offset.to_string());
    let version = match hsize {
        12 => "BITMAPCOREHEADER (OS/2 1.x)",
        40 => "BITMAPINFOHEADER (Windows 3)",
        52 => "BITMAPV2INFOHEADER",
        56 => "BITMAPV3INFOHEADER",
        64 => "OS/2 2.x header",
        108 => "BITMAPV4HEADER (Windows 95)",
        124 => "BITMAPV5HEADER (Windows 98)",
        _ => "Unknown header",
    };
    row(&mut hdr, "Header", format!("{hsize} bytes: {}", t(version)));
    let (w, h, bpp, comp, ppm_x, ppm_y, used);
    if hsize == 12 {
        w = le16(bytes, 18);
        h = le16(bytes, 20) as i32;
        bpp = le16(bytes, 24);
        (comp, ppm_x, ppm_y, used) = (0, 0, 0, 0);
    } else {
        w = le32(bytes, 18);
        h = le32(bytes, 22) as i32;
        bpp = le16(bytes, 28);
        comp = le32(bytes, 30);
        ppm_x = le32(bytes, 38);
        ppm_y = le32(bytes, 42);
        used = le32(bytes, 46) as usize;
    }
    let comp_name = match comp {
        0 => "RGB (none)",
        1 => "RLE 8-bit",
        2 => "RLE 4-bit",
        3 => "Bit fields",
        4 => "JPEG",
        5 => "PNG",
        6 => "Bit fields with alpha",
        _ => "Other",
    };
    row(&mut hdr, "Width", w.to_string());
    row(&mut hdr, "Height", format!("{}{}", h.unsigned_abs(), t(if h < 0 { " (stored top-down)" } else { " (stored bottom-up)" })));
    row(&mut hdr, "Planes", le16(bytes, if hsize == 12 { 22 } else { 26 }).to_string());
    row(&mut hdr, "Bits per pixel", bpp.to_string());
    row(&mut hdr, "Compression", format!("{comp}: {}", t(comp_name)));
    let mut masks = None;
    let mask_at = 14 + 40;
    if hsize >= 52 || comp == 3 || comp == 6 {
        let m: Vec<u32> = (0..4).map(|i| le32(bytes, mask_at + i * 4)).collect();
        let n = if hsize >= 56 || comp == 6 { 4 } else { 3 };
        if hsize >= 52 || comp == 3 || comp == 6 {
            row(&mut hdr, "Colour masks", ["red", "green", "blue", "alpha"].iter().zip(&m).take(n).map(|(k, v)| format!("{k} {v:08X}")).collect::<Vec<_>>().join(", "));
            masks = Some(m);
        }
    }
    if hsize >= 40 {
        row(&mut hdr, "Image data size", le32(bytes, 34).to_string());
        row(&mut hdr, "Resolution", if ppm_x > 0 { format!("{ppm_x} \u{D7} {ppm_y} {}", t("pixels per metre")) } else { t("Not given") });
        row(&mut hdr, "Colours used", if used == 0 { t("All the colour depth allows") } else { used.to_string() });
        row(&mut hdr, "Important colours", le32(bytes, 50).to_string());
    }
    if hsize >= 108 {
        let cs = le32(bytes, 70);
        row(&mut hdr, "Colour space", match cs { 0 => t("Calibrated RGB"), 0x7352_4742 => "sRGB".into(), 0x5769_6E20 => t("Windows default"), 0x4C49_4E4B => t("Linked profile"), 0x4D42_4544 => t("Embedded profile"), _ => format!("0x{cs:08X}") });
        if cs == 0x4D42_4544 && hsize >= 124 {
            let (po, ps) = (le32(bytes, 14 + 112) as usize, le32(bytes, 14 + 116) as usize);
            out.payloads.icc = bytes.get(14 + po..14 + po + ps).map(<[u8]>::to_vec);
        }
        if hsize >= 124 {
            row(&mut hdr, "Rendering intent", t(match le32(bytes, 14 + 108) { 1 => "Saturation", 2 => "Relative colorimetric", 4 => "Perceptual", 8 => "Absolute colorimetric", _ => "Unknown" }));
        }
        row(&mut hdr, "Gamma (red, green, blue)", format!("{}, {}, {}", num(f64::from(le32(bytes, 14 + 96)) / 65536.0), num(f64::from(le32(bytes, 14 + 100)) / 65536.0), num(f64::from(le32(bytes, 14 + 104)) / 65536.0)));
    }
    let mut palette = Vec::new();
    if bpp <= 8 {
        let n = if used > 0 { used } else { 1usize << bpp };
        let start = 14 + hsize;
        let entry = if hsize == 12 { 3 } else { 4 };
        for i in 0..n.min(256) {
            let o = start + i * entry;
            if o + 3 > bytes.len() || o >= offset as usize {
                break;
            }
            palette.push([bytes[o + 2], bytes[o + 1], bytes[o]]);
        }
    }
    let alpha = bpp == 32 && masks.as_ref().is_none_or(|m| m[3] != 0) && (comp == 6 || hsize >= 56 || comp == 3);
    let mut b = Basics { format: format!("BMP ({})", t(version)), width: w, height: h.unsigned_abs(), ..Basics::default() };
    b.colour = t(if bpp <= 8 { "Indexed (palette)" } else { "RGB" });
    b.channels = Some(if bpp <= 8 { 1 } else if alpha { 4 } else { 3 });
    b.bits_channel = Some(match bpp { 16 => "5 (or per masks)".into(), 24 | 32 => "8".into(), n => n.to_string() });
    b.bits_pixel = Some(bpp);
    b.planes = (bpp <= 8).then(|| bpp.to_string());
    b.palette = (bpp <= 8).then_some(palette.len());
    b.alpha = Some(t(if alpha { "Yes" } else { "No" }));
    b.grey = Some(false);
    b.dpi = (ppm_x > 0).then(|| (f64::from(ppm_x) * 0.0254, f64::from(ppm_y) * 0.0254));
    b.compression = t(comp_name);
    b.scan = t(if h < 0 { "Top-down" } else { "Bottom-up" });
    basics(out, b);
    out.sections.push(hdr);
    if !palette.is_empty() {
        let mut s = section("Colour table");
        s.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(s);
    }
}

// ---------------------------------------------------------------------------------------------------- QOI, PNM

pub fn qoi(bytes: &[u8], out: &mut Out) {
    let (w, h, ch, cs) = (be32(bytes, 4), be32(bytes, 8), at(bytes, 12), at(bytes, 13));
    let mut s = section("QOI header");
    row(&mut s, "Channels", ch.to_string());
    row(&mut s, "Colour space", t(if cs == 0 { "sRGB with linear alpha" } else { "All channels linear" }));
    row(&mut s, "Compressed size", size_text(bytes.len().saturating_sub(14)));
    let mut b = Basics { format: "QOI (Quite OK Image)".into(), width: w, height: h, colour: t(if ch == 4 { "RGBA" } else { "RGB" }), channels: Some(ch), bits_channel: Some("8".into()), bits_pixel: Some(ch * 8), ..Basics::default() };
    b.alpha = Some(t(if ch == 4 { "Yes" } else { "No" }));
    b.grey = Some(false);
    b.compression = t("QOI (index, run and delta ops)");
    basics(out, b);
    out.sections.push(s);
}

pub fn pnm(bytes: &[u8], out: &mut Out) {
    let kind = bytes[1];
    // The header's words, skipping comments.
    let mut words: Vec<String> = Vec::new();
    let mut pos = 2;
    let mut comments = Vec::new();
    while words.len() < 4 && pos < bytes.len() && kind != b'7' {
        if bytes[pos] == b'#' {
            let end = bytes[pos..].iter().position(|&c| c == b'\n').map_or(bytes.len(), |p| pos + p);
            comments.push(utf8(&bytes[pos + 1..end]).trim().to_string());
            pos = end;
        } else if bytes[pos].is_ascii_whitespace() {
            pos += 1;
        } else {
            let end = bytes[pos..].iter().position(|c| c.is_ascii_whitespace()).map_or(bytes.len(), |p| pos + p);
            words.push(utf8(&bytes[pos..end]));
            pos = end;
            if (kind == b'1' || kind == b'4') && words.len() == 2 {
                break;
            }
        }
    }
    let num_ = |i: usize| words.get(i).and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
    let mut s = section("PNM header");
    let (name, bits, channels, ascii) = match kind {
        b'1' => ("PBM bitmap (ASCII)", 1, 1, true),
        b'2' => ("PGM greymap (ASCII)", 8, 1, true),
        b'3' => ("PPM pixmap (ASCII)", 8, 3, true),
        b'4' => ("PBM bitmap (binary)", 1, 1, false),
        b'5' => ("PGM greymap (binary)", 8, 1, false),
        b'6' => ("PPM pixmap (binary)", 8, 3, false),
        _ => ("PAM (P7)", 8, 3, false),
    };
    let (mut w, mut h) = (num_(0), num_(1));
    let mut maxval = if matches!(kind, b'1' | b'4') { 1 } else { num_(2) };
    let mut ch = channels;
    let mut tupl = String::new();
    if kind == b'7' {
        for line in utf8(bytes.get(3..bytes.len().min(400)).unwrap_or(&[])).lines() {
            let mut p = line.split_whitespace();
            match (p.next(), p.next()) {
                (Some("WIDTH"), Some(v)) => w = v.parse().unwrap_or(0),
                (Some("HEIGHT"), Some(v)) => h = v.parse().unwrap_or(0),
                (Some("DEPTH"), Some(v)) => ch = v.parse().unwrap_or(3),
                (Some("MAXVAL"), Some(v)) => maxval = v.parse().unwrap_or(255),
                (Some("TUPLTYPE"), Some(v)) => tupl = v.to_string(),
                (Some("ENDHDR"), _) => break,
                _ => {}
            }
        }
        row(&mut s, "Tuple type", tupl.clone());
    }
    row(&mut s, "Encoding", t(if ascii { "Plain text numbers" } else { "Binary" }));
    row(&mut s, "Maximum value", maxval.to_string());
    for c in &comments {
        row(&mut s, "Comment", c.clone());
        out.payloads.texts.push((t("PNM comment"), t("Comment"), c.clone()));
    }
    let depth = if matches!(kind, b'1' | b'4') { 1 } else if maxval > 255 { 16 } else { bits };
    let mut b = Basics { format: name.into(), width: w, height: h, colour: t(match (ch, kind) { (1, b'1' | b'4') => "Black and white", (1, _) => "Greyscale", (2, _) => "Greyscale with alpha", (4, _) => "RGBA", _ => "RGB" }), channels: Some(ch), bits_channel: Some(depth.to_string()), bits_pixel: Some(depth * ch), ..Basics::default() };
    b.grey = Some(ch <= 2);
    b.alpha = Some(t(if matches!(ch, 2 | 4) && kind == b'7' { "Yes" } else { "No" }));
    b.compression = t("None");
    basics(out, b);
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- TGA, PCX

pub fn tga(bytes: &[u8], out: &mut Out) {
    let (idlen, cmap, kind) = (at(bytes, 0) as usize, at(bytes, 1), at(bytes, 2));
    let (cfirst, clen, csize) = (le16(bytes, 3), le16(bytes, 5), at(bytes, 7));
    let (xo, yo, w, h, bpp, desc) = (le16(bytes, 8), le16(bytes, 10), le16(bytes, 12), le16(bytes, 14), at(bytes, 16), at(bytes, 17));
    let mut s = section("TGA header");
    let kind_name = match kind {
        0 => "No image data",
        1 => "Colour-mapped",
        2 => "True-colour",
        3 => "Greyscale",
        9 => "Colour-mapped, RLE",
        10 => "True-colour, RLE",
        11 => "Greyscale, RLE",
        _ => "Unknown",
    };
    row(&mut s, "Image type", format!("{kind}: {}", t(kind_name)));
    row(&mut s, "Image ID", if idlen == 0 { t("None") } else { latin1(bytes.get(18..18 + idlen).unwrap_or(&[])) });
    row(&mut s, "Colour map", if cmap == 1 { format!("{clen} entries of {csize} bits, from {cfirst}") } else { t("None") });
    row(&mut s, "Origin", format!("{xo}, {yo}"));
    row(&mut s, "Pixel depth", bpp.to_string());
    row(&mut s, "Alpha bits", (desc & 15).to_string());
    row(&mut s, "Row order", t(if desc & 0x20 != 0 { "Top to bottom" } else { "Bottom to top" }));
    row(&mut s, "Column order", t(if desc & 0x10 != 0 { "Right to left" } else { "Left to right" }));
    let footer = bytes.ends_with(b"TRUEVISION-XFILE.\0");
    row(&mut s, "Version", t(if footer { "2.0 (has a footer)" } else { "1.0 (no footer)" }));
    let mut palette = Vec::new();
    if cmap == 1 && csize >= 15 {
        let eb = (csize as usize).div_ceil(8);
        for i in 0..clen.min(256) as usize {
            let o = 18 + idlen + i * eb;
            if o + eb > bytes.len() {
                break;
            }
            palette.push(match eb {
                2 => {
                    let v = le16(bytes, o);
                    [(((v >> 10) & 31) * 255 / 31) as u8, (((v >> 5) & 31) * 255 / 31) as u8, ((v & 31) * 255 / 31) as u8]
                }
                _ => [bytes[o + 2], bytes[o + 1], bytes[o]],
            });
        }
    }
    let grey = matches!(kind, 3 | 11);
    let mut b = Basics { format: "TGA (Truevision Targa)".into(), width: w, height: h, ..Basics::default() };
    b.colour = t(kind_name);
    b.bits_pixel = Some(bpp);
    b.channels = Some(if cmap == 1 || grey { 1 } else { (bpp / 8).max(1) });
    b.planes = (cmap == 1 || grey).then(|| bpp.to_string());
    b.palette = (!palette.is_empty()).then_some(palette.len());
    b.alpha = Some(t(if desc & 15 > 0 { "Yes" } else { "No" }));
    b.grey = Some(grey);
    b.compression = t(if kind >= 9 { "RLE" } else { "None" });
    b.scan = t(if desc & 0x20 != 0 { "Top-down" } else { "Bottom-up" });
    basics(out, b);
    out.sections.push(s);
    if !palette.is_empty() {
        let mut p = section("Colour map");
        p.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(p);
    }
}

pub fn pcx(bytes: &[u8], out: &mut Out) {
    let version = at(bytes, 1);
    let (bpp, planes) = (at(bytes, 3), at(bytes, 65));
    let (x0, y0, x1, y1) = (le16(bytes, 4), le16(bytes, 6), le16(bytes, 8), le16(bytes, 10));
    let (w, h) = (x1.wrapping_sub(x0).wrapping_add(1), y1.wrapping_sub(y0).wrapping_add(1));
    let (hdpi, vdpi) = (le16(bytes, 12), le16(bytes, 14));
    let mut s = section("PCX header");
    row(&mut s, "Version", format!("{version}: {}", t(match version { 0 => "PC Paintbrush 2.5", 2 => "2.8 with palette", 3 => "2.8 without palette", 4 => "PC Paintbrush for Windows", 5 => "3.0 and up (256-colour palette at the end)", _ => "unknown" })));
    row(&mut s, "Window", format!("{x0}, {y0} to {x1}, {y1}"));
    row(&mut s, "Bits per pixel in each plane", bpp.to_string());
    row(&mut s, "Planes", planes.to_string());
    row(&mut s, "Bytes per plane per row", le16(bytes, 66).to_string());
    row(&mut s, "Palette info", t(match le16(bytes, 68) { 1 => "Colour or black and white", 2 => "Greyscale", _ => "Not given" }));
    let mut palette: Vec<[u8; 3]> = Vec::new();
    if version == 5 && bytes.len() > 769 && bytes[bytes.len() - 769] == 0x0C && bpp * planes == 8 {
        palette = bytes[bytes.len() - 768..].as_chunks::<3>().0.to_vec();
    } else if bpp * planes <= 4 {
        palette = bytes.get(16..16 + (3 << (bpp * planes).min(4))).unwrap_or(&[]).as_chunks::<3>().0.to_vec();
    }
    let depth = bpp * planes;
    let mut b = Basics { format: "PCX (ZSoft PC Paintbrush)".into(), width: w, height: h, ..Basics::default() };
    b.colour = t(if depth <= 8 { "Indexed (palette)" } else { "RGB" });
    b.channels = Some(if depth <= 8 { 1 } else { planes });
    b.bits_channel = Some(bpp.to_string());
    b.bits_pixel = Some(depth);
    b.planes = Some(if planes > 1 { tf!("{} planes of {} bits ({} total)", planes, bpp, depth) } else { depth.to_string() });
    b.palette = (!palette.is_empty()).then_some(palette.len());
    b.alpha = Some(t(if planes == 4 && bpp == 8 { "Yes" } else { "No" }));
    b.dpi = Some((f64::from(hdpi), f64::from(vdpi)));
    b.compression = t(if at(bytes, 2) == 1 { "RLE" } else { "None" });
    basics(out, b);
    out.sections.push(s);
    if !palette.is_empty() {
        let mut p = section("Palette");
        p.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(p);
    }
}

// ---------------------------------------------------------------------------------------------------- IFF ILBM

fn camg_flags(v: u32) -> Vec<&'static str> {
    [(0x8000, "HIRES"), (0x0004, "LACE"), (0x0020, "SUPERHIRES"), (0x0800, "HAM"), (0x0080, "EXTRA_HALFBRITE"), (0x0400, "DUALPF"), (0x0040, "PFBA"), (0x0002, "GENLOCK_VIDEO"), (0x0100, "GENLOCK_AUDIO"), (0x1000, "VP_HIDE"), (0x0001, "GFXB_SPRITES")].iter().filter(|(bit, _)| v & bit != 0).map(|(_, n)| *n).collect()
}

pub fn ilbm(bytes: &[u8], out: &mut Out) {
    let form = latin1(&bytes[8..12]);
    let mut chunks = table("Chunks", &["#", "Offset", "ID", "Size", "Notes"]);
    let mut hdr = section("BMHD: bitmap header");
    let mut text = section("Text chunks");
    let mut cycles = table("Colour cycling", &["Chunk", "Range", "Colours", "Speed (steps/second)", "Direction", "Active"]);
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let (mut w, mut h, mut planes, mut masking, mut compression) = (0, 0, 0, 0, 0);
    let mut camg = None;
    let mut dpi = None;
    let mut aspect = (0, 0);
    let mut extra = section("Other chunks");
    let mut pos = 12;
    let mut n = 0;
    while pos + 8 <= bytes.len() {
        let id = latin1(&bytes[pos..pos + 4]);
        let size = be32(bytes, pos + 4) as usize;
        let data = bytes.get(pos + 8..(pos + 8 + size).min(bytes.len())).unwrap_or(&[]);
        n += 1;
        let mut note = String::new();
        match id.as_str() {
            "BMHD" => {
                (w, h, planes, masking, compression) = (be16(data, 0), be16(data, 2), at(data, 8), at(data, 9), at(data, 10));
                let trans = be16(data, 12);
                aspect = (at(data, 14), at(data, 15));
                row(&mut hdr, "Size", format!("{w} \u{D7} {h}"));
                row(&mut hdr, "Position", format!("{}, {}", be16(data, 4) as i16, be16(data, 6) as i16));
                row(&mut hdr, "Bit planes", planes.to_string());
                row(&mut hdr, "Masking", t(match masking { 0 => "None", 1 => "A mask plane (one extra bit plane)", 2 => "Transparent colour", 3 => "Lasso", _ => "Unknown" }));
                row(&mut hdr, "Compression", t(match compression { 0 => "None", 1 => "ByteRun1", _ => "Unknown" }));
                if masking == 2 {
                    row(&mut hdr, "Transparent colour", tf!("index {}", trans));
                }
                row(&mut hdr, "Pixel aspect (x:y)", format!("{}:{}", aspect.0, aspect.1));
                row(&mut hdr, "Page size", format!("{} \u{D7} {}", be16(data, 16), be16(data, 18)));
                note = format!("{w} \u{D7} {h}, {planes} planes");
            }
            "CMAP" => {
                palette = data.as_chunks::<3>().0.to_vec();
                note = tf!("{} colours", palette.len());
            }
            "CAMG" => {
                let v = be32(data, 0);
                camg = Some(v);
                note = format!("0x{v:08X}: {}", camg_flags(v).join(" | "));
            }
            "CRNG" => {
                let (rate, flags, lo, hi) = (be16(data, 2), be16(data, 4), at(data, 6), at(data, 7));
                cycles.rows.push(vec!["CRNG".into(), format!("{lo}\u{2013}{hi}"), (hi.saturating_sub(lo) + 1).to_string(), num(f64::from(rate) / 16384.0 * 60.0), t(if flags & 2 != 0 { "Backwards" } else { "Forwards" }), t(if flags & 1 != 0 { "Yes" } else { "No" })]);
            }
            "CCRT" => {
                let (dir, lo, hi) = (be16(data, 0) as i16, at(data, 2), at(data, 3));
                let secs = f64::from(be32(data, 4)) + f64::from(be32(data, 8)) / 1e6;
                cycles.rows.push(vec!["CCRT".into(), format!("{lo}\u{2013}{hi}"), (hi.saturating_sub(lo) + 1).to_string(), if secs > 0.0 { num(1.0 / secs) } else { "-".into() }, t(match dir { 0 => "Not cycling", 1 => "Forwards", _ => "Backwards" }), t(if dir != 0 { "Yes" } else { "No" })]);
            }
            "DRNG" => {
                let (lo, hi, flags) = (at(data, 0), at(data, 1), be16(data, 2));
                cycles.rows.push(vec!["DRNG".into(), format!("{lo}\u{2013}{hi}"), (hi.saturating_sub(lo) + 1).to_string(), format!("{} ({})", be16(data, 2), t("see flags")), format!("{} true-colour, {} indexed registers", at(data, 5), at(data, 6)), t(if flags & 1 != 0 { "Yes" } else { "No" })]);
            }
            "GRAB" => {
                row(&mut extra, "Hot spot (GRAB)", format!("{}, {}", be16(data, 0) as i16, be16(data, 2) as i16));
                note = "hot spot".into();
            }
            "DPI " => {
                dpi = Some((f64::from(be16(data, 0)), f64::from(be16(data, 2))));
                note = format!("{} \u{D7} {} DPI", be16(data, 0), be16(data, 2));
            }
            "NAME" | "AUTH" | "ANNO" | "(c) " | "TEXT" => {
                let s = latin1(data).trim_end_matches('\0').to_string();
                let label = match id.as_str() { "NAME" => "Name", "AUTH" => "Author", "ANNO" => "Annotation", "(c) " => "Copyright", _ => "Text" };
                row(&mut text, label, s.clone());
                out.payloads.texts.push((format!("IFF {id}"), t(label), s.clone()));
                note = s.chars().take(60).collect();
            }
            "XMP0" | "XMP " => out.payloads.xmp.push(utf8(data).trim_end_matches('\0').to_string()),
            "EXIF" => out.payloads.exif.push(data.strip_prefix(b"Exif\0\0").unwrap_or(data).to_vec()),
            "DEST" | "SPRT" | "TINY" | "CLUT" | "SHAM" | "CTBL" | "PCHG" | "DPPS" | "DPPV" => note = t("(known, not decoded)"),
            _ => {}
        }
        if chunks.rows.len() < 2000 {
            chunks.rows.push(vec![n.to_string(), pos.to_string(), id, size.to_string(), note]);
        }
        pos += 8 + size + (size & 1);
    }
    let flags = camg.unwrap_or(0);
    let ham = flags & 0x0800 != 0;
    let ehb = flags & 0x0080 != 0 || (planes == 6 && camg.is_none() && palette.len() == 32);
    let mode = if form == "PBM " {
        t("Chunky (PBM), eight bits a pixel")
    } else if ham {
        format!("HAM{}", if planes >= 7 { 8 } else { 6 })
    } else if ehb {
        t("Extra Half-Brite (EHB): 32 colours and their half-bright copies")
    } else {
        t("Standard")
    };
    let colours: u64 = if ham { if planes >= 7 { 262_144 } else { 4096 } } else { 1u64 << planes.min(24) };
    let mut modes = section("Amiga display mode");
    row(&mut modes, "Mode", mode.clone());
    if let Some(v) = camg {
        row(&mut modes, "CAMG flags", format!("0x{v:08X}: {}", camg_flags(v).join(" | ")));
        if v >> 16 != 0 && v & 0x8000_0000 == 0 {
            row(&mut modes, "Monitor ID", format!("0x{:04X}", v >> 16));
        }
        row(&mut modes, "Resolution", t(if v & 0x20 != 0 { "Super-hires" } else if v & 0x8000 != 0 { "Hires" } else { "Lores" }) + t(if v & 4 != 0 { ", interlaced" } else { "" }).as_str());
    }
    let mut b = Basics { format: format!("IFF {}", if form == "PBM " { "PBM (chunky)" } else { "ILBM (planar)" }), width: w, height: h, ..Basics::default() };
    b.colour = t(if ham { "HAM (hold and modify)" } else { "Indexed (palette)" });
    b.bits_pixel = Some(planes + u32::from(masking == 1));
    b.planes = Some(if form == "PBM " { tf!("{} (chunky, not planar)", planes) } else { format!("{planes}{}", t(if masking == 1 { " + 1 mask plane" } else { "" })) });
    b.palette = Some(palette.len()).filter(|c| *c > 0);
    b.alpha = Some(t(match masking { 1 => "Yes, a mask plane", 2 => "Yes, one transparent colour", _ => "No" }));
    b.grey = Some(false);
    b.dpi = dpi;
    b.compression = t(if compression == 1 { "ByteRun1" } else { "None" });
    b.scan = mode;
    basics(out, b);
    out.summary.push((t("Colours possible"), colours.to_string()));
    if aspect.0 > 0 && aspect.1 > 0 {
        out.summary.push((t("Pixel aspect (x:y)"), format!("{}:{}", aspect.0, aspect.1)));
    }
    out.sections.push(hdr);
    out.sections.push(modes);
    if !palette.is_empty() {
        let mut s = section("CMAP: palette");
        let amiga = palette.iter().all(|c| c.iter().all(|v| v & 15 == 0));
        if amiga {
            row(&mut s, "Depth", t("Four bits a gun, as the Amiga's chips make colours (low bits are zero)"));
        }
        s.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(s);
    }
    if !cycles.rows.is_empty() {
        let mut s = section("Colour cycling");
        s.tables.push(cycles);
        out.sections.push(s);
    }
    for s in [text, extra] {
        if !s.rows.is_empty() {
            out.sections.push(s);
        }
    }
    let mut s = section("Chunks");
    row(&mut s, "FORM type", form);
    s.tables.push(chunks);
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- Other machines

/// The pictures of other machines, as `pictures` reads them: what it knows about the file.
pub fn other(name: &str, bytes: &[u8], out: &mut Out) {
    let Some(format) = crate::pictures::detect(name, bytes) else {
        out.summary.push((t("Format"), t("Not a picture format Limoniter reads")));
        out.summary.push((t("Size"), size_text(bytes.len())));
        return;
    };
    out.summary.push((t("Format"), t(format.name())));
    let mut s = section("As the machine's format is read");
    row(&mut s, "File size", size_text(bytes.len()));
    match crate::pictures::decode_named(format, name, bytes) {
        Ok(p) => {
            out.summary.push((t("Size"), tf!("{} \u{D7} {} pixels", p.width, p.height)));
            if (p.aspect - 1.0).abs() > 0.01 {
                out.summary.push((t("Pixel shape (width to height)"), num(f64::from(p.aspect))));
            }
            for (k, v) in &p.info {
                if k != "Size" {
                    out.summary.push((k.clone(), v.clone()));
                }
                s.rows.push((k.clone(), v.clone()));
            }
            if p.cycling.is_some() {
                row(&mut s, "Colour cycling", t("Yes (Cycle colours plays it)"));
            }
            // The colours it uses, up to 256, as swatches.
            let mut seen: Vec<[u8; 3]> = Vec::new();
            for px in p.rgba.as_chunks::<4>().0 {
                let c = [px[0], px[1], px[2]];
                if !seen.contains(&c) {
                    seen.push(c);
                    if seen.len() > 256 {
                        break;
                    }
                }
            }
            if seen.len() <= 256 {
                let mut pt = palette_table("Colours used", &seen, &[]);
                pt.rows.iter_mut().for_each(|r| r[1] = hex_colour(seen[r[0].parse::<usize>().unwrap_or(0)][0], seen[r[0].parse::<usize>().unwrap_or(0)][1], seen[r[0].parse::<usize>().unwrap_or(0)][2]));
                s.tables.push(pt);
            } else {
                row(&mut s, "Colours used", t("More than 256"));
            }
        }
        Err(e) => row(&mut s, "Couldn't be read", e),
    }
    out.sections.push(s);
}

#[cfg(test)]
mod tests {
    use crate::image_format::structure;

    fn chunk(id: &[u8], data: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(data.len() as u32).to_be_bytes());
        v.extend_from_slice(data);
        if data.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    fn ilbm(planes: u8, camg: Option<u32>) -> Vec<u8> {
        let mut body = b"ILBM".to_vec();
        let mut bmhd = vec![0, 4, 0, 2, 0, 0, 0, 0, planes, 0, 0, 0, 0, 0, 10, 11, 1, 64, 0, 200];
        bmhd[9] = 0;
        body.extend(chunk(b"BMHD", &bmhd));
        body.extend(chunk(b"CMAP", &[0, 0, 0, 0xF0, 0xF0, 0xF0]));
        if let Some(c) = camg {
            body.extend(chunk(b"CAMG", &c.to_be_bytes()));
        }
        body.extend(chunk(b"CRNG", &[0, 0, 0x20, 0, 0, 1, 0, 1]));
        body.extend(chunk(b"AUTH", b"Dpaint"));
        body.extend(chunk(b"BODY", &[0, 0]));
        let mut f = b"FORM".to_vec();
        f.extend_from_slice(&(body.len() as u32).to_be_bytes());
        f.extend(body);
        f
    }

    #[test]
    fn ilbm_ham_is_named_and_cycling_listed() {
        let (summary, sections, payloads, _) = structure("a.iff", &ilbm(6, Some(0x800)));
        let get = |k: &str| summary.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(get("Size"), "4 \u{D7} 2 pixels");
        assert_eq!(get("Scan"), "HAM6");
        assert_eq!(get("Colours possible"), "4096");
        assert!(get("Bit planes").starts_with('6'));
        assert_eq!(payloads.texts[0].2, "Dpaint");
        assert!(sections.iter().any(|s| s.title == "Colour cycling" && s.tables[0].rows.len() == 1));
        assert!(sections.iter().any(|s| s.title == "CMAP: palette"));
    }

    #[test]
    fn bmp_header_and_palette() {
        let mut f = b"BM".to_vec();
        f.extend_from_slice(&[0; 12]);
        f[10] = 62;
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&8u32.to_le_bytes());
        f.extend_from_slice(&(-8i32).to_le_bytes());
        f.extend_from_slice(&[1, 0, 1, 0]);
        f.extend_from_slice(&[0; 24]);
        f.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 0]);
        let (summary, sections, ..) = structure("a.bmp", &f);
        assert!(summary.iter().any(|(k, v)| k == "Palette" && v.starts_with('2')));
        assert!(summary.iter().any(|(k, v)| k == "Scan" && v == "Top-down"));
        assert!(sections.iter().any(|s| s.title == "Colour table"));
    }

    #[test]
    fn qoi_and_pnm() {
        let mut q = b"qoif".to_vec();
        q.extend_from_slice(&[0, 0, 0, 3, 0, 0, 0, 5, 4, 0]);
        let (summary, ..) = structure("a.qoi", &q);
        assert!(summary.iter().any(|(k, v)| k == "Size" && v.contains("3 \u{D7} 5")));
        let (summary, ..) = structure("a.ppm", b"P6\n# made here\n7 9\n255\n");
        assert!(summary.iter().any(|(k, v)| k == "Size" && v.contains("7 \u{D7} 9")));
    }
}
