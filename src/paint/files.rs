//! Paint's own files: OpenRaster (`.ora`), which keeps the layers, and the flat ones: IFF ILBM (through `ilbm`, which
//! keeps indexes, ranges and unknown chunks), PNG (indexed where the palette allows), BMP (1, 4 and 8 bits with the
//! palette, else 24 or 32), JPEG (flattened, no transparency) and lossless WebP. An OpenRaster file is a ZIP of one PNG per layer and a `stack.xml`, which GIMP and Krita also read and
//! write; Paint adds `limoniter/paint.json` (the machine's format, the palette and its ranges) and the exact palette
//! indexes of each layer, which other programs ignore. A file from another program loads from its stack alone.

use super::flatten;
use super::format::{self, Format, Kind};
use super::ilbm;
use super::page::{Blend, Layer, Page, Surface};
use super::palette::{Palette, Range, Rgb};
use crate::i18n::{tf, tr};
use std::collections::HashMap;

// ---------- PNG ----------

pub(super) fn encode(width: usize, height: usize, color: png::ColorType, depth: png::BitDepth, data: &[u8], palette: Option<Vec<u8>>, trns: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some(p) = palette {
            encoder.set_palette(p);
        }
        if let Some(t) = trns {
            encoder.set_trns(t);
        }
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(data).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// A one-bit greyscale PNG (the rows already packed, a byte at least to each).
pub(super) fn encode_grey_bit(width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>, String> {
    encode(width, height, png::ColorType::Grayscale, png::BitDepth::One, data, None, None)
}

/// A paletted PNG with a tRNS chunk saying which palette entries are clear.
pub(super) fn encode_indexed(width: usize, height: usize, depth: png::BitDepth, data: &[u8], palette: Vec<u8>, trns: Vec<u8>) -> Result<Vec<u8>, String> {
    encode(width, height, png::ColorType::Indexed, depth, data, Some(palette), Some(trns))
}

pub fn rgba_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    encode(width, height, png::ColorType::Rgba, png::BitDepth::Eight, rgba, None, None)
}

/// Bits for each pixel of a paletted PNG that holds this many colours.
pub(super) fn bits_for(colours: usize) -> usize {
    match colours {
        0..=2 => 1,
        3..=4 => 2,
        5..=16 => 4,
        _ => 8,
    }
}

/// Palette indexes packed into rows as a paletted PNG keeps them.
pub(super) fn pack(width: usize, height: usize, bits: usize, index: &[u8]) -> Vec<u8> {
    let stride = (width * bits).div_ceil(8);
    let mut out = vec![0u8; stride * height];
    for y in 0..height {
        for x in 0..width {
            let v = index[y * width + x];
            let bit = x * bits;
            out[y * stride + bit / 8] |= v << (8 - bits - bit % 8);
        }
    }
    out
}

fn unpack(width: usize, height: usize, bits: usize, data: &[u8]) -> Vec<u8> {
    let stride = (width * bits).div_ceil(8);
    let mask = ((1u16 << bits) - 1) as u8;
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let bit = x * bits;
            out.push((data[y * stride + bit / 8] >> (8 - bits - bit % 8)) & mask);
        }
    }
    out
}

/// What is seen, as a PNG: a paletted one when the picture is in a palette and fully solid, else with alpha.
pub fn png_bytes(page: &Page) -> Result<Vec<u8>, String> {
    let mut flat = flatten::flatten(page);
    if super::composite::is_composite(page) {
        // What a composite monitor shows: true colour, since the colours are not the palette's.
        super::composite::show_rows(page.width, &flat.index, &mut flat.rgb, 0, page.height);
        return rgba_png(page.width, page.height, &flat.rgba(None));
    }
    let solid = flat.alpha.iter().all(|&a| a == 255);
    let uses_transparent = page.palette.transparent.is_some_and(|t| flat.index.contains(&t));
    if page.is_indexed() && !page.ham_values_mode() && solid && !uses_transparent && page.palette.len() <= 256 {
        let bits = bits_for(page.palette.len());
        let depth = match bits {
            1 => png::BitDepth::One,
            2 => png::BitDepth::Two,
            4 => png::BitDepth::Four,
            _ => png::BitDepth::Eight,
        };
        let colours: Vec<u8> = page.palette.colours.iter().flatten().copied().collect();
        return encode(page.width, page.height, png::ColorType::Indexed, depth, &pack(page.width, page.height, bits, &flat.index), Some(colours), None);
    }
    rgba_png(page.width, page.height, &flat.rgba(page.palette.transparent))
}

/// A PNG's pixels as red, green, blue and alpha; and, for a paletted one, its palette and indexes too.
struct Decoded {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    palette: Option<Vec<Rgb>>,
    index: Option<Vec<u8>>,
}

fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let bad = |e: png::DecodingError| tf!("This isn't a PNG picture Limoniter can read: {e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(bad)?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| tr("This PNG picture is too big.").to_string())?];
    let frame = reader.next_frame(&mut buf).map_err(bad)?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    let data = &buf[..frame.buffer_size()];
    let info = reader.info();
    let sixteen = frame.bit_depth == png::BitDepth::Sixteen;
    // The most significant byte of a 16-bit sample.
    let sample = |i: usize| if sixteen { data[i * 2] } else { data[i] };
    let n = width * height;
    match frame.color_type {
        png::ColorType::Indexed => {
            let bits = frame.bit_depth as usize;
            let index = unpack(width, height, bits, data);
            let table = info.palette.as_ref().ok_or_else(|| tr("This PNG picture has no palette.").to_string())?;
            let palette: Vec<Rgb> = table.as_chunks::<3>().0.to_vec();
            let alphas = info.trns.as_deref().unwrap_or(&[]);
            let mut rgba = Vec::with_capacity(n * 4);
            for &i in &index {
                let c = palette.get(usize::from(i)).copied().unwrap_or([0, 0, 0]);
                rgba.extend_from_slice(&[c[0], c[1], c[2], alphas.get(usize::from(i)).copied().unwrap_or(255)]);
            }
            Ok(Decoded { width, height, rgba, palette: Some(palette), index: Some(index) })
        }
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha | png::ColorType::Rgb | png::ColorType::Rgba => {
            let channels = frame.color_type.samples();
            let bits = frame.bit_depth as usize;
            let mut rgba = Vec::with_capacity(n * 4);
            if bits < 8 {
                // Grey, packed: spread over 0 to 255.
                let grey = unpack(width, height, bits, data);
                let max = (1u16 << bits) - 1;
                for g in grey {
                    let v = (u16::from(g) * 255 / max) as u8;
                    rgba.extend_from_slice(&[v, v, v, 255]);
                }
            } else {
                for i in 0..n {
                    let s = |k: usize| sample(i * channels + k);
                    rgba.extend_from_slice(&match frame.color_type {
                        png::ColorType::Grayscale => [s(0), s(0), s(0), 255],
                        png::ColorType::GrayscaleAlpha => [s(0), s(0), s(0), s(1)],
                        png::ColorType::Rgb => [s(0), s(1), s(2), 255],
                        _ => [s(0), s(1), s(2), s(3)],
                    });
                }
            }
            Ok(Decoded { width, height, rgba, palette: None, index: None })
        }
    }
}

// ---------- Building a page from pixels ----------

/// A layer as a file gives it: colours with alpha, where it sits, and (for Paint's own files) its exact indexes.
pub(super) struct Raw {
    pub(super) name: String,
    pub(super) visible: bool,
    pub(super) opacity: u8,
    pub(super) blend: Blend,
    pub(super) offset: (i32, i32),
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) rgba: Vec<u8>,
    pub(super) index: Option<Vec<u8>>,
}

/// What Paint's own `paint.json` says of the picture.
#[derive(Default)]
pub(super) struct Meta {
    id: String,
    palette: Vec<Rgb>,
    locked: Vec<bool>,
    depth: u8,
    transparent: Option<u8>,
    ranges: Vec<Range>,
    current: usize,
    aspect: Option<f32>,
    /// The kind of pixels as its `Debug` name ("Ham6"), for a picture whose format is a custom one.
    kind: String,
}

/// A page of these layers (the lowest first). The palette is the file's if it has one, else the colours found, when
/// there are 256 or fewer of them; more than that and the picture keeps its colours as they are.
pub(super) fn build(width: usize, height: usize, raws: Vec<Raw>, palette: Option<Vec<Rgb>>, meta: Option<&Meta>) -> Result<Page, String> {
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(tr("This picture's size isn't one Paint can use.").to_string());
    }
    let mut colours: Vec<Rgb> = match (&meta, palette) {
        (Some(m), _) if !m.palette.is_empty() => m.palette.clone(),
        (_, Some(p)) if !p.is_empty() => p,
        _ => Vec::new(),
    };
    let from_file = !colours.is_empty();
    let mut too_many = false;
    if !from_file {
        let mut seen: HashMap<Rgb, ()> = HashMap::new();
        'all: for raw in &raws {
            for px in raw.rgba.as_chunks::<4>().0 {
                if px[3] == 0 {
                    continue;
                }
                let c = [px[0], px[1], px[2]];
                if seen.insert(c, ()).is_none() {
                    colours.push(c);
                    if colours.len() > 256 {
                        too_many = true;
                        break 'all;
                    }
                }
            }
        }
        if too_many {
            colours = super::palette::starting_colours(256);
        }
    }
    while colours.len() < 2 {
        colours.push([0, 0, 0]);
    }
    colours.truncate(256);
    let mut format = meta.and_then(|m| format::preset(&m.id)).unwrap_or_else(|| Format::custom(width, height, colours.len()));
    format.width = width;
    format.height = height;
    if format.id == "custom" {
        format.palette = colours.clone();
        format.depth = 8;
        format.size_fixed = false;
    }
    if too_many {
        format.kind = Kind::TrueColour;
    }
    match meta.map(|m| m.kind.as_str()) {
        Some("Ham6") => format.kind = Kind::Ham6,
        Some("Ham8") => format.kind = Kind::Ham8,
        Some("Ham10") => format.kind = Kind::Ham10,
        _ => {}
    }
    let mut page = Page::new(format);
    if let Some(a) = meta.and_then(|m| m.aspect) {
        page.aspect = a;
    }
    if page.palette.colours.len() == colours.len() {
        page.palette.colours = colours.clone();
    } else if from_file {
        page.palette = Palette::new(colours.clone(), 8);
    }
    if let Some(m) = meta {
        if m.locked.len() == page.palette.locked.len() {
            page.palette.locked = m.locked.clone();
        }
        if m.depth > 0 {
            page.palette.depth = m.depth;
        }
        page.palette.transparent = m.transparent;
        page.palette.ranges = m.ranges.clone();
    }
    let indexed = page.is_indexed();
    let mut exact: HashMap<Rgb, u8> = HashMap::new();
    for (i, c) in page.palette.colours.iter().enumerate().rev() {
        exact.insert(*c, i as u8);
    }
    let mut matcher = super::palette::Matcher::new(&page.palette);
    let mut layers = Vec::new();
    for raw in raws {
        let mut layer = Layer::transparent(width, height, indexed, &raw.name);
        layer.props.visible = raw.visible;
        layer.props.opacity = raw.opacity;
        layer.props.blend = raw.blend;
        for y in 0..raw.height {
            for x in 0..raw.width {
                let (px, py) = (x as i32 + raw.offset.0, y as i32 + raw.offset.1);
                if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 {
                    continue;
                }
                let i = (py as usize) * width + px as usize;
                let s = (y * raw.width + x) * 4;
                let (c, a) = ([raw.rgba[s], raw.rgba[s + 1], raw.rgba[s + 2]], raw.rgba[s + 3]);
                if a == 0 {
                    continue;
                }
                layer.mask[i] = a;
                match &mut layer.surface {
                    Surface::Indexed(v) => {
                        v[i] = match raw.index.as_ref().and_then(|ix| ix.get(y * raw.width + x)).copied() {
                            Some(k) if usize::from(k) < colours.len() => k,
                            _ => exact.get(&c).copied().unwrap_or_else(|| matcher.index(c)),
                        }
                    }
                    Surface::Rgb(v) => v[i] = c,
                }
            }
        }
        layers.push(layer);
    }
    if layers.is_empty() {
        return Err(tr("This file has no layers.").to_string());
    }
    page.current = meta.map_or(layers.len() - 1, |m| m.current).min(layers.len() - 1);
    page.layers = layers;
    Ok(page)
}

/// A PNG's size and its pixels as red, green, blue and alpha (a brush or the clipboard's picture is taken this way).
pub fn decode_rgba(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let d = decode(bytes)?;
    Ok((d.width, d.height, d.rgba))
}

/// A PNG as a picture of one layer.
pub fn load_png(bytes: &[u8]) -> Result<Page, String> {
    let d = decode(bytes)?;
    let raw = Raw { name: tr("Background").into(), visible: true, opacity: 100, blend: Blend::Normal, offset: (0, 0), width: d.width, height: d.height, rgba: d.rgba, index: d.index };
    build(d.width, d.height, vec![raw], d.palette, None)
}

// ---------- Flat pictures: BMP, JPEG, WebP, IFF ----------

/// The kinds of file Paint opens and saves, told apart by the ending of a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    OpenRaster,
    Iff,
    Png,
    Jpeg,
    Bmp,
    Webp,
    /// A Windows icon: several sizes of one picture.
    Ico,
    /// ZSoft PC Paintbrush.
    Pcx,
    /// BASIC's BSAVE dump of a PC screen.
    Bsave,
    /// An Amiga Workbench icon (`.info`): its pictures are layers.
    Icon,
    /// Atari ST Degas and Degas Elite, unpacked and packed, and NEOchrome (opened only).
    Degas,
    DegasPacked,
    Neo,
    /// Photoshop, with its layers.
    Psd,
    /// Aseprite (opened only: the first frame).
    Aseprite,
}

impl FileKind {
    pub fn of_name(name: &str) -> Option<FileKind> {
        let ext = name.rsplit_once('.')?.1.to_lowercase();
        Some(match ext.as_str() {
            "ora" => FileKind::OpenRaster,
            "iff" | "lbm" | "ilbm" | "pbm" | "bbm" => FileKind::Iff,
            "png" => FileKind::Png,
            "jpg" | "jpeg" | "jpe" => FileKind::Jpeg,
            "bmp" | "dib" => FileKind::Bmp,
            "webp" => FileKind::Webp,
            "ico" => FileKind::Ico,
            "pcx" => FileKind::Pcx,
            "bsv" => FileKind::Bsave,
            "info" => FileKind::Icon,
            "pi1" | "pi2" | "pi3" => FileKind::Degas,
            "pc1" | "pc2" | "pc3" => FileKind::DegasPacked,
            "neo" => FileKind::Neo,
            "psd" => FileKind::Psd,
            "ase" | "aseprite" => FileKind::Aseprite,
            _ => return None,
        })
    }

    /// The ending a new file of this kind gets.
    pub fn extension(self) -> &'static str {
        match self {
            FileKind::OpenRaster => "ora",
            FileKind::Iff => "iff",
            FileKind::Png => "png",
            FileKind::Jpeg => "jpg",
            FileKind::Bmp => "bmp",
            FileKind::Webp => "webp",
            FileKind::Ico => "ico",
            FileKind::Pcx => "pcx",
            FileKind::Bsave => "bsv",
            FileKind::Icon => "info",
            FileKind::Degas => "pi1",
            FileKind::DegasPacked => "pc1",
            FileKind::Neo => "neo",
            FileKind::Psd => "psd",
            FileKind::Aseprite => "ase",
        }
    }

    /// Whether the file holds one flat picture, so that layers are joined when saving.
    pub fn is_flat(self) -> bool {
        !matches!(self, FileKind::OpenRaster | FileKind::Psd | FileKind::Icon)
    }
}

/// Whether anything of the picture is see-through: a pixel not fully solid, or the palette's transparent colour in use.
pub fn has_transparency(page: &Page) -> bool {
    let flat = flatten::flatten(page);
    flat.alpha.contains(&0) || flat.alpha.iter().any(|&a| a < 255) || page.palette.transparent.is_some_and(|t| flat.index.contains(&t))
}

/// The picture as a JPEG at this quality (1 to 100). A JPEG has no transparency, so what is see-through takes the
/// background colour, in proportion to how clear it is.
pub fn jpeg_bytes(page: &Page, quality: u8, background: Rgb) -> Result<Vec<u8>, String> {
    let flat = flatten::flatten(page);
    let rgba = flat.rgba(page.palette.transparent);
    let mut rgb = Vec::with_capacity(page.width * page.height * 3);
    for p in rgba.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        for k in 0..3 {
            rgb.push(((u32::from(p[k]) * a + u32::from(background[k]) * (255 - a) + 127) / 255) as u8);
        }
    }
    if page.width > 65535 || page.height > 65535 {
        return Err(tr("This picture is too big for a JPEG file.").to_string());
    }
    let mut out = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100));
    encoder.encode(&rgb, page.width as u16, page.height as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| tf!("The JPEG couldn't be made: {e}"))?;
    Ok(out)
}

/// The picture as a lossless WebP, with its transparency.
pub fn webp_bytes(page: &Page, choice: crate::webp_lossy::Choice) -> Result<Vec<u8>, String> {
    let rgba = flatten::flatten(page).rgba(page.palette.transparent);
    crate::webp_lossy::encode_choice(&rgba, page.width, page.height, choice)
}

/// The picture as a BMP: indexed with the palette (1, 4 or 8 bits) when it is a solid picture of 256 colours or
/// fewer, else 24 bits, or 32 with the alpha when anything is see-through.
pub fn bmp_bytes(page: &Page) -> Result<Vec<u8>, String> {
    use crate::pictures::bmp;
    let flat = flatten::flatten(page);
    if page.is_indexed() && !page.ham_values_mode() && page.palette.len() <= 256 && !has_transparency(page) {
        let bits = match bits_for(page.palette.len()) {
            1 => 1,
            2 | 4 => 4,
            _ => 8,
        };
        return Ok(bmp::encode(page.width, page.height, &flat.index, &page.palette.colours, bits));
    }
    let alpha = has_transparency(page);
    Ok(bmp::encode_true(page.width, page.height, &flat.rgba(page.palette.transparent), alpha))
}

/// The picture as an IFF file, in the file `template` was opened from, if it was one.
pub fn iff_bytes(page: &Page, template: Option<&ilbm::Ilbm>) -> Result<Vec<u8>, String> {
    ilbm::write_page(page, template)
}

/// A picture of colours, with a palette and indexes of its own when the file had them (a paletted BMP).
pub(super) fn from_rgba(width: usize, height: usize, rgba: Vec<u8>, palette: Option<Vec<Rgb>>, index: Option<Vec<u8>>) -> Result<Page, String> {
    let raw = Raw { name: tr("Background").into(), visible: true, opacity: 100, blend: Blend::Normal, offset: (0, 0), width, height, rgba, index };
    build(width, height, vec![raw], palette, None)
}

fn load_bmp(bytes: &[u8]) -> Result<Page, String> {
    use crate::pictures::bmp;
    if let Ok(image) = bmp::indexed(bytes) {
        let rgba: Vec<u8> = image.pixels.iter().flat_map(|&i| image.palette.get(usize::from(i)).map_or([0, 0, 0, 255], |c| [c[0], c[1], c[2], 255])).collect();
        return from_rgba(image.width, image.height, rgba, Some(image.palette), Some(image.pixels));
    }
    let picture = bmp::decode(bytes)?;
    from_rgba(picture.width, picture.height, picture.rgba, None, None)
}

/// An icon file as a picture: the largest size is the picture, and every size is a layer named for it (the smaller
/// ones hidden, in the top left corner), which is where Export icon set looks for sizes drawn by hand.
fn load_ico(bytes: &[u8]) -> Result<Page, String> {
    let mut images = super::icofile::read_ico(bytes)?;
    images.sort_by_key(|i| std::cmp::Reverse(i.width.max(i.height)));
    let (width, height) = images.first().map(|i| (i.width, i.height)).ok_or_else(|| tr("This file has no layers.").to_string())?;
    let raws: Vec<Raw> = images
        .into_iter()
        .enumerate()
        .map(|(n, i)| Raw { name: i.width.to_string(), visible: n == 0, opacity: 100, blend: Blend::Normal, offset: (0, 0), width: i.width, height: i.height, rgba: i.rgba, index: None })
        .collect();
    let mut page = build(width, height, raws, None, None)?;
    page.current = 0;
    Ok(page)
}

fn load_jpeg(bytes: &[u8]) -> Result<Page, String> {
    let image = crate::quantise::read_jpeg(bytes)?;
    from_rgba(image.width, image.height, image.rgba, None, None)
}

fn load_webp(bytes: &[u8]) -> Result<Page, String> {
    let image = crate::quantise::read_webp(bytes)?;
    from_rgba(image.width, image.height, image.rgba, None, None)
}

// ---------- ZIP, stored ----------

fn le16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn le32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A ZIP of files kept as they are (PNG is packed already), in this order.
pub(super) fn zip_of(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, body) in files {
        let offset = out.len() as u32;
        let crc = crate::binary_tools::crc32(body);
        for central in [false, true] {
            let target = if central { &mut directory } else { &mut out };
            target.extend_from_slice(if central { b"PK\x01\x02" } else { b"PK\x03\x04" });
            if central {
                le16(target, 20);
            }
            le16(target, 20);
            le16(target, 0);
            le16(target, 0);
            // 1 January 1980, midnight: the files have no age worth keeping.
            le16(target, 0);
            le16(target, 0x21);
            le32(target, crc);
            le32(target, body.len() as u32);
            le32(target, body.len() as u32);
            le16(target, name.len() as u16);
            le16(target, 0);
            if central {
                le16(target, 0);
                le16(target, 0);
                le16(target, 0);
                le32(target, 0);
                le32(target, offset);
            }
            target.extend_from_slice(name.as_bytes());
            if !central {
                target.extend_from_slice(body);
            }
        }
    }
    let start = out.len() as u32;
    let size = directory.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(b"PK\x05\x06");
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, files.len() as u16);
    le16(&mut out, files.len() as u16);
    le32(&mut out, size);
    le32(&mut out, start);
    le16(&mut out, 0);
    out
}

// ---------- OpenRaster ----------

const OPS: [(Blend, &str); 8] = [(Blend::Normal, "svg:src-over"), (Blend::Multiply, "svg:multiply"), (Blend::Screen, "svg:screen"), (Blend::Overlay, "svg:overlay"), (Blend::Darken, "svg:darken"), (Blend::Lighten, "svg:lighten"), (Blend::Add, "svg:plus"), (Blend::Difference, "svg:difference")];

fn op_name(b: Blend) -> &'static str {
    OPS.iter().find(|(x, _)| *x == b).map_or("svg:src-over", |(_, n)| n)
}

fn blend_of(op: &str) -> Blend {
    OPS.iter().find(|(_, n)| *n == op).map_or(Blend::Normal, |(b, _)| *b)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A layer's pixels as red, green, blue and alpha (what other programs read).
pub fn layer_rgba(page: &Page, layer: &Layer) -> Vec<u8> {
    let mut out = Vec::with_capacity(layer.width * layer.height * 4);
    for i in 0..layer.width * layer.height {
        if layer.mask[i] == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let c = match &layer.surface {
            Surface::Indexed(v) => page.palette.get(v[i]),
            Surface::Rgb(v) => v[i],
        };
        out.extend_from_slice(&[c[0], c[1], c[2], layer.mask[i]]);
    }
    out
}

fn thumbnail(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let scale = (256.0 / width.max(height) as f32).min(1.0);
    let (tw, th) = (((width as f32 * scale) as usize).max(1), ((height as f32 * scale) as usize).max(1));
    let mut out = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = (x * width / tw, y * height / th);
            out.extend_from_slice(&rgba[(sy * width + sx) * 4..(sy * width + sx) * 4 + 4]);
        }
    }
    rgba_png(tw, th, &out)
}

/// The picture as an OpenRaster file, every layer kept.
pub fn ora_bytes(page: &Page) -> Result<Vec<u8>, String> {
    if page.ham_values_mode() {
        // The values view has no colour layers to keep: the picture is saved as the colours its values make.
        let mut colours = page.clone();
        colours.set_ham_values_mode(false);
        return ora_bytes(&colours);
    }
    let mut files: Vec<(String, Vec<u8>)> = vec![("mimetype".into(), b"image/openraster".to_vec())];
    let mut stack = String::new();
    // The top layer is listed first.
    for (n, layer) in page.layers.iter().enumerate().rev() {
        let p = &layer.props;
        stack.push_str(&format!(
            "    <layer name=\"{}\" src=\"data/layer{n}.png\" x=\"{}\" y=\"{}\" opacity=\"{:.2}\" visibility=\"{}\" composite-op=\"{}\"{}{}/>\n",
            escape(&p.name),
            p.offset.0,
            p.offset.1,
            f32::from(p.opacity) / 100.0,
            if p.visible { "visible" } else { "hidden" },
            op_name(p.blend),
            if n == page.current { " selected=\"true\"" } else { "" },
            super::ora_masks::layer_attributes(layer, n),
        ));
    }
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.3\" w=\"{}\" h=\"{}\"{}>\n  <stack>\n{stack}  </stack>\n</image>\n", page.width, page.height, super::ora_masks::declaration());
    files.push(("stack.xml".into(), xml.into_bytes()));
    files.extend(super::ora_masks::files(page)?);
    let mut layers_json = Vec::new();
    for (n, layer) in page.layers.iter().enumerate() {
        files.push((format!("data/layer{n}.png"), rgba_png(layer.width, layer.height, &layer_rgba(page, layer))?));
        let has_index = if let Surface::Indexed(v) = &layer.surface {
            files.push((format!("limoniter/layer{n}.idx"), v.clone()));
            true
        } else {
            false
        };
        layers_json.push(serde_json::json!({ "indexes": has_index, "locked": layer.props.locked, "lock_transparency": layer.props.lock_transparency }));
    }
    // A HAM picture's values, exactly, as an 8-bit grey picture, twice as wide for HAM10 (a value's
    // upper byte and then its lower); the base palette is in paint.json as for any picture.
    if let Some(values) = page.ham.as_ref().map(|h| &h.values) {
        let (across, bytes) = if page.ham_bits() == Some(8) { (2, values.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()) } else { (1, values.iter().map(|&v| v as u8).collect()) };
        files.push(("limoniter/ham-values.png".into(), encode(page.width * across, page.height, png::ColorType::Grayscale, png::BitDepth::Eight, &bytes, None, None)?));
    }
    // A cell machine's INK and PAPER for each cell, which other programs pass over.
    if page.format.cells.is_some() {
        files.push(("limoniter/cell-attrs.bin".into(), super::cell_attrs::to_bytes(&page.cell_attrs)));
    }
    let flat = flatten::flatten(page);
    let merged = flat.rgba(page.palette.transparent);
    files.push(("mergedimage.png".into(), rgba_png(page.width, page.height, &merged)?));
    files.push(("Thumbnails/thumbnail.png".into(), thumbnail(page.width, page.height, &merged)?));
    let ranges: Vec<_> = page.palette.ranges.iter().map(|r| serde_json::json!({ "low": r.low, "high": r.high, "rate": r.rate, "reverse": r.reverse, "active": r.active })).collect();
    let json = serde_json::json!({
        "format": page.format.id,
        "kind": format!("{:?}", page.format.kind),
        "aspect": page.aspect,
        "depth": page.palette.depth,
        "palette": page.palette.colours,
        "locked": page.palette.locked,
        "transparent": page.palette.transparent,
        "ranges": ranges,
        "current": page.current,
        "layers": layers_json,
    });
    files.push(("limoniter/paint.json".into(), serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?));
    Ok(zip_of(&files))
}

fn attr<'a>(node: &roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name)
}

/// Every layer under a stack, the top one first; stacks inside it (groups) are opened out.
fn collect<'a>(node: roxmltree::Node<'a, 'a>, out: &mut Vec<roxmltree::Node<'a, 'a>>) {
    for child in node.children().filter(roxmltree::Node::is_element) {
        match child.tag_name().name() {
            "layer" => out.push(child),
            "stack" => collect(child, out),
            _ => {}
        }
    }
}

fn meta_of(json: &serde_json::Value) -> Meta {
    let colour = |v: &serde_json::Value| -> Option<Rgb> {
        let a = v.as_array()?;
        Some([a.first()?.as_u64()? as u8, a.get(1)?.as_u64()? as u8, a.get(2)?.as_u64()? as u8])
    };
    Meta {
        id: json["format"].as_str().unwrap_or("custom").to_string(),
        palette: json["palette"].as_array().map(|a| a.iter().filter_map(colour).collect()).unwrap_or_default(),
        locked: json["locked"].as_array().map(|a| a.iter().map(|b| b.as_bool().unwrap_or(false)).collect()).unwrap_or_default(),
        depth: json["depth"].as_u64().unwrap_or(0) as u8,
        transparent: json["transparent"].as_u64().map(|t| t as u8),
        ranges: json["ranges"]
            .as_array()
            .map(|a| a.iter().map(|r| Range { low: r["low"].as_u64().unwrap_or(0) as u8, high: r["high"].as_u64().unwrap_or(0) as u8, rate: r["rate"].as_u64().unwrap_or(0) as u16, reverse: r["reverse"].as_bool().unwrap_or(false), active: r["active"].as_bool().unwrap_or(false) }).collect())
            .unwrap_or_default(),
        current: json["current"].as_u64().unwrap_or(0) as usize,
        aspect: json["aspect"].as_f64().map(|a| a as f32),
        kind: json["kind"].as_str().unwrap_or("").to_string(),
    }
}

/// An OpenRaster file as a picture. Files from GIMP and Krita load from their stack; Paint's own also bring back the
/// palette, its ranges, the format, the exact colours of each layer and the layers' locks.
pub fn load_ora(bytes: Vec<u8>) -> Result<Page, String> {
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes)).map_err(|_| tr("This isn't an OpenRaster picture: it isn't a ZIP archive.").to_string())?;
    let get = |path: &str| -> Result<Option<Vec<u8>>, String> { zip.read_path(path).transpose() };
    let xml = get("stack.xml")?.ok_or_else(|| tr("This ZIP archive isn't an OpenRaster picture: it has no stack.xml.").to_string())?;
    let xml = String::from_utf8_lossy(&xml).into_owned();
    let doc = roxmltree::Document::parse(&xml).map_err(|e| tf!("This picture's stack.xml can't be read: {e}"))?;
    let root = doc.root_element();
    let width: usize = root.attribute("w").and_then(|v| v.parse().ok()).ok_or_else(|| tr("This picture's stack.xml doesn't say how wide it is.").to_string())?;
    let height: usize = root.attribute("h").and_then(|v| v.parse().ok()).ok_or_else(|| tr("This picture's stack.xml doesn't say how high it is.").to_string())?;
    let json: Option<serde_json::Value> = get("limoniter/paint.json")?.and_then(|b| serde_json::from_slice(&b).ok());
    let meta = json.as_ref().map(meta_of);
    let mut nodes = Vec::new();
    if let Some(stack) = root.children().find(|n| n.has_tag_name("stack")) {
        collect(stack, &mut nodes);
    }
    // The file lists the top first; Paint keeps the bottom first.
    nodes.reverse();
    let mut raws = Vec::new();
    let mut masks = Vec::new();
    for node in &nodes {
        let src = attr(node, "src").ok_or_else(|| tr("A layer in this picture has no file.").to_string())?;
        let png = get(src.trim_start_matches('/'))?.ok_or_else(|| tf!("The layer file {src} is missing from this picture."))?;
        let d = decode(&png)?;
        let n = raws.len();
        let index = get(&format!("limoniter/layer{n}.idx"))?.filter(|ix| ix.len() == d.width * d.height);
        let opacity = attr(node, "opacity").and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
        masks.push(super::ora_masks::read(node, (d.width, d.height), &|path| get(path).ok().flatten()));
        raws.push(Raw {
            name: attr(node, "name").unwrap_or("Layer").to_string(),
            visible: attr(node, "visibility") != Some("hidden"),
            opacity: (opacity.clamp(0.0, 1.0) * 100.0).round() as u8,
            blend: blend_of(attr(node, "composite-op").unwrap_or("")),
            offset: (attr(node, "x").and_then(|v| v.parse().ok()).unwrap_or(0), attr(node, "y").and_then(|v| v.parse().ok()).unwrap_or(0)),
            width: d.width,
            height: d.height,
            rgba: d.rgba,
            index,
        });
    }
    let selected = nodes.iter().position(|n| attr(n, "selected") == Some("true"));
    let mut page = build(width, height, raws, None, meta.as_ref())?;
    if let Some(flags) = json.as_ref().and_then(|j| j["layers"].as_array()) {
        for (layer, f) in page.layers.iter_mut().zip(flags) {
            layer.props.locked = f["locked"].as_bool().unwrap_or(false);
            layer.props.lock_transparency = f["lock_transparency"].as_bool().unwrap_or(false);
        }
    }
    for (layer, mask) in page.layers.iter_mut().zip(masks) {
        layer.grey = mask.filter(|g| g.grey.len() == layer.mask.len());
    }
    if page.is_ham() {
        // The values kept beside the layers; without them the picture's colours are encoded again.
        let across = if page.ham_bits() == Some(8) { 2 } else { 1 };
        let kept = get("limoniter/ham-values.png")?.and_then(|b| decode(&b).ok()).filter(|d| d.width == width * across && d.height == height);
        match kept {
            Some(d) => {
                let bytes: Vec<u8> = d.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
                page.ham_keep_values(bytes.chunks_exact(across).map(|b| b.iter().fold(0, |v, &b| v << 8 | u16::from(b))).collect());
            }
            None => page.ham_encode_fresh(&super::ham_encode::Options::quick()),
        }
    }
    if let Some(kept) = get("limoniter/cell-attrs.bin")?.and_then(|b| super::cell_attrs::from_bytes(&b, page.cell_attrs.len())) {
        page.cell_attrs = kept;
    }
    if meta.is_none()
        && let Some(s) = selected
    {
        page.current = s;
    }
    Ok(page)
}

/// A picture file as a page, and for an IFF file the file itself (its `template`: saving it again keeps the chunks
/// Paint doesn't know). What it is comes from its first bytes, and from the name for the rest.
pub fn load_with_template(name: &str, bytes: Vec<u8>) -> Result<(Page, Option<ilbm::Ilbm>), String> {
    let lower = name.to_lowercase();
    if super::cell_files::is_cell_name(name) && super::cell_files::looks_like(name, &bytes) {
        return super::cell_files::decode(name, &bytes).map(|p| (p, None));
    }
    // The Spectrum Next's screens open as a picture of their mode, with their 9-bit palette.
    if super::next_files::is_next_name(name) {
        return super::next_files::load(name, &bytes).map(|p| (p, None));
    }
    // The files Paint opens by what they are: a Photoshop or Aseprite picture, a Workbench icon, an Atari ST picture.
    if super::psd::looks_like(&bytes) {
        return super::psd::load(&bytes).map(|p| (p, None));
    }
    if super::aseprite::looks_like(&bytes) && matches!(FileKind::of_name(name), Some(FileKind::Aseprite)) {
        return super::aseprite::load(&bytes).map(|p| (p, None));
    }
    if lower.ends_with(".info") && super::icon_file::looks_like(&bytes) {
        return super::icon_file::load(&bytes).map(|p| (p, None));
    }
    if matches!(FileKind::of_name(name), Some(FileKind::Degas | FileKind::DegasPacked | FileKind::Neo)) && super::degas::looks_like(name, &bytes) {
        return super::degas::load(name, &bytes).map(|p| (p, None));
    }
    if bytes.starts_with(b"PK") || lower.ends_with(".ora") {
        return load_ora(bytes).map(|p| (p, None));
    }
    if bytes.first() == Some(&0x0A) && super::pcx_file::looks_like(&bytes) {
        return super::pcx_file::decode(&bytes).map(|p| (p, None));
    }
    if lower.ends_with(".bsv") && super::bsave::looks_like(&bytes) {
        return super::bsave::decode(&bytes).map(|p| (p, None));
    }
    if bytes.starts_with(b"FORM") {
        let file = ilbm::Ilbm::read(&bytes)?;
        let page = file.to_page()?;
        return Ok((page, Some(file)));
    }
    let page = if super::icofile::looks_like_ico(&bytes) {
        load_ico(&bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        load_jpeg(&bytes)
    } else if crate::pictures::bmp::looks_like(&bytes) {
        load_bmp(&bytes)
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        load_webp(&bytes)
    } else {
        load_png(&bytes)
    };
    page.map(|p| (p, None))
}

/// A file's picture by what it is: an OpenRaster ZIP, an IFF, a PNG, a JPEG, a BMP or a WebP.
pub fn load(name: &str, bytes: Vec<u8>) -> Result<Page, String> {
    load_with_template(name, bytes).map(|(page, _)| page)
}

/// Whether the name is a picture Paint opens.
pub fn is_paint_name(name: &str) -> bool {
    FileKind::of_name(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::page::{Ink, Props};
    use crate::paint::raster;

    fn small() -> Page {
        let mut f = Format::custom(9, 6, 4);
        f.palette = vec![[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]];
        let mut p = Page::new(f);
        p.stroke("Dot", |p| p.plot_all(&raster::line((0, 0), (8, 5)), Ink::Index(1)));
        p
    }

    #[test]
    fn a_png_round_trip_keeps_an_indexed_picture_and_its_palette() {
        let page = small();
        let bytes = png_bytes(&page).unwrap();
        let back = load_png(&bytes).unwrap();
        assert_eq!(back.palette.colours, page.palette.colours);
        assert_eq!((back.width, back.height), (9, 6));
        assert_eq!(flatten::flatten(&back).index, flatten::flatten(&page).index);
        // Four colours fit two bits, so the file is a paletted one with a PLTE chunk.
        assert!(bytes.windows(4).any(|w| w == b"PLTE"));
    }

    #[test]
    fn colours_beyond_the_palette_come_back_through_the_nearest() {
        let mut data = Vec::new();
        for i in 0..4u8 {
            data.extend_from_slice(&[i * 60, 10, 200, 255]);
        }
        let png = rgba_png(2, 2, &data).unwrap();
        let page = load_png(&png).unwrap();
        assert_eq!(page.palette.len(), 4, "the four colours found become the palette");
        assert_eq!(page.layers[0].ink_at(1, 0), Some(Ink::Index(1)));
    }

    #[test]
    fn an_ora_round_trip_keeps_layers_their_properties_and_the_palette() {
        let mut page = small();
        page.add_layer("Sky");
        page.stroke("Box", |p| p.plot_all(&raster::rectangle((1, 1), (4, 3)).fill, Ink::Index(2)));
        page.set_props(1, Props { opacity: 60, blend: Blend::Multiply, visible: false, locked: true, offset: (0, 0), ..Props::named("Sky & <clouds>") });
        page.palette.add_range(1, 3, 8000);
        let bytes = ora_bytes(&page).unwrap();
        assert_eq!(&bytes[38..54], b"image/openraster", "the mimetype is the first file");
        let back = load_ora(bytes).unwrap();
        assert_eq!(back.layers.len(), 2);
        assert_eq!(back.layers[1].props.name, "Sky & <clouds>");
        assert_eq!((back.layers[1].props.opacity, back.layers[1].props.blend, back.layers[1].props.visible, back.layers[1].props.locked), (60, Blend::Multiply, false, true));
        assert_eq!(back.palette.colours, page.palette.colours);
        assert_eq!(back.palette.ranges, page.palette.ranges);
        for (a, b) in back.layers.iter().zip(&page.layers) {
            assert_eq!(a.mask, b.mask);
            assert_eq!(a.surface, b.surface, "exact indexes survive");
        }
        assert_eq!(back.current, page.current);
    }

    #[test]
    fn a_stack_from_gimp_loads() {
        let layer = |colour: [u8; 4], w: usize, h: usize| rgba_png(w, h, &colour.repeat(w * h)).unwrap();
        let xml = "<?xml version='1.0' encoding='UTF-8'?>\n<image version=\"0.0.3\" w=\"4\" h=\"3\">\n<stack opacity=\"1.0\" name=\"root\" visibility=\"visible\" composite-op=\"svg:src-over\" isolation=\"isolate\">\n<layer opacity=\"0.500000\" name=\"Top\" visibility=\"visible\" src=\"data/top.png\" x=\"1\" y=\"1\" composite-op=\"svg:screen\"/>\n<layer opacity=\"1.000000\" name=\"Bottom\" visibility=\"hidden\" src=\"data/bottom.png\" x=\"0\" y=\"0\" composite-op=\"svg:src-over\"/>\n</stack>\n</image>\n";
        let zip = zip_of(&[("mimetype".into(), b"image/openraster".to_vec()), ("stack.xml".into(), xml.as_bytes().to_vec()), ("data/top.png".into(), layer([255, 0, 0, 255], 2, 2)), ("data/bottom.png".into(), layer([0, 0, 255, 255], 4, 3))]);
        let page = load_ora(zip).unwrap();
        assert_eq!((page.width, page.height, page.layers.len()), (4, 3, 2));
        assert_eq!(page.layers[0].props.name, "Bottom", "the bottom is first");
        assert!(!page.layers[0].props.visible);
        assert_eq!((page.layers[1].props.opacity, page.layers[1].props.blend), (50, Blend::Screen));
        assert_eq!(page.layers[1].alpha_at(0, 0), 0, "a smaller layer is placed at its offset");
        assert_eq!(page.layers[1].alpha_at(1, 1), 255);
        assert_eq!(page.palette.len(), 2);
    }

    #[test]
    fn more_than_256_colours_make_a_picture_of_colours() {
        let mut data = Vec::new();
        for i in 0..300u32 {
            data.extend_from_slice(&[(i % 256) as u8, (i / 256) as u8 * 100, 7, 255]);
        }
        let page = load_png(&rgba_png(300, 1, &data).unwrap()).unwrap();
        assert!(!page.is_indexed());
        assert_eq!(page.layers[0].ink_at(299, 0), Some(Ink::Rgb([43, 100, 7])));
        let again = load_png(&png_bytes(&page).unwrap()).unwrap();
        assert_eq!(again.layers[0].ink_at(299, 0), Some(Ink::Rgb([43, 100, 7])));
    }

    fn colourful() -> Page {
        // A picture of colours: more than 256 of them, with a see-through corner.
        let (w, h) = (20usize, 16usize);
        let mut data = Vec::new();
        for i in 0..w * h {
            data.extend_from_slice(&[(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i / 2) as u8, if i < 4 { 0 } else { 255 }]);
        }
        let page = from_rgba(w, h, data, None, None).unwrap();
        assert!(!page.is_indexed());
        page
    }

    fn pixels(page: &Page) -> Vec<u8> {
        flatten::flatten(page).rgba(page.palette.transparent)
    }

    #[test]
    fn the_save_type_follows_the_extension() {
        for (name, kind) in [("a.ora", FileKind::OpenRaster), ("A.IFF", FileKind::Iff), ("a.lbm", FileKind::Iff), ("a.pbm", FileKind::Iff), ("a.PNG", FileKind::Png), ("a.jpeg", FileKind::Jpeg), ("a.jpg", FileKind::Jpeg), ("a.bmp", FileKind::Bmp), ("a.webp", FileKind::Webp)] {
            assert_eq!(FileKind::of_name(name), Some(kind), "{name}");
            assert!(is_paint_name(name));
        }
        assert_eq!(FileKind::of_name("a.txt"), None);
        assert!(!is_paint_name("noextension"));
    }

    #[test]
    fn an_iff_opened_and_saved_keeps_indexes_palette_ranges_and_unknown_chunks() {
        let palette: Vec<Rgb> = (0..16u8).map(|i| [i * 17, 255 - i * 17, i * 5]).collect();
        let values: Vec<u8> = (0..24 * 10).map(|i| ((i * 5) % 16) as u8).collect();
        let mut file = ilbm::Ilbm::indexed(24, 10, 4, &palette, values.clone(), 0, (10, 11), true);
        file.items.insert(1, ilbm::Item::Raw(ilbm::Chunk { id: *b"XTRA", data: vec![1, 2, 3, 4, 5, 6] }));
        file.items.insert(2, ilbm::Item::Crng(ilbm::RawRange { pad: 0, rate: 8000, flags: 3, low: 2, high: 9 }));
        let bytes = file.write();
        let (page, template) = load_with_template("art.iff", bytes).unwrap();
        assert_eq!(page.palette.colours, palette);
        assert_eq!(page.palette.ranges.len(), 1);
        let template = template.expect("an IFF keeps its file for the unknown chunks");
        let saved = iff_bytes(&page, Some(&template)).unwrap();
        assert!(saved.windows(4).any(|w| w == b"XTRA"), "the unknown chunk is written back");
        let (back, _) = load_with_template("art.iff", saved).unwrap();
        assert_eq!(back.palette.colours, palette);
        assert_eq!(back.palette.ranges, page.palette.ranges);
        assert_eq!(flatten::flatten(&back).index, values);
        // Without a template (a picture begun in Paint) it is a plain file that opens again.
        let plain = iff_bytes(&small(), None).unwrap();
        assert_eq!(load("x.iff", plain).unwrap().palette.colours, small().palette.colours);
    }

    #[test]
    fn a_pbm_stays_a_pbm() {
        let palette: Vec<Rgb> = (0..=255u8).map(|i| [i, i / 2, 255 - i]).collect();
        let values: Vec<u8> = (0..30 * 6).map(|i| (i * 3) as u8).collect();
        let mut file = ilbm::Ilbm::indexed(30, 6, 8, &palette, values.clone(), 0, (1, 1), false);
        file.chunky = true;
        let (page, template) = load_with_template("a.pbm", file.write()).unwrap();
        let saved = iff_bytes(&page, template.as_ref()).unwrap();
        assert_eq!(&saved[8..12], b"PBM ");
        assert_eq!(flatten::flatten(&load("a.pbm", saved).unwrap()).index, values);
    }

    #[test]
    fn a_jpegs_quality_changes_its_size_and_the_picture_comes_back_close() {
        let page = colourful();
        let (low, high) = (jpeg_bytes(&page, 10, [255, 255, 255]).unwrap(), jpeg_bytes(&page, 95, [255, 255, 255]).unwrap());
        assert!(low.len() < high.len(), "{} against {}", low.len(), high.len());
        let back = load("a.jpg", high).unwrap();
        assert_eq!((back.width, back.height), (page.width, page.height));
        let (a, b) = (pixels(&page), pixels(&back));
        // Skip the see-through first pixels: they took the white background.
        let worst = (16..a.len()).filter(|i| i % 4 != 3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).max().unwrap();
        assert!(worst < 80, "a high quality JPEG is near the picture: {worst}");
        assert!(has_transparency(&page));
        let first = &pixels(&back)[..3];
        assert!(first.iter().all(|&c| c > 200), "see-through parts take the background colour: {first:?}");
    }

    #[test]
    fn bitmaps_of_every_depth_round_trip_exactly() {
        // 1, 4 and 8 bits: a palette picture keeps its palette and its indexes.
        for colours in [2usize, 16, 200] {
            let mut f = Format::custom(13, 5, colours);
            f.palette = (0..colours).map(|i| [(i * 37 % 256) as u8, (i * 11 % 256) as u8, i as u8]).collect();
            let mut page = Page::new(f);
            let values: Vec<u8> = (0..13 * 5).map(|i| (i * 7 % colours) as u8).collect();
            page.layers[0].surface = Surface::Indexed(values.clone());
            let bytes = bmp_bytes(&page).unwrap();
            let bits = match colours {
                2 => 1,
                16 => 4,
                _ => 8,
            };
            assert_eq!(u16::from_le_bytes([bytes[28], bytes[29]]), bits, "{colours} colours");
            let back = load("a.bmp", bytes.clone()).unwrap();
            assert_eq!(flatten::flatten(&back).index, values, "{colours} colours");
            assert_eq!(&back.palette.colours[..colours], &page.palette.colours[..], "the file's palette is padded to what its bits hold");
            // Limoniter's image viewer reads what Paint writes.
            let seen = crate::pictures::bmp::decode(&bytes).unwrap();
            assert_eq!(seen.rgba, pixels(&page));
        }
        // 24 bits: solid colours; 32 bits: with see-through parts.
        let page = colourful();
        let bytes = bmp_bytes(&page).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[28], bytes[29]]), 32);
        assert_eq!(pixels(&load("a.bmp", bytes.clone()).unwrap()), pixels(&page));
        assert_eq!(crate::pictures::bmp::decode(&bytes).unwrap().rgba, pixels(&page));
        let mut solid = page;
        let opaque = pixels(&solid).as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect::<Vec<u8>>();
        solid = from_rgba(20, 16, opaque.clone(), None, None).unwrap();
        let bytes = bmp_bytes(&solid).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[28], bytes[29]]), 24);
        assert_eq!(pixels(&load("a.bmp", bytes).unwrap()), opaque);
    }

    #[test]
    fn a_lossless_webp_round_trips_exactly_with_alpha() {
        let page = colourful();
        let bytes = webp_bytes(&page, Default::default()).unwrap();
        assert_eq!(&bytes[8..12], b"WEBP");
        let back = load("a.webp", bytes).unwrap();
        assert_eq!(pixels(&back), pixels(&page));
        assert!(has_transparency(&back));
    }

    #[test]
    fn a_few_colours_open_as_a_palette_picture_and_many_as_colours() {
        let page = small();
        for (name, bytes) in [("a.bmp", bmp_bytes(&page).unwrap()), ("a.webp", webp_bytes(&page, Default::default()).unwrap())] {
            let back = load(name, bytes).unwrap();
            assert!(back.is_indexed(), "{name}");
            assert_eq!(pixels(&back), pixels(&page), "{name}");
        }
    }
}
