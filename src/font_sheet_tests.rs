use super::*;
use crate::lfont::own_8x8;

#[test]
fn the_sheet_is_the_fonts_glyphs_in_a_grid_and_reads_back() {
    let f = own_8x8();
    let info = SheetInfo::new(f.clone(), None, 16);
    assert_eq!(info.columns, 16);
    assert_eq!(info.cells.len(), f.glyphs.len() + 16);
    let px = info.pixels();
    assert_eq!(px.len(), info.width() * info.height());
    assert_eq!(info.read_back(&px), f, "an untouched sheet gives the font back");
    // Paint in a free cell and in a glyph.
    let mut px = px;
    let free = f.glyphs.len();
    let (x, y) = ((free % 16) * 8, (free / 16) * 8);
    px[y * info.width() + x] = 1;
    let back = info.read_back(&px);
    assert_eq!(back.glyphs.len(), f.glyphs.len() + 1);
    assert!(back.glyphs.last().unwrap().pixels[0] == 1);
    assert_eq!(info.cell_at(x, y), Some(free));
}

#[test]
fn in_a_machines_order_the_cells_are_its_codes() {
    let f = own_8x8();
    let zx = font_map::machine("spectrum").unwrap();
    let info = SheetInfo::new(f.clone(), Some(zx), 0);
    assert_eq!(info.codes[0], Some(32));
    assert_eq!(info.cells[65 - 32], Key::Char('A'));
    assert_eq!(info.codes[65 - 32], Some(65));
    assert_eq!(info.cells[96 - 32], Key::Char('\u{A3}'));
    // The UDG slots are named cells.
    assert!(info.cells.iter().any(|k| matches!(k, Key::Name(n) if n == "spectrum-144")));
    // The C64's order puts A at code 1.
    let c64 = SheetInfo::new(f, font_map::machine("c64-upper"), 0);
    assert_eq!(c64.cells[1], Key::Char('A'));
    // Painting in a UDG slot makes a named glyph with that name.
    let mut px = info.pixels();
    let slot = info.cells.iter().position(|k| matches!(k, Key::Name(n) if n == "spectrum-144")).unwrap();
    px[(slot / 16) * 8 * info.width() + (slot % 16) * 8] = 1;
    assert!(info.read_back(&px).find(&Key::Name("spectrum-144".into())).is_some());
}

#[test]
fn changes_apply_to_the_cells_chosen() {
    let info = SheetInfo::new(own_8x8(), None, 0);
    let mut px = info.pixels();
    let before = px.clone();
    // The first glyph is the space ('space' is first in code order); choose the one for 'A'.
    let a = info.cells.iter().position(|k| *k == Key::Char('A')).unwrap();
    let (x, y) = ((a % 16) * 8, (a / 16) * 8);
    assert_eq!(info.cells_in((x as i32 + 1, y as i32 + 1, x as i32 + 2, y as i32 + 2)), vec![a]);
    assert!(info.apply(&mut px, &[a], Op::FlipAcross));
    let other = (a + 1) * 8;
    assert_eq!(&px[..x], &before[..x], "cells before are untouched");
    let _ = other;
    let back = info.read_back(&px);
    let was = info.font.find_char('A').unwrap();
    assert_eq!(back.find_char('A').unwrap().pixels, crate::lfont::flip_across(&was.pixels, 8, 8));
    assert_eq!(back.find_char('B'), info.font.find_char('B'));
    // Turning four times is the identity; a non-square cell can't turn.
    for _ in 0..4 {
        info.apply(&mut px, &[a], Op::Turn);
    }
    assert_eq!(info.read_back(&px).find_char('A').unwrap().pixels, crate::lfont::flip_across(&was.pixels, 8, 8));
    let tall = SheetInfo::new(own_8x8().variant(crate::lfont::Variant::DoubleHeight), None, 0);
    assert!(!tall.apply(&mut tall.pixels(), &[0], Op::Turn));
}
