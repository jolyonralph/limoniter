//! Crop, resize and canvas size: the pixels, the layers, the machines' limits, undo.

use super::format::{self, CellRule, Clash, Format};
use super::page::{Ink, Page, Rect, Surface};
use super::resize::{self, Method, ResizeOptions};

fn indexed(w: usize, h: usize) -> Page {
    Page::new(Format::custom(w, h, 16))
}

fn dot(p: &mut Page, x: i32, y: i32, c: u8) {
    p.stroke("dot", |p| {
        p.plot(x, y, Ink::Index(c));
    });
}

fn index(p: &Page, x: usize, y: usize, layer: usize) -> u8 {
    let l = &p.layers[layer];
    match &l.surface {
        Surface::Indexed(v) => v[y * l.width + x],
        Surface::Rgb(_) => panic!("not indexed"),
    }
}

fn nearest() -> ResizeOptions {
    ResizeOptions { method: Method::Nearest, ..Default::default() }
}

#[test]
fn crop_keeps_the_pixels_of_every_layer_with_offsets() {
    let mut p = indexed(8, 8);
    dot(&mut p, 3, 3, 5);
    p.add_layer("Top");
    let mut props = p.layers[1].props.clone();
    props.offset = (1, 0);
    p.set_props(1, props);
    // Layer 1's pixel at layer place (3,4) is at page place (4,4).
    p.select_layer(1);
    p.stroke("dot", |p| {
        p.plot(4, 4, Ink::Index(7));
    });
    let made = resize::crop(&p, Rect::new(3, 3, 6, 6), None).unwrap();
    assert_eq!((made.width, made.height), (3, 3));
    p.replace_whole("Crop", made);
    assert_eq!((p.width, p.height), (3, 3));
    assert_eq!(index(&p, 0, 0, 0), 5);
    assert_eq!(p.layers[1].props.offset, (0, 0));
    assert_eq!(p.layers[1].ink_at(1, 1), Some(Ink::Index(7)), "the pixel is still where it was seen");
    assert_eq!(p.layers[1].ink_at(0, 0), None);
    assert!(p.layers.iter().all(|l| l.width == 3 && l.height == 3 && l.mask.len() == 9));
}

#[test]
fn crop_to_the_picture_trims_the_background() {
    let mut p = indexed(10, 10);
    p.clear_layer(Some(Ink::Index(2)));
    dot(&mut p, 4, 3, 9);
    dot(&mut p, 6, 7, 9);
    assert_eq!(resize::trim_rect(&p, Ink::Index(2)), Some(Rect::new(4, 3, 7, 8)));
    assert!(resize::trim_rect(&p, Ink::Index(9)).is_some());
    let mut empty = indexed(4, 4);
    empty.clear_layer(Some(Ink::Index(2)));
    assert_eq!(resize::trim_rect(&empty, Ink::Index(2)), None);
}

#[test]
fn resize_by_two_with_nearest_doubles_pixels_exactly() {
    let mut p = indexed(4, 3);
    for (i, (x, y)) in [(0, 0), (1, 0), (3, 2), (2, 1)].into_iter().enumerate() {
        dot(&mut p, x, y, i as u8 + 1);
    }
    let before: Vec<u8> = (0..12).map(|i| index(&p, i % 4, i / 4, 0)).collect();
    let made = resize::resize(&p, (8, 6), &nearest()).unwrap();
    p.replace_whole("Resize", made);
    assert_eq!((p.width, p.height), (8, 6));
    for y in 0..6 {
        for x in 0..8 {
            assert_eq!(index(&p, x, y, 0), before[(y / 2) * 4 + x / 2]);
        }
    }
}

#[test]
fn lanczos_on_true_colour_is_close_to_the_source_scaled() {
    let mut p = Page::new(format::preset("modern-icon-16").unwrap());
    let colour = |x: usize, y: usize| [(x * 16) as u8, (y * 16) as u8, 128];
    if let Surface::Rgb(v) = &mut p.layers[0].surface {
        for y in 0..16 {
            for x in 0..16 {
                v[y * 16 + x] = colour(x, y);
            }
        }
    }
    p.layers[0].mask.fill(255);
    let made = resize::resize(&p, (32, 32), &ResizeOptions::default()).unwrap();
    let Surface::Rgb(v) = &made.layers[0].surface else { panic!() };
    let mut worst = 0i32;
    // A smooth ramp scaled up stays on the ramp, apart from at the edges.
    for y in 4..28 {
        for x in 4..28 {
            let want = [(x as f32 / 2.0 - 0.25) * 16.0, (y as f32 / 2.0 - 0.25) * 16.0];
            let got = v[y * 32 + x];
            worst = worst.max((f32::from(got[0]) - want[0]).abs() as i32).max((f32::from(got[1]) - want[1]).abs() as i32);
        }
    }
    assert!(worst <= 6, "the ramp is kept: off by {worst}");
}

#[test]
fn keep_its_shape_on_a_lo_res_amiga_page() {
    let p = Page::new(format::preset("amiga-lores-pal").unwrap());
    assert_eq!((p.width, p.height), (320, 256));
    // Half the width, and the height that goes with it.
    let w = 160;
    let h = (p.height as f64 * w as f64 / p.width as f64).round() as usize;
    assert_eq!(resize::fit_size(&p, w, h), (160, 128));
    // Widths go in steps of 16.
    assert_eq!(resize::fit_size(&p, 170, 100), (176, 100));
    assert!(resize::size_note(&p, (170, 100)).is_some());
    assert!(resize::size_note(&p, (160, 128)).is_none());
    let made = resize::resize(&p, (160, 128), &nearest()).unwrap();
    assert_eq!((made.width, made.height), (160, 128));
}

#[test]
fn canvas_size_anchors_place_the_picture() {
    let mut p = indexed(4, 4);
    p.clear_layer(Some(Ink::Index(1)));
    for (anchor, at) in [((0u8, 0u8), (0usize, 0usize)), ((1, 1), (2, 2)), ((2, 2), (4, 4))] {
        let made = resize::canvas(&p, (8, 8), anchor, Some(Ink::Index(3))).unwrap();
        let mut q = p.clone();
        q.replace_whole("Canvas size", made);
        assert_eq!((q.width, q.height), (8, 8));
        assert_eq!(index(&q, at.0, at.1, 0), 1, "{anchor:?}: the picture's corner");
        assert_eq!(index(&q, at.0 + 3, at.1 + 3, 0), 1);
        let outside = if at.0 == 0 { (7, 7) } else { (0, 0) };
        assert_eq!(index(&q, outside.0, outside.1, 0), 3, "{anchor:?}: the new area is the fill");
        assert_eq!(q.layers[0].mask[outside.1 * 8 + outside.0], 255);
    }
    // Clear where asked.
    let made = resize::canvas(&p, (6, 4), (0, 0), None).unwrap();
    assert_eq!(made.layers[0].mask[5], 0);
    // Smaller, from the bottom right: the top left goes.
    dot(&mut p, 3, 3, 8);
    let made = resize::canvas(&p, (2, 2), (2, 2), None).unwrap();
    p.replace_whole("Canvas size", made);
    assert_eq!(index(&p, 1, 1, 0), 8);
}

#[test]
fn machine_limits_are_refused_or_kept_to() {
    let spectrum = Page::new(format::preset("zx-spectrum").unwrap());
    assert!(resize::refusal(&spectrum).is_some());
    assert!(resize::resize(&spectrum, (128, 96), &nearest()).is_err());
    assert!(resize::canvas(&spectrum, (300, 200), (0, 0), None).is_err());
    assert!(resize::crop(&spectrum, Rect::new(0, 0, 10, 10), None).is_err());
    let amiga = Page::new(format::preset("amiga-lores-pal").unwrap());
    assert!(resize::refusal(&amiga).is_none());
    let most = amiga.format.max_size;
    assert_eq!(resize::fit_size(&amiga, 99_999, 99_999), (most.0, most.1));
    let made = resize::canvas(&amiga, (330, 256), (0, 0), None).unwrap();
    assert_eq!(made.width % 16, 0);
    assert!(resize::canvas(&amiga, (320, 256), (0, 0), None).is_err(), "no change");
}

fn cell_format() -> Format {
    let mut f = Format::custom(16, 16, 16);
    f.cells = Some(CellRule { width: 8, height: 8, max: 2, shared_bright: false, background: false, normal_order: false });
    f.clash = Clash::Recolour;
    f
}

#[test]
fn a_cell_page_stays_within_its_rules_after_resize() {
    let mut p = Page::new(cell_format());
    // Pixels of one cell in two colours, another in two others.
    for i in 0..8 {
        dot(&mut p, i, 0, 1);
        dot(&mut p, 8 + i, 0, 4);
    }
    let rule = p.format.cells.unwrap();
    for method in Method::ALL {
        let o = ResizeOptions { method, dither: crate::quantise::Dither::None, strength: 0.0 };
        let made = resize::resize(&p, (24, 24), &o).unwrap();
        let mut q = p.clone();
        q.replace_whole("Resize", made);
        assert_eq!(q.flash.len(), format::cell_count(&rule, 24, 24));
        let flat = q.flatten();
        for cy in 0..3 {
            for cx in 0..3 {
                let mut seen = std::collections::BTreeSet::new();
                for y in 0..8 {
                    for x in 0..8 {
                        seen.insert(flat.index[(cy * 8 + y) * 24 + cx * 8 + x]);
                    }
                }
                assert!(seen.len() <= rule.max, "{method:?}: cell {cx},{cy} has {seen:?}");
            }
        }
    }
}

#[test]
fn a_ham_page_is_encoded_again_and_decodes_near_the_resized_colours() {
    let mut p = Page::new(format::preset("amiga-ham6").unwrap());
    let ramp = |x: usize, y: usize| [(x * 255 / 319) as u8, (y * 255 / 255) as u8, 90];
    if let Surface::Rgb(v) = &mut p.layers[0].surface {
        for y in 0..256 {
            for x in 0..320 {
                v[y * 320 + x] = ramp(x, y);
            }
        }
    }
    let made = resize::resize(&p, (160, 128), &ResizeOptions::default()).unwrap();
    assert_eq!((made.width, made.height), (160, 128));
    let values = made.ham_values.clone().expect("values for the new size");
    assert_eq!(values.len(), 160 * 128);
    let Surface::Rgb(rgb) = &made.layers[0].surface else { panic!() };
    let shown = super::ham_encode::decode(&values, 160, &p.palette.colours, 4);
    let mut total = 0u64;
    for (a, b) in shown.iter().zip(rgb) {
        total += (0..3).map(|c| (i32::from(a[c]) - i32::from(b[c])).unsigned_abs() as u64).sum::<u64>();
    }
    let mean = total as f64 / (160.0 * 128.0 * 3.0);
    assert!(mean < 20.0, "the values decode near the colours: {mean}");
    p.replace_whole("Resize", made);
    assert_eq!(p.ham_values().unwrap().len(), 160 * 128);
}

#[test]
fn undo_and_redo_restore_the_page() {
    let mut p = indexed(6, 6);
    dot(&mut p, 2, 2, 5);
    let before = p.layers.clone();
    let made = resize::crop(&p, Rect::new(1, 1, 4, 4), None).unwrap();
    p.replace_whole("Crop", made);
    assert_eq!((p.width, p.height, p.format.width), (3, 3, 3));
    assert!(p.undo().is_some());
    assert_eq!((p.width, p.height, p.format.width, p.format.height), (6, 6, 6, 6));
    assert_eq!(p.layers, before);
    assert!(p.redo().is_some());
    assert_eq!((p.width, p.height), (3, 3));
    assert_eq!(index(&p, 1, 1, 0), 5);
}
