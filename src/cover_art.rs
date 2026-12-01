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
    let bytes = &picture.bytes[..];
    // The bytes say what they are; the tag's media type is only asked when they don't.
    let jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let png = bytes.starts_with(b"\x89PNG") || (!jpeg && picture.media_type.to_ascii_lowercase().contains("png"));
    let (width, height, rgba) = if png {
        crate::screen_designer::read_png(bytes).ok()?
    } else if jpeg || picture.media_type.to_ascii_lowercase().contains("jp") {
        let image = crate::quantise::read_jpeg(bytes).ok()?;
        (image.width, image.height, image.rgba)
    } else {
        return None;
    };
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    Some(shrink(width, height, &rgba, most.max(1)))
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

    #[test]
    fn a_small_cover_is_kept_as_it_is_and_other_data_is_no_cover() {
        let picture = Picture { media_type: "image/png".into(), bytes: png_of(8, 8).into() };
        assert_eq!(small(&picture, 96).map(|s| (s.width, s.height)), Some((8, 8)));
        assert!(small(&Picture { media_type: String::new(), bytes: b"not a picture"[..].into() }, 96).is_none());
    }
}
