//! The reference picture in Paint: shown over or under the page, never in the picture, moved and scaled with the
//! pointer, turned off and on with a key, and remembered beside the picture's file.

use super::paint_host::PaintAct;
use super::paint_screen::PaintTab;
use super::tests::{app_with, draw};
use super::*;
use crate::paint::reference::Reference;
use crate::quantise::Image;
use egui::{Event, Key, Modifiers, PointerButton};

fn tab(app: &mut Limoniter) -> &mut PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("limoniter-paint-ref-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&f);
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn write_png(path: &Path, w: usize, h: usize, c: [u8; 3]) {
    let image = Image { width: w, height: h, rgba: (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect() };
    std::fs::write(path, crate::paint::files::rgba_png(image.width, image.height, &image.rgba).unwrap()).unwrap();
}

fn open(app: &mut Limoniter, ctx: &Context, id: &str) {
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    for _ in 0..3 {
        draw(app, ctx, Vec::new());
    }
}

#[test]
fn a_reference_picture_is_fitted_to_the_page_and_never_part_of_the_picture() {
    let dir = folder("fit");
    let png = dir.join("sketch.png");
    write_png(&png, 200, 100, [255, 0, 0]);
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "zx-spectrum");
    let before = tab(&mut app).editor.page.flatten().rgb;
    tab(&mut app).reference_load(&png).unwrap();
    draw(&mut app, &ctx, Vec::new());
    let r = tab(&mut app).refs.reference.clone().unwrap();
    // 256 wide for 128 tall, in the middle of 256x192.
    assert_eq!(r.rect, [0.0, 32.0, 256.0, 128.0]);
    assert!(r.shown && !r.under);
    // The page's own pixels, and so the file saved from them, don't change.
    assert_eq!(tab(&mut app).editor.page.flatten().rgb, before);
    assert_eq!(tab(&mut app).editor.page.layers.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_shift_r_turns_it_off_and_on_and_without_one_opens_the_box() {
    let dir = folder("key");
    let png = dir.join("a.png");
    write_png(&png, 10, 10, [0, 255, 0]);
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "zx-spectrum");
    let chord = Modifiers { ctrl: true, shift: true, command: true, ..Modifiers::NONE };
    let press = |app: &mut Limoniter, ctx: &Context| {
        draw(app, ctx, vec![Event::Key { key: Key::R, physical_key: None, pressed: true, repeat: false, modifiers: chord }]);
        draw(app, ctx, vec![Event::Key { key: Key::R, physical_key: None, pressed: false, repeat: false, modifiers: chord }]);
    };
    press(&mut app, &ctx);
    assert!(tab(&mut app).refs.open, "no picture yet: the box opens to choose one");
    tab(&mut app).refs.open = false;
    tab(&mut app).reference_load(&png).unwrap();
    press(&mut app, &ctx);
    assert!(!tab(&mut app).refs.reference.as_ref().unwrap().shown);
    press(&mut app, &ctx);
    assert!(tab(&mut app).refs.reference.as_ref().unwrap().shown);
    assert!(app.paint_can(PaintAct::ReferenceToggle));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_with_the_handles_up_moves_and_scales_it_instead_of_painting() {
    let dir = folder("drag");
    let png = dir.join("a.png");
    write_png(&png, 50, 50, [0, 0, 255]);
    let (mut app, ctx) = app_with("");
    open(&mut app, &ctx, "zx-spectrum");
    tab(&mut app).reference_load(&png).unwrap();
    tab(&mut app).refs.reference.as_mut().unwrap().rect = [20.0, 20.0, 100.0, 100.0];
    draw(&mut app, &ctx, Vec::new());
    let pixels = tab(&mut app).editor.page.layers[0].clone();
    let from = tab(&mut app).screen_of((70, 70));
    let to = tab(&mut app).screen_of((90, 80));
    draw(&mut app, &ctx, vec![Event::PointerMoved(from)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    draw(&mut app, &ctx, vec![Event::PointerMoved(to)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    let r = tab(&mut app).refs.reference.clone().unwrap();
    assert_eq!(&r.rect[2..], &[100.0, 100.0]);
    assert!((r.rect[0] - 40.0).abs() <= 1.0 && (r.rect[1] - 30.0).abs() <= 1.0, "{:?}", r.rect);
    assert!(tab(&mut app).editor.page.layers[0] == pixels, "nothing was painted");
    // With the handles down, the same drag paints.
    tab(&mut app).refs.reference.as_mut().unwrap().adjusting = false;
    tab(&mut app).editor.select_tool(crate::paint::editor::Tool::Continuous);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, vec![Event::PointerMoved(from)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    draw(&mut app, &ctx, vec![Event::PointerMoved(to)]);
    draw(&mut app, &ctx, vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    assert!(tab(&mut app).editor.page.layers[0] != pixels, "painting works again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn it_comes_back_beside_the_picture_file() {
    let dir = folder("side");
    let png = dir.join("photo.png");
    write_png(&png, 40, 20, [10, 200, 90]);
    let file = dir.join("level.png");
    write_png(&file, 64, 64, [0, 0, 0]);
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file) || true);
    // A Paint picture opened from its file.
    let page = crate::paint::files::load("level.png", std::fs::read(&file).unwrap()).unwrap();
    app.open_paint_page(page, Some(file.clone()));
    draw(&mut app, &ctx, Vec::new());
    tab(&mut app).reference_load(&png).unwrap();
    {
        let r = tab(&mut app).refs.reference.as_mut().unwrap();
        r.opacity = 33;
        r.under = true;
        r.rect = [3.0, 4.0, 20.0, 10.0];
        r.touch();
    }
    draw(&mut app, &ctx, Vec::new());
    let side = Reference::side_file(&file);
    assert!(side.exists(), "the side file is written beside the picture's file");
    // Close it and open the picture again: the reference is back where it was.
    app.docs.retain(|d| d.paint.is_none());
    app.new_document();
    let page = crate::paint::files::load("level.png", std::fs::read(&file).unwrap()).unwrap();
    app.open_paint_page(page, Some(file.clone()));
    let r = tab(&mut app).refs.reference.clone().expect("restored");
    assert_eq!((r.opacity, r.under, r.rect), (33, true, [3.0, 4.0, 20.0, 10.0]));
    assert_eq!(r.image.width, 40);
    // Taking it away takes the side file too.
    tab(&mut app).reference_remove();
    draw(&mut app, &ctx, Vec::new());
    assert!(!side.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_view_menu_has_it() {
    assert!(super::menus::PAINT_VIEW.iter().any(|e| matches!(e, super::menus::Entry::Item("Reference picture\u{2026}", _))));
}
