//! Saving a picture with see-through places: a New picture that starts clear, flattening onto a palette colour, PNG
//! alpha and tRNS, the IFF mask plane, and a sprite with its mask (set where solid, or inverted).

use super::files::{self, FileKind};
use super::format::Format;
use super::page::{Ink, Page};
use super::palette::starting_colours;
use super::raw::{self, MaskFrom};
use super::seethrough::{self, Choice, Handling};

/// 8 by 2, starting clear, with pixels 0 and 3 of the first row painted in colours 5 and 6.
fn clear_picture() -> Page {
    let mut f = Format::custom(8, 2, 8);
    f.palette = starting_colours(8);
    f.starts_clear = true;
    let mut page = Page::new(f);
    page.stroke("dots", |p| {
        p.plot(0, 0, Ink::Index(5));
        p.plot(3, 0, Ink::Index(6));
    });
    page
}

fn choice(handling: Handling) -> Choice {
    Choice { handling, colour: 0, index: 0, inverted: false, colour_key: false }
}

#[test]
fn a_new_picture_that_starts_clear_is_all_see_through_until_painted() {
    let page = Page::new({
        let mut f = Format::custom(4, 4, 8);
        f.starts_clear = true;
        f
    });
    assert!(page.layers[0].mask.iter().all(|&m| m == 0));
    assert!(files::has_transparency(&page));
    assert!(seethrough::solid(&page).iter().all(|&s| !s));
}

#[test]
fn flattening_puts_the_chosen_palette_index_in_every_see_through_place() {
    let page = clear_picture();
    let out = seethrough::prepare(&page, &Choice { colour: 3, ..choice(Handling::Flatten) }, FileKind::Bmp);
    assert!(out.mask.is_none());
    assert!(out.page.layers[0].mask.iter().all(|&m| m == 255));
    assert_eq!(out.page.layers[0].ink_at(0, 0), Some(Ink::Index(5)), "what was painted stays");
    assert_eq!(out.page.layers[0].ink_at(1, 0), Some(Ink::Index(3)));
    assert_eq!(out.page.layers[0].ink_at(7, 1), Some(Ink::Index(3)));
    assert!(!files::has_transparency(&out.page));
}

#[test]
fn a_formats_without_see_through_cant_keep_and_flattens_instead() {
    let page = clear_picture();
    assert!(!seethrough::can_keep(FileKind::Jpeg) && !seethrough::can_keep(FileKind::Pcx) && seethrough::can_keep(FileKind::Png));
    let out = seethrough::prepare(&page, &Choice { colour: 2, ..choice(Handling::Keep) }, FileKind::Pcx);
    assert_eq!(out.page.layers[0].ink_at(1, 1), Some(Ink::Index(2)));
    assert_eq!(seethrough::Choice::first(FileKind::Jpeg, 4).handling, Handling::Flatten);
    assert_eq!(seethrough::Choice::first(FileKind::Png, 4).handling, Handling::Keep);
}

#[test]
fn a_picture_with_nothing_see_through_is_left_alone() {
    let mut page = clear_picture();
    page.stroke("all", |p| {
        for y in 0..2 {
            for x in 0..8 {
                p.plot(x, y, Ink::Index(1));
            }
        }
    });
    let out = seethrough::prepare(&page, &choice(Handling::Sprite), FileKind::Png);
    assert!(out.mask.is_none());
    assert_eq!(out.page.layers[0], page.layers[0]);
}

#[test]
fn a_png_keeps_the_alpha() {
    let page = clear_picture();
    let (w, h, rgba) = files::decode_rgba(&files::png_bytes(&page).unwrap()).unwrap();
    assert_eq!((w, h), (8, 2));
    assert_eq!(rgba[3], 255, "the painted pixel is solid");
    assert_eq!(rgba[4 + 3], 0, "the next is clear");
    assert_eq!(rgba[(8 + 7) * 4 + 3], 0);
}

#[test]
fn an_indexed_png_says_which_entry_is_clear_with_a_trns_chunk() {
    let page = clear_picture();
    let bytes = seethrough::keep_png(&page, 0).expect("a paletted picture").unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    let reader = decoder.read_info().unwrap();
    let info = reader.info();
    assert_eq!(info.color_type, png::ColorType::Indexed);
    let trns = info.trns.as_ref().expect("a tRNS chunk");
    assert_eq!(trns[0], 0, "index 0 is the clear one, as chosen");
    // Read back, it has the same holes.
    let again = files::load("x.png", bytes).unwrap();
    let want = seethrough::solid(&page);
    assert_eq!(seethrough::solid(&again), want);
}

#[test]
fn the_clear_entry_is_one_no_solid_pixel_uses() {
    let mut page = clear_picture();
    page.stroke("zero", |p| {
        p.plot(1, 0, Ink::Index(0));
    });
    let bytes = seethrough::keep_png(&page, 0).unwrap().unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().unwrap();
    let trns = reader.info().trns.as_ref().unwrap().to_vec();
    let clear = trns.iter().position(|&a| a == 0).unwrap();
    assert_ne!(clear, 0, "colour 0 is in use by a solid pixel");
    assert_eq!(seethrough::solid(&files::load("x.png", bytes).unwrap()), seethrough::solid(&page));
}

#[test]
fn an_iff_mask_plane_round_trips() {
    let page = clear_picture();
    let bytes = files::iff_bytes(&page, None).unwrap();
    let again = files::load("x.iff", bytes).unwrap();
    assert_eq!(again.layers[0].mask, page.layers[0].mask);
    assert_eq!(again.layers[0].ink_at(3, 0), Some(Ink::Index(6)));
}

#[test]
fn an_iff_with_a_transparent_colour_says_which_index() {
    let page = clear_picture();
    let out = seethrough::prepare(&page, &Choice { index: 7, colour_key: true, ..choice(Handling::Keep) }, FileKind::Iff);
    let again = files::load("x.iff", files::iff_bytes(&out.page, None).unwrap()).unwrap();
    assert_eq!(again.palette.transparent, Some(7));
}

#[test]
fn a_sprite_has_the_chosen_index_in_its_clear_places_and_a_mask_set_where_solid() {
    let page = clear_picture();
    let out = seethrough::prepare(&page, &Choice { index: 2, ..choice(Handling::Sprite) }, FileKind::Png);
    assert_eq!(out.page.layers[0].ink_at(1, 0), Some(Ink::Index(2)));
    assert_eq!(out.page.layers[0].ink_at(0, 0), Some(Ink::Index(5)));
    let mask = out.mask.unwrap();
    assert_eq!(&mask[..8], &[true, false, false, true, false, false, false, false]);
    assert!(mask[8..].iter().all(|&m| !m));
    // As bytes: the first pixel in the top bit, a row at a time.
    assert_eq!(seethrough::mask_bytes(8, 2, &mask, false, 1), [0b1001_0000, 0]);
    assert_eq!(seethrough::mask_bytes(8, 2, &mask, true, 2), [0b0110_1111, 0, 0xFF, 0], "inverted, rows of a word");
}

#[test]
fn the_mask_file_is_a_one_bit_picture_beside_the_picture() {
    let page = clear_picture();
    let mask = seethrough::prepare(&page, &choice(Handling::Sprite), FileKind::Png).mask.unwrap();
    let png = seethrough::mask_png(8, 2, &mask, false).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&png)).read_info().unwrap();
    assert_eq!((reader.info().color_type, reader.info().bit_depth), (png::ColorType::Grayscale, png::BitDepth::One));
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut buf).unwrap();
    assert_eq!(buf[0], 0b1001_0000);
    let inverted = seethrough::mask_png(8, 2, &mask, true).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&inverted)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut buf).unwrap();
    assert_eq!(buf[0], 0b0110_1111);
    // An IFF picture's mask is an IFF of one plane: white where solid.
    let iff = seethrough::mask_iff(8, 2, &mask, false).unwrap();
    let back = files::load("m.iff", iff).unwrap();
    assert_eq!(back.palette.len(), 2);
    assert_eq!(back.layers[0].ink_at(0, 0), Some(Ink::Index(1)));
    assert_eq!(back.layers[0].ink_at(1, 0), Some(Ink::Index(0)));
    assert_eq!(seethrough::mask_name("hero", FileKind::Iff), "hero_mask.iff");
    assert_eq!(seethrough::mask_name("hero", FileKind::Bmp), "hero_mask.png");
}

#[test]
fn the_raw_export_puts_the_mask_before_or_after_and_inverts_it() {
    let page = clear_picture();
    let base = raw::Options { planes: Some(3), padding: raw::Padding::Byte, mask: Some(MaskFrom::Layers), clear_as: 1, ..Default::default() };
    let after = raw::export(&page, &base).unwrap();
    assert_eq!(after.data.len(), (3 * 2) + 2, "three planes and the mask, a byte to a row");
    // Colour 5 is 101 and 6 is 110; the clear places take colour 1 (plane 0 set).
    let plane0_row0 = after.data[0];
    assert_eq!(plane0_row0, 0b1110_1111, "5 has bit 0, 6 hasn't, the clear ones (colour 1) have");
    assert_eq!(*after.data.last().unwrap(), 0, "the second row's mask: nothing solid");
    assert_eq!(after.data[6], 0b1001_0000, "the first row's mask is set where it's solid");
    let before = raw::export(&page, &raw::Options { mask_before: true, ..base.clone() }).unwrap();
    assert_eq!(&before.data[..2], &after.data[6..8]);
    assert_eq!(&before.data[2..], &after.data[..6]);
    let inverted = raw::export(&page, &raw::Options { mask_inverted: true, ..base.clone() }).unwrap();
    assert_eq!(inverted.data[6], 0b0110_1111);
    // Row by row, before each row's planes.
    let rows = raw::export(&page, &raw::Options { mask_at: raw::MaskAt::Interleaved, mask_before: true, ..base }).unwrap();
    assert_eq!(rows.data[0], 0b1001_0000);
    assert_eq!(rows.data[4], 0, "the second row's mask comes before its planes");
}
