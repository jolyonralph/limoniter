//! Aseprite (`.ase`, `.aseprite`) pictures in Paint: the first frame's cels become layers, with the layers' names,
//! opacity and visibility, in colours or from the file's palette (Indexed pictures), zlib-packed, raw and linked cels.
//!
//! The other frames are read (a linked cel may point at one) but only the first is opened: animation is for a
//! later version of Paint.
//!
//! The file is little-endian: a 128-byte header, then frames of chunks. The chunks that matter here are the layers
//! (0x2004), the cels (0x2005: a layer's pixels in one frame, and where they sit) and the palette (0x2019, and the
//! old ones, 0x0004 and 0x0011).

use super::files::{self, Raw};
use super::page::{Blend, Page};
use super::palette::Rgb;
use crate::i18n::tr;

pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && bytes[4..6] == [0xE0, 0xA5]
}

fn le16(b: &[u8], at: usize) -> usize {
    b.get(at..at + 2).map_or(0, |v| usize::from(u16::from_le_bytes([v[0], v[1]])))
}

fn le32(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize)
}

fn short(b: &[u8], at: usize) -> i32 {
    b.get(at..at + 2).map_or(0, |v| i32::from(i16::from_le_bytes([v[0], v[1]])))
}

/// Aseprite's blend mode number as one of Paint's; the ones Paint has no name for are drawn Normal.
fn blend_of(mode: usize) -> Blend {
    match mode {
        1 => Blend::Multiply,
        2 => Blend::Screen,
        3 => Blend::Overlay,
        4 => Blend::Darken,
        5 => Blend::Lighten,
        10 => Blend::Difference,
        16 => Blend::Add,
        _ => Blend::Normal,
    }
}

struct LayerInfo {
    name: String,
    visible: bool,
    opacity: u8,
    blend: Blend,
    group: bool,
    level: usize,
}

struct Cel {
    x: i32,
    y: i32,
    opacity: u8,
    width: usize,
    height: usize,
    /// Colours with alpha, or for Indexed pictures the palette indexes with the alpha made from the transparent one.
    pixels: Vec<u8>,
}

/// A cel's raw pixels as colours with alpha (RGBA, grey and alpha, or indexes through the palette), and the indexes
/// themselves for an Indexed picture.
fn to_rgba(depth: usize, data: &[u8], n: usize, palette: &[[u8; 4]], transparent: usize) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut out = Vec::with_capacity(n * 4);
    let mut index = None;
    match depth {
        32 => out.extend_from_slice(&data[..(n * 4).min(data.len())]),
        16 => data.as_chunks::<2>().0.iter().take(n).for_each(|p| out.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
        _ => {
            let mut keep = Vec::with_capacity(n);
            for &i in data.iter().take(n) {
                let c = palette.get(usize::from(i)).copied().unwrap_or([0, 0, 0, 255]);
                out.extend_from_slice(&[c[0], c[1], c[2], if usize::from(i) == transparent { 0 } else { c[3] }]);
                keep.push(i);
            }
            index = Some(keep);
        }
    }
    out.resize(n * 4, 0);
    (out, index)
}

/// The first frame of an Aseprite file as a page.
pub fn load(bytes: &[u8]) -> Result<Page, String> {
    if !looks_like(bytes) {
        return Err(tr("This isn't an Aseprite picture.").to_string());
    }
    let (frames, width, height, depth) = (le16(bytes, 6), le16(bytes, 8), le16(bytes, 10), le16(bytes, 12));
    let transparent = usize::from(bytes[28]);
    if !matches!(depth, 8 | 16 | 32) || width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(tr("This Aseprite picture's size or colour depth isn't one Paint can use.").to_string());
    }
    let mut palette: Vec<[u8; 4]> = (0..256).map(|i| [i as u8, i as u8, i as u8, 255]).collect();
    let mut layers: Vec<LayerInfo> = Vec::new();
    // Cels by (frame, layer); a linked one holds the frame it points to instead of pixels.
    let mut cels: std::collections::HashMap<(usize, usize), Result<Cel, usize>> = std::collections::HashMap::new();
    let mut at = 128;
    for frame in 0..frames {
        if bytes.get(at + 4..at + 6) != Some(&[0xFA, 0xF1]) {
            break;
        }
        let size = le32(bytes, at);
        let old = le16(bytes, at + 6);
        let new = le32(bytes, at + 12);
        let count = if new == 0 { old } else { new };
        let mut chunk_at = at + 16;
        for _ in 0..count {
            let chunk_size = le32(bytes, chunk_at);
            let kind = le16(bytes, chunk_at + 4);
            let Some(data) = bytes.get(chunk_at + 6..chunk_at + chunk_size.max(6)) else { break };
            match kind {
                0x2004 if data.len() >= 18 => {
                    let flags = le16(data, 0);
                    let name_len = le16(data, 16);
                    layers.push(LayerInfo {
                        name: data.get(18..18 + name_len).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default(),
                        visible: flags & 1 != 0,
                        opacity: data[12],
                        blend: blend_of(le16(data, 10)),
                        group: le16(data, 2) == 1,
                        level: le16(data, 4),
                    });
                }
                0x2005 if data.len() >= 16 => {
                    let layer = le16(data, 0);
                    let (x, y, opacity, kind) = (short(data, 2), short(data, 4), data[6], le16(data, 7));
                    let body = &data[16..];
                    match kind {
                        1 => {
                            cels.insert((frame, layer), Err(le16(body, 0)));
                        }
                        0 | 2 if body.len() >= 4 => {
                            let (w, h) = (le16(body, 0), le16(body, 2));
                            let bpp = depth / 8;
                            let raw = if kind == 0 { body[4..].to_vec() } else { miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&body[4..], w * h * bpp + 16).map_err(|_| tr("A cel in this Aseprite picture is packed in a way Limoniter can't read.").to_string())? };
                            if w * h > 64 * 1024 * 1024 || raw.len() < w * h * bpp {
                                return Err(tr("A cel in this Aseprite picture ends before it should.").to_string());
                            }
                            cels.insert((frame, layer), Ok(Cel { x, y, opacity, width: w, height: h, pixels: raw }));
                        }
                        _ => {}
                    }
                }
                0x2019 if data.len() >= 20 => {
                    let (first, last) = (le32(data, 4), le32(data, 8));
                    let mut p = 20;
                    for slot in palette.iter_mut().take(last.min(255) + 1).skip(first) {
                        let Some(entry) = data.get(p..p + 6) else { break };
                        *slot = [entry[2], entry[3], entry[4], entry[5]];
                        let named = le16(data, p) & 1 != 0;
                        p += 6;
                        if named {
                            p += 2 + le16(data, p);
                        }
                    }
                }
                0x0004 | 0x0011 => {
                    let six = kind == 0x0011;
                    let (mut i, mut p) = (0usize, 2usize);
                    for _ in 0..le16(data, 0) {
                        let (skip, n) = (usize::from(*data.get(p).unwrap_or(&0)), usize::from(*data.get(p + 1).unwrap_or(&0)));
                        p += 2;
                        i += skip;
                        for _ in 0..if n == 0 { 256 } else { n } {
                            let Some(c) = data.get(p..p + 3) else { break };
                            if i < 256 {
                                let level = |v: u8| if six { v << 2 | v >> 4 } else { v };
                                palette[i] = [level(c[0]), level(c[1]), level(c[2]), 255];
                            }
                            i += 1;
                            p += 3;
                        }
                    }
                }
                _ => {}
            }
            chunk_at += chunk_size.max(6);
        }
        at += size.max(16);
    }
    // The first frame's cels, a linked one taking the pixels of the cel it points to.
    let mut raws = Vec::new();
    for (n, layer) in layers.iter().enumerate() {
        if layer.group {
            continue;
        }
        let mut cel = cels.get(&(0, n));
        let mut hops = 0;
        while let Some(Err(frame)) = cel {
            cel = cels.get(&(*frame, n));
            hops += 1;
            if hops > frames {
                cel = None;
            }
        }
        let Some(Ok(cel)) = cel else { continue };
        // A layer shows only when every group above it does.
        let mut visible = layer.visible;
        let mut level = layer.level;
        for parent in layers[..n].iter().rev() {
            if level == 0 {
                break;
            }
            if parent.group && parent.level + 1 == level {
                visible &= parent.visible;
                level = parent.level;
            }
        }
        let (mut rgba, index) = to_rgba(depth, &cel.pixels, cel.width * cel.height, &palette, transparent);
        if cel.opacity < 255 {
            rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = (u32::from(p[3]) * u32::from(cel.opacity) / 255) as u8);
        }
        // The layer's opacity counts only when the file says it is valid (flag 1 of the header).
        let opacity = if le32(bytes, 14) & 1 != 0 { (u32::from(layer.opacity) * 100 / 255 + u32::from(layer.opacity) * 100 % 255 / 128) as u8 } else { 100 };
        raws.push(Raw { name: layer.name.clone(), visible, opacity, blend: layer.blend, offset: (cel.x, cel.y), width: cel.width, height: cel.height, rgba, index });
    }
    if raws.is_empty() {
        return Err(tr("This Aseprite picture has no layers with pixels in its first frame.").to_string());
    }
    let table: Option<Vec<Rgb>> = (depth == 8).then(|| palette.iter().map(|c| [c[0], c[1], c[2]]).collect());
    let mut page = files::build(width, height, raws, table, None)?;
    page.current = page.layers.len() - 1;
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chunk: its size, type and data.
    fn chunk(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut c = ((data.len() + 6) as u32).to_le_bytes().to_vec();
        c.extend(kind.to_le_bytes());
        c.extend(data);
        c
    }

    fn layer_chunk(name: &str, flags: u16, opacity: u8, blend: u16, kind: u16, level: u16) -> Vec<u8> {
        let mut d = flags.to_le_bytes().to_vec();
        d.extend(kind.to_le_bytes());
        d.extend(level.to_le_bytes());
        d.extend([0, 0, 0, 0]);
        d.extend(blend.to_le_bytes());
        d.extend([opacity, 0, 0, 0]);
        d.extend((name.len() as u16).to_le_bytes());
        d.extend(name.as_bytes());
        chunk(0x2004, &d)
    }

    fn cel_chunk(layer: u16, x: i16, y: i16, opacity: u8, kind: u16, body: &[u8]) -> Vec<u8> {
        let mut d = layer.to_le_bytes().to_vec();
        d.extend(x.to_le_bytes());
        d.extend(y.to_le_bytes());
        d.push(opacity);
        d.extend(kind.to_le_bytes());
        d.extend([0; 7]);
        d.extend(body);
        chunk(0x2005, &d)
    }

    fn frame(chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = chunks.concat();
        let mut f = ((body.len() + 16) as u32).to_le_bytes().to_vec();
        f.extend([0xFA, 0xF1]);
        f.extend((chunks.len() as u16).to_le_bytes());
        f.extend([100, 0, 0, 0]);
        f.extend((chunks.len() as u32).to_le_bytes());
        f.extend(body);
        f
    }

    fn file(width: u16, height: u16, depth: u16, frames: &[Vec<u8>]) -> Vec<u8> {
        let mut h = vec![0u8; 128];
        h[4..6].copy_from_slice(&[0xE0, 0xA5]);
        h[6..8].copy_from_slice(&(frames.len() as u16).to_le_bytes());
        h[8..10].copy_from_slice(&width.to_le_bytes());
        h[10..12].copy_from_slice(&height.to_le_bytes());
        h[12..14].copy_from_slice(&depth.to_le_bytes());
        h[14] = 1;
        let mut out = h;
        frames.iter().for_each(|f| out.extend(f));
        let n = out.len() as u32;
        out[..4].copy_from_slice(&n.to_le_bytes());
        out
    }

    fn zlib_cel(w: u16, h: u16, pixels: &[u8]) -> Vec<u8> {
        let mut body = w.to_le_bytes().to_vec();
        body.extend(h.to_le_bytes());
        body.extend(miniz_oxide::deflate::compress_to_vec_zlib(pixels, 6));
        body
    }

    #[test]
    fn rgba_cels_zlib_and_raw_become_layers_with_names_opacity_and_visibility() {
        let red: Vec<u8> = [255, 0, 0, 255].repeat(4);
        let mut raw = vec![2, 0, 2, 0];
        raw.extend([0, 0, 255, 255, 0, 0, 255, 128, 0, 0, 255, 255, 0, 0, 255, 255]);
        let f = frame(&[
            layer_chunk("Ground", 3, 255, 0, 0, 0),
            layer_chunk("Hidden", 2, 128, 1, 0, 0),
            cel_chunk(0, 0, 0, 255, 2, &zlib_cel(2, 2, &red)),
            cel_chunk(1, 1, 1, 255, 0, &raw),
        ]);
        let page = load(&file(4, 4, 32, &[f])).unwrap();
        assert_eq!((page.width, page.height, page.layers.len()), (4, 4, 2));
        assert_eq!(page.layers[0].props.name, "Ground");
        assert!(page.layers[0].props.visible && !page.layers[1].props.visible);
        assert_eq!((page.layers[1].props.opacity, page.layers[1].props.blend), (50, Blend::Multiply));
        assert_eq!(page.layers[0].alpha_at(1, 1), 255);
        assert_eq!(page.layers[0].alpha_at(2, 2), 0);
        assert_eq!(page.layers[1].alpha_at(1, 1), 255);
        assert_eq!(page.layers[1].alpha_at(2, 1), 128, "the cel sits at its place");
    }

    #[test]
    fn an_indexed_picture_has_the_files_palette_and_its_transparent_colour() {
        // The new size, then the first and last entries this chunk gives.
        let mut pal = 3u32.to_le_bytes().to_vec();
        pal.extend(0u32.to_le_bytes());
        pal.extend(2u32.to_le_bytes());
        pal.extend([0; 8]);
        // Three entries: black, red, green; flags 0, then r g b a.
        for c in [[0u8, 0, 0], [255, 0, 0], [0, 255, 0]] {
            pal.extend([0, 0, c[0], c[1], c[2], 255]);
        }
        let pixels = vec![1u8, 2, 0, 1];
        let f = frame(&[chunk(0x2019, &pal), layer_chunk("L", 3, 255, 0, 0, 0), cel_chunk(0, 0, 0, 255, 2, &zlib_cel(2, 2, &pixels))]);
        let page = load(&file(2, 2, 8, &[f])).unwrap();
        assert!(page.is_indexed());
        assert_eq!(&page.palette.colours[..3], &[[0, 0, 0], [255, 0, 0], [0, 255, 0]]);
        let flat = crate::paint::flatten::flatten(&page);
        assert_eq!(flat.index[..2], [1, 2]);
        assert_eq!(page.layers[0].alpha_at(0, 1), 0, "index 0 is the transparent one");
    }

    #[test]
    fn a_linked_cel_in_the_first_frame_takes_the_pixels_it_points_to() {
        let blue: Vec<u8> = [0, 0, 255, 255].to_vec();
        let first = frame(&[layer_chunk("A", 3, 255, 0, 0, 0), layer_chunk("B", 3, 255, 0, 0, 0), cel_chunk(0, 0, 0, 255, 1, &1u16.to_le_bytes())]);
        let second = frame(&[cel_chunk(0, 0, 0, 255, 2, &zlib_cel(1, 1, &blue))]);
        let page = load(&file(1, 1, 32, &[first, second])).unwrap();
        assert_eq!(page.layers.len(), 1, "layer B has no cel");
        assert_eq!(files::layer_rgba(&page, &page.layers[0]), blue);
    }

    #[test]
    fn groups_hide_their_children_and_are_not_layers_themselves() {
        let f = frame(&[layer_chunk("Group", 2, 255, 0, 1, 0), layer_chunk("Child", 3, 255, 0, 0, 1), cel_chunk(1, 0, 0, 255, 0, &[1, 0, 1, 0, 9, 9, 9, 255])]);
        let page = load(&file(1, 1, 32, &[f])).unwrap();
        assert_eq!(page.layers.len(), 1);
        assert_eq!(page.layers[0].props.name, "Child");
        assert!(!page.layers[0].props.visible);
    }

    #[test]
    fn what_is_not_aseprite_is_refused() {
        assert!(load(&[0u8; 200]).is_err());
        assert!(!looks_like(b"short"));
    }
}
