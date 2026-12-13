//! The Spectrum screen designer's work, now Paint's: text in the ROM's letters put at a cell and written as PRINT
//! writes it (the same bytes the designer made), or with only its INK; the attribute lock; cells selected, copied,
//! cut, pasted and flipped with their colours; the screen scrolled round a pixel or a cell at a time; what the status
//! line says of a pixel; and every way into the old designer opening Paint.

use super::*;
use crate::paint::cell_attrs::CellAttr;
use crate::paint::cell_files::{self, CellFile};
use crate::paint::editor::{Button, Editor, Mods, SelectShape, Tool, new_page};
use crate::paint::page::Surface;
use crate::paint::select::Join;
use crate::paint::text::FontSpec;
use crate::zx_screen::row_offset;

fn spectrum() -> Editor {
    Editor::new(new_page(crate::paint::format::preset("zx-spectrum").unwrap()))
}

/// The current layer's palette indexes.
fn pixels(e: &Editor) -> Vec<u8> {
    match &e.page.layers[e.page.current].surface {
        Surface::Indexed(v) => v.clone(),
        Surface::Rgb(_) => panic!("a Spectrum picture is indexed"),
    }
}

/// Sets every pixel (as one stroke) to `paint(x, y)`.
fn fill_with(e: &mut Editor, paint: impl Fn(i32, i32) -> u8) {
    e.page.begin_stroke("test");
    for y in 0..192 {
        for x in 0..256 {
            e.page.plot(x, y, crate::paint::page::Ink::Index(paint(x, y)));
        }
    }
    e.page.end_stroke();
}

fn scr(e: &Editor) -> Vec<u8> {
    cell_files::encode(&e.page, CellFile::Scr, "screen").unwrap()
}

fn print_text(e: &mut Editor, at: (i32, i32), text: &str, print: bool, at_cells: bool) {
    e.set_font(FontSpec { print, at_cells, ..FontSpec::default() });
    e.select_tool(Tool::Text);
    e.start_text(at, Button::Left);
    e.type_str(text);
    assert!(e.commit_text());
}

#[test]
fn rom_text_at_a_cell_is_the_bytes_print_at_makes() {
    // What the screen designer made of PRINT AT 2,1;"AB£" in bright red on bright yellow, clicked at (13, 19): the
    // bitmap rows 16 to 23 of cells 1 to 3, then their attributes.
    let designer: [u8; 27] = [
        0x00, 0x00, 0x00, 0x3C, 0x7C, 0x1C, 0x42, 0x42, 0x22, 0x42, 0x7C, 0x78, 0x7E, 0x42, 0x20, 0x42, 0x42, 0x20, 0x42, 0x7C, 0x7E, 0x00, 0x00, 0x00, 0x72, 0x72, 0x72,
    ];
    let mut e = spectrum();
    // Something under it, which PRINT writes over.
    fill_with(&mut e, |x, y| if (x + y) % 3 == 0 { 1 } else { 7 });
    e.fg = 10;
    e.bg = 14;
    print_text(&mut e, (13, 19), "AB\u{A3}", true, true);
    let bytes = scr(&e);
    let mut made = Vec::new();
    for y in 16..24 {
        for cx in 1..4 {
            made.push(bytes[row_offset(y) + cx]);
        }
    }
    for cx in 1..4 {
        made.push(bytes[6144 + 2 * 32 + cx]);
    }
    assert_eq!(made, designer);
    // It is one step: undone, the screen is as it was.
    let before_text = {
        let mut f = spectrum();
        fill_with(&mut f, |x, y| if (x + y) % 3 == 0 { 1 } else { 7 });
        scr(&f)
    };
    e.undo();
    assert_eq!(scr(&e), before_text);
}

#[test]
fn ink_only_text_leaves_what_is_under_the_paper() {
    let mut e = spectrum();
    fill_with(&mut e, |_, _| 7);
    e.fg = 1;
    e.bg = 2;
    print_text(&mut e, (3, 5), "Hi", false, false);
    let p = pixels(&e);
    let glyph = crate::zx_screen::glyph('H');
    for (row, bits) in glyph.iter().enumerate() {
        for column in 0..8 {
            let at = (5 + row) * 256 + 3 + column;
            let ink = bits & (0x80 >> column) != 0;
            assert_eq!(p[at], if ink { 1 } else { 7 }, "({}, {})", 3 + column, 5 + row);
        }
    }
    assert!(!p.contains(&2), "no PAPER was written");
    // Written as PRINT does, the rest of each letter's square is PAPER.
    let mut e = spectrum();
    fill_with(&mut e, |_, _| 7);
    e.fg = 1;
    e.bg = 2;
    print_text(&mut e, (3, 5), "Hi", true, false);
    assert_eq!(pixels(&e)[5 * 256 + 3], 2, "the top row of the H is PAPER");
}

#[test]
fn with_the_attribute_lock_drawing_changes_only_pixels() {
    let mut e = spectrum();
    // Every cell's own colours: red INK on yellow PAPER on the left, blue on white on the right.
    fill_with(&mut e, |x, _| if x < 128 { 6 } else { 7 });
    let cells: Vec<Option<CellAttr>> = (0..768).map(|i| Some(if i % 32 < 16 { CellAttr::two(6, 2) } else { CellAttr::two(7, 1) })).collect();
    e.page.cell_attrs = cells.clone();
    let colours = |e: &Editor| e.page.attrs_now(&e.page.flatten().index);
    let before = colours(&e);
    e.set_keep_cell_colours(true);
    e.fg = 4;
    e.select_tool(Tool::Line);
    e.press((0, 10), Button::Left, Mods::default());
    e.drag((255, 10), Mods::default());
    e.release((255, 10), Mods::default());
    let p = pixels(&e);
    assert_eq!(p[10 * 256 + 5], 2, "the left takes its cell's INK, not green");
    assert_eq!(p[10 * 256 + 200], 1);
    assert_eq!(colours(&e), before, "every cell keeps its colours");
    // The right button draws PAPER.
    e.press((0, 10), Button::Right, Mods::default());
    e.release((255, 10), Mods::default());
    let p = pixels(&e);
    assert_eq!((p[10 * 256 + 5], p[10 * 256 + 200]), (6, 7));
    // Off again, the green goes down and the cells take it.
    e.set_keep_cell_colours(false);
    e.press((0, 20), Button::Left, Mods::default());
    e.release((255, 20), Mods::default());
    assert_eq!(pixels(&e)[20 * 256 + 5], 4);
}

/// Cell (0, 0) red INK on yellow PAPER with its top left pixel set; the rest of the screen black.
fn one_red_cell() -> Editor {
    let mut e = spectrum();
    fill_with(&mut e, |x, y| match (x, y) {
        (0, 0) => 2,
        (0..8, 0..8) => 6,
        _ => 0,
    });
    e
}

#[test]
fn cells_are_selected_copied_cut_pasted_and_flipped_with_their_colours() {
    let mut e = one_red_cell();
    let red = e.page.attr_now(&e.page.flatten().index, 0, 0).unwrap();
    assert_eq!((red.ink(), red.paper()), (2, 6));
    // The Select cells tool snaps to whole cells.
    e.take_select_cells();
    e.select_shape(SelectShape::Rectangle, (3, 3), (9, 4), Join::Replace);
    let b = e.selection.as_ref().unwrap().bounds;
    assert_eq!((b.x0, b.y0, b.x1, b.y1), (0, 0, 16, 8));
    assert_eq!(e.chosen_cells(), Some((0, 0, 2, 1)));
    // Flipped left for right: the pixel and the cell's colours go across together.
    assert!(e.flip_cells(true));
    let p = pixels(&e);
    assert_eq!((p[15], p[0], p[8]), (2, 0, 6));
    assert_eq!(e.page.attr_now(&e.page.flatten().index, 1, 0), Some(red));
    // Copied, and pasted where a click puts the top left cell, part off the screen.
    assert!(e.copy_cells());
    assert!(e.start_cell_paste());
    e.press((30 * 8 + 3, 23 * 8 + 5), Button::Left, Mods::default());
    e.release((30 * 8 + 3, 23 * 8 + 5), Mods::default());
    assert!(!e.cell_edit.pasting);
    let p = pixels(&e);
    assert_eq!(p[184 * 256 + 240], 0, "cell 30 is the black one");
    assert_eq!(p[184 * 256 + 255], 2, "the red pixel at the right edge");
    assert_eq!(p[185 * 256 + 250], 6);
    // Flipped top for bottom.
    e.deselect();
    e.select_shape(SelectShape::Rectangle, (8, 0), (8, 8), Join::Replace);
    assert!(e.flip_cells(false));
    let p = pixels(&e);
    assert_eq!((p[15], p[15 + 15 * 256]), (0, 2), "the black cell came up, and the red pixel went to the bottom row");
    // Cut: copied, and left PAPER in the colours chosen.
    e.bg = 5;
    e.fg = 0;
    assert!(e.cut_cells());
    let p = pixels(&e);
    assert!((8..16).all(|x| p[x] == 5 && p[x + 15 * 256] == 5) && p[0] != 5, "only the cells selected");
    assert_eq!(e.cell_edit.clip.as_ref().map(|c| (c.across, c.down)), Some((1, 2)));
    // Each was one step.
    e.undo();
    assert_eq!(pixels(&e)[15 + 15 * 256], 2);
    // With nothing selected they work on the whole screen.
    e.deselect();
    assert_eq!(e.chosen_cells(), Some((0, 0, 32, 24)));
}

#[test]
fn the_screen_scrolls_round_a_pixel_or_a_cell_at_a_time() {
    let mut e = one_red_cell();
    let attrs = |e: &Editor| e.page.attrs_now(&e.page.flatten().index);
    let before = attrs(&e);
    // A pixel: the bitmap moves under the cells' colours, and comes back round.
    assert!(e.scroll_screen(-1, 0, false));
    let bytes = scr(&e);
    assert_eq!(bytes[row_offset(0) + 31] & 1, 1, "the set bit went off the left and came back at the right");
    assert_eq!(bytes[6144], scr(&one_red_cell())[6144], "cell 0 kept its colours");
    assert_eq!(attrs(&e)[0], before[0]);
    assert!(e.scroll_screen(1, 0, false));
    assert_eq!(scr(&e), scr(&one_red_cell()));
    e.scroll_screen(0, 1, false);
    assert_eq!(pixels(&e)[256], 2, "down a pixel, still in the red cell");
    e.undo();
    // A cell: the pixels and colours go together.
    assert!(e.scroll_screen(1, 1, true));
    let p = pixels(&e);
    assert_eq!((p[8 * 256 + 8], p[9 * 256 + 9]), (2, 6));
    assert_eq!(attrs(&e)[33], before[0]);
    e.scroll_screen(-2, -2, true);
    let p = pixels(&e);
    assert_eq!((p[184 * 256 + 248], p[185 * 256 + 249]), (2, 6), "round to the bottom right cell");
    assert_eq!(attrs(&e)[767], before[0]);
}

#[test]
fn the_status_line_says_where_the_pixel_is_kept() {
    let mut e = one_red_cell();
    e.page.flash[0] = true;
    let s = e.zx_status((0, 0)).unwrap();
    assert!(s.contains("AT 0,0") && s.contains("INK 2 PAPER 6") && s.contains("FLASH") && !s.contains("BRIGHT"), "{s}");
    assert!(s.contains("$4000") && s.contains("$5800"), "{s}");
    let s = e.zx_status((8, 9)).unwrap();
    assert!(s.contains("AT 1,1") && s.contains("$4121") && s.contains("$5821"), "{s}");
    let s = e.zx_status((255, 191)).unwrap();
    assert!(s.contains("AT 23,31") && s.contains("$57FF") && s.contains("$5AFF"), "{s}");
    assert!(e.zx_status((256, 0)).is_none());
}

#[test]
fn flash_is_painted_with_the_cell_colours_and_undone() {
    let mut e = one_red_cell();
    e.cell_edit.flash = true;
    e.select_tool(Tool::CellColours);
    e.press((20, 20), Button::Left, Mods::default());
    e.release((20, 20), Mods::default());
    assert!(e.page.flash[2 * 32 + 2]);
    assert_eq!(scr(&e)[6144 + 2 * 32 + 2] & 0x80, 0x80);
    e.undo();
    assert!(!e.page.flash[2 * 32 + 2]);
}

fn new_app() -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    (app, Context::default())
}

fn front_page(app: &Limoniter) -> &crate::paint::page::Page {
    &app.docs[app.active].paint.as_ref().expect("a Paint tab").editor.page
}

#[test]
fn every_way_into_the_screen_designer_opens_paint() {
    // Tools, ZX Spectrum and Next, Screen designer, with nothing in front: a new Spectrum picture.
    let (mut app, _ctx) = new_app();
    app.open_spectrum_in_paint();
    assert_eq!(front_page(&app).format.id, "zx-spectrum");
    // With a .scr in front, that screen.
    let dir = std::env::temp_dir().join(format!("limoniter-zx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut made = one_red_cell();
    made.page.flash[5] = true;
    let bytes = scr(&made);
    let path = dir.join("loading.scr");
    std::fs::write(&path, &bytes).unwrap();
    let (mut app, _ctx) = new_app();
    app.open_path(&path);
    if app.docs[app.active].paint.is_none() {
        app.open_spectrum_in_paint();
    }
    assert_eq!(cell_files::encode(front_page(&app), CellFile::Scr, "x").unwrap(), bytes);
    // The Ripper's and the picture converter's screens go the same way.
    let (mut app, _ctx) = new_app();
    assert!(app.open_scr_in_paint(&bytes, "ripped"));
    assert_eq!(cell_files::encode(front_page(&app), CellFile::Scr, "x").unwrap(), bytes);
    assert!(!app.open_scr_in_paint(&[0; 100], "short.scr"));
    // The attribute lock goes with the picture's machine, from the settings.
    app.paint_prefs.colour_cells[0] = false;
    assert!(app.open_scr_in_paint(&bytes, "again.scr"));
    assert!(front_page(&app).keep_cell_colours);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lock_is_kept_in_the_settings_for_each_machine() {
    let mut prefs = super::paint_host::PaintPrefs::default();
    assert_eq!(prefs.colour_cells, [true; 3]);
    prefs.colour_cells[0] = false;
    let back = super::paint_host::PaintPrefs::from_settings(&prefs.to_settings());
    assert_eq!(back.colour_cells, [false, true, true]);
}

#[test]
fn every_way_into_the_next_painter_opens_paint() {
    use crate::next_screen::{NextMode, NextScreen};
    let (mut app, _ctx) = new_app();
    app.open_next_in_paint();
    assert_eq!(front_page(&app).format.id, "next-layer2-256");
    // A Next screen in front, and the picture converter's: the same screen, and the same files from it.
    let mut screen = NextScreen::new(NextMode::Layer2Wide);
    screen.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = (i % 251) as u8);
    screen.palette[3] = 0x1FF;
    let dir = std::env::temp_dir().join(format!("limoniter-next-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wide.nxi");
    std::fs::write(&path, screen.nxi()).unwrap();
    let (mut app, _ctx) = new_app();
    app.open_path(&path);
    if app.docs[app.active].paint.is_none() {
        app.open_next_in_paint();
    }
    let back = crate::paint::next_files::screen_of(front_page(&app)).unwrap();
    assert_eq!(back.nxi(), screen.nxi());
    let (mut app, _ctx) = new_app();
    app.open_next_screen_in_paint(&screen);
    assert_eq!(front_page(&app).format.id, "next-layer2-320");
    // Paint opens the Next's screen files itself, too.
    let page = crate::paint::files::load("wide.nxi", screen.nxi()).unwrap();
    assert_eq!(crate::paint::next_files::screen_of(&page).unwrap(), back);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_next_screen_scrolls_round_and_recolours() {
    let mut e = Editor::new(new_page(crate::paint::format::preset("next-layer2-256").unwrap()));
    fill_with(&mut e, |x, y| if (x, y) == (0, 0) { 9 } else { 1 });
    assert!(e.can_scroll() && !e.has_bit_cells());
    assert!(e.scroll_screen(-1, 0, false));
    assert_eq!(pixels(&e)[255], 9, "off the left, back at the right");
    assert!(e.scroll_screen(0, 1, true));
    assert_eq!(pixels(&e)[8 * 256 + 255], 9, "8 down");
    e.undo();
    e.undo();
    assert_eq!(pixels(&e)[0], 9);
    // The left colour made the right one, in the selection.
    e.fg = 1;
    e.bg = 4;
    e.select_shape(SelectShape::Rectangle, (0, 0), (3, 0), Join::Replace);
    assert_eq!(e.recolour_selection(), 3);
    let p = pixels(&e);
    assert_eq!((p[0], p[1], p[3], p[4], p[256]), (9, 4, 4, 1, 1));
}

#[test]
fn an_opened_scr_offers_edit_in_limonite_paint_which_opens_it_there() {
    let dir = std::env::temp_dir().join(format!("limoniter-zx-offer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = scr(&one_red_cell());
    let path = dir.join("screen.scr");
    std::fs::write(&path, &bytes).unwrap();
    let (mut app, ctx) = new_app();
    assert!(app.open_path(&path));
    assert!(app.docs[app.active].picture.is_some(), "it opens as a picture");
    // 0.22 offered the button only for Paint's own kinds of file, not the machines' screens Paint opens.
    let mut offered = false;
    for _ in 0..3 {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
        fn walk(shape: &egui::Shape, found: &mut bool) {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == "Edit in Limonite Paint" => *found = true,
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, found)),
                _ => {}
            }
        }
        output.shapes.iter().for_each(|c| walk(&c.shape, &mut offered));
    }
    assert!(offered, "the button is there");
    assert!(app.can(Command::Paint(super::paint_host::PaintAct::OpenThis)));
    app.open_paint_file(&path);
    assert_eq!(front_page(&app).format.id, "zx-spectrum");
    assert_eq!(cell_files::encode(front_page(&app), CellFile::Scr, "x").unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&dir);
}
