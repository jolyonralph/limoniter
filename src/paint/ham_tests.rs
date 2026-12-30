//! HAM pictures in Paint: kept values, strokes that re-encode only what they touch, undo, files, and the values view.

use super::ham_encode::{self, Options};
use super::ilbm::Ilbm;
use super::page::{Ink, Page};
use super::{files, flatten, format};

fn ham(bits: u32, w: usize, h: usize) -> Page {
    let mut f = format::Format::custom(w, h, 1 << bits);
    f.kind = if bits == 4 { format::Kind::Ham6 } else { format::Kind::Ham8 };
    f.depth = if bits == 4 { 4 } else { 8 };
    f.palette = (0..1usize << bits).map(|i| if bits == 4 { [(i as u8) * 17, 0, 255 - (i as u8) * 17] } else { [(i as u8) * 4, 255 - (i as u8) * 4, 90] }).collect();
    f.size_fixed = false;
    Page::new(f)
}

fn pattern(w: usize, h: usize, bits: u32) -> Vec<u16> {
    (0..w * h).map(|i| ((i * 7 + i / w * 3) % (1 << (bits + 2))) as u16).collect()
}

fn values(p: &Page) -> Vec<u16> {
    p.ham.as_ref().unwrap().values.clone()
}

fn shown(p: &Page) -> Vec<[u8; 3]> {
    flatten::flatten(p).rgb
}

#[test]
fn the_ham_presets_make_ham_pictures_in_true_colour() {
    for (id, bits, n) in [("amiga-ham6", 4, 16), ("amiga-ham8", 6, 64)] {
        let p = Page::new(format::preset(id).unwrap());
        assert_eq!((p.ham_bits(), p.palette.len(), p.is_indexed()), (Some(bits), n, false), "{id}");
        assert!(matches!(p.layers[0].surface, super::page::Surface::Rgb(_)));
        assert!(values(&p).iter().all(|&v| v == 0));
        // All values 0 show the first base colour.
        assert!(shown(&p).iter().all(|&c| c == p.palette.get(0)));
    }
}

#[test]
fn a_stroke_encodes_only_its_rows_and_only_from_its_left_edge() {
    for bits in [4, 6] {
        let (w, h) = (32, 8);
        let mut p = ham(bits, w, h);
        let start = pattern(w, h, bits);
        assert!(p.ham_load_values(start.clone()));
        let colours_before = shown(&p);
        p.stroke("Dots", |p| p.plot_all(&[(10, 3), (12, 3), (5, 5)], Ink::Rgb([250, 10, 120])));
        let now = values(&p);
        for y in 0..h {
            for x in 0..w {
                let left = match y {
                    3 => 10,
                    5 => 5,
                    _ => w,
                };
                if x < left {
                    assert_eq!(now[y * w + x], start[y * w + x], "bits {bits}: value at ({x},{y}) is left as it was");
                }
            }
        }
        // The rows that weren't touched are the same.
        for y in [0, 1, 2, 4, 6, 7] {
            assert_eq!(now[y * w..(y + 1) * w], start[y * w..(y + 1) * w], "row {y}");
        }
        // What is shown is the HAM result of the values, and the painted pixel is near what was painted.
        let seen = shown(&p);
        assert_eq!(seen, ham_encode::decode(&now, w, &p.palette.colours, bits));
        let c = seen[3 * w + 10];
        let d: i32 = (0..3).map(|k| (i32::from(c[k]) - [250, 10, 120][k]).abs()).sum();
        assert!(d < 400, "{c:?}");
        // To the left of the painting the colours are as they were.
        assert_eq!(seen[3 * w..3 * w + 10], colours_before[3 * w..3 * w + 10]);
        assert!(p.ham_error().is_some());
    }
}

#[test]
fn undo_and_redo_bring_the_values_back() {
    let (w, h) = (24, 6);
    let mut p = ham(4, w, h);
    let start = pattern(w, h, 4);
    p.ham_load_values(start.clone());
    p.stroke("a", |p| p.plot_all(&[(3, 2), (4, 2)], Ink::Rgb([255, 255, 0])));
    let after = values(&p);
    assert_ne!(after, start);
    let rect = p.undo().unwrap();
    assert_eq!(values(&p), start);
    assert_eq!((rect.x1, rect.y0), (w as i32, 2), "the undone rows are drawn again to their end");
    assert_eq!(shown(&p), ham_encode::decode(&start, w, &p.palette.colours, 4));
    p.redo();
    assert_eq!(values(&p), after);
    // A layer change is the whole page, and undoes the same way.
    p.add_layer("top");
    p.stroke("b", |p| p.plot_all(&[(8, 1)], Ink::Rgb([0, 255, 255])));
    let with_top = values(&p);
    p.undo();
    p.undo();
    assert_eq!(values(&p), after);
    p.redo();
    p.redo();
    assert_eq!(values(&p), with_top);
}

#[test]
fn changing_a_base_colour_encodes_the_whole_page_and_undoes() {
    let mut p = ham(4, 16, 4);
    p.ham_load_values(pattern(16, 4, 4));
    let before = values(&p);
    assert!(p.edit_palette("Colour", |pal| pal.colours[3] = [17, 34, 51]));
    assert_ne!(values(&p), before);
    p.undo();
    assert_eq!(values(&p), before);
    assert_eq!(p.palette.get(3), [51, 0, 204]);
}

#[test]
fn an_ham_picture_opened_and_saved_unchanged_is_byte_identical() {
    for bits in [4, 6] {
        let mut p = ham(bits, 32, 8);
        p.ham_load_values(pattern(32, 8, bits));
        let bytes = files::iff_bytes(&p, None).unwrap();
        let (page, template) = files::load_with_template("a.iff", bytes.clone()).unwrap();
        assert_eq!(page.ham_bits(), Some(bits));
        assert_eq!(values(&page), pattern(32, 8, bits));
        assert_eq!(shown(&page), shown(&p));
        assert_eq!(files::iff_bytes(&page, template.as_ref()).unwrap(), bytes, "bits {bits}");
        // The picture the file makes is the decode of its values.
        let file = Ilbm::read(&bytes).unwrap();
        assert!(file.is_ham());
    }
}

#[test]
fn a_touched_ham_file_changes_only_what_the_stroke_reached() {
    let mut p = ham(6, 32, 8);
    let start = pattern(32, 8, 6);
    p.ham_load_values(start.clone());
    let bytes = files::iff_bytes(&p, None).unwrap();
    let (mut page, template) = files::load_with_template("a.iff", bytes).unwrap();
    page.stroke("x", |p| p.plot_all(&[(20, 4)], Ink::Rgb([1, 2, 3])));
    let saved = files::iff_bytes(&page, template.as_ref()).unwrap();
    let (back, _) = files::load_with_template("a.iff", saved).unwrap();
    assert_eq!(values(&back), values(&page));
    for y in 0..8 {
        let left = if y == 4 { 20 } else { 32 };
        assert_eq!(values(&back)[y * 32..y * 32 + left], start[y * 32..y * 32 + left]);
    }
}

#[test]
fn png_export_writes_the_ham_colours() {
    let mut p = ham(4, 16, 4);
    p.ham_load_values(pattern(16, 4, 4));
    let (w, h, rgba) = files::decode_rgba(&files::png_bytes(&p).unwrap()).unwrap();
    assert_eq!((w, h), (16, 4));
    let want: Vec<u8> = shown(&p).iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    assert_eq!(rgba, want);
}

#[test]
fn an_open_raster_file_keeps_the_layers_and_the_values() {
    let mut p = ham(6, 24, 6);
    p.ham_load_values(pattern(24, 6, 6));
    p.add_layer("top");
    p.stroke("a", |p| p.plot_all(&[(2, 2), (3, 3)], Ink::Rgb([200, 100, 50])));
    let back = files::load_ora(files::ora_bytes(&p).unwrap()).unwrap();
    assert_eq!(back.ham_bits(), Some(6));
    assert_eq!(values(&back), values(&p));
    assert_eq!(back.layers.len(), 2);
    assert_eq!(shown(&back), shown(&p));
    assert_eq!(back.palette.colours, p.palette.colours);
}

#[test]
fn the_values_view_paints_exact_values_and_the_decode_shows_them() {
    for bits in [4u32, 6] {
        let (w, h) = (20, 5);
        let mut p = ham(bits, w, h);
        let start = pattern(w, h, bits);
        p.ham_load_values(start.clone());
        let before_colours = shown(&p);
        assert!(p.set_ham_values_mode(true));
        assert!(p.is_indexed() && p.ham_values_mode());
        assert_eq!(p.plane_count(), bits as u8 + 2);
        // The same picture, as one layer of values.
        assert_eq!(p.layers.len(), 1);
        assert_eq!(super::page::wide(&flatten::flatten(&p).index), start);
        assert_eq!(shown(&p), before_colours);
        let v = (1u8 << bits) | 5;
        p.stroke("v", |p| p.plot_all(&[(4, 2), (5, 2)], Ink::Index(v)));
        let f = flatten::flatten(&p);
        assert_eq!(f.index[2 * w + 4], v);
        assert_eq!(f.index[2 * w + 5], v);
        assert_eq!(f.rgb, ham_encode::decode(&super::page::wide(&f.index), w, &p.palette.colours, bits));
        // A value that doesn't exist can't be painted.
        let too_big = (1usize << (bits + 2)) as u16;
        if too_big < 256 {
            assert_eq!(p.plot_all(&[(0, 0)], Ink::Index(too_big as u8)), 0);
        }
        // Back to colours: the layer is what the values show, and the values are as they were painted.
        let painted = super::page::wide(&f.index);
        assert!(p.set_ham_values_mode(false));
        assert_eq!(values(&p), painted);
        assert_eq!(shown(&p), f.rgb);
        assert!(matches!(&p.layers[0].surface, super::page::Surface::Rgb(c) if *c == f.rgb));
        // And forth again, exactly; and undo goes back through each.
        assert!(p.set_ham_values_mode(true));
        assert_eq!(super::page::wide(&flatten::flatten(&p).index), painted);
        p.undo();
        assert!(!p.ham_values_mode());
        p.undo();
        assert!(p.ham_values_mode());
        p.undo();
        p.undo();
        assert_eq!(values(&p), start, "bits {bits}");
        assert!(!p.ham_values_mode());
    }
}

#[test]
fn re_encoding_with_better_options_is_one_undo_step() {
    let mut p = ham(4, 16, 4);
    p.ham_load_values(pattern(16, 4, 4));
    p.stroke("a", |p| p.plot_all(&[(2, 1), (9, 2)], Ink::Rgb([10, 200, 90])));
    let before = values(&p);
    let rgb = flatten::composite_all(&p).rgb;
    let trial = p.ham_trial(None, &Options::best()).unwrap();
    assert!(trial.error.is_finite());
    let steps = p.undo_names().len();
    let base = p.ham_find_base(&Options::best()).unwrap();
    assert_eq!(base.len(), 16);
    assert!(p.ham_reencode(Some(base), &Options::best()));
    assert_eq!(p.undo_names().len(), steps + 1);
    assert_eq!(rgb, flatten::composite_all(&p).rgb, "the colours as painted are not touched");
    p.undo();
    assert_eq!(values(&p), before);
}

#[test]
fn any_colour_can_be_painted_on_a_ham_picture_and_picked_back() {
    use super::editor::{Button, Editor, Mods, Tool};
    let mut e = Editor::new(super::editor::new_page(format::preset("amiga-ham6").unwrap()));
    assert!(e.free_colours(), "a HAM picture in colour takes any colour");
    let orange = [255, 136, 17];
    e.set_rgb(Button::Left, orange);
    assert_eq!(e.ink(Button::Left), Ink::Rgb(orange));
    assert_eq!(e.recent_rgb, [orange]);
    e.select_tool(Tool::Dotted);
    e.press((5, 5), Button::Left, Mods::default());
    e.release((5, 5), Mods::default());
    assert_eq!(e.page.layers[e.page.current].ink_at(5, 5), Some(Ink::Rgb(orange)), "the colour painted is the one chosen, not a base colour");
    // The eyedropper takes the very colour back.
    e.set_rgb(Button::Left, [0, 0, 0]);
    e.pick((5, 5), Button::Left, false);
    assert_eq!(e.fg_rgb, Some(orange));
    // Choosing a palette colour goes back to the palette.
    e.set_colour(Button::Left, 3);
    assert_eq!(e.ink(Button::Left), Ink::Index(3));
    // An ordinary indexed picture doesn't take free colours.
    let mut plain = Editor::new(super::editor::new_page(format::preset("amiga-lores-pal").unwrap()));
    assert!(!plain.free_colours());
    plain.set_rgb(Button::Left, orange);
    assert!(matches!(plain.ink(Button::Left), Ink::Index(_)));
}

/// AAA's HAM10: a whole gun changes, so a pixel is exact where only one gun differs from the last one's; and an IFF
/// file and an OpenRaster one keep every value.
#[test]
fn ham10_changes_whole_guns_and_its_files_keep_every_value() {
    use crate::paint::{files, ham_encode, ilbm};
    // Red, green and blue changed on a colour of the palette, by AAA's own numbers for them.
    let mut palette = vec![[0u8; 3]; 256];
    palette[200] = [1, 2, 3];
    let codes = [200u16, 2 << 8 | 255, 3 << 8 | 254, 1 << 8 | 129];
    assert_eq!(ham_encode::decode(&codes, 4, &palette, 8), [[1, 2, 3], [255, 2, 3], [255, 254, 3], [255, 254, 129]]);
    // A ramp of one gun comes out exactly.
    let ramp: Vec<[u8; 3]> = (0..=255).map(|g| [0, g, 0]).collect();
    let mut values = vec![0u16; 256];
    ham_encode::encode_rows(&ramp, 256, &vec![[0; 3]; 256], 8, &mut values, 0..1, &|_| 0, &ham_encode::Options::quick());
    assert_eq!(ham_encode::decode(&values, 256, &vec![[0; 3]; 256], 8), ramp);

    let mut page = Page::new(format::preset("amiga-aaa-ham10-320").unwrap());
    let mut seed = 5u32;
    let values: Vec<u16> = (0..320 * 240)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 20) as u16 & 0x3FF
        })
        .collect();
    assert!(page.ham_load_values(values.clone()));
    assert_eq!((page.ham_name(), page.ham_values_editable()), (Some("HAM10"), false));
    assert!(!page.set_ham_values_mode(true), "its values don't fit a layer");
    let iff = files::iff_bytes(&page, None).unwrap();
    let file = ilbm::Ilbm::read(&iff).unwrap();
    assert!(file.is_ham() && file.header.planes == 10);
    let back = file.to_page().unwrap();
    assert_eq!((back.format.kind, back.ham_values()), (format::Kind::Ham10, Some(values.clone())));
    assert_eq!((back.palette.colours.len(), back.flatten().rgb), (256, page.flatten().rgb));
    assert_eq!(ilbm::write_page(&back, Some(&file)).unwrap(), iff);
    // The picture viewer shows the same colours.
    let seen = crate::pictures::decode(crate::pictures::Format::Ilbm, &iff).unwrap();
    assert!(seen.rgba.as_chunks::<4>().0.iter().zip(&page.flatten().rgb).all(|(a, b)| a[..3] == b[..]));
    let ora = files::load("ten.ora", files::ora_bytes(&page).unwrap()).unwrap();
    assert_eq!((ora.format.kind, ora.ham_values()), (format::Kind::Ham10, Some(values)));
}

/// AAA's 16-bit pictures show and save what five bits of each colour can be, and keep what was painted.
#[test]
fn sixteen_bit_pictures_show_five_bits_of_each_and_keep_the_rest() {
    let mut page = Page::new(format::preset("amiga-aaa-32k-320").unwrap());
    page.stroke("dots", |p| {
        p.plot(3, 2, Ink::Rgb([100, 3, 255]));
        p.plot(4, 2, Ink::Rgb([99, 4, 0]));
    });
    let flat = page.flatten();
    assert_eq!(flat.rgb[2 * 320 + 3..2 * 320 + 5], [[99, 0, 255], [99, 0, 0]]);
    assert!(flat.rgb.iter().flatten().all(|&v| v == v >> 3 << 3 | v >> 5));
    assert_eq!(page.layers[0].ink_at(3, 2), Some(Ink::Rgb([100, 3, 255])));
    // What's drawn again after a stroke is the same as the whole.
    let mut shown = flatten::flatten_shown(&page);
    flatten::flatten_rect(&page, &mut shown, super::page::Rect::new(0, 0, 10, 10));
    assert_eq!(shown.rgb, flat.rgb);
    // An IFF file has the colours shown; an OpenRaster one is still of the same kind, with those painted.
    let iff = files::load("a.iff", files::iff_bytes(&page, None).unwrap()).unwrap();
    assert_eq!(iff.flatten().rgb, flat.rgb);
    let ora = files::load("a.ora", files::ora_bytes(&page).unwrap()).unwrap();
    assert_eq!((ora.format.id, ora.format.depth, ora.flatten().rgb == flat.rgb), ("amiga-aaa-32k-320", 5, true));
    assert_eq!(ora.layers[0].ink_at(3, 2), Some(Ink::Rgb([100, 3, 255])));
}

/// How long HAM10 takes with its 256 base colours, and how near it comes: cargo test ham10_speed -- --ignored --nocapture
#[test]
#[ignore = "a measurement"]
fn ham10_speed() {
    use crate::paint::ham_encode::{self, Options};
    let (w, h) = (640, 480);
    let rgb: Vec<[u8; 3]> = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / 90.0, (i / w) as f32 / 70.0);
            [x.sin() * y.cos(), (x * 0.7 + y).sin(), (x - y * 1.3).cos()].map(|v| (v * 127.0 + 128.0) as u8)
        })
        .collect();
    for bits in [4, 6, 8] {
        let at = std::time::Instant::now();
        let base = ham_encode::base_palette(&rgb, w, bits, &[], &Options::best());
        let found = at.elapsed();
        let mut values = vec![0u16; w * h];
        let at = std::time::Instant::now();
        ham_encode::encode_rows(&rgb, w, &base, bits, &mut values, 0..h, &|_| 0, &Options::quick());
        let quick = at.elapsed();
        let near = ham_encode::error(&rgb, &values, w, &base, bits);
        let at = std::time::Instant::now();
        ham_encode::encode_rows(&rgb, w, &base, bits, &mut values, 0..h, &|_| 0, &Options::best());
        println!("HAM{}: base {found:?}, quick {quick:?} error {near:.5}, best {:?} error {:.5}", bits + 2, at.elapsed(), ham_encode::error(&rgb, &values, w, &base, bits));
    }
}
