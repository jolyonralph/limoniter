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

/// The widths of AAA's own sprites.
pub const AAA_WIDTHS: [usize; 3] = [32, 64, 128];

/// The most rows one of those can have, for its eleven bits.
const MOST_AAA_ROWS: usize = 2047;

/// Where they're put: the first line, and pixel, of the picture on the 640x480 screen of the AAA Programming Manual.
const AAA_PLACE: (usize, usize) = (40, 258);

/// What the chips have to be told of a width before they fetch the first of a sprite, in its position register.
fn aaa_width_bits(wide: usize) -> u32 {
    match wide {
        128 => 1 << 28,
        64 => 1 << 27,
        _ => 0,
    }
}

/// How many of AAA's sprites the page takes at a width.
pub fn aaa_count(page: &Page, wide: usize) -> usize {
    page.width.div_ceil(wide) * if page.palette.len() > 4 { 2 } else { 1 }
}

/// AAA's sprites of the picture, `wide` pixels each and side by side: for each its position and its control, then the two
/// planes of each row, then two of nothing, every one of them as long as a row of a plane. `fine` has a pixel as small as
/// high resolution's, and otherwise it's two of those.
pub fn aaa(page: &Page, wide: usize, fine: bool) -> Result<Vec<Vec<u8>>, String> {
    if !supports(page) {
        return Err(tr("Sprites are made from a picture of 16 colours or fewer, in a palette.").to_string());
    }
    if page.height > MOST_AAA_ROWS - AAA_PLACE.0 {
        return Err(tr("That's too many rows for a sprite.").to_string());
    }
    let flat = flatten::flatten(page);
    let attached = page.palette.len() > 4;
    let row = wide / 8;
    let mut sprites = Vec::new();
    for column in 0..page.width.div_ceil(wide) {
        let first = AAA_PLACE.1 + column * wide * if fine { 1 } else { 2 };
        for (shift, joined) in [(0, false), (2, true)].into_iter().take(if attached { 2 } else { 1 }) {
            let position = aaa_width_bits(wide) | (AAA_PLACE.0 as u32) << 16 | (AAA_PLACE.0 + page.height) as u32;
            let control = u32::from(joined) << 23 | u32::from(fine) << 16 | (first as u32 & 0x7FF);
            let mut out = vec![0; row * 2 * (page.height + 2)];
            out[..4].copy_from_slice(&position.to_be_bytes());
            out[row..row + 4].copy_from_slice(&control.to_be_bytes());
            for y in 0..page.height {
                for x in 0..wide.min(page.width - column * wide) {
                    let at = y * page.width + column * wide + x;
                    let pen = if flat.alpha[at] == 0 { 0 } else { flat.index[at] >> shift };
                    for plane in 0..2 {
                        out[row * (2 + y * 2 + plane) + x / 8] |= (pen >> plane & 1) << (7 - x % 8);
                    }
                }
            }
            sprites.push(out);
        }
    }
    Ok(sprites)
}

/// Source for those: a table of where each starts, what their position registers have to be told first, the colours for
/// AAA's table from 17, and the sprites.
pub fn aaa_source(page: &Page, wide: usize, fine: bool, name: &str) -> Result<String, String> {
    use std::fmt::Write;
    let sprites = aaa(page, wide, fine)?;
    let attached = page.palette.len() > 4;
    let id = crate::quantise::identifier(name);
    let mut out = String::new();
    let _ = writeln!(out, "; {} by {}: {} of AAA's sprites, {wide} pixels wide{}.", page.width, page.height, sprites.len(), if attached { ", joined in pairs for 15 colours" } else { "" });
    if sprites.len() > 8 {
        let _ = writeln!(out, "; That's more than the eight there are: the rest would have to be used again further down the screen.");
    }
    let _ = writeln!(out, "{id}_HEIGHT  equ {}\n{id}_SPRITES equ {}", page.height, sprites.len());
    let _ = writeln!(out, "\n; Put this in each one's SPRxPOSX in the copper list, so that its width is known before the first of it's fetched.");
    let _ = writeln!(out, "{id}_WIDTH   equ ${:08x}", aaa_width_bits(wide));
    let _ = writeln!(out, "\n; Where each starts, for SPRPTX onwards. Point those you don't use at a few longwords of 0.\n{id}_table:");
    for n in 0..sprites.len() {
        let _ = writeln!(out, "        dc.l    {id}_spr{n}");
    }
    let _ = writeln!(out, "\n; Their colours, 17 to 31, for COLORNW+(17*4).\n{id}_colours:");
    // Unless they're joined, each pair of sprites has the same three, and what's between is nobody's.
    let colours: Vec<[u8; 3]> = (1..16).map(|pen| page.palette.colours.get(if attached { pen } else { pen % 4 }).copied().unwrap_or_default()).collect();
    for line in colours.chunks(5) {
        let line: Vec<String> = line.iter().map(|[r, g, b]| format!("$00{r:02x}{g:02x}{b:02x}")).collect();
        let _ = writeln!(out, "        dc.l    {}", line.join(","));
    }
    let _ = writeln!(out, "\n        section {id}_data,data_c");
    if wide > 32 {
        let _ = writeln!(out, "; The chips want these at a multiple of 16, and a system puts a section at a multiple of 8: copy them if it's not.");
    }
    for (n, sprite) in sprites.iter().enumerate() {
        let _ = writeln!(out, "        cnop    0,{}\n{id}_spr{n}:", if wide > 32 { 16 } else { 4 });
        out.push_str(&amiga_sprites::dc_words(sprite));
    }
    Ok(out)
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

    #[test]
    fn aaas_have_a_longword_or_more_for_everything() {
        let p = page(40, 3, 4, |x, _| (x % 4) as u8);
        let sprites = aaa(&p, 32, false).unwrap();
        assert_eq!(sprites.iter().map(Vec::len).collect::<Vec<_>>(), [40, 40]);
        let longs = |sprite: &[u8]| sprite.as_chunks::<4>().0.iter().map(|long| u32::from_be_bytes(*long)).collect::<Vec<_>>();
        assert_eq!(longs(&sprites[0])[..4], [40 << 16 | 43, 258, 0x5555_5555, 0x3333_3333]);
        assert_eq!(longs(&sprites[1])[..4], [40 << 16 | 43, 258 + 64, 0x5500_0000, 0x3300_0000]);
        assert_eq!(longs(&sprites[1])[8..], [0, 0]);
        let p = page(100, 2, 16, |x, _| (x % 16) as u8);
        let sprites = aaa(&p, 128, true).unwrap();
        assert_eq!((sprites.len(), sprites[0].len()), (2, 32 + 2 * 32 + 32));
        assert_eq!(longs(&sprites[1])[..9], [1 << 28 | 40 << 16 | 42, 0, 0, 0, 1 << 23 | 1 << 16 | 258, 0, 0, 0, 0x0F0F_0F0F]);
        assert!(aaa_source(&p, 128, true, "Ship").unwrap().contains("Ship_WIDTH   equ $10000000"));
    }
}
