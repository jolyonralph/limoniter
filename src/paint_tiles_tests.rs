//! Tile maps in Limonite Paint, in the whole window: opening CharPad's and Limoniter's own files as pictures, saving
//! them unchanged byte for byte as the tile map editor does, the export the tile map editor writes, the map tools
//! with the mouse, the Tiles panel, and the commands a tile map can't have.

use super::paint_host::PaintAct;
use super::tests::{app_with, draw};
use super::*;
use crate::paint::page::{Ink, MapTool};
use crate::tile_map::{Mode, Part};
use crate::tile_map_editor::Editor as TileEditor;
use egui::{Event, PointerButton};

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("limoniter-paint-tiles-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn page(app: &mut Limoniter) -> &mut crate::paint::page::Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

fn testdata() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tile_testdata");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| paint_tiles_host::is_tile_map_name(p)).collect();
    files.sort();
    files
}

#[test]
fn charpad_and_own_files_open_in_paint_and_save_unchanged_as_the_tile_map_editor_saves_them() {
    let dir = folder("same");
    // An .ltm of the editor's own, saved by the editor.
    let ltm = dir.join("level.ltm");
    let mut editor = TileEditor::new(crate::tile_map::example());
    tile_map_host::save_tile_map(&mut editor, &ltm).unwrap();
    let mut files = testdata();
    assert!(files.len() >= 10, "the CharPad test files are there");
    files.push(ltm);
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&file), "{}", file.display());
        assert!(page(&mut app).tile_map().is_some(), "{} opens as a tile map", file.display());
        // What the tile map editor saves the file as…
        let mut editor = TileEditor::default();
        tile_map_host::load_tile_map(&mut editor, &file, &bytes).unwrap();
        let name = file.file_name().unwrap();
        let by_editor = dir.join(format!("editor-{}", name.to_string_lossy()));
        tile_map_host::save_tile_map(&mut editor, &by_editor).unwrap();
        // … is what Paint saves it as, unchanged.
        let by_paint = dir.join(format!("paint-{}", name.to_string_lossy()));
        let at = app.active;
        assert!(app.paint_write_asking(at, &by_paint, false), "{}", file.display());
        assert_eq!(std::fs::read(&by_paint).unwrap(), std::fs::read(&by_editor).unwrap(), "{}", file.display());
        assert_eq!(app.docs[at].path.as_deref(), Some(by_paint.as_path()));
        if file.extension().is_some_and(|e| e == "ltm") {
            assert_eq!(std::fs::read(&by_paint).unwrap(), bytes, "the editor's own file comes back byte for byte");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn painted_and_saved_the_tile_map_editor_reads_the_change() {
    let dir = folder("painted");
    let file = dir.join("level.ltm");
    std::fs::write(&file, crate::tile_map::example().to_text()).unwrap();
    let (mut app, _ctx) = app_with("");
    assert!(app.open_path(&file));
    // Paint a pixel of the bricks (tile 1, character 1) at one of its places: every place shows it.
    let (x, y) = (3 * 16, 6 * 16);
    page(&mut app).stroke("Dot", |p| p.plot(x, y, Ink::Index(1)));
    let at = app.active;
    assert!(app.docs[at].paint.as_deref().unwrap().editor.modified() || page(&mut app).can_undo());
    assert!(app.paint_write_asking(at, &file, false));
    let back = crate::tile_map::Project::from_text(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_ne!(back.chars[1], crate::tile_map::example().chars[1]);
    // The tile map editor, opened over it, has the same tile map.
    app.open_tile_map();
    assert_eq!(app.tile_map.as_ref().unwrap().project, back);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_export_is_the_tile_map_editors() {
    let (mut app, _ctx) = app_with("");
    let file = testdata().into_iter().find(|f| f.to_string_lossy().contains("mc-per-char-tiles-ctm8")).unwrap();
    assert!(app.open_path(&file));
    let mut editor = TileEditor::default();
    tile_map_host::load_tile_map(&mut editor, &file, &std::fs::read(&file).unwrap()).unwrap();
    let project = page(&mut app).tile_project().unwrap();
    let tm = page(&mut app).tile_map().unwrap().clone();
    assert_eq!(tm.label, editor.label);
    for form in [crate::table_gen::Form::Acme, crate::table_gen::Form::Z80, crate::table_gen::Form::Basic, crate::table_gen::Form::C] {
        editor.form = form;
        editor.parts = Part::ALL.to_vec();
        assert_eq!(project.source(&tm.label, &Part::ALL, form, 1000), editor.source(), "{form:?}");
    }
    let dir = folder("binaries");
    let n = paint_tiles_host::write_binaries(&project, &tm.label, &tm.parts, false, &dir).unwrap();
    let by_editor = editor.project.binaries(&editor.label, &tm.parts, false);
    assert_eq!(n, by_editor.len());
    for (name, bytes) in by_editor {
        assert_eq!(std::fs::read(dir.join(&name)).unwrap(), bytes, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_tile_map_takes_the_map_tools_with_the_mouse_and_draws_its_panel() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewTileMap);
    assert!(app.paint_new_tiles.is_some());
    draw(&mut app, &ctx, Vec::new());
    app.paint_new_tiles = None;
    app.open_new_tile_map(Mode::C64Multicolour, (2, 2), (12, 8));
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(page(&mut app).tile_map().is_some());
    {
        let tm = page(&mut app).tile_map_mut().unwrap();
        tm.tool = Some(MapTool::Place);
        tm.choose(4);
    }
    // A click on the map's place (2, 1) places tile 4 there, as one step.
    let at = app.active;
    let pos = app.docs[at].paint.as_deref().unwrap().screen_of((2 * 16 + 5, 16 + 5));
    let modifiers = egui::Modifiers::default();
    draw(&mut app, &ctx, vec![Event::PointerMoved(pos)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers }]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers }]);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(page(&mut app).tile_map().unwrap().project.get(0, 2, 1), 4);
    assert_eq!(page(&mut app).undo_names(), vec!["Place tiles"]);
    assert!(app.docs[at].paint.as_deref().unwrap().editor.modified());
    // The mouse over the map: the panel knows the tile under it.
    let over = app.docs[at].paint.as_deref().unwrap().screen_of((2 * 16 + 9, 16 + 9));
    draw(&mut app, &ctx, vec![Event::PointerMoved(over)]);
    draw(&mut app, &ctx, Vec::new());
    let tab = app.docs[at].paint.as_deref().unwrap();
    let hover = tab.tiles_view.hover.expect("the pointer is over the page");
    assert_eq!(tab.editor.page.tile_map().unwrap().under(0, hover.0, hover.1).map(|u| u.1), Some(4));
    // The commands that would change the layers or the size are off; Export is on.
    for act in [PaintAct::NewLayer, PaintAct::DeleteLayer, PaintAct::Resize, PaintAct::CropPicture, PaintAct::CanvasSize, PaintAct::Flatten] {
        assert!(!app.paint_can(act));
    }
    assert!(app.paint_can(PaintAct::ExportTiles));
    app.paint_act(PaintAct::ExportTiles);
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.docs[at].paint.as_deref().unwrap().tiles_view.export_open);
    // Undo through Paint's own undo.
    app.paint_undo(false);
    assert_eq!(page(&mut app).tile_map().unwrap().project.get(0, 2, 1), 0);
}

#[test]
fn every_mode_draws_in_paint() {
    let (mut app, ctx) = app_with("");
    for mode in Mode::ALL {
        app.open_new_tile_map(mode, (2, 2), (6, 4));
        page(&mut app).stroke("Dot", |p| p.plot(1, 1, Ink::Index(1)));
        for _ in 0..2 {
            draw(&mut app, &ctx, Vec::new());
        }
        assert!(page(&mut app).tile_map().is_some(), "{mode:?}");
    }
}

fn tab(app: &mut Limoniter) -> &mut paint_screen::PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

#[test]
fn a_tile_opens_on_its_own_to_paint_and_closes_back_to_the_map_as_it_was() {
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Hires, (2, 2), (12, 8));
    page(&mut app).tile_map_mut().unwrap().tool = Some(MapTool::Place);
    page(&mut app).tile_map_mut().unwrap().choose(3);
    page(&mut app).map_press(16, 16, false);
    page(&mut app).map_release();
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    let (zoom, pan) = (tab(&mut app).editor.view.zoom, tab(&mut app).editor.view.pan);
    tab(&mut app).open_tile_view(3);
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(tab(&mut app).tile_view_open());
    // The canvas is the tile alone, bigger than the map was shown.
    assert_eq!((page(&mut app).width, page(&mut app).height), (16, 16));
    assert!(tab(&mut app).editor.view.zoom > zoom);
    // Painted: the map's tile set has it, as a step of the map's, at once.
    page(&mut app).stroke("Dot", |p| p.plot(9, 1, Ink::Index(1)));
    draw(&mut app, &ctx, Vec::new());
    let map = tab(&mut app).map_page().tile_map().unwrap().project.clone();
    assert_eq!(map.chars[13].pixels[8 + 1], 1, "tile 3's second character");
    assert_eq!(map.layers[0].cells.len(), 12 * 8, "the map is still the map");
    // Esc goes back to the map, where it was.
    draw(&mut app, &ctx, vec![Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::default() }]);
    draw(&mut app, &ctx, Vec::new());
    assert!(!tab(&mut app).tile_view_open());
    assert_eq!((page(&mut app).width, page(&mut app).height), (12 * 16, 8 * 16));
    assert_eq!((tab(&mut app).editor.view.zoom, tab(&mut app).editor.view.pan), (zoom, pan));
    assert_eq!(page(&mut app).layers[0].ink_at(16 + 9, 16 + 1), Some(Ink::Index(1)), "the placed tile shows the paint (pen 1)");
    // One step on the map: undone, the tile is as it was.
    assert_eq!(page(&mut app).undo_names().last().copied(), Some("Paint the tile"));
    page(&mut app).undo();
    assert_eq!(page(&mut app).tile_map().unwrap().project.chars[13].pixels[9], 0);
    // Saving while a tile is open saves the map.
    tab(&mut app).open_tile_view(3);
    let dir = folder("tile-view");
    let file = dir.join("m.ltm");
    let at = app.active;
    assert!(app.paint_write_asking(at, &file, false));
    assert!(!tab(&mut app).tile_view_open());
    assert_eq!(crate::tile_map::Project::from_text(&std::fs::read_to_string(&file).unwrap()).unwrap().map_size, (12, 8));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tile_grid_and_shading_are_remembered_and_never_painted() {
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Multicolour, (2, 2), (6, 4));
    draw(&mut app, &ctx, Vec::new());
    let before = crate::paint::flatten::flatten(page(&mut app));
    app.paint_prefs.tile_grid = true;
    app.paint_prefs.tile_shade = true;
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(tab(&mut app).tiles_view.grid && tab(&mut app).tiles_view.shade);
    let after = crate::paint::flatten::flatten(page(&mut app));
    assert_eq!((before.index, before.rgb), (after.index, after.rgb));
    // Kept with the settings.
    let back = paint_host::PaintPrefs::from_settings(&app.paint_prefs.to_settings());
    assert!(back.tile_grid && back.tile_shade);
    assert!(!paint_host::PaintPrefs::from_settings("").tile_grid);
}

#[test]
fn tile_sets_save_and_load_with_a_warning_where_they_do_not_match() {
    let dir = folder("sets");
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Hires, (2, 2), (4, 4));
    page(&mut app).stroke("Dot", |p| p.plot(0, 0, Ink::Index(1)));
    for name in ["set.lts", "set.png", "set.bin", "set.64c"] {
        tab(&mut app).save_tile_set(&dir.join(name)).unwrap();
    }
    assert!(std::fs::read_to_string(dir.join("set.lts")).unwrap().starts_with("limoniter-tileset"));
    // Loaded into a map of 4×4 tiles: the difference is said, and loading anyway cuts nothing (2×2 into 4×4 is put
    // together).
    app.open_new_tile_map(Mode::C64Hires, (4, 4), (2, 2));
    tab(&mut app).start_tile_set_load(&dir.join("set.lts")).unwrap();
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    let map = page(&mut app).tile_map().unwrap().project.clone();
    let b = tab(&mut app).tiles_view.load.as_ref().unwrap();
    assert_eq!(b.size, (2, 2), "the file's own tile size");
    let words = crate::tile_set::differences(&b.source, &map, b.size);
    assert!(words[0].contains("2\u{D7}2") && words[0].contains("4\u{D7}4"), "{words:?}");
    tab(&mut app).finish_tile_set_load().unwrap();
    assert!(tab(&mut app).tiles_view.load.is_none());
    let p = page(&mut app).tile_map().unwrap().project.clone();
    assert_eq!(p.chars[0].pixels[0], 1, "tile 0's first character, painted");
    assert_eq!(p.tiles[0].cells[..4], [0, 1, 4, 5], "four 2×2 tiles make a 4×4 one");
    page(&mut app).undo();
    assert_eq!(page(&mut app).tile_map().unwrap().project.chars[0].pixels[0], 0);
    // A PNG sheet asks for its tile size, the map's to start with; raw characters too.
    for name in ["set.png", "set.bin", "set.64c"] {
        tab(&mut app).start_tile_set_load(&dir.join(name)).unwrap();
        draw(&mut app, &ctx, Vec::new());
        let b = tab(&mut app).tiles_view.load.as_mut().unwrap();
        assert_eq!(b.size, (4, 4), "{name}");
        b.size = (2, 2);
        b.add = false;
        tab(&mut app).finish_tile_set_load().unwrap_or_else(|e| panic!("{name}: {e}"));
        page(&mut app).undo();
    }
    // What isn't a tile set is refused with a reason.
    std::fs::write(dir.join("x.txt"), "x").unwrap();
    assert!(tab(&mut app).start_tile_set_load(&dir.join("x.txt")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pen_painted_on_a_tile_on_its_own_shows_at_once_there_and_on_the_map() {
    use crate::paint::editor::{Button as Pen, Mods};
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::Spectrum, (1, 1), (3, 1));
    page(&mut app).change_tiles("Set up", |tm| {
        for x in 0..3 {
            tm.project.set(0, x, 0, 1);
        }
    });
    tab(&mut app).open_tile_view(1);
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    let spectrum = crate::retro_convert::SPECTRUM;
    assert_eq!(tab(&mut app).shown_rgb(5, 5), spectrum[7], "white PAPER");
    // A drag with INK: while the button is down, the tile and the map behind show it.
    tab(&mut app).editor.fg = 1;
    tab(&mut app).editor.tool = crate::paint::editor::Tool::Continuous;
    tab(&mut app).editor.press((5, 5), Pen::Left, Mods::default());
    tab(&mut app).editor.drag((6, 5), Mods::default());
    draw(&mut app, &ctx, Vec::new());
    assert!(page(&mut app).stroke_open());
    assert_eq!(tab(&mut app).shown_rgb(5, 5), spectrum[0], "black INK, while painting");
    let map = tab(&mut app).map_page();
    assert_eq!(map.layers[0].ink_at(2 * 8 + 5, 5), Some(Ink::Index(1)), "the map behind shows it too");
    assert!(map.undo_names().iter().all(|n| *n != "Paint the tile"), "no step until the stroke ends");
    tab(&mut app).editor.release((6, 5), Mods::default());
    draw(&mut app, &ctx, Vec::new());
    let map = tab(&mut app).map_page();
    assert_eq!(map.layers[0].ink_at(8 + 6, 5), Some(Ink::Index(1)));
    assert_eq!(map.undo_names().iter().filter(|n| **n == "Paint the tile").count(), 1, "one step for the stroke");
    assert_eq!(map.tile_map().unwrap().project.chars[1].colours[0], 0x38, "no colour changed");
    // Back on the map, undone: as it was.
    tab(&mut app).close_tile_view();
    page(&mut app).undo();
    assert_eq!(page(&mut app).layers[0].ink_at(8 + 5, 5), Some(Ink::Index(0)));
}

#[test]
fn the_brush_cursor_is_the_shape_of_the_pixels_it_paints() {
    use super::paint_screen::Xf;
    let view = |aspect: f32| Xf { clip: egui::Rect::EVERYTHING, origin: egui::Pos2::ZERO, sx: 4.0 * aspect, sy: 4.0 };
    // A C64 multicolour picture: its pixels are twice as wide as tall (and the C64's a little narrower).
    let r = view(2.0).brush_rect((3, 5), (1, 1), 1);
    assert_eq!((r.width(), r.height()), (8.0, 4.0));
    assert_eq!(r.min, egui::pos2(24.0, 20.0));
    // An Amiga hires picture's are half as wide.
    let r = view(0.5).brush_rect((3, 5), (2, 2), 1);
    assert_eq!((r.width(), r.height()), (4.0, 8.0));
    // A tile map's multicolour characters keep eight page pixels: a one-pixel brush covers the pair it paints.
    let aspect = crate::c64_gfx::PIXEL_ASPECT;
    let r = view(aspect).brush_rect((3, 5), (1, 1), 2);
    assert_eq!(r.min.x, 2.0 * 4.0 * aspect);
    assert!((r.width() / r.height() - 2.0 * aspect).abs() < 1e-4);
    let r = view(aspect).brush_rect((4, 5), (3, 1), 2);
    assert!((r.width() - 4.0 * 4.0 * aspect).abs() < 1e-4, "pixels 4 to 6 are the pairs 4-5 and 6-7");
}

#[test]
fn painting_a_tile_on_the_map_chooses_it_for_its_colours() {
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Hires, (2, 2), (8, 4));
    page(&mut app).change_tiles("Set up", |tm| {
        tm.project.colouring = crate::tile_map::Colouring::Tile;
        tm.project.set(0, 2, 1, 6);
    });
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert_eq!(page(&mut app).tile_map().unwrap().tile, 1);
    let at = app.active;
    let pos = app.docs[at].paint.as_deref().unwrap().screen_of((2 * 16 + 9, 16 + 1));
    let modifiers = egui::Modifiers::default();
    draw(&mut app, &ctx, vec![Event::PointerMoved(pos)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers }]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers }]);
    draw(&mut app, &ctx, Vec::new());
    let tm = page(&mut app).tile_map().unwrap();
    assert_eq!((tm.tile, tm.char), (6, 25));
}

#[test]
fn in_a_tile_on_its_own_alt_and_a_click_chooses_a_character_for_its_colours() {
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Multicolour, (2, 2), (4, 2));
    page(&mut app).change_tiles("Colouring", |tm| tm.project.colouring = crate::tile_map::Colouring::Char);
    tab(&mut app).open_tile_view(3);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert_eq!(page(&mut app).tile_map().unwrap().char, 12, "the tile's first character to start with");
    // Over the bottom right character: it's under the mouse, and Alt and a click chooses it without painting.
    let at = app.active;
    let pos = app.docs[at].paint.as_deref().unwrap().screen_of((12, 12));
    let alt = egui::Modifiers { alt: true, ..Default::default() };
    draw(&mut app, &ctx, vec![Event::PointerMoved(pos)]);
    assert_eq!(tab(&mut app).tiles_view.hover, Some((12, 12)));
    // Alt held down while the button goes down and up.
    draw(&mut app, &ctx, vec![Event::ModifiersChanged(alt), Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: alt }]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: alt }]);
    draw(&mut app, &ctx, vec![Event::ModifiersChanged(egui::Modifiers::default())]);
    assert_eq!(page(&mut app).tile_map().unwrap().char, 15);
    assert!(!page(&mut app).can_undo(), "nothing was painted");
}

#[test]
fn the_toolbox_shows_pens_that_paint_but_cant_be_recoloured() {
    use super::paint_screen::Hit;
    use crate::paint::editor::Button as Pen;
    let (mut app, ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Multicolour, (2, 2), (8, 4));
    for _ in 0..2 {
        draw(&mut app, &ctx, Vec::new());
    }
    // Four pens, and no more.
    for i in 0..4 {
        assert!(tab(&mut app).rect_of(Hit::Swatch(i)).is_some(), "pen {i}");
    }
    assert!(tab(&mut app).rect_of(Hit::Swatch(4)).is_none());
    let click = |app: &mut Limoniter, ctx: &egui::Context, i: u8, times: usize| {
        let pos = tab(app).rect_of(Hit::Swatch(i)).unwrap().center();
        let modifiers = egui::Modifiers::default();
        draw(app, ctx, vec![Event::PointerMoved(pos)]);
        for _ in 0..times {
            draw(app, ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers }]);
            draw(app, ctx, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers }]);
        }
        draw(app, ctx, Vec::new());
    };
    click(&mut app, &ctx, 2, 1);
    assert_eq!(tab(&mut app).editor.fg, 2);
    // A double-click opens no colour box: the pens' colours are set under Colours.
    let before = page(&mut app).tile_map().unwrap().project.clone();
    click(&mut app, &ctx, 1, 2);
    assert!(tab(&mut app).tool_box.is_none());
    assert!(!tab(&mut app).tiles_view.show_colours, "the Colours section was shown");
    tab(&mut app).open_colour_box(1);
    assert!(tab(&mut app).tool_box.is_none());
    assert_eq!(page(&mut app).tile_map().unwrap().project, before);
    // The eyedropper picks pens.
    page(&mut app).stroke("Dot", |p| p.plot(16 + 3, 3, crate::paint::page::Ink::Index(2)));
    tab(&mut app).editor.set_colour(Pen::Left, 0);
    tab(&mut app).editor.pick((16 + 3, 3), Pen::Left, false);
    assert_eq!(tab(&mut app).editor.fg, 2);
    tab(&mut app).editor.pick((16 + 3, 3), Pen::Right, true);
    assert_eq!(tab(&mut app).editor.bg, 2, "from what's seen too");
}

#[test]
fn a_map_painted_with_pens_saves_its_bits_and_its_picture_in_colours() {
    let dir = folder("pens");
    let (mut app, _ctx) = app_with("");
    app.open_new_tile_map(Mode::C64Multicolour, (1, 1), (2, 1));
    page(&mut app).change_tiles("Set up", |tm| tm.project.set(0, 1, 0, 1));
    page(&mut app).stroke("Dot", |p| p.plot(8 + 2, 0, crate::paint::page::Ink::Index(1)));
    let at = app.active;
    let file = dir.join("m.ltm");
    assert!(app.paint_write_asking(at, &file, false));
    let back = crate::tile_map::Project::from_text(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(back.chars[1].pixels[2..4], [0, 1]);
    // As a PNG: the colours shown, not the pens.
    let png = dir.join("m.png");
    assert!(app.paint_write(at, &png));
    let picture = crate::paint::files::load_png(&std::fs::read(&png).unwrap()).unwrap();
    let flat = crate::paint::flatten::flatten(&picture);
    assert_eq!(flat.rgb[8 + 2], crate::c64_gfx::PEPTO[11]);
    let _ = std::fs::remove_dir_all(&dir);
}
