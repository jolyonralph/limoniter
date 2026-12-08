//! Placing another picture on a Paint page: the brush made from a picture (own size, inside a box, filling it; its
//! see-through parts; the machine's colours), and the whole window's way with it: held in Free transform, kept with
//! Enter or a click outside, taken away with Esc, one step of undo, dropped on the canvas, and put on a skin's sprite.

use super::tests::{app_with, draw};
use super::paint_host::PaintAct;
use super::paint_place::{self, Fitting};
use super::paint_screen::PaintTab;
use super::*;
use crate::limamp_skin::Sheet;
use crate::paint::page::{Ink, Page, Rect as PRect};
use crate::paint::skin_edit;
use crate::quantise::Image;
use egui::{Event, Key, Modifiers, PointerButton};

fn tab(app: &mut Limoniter) -> &mut PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

/// A picture `w` by `h`: the left half solid red, the right half clear, a green stripe along the top.
fn picture(w: usize, h: usize) -> Image {
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&if y == 0 {
                [0, 255, 0, 255]
            } else if x < w / 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 0]
            });
        }
    }
    Image { width: w, height: h, rgba }
}

fn solid(w: usize, h: usize, c: [u8; 3]) -> Image {
    Image { width: w, height: h, rgba: (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect() }
}

fn page(id: &str) -> Page {
    Page::new(crate::paint::format::preset(id).unwrap())
}

fn open(app: &mut Limoniter, ctx: &Context, id: &str) {
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    for _ in 0..3 {
        draw(app, ctx, Vec::new());
    }
}

fn key(app: &mut Limoniter, ctx: &Context, key: Key) {
    draw(app, ctx, vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    draw(app, ctx, vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
}

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("limoniter-paint-place-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&f);
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn write_png(path: &Path, image: &Image) {
    std::fs::write(path, crate::paint::files::rgba_png(image.width, image.height, &image.rgba).unwrap()).unwrap();
}

#[test]
fn a_picture_is_a_brush_at_its_own_size_with_its_clear_parts_kept_clear() {
    // Hi-res pixels are half as wide as tall, so a picture's pixels take twice as many across.
    let page = page("amiga-hires");
    let p = paint_place::prepare(&page, &picture(20, 10), "pic", Fitting::Own, None, (100, 80)).unwrap();
    assert_eq!((p.brush.width, p.brush.height), (40, 10));
    assert_eq!(p.at, (100 - 20 + p.brush.handle.0, 80 - 5 + p.brush.handle.1));
    // The right half was clear, and stays clear (the stripe along the top is solid all the way).
    let solid_at = |x: i32, y: i32| p.brush.shape[(y * p.brush.width + x) as usize];
    assert!(solid_at(0, 5) && !solid_at(39, 5) && solid_at(39, 0));
    // Its colours are the page's: indexes into its palette.
    assert!(p.brush.pix.iter().all(|i| matches!(i, Ink::Index(n) if usize::from(*n) < page.palette.len())));
}

#[test]
fn a_picture_bigger_than_the_page_is_made_to_fit_it() {
    let page = page("amiga-lores-pal");
    let p = paint_place::prepare(&page, &solid(2000, 400, [10, 200, 30]), "big", Fitting::Own, None, (160, 128)).unwrap();
    assert_eq!((p.brush.width, p.brush.height), (320, 64));
}

#[test]
fn with_a_selection_the_picture_goes_inside_the_box_or_fills_it() {
    let page = page("amiga-lores-pal");
    let within = PRect::new(40, 30, 60, 50);
    let inside = paint_place::prepare(&page, &solid(50, 10, [200, 20, 20]), "p", Fitting::Inside, Some(within), (0, 0)).unwrap();
    assert_eq!((inside.brush.width, inside.brush.height), (20, 4));
    assert_eq!(inside.at.0 - inside.brush.handle.0, 40);
    assert_eq!(inside.at.1 - inside.brush.handle.1, 30 + (20 - 4) / 2);
    let fill = paint_place::prepare(&page, &solid(50, 10, [200, 20, 20]), "p", Fitting::Fill, Some(within), (0, 0)).unwrap();
    assert_eq!((fill.brush.width, fill.brush.height), (20, 20), "cut to the box");
    assert_eq!((fill.at.0 - fill.brush.handle.0, fill.at.1 - fill.brush.handle.1), (40, 30));
    assert!(fill.brush.shape.iter().all(|&s| s));
}

#[test]
fn a_picture_with_nothing_in_it_is_not_placed() {
    let page = page("amiga-lores-pal");
    let clear = Image { width: 4, height: 4, rgba: vec![0; 64] };
    assert!(paint_place::prepare(&page, &clear, "p", Fitting::Own, None, (5, 5)).is_none());
    assert!(paint_place::prepare(&page, &Image { width: 0, height: 0, rgba: Vec::new() }, "p", Fitting::Own, None, (5, 5)).is_none());
}

#[test]
fn a_placed_picture_is_kept_with_enter_as_one_step_and_a_layer_of_its_own() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    let layers = tab(&mut app).editor.page.layers.len();
    assert!(app.docs[app.active].paint.is_some() && tab(&mut app).place_image("sunset", &picture(20, 10), Fitting::Own, Some((100, 60))));
    draw(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).editor.float.is_some());
    assert_eq!(tab(&mut app).editor.page.layers.len(), layers, "nothing is in the picture until it is kept");
    // Moved a little with its handles' own steps, then kept.
    tab(&mut app).editor.float.as_mut().unwrap().nudge(4, 0);
    key(&mut app, &ctx, Key::Enter);
    let t = tab(&mut app);
    assert!(t.editor.float.is_none() && t.editor.placed.is_none());
    assert_eq!(t.editor.page.layers.len(), layers + 1);
    let layer = &t.editor.page.layers[t.editor.page.current];
    assert_eq!(layer.props.name, "sunset");
    assert_eq!(layer.props.opacity, 100);
    // Its solid left half is red-ish (some index), its clear right half has no mask.
    assert_eq!(layer.alpha_at(100, 60), 255);
    assert_eq!(layer.alpha_at(110, 60), 0);
    assert_eq!(layer.alpha_at(2, 2), 0);
    // One step of undo takes it all away.
    assert_eq!(t.editor.page.undo_names().last().copied(), Some("Place a picture"));
    t.editor.undo();
    assert_eq!(t.editor.page.layers.len(), layers);
}

#[test]
fn esc_takes_a_placed_picture_away_without_a_trace() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    let (layers, steps) = (tab(&mut app).editor.page.layers.len(), tab(&mut app).editor.page.undo_names().len());
    tab(&mut app).place_image("x", &picture(20, 10), Fitting::Own, None);
    draw(&mut app, &ctx, Vec::new());
    key(&mut app, &ctx, Key::Escape);
    let t = tab(&mut app);
    assert!(t.editor.float.is_none() && t.editor.placed.is_none());
    assert_eq!((t.editor.page.layers.len(), t.editor.page.undo_names().len()), (layers, steps));
}

#[test]
fn a_click_outside_a_placed_picture_keeps_it() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    let layers = tab(&mut app).editor.page.layers.len();
    tab(&mut app).place_image("x", &solid(20, 20, [200, 30, 30]), Fitting::Own, Some((60, 60)));
    draw(&mut app, &ctx, Vec::new());
    let far = tab(&mut app).screen_of((250, 200));
    draw(&mut app, &ctx, vec![Event::PointerMoved(far)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: far, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: far, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    assert_eq!(tab(&mut app).editor.page.layers.len(), layers + 1);
    assert!(tab(&mut app).editor.float.is_none());
}

#[test]
fn opacity_and_blend_are_the_layers_afterwards() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    tab(&mut app).place_image("x", &solid(8, 8, [30, 30, 220]), Fitting::Own, Some((50, 50)));
    tab(&mut app).editor.place_transform();
    let e = &mut tab(&mut app).editor;
    let at = e.page.current;
    let mut props = e.page.layers[at].props.clone();
    props.opacity = 40;
    props.blend = crate::paint::page::Blend::Multiply;
    assert!(e.page.set_props(at, props));
    assert_eq!(e.page.layers[at].props.opacity, 40);
}

#[test]
fn a_spectrum_page_gets_the_spectrums_colours_and_keeps_to_two_to_a_cell() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "zx-spectrum");
    let mut rgba = Vec::new();
    for y in 0..32usize {
        for x in 0..32usize {
            rgba.extend_from_slice(&[(x * 8) as u8, (y * 8) as u8, 128, 255]);
        }
    }
    let image = Image { width: 32, height: 32, rgba };
    assert!(tab(&mut app).place_image("grad", &image, Fitting::Own, Some((128, 96))));
    tab(&mut app).editor.place_transform();
    let t = tab(&mut app);
    let page = &t.editor.page;
    let layer = &page.layers[page.current];
    let crate::paint::page::Surface::Indexed(v) = &layer.surface else { panic!("indexed") };
    assert!(v.iter().all(|&i| usize::from(i) < page.palette.len()));
    // Each 8x8 cell the picture covers holds at most two colours.
    for cy in 0..24 {
        for cx in 0..32 {
            let mut seen = Vec::new();
            for y in 0..8 {
                for x in 0..8 {
                    let i = (cy * 8 + y) * 256 + cx * 8 + x;
                    if layer.mask[i] != 0 && !seen.contains(&v[i]) {
                        seen.push(v[i]);
                    }
                }
            }
            assert!(seen.len() <= 2, "cell {cx},{cy} has {seen:?}");
        }
    }
}

#[test]
fn a_picture_file_is_placed_from_its_file_and_named_after_it() {
    let dir = folder("file");
    let path = dir.join("tree.png");
    write_png(&path, &picture(16, 16));
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    assert!(app.paint_place_file(&path, Fitting::Own, None));
    assert_eq!(tab(&mut app).editor.placed.as_ref().map(|p| p.name.as_str()), Some("tree"));
    // Something that isn't a picture is said so, and nothing is held.
    let bad = dir.join("nothing.png");
    std::fs::write(&bad, b"not a picture").unwrap();
    tab(&mut app).editor.cancel();
    assert!(!app.paint_place_file(&bad, Fitting::Own, None));
    assert!(tab(&mut app).editor.placed.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picture_dropped_on_the_canvas_is_placed_where_it_was_dropped() {
    let dir = folder("drop");
    let path = dir.join("drop.png");
    write_png(&path, &solid(10, 10, [200, 100, 20]));
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    let target = tab(&mut app).screen_of((200, 100));
    draw(&mut app, &ctx, vec![Event::PointerMoved(target)]);
    assert!(app.drop_on_paint(&ctx, std::slice::from_ref(&path)));
    let f = tab(&mut app).editor.float.clone().unwrap();
    let b = f.bounds();
    assert!(b.contains(200, 100), "{b:?}");
    // Away from the canvas (over the toolbox) the file isn't taken: it opens as a file does.
    tab(&mut app).editor.cancel();
    assert!(!app.drop_on_paint(&Context::default(), std::slice::from_ref(&path)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_menus_offer_it_and_a_tile_map_and_bitplane_editing_leave_it_out() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    assert!(app.paint_can(PaintAct::PlacePicture) && app.paint_can(PaintAct::PasteAsLayer));
    assert!(!app.paint_can(PaintAct::PlacePictureFill), "filling needs a selection");
    tab(&mut app).editor.select_all();
    assert!(app.paint_can(PaintAct::PlacePictureFill));
    assert!(super::menus::PAINT_LAYER.iter().any(|e| matches!(e, super::menus::Entry::Item("Place a picture\u{2026}", _))));
    tab(&mut app).editor.page.plane = Some(0);
    assert!(!app.paint_can(PaintAct::PlacePicture));
}

#[test]
fn pasting_as_a_layer_places_the_clipboards_picture() {
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "amiga-lores-pal");
    assert!(!app.paint_paste_as_layer(None));
    let image = solid(12, 12, [20, 160, 40]);
    assert!(app.paint_paste_as_layer(Some((image.width, image.height, image.rgba))));
    assert!(tab(&mut app).editor.placed.is_some());
}

#[test]
fn a_picture_put_on_a_skins_sprite_is_fitted_to_it_and_shows_in_the_preview_as_it_moves() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewSkin);
    draw(&mut app, &ctx, Vec::new());
    let sprite = skin_edit::sprites_of(Sheet::Main).into_iter().find(|n| n.sprite.w >= 20 && n.sprite.h >= 20).unwrap().sprite;
    tab(&mut app).skin_select(sprite);
    draw(&mut app, &ctx, Vec::new());
    let before = tab(&mut app).skin_project().unwrap().images[&Sheet::Main].clone();
    assert!(tab(&mut app).place_image("badge", &solid(100, 40, [250, 0, 250]), Fitting::Inside, None));
    draw(&mut app, &ctx, Vec::new());
    let b = tab(&mut app).editor.float.as_ref().unwrap().bounds();
    assert!(b.x0 >= i32::from(sprite.x) && b.x1 <= i32::from(sprite.x + sprite.w) && b.y0 >= i32::from(sprite.y) && b.y1 <= i32::from(sprite.y + sprite.h), "{b:?}");
    let (mx, my) = ((b.x0 + b.x1) / 2, (b.y0 + b.y1) / 2);
    // The sheet in the project already shows it, though the page has no new layer yet.
    let live = tab(&mut app).skin_project().unwrap().images[&Sheet::Main].clone();
    assert_eq!(live.get(mx as usize, my as usize), Some([250, 0, 250, 255]));
    assert_eq!(tab(&mut app).editor.page.layers.len(), 1);
    // Esc: the sheet is as it was.
    key(&mut app, &ctx, Key::Escape);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).skin_project().unwrap().images[&Sheet::Main], before);
    // Again, and kept: the sheet has it, in a layer, and the sprites' boxes are still there.
    tab(&mut app).place_image("badge", &solid(100, 40, [250, 0, 250]), Fitting::Inside, None);
    key(&mut app, &ctx, Key::Enter);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(tab(&mut app).editor.page.layers.len(), 2);
    assert_eq!(tab(&mut app).skin_project().unwrap().images[&Sheet::Main].get(mx as usize, my as usize), Some([250, 0, 250, 255]));
    assert!(tab(&mut app).skin.as_deref().unwrap().show_sprites);
}
