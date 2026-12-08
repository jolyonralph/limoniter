use super::*;

#[test]
fn the_own_font_has_printable_ascii_and_the_spectrums_pound_and_copyright() {
    let f = own_8x8();
    assert_eq!((f.width, f.height, f.depth), (8, 8, 1));
    for c in ' '..='~' {
        assert!(f.find_char(c).is_some(), "missing {c:?}");
    }
    assert!(f.find_char('\u{A3}').is_some() && f.find_char('\u{A9}').is_some());
    assert!(f.find_char(' ').unwrap().pixels.iter().all(|p| *p == 0));
    // Every other glyph is drawn, and no two letters are the same.
    let mut seen = std::collections::HashSet::new();
    for g in &f.glyphs {
        if g.key != Key::Char(' ') {
            assert!(g.pixels.iter().any(|p| *p != 0), "{:?} is blank", g.key);
            assert!(seen.insert(g.pixels.clone()), "{:?} repeats another glyph", g.key);
        }
    }
}

#[test]
fn a_font_file_reads_back_as_it_was_written() {
    let mut f = own_8x8();
    let mut brick = f.glyph_blank(Key::Name("brick".into()));
    brick.pixels[9] = 1;
    brick.pins.push(("spectrum".into(), 144));
    f.glyphs.push(brick);
    let back = Font::from_text(&f.to_text()).unwrap();
    assert_eq!(back, f);
}

#[test]
fn every_depth_and_multicolour_reads_back() {
    for (depth, multi, w) in [(2u8, true, 4usize), (2, false, 8), (4, false, 8), (8, false, 16)] {
        let mut f = Font::blank("T", w, 8, depth);
        f.multicolour = multi;
        f.palette = vec![[0, 0, 0], [255, 0, 128]];
        let mut g = f.glyph_blank(Key::Char('\u{1FB00}'));
        for (i, p) in g.pixels.iter_mut().enumerate() {
            *p = (i as u8) % f.most_colour().max(1);
        }
        f.glyphs.push(g);
        assert_eq!(Font::from_text(&f.to_text()).unwrap(), f, "depth {depth}");
    }
}

#[test]
fn bad_files_say_what_is_wrong() {
    assert!(Font::from_text("hello").is_err());
    assert!(Font::from_text("limoniter-font 1\nsize: 8x8\ndepth: 1\nglyph U+0041\n###\n").unwrap_err().contains("Line 5"));
    assert!(Font::from_text("limoniter-font 1\nsize: 8x8\ndepth: 3\n").is_err());
}

#[test]
fn packing_follows_the_machines_byte_layouts() {
    let mut f = Font::blank("T", 8, 8, 1);
    let mut g = f.glyph_blank(Key::Char('A'));
    g.pixels[0] = 1;
    g.pixels[7] = 1;
    assert_eq!(f.pack(&g)[0], 0b1000_0001);
    assert_eq!(f.unpack(&f.pack(&g)), g.pixels);
    f.depth = 2;
    f.width = 4;
    let g = Glyph { key: Key::Char('A'), pixels: (0..32).map(|i| (i % 4) as u8).collect(), pins: vec![] };
    assert_eq!(f.pack(&g)[0], 0b00_01_10_11);
    assert_eq!(f.glyph_bytes(), 8);
    f.depth = 4;
    f.width = 8;
    let g = Glyph { key: Key::Char('A'), pixels: (0..64).map(|i| (i % 16) as u8).collect(), pins: vec![] };
    assert_eq!(f.pack(&g)[0], 0x01);
    assert_eq!(f.glyph_bytes(), 32);
    assert_eq!(f.unpack(&f.pack(&g)), g.pixels);
}

#[test]
fn flips_turns_shifts_and_the_rest() {
    let p: Vec<u8> = (0..16).map(|i| u8::from(i == 1)).collect(); // 4x4, pixel at x1,y0
    assert_eq!(flip_across(&p, 4, 4)[2], 1);
    assert_eq!(flip_down(&p, 4, 4)[13], 1);
    assert_eq!(turn(&p, 4, 4)[3 * 4], 0);
    assert_eq!(turn(&p, 4, 4)[4 + 3], 1);
    let s = shift(&p, 4, 4, -2, 0);
    assert_eq!(s[3], 1);
    assert_eq!(invert(&[0, 1], 1), vec![1, 0]);
    assert_eq!(bold(&[0, 1, 0, 0], 4, 1, 1), vec![0, 1, 1, 0]);
    assert_eq!(shadow(&[1, 0, 0, 0], 2, 2), vec![1, 0, 0, 1]);
    assert_eq!(underline(&[0; 4], 2, 2), vec![0, 0, 1, 1]);
    let block = vec![1u8; 25];
    let o = outline(&block, 5, 5);
    assert_eq!(o[2 * 5 + 2], 0);
    assert_eq!(o[0], 1);
}

#[test]
fn variants_of_the_whole_set() {
    let f = own_8x8();
    let tall = f.variant(Variant::DoubleHeight);
    assert_eq!((tall.width, tall.height), (8, 16));
    assert_eq!(tall.glyphs.len(), f.glyphs.len());
    let a = f.find_char('A').unwrap();
    let ta = tall.find_char('A').unwrap();
    assert_eq!(&ta.pixels[0..8], &ta.pixels[8..16]);
    assert_eq!(&ta.pixels[0..8], &a.pixels[0..8]);
    let b = f.variant(Variant::Bold);
    let ones = |g: &Glyph| g.pixels.iter().filter(|p| **p != 0).count();
    assert!(ones(b.find_char('H').unwrap()) > ones(a) - 5 && ones(b.find_char('I').unwrap()) > ones(f.find_char('I').unwrap()));
    for v in Variant::ALL {
        let x = f.variant(v);
        assert_eq!(x.glyphs.len(), f.glyphs.len());
        assert!(x.name.ends_with(v.word()));
    }
    assert_ne!(f.variant(Variant::Italic).find_char('H').unwrap().pixels, f.find_char('H').unwrap().pixels);
}

#[test]
fn a_font_fits_other_cells() {
    let f = own_8x8();
    let a = f.find_char('A').unwrap();
    let multi = f.fitted(4, 8, 2, true);
    assert_eq!((multi.width, multi.height, multi.depth, multi.multicolour), (4, 8, 2, true));
    assert_eq!(multi.find_char('A').unwrap().pixels.len(), 32);
    assert!(multi.find_char('A').unwrap().pixels.iter().any(|p| *p != 0));
    let tall = f.fitted(8, 16, 1, false);
    assert_eq!(&tall.find_char('A').unwrap().pixels[..16], &[a.pixels[..8].to_vec(), a.pixels[..8].to_vec()].concat()[..]);
    let small = f.fitted(6, 8, 1, false);
    assert_eq!(small.find_char('A').unwrap().pixels[..6], a.pixels[..6]);
    let deep = f.fitted(8, 8, 4, false);
    assert_eq!(deep.find_char('A').unwrap().pixels, a.pixels);
}
