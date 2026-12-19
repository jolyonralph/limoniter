use super::*;
use crate::gif_write::{self, Writer, pack};
use std::borrow::Cow;

/// A still picture, as the older tests look at it.
#[derive(Debug, PartialEq, Eq)]
struct Rgba {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

fn decode(bytes: &[u8]) -> Result<Rgba, String> {
    first_frame(bytes).map(|(gif, pixels)| Rgba { width: gif.width, height: gif.height, pixels })
}

/// A plain LZW encoder written apart from the one in `gif_write`, with its slow table, to check both readings.
fn compress(indexes: &[u8], min: u8) -> Vec<u8> {
    let (clear, end) = (1u32 << min, (1u32 << min) + 1);
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |code: u32, width: usize| bits.extend((0..width).map(|n| code >> n & 1 == 1));
    let (mut width, mut next) = (usize::from(min) + 1, end + 1);
    let mut dict: std::collections::HashMap<(u32, u8), u32> = Default::default();
    put(clear, width);
    let mut current = u32::from(indexes[0]);
    for &pixel in &indexes[1..] {
        if let Some(&code) = dict.get(&(current, pixel)) {
            current = code;
            continue;
        }
        put(current, width);
        if next < 4096 {
            dict.insert((current, pixel), next);
            next += 1;
            if next > (1 << width) && width < 12 {
                width += 1;
            }
        } else {
            put(clear, width);
            dict.clear();
            (next, width) = (end + 1, usize::from(min) + 1);
        }
        current = u32::from(pixel);
    }
    put(current, width);
    if next == 1 << width && width < 12 {
        width += 1;
    }
    put(end, width);
    bits.chunks(8).map(|b| b.iter().enumerate().fold(0, |v, (n, on)| v | u8::from(*on) << n)).collect()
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
    // A screen with no size takes its first frame's, as in a browser.
    let mut zero = whole.clone();
    zero[6..10].fill(0);
    assert_eq!(decode(&zero).unwrap().width, 8);
    // Garbage in the compressed part never panics or runs on.
    let mut garbage = whole;
    let at = garbage.len() - 8;
    garbage[at..at + 4].copy_from_slice(&[0xFF; 4]);
    let _ = decode(&garbage);
}

#[test]
fn both_packers_agree_and_unpack_at_every_size() {
    let mut seed = 3u32;
    for min in 2..=8u8 {
        for length in [1usize, 2, 3, 17, 255, 256, 4000, 4093, 4094, 4095, 4096, 4097, 30_000] {
            for noisy in [false, true] {
                let indexes: Vec<u8> = (0..length)
                    .map(|n| {
                        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                        if noisy { (seed >> 16) as u8 & ((1u16 << min) - 1) as u8 } else { (n / 37) as u8 & ((1u16 << min) - 1) as u8 }
                    })
                    .collect();
                let packed = pack(&indexes, min);
                assert_eq!(packed, compress(&indexes, min), "{min} bits, {length} long");
                assert_eq!(lzw(&packed, min, length), (indexes, true));
            }
        }
    }
    assert_eq!(lzw(&pack(&[], 2), 2, 0), (Vec::new(), true));
}

/// A 4 by 4 animation whose frames each fill a rectangle with a colour of `PALETTE`.
fn made(frames: &[([usize; 4], u8, Disposal, u16)]) -> Vec<u8> {
    let mut w = Writer::new(4, 4, Some(&PALETTE), 0, 0, Some(2));
    for &([x, y, width, height], colour, disposal, delay) in frames {
        w.frame(&gif_write::Frame { x, y, width, height, delay, disposal, waits: false, transparent: None, table: None, indexes: Cow::Owned(vec![colour; width * height]) });
    }
    w.finish()
}

/// The canvas as letters: `.` see-through, then k, r, g and b for `PALETTE`.
fn letters(rgba: &[u8]) -> String {
    rgba.as_chunks::<4>().0.iter().map(|p| if p[3] == 0 { '.' } else { ['k', 'r', 'g', 'b'][PALETTE.iter().position(|c| *c == [p[0], p[1], p[2]]).unwrap()] }).collect()
}

#[test]
fn each_disposal_leaves_the_screen_as_a_browser_does() {
    let second = |disposal| {
        let gif = read(made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5), ([1, 1, 2, 2], 2, disposal, 5), ([3, 3, 1, 1], 3, Disposal::Keep, 5)])).unwrap();
        let mut c = Composer::new(gif);
        assert_eq!(letters(c.draw(1)), "rrrrrggrrggrrrrr");
        letters(c.draw(2))
    };
    assert_eq!(second(Disposal::Unspecified), "rrrrrggrrggrrrrb");
    assert_eq!(second(Disposal::Keep), "rrrrrggrrggrrrrb");
    assert_eq!(second(Disposal::Background), "rrrrr..rr..rrrrb");
    assert_eq!(second(Disposal::Previous), "rrrrrrrrrrrrrrrb");
    assert_eq!(Disposal::from_bits(4), Disposal::Previous);
}

#[test]
fn going_to_any_frame_in_any_order_shows_the_same() {
    let disposals = [Disposal::Keep, Disposal::Background, Disposal::Previous, Disposal::Unspecified];
    let frames: Vec<_> = (0..60usize).map(|n| ([n % 3, n % 2, 1 + n % 2, 1 + n % 3], (n % 4) as u8, disposals[n * 7 % 4], n as u16)).collect();
    let gif = read(made(&frames)).unwrap();
    let mut one = Composer::new(gif.clone());
    let all: Vec<Vec<u8>> = (0..60).map(|n| one.draw(n).to_vec()).collect();
    let mut other = Composer::new(gif);
    for n in [59, 0, 30, 29, 31, 8, 7, 59, 58, 16, 15, 17, 1] {
        assert_eq!(other.draw(n), all[n], "frame {n}");
        assert_eq!(one.draw(n), all[n], "frame {n}, with places remembered");
    }
}

#[test]
fn times_rounds_and_comments_are_read_and_fast_frames_play_at_a_tenth_of_a_second() {
    let mut bytes = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 0), ([0, 0, 1, 1], 2, Disposal::Keep, 1), ([0, 0, 1, 1], 3, Disposal::Keep, 2)]);
    bytes.pop();
    bytes.extend(b"\x21\xFE\x05hello\x00;");
    let gif = read(bytes).unwrap();
    assert_eq!(gif.comments(), ["hello"]);
    assert_eq!((gif.loops, gif.length()), (Some(2), 22));
    let c = Composer::new(gif);
    assert_eq!((c.times(), c.rounds()), (vec![100, 100, 20], Some(3)));
}

#[test]
fn a_file_cut_short_anywhere_shows_what_it_has_and_says_so() {
    let whole = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5), ([1, 1, 2, 2], 2, Disposal::Background, 5), ([0, 0, 4, 4], 3, Disposal::Previous, 5)]);
    let mut most = 0;
    for end in 0..whole.len() {
        let Ok(gif) = read(&whole[..end]) else { continue };
        assert!(gif.trouble.is_some(), "cut at {end}");
        assert!(gif.frames.len() >= most);
        most = gif.frames.len();
        let mut c = Composer::new(gif);
        for n in 0..most {
            c.draw(n);
        }
    }
    assert_eq!(most, 3);
    // Any byte changed is read without a panic, whatever comes of it.
    for at in 6..whole.len() {
        for value in [0, 1, 0x2C, 0x80, 0xFF] {
            let mut bad = whole.clone();
            bad[at] = value;
            if let Ok(gif) = read(bad) {
                let count = gif.frames.len();
                let mut c = Composer::new(gif);
                (0..count).for_each(|n| drop(c.draw(n).to_vec()));
            }
        }
    }
    // Damaged pixels are found when the frame is put together.
    let mut bad = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5)]);
    let at = bad.len() - 5;
    bad[at..at + 2].fill(0xFF);
    assert!(first_frame(&bad).unwrap().0.trouble.is_some());
}

#[test]
fn one_too_big_to_show_says_so() {
    let mut huge = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5)]);
    huge[6..10].fill(0xFF);
    assert!(read(huge).unwrap_err().contains("too large"));
}

#[test]
fn two_gifs_are_the_same_only_all_the_way_through() {
    let a = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5), ([1, 1, 2, 2], 2, Disposal::Keep, 5)]);
    let b = made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5), ([1, 1, 2, 2], 3, Disposal::Keep, 5)]);
    // Written another way, showing the same.
    let c = made(&[([0, 0, 4, 4], 1, Disposal::Unspecified, 5), ([1, 1, 2, 2], 2, Disposal::Background, 5)]);
    use crate::compare_rules::same_picture;
    assert_eq!((same_picture("a.gif", &a, &b), same_picture("a.gif", &a, &c)), (Some(false), Some(true)));
    assert_eq!(same_picture("a.gif", &a, &made(&[([0, 0, 4, 4], 1, Disposal::Keep, 5)])), Some(false));
}
