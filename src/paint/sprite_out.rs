//! Amiga hardware sprites made from a Paint picture of up to four colours (or up to sixteen, as attached pairs): the
//! picture is cut into columns 16 pixels wide, each a sprite of any height, as the chip reads it (two control words,
//! a DATA and a DATB word for each row, and two zero words to end it). They are saved as a binary, or as source
//! (`dc.w` lines for the vasm and Devpac family, with the colour register writes for COLOR17 to 19 and on, which
//! `amiga_sprites` writes for the converter too).
//!
//! Colour 0 is see-through (and so is anything the layers leave empty). A sprite's colours are shared with the
//! sprite beside it (0 and 1 use COLOR17 to 19, 2 and 3 COLOR21 to 23, and so on), so every column here is given
//! the picture's colours; attached, the pair of sprites make colours 1 to 15 of COLOR17 to 31.

use super::flatten;
use super::page::Page;
use crate::amiga_planar::Chipset;
use crate::amiga_sprites::{self, SpriteSettings, SpriteWidth, Sprites};
use crate::i18n::tr;

/// The most rows a sprite can have: the chip counts lines in nine bits.
const MOST_ROWS: usize = 511;

/// Whether the page can be cut into sprites: a palette picture of 16 colours or fewer.
pub fn supports(page: &Page) -> bool {
    page.is_indexed() && !page.ham_values_mode() && page.palette.len() <= 16
}

/// The sprites of the picture: attached pairs when it has more than four colours.
pub fn make(page: &Page, chipset: Chipset) -> Result<Sprites, String> {
    if !supports(page) {
        return Err(tr("Sprites are made from a picture of 16 colours or fewer, in a palette.").to_string());
    }
    if page.height > MOST_ROWS {
        return Err(tr("A sprite can be up to 511 rows high.").to_string());
    }
    let attached = page.palette.len() > 4;
    let settings = SpriteSettings { attached, width: SpriteWidth::W16, ..SpriteSettings::default() };
    let flat = flatten::flatten(page);
    let (width, height) = (page.width, page.height);
    let values: Vec<u8> = (0..width * height).map(|i| if flat.alpha[i] == 0 { 0 } else { flat.index[i] }).collect();
    let columns = width.div_ceil(16);
    let mut sprites = Vec::new();
    for column in 0..columns {
        let hstart = settings.hstart.wrapping_add((column * 16) as u16);
        // Attached, the even sprite has the low two bits of a colour and the odd one (which says so) the high two.
        let halves: &[(u8, bool)] = if attached { &[(0, false), (2, true)] } else { &[(0, false)] };
        for &(shift, attach) in halves {
            let (pos, ctl) = amiga_sprites::control_words(settings.vstart, hstart, height, attach);
            let mut out = Vec::new();
            out.extend(pos.to_be_bytes());
            out.extend(ctl.to_be_bytes());
            for y in 0..height {
                for bit in [shift, shift + 1] {
                    let mut word = 0u16;
                    for b in 0..16 {
                        let x = column * 16 + b;
                        if x < width && values[y * width + x] >> bit & 1 != 0 {
                            word |= 0x8000 >> b;
                        }
                    }
                    out.extend(word.to_be_bytes());
                }
            }
            out.extend([0u8; 4]);
            sprites.push(out);
        }
    }
    // COLOR16 to 31: every group of four registers holds the picture's colours (colour 0 of a group is unused).
    let mut palette = vec![[0u8, 0, 0]; 16];
    for (i, c) in page.palette.colours.iter().enumerate() {
        if attached {
            palette[i] = *c;
        } else if i > 0 && i < 4 {
            (0..4).for_each(|g| palette[g * 4 + i] = *c);
        }
    }
    Ok(Sprites { width, height, settings, chipset, palette, values, sprites, rgba: Vec::new() })
}

/// The sprites one after another, as the chip reads them.
pub fn binary(page: &Page, chipset: Chipset) -> Result<Vec<u8>, String> {
    make(page, chipset).map(|s| amiga_sprites::sprites_raw(&s))
}

/// Source for the sprites, `dc.w` lines and the colour register writes, in the labels' name.
pub fn source(page: &Page, chipset: Chipset, name: &str) -> Result<String, String> {
    make(page, chipset).map(|s| amiga_sprites::sprites_source(&s, name, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::page::Surface;

    fn page(width: usize, height: usize, colours: usize, f: impl Fn(usize, usize) -> u8) -> Page {
        let mut format = Format::custom(width, height, colours);
        format.palette = (0..colours).map(|i| [(i * 16) as u8, (i * 8) as u8, 255u8.wrapping_sub((i * 10) as u8)]).collect();
        let mut page = Page::new(format);
        page.layers[0].surface = Surface::Indexed((0..width * height).map(|i| f(i % width, i / width)).collect());
        page
    }

    #[test]
    fn a_16_by_2_sprite_has_the_control_words_and_data_the_chip_reads() {
        let p = page(16, 2, 4, |x, y| if y == 1 { 3 } else { [1, 2, 3][x.min(2)] * u8::from(x < 3) });
        let bytes = binary(&p, Chipset::Ocs).unwrap();
        let words: Vec<u16> = bytes.chunks(2).map(|w| u16::from_be_bytes([w[0], w[1]])).collect();
        assert_eq!(words, vec![0x2C40, 0x2E01, 0xA000, 0x6000, 0xFFFF, 0xFFFF, 0, 0], "SPRxPOS, SPRxCTL, row 0 DATA and DATB, row 1, the end");
    }

    #[test]
    fn a_wider_picture_is_a_sprite_for_each_16_pixels_side_by_side() {
        let p = page(40, 3, 4, |x, _| (x % 4) as u8);
        let s = make(&p, Chipset::Ocs).unwrap();
        assert_eq!(s.sprites.len(), 3);
        let pos: Vec<u16> = s.sprites.iter().map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
        assert_eq!(pos, vec![0x2C40, 0x2C48, 0x2C50], "16 pixels, or 8 positions, apart");
        assert_eq!(binary(&p, Chipset::Ocs).unwrap().len(), 3 * (4 + 3 * 4 + 4));
        // Columns past the picture's edge are clear: the third sprite holds pixels 32 to 39 only.
        let third = &s.sprites[2];
        assert_eq!(u16::from_be_bytes([third[4], third[5]]), 0b0101_0101_0000_0000, "DATA: the low bit of 0 1 2 3 repeated");
    }

    #[test]
    fn sixteen_colours_are_attached_pairs_with_the_high_bits_in_the_odd_sprite() {
        let p = page(16, 1, 16, |x, _| x as u8);
        let s = make(&p, Chipset::Ocs).unwrap();
        assert_eq!(s.sprites.len(), 2);
        let odd = &s.sprites[1];
        assert_eq!(u16::from_be_bytes([odd[2], odd[3]]) & 0x80, 0x80, "the odd sprite is attached");
        assert_eq!(u16::from_be_bytes([s.sprites[0][2], s.sprites[0][3]]) & 0x80, 0);
        // Pixel 15 is colour 15: every bit set in both sprites; pixel 4 (0b0100) sets only the odd sprite's DATA.
        let word = |b: &[u8], i: usize| u16::from_be_bytes([b[4 + i * 2], b[5 + i * 2]]);
        assert_eq!(word(&s.sprites[0], 0) & 1, 1);
        assert_eq!(word(&s.sprites[1], 0) >> 11 & 1, 1);
        assert_eq!(word(&s.sprites[0], 0) >> 11 & 1, 0);
    }

    #[test]
    fn the_source_has_the_words_and_the_colour_registers() {
        let p = page(16, 2, 4, |x, _| (x % 4) as u8);
        let text = source(&p, Chipset::Ocs, "Ship").unwrap();
        assert!(text.contains("dc.w    $2c40,$2e01"), "{text}");
        assert!(text.contains("COLOR17") && text.contains("COLOR19"), "{text}");
        assert!(!text.contains("COLOR21"), "one pair of sprites uses COLOR17 to 19 only");
    }

    #[test]
    fn more_than_sixteen_colours_or_a_picture_of_colours_are_refused() {
        assert!(make(&page(16, 2, 32, |_, _| 0), Chipset::Ocs).is_err());
        let mut tc = page(16, 2, 4, |_, _| 0);
        tc.layers[0].surface = Surface::Rgb(vec![[0, 0, 0]; 32]);
        tc.format.kind = crate::paint::format::Kind::TrueColour;
        assert!(make(&tc, Chipset::Ocs).is_err());
    }
}
