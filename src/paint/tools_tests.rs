//! The editor's grid, symmetry, text and ellipse turning, driven by presses and drags as the screen drives them.

use super::aids::{Grid, Kind};
use super::editor::{Button, Editor, Gesture, Mods, TextMove, Tool};
use super::format::Format;
use super::page::{Ink, Page};
use super::palette::starting_colours;
use super::raster::{self, Pt, Style};
use super::text::{Face, FontSpec};
use std::collections::BTreeSet;

fn editor(w: usize, h: usize) -> Editor {
    let mut f = Format::custom(w, h, 8);
    f.palette = starting_colours(8);
    Editor::new(Page::new(f))
}

fn pixels(e: &Editor, colour: u8) -> BTreeSet<Pt> {
    let l = &e.page.layers[e.page.current];
    (0..e.page.width as i32).flat_map(|x| (0..e.page.height as i32).map(move |y| (x, y))).filter(|&(x, y)| l.ink_at(x, y) == Some(Ink::Index(colour))).collect()
}

/// Every pixel that has been painted: the page starts as the background colour, which is index 0.
fn anything(e: &Editor) -> BTreeSet<Pt> {
    let l = &e.page.layers[e.page.current];
    (0..e.page.width as i32).flat_map(|x| (0..e.page.height as i32).map(move |y| (x, y))).filter(|&(x, y)| l.ink_at(x, y).is_some_and(|i| i != Ink::Index(0))).collect()
}

fn stroke(e: &mut Editor, a: Pt, b: Pt) {
    let m = Mods::default();
    e.press(a, Button::Left, m);
    e.drag(b, m);
    e.release(b, m);
}

fn click(e: &mut Editor, p: Pt) {
    let m = Mods::default();
    e.press(p, Button::Left, m);
    e.release(p, m);
}

fn hack(size: i32, smooth: bool) -> FontSpec {
    FontSpec { face: Face::Outline { family: "Hack".into(), file: None }, size, smooth, ..FontSpec::default() }
}

// ---------- Text ----------

#[test]
fn typed_text_is_the_fonts_own_bitmap_where_it_was_clicked() {
    let mut e = editor(80, 40);
    e.select_tool(Tool::Text);
    click(&mut e, (10, 5));
    e.type_str("Hi");
    assert!(e.text_editing());
    assert!(anything(&e).is_empty(), "still text, not pixels, while it is being edited");
    assert!(e.preview().iter().any(|(p, _)| !p.is_empty()), "but it shows");
    e.commit_text();
    let mut want = BTreeSet::new();
    for (k, c) in ['H', 'i'].into_iter().enumerate() {
        for (row, bits) in crate::screen_designer::glyph(c).iter().enumerate() {
            for col in 0..8 {
                if bits & (0x80 >> col) != 0 {
                    want.insert((10 + k as i32 * 8 + col, 5 + row as i32));
                }
            }
        }
    }
    assert_eq!(pixels(&e, e.fg), want);
}

#[test]
fn backspace_arrows_and_new_lines_edit_the_text() {
    let mut e = editor(80, 40);
    e.select_tool(Tool::Text);
    click(&mut e, (0, 0));
    e.type_str("ABC");
    e.text_backspace();
    e.type_char('\n');
    e.type_str("D");
    e.text_move(TextMove::Up);
    e.text_move(TextMove::End);
    e.type_str("X");
    assert_eq!(e.aids.text.as_ref().unwrap().text, "ABX\nD");
    e.text_move(TextMove::Home);
    e.text_delete();
    assert_eq!(e.aids.text.as_ref().unwrap().text, "BX\nD");
    e.text_move(TextMove::Down);
    e.type_str("é\u{7}");
    assert_eq!(e.aids.text.as_ref().unwrap().text, "BX\néD", "other control characters are dropped, and an accent is one letter");
    e.text_backspace();
    assert_eq!(e.aids.text.as_ref().unwrap().text, "BX\nD");
    e.type_str("a\r\nb");
    assert_eq!(e.aids.text.as_ref().unwrap().text, "BX\na\nbD", "a pasted Windows line end is one new line");
}

#[test]
fn text_wraps_at_the_pages_edge() {
    let mut e = editor(80, 40);
    e.select_tool(Tool::Text);
    // Room for two letters (the page is 80 wide and the text starts at 64).
    click(&mut e, (64, 0));
    e.type_str("ABC");
    e.commit_text();
    let c = crate::screen_designer::glyph('C');
    let want: BTreeSet<Pt> = (0..8).flat_map(|r| (0..8).filter(move |&x| c[r] & (0x80 >> x) != 0).map(move |x| (64 + x, 8 + r as i32))).collect();
    let low: BTreeSet<Pt> = pixels(&e, e.fg).into_iter().filter(|p| p.1 >= 8).collect();
    assert_eq!(low, want, "the third letter is at the start of the next line, at the same left");
}

#[test]
fn committing_is_one_undoable_step_named_text() {
    let mut e = editor(80, 40);
    e.select_tool(Tool::Text);
    click(&mut e, (4, 4));
    e.type_str("Hello");
    // Another tool puts the text down.
    e.select_tool(Tool::Line);
    assert!(!e.text_editing());
    assert!(!anything(&e).is_empty());
    assert_eq!(e.page.undo_names(), ["Text"]);
    e.undo();
    assert!(anything(&e).is_empty(), "one undo takes all of it away");
    // So do Esc (cancel) and a click elsewhere; and empty text leaves no step.
    e.select_tool(Tool::Text);
    click(&mut e, (4, 4));
    e.type_str("A");
    click(&mut e, (40, 20));
    assert!(e.text_editing(), "the click put the first text down and began another");
    assert_eq!(e.page.undo_names().len(), 1);
    e.cancel();
    assert!(!e.text_editing());
    assert_eq!(e.page.undo_names().len(), 1, "nothing typed, nothing put down");
}

#[test]
fn text_is_dragged_to_move_it_while_it_is_editable() {
    let mut e = editor(80, 40);
    e.select_tool(Tool::Text);
    click(&mut e, (10, 10));
    e.type_str("A");
    let m = Mods::default();
    e.press((12, 12), Button::Left, m);
    e.drag((17, 15), m);
    e.release((17, 15), m);
    assert_eq!(e.aids.text.as_ref().unwrap().at, (15, 13));
    e.commit_text();
    assert!(pixels(&e, e.fg).iter().all(|p| p.0 >= 15 && p.1 >= 13));
}

#[test]
fn crisp_text_has_only_the_foreground_and_smoothed_text_blends_into_the_palette() {
    let mut e = editor(120, 40);
    e.page.palette.colours = vec![[0, 0, 0], [255, 255, 255], [85, 85, 85], [170, 170, 170]];
    e.fg = 1;
    e.bg = 0;
    e.set_font(hack(24, false));
    e.select_tool(Tool::Text);
    click(&mut e, (4, 4));
    e.type_str("Og");
    e.commit_text();
    let used: BTreeSet<String> = anything(&e).into_iter().filter_map(|(x, y)| e.page.layers[e.page.current].ink_at(x, y)).map(|i| format!("{i:?}")).collect();
    assert_eq!(used.len(), 1, "crisp: one colour");
    assert!(used.contains(&format!("{:?}", Ink::Index(1))));
    let crisp = anything(&e).len();
    assert!(crisp > 50);
    e.undo();
    e.set_font(hack(24, true));
    click(&mut e, (4, 4));
    e.type_str("Og");
    e.commit_text();
    let used: BTreeSet<String> = anything(&e).into_iter().filter_map(|(x, y)| e.page.layers[e.page.current].ink_at(x, y)).map(|i| format!("{i:?}")).collect();
    assert!(used.len() >= 3, "smoothed: the greys of the palette appear at the edges: {used:?}");
    assert!(used.iter().all(|i| ["Index(0)", "Index(1)", "Index(2)", "Index(3)"].contains(&i.as_str())), "and nothing that isn't in the palette");
}

// ---------- The grid ----------

#[test]
fn the_grid_snaps_every_tools_points() {
    let mut e = editor(80, 60);
    e.aids.grid = Grid { on: true, w: 10, h: 10, x: 0, y: 0, ..Grid::default() };
    e.select_tool(Tool::Line);
    stroke(&mut e, (13, 17), (38, 22));
    let brush = e.brush();
    let want: BTreeSet<Pt> = raster::brush_line(&brush, (10, 20), (40, 20), 1).into_iter().collect();
    assert_eq!(pixels(&e, e.fg), want);
    e.select_tool(Tool::Rectangle(Style::Outline));
    e.fg = 2;
    stroke(&mut e, (1, 33), (24, 48));
    let rect: BTreeSet<Pt> = raster::rectangle((0, 30), (20, 50)).outline.into_iter().collect();
    assert_eq!(pixels(&e, 2), rect);
    // With the grid off nothing moves.
    e.toggle_grid();
    e.select_tool(Tool::Dotted);
    e.fg = 3;
    click(&mut e, (7, 8));
    assert_eq!(pixels(&e, 3), [(7, 8)].into_iter().collect());
}

#[test]
fn dragging_a_cell_adjusts_the_grid() {
    let mut e = editor(80, 60);
    e.adjust_grid();
    stroke(&mut e, (13, 21), (23, 29));
    let g = e.aids.grid;
    assert_eq!((g.w, g.h, g.x, g.y), (10, 8, 3, 5));
    assert!(anything(&e).is_empty(), "adjusting paints nothing");
    assert_eq!(e.aids.adjust, super::aids::Adjust::Off);
}

// ---------- Symmetry ----------

fn dot(e: &mut Editor, p: Pt) {
    e.select_tool(Tool::Dotted);
    click(e, p);
}

#[test]
fn point_symmetry_of_order_six_paints_six_copies_and_mirror_twelve() {
    let mut e = editor(101, 101);
    e.aids.symmetry.on = true;
    e.aids.symmetry.centre = (50, 50);
    e.aids.symmetry.order = 6;
    dot(&mut e, (80, 50));
    assert_eq!(pixels(&e, e.fg).len(), 6);
    assert!(pixels(&e, e.fg).contains(&(80, 50)) && pixels(&e, e.fg).contains(&(35, 50 + 26)) || pixels(&e, e.fg).contains(&(35, 50 - 26)));
    e.undo();
    e.aids.symmetry.mirror = true;
    dot(&mut e, (80, 40));
    assert_eq!(pixels(&e, e.fg).len(), 12);
}

#[test]
fn symmetry_repeats_lines_shapes_and_freehand() {
    let mut e = editor(101, 101);
    e.aids.symmetry.on = true;
    e.aids.symmetry.centre = (50, 50);
    e.aids.symmetry.order = 4;
    e.select_tool(Tool::Line);
    stroke(&mut e, (60, 50), (70, 55));
    let one: BTreeSet<Pt> = raster::brush_line(&e.brush(), (60, 50), (70, 55), 1).into_iter().collect();
    let all = pixels(&e, e.fg);
    assert_eq!(all.len(), one.len() * 4);
    assert!(one.is_subset(&all));
    e.undo();
    e.select_tool(Tool::Circle(Style::Filled));
    stroke(&mut e, (70, 50), (73, 50));
    let all = pixels(&e, e.fg);
    for c in [(70, 50), (50, 70), (30, 50), (50, 30)] {
        assert!(all.contains(&c), "a circle at {c:?}");
    }
    e.undo();
    e.select_tool(Tool::Continuous);
    let m = Mods::default();
    e.press((60, 50), Button::Left, m);
    e.drag((60, 58), m);
    e.release((60, 58), m);
    let all = pixels(&e, e.fg);
    assert!(all.contains(&(60, 54)) && all.contains(&(46, 60)) && all.contains(&(40, 46)) && all.contains(&(54, 40)), "the stroke is turned about the centre each quarter");
}

#[test]
fn the_airbrush_and_text_follow_the_symmetry_too() {
    let mut e = editor(101, 101);
    e.aids.symmetry.on = true;
    e.aids.symmetry.centre = (50, 50);
    e.aids.symmetry.order = 2;
    // A spray on the right half puts dots on the left half too, turned about the centre.
    e.select_tool(Tool::Airbrush);
    let m = Mods::default();
    e.press((80, 50), Button::Left, m);
    for _ in 0..10 {
        e.tick();
    }
    e.release((80, 50), m);
    let sprayed = pixels(&e, e.fg);
    assert!(sprayed.iter().any(|p| p.0 > 60) && sprayed.iter().any(|p| p.0 < 40), "both sides: {sprayed:?}");
    e.undo();
    // Text typed on the right appears turned on the left.
    e.select_tool(Tool::Text);
    click(&mut e, (60, 20));
    e.type_str("Hi");
    e.commit_text();
    let typed = pixels(&e, e.fg);
    assert!(typed.iter().any(|p| p.0 >= 60) && typed.iter().any(|p| p.0 <= 40), "both copies: {typed:?}");
}

#[test]
fn a_tile_symmetry_repeats_what_is_drawn_in_one_cell() {
    let mut e = editor(80, 60);
    e.aids.symmetry.on = true;
    e.aids.symmetry.kind = Kind::Tile;
    e.aids.symmetry.tile_w = 20;
    e.aids.symmetry.tile_h = 15;
    dot(&mut e, (25, 20));
    let got = pixels(&e, e.fg);
    assert_eq!(got.len(), 4 * 4);
    assert!(got.iter().all(|&(x, y)| x % 20 == 5 && y % 15 == 5));
}

// ---------- Ellipses ----------

fn outline(e: &Editor, c: Pt, rx: i32, ry: i32, angle: f32) -> BTreeSet<Pt> {
    raster::stamp_path(&e.brush(), &raster::ellipse(c, rx, ry, angle).outline, 1).into_iter().collect()
}

#[test]
fn deluxe_paints_way_turns_an_ellipse_by_moving_the_mouse_until_a_click() {
    let mut e = editor(100, 80);
    e.aids.turn_live = true;
    e.select_tool(Tool::Ellipse(Style::Outline));
    let m = Mods::default();
    e.press((50, 40), Button::Left, m);
    e.drag((70, 50), m);
    e.release((70, 50), m);
    assert!(matches!(e.gesture, Gesture::Turn { rx: 20, ry: 10, .. }), "{:?}", e.gesture);
    assert!(anything(&e).is_empty(), "not set yet");
    e.drag((50, 80), m);
    let angle = e.turning().unwrap();
    assert!((angle - (90.0 - 26.0)).abs() <= 1.0, "{angle}");
    assert!(e.preview().iter().any(|(p, _)| !p.is_empty()), "the turned ellipse shows as it goes");
    click(&mut e, (50, 80));
    assert_eq!(e.gesture, Gesture::Idle);
    assert_eq!(pixels(&e, e.fg), outline(&e, (50, 40), 20, 10, angle));
    assert_eq!(e.page.undo_names().len(), 1);
}

#[test]
fn an_ellipse_drawn_plainly_can_be_turned_by_its_handle() {
    let mut e = editor(100, 80);
    e.select_tool(Tool::Ellipse(Style::Outline));
    stroke(&mut e, (50, 40), (70, 50));
    assert_eq!(pixels(&e, e.fg), outline(&e, (50, 40), 20, 10, 0.0), "as it always was");
    let h = e.ellipse_handle().expect("a handle beyond its right end");
    assert!(h.0 > 70 && h.1 == 40);
    // Pulled down to a quarter turn.
    let m = Mods::default();
    e.press(h, Button::Left, m);
    assert!(anything(&e).is_empty(), "taken back while it is turned");
    e.drag((50, 40 + h.0 - 50), m);
    e.release((50, 40 + h.0 - 50), m);
    assert_eq!(pixels(&e, e.fg), outline(&e, (50, 40), 20, 10, 90.0));
    assert_eq!(e.page.undo_names().len(), 1, "still the one step");
    // Any other press ends the chance.
    e.select_tool(Tool::Dotted);
    click(&mut e, (5, 5));
    assert!(e.ellipse_handle().is_none());
}
