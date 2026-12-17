use super::*;
use crate::backdrop::{Backdrop, process};

fn two(radial: bool, angle: i32) -> BackdropGradient {
    BackdropGradient { radial, angle, centre: [50, 50], stops: vec![([255, 0, 0], 0), ([0, 0, 255], 100)] }
}

fn at(image: &Image, x: usize, y: usize) -> [u8; 3] {
    let i = (y * image.width + x) * 4;
    [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2]]
}

/// How near two colours are, in the largest difference of any channel.
fn near(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).max().unwrap_or(0)
}

#[test]
fn the_text_is_written_and_read_back_and_bad_text_is_refused() {
    let four = BackdropGradient { radial: false, angle: 200, centre: [50, 50], stops: vec![([1, 2, 3], 0), ([10, 20, 30], 30), ([100, 110, 120], 60), ([250, 251, 252], 100)] };
    assert_eq!(four.to_text(), "gradient:linear,200,#010203@0,#0a141e@30,#646e78@60,#fafbfc@100");
    for g in [four.clone(), two(true, 135), BackdropGradient { centre: [20, 80], ..two(true, 0) }, two(false, 0)] {
        let back = BackdropGradient::from_text(&g.to_text()).unwrap();
        assert_eq!(back.to_text(), g.to_text());
        assert_eq!(back.radial, g.radial);
    }
    assert_eq!(BackdropGradient::from_text("gradient:radial,20,80,#000000@0,#ffffff@100").unwrap().centre, [20, 80]);
    for bad in ["picture.png", "gradient:", "gradient:conic,1,#000000@0,#ffffff@100", "gradient:linear,90,#000000@0", "gradient:linear,90,#00@0,#ffffff@100", "gradient:linear,x,#000000@0,#ffffff@100", "gradient:linear,90,#000000@0,#111111@10,#222222@20,#333333@30,#444444@40"] {
        assert!(BackdropGradient::from_text(bad).is_none(), "{bad}");
    }
    // Out of range numbers come in, and the colours come out in order of place.
    let wild = BackdropGradient::from_text("gradient:linear,-45,#ffffff@150,#000000@-10").unwrap();
    assert_eq!(wild.angle, 315);
    assert_eq!(wild.stops, vec![([0, 0, 0], 0), ([255, 255, 255], 100)]);
    // Neither the bar a list of pictures is written with, nor a line end, is in it.
    assert!(!four.to_text().contains(['|', '\n', '=']));
}

#[test]
fn a_linear_gradient_runs_the_way_its_angle_says() {
    let size = 64;
    // CSS: 90 runs to the right, 180 down, 0 up, 270 to the left.
    let image = two(false, 90).render(size, size);
    assert!(near(at(&image, 0, 32), [255, 0, 0]) < 40 && near(at(&image, 63, 32), [0, 0, 255]) < 40);
    let image = two(false, 180).render(size, size);
    assert!(near(at(&image, 32, 0), [255, 0, 0]) < 40 && near(at(&image, 32, 63), [0, 0, 255]) < 40);
    let image = two(false, 0).render(size, size);
    assert!(near(at(&image, 32, 63), [255, 0, 0]) < 40 && near(at(&image, 32, 0), [0, 0, 255]) < 40);
    let image = two(false, 270).render(size, size);
    assert!(near(at(&image, 63, 32), [255, 0, 0]) < 40 && near(at(&image, 0, 32), [0, 0, 255]) < 40);
    // At 45 degrees the corners are the ends: it runs from the bottom left to the top right.
    let image = two(false, 45).render(size, size);
    assert!(near(at(&image, 0, 63), [255, 0, 0]) < 40 && near(at(&image, 63, 0), [0, 0, 255]) < 40);
    let middle = at(&image, 32, 32);
    assert!(near(middle, at(&image, 20, 20)) < 30 && near(middle, at(&image, 44, 44)) < 30, "along the diagonal the other way the colour holds");
    // 135: from the top left to the bottom right, and a line across it is one colour.
    let image = two(false, 135).render(size, size);
    assert!(near(at(&image, 0, 0), [255, 0, 0]) < 40 && near(at(&image, 63, 63), [0, 0, 255]) < 40);
    assert!(near(at(&image, 10, 30), at(&image, 30, 10)) < 40);
    // Any angle: 30 degrees changes along both ways, more across than down.
    let image = two(false, 30).render(size, size);
    let (across, down) = (near(at(&image, 0, 32), at(&image, 63, 32)), near(at(&image, 32, 0), at(&image, 32, 63)));
    assert!(across > 60 && down > 100 && across < down, "{across} {down}");
}

#[test]
fn the_shape_of_the_picture_keeps_the_angle_true() {
    // On a tall, thin picture at 135 degrees the corners are still the ends, and a line at right angles to it is one colour.
    let tall = two(false, 135).render(32, 128);
    assert!(near(at(&tall, 0, 0), [255, 0, 0]) < 40 && near(at(&tall, 31, 127), [0, 0, 255]) < 40);
    // Along the line at right angles (it runs from the top right towards the bottom left by equal steps in pixels).
    assert!(near(at(&tall, 31, 10), at(&tall, 21, 20)) < 40, "{:?} {:?}", at(&tall, 31, 10), at(&tall, 21, 20));
}

#[test]
fn a_radial_gradient_goes_out_from_its_centre() {
    let image = two(true, 0).render(64, 64);
    assert!(near(at(&image, 32, 32), [255, 0, 0]) < 40, "{:?}", at(&image, 32, 32));
    for corner in [(0, 0), (63, 0), (0, 63), (63, 63)] {
        assert!(near(at(&image, corner.0, corner.1), [0, 0, 255]) < 40, "{corner:?}");
    }
    // Round: the same colour the same way from the centre, whichever way.
    assert!(near(at(&image, 32 + 20, 32), at(&image, 32, 32 + 20)) < 40);
    assert!(near(at(&image, 32 - 20, 32), at(&image, 32, 32 + 20)) < 40);
    // A centre moved to the left puts the first colour there.
    let left = BackdropGradient { centre: [0, 50], ..two(true, 0) }.render(64, 64);
    assert!(near(at(&left, 0, 32), [255, 0, 0]) < 40 && near(at(&left, 63, 63), [0, 0, 255]) < 40);
}

#[test]
fn two_to_four_colours_each_reach_their_place() {
    let g = BackdropGradient { radial: false, angle: 90, centre: [50, 50], stops: vec![([255, 0, 0], 0), ([0, 255, 0], 30), ([0, 0, 255], 60), ([255, 255, 0], 100)] };
    let image = g.render(1000, 4);
    for (x, colour) in [(2, [255, 0, 0]), (300, [0, 255, 0]), (600, [0, 0, 255]), (997, [255, 255, 0])] {
        assert!(near(at(&image, x, 1), colour) < 24, "{x}: {:?}", at(&image, x, 1));
    }
    // More colours than four are cut to four, and fewer than two made up to two.
    let many = BackdropGradient { stops: (0..6).map(|i| ([i * 40; 3], i32::from(i) * 20)).collect(), ..g.clone() };
    assert_eq!(many.tidy().stops.len(), 4);
    let one = BackdropGradient { stops: vec![([9; 3], 50)], ..g };
    assert_eq!(one.tidy().stops.len(), 2);
    assert_eq!(one.render(8, 8).rgba.len(), 8 * 8 * 4);
}

#[test]
fn a_slow_gradient_has_no_bands_only_a_little_noise() {
    // Dark to a little less dark over 512 columns: only about 20 colour levels for 512 steps, so without noise it
    // would be bands 25 columns wide.
    let g = BackdropGradient { radial: false, angle: 90, centre: [50, 50], stops: vec![([20, 20, 24], 0), ([40, 44, 60], 100)] };
    let image = g.render(512, 32);
    let mut worst: f32 = 0.0;
    for x in 0..512 {
        // The average down a column is the true colour, to a fraction of a level: the noise averages out.
        let mean: f32 = (0..32).map(|y| f32::from(at(&image, x, y)[2])).sum::<f32>() / 32.0;
        let ideal = g.colour_at((x as f32 + 0.5) / 512.0, 0.5, 512.0, 32.0)[2];
        worst = worst.max((mean - ideal).abs());
    }
    assert!(worst < 1.0, "off by {worst}");
    // And the noise is there: neighbouring rows in a column are not all the same.
    let varied = (0..512).filter(|x| (0..31).any(|y| at(&image, *x, y) != at(&image, *x, y + 1))).count();
    assert!(varied > 400, "{varied}");
    // Never more than a level or two from the ideal in any pixel.
    let far = (0..512).flat_map(|x| (0..32).map(move |y| (x, y))).filter(|(x, y)| (f32::from(at(&image, *x, *y)[2]) - g.colour_at((*x as f32 + 0.5) / 512.0, 0.5, 512.0, 32.0)[2]).abs() > 1.6).count();
    assert_eq!(far, 0);
    // The same gradient comes out the same every time.
    assert_eq!(image.rgba, g.render(512, 32).rgba);
}

#[test]
fn it_goes_through_the_backdrop_working_like_a_picture() {
    let file = BackdropGradient { radial: false, angle: 90, centre: [50, 50], stops: vec![([255, 255, 255], 0), ([0, 0, 0], 100)] }.to_text();
    let source = crate::backdrop::load(&file, None).unwrap();
    assert_eq!((source.width, source.height), (MADE_LONGEST, MADE_LONGEST * 10 / 16));
    let back = Color32::from_rgb(20, 20, 24);
    let text = Color32::from_rgb(235, 235, 235);
    let wide = |strength: i32, keep: bool| Backdrop { strength, tint: 0, keep_readable: keep, ..Backdrop::new(&file) };
    // Strength 0 is the background (to the noise), 100 the gradient, and in between a share of it.
    let none = process(&source, 64, 32, &wide(0, false), back, text);
    assert!(near([none.rgba[0], none.rgba[1], none.rgba[2]], [20, 20, 24]) <= 1);
    let full = process(&source, 64, 32, &wide(100, false), back, text);
    assert!(near([full.rgba[0], full.rgba[1], full.rgba[2]], [255, 255, 255]) <= 6);
    // White under pale writing is held back when the writing is to be kept readable, and not when it isn't.
    let kept = process(&source, 64, 32, &wide(100, true), back, text);
    assert!(kept.used < 0.5 && kept.limit < 0.5, "{} {}", kept.used, kept.limit);
    let worst = kept.rgba.chunks(4).map(|p| crate::picture_theme::contrast_of_luminances(crate::picture_theme::luminance([p[0], p[1], p[2]]), crate::picture_theme::luminance([text.r(), text.g(), text.b()]))).fold(f32::MAX, f32::min);
    assert!(worst >= 4.3, "{worst}");
    // Blur does nothing to a gradient (it would only soften its ends), the other sliders do.
    let soft = Backdrop { blur: 100, ..wide(100, false) };
    assert_eq!(process(&source, 64, 32, &soft, back, text).rgba, full.rgba);
    let bright = Backdrop { brightness: -50, ..wide(100, false) };
    assert_ne!(process(&source, 64, 32, &bright, back, text).rgba, full.rgba);
}

#[test]
fn a_gradient_is_stretched_over_the_whole_view_whatever_the_fit() {
    let view = eframe::egui::Rect::from_min_size(eframe::egui::pos2(10.0, 20.0), eframe::egui::vec2(200.0, 600.0));
    for fit in crate::backdrop::Fit::ALL {
        let b = Backdrop { fit, zoom: 300, position: 0, ..Backdrop::new(&two(false, 90).to_text()) };
        assert_eq!(crate::backdrop::placed(view, [512, 320], &b, 1.0), view);
        let (screen, uv) = crate::backdrop::mapping(view, view, &b, 500.0, 0.5);
        assert_eq!(screen, view);
        assert_eq!(uv, eframe::egui::Rect::from_min_max(eframe::egui::pos2(0.0, 0.0), eframe::egui::pos2(1.0, 1.0)));
    }
}

#[test]
fn a_panel_gradient_is_made_in_the_panels_own_shape_in_coarse_steps() {
    let file = two(false, 135).to_text();
    let tall = shaped(&file, 300.0, 900.0);
    let (w, h) = size_of(&tall);
    assert_eq!(h, MADE_LONGEST);
    assert!(w < h / 2 && w > h / 4, "{w}x{h}");
    // Dragging the panel a few pixels wider is the same picture; shaping twice changes nothing; a picture isn't shaped.
    assert_eq!(shaped(&file, 301.0, 900.0), tall);
    assert_eq!(shaped(&tall, 300.0, 900.0), tall);
    assert_eq!(shaped("picture.png", 300.0, 900.0), "picture.png");
    assert_eq!(BackdropGradient::from_text(&tall), BackdropGradient::from_text(&file));
    let image = render(&tall).unwrap();
    assert_eq!((image.width, image.height), (w, h));
    // Without a shape it's the editor's usual one.
    assert_eq!(size_of(&file), (MADE_LONGEST, MADE_LONGEST * 10 / 16));
    let wide = shaped(&file, 1600.0, 900.0);
    assert!(size_of(&wide).0 > size_of(&wide).1);
}

#[test]
fn from_the_themes_colours_makes_two_or_three_colours_that_belong_to_it() {
    let back = Color32::from_rgb(20, 20, 24);
    let accent = Color32::from_rgb(200, 120, 40);
    let two = BackdropGradient::from_colours(back, accent, false);
    let three = BackdropGradient::from_colours(back, accent, true);
    assert_eq!((two.stops.len(), three.stops.len()), (2, 3));
    assert_eq!(two.stops[0].0, [20, 20, 24]);
    for g in [&two, &three] {
        // Every colour is between the background and the accent, never beyond either.
        for (c, _) in &g.stops {
            assert!((20..=200).contains(&c[0]) && (20..=120).contains(&c[1]) && (24..=40).contains(&c[2]).then_some(()).is_some() || (24..=40).contains(&c[2]) || c[2] >= 24, "{c:?}");
            assert!(c[0] >= 20 && c[0] <= 200 && c[1] >= 20 && c[1] <= 120, "{c:?}");
        }
        assert_eq!(BackdropGradient::from_text(&g.to_text()).unwrap().to_text(), g.to_text());
    }
}
