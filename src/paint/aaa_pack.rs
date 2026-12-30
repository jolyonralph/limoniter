//! Pixels as the AAA Amiga's chips read them, for Paint's raw export: words of five bits a gun, a plane of bytes for
//! each gun, the two packed kinds (four pixels by four from two colours and a mask), and HAM's planes. The layouts are
//! those of the AAA Programming Manual, chapter 7.

use super::palette::Rgb;

/// A 16-bit pixel: five bits each of red, green and blue, rounded as Paint shows a 16-bit picture.
pub fn word(c: Rgb) -> u16 {
    c.iter().fold(0, |word, &v| (word << 5) | ((u16::from(v) * 31 + 127) / 255))
}

/// Rows of values as bit planes, every plane whole or a row of each in turn, each row `row` bytes.
pub fn planes(values: &[u16], width: usize, planes: usize, interleaved: bool, row: usize) -> Vec<u8> {
    let height = values.len() / width.max(1);
    let mut out = vec![0u8; row * height * planes];
    for (y, line) in values.chunks(width.max(1)).enumerate() {
        for plane in 0..planes {
            let at = if interleaved { (y * planes + plane) * row } else { (plane * height + y) * row };
            for (x, value) in line.iter().enumerate() {
                out[at + x / 8] |= ((value >> plane & 1) as u8) << (7 - x % 8);
            }
        }
    }
    out
}

/// A HAM value as the planes have it. HAM6 has what to do in planes 5 and 6; HAM8 and HAM10 have it in planes 1 and 2,
/// below the rest, and an IFF file has it above.
pub fn ham_value(value: u16, bits: u32) -> u16 {
    if bits == 4 { value } else { (value & ((1 << bits) - 1)) << 2 | value >> bits }
}

/// How far apart two colours look, near enough to choose between a few.
fn apart(a: Rgb, b: Rgb) -> u32 {
    let d = |i: usize| u32::from(a[i].abs_diff(b[i])).pow(2);
    d(0) * 3 + d(1) * 6 + d(2)
}

/// The sixteen pixels of a block, those past the picture's edges the same as the nearest that are in it.
fn block<T: Copy>(pixels: &[T], width: usize, height: usize, across: usize, down: usize) -> [T; 16] {
    std::array::from_fn(|i| pixels[(down * 4 + i / 4).min(height - 1) * width + (across * 4 + i % 4).min(width - 1)])
}

/// The mask for a block: bit 15 is the top left pixel, and a set bit is the second colour.
fn mask(second: impl Fn(usize) -> bool) -> u16 {
    (0..16).fold(0, |mask, i| mask << 1 | u16::from(second(i)))
}

/// Each block of a picture made into bytes, row after row of blocks, and how many had more than two colours.
fn blocks<T: Copy>(pixels: &[T], width: usize, height: usize, mut put: impl FnMut(&[T; 16], &mut Vec<u8>) -> bool) -> (Vec<u8>, usize) {
    let (mut out, mut changed) = (Vec::new(), 0);
    for down in 0..height.div_ceil(4) {
        for across in 0..width.div_ceil(4) {
            changed += usize::from(put(&block(pixels, width, height, across, down), &mut out));
        }
    }
    (out, changed)
}

fn distinct<T: Copy + PartialEq>(pixels: &[T; 16]) -> Vec<T> {
    let mut found = Vec::with_capacity(16);
    for &pixel in pixels {
        if !found.contains(&pixel) {
            found.push(pixel);
        }
    }
    found
}

/// PackLut: a longword to a block, of two pens and the mask. A block of more than two gets the two of its own pens that
/// are nearest to it as a whole. Also how many blocks were changed so.
pub fn pack_lut(pens: &[u8], palette: &[Rgb], width: usize, height: usize) -> (Vec<u8>, usize) {
    let colour = |pen: u8| palette.get(usize::from(pen)).copied().unwrap_or_default();
    blocks(pens, width, height, |pixels, out| {
        let found = distinct(pixels);
        let (mut first, mut second) = (found[0], *found.get(1).unwrap_or(&found[0]));
        let nearer = |pixel: u8, first: u8, second: u8| pixel != first && (pixel == second || apart(colour(pixel), colour(second)) < apart(colour(pixel), colour(first)));
        if found.len() > 2 {
            let mut least = u32::MAX;
            for (i, &a) in found.iter().enumerate() {
                for &b in &found[i + 1..] {
                    let error = pixels.iter().map(|&p| apart(colour(p), colour(a)).min(apart(colour(p), colour(b)))).sum();
                    if error < least {
                        (least, first, second) = (error, a, b);
                    }
                }
            }
        }
        out.extend([first, second]);
        out.extend(mask(|i| nearer(pixels[i], first, second)).to_be_bytes());
        found.len() > 2
    })
}

/// PackHy: two longwords to a block, of two 24-bit colours and the mask. A block of more than two gets the averages of
/// the two groups its colours fall into. Also how many blocks were changed so.
pub fn pack_hy(colours: &[Rgb], width: usize, height: usize) -> (Vec<u8>, usize) {
    blocks(colours, width, height, |pixels, out| {
        let found = distinct(pixels);
        let mut two = [found[0], *found.get(1).unwrap_or(&found[0])];
        let in_second = |pixel: Rgb, two: &[Rgb; 2]| apart(pixel, two[1]) < apart(pixel, two[0]);
        if found.len() > 2 {
            // From the two furthest apart, and then each group's average until they stay as they are.
            let mut most = 0;
            for (i, &a) in found.iter().enumerate() {
                for &b in &found[i + 1..] {
                    if apart(a, b) > most {
                        (most, two) = (apart(a, b), [a, b]);
                    }
                }
            }
            for _ in 0..8 {
                let before = two;
                for (n, colour) in two.iter_mut().enumerate() {
                    let group: Vec<Rgb> = pixels.iter().copied().filter(|&p| in_second(p, &before) == (n == 1)).collect();
                    let count = group.len() as u32;
                    if count > 0 {
                        *colour = std::array::from_fn(|gun| ((group.iter().map(|c| u32::from(c[gun])).sum::<u32>() + count / 2) / count) as u8);
                    }
                }
                if two == before {
                    break;
                }
            }
        }
        out.extend(two.as_flattened());
        out.extend(mask(|i| in_second(pixels[i], &two)).to_be_bytes());
        found.len() > 2
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_of_two_is_kept_and_one_of_more_gets_the_nearest() {
        let palette: Vec<Rgb> = (0..=255).map(|v| [v, v, v]).collect();
        // Five across: the second block's three columns past the edge are its first again.
        let (bytes, changed) = pack_lut(&[7, 9, 9, 9, 3, 7, 7, 7, 7, 3, 7, 7, 7, 7, 3, 7, 7, 7, 9, 4], &palette, 5, 4);
        assert_eq!((bytes, changed), (vec![7, 9, 0b0111_0000, 0b0000_0001, 3, 4, 0, 0b1111], 0));
        let (bytes, changed) = pack_lut(&[10, 10, 10, 10, 10, 10, 12, 10, 200, 200, 200, 200, 200, 200, 200, 200], &palette, 4, 4);
        assert_eq!((bytes, changed), (vec![10, 200, 0, 0xFF], 1));

        let (red, blue) = ([255, 0, 0], [0, 0, 255]);
        let mut pixels = vec![red; 16];
        pixels[15] = blue;
        assert_eq!(pack_hy(&pixels, 4, 4), (vec![255, 0, 0, 0, 0, 255, 0, 1], 0));
        // Two shades of red become the one between them, by how many there are of each.
        pixels[..8].fill([245, 0, 0]);
        pixels[8..].fill([255, 0, 0]);
        pixels[12..].fill(blue);
        assert_eq!(pack_hy(&pixels, 4, 4), (vec![248, 0, 0, 0, 0, 255, 0, 0x0F], 1));
    }

    #[test]
    fn hams_control_goes_below_its_data_but_for_ham6() {
        assert_eq!(ham_value(0x3 << 8 | 0x81, 8), 0x81 << 2 | 3);
        assert_eq!(ham_value(0x2 << 6 | 0x21, 6), 0x21 << 2 | 2);
        assert_eq!(ham_value(0x2 << 4 | 0x5, 4), 0x25);
        assert_eq!(word([255, 0, 8]), 0x7C01);
        assert_eq!(planes(&[0x201, 0], 2, 10, false, 2)[..2], [0x80, 0]);
        assert_eq!(planes(&[0x201, 0], 2, 10, true, 2)[18..], [0x80, 0]);
    }
}
