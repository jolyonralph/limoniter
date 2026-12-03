//! Each cell's INK and PAPER kept with the page: painting keeps a colour's role, the bitmap view shows and paints the
//! bits, a cell's bits turn over or its colours change round, the whole picture is put in colour order once, and the
//! attributes go with undo, crops and OpenRaster files.

use super::cell_attrs::CellAttr;
use super::editor::{Button, Editor, Mods, Tool, new_page};
use super::format::{CellRule, Clash, Format, preset};
use super::page::{Ink, Page, Rect};
use super::select::Selection;

fn editor(id: &str) -> Editor {
    let mut f = preset(id).unwrap();
    f.clash = Clash::Recolour;
    Editor::new(new_page(f))
}

fn seen(page: &Page) -> Vec<u8> {
    super::flatten::flatten(page).index
}

/// A filled rectangle as one stroke of the page.
fn block(e: &mut Editor, a: (i32, i32), b: (i32, i32), colour: u8) {
    e.page.stroke("block", |p| p.plot_all(&super::raster::rectangle(a, b).fill, Ink::Index(colour)));
}

fn click(e: &mut Editor, p: (i32, i32), button: Button) {
    let m = Mods::default();
    e.press(p, button, m);
    e.release(p, m);
}

/// The first Spectrum cell: white PAPER with a red INK pattern, set as a stroke would set it.
fn red_on_white() -> Editor {
    let mut e = editor("zx-spectrum");
    block(&mut e, (0, 0), (7, 7), 7);
    block(&mut e, (0, 0), (1, 7), 2);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)));
    e
}

#[test]
fn a_colour_keeps_its_role_however_much_of_the_cell_it_fills() {
    let mut e = red_on_white();
    // Red now fills most of the cell, but it is still the INK.
    block(&mut e, (2, 0), (6, 7), 2);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)));
    // A new colour in place of the white PAPER takes its role: the red stays the INK.
    block(&mut e, (7, 0), (7, 7), 4);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(4, 2)));
    // And in place of the INK, the INK's.
    let mut e = red_on_white();
    block(&mut e, (0, 3), (7, 3), 5);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 5)));
    // Undo takes the attributes back with the pixels.
    e.undo();
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)));
}

#[test]
fn the_bitmap_view_shows_the_bits() {
    let mut e = red_on_white();
    block(&mut e, (2, 0), (6, 7), 2);
    e.show_cell_colours(false);
    let shown = super::flatten::flatten_shown(&e.page);
    assert_eq!(shown.rgb[0], [0, 0, 0], "red, the INK, is a set bit though it fills most of the cell");
    assert_eq!(shown.rgb[7], [255, 255, 255], "white, the PAPER, is clear");
    assert_eq!(seen(&e.page)[0], 2, "the picture is as it was");
    // Hiding the bitmap shows the attributes instead, and the two views aren't both hidden.
    e.show_bitmap(false);
    assert!(e.page.attrs_only && !e.page.colours_hidden);
}

#[test]
fn painting_in_the_bitmap_view_sets_and_clears_bits() {
    let mut e = red_on_white();
    e.show_cell_colours(false);
    e.select_tool(Tool::Dotted);
    e.fg = 9;
    click(&mut e, (5, 5), Button::Left);
    click(&mut e, (0, 0), Button::Right);
    let s = seen(&e.page);
    assert_eq!((s[5 * 256 + 5], s[0]), (2, 7), "set takes the cell's INK and clear its PAPER, whatever the colours chosen");
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)), "the cell's colours aren't changed");
    // A cell never set has its attributes worked out first: a black cell's set bits take a white INK.
    click(&mut e, (12, 3), Button::Left);
    assert_eq!(seen(&e.page)[3 * 256 + 12], 7);
}

#[test]
fn the_cell_colours_tool_paints_a_hidden_ink() {
    let mut e = editor("zx-spectrum");
    block(&mut e, (0, 0), (7, 7), 7);
    let before = seen(&e.page);
    let steps = e.page.undo_names().len();
    e.select_tool(Tool::CellColours);
    e.fg = 1;
    click(&mut e, (3, 3), Button::Left);
    assert_eq!(seen(&e.page), before, "no pixel is set, so none changes");
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 1)));
    assert_eq!(e.page.undo_names().len(), steps + 1);
    e.undo();
    assert_ne!(e.page.cell_attrs[0], Some(CellAttr::two(7, 1)));
}

#[test]
fn inverting_a_cell_turns_its_bits_over_and_swapping_keeps_its_look() {
    let mut e = red_on_white();
    let before = seen(&e.page);
    e.select_tool(Tool::CellColours);
    e.pointer = (3, 3);
    assert!(e.key_char('x').is_none());
    let s = seen(&e.page);
    assert_eq!((s[0], s[2], s[8]), (7, 2, before[8]), "red and white change places in that cell alone");
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)), "INK and PAPER are left alone");
    e.undo();
    assert_eq!(seen(&e.page), before);
    // Swapping: the same look, the colours kept the other way round.
    assert!(e.swap_cells(Some((3, 3))));
    assert_eq!(seen(&e.page), before);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(2, 7)));
    e.undo();
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 2)));
}

#[test]
fn inverting_and_swapping_work_on_every_cell_the_selection_touches() {
    let mut e = red_on_white();
    block(&mut e, (8, 0), (15, 7), 5);
    block(&mut e, (8, 0), (8, 0), 1);
    let before = seen(&e.page);
    let attrs = e.page.cell_attrs.clone();
    e.selection = Some(Selection::rectangle(256, 192, (6, 2), (9, 3)));
    let steps = e.page.undo_names().len();
    assert!(e.invert_cells(None));
    assert_eq!(e.page.undo_names().len(), steps + 1, "one step for both cells");
    let s = seen(&e.page);
    assert_eq!((s[0], s[8], s[9], s[16]), (7, 5, 1, before[16]));
    e.undo();
    assert_eq!(seen(&e.page), before);
    assert!(e.swap_cells(None));
    assert_eq!(seen(&e.page), before);
    assert_eq!((e.page.cell_attrs[0], e.page.cell_attrs[1]), (Some(CellAttr::two(2, 7)), Some(CellAttr::two(1, 5))));
    e.undo();
    assert_eq!(e.page.cell_attrs, attrs);
}

#[test]
fn normalising_changes_no_pixel_and_runs_once() {
    let mut e = editor("zx-spectrum");
    // Cells of two colours each way round, some bright, and one of a single colour.
    for cx in 0..12 {
        let (a, b) = ((cx % 7 + 1) as u8, (cx * 3 % 8) as u8);
        let off = if cx % 3 == 0 { 8 } else { 0 };
        block(&mut e, (cx * 8, 0), (cx * 8 + 7, 7), a + off);
        if a != b {
            block(&mut e, (cx * 8, 0), (cx * 8 + 2, 7), b + off);
        }
    }
    let before = seen(&e.page);
    let steps = e.page.undo_names().len();
    let n = e.normalise_cells();
    assert!(n > 0);
    assert_eq!(seen(&e.page), before, "no pixel's colour changes");
    assert_eq!(e.page.undo_names().len(), steps + 1, "one step");
    let now = e.page.attrs_now(&before);
    assert!(now.iter().all(|a| a.paper() & 7 <= a.ink() & 7), "the lower colour is the PAPER everywhere");
    assert_eq!(e.normalise_cells(), 0, "the second time changes nothing");
    assert_eq!(e.page.undo_names().len(), steps + 1);
    // The bits are turned over where a cell was changed round: the saved screen looks the same.
    let scr = super::cell_files::encode(&e.page, super::cell_files::CellFile::Scr, "t").unwrap();
    let back = super::cell_files::decode("t.scr", &scr).unwrap();
    let shown = |p: &Page| super::flatten::flatten(p).rgb;
    assert_eq!(shown(&back), shown(&e.page));
}

#[test]
fn the_attributes_go_through_an_openraster_file() {
    let mut e = red_on_white();
    e.swap_cells(Some((0, 0)));
    let bytes = super::files::ora_bytes(&e.page).unwrap();
    let back = super::files::load_ora(bytes).unwrap();
    assert_eq!(back.cell_attrs, e.page.cell_attrs);
    assert_eq!(back.cell_attrs[0], Some(CellAttr::two(2, 7)));
}

fn cell_sheet() -> Page {
    let mut f = Format::custom(32, 16, 16);
    f.cells = Some(CellRule { width: 8, height: 8, max: 2, shared_bright: false, background: false, banks: None });
    let mut p = Page::new(f);
    for (i, a) in p.cell_attrs.iter_mut().enumerate() {
        *a = Some(CellAttr::two(i as u8, 15));
    }
    p
}

#[test]
fn a_crop_by_whole_cells_keeps_the_attributes_and_others_clear_them() {
    let p = cell_sheet();
    let mut q = p.clone();
    q.replace_whole("Crop", super::resize::crop(&p, Rect::new(8, 0, 32, 16), None).unwrap());
    assert_eq!((q.cell_attrs[0], q.cell_attrs[3]), (p.cell_attrs[1], p.cell_attrs[5]), "the cells moved one to the left");
    let mut q = p.clone();
    q.replace_whole("Crop", super::resize::crop(&p, Rect::new(4, 0, 28, 16), None).unwrap());
    assert!(q.cell_attrs.iter().all(Option::is_none), "half a cell along, no cell lines up");
    let o = super::resize::ResizeOptions { method: super::resize::Method::Nearest, dither: crate::quantise::Dither::None, strength: 0.0 };
    let mut q = p.clone();
    q.replace_whole("Resize", super::resize::resize(&p, (64, 32), &o).unwrap());
    assert!(q.cell_attrs.iter().all(Option::is_none), "a resized cell isn't the old one");
    q.undo();
    assert_eq!(q.cell_attrs, p.cell_attrs);
}

/// With the bitmap hidden, the cell colours tool changes a cell's colours and nothing else: the view's pattern (its
/// PAPER with the INK inset) is only what's shown, never written into the picture.
#[test]
fn painting_cell_colours_with_the_bitmap_hidden_keeps_the_pixels() {
    let mut e = red_on_white();
    let before = seen(&e.page);
    e.show_bitmap(false);
    assert!(e.page.attrs_only);
    e.select_tool(Tool::CellColours);
    e.fg = 4;
    click(&mut e, (3, 3), Button::Left);
    let after = seen(&e.page);
    assert_eq!(e.page.cell_attrs[0], Some(CellAttr::two(7, 4)), "the INK is green now");
    for y in 0..8usize {
        for x in 0..8usize {
            let (was, now) = (before[y * 256 + x], after[y * 256 + x]);
            assert_eq!(now, if was == 2 { 4 } else { was }, "pixel {x},{y}: only the INK's pixels change colour");
        }
    }
    // And the PAPER with the right button, the same way.
    e.bg = 5;
    click(&mut e, (6, 6), Button::Right);
    let again = seen(&e.page);
    assert_eq!((again[6 * 256 + 6], again[0]), (5, 4), "the white pixels are the new PAPER, the INK's stay");
    e.show_bitmap(true);
    assert_eq!(seen(&e.page)[3 * 256 + 3], 5, "the middle of the cell, where the view showed INK, is still PAPER");
}

/// On a multicolour cell the keys 1, 2 and 3 choose which of its three colours the cell colours tool paints, and the
/// title bar says which; on a two-colour cell it says the left button paints INK and the right PAPER.
#[test]
fn the_cell_colours_tool_says_what_it_paints_and_multicolour_chooses_a_slot() {
    let e = editor("zx-spectrum");
    assert!(e.cell_tool_note().contains("INK") && e.cell_tool_note().contains("PAPER"));
    let mut e = editor("c64-multicolour");
    // A cell with three colours besides the background (0): 2 on the left, 5 in the middle, 7 on the right.
    block(&mut e, (0, 0), (1, 7), 2);
    block(&mut e, (2, 0), (2, 7), 5);
    block(&mut e, (3, 0), (3, 7), 7);
    let attr = e.page.cell_attrs[0].expect("kept");
    e.select_tool(Tool::CellColours);
    e.key_char('2');
    assert_eq!(e.cell_slot, 2);
    assert!(e.cell_tool_note().contains("10"), "{}", e.cell_tool_note());
    let old = attr.0[1];
    e.fg = 14;
    click(&mut e, (1, 1), Button::Left);
    let s = seen(&e.page);
    let row: Vec<u8> = s[..4].to_vec();
    assert_eq!(e.page.cell_attrs[0].unwrap().0[1], 14, "slot 2 is the new colour");
    assert!(row.iter().all(|&c| c != old), "the old slot 2 colour's pixels became 14: {row:?}");
    for (k, &c) in attr.0.iter().enumerate() {
        if k != 1 {
            assert!(row.contains(&c), "slot {} kept: {row:?}", k + 1);
        }
    }
}
