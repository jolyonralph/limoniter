//! Tests of tile sets saved and loaded on their own.

use super::*;
use crate::tile_map::{Colouring, Layout};

/// A C64 hires map of 2×2 tiles with tiles 1 and 2 drawn on and placed.
fn map() -> Project {
    let mut p = Project::blank(Mode::C64Hires, (2, 2), (4, 3));
    p.chars[4].pixels[0] = 1;
    p.chars[9].pixels[9] = 1;
    p.set(0, 0, 0, 1);
    p.set(0, 1, 0, 2);
    p
}

#[test]
fn the_tile_set_file_records_its_sizes_and_reads_back_without_the_map() {
    let mut p = map();
    p.colouring = Colouring::Tile;
    let text = to_text(&p);
    assert!(text.starts_with("limoniter-tileset 1\n"));
    for line in ["mode c64-hires", "colouring tile", "char-size 8 8", "tile-size 2 2", "count 64 256"] {
        assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
    }
    assert!(!text.contains("map-size") && !text.contains("layer"));
    let back = from_text(&text).unwrap();
    assert_eq!((back.mode, back.colouring, back.tile_size), (p.mode, p.colouring, p.tile_size));
    assert_eq!((back.chars, back.tiles), (p.chars.clone(), p.tiles.clone()));
    assert!(from_text(&p.to_text()).is_err(), "a tile map isn't a tile set file");
    // A palette of its own is kept.
    let mut bits = Project::blank(Mode::Bits(4, Layout::Chunky), (1, 1), (2, 2));
    bits.palette[3] = [1, 2, 3];
    assert_eq!(from_text(&to_text(&bits)).unwrap().palette, bits.palette);
}

#[test]
fn each_difference_from_the_map_is_said() {
    let map = map();
    let same = Source::Recorded(map.clone());
    assert!(differences(&same, &map, (2, 2)).is_empty());
    let big = Source::Recorded(Project::blank(Mode::C64Hires, (4, 4), (1, 1)));
    let d = differences(&big, &map, (4, 4));
    assert_eq!(d.len(), 1);
    assert!(d[0].contains("4\u{D7}4") && d[0].contains("2\u{D7}2"), "{d:?}");
    let other = Source::Recorded(Project::blank(Mode::C64Multicolour, (2, 2), (1, 1)));
    assert!(differences(&other, &map, (2, 2))[0].contains(tr(Mode::C64Multicolour.name())));
    let mut coloured = map.clone();
    coloured.colouring = Colouring::Char;
    assert_eq!(differences(&Source::Recorded(coloured), &map, (2, 2)).len(), 1);
    let bits = Project::blank(Mode::Bits(4, Layout::Chunky), (2, 2), (1, 1));
    let mut own = bits.clone();
    own.palette[1] = [9, 9, 9];
    assert_eq!(differences(&Source::Recorded(own), &bits, (2, 2)).len(), 1);
    // A picture: not whole tiles, and colours not the map's.
    let sheet = Source::Sheet { width: 20, height: 16, rgb: vec![[1, 2, 3]; 320], alpha: vec![255; 320] };
    assert_eq!(differences(&sheet, &map, (2, 2)).len(), 2);
    // Raw characters: not whole characters.
    assert_eq!(differences(&Source::Raw(vec![0; 12]), &map, (2, 2)).len(), 1);
}

#[test]
fn bigger_tiles_are_cut_and_single_characters_put_together() {
    let map = map();
    let mut big = Project::blank(Mode::C64Hires, (4, 4), (1, 1));
    big.tiles.truncate(2);
    let (chars, tiles) = convert(&Source::Recorded(big.clone()), &map, (4, 4)).unwrap();
    assert_eq!(chars, big.chars);
    assert_eq!(tiles.len(), 8);
    assert_eq!(tiles[0].cells, vec![0, 1, 4, 5]);
    assert_eq!(tiles[1].cells, vec![2, 3, 6, 7]);
    assert_eq!(tiles[3].cells, vec![10, 11, 14, 15]);
    assert_eq!(tiles[4].cells, vec![16, 17, 20, 21]);
    // A map of characters: four at a time.
    let mut single = Project::new(Mode::C64Hires, (1, 1), (1, 1));
    single.tiles.truncate(6);
    let (_, tiles) = convert(&Source::Recorded(single), &map, (1, 1)).unwrap();
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].cells, vec![0, 1, 2, 3]);
    assert_eq!(tiles[1].cells[..2], [4, 5]);
}

#[test]
fn a_tile_set_of_another_mode_is_drawn_again_in_the_maps_colours() {
    let mut map = Project::blank(Mode::C64Hires, (1, 1), (2, 1));
    map.colouring = Colouring::Char;
    // A black background, as the tile set has.
    map.backgrounds[0] = 0;
    let mut set = Project::new(Mode::Bits(4, Layout::Chunky), (1, 1), (1, 1));
    set.tiles.truncate(2);
    // The C64's light red on black.
    set.palette[12] = crate::c64_gfx::PEPTO[10];
    set.chars[1].pixels[0] = 12;
    set.chars[1].pixels[63] = 12;
    let (chars, tiles) = convert(&Source::Recorded(set), &map, (1, 1)).unwrap();
    assert_eq!(tiles.len(), 2);
    let c = &chars[usize::from(tiles[1].cells[0])];
    assert_eq!((c.pixels[0], c.pixels[1], c.pixels[63]), (1, 0, 1));
    assert_eq!(c.colours[0], 10, "the C64's light red is the character's colour");
}

#[test]
fn png_sheets_and_raw_characters_go_out_and_come_back() {
    // Four bits a pixel, so every colour is kept.
    let mut p = Project::blank(Mode::Bits(4, Layout::Chunky), (2, 1), (2, 1));
    p.tiles.truncate(3);
    for (i, c) in p.chars.iter_mut().take(6).enumerate() {
        c.pixels[i * 9] = (i + 1) as u8;
    }
    let png = file_bytes(&p, Kind::Png).unwrap();
    let sheet = read(Kind::Png, &png).unwrap();
    assert!(recorded_size(&sheet).is_none());
    assert!(differences(&sheet, &p, (2, 1)).is_empty());
    let (chars, tiles) = convert(&sheet, &p, (2, 1)).unwrap();
    assert_eq!(tiles.len(), 3);
    for t in 0..3 {
        for k in 0..2 {
            assert_eq!(chars[usize::from(tiles[t].cells[k])].pixels, p.chars[usize::from(p.tiles[t].cells[k])].pixels, "tile {t}");
        }
    }
    // Raw: the C64's with its load address.
    let c64 = map();
    let raw = file_bytes(&c64, Kind::Raw(true)).unwrap();
    assert_eq!(raw[..2], [0x00, 0x20]);
    assert_eq!(raw.len(), 2 + 256 * 8);
    let back = read(Kind::Raw(true), &raw).unwrap();
    let (chars, tiles) = convert(&back, &c64, (2, 2)).unwrap();
    assert_eq!(chars.iter().map(|c| c.pixels).collect::<Vec<_>>(), c64.chars.iter().map(|c| c.pixels).collect::<Vec<_>>());
    assert_eq!(tiles[2].cells, vec![8, 9, 10, 11]);
    assert_eq!(Kind::of(std::path::Path::new("x.64C")), Some(Kind::Raw(true)));
}

#[test]
fn replace_and_add_renumber_and_refuse_what_does_not_fit() {
    let set = map();
    let (chars, tiles) = convert(&Source::Recorded(set.clone()), &set, (2, 2)).unwrap();
    // Replace: places with tiles past the new ones get tile 0.
    let mut m = map();
    m.set(0, 3, 2, 40);
    assert!(apply(&mut m, chars.clone(), tiles[..10].to_vec(), false).is_ok());
    assert_eq!((m.tiles.len(), m.get(0, 3, 2), m.get(0, 1, 0)), (10, 0, 2));
    // Add: after tile 2 (the last on the map, and the last drawn on), characters after 11 (the last tile 2 uses).
    let mut m = map();
    let mut few = tiles[..3].to_vec();
    few.truncate(3);
    let note = apply(&mut m, chars[..12].to_vec(), few, true).unwrap();
    assert!(note.contains('3'), "{note}");
    assert_eq!(m.tiles.len(), 64, "as many tiles as before");
    assert_eq!(m.tiles[4].cells, vec![16, 17, 18, 19]);
    assert_eq!(m.chars.len(), 24);
    assert_eq!(m.chars[16].pixels, set.chars[4].pixels);
    assert_eq!(m.get(0, 1, 0), 2, "the map is as it was");
    // Too many characters: refused, nothing changed.
    let mut m = map();
    let before = m.clone();
    assert!(apply(&mut m, chars.clone(), tiles.clone(), true).is_err());
    assert_eq!(m, before);
    let mut ecm = Project::blank(Mode::C64Ecm, (2, 2), (2, 2));
    assert!(apply(&mut ecm, chars, tiles, false).is_err());
}

#[test]
fn loading_into_a_page_is_one_step() {
    let mut page = Page::from_tile_map(map());
    let set = Project::blank(Mode::C64Hires, (2, 2), (1, 1));
    let target = page.tile_map().unwrap().project.clone();
    let (chars, tiles) = convert(&Source::Recorded(set), &target, (2, 2)).unwrap();
    let before = page.tile_map().unwrap().project.clone();
    let mut done = Err(String::new());
    assert!(page.change_tiles("Load tile set", |tm| done = apply(&mut tm.project, chars, tiles, false)));
    assert!(done.is_ok());
    assert_ne!(page.tile_map().unwrap().project, before);
    page.undo();
    assert_eq!(page.tile_map().unwrap().project, before);
}

