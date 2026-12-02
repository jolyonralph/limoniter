//! Photoshop (`.psd`) pictures in Paint: 8-bit RGB, grey and Indexed pictures opened with their layers (names,
//! opacity, whether they show, and the blend modes Paint has), raw or run-length packed; and RGB pictures saved,
//! every layer kept, with the merged picture after them for programs that don't read layers. A picture of one
//! layer in a palette is saved Indexed, with its palette.
//!
//! A PSD is big-endian throughout: a 26-byte header, the colour table (Indexed pictures), image resources, the layer
//! and mask section, and the merged image. A layer is a record (its rectangle, its channels' sizes, its blend mode,
//! opacity, flags and name) and then each channel's pixels, raw or packed a row at a time with PackBits.

use super::degas::pack_bits;
use super::files::{self, Raw};
use super::flatten;
use super::page::{Blend, Page};
use super::palette::Rgb;
use crate::i18n::{tf, tr};

const BLENDS: [(Blend, &[u8; 4]); 8] = [(Blend::Normal, b"norm"), (Blend::Multiply, b"mul "), (Blend::Screen, b"scrn"), (Blend::Overlay, b"over"), (Blend::Darken, b"dark"), (Blend::Lighten, b"lite"), (Blend::Add, b"lddg"), (Blend::Difference, b"diff")];

pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.len() >= 26 && &bytes[..4] == b"8BPS" && bytes[4..6] == [0, 1]
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.bytes.len()).ok_or_else(|| tr("This Photoshop file ends before it should: it's damaged or cut short.").to_string())?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
}

/// One channel's pixels (`rows` rows of `width`, 8 bits), from raw or packed data.
fn channel(r: &mut Reader, width: usize, rows: usize, depth: u16) -> Result<Vec<u8>, String> {
    if depth != 8 {
        return Err(tr("Only 8-bit Photoshop pictures can be opened.").to_string());
    }
    match r.u16()? {
        0 => Ok(r.take(width * rows)?.to_vec()),
        1 => {
            let counts: Vec<usize> = (0..rows).map(|_| r.u16().map(usize::from)).collect::<Result<_, _>>()?;
            let mut out = Vec::with_capacity(width * rows);
            for count in counts {
                let packed = r.take(count)?;
                let mut row = Vec::with_capacity(width);
                let mut i = 0;
                while i < packed.len() && row.len() < width {
                    let n = packed[i] as i8;
                    i += 1;
                    match n {
                        0..=127 => {
                            let end = (i + n as usize + 1).min(packed.len());
                            row.extend_from_slice(&packed[i..end]);
                            i = end;
                        }
                        -127..=-1 => {
                            if let Some(&b) = packed.get(i) {
                                row.extend(std::iter::repeat_n(b, (1 - i32::from(n)) as usize));
                            }
                            i += 1;
                        }
                        -128 => {}
                    }
                }
                row.resize(width, 0);
                out.extend(row);
            }
            Ok(out)
        }
        _ => Err(tr("This Photoshop picture is packed in a way Limoniter can't read.").to_string()),
    }
}

/// Colours with alpha from a picture's channels: (channel id, pixels). Indexed pictures look the first up in the table.
fn rgba_of(mode: u16, table: &[Rgb], channels: &[(i16, Vec<u8>)], n: usize) -> (Vec<u8>, Option<Vec<u8>>) {
    let get = |id: i16| channels.iter().find(|(i, _)| *i == id).map(|(_, v)| v);
    let alpha = get(-1);
    let mut rgba = Vec::with_capacity(n * 4);
    let mut index = None;
    match mode {
        2 => {
            let values = get(0);
            for i in 0..n {
                let v = values.map_or(0, |v| v[i]);
                let c = table.get(usize::from(v)).copied().unwrap_or([0, 0, 0]);
                rgba.extend_from_slice(&[c[0], c[1], c[2], alpha.map_or(255, |a| a[i])]);
            }
            index = values.cloned();
        }
        1 => {
            for i in 0..n {
                let g = get(0).map_or(0, |v| v[i]);
                rgba.extend_from_slice(&[g, g, g, alpha.map_or(255, |a| a[i])]);
            }
        }
        _ => {
            for i in 0..n {
                let c = |id| get(id).map_or(0, |v| v[i]);
                rgba.extend_from_slice(&[c(0), c(1), c(2), alpha.map_or(255, |a| a[i])]);
            }
        }
    }
    (rgba, index)
}

/// A layer's name: the Unicode one (a `luni` block) when it has one, else the Pascal string.
fn name_of(pascal: &[u8], extra: &[u8]) -> String {
    let mut at = 0;
    while at + 12 <= extra.len() {
        let size = u32::from_be_bytes([extra[at + 8], extra[at + 9], extra[at + 10], extra[at + 11]]) as usize;
        if &extra[at..at + 4] == b"8BIM" && &extra[at + 4..at + 8] == b"luni" && at + 16 <= extra.len() {
            let count = u32::from_be_bytes([extra[at + 12], extra[at + 13], extra[at + 14], extra[at + 15]]) as usize;
            let units: Vec<u16> = extra[at + 16..].as_chunks::<2>().0.iter().take(count).map(|c| u16::from_be_bytes(*c)).collect();
            let name = String::from_utf16_lossy(&units).trim_end_matches('\0').to_string();
            if !name.is_empty() {
                return name;
            }
        }
        at += 12 + size + (size & 1);
    }
    pascal.iter().map(|&b| b as char).collect()
}

/// A Photoshop picture as a page: its layers, or, with none, its merged picture.
pub fn load(bytes: &[u8]) -> Result<Page, String> {
    if !looks_like(bytes) {
        return Err(tr("This isn't a Photoshop picture.").to_string());
    }
    let mut r = Reader { bytes, at: 6 + 6 };
    let channels = r.u16()? as usize;
    let height = r.u32()? as usize;
    let width = r.u32()? as usize;
    let depth = r.u16()?;
    let mode = r.u16()?;
    if depth != 8 {
        return Err(tr("Only 8-bit Photoshop pictures can be opened.").to_string());
    }
    if !matches!(mode, 1..=3) {
        return Err(tf!("Only RGB, grey and Indexed Photoshop pictures can be opened, not colour mode {mode}."));
    }
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(tr("This picture's size isn't one Paint can use.").to_string());
    }
    let table_len = r.u32()? as usize;
    let table_bytes = r.take(table_len)?;
    let table: Vec<Rgb> = if mode == 2 && table_len >= 768 { (0..256).map(|i| [table_bytes[i], table_bytes[256 + i], table_bytes[512 + i]]).collect() } else { Vec::new() };
    let resources = r.u32()? as usize;
    r.take(resources)?;
    let section = r.u32()? as usize;
    let section_end = r.at + section;
    let mut raws: Vec<Raw> = Vec::new();
    if section > 0 {
        let info = r.u32()? as usize;
        let info_end = r.at + info;
        if info > 0 {
            let count = i32::from(r.i16()?).unsigned_abs() as usize;
            struct Record {
                rect: (i32, i32, i32, i32),
                channels: Vec<(i16, usize)>,
                blend: Blend,
                opacity: u8,
                visible: bool,
                name: String,
            }
            let mut records = Vec::new();
            for _ in 0..count {
                let (top, left, bottom, right) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
                let n = r.u16()? as usize;
                let mut chans = Vec::new();
                for _ in 0..n {
                    chans.push((r.i16()?, r.u32()? as usize));
                }
                r.take(4)?;
                let key = r.take(4)?;
                let blend = BLENDS.iter().find(|(_, k)| &k[..] == key).map_or(Blend::Normal, |(b, _)| *b);
                let opacity = r.u8()?;
                r.u8()?;
                let flags = r.u8()?;
                r.u8()?;
                let extra_len = r.u32()? as usize;
                let extra = r.take(extra_len)?;
                // The mask data, the blending ranges, then the name and the blocks after it.
                let mut e = Reader { bytes: extra, at: 0 };
                let mask = e.u32()? as usize;
                e.take(mask)?;
                let ranges = e.u32()? as usize;
                e.take(ranges)?;
                let name_len = e.u8()? as usize;
                let pascal = e.take(name_len)?;
                let used = 1 + name_len;
                e.take((4 - used % 4) % 4)?;
                let name = name_of(pascal, &extra[e.at.min(extra.len())..]);
                records.push(Record { rect: (left, top, right, bottom), channels: chans, blend, opacity, visible: flags & 2 == 0, name });
            }
            for record in records {
                let (left, top, right, bottom) = record.rect;
                let (w, h) = ((right - left).max(0) as usize, (bottom - top).max(0) as usize);
                let mut chans = Vec::new();
                for (id, size) in &record.channels {
                    let start = r.at;
                    if w > 0 && h > 0 {
                        chans.push((*id, channel(&mut r, w, h, depth)?));
                    }
                    r.at = start + size;
                }
                if w == 0 || h == 0 {
                    continue;
                }
                let (rgba, index) = rgba_of(mode, &table, &chans, w * h);
                raws.push(Raw { name: record.name, visible: record.visible, opacity: (u32::from(record.opacity) * 100 / 255 + u32::from(record.opacity) * 100 % 255 / 128) as u8, blend: record.blend, offset: (left, top), width: w, height: h, rgba, index });
            }
        }
        r.at = info_end.min(bytes.len());
    }
    r.at = section_end.min(bytes.len());
    if raws.is_empty() {
        // No layers: the merged picture, each channel in turn.
        let compression = r.u16()?;
        let mut chans = Vec::new();
        let n = channels.min(5);
        let counts: Vec<usize> = if compression == 1 { (0..n * height).map(|_| r.u16().map(usize::from)).collect::<Result<_, _>>()? } else { Vec::new() };
        for c in 0..n {
            let rows: Vec<u8> = if compression == 1 {
                let mut out = Vec::new();
                for row in 0..height {
                    let packed = r.take(counts[c * height + row])?;
                    let mut line = Vec::with_capacity(width);
                    let mut i = 0;
                    while i < packed.len() && line.len() < width {
                        let k = packed[i] as i8;
                        i += 1;
                        match k {
                            0..=127 => {
                                let end = (i + k as usize + 1).min(packed.len());
                                line.extend_from_slice(&packed[i..end]);
                                i = end;
                            }
                            -127..=-1 => {
                                if let Some(&b) = packed.get(i) {
                                    line.extend(std::iter::repeat_n(b, (1 - i32::from(k)) as usize));
                                }
                                i += 1;
                            }
                            -128 => {}
                        }
                    }
                    line.resize(width, 0);
                    out.extend(line);
                }
                out
            } else {
                r.take(width * height)?.to_vec()
            };
            // Channels are red, green, blue, then alpha; one channel is grey or the index.
            let id = if mode == 3 && c == 3 || mode != 3 && c == 1 { -1 } else { c as i16 };
            chans.push((id, rows));
        }
        let (rgba, index) = rgba_of(mode, &table, &chans, width * height);
        raws.push(Raw { name: tr("Background").into(), visible: true, opacity: 100, blend: Blend::Normal, offset: (0, 0), width, height, rgba, index });
    }
    let mut page = files::build(width, height, raws, (!table.is_empty()).then(|| table.clone()), None)?;
    page.current = page.layers.len() - 1;
    Ok(page)
}

fn push16(out: &mut Vec<u8>, v: u16) {
    out.extend(v.to_be_bytes());
}

fn push32(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_be_bytes());
}

/// One channel's pixels as raw (0) or packed (1) data: the compression word, and for packed the rows' sizes and rows.
fn channel_bytes(values: &[u8], width: usize, packed: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if !packed {
        push16(&mut out, 0);
        out.extend_from_slice(values);
        return out;
    }
    push16(&mut out, 1);
    let rows: Vec<Vec<u8>> = values.chunks(width.max(1)).map(|row| {
        let mut p = Vec::new();
        pack_bits(row, &mut p);
        p
    }).collect();
    for row in &rows {
        push16(&mut out, row.len() as u16);
    }
    rows.iter().for_each(|row| out.extend_from_slice(row));
    out
}

/// The picture as a Photoshop file: RGB with every layer, packed; or Indexed (no layers) for one layer in a palette.
pub fn psd_bytes(page: &Page) -> Result<Vec<u8>, String> {
    write(page, true)
}

fn write(page: &Page, packed: bool) -> Result<Vec<u8>, String> {
    let (width, height) = (page.width, page.height);
    if width > 30000 || height > 30000 {
        return Err(tr("This picture is too big for a Photoshop file.").to_string());
    }
    let flat = flatten::flatten(page);
    let one_solid_layer = page.layers.len() == 1 && page.layers[0].mask.iter().all(|&m| m == 255) && page.layers[0].props.offset == (0, 0) && page.layers[0].props.opacity == 100 && page.layers[0].props.visible;
    let indexed = page.is_indexed() && !page.ham_values_mode() && page.palette.len() <= 256 && one_solid_layer && !super::composite::is_composite(page);
    let mut out = b"8BPS".to_vec();
    push16(&mut out, 1);
    out.extend([0u8; 6]);
    let merged = flat.rgba(page.palette.transparent);
    let has_alpha = !indexed && flat.alpha.iter().any(|&a| a < 255);
    push16(&mut out, if indexed { 1 } else if has_alpha { 4 } else { 3 });
    push32(&mut out, height as u32);
    push32(&mut out, width as u32);
    push16(&mut out, 8);
    push16(&mut out, if indexed { 2 } else { 3 });
    if indexed {
        push32(&mut out, 768);
        for k in 0..3 {
            out.extend((0..256).map(|i| page.palette.colours.get(i).map_or(0, |c| c[k])));
        }
    } else {
        push32(&mut out, 0);
    }
    push32(&mut out, 0);
    // The layers.
    let mut info = Vec::new();
    if !indexed {
        let mut records = Vec::new();
        let mut data = Vec::new();
        for layer in &page.layers {
            let rgba = files::layer_rgba(page, layer);
            let plane = |k: usize| -> Vec<u8> { rgba.as_chunks::<4>().0.iter().map(|p| p[k]).collect() };
            let (left, top) = layer.props.offset;
            for v in [top, left, top + layer.height as i32, left + layer.width as i32] {
                records.extend(v.to_be_bytes());
            }
            push16(&mut records, 4);
            for (id, k) in [(0i16, 0usize), (1, 1), (2, 2), (-1, 3)] {
                let bytes = channel_bytes(&plane(k), layer.width, packed);
                records.extend(id.to_be_bytes());
                push32(&mut records, bytes.len() as u32);
                data.extend(bytes);
            }
            records.extend(b"8BIM");
            records.extend(BLENDS.iter().find(|(b, _)| *b == layer.props.blend).map_or(*b"norm", |(_, k)| **k));
            records.push((u32::from(layer.props.opacity) * 255 / 100 + u32::from(layer.props.opacity) * 255 % 100 / 50) as u8);
            records.push(0);
            records.push(if layer.props.visible { 0 } else { 2 });
            records.push(0);
            let mut extra = Vec::new();
            push32(&mut extra, 0);
            push32(&mut extra, 0);
            let latin: Vec<u8> = layer.props.name.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).take(255).collect();
            extra.push(latin.len() as u8);
            extra.extend(&latin);
            // The name's Pascal string is padded to a multiple of four bytes.
            extra.extend(vec![0u8; (4 - (1 + latin.len()) % 4) % 4]);
            let units: Vec<u16> = layer.props.name.encode_utf16().collect();
            extra.extend(b"8BIMluni");
            let mut block = (units.len() as u32).to_be_bytes().to_vec();
            units.iter().for_each(|u| block.extend(u.to_be_bytes()));
            if block.len() % 2 == 1 {
                block.push(0);
            }
            push32(&mut extra, block.len() as u32);
            extra.extend(block);
            push32(&mut records, extra.len() as u32);
            records.extend(extra);
        }
        // A negative count says the merged picture's first extra channel is its transparency.
        let count = page.layers.len() as i16;
        info.extend((if has_alpha { -count } else { count }).to_be_bytes());
        info.extend(records);
        info.extend(data);
        if info.len() % 2 == 1 {
            info.push(0);
        }
    }
    let mut section = Vec::new();
    push32(&mut section, info.len() as u32);
    section.extend(info);
    push32(&mut section, 0);
    if indexed {
        section.clear();
    }
    push32(&mut out, section.len() as u32);
    out.extend(section);
    // The merged picture: each channel in turn, one compression word for all.
    let planes: Vec<Vec<u8>> = if indexed {
        vec![flat.index.clone()]
    } else {
        (0..if has_alpha { 4 } else { 3 }).map(|k| merged.as_chunks::<4>().0.iter().map(|p| p[k]).collect()).collect()
    };
    if packed {
        push16(&mut out, 1);
        let rows: Vec<Vec<u8>> = planes
            .iter()
            .flat_map(|p| p.chunks(width.max(1)).map(|row| {
                let mut v = Vec::new();
                pack_bits(row, &mut v);
                v
            }))
            .collect();
        rows.iter().for_each(|row| push16(&mut out, row.len() as u16));
        rows.iter().for_each(|row| out.extend_from_slice(row));
    } else {
        push16(&mut out, 0);
        planes.iter().for_each(|p| out.extend_from_slice(p));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::page::{Layer, Props, Surface};

    fn true_colour() -> Page {
        let mut f = Format::custom(7, 5, 4);
        f.kind = crate::paint::format::Kind::TrueColour;
        let mut page = Page::new(f);
        page.layers[0].surface = Surface::Rgb((0..35).map(|i| [(i * 7) as u8, (i * 3) as u8, 200]).collect());
        let mut top = Layer::transparent(7, 5, false, "Sky \u{263A}");
        for i in 0..35 {
            if i % 3 != 0 {
                top.mask[i] = if i % 5 == 0 { 128 } else { 255 };
                top.surface = if let Surface::Rgb(mut v) = top.surface {
                    v[i] = [255, (i * 6) as u8, 0];
                    Surface::Rgb(v)
                } else {
                    unreachable!()
                };
            }
        }
        page.layers.push(top);
        page.set_props(1, Props { opacity: 40, blend: Blend::Multiply, visible: false, offset: (0, 0), ..Props::named("Sky \u{263A}") });
        page
    }

    fn same(a: &Page, b: &Page) {
        assert_eq!(a.layers.len(), b.layers.len());
        for (x, y) in a.layers.iter().zip(&b.layers) {
            assert_eq!(files::layer_rgba(a, x), files::layer_rgba(b, y));
            assert_eq!((&x.props.name, x.props.opacity, x.props.blend, x.props.visible), (&y.props.name, y.props.opacity, y.props.blend, y.props.visible));
        }
    }

    #[test]
    fn a_layered_rgb_picture_round_trips_packed_and_raw() {
        let page = true_colour();
        for packed in [true, false] {
            let bytes = write(&page, packed).unwrap();
            assert!(looks_like(&bytes));
            let back = load(&bytes).unwrap();
            assert_eq!((back.width, back.height), (7, 5));
            same(&page, &back);
        }
    }

    #[test]
    fn a_layer_that_sits_elsewhere_keeps_its_place() {
        let mut page = true_colour();
        page.layers[1].props.offset = (2, 1);
        let back = load(&psd_bytes(&page).unwrap()).unwrap();
        assert_eq!(back.layers[1].props.offset, (0, 0));
        // A layer that sticks out past the page is cut to it, and sits there from its own corner.
        assert_eq!(back.layers[1].alpha_at(2, 1), page.layers[1].alpha_at(2, 1));
    }

    #[test]
    fn one_layer_in_a_palette_is_saved_indexed_and_comes_back() {
        let mut f = Format::custom(6, 4, 5);
        f.palette = vec![[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255], [9, 8, 7]];
        let mut page = Page::new(f);
        page.layers[0].surface = Surface::Indexed((0..24).map(|i| (i % 5) as u8).collect());
        let bytes = psd_bytes(&page).unwrap();
        assert_eq!(u16::from_be_bytes([bytes[24], bytes[25]]), 2, "colour mode Indexed");
        let back = load(&bytes).unwrap();
        assert!(back.is_indexed());
        assert_eq!(&back.palette.colours[..5], &page.palette.colours[..]);
        assert_eq!(flatten::flatten(&back).index, flatten::flatten(&page).index);
        // Several layers of a palette picture are RGB layers, with their colours.
        let mut two = page.clone();
        two.add_layer("More");
        let back = load(&psd_bytes(&two).unwrap()).unwrap();
        assert_eq!(back.layers.len(), 2);
    }

    /// A 2 by 1 picture made by hand, flat, raw: the first pixel red, the second blue, no layers.
    fn by_hand(layered: bool) -> Vec<u8> {
        let mut b = b"8BPS".to_vec();
        b.extend([0, 1, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 2, 0, 8, 0, 3]);
        // No colour table, no image resources.
        b.extend([0, 0, 0, 0, 0, 0, 0, 0]);
        if !layered {
            b.extend([0, 0, 0, 0]);
        } else {
            // One layer called "A": rectangle 0,0 to 1,2 (top, left, bottom, right), raw R, G, B.
            let mut layer = Vec::new();
            layer.extend([0, 1]);
            layer.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2]);
            layer.extend([0, 3]);
            for id in [0u16, 1, 2] {
                layer.extend(id.to_be_bytes());
                layer.extend([0, 0, 0, 4]);
            }
            layer.extend(b"8BIMscrn");
            layer.extend([128, 0, 0, 0]);
            layer.extend([0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 1, b'A', 0, 0]);
            layer.extend([0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 255]);
            let mut section = (layer.len() as u32).to_be_bytes().to_vec();
            section.extend(layer);
            section.extend([0, 0, 0, 0]);
            b.extend((section.len() as u32).to_be_bytes());
            b.extend(section);
        }
        b.extend([0, 0, 255, 0, 0, 0, 0, 255]);
        b
    }

    #[test]
    fn a_raw_picture_made_by_hand_is_read_with_and_without_layers() {
        let flat_only = load(&by_hand(false)).unwrap();
        assert_eq!(flat_only.layers.len(), 1);
        assert_eq!(files::layer_rgba(&flat_only, &flat_only.layers[0]), vec![255, 0, 0, 255, 0, 0, 255, 255]);
        let layered = load(&by_hand(true)).unwrap();
        assert_eq!(layered.layers[0].props.name, "A");
        assert_eq!((layered.layers[0].props.opacity, layered.layers[0].props.blend), (50, Blend::Screen));
        assert_eq!(files::layer_rgba(&layered, &layered.layers[0]), vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn deep_and_other_modes_are_refused_with_a_reason() {
        let mut bytes = by_hand(false);
        bytes[22..24].copy_from_slice(&16u16.to_be_bytes());
        assert!(load(&bytes).is_err());
        let mut cmyk = by_hand(false);
        cmyk[24..26].copy_from_slice(&4u16.to_be_bytes());
        assert!(load(&cmyk).is_err());
        assert!(load(b"8BPS").is_err());
    }

    #[test]
    fn imagemagick_reads_what_paint_writes_when_it_is_installed() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let Some(tool) = ["magick", "convert"].into_iter().find_map(|n| std::env::split_paths(&path).map(|d| d.join(n)).find(|p| p.is_file())) else { return };
        let page = true_colour();
        let dir = std::env::temp_dir().join(format!("limoniter-psd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (psd, png) = (dir.join("a.psd"), dir.join("a.png"));
        std::fs::write(&psd, psd_bytes(&page).unwrap()).unwrap();
        let out = crate::platform::command(&tool).arg(format!("{}[0]", psd.display())).arg(&png).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let (w, h, rgba) = files::decode_rgba(&std::fs::read(&png).unwrap()).unwrap();
        assert_eq!((w, h), (7, 5));
        let flat = flatten::flatten(&page).rgba(None);
        assert_eq!(&rgba[..4], &flat[..4], "the merged picture's first pixel");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
