//! CGA's composite colour. On an NTSC composite monitor the 640x200 one-bit mode is not black and white: the colour
//! carrier runs at one quarter of the pixel clock, so every four pixels are one cycle of it, and what the four are
//! (16 patterns) decides the colour that is seen. The picture stays one bit a pixel; here is what it looks like.
//!
//! The decode is a simple, documented model, not a measurement. The four samples of a group are 0 or 1 volts. The
//! brightness (Y) is their mean. The carrier is their sum turned by the colour burst's phase: sample k is multiplied
//! by a unit vector at k quarter turns, and the sum's two parts are I and Q, scaled by `CHROMA` (a pattern of one or
//! three set pixels has a sum of length 1, a pair of neighbours 1.41, and 0000, 1111 and 1010 or 0101 have none and
//! are black, white and grey). `BURST` turns the hues so that two set pixels followed by two clear ones (1100) are
//! orange, as on the IBM CGA. The usual YIQ to RGB matrix finishes it. The published tables measured from real cards
//! (reenigne's, and DOSBox's composite mode, which many programs of the time were drawn against) differ a little
//! in their hues; a table of those can replace `artifact_colours` without anything else changing.

use super::page::Page;
use super::palette::Rgb;

/// How strongly the carrier shows, as a part of the full range of I and Q.
const CHROMA: f32 = 0.19;
/// The burst's turn, in degrees.
const BURST: f32 = -25.0;

/// The colour seen for each of the 16 patterns of four pixels: pattern `n` has its leftmost pixel in bit 3 and its
/// rightmost in bit 0, so that `0b1100` is two pixels on and then two off.
pub fn artifact_colours() -> [Rgb; 16] {
    let mut out = [[0u8; 3]; 16];
    for (n, slot) in out.iter_mut().enumerate() {
        let (mut i, mut q, mut ones) = (0.0f32, 0.0f32, 0u32);
        for k in 0..4 {
            if n >> (3 - k) & 1 == 1 {
                ones += 1;
                let turn = (k as f32 * 90.0 + BURST).to_radians();
                i += turn.cos();
                q += turn.sin();
            }
        }
        let y = ones as f32 / 4.0;
        let (i, q) = (i * CHROMA, q * CHROMA);
        let rgb = [y + 0.956 * i + 0.621 * q, y - 0.272 * i - 0.647 * q, y - 1.106 * i + 1.703 * q];
        *slot = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    out
}

/// The four pixels (clear or set, left to right) that make this artifact colour.
pub fn pattern_of(colour: u8) -> [u8; 4] {
    [colour >> 3 & 1, colour >> 2 & 1, colour >> 1 & 1, colour & 1]
}

/// Replaces the colours of rows `y0..y1` of a flattened one-bit picture with what a composite monitor shows.
pub fn show_rows(width: usize, index: &[u8], rgb: &mut [Rgb], y0: usize, y1: usize) {
    let colours = artifact_colours();
    for y in y0..y1 {
        for g in 0..width / 4 {
            let at = y * width + g * 4;
            let n = (0..4).fold(0usize, |n, k| n << 1 | usize::from(index[at + k] & 1));
            rgb[at..at + 4].fill(colours[n]);
        }
    }
}

/// Whether a picture is one that shows in artifact colours.
pub fn is_composite(page: &Page) -> bool {
    page.format.composite && page.is_indexed() && page.width.is_multiple_of(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;
    use crate::paint::format::preset;
    use crate::paint::page::{Ink, Surface};
    use crate::paint::{files, flatten, raster};

    #[test]
    fn the_sixteen_colours_have_black_white_and_grey_where_there_is_no_carrier() {
        let c = artifact_colours();
        assert_eq!((c[0], c[15]), ([0, 0, 0], [255, 255, 255]));
        assert!(c[0b1010].iter().all(|&v| v == c[0b1010][0]) && c[0b0101] == c[0b1010]);
        assert!((120..136).contains(&c[0b1010][0]));
        // The others have a colour, and the ones with the same brightness are different hues.
        assert!(c[0b1100][0] > c[0b1100][2], "two on, two off is orange");
        assert_ne!(c[0b1100], c[0b0110]);
        let mut all = c.to_vec();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 15, "1010 and 0101 are the same grey");
    }

    #[test]
    fn a_pattern_is_what_it_is_called() {
        assert_eq!(pattern_of(0b1100), [1, 1, 0, 0]);
        for n in 0..16u8 {
            assert_eq!(pattern_of(n).iter().fold(0u8, |a, &b| a << 1 | b), n);
        }
    }

    #[test]
    fn the_canvas_and_the_png_show_the_artifact_colours() {
        let mut page = new_page(preset("pc-cga-composite").unwrap());
        assert!(is_composite(&page));
        if let Surface::Indexed(v) = &mut page.layers[0].surface {
            v[0] = 1;
            v[1] = 1;
        }
        let shown = flatten::flatten_shown(&page);
        let orange = artifact_colours()[0b1100];
        assert_eq!(&shown.rgb[..4], &[orange; 4]);
        assert_eq!(shown.index[0], 1, "the page stays one bit");
        let png = files::png_bytes(&page).unwrap();
        let (w, _, rgba) = files::decode_rgba(&png).unwrap();
        assert_eq!(&rgba[..3], &orange);
        assert_eq!(w, 640);
    }

    #[test]
    fn the_artifact_ink_writes_the_pattern_of_its_colour() {
        let mut page = new_page(preset("pc-cga-composite").unwrap());
        page.artifact = 0b1001;
        page.stroke("Line", |p| p.plot_all(&raster::line((0, 3), (11, 3)), Ink::Index(1)));
        let row: Vec<u8> = flatten::flatten(&page).index[3 * 640..3 * 640 + 12].to_vec();
        assert_eq!(row, [1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1]);
        // Black stays black, and white with the default artifact colour is plain white.
        let mut plain = new_page(preset("pc-cga-composite").unwrap());
        plain.stroke("Line", |p| p.plot_all(&raster::line((0, 0), (7, 0)), Ink::Index(1)));
        assert_eq!(&flatten::flatten(&plain).index[..8], &[1; 8]);
    }
}
