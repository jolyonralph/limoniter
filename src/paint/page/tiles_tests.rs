//! Tests of a page backed by a tile map.

use super::*;
use crate::tile_map::{self, Mode};

/// A C64 hires map of 2×2 tiles, 4×3 tiles big, with tile 1 (characters 1 to 4) in two places.
fn hires() -> Page {
    let mut p = Project::new(Mode::C64Hires, (2, 2), (4, 3));
    p.tiles[1].cells = vec![1, 2, 3, 4];
    p.set(0, 0, 0, 1);
    p.set(0, 2, 1, 1);
    Page::from_tile_map(p)
}

fn project(page: &Page) -> &Project {
    &page.tile_map().unwrap().project
}

/// The machine colour shown at a pixel of a layer: on a page painted with pens, the colour its pen has there.
fn seen(page: &Page, layer: usize, x: i32, y: i32) -> Option<u8> {
    match page.layers[layer].ink_at(x, y) {
        Some(Ink::Index(i)) => match page.tile_map() {
            Some(tm) if tm.pens => tm.pen_colour_at(layer, x, y, i),
            _ => Some(i),
        },
        _ => None,
    }
}

/// The pen at a pixel of a layer.
fn pen(page: &Page, layer: usize, x: i32, y: i32) -> Option<u8> {
    match page.layers[layer].ink_at(x, y) {
        Some(Ink::Index(i)) => Some(i),
        _ => None,
    }
}

#[test]
fn a_tile_map_page_shows_each_map_layer_from_its_tiles() {
    let mut p = tile_map::example();
    p.add_layer();
    p.set(1, 3, 2, 4);
    let page = Page::from_tile_map(p.clone());
    assert_eq!((page.width, page.height), (32 * 16, 12 * 16));
    assert_eq!(page.layers.len(), 2);
    assert!(page.format.fixed);
    // Every pixel of the first layer is the colour the tile map editor shows.
    for (x, y) in [(0, 0), (5, 3), (100, 170), (130, 70), (300, 120)] {
        let (mx, my) = (x / 16, y / 16);
        let rgba = p.tile_rgba(usize::from(p.get(0, mx, my)));
        let c = rgba[(y % 16) * 16 + x % 16];
        let i = seen(&page, 0, x as i32, y as i32).unwrap();
        assert_eq!(crate::c64_gfx::PEPTO[usize::from(i)], [c.r(), c.g(), c.b()], "{x},{y}");
    }
    // Tile 0 on the layer above shows nothing; another tile shows.
    assert_eq!(page.layers[1].alpha_at(0, 0), 0);
    assert_eq!(page.layers[1].alpha_at(3 * 16 + 2, 2 * 16 + 2), 255);
    assert_eq!(page.tile_project().unwrap(), p);
}

#[test]
fn painting_a_shared_tile_changes_it_everywhere_and_undo_takes_it_back() {
    let mut page = hires();
    page.stroke("Dot", |p| p.plot(3, 2, Ink::Index(1)));
    // Character 1's pixel is set, and both places of tile 1 show it in the character's colour.
    assert_eq!(project(&page).chars[1].pixels[2 * 8 + 3], 1);
    assert_eq!(seen(&page, 0, 3, 2), Some(14));
    assert_eq!(seen(&page, 0, 2 * 16 + 3, 16 + 2), Some(14));
    assert_eq!(project(&page).chars.len(), 256, "no new characters");
    assert!(page.can_undo());
    page.undo();
    assert_eq!(project(&page).chars[1].pixels[2 * 8 + 3], 0);
    assert_eq!(seen(&page, 0, 2 * 16 + 3, 16 + 2), Some(6));
    page.redo();
    assert_eq!(seen(&page, 0, 2 * 16 + 3, 16 + 2), Some(14));
}

#[test]
fn with_sharing_off_only_the_painted_place_changes_with_a_new_character() {
    let mut page = hires();
    page.tile_map_mut().unwrap().shared = false;
    let before = project(&page).clone();
    page.stroke("Dot", |p| p.plot(2 * 16 + 9, 16 + 1, Ink::Index(1)));
    let p = project(&page);
    // The place painted has a new tile, whose painted character is new; the other place is as it was.
    let t = usize::from(p.get(0, 2, 1));
    assert_eq!(t, before.tiles.len());
    assert_eq!(p.get(0, 0, 0), 1);
    assert_eq!(p.tiles[t].cells[0], 1, "the characters not painted are still shared");
    let new = usize::from(p.tiles[t].cells[1]);
    assert_eq!(new, before.chars.len());
    assert_eq!(p.chars[new].pixels[8 + 1], 1);
    assert_eq!(p.chars[2], before.chars[2]);
    assert_eq!(seen(&page, 0, 2 * 16 + 9, 16 + 1), Some(14));
    assert_eq!(seen(&page, 0, 9, 1), Some(6));
    // A second stroke on the same place has nothing left to share: no more new ones.
    page.stroke("Dot", |p| p.plot(2 * 16 + 10, 16 + 1, Ink::Index(1)));
    assert_eq!((project(&page).tiles.len(), project(&page).chars.len()), (before.tiles.len() + 1, before.chars.len() + 1));
    // Undo puts characters, tiles and map back together.
    page.undo();
    page.undo();
    assert_eq!(*project(&page), before);
}

#[test]
fn painting_where_an_upper_layer_shows_nothing_gives_that_place_a_tile() {
    let mut p = Project::new(Mode::C64Hires, (2, 2), (4, 4));
    p.add_layer();
    let mut page = Page::from_tile_map(p);
    page.select_layer(1);
    page.stroke("Dot", |p| p.plot(20, 4, Ink::Index(1)));
    let p = project(&page);
    let t = p.get(1, 1, 0);
    assert_ne!(t, 0);
    assert_eq!(p.get(0, 1, 0), 0, "the layer below keeps its tile 0");
    assert_eq!(page.layers[1].alpha_at(20, 4), 255);
    assert_eq!(seen(&page, 1, 20, 4), Some(14));
    assert_eq!(seen(&page, 0, 20, 4), Some(6));
}

#[test]
fn the_map_tools_place_fill_pick_stamp_and_clear() {
    let mut page = hires();
    {
        let tm = page.tile_map_mut().unwrap();
        tm.tool = Some(MapTool::Place);
        tm.choose(3);
    }
    let steps = page.undo_names().len();
    // A drag across three places is one step.
    assert!(page.map_press(16 + 4, 16 + 4, false));
    page.map_drag(2 * 16 + 4, 16 + 4);
    page.map_drag(3 * 16 + 4, 16 + 4);
    page.map_release();
    assert_eq!(page.undo_names().len(), steps + 1);
    assert_eq!((project(&page).get(0, 1, 1), project(&page).get(0, 2, 1), project(&page).get(0, 3, 1)), (3, 3, 3));
    // The right button takes up the tile under it.
    page.map_press(0, 0, true);
    assert_eq!(page.tile_map().unwrap().tile, 1);
    // Fill: the places joined to the one clicked holding tile 0 (the bottom row and the place above its left end,
    // not the top row, cut off by the tiles placed).
    page.tile_map_mut().unwrap().tool = Some(MapTool::Fill);
    page.tile_map_mut().unwrap().choose(5);
    page.map_press(0, 2 * 16, false);
    assert_eq!(project(&page).layers[0].cells.iter().filter(|c| **c == 5).count(), 5);
    assert_eq!(project(&page).get(0, 1, 0), 0);
    // Pick.
    page.tile_map_mut().unwrap().tool = Some(MapTool::Pick);
    page.map_press(16, 16, false);
    assert_eq!(page.tile_map().unwrap().tile, 3);
    // Select a block, copy it and place it as a stamp.
    page.tile_map_mut().unwrap().tool = Some(MapTool::Select);
    page.map_press(16, 16, false);
    page.map_drag(2 * 16 + 1, 16 + 1);
    page.map_release();
    assert_eq!(page.tile_map().unwrap().selection, Some((1, 1, 2, 1)));
    assert!(page.copy_map_block());
    assert_eq!(page.tile_map().unwrap().tool, Some(MapTool::Place));
    page.map_press(0, 2 * 16, false);
    page.map_release();
    assert_eq!((project(&page).get(0, 0, 2), project(&page).get(0, 1, 2)), (3, 3));
    // Clear the block selected.
    assert!(page.clear_map_block());
    assert_eq!((project(&page).get(0, 1, 1), project(&page).get(0, 2, 1)), (0, 0));
    page.undo();
    assert_eq!(project(&page).get(0, 1, 1), 3);
}

#[test]
fn on_a_page_of_colours_c64_multicolour_gives_a_new_colour_to_the_characters_own() {
    // A page of colours, as a picture loaded as tiles is made on.
    let mut p = Project::new(Mode::C64Multicolour, (1, 1), (2, 1));
    p.colouring = Colouring::Char;
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map_colours(p);
    // Red (2) isn't one of character 1's colours: it becomes its own colour, painted as the pair 11.
    page.stroke("Dot", |p| p.plot(8 + 2, 0, Ink::Index(2)));
    let p = project(&page);
    assert_eq!(p.chars[1].colours[0], 8 | 2);
    assert_eq!(p.chars[1].pixels[2..4], [1, 1]);
    assert_eq!((seen(&page, 0, 8 + 2, 0), seen(&page, 0, 8 + 3, 0)), (Some(2), Some(2)));
    // Multicolour 1 (11) is one of the backgrounds: just the pair 01.
    page.stroke("Dot", |p| p.plot(8 + 4, 0, Ink::Index(11)));
    assert_eq!(project(&page).chars[1].pixels[4..6], [0, 1]);
    // A colour past the first eight can't be its own: the nearest it can show.
    page.stroke("Dot", |p| p.plot(8 + 6, 1, Ink::Index(10)));
    assert_eq!(project(&page).chars[1].colours[0], 8 | 2, "light red is shown as one of the colours it has");
    // Colours the same everywhere aren't changed by painting.
    let q = Project::new(Mode::C64Multicolour, (1, 1), (1, 1));
    let colours = q.colours;
    let mut page = Page::from_tile_map_colours(q);
    page.stroke("Dot", |p| p.plot(0, 0, Ink::Index(2)));
    assert_eq!(project(&page).colours, colours);
    assert_eq!(project(&page).chars[0].colours, colours);
}

#[test]
fn on_a_page_of_colours_the_spectrum_keeps_two_colours_and_one_bright_to_a_character() {
    let mut p = Project::new(Mode::Spectrum, (1, 1), (2, 1));
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map_colours(p);
    // Bright red on white paper: the ink becomes red and the character bright.
    page.stroke("Dot", |p| p.plot(8 + 1, 1, Ink::Index(8 + 2)));
    let c = &project(&page).chars[1];
    assert_eq!(c.colours[0] & 7, 2);
    assert_ne!(c.colours[0] & 0x40, 0);
    assert_eq!(c.pixels[8 + 1], 1);
    // The paper turns bright with it.
    assert_eq!(seen(&page, 0, 8, 0), Some(8 + 7));
    // A third colour takes the place of the colour less used: the ink, with one pixel to the paper's 63.
    page.stroke("Dot", |p| p.plot(8 + 5, 5, Ink::Index(8 + 4)));
    let c = &project(&page).chars[1];
    assert_eq!(c.colours[0] & 7, 4);
    assert_eq!((c.colours[0] >> 3) & 7, 7);
    assert_eq!(seen(&page, 0, 8 + 1, 1), Some(8 + 4), "the old ink's pixel shows the new ink");
}

#[test]
fn bits_modes_paint_palette_values_and_rubbing_out_is_colour_0() {
    let mut p = Project::new(Mode::Bits(4, tile_map::Layout::Chunky), (1, 1), (2, 2));
    p.set(0, 1, 1, 2);
    let mut page = Page::from_tile_map(p);
    assert_eq!(page.palette.len(), 16);
    assert!(!page.format.fixed);
    page.stroke("Dot", |p| p.plot(8 + 3, 8 + 3, Ink::Index(9)));
    assert_eq!(project(&page).chars[2].pixels[3 * 8 + 3], 9);
    page.stroke("Rub", |p| p.erase(8 + 3, 8 + 3));
    assert_eq!(project(&page).chars[2].pixels[3 * 8 + 3], 0);
    // A palette change is the tile map's too.
    page.edit_palette("Colour", |pal| {
        pal.set(9, [1, 2, 3]);
    });
    assert_eq!(project(&page).palette[9], [1, 2, 3]);
    page.undo();
    assert_ne!(project(&page).palette[9], [1, 2, 3]);
}

#[test]
fn clearing_the_layer_reads_into_the_tiles_and_layer_changes_are_refused() {
    let mut page = hires();
    page.stroke("Dot", |p| p.plot(3, 2, Ink::Index(1)));
    // Pen 0, the background.
    assert!(page.clear_layer(Some(Ink::Index(0))));
    assert!(project(&page).chars[1].pixels.iter().all(|v| *v == 0));
    page.undo();
    assert_eq!(project(&page).chars[1].pixels[2 * 8 + 3], 1);
    // The layers are the map's: none added, copied, or taken out.
    let names = page.undo_names().len();
    page.add_layer("More");
    page.duplicate_layer();
    assert!(page.layers.len() == 1 && page.undo_names().len() == names);
    // Hiding a layer is kept for saving.
    let mut props = page.layers[0].props.clone();
    props.visible = false;
    page.set_props(0, props);
    assert!(!page.tile_project().unwrap().layers[0].shown);
}

#[test]
fn a_tile_flips_and_turns_with_its_characters() {
    let mut page = hires();
    page.stroke("Dot", |p| p.plot(0, 0, Ink::Index(1)));
    page.tile_map_mut().unwrap().tile = 1;
    assert!(page.change_tiles("Flip", |tm| {
        tm.turn_tile(TileTurn::FlipAcross);
    }));
    let p = project(&page);
    assert_eq!(p.tiles[1].cells, vec![2, 1, 4, 3]);
    assert_eq!(p.chars[1].pixels[7], 1);
    // Shown at the top right of the tile now.
    assert_eq!(seen(&page, 0, 15, 0), Some(14));
    assert!(page.change_tiles("Turn", |tm| {
        tm.turn_tile(TileTurn::Rotate);
    }));
    assert_eq!(project(&page).tiles[1].cells, vec![4, 2, 3, 1]);
    assert_eq!(seen(&page, 0, 15, 15), Some(14));
}

#[test]
fn a_new_tile_map_gives_each_tile_its_own_characters_as_far_as_they_go() {
    let p = Project::blank(Mode::C64Multicolour, (2, 2), (8, 4));
    assert_eq!(p.tiles.len(), 64);
    for (t, tile) in p.tiles.iter().enumerate() {
        assert_eq!(tile.cells, (0..4).map(|k| (t * 4 + k) as u16).collect::<Vec<_>>());
    }
    assert_eq!(Project::default(), Project::blank(Mode::C64Multicolour, (2, 2), (40, 25)));
    // Bigger tiles: as many as fit; the rest keep character 0.
    let big = Project::blank(Mode::C64Hires, (4, 4), (4, 4));
    assert_eq!(big.tiles[15].cells[15], 255);
    assert!(big.tiles[16].cells.iter().all(|c| *c == 0));
    // ECM has only 64 shapes; a map of characters is as it was.
    let ecm = Project::blank(Mode::C64Ecm, (2, 2), (4, 4));
    assert_eq!((ecm.tiles[15].cells[3], ecm.tiles[16].cells[0]), (63, 0));
    assert_eq!(Project::blank(Mode::C64Hires, (1, 1), (4, 4)), Project::new(Mode::C64Hires, (1, 1), (4, 4)));
    // A file read is as it was written: nothing is given out.
    let mut own = Project::new(Mode::C64Hires, (2, 2), (4, 4));
    own.tiles[3].cells = vec![0, 0, 0, 0];
    assert_eq!(Project::from_text(&own.to_text()).unwrap(), own);
    // Painting one tile of a new map leaves the others as they were.
    let mut p = Project::blank(Mode::C64Hires, (2, 2), (4, 3));
    p.set(0, 0, 0, 1);
    p.set(0, 1, 0, 2);
    let mut page = Page::from_tile_map(p);
    page.stroke("Dot", |p| p.plot(3, 3, Ink::Index(1)));
    assert_eq!(seen(&page, 0, 3, 3), Some(14));
    assert_eq!(seen(&page, 0, 16 + 3, 3), Some(6));
    assert!(project(&page).chars[8..].iter().all(|c| c.pixels == [0; 64]));
}

#[test]
fn new_tile_copies_the_chosen_one_into_a_free_tile_with_its_own_characters() {
    let mut page = hires();
    page.stroke("Dot", |p| p.plot(0, 0, Ink::Index(1)));
    page.tile_map_mut().unwrap().choose(1);
    let steps = page.undo_names().len();
    let before = project(&page).clone();
    assert_eq!(page.new_tile(), Ok(2));
    let tm = page.tile_map().unwrap();
    assert_eq!((tm.tile, tm.tool, tm.brush.cells.clone()), (2, Some(MapTool::Place), vec![2]));
    let p = &tm.project;
    assert_eq!(p.tiles[2].cells, vec![5, 6, 7, 8]);
    assert_eq!(p.chars[5].pixels, p.chars[1].pixels);
    assert_eq!(p.chars[5].pixels[0], 1);
    assert_eq!(page.undo_names().len(), steps + 1);
    // Placed and painted, it's a tile of its own: tile 1 is untouched.
    page.map_press(3 * 16, 0, false);
    page.map_release();
    page.tile_map_mut().unwrap().tool = None;
    page.stroke("Dot", |p| p.plot(3 * 16 + 5, 5, Ink::Index(1)));
    assert_eq!(project(&page).chars[5].pixels[5 * 8 + 5], 1);
    assert_eq!(project(&page).chars[1], before.chars[1]);
    page.undo();
    page.undo();
    page.undo();
    assert_eq!(*project(&page), before);
    // No tile free: every tile but 0 is on the map.
    let mut p = Project::new(Mode::C64Hires, (2, 2), (2, 1));
    p.tiles.truncate(2);
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map(p);
    assert!(page.new_tile().is_err());
    assert!(!page.can_undo());
    // No characters free: tiles 0 to 15 of 4×4 take all 256, and all are on the map.
    let mut p = Project::blank(Mode::C64Hires, (4, 4), (16, 1));
    for x in 0..16 {
        p.set(0, x, 0, x as u16);
    }
    let mut page = Page::from_tile_map(p);
    page.tile_map_mut().unwrap().choose(3);
    assert!(page.new_tile().is_err());
    assert_eq!(project(&page).chars.len(), 256);
}

#[test]
fn the_tile_and_character_under_a_pixel() {
    let page = hires();
    let tm = page.tile_map().unwrap();
    assert_eq!(tm.under(0, 2 * 16 + 9, 16 + 9), Some(((2, 1), 1, 4)));
    assert_eq!(tm.under(0, 5, 20), Some(((0, 1), 0, 0)));
    assert_eq!(tm.under(0, 4 * 16, 0), None);
}

/// A Spectrum map of two places, both tile 1 (character 1: a black ink pixel at its top left, on white paper).
fn spectrum_two() -> Page {
    let mut p = Project::new(Mode::Spectrum, (1, 1), (2, 1));
    p.chars[1].pixels[0] = 1;
    p.set(0, 0, 0, 1);
    p.set(0, 1, 0, 1);
    Page::from_tile_map_colours(p)
}

#[test]
fn on_a_page_of_colours_a_strokes_colour_changes_show_while_it_is_painted_and_after() {
    let mut page = spectrum_two();
    assert_eq!((seen(&page, 0, 0, 0), seen(&page, 0, 1, 0)), (Some(0), Some(7)));
    page.begin_stroke("Dot");
    page.plot(8 + 3, 3, Ink::Index(8 + 2));
    assert!(page.tile_preview());
    // Bright red is the ink now: the old ink pixel shows it, the paper turns bright, in both places, while painting.
    for x in [0, 8] {
        assert_eq!((seen(&page, 0, x, 0), seen(&page, 0, x + 1, 0)), (Some(8 + 2), Some(8 + 7)), "place at {x}");
    }
    assert_eq!(seen(&page, 0, 3, 3), Some(8 + 2));
    // More painting goes on from where the stroke began: still one step at its end.
    page.plot(8 + 4, 3, Ink::Index(8 + 2));
    assert!(page.tile_preview());
    page.end_stroke();
    assert_eq!((seen(&page, 0, 0, 0), seen(&page, 0, 4, 3)), (Some(8 + 2), Some(8 + 2)));
    assert_eq!(page.undo_names(), vec!["Dot"]);
    page.undo();
    assert_eq!((seen(&page, 0, 0, 0), seen(&page, 0, 1, 0), seen(&page, 0, 3, 3)), (Some(0), Some(7), Some(7)));
    assert_eq!(project(&page).chars[1].colours[0], 0x38);
    // A stroke given up leaves the tile map as it was.
    page.begin_stroke("Dot");
    page.plot(3, 3, Ink::Index(8 + 4));
    page.tile_preview();
    page.cancel_stroke();
    assert_eq!(project(&page).chars[1].colours[0], 0x38);
    assert_eq!(seen(&page, 0, 8, 0), Some(0));
}

#[test]
fn colours_set_in_the_tiles_panel_show_at_once_and_undo_one_at_a_time() {
    let mut p = Project::new(Mode::C64Multicolour, (1, 1), (2, 1));
    p.chars[1].pixels[0..2].copy_from_slice(&[0, 1]);
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map(p);
    // The same everywhere: multicolour 1 ($D022, the pair 01) changed shows at once.
    assert_eq!(seen(&page, 0, 8, 0), Some(11));
    assert!(page.change_tiles("Shared colours", |tm| tm.project.backgrounds[1] = 5));
    assert_eq!(seen(&page, 0, 8, 0), Some(5));
    // Each character its own: the chosen character's colour, and only its places.
    assert!(page.change_tiles("Colouring", |tm| tm.project.colouring = Colouring::Char));
    page.tile_map_mut().unwrap().choose(1);
    assert_eq!(page.tile_map().unwrap().char, 1);
    let mut own = page.tile_map().unwrap().own_colours();
    own[0] = 8 | 2;
    assert!(page.change_tiles("Colours", |tm| tm.set_own_colours(own)));
    page.stroke("Dot", |p| p.plot(8 + 2, 0, Ink::Index(3)));
    assert_eq!(project(&page).chars[1].colours[0], 8 | 2);
    assert_eq!(project(&page).chars[0].colours[0], 14 | 8, "character 0 keeps its own");
    // Each tile its own: the chosen tile's.
    assert!(page.change_tiles("Colouring", |tm| tm.project.colouring = Colouring::Tile));
    let mut own = page.tile_map().unwrap().own_colours();
    own[0] = 8 | 5;
    assert!(page.change_tiles("Colours", |tm| tm.set_own_colours(own)));
    assert_eq!(project(&page).tiles[1].colours[0], 8 | 5);
    assert_eq!(seen(&page, 0, 8 + 2, 0), Some(5), "the pair 11 in the tile's own colour, at once");
    // One step each.
    page.undo();
    assert_eq!(project(&page).tiles[1].colours[0], 14 | 8);
    page.undo();
    assert_eq!(project(&page).colouring, Colouring::Char);
}

#[test]
fn a_multicolour_characters_pixels_are_two_of_the_pages_wide() {
    let mut p = Project::new(Mode::C64Multicolour, (1, 1), (2, 1));
    p.colouring = Colouring::Char;
    p.chars[1].colours[0] = 1;
    p.set(0, 1, 0, 1);
    let page = Page::from_tile_map(p);
    let tm = page.tile_map().unwrap();
    assert_eq!((tm.pixel_width_at(0, 3, 3), tm.pixel_width_at(0, 8 + 3, 3)), (2, 1), "character 1 is hires");
    let hires = Page::from_tile_map(Project::new(Mode::C64Hires, (1, 1), (1, 1)));
    assert_eq!(hires.tile_map().unwrap().pixel_width_at(0, 3, 3), 1);
}

#[test]
fn each_tile_keeps_the_colours_set_for_it() {
    let mut p = Project::blank(Mode::C64Hires, (2, 2), (4, 2));
    p.colouring = Colouring::Tile;
    p.set(0, 0, 0, 3);
    p.set(0, 1, 0, 7);
    p.chars[12].pixels[0] = 1;
    p.chars[28].pixels[0] = 1;
    let mut page = Page::from_tile_map(p);
    let before = project(&page).tiles[0].colours;
    for (t, colour) in [(3, 2), (7, 5)] {
        page.tile_map_mut().unwrap().choose(t);
        let mut own = page.tile_map().unwrap().own_colours();
        own[0] = colour;
        assert!(page.change_tiles("Colours", |tm| tm.set_own_colours(own)));
    }
    let p = project(&page);
    assert_eq!((p.tiles[3].colours[0], p.tiles[7].colours[0], p.tiles[0].colours), (2, 5, before));
    // Each shows its own at once.
    assert_eq!((seen(&page, 0, 0, 0), seen(&page, 0, 16, 0)), (Some(2), Some(5)));
    // Painting on a tile chooses it (and the character under), and with it the colours shown.
    let tm = page.tile_map_mut().unwrap();
    let (_, t, c) = tm.under(0, 16 + 9, 1).unwrap();
    tm.choose_painted(t, c);
    assert_eq!((tm.tile, tm.char, tm.own_colours()[0]), (7, 29, 5));
}

#[test]
fn each_mode_lists_every_colour_a_tile_or_character_has_of_its_own() {
    let own = |m: Mode| own_colour_slots(m).len();
    assert_eq!((own(Mode::C64Hires), own(Mode::C64Multicolour), own(Mode::C64Ecm)), (1, 1, 1));
    assert_eq!((own(Mode::C64BitmapHires), own(Mode::C64BitmapMulticolour)), (2, 3));
    // The Spectrum's one attribute: ink, paper and bright.
    assert_eq!(own_colour_slots(Mode::Spectrum), &[(0, "Attribute")]);
    assert_eq!(own(Mode::Bits(4, crate::tile_map::Layout::Chunky)), 0);
    // And the shared ones: ECM's four backgrounds, multicolour's three.
    assert_eq!((shared_colour_slots(Mode::C64Ecm).len(), shared_colour_slots(Mode::C64Multicolour).len(), shared_colour_slots(Mode::C64BitmapHires).len()), (4, 3, 0));
    // Every slot is a real place in the colours.
    for m in Mode::ALL {
        assert!(own_colour_slots(m).iter().all(|(slot, _)| *slot < 3));
        assert!(shared_colour_slots(m).iter().all(|(slot, _)| *slot < 4));
    }
}

#[test]
fn each_character_of_a_tile_keeps_its_own_colours() {
    let mut p = Project::blank(Mode::C64Multicolour, (2, 2), (2, 1));
    p.colouring = Colouring::Char;
    // Tile 1's characters 4 to 7, each with its top left pair 11 (its own colour).
    for c in &mut p.chars[4..8] {
        c.pixels[0..2].copy_from_slice(&[1, 1]);
    }
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map(p);
    page.tile_map_mut().unwrap().choose(1);
    assert!(page.change_tiles("Character colours", |tm| tm.set_char_colours(5, [8 | 2, 0, 1])));
    assert!(page.change_tiles("Character colours", |tm| tm.set_char_colours(6, [8 | 5, 0, 1])));
    let p = project(&page);
    assert_eq!((p.chars[5].colours[0], p.chars[6].colours[0], p.chars[4].colours[0]), (8 | 2, 8 | 5, 14 | 8));
    // The tile shows them: character 5 is its top right, 6 its bottom left.
    assert_eq!((seen(&page, 0, 16 + 8, 0), seen(&page, 0, 16, 8), seen(&page, 0, 16, 0)), (Some(2), Some(5), Some(6)));
    page.undo();
    assert_eq!(project(&page).chars[6].colours[0], 14 | 8);
    assert_eq!(project(&page).chars[5].colours[0], 8 | 2);
}

#[test]
fn pick_chooses_the_tile_and_the_character_clicked() {
    let mut page = hires();
    page.tile_map_mut().unwrap().tool = Some(MapTool::Pick);
    page.map_press(2 * 16 + 9, 16 + 9, false);
    let tm = page.tile_map().unwrap();
    assert_eq!((tm.tile, tm.char), (1, 4));
}

/// A multicolour text map of one place, tile 1 (character 1), its colours the same everywhere (multicolour on).
fn multicolour_one() -> Page {
    let mut p = Project::new(Mode::C64Multicolour, (1, 1), (1, 1));
    p.set(0, 0, 0, 1);
    Page::from_tile_map(p)
}

#[test]
fn painting_with_pens_writes_their_bits_and_no_colour() {
    let mut page = multicolour_one();
    assert_eq!(page.palette.len(), 4, "the four pens");
    let before = project(&page).clone();
    page.stroke("Dot", |p| p.plot(0, 0, Ink::Index(1)));
    page.stroke("Dot", |p| p.plot(3, 0, Ink::Index(2)));
    page.stroke("Dot", |p| p.plot(4, 1, Ink::Index(3)));
    let p = project(&page);
    assert_eq!(p.chars[1].pixels[0..6], [0, 1, 1, 0, 0, 0]);
    assert_eq!(p.chars[1].pixels[8 + 4..8 + 6], [1, 1]);
    assert_eq!((p.colours, p.backgrounds), (before.colours, before.backgrounds), "no colour is matched or changed");
    assert_eq!((pen(&page, 0, 1, 0), pen(&page, 0, 2, 0), pen(&page, 0, 5, 1)), (Some(1), Some(2), Some(3)));
    // Shown in the pens' colours: Multicolour 1 (11, dark grey) and 2 (12, grey) and the character's (14 & 7 = 6).
    assert_eq!((seen(&page, 0, 0, 0), seen(&page, 0, 2, 0), seen(&page, 0, 4, 1), seen(&page, 0, 7, 7)), (Some(11), Some(12), Some(6), Some(6)));
    // Changing Multicolour 1 changes every 01 pixel's colour, and no bits.
    let bits = project(&page).chars.clone();
    assert!(page.change_tiles("Shared colours", |tm| tm.project.backgrounds[1] = 5));
    assert_eq!(seen(&page, 0, 0, 0), Some(5));
    assert_eq!(project(&page).chars, bits);
    let flat = super::super::flatten::flatten(&page);
    assert_eq!(flat.rgb[0], crate::c64_gfx::PEPTO[5], "what's seen is the new colour");
    assert_eq!(flat.index[0], 1, "and the pen");
}

#[test]
fn a_hires_character_in_multicolour_text_shows_two_pens() {
    let mut p = Project::new(Mode::C64Multicolour, (1, 1), (2, 1));
    p.colouring = Colouring::Char;
    p.chars[1].colours[0] = 2; // red, multicolour off
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map(p);
    let tm = page.tile_map().unwrap();
    assert!(tm.pen_unused(1, 1, 1).is_some() && tm.pen_unused(1, 1, 2).is_some());
    assert!(tm.pen_unused(1, 1, 3).is_none() && tm.pen_unused(1, 1, 0).is_none());
    assert!(tm.pen_unused(0, 0, 1).is_none(), "character 0 is multicolour");
    // Its pens: Character colour sets a bit (shown as pen 11), Multicolour 1 changes nothing.
    page.stroke("Dot", |p| p.plot(8 + 2, 0, Ink::Index(3)));
    page.stroke("Dot", |p| p.plot(8 + 5, 0, Ink::Index(1)));
    let c = &project(&page).chars[1];
    assert_eq!(c.pixels[0..8], [0, 0, 1, 0, 0, 0, 0, 0]);
    assert_eq!((pen(&page, 0, 8 + 2, 0), pen(&page, 0, 8 + 5, 0)), (Some(3), Some(0)));
    assert_eq!(seen(&page, 0, 8 + 2, 0), Some(2));
    // The pens show the colours they have in the character under the mouse.
    page.show_pens(Some((1, 1)));
    assert_eq!(page.palette.get(3), crate::c64_gfx::PEPTO[(14 | 8) & 7]);
    assert!(page.show_pens(Some((8 + 1, 1))));
    assert_eq!(page.palette.get(3), crate::c64_gfx::PEPTO[2]);
}

#[test]
fn each_mode_has_its_pens() {
    let count = |m: Mode| Page::from_tile_map(Project::new(m, (1, 1), (1, 1))).palette.len();
    assert_eq!((count(Mode::C64Hires), count(Mode::C64Multicolour), count(Mode::C64Ecm)), (2, 4, 2));
    assert_eq!((count(Mode::C64BitmapHires), count(Mode::C64BitmapMulticolour), count(Mode::Spectrum)), (2, 4, 2));
    assert_eq!((count(Mode::Bits(2, tile_map::Layout::RowPlanes)), count(Mode::Bits(4, tile_map::Layout::Chunky))), (4, 16));
    assert_eq!(pens_of(Mode::C64Multicolour)[1].2, "01 Multicolour 1 ($D022)");
    assert_eq!(pens_of(Mode::Spectrum).iter().map(|p| p.1).collect::<Vec<_>>(), vec!["PAPER", "INK"]);
    // A page of colours still has the machine's sixteen.
    assert_eq!(Page::from_tile_map_colours(Project::new(Mode::C64Hires, (1, 1), (1, 1))).palette.len(), 16);
}

#[test]
fn the_spectrum_paints_ink_and_paper_and_shows_each_characters() {
    let mut p = Project::new(Mode::Spectrum, (1, 1), (2, 1));
    p.chars[1].colours[0] = 2 | (6 << 3) | 0x40; // bright red INK on bright yellow PAPER
    p.set(0, 1, 0, 1);
    let mut page = Page::from_tile_map(p);
    page.stroke("Dot", |p| p.plot(8 + 1, 1, Ink::Index(1)));
    assert_eq!(project(&page).chars[1].pixels[8 + 1], 1);
    assert_eq!(project(&page).chars[1].colours[0], 2 | (6 << 3) | 0x40, "the attribute is as it was");
    assert_eq!((seen(&page, 0, 8 + 1, 1), seen(&page, 0, 8, 0)), (Some(8 + 2), Some(8 + 6)));
    // Character 0: black INK on white PAPER.
    assert_eq!(seen(&page, 0, 0, 0), Some(7));
    // The pens show the character's INK and PAPER under the mouse.
    page.show_pens(Some((8, 0)));
    assert_eq!((page.palette.get(0), page.palette.get(1)), (crate::retro_convert::SPECTRUM[8 + 6], crate::retro_convert::SPECTRUM[8 + 2]));
}

#[test]
fn saved_as_a_picture_the_map_is_its_colours() {
    let mut page = multicolour_one();
    page.stroke("Dot", |p| p.plot(0, 0, Ink::Index(1)));
    let picture = page.tile_picture().unwrap();
    assert!(picture.tile_map().is_none());
    assert_eq!(picture.palette.len(), 16);
    let flat = super::super::flatten::flatten(&picture);
    assert_eq!((flat.index[0], flat.index[7 * 8 + 7]), (11, 6));
}
