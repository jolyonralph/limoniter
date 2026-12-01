//! Icon files: Windows `.ico` (written and read) and macOS `.icns` (written), and the scaling that makes an icon's
//! smaller sizes from a larger picture. Pictures here are plain red, green, blue and alpha, row by row.

use super::files::{decode_rgba, rgba_png};

/// A square or oblong picture as red, green, blue and alpha bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl IconImage {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> IconImage {
        debug_assert_eq!(rgba.len(), width * height * 4);
        IconImage { width, height, rgba }
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        rgba_png(self.width, self.height, &self.rgba)
    }

    /// The top left `width` by `height` of the picture (what is outside it is left out, and what is missing is clear).
    pub fn corner(&self, width: usize, height: usize) -> IconImage {
        let mut rgba = vec![0u8; width * height * 4];
        for y in 0..height.min(self.height) {
            let n = width.min(self.width) * 4;
            rgba[y * width * 4..y * width * 4 + n].copy_from_slice(&self.rgba[y * self.width * 4..y * self.width * 4 + n]);
        }
        IconImage { width, height, rgba }
    }

    /// The picture centred on a clear square as wide as its longer side.
    pub fn squared(&self) -> IconImage {
        if self.width == self.height {
            return self.clone();
        }
        let side = self.width.max(self.height);
        let (ox, oy) = ((side - self.width) / 2, (side - self.height) / 2);
        let mut rgba = vec![0u8; side * side * 4];
        for y in 0..self.height {
            let to = ((y + oy) * side + ox) * 4;
            rgba[to..to + self.width * 4].copy_from_slice(&self.rgba[y * self.width * 4..(y + 1) * self.width * 4]);
        }
        IconImage { width: side, height: side, rgba }
    }
}

/// The picture at another size, by averaging every source pixel's share of each new pixel (a box filter). Colours
/// are weighted by how solid they are, so a clear edge doesn't darken or lighten its neighbours.
pub fn resize(src: &IconImage, width: usize, height: usize) -> IconImage {
    if (src.width, src.height) == (width, height) || src.width == 0 || src.height == 0 || width == 0 || height == 0 {
        return if width == 0 || height == 0 { IconImage { width, height, rgba: Vec::new() } } else { src.clone() };
    }
    // For each new column or row: the source pixels it covers and how much of each.
    let spans = |from: usize, to: usize| -> Vec<Vec<(usize, f32)>> {
        let ratio = from as f32 / to as f32;
        (0..to)
            .map(|i| {
                let (a, b) = (i as f32 * ratio, (i as f32 + 1.0) * ratio);
                let first = a.floor() as usize;
                let last = (b.ceil() as usize).min(from);
                (first..last).map(|s| (s, ((s as f32 + 1.0).min(b) - (s as f32).max(a)).max(0.0))).filter(|&(_, w)| w > 0.0).collect()
            })
            .collect()
    };
    let (cols, rows) = (spans(src.width, width), spans(src.height, height));
    let mut rgba = vec![0u8; width * height * 4];
    for (y, row) in rows.iter().enumerate() {
        for (x, col) in cols.iter().enumerate() {
            let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
            let mut alpha = 0.0f32;
            for &(sy, wy) in row {
                for &(sx, wx) in col {
                    let at = (sy * src.width + sx) * 4;
                    let w = wx * wy;
                    let a = f32::from(src.rgba[at + 3]) / 255.0;
                    for c in 0..3 {
                        sum[c] += f32::from(src.rgba[at + c]) * a * w;
                    }
                    alpha += a * w;
                    weight += w;
                }
            }
            let to = (y * width + x) * 4;
            if alpha > 0.0 && weight > 0.0 {
                for c in 0..3 {
                    rgba[to + c] = (sum[c] / alpha).round().clamp(0.0, 255.0) as u8;
                }
                rgba[to + 3] = (alpha / weight * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    IconImage { width, height, rgba }
}

// ---------- Windows .ico ----------

fn le16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn le32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// The pictures as an `.ico` file. A picture of 256 or more is stored as a PNG (as Windows itself does); the smaller
/// ones are stored as 32-bit bitmaps with a see-through mask, which every version of Windows reads.
pub fn ico_bytes(images: &[IconImage]) -> Result<Vec<u8>, String> {
    if images.is_empty() || images.len() > usize::from(u16::MAX) {
        return Err(crate::i18n::tr("An icon needs at least one picture.").to_string());
    }
    let mut data: Vec<Vec<u8>> = Vec::new();
    for im in images {
        if im.width == 0 || im.height == 0 || im.width > 256 || im.height > 256 {
            return Err(crate::i18n::tr("An icon's pictures can be at most 256 pixels across.").to_string());
        }
        data.push(if im.width >= 256 || im.height >= 256 { im.png()? } else { dib(im) });
    }
    let mut out = Vec::new();
    le16(&mut out, 0);
    le16(&mut out, 1);
    le16(&mut out, images.len() as u16);
    let mut offset = 6 + 16 * images.len();
    for (im, d) in images.iter().zip(&data) {
        out.push(if im.width >= 256 { 0 } else { im.width as u8 });
        out.push(if im.height >= 256 { 0 } else { im.height as u8 });
        out.extend_from_slice(&[0, 0]);
        le16(&mut out, 1);
        le16(&mut out, 32);
        le32(&mut out, d.len() as u32);
        le32(&mut out, offset as u32);
        offset += d.len();
    }
    for d in data {
        out.extend(d);
    }
    Ok(out)
}

/// A 32-bit bitmap as an icon holds it: its header, the pixels from the bottom row up as blue, green, red and alpha,
/// and then a one-bit mask (1 where clear) with each row padded to four bytes.
fn dib(im: &IconImage) -> Vec<u8> {
    let (w, h) = (im.width, im.height);
    let mask_stride = w.div_ceil(32) * 4;
    let mut out = Vec::new();
    le32(&mut out, 40);
    le32(&mut out, w as u32);
    le32(&mut out, (h * 2) as u32);
    le16(&mut out, 1);
    le16(&mut out, 32);
    le32(&mut out, 0);
    le32(&mut out, (w * h * 4 + mask_stride * h) as u32);
    out.extend_from_slice(&[0; 16]);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = &im.rgba[(y * w + x) * 4..][..4];
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_stride];
        for x in 0..w {
            if im.rgba[(y * w + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend(row);
    }
    out
}

fn get16(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn get32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Whether the bytes begin like an icon file.
pub fn looks_like_ico(bytes: &[u8]) -> bool {
    bytes.len() >= 22 && bytes[..4] == [0, 0, 1, 0] && get16(bytes, 4).is_some_and(|n| n > 0)
}

/// The pictures in an `.ico` file, in the order the file lists them. PNG and bitmap pictures of 1, 4, 8, 24 and 32
/// bits are read.
pub fn read_ico(bytes: &[u8]) -> Result<Vec<IconImage>, String> {
    let bad = || crate::i18n::tr("This isn't a readable icon file.").to_string();
    if !looks_like_ico(bytes) {
        return Err(bad());
    }
    let count = get16(bytes, 4).ok_or_else(bad)?;
    let mut out = Vec::new();
    for i in 0..count {
        let at = 6 + i * 16;
        let size = get32(bytes, at + 8).ok_or_else(bad)? as usize;
        let offset = get32(bytes, at + 12).ok_or_else(bad)? as usize;
        let data = bytes.get(offset..offset.checked_add(size).ok_or_else(bad)?).ok_or_else(bad)?;
        if data.starts_with(&[0x89, b'P', b'N', b'G']) {
            let (width, height, rgba) = decode_rgba(data)?;
            out.push(IconImage { width, height, rgba });
        } else {
            out.push(read_dib(data).ok_or_else(bad)?);
        }
    }
    Ok(out)
}

fn read_dib(d: &[u8]) -> Option<IconImage> {
    let header = get32(d, 0)? as usize;
    if header < 40 || get32(d, 16)? != 0 {
        return None;
    }
    let w = get32(d, 4)? as usize;
    let h = get32(d, 8)? as usize / 2;
    let bits = get16(d, 14)?;
    if w == 0 || h == 0 || w > 256 || h > 256 || !matches!(bits, 1 | 4 | 8 | 24 | 32) {
        return None;
    }
    let colours = if bits <= 8 {
        match get32(d, 32)? as usize {
            0 => 1 << bits,
            used => used.min(1 << bits),
        }
    } else {
        0
    };
    let table = header;
    let pixels = table + colours * 4;
    let stride = (w * bits).div_ceil(32) * 4;
    let mask_at = pixels + stride * h;
    let mask_stride = w.div_ceil(32) * 4;
    let mut rgba = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for y in 0..h {
        let row = pixels + (h - 1 - y) * stride;
        for x in 0..w {
            let (c, a) = match bits {
                32 => {
                    let p = d.get(row + x * 4..row + x * 4 + 4)?;
                    ([p[2], p[1], p[0]], p[3])
                }
                24 => {
                    let p = d.get(row + x * 3..row + x * 3 + 3)?;
                    ([p[2], p[1], p[0]], 255)
                }
                _ => {
                    let bit = x * bits;
                    let byte = *d.get(row + bit / 8)?;
                    let index = usize::from(byte >> (8 - bits - bit % 8)) & ((1 << bits) - 1);
                    let p = d.get(table + index * 4..table + index * 4 + 4)?;
                    ([p[2], p[1], p[0]], 255)
                }
            };
            any_alpha |= a != 0;
            rgba[(y * w + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], a]);
        }
    }
    // A bitmap without alpha (or with all of it nought, as old programs wrote) says what is clear in its mask.
    if bits != 32 || !any_alpha {
        for y in 0..h {
            let row = mask_at + (h - 1 - y) * mask_stride;
            for x in 0..w {
                let clear = d.get(row + x / 8).is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
                let p = &mut rgba[(y * w + x) * 4..][..4];
                p[3] = if clear { 0 } else { 255 };
            }
        }
    }
    Some(IconImage { width: w, height: h, rgba })
}

// ---------- macOS .icns ----------

/// The kinds of picture an `.icns` file holds as PNG, by the four letters that name each and its size in pixels.
pub const ICNS_TYPES: [(&[u8; 4], usize); 7] = [(b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)];

/// The pictures (square, of the sizes in `ICNS_TYPES`) as an `.icns` file: the letters `icns` and the file's length,
/// then each picture's four letters, its length (counting these eight bytes) and its PNG. Numbers are big-endian.
pub fn icns_bytes(images: &[IconImage]) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    for im in images {
        let Some((code, _)) = ICNS_TYPES.iter().find(|(_, s)| im.width == *s && im.height == *s) else {
            return Err(crate::i18n::tr("A macOS icon holds pictures of 16, 32, 64, 128, 256, 512 and 1024 pixels.").to_string());
        };
        let png = im.png()?;
        body.extend_from_slice(*code);
        body.extend_from_slice(&((png.len() + 8) as u32).to_be_bytes());
        body.extend(png);
    }
    let mut out = b"icns".to_vec();
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend(body);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(size: usize, c: [u8; 4]) -> IconImage {
        IconImage::new(size, size, c.iter().copied().cycle().take(size * size * 4).collect())
    }

    /// A picture whose pixels all differ, so that a wrong place or order shows.
    fn varied(size: usize) -> IconImage {
        let mut rgba = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let a = if (x + y) % 5 == 0 { 0 } else { 255 };
                rgba.extend_from_slice(&[(x * 7 % 256) as u8, (y * 11 % 256) as u8, ((x + y) * 3 % 256) as u8, a]);
            }
        }
        IconImage::new(size, size, rgba)
    }

    #[test]
    fn an_ico_comes_back_with_its_sizes_and_pixels() {
        let images = vec![varied(16), varied(32), varied(48), varied(256)];
        let bytes = ico_bytes(&images).unwrap();
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 4, 0]);
        // The 256 entry says 0 for its width and height, and the others say their own.
        let sizes: Vec<(u8, u8)> = (0..4).map(|i| (bytes[6 + i * 16], bytes[7 + i * 16])).collect();
        assert_eq!(sizes, [(16, 16), (32, 32), (48, 48), (0, 0)]);
        let back = read_ico(&bytes).unwrap();
        assert_eq!(back.len(), 4);
        for (a, b) in images.iter().zip(&back) {
            assert_eq!((a.width, a.height), (b.width, b.height));
            // Clear pixels may lose their (unseen) colour; solid ones come back exactly.
            for (p, q) in a.rgba.chunks(4).zip(b.rgba.chunks(4)) {
                assert_eq!(p[3], q[3]);
                if p[3] != 0 {
                    assert_eq!(p, q);
                }
            }
        }
    }

    #[test]
    fn the_big_picture_is_a_png_inside_and_the_small_ones_are_bitmaps() {
        let bytes = ico_bytes(&[flat(16, [1, 2, 3, 255]), flat(256, [4, 5, 6, 255])]).unwrap();
        let entry = |i: usize| (get32(&bytes, 6 + i * 16 + 12).unwrap() as usize, get32(&bytes, 6 + i * 16 + 8).unwrap() as usize);
        let (o0, _) = entry(0);
        let (o1, n1) = entry(1);
        assert_eq!(get32(&bytes, o0), Some(40), "a bitmap header");
        assert_eq!(&bytes[o1..o1 + 4], &[0x89, b'P', b'N', b'G']);
        assert_eq!(o1 + n1, bytes.len());
    }

    #[test]
    fn an_ico_with_a_mask_but_no_alpha_is_read_by_its_mask() {
        // A 2x2 24-bit bitmap whose mask clears the top left pixel.
        let mut d = Vec::new();
        le32(&mut d, 40);
        le32(&mut d, 2);
        le32(&mut d, 4);
        le16(&mut d, 1);
        le16(&mut d, 24);
        d.extend_from_slice(&[0; 24]);
        for _ in 0..2 {
            d.extend_from_slice(&[10, 20, 30, 10, 20, 30, 0, 0]);
        }
        d.extend_from_slice(&[0, 0, 0, 0]); // bottom row of the mask
        d.extend_from_slice(&[0x80, 0, 0, 0]); // top row: the first pixel clear
        let mut file = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 24, 0];
        le32(&mut file, d.len() as u32);
        le32(&mut file, 22);
        file.extend(d);
        let im = &read_ico(&file).unwrap()[0];
        assert_eq!((im.rgba[3], im.rgba[7], im.rgba[11], im.rgba[15]), (0, 255, 255, 255));
        assert_eq!(&im.rgba[4..7], &[30, 20, 10], "blue, green, red become red, green, blue");
    }

    #[test]
    fn a_broken_ico_is_refused_not_trusted() {
        assert!(read_ico(b"nothing like an icon at all").is_err());
        let mut bytes = ico_bytes(&[flat(16, [1, 2, 3, 255])]).unwrap();
        bytes.truncate(bytes.len() - 40);
        assert!(read_ico(&bytes).is_err(), "an entry that runs off the end");
        assert!(ico_bytes(&[flat(300, [0, 0, 0, 255])]).is_err());
        assert!(ico_bytes(&[]).is_err());
    }

    #[test]
    fn an_icns_has_its_header_and_each_entry_names_its_size() {
        let images: Vec<IconImage> = [16, 32, 64, 128, 256, 512, 1024].iter().map(|&s| flat(s, [9, 9, 9, 255])).collect();
        let bytes = icns_bytes(&images).unwrap();
        assert_eq!(&bytes[..4], b"icns");
        assert_eq!(u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len());
        let mut at = 8;
        let mut seen = Vec::new();
        while at < bytes.len() {
            let code = std::str::from_utf8(&bytes[at..at + 4]).unwrap().to_string();
            let len = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            let png = &bytes[at + 8..at + len];
            let (w, h, _) = decode_rgba(png).unwrap();
            assert_eq!(w, h);
            seen.push((code, w));
            at += len;
        }
        assert_eq!(at, bytes.len(), "the lengths add up to the file");
        let wanted: Vec<(String, usize)> = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256), ("ic09", 512), ("ic10", 1024)].iter().map(|&(c, s)| (c.to_string(), s)).collect();
        assert_eq!(seen, wanted);
        assert!(icns_bytes(&[flat(20, [0, 0, 0, 255])]).is_err());
    }

    #[test]
    fn shrinking_averages_and_keeps_clear_edges_clean() {
        // Half black and half white, solid: the middle grey is the average.
        let mut rgba = Vec::new();
        for _ in 0..2 {
            rgba.extend_from_slice(&[0, 0, 0, 255, 255, 255, 255, 255]);
        }
        let small = resize(&IconImage::new(2, 2, rgba), 1, 1);
        assert_eq!(small.rgba[3], 255);
        assert!((i32::from(small.rgba[0]) - 128).abs() <= 1);
        // A solid red pixel next to a clear one stays pure red, half solid.
        let edge = resize(&IconImage::new(2, 1, vec![255, 0, 0, 255, 0, 0, 0, 0]), 1, 1);
        assert_eq!(edge.rgba.as_slice(), &[255, 0, 0, 128]);
        // A flat picture stays flat at any size, and the size is what was asked for.
        let big = resize(&flat(512, [10, 20, 30, 255]), 16, 16);
        assert_eq!((big.width, big.height), (16, 16));
        assert!(big.rgba.chunks(4).all(|p| p == [10, 20, 30, 255]));
        let up = resize(&flat(3, [10, 20, 30, 255]), 7, 5);
        assert_eq!((up.width, up.height), (7, 5));
        assert!(up.rgba.chunks(4).all(|p| p == [10, 20, 30, 255]));
    }

    #[test]
    fn a_corner_and_a_square_are_cut_and_padded_as_said() {
        let im = varied(8);
        let c = im.corner(4, 4);
        assert_eq!(&c.rgba[..16], &im.rgba[..16]);
        let wide = IconImage::new(4, 2, vec![255; 4 * 2 * 4]);
        let sq = wide.squared();
        assert_eq!((sq.width, sq.height), (4, 4));
        assert_eq!(sq.rgba[3], 0, "the padding is clear");
        assert_eq!(sq.rgba[4 * 4 + 3], 255, "the picture is in the middle");
    }
}
