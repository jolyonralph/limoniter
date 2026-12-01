//! Editing an indexed picture one bitplane at a time: what painting, filling, brushes, the view and the commands do.

use super::editor::{Button, Editor, Mods, Tool};
use super::flatten;
use super::format::Format;
use super::page::{Ink, Page, Surface};
use super::palette::starting_colours;

/// 16 by 8 pixels, eight colours (so three planes), the whole page index 5 (binary 101).
fn editor() -> Editor {
    let mut f = Format::custom(16, 8, 8);
    f.palette = starting_colours(8);
    let mut e = Editor::new(Page::new(f));
    e.page.clear_layer(Some(Ink::Index(5)));
    e
}

fn values(e: &Editor) -> Vec<u8> {
    match &e.page.layers[e.page.current].surface {
        Surface::Indexed(v) => v.clone(),
        Surface::Rgb(_) => unreachable!(),
    }
}

fn drag(e: &mut Editor, a: (i32, i32), b: (i32, i32), button: Button) {
    let m = Mods::default();
    e.press(a, button, m);
    e.drag(b, m);
    e.release(b, m);
}

#[test]
fn drawing_on_plane_2_changes_only_bit_2() {
    let mut e = editor();
    e.select_tool(Tool::Line);
    // Plane 1: the line sets bit 1 only, so 101 becomes 111.
    assert!(e.edit_plane(1));
    drag(&mut e, (0, 3), (15, 3), Button::Left);
    let v = values(&e);
    for (i, &p) in v.iter().enumerate() {
        assert_eq!(p, if i / 16 == 3 { 7 } else { 5 }, "pixel {i}");
    }
    // Plane 2, with the right button (clear): bit 2 goes, the others stay.
    assert!(e.edit_plane(2));
    drag(&mut e, (0, 3), (15, 3), Button::Right);
    assert!(values(&e).iter().enumerate().all(|(i, &p)| p == if i / 16 == 3 { 3 } else { 5 }));
    // Plane 0 can be set again from the foreground; one undo takes the stroke back.
    assert!(e.edit_plane(0));
    drag(&mut e, (0, 0), (15, 0), Button::Right);
    assert!(values(&e)[..16].iter().all(|&p| p == 4));
    e.undo();
    assert!(values(&e)[..16].iter().all(|&p| p == 5));
    assert!(!e.edit_plane(3), "three planes only");
}

#[test]
fn a_rectangle_and_text_and_brushes_set_bits_too() {
    let mut e = editor();
    assert!(e.edit_plane(0));
    e.select_tool(Tool::Rectangle(super::raster::Style::Filled));
    drag(&mut e, (2, 2), (5, 5), Button::Right);
    let v = values(&e);
    assert_eq!(v[2 * 16 + 2], 4, "bit 0 cleared inside");
    assert_eq!(v[0], 5, "and left alone outside");
    // A picked-up brush holds 1-bit values and stamps them as set or clear.
    e.select_tool(Tool::Dotted);
    let grid_rect = super::page::Rect::new(0, 0, 8, 8);
    assert!(e.pick_up(grid_rect, None, false, false));
    let brush = e.custom.clone().unwrap();
    assert!(brush.pix.iter().all(|p| matches!(p, Ink::Index(0 | 1))), "only ones and noughts");
    assert_eq!(brush.pix[2 * 8 + 2], Ink::Index(0));
    assert_eq!(brush.pix[0], Ink::Index(1));
}

#[test]
fn fill_on_a_plane_follows_that_planes_bit() {
    let mut e = editor();
    // Bit 1 is clear everywhere (101) except a wall at x = 8 (010).
    e.page.stroke("wall", |p| {
        for y in 0..8 {
            p.plot(8, y, Ink::Index(2));
        }
    });
    // Colour 5 and colour 1 differ from each other in bit 2 but not in bit 1.
    e.page.stroke("other", |p| {
        p.plot(0, 0, Ink::Index(1));
    });
    assert!(e.edit_plane(1));
    e.select_tool(Tool::Fill);
    e.press((3, 3), Button::Left, Mods::default());
    e.release((3, 3), Mods::default());
    let v = values(&e);
    assert_eq!(v[3 * 16 + 3], 7, "set");
    assert_eq!(v[0], 3, "colour 1 has the same bit 1 as colour 5, so it was filled too");
    assert_eq!(v[3 * 16 + 8], 2, "the wall has bit 1 set, so it stops the fill and is left");
    assert_eq!(v[3 * 16 + 12], 5, "beyond the wall");
}

#[test]
fn a_hidden_plane_changes_what_is_seen_but_not_the_pixels() {
    let mut e = editor();
    let before = values(&e);
    e.show_plane(0, false);
    assert_eq!(values(&e), before);
    assert_eq!(flatten::flatten_shown(&e.page).index[0], 4, "seen as if bit 0 were clear");
    assert_eq!(flatten::flatten(&e.page).index[0], 5, "saving and picking see the real picture");
    e.show_plane(0, true);
    assert_eq!(flatten::flatten_shown(&e.page).index[0], 5);
    // One plane alone is white where set and black where clear.
    e.show_plane_alone(Some(2));
    assert_eq!(flatten::flatten_shown(&e.page).rgb[0], [255, 255, 255]);
    e.show_plane_alone(Some(1));
    assert_eq!(flatten::flatten_shown(&e.page).rgb[0], [0, 0, 0]);
    e.show_colours();
    assert_eq!(flatten::flatten_shown(&e.page).rgb[0], e.page.palette.get(5));
    assert_eq!(values(&e), before);
}

#[test]
fn clear_invert_and_copy_are_each_one_undo_step() {
    let mut e = editor();
    e.page.stroke("some", |p| {
        p.plot(1, 1, Ink::Index(2));
    });
    let before = values(&e);
    let steps = e.page.undo_names().len();
    assert!(e.clear_plane(2));
    assert_eq!(values(&e)[0], 1);
    assert_eq!(e.page.undo_names().len(), steps + 1);
    e.undo();
    assert_eq!(values(&e), before);
    assert!(e.invert_plane(0));
    assert_eq!((values(&e)[0], values(&e)[17]), (4, 3));
    assert_eq!(e.page.undo_names().len(), steps + 1);
    e.undo();
    assert_eq!(values(&e), before);
    // Plane 2 copied over plane 1: 101 becomes 111, and 010 becomes 000.
    assert!(e.copy_plane(2, 1));
    assert_eq!((values(&e)[0], values(&e)[17]), (7, 0));
    assert_eq!(e.page.undo_names().len(), steps + 1);
    e.undo();
    assert_eq!(values(&e), before);
    assert!(!e.copy_plane(1, 1) && !e.clear_plane(3), "no such copy or plane");
    e.redo();
    assert_eq!(values(&e)[0], 7, "and redo does it again");
}

#[test]
fn swapping_planes_moves_the_palette_too_so_the_picture_looks_the_same() {
    let mut e = editor();
    e.page.stroke("some", |p| {
        p.plot(1, 1, Ink::Index(2));
        p.plot(2, 1, Ink::Index(6));
    });
    let seen = flatten::flatten(&e.page).rgb;
    assert_eq!(e.swap_planes(0, 2), Some(true));
    assert_eq!(values(&e)[0], 5);
    assert_eq!(values(&e)[17], 2);
    assert_eq!(values(&e)[18], 3, "110 swapped is 011");
    assert_eq!(flatten::flatten(&e.page).rgb, seen, "it looks the same");
    e.undo();
    assert_eq!(values(&e)[18], 6);
    assert_eq!(flatten::flatten(&e.page).rgb, seen);
    assert_eq!(e.page.palette, Page::new({
        let mut f = Format::custom(16, 8, 8);
        f.palette = starting_colours(8);
        f
    }).palette, "the palette is back too");
}

#[test]
fn choosing_a_colour_leaves_the_plane() {
    let mut e = editor();
    e.edit_plane(1);
    assert_eq!(e.ink(Button::Left), Ink::Index(1));
    assert_eq!(e.ink(Button::Right), Ink::Index(0));
    e.set_colour(Button::Left, 3);
    assert_eq!(e.page.plane, None);
    assert_eq!(e.ink(Button::Left), Ink::Index(3));
}
