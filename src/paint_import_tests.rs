//! Loading a picture into the open Paint picture: the question, the conversion, and undo.

use super::paint_import::{self, Colours, Options, Placing};
use super::paint_import_host::{self as paint_import_host, Reply, Stage};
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

// ---- File, Convert to ----

fn convert_to(app: &mut Limoniter, id: &str) {
    let doc = app.docs[app.active].id;
    app.paint_act(paint_host::PaintAct::ConvertTo);
    let b = app.paint_new.take().expect("the New picture box opens in convert mode");
    assert_eq!(b.convert.map(|c| c.doc), Some(doc));
    app.start_convert_to(doc, crate::paint::format::preset(id).unwrap());
}

fn painted_amiga() -> Limoniter {
    let mut app = app_on("amiga-lores-pal");
    let p = page(&mut app);
    let n = p.palette.len().min(32);
    for (i, c) in (0..n).zip([[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]].iter().cycle()) {
        p.palette.set(i as u8, *c);
    }
    app
}

#[test]
fn convert_to_makes_a_new_tab_in_the_chosen_format_and_leaves_the_source_alone() {
    let mut app = painted_amiga();
    let (tabs, source) = (app.docs.len(), app.active);
    let before = (page(&mut app).flatten().rgb, page(&mut app).palette.clone(), page(&mut app).layers.len());
    convert_to(&mut app, "next-layer2-256");
    assert_eq!(app.docs.len(), tabs, "nothing is opened until OK");
    let b = app.paint_import.take().unwrap();
    assert_eq!(b.source, paint_import_host::Source::Picture);
    app.paint_import_reply(b, Reply::Apply);
    assert_eq!(app.docs.len(), tabs + 1);
    assert_ne!(app.active, source);
    let next = crate::paint::format::preset("next-layer2-256").unwrap();
    let new = page(&mut app).clone();
    assert_eq!((new.width, new.height), (next.width, next.height));
    assert_eq!(new.format.id, "next-layer2-256");
    assert!(new.palette.colours.iter().all(|c| new.palette.snapped(*c) == *c), "the Next's levels only");
    assert!(app.docs[app.active].path.is_none());
    assert!(app.docs[app.active].untitled.contains(&next.name.to_string()), "named for its format: {}", app.docs[app.active].untitled);
    let now = &app.docs[source].paint.as_deref().unwrap().editor.page;
    assert!((now.flatten().rgb, now.palette.clone(), now.layers.len()) == before, "the source is untouched");
}

#[test]
fn convert_to_keeps_the_sources_palette_and_its_pixel_shape() {
    let mut app = painted_amiga();
    let aspect = page(&mut app).aspect;
    convert_to(&mut app, "next-layer2-256");
    let b = app.paint_import.as_ref().unwrap();
    assert_eq!(b.options.source_aspect, aspect);
    assert_eq!(b.options.colours, Colours::Source);
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Apply);
    let p = page(&mut app);
    assert_eq!(p.palette.get(0), p.palette.snapped([255, 0, 0]));
}

#[test]
fn cancelling_convert_to_leaves_no_tab_behind() {
    let mut app = painted_amiga();
    let tabs = app.docs.len();
    app.paint_act(paint_host::PaintAct::ConvertTo);
    assert!(app.paint_new.is_some());
    app.paint_new = None;
    assert_eq!(app.docs.len(), tabs);
    convert_to(&mut app, "next-layer2-256");
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Cancel);
    assert_eq!(app.docs.len(), tabs);
}

#[test]
fn a_picture_opened_from_a_jpeg_converts_to_a_tab_with_no_file() {
    let dir = std::env::temp_dir().join(format!("limoniter-convert-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let jpg = dir.join("photo.jpg");
    let image = gradient(64, 48);
    let rgb: Vec<u8> = image.rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90).encode(&rgb, 64, 48, jpeg_encoder::ColorType::Rgb).unwrap();
    std::fs::write(&jpg, bytes).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    assert!(app.open_paint_file(&jpg));
    let source = app.active;
    let full = app.docs[source].path.clone();
    assert!(full.is_some());
    convert_to(&mut app, "next-layer2-256");
    let b = app.paint_import.take().unwrap();
    app.paint_import_reply(b, Reply::Apply);
    assert_ne!(app.active, source);
    assert!(app.docs[app.active].path.is_none(), "the converted picture has no file behind it");
    assert_eq!(app.docs[source].path, full, "the jpeg's tab keeps its own path");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture of one colour above another, `top` rows of the first.
fn halves(w: usize, h: usize, top: usize, a: [u8; 3], b: [u8; 3]) -> Image {
    let rgba = (0..w * h).flat_map(|i| { let c = if i / w < top { a } else { b }; [c[0], c[1], c[2], 255] }).collect();
    Image { width: w, height: h, rgba }
}

#[test]
fn filling_shows_the_part_of_the_picture_scrolled_to() {
    let app = &mut app_on("modern-icon-512");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.placing = Placing::Fill;
    // Tall and narrow on a square page: its top and bottom are what's cut, so it scrolls up and down only.
    let tall = halves(64, 256, 128, [255, 0, 0], [0, 0, 255]);
    assert_eq!(paint_import::scrollable(p, &tall, &o), [false, true]);
    for (down, colour) in [(0.0, [255, 0, 0]), (1.0, [0, 0, 255])] {
        o.anchor = [0.5, down];
        let made = paint_import::convert(p, &tall, "x", &o);
        let Surface::Rgb(v) = &made.layer.surface else { panic!() };
        assert_eq!(v[0], colour, "the top left");
        assert_eq!(v[v.len() - 1], colour, "and the bottom right: only that end of the picture is shown");
    }
    // Wide and short: it scrolls across instead.
    assert_eq!(paint_import::scrollable(p, &halves(256, 64, 32, [0; 3], [0; 3]), &o), [true, false]);
    // Stretching and fitting inside show all of it, so there's nothing to scroll.
    o.placing = Placing::Stretch;
    assert_eq!(paint_import::scrollable(p, &tall, &o), [false, false]);
}

#[test]
fn at_actual_size_a_bigger_picture_scrolls_and_a_smaller_one_sits_in_the_middle() {
    let app = &mut app_on("modern-icon-512");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.placing = Placing::Actual;
    assert_eq!(paint_import::scrollable(p, &halves(100, 100, 100, [0; 3], [0; 3]), &o), [false, false], "a small picture has nothing to scroll");
    // Taller and wider than the page, red along its top fifty rows.
    let big = halves(600, 600, 50, [255, 0, 0], [0, 0, 255]);
    assert_eq!(paint_import::scrollable(p, &big, &o), [true, true]);
    o.anchor = [0.0, 0.0];
    let made = paint_import::convert(p, &big, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    assert_eq!(v[0], [255, 0, 0], "scrolled to the top, the red shows");
    o.anchor = [1.0, 1.0];
    let made = paint_import::convert(p, &big, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    assert_eq!(v[0], [0, 0, 255], "scrolled to the bottom, it doesn't");
    assert_eq!(Options::for_page(p).anchor, [0.5, 0.5], "the middle unless moved");
}

#[test]
fn a_kept_picture_opens_as_its_own_document_and_isnt_offered_to_paint() {
    let mut app = app_on("amiga-lores-pal");
    let path = png_file("kept");
    let tabs = app.docs.len();
    assert!(app.open_kept_file(&path));
    assert!(app.paint_import.is_none(), "no box asking to load it into the open picture");
    assert!(!app.paint_import_skip, "the offer is back for the next file");
    assert_eq!(app.docs.len(), tabs + 1);
    assert!(app.docs[app.active].path.as_deref().is_some_and(|p| p.ends_with("pic.png")));
    assert!(app.docs[app.active].paint.is_none(), "an ordinary tab, in front of Paint's picture");
}

// Converting into the cell machines with their own converters.

fn photo(w: usize, h: usize) -> Image {
    // Soft coloured blobs and an edge or two, a little like a photograph.
    let rgba = (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            // Texture too: fine detail with many colours in each cell, as a photograph's foliage or fur has.
            let r = 128.0 + 100.0 * (x * 7.0).sin() * (y * 3.0).cos() + 50.0 * (x * 150.0 + y * 40.0).sin();
            let g = 110.0 + 90.0 * (y * 5.0 + x * 2.0).sin() + 50.0 * (y * 130.0 - x * 60.0).cos();
            let b = 90.0 + 80.0 * ((x - 0.5).hypot(y - 0.4) * 9.0).cos() + if x > 0.6 && y > 0.5 { 60.0 } else { 0.0 } + 50.0 * (x * 90.0 + y * 110.0).sin();
            [r as u8, g as u8, b.clamp(0.0, 255.0) as u8, 255]
        })
        .collect();
    Image { width: w, height: h, rgba }
}

/// The mean Oklab distance of a page's indices from the scaled source pixels, seen from a little way off: each 4x4
/// block is averaged first, since dithering trades the pixel's own colour for the block's.
fn mean_error(page: &crate::paint::page::Page, indices: &[u8], source: &[[f32; 3]]) -> f32 {
    let (w, h) = (page.width, page.height);
    let (mut total, mut count) = (0.0, 0);
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            let (mut a, mut b, mut n) = ([0.0f32; 3], [0.0f32; 3], 0.0);
            for y in by..(by + 4).min(h) {
                for x in bx..(bx + 4).min(w) {
                    let (shown, wanted) = (crate::quantise::oklab(crate::quantise::as_f32(page.palette.get(indices[y * w + x]))), crate::quantise::oklab(source[y * w + x]));
                    for k in 0..3 {
                        a[k] += shown[k];
                        b[k] += wanted[k];
                    }
                    n += 1.0;
                }
            }
            total += crate::quantise::distance(a.map(|v| v / n), b.map(|v| v / n)).sqrt();
            count += 1;
        }
    }
    total / count as f32
}

fn cells_hold(page: &crate::paint::page::Page, layer: &crate::paint::page::Layer) {
    let Surface::Indexed(v) = &layer.surface else { panic!("indexed") };
    let rule = page.format.cells.unwrap();
    let mut again = v.clone();
    let before = vec![page.background; v.len()];
    let changes = crate::paint::format::enforce(&rule, crate::paint::format::Clash::Recolour, &page.palette, page.background, (page.width, page.height), &before, &mut again, crate::paint::page::Rect::new(0, 0, page.width as i32, page.height as i32));
    assert!(changes.is_empty() && again == *v, "{} cells broke the rules", page.format.id);
}

fn old_way(page: &crate::paint::page::Page, image: &Image, dither: Dither, strength: f32) -> Vec<u8> {
    use crate::paint::format::{Clash, enforce};
    let (w, h) = (page.width, page.height);
    let pixels = crate::quantise::scale(image, w, h, page.aspect, crate::quantise::Fit::Stretch, crate::quantise::Filter::Lanczos);
    let mut indices = crate::quantise::choose(&pixels, w, h, &page.palette.colours, dither, strength);
    let before = vec![page.background; w * h];
    enforce(&page.format.cells.unwrap(), Clash::Recolour, &page.palette, page.background, (w, h), &before, &mut indices, crate::paint::page::Rect::new(0, 0, w as i32, h as i32));
    indices
}

#[test]
fn cell_machines_convert_within_their_rules_and_beat_quantise_then_recolour() {
    for id in ["zx-spectrum", "zx-timex-hicolour", "msx-screen2", "c64-hires", "c64-multicolour"] {
        for (name, image) in [("gradient", gradient(120, 90)), ("photo", photo(160, 120))] {
            let mut page = crate::paint::editor::new_page(crate::paint::format::preset(id).unwrap());
            assert!(paint_import::cell_machine(&page).is_some(), "{id}");
            for dither in [Dither::FloydSteinberg, Dither::Ordered] {
                let mut o = Options::for_page(&page);
                o.placing = Placing::Stretch;
                o.dither = dither;
                o.strength = 0.8;
                let made = paint_import::convert(&page, &image, "x", &o);
                if let Some(b) = made.background {
                    page.background = b;
                }
                cells_hold(&page, &made.layer);
                let Surface::Indexed(new) = &made.layer.surface else { panic!() };
                let source = crate::quantise::scale(&image, page.width, page.height, page.aspect, crate::quantise::Fit::Stretch, crate::quantise::Filter::Lanczos);
                let old = old_way(&page, &image, dither, 0.8);
                let (e_new, e_old) = (mean_error(&page, new, &source), mean_error(&page, &old, &source));
                // On a smooth gradient the old way loses little (its cells seldom clash), so only a fair match is asked
                // of the new; on the textured photo, where cells clash and recolouring throws detail away, it is
                // asked to be closer.
                let allowed = if name == "photo" { 1.0 } else { 1.1 };
                assert!(e_new <= e_old * allowed, "{id} {name} {dither:?}: new {e_new} old {e_old}");
            }
        }
    }
}

#[test]
fn spectrum_and_multicolour_are_clearly_closer_on_a_photo() {
    let image = photo(256, 192);
    for id in ["zx-spectrum", "c64-multicolour"] {
        let mut page = crate::paint::editor::new_page(crate::paint::format::preset(id).unwrap());
        let mut o = Options::for_page(&page);
        o.placing = Placing::Stretch;
        let made = paint_import::convert(&page, &image, "x", &o);
        page.background = made.background.unwrap_or(page.background);
        let Surface::Indexed(new) = &made.layer.surface else { panic!() };
        let source = crate::quantise::scale(&image, page.width, page.height, page.aspect, crate::quantise::Fit::Stretch, crate::quantise::Filter::Lanczos);
        let old = old_way(&page, &image, o.dither, o.strength);
        let (n, ol) = (mean_error(&page, new, &source), mean_error(&page, &old, &source));
        assert!(n < ol, "{id}: new {n} old {ol}");
    }
}

#[test]
fn multicolour_background_can_be_chosen_and_bright_can_be_refused() {
    let image = photo(160, 100);
    let mut page = crate::paint::editor::new_page(crate::paint::format::preset("c64-multicolour").unwrap());
    let mut o = Options::for_page(&page);
    o.background = Some(6);
    let made = paint_import::convert(&page, &image, "x", &o);
    assert_eq!(made.background, Some(6));
    page.background = 6;
    cells_hold(&page, &made.layer);
    let page = crate::paint::editor::new_page(crate::paint::format::preset("zx-spectrum").unwrap());
    let mut o = Options::for_page(&page);
    o.bright = crate::retro_convert::Bright::Never;
    let made = paint_import::convert(&page, &image, "x", &o);
    let Surface::Indexed(v) = &made.layer.surface else { panic!() };
    assert!(v.iter().all(|&i| i < 8 || i == 0), "no BRIGHT colours");
}


#[test]
fn palette_files_of_every_kind_are_read() {
    // GIMP, JASC, Photoshop with its count, and Microsoft's RIFF.
    assert_eq!(paint_import::read_palette_file(b"GIMP Palette\nName: x\n#\n  0   0   0 Black\n255 136  17 Orange\n"), Some(vec![[0, 0, 0], [255, 136, 17]]));
    assert_eq!(paint_import::read_palette_file(b"JASC-PAL\n0100\n2\n0 0 0\n255 136 17\n"), Some(vec![[0, 0, 0], [255, 136, 17]]));
    let mut act = vec![0u8; 772];
    act[3..6].copy_from_slice(&[10, 20, 30]);
    act[768..770].copy_from_slice(&2u16.to_be_bytes());
    assert_eq!(paint_import::read_palette_file(&act), Some(vec![[0, 0, 0], [10, 20, 30]]));
    let mut riff = b"RIFF\0\0\0\0PAL data".to_vec();
    riff.extend_from_slice(&12u32.to_le_bytes());
    riff.extend_from_slice(&[0, 3, 2, 0, 1, 2, 3, 0, 250, 251, 252, 0]);
    assert_eq!(paint_import::read_palette_file(&riff), Some(vec![[1, 2, 3], [250, 251, 252]]));
    assert_eq!(paint_import::read_palette_file(b"no colours here"), None);
}

#[test]
fn a_loaded_palette_is_given_as_the_machine_keeps_it() {
    // An OCS Amiga keeps 4 bits of each: a loaded colour is snapped, from the first place on.
    let mut app = app_on("amiga-lores-pal");
    let p = page(&mut app);
    let mut palette = p.palette.clone();
    let used = paint_import::apply_palette(&mut palette, &[[255, 0, 0], [0x12, 0x34, 0x56]]);
    assert_eq!(used, 2);
    assert_eq!(palette.colours[0], [255, 0, 0]);
    assert_eq!(palette.colours[1], palette.snapped([0x12, 0x34, 0x56]));
    // Converting with a loaded palette gives the picture that palette.
    let mut o = Options::for_page(p);
    o.loaded = Some(("x.gpl".into(), vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]]));
    o.colours = Colours::Loaded;
    assert!(paint_import::loaded_palette_fits(p, &o));
    let made = paint_import::convert(p, &gradient(40, 30), "x", &o);
    let given = made.palette.expect("the loaded palette");
    assert_eq!(&given.colours[..3], &[[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    // A new picture can start with it too.
    app.open_paint_new_with(crate::paint::format::preset("amiga-lores-pal").unwrap(), Some(&[[0, 0, 255]]));
    assert_eq!(page(&mut app).palette.colours[0], [0, 0, 255]);
}

#[test]
fn resize_starts_at_actual_size_in_the_middle_and_zooms_either_way() {
    let app = &mut app_on("modern-icon-512");
    let p = page(app);
    let mut o = Options::for_page(p);
    assert_eq!((o.zoom, o.anchor), (1.0, [0.5, 0.5]), "actual size, in the middle, unless changed");
    // Red over its top half, blue below.
    let pic = halves(100, 100, 50, [255, 0, 0], [0, 0, 255]);
    o.placing = Placing::Actual;
    let actual = paint_import::convert(p, &pic, "x", &o);
    o.placing = Placing::Zoom;
    let resized = paint_import::convert(p, &pic, "x", &o);
    assert!(actual.layer.surface == resized.layer.surface, "at 100% it is the same as Actual size");
    // Twice its size from the top left: 200 by 200 pixels, red down to row 100.
    o.zoom = 2.0;
    o.anchor = [0.0, 0.0];
    assert_eq!(paint_import::inside(p, &pic, &o), [true, true], "still smaller than the page, so it moves about on it");
    assert_eq!(paint_import::scrollable(p, &pic, &o), [true, true]);
    let made = paint_import::convert(p, &pic, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    let at = |x: usize, y: usize| v[y * p.width + x];
    assert_eq!(at(0, 0), [255, 0, 0]);
    assert_eq!(at(190, 90), [255, 0, 0]);
    assert_eq!(at(190, 110), [0, 0, 255]);
    assert_eq!(at(10, 199), [0, 0, 255]);
    assert_ne!(at(10, 205), [0, 0, 255], "nothing of it below its 200 rows");
    assert_ne!(at(205, 10), [255, 0, 0], "nor right of its 200 columns");
    // Zoomed in far enough to be bigger than the page, the page shows a part of it: at the bottom, only blue.
    o.zoom = 8.0;
    o.anchor = [0.5, 1.0];
    assert_eq!(paint_import::inside(p, &pic, &o), [false, false]);
    let made = paint_import::convert(p, &pic, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    // The page shows rows 288 to 800 of it; its red goes down to row 400, the page's row 112.
    assert_eq!(v[90 * p.width + 256], [255, 0, 0]);
    assert_eq!(v[140 * p.width + 256], [0, 0, 255]);
    assert_eq!(v[511 * p.width + 511], [0, 0, 255], "the bottom right corner is the picture's");
    // At the top, the red half fills the first 400 rows.
    o.anchor = [0.5, 0.0];
    let made = paint_import::convert(p, &pic, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    assert_eq!(v[370 * p.width + 256], [255, 0, 0]);
    assert_eq!(v[430 * p.width + 256], [0, 0, 255]);
    // Made a quarter of its size, a big picture sits in the middle of the page.
    let big = halves(1024, 1024, 512, [255, 0, 0], [0, 0, 255]);
    o.zoom = 0.25;
    o.anchor = [0.5, 0.5];
    let made = paint_import::convert(p, &big, "x", &o);
    let Surface::Rgb(v) = &made.layer.surface else { panic!() };
    assert_eq!(v[200 * p.width + 256], [255, 0, 0]);
    assert_eq!(v[300 * p.width + 256], [0, 0, 255]);
    assert_ne!(v[100 * p.width + 256], [255, 0, 0], "above the 256 rows it takes up is the border");
}

#[test]
fn a_machine_choosing_from_a_set_takes_different_colours() {
    // BBC mode 1: 4 of the 8. A picture of reds and orange with some green: free choice snapped to the 8 would make
    // two of its places red; each should be a different colour, and green should be one of them.
    let app = &mut app_on("bbc-mode1");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.colours = Colours::Best;
    o.dither = Dither::None;
    o.placing = Placing::Stretch;
    let bands: [[u8; 3]; 4] = [[255, 0, 0], [220, 40, 20], [255, 120, 0], [0, 200, 0]];
    let rgba = (0..64 * 64).flat_map(|i| { let c = bands[(i % 64) / 16]; [c[0], c[1], c[2], 255] }).collect();
    let made = paint_import::convert(p, &Image { width: 64, height: 64, rgba }, "x", &o);
    let new = made.palette.expect("a new palette");
    let mut seen = new.colours.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), new.colours.len(), "no colour twice: {:?}", new.colours);
    assert!(new.colours.iter().all(|c| p.palette.pool.contains(c)), "all from the BBC's 8");
    assert!(new.colours.contains(&[0, 255, 0]), "the green is kept: {:?}", new.colours);
}

#[test]
fn greyscale_makes_the_picture_grey_and_finds_its_best_greys() {
    use crate::paint::palette::Palette;
    // New picture's starting greys: evenly spaced, black and white for one bitplane.
    assert_eq!(paint_import::grey_ramp(&Palette::new(vec![[9, 9, 9]; 2], 4)), vec![[0, 0, 0], [255, 255, 255]]);
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.colours = Colours::Grey;
    o.dither = Dither::None;
    o.placing = Placing::Stretch;
    // A picture of mostly dark colours and one light one: its greys crowd where its brightness is, not evenly.
    let rgba = (0..64 * 64).flat_map(|i| { let c = if i % 64 < 56 { [(i % 56) as u8, (i % 56) as u8 / 2, 30] } else { [250, 240, 200] }; [c[0], c[1], c[2], 255] }).collect();
    let made = paint_import::convert(p, &Image { width: 64, height: 64, rgba }, "x", &o);
    let new = made.palette.clone().expect("a new palette");
    assert!(new.colours.iter().all(|c| c[0] == c[1] && c[1] == c[2]), "only greys: {:?}", new.colours);
    let dark = new.colours.iter().filter(|c| c[0] < 80).count();
    assert!(dark > new.len() / 2, "most of the greys are dark ones, as the picture is: {:?}", new.colours);
    // The picture itself is grey.
    let shown = made.shown(p);
    assert!(shown.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
}

#[test]
fn a_set_of_colours_gives_its_greys_and_with_tints_its_nearly_greys() {
    let set = [[0, 0, 0], [255, 255, 255], [240, 230, 200], [255, 0, 0], [0, 0, 255]];
    assert_eq!(paint_import::grey_pool(&set, false), vec![[0, 0, 0], [255, 255, 255]]);
    assert_eq!(paint_import::grey_pool(&set, true), vec![[0, 0, 0], [255, 255, 255], [240, 230, 200]], "cream passes, red and blue don't");
}

#[test]
fn adjusting_first_changes_the_colours_before_they_are_matched() {
    use super::paint_import::Adjust;
    let mut px = vec![[200.0, 120.0, 100.0], [10.0, 128.0, 250.0]];
    let before = px.clone();
    Adjust::NONE.apply(&mut px);
    assert_eq!(px, before, "nothing changes unless asked");
    // More saturation: further from grey, the brightest channel up and the dimmest down.
    let mut more = before.clone();
    Adjust { saturation: 2.0, ..Adjust::NONE }.apply(&mut more);
    assert!(more[0][0] > before[0][0] && more[0][2] < before[0][2]);
    // None: grey.
    let mut grey = before.clone();
    Adjust { saturation: 0.0, ..Adjust::NONE }.apply(&mut grey);
    assert!(grey.iter().all(|p| (p[0] - p[1]).abs() < 0.01 && (p[1] - p[2]).abs() < 0.01));
    // Posterized to 2 levels: only 0 and 255.
    let mut two = before.clone();
    Adjust { posterize: 2, ..Adjust::NONE }.apply(&mut two);
    assert!(two.iter().flatten().all(|&v| v == 0.0 || v == 255.0), "{two:?}");
    // And the conversion uses it: a two-level picture on a page whose palette has those colours has no dithered mix.
    let app = &mut app_on("amiga-lores-pal");
    let p = page(app);
    let mut o = Options::for_page(p);
    o.adjust = Adjust { posterize: 2, ..Adjust::NONE };
    o.placing = Placing::Stretch;
    let a = paint_import::convert(p, &gradient(32, 32), "x", &o);
    o.adjust = Adjust::NONE;
    let b = paint_import::convert(p, &gradient(32, 32), "x", &o);
    assert!(a.layer.surface != b.layer.surface);
}

#[test]
fn actual_size_and_resize_keep_the_pictures_shape_on_a_machine_with_tall_pixels() {
    let app = &mut app_on("amiga-hires");
    let p = page(app);
    assert!(p.aspect < 0.9, "hi-res pixels are tall: {}", p.aspect);
    let mut o = Options::for_page(p);
    o.colours = Colours::Keep;
    o.dither = Dither::None;
    let square = halves(80, 80, 80, [255, 255, 255], [255, 255, 255]);
    // How wide the picture is across the middle row, in page pixels: where it isn't the border.
    let width = |made: &paint_import::Converted| {
        let y = p.height / 2;
        let row: Vec<u8> = match &made.layer.surface { Surface::Indexed(v) => v[y * p.width..(y + 1) * p.width].to_vec(), _ => panic!() };
        row.iter().filter(|&&i| i != o.border).count()
    };
    for placing in [Placing::Actual, Placing::Zoom] {
        o.placing = placing;
        assert!(o.keep_shape, "on unless turned off");
        let kept = width(&paint_import::convert(p, &square, "x", &o));
        let wanted = (80.0 / p.aspect).round() as usize;
        assert!(kept.abs_diff(wanted) <= 2, "{placing:?}: {kept} pixels across for a square {wanted} wide");
        o.keep_shape = false;
        assert_eq!(width(&paint_import::convert(p, &square, "x", &o)), 80, "{placing:?}: pixel for pixel when asked");
        o.keep_shape = true;
    }
}
