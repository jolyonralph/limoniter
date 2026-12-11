//! `image_format`'s readers for WebP, TIFF, HEIF/AVIF, Photoshop PSD and Windows icons.

use crate::i18n::tf;
use crate::image_format::{at, basics, be16, be32, latin1, le16, le32, num, palette_table, row, section, size_text, t, table, utf8, Basics, Out};

// ---------------------------------------------------------------------------------------------------- WebP

pub fn webp(bytes: &[u8], out: &mut Out) {
    let mut chunks = table("Chunks", &["#", "Offset", "FourCC", "Size", "Holds"]);
    let mut hdr = section("WebP");
    let mut frames = table("Frames", &["#", "x", "y", "Width", "Height", "Duration (ms)", "Blend", "Dispose"]);
    let mut b = Basics { format: "WebP".into(), ..Basics::default() };
    let mut pos = 12;
    let mut n = 0;
    let mut flags = 0u32;
    let mut lossy = false;
    let mut lossless = false;
    let mut alpha_chunk = false;
    let mut alpha_used = false;
    let mut anim = None;
    let mut canvas = (0, 0);
    let mut kind = String::new();
    while pos + 8 <= bytes.len() {
        let cc = latin1(&bytes[pos..pos + 4]);
        let size = le32(bytes, pos + 4) as usize;
        let data = bytes.get(pos + 8..(pos + 8 + size).min(bytes.len())).unwrap_or(&[]);
        n += 1;
        let holds = match cc.as_str() {
            "VP8X" => {
                flags = at(data, 0);
                canvas = (1 + le16(data, 4) + (at(data, 6) << 16), 1 + le16(data, 7) + (at(data, 9) << 16));
                row(&mut hdr, "Canvas", format!("{} \u{D7} {}", canvas.0, canvas.1));
                let names = [(0x20, "ICC profile"), (0x10, "Alpha"), (0x08, "EXIF"), (0x04, "XMP"), (0x02, "Animation")];
                row(&mut hdr, "Flags (VP8X)", names.iter().filter(|(bit, _)| flags & bit != 0).map(|(_, n)| t(n)).collect::<Vec<_>>().join(", "));
                alpha_used = flags & 0x10 != 0;
                "Extended header".to_string()
            }
            "VP8 " => {
                lossy = true;
                kind = "VP8 (lossy)".into();
                if data.get(3..6) == Some(&[0x9D, 0x01, 0x2A]) {
                    b.width = le16(data, 6) & 0x3FFF;
                    b.height = le16(data, 8) & 0x3FFF;
                    row(&mut hdr, "VP8 frame", format!("{} \u{D7} {}, version {}, {}", b.width, b.height, (at(data, 0) >> 1) & 7, t(if at(data, 0) & 1 == 0 { "key frame" } else { "inter frame" })));
                }
                "Lossy picture (VP8)".into()
            }
            "VP8L" => {
                lossless = true;
                kind = "VP8L (lossless)".into();
                if at(data, 0) == 0x2F {
                    let v = le32(data, 1);
                    b.width = (v & 0x3FFF) + 1;
                    b.height = ((v >> 14) & 0x3FFF) + 1;
                    alpha_used |= (v >> 28) & 1 == 1;
                    row(&mut hdr, "VP8L frame", format!("{} \u{D7} {}, alpha hint {}, version {}", b.width, b.height, (v >> 28) & 1, v >> 29));
                }
                "Lossless picture (VP8L)".into()
            }
            "ALPH" => {
                alpha_chunk = true;
                let h = at(data, 0);
                row(&mut hdr, "Alpha (ALPH)", format!("{}, filter {}, pre-processing {}", t(if h & 3 == 0 { "uncompressed" } else { "lossless compressed" }), t(["none", "horizontal", "vertical", "gradient"][((h >> 2) & 3) as usize]), (h >> 4) & 3));
                "Alpha plane".into()
            }
            "ANIM" => {
                anim = Some((le32(data, 0), le16(data, 4)));
                row(&mut hdr, "Background colour (BGRA)", format!("{:08X}", le32(data, 0)));
                row(&mut hdr, "Loops", if le16(data, 4) == 0 { t("Forever") } else { le16(data, 4).to_string() });
                "Animation parameters".into()
            }
            "ANMF" => {
                let (x, y) = (2 * (le16(data, 0) + (at(data, 2) << 16)), 2 * (le16(data, 3) + (at(data, 5) << 16)));
                let (w, h) = (1 + le16(data, 6) + (at(data, 8) << 16), 1 + le16(data, 9) + (at(data, 11) << 16));
                let dur = le16(data, 12) + (at(data, 14) << 16);
                let f = at(data, 15);
                if frames.rows.len() < 3000 {
                    frames.rows.push(vec![(frames.rows.len() + 1).to_string(), x.to_string(), y.to_string(), w.to_string(), h.to_string(), dur.to_string(), t(if f & 2 != 0 { "No blending" } else { "Alpha blend" }), t(if f & 1 != 0 { "To background" } else { "None" })]);
                }
                // The frame's own picture chunk follows its header.
                if let Some(inner) = data.get(16..) {
                    lossless |= inner.starts_with(b"VP8L");
                    lossy |= inner.starts_with(b"VP8 ");
                }
                "Animation frame".into()
            }
            "ICCP" => {
                out.payloads.icc = Some(data.to_vec());
                "ICC profile".into()
            }
            "EXIF" => {
                out.payloads.exif.push(data.strip_prefix(b"Exif\0\0").unwrap_or(data).to_vec());
                "Exif".into()
            }
            "XMP " => {
                out.payloads.xmp.push(utf8(data).trim_end_matches('\0').to_string());
                "XMP".into()
            }
            "C2PA" => {
                out.payloads.jumbf.push(data.to_vec());
                "Content credentials (JUMBF)".into()
            }
            _ => String::new(),
        };
        if chunks.rows.len() < 5000 {
            chunks.rows.push(vec![n.to_string(), pos.to_string(), cc, size.to_string(), t(&holds)]);
        }
        pos += 8 + size + (size & 1);
    }
    if canvas != (0, 0) {
        b.width = canvas.0;
        b.height = canvas.1;
    }
    let animated = flags & 2 != 0;
    row(&mut hdr, "Encoding", if kind.is_empty() { if animated { t("Animation: frames inside") } else { t("Unknown") } } else { kind });
    b.colour = t(if flags & 0x10 != 0 || alpha_chunk || alpha_used { "RGBA" } else { "RGB" });
    b.channels = Some(if alpha_chunk || alpha_used { 4 } else { 3 });
    b.bits_channel = Some("8".into());
    b.bits_pixel = Some(if alpha_chunk || alpha_used { 32 } else { 24 });
    b.alpha = Some(t(if alpha_chunk || alpha_used { "Yes" } else { "No" }));
    b.grey = Some(false);
    b.compression = if lossy && lossless { t("Lossy and lossless") } else if lossless { t("Lossless (VP8L)") } else { t("Lossy (VP8)") };
    b.frames = Some(frames.rows.len());
    b.space = if out.payloads.icc.is_some() { t("ICC profile") } else { "sRGB".into() };
    basics(out, b);
    if let Some((_, loops)) = anim {
        out.summary.push((t("Animation"), if loops == 0 { t("Loops forever") } else { tf!("Loops {} times", loops) }));
    }
    out.sections.push(hdr);
    if !frames.rows.is_empty() {
        let mut s = section("Animation frames");
        s.tables.push(frames);
        out.sections.push(s);
    }
    let mut s = section("RIFF chunks");
    row(&mut s, "File size in RIFF header", size_text(le32(bytes, 4) as usize + 8));
    s.tables.push(chunks);
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- TIFF

fn tiff_tag_name(tag: u32) -> &'static str {
    match tag {
        254 => "NewSubfileType",
        256 => "ImageWidth",
        257 => "ImageLength",
        258 => "BitsPerSample",
        259 => "Compression",
        262 => "PhotometricInterpretation",
        266 => "FillOrder",
        270 => "ImageDescription",
        271 => "Make",
        272 => "Model",
        273 => "StripOffsets",
        274 => "Orientation",
        277 => "SamplesPerPixel",
        278 => "RowsPerStrip",
        279 => "StripByteCounts",
        282 => "XResolution",
        283 => "YResolution",
        284 => "PlanarConfiguration",
        296 => "ResolutionUnit",
        305 => "Software",
        306 => "DateTime",
        315 => "Artist",
        317 => "Predictor",
        320 => "ColorMap",
        322 => "TileWidth",
        323 => "TileLength",
        324 => "TileOffsets",
        325 => "TileByteCounts",
        330 => "SubIFDs",
        338 => "ExtraSamples",
        339 => "SampleFormat",
        347 => "JPEGTables",
        700 => "XMP",
        33432 => "Copyright",
        33723 => "IPTC-NAA",
        34377 => "Photoshop",
        34665 => "ExifIFD",
        34675 => "ICCProfile",
        34853 => "GPSInfo",
        _ => "",
    }
}

fn tiff_compression(v: u32) -> &'static str {
    match v {
        1 => "None",
        2 => "CCITT modified Huffman RLE",
        3 => "CCITT Group 3 fax",
        4 => "CCITT Group 4 fax",
        5 => "LZW",
        6 => "JPEG (old)",
        7 => "JPEG",
        8 => "Deflate (Adobe)",
        32773 => "PackBits",
        32946 => "Deflate",
        34712 => "JPEG 2000",
        50000 => "Zstandard",
        50001 => "WebP",
        _ => "Other",
    }
}

fn tiff_photometric(v: u32) -> &'static str {
    match v {
        0 => "WhiteIsZero (greyscale)",
        1 => "BlackIsZero (greyscale)",
        2 => "RGB",
        3 => "Palette",
        4 => "Transparency mask",
        5 => "CMYK",
        6 => "YCbCr",
        8 => "CIE L*a*b*",
        _ => "Other",
    }
}

struct Entry {
    tag: u32,
    kind: u32,
    count: u32,
    /// Where its value is in the file.
    at: usize,
}

/// A TIFF's way of writing its numbers: byte order, and whether it is a BigTIFF (counts and offsets of 8 bytes, entries of 20).
#[derive(Clone, Copy)]
struct Form {
    le: bool,
    big: bool,
}

impl Form {
    fn r16(self, b: &[u8], i: usize) -> u32 {
        if self.le { le16(b, i) } else { be16(b, i) }
    }
    fn r32(self, b: &[u8], i: usize) -> u32 {
        if self.le { le32(b, i) } else { be32(b, i) }
    }
    fn r64(self, b: &[u8], i: usize) -> u64 {
        if b.len() < i + 8 {
            return 0;
        }
        let (low, high) = if self.le { (le32(b, i), le32(b, i + 4)) } else { (be32(b, i + 4), be32(b, i)) };
        u64::from(low) | (u64::from(high) << 32)
    }
    /// A count or an offset: 4 bytes, or 8 in a BigTIFF (kept as far as a `usize` goes).
    fn word(self, b: &[u8], i: usize) -> usize {
        if self.big { usize::try_from(self.r64(b, i)).unwrap_or(usize::MAX) } else { self.r32(b, i) as usize }
    }
    fn sizes(self) -> (usize, usize, usize) {
        if self.big { (8, 20, 8) } else { (2, 12, 4) }
    }
}

fn tiff_entries(b: &[u8], form: Form, ifd: usize) -> (Vec<Entry>, usize) {
    let (count_size, entry_size, word) = form.sizes();
    let n = if form.big { form.word(b, ifd) } else { form.r16(b, ifd) as usize };
    let mut v = Vec::new();
    for i in 0..n.min(512) {
        let e = ifd + count_size + i * entry_size;
        if e + entry_size > b.len() {
            break;
        }
        let kind = form.r16(b, e + 2);
        let count = form.word(b, e + 4);
        let unit: usize = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 | 16 | 17 | 18 => 8,
            _ => 1,
        };
        let size = unit.saturating_mul(count);
        v.push(Entry { tag: form.r16(b, e), kind, count: u32::try_from(count).unwrap_or(u32::MAX), at: if size <= word { e + 4 + word } else { form.word(b, e + 4 + word) } });
    }
    let after = ifd.saturating_add(count_size).saturating_add(n.saturating_mul(entry_size));
    (v, form.word(b, after))
}

fn tiff_values(b: &[u8], form: Form, e: &Entry) -> Vec<f64> {
    let (r16, r32) = (|i: usize| form.r16(b, i), |i: usize| form.r32(b, i));
    (0..e.count.min(16) as usize)
        .filter_map(|i| match e.kind {
            1 | 7 => b.get(e.at + i).map(|&v| f64::from(v)),
            3 => (e.at + i * 2 + 2 <= b.len()).then(|| f64::from(r16(e.at + i * 2))),
            4 => (e.at + i * 4 + 4 <= b.len()).then(|| f64::from(r32(e.at + i * 4))),
            // The long forms BigTIFF adds (and some classic files use for their offsets).
            16 | 18 => (e.at + i * 8 + 8 <= b.len()).then(|| form.r64(b, e.at + i * 8) as f64),
            5 => (e.at + i * 8 + 8 <= b.len()).then(|| {
                let d = f64::from(r32(e.at + i * 8 + 4));
                if d == 0.0 { 0.0 } else { f64::from(r32(e.at + i * 8)) / d }
            }),
            _ => None,
        })
        .collect()
}

pub fn tiff(bytes: &[u8], out: &mut Out) {
    let form = Form { le: bytes.starts_with(b"II"), big: bytes.get(2) == Some(&43) || bytes.get(3) == Some(&43) };
    out.payloads.tiff_file = true;
    out.payloads.exif.push(bytes.to_vec());
    // A BigTIFF's first IFD is an 8-byte offset after the header's 8 bytes.
    let mut ifd = if form.big { form.word(bytes, 8) } else { form.word(bytes, 4) };
    let mut b = Basics { format: if form.big { "BigTIFF".into() } else { "TIFF".into() }, ..Basics::default() };
    let mut pages = 0;
    let mut s = section("TIFF structure");
    let mut seen = Vec::new();
    let mut unit = 2;
    let (mut xr, mut yr) = (0.0, 0.0);
    let mut spp = 1;
    let mut photometric = 1;
    let mut bits = Vec::new();
    let mut extra = Vec::new();
    while ifd != 0 && ifd.saturating_add(2) <= bytes.len() && pages < 64 && !seen.contains(&ifd) {
        seen.push(ifd);
        let (entries, next) = tiff_entries(bytes, form, ifd);
        pages += 1;
        let mut tb = table(&format!("Picture {pages}: fields (IFD at {ifd})"), &["Tag", "Name", "Type", "Count", "Value"]);
        for e in &entries {
            let vals = tiff_values(bytes, form, e);
            let first = vals.first().copied().unwrap_or(0.0) as u32;
            let name = tiff_tag_name(e.tag);
            let shown = match e.tag {
                259 => format!("{first}: {}", t(tiff_compression(first))),
                262 => format!("{first}: {}", t(tiff_photometric(first))),
                296 => format!("{first}: {}", t(match first { 1 => "none", 2 => "inch", 3 => "centimetre", _ => "?" })),
                284 => format!("{first}: {}", t(if first == 1 { "chunky" } else { "planar" })),
                320 => tf!("{} colour map values", e.count),
                700 | 33723 | 34377 | 34675 | 273 | 279 | 324 | 325 => tf!("{} values/bytes", e.count),
                270 | 271 | 272 | 305 | 306 | 315 | 33432 => latin1(bytes.get(e.at..e.at + (e.count as usize).min(200)).unwrap_or(&[])).trim_end_matches('\0').to_string(),
                _ => vals.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", "),
            };
            tb.rows.push(vec![format!("0x{:04X} ({})", e.tag, e.tag), name.to_string(), e.kind.to_string(), e.count.to_string(), shown]);
            if pages == 1 {
                match e.tag {
                    256 => b.width = first,
                    257 => b.height = first,
                    258 => bits = vals.iter().map(|v| *v as u32).collect(),
                    259 => b.compression = t(tiff_compression(first)),
                    262 => photometric = first,
                    277 => spp = first,
                    282 => xr = vals.first().copied().unwrap_or(0.0),
                    283 => yr = vals.first().copied().unwrap_or(0.0),
                    296 => unit = first,
                    338 => extra = vals.iter().map(|v| *v as u32).collect(),
                    322 => b.scan = t("Tiled"),
                    320 => b.palette = Some(e.count as usize / 3),
                    700 => out.payloads.xmp.push(utf8(bytes.get(e.at..e.at + e.count as usize).unwrap_or(&[])).trim_end_matches('\0').to_string()),
                    33723 => out.payloads.iptc.push(bytes.get(e.at..e.at + e.count as usize).unwrap_or(&[]).to_vec()),
                    34377 => out.payloads.photoshop.push(bytes.get(e.at..e.at + e.count as usize).unwrap_or(&[]).to_vec()),
                    34675 => out.payloads.icc = bytes.get(e.at..e.at + e.count as usize).map(<[u8]>::to_vec),
                    _ => {}
                }
            }
        }
        s.tables.push(tb);
        ifd = next;
    }
    if b.scan.is_empty() {
        b.scan = t("Strips");
    }
    b.colour = t(tiff_photometric(photometric));
    b.channels = Some(spp);
    let depth = bits.first().copied().unwrap_or(1);
    b.bits_channel = Some(if bits.windows(2).all(|w| w[0] == w[1]) { depth.to_string() } else { bits.iter().map(u32::to_string).collect::<Vec<_>>().join(", ") });
    b.bits_pixel = Some(bits.iter().sum::<u32>().max(depth));
    if matches!(photometric, 0 | 1 | 3) {
        b.planes = Some(depth.to_string());
    }
    b.alpha = Some(t(if extra.iter().any(|e| matches!(e, 1 | 2)) { "Yes" } else { "No" }));
    b.grey = Some(matches!(photometric, 0 | 1));
    if xr > 0.0 && unit != 1 {
        let k = if unit == 3 { 2.54 } else { 1.0 };
        b.dpi = Some((xr * k, yr.max(0.0) * k));
    }
    b.frames = Some(pages);
    basics(out, b);
    if pages > 1 {
        row(&mut s, "Pages (IFDs in the chain)", pages.to_string());
    }
    row(&mut s, "Byte order", t(if form.le { "Little-endian (II)" } else { "Big-endian (MM)" }));
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- HEIF / AVIF

#[derive(Default)]
struct Heif {
    tree: Vec<Vec<String>>,
    items: Vec<(u32, String, String, String)>,
    locs: Vec<(u32, usize, usize)>,
    ispe: Vec<(u32, u32)>,
    pixi: Vec<u32>,
    props: Vec<(String, String)>,
    primary: u32,
    codec: String,
    nclx: Option<String>,
    icc: Option<Vec<u8>>,
}

fn cstr(b: &[u8], i: usize) -> (String, usize) {
    let end = b.get(i..).and_then(|s| s.iter().position(|&c| c == 0)).map_or(b.len(), |p| i + p);
    (utf8(b.get(i..end).unwrap_or(&[])), end + 1)
}

fn be_n(b: &[u8], i: usize, n: usize) -> usize {
    (0..n).fold(0usize, |a, k| (a << 8) | at(b, i + k) as usize)
}

fn heif_boxes(b: &[u8], start: usize, end: usize, depth: usize, h: &mut Heif) {
    let mut pos = start;
    while pos + 8 <= end.min(b.len()) && h.tree.len() < 600 {
        let mut size = be32(b, pos) as usize;
        let kind = latin1(&b[pos + 4..pos + 8]);
        let mut head = 8;
        if size == 1 {
            size = be_n(b, pos + 8, 8);
            head = 16;
        } else if size == 0 {
            size = end - pos;
        }
        if size < head || pos + size > end.min(b.len()) {
            h.tree.push(vec![format!("{}{kind}", "  ".repeat(depth)), pos.to_string(), size.to_string(), t("Cut short or damaged")]);
            break;
        }
        let body = pos + head;
        let data = &b[body..pos + size];
        let mut note = String::new();
        match kind.as_str() {
            "ftyp" => {
                note = format!("{} v{}, {}", latin1(&data[..4.min(data.len())]), be32(data, 4), data.get(8..).unwrap_or(&[]).as_chunks::<4>().0.iter().map(|c| latin1(c)).collect::<Vec<_>>().join(" "));
            }
            "meta" => {
                h.tree.push(vec![format!("{}{kind}", "  ".repeat(depth)), pos.to_string(), size.to_string(), String::new()]);
                heif_boxes(b, body + 4, pos + size, depth + 1, h);
                pos += size;
                continue;
            }
            "iprp" | "ipco" | "dinf" | "grpl" | "moov" | "trak" | "mdia" | "minf" | "stbl" => {
                h.tree.push(vec![format!("{}{kind}", "  ".repeat(depth)), pos.to_string(), size.to_string(), String::new()]);
                heif_boxes(b, body, pos + size, depth + 1, h);
                pos += size;
                continue;
            }
            "iinf" => {
                h.tree.push(vec![format!("{}{kind}", "  ".repeat(depth)), pos.to_string(), size.to_string(), String::new()]);
                let skip = if at(data, 0) == 0 { 6 } else { 8 };
                heif_boxes(b, body + skip, pos + size, depth + 1, h);
                pos += size;
                continue;
            }
            "infe" => {
                let v = at(data, 0);
                if v >= 2 {
                    let (id, o) = if v == 2 { (be16(data, 4), 6) } else { (be32(data, 4), 8) };
                    let ty = latin1(data.get(o + 2..o + 6).unwrap_or(&[]));
                    let (name, next) = cstr(data, o + 6);
                    let ct = if ty == "mime" { cstr(data, next).0 } else { String::new() };
                    note = format!("item {id}: {ty}");
                    h.items.push((id, ty, name, ct));
                }
            }
            "pitm" => {
                h.primary = if at(data, 0) == 0 { be16(data, 4) } else { be32(data, 4) };
                note = format!("primary item {}", h.primary);
            }
            "iloc" => {
                let v = at(data, 0);
                let (osz, lsz) = ((at(data, 4) >> 4) as usize, (at(data, 4) & 15) as usize);
                let (bsz, isz) = ((at(data, 5) >> 4) as usize, if v > 0 { (at(data, 5) & 15) as usize } else { 0 });
                let (count, mut o) = if v < 2 { (be16(data, 6), 8) } else { (be32(data, 6), 10) };
                for _ in 0..count.min(500) {
                    let id = if v < 2 {
                        o += 2;
                        be16(data, o - 2)
                    } else {
                        o += 4;
                        be32(data, o - 4)
                    };
                    let method = if v > 0 {
                        o += 2;
                        be16(data, o - 2) & 15
                    } else {
                        0
                    };
                    o += 2 + bsz;
                    let base = be_n(data, o - bsz, bsz);
                    let ext = be16(data, o);
                    o += 2;
                    for e in 0..ext {
                        o += isz;
                        let off = be_n(data, o, osz);
                        o += osz;
                        let len = be_n(data, o, lsz);
                        o += lsz;
                        if e == 0 && method == 0 {
                            h.locs.push((id, base + off, len));
                        }
                    }
                }
                note = format!("{} items located", h.locs.len());
            }
            "ispe" => {
                h.ispe.push((be32(data, 4), be32(data, 8)));
                note = format!("{} \u{D7} {}", be32(data, 4), be32(data, 8));
            }
            "pixi" => {
                let n = at(data, 4) as usize;
                h.pixi = (0..n).map(|i| at(data, 5 + i)).collect();
                note = format!("bits {}", h.pixi.iter().map(u32::to_string).collect::<Vec<_>>().join(", "));
            }
            "colr" => {
                let ty = latin1(data.get(..4).unwrap_or(&[]));
                if ty == "nclx" {
                    let desc = format!("primaries {}, transfer {}, matrix {}, {} range", be16(data, 4), be16(data, 6), be16(data, 8), if at(data, 10) & 0x80 != 0 { "full" } else { "limited" });
                    note = format!("nclx: {desc}");
                    h.nclx.get_or_insert(desc);
                } else {
                    note = format!("{ty}: ICC profile, {} bytes", data.len().saturating_sub(4));
                    h.icc.get_or_insert_with(|| data[4..].to_vec());
                }
            }
            "av1C" => {
                h.codec = "AV1".into();
                let (b1, b2) = (at(data, 1), at(data, 2));
                note = format!("AV1: profile {}, level {}, {} bit, {}", b1 >> 5, b1 & 31, if b2 & 0x40 != 0 { if b2 & 0x20 != 0 { 12 } else { 10 } } else { 8 }, if b2 & 0x10 != 0 { "monochrome".to_string() } else { format!("subsampling {}{}", (b2 >> 3) & 1, (b2 >> 2) & 1) });
            }
            "hvcC" => {
                h.codec = "HEVC".into();
                note = format!("HEVC: profile {}, level {}, chroma {}, luma {} bit", at(data, 1) & 31, at(data, 12), at(data, 16) & 3, (at(data, 17) & 7) + 8);
            }
            "irot" => note = format!("rotated {}\u{B0} anticlockwise", (at(data, 0) & 3) * 90),
            "imir" => note = t(if at(data, 0) & 1 == 0 { "mirrored top to bottom" } else { "mirrored left to right" }),
            "pasp" => note = format!("pixel aspect {}:{}", be32(data, 0), be32(data, 4)),
            "clli" => note = format!("max content light {} cd/m\u{B2}, max frame average {}", be16(data, 0), be16(data, 2)),
            "auxC" => note = cstr(data, 4).0,
            "mdat" => note = t("Media data"),
            _ => {}
        }
        if !note.is_empty() && !matches!(kind.as_str(), "ftyp" | "pitm" | "iloc" | "infe") {
            h.props.push((kind.clone(), note.clone()));
        }
        h.tree.push(vec![format!("{}{kind}", "  ".repeat(depth)), pos.to_string(), size.to_string(), note]);
        pos += size;
    }
}

pub fn heif(bytes: &[u8], out: &mut Out) {
    let mut h = Heif::default();
    heif_boxes(bytes, 0, bytes.len(), 0, &mut h);
    let major = latin1(bytes.get(8..12).unwrap_or(&[]));
    let compat = bytes.get(16..(be32(bytes, 0) as usize).min(bytes.len())).unwrap_or(&[]).as_chunks::<4>().0.iter().map(|c| latin1(c)).collect::<Vec<_>>();
    let is_avif = major.starts_with("avi") || compat.iter().any(|c| c == "avif" || c == "avis");
    let sequence = major == "avis" || major == "msf1" || major == "hevc";
    let format = if is_avif {
        "AVIF"
    } else if h.codec == "HEVC" || matches!(major.as_str(), "heic" | "heix" | "heim" | "heis") {
        "HEIC"
    } else {
        "HEIF"
    };
    let (w, ht) = h.ispe.iter().copied().max_by_key(|(w, h)| u64::from(*w) * u64::from(*h)).unwrap_or((0, 0));
    let bits = h.pixi.first().copied().unwrap_or(8);
    let mut b = Basics { format: format!("{format} ({major})"), width: w, height: ht, ..Basics::default() };
    b.channels = Some(h.pixi.len() as u32).filter(|c| *c > 0);
    b.bits_channel = Some(bits.to_string());
    b.bits_pixel = Some(bits * h.pixi.len() as u32).filter(|c| *c > 0);
    b.alpha = Some(t(if h.props.iter().any(|(k, v)| k == "auxC" && v.contains("alpha")) { "Yes, an alpha plane" } else { "No separate alpha plane" }));
    b.compression = if h.codec.is_empty() { String::new() } else { h.codec.clone() };
    b.space = h.nclx.clone().or_else(|| h.icc.as_ref().map(|_| t("ICC profile"))).unwrap_or_default();
    if sequence {
        b.scan = t("Image sequence (animation)");
    }
    basics(out, b);
    // The items, and the metadata they hold.
    let mut items = table("Items", &["ID", "Type", "Name", "Content type", "Offset", "Size", "Primary"]);
    for (id, ty, name, ct) in &h.items {
        let loc = h.locs.iter().find(|l| l.0 == *id);
        items.rows.push(vec![id.to_string(), ty.clone(), name.clone(), ct.clone(), loc.map_or(String::new(), |l| l.1.to_string()), loc.map_or(String::new(), |l| l.2.to_string()), t(if *id == h.primary { "Yes" } else { "" })]);
        let Some(&(_, off, len)) = loc else { continue };
        let Some(data) = bytes.get(off..off + len) else { continue };
        match (ty.as_str(), ct.as_str()) {
            ("Exif", _) => {
                let skip = 4 + be32(data, 0) as usize;
                if let Some(tiff) = data.get(skip..) {
                    out.payloads.exif.push(tiff.to_vec());
                }
            }
            ("mime", "application/rdf+xml") => out.payloads.xmp.push(utf8(data).trim_end_matches('\0').to_string()),
            ("jumb" | "c2pa", _) => out.payloads.jumbf.push(data.to_vec()),
            _ => {}
        }
    }
    if out.payloads.icc.is_none() {
        out.payloads.icc = h.icc.clone();
    }
    let mut s = section("HEIF file");
    row(&mut s, "Major brand", major);
    row(&mut s, "Compatible brands", compat.join(", "));
    if !h.codec.is_empty() {
        row(&mut s, "Codec", h.codec.clone());
    }
    if let Some(n) = &h.nclx {
        row(&mut s, "Colour (nclx)", n.clone());
    }
    row(&mut s, "Items", h.items.len().to_string());
    s.tables.push(items);
    out.sections.push(s);
    let mut p = section("Properties");
    let mut pt = table("Properties", &["Box", "Value"]);
    pt.rows = h.props.iter().map(|(k, v)| vec![k.clone(), v.clone()]).collect();
    p.tables.push(pt);
    out.sections.push(p);
    let mut s = section("Box tree");
    let mut tb = table("Boxes", &["Box", "Offset", "Size", "Notes"]);
    tb.rows = h.tree;
    s.tables.push(tb);
    out.sections.push(s);
}

// ---------------------------------------------------------------------------------------------------- PSD

pub fn psd(bytes: &[u8], out: &mut Out) {
    let version = be16(bytes, 4);
    let (channels, height, width, depth, mode) = (be16(bytes, 12), be32(bytes, 14), be32(bytes, 18), be16(bytes, 22), be16(bytes, 24));
    let mode_name = match mode {
        0 => "Bitmap",
        1 => "Greyscale",
        2 => "Indexed",
        3 => "RGB",
        4 => "CMYK",
        7 => "Multichannel",
        8 => "Duotone",
        9 => "Lab",
        _ => "Unknown",
    };
    let mut hdr = section("PSD header");
    row(&mut hdr, "Version", t(if version == 2 { "2 (large document, PSB)" } else { "1 (PSD)" }));
    row(&mut hdr, "Channels", channels.to_string());
    row(&mut hdr, "Colour mode", format!("{mode}: {}", t(mode_name)));
    row(&mut hdr, "Depth", tf!("{} bits per channel", depth));
    let mut pos = 26;
    let cm_len = be32(bytes, pos) as usize;
    let mut palette = Vec::new();
    if mode == 2 && cm_len == 768 {
        let d = bytes.get(pos + 4..pos + 4 + 768).unwrap_or(&[]);
        if d.len() == 768 {
            palette = (0..256).map(|i| [d[i], d[256 + i], d[512 + i]]).collect::<Vec<_>>();
        }
    }
    pos += 4 + cm_len;
    let res_len = be32(bytes, pos) as usize;
    let res = bytes.get(pos + 4..pos + 4 + res_len).unwrap_or(&[]);
    if !res.is_empty() {
        out.payloads.photoshop.push(res.to_vec());
    }
    // Resolution (resource 0x03ED), found among the resource blocks.
    let mut dpi = None;
    let mut r = 0;
    while r + 12 <= res.len() && &res[r..r + 4] == b"8BIM" {
        let id = be16(res, r + 4);
        let name_len = at(res, r + 6) as usize;
        let mut o = r + 7 + name_len;
        if (name_len + 1) % 2 == 1 {
            o += 1;
        }
        let len = be32(res, o) as usize;
        if id == 0x03ED && len >= 16 {
            let fixed = |i: usize| f64::from(be32(res, i)) / 65536.0;
            let (hx, vy) = (fixed(o + 4), fixed(o + 12));
            let cm = be16(res, o + 8) == 2;
            dpi = Some(if cm { (hx * 2.54, vy * 2.54) } else { (hx, vy) });
        }
        r = o + 4 + len + (len & 1);
    }
    pos += 4 + res_len;
    let wide = if version == 2 { 8 } else { 4 };
    let lm_len = if version == 2 { (be32(bytes, pos) as usize) << 32 | be32(bytes, pos + 4) as usize } else { be32(bytes, pos) as usize };
    let li = pos + wide;
    let li_len = if version == 2 { be32(bytes, li + 4) as usize } else { be32(bytes, li) as usize };
    let layers = if li_len > 0 { be16(bytes, li + wide) as i16 } else { 0 };
    row(&mut hdr, "Layers", if layers == 0 { t("None (a flat picture)") } else { layers.unsigned_abs().to_string() });
    row(&mut hdr, "Image resources", size_text(res_len));
    row(&mut hdr, "Layer and mask information", size_text(lm_len));
    let comp = be16(bytes, pos + wide + lm_len);
    let comp_name = t(match comp { 0 => "Raw", 1 => "RLE (PackBits)", 2 => "ZIP", 3 => "ZIP with prediction", _ => "Unknown" });
    row(&mut hdr, "Merged image compression", comp_name.clone());
    let mut b = Basics { format: if version == 2 { "PSB (Photoshop large document)".into() } else { "PSD (Photoshop)".into() }, width, height, ..Basics::default() };
    b.colour = t(mode_name);
    b.channels = Some(channels);
    b.bits_channel = Some(depth.to_string());
    b.bits_pixel = Some(depth * channels);
    if matches!(mode, 0..=2) {
        b.planes = Some(depth.to_string());
    }
    b.palette = (!palette.is_empty()).then_some(palette.len());
    b.alpha = Some(t(if (mode == 3 && channels > 3) || (mode == 1 && channels > 1) || (mode == 4 && channels > 4) { "Yes, an extra channel" } else { "No" }));
    b.grey = Some(mode == 1);
    b.dpi = dpi;
    b.compression = comp_name;
    b.frames = Some(layers.unsigned_abs() as usize);
    basics(out, b);
    if layers != 0 {
        out.summary.push((t("Layers"), layers.unsigned_abs().to_string()));
    }
    out.sections.push(hdr);
    if !palette.is_empty() {
        let mut s = section("Palette");
        s.tables.push(palette_table("Palette", &palette, &[]));
        out.sections.push(s);
    }
}

// ---------------------------------------------------------------------------------------------------- ICO / CUR

pub fn ico(bytes: &[u8], out: &mut Out) {
    let cursor = le16(bytes, 2) == 2;
    let n = le16(bytes, 4) as usize;
    let mut tb = table("Entries", &["#", "Width", "Height", "Colours", "Planes / hotspot x", "Bits / hotspot y", "Size", "Offset", "Holds"]);
    let (mut bw, mut bh, mut bbits) = (0, 0, 0);
    for i in 0..n.min(256) {
        let e = 6 + i * 16;
        if e + 16 > bytes.len() {
            break;
        }
        let w = if at(bytes, e) == 0 { 256 } else { at(bytes, e) };
        let h = if at(bytes, e + 1) == 0 { 256 } else { at(bytes, e + 1) };
        let (size, off) = (le32(bytes, e + 8) as usize, le32(bytes, e + 12) as usize);
        let data = bytes.get(off..off + size).unwrap_or(&[]);
        let is_png = data.starts_with(b"\x89PNG");
        let (holds, bits) = if is_png {
            out.embedded.push((format!("{} {} ({w} \u{D7} {h})", t(if cursor { "Cursor" } else { "Icon" }), i + 1), data.to_vec()));
            (t("PNG"), at(data, 24) * 4)
        } else {
            (t("BMP (without file header)"), le16(bytes, e + 6))
        };
        let (a, b2) = (le16(bytes, e + 4), le16(bytes, e + 6));
        tb.rows.push(vec![(i + 1).to_string(), w.to_string(), h.to_string(), if at(bytes, e + 2) == 0 { "-".into() } else { at(bytes, e + 2).to_string() }, a.to_string(), b2.to_string(), size.to_string(), off.to_string(), holds]);
        if w * h >= bw * bh {
            (bw, bh, bbits) = (w, h, bits);
        }
    }
    let mut b = Basics { format: t(if cursor { "Windows cursor (CUR)" } else { "Windows icon (ICO)" }), width: bw, height: bh, ..Basics::default() };
    b.frames = Some(n);
    b.bits_pixel = Some(bbits).filter(|v| *v > 0 && *v <= 32);
    b.alpha = Some(t("Per entry: 32-bit entries have an alpha channel"));
    basics(out, b);
    out.summary.push((t("Entries"), format!("{n} ({})", tf!("largest {} \u{D7} {}", bw, bh))));
    let mut s = section("Entries");
    s.tables.push(tb);
    out.sections.push(s);
}
