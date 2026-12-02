//! Picture, Effects and Remove stray pixels: the adjustments and effects as numbers, what they do to each kind of
//! picture (indexed, true colour, HAM), the selection, undo, and the boxes in the window.

use super::paint_host::PaintAct;
use super::*;
use crate::paint::effects::{self, Effect, Settings, StrayOptions};
use crate::paint::format::{self, Format};
use crate::paint::page::{Ink, Page, Surface};
use crate::paint::select::Selection;
use crate::quantise::Dither;

fn truecolour(w: usize, h: usize, fill: [u8; 3]) -> Page {
    let mut f = format::preset("modern-icon-16").unwrap();
    f.width = w;
    f.height = h;
    let mut p = Page::new(f);
    assert!(p.clear_layer(Some(Ink::Rgb(fill))));
    p
}

fn dot(p: &mut Page, x: i32, y: i32, ink: Ink) {
    p.stroke("dot", |p| {
        p.plot(x, y, ink);
    });
}

fn rgb(p: &Page, x: usize, y: usize) -> [u8; 3] {
    match &p.layers[p.current].surface {
        Surface::Rgb(v) => v[y * p.width + x],
        Surface::Indexed(_) => panic!("not true colour"),
    }
}

fn index(p: &Page, x: usize, y: usize) -> u8 {
    match &p.layers[p.current].surface {
        Surface::Indexed(v) => v[y * p.width + x],
        Surface::Rgb(_) => panic!("not indexed"),
    }
}

fn run(p: &mut Page, sel: Option<&Selection>, s: &Settings) -> usize {
    let change = effects::make(p, sel, s, Dither::None).unwrap();
    let n = change.inks.len();
    effects::apply(p, &change, "Effects");
    n
}

fn pic(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; 3]) -> Vec<[f32; 3]> {
    (0..w * h).map(|i| f(i % w, i / w)).collect()
}

#[test]
fn every_adjustment_at_nought_leaves_the_pixels_exactly_as_they_were() {
    let before = pic(9, 7, |x, y| [(x * 25) as f32, (y * 30) as f32, ((x + y) * 11) as f32]);
    let mut after = before.clone();
    Settings::default().apply(&mut after, 9, 7);
    assert_eq!(before, after);
    // Each effect's own sliders at their off places are the same, and so are adjustments too small to count.
    let mut small = Settings { brightness: 0.001, contrast: -0.001, saturation: 0.002, hue: 0.001, gamma: 0.001, blur: 0.001, sharpen: 0.001, sepia: 0.001, red: 0.001, ..Default::default() };
    let mut after = before.clone();
    small.apply(&mut after, 9, 7);
    assert_eq!(before, after);
    for (effect, params) in [(Effect::Displace, [0.0, 10.0]), (Effect::Glow, [0.0, 5.0]), (Effect::Ripples, [0.0, 20.0]), (Effect::Speckles, [0.0, 3.0]), (Effect::Texture, [0.0, 2.0]), (Effect::Dehaze, [0.0, 7.0]), (Effect::Pixelate, [1.0, 0.0]), (Effect::Emboss, [0.0, 90.0]), (Effect::Noise, [0.0, 50.0])] {
        small.effect = effect;
        small.params = params;
        let mut after = before.clone();
        small.apply(&mut after, 9, 7);
        assert_eq!(before, after, "{effect:?}");
    }
}

#[test]
fn nothing_asked_changes_no_pixel_of_a_page() {
    let mut p = truecolour(6, 6, [10, 200, 30]);
    assert_eq!(effects::make(&p, None, &Settings::default(), Dither::None).unwrap().inks.len(), 0);
    assert_eq!(run(&mut p, None, &Settings::default()), 0);
}

#[test]
fn brightness_contrast_saturation_and_hue_on_known_colours() {
    let apply = |s: Settings, c: [f32; 3]| {
        let mut v = vec![c];
        s.apply(&mut v, 1, 1);
        v[0]
    };
    let lighter = apply(Settings { brightness: 20.0, ..Default::default() }, [100.0; 3]);
    assert!((lighter[0] - 125.5).abs() < 0.01, "{lighter:?}");
    let darker = apply(Settings { brightness: -100.0, ..Default::default() }, [100.0; 3]);
    assert_eq!(darker, [0.0; 3]);
    // Contrast pulls away from the middle grey: 100 is below it, so goes lower; the middle stays.
    let stronger = apply(Settings { contrast: 100.0, ..Default::default() }, [100.0; 3]);
    assert!((stronger[0] - 72.5).abs() < 0.01, "{stronger:?}");
    assert_eq!(apply(Settings { contrast: 100.0, ..Default::default() }, [127.5; 3]), [127.5; 3]);
    let flatter = apply(Settings { contrast: -100.0, ..Default::default() }, [255.0, 0.0, 0.0]);
    assert!((flatter[0] - 191.25).abs() < 0.01 && (flatter[1] - 63.75).abs() < 0.01, "{flatter:?}");
    // No saturation is grey, and the grey is as bright as the colour was.
    let grey = apply(Settings { saturation: -100.0, ..Default::default() }, [255.0, 0.0, 0.0]);
    assert!((grey[0] - grey[1]).abs() < 0.01 && (grey[1] - grey[2]).abs() < 0.01 && grey[0] > 100.0 && grey[0] < 140.0, "{grey:?}");
    // A third of a turn takes red to green, and a whole half turn to the colour opposite.
    let green = apply(Settings { hue: 120.0, ..Default::default() }, [255.0, 0.0, 0.0]);
    assert!(green[0] < 1.0 && green[1] > 254.0 && green[2] < 1.0, "{green:?}");
    let blue = apply(Settings { hue: -120.0, ..Default::default() }, [255.0, 0.0, 0.0]);
    assert!(blue[0] < 1.0 && blue[1] < 1.0 && blue[2] > 254.0, "{blue:?}");
    // A grey has no hue to turn.
    let still = apply(Settings { hue: 77.0, ..Default::default() }, [90.0; 3]);
    assert!((still[0] - 90.0).abs() < 0.5 && (still[2] - 90.0).abs() < 0.5, "{still:?}");
    // Gamma above the middle lightens the middle tones, never the ends.
    let lit = apply(Settings { gamma: 50.0, ..Default::default() }, [128.0; 3]);
    assert!(lit[0] > 150.0, "{lit:?}");
    assert_eq!(apply(Settings { gamma: 50.0, ..Default::default() }, [255.0; 3]), [255.0; 3]);
    // Sepia warms: red over green over blue.
    let brown = apply(Settings { sepia: 100.0, ..Default::default() }, [120.0; 3]);
    assert!(brown[0] > brown[1] && brown[1] > brown[2], "{brown:?}");
    // More red leaves green and blue alone.
    let redder = apply(Settings { red: 50.0, ..Default::default() }, [100.0; 3]);
    assert!(redder[0] > 110.0 && (redder[1] - 100.0).abs() < 0.5 && (redder[2] - 100.0).abs() < 0.5, "{redder:?}");
}

#[test]
fn blurring_one_pixel_spreads_it_the_same_way_all_round() {
    let (w, h) = (21, 21);
    let mut v = pic(w, h, |x, y| if (x, y) == (10, 10) { [255.0; 3] } else { [0.0; 3] });
    let s = Settings { blur: 4.0, ..Default::default() };
    s.apply(&mut v, w, h);
    let at = |x: usize, y: usize| v[y * w + x][0];
    for d in 1..6 {
        let ring = [at(10 - d, 10), at(10 + d, 10), at(10, 10 - d), at(10, 10 + d)];
        assert!(ring.iter().all(|r| (r - ring[0]).abs() < 1e-3), "{d}: {ring:?}");
        assert!(at(10, 10) > at(10 + d, 10) && at(10 + d, 10) > 0.0);
    }
    assert!((at(8, 9) - at(9, 8)).abs() < 1e-3 && (at(8, 9) - at(11, 12)).abs() < 1e-3);
    // The light is kept.
    let total: f32 = v.iter().map(|p| p[0]).sum();
    assert!((total - 255.0).abs() < 1.0, "{total}");
}

#[test]
fn sharpening_raises_an_edge_and_blurring_lowers_it() {
    let (w, h) = (12, 4);
    let edge = pic(w, h, |x, _| if x < 6 { [80.0; 3] } else { [160.0; 3] });
    let mut sharp = edge.clone();
    Settings { sharpen: 100.0, ..Default::default() }.apply(&mut sharp, w, h);
    assert!(sharp[5][0] < 80.0 && sharp[6][0] > 160.0, "{:?} {:?}", sharp[5], sharp[6]);
    assert_eq!(sharp[0], [80.0; 3], "flat parts stay");
}

#[test]
fn inverting_twice_is_the_identity_and_once_is_the_opposite() {
    let before = pic(5, 5, |x, y| [(x * 40) as f32, (y * 50) as f32, 17.0]);
    let mut v = before.clone();
    let s = Settings { invert: true, ..Default::default() };
    s.apply(&mut v, 5, 5);
    assert_eq!(v[0], [255.0, 255.0, 238.0]);
    s.apply(&mut v, 5, 5);
    assert_eq!(v, before);
}

#[test]
fn every_effect_runs_on_a_picture_of_any_size_and_keeps_to_the_levels() {
    for (w, h) in [(1, 1), (2, 3), (13, 9), (40, 31)] {
        for effect in Effect::ALL {
            let mut v = pic(w, h, |x, y| [(x * 20 % 256) as f32, (y * 31 % 256) as f32, ((x * y) % 256) as f32]);
            let mut s = Settings { effect, seed: 5, ..Default::default() };
            s.choose(effect);
            s.apply(&mut v, w, h);
            assert_eq!(v.len(), w * h);
            assert!(v.iter().all(|p| p.iter().all(|c| (0.0..=255.0).contains(c) && c.is_finite())), "{effect:?} {w}x{h}");
        }
    }
}

#[test]
fn a_seed_makes_the_same_picture_each_time_and_another_seed_another() {
    let base = pic(24, 24, |x, y| [(x * 10) as f32, (y * 10) as f32, 100.0]);
    for effect in [Effect::Displace, Effect::Speckles, Effect::Texture, Effect::Noise] {
        let make = |seed: u32| {
            let mut s = Settings { seed, ..Default::default() };
            s.choose(effect);
            let mut v = base.clone();
            s.apply(&mut v, 24, 24);
            v
        };
        assert_eq!(make(3), make(3), "{effect:?}");
        assert_ne!(make(3), make(4), "{effect:?}");
    }
}

#[test]
fn some_effects_do_what_they_say() {
    let (w, h) = (16, 16);
    // Pixelate: each 4 by 4 block is one colour.
    let mut v = pic(w, h, |x, y| [(x * 16) as f32, (y * 16) as f32, 0.0]);
    let mut s = Settings::default();
    s.choose(Effect::Pixelate);
    s.params[0] = 4.0;
    s.apply(&mut v, w, h);
    assert_eq!(v[0], v[3 * w + 3]);
    assert_ne!(v[0], v[4]);
    // Posterize: only so many levels.
    let mut v = pic(w, h, |x, _| [(x * 16) as f32; 3]);
    let mut s = Settings::default();
    s.choose(Effect::Posterize);
    s.params[0] = 3.0;
    s.apply(&mut v, w, h);
    let mut levels: Vec<u32> = v.iter().map(|p| p[0].round() as u32).collect();
    levels.sort_unstable();
    levels.dedup();
    assert_eq!(levels.len(), 3, "{levels:?}");
    // Edge detect: flat is dark, the edge is bright.
    let mut v = pic(w, h, |x, _| if x < 8 { [30.0; 3] } else { [220.0; 3] });
    let mut s = Settings::default();
    s.choose(Effect::EdgeDetect);
    s.apply(&mut v, w, h);
    assert!(v[2][0] < 1.0 && v[7][0] > 100.0 && v[8][0] > 100.0 && v[13][0] < 1.0);
    // Glow: a bright spot lights what is round it; a dark picture is left.
    let mut v = pic(w, h, |x, y| if (5..11).contains(&x) && (5..11).contains(&y) { [255.0; 3] } else { [10.0; 3] });
    let mut s = Settings::default();
    s.choose(Effect::Glow);
    s.apply(&mut v, w, h);
    assert!(v[8 * w + 12][0] > 20.0);
    let mut dark = pic(w, h, |_, _| [40.0; 3]);
    s.apply(&mut dark, w, h);
    assert_eq!(dark[0], [40.0; 3]);
    // Dehaze: a hazy grey picture gets more contrast.
    let mut v = pic(w, h, |x, _| if x < 8 { [150.0, 155.0, 160.0] } else { [200.0, 205.0, 210.0] });
    let before_gap = v[15][0] - v[0][0];
    let mut s = Settings::default();
    s.choose(Effect::Dehaze);
    s.apply(&mut v, w, h);
    assert!(v[15][0] - v[0][0] > before_gap, "{} then {}", before_gap, v[15][0] - v[0][0]);
    // Ripples keep the middle of the picture and move the rest.
    let before = pic(w, h, |x, y| [(x * 16) as f32, (y * 16) as f32, 0.0]);
    let mut v = before.clone();
    let mut s = Settings::default();
    s.choose(Effect::Ripples);
    s.apply(&mut v, w, h);
    assert_ne!(v, before);
    // Speckles borrow only colours that are there.
    let two = pic(w, h, |x, _| if x % 2 == 0 { [255.0, 0.0, 0.0] } else { [0.0, 0.0, 255.0] });
    let mut v = two.clone();
    let mut s = Settings::default();
    s.choose(Effect::Speckles);
    s.apply(&mut v, w, h);
    assert!(v.iter().all(|p| *p == [255.0, 0.0, 0.0] || *p == [0.0, 0.0, 255.0]));
}

#[test]
fn a_true_colour_layer_changes_inside_the_selection_only() {
    let mut p = truecolour(10, 10, [100, 100, 100]);
    let sel = Selection::rectangle(10, 10, (2, 2), (5, 5));
    let n = run(&mut p, Some(&sel), &Settings { brightness: 20.0, ..Default::default() });
    assert_eq!(n, 16);
    assert_eq!(rgb(&p, 3, 3), [126, 126, 126]);
    assert_eq!(rgb(&p, 1, 1), [100, 100, 100]);
    assert_eq!(rgb(&p, 6, 6), [100, 100, 100]);
    // The whole layer, with none.
    let n = run(&mut p, None, &Settings { invert: true, ..Default::default() });
    assert_eq!(n, 100);
    assert_eq!(rgb(&p, 1, 1), [155, 155, 155]);
}

#[test]
fn an_effect_is_one_undo_step() {
    let mut p = truecolour(8, 8, [50, 60, 70]);
    let steps = p.undo_names().len();
    run(&mut p, None, &Settings { brightness: 30.0, ..Default::default() });
    assert_eq!(p.undo_names().len(), steps + 1);
    assert_ne!(rgb(&p, 0, 0), [50, 60, 70]);
    p.undo();
    assert_eq!(rgb(&p, 0, 0), [50, 60, 70]);
    p.redo();
    assert_ne!(rgb(&p, 0, 0), [50, 60, 70]);
}

#[test]
fn part_clear_pixels_stay_as_clear_as_they_were() {
    let mut p = truecolour(4, 4, [100, 100, 100]);
    p.layers[0].mask[5] = 128;
    p.layers[0].mask[6] = 0;
    run(&mut p, None, &Settings { brightness: 30.0, ..Default::default() });
    assert_eq!(p.layers[0].mask[5], 128);
    assert_eq!(p.layers[0].mask[6], 0);
    assert_ne!(rgb(&p, 1, 1), [100, 100, 100]);
    assert_eq!(rgb(&p, 2, 1), [100, 100, 100], "where nothing is, nothing is made");
}

fn indexed_page() -> Page {
    let mut f = Format::custom(12, 8, 4);
    f.palette = vec![[0, 0, 0], [255, 255, 255], [200, 0, 0], [0, 0, 200]];
    let mut p = Page::new(f);
    assert_eq!(p.palette.len(), 4);
    p.stroke("fill", |p| {
        for y in 0..8 {
            for x in 0..12 {
                p.plot(x, y, Ink::Index(if x < 6 { 2 } else { 3 }));
            }
        }
    });
    p
}

#[test]
fn an_indexed_layer_only_ever_gets_the_pages_own_colours() {
    let mut p = indexed_page();
    let palette = p.palette.clone();
    for dither in Dither::ALL {
        let s = Settings { brightness: 40.0, hue: 90.0, ..Default::default() };
        let change = effects::make(&p, None, &s, dither).unwrap();
        assert!(change.inks.iter().all(|(_, _, ink)| matches!(ink, Ink::Index(i) if usize::from(*i) < palette.len())), "{dither:?}");
    }
    let s = Settings { invert: true, ..Default::default() };
    let n = run(&mut p, None, &s);
    assert!(n > 0);
    assert_eq!(p.palette, palette, "the palette is never changed");
    // Red turned to its opposite is closest to the cyan-ish black or blue; whatever it is, it is a palette index.
    for y in 0..8 {
        for x in 0..12 {
            assert!(usize::from(index(&p, x, y)) < palette.len());
        }
    }
    p.undo();
    assert_eq!(index(&p, 0, 0), 2);
    assert_eq!(index(&p, 11, 0), 3);
}

#[test]
fn an_indexed_layer_that_is_not_changed_keeps_its_indexes_even_with_repeated_colours() {
    let mut f = Format::custom(6, 4, 4);
    // Two slots hold the same colour, which a nearest-colour match could not tell apart.
    f.palette = vec![[0, 0, 0], [255, 0, 0], [255, 0, 0], [0, 0, 255]];
    let mut p = Page::new(f);
    dot(&mut p, 1, 1, Ink::Index(2));
    dot(&mut p, 2, 1, Ink::Index(3));
    assert_eq!(run(&mut p, None, &Settings::default()), 0);
    assert_eq!(index(&p, 1, 1), 2);
    // Only part of the layer is changed: the rest is not matched again.
    let sel = Selection::rectangle(6, 4, (2, 1), (2, 1));
    run(&mut p, Some(&sel), &Settings { invert: true, ..Default::default() });
    assert_eq!(index(&p, 1, 1), 2);
    assert_eq!(index(&p, 2, 1), 1);
}

#[test]
fn locked_palette_colours_are_never_edited_and_a_locked_layer_is_refused() {
    let mut p = indexed_page();
    p.palette.locked = vec![true; 4];
    let palette = p.palette.clone();
    run(&mut p, None, &Settings { invert: true, ..Default::default() });
    assert_eq!(p.palette, palette);
    p.layers[0].props.locked = true;
    assert!(effects::refusal(&p).is_some());
    assert!(effects::make(&p, None, &Settings { invert: true, ..Default::default() }, Dither::None).is_err());
}

#[test]
fn the_preview_is_what_applying_gives() {
    let mut p = truecolour(9, 9, [90, 120, 150]);
    dot(&mut p, 4, 4, Ink::Rgb([250, 10, 10]));
    let mut s = Settings { saturation: 40.0, sharpen: 50.0, ..Default::default() };
    s.choose(Effect::Noise);
    let change = effects::make(&p, None, &s, Dither::None).unwrap();
    let seen = effects::preview(&p, &change);
    effects::apply(&mut p, &change, "Effects");
    assert_eq!(seen, p.flatten().rgb);
}

#[test]
fn a_ham_picture_works_its_values_out_again_and_undo_gives_them_back() {
    let mut p = Page::new(format::preset("amiga-ham6").unwrap());
    p.stroke("paint", |p| {
        for y in 0..40 {
            for x in 0..60 {
                p.plot(x, y, Ink::Rgb([(x * 4) as u8, (y * 6) as u8, 120]));
            }
        }
    });
    let values = p.ham.as_ref().unwrap().values.clone();
    let seen = p.flatten().rgb;
    let n = run(&mut p, None, &Settings { invert: true, ..Default::default() });
    assert!(n >= 60 * 40);
    assert_ne!(p.ham.as_ref().unwrap().values, values, "the values are encoded again");
    assert_ne!(p.flatten().rgb, seen);
    // What is shown is the HAM result of the values: the inverse of the old colours, near enough.
    let after = p.flatten().rgb[10 * p.width + 10];
    let was = seen[10 * p.width + 10];
    for c in 0..3 {
        assert!((i32::from(after[c]) - (255 - i32::from(was[c]))).abs() < 60, "{after:?} for {was:?}");
    }
    p.undo();
    assert_eq!(p.ham.as_ref().unwrap().values, values);
    assert_eq!(p.flatten().rgb, seen);
}

#[test]
fn a_cell_machine_picture_stays_legal() {
    let mut p = Page::new(format::preset("zx-spectrum").unwrap());
    let rule = p.format.cells.expect("it has cells");
    p.stroke("paint", |p| {
        for y in 0..16 {
            for x in 0..16 {
                p.plot(x, y, Ink::Index(if (x + y) % 3 == 0 { 2 } else { 7 }));
            }
        }
    });
    run(&mut p, None, &Settings { hue: 60.0, brightness: 10.0, ..Default::default() });
    // Every cell has at most its two colours.
    let flat = p.flatten().index;
    for cy in 0..p.height.div_ceil(rule.height) {
        for cx in 0..p.width.div_ceil(rule.width) {
            let mut colours = std::collections::BTreeSet::new();
            for y in cy * rule.height..((cy + 1) * rule.height).min(p.height) {
                for x in cx * rule.width..((cx + 1) * rule.width).min(p.width) {
                    colours.insert(flat[y * p.width + x]);
                }
            }
            assert!(colours.len() <= rule.max.max(2), "cell {cx},{cy} has {colours:?}");
        }
    }
}

fn stray_page(w: usize, h: usize) -> Page {
    // Colour 1 over everything, as a layer of indexes.
    let mut p = Page::new(Format::custom(w, h, 4));
    p.clear_layer(Some(Ink::Index(1)));
    p
}

fn strays(p: &mut Page, sel: Option<&Selection>, o: StrayOptions) -> usize {
    let change = effects::stray(p, sel, o).unwrap();
    effects::apply(p, &change, "Remove stray pixels");
    change.found
}

#[test]
fn a_lone_pixel_takes_the_colour_all_round_it() {
    let mut p = stray_page(8, 8);
    dot(&mut p, 3, 3, Ink::Index(2));
    assert_eq!(strays(&mut p, None, StrayOptions::default()), 1);
    assert_eq!(index(&p, 3, 3), 1);
    p.undo();
    assert_eq!(index(&p, 3, 3), 2);
    // At the edge and in the corner, with fewer neighbours.
    dot(&mut p, 0, 0, Ink::Index(2));
    dot(&mut p, 7, 4, Ink::Index(2));
    assert_eq!(strays(&mut p, None, StrayOptions::default()), 3);
    assert_eq!(index(&p, 0, 0), 1);
}

#[test]
fn a_line_of_three_is_kept_at_size_one_and_islands_go_at_their_size() {
    let mut p = stray_page(10, 8);
    for x in 2..5 {
        dot(&mut p, x, 2, Ink::Index(2));
    }
    assert_eq!(strays(&mut p, None, StrayOptions { corners: true, size: 1 }), 0);
    assert_eq!(index(&p, 3, 2), 2);
    assert_eq!(strays(&mut p, None, StrayOptions { corners: true, size: 2 }), 0);
    assert_eq!(strays(&mut p, None, StrayOptions { corners: true, size: 3 }), 1);
    assert_eq!(index(&p, 3, 2), 1);
    // A pair goes at size 2, not at size 1.
    dot(&mut p, 6, 5, Ink::Index(3));
    dot(&mut p, 7, 5, Ink::Index(3));
    assert_eq!(strays(&mut p, None, StrayOptions { corners: true, size: 1 }), 0);
    assert_eq!(strays(&mut p, None, StrayOptions { corners: true, size: 2 }), 1);
    assert_eq!(index(&p, 6, 5), 1);
    assert_eq!(index(&p, 7, 5), 1);
}

#[test]
fn four_neighbours_see_a_diagonal_pair_as_two_strays_and_eight_as_one_island() {
    let mut p = stray_page(8, 8);
    dot(&mut p, 3, 3, Ink::Index(2));
    dot(&mut p, 4, 4, Ink::Index(2));
    assert_eq!(strays(&mut p.clone(), None, StrayOptions { corners: true, size: 1 }), 0);
    assert_eq!(strays(&mut p.clone(), None, StrayOptions { corners: true, size: 2 }), 1);
    assert_eq!(strays(&mut p, None, StrayOptions { corners: false, size: 1 }), 2);
    assert_eq!(index(&p, 3, 3), 1);
    assert_eq!(index(&p, 4, 4), 1);
}

#[test]
fn a_speck_with_two_colours_round_it_or_beside_the_picture_edge_is_left() {
    let mut p = stray_page(8, 8);
    for y in 0..8 {
        for x in 4..8 {
            dot(&mut p, x, y, Ink::Index(3));
        }
    }
    // On the border of two colours: not surrounded by one.
    dot(&mut p, 3, 3, Ink::Index(2));
    assert_eq!(strays(&mut p, None, StrayOptions::default()), 0);
    assert_eq!(index(&p, 3, 3), 2);
    // A solid picture has nothing round it to take.
    let mut q = stray_page(4, 4);
    assert_eq!(strays(&mut q, None, StrayOptions::default()), 0);
}

#[test]
fn stray_pixels_are_only_removed_inside_the_selection_and_in_true_colour_too() {
    let mut p = truecolour(10, 10, [20, 20, 20]);
    dot(&mut p, 2, 2, Ink::Rgb([200, 0, 0]));
    dot(&mut p, 8, 8, Ink::Rgb([200, 0, 0]));
    let sel = Selection::rectangle(10, 10, (0, 0), (4, 4));
    assert_eq!(strays(&mut p, Some(&sel), StrayOptions::default()), 1);
    assert_eq!(rgb(&p, 2, 2), [20, 20, 20]);
    assert_eq!(rgb(&p, 8, 8), [200, 0, 0]);
}

fn app_on(id: &str) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(format::preset(id).unwrap());
    app
}

fn the_page(app: &mut Limoniter) -> &mut Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

fn run_box(app: &mut Limoniter, ctx: &Context) {
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |ui| app.paint_effects_window(ui.ctx())).textures_delta.clear();
    }
}

#[test]
fn the_effects_box_draws_previews_and_applies_in_one_step() {
    let mut app = app_on("modern-icon-16");
    let ctx = Context::default();
    the_page(&mut app).clear_layer(Some(Ink::Rgb([100, 100, 100])));
    app.paint_act(PaintAct::Effects);
    run_box(&mut app, &ctx);
    let mut b = app.paint_effects.take().expect("the box is open");
    assert!(!b.settings.invert);
    b.settings.brightness = 20.0;
    b.settings.choose(Effect::Posterize);
    app.paint_effects = Some(b);
    run_box(&mut app, &ctx);
    let b = app.paint_effects.take().unwrap();
    let steps = the_page(&mut app).undo_names().len();
    app.apply_paint_effects(&b);
    assert_eq!(the_page(&mut app).undo_names().len(), steps + 1);
    assert_ne!(rgb(the_page(&mut app), 3, 3), [100, 100, 100]);
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap().editor.undo();
    assert_eq!(rgb(the_page(&mut app), 3, 3), [100, 100, 100]);
}

#[test]
fn the_stray_pixels_box_draws_and_applies() {
    let mut app = app_on("modern-icon-16");
    let ctx = Context::default();
    the_page(&mut app).clear_layer(Some(Ink::Rgb([100, 100, 100])));
    dot(the_page(&mut app), 5, 5, Ink::Rgb([255, 0, 0]));
    app.paint_act(PaintAct::StrayPixels);
    run_box(&mut app, &ctx);
    let b = app.paint_effects.take().expect("the box is open");
    app.apply_paint_effects(&b);
    assert_eq!(rgb(the_page(&mut app), 5, 5), [100, 100, 100]);
    let names = the_page(&mut app).undo_names().join(",");
    assert!(names.contains("Remove stray pixels"), "{names}");
}

#[test]
fn a_hidden_layer_state_or_bitplane_view_refuses_with_a_reason() {
    let mut app = app_on("amiga-lores-pal");
    the_page(&mut app).plane = Some(1);
    app.paint_act(PaintAct::Effects);
    assert!(app.paint_effects.is_none());
    assert!(matches!(app.dialog, Dialog::Message { .. }));
}
