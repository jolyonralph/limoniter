use super::*;

fn hack() -> Face {
    Face::Outline { family: "Hack".to_string(), file: None }
}

#[test]
fn an_outline_font_is_drawn_into_cells() {
    let f = from_outline(&hack(), 8, 8, &latin_chars(), 100);
    assert_eq!((f.width, f.height, f.depth), (8, 8, 1));
    assert!(f.find_char(' ').unwrap().pixels.iter().all(|p| *p == 0), "the space is blank");
    for c in ['A', 'e', '0', '#'] {
        assert!(f.find_char(c).unwrap().pixels.iter().any(|p| *p != 0), "{c} is blank");
    }
    assert_ne!(f.find_char('A').unwrap().pixels, f.find_char('B').unwrap().pixels);
    // A taller cell draws bigger letters.
    let tall = from_outline(&hack(), 8, 16, &['A'], 100);
    let rows = |g: &Glyph, w: usize| g.pixels.chunks(w).filter(|r| r.iter().any(|p| *p != 0)).count();
    assert!(rows(tall.find_char('A').unwrap(), 8) > rows(f.find_char('A').unwrap(), 8));
    // It maps onto a machine like any other font.
    let c = crate::font_map::compile(&f, crate::font_map::machine("spectrum").unwrap(), None);
    assert!(c.code_of(&Key::Char('A'), &f) == Some(65));
}
