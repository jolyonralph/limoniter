use super::*;
use crate::lfont::{own_8x8, Variant};

fn full() -> Font {
    // 256 glyphs, characters then named, for the file kinds that want a count.
    let mut f = own_8x8();
    let mut n = 0;
    while f.glyphs.len() < 256 {
        let mut g = f.glyph_blank(Key::Name(format!("extra{n}")));
        g.pixels[n % 64] = 1;
        f.glyphs.push(g);
        n += 1;
    }
    f
}

#[test]
fn raw_bytes_in_the_font_order_or_a_machines() {
    let f = own_8x8();
    let own = raw_bytes(&f, None, None);
    assert_eq!(own.len(), f.glyphs.len() * 8);
    let zx = raw_bytes(&f, crate::font_map::machine("spectrum"), None);
    assert_eq!(zx.len(), 768);
    assert_eq!(&zx[(65 - 32) * 8..(66 - 32) * 8], &f.pack(f.find_char('A').unwrap())[..]);
    let prg = prg_bytes(&f, crate::font_map::machine("c64-upper"), 0x3000);
    assert_eq!(&prg[..2], &[0x00, 0x30]);
    assert_eq!(prg.len(), 2 + 128 * 8);
}

#[test]
fn chr_tiles_keep_two_bitplanes_and_read_back() {
    let mut f = Font::blank("T", 8, 8, 2);
    let mut g = f.glyph_blank(Key::Name("a".into()));
    g.pixels = (0..64).map(|i| (i % 4) as u8).collect();
    f.glyphs.push(g.clone());
    let bytes = chr2_bytes(&f, None).unwrap();
    assert_eq!(bytes.len(), 16);
    assert_eq!(bytes[0], 0b0101_0101);
    assert_eq!(bytes[8], 0b0011_0011);
    assert_eq!(chr2_font(&bytes).glyphs[0].pixels, g.pixels);
    assert!(chr2_bytes(&Font::blank("T", 8, 8, 4), None).is_err());
}

#[test]
fn psf_both_versions_read_back_with_their_characters() {
    let f = full();
    for version in [1, 2] {
        let bytes = psf_bytes(&f, version).unwrap();
        let back = psf_font(&bytes).unwrap();
        assert_eq!(back.glyphs.len(), 256);
        assert_eq!(back.find_char('A').unwrap().pixels, f.find_char('A').unwrap().pixels, "version {version}");
        assert!(back.find_char('\u{A3}').is_some());
    }
    assert!(psf_bytes(&own_8x8(), 1).is_err(), "PSF 1 needs 256 glyphs");
    assert!(psf_bytes(&own_8x8(), 2).is_ok());
    assert!(psf_font(b"nonsense").is_err());
    let tall = own_8x8().variant(Variant::DoubleHeight);
    let back = psf_font(&psf_bytes(&tall, 2).unwrap()).unwrap();
    assert_eq!((back.width, back.height), (8, 16));
}

#[test]
fn bdf_reads_back() {
    let f = own_8x8();
    let bytes = bdf_bytes(&f).unwrap();
    let back = bdf_font(&String::from_utf8(bytes).unwrap()).unwrap();
    assert_eq!(back.glyphs.len(), f.glyphs.len());
    assert_eq!(back.find_char('g').unwrap().pixels, f.find_char('g').unwrap().pixels);
    assert!(bdf_font("nothing").is_err());
    assert!(bdf_bytes(&Font::blank("T", 8, 8, 4)).is_err());
}

#[test]
fn the_reader_knows_files_by_their_first_bytes() {
    let f = own_8x8();
    assert_eq!(read(f.to_text().as_bytes(), "a.lfont").unwrap(), f);
    assert!(read(&psf_bytes(&full(), 2).unwrap(), "a.psf").is_ok());
    assert!(read(&bdf_bytes(&f).unwrap(), "a.bdf").is_ok());
    assert!(read(&[0; 32], "a.chr").is_ok());
    assert!(read(b"???", "a.xyz").is_err());
}

#[test]
fn source_comes_in_the_assemblers_forms() {
    let f = own_8x8();
    let text = source(&f, crate::font_map::machine("spectrum"), "font", crate::table_gen::Form::Z80);
    assert!(text.contains("font"));
    assert!(text.lines().count() > 90);
}
