use super::*;

fn solid(width: usize, height: usize, rgb: [u8; 3]) -> Image {
    Image { width, height, rgba: (0..width * height).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect() }
}

fn noisy(size: usize, seed: u32) -> Image {
    let mut state = seed | 1;
    let mut rgba = Vec::new();
    for _ in 0..size * size {
        for _ in 0..3 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            rgba.push((state >> 8) as u8);
        }
        rgba.push(255);
    }
    Image { width: size, height: size, rgba }
}

fn plain(strength: i32) -> Backdrop {
    Backdrop { strength, blur: 0, tint: 0, keep_readable: false, ..Backdrop::new("x.png") }
}

const BACK: Color32 = Color32::from_rgb(20, 20, 24);
const TEXT: Color32 = Color32::from_rgb(235, 235, 235);

fn pixel(p: &Processed, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width + x) * 4;
    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
}

#[test]
fn settings_make_the_round_trip_through_a_theme_file() {
    let mut b = Backdrop::new("picture-1.png");
    b.strength = 41;
    b.brightness = -12;
    b.contrast = 33;
    b.saturation = -70;
    b.blur = 55;
    b.tint = 9;
    b.zoom = 150;
    b.fit = Fit::Tile;
    b.position = 7;
    b.stays_put = false;
    b.behind_panels = true;
    b.keep_readable = false;
    let mut theme = crate::theme::document_from("Mine", false, BACK, TEXT, Color32::YELLOW, "Nord");
    theme.backdrop = Some(b.clone());
    let back = crate::theme::DocumentTheme::from_text(&theme.to_text()).unwrap();
    assert_eq!(back.backdrop, Some(b));
    assert_eq!(back, theme);
    // A theme without one has none, and numbers out of range are brought in.
    let plain = crate::theme::DocumentTheme::from_text("kind = document\nname = A\nlight = no\n").unwrap();
    assert_eq!(plain.backdrop, None);
    let wild = crate::theme::DocumentTheme::from_text("kind = document\nname = A\nbackdrop = a.png\nbackdrop_strength = 900\nbackdrop_position = 99\n").unwrap().backdrop.unwrap();
    assert_eq!((wild.strength, wild.position), (100, 8));
}

#[test]
fn full_strength_shows_the_picture_and_none_shows_the_background() {
    let picture = solid(8, 8, [200, 100, 50]);
    let shown = process(&picture, 16, 16, &plain(100), BACK, TEXT);
    assert_eq!(pixel(&shown, 5, 5), [200, 100, 50]);
    let hidden = process(&picture, 16, 16, &plain(0), BACK, TEXT);
    assert_eq!(pixel(&hidden, 5, 5), [20, 20, 24]);
    let half = process(&picture, 16, 16, &plain(50), BACK, TEXT);
    assert_eq!(pixel(&half, 5, 5), [110, 60, 37]);
}

#[test]
fn brightness_contrast_and_saturation_work_on_known_pixels() {
    assert_eq!(adjust([100.0, 100.0, 100.0], 1.0, 0.0, 1.0), [100.0; 3]);
    assert_eq!(adjust([100.0, 100.0, 100.0], 1.0, 64.0, 1.0), [164.0; 3], "brightness adds");
    assert_eq!(adjust([200.0, 200.0, 200.0], 1.0, 128.0, 1.0), [255.0; 3], "and stops at white");
    assert_eq!(adjust([192.0, 64.0, 128.0], 2.0, 0.0, 1.0), [255.0, 0.0, 128.0], "contrast spreads about the middle grey");
    assert_eq!(adjust([192.0, 64.0, 128.0], 0.0, 0.0, 1.0), [128.0; 3], "and none at all is flat grey");
    let grey = adjust([255.0, 0.0, 0.0], 1.0, 0.0, 0.0);
    assert!((grey[0] - grey[1]).abs() < 0.01 && (grey[1] - grey[2]).abs() < 0.01, "no saturation is grey: {grey:?}");
    let more = adjust([200.0, 100.0, 100.0], 1.0, 0.0, 2.0);
    assert!(more[0] > 200.0 && more[1] < 100.0, "more saturation is further from grey: {more:?}");
}

#[test]
fn the_sliders_reach_the_pixels() {
    let picture = solid(8, 8, [100, 100, 100]);
    let mut b = plain(100);
    b.brightness = 50;
    assert_eq!(pixel(&process(&picture, 8, 8, &b, BACK, TEXT), 3, 3), [164; 3]);
    let mut b = plain(100);
    b.tint = 100;
    assert_eq!(pixel(&process(&picture, 8, 8, &b, BACK, TEXT), 3, 3), [20, 20, 24], "all the way tinted is the background");
    let mut b = plain(100);
    b.tint = 50;
    assert_eq!(pixel(&process(&picture, 8, 8, &b, BACK, TEXT), 3, 3), [60, 60, 62]);
}

#[test]
fn blur_softens_an_edge_and_keeps_the_size() {
    let mut rgba = Vec::new();
    for _ in 0..32 {
        for x in 0..32 {
            let v = if x < 16 { 0 } else { 255 };
            rgba.extend([v, v, v, 255]);
        }
    }
    let picture = Image { width: 32, height: 32, rgba };
    let sharp = process(&picture, 32, 32, &plain(100), BACK, TEXT);
    let mut b = plain(100);
    b.blur = 50;
    let soft = process(&picture, 32, 32, &b, BACK, TEXT);
    assert_eq!((soft.width, soft.height, soft.rgba.len()), (32, 32, 32 * 32 * 4));
    assert_eq!(pixel(&sharp, 15, 3), [0; 3]);
    assert!(pixel(&soft, 15, 3)[0] > 20 && pixel(&soft, 16, 3)[0] < 235, "the edge is a slope: {:?} {:?}", pixel(&soft, 15, 3), pixel(&soft, 16, 3));
    // Blurring doesn't change how bright the picture is overall.
    let total = |p: &Processed| p.rgba.chunks(4).map(|c| u64::from(c[0])).sum::<u64>();
    let (a, c) = (total(&sharp) as f64, total(&soft) as f64);
    assert!((a - c).abs() / a < 0.05, "{a} {c}");
}

#[test]
fn fit_and_position_place_the_picture() {
    // A wide picture, left half red and right half blue, on a square canvas.
    let mut rgba = Vec::new();
    for _ in 0..4 {
        for x in 0..8 {
            rgba.extend(if x < 4 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        }
    }
    let wide = Image { width: 8, height: 4, rgba };
    let mut b = plain(100);
    b.fit = Fit::Whole;
    let whole = process(&wide, 16, 16, &b, BACK, TEXT);
    assert_eq!(pixel(&whole, 2, 2), [20, 20, 24], "the background round it");
    assert_eq!(pixel(&whole, 2, 8), [255, 0, 0]);
    assert_eq!(pixel(&whole, 13, 8), [0, 0, 255]);
    b.position = 0;
    assert_eq!(pixel(&process(&wide, 16, 16, &b, BACK, TEXT), 2, 2), [255, 0, 0], "top left puts it at the top");
    b.fit = Fit::Fill;
    b.position = 4;
    let fill = process(&wide, 16, 16, &b, BACK, TEXT);
    assert_eq!(pixel(&fill, 0, 0), [255, 0, 0]);
    assert_eq!(pixel(&fill, 15, 15), [0, 0, 255], "filling leaves no background");
    b.fit = Fit::Tile;
    let tile = process(&wide, 16, 16, &b, BACK, TEXT);
    assert_eq!(pixel(&tile, 1, 1), pixel(&tile, 9, 5), "repeats every 8 across and 4 down");
}

#[test]
fn the_writing_stays_readable_over_white_black_and_noisy_pictures() {
    let sheet = |size: usize, rgb: [u8; 3]| solid(size, size, rgb);
    for (back, text) in [(Color32::from_rgb(20, 20, 24), Color32::from_rgb(235, 235, 235)), (Color32::from_rgb(246, 244, 238), Color32::from_rgb(30, 30, 34)), (Color32::from_rgb(40, 50, 90), Color32::WHITE)] {
        for picture in [sheet(32, [255; 3]), sheet(32, [0; 3]), noisy(48, 7), noisy(48, 99)] {
            let mut b = Backdrop::new("x.png");
            b.strength = 100;
            b.blur = 0;
            b.tint = 0;
            let done = process(&picture, 48, 48, &b, back, text);
            assert!(done.used <= done.limit + 1e-6 || done.limit >= 1.0);
            let text_lum = crate::picture_theme::luminance([text.r(), text.g(), text.b()]);
            let worst = done.rgba.chunks(4).map(|p| crate::picture_theme::contrast_of_luminances(crate::picture_theme::luminance([p[0], p[1], p[2]]), text_lum)).fold(f32::MAX, f32::min);
            assert!(worst >= 4.4, "worst contrast {worst} with limit {} on back {back:?} text {text:?}", done.limit);
        }
    }
    // Held back as far as it must be, and no further: a mid-grey picture under pale text is held back, a dark one isn't.
    let b = Backdrop { strength: 100, blur: 0, tint: 0, ..Backdrop::new("x.png") };
    let held = process(&sheet(16, [255; 3]), 16, 16, &b, BACK, TEXT);
    assert!(held.limit < 0.5 && held.used == held.limit.min(1.0));
    let dark = process(&sheet(16, [30, 30, 40]), 16, 16, &b, BACK, TEXT);
    assert_eq!(dark.limit, 1.0);
    // With the safeguard off, the slider is obeyed.
    let off = Backdrop { keep_readable: false, ..b };
    assert_eq!(process(&sheet(16, [255; 3]), 16, 16, &off, BACK, TEXT).used, 1.0);
}

#[test]
fn pictures_are_kept_once_under_a_name_made_from_them() {
    let folder = std::env::temp_dir().join(format!("limoniter-backdrop-{}", std::process::id()));
    let picture = noisy(20, 5);
    let name = keep_picture(&folder, &picture).unwrap();
    assert_eq!(name, keep_picture(&folder, &picture).unwrap(), "the same picture is the same file");
    assert_ne!(name, keep_picture(&folder, &noisy(20, 6)).unwrap());
    let back = load(&name, Some(&folder)).unwrap();
    assert_eq!((back.width, back.height, &back.rgba), (20, 20, &picture.rgba));
    assert!(load("missing.png", Some(&folder)).is_err());
    let _ = std::fs::remove_dir_all(&folder);
    let big = limited(&solid(400, 100, [1, 2, 3]), 100);
    assert_eq!((big.width, big.height), (100, 25));
}

#[test]
fn the_picture_is_placed_exactly_whatever_the_editor_s_size() {
    use eframe::egui::{Rect, pos2, vec2};
    let b = Backdrop { fit: Fit::Fill, ..Backdrop::new("x.png") };
    // A 200 by 100 picture filling a 300 by 300 editor: as tall as the editor, its sides cut off equally.
    let view = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 300.0));
    let at = placed(view, [200, 100], &b, 1.0);
    assert_eq!(at.size(), vec2(600.0, 300.0));
    assert_eq!(at.center(), view.center());
    // Fit inside keeps its shape at any size, with no rounding to steps.
    let whole = Backdrop { fit: Fit::Whole, ..b.clone() };
    for width in [301.0, 517.0, 1283.5] {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 300.0));
        let at = placed(view, [200, 100], &whole, 1.0);
        assert!((at.width() / at.height() - 2.0).abs() < 1e-4, "it keeps its shape at {width}");
        assert!(at.width() <= width + 1e-3 && at.height() <= 300.0 + 1e-3);
    }
}

#[test]
fn a_tall_picture_follows_the_file_from_its_top_to_its_bottom() {
    use eframe::egui::{Rect, pos2, vec2};
    let b = Backdrop { fit: Fit::Fill, follows_file: true, ..Backdrop::new("x.png") };
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
    // A picture three times as tall as it's wide runs 300 points down a 100-point-wide editor.
    let at = placed(view, [100, 300], &b, 1.0);
    assert_eq!(at.size(), vec2(100.0, 300.0));
    let top_shown = |through: f32| {
        let (_, uv) = mapping(view, at, &b, 0.0, through);
        uv.top() * at.height()
    };
    assert!(top_shown(0.0).abs() < 1e-3, "the top of the file shows the top of the picture");
    assert!((top_shown(1.0) - 200.0).abs() < 1e-3, "the end shows its bottom");
    assert!((top_shown(0.5) - 100.0).abs() < 1e-3, "half-way, half-way");
    // One no taller than the editor stays put.
    let short = placed(view, [100, 50], &b, 1.0);
    let (_, uv) = mapping(view, short, &b, 0.0, 1.0);
    let (_, still) = mapping(view, short, &b, 0.0, 0.0);
    assert_eq!(uv, still);
}

#[test]
fn fill_never_shows_past_the_picture_s_edges() {
    use eframe::egui::{Rect, pos2, vec2};
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
    let inside = |uv: Rect| uv.left() >= -1e-4 && uv.top() >= -1e-4 && uv.right() <= 1.0 + 1e-4 && uv.bottom() <= 1.0 + 1e-4;
    for (follows, stays) in [(true, true), (false, false), (true, false)] {
        let b = Backdrop { fit: Fit::Fill, follows_file: follows, stays_put: stays, ..Backdrop::new("x.png") };
        // Too wide: as tall as the editor, its sides cropped, and it doesn't move.
        let at = placed(view, [400, 100], &b, 1.0);
        assert_eq!(at.size(), vec2(800.0, 200.0), "fills it top to bottom");
        for (scroll, through) in [(0.0, 0.0), (5000.0, 1.0), (300.0, 0.5)] {
            let (shown, uv) = mapping(view, at, &b, scroll, through);
            assert_eq!(shown, view);
            assert!(inside(uv), "a wide picture isn't mirrored: {uv:?}");
            assert!(uv.top().abs() < 1e-4 && (uv.bottom() - 1.0).abs() < 1e-4, "its whole height shows");
        }
        // Tall: it moves, but only as far as it goes.
        let tall = placed(view, [100, 300], &b, 1.0);
        for (scroll, through) in [(0.0, 0.0), (99_999.0, 1.0), (50.0, 0.3)] {
            let (_, uv) = mapping(view, tall, &b, scroll, through);
            assert!(inside(uv), "a tall picture isn't mirrored: {uv:?}");
        }
    }
}

#[test]
fn working_on_the_colours_doesn_t_depend_on_the_editor() {
    let picture = noisy(64, 3);
    let b = plain(60);
    let once = process_picture(&picture, &b, BACK, TEXT);
    assert_eq!((once.width, once.height), (64, 64), "worked on at the picture's own size");
    let mut moved = b.clone();
    moved.fit = Fit::Whole;
    moved.position = 0;
    moved.zoom = 250;
    assert_eq!(process_picture(&picture, &moved, BACK, TEXT).rgba, once.rgba, "placing it doesn't change its pixels");
}
