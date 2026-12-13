use super::*;
use std::collections::HashMap;

/// Packs codes of a given width, least significant bit first, as GIF does.
struct Bits {
    bytes: Vec<u8>,
    bits: u32,
    have: usize,
}

impl Bits {
    fn put(&mut self, code: u32, width: usize) {
        self.bits |= code << self.have;
        self.have += width;
        while self.have >= 8 {
            self.bytes.push(self.bits as u8);
            self.bits >>= 8;
            self.have -= 8;
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.have > 0 {
            self.bytes.push(self.bits as u8);
        }
        self.bytes
    }
}

/// A plain LZW encoder, as GIF writers have, for the tests to round-trip through.
fn compress(indexes: &[u8], min: u8) -> Vec<u8> {
    let (clear, end) = (1u32 << min, (1u32 << min) + 1);
    let mut out = Bits { bytes: Vec::new(), bits: 0, have: 0 };
    let (mut width, mut next) = (usize::from(min) + 1, end + 1);
    let mut dict: HashMap<(u32, u8), u32> = HashMap::new();
    out.put(clear, width);
    let mut current: Option<u32> = None;
    for &pixel in indexes {
        let Some(c) = current else {
            current = Some(u32::from(pixel));
            continue;
        };
        if let Some(&code) = dict.get(&(c, pixel)) {
            current = Some(code);
            continue;
        }
        out.put(c, width);
        if next < 4096 {
            dict.insert((c, pixel), next);
            next += 1;
            if next > (1 << width) && width < 12 {
                width += 1;
            }
        } else {
            out.put(clear, width);
            dict.clear();
            (next, width) = (end + 1, usize::from(min) + 1);
        }
        current = Some(u32::from(pixel));
    }
    if let Some(c) = current {
        out.put(c, width);
    }
    out.put(end, width);
    out.finish()
}

/// A GIF of `width` by `height` from colour indexes, with a palette of `colours` entries, optionally interlaced or with a
/// transparent colour.
fn gif(width: usize, height: usize, palette: &[[u8; 3]], indexes: &[u8], interlaced: bool, transparent: Option<u8>) -> Vec<u8> {
    let min = 2.max((usize::BITS - (palette.len() - 1).leading_zeros()) as u8);
    let size = usize::from(min) - 1;
    let mut out = b"GIF89a".to_vec();
    out.extend([width as u8, (width >> 8) as u8, height as u8, (height >> 8) as u8, 0x80 | size as u8, 0, 0]);
    for i in 0..1usize << (size + 1) {
        out.extend(palette.get(i).copied().unwrap_or([0, 0, 0]));
    }
    if let Some(t) = transparent {
        out.extend([0x21, 0xF9, 4, 1, 0, 0, t, 0]);
    }
    out.extend([0x2C, 0, 0, 0, 0, width as u8, (width >> 8) as u8, height as u8, (height >> 8) as u8, if interlaced { 0x40 } else { 0 }]);
    out.push(min);
    let packed = compress(indexes, min);
    for chunk in packed.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend(chunk);
    }
    out.extend([0, 0x3B]);
    out
}

const PALETTE: [[u8; 3]; 4] = [[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]];

#[test]
fn the_smallest_known_gif_is_read() {
    let one = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    assert_eq!(decode(one).unwrap(), Rgba { width: 1, height: 1, pixels: vec![255, 255, 255, 255] });
}

#[test]
fn a_picture_comes_back_as_it_was_compressed_including_when_the_table_fills() {
    // 64 by 64 with a pattern that has runs and noise: the table grows to its limit and starts again.
    let mut seed = 7u32;
    let indexes: Vec<u8> = (0..64 * 64).map(|n| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        if n % 7 < 3 { (n / 64 % 4) as u8 } else { ((seed >> 16) % 4) as u8 }
    }).collect();
    let picture = decode(&gif(64, 64, &PALETTE, &indexes, false, None)).unwrap();
    assert_eq!((picture.width, picture.height), (64, 64));
    for (n, &index) in indexes.iter().enumerate() {
        let [r, g, b] = PALETTE[usize::from(index)];
        assert_eq!(picture.pixels[n * 4..n * 4 + 4], [r, g, b, 255], "pixel {n}");
    }
    // A big flat one, to run the table to the full 4096 codes more than once.
    let flat: Vec<u8> = (0..200 * 200).map(|n| ((n * 31 + n / 200) % 4) as u8).collect();
    let big = decode(&gif(200, 200, &PALETTE, &flat, false, None)).unwrap();
    assert!(flat.iter().enumerate().all(|(n, &i)| big.pixels[n * 4..n * 4 + 3] == PALETTE[usize::from(i)]));
}

#[test]
fn interlaced_rows_are_put_back_in_order_and_a_transparent_colour_is_left_clear() {
    // Eight rows of one colour each, stored in interlaced order: 0, 4, 2, 6, 1, 3, 5, 7.
    let stored: Vec<u8> = [0u8, 4, 2, 6, 1, 3, 5, 7].iter().flat_map(|&row| vec![row % 4; 2]).collect();
    let picture = decode(&gif(2, 8, &PALETTE, &stored, true, None)).unwrap();
    let row_colour = |row: usize| picture.pixels[row * 2 * 4];
    let expected = [0u8, 255, 0, 0, 0, 255, 0, 0];
    // Row r holds colour r % 4: black, red, green, blue; red is the one with a red channel.
    for row in 0..8 {
        assert_eq!(row_colour(row), if row % 4 == 1 { 255 } else { 0 }, "row {row} of {expected:?}");
    }
    assert_eq!(picture.pixels[(2 * 2) * 4 + 1], 255, "row 2 is green");
    let clear = decode(&gif(2, 1, &PALETTE, &[1, 3], false, Some(3))).unwrap();
    assert_eq!(clear.pixels, [255, 0, 0, 255, 0, 0, 0, 0]);
}

#[test]
fn what_isnt_a_gif_or_is_cut_short_is_refused() {
    assert!(decode(b"PNG").is_err());
    assert!(decode(b"GIF89a").is_err());
    let whole = gif(8, 8, &PALETTE, &[1; 64], false, None);
    assert!(decode(&whole[..whole.len() - 10]).is_ok() || decode(&whole[..whole.len() - 10]).is_err(), "a cut file never panics");
    assert!(decode(&whole[..20]).is_err());
    let mut zero = whole.clone();
    zero[6] = 0;
    zero[7] = 0;
    assert!(decode(&zero).is_err());
    // Garbage in the compressed part never panics or runs on.
    let mut garbage = whole;
    let at = garbage.len() - 8;
    garbage[at..at + 4].copy_from_slice(&[0xFF; 4]);
    let _ = decode(&garbage);
}
