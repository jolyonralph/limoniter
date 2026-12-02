//! Picture, Shared palette: the palette found for several pictures, weights, fixed colours, snapping, the files, and
//! applying it to open pictures as one undo step.

use super::paint_shared_palette::{self as shared, Target, Words};
use super::*;
use crate::paint::format::preset;
use crate::paint::page::Surface;
use crate::paint::palette::Rgb;
use crate::quantise::{Dither, Image};

/// A picture of noisy colours around one colour.
fn around(base: [i32; 3], w: usize, h: usize) -> Image {
    let rgba = (0..w * h)
        .flat_map(|i| {
            let n = ((i * 7919) % 61) as i32 - 30;
            let m = ((i * 104_729) % 41) as i32 - 20;
            [(base[0] + n).clamp(0, 255) as u8, (base[1] + m).clamp(0, 255) as u8, (base[2] + n / 2).clamp(0, 255) as u8, 255]
        })
        .collect();
    Image { width: w, height: h, rgba }
}

fn target(id: &str, colours: usize) -> Target {
    let mut t = Target::new(preset(id).unwrap());
    t.colours = colours;
    t
}

fn error_of(image: &Image, palette: &crate::paint::palette::Palette) -> f32 {
    shared::preview(image, palette, Dither::None, 0.0, 10_000).error
}

#[test]
fn a_shared_palette_covers_both_pictures() {
    let (a, b) = (around([200, 60, 40], 60, 40), around([30, 80, 200], 30, 30));
    let t = target("amiga-hires", 8);
    let both = shared::make(&[(&a, 1), (&b, 1)], &t);
    let own_a = shared::make(&[(&a, 1)], &t);
    let own_b = shared::make(&[(&b, 1)], &t);
    assert_eq!(both.len(), 8);
    assert!(error_of(&a, &both) < error_of(&a, &own_b), "a with the shared palette beats a with b's");
    assert!(error_of(&b, &both) < error_of(&b, &own_a), "b with the shared palette beats b with a's");
}

#[test]
fn weights_move_colours_to_the_heavier_picture() {
    let (a, b) = (around([220, 40, 40], 40, 40), around([40, 40, 220], 40, 40));
    let t = target("amiga-hires", 4);
    let reds = |p: &crate::paint::palette::Palette| p.colours.iter().filter(|c| c[0] > c[2]).count();
    let even = shared::make(&[(&a, 1), (&b, 1)], &t);
    let heavy = shared::make(&[(&a, 4), (&b, 1)], &t);
    assert!(reds(&heavy) >= reds(&even));
    assert!(error_of(&a, &heavy) <= error_of(&a, &even));
    assert!(error_of(&b, &heavy) >= error_of(&b, &even));
}

#[test]
fn a_small_picture_isnt_drowned_by_a_large_one() {
    let (big, small) = (around([200, 200, 200], 400, 400), around([20, 220, 20], 4, 4));
    assert_eq!(shared::sample(&big, 1).len(), shared::sample(&small, 1).len());
    assert_eq!(shared::sample(&small, 3).len(), 3 * shared::SAMPLES);
    let p = shared::make(&[(&big, 1), (&small, 1)], &target("amiga-hires", 4));
    assert!(p.colours.iter().any(|c| c[1] > c[0] + 80), "a green colour was kept: {:?}", p.colours);
}

#[test]
fn fixed_colours_stay() {
    let (a, b) = (around([200, 60, 40], 30, 30), around([30, 80, 200], 30, 30));
    let mut t = target("amiga-hires", 8);
    t.fixed = vec![[0, 0, 0], [255, 255, 255], [0x11, 0x22, 0x33]];
    let p = shared::make(&[(&a, 1), (&b, 1)], &t);
    assert_eq!(&p.colours[..3], &[[0, 0, 0], [255, 255, 255], [0x11, 0x22, 0x33]]);
}

#[test]
fn ocs_palettes_have_four_bit_levels() {
    let a = around([200, 60, 40], 30, 30);
    let p = shared::make(&[(&a, 1)], &target("amiga-lores-pal", 16));
    assert!(p.colours.iter().all(|c| c.iter().all(|v| v % 17 == 0)), "{:?}", p.colours);
}

#[test]
fn the_machine_limits_the_colours() {
    let t = target("amiga-hires", 999);
    assert_eq!(t.count(), 16);
    assert!(shared::usable(&preset("amiga-lores-pal").unwrap()));
    assert!(!shared::usable(&preset("amiga-ham6").unwrap()));
}

#[test]
fn palette_files_read_back() {
    let colours: Vec<Rgb> = vec![[0, 0, 0], [255, 136, 17], [1, 2, 3]];
    assert_eq!(shared::read_palette(shared::gpl("x", &colours).as_bytes()), Some(colours.clone()));
    assert_eq!(shared::read_palette(shared::jasc(&colours).as_bytes()), Some(colours.clone()));
    let act = shared::act(&colours);
    assert_eq!(act.len(), 772);
    assert_eq!(shared::read_palette(&act), Some(colours.clone()));
    let full: Vec<Rgb> = (0..=255u8).map(|i| [i, 255 - i, i / 2]).collect();
    let act = shared::act(&full);
    assert_eq!(act.len(), 768);
    assert_eq!(shared::read_palette(&act), Some(full));
}

#[test]
fn source_writes_the_colours_as_the_machine_wants_them() {
    let colours: Vec<Rgb> = vec![[0x11, 0x22, 0x33], [0xff, 0xff, 0xff]];
    let ocs = shared::source("pal", &colours, Words::Amiga12);
    assert!(ocs.contains("dc.w    $0123,$0fff"), "{ocs}");
    let aga = shared::source("pal", &[[0x12, 0x34, 0x56]], Words::Amiga24);
    assert!(aga.contains("dc.w    $0135,$0246"), "{aga}");
    let st = shared::source("pal", &[[0xff, 0, 0xe0]], Words::AtariSt);
    assert!(st.contains("$0707"), "{st}");
    assert_eq!(Words::of(&preset("amiga-aga-lores").unwrap()), Words::Amiga24);
    assert_eq!(Words::of(&preset("amiga-lores-pal").unwrap()), Words::Amiga12);
}

fn app_with_two() -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    for (n, base) in [[200, 60, 40], [30, 80, 200]].into_iter().enumerate() {
        app.open_paint_new(preset("amiga-lores-pal").unwrap());
        let tab = app.docs[app.active].paint.as_deref_mut().unwrap();
        let page = &mut tab.editor.page;
        let image = around(base, page.width, page.height);
        // The picture's pixels become the layer's, through the page's own palette.
        let matcher_colours: Vec<[f32; 3]> = (0..page.width * page.height).map(|i| [0, 1, 2].map(|c| f32::from(image.rgba[i * 4 + c]))).collect();
        let indices = crate::quantise::choose(&matcher_colours, page.width, page.height, &page.palette.colours, Dither::None, 0.0);
        page.layers[0].surface = Surface::Indexed(indices);
        let _ = n;
    }
    app
}

#[test]
fn applying_remaps_each_open_picture_in_one_undo_step() {
    let mut app = app_with_two();
    app.paint_act(paint_host::PaintAct::SharedPalette);
    let mut b = app.paint_shared.take().expect("the box is open");
    assert_eq!(b.picture_count(), 1, "the picture in front is in the list");
    let other = app.paint_names().into_iter().find(|(id, _)| Some(*id) != b.first_doc()).unwrap().0;
    b.add_open(other, &mut app.docs);
    app.paint_shared = Some(b);
    let ctx = Context::default();
    for _ in 0..200 {
        ctx.run_ui(Default::default(), |ui| app.paint_shared_window(ui.ctx())).textures_delta.clear();
        if app.paint_shared.as_deref().unwrap().is_ready() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(app.paint_shared.as_deref().unwrap().is_ready());
    let before: Vec<usize> = app.docs.iter().filter_map(|d| d.paint.as_deref()).map(|t| t.editor.page.undo_names().len()).collect();
    let b = app.paint_shared.take().unwrap();
    let said = app.apply_shared_palette(&b);
    assert!(said.contains('2'), "{said}");
    let after: Vec<usize> = app.docs.iter().filter_map(|d| d.paint.as_deref()).map(|t| t.editor.page.undo_names().len()).collect();
    for (b4, now) in before.iter().zip(&after) {
        assert_eq!(*now, b4 + 1, "one undo step each");
    }
    let tab = app.docs[app.active].paint.as_deref_mut().unwrap();
    let applied = tab.editor.page.palette.colours.clone();
    assert_eq!(applied, b.palette().unwrap().colours);
    assert!(tab.editor.page.undo().is_some());
    assert_ne!(tab.editor.page.palette.colours, applied);
}
