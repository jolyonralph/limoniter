//! SHAM, sliced HAM: a HAM6 picture whose 16 base colours change down the screen, a palette for each line (or each
//! pair of lines when interlaced), kept in a SHAM chunk beside the usual CMAP. The Amiga's copper changes the
//! colours as the screen is drawn, so a picture can have far more colours than plain HAM6's 16 bases allow.
//!
//! Reading is `ilbm`'s (a file with a SHAM chunk opens as the colours it shows). This writes one: for each line,
//! sixteen base colours are found from that line's colours, and the line is HAM-encoded with them.

use super::flatten;
use super::format::Kind;
use super::ilbm::{CAMG_HAM, CAMG_HIRES, CAMG_LACE, Chunk, Ilbm, Item};
use super::page::Page;
use super::palette::Rgb;
use crate::i18n::tr;

/// Whether the page can be saved as SHAM: a HAM6 picture.
pub fn supports(page: &Page) -> bool {
    page.format.kind == Kind::Ham6
}

/// A level of 0 to 255 as the 4-bit level the Amiga keeps, and back.
fn snap4(c: [f32; 3]) -> Rgb {
    c.map(|v| ((v / 17.0).round().clamp(0.0, 15.0) as u8) * 17)
}

/// The SHAM chunk's data: a version word (0) and a palette of 16 $0RGB words for each line group.
fn chunk_data(palettes: &[Vec<Rgb>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    for palette in palettes {
        for c in palette.iter().take(16) {
            let word = u16::from(c[0] >> 4) << 8 | u16::from(c[1] >> 4) << 4 | u16::from(c[2] >> 4);
            out.extend(word.to_be_bytes());
        }
    }
    out
}

/// The picture as a SHAM file: HAM6 values made line by line from the colours shown, with the palettes beside them.
pub fn sham_bytes(page: &Page) -> Result<Vec<u8>, String> {
    if !supports(page) {
        return Err(tr("A SHAM picture is made from a HAM6 picture.").to_string());
    }
    let (width, height) = (page.width, page.height);
    if width == 0 || height == 0 || width > 0xFFFF || height > 0xFFFF {
        return Err(tr("This picture is 0 pixels across or down.").to_string());
    }
    // The colours as painted, which a HAM picture's values are made from: each line is encoded again with its own palette.
    let rgb = flatten::composite_all(page).rgb;
    let interlaced = height >= 400;
    let per = if interlaced { 2 } else { 1 };
    let mut palettes: Vec<Vec<Rgb>> = Vec::new();
    let mut values = vec![0u16; width * height];
    for first in (0..height).step_by(per) {
        let last = (first + per).min(height);
        let pixels: Vec<[f32; 3]> = rgb[first * width..last * width].iter().map(|c| c.map(f32::from)).collect();
        let mut palette = crate::quantise::find_palette(&pixels, &[None; 16], &snap4, None);
        palette.resize(16, [0, 0, 0]);
        for row in first..last {
            super::ham_encode::encode_rows(&rgb, width, &palette, 4, &mut values, row..row + 1, &|_| 0, &super::ham_encode::Options::quick());
        }
        palettes.push(palette);
    }
    let mut camg = CAMG_HAM;
    if width >= 640 {
        camg |= CAMG_HIRES;
    }
    if interlaced {
        camg |= CAMG_LACE;
    }
    let aspect = if page.aspect >= 1.0 { ((10.0 * page.aspect).round().min(255.0) as u8, 10) } else { (10, (10.0 / page.aspect.max(0.04)).round().min(255.0) as u8) };
    let mut file = Ilbm::indexed(width, height, 6, &palettes[0], values.iter().map(|&v| v as u8).collect(), camg, aspect, true);
    let at = file.items.iter().position(|i| matches!(i, Item::Body)).unwrap_or(file.items.len());
    file.items.insert(at, Item::Raw(Chunk { id: *b"SHAM", data: chunk_data(&palettes) }));
    Ok(file.write())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;
    use crate::paint::format;
    use crate::paint::ilbm;
    use crate::paint::page::Surface;

    #[test]
    fn a_file_with_a_sham_chunk_is_drawn_with_each_lines_own_palette() {
        // Two lines of four pixels, every pixel base colour 1; line 0's colour 1 is red, line 1's is blue.
        let mut base = vec![[0u8, 0, 0]; 16];
        base[1] = [255, 255, 255];
        let mut file = Ilbm::indexed(4, 2, 6, &base, vec![1; 8], CAMG_HAM, (10, 10), false);
        let line = |r: u16, g: u16, b: u16| {
            let mut words = vec![0u16; 16];
            words[1] = r << 8 | g << 4 | b;
            words
        };
        let mut data = vec![0, 0];
        for words in [line(15, 0, 0), line(0, 0, 15)] {
            data.extend(words.iter().flat_map(|w| w.to_be_bytes()));
        }
        let at = file.items.iter().position(|i| matches!(i, Item::Body)).unwrap();
        file.items.insert(at, Item::Raw(Chunk { id: *b"SHAM", data }));
        let back = Ilbm::read(&file.write()).unwrap();
        let palettes = back.sham_palettes().unwrap();
        assert_eq!(palettes.len(), 2);
        assert_eq!(palettes[1][1], [0, 0, 255]);
        let colours = back.colours().unwrap();
        assert_eq!(colours[0], [255, 0, 0], "line 0 is red");
        assert_eq!(colours[7], [0, 0, 255], "line 1 is blue");
        let page = back.to_page().unwrap();
        assert_eq!(page.format.kind, Kind::TrueColour, "it opens as the colours it shows");
        assert_eq!(page.layers[0].surface, Surface::Rgb(colours));
    }

    #[test]
    fn an_interlaced_picture_has_a_palette_for_each_pair_of_lines() {
        let mut base = vec![[0u8, 0, 0]; 16];
        base[1] = [255, 255, 255];
        let mut file = Ilbm::indexed(2, 4, 6, &base, vec![1; 8], CAMG_HAM | CAMG_LACE, (10, 10), false);
        let mut data = vec![0, 0];
        for green in [0u16, 15] {
            let mut words = [0u16; 16];
            words[1] = green << 4;
            data.extend(words.iter().flat_map(|w| w.to_be_bytes()));
        }
        let at = file.items.iter().position(|i| matches!(i, Item::Body)).unwrap();
        file.items.insert(at, Item::Raw(Chunk { id: *b"SHAM", data }));
        let colours = Ilbm::read(&file.write()).unwrap().colours().unwrap();
        assert_eq!((colours[0], colours[3], colours[4], colours[7]), ([0, 0, 0], [0, 0, 0], [0, 255, 0], [0, 255, 0]));
    }

    /// A HAM6 page of 24 lines, each line drawn from its own set of colours, none of which the other lines share.
    fn sliced() -> Page {
        let mut page = new_page(format::preset("amiga-ham6").unwrap());
        let (w, h) = (page.width, page.height);
        let mut rgb = vec![[0u8; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let n = (x / 20) % 12;
                rgb[y * w + x] = [((y * 3 + n * 5) % 16) as u8 * 17, ((y * 7 + n * 3) % 16) as u8 * 17, ((y * 5 + n * 11) % 16) as u8 * 17];
            }
        }
        page.layers[0].surface = Surface::Rgb(rgb);
        page
    }

    #[test]
    fn a_sham_file_holds_each_lines_colours_much_closer_than_plain_ham6() {
        let page = sliced();
        let want = flatten::composite_all(&page).rgb;
        let bytes = sham_bytes(&page).unwrap();
        let file = Ilbm::read(&bytes).unwrap();
        assert!(file.is_ham() && file.header.planes == 6);
        assert_eq!(file.sham_palettes().unwrap().len(), page.height);
        let got = file.colours().unwrap();
        let error = |a: &[Rgb]| -> f64 { a.iter().zip(&want).map(|(p, q)| p.iter().zip(q).map(|(&x, &y)| f64::from(x.abs_diff(y))).sum::<f64>()).sum::<f64>() / want.len() as f64 };
        let plain = ilbm::ham_encode(&want, page.width, &page.palette.colours, 4);
        let mut shown = vec![[0u8; 3]; want.len()];
        ilbm::shade(&plain, &page.palette.colours, ilbm::Mode::Ham(4), page.width, |i, c| shown[i] = c);
        assert!(error(&got) < 3.0, "a line's twelve colours fit its sixteen: {}", error(&got));
        assert!(error(&got) < error(&shown), "sliced {} against plain {}", error(&got), error(&shown));
    }

    #[test]
    fn only_a_ham6_picture_can_be_saved_as_sham() {
        let page = new_page(format::preset("amiga-lores-pal").unwrap());
        assert!(sham_bytes(&page).is_err());
    }
}
