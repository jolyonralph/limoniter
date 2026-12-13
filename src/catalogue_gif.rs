//! The first picture of a GIF, as pixels. ZXDB keeps most running screens (the ones the catalogue shows beside a
//! title) as GIFs, and Limoniter's own picture readers don't have this one. Only what a still screen needs: the
//! colour tables, interlacing and a transparent colour; an animation shows its first frame.

/// The widest or tallest picture read.
const MOST_SIDE: usize = 4096;

/// A picture: four bytes a pixel (red, green, blue, alpha), row by row from the top.
#[derive(Debug, PartialEq, Eq)]
pub struct Rgba {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(*bytes.get(at)?) | usize::from(*bytes.get(at + 1)?) << 8)
}

/// The colours of a table of `1 << (size + 1)` entries at `at`, and where the table ends.
fn table(bytes: &[u8], at: usize, size: u8) -> Option<(Vec<[u8; 3]>, usize)> {
    let count = 1usize << (usize::from(size & 7) + 1);
    let end = at + count * 3;
    let colours = bytes.get(at..end)?.as_chunks::<3>().0.to_vec();
    Some((colours, end))
}

/// The data sub-blocks that start at `at`, joined, and where they end.
fn blocks(bytes: &[u8], mut at: usize) -> Option<(Vec<u8>, usize)> {
    let mut data = Vec::new();
    loop {
        let length = usize::from(*bytes.get(at)?);
        at += 1;
        if length == 0 {
            return Some((data, at));
        }
        data.extend_from_slice(bytes.get(at..at + length)?);
        at += length;
    }
}

/// Unpacks LZW data into at most `wanted` colour indexes (fewer if the data ends early).
fn lzw(data: &[u8], min_size: u8, wanted: usize) -> Option<Vec<u8>> {
    if !(1..=11).contains(&min_size) {
        return None;
    }
    let (clear, end) = (1usize << min_size, (1usize << min_size) + 1);
    // Each table entry is a code's earlier part and its last colour.
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    for (i, colour) in suffix.iter_mut().enumerate().take(clear) {
        *colour = i as u8;
    }
    let mut out = Vec::with_capacity(wanted);
    let (mut next, mut width) = (end + 1, usize::from(min_size) + 1);
    let mut previous: Option<usize> = None;
    let (mut bits, mut have, mut at) = (0u32, 0usize, 0usize);
    let mut stack = Vec::new();
    while out.len() < wanted {
        while have < width {
            let Some(&byte) = data.get(at) else { return Some(out) };
            bits |= u32::from(byte) << have;
            have += 8;
            at += 1;
        }
        let code = (bits as usize) & ((1 << width) - 1);
        bits >>= width;
        have -= width;
        if code == clear {
            (next, width, previous) = (end + 1, usize::from(min_size) + 1, None);
            continue;
        }
        if code == end {
            break;
        }
        let Some(before) = previous else {
            if code >= clear {
                return None;
            }
            out.push(code as u8);
            previous = Some(code);
            continue;
        };
        // A code not in the table yet is the last one's text and its own first colour.
        let mut walk = if code < next { code } else if code == next { before } else { return None };
        stack.clear();
        while walk >= clear {
            stack.push(suffix[walk]);
            walk = usize::from(prefix[walk]);
        }
        let head = walk as u8;
        stack.push(head);
        out.extend(stack.iter().rev());
        // A code that wasn't in the table yet is the last one's text and its own first colour again.
        if code == next {
            out.push(head);
        }
        if next < 4096 {
            prefix[next] = before as u16;
            suffix[next] = head;
            next += 1;
            if next == (1 << width) && width < 12 {
                width += 1;
            }
        }
        previous = Some(code);
    }
    out.truncate(wanted);
    Some(out)
}

/// Reads the first picture of a GIF.
pub fn decode(bytes: &[u8]) -> Result<Rgba, String> {
    let bad = || crate::i18n::tr("This GIF couldn't be read.").to_string();
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Err(bad());
    }
    let (width, height) = (word(bytes, 6).ok_or_else(bad)?, word(bytes, 8).ok_or_else(bad)?);
    if width == 0 || height == 0 || width > MOST_SIDE || height > MOST_SIDE {
        return Err(bad());
    }
    let packed = *bytes.get(10).ok_or_else(bad)?;
    let mut at = 13;
    let mut global: Vec<[u8; 3]> = Vec::new();
    if packed & 0x80 != 0 {
        let (colours, end) = table(bytes, at, packed).ok_or_else(bad)?;
        (global, at) = (colours, end);
    }
    let mut transparent: Option<u8> = None;
    loop {
        match *bytes.get(at).ok_or_else(bad)? {
            0x21 => {
                let label = *bytes.get(at + 1).ok_or_else(bad)?;
                let (data, end) = blocks(bytes, at + 2).ok_or_else(bad)?;
                if label == 0xF9 && data.len() >= 4 && data[0] & 1 != 0 {
                    transparent = Some(data[3]);
                }
                at = end;
            }
            0x2C => break,
            _ => return Err(bad()),
        }
    }
    let (left, top, w, h) = (word(bytes, at + 1).ok_or_else(bad)?, word(bytes, at + 3).ok_or_else(bad)?, word(bytes, at + 5).ok_or_else(bad)?, word(bytes, at + 7).ok_or_else(bad)?);
    let local = *bytes.get(at + 9).ok_or_else(bad)?;
    at += 10;
    let colours = if local & 0x80 != 0 {
        let (colours, end) = table(bytes, at, local).ok_or_else(bad)?;
        at = end;
        colours
    } else {
        global
    };
    let min_size = *bytes.get(at).ok_or_else(bad)?;
    let (data, _) = blocks(bytes, at + 1).ok_or_else(bad)?;
    if w == 0 || h == 0 || w > MOST_SIDE || h > MOST_SIDE {
        return Err(bad());
    }
    let indexes = lzw(&data, min_size, w * h).ok_or_else(bad)?;
    let mut pixels = vec![0u8; width * height * 4];
    // Interlaced rows come in four passes.
    let rows: Vec<usize> = if local & 0x40 != 0 { [(0, 8), (4, 8), (2, 4), (1, 2)].into_iter().flat_map(|(first, step)| (first..h).step_by(step)).collect() } else { (0..h).collect() };
    for (n, &index) in indexes.iter().enumerate() {
        let (x, y) = (left + n % w, top + rows[n / w]);
        if x >= width || y >= height || Some(index) == transparent {
            continue;
        }
        let [r, g, b] = colours.get(usize::from(index)).copied().unwrap_or([0, 0, 0]);
        pixels[(y * width + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
    }
    Ok(Rgba { width, height, pixels })
}

#[cfg(test)]
#[path = "catalogue_gif_tests.rs"]
mod tests;
