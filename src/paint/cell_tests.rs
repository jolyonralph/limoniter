//! The cell machines in Paint: each preset opens and paints within its rule, the clash policy changes what a stroke
//! does, and a cell's colours can be painted without moving the pixels that are set.

use super::editor::{Button, Editor, Mods, Tool, new_page};
use super::format::{Clash, Format, preset};
use super::page::Page;

const CELL_PRESETS: [&str; 6] = ["zx-spectrum", "zx-timex-hicolour", "c64-hires", "c64-multicolour", "c64-sprite-multicolour", "msx-screen2"];

fn editor(id: &str, clash: Clash) -> Editor {
    let mut f = preset(id).unwrap();
    f.clash = clash;
    Editor::new(new_page(f))
}

fn seen(e: &Editor) -> Vec<u8> {
    super::flatten::flatten(&e.page).index
}

fn cell_colours(e: &Editor, cx: usize, cy: usize) -> Vec<u8> {
    let rule = e.page.format.cells.unwrap();
    let w = e.page.width;
    let s = seen(e);
    let mut v: Vec<u8> = (0..rule.height).flat_map(|y| (0..rule.width).map(move |x| (x, y))).map(|(x, y)| s[(cy * rule.height + y) * w + cx * rule.width + x]).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// A filled rectangle as one stroke of the page.
fn block(e: &mut Editor, a: (i32, i32), b: (i32, i32), colour: u8) {
    e.page.stroke("block", |p| p.plot_all(&super::raster::rectangle(a, b).fill, super::page::Ink::Index(colour)));
}

fn stroke(e: &mut Editor, a: (i32, i32), b: (i32, i32), colour: u8) {
    e.fg = colour;
    let m = Mods::default();
    e.press(a, Button::Left, m);
    e.drag(b, m);
    e.release(b, m);
}

#[test]
fn every_cell_preset_can_be_chosen_and_opens_with_the_machines_colours() {
    for id in CELL_PRESETS {
        let f = preset(id).unwrap();
        let page = new_page(f.clone());
        assert!(page.palette.is_locked(1), "{id}: the machine's colours are fixed");
        assert_eq!(page.palette.len(), 16, "{id}");
        assert_eq!(page.palette.colours, f.palette, "{id}");
        assert_eq!((page.width, page.height), (f.width, f.height));
    }
}

#[test]
fn every_cell_preset_paints_within_its_rule() {
    for id in CELL_PRESETS {
        let mut e = editor(id, Clash::Recolour);
        e.select_tool(Tool::Continuous);
        let last = e.page.width as i32 - 1;
        for (n, c) in [3u8, 5, 6, 12].into_iter().enumerate() {
            stroke(&mut e, (0, n as i32), (last, n as i32), c);
        }
        let rule = e.page.format.cells.unwrap();
        for cy in 0..e.page.height.div_ceil(rule.height) {
            for cx in 0..e.page.width.div_ceil(rule.width) {
                let mut c = cell_colours(&e, cx, cy);
                if rule.background {
                    c.retain(|&m| m != e.page.background);
                }
                assert!(c.len() <= rule.max, "{id}: cell {cx},{cy} has {c:?}");
            }
        }
    }
}

#[test]
fn the_clash_policy_decides_what_a_third_colour_does() {
    // Hires: 2 colours in a cell. Paper 0 and ink 1 in the first cell, then a stroke in 5.
    let run = |clash: Clash| {
        let mut e = editor("c64-hires", clash);
        e.select_tool(Tool::Continuous);
        block(&mut e, (0, 0), (7, 7), 0);
        block(&mut e, (0, 0), (7, 0), 1);
        stroke(&mut e, (0, 4), (7, 4), 5);
        cell_colours(&e, 0, 0)
    };
    let recolour = run(Clash::Recolour);
    assert!(recolour.contains(&5) && recolour.len() == 2, "{recolour:?}");
    let lock = run(Clash::Lock);
    assert!(!lock.contains(&5) && lock.len() == 2, "lock refuses the third colour: {lock:?}");
    let nearest = run(Clash::Nearest);
    assert!(!nearest.contains(&5) && nearest.len() == 2, "nearest maps it: {nearest:?}");
}

#[test]
fn painting_cell_colours_changes_colours_and_not_the_set_pixels() {
    let mut e = editor("zx-spectrum", Clash::Recolour);
    block(&mut e, (0, 0), (7, 7), 7);
    block(&mut e, (1, 1), (6, 1), 2);
    let before = seen(&e);
    let ink_places: Vec<usize> = (0..before.len()).filter(|&i| before[i] == 2).collect();
    assert_eq!(ink_places.len(), 6);
    let steps = e.page.undo_names().len();
    e.select_tool(Tool::CellColours);
    // Left button: INK (the foreground), BRIGHT follows.
    stroke(&mut e, (3, 3), (4, 3), 12);
    let after = seen(&e);
    let now: Vec<usize> = (0..after.len()).filter(|&i| after[i] == 12).collect();
    assert_eq!(now, ink_places, "the same pixels are set, in the new ink");
    assert_eq!(after[0], 15, "the paper went bright with the ink");
    assert_eq!(e.page.undo_names().len(), steps + 1, "one undo step for the stroke");
    // Right button: PAPER (the background).
    e.bg = 14;
    let m = Mods::default();
    e.press((2, 2), Button::Right, m);
    e.release((2, 2), m);
    let paper = seen(&e);
    assert_eq!(paper[0], 14);
    assert!(ink_places.iter().all(|&i| paper[i] == 12));
    // The next cell is untouched.
    assert_eq!(paper[8], before[8]);
    // Undo puts everything back.
    e.undo();
    e.undo();
    assert_eq!(seen(&e), before);
}

#[test]
fn the_clash_is_a_setting_of_the_picture() {
    let mut e = editor("zx-spectrum", Clash::Recolour);
    assert_eq!(e.page.format.clash, Clash::Recolour);
    e.set_clash(Clash::Lock);
    assert_eq!(e.page.format.clash, Clash::Lock);
    assert_eq!(Clash::from_code(Clash::Nearest.code()), Clash::Nearest);
    assert_eq!(Clash::from_code("junk"), Clash::Recolour);
}

#[test]
fn a_stroke_in_progress_reports_the_cells_it_would_recolour() {
    let mut page = Page::new(preset("zx-spectrum").unwrap());
    page.begin_stroke("x");
    page.plot_all(&[(0, 0), (1, 0), (2, 0)], super::page::Ink::Index(2));
    page.plot_all(&[(3, 0)], super::page::Ink::Index(4));
    let clashes = page.stroke_clashes();
    assert_eq!(clashes.len(), 1);
    assert_eq!((clashes[0].x0, clashes[0].y0, clashes[0].x1, clashes[0].y1), (0, 0, 8, 8));
    page.end_stroke();
    assert!(page.stroke_clashes().is_empty());
    let _: Format = page.format.clone();
}

#[test]
fn the_attributes_only_view_shows_cells_as_two_colours() {
    let mut e = editor("zx-spectrum", Clash::Recolour);
    block(&mut e, (0, 0), (7, 7), 7);
    block(&mut e, (0, 0), (0, 7), 1);
    e.toggle_attributes_only();
    let flat = super::flatten::flatten_shown(&e.page);
    let colour = |i: u8| e.page.palette.get(i);
    assert_eq!(flat.rgb[0], colour(7), "the ink column is thin, so the cell shows as paper with a small inset");
    assert_eq!(flat.rgb[3 * 256 + 3], colour(1), "the inset is the INK");
    assert_eq!(flat.index[3 * 256 + 3], 7, "but only what's shown changes: the picture's pixel is still PAPER");
    assert!(e.page.attrs_only);
    e.toggle_attributes_only();
    assert_eq!(super::flatten::flatten_shown(&e.page).index[0], 1);
}
