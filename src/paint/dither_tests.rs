//! Dither painting through the editor: a pattern fixed to the page, the foreground where it is set, the background
//! (or nothing) where it isn't, for the freehand tools, shapes and fills alike.

use super::dither::{Choice, Dither};
use super::editor::{Button, Editor, Mods, Tool, new_page};
use super::format::{Format, preset};
use super::page::{Ink, Page};
use super::palette::starting_colours;
use super::raster::Style;

fn editor() -> Editor {
    let mut f = Format::custom(16, 8, 8);
    f.palette = starting_colours(8);
    let mut e = Editor::new(Page::new(f));
    e.fg = 2;
    e.bg = 3;
    e.dither = Dither { on: true, choice: Choice::Checks, ..Dither::default() };
    e
}

fn at(e: &Editor, x: i32, y: i32) -> Option<Ink> {
    e.page.layers[e.page.current].ink_at(x, y)
}

fn drag(e: &mut Editor, a: (i32, i32), b: (i32, i32)) {
    let m = Mods::default();
    e.press(a, Button::Left, m);
    e.drag(b, m);
    e.release(b, m);
}

#[test]
fn a_checks_fill_alternates_exactly_and_two_strokes_join_without_a_seam() {
    let mut e = editor();
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (7, 7));
    drag(&mut e, (8, 0), (15, 7));
    for y in 0..8 {
        for x in 0..16 {
            let want = if (x + y) % 2 == 0 { 2 } else { 3 };
            assert_eq!(at(&e, x, y), Some(Ink::Index(want)), "({x}, {y})");
        }
    }
}

#[test]
fn invert_flips_which_pixels_take_the_foreground() {
    let mut e = editor();
    e.dither.invert = true;
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (3, 3));
    assert_eq!(at(&e, 0, 0), Some(Ink::Index(3)));
    assert_eq!(at(&e, 1, 0), Some(Ink::Index(2)));
}

#[test]
fn leaving_the_gaps_keeps_what_was_there() {
    let mut e = editor();
    e.dither.leave_gaps = true;
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (3, 3));
    assert_eq!(at(&e, 0, 0), Some(Ink::Index(2)));
    assert_eq!(at(&e, 1, 0), Some(Ink::Index(0)), "the page's own colour is still there");
    assert_eq!(e.page.layers[0].mask[1], 255);
}

#[test]
fn the_fill_tool_dithers_and_so_does_a_mixed_fill_with_the_dither_off() {
    let mut e = editor();
    e.select_tool(Tool::Fill);
    let m = Mods::default();
    e.press((5, 5), Button::Left, m);
    e.release((5, 5), m);
    assert_eq!(at(&e, 0, 0), Some(Ink::Index(2)));
    assert_eq!(at(&e, 1, 0), Some(Ink::Index(3)));

    let mut mixed = editor();
    mixed.dither.on = false;
    mixed.dither.fill_mixed = true;
    mixed.dither.mix = 4;
    mixed.select_tool(Tool::Fill);
    mixed.press((5, 5), Button::Left, m);
    mixed.release((5, 5), m);
    let fg = (0..8).flat_map(|y| (0..16).map(move |x| (x, y))).filter(|&(x, y)| at(&mixed, x, y) == Some(Ink::Index(2))).count();
    assert_eq!(fg, 16 * 8 / 4, "four sixteenths of the pixels take the foreground");
}

#[test]
fn off_means_plain_paint() {
    let mut e = editor();
    e.dither.on = false;
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (3, 3));
    assert!((0..4).all(|x| at(&e, x, 0) == Some(Ink::Index(2))));
}

#[test]
fn the_pattern_of_the_persons_own_is_used() {
    let mut e = editor();
    e.dither.choice = Choice::Custom;
    e.dither.custom = super::dither::Pattern::blank(4, 1);
    e.dither.custom.toggle(1, 0);
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (7, 0));
    let set: Vec<i32> = (0..8).filter(|&x| at(&e, x, 0) == Some(Ink::Index(2))).collect();
    assert_eq!(set, [1, 5]);
}

#[test]
fn a_cell_page_stays_within_its_rules() {
    let mut e = Editor::new(new_page(preset("zx-spectrum").unwrap()));
    e.fg = 2;
    e.bg = 5;
    e.dither = Dither { on: true, choice: Choice::Bayer(4, 5), ..Dither::default() };
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (40, 40));
    let flat = super::flatten::flatten(&e.page);
    let rule = e.page.format.cells.unwrap();
    for cy in 0..e.page.height / rule.height {
        for cx in 0..e.page.width / rule.width {
            let mut seen: Vec<u8> = (0..rule.height).flat_map(|y| (0..rule.width).map(move |x| (x, y))).map(|(x, y)| flat.index[(cy * rule.height + y) * e.page.width + cx * rule.width + x]).collect();
            seen.sort_unstable();
            seen.dedup();
            assert!(seen.len() <= rule.max, "cell ({cx}, {cy}) has {seen:?}");
        }
    }
}

#[test]
fn a_stroke_with_the_dither_is_one_undo_step() {
    let mut e = editor();
    e.select_tool(Tool::Rectangle(Style::Filled));
    drag(&mut e, (0, 0), (7, 7));
    e.undo();
    assert_eq!(at(&e, 0, 0), Some(Ink::Index(0)));
    assert_eq!(at(&e, 1, 0), Some(Ink::Index(0)));
}
