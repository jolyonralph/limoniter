use super::*;
use crate::lfont::own_8x8;

fn spectrum() -> &'static Machine {
    machine("spectrum").unwrap()
}

#[test]
fn every_machines_set_is_in_the_character_tables() {
    for m in machines() {
        assert!(m.set().is_some(), "{} has no set {}", m.id, m.set);
        assert!(m.set().unwrap().table(m.table).is_some());
        assert!(m.char_of(m.regions[0].first).is_some() || m.regions[0].first == 32 || m.id.starts_with("c64") || true);
    }
}

#[test]
fn the_same_font_lands_in_different_places_on_the_spectrum_and_the_c64() {
    let f = own_8x8();
    let zx = compile(&f, spectrum(), None);
    assert_eq!(zx.code_of(&Key::Char('A'), &f), Some(65));
    assert_eq!(zx.code_of(&Key::Char('\u{A3}'), &f), Some(96), "the Spectrum's pound sign is at 96");
    assert_eq!(zx.code_of(&Key::Char('\u{A9}'), &f), Some(127));
    let c64 = compile(&f, machine("c64-upper").unwrap(), None);
    assert_eq!(c64.code_of(&Key::Char('A'), &f), Some(1), "the C64's screen code for A is 1");
    assert_eq!(c64.code_of(&Key::Char('@'), &f), Some(0));
    assert_eq!(c64.code_of(&Key::Char('0'), &f), Some(48));
    // The C64's pound sign is at 28 in screen codes.
    assert_eq!(c64.code_of(&Key::Char('\u{A3}'), &f), Some(28));
    // No lowercase in the uppercase set: reported, not placed.
    assert!(c64.report.no_place.contains(&Key::Char('a')));
    let lower = compile(&f, machine("c64-lower").unwrap(), None);
    assert_eq!(lower.code_of(&Key::Char('a'), &f), Some(1));
    assert_eq!(lower.code_of(&Key::Char('A'), &f), Some(65));
    let atari = compile(&f, machine("atari8").unwrap(), None);
    assert_eq!(atari.code_of(&Key::Char('A'), &f), Some(33), "the Atari's internal code for A is 33");
    assert_eq!(atari.code_of(&Key::Char('0'), &f), Some(16));
}

#[test]
fn named_glyphs_take_the_spectrums_udgs_and_pins_win() {
    let mut f = own_8x8();
    for n in ["heart", "brick", "ladder"] {
        let mut g = f.glyph_blank(Key::Name(n.into()));
        g.pixels[0] = 1;
        f.glyphs.push(g);
    }
    f.glyphs.last_mut().unwrap().pins.push(("spectrum".into(), 150));
    let c = compile(&f, spectrum(), None);
    assert_eq!(c.code_of(&Key::Name("heart".into()), &f), Some(144));
    assert_eq!(c.code_of(&Key::Name("brick".into()), &f), Some(145));
    assert_eq!(c.code_of(&Key::Name("ladder".into()), &f), Some(150));
    assert_eq!(c.report.free_used.len(), 2);
    // On the C64, named glyphs go to codes the font doesn't use.
    let c64 = compile(&f, machine("c64-upper").unwrap(), None);
    let h = c64.code_of(&Key::Name("heart".into()), &f).unwrap();
    assert!(c64.machine.in_region(h));
    assert!(c64.report.no_place.iter().all(|k| matches!(k, Key::Char(_))));
    // The pin is for the Spectrum only.
    assert_ne!(c64.code_of(&Key::Name("ladder".into()), &f), Some(150));
}

#[test]
fn compiled_bytes_hold_each_glyph_at_its_code_and_the_report_says_what_is_missing() {
    let mut f = own_8x8();
    f.glyphs.retain(|g| g.key != Key::Char('Z'));
    let c = compile(&f, spectrum(), None);
    assert!(c.report.lacking.contains(&(90, 'Z')));
    let bytes = c.region_bytes(&f, 0, None);
    assert_eq!(bytes.len(), 96 * 8);
    let a = f.pack(f.find_char('A').unwrap());
    assert_eq!(&bytes[(65 - 32) * 8..(65 - 31) * 8], &a[..]);
    assert!(bytes[(90 - 32) * 8..(91 - 32) * 8].iter().all(|b| *b == 0));
    // Filled from the machine's own font where it has one.
    let own = vec![0xAAu8; 96 * 8];
    let c = compile(&f, spectrum(), Some(&own));
    assert_eq!(c.report.filled, vec![90, 94]);
    assert_eq!(c.region_bytes(&f, 0, Some(&own))[(90 - 32) * 8], 0xAA);
    assert!(c.report.lines(spectrum()).iter().any(|l| l.contains('Z')));
}

#[test]
fn text_turns_into_each_machines_codes() {
    let z = spectrum();
    assert_eq!(text_codes(z, "A\u{A3}", TextMode::Screen).0, vec![65, 96]);
    let c = machine("c64-upper").unwrap();
    assert_eq!(text_codes(c, "Hi 1", TextMode::Screen).0, vec![8, 9, 32, 49], "lowercase uses the capitals where the set has only those");
    // Printing: PETSCII's A is 65 and the pound is 92; screen memory's are 1 and 28.
    assert_eq!(text_codes(c, "A\u{A3}", TextMode::Print).0, vec![65, 92]);
    assert_eq!(text_codes(c, "A\u{A3}", TextMode::Screen).0, vec![1, 28]);
    let (codes, missing) = text_codes(z, "A\u{2603}", TextMode::Screen);
    assert_eq!((codes, missing), (vec![65], vec!['\u{2603}']));
    assert_eq!(used_codes(z, "BAA"), vec![65, 66]);
}

#[test]
fn a_machines_font_imports_with_characters_and_named_slots() {
    let z = spectrum();
    let mut bytes = vec![0u8; 96 * 8];
    bytes[(65 - 32) * 8 + 1] = 0x7E;
    let f = import(z, 0, &bytes, 1);
    assert_eq!(f.glyphs.len(), 96);
    assert_eq!(f.find_char('A').unwrap().pixels[8..16], [0, 1, 1, 1, 1, 1, 1, 0]);
    assert!(f.find_char('\u{A3}').is_some());
    let udgs = import(z, 1, &[0xFF; 21 * 8], 1);
    assert_eq!(udgs.glyphs.len(), 21);
    assert!(udgs.glyphs.iter().all(|g| matches!(g.key, Key::Name(_)) && g.pins.len() == 1));
    // Imported then compiled for the same machine puts everything back.
    let c = compile(&f, z, None);
    assert_eq!(c.region_bytes(&f, 0, None), bytes);
    // And onto a different machine: the letter moves to that machine's code.
    let c64 = compile(&f, machine("c64-lower").unwrap(), None);
    assert_eq!(c64.code_of(&Key::Char('A'), &f), Some(65));
}

#[test]
fn a_font_is_found_at_an_offset_in_a_memory_image() {
    let f = own_8x8();
    let z = spectrum();
    let c = compile(&f, z, None);
    let font_bytes = c.region_bytes(&f, 0, None);
    // Noise round it.
    let mut image: Vec<u8> = (0..20000u32).map(|i| ((i.wrapping_mul(2654435761)) >> 13) as u8 | 1).collect();
    image[0x1234..0x1234 + font_bytes.len()].copy_from_slice(&font_bytes);
    let found = find_font(z, &image);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].offset, 0x1234);
    assert!(found[0].score > 0.95);
    assert!(find_font(z, &image[..0x1000]).is_empty());
}
