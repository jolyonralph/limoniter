//! Loading a picture into the open Paint picture: the question, the conversion, and undo.

use super::paint_import::{self, Colours, Options, Placing};
use super::paint_import_host::{Reply, Stage};
use super::*;
use crate::paint::page::Surface;
use crate::quantise::{Dither, Image};

fn app_on(id: &str) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    app
}

fn gradient(w: usize, h: usize) -> Image {
    let rgba = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 90, 255]).collect();
    Image { width: w, height: h, rgba }
}

fn page(app: &mut Limoniter) -> &mut crate::paint::page::Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

fn png_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-import-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pic.png");
    let image = gradient(40, 30);
    let bytes = crate::paint::files::rgba_png(image.width, image.height, &image.rgba).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn opening_a_picture_asks_and_new_opens_it_as_before() {
    let mut app = app_on("amiga-lores-pal");
    let tabs = app.docs.len();
    let path = png_file("ask");
    assert!(app.open_path(&path));
    assert_eq!(app.docs.len(), tabs, "nothing opened yet");
    assert_eq!(app.paint_import.as_ref().map(|b| b.stage), Some(Stage::Ask));
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::New);
    assert_eq!(app.docs.len(), tabs + 1);
    assert!(app.docs[app.active].paint.is_none(), "an ordinary picture tab, as before");
    assert!(app.paint_import.is_none());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn load_goes_on_to_the_convert_box_and_ok_adds_a_layer() {
    let mut app = app_on("amiga-lores-pal");
    let path = png_file("load");
    app.open_path(&path);
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Load);
    assert_eq!(app.paint_import.as_ref().map(|b| b.stage), Some(Stage::Convert));
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Apply);
    assert_eq!(page(&mut app).layers.len(), 2);
    assert_eq!(app.docs[app.active].path, None, "the tab keeps its own place");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_converted_layer_has_the_pages_size_and_valid_indices() {
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let mut o = Options::for_page(p);
    for placing in Placing::ALL {
        o.placing = placing;
        let made = paint_import::convert(p, &gradient(50, 20), "x", &o);
        assert_eq!((made.layer.width, made.layer.height), (p.width, p.height));
        let Surface::Indexed(v) = &made.layer.surface else { panic!() };
        assert_eq!(v.len(), p.width * p.height);
        assert!(v.iter().all(|&i| usize::from(i) < p.format.colours()));
    }
}

#[test]
fn keeping_the_palette_leaves_it_byte_identical() {
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.colours = Colours::Keep;
    let made = paint_import::convert(p, &gradient(32, 32), "x", &o);
    assert!(made.palette.is_none());
    let before = p.palette.clone();
    p.import_layer(made.layer, made.palette, false);
    assert_eq!(p.palette, before);
}

#[test]
fn the_best_palette_of_an_ocs_page_is_on_the_four_bit_grid() {
    let app = &mut app_on("amiga-hires");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.colours = Colours::Best;
    o.dither = Dither::None;
    let made = paint_import::convert(p, &gradient(64, 48), "x", &o);
    let new = made.palette.expect("a new palette");
    assert_eq!(new.len(), p.palette.len());
    assert_ne!(new, p.palette);
    for c in &new.colours {
        for &v in c {
            assert_eq!(v, crate::colour_edit::byte_of(crate::colour_edit::level_of(v, 4), 4), "{c:?} is on the grid");
        }
    }
}

#[test]
fn fitting_inside_fills_the_border_with_the_chosen_colour() {
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.placing = Placing::Inside;
    o.border = 5;
    // A tall picture on a wide page leaves the sides.
    let made = paint_import::convert(p, &gradient(10, 100), "x", &o);
    let Surface::Indexed(v) = &made.layer.surface else { panic!() };
    assert_eq!(v[0], 5);
    assert_eq!(v[p.width - 1], 5);
    assert_eq!(v[p.width * (p.height - 1)], 5);
    assert!(v.iter().any(|&i| i != 5), "and the picture is there");
}

#[test]
fn one_undo_removes_the_import_and_its_palette() {
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let (layers, palette) = (p.layers.len(), p.palette.clone());
    let mut o = Options::for_page(p);
    o.colours = Colours::Best;
    let made = paint_import::convert(p, &gradient(32, 32), "x", &o);
    p.import_layer(made.layer, made.palette, false);
    assert_eq!(p.layers.len(), layers + 1);
    assert!(p.undo().is_some());
    assert_eq!(p.layers.len(), layers);
    assert_eq!(p.palette, palette);
    assert!(p.redo().is_some());
    assert_eq!(p.layers.len(), layers + 1);
}

#[test]
fn replacing_the_current_layer_keeps_its_name_and_undoes() {
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let name = p.layers[0].props.name.clone();
    let mut o = Options::for_page(p);
    o.replace = true;
    let made = paint_import::convert(p, &gradient(32, 32), "x", &o);
    p.import_layer(made.layer, made.palette, true);
    assert_eq!((p.layers.len(), p.layers[0].props.name.clone()), (1, name.clone()));
    p.undo();
    assert_eq!(p.layers[0].props.name, name);
}

// ---- Reduce colours ----

use super::paint_reduce::{self, By, ReduceOptions};

fn painted(id: &str) -> Limoniter {
    let mut app = app_on(id);
    let p = page(&mut app);
    // Every colour of the palette in stripes, so there is something to reduce.
    let n = p.palette.len();
    let w = p.width;
    p.stroke("stripes", |p| {
        for y in 0..p.height as i32 {
            for x in 0..w as i32 {
                p.plot(x, y, crate::paint::page::Ink::Index(((x as usize / 4 + y as usize / 4) % n) as u8));
            }
        }
    });
    app
}

#[test]
fn reducing_to_four_colours_leaves_every_index_below_four() {
    let mut app = painted("amiga-lores-pal");
    let p = page(&mut app);
    let mut o = ReduceOptions::for_page(p);
    o.colours = 4;
    let made = paint_reduce::reduce(p, &o);
    assert_eq!(made.palette.len(), 4);
    for (_, s) in &made.surfaces {
        let Surface::Indexed(v) = s else { panic!() };
        assert!(v.iter().all(|&i| i < 4));
    }
}

#[test]
fn reducing_by_two_bitplanes_is_four_colours_and_lowers_the_depth() {
    let mut app = painted("amiga-lores-pal");
    let p = page(&mut app);
    let mut by_count = ReduceOptions::for_page(p);
    by_count.colours = 4;
    let mut by_planes = by_count.clone();
    by_planes.by = By::Bitplanes;
    by_planes.planes = 2;
    let (a, b) = (paint_reduce::reduce(p, &by_count), paint_reduce::reduce(p, &by_planes));
    assert_eq!(a.palette, b.palette);
    assert!(a.surfaces == b.surfaces);
    p.reduce_to("Reduce colours", b.palette, b.surfaces);
    assert_eq!(p.plane_count(), 2);
}

#[test]
fn one_undo_restores_the_picture_after_reducing() {
    let mut app = painted("amiga-lores-pal");
    let p = page(&mut app);
    let (before, palette) = (p.flatten(), p.palette.clone());
    let mut o = ReduceOptions::for_page(p);
    o.colours = 3;
    let made = paint_reduce::reduce(p, &o);
    p.reduce_to("Reduce colours", made.palette, made.surfaces);
    assert_ne!(p.flatten().index, before.index);
    assert!(p.undo().is_some());
    assert_eq!(p.flatten().index, before.index);
    assert_eq!(p.palette, palette);
}

#[test]
fn both_boxes_draw_and_the_reduce_box_applies() {
    let mut app = painted("amiga-lores-pal");
    let ctx = Context::default();
    let path = png_file("draw");
    app.open_path(&path);
    ctx.run_ui(Default::default(), |ui| app.paint_import_window(ui.ctx())).textures_delta.clear();
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Load);
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |ui| app.paint_import_window(ui.ctx())).textures_delta.clear();
    }
    assert!(app.paint_import.is_some());
    app.paint_act(paint_host::PaintAct::Reduce);
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |ui| app.paint_reduce_window(ui.ctx())).textures_delta.clear();
    }
    let b = app.paint_reduce.take().expect("the box is open");
    app.apply_paint_reduce(&b);
    assert!(page(&mut app).palette.len() < 32);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn increasing_colours_adds_places_and_leaves_the_picture_alone() {
    let mut app = painted("amiga-lores-pal");
    let p = page(&mut app);
    let mut o = ReduceOptions::for_page(p);
    o.colours = 4;
    let made = paint_reduce::reduce(p, &o);
    p.reduce_to("Reduce colours", made.palette, made.surfaces);
    assert!(paint_reduce::can_increase(p));
    assert_eq!(paint_reduce::most_colours(p), 32, "OCS low resolution has five bitplanes");
    let before = p.flatten();
    let first = p.palette.colours.clone();
    for fill in [paint_reduce::NewColours::Starting, paint_reduce::NewColours::Copies, paint_reduce::NewColours::Black] {
        let more = paint_reduce::increased(p, 16, fill);
        assert_eq!(more.len(), 16);
        assert_eq!(&more.colours[..4], &first[..], "the colours there were stay");
        assert!(more.colours.iter().all(|&c| more.snapped(c) == c), "every new colour is one the machine has");
        if fill == paint_reduce::NewColours::Copies {
            assert_eq!(more.colours[5], first[1]);
        }
    }
    // Never more than the mode can show.
    assert_eq!(paint_reduce::increased(p, 999, paint_reduce::NewColours::Black).len(), 32);
    // By the box, as one step that undoes.
    let doc = app.docs[app.active].id;
    let mut b = paint_reduce_host::IncreaseBox::new(doc, page(&mut app));
    assert_eq!(b.target(page(&mut app)), 8, "one bitplane more");
    b.by = By::Colours;
    b.colours = 16;
    app.apply_paint_increase(&b);
    let p = page(&mut app);
    assert_eq!(p.palette.len(), 16);
    assert_eq!(p.plane_count(), 4);
    assert_eq!(p.flatten().rgb, before.rgb, "the picture looks the same");
    assert!(p.undo().is_some());
    assert_eq!(p.palette.len(), 4);
}
