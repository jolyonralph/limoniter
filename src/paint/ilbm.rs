//! IFF ILBM and PBM pictures for Paint, read and written with their palette indexes kept (not turned into colours),
//! so that a picture opened and saved again comes back as it was: the same pixels, palette, colour ranges, display
//! mode, brush handle, and every chunk this module doesn't know, which is kept as it was and written back.
//!
//! The file is first an [`Ilbm`]: its chunks in their order, each known one as plain fields, with the pixels as the
//! file holds them (for a HAM picture, the HAM-encoded values, which is what Deluxe Paint saves). From there
//! [`Ilbm::to_page`] makes a Paint [`Page`], and [`Ilbm::from_page`] makes an `Ilbm` from a page (taking the chunks
//! the page has no place for from the file it came from). The image viewer and the Amiga converter use the same
//! reader and writer.

use super::format::{Format, Kind};
use super::page::{Page, Surface};
use super::palette::{Palette, Range, Rgb};

pub const CAMG_HAM: u32 = 0x800;
pub const CAMG_EHB: u32 = 0x80;
pub const CAMG_HIRES: u32 = 0x8000;
pub const CAMG_SUPERHIRES: u32 = 0x20;
pub const CAMG_LACE: u32 = 0x4;

/// The most pixels a picture may have: more than any real one.
const MOST_PIXELS: usize = 64 * 1024 * 1024;

/// How a pixel's value becomes a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Plain,
    /// Extra half-brite: values from 32 are the first 32 colours at half brightness.
    Ehb,
    /// Hold and modify, with this many bits of data under the two control bits.
    Ham(u32),
}

/// BMHD, every field of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub width: u16,
    pub height: u16,
    pub left: i16,
    pub top: i16,
    pub planes: u8,
    /// 0 none, 1 a mask plane, 2 a transparent colour, 3 lasso.
    pub masking: u8,
    /// 0 none, 1 ByteRun1, 2 vertical RLE (not read).
    pub compression: u8,
    pub pad: u8,
    pub transparent: u16,
    pub x_aspect: u8,
    pub y_aspect: u8,
    pub page_width: i16,
    pub page_height: i16,
}

/// A CRNG chunk as it is in the file, so the bits this program doesn't use come back out unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRange {
    pub pad: u16,
    /// 16384 is sixty steps a second.
    pub rate: u16,
    /// Bit 0 on, bit 1 backwards; some programs set more.
    pub flags: u16,
    pub low: u8,
    pub high: u8,
}

/// A chunk this module keeps as it found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub id: [u8; 4],
    pub data: Vec<u8>,
}

/// What the file holds, in order. The data of the known ones is in the fields of `Ilbm`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Bmhd,
    Cmap,
    Camg,
    Crng(RawRange),
    Grab,
    Body,
    Raw(Chunk),
}

/// The pixels as the file holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// Values of up to 8 bits: palette indexes, or HAM's control and data bits.
    Indexed(Vec<u8>),
    /// Deep ILBMs' colours.
    Deep(Vec<Rgb>),
    /// AAA's HAM10, `control << 8 | data` a pixel. Its ten planes are in HAM8's order: the data's, then the two that
    /// say what to do.
    Ham10(Vec<u16>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ilbm {
    /// FORM PBM: a byte a pixel.
    pub chunky: bool,
    pub header: Header,
    /// Every colour of CMAP, each level in 8 bits (old 4-bit palettes widened; see `shifted`).
    pub cmap: Vec<Rgb>,
    /// The CMAP held its levels in the top four bits alone, as old programs wrote it.
    pub shifted: bool,
    pub camg: Option<u32>,
    /// A brush's handle.
    pub grab: Option<(i16, i16)>,
    pub items: Vec<Item>,
    /// None for a file of palette and settings alone.
    pub pixels: Option<Pixels>,
    /// Per pixel, 255 or 0, when there's a mask plane.
    pub mask: Vec<u8>,
    /// The body ended before its pixels did.
    pub short: bool,
}

fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Unpacks ByteRun1 until `size` bytes are out: n from 0 to 127 copies the next n+1 bytes, -1 to -127 repeats the
/// next byte 1-n times, and -128 does nothing. Some programs packed across rows, so the whole body is unpacked at once.
pub fn unpack_byterun1(data: &[u8], size: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(size);
    let mut at = 0;
    while out.len() < size && at < data.len() {
        let n = data[at] as i8;
        at += 1;
        match n {
            0..=127 => {
                let count = n as usize + 1;
                let end = (at + count).min(data.len());
                out.extend_from_slice(&data[at..end]);
                at = end;
            }
            -127..=-1 => {
                if let Some(&byte) = data.get(at) {
                    out.extend(std::iter::repeat_n(byte, (1 - i16::from(n)) as usize));
                }
                at += 1;
            }
            -128 => {}
        }
    }
    let short = out.len() < size;
    out.resize(size, 0);
    (out, short)
}

/// A 4-bit Amiga colour level, made 8-bit the way the screen shows it.
pub fn widen4(level: u8) -> u8 {
    (level << 4) | level
}

/// Turns pixel values into colours, row by row, giving each to `put` with the pixel's place in the picture.
pub fn shade(values: &[u8], palette: &[Rgb], mode: Mode, width: usize, mut put: impl FnMut(usize, Rgb)) {
    let look_up = |index: usize| -> Rgb {
        match mode {
            Mode::Ehb if index >= 32 => palette.get(index - 32).map_or([0, 0, 0], |c| c.map(|v| v >> 1)),
            _ => palette.get(index).copied().unwrap_or([0, 0, 0]),
        }
    };
    for (y, row) in values.chunks_exact(width).enumerate() {
        match mode {
            Mode::Ham(bits) => {
                // Hold and modify: the top two bits say whether a pixel is a palette colour or the last pixel's with
                // one of its levels changed. Each row starts from the background colour.
                let mut colour = look_up(0);
                for (x, &value) in row.iter().enumerate() {
                    let control = u32::from(value) >> bits;
                    let data = value & ((1 << bits) - 1) as u8;
                    // A changed level is the new bits at the top, keeping the old level's bits below them.
                    let level = |old: u8| if bits == 4 { widen4(data) } else { (data << 2) | (old & 3) };
                    match control {
                        0 => colour = look_up(usize::from(data)),
                        1 => colour[2] = level(colour[2]),
                        2 => colour[0] = level(colour[0]),
                        _ => colour[1] = level(colour[1]),
                    }
                    put(y * width + x, colour);
                }
            }
            _ => {
                for (x, &value) in row.iter().enumerate() {
                    put(y * width + x, look_up(usize::from(value)));
                }
            }
        }
    }
}

/// Draws pixels' values in a palette as RGBA.
pub fn render(values: &[u8], palette: &[Rgb], mode: Mode, width: usize, rgba: &mut [u8]) {
    shade(values, palette, mode, width, |i, [r, g, b]| rgba[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, 255]));
}

/// Turns colours into HAM values, the way a picture is made for the Amiga: each pixel is the nearest palette colour,
/// or the last pixel's with one level changed, whichever is nearest. `bits` is 4 for HAM6 and 6 for HAM8, and the
/// palette's first 2^bits colours are used. A picture that came from HAM comes back exactly.
pub fn ham_encode(rgb: &[Rgb], width: usize, palette: &[Rgb], bits: u32) -> Vec<u8> {
    let usable: Vec<Rgb> = (0..1usize << bits).map(|i| palette.get(i).copied().unwrap_or([0, 0, 0])).collect();
    let error = |a: Rgb, b: Rgb| -> u32 { a.iter().zip(&b).map(|(&p, &q)| u32::from(p.abs_diff(q)).pow(2)).sum() };
    let mut out = Vec::with_capacity(rgb.len());
    for row in rgb.chunks(width.max(1)) {
        let mut held = usable[0];
        for &target in row {
            let mut best = (u32::MAX, 0u8, held);
            for (i, &c) in usable.iter().enumerate() {
                let e = error(c, target);
                if e < best.0 {
                    best = (e, i as u8, c);
                }
            }
            // Control 1 changes blue, 2 red, 3 green.
            for (control, channel) in [(1u8, 2usize), (2, 0), (3, 1)] {
                let want = i32::from(target[channel]);
                let data = if bits == 4 {
                    (want as f32 / 17.0).round() as u8
                } else {
                    ((want - i32::from(held[channel] & 3) + 2).div_euclid(4)).clamp(0, 63) as u8
                };
                let mut c = held;
                c[channel] = if bits == 4 { widen4(data) } else { (data << 2) | (held[channel] & 3) };
                let e = error(c, target);
                if e < best.0 {
                    best = (e, (control << bits) | data, c);
                }
            }
            out.push(best.1);
            held = best.2;
        }
    }
    out
}

/// Makes plane rows for every pixel: `value` gives a pixel's bits, which go to `planes` planes a row (and a mask
/// plane, when `mask` has one), each plane's row a whole number of 16-bit words, and each row optionally packed.
fn planar_body(width: usize, height: usize, planes: usize, mask: &[u8], packed: bool, value: impl Fn(usize) -> u32) -> Vec<u8> {
    let row_bytes = width.div_ceil(16) * 2;
    let mut out = Vec::new();
    let mut row = vec![0u8; row_bytes];
    let put = |row: &[u8], out: &mut Vec<u8>| {
        if packed {
            crate::amiga_planar::pack_byterun1(row, out);
        } else {
            out.extend_from_slice(row);
        }
    };
    for y in 0..height {
        for plane in 0..planes {
            row.fill(0);
            for x in 0..width {
                if value(y * width + x) >> plane & 1 != 0 {
                    row[x >> 3] |= 0x80 >> (x & 7);
                }
            }
            put(&row, &mut out);
        }
        if !mask.is_empty() {
            row.fill(0);
            for x in 0..width {
                if mask[y * width + x] != 0 {
                    row[x >> 3] |= 0x80 >> (x & 7);
                }
            }
            put(&row, &mut out);
        }
    }
    out
}

fn chunk_bytes(out: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

/// The colours that cycle, for a picture's chunks: (lowest colour, highest, steps a second, backwards). Deluxe Paint's
/// CRNG and Graphicraft's CCRT when they're on, and DRNG only when neither is, as DPaint IV writes both. The count is
/// how many range chunks there were, on or off.
pub type CycleRange = (usize, usize, f32, bool);

impl Header {
    fn read(data: &[u8]) -> Header {
        Header {
            width: be16(data, 0),
            height: be16(data, 2),
            left: be16(data, 4) as i16,
            top: be16(data, 6) as i16,
            planes: data[8],
            masking: data[9],
            compression: data[10],
            pad: data[11],
            transparent: be16(data, 12),
            x_aspect: data[14],
            y_aspect: data[15],
            page_width: be16(data, 16) as i16,
            page_height: be16(data, 18) as i16,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20);
        out.extend(self.width.to_be_bytes());
        out.extend(self.height.to_be_bytes());
        out.extend(self.left.to_be_bytes());
        out.extend(self.top.to_be_bytes());
        out.extend([self.planes, self.masking, self.compression, self.pad]);
        out.extend(self.transparent.to_be_bytes());
        out.extend([self.x_aspect, self.y_aspect]);
        out.extend(self.page_width.to_be_bytes());
        out.extend(self.page_height.to_be_bytes());
        out
    }
}

impl RawRange {
    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8);
        out.extend(self.pad.to_be_bytes());
        out.extend(self.rate.to_be_bytes());
        out.extend(self.flags.to_be_bytes());
        out.extend([self.low, self.high]);
        out
    }

    fn range(&self) -> Range {
        Range { low: self.low, high: self.high, rate: self.rate, reverse: self.flags & 2 != 0, active: self.flags & 1 != 0 }
    }
}

impl Ilbm {
    /// Reads the file's chunks and pixels. A file with no BODY is a palette or settings alone and has no pixels.
    pub fn read(bytes: &[u8]) -> Result<Ilbm, String> {
        if bytes.len() < 12 || &bytes[..4] != b"FORM" || !matches!(&bytes[8..12], b"ILBM" | b"PBM ") {
            return Err(crate::i18n::tr("This isn't an IFF ILBM picture.").into());
        }
        let chunky = &bytes[8..12] == b"PBM ";
        let end = (8 + be32(bytes, 4) as usize).min(bytes.len());
        let mut header = None;
        let (mut cmap, mut camg, mut grab, mut body_at) = (None, None, None, None);
        let mut items = Vec::new();
        let mut bodies: Vec<&[u8]> = Vec::new();
        let mut at = 12;
        while at + 8 <= end {
            let id: [u8; 4] = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
            let len = be32(bytes, at + 4) as usize;
            let data = &bytes[at + 8..(at + 8 + len).min(end)];
            let item = match &id {
                b"BMHD" if data.len() >= 20 && header.is_none() => {
                    header = Some(Header::read(data));
                    Some(Item::Bmhd)
                }
                b"CMAP" if cmap.is_none() => {
                    cmap = Some(data.as_chunks::<3>().0.to_vec());
                    Some(Item::Cmap)
                }
                b"CAMG" if data.len() == 4 && camg.is_none() => {
                    camg = Some(be32(data, 0));
                    Some(Item::Camg)
                }
                b"GRAB" if data.len() == 4 && grab.is_none() => {
                    grab = Some((be16(data, 0) as i16, be16(data, 2) as i16));
                    Some(Item::Grab)
                }
                b"CRNG" if data.len() == 8 => Some(Item::Crng(RawRange { pad: be16(data, 0), rate: be16(data, 2), flags: be16(data, 4), low: data[6], high: data[7] })),
                b"BODY" if body_at.is_none() => {
                    body_at = Some(bodies.len());
                    bodies.push(data);
                    Some(Item::Body)
                }
                _ => None,
            };
            items.push(item.unwrap_or_else(|| Item::Raw(Chunk { id, data: data.to_vec() })));
            at += 8 + len + (len & 1);
        }
        let header = header.ok_or(crate::i18n::tr("This IFF picture has no BMHD chunk, so its size isn't known."))?;
        let mut ilbm = Ilbm { chunky, header, cmap: cmap.unwrap_or_default(), shifted: false, camg, grab, items, pixels: None, mask: Vec::new(), short: false };
        // Old programs saved the palette's 4-bit levels in the high nibble alone; they're shown as the Amiga showed them.
        ilbm.shifted = !ilbm.cmap.is_empty() && ilbm.cmap.iter().flatten().all(|v| v & 0x0F == 0);
        if ilbm.shifted {
            for colour in &mut ilbm.cmap {
                for level in colour.iter_mut() {
                    *level = widen4(*level >> 4);
                }
            }
        }
        if let Some(n) = body_at {
            ilbm.read_body(bodies[n])?;
        }
        Ok(ilbm)
    }

    fn read_body(&mut self, body: &[u8]) -> Result<(), String> {
        let h = &self.header;
        let (width, height, planes) = (usize::from(h.width), usize::from(h.height), usize::from(h.planes));
        if width == 0 || height == 0 {
            return Err(crate::i18n::tr("This picture is 0 pixels across or down.").into());
        }
        if width * height > MOST_PIXELS {
            return Err(crate::i18n::tf!("This picture says it's {}\u{D7}{}, larger than any real one.", width, height));
        }
        if !self.chunky && !matches!(planes, 1..=8 | 24 | 32) && !(planes == 10 && self.is_ham()) {
            return Err(crate::i18n::tf!("This picture has {planes} bit planes, which isn't a kind Limoniter can show."));
        }
        if self.chunky && planes != 8 {
            return Err(crate::i18n::tf!("This PBM picture has {planes} bits a pixel; PBM pictures have 8."));
        }
        // Each row of each plane is a whole number of 16-bit words; a PBM's rows are a whole number of bytes, made even.
        let row_bytes = if self.chunky { width + (width & 1) } else { width.div_ceil(16) * 2 };
        let has_mask = h.masking == 1 && !self.chunky;
        let rows_per_line = if self.chunky { 1 } else { planes + usize::from(h.masking == 1) };
        let size = row_bytes * rows_per_line * height;
        let (pixels, short) = match h.compression {
            0 => {
                let mut raw = body.to_vec();
                let short = raw.len() < size;
                raw.resize(size, 0);
                (raw, short)
            }
            1 => unpack_byterun1(body, size),
            2 => return Err(crate::i18n::tr("This picture is packed with the Atari ST's vertical RLE (VDAT), which Limoniter doesn't unpack yet.").into()),
            other => return Err(crate::i18n::tf!("This picture is packed in a way (compression {other}) Limoniter doesn't know.")),
        };
        self.short = short;
        let (deep, ten) = (planes >= 24, planes == 10);
        let mut wide = if ten { vec![0u16; width * height] } else { Vec::new() };
        let mut values = if deep || ten { Vec::new() } else { vec![0u8; width * height] };
        let mut colours = if deep { vec![[0u8; 3]; width * height] } else { Vec::new() };
        let mut mask = if has_mask { vec![0u8; width * height] } else { Vec::new() };
        let mut indices = vec![0u32; width];
        for y in 0..height {
            let line = &pixels[y * row_bytes * rows_per_line..(y + 1) * row_bytes * rows_per_line];
            if self.chunky {
                for (x, index) in indices.iter_mut().enumerate() {
                    *index = u32::from(line[x]);
                }
            } else {
                indices.fill(0);
                for plane in 0..planes {
                    let row = &line[plane * row_bytes..(plane + 1) * row_bytes];
                    for (x, index) in indices.iter_mut().enumerate() {
                        if row[x >> 3] & (0x80 >> (x & 7)) != 0 {
                            *index |= 1 << plane;
                        }
                    }
                }
                if has_mask {
                    let row = &line[planes * row_bytes..(planes + 1) * row_bytes];
                    for x in 0..width {
                        mask[y * width + x] = if row[x >> 3] & (0x80 >> (x & 7)) != 0 { 255 } else { 0 };
                    }
                }
            }
            for (x, &value) in indices.iter().enumerate() {
                if deep {
                    // Deep ILBMs: eight planes each of red, green and blue, low bits first.
                    colours[y * width + x] = [value as u8, (value >> 8) as u8, (value >> 16) as u8];
                } else if ten {
                    wide[y * width + x] = value as u16;
                } else {
                    values[y * width + x] = value as u8;
                }
            }
        }
        self.mask = mask;
        self.pixels = Some(if deep {
            Pixels::Deep(colours)
        } else if ten {
            Pixels::Ham10(wide)
        } else {
            Pixels::Indexed(values)
        });
        Ok(())
    }

    pub fn width(&self) -> usize {
        usize::from(self.header.width)
    }

    pub fn height(&self) -> usize {
        usize::from(self.header.height)
    }

    /// Whether it is a hold-and-modify picture, which CAMG says and the planes allow.
    pub fn is_ham(&self) -> bool {
        self.camg.unwrap_or(0) & CAMG_HAM != 0 && !self.chunky && matches!(self.header.planes, 5..=8 | 10)
    }

    pub fn is_ehb(&self) -> bool {
        self.camg.unwrap_or(0) & CAMG_EHB != 0 && !self.chunky && self.header.planes == 6 && !self.is_ham()
    }

    pub fn mode(&self) -> Mode {
        if self.is_ham() {
            Mode::Ham(u32::from(self.header.planes) - 2)
        } else if self.is_ehb() {
            Mode::Ehb
        } else {
            Mode::Plain
        }
    }

    /// The colours that pixel values choose from: the palette, or with none in the file, shades of grey. Extra
    /// half-brite keeps its first 32.
    pub fn palette(&self) -> Vec<Rgb> {
        let colours = 1usize << usize::from(self.header.planes).min(8);
        let mut palette = self.cmap.clone();
        if palette.is_empty() {
            palette = (0..colours).map(|i| [(i * 255 / (colours - 1).max(1)) as u8; 3]).collect();
        }
        if self.is_ehb() {
            palette.resize(32, [0, 0, 0]);
        }
        palette
    }

    /// The picture's colours, row by row, from its pixels: palette, extra half-brite and HAM worked out.
    pub fn colours(&self) -> Option<Vec<Rgb>> {
        Some(match self.pixels.as_ref()? {
            Pixels::Deep(c) => c.clone(),
            Pixels::Ham10(values) => super::ham_encode::decode(values, self.width(), &self.palette(), 8),
            Pixels::Indexed(values) => {
                let mut out = vec![[0u8; 3]; values.len()];
                let width = self.width();
                if let Some(sham) = self.sham_palettes().filter(|_| width > 0) {
                    // Sliced HAM: each line (or pair of lines) has a palette of its own for its first 16 colours.
                    let per = if self.camg.unwrap_or(0) & CAMG_LACE != 0 { 2 } else { 1 };
                    for (y, row) in values.chunks_exact(width).enumerate() {
                        let mut palette = self.palette();
                        let line = &sham[(y / per).min(sham.len() - 1)];
                        if palette.len() < 16 {
                            palette.resize(16, [0, 0, 0]);
                        }
                        palette[..16].copy_from_slice(line);
                        shade(row, &palette, self.mode(), width, |i, c| out[y * width + i] = c);
                    }
                } else {
                    shade(values, &self.palette(), self.mode(), width, |i, c| out[i] = c);
                }
                out
            }
        })
    }

    /// The palettes of a SHAM chunk (sliced HAM): 16 colours for each line, or each pair of lines when interlaced, as
    /// 4-bit levels in words of $0RGB. None when the file has no SHAM chunk or it holds no palette.
    pub fn sham_palettes(&self) -> Option<Vec<[Rgb; 16]>> {
        let data = &self.raw(b"SHAM")?.data;
        let list: Vec<[Rgb; 16]> = data
            .get(2..)?
            .as_chunks::<32>()
            .0
            .iter()
            .map(|palette| std::array::from_fn(|i| {
                let word = be16(palette, i * 2);
                [widen4((word >> 8 & 15) as u8), widen4((word >> 4 & 15) as u8), widen4((word & 15) as u8)]
            }))
            .collect();
        (!list.is_empty()).then_some(list)
    }

    /// A pixel's width for its height: from BMHD if it says, otherwise from the display mode.
    pub fn aspect(&self) -> f32 {
        let camg = self.camg.unwrap_or(0);
        let aspect = if self.header.x_aspect > 0 && self.header.y_aspect > 0 {
            f32::from(self.header.x_aspect) / f32::from(self.header.y_aspect)
        } else {
            let across: f32 = if camg & CAMG_SUPERHIRES != 0 {
                0.25
            } else if camg & CAMG_HIRES != 0 {
                0.5
            } else {
                1.0
            };
            if camg & CAMG_LACE != 0 { across * 2.0 } else { across }
        };
        // Real displays' aspect ratios are near 1:1, 1:2 or 2:1, a quarter at the most; anything else is a broken header.
        if (0.2..=5.0).contains(&aspect) { aspect } else { 1.0 }
    }

    /// The first chunk of this name that isn't one of the fields.
    pub fn raw(&self, id: &[u8; 4]) -> Option<&Chunk> {
        self.items.iter().find_map(|i| match i {
            Item::Raw(c) if &c.id == id => Some(c),
            _ => None,
        })
    }

    /// The ranges that cycle as the viewer plays them, and how many range chunks there were. See [`CycleRange`].
    pub fn cycling_ranges(&self) -> (Vec<CycleRange>, usize) {
        let (mut ranges, mut drng, mut chunks) = (Vec::new(), Vec::new(), 0);
        // Speed 16384 is 60 steps a second; bit 0 of the flags is on, bit 1 backwards.
        let crng = |rate: u16, flags: u16, low: u8, high: u8, ranges: &mut Vec<CycleRange>| {
            let rate = rate as i16;
            if flags & 1 != 0 && rate > 0 && high > low {
                ranges.push((low.into(), high.into(), f32::from(rate) * 60.0 / 16384.0, flags & 2 != 0));
            }
        };
        for item in &self.items {
            match item {
                Item::Crng(r) => {
                    chunks += 1;
                    crng(r.rate, r.flags, r.low, r.high, &mut ranges);
                }
                Item::Raw(c) if &c.id == b"CRNG" && c.data.len() >= 8 => {
                    chunks += 1;
                    crng(be16(&c.data, 2), be16(&c.data, 4), c.data[6], c.data[7], &mut ranges);
                }
                Item::Raw(c) if &c.id == b"DRNG" && c.data.len() >= 8 => {
                    chunks += 1;
                    crng(be16(&c.data, 2), be16(&c.data, 4), c.data[0], c.data[1], &mut drng);
                }
                // Graphicraft: a direction (0 off, 1 forward, -1 back), the range, and the time each step takes.
                Item::Raw(c) if &c.id == b"CCRT" && c.data.len() >= 12 => {
                    chunks += 1;
                    let d = &c.data;
                    let direction = be16(d, 0) as i16;
                    let delay = f64::from(be32(d, 4)) + f64::from(be32(d, 8)) / 1_000_000.0;
                    if direction != 0 && delay > 0.0 && d[3] > d[2] {
                        ranges.push((d[2].into(), d[3].into(), (1.0 / delay) as f32, direction < 0));
                    }
                }
                _ => {}
            }
        }
        if ranges.is_empty() {
            ranges = drng;
        }
        (ranges, chunks)
    }

    /// The palette's ranges, as Paint keeps them: DPaint's CRNG chunks, all of them, on or off; failing those,
    /// Graphicraft's CCRT, then DPaint IV's DRNG.
    pub fn palette_ranges(&self) -> Vec<Range> {
        let crng: Vec<Range> = self.items.iter().filter_map(|i| if let Item::Crng(r) = i { Some(r.range()) } else { None }).collect();
        if !crng.is_empty() {
            return crng;
        }
        let from_rate = |sps: f64| (sps * 16384.0 / 60.0).round().clamp(0.0, 32767.0) as u16;
        let ccrt: Vec<Range> = self
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Raw(c) if &c.id == b"CCRT" && c.data.len() >= 12 => {
                    let d = &c.data;
                    let direction = be16(d, 0) as i16;
                    let delay = f64::from(be32(d, 4)) + f64::from(be32(d, 8)) / 1_000_000.0;
                    Some(Range { low: d[2], high: d[3], rate: if delay > 0.0 { from_rate(1.0 / delay) } else { 0 }, reverse: direction < 0, active: direction != 0 })
                }
                _ => None,
            })
            .collect();
        if !ccrt.is_empty() {
            return ccrt;
        }
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Raw(c) if &c.id == b"DRNG" && c.data.len() >= 8 => Some(RawRange { pad: 0, rate: be16(&c.data, 2), flags: be16(&c.data, 4), low: c.data[0], high: c.data[1] }.range()),
                _ => None,
            })
            .collect()
    }

    /// The file's bytes. The chunks are in the order they were read, each known one made from its fields.
    pub fn write(&self) -> Vec<u8> {
        let mut inner = if self.chunky { b"PBM ".to_vec() } else { b"ILBM".to_vec() };
        let mut cmap = Vec::with_capacity(self.cmap.len() * 3);
        for c in &self.cmap {
            cmap.extend(c.map(|v| if self.shifted { (v >> 4) << 4 } else { v }));
        }
        for item in &self.items {
            match item {
                Item::Bmhd => chunk_bytes(&mut inner, b"BMHD", &self.header.bytes()),
                Item::Cmap => chunk_bytes(&mut inner, b"CMAP", &cmap),
                Item::Camg => chunk_bytes(&mut inner, b"CAMG", &self.camg.unwrap_or(0).to_be_bytes()),
                Item::Crng(r) => chunk_bytes(&mut inner, b"CRNG", &r.bytes()),
                Item::Grab => {
                    let (x, y) = self.grab.unwrap_or((0, 0));
                    let mut data = x.to_be_bytes().to_vec();
                    data.extend(y.to_be_bytes());
                    chunk_bytes(&mut inner, b"GRAB", &data);
                }
                Item::Body => chunk_bytes(&mut inner, b"BODY", &self.body()),
                Item::Raw(c) => chunk_bytes(&mut inner, &c.id, &c.data),
            }
        }
        let mut out = b"FORM".to_vec();
        out.extend((inner.len() as u32).to_be_bytes());
        out.extend(inner);
        out
    }

    /// The BODY: the pixels in planes (or bytes), row by row, packed if the header says.
    fn body(&self) -> Vec<u8> {
        let (width, height, planes) = (self.width(), self.height(), usize::from(self.header.planes));
        let packed = self.header.compression == 1;
        match &self.pixels {
            None => Vec::new(),
            Some(pixels) if self.chunky => {
                let Pixels::Indexed(values) = pixels else { return Vec::new() };
                let mut out = Vec::new();
                let mut row = vec![0u8; width + (width & 1)];
                for line in values.chunks(width) {
                    row[..width].copy_from_slice(line);
                    if packed {
                        crate::amiga_planar::pack_byterun1(&row, &mut out);
                    } else {
                        out.extend_from_slice(&row);
                    }
                }
                out
            }
            Some(Pixels::Indexed(values)) => planar_body(width, height, planes, &self.mask, packed, |i| u32::from(values[i])),
            Some(Pixels::Ham10(values)) => planar_body(width, height, planes, &self.mask, packed, |i| u32::from(values[i])),
            Some(Pixels::Deep(colours)) => planar_body(width, height, planes, &self.mask, packed, |i| {
                let c = colours[i];
                u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16
            }),
        }
    }

    /// A picture of palette indexes, as the Amiga converter makes one: BMHD, CMAP, CAMG and BODY. `aspect` is the
    /// pixel's shape as (across, down).
    pub fn indexed(width: usize, height: usize, planes: usize, palette: &[Rgb], values: Vec<u8>, camg: u32, aspect: (u8, u8), packed: bool) -> Ilbm {
        Ilbm {
            chunky: false,
            header: Header { width: width as u16, height: height as u16, left: 0, top: 0, planes: planes as u8, masking: 0, compression: u8::from(packed), pad: 0, transparent: 0, x_aspect: aspect.0, y_aspect: aspect.1, page_width: width as i16, page_height: height as i16 },
            cmap: palette.to_vec(),
            shifted: false,
            camg: Some(camg),
            grab: None,
            items: vec![Item::Bmhd, Item::Cmap, Item::Camg, Item::Body],
            pixels: Some(Pixels::Indexed(values)),
            mask: Vec::new(),
            short: false,
        }
    }

    /// The picture as a Paint page: the palette (the first 2^planes colours; the rest of a bigger CMAP is a colour set
    /// Paint keeps for writing back), its ranges, the transparent colour, and the pixels in one layer. HAM and deep
    /// pictures become colours; a mask plane becomes the layer's mask.
    pub fn to_page(&self) -> Result<Page, String> {
        let pixels = self.pixels.as_ref().ok_or(crate::i18n::tr("This IFF picture has no pixels (no BODY chunk); it may hold a palette or settings alone."))?;
        let (width, height) = (self.width(), self.height());
        let planes = if let Pixels::Ham10(_) = pixels { 10 } else { usize::from(self.header.planes).min(8) };
        let all = self.palette();
        let ham = self.is_ham();
        let wanted = if ham { 1usize << (planes - 2) } else if self.is_ehb() { 32 } else { 1 << planes };
        let mut base: Vec<Rgb> = all.iter().copied().take(wanted).collect();
        base.resize(wanted, [0, 0, 0]);
        let depth = if base.iter().flatten().all(|v| v % 17 == 0) { 4 } else { 8 };
        let kind = match pixels {
            Pixels::Deep(_) => Kind::TrueColour,
            Pixels::Ham10(_) => Kind::Ham10,
            // Sliced HAM has a palette a line, which a page can't hold: it is opened as the colours it shows.
            Pixels::Indexed(_) if self.sham_palettes().is_some() => Kind::TrueColour,
            Pixels::Indexed(_) if ham && planes == 6 => Kind::Ham6,
            Pixels::Indexed(_) if ham => Kind::Ham8,
            Pixels::Indexed(_) if self.is_ehb() => Kind::HalfBright,
            Pixels::Indexed(_) => Kind::Indexed,
        };
        let mut format = Format::custom(width, height, base.len());
        format.kind = kind;
        format.depth = depth;
        format.aspect = self.aspect();
        format.palette = base.clone();
        let transparent = (self.header.masking == 2 && usize::from(self.header.transparent) < base.len() * if kind == Kind::HalfBright { 2 } else { 1 }).then_some(self.header.transparent as u8);
        format.transparent = transparent.filter(|_| kind.uses_palette());
        let mut page = Page::new(format);
        page.palette = if kind == Kind::HalfBright { Palette::extra_halfbrite(base, depth) } else { Palette::new(base, depth) };
        page.palette.transparent = format_transparent(kind, transparent);
        page.palette.ranges = self.palette_ranges();
        let layer = &mut page.layers[0];
        layer.surface = match (pixels, kind) {
            (Pixels::Deep(c), _) => Surface::Rgb(c.clone()),
            (Pixels::Ham10(_), _) => Surface::Rgb(self.colours().unwrap_or_default()),
            (Pixels::Indexed(_), Kind::Ham6 | Kind::Ham8 | Kind::TrueColour) => Surface::Rgb(self.colours().unwrap_or_default()),
            (Pixels::Indexed(v), _) => Surface::Indexed(v.clone()),
        };
        layer.mask = if self.mask.len() == width * height { self.mask.clone() } else { vec![255; width * height] };
        // A HAM picture keeps the file's values, and its layer is what they show.
        match (pixels, kind) {
            (Pixels::Indexed(v), Kind::Ham6 | Kind::Ham8) => page.ham_load_values(super::page::wide(v)),
            (Pixels::Ham10(v), _) => page.ham_load_values(v.clone()),
            _ => false,
        };
        Ok(page)
    }

    /// An `Ilbm` for a page: its flattened picture and its palette, in the file `template` was read from (which
    /// supplies what a page has no place for: the order of the chunks, GRAB, DPPS and any chunk not known, the
    /// colour set beyond the palette, the display mode's other bits, the compression). Without a template, a plain
    /// file of BMHD, CMAP, CAMG and BODY.
    pub fn from_page(page: &Page, template: Option<&Ilbm>) -> Result<Ilbm, String> {
        let (width, height) = (page.width, page.height);
        if width == 0 || height == 0 || width > 0xFFFF || height > 0xFFFF {
            return Err(crate::i18n::tr("This picture is 0 pixels across or down.").into());
        }
        let flat = page.flatten();
        let kind = page.format.kind;
        let base_len = if kind == Kind::HalfBright { page.palette.colours.len() / 2 } else { page.palette.colours.len() };
        let (pixels, planes, base) = match kind {
            Kind::Indexed | Kind::HalfBright => {
                let planes = if kind == Kind::HalfBright { 6 } else { (usize::BITS - base_len.saturating_sub(1).leading_zeros()).clamp(1, 8) as usize };
                (Pixels::Indexed(flat.index.clone()), planes, page.palette.colours[..base_len].to_vec())
            }
            Kind::Ham6 | Kind::Ham8 => {
                let bits = if kind == Kind::Ham6 { 4 } else { 6 };
                // The values the picture keeps, exactly; a picture without any is encoded from its colours.
                let values = page.ham_values().map(|v| v.iter().map(|&v| v as u8).collect()).unwrap_or_else(|| ham_encode(&flat.rgb, width, &page.palette.colours, bits));
                (Pixels::Indexed(values), bits as usize + 2, page.palette.colours.clone())
            }
            Kind::Ham10 => (Pixels::Ham10(page.ham_values().unwrap_or_default()), 10, page.palette.colours.clone()),
            Kind::TrueColour => (Pixels::Deep(flat.rgb.clone()), 24, Vec::new()),
        };
        let chunky = template.is_some_and(|t| t.chunky) && planes == 8 && kind == Kind::Indexed;
        let clear = page.palette.transparent.filter(|_| kind.uses_palette());
        let see_through = !chunky && flat.alpha.iter().any(|&a| a < 255);
        let (masking, transparent) = match clear {
            Some(t) => (2, u16::from(t)),
            None if see_through => (1, template.map_or(0, |t| t.header.transparent)),
            None => (0, template.map_or(0, |t| t.header.transparent)),
        };
        let mask: Vec<u8> = if masking == 1 { flat.alpha.iter().map(|&a| if a >= 128 { 255 } else { 0 }).collect() } else { Vec::new() };

        // The pixel's shape: the template's if it still says the page's, otherwise worked out.
        let (x_aspect, y_aspect) = match template {
            Some(t) if t.header.x_aspect > 0 && t.header.y_aspect > 0 && (f32::from(t.header.x_aspect) / f32::from(t.header.y_aspect) / page.aspect - 1.0).abs() < 0.01 => (t.header.x_aspect, t.header.y_aspect),
            _ if page.aspect >= 1.0 => ((10.0 * page.aspect).round().min(255.0) as u8, 10),
            _ => (10, (10.0 / page.aspect.max(0.04)).round().min(255.0) as u8),
        };
        let header = Header {
            width: width as u16,
            height: height as u16,
            left: template.map_or(0, |t| t.header.left),
            top: template.map_or(0, |t| t.header.top),
            planes: planes as u8,
            masking,
            compression: template.map_or(1, |t| t.header.compression.min(1)),
            pad: template.map_or(0, |t| t.header.pad),
            transparent,
            x_aspect,
            y_aspect,
            page_width: template.map_or(width as i16, |t| t.header.page_width),
            page_height: template.map_or(height as i16, |t| t.header.page_height),
        };

        // The display mode: the template's bits, with the page's kind and, for a new file, its resolution.
        let mut camg = template.and_then(|t| t.camg).unwrap_or_else(|| {
            let mut c = 0;
            if width >= 1280 {
                c |= CAMG_HIRES | CAMG_SUPERHIRES;
            } else if width >= 640 {
                c |= CAMG_HIRES;
            }
            if height >= 400 {
                c |= CAMG_LACE;
            }
            c
        });
        camg &= !(CAMG_HAM | CAMG_EHB);
        match kind {
            Kind::HalfBright => camg |= CAMG_EHB,
            Kind::Ham6 | Kind::Ham8 | Kind::Ham10 => camg |= CAMG_HAM,
            _ => {}
        }

        // The colour set: the palette, then what the template's CMAP had beyond it, unless that was only the black a
        // short CMAP is padded with.
        let mut cmap = base;
        if let Some(t) = template {
            if t.cmap.len() > cmap.len() {
                cmap.extend_from_slice(&t.cmap[cmap.len()..]);
            } else if t.cmap.len() < cmap.len() && cmap[t.cmap.len()..].iter().all(|c| *c == [0, 0, 0]) {
                cmap.truncate(t.cmap.len());
            }
        }
        let ranges_kept = template.is_some_and(|t| t.palette_ranges() == page.palette.ranges);
        let ranges: Vec<Item> = page
            .palette
            .ranges
            .iter()
            .map(|r| Item::Crng(RawRange { pad: 0, rate: r.rate, flags: u16::from(r.active) | u16::from(r.reverse) << 1, low: r.low, high: r.high }))
            .collect();

        let mut items = Vec::new();
        if let Some(t) = template {
            let mut put_ranges = !ranges_kept;
            for item in &t.items {
                match item {
                    Item::Crng(_) if !ranges_kept => {
                        if put_ranges {
                            items.extend(ranges.clone());
                            put_ranges = false;
                        }
                    }
                    Item::Raw(c) if !ranges_kept && matches!(&c.id, b"CCRT" | b"DRNG") => {}
                    // A page has one palette, so a file's palette for each line would no longer fit its pixels.
                    Item::Raw(c) if &c.id == b"SHAM" => {}
                    Item::Cmap if cmap.is_empty() => {}
                    Item::Grab if t.grab.is_none() => {}
                    other => items.push(other.clone()),
                }
            }
            if put_ranges {
                let at = items.iter().position(|i| matches!(i, Item::Body)).unwrap_or(items.len());
                items.splice(at..at, ranges);
            }
            if !items.contains(&Item::Bmhd) {
                items.insert(0, Item::Bmhd);
            }
            if !cmap.is_empty() && !items.contains(&Item::Cmap) {
                let at = items.iter().position(|i| matches!(i, Item::Bmhd)).map_or(0, |p| p + 1);
                items.insert(at, Item::Cmap);
            }
            if camg != 0 && !items.contains(&Item::Camg) {
                let at = items.iter().position(|i| matches!(i, Item::Cmap | Item::Bmhd)).map_or(0, |p| p + 1);
                items.insert(at, Item::Camg);
            }
            if !items.contains(&Item::Body) {
                items.push(Item::Body);
            }
        } else {
            items.push(Item::Bmhd);
            if !cmap.is_empty() {
                items.push(Item::Cmap);
            }
            items.push(Item::Camg);
            items.extend(ranges);
            items.push(Item::Body);
        }
        Ok(Ilbm {
            chunky,
            header,
            shifted: template.is_some_and(|t| t.shifted) && !cmap.is_empty(),
            cmap,
            camg: Some(camg),
            grab: template.and_then(|t| t.grab),
            items,
            pixels: Some(pixels),
            mask,
            short: false,
        })
    }
}

/// A page's transparent colour: only a palette picture has one.
fn format_transparent(kind: Kind, transparent: Option<u8>) -> Option<u8> {
    transparent.filter(|_| kind.uses_palette())
}

/// A page as the bytes of an ILBM file (see [`Ilbm::from_page`]).
pub fn write_page(page: &Page, template: Option<&Ilbm>) -> Result<Vec<u8>, String> {
    Ok(Ilbm::from_page(page, template)?.write())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        chunk_bytes(&mut out, id, data);
        out
    }

    pub(super) fn form(kind: &[u8; 4], chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = kind.iter().copied().chain(chunks.iter().flatten().copied()).collect();
        let mut out = b"FORM".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    fn bmhd(width: u16, height: u16, planes: u8, masking: u8, compression: u8, transparent: u16) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        data.extend([0, 3, 0, 4, planes, masking, compression, 0]);
        data.extend(transparent.to_be_bytes());
        data.extend([10, 11]);
        data.extend(320i16.to_be_bytes());
        data.extend(200i16.to_be_bytes());
        chunk(b"BMHD", &data)
    }

    fn crng(rate: u16, flags: u16, low: u8, high: u8) -> Vec<u8> {
        let mut d = vec![0, 7];
        d.extend(rate.to_be_bytes());
        d.extend(flags.to_be_bytes());
        d.extend([low, high]);
        chunk(b"CRNG", &d)
    }

    /// 16 pixels wide, 3 rows, 3 planes, with every kind of chunk: the same bytes must come back out.
    fn busy() -> Vec<u8> {
        let palette: Vec<u8> = (0..8u8).flat_map(|i| [i * 30, 255 - i * 30, i * 7 + 1]).collect();
        let values: Vec<u8> = (0..48).map(|i| (i * 5 % 8) as u8).collect();
        let body = planar_body(16, 3, 3, &[], true, |i| u32::from(values[i]));
        let mut chunks = vec![bmhd(16, 3, 3, 0, 1, 5), chunk(b"CMAP", &palette), chunk(b"CAMG", &0x11004u32.to_be_bytes()), crng(16384, 1, 2, 5), chunk(b"GRAB", &[0, 70, 0, 34]), chunk(b"DPPS", &[1; 110]), crng(2730, 61083, 1, 3), chunk(b"ANNO", b"odd length!"), chunk(b"BODY", &body)];
        chunks.push(chunk(b"XTRA", &[9, 8, 7]));
        form(b"ILBM", &chunks)
    }

    #[test]
    fn every_chunk_comes_back_as_it_was() {
        let file = busy();
        let ilbm = Ilbm::read(&file).unwrap();
        assert_eq!(ilbm.write(), file, "same bytes, unknown chunks and odd flag bits too");
        assert_eq!((ilbm.header.left, ilbm.header.top, ilbm.header.page_width), (3, 4, 320), "the header's other fields are kept");
        assert_eq!(ilbm.grab, Some((70, 34)));
        assert_eq!(ilbm.raw(b"DPPS").unwrap().data, vec![1; 110]);
        assert_eq!(ilbm.camg, Some(0x11004));
        assert!(matches!(&ilbm.items[3], Item::Crng(r) if r.flags == 1 && r.pad == 7));
    }

    #[test]
    fn a_file_makes_a_page_and_a_page_makes_the_same_file() {
        let file = busy();
        let ilbm = Ilbm::read(&file).unwrap();
        let page = ilbm.to_page().unwrap();
        assert_eq!((page.width, page.height), (16, 3));
        assert_eq!(page.palette.len(), 8);
        assert_eq!(page.palette.colours[1], [30, 225, 8]);
        assert_eq!(page.palette.ranges.len(), 2);
        assert!(page.palette.ranges[0].active && !page.palette.ranges[0].reverse);
        assert!(page.palette.ranges[1].reverse, "bit 1 of 61083 is on");
        assert_eq!(page.palette.ranges[1].rate, 2730);
        assert_eq!(page.flatten().index[7], ilbm.pixels.as_ref().map(|p| if let Pixels::Indexed(v) = p { v[7] } else { 0 }).unwrap());
        let again = Ilbm::from_page(&page, Some(&ilbm)).unwrap();
        assert_eq!(again.write(), file);
    }

    #[test]
    fn changed_ranges_and_pixels_are_written_new_and_the_rest_kept() {
        let ilbm = Ilbm::read(&busy()).unwrap();
        let mut page = ilbm.to_page().unwrap();
        page.palette.ranges.truncate(1);
        page.palette.ranges[0].reverse = true;
        page.add_layer("top");
        page.begin_stroke("dot");
        page.plot(0, 0, super::super::page::Ink::Index(6));
        page.end_stroke();
        let back = Ilbm::read(&Ilbm::from_page(&page, Some(&ilbm)).unwrap().write()).unwrap();
        assert_eq!(back.palette_ranges().len(), 1);
        assert!(back.palette_ranges()[0].reverse);
        assert_eq!(back.grab, Some((70, 34)));
        assert!(back.raw(b"XTRA").is_some() && back.raw(b"DPPS").is_some());
        let Some(Pixels::Indexed(v)) = back.pixels else { panic!("indexed") };
        assert_eq!(v[0], 6, "the flattened layers are what is written");
    }

    #[test]
    fn a_new_page_is_written_and_read_back() {
        let mut page = Page::new(Format::custom(33, 5, 16));
        page.begin_stroke("x");
        page.plot(32, 4, super::super::page::Ink::Index(9));
        page.end_stroke();
        let bytes = write_page(&page, None).unwrap();
        let ilbm = Ilbm::read(&bytes).unwrap();
        assert_eq!((ilbm.header.planes, ilbm.header.compression), (4, 1));
        assert_eq!(ilbm.cmap.len(), 16);
        let back = ilbm.to_page().unwrap();
        assert_eq!(back.flatten().index, page.flatten().index);
        assert_eq!(back.palette.colours, page.palette.colours);
    }

    #[test]
    fn the_old_4_bit_palette_is_widened_and_written_back_shifted() {
        let file = form(b"ILBM", &[bmhd(16, 1, 1, 0, 0, 0), chunk(b"CMAP", &[0, 0, 0, 0xF0, 0x80, 0x10]), chunk(b"BODY", &[0x80, 0])]);
        let ilbm = Ilbm::read(&file).unwrap();
        assert!(ilbm.shifted);
        assert_eq!(ilbm.cmap[1], [0xFF, 0x88, 0x11]);
        assert_eq!(ilbm.write(), file);
    }

    #[test]
    fn a_colour_set_beyond_the_planes_is_kept_not_used() {
        let mut cmap: Vec<u8> = (0..256u32).flat_map(|i| [i as u8, (i * 3) as u8, 7]).collect();
        cmap[0] = 1;
        let file = form(b"ILBM", &[bmhd(16, 1, 2, 0, 0, 0), chunk(b"CMAP", &cmap), chunk(b"BODY", &[0x40, 0, 0x80, 0])]);
        let ilbm = Ilbm::read(&file).unwrap();
        let page = ilbm.to_page().unwrap();
        assert_eq!(page.palette.len(), 4);
        assert_eq!(Ilbm::from_page(&page, Some(&ilbm)).unwrap().write(), file);
    }

    #[test]
    fn a_mask_plane_becomes_the_layers_mask_and_is_written_back() {
        // 16 wide, 2 rows, 1 plane and a mask, uncompressed: row 0 has pixel 0 solid, row 1 has none.
        let body = [0x80, 0, 0x80, 0, 0, 0, 0, 0];
        let file = form(b"ILBM", &[bmhd(16, 2, 1, 1, 0, 0), chunk(b"CMAP", &[0, 0, 0, 255, 255, 255]), chunk(b"BODY", &body)]);
        let ilbm = Ilbm::read(&file).unwrap();
        assert_eq!(ilbm.mask[0], 255);
        assert_eq!(ilbm.mask[1], 0);
        let page = ilbm.to_page().unwrap();
        assert_eq!(page.layers[0].mask[0], 255);
        assert_eq!(page.layers[0].mask[17], 0);
        assert_eq!(page.flatten().alpha[1], 0);
        assert_eq!(Ilbm::from_page(&page, Some(&ilbm)).unwrap().write(), file);
    }

    #[test]
    fn a_transparent_colour_goes_into_the_palette_only_when_masking_says_so() {
        let body = chunk(b"BODY", &[0, 0, 0, 0]);
        let cmap = chunk(b"CMAP", &[0, 0, 0, 255, 255, 255]);
        let brush = Ilbm::read(&form(b"ILBM", &[bmhd(16, 1, 1, 2, 0, 1), cmap.clone(), chunk(b"GRAB", &[0, 3, 0, 4]), body.clone()])).unwrap();
        assert_eq!(brush.to_page().unwrap().palette.transparent, Some(1));
        let picture = Ilbm::read(&form(b"ILBM", &[bmhd(16, 1, 1, 0, 0, 1), cmap, body])).unwrap();
        let page = picture.to_page().unwrap();
        assert_eq!(page.palette.transparent, None, "trans=1 with masking 0 is ignored");
        assert_eq!(Ilbm::from_page(&page, Some(&picture)).unwrap().header.transparent, 1, "but kept");
    }

    #[test]
    fn a_palette_file_has_no_pixels() {
        let mut data = vec![0u8; 20];
        data[14] = 10;
        let file = form(b"ILBM", &[chunk(b"BMHD", &data), chunk(b"CMAP", &[1, 2, 3, 4, 5, 6]), chunk(b"CAMG", &0x11000u32.to_be_bytes())]);
        let ilbm = Ilbm::read(&file).unwrap();
        assert!(ilbm.pixels.is_none());
        assert_eq!(ilbm.cmap.len(), 2);
        assert!(ilbm.to_page().is_err());
        assert_eq!(ilbm.write(), file);
    }

    #[test]
    fn ehb_keeps_32_colours_and_half_brights() {
        let mut cmap = vec![0u8; 96];
        cmap[3..6].copy_from_slice(&[200, 100, 50]);
        let values: Vec<u8> = (0..16).map(|i| if i % 2 == 0 { 33 } else { 1 }).collect();
        let body = planar_body(16, 1, 6, &[], false, |i| u32::from(values[i]));
        let file = form(b"ILBM", &[bmhd(16, 1, 6, 0, 0, 0), chunk(b"CMAP", &cmap), chunk(b"CAMG", &CAMG_EHB.to_be_bytes()), chunk(b"BODY", &body)]);
        let ilbm = Ilbm::read(&file).unwrap();
        let page = ilbm.to_page().unwrap();
        assert_eq!(page.format.kind, Kind::HalfBright);
        assert_eq!(page.palette.len(), 64);
        assert_eq!(page.flatten().rgb[0], [100, 50, 25]);
        assert_eq!(page.flatten().index[0], 33);
        assert_eq!(Ilbm::from_page(&page, Some(&ilbm)).unwrap().write(), file);
    }

    #[test]
    fn ham_decodes_and_encodes_without_change() {
        for (planes, bits) in [(6u8, 4u32), (8, 6)] {
            let mut palette = vec![0u8; (1 << bits) * 3];
            for (i, p) in palette.iter_mut().enumerate() {
                *p = ((i * 37) % 256) as u8 & if bits == 4 { 0xF0 } else { 0xFF };
            }
            // Widen the 4-bit levels as the Amiga does.
            if bits == 4 {
                for p in &mut palette {
                    *p |= *p >> 4;
                }
            }
            // Every control and many data values.
            let values: Vec<u8> = (0..64u32).map(|i| ((((i * 7) % 4) << bits) | ((i * 11) % (1 << bits))) as u8).collect();
            let body = planar_body(16, 4, planes as usize, &[], true, |i| u32::from(values[i]));
            let file = form(b"ILBM", &[bmhd(16, 4, planes, 0, 1, 0), chunk(b"CMAP", &palette), chunk(b"CAMG", &CAMG_HAM.to_be_bytes()), chunk(b"BODY", &body)]);
            let ilbm = Ilbm::read(&file).unwrap();
            assert_eq!(ilbm.write(), file);
            let page = ilbm.to_page().unwrap();
            assert_eq!(page.format.kind, if bits == 4 { Kind::Ham6 } else { Kind::Ham8 });
            let seen = page.flatten().rgb;
            // The picture, encoded again, shows the same colours, and encoding that again changes nothing.
            let encoded = ham_encode(&seen, 16, &page.palette.colours, bits);
            let mut decoded = vec![[0u8; 3]; 64];
            shade(&encoded, &ilbm.palette(), ilbm.mode(), 16, |i, c| decoded[i] = c);
            assert_eq!(decoded, seen, "planes {planes}");
            assert_eq!(ham_encode(&decoded, 16, &page.palette.colours, bits), encoded);
            // Through a page, too.
            let back = Ilbm::read(&Ilbm::from_page(&page, Some(&ilbm)).unwrap().write()).unwrap();
            assert_eq!(back.colours().unwrap(), seen);
        }
    }

    #[test]
    fn ham_encoding_of_other_pictures_is_near() {
        let palette: Vec<Rgb> = (0..16).map(|i| [i as u8 * 17; 3]).collect();
        let picture: Vec<Rgb> = (0..32).map(|i| [(i * 8) as u8, 255 - (i * 8) as u8, 100]).collect();
        let encoded = ham_encode(&picture, 32, &palette, 4);
        let mut out = vec![[0u8; 3]; 32];
        shade(&encoded, &palette, Mode::Ham(4), 32, |i, c| out[i] = c);
        for (a, b) in picture.iter().zip(&out).skip(2) {
            assert!(a.iter().zip(b).all(|(&p, &q)| p.abs_diff(q) < 40), "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_pbm_and_a_deep_picture_are_read_and_written() {
        let pbm = form(b"PBM ", &[bmhd(3, 2, 8, 0, 1, 0), chunk(b"CMAP", &[0, 0, 0, 9, 9, 9, 7, 7, 7]), chunk(b"BODY", &[3, 1, 2, 0, 0, 3, 2, 1, 1, 0])]);
        let ilbm = Ilbm::read(&pbm).unwrap();
        assert!(ilbm.chunky);
        let page = ilbm.to_page().unwrap();
        assert_eq!(page.flatten().index, vec![1, 2, 0, 2, 1, 1]);
        let back = Ilbm::from_page(&page, Some(&ilbm)).unwrap().write();
        assert_eq!(&back[8..12], b"PBM ");
        assert_eq!(Ilbm::read(&back).unwrap().pixels, ilbm.pixels);

        let colours: Vec<Rgb> = (0..32).map(|i| [i as u8, 255 - i as u8, (i * 3) as u8]).collect();
        let deep = Ilbm { chunky: false, header: Header { width: 16, height: 2, planes: 24, compression: 1, ..ilbm.header.clone() }, cmap: Vec::new(), shifted: false, camg: None, grab: None, items: vec![Item::Bmhd, Item::Body], pixels: Some(Pixels::Deep(colours.clone())), mask: Vec::new(), short: false };
        let read = Ilbm::read(&deep.write()).unwrap();
        assert_eq!(read.pixels, Some(Pixels::Deep(colours.clone())));
        let page = read.to_page().unwrap();
        assert_eq!(page.format.kind, Kind::TrueColour);
        assert_eq!(page.flatten().rgb, colours);
        assert_eq!(Ilbm::read(&write_page(&page, None).unwrap()).unwrap().pixels, Some(Pixels::Deep(colours)));
    }

    #[test]
    fn the_display_mode_is_kept_and_a_new_one_is_worked_out() {
        let page = Page::new(Format::custom(640, 512, 16));
        let camg = Ilbm::from_page(&page, None).unwrap().camg.unwrap();
        assert_eq!(camg, CAMG_HIRES | CAMG_LACE);
        let file = busy();
        let ilbm = Ilbm::read(&file).unwrap();
        assert_eq!(Ilbm::from_page(&ilbm.to_page().unwrap(), Some(&ilbm)).unwrap().camg, Some(0x11004));
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        assert!(Ilbm::read(b"FORM\0\0\0\x04ILBM").is_err());
        assert!(Ilbm::read(&form(b"ILBM", &[bmhd(16, 1, 1, 0, 2, 0), chunk(b"BODY", &[0, 0])])).is_err());
        assert!(Ilbm::read(&form(b"ILBM", &[bmhd(16, 1, 12, 0, 0, 0), chunk(b"BODY", &[0, 0])])).is_err());
    }

    // Tests on real files, which CI doesn't have: LIMONITER_ART_DISKS names the folder holding the unpacked art
    // disks (art1 and art2), LIMONITER_IFF_CORPUS a folder of IFF files. Both are skipped when not set.

    fn files_under(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                files_under(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    fn chunks_of(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        let mut out = Vec::new();
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let len = be32(bytes, at + 4) as usize;
            out.push(([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]], bytes[at + 8..(at + 8 + len).min(bytes.len())].to_vec()));
            at += 8 + len + (len & 1);
        }
        out
    }

    #[test]
    fn every_picture_and_brush_of_the_art_disks_comes_back() {
        let Some(root) = std::env::var_os("LIMONITER_ART_DISKS").map(std::path::PathBuf::from) else {
            eprintln!("LIMONITER_ART_DISKS isn't set: skipped");
            return;
        };
        let mut files = Vec::new();
        files_under(&root, &mut files);
        let (mut seen, mut same_body, mut pages) = (0, 0, 0);
        for path in files {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            if bytes.len() < 12 || &bytes[..4] != b"FORM" || &bytes[8..12] != b"ILBM" {
                continue;
            }
            seen += 1;
            let name = path.display().to_string();
            let ilbm = Ilbm::read(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            let written = ilbm.write();
            let (a, b) = (chunks_of(&bytes), chunks_of(&written));
            assert_eq!(a.iter().map(|c| c.0).collect::<Vec<_>>(), b.iter().map(|c| c.0).collect::<Vec<_>>(), "{name}: the chunks");
            for (x, y) in a.iter().zip(&b) {
                if &x.0 == b"BODY" {
                    same_body += usize::from(x.1 == y.1);
                } else {
                    assert_eq!(x.1, y.1, "{name}: {}", String::from_utf8_lossy(&x.0));
                }
            }
            let again = Ilbm::read(&written).unwrap();
            assert_eq!(again.pixels, ilbm.pixels, "{name}: pixels");
            assert_eq!(again.mask, ilbm.mask, "{name}: mask");
            if ilbm.pixels.is_some() {
                // Through a page and back: the same pixels, palette, ranges and every chunk but the body.
                let page = ilbm.to_page().unwrap();
                let back = Ilbm::read(&Ilbm::from_page(&page, Some(&ilbm)).unwrap().write()).unwrap();
                assert_eq!(back.colours(), ilbm.colours(), "{name}: page pixels");
                assert_eq!(back.palette_ranges(), ilbm.palette_ranges(), "{name}: ranges");
                if !ilbm.is_ham() {
                    assert_eq!(back.pixels, ilbm.pixels, "{name}: page indexes");
                }
                for (x, y) in a.iter().zip(chunks_of(&Ilbm::from_page(&page, Some(&ilbm)).unwrap().write())) {
                    if &x.0 != b"BODY" && !(ilbm.is_ham() && &x.0 == b"CMAP") {
                        assert_eq!(x.1, y.1, "{name}: through a page, {}", String::from_utf8_lossy(&x.0));
                    }
                }
                pages += 1;
            }
        }
        eprintln!("{seen} ILBM files, {same_body} with the very same BODY bytes, {pages} through a page");
        assert!(seen > 0, "no ILBM files under {}", root.display());
    }

    #[test]
    fn ilbmtoppm_agrees_with_what_paint_writes() {
        let tool = |name: &str| std::env::var_os("LIMONITER_NETPBM").map_or_else(|| std::path::PathBuf::from(name), |d| std::path::PathBuf::from(d).join(name));
        if crate::platform::command(tool("ilbmtoppm")).arg("-version").output().is_err() {
            eprintln!("Netpbm isn't installed: skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("limoniter-paint-ilbm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut indexed = Page::new(Format::custom(37, 11, 32));
        indexed.begin_stroke("x");
        for y in 0..11 {
            for x in 0..37 {
                indexed.plot(x, y, super::super::page::Ink::Index(((x * 3 + y * 5) % 32) as u8));
            }
        }
        indexed.end_stroke();
        indexed.palette.depth = 8;
        for (i, c) in indexed.palette.colours.iter_mut().enumerate() {
            *c = [(i * 8) as u8, (255 - i * 8) as u8, (i * 5) as u8];
        }
        // (HAM isn't compared: ilbmtoppm 10 starts rows and widens levels its own way.)
        for (name, page) in [("indexed", indexed)] {
            let bytes = write_page(&page, None).unwrap();
            let path = dir.join(format!("{name}.iff"));
            std::fs::write(&path, &bytes).unwrap();
            let out = crate::platform::command(tool("ilbmtoppm")).arg(&path).output().unwrap();
            assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
            // P6, then width and height, then 255, then the pixels.
            let mut fields = 0;
            let mut at = 2;
            while fields < 3 {
                while out.stdout[at].is_ascii_whitespace() {
                    at += 1;
                }
                while !out.stdout[at].is_ascii_whitespace() {
                    at += 1;
                }
                fields += 1;
            }
            let pixels: Vec<Rgb> = out.stdout[at + 1..].as_chunks::<3>().0.to_vec();
            // What Paint's own reader says it wrote, which is also what Limoniter's page shows.
            let ours = Ilbm::read(&bytes).unwrap().to_page().unwrap().flatten().rgb;
            assert_eq!(pixels, ours, "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
