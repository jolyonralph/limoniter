//! A sound file's cover picture, made small enough to show beside the track in the Audioscape's player. It's read on
//! the window's side, once a track, and never on the thread that plays the sound.

use crate::sound::Picture;

/// A picture as plain red, green, blue and alpha bytes.
pub struct Small {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// The cover read and shrunk (with its shape kept) to fit a square `most` pixels across; None when it isn't a PNG or
/// a JPEG, or can't be read.
pub fn small(picture: &Picture, most: usize) -> Option<Small> {
    let (width, height, rgba) = read(picture)?;
    Some(shrink(width, height, &rgba, most.max(1)))
}

/// The picture as red, green, blue and alpha bytes, with its width and height; None when it isn't a PNG, a JPEG or a GIF, or
/// can't be read.
fn read(picture: &Picture) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = &picture.bytes[..];
    // The bytes say what they are; the tag's media type is only asked when they don't.
    let jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let png = bytes.starts_with(b"\x89PNG") || (!jpeg && picture.media_type.to_ascii_lowercase().contains("png"));
    let (width, height, rgba) = if png {
        crate::zx_screen::read_png(bytes).ok()?
    } else if crate::gif::looks_like(bytes) {
        let (gif, rgba) = crate::gif::first_frame(bytes).ok()?;
        (gif.width, gif.height, rgba)
    } else if jpeg || picture.media_type.to_ascii_lowercase().contains("jp") {
        let image = crate::quantise::read_jpeg(bytes).ok()?;
        (image.width, image.height, image.rgba)
    } else {
        return None;
    };
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    Some((width, height, rgba))
}

/// The shorter side, in pixels, of a picture made ready for a sound file's tags: what players, phones and shops show a
/// cover at, and small enough to keep the tag small.
pub const FOR_TAGS: usize = 500;

/// The picture scaled (up or down) so its shorter side is `shorter` pixels, its shape kept, and made a JPEG of the kind
/// every music player reads: baseline (some players and car stereos can't show a progressive one), quality 85, the
/// colour at half size averaged (4:2:0), and the standard Huffman tables (tables made for the picture save a few per
/// cent, but some decoders, zune-jpeg 0.5.15 among them, read them wrongly). Any transparency is put on white. Gives
/// the new width, height and bytes.
pub fn for_tags(picture: &Picture, shorter: usize) -> Result<(usize, usize, Vec<u8>), String> {
    let (width, height, rgba) = read(picture).ok_or_else(|| crate::i18n::tr("The picture isn't a PNG or a JPEG that can be read.").to_string())?;
    let shorter = shorter.max(1);
    let (out_w, out_h) = if width <= height {
        (shorter, ((height * shorter + width / 2) / width).max(1))
    } else {
        (((width * shorter + height / 2) / height).max(1), shorter)
    };
    if out_w > usize::from(u16::MAX) || out_h > usize::from(u16::MAX) {
        return Err(crate::i18n::tr("The picture is too long and thin to make a JPEG of that size.").to_string());
    }
    let mut rgb = Vec::with_capacity(width * height * 3);
    for p in rgba[..width * height * 4].as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        rgb.extend(p[..3].iter().map(|&c| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8));
    }
    let rgb = resize(&rgb, width, height, out_w, out_h);
    let mut out = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, 85);
    encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
    encoder.set_chroma_subsampling_method(jpeg_encoder::ChromaSubsamplingMethod::Average);
    encoder.encode(&rgb, out_w as u16, out_h as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| crate::i18n::tf!("The JPEG couldn't be made: {e}"))?;
    Ok((out_w, out_h, out))
}

/// Catmull-Rom's cubic: sharp without the rings that a longer filter leaves round edges.
fn cubic(x: f32) -> f32 {
    let x = x.abs();
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

/// For each of `to` samples made from `from`, the first sample it's made from and the weight of each one from there.
/// When shrinking, the filter is widened by as much, so that every pixel of the picture counts.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f32 / to as f32;
    let widen = scale.max(1.0);
    let reach = 2.0 * widen;
    (0..to)
        .map(|o| {
            let centre = (o as f32 + 0.5) * scale - 0.5;
            let first = (centre - reach).ceil().max(0.0) as usize;
            let last = ((centre + reach).floor().max(0.0) as usize).min(from - 1).max(first.min(from - 1));
            let first = first.min(last);
            let mut w: Vec<f32> = (first..=last).map(|i| cubic((i as f32 - centre) / widen)).collect();
            let sum: f32 = w.iter().sum();
            if sum.abs() < 1e-6 {
                w = vec![0.0; last - first + 1];
                let nearest = (centre.round().max(0.0) as usize).clamp(first, last);
                w[nearest - first] = 1.0;
            } else {
                w.iter_mut().for_each(|x| *x /= sum);
            }
            (first, w)
        })
        .collect()
}

/// Red, green and blue bytes resized from `w` by `h` to `out_w` by `out_h`, across and then down.
fn resize(rgb: &[u8], w: usize, h: usize, out_w: usize, out_h: usize) -> Vec<u8> {
    let across = weights(w, out_w);
    let mut wide = vec![0f32; out_w * h * 3];
    for y in 0..h {
        let row = &rgb[y * w * 3..(y + 1) * w * 3];
        for (x, (first, ws)) in across.iter().enumerate() {
            let mut sum = [0f32; 3];
            for (k, weight) in ws.iter().enumerate() {
                let p = &row[(first + k) * 3..(first + k) * 3 + 3];
                for c in 0..3 {
                    sum[c] += f32::from(p[c]) * weight;
                }
            }
            wide[(y * out_w + x) * 3..(y * out_w + x) * 3 + 3].copy_from_slice(&sum);
        }
    }
    let down = weights(h, out_h);
    let mut out = vec![0u8; out_w * out_h * 3];
    for (y, (first, ws)) in down.iter().enumerate() {
        for x in 0..out_w * 3 {
            let sum: f32 = ws.iter().enumerate().map(|(k, weight)| wide[(first + k) * out_w * 3 + x] * weight).sum();
            out[y * out_w * 3 + x] = sum.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Averages blocks of pixels, so that a big picture shrinks smoothly. One that's small enough is left as it is.
fn shrink(width: usize, height: usize, rgba: &[u8], most: usize) -> Small {
    let biggest = width.max(height);
    if biggest <= most {
        return Small { width, height, rgba: rgba[..width * height * 4].to_vec() };
    }
    let (out_w, out_h) = ((width * most / biggest).max(1), (height * most / biggest).max(1));
    let mut out = Vec::with_capacity(out_w * out_h * 4);
    for y in 0..out_h {
        let (y0, y1) = (y * height / out_h, ((y + 1) * height / out_h).max(y * height / out_h + 1).min(height));
        for x in 0..out_w {
            let (x0, x1) = (x * width / out_w, ((x + 1) * width / out_w).max(x * width / out_w + 1).min(width));
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(rgba[(yy * width + xx) * 4 + c]);
                    }
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(sum.iter().map(|total| (total / count) as u8));
        }
    }
    Small { width: out_w, height: out_h, rgba: out }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG of `width` by `height` in two flat halves, red above and blue below.
    pub fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let data: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |_| if y < height / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })).collect();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn a_big_cover_shrinks_keeping_its_shape_and_colours() {
        let picture = Picture { media_type: "image/png".into(), bytes: png_of(400, 200).into() };
        let small = small(&picture, 96).unwrap();
        assert_eq!((small.width, small.height), (96, 48));
        assert_eq!(&small.rgba[..4], &[255, 0, 0, 255]);
        let last = small.rgba.len() - 4;
        assert_eq!(&small.rgba[last..], &[0, 0, 255, 255]);
    }

    /// The picture a JPEG's bytes show, and whether it's baseline (SOF0) rather than progressive (SOF2).
    fn read_back(bytes: &[u8]) -> (usize, usize, Vec<u8>, bool) {
        let image = crate::quantise::read_jpeg(bytes).unwrap();
        let baseline = bytes.windows(2).any(|w| w == [0xFF, 0xC0]) && !bytes.windows(2).any(|w| w == [0xFF, 0xC2]);
        (image.width, image.height, image.rgba, baseline)
    }

    #[test]
    fn a_big_picture_for_the_tags_is_made_500_on_its_shorter_side_as_a_baseline_jpeg() {
        let big = Picture { media_type: "image/png".into(), bytes: png_of(1200, 2400).into() };
        let (w, h, bytes) = for_tags(&big, FOR_TAGS).unwrap();
        assert_eq!((w, h), (500, 1000));
        let (rw, rh, rgba, baseline) = read_back(&bytes);
        assert_eq!((rw, rh), (500, 1000));
        assert!(baseline, "a baseline JPEG, which every player can show");
        // Red above and blue below, as it was, with no rings at the edges of the picture.
        let near = |at: usize, want: [u8; 3]| rgba[at * 4..at * 4 + 3].iter().zip(want).all(|(&a, b)| a.abs_diff(b) <= 6);
        let at = |i: usize| &rgba[i * 4..i * 4 + 3];
        assert!(near(250 * 500 + 250, [255, 0, 0]) && near(0, [255, 0, 0]), "{:?} {:?}", at(250 * 500 + 250), at(0));
        assert!(near(750 * 500 + 250, [0, 0, 255]) && near(999 * 500 + 499, [0, 0, 255]), "{:?} {:?}", at(750 * 500 + 250), at(999 * 500 + 499));
        assert!(bytes.len() < 60_000, "{} bytes", bytes.len());
        // Wider than tall: 500 down.
        let wide = Picture { media_type: "image/png".into(), bytes: png_of(1000, 800).into() };
        assert_eq!(for_tags(&wide, FOR_TAGS).map(|(w, h, _)| (w, h)), Ok((625, 500)));
    }

    #[test]
    fn a_small_picture_for_the_tags_is_made_bigger_and_a_jpeg_scaled_again_stays_the_same_size() {
        let small = Picture { media_type: "image/png".into(), bytes: png_of(300, 300).into() };
        let (w, h, bytes) = for_tags(&small, FOR_TAGS).unwrap();
        assert_eq!((w, h), (500, 500));
        let again = Picture { media_type: "image/jpeg".into(), bytes: bytes.into() };
        assert_eq!(for_tags(&again, FOR_TAGS).map(|(w, h, _)| (w, h)), Ok((500, 500)));
    }

    #[test]
    fn a_see_through_picture_for_the_tags_is_put_on_white_and_other_data_is_refused() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[0u8; 64]).unwrap();
        let (_, _, jpeg) = for_tags(&Picture { media_type: "image/png".into(), bytes: bytes.into() }, 16).unwrap();
        let (_, _, rgba, _) = read_back(&jpeg);
        assert!(rgba.chunks(4).all(|p| p[..3].iter().all(|&c| c >= 250)), "white: {:?}", &rgba[..8]);
        assert!(for_tags(&Picture { media_type: String::new(), bytes: b"not a picture"[..].into() }, 500).is_err());
    }

    #[test]
    fn a_small_cover_is_kept_as_it_is_and_other_data_is_no_cover() {
        let picture = Picture { media_type: "image/png".into(), bytes: png_of(8, 8).into() };
        assert_eq!(small(&picture, 96).map(|s| (s.width, s.height)), Some((8, 8)));
        assert!(small(&Picture { media_type: String::new(), bytes: b"not a picture"[..].into() }, 96).is_none());
    }
}
