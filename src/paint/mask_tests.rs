//! Layer masks and the new ways to select: masks hide, show and blend, bake, merge, survive crops, resizes and
//! OpenRaster files, and undo; selections add and take away with every shape, come from colours and layers, go to
//! new layers, and nudge as one step.

use super::editor::{Button, Editor, Mods, SelectShape, Tool, new_page};
use super::files;
use super::format::{self, Format};
use super::page::{Ink, MaskStart, Page, Rect};
use super::palette::Rgb;
use super::resize::{self, Method, ResizeOptions};
use super::select::Selection;

const RED: Rgb = [255, 0, 0];
const BLUE: Rgb = [0, 0, 255];

fn mods() -> Mods {
    Mods::default()
}

/// A 16 by 16 true colour picture: blue underneath, red on a layer above it (the current layer).
fn colours() -> Editor {
    let mut page = new_page(format::preset("modern-icon-16").unwrap());
    page.clear_layer(Some(Ink::Rgb(BLUE)));
    page.add_layer("top");
    page.clear_layer(Some(Ink::Rgb(RED)));
    Editor::new(page)
}

/// A picture of palette colours (black, white, red, blue) of this size, blue underneath and red above.
fn indexed(w: usize, h: usize) -> Editor {
    let mut f = Format::custom(w, h, 4);
    f.palette = vec![[0, 0, 0], [255, 255, 255], RED, BLUE];
    f.depth = 8;
    f.fixed = false;
    let mut page = Page::new(f);
    page.clear_layer(Some(Ink::Index(3)));
    page.add_layer("top");
    page.clear_layer(Some(Ink::Index(2)));
    Editor::new(page)
}

fn rgb(e: &Editor, x: usize, y: usize) -> Rgb {
    e.page.flatten().rgb[y * e.page.width + x]
}

fn index(e: &Editor, x: usize, y: usize) -> u8 {
    e.page.flatten().index[y * e.page.width + x]
}

/// Paints the current layer's mask grey at these places, as one stroke.
fn grey(e: &mut Editor, places: &[(i32, i32)], g: u8) {
    e.page.masking.edit = true;
    e.page.stroke("mask", |p| {
        for &(x, y) in places {
            p.plot(x, y, Ink::Rgb([g; 3]));
        }
    });
}

// ---------- Masks ----------

#[test]
fn hide_all_hides_and_show_all_shows() {
    let mut e = colours();
    assert!(e.add_mask(MaskStart::HideAll));
    assert_eq!(rgb(&e, 3, 3), BLUE);
    assert!(!e.add_mask(MaskStart::ShowAll), "a layer has one mask");
    assert!(e.undo());
    assert!(e.page.layers[1].grey.is_none());
    assert_eq!(rgb(&e, 3, 3), RED);
    assert!(e.add_mask(MaskStart::ShowAll));
    assert_eq!(rgb(&e, 3, 3), RED);
    assert!(e.page.masking.edit, "a new mask is the one painted");
    assert_eq!(e.page.undo_names().last().copied(), Some("Add mask"));
}

#[test]
fn painting_the_mask_grey_blends_on_true_colour_and_leaves_the_layer_alone() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    grey(&mut e, &[(0, 0)], 128);
    let c = rgb(&e, 0, 0);
    assert!((126..=130).contains(&c[0]) && c[1] == 0 && (125..=129).contains(&c[2]), "half red over blue: {c:?}");
    assert_eq!(e.page.layers[1].ink_at(0, 0), Some(Ink::Rgb(RED)));
    assert_eq!(e.page.layers[1].alpha_at(0, 0), 255);
    // With the tools: the left button paints white (shows) and the right black (hides).
    e.select_tool(Tool::Dotted);
    e.press((5, 5), Button::Right, mods());
    e.release((5, 5), mods());
    assert_eq!(e.page.layers[1].mask_at(5, 5), Some(0));
    assert_eq!(rgb(&e, 5, 5), BLUE);
    e.press((5, 5), Button::Left, mods());
    e.release((5, 5), mods());
    assert_eq!(rgb(&e, 5, 5), RED);
    // Each stroke on the mask is a step.
    e.undo();
    assert_eq!(e.page.layers[1].mask_at(5, 5), Some(0));
    e.undo();
    assert_eq!(e.page.layers[1].mask_at(5, 5), Some(255));
    // Editing the layer again paints its pixels.
    e.edit_mask(false);
    e.press((6, 6), Button::Left, mods());
    e.release((6, 6), mods());
    assert_eq!(e.page.layers[1].mask_at(6, 6), Some(255));
    assert_ne!(e.page.layers[1].ink_at(6, 6), Some(Ink::Rgb(RED)));
}

#[test]
fn the_colours_brightness_can_paint_the_mask() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    e.select_aids.mask_brightness = true;
    e.fg_rgb = Some([100, 100, 100]);
    e.select_tool(Tool::Dotted);
    e.press((2, 2), Button::Left, mods());
    e.release((2, 2), mods());
    assert_eq!(e.page.layers[1].mask_at(2, 2), Some(100));
}

#[test]
fn an_indexed_picture_hides_below_half_and_shows_from_half() {
    let mut e = indexed(8, 4);
    e.add_mask(MaskStart::ShowAll);
    grey(&mut e, &[(0, 0)], 127);
    grey(&mut e, &[(1, 0)], 128);
    assert_eq!(index(&e, 0, 0), 3, "hidden: the blue below");
    assert_eq!(index(&e, 1, 0), 2, "seen: the red");
    assert_eq!(index(&e, 2, 0), 2);
}

#[test]
fn applying_bakes_the_mask_into_the_layer_as_one_step() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    grey(&mut e, &[(0, 0)], 128);
    grey(&mut e, &[(1, 0)], 0);
    let before = e.page.flatten();
    assert!(e.apply_mask());
    assert!(e.page.layers[1].grey.is_none());
    assert_eq!(e.page.layers[1].alpha_at(0, 0), 128);
    assert_eq!(e.page.layers[1].alpha_at(1, 0), 0);
    assert_eq!(e.page.layers[1].alpha_at(2, 0), 255);
    assert_eq!(e.page.flatten(), before, "what is seen stays the same");
    e.undo();
    assert_eq!(e.page.layers[1].mask_at(1, 0), Some(0));
    assert_eq!(e.page.layers[1].alpha_at(1, 0), 255);
}

#[test]
fn a_mask_turned_off_is_kept_but_not_used_and_delete_takes_it_away() {
    let mut e = colours();
    e.add_mask(MaskStart::HideAll);
    assert!(e.set_mask_on(false));
    assert_eq!(rgb(&e, 4, 4), RED);
    assert_eq!(e.page.layers[1].mask_at(4, 4), Some(0));
    assert!(e.set_mask_on(true));
    assert_eq!(rgb(&e, 4, 4), BLUE);
    assert!(e.delete_mask());
    assert_eq!(rgb(&e, 4, 4), RED);
    e.undo();
    assert_eq!(rgb(&e, 4, 4), BLUE);
}

#[test]
fn a_mask_from_the_selection_shows_what_is_selected() {
    let mut e = colours();
    e.selection = Some(Selection::rectangle(16, 16, (2, 2), (5, 5)));
    assert!(e.add_mask_from_selection());
    assert_eq!(rgb(&e, 3, 3), RED);
    assert_eq!(rgb(&e, 8, 8), BLUE);
}

#[test]
fn merge_down_merge_visible_and_flatten_keep_what_the_masks_showed() {
    let make = || {
        let mut e = colours();
        // The top shows only x 1 and 2 of the first row; the bottom hides x 2 and 3.
        e.add_mask(MaskStart::HideAll);
        grey(&mut e, &[(1, 0), (2, 0)], 255);
        e.page.select_layer(0);
        e.add_mask(MaskStart::ShowAll);
        grey(&mut e, &[(2, 0), (3, 0)], 0);
        e.page.select_layer(1);
        e
    };
    let mut e = make();
    let before = e.page.flatten();
    assert_eq!(rgb(&e, 0, 0), BLUE);
    assert_eq!(rgb(&e, 2, 0), RED);
    assert_eq!(before.alpha[3], 0);
    assert!(e.merge_down(1));
    assert_eq!(e.page.layers.len(), 1);
    assert!(e.page.layers[0].grey.is_none());
    assert_eq!(e.page.flatten(), before);
    e.undo();
    assert!(e.page.layers[0].grey.is_some() && e.page.layers[1].grey.is_some());
    assert!(e.merge_visible());
    assert_eq!(e.page.flatten(), before);
    let mut f = make();
    assert!(f.flatten_image());
    assert_eq!(f.page.flatten(), before);
    // A layer left alone by Flatten has its mask baked in.
    let mut g = colours();
    g.add_mask(MaskStart::HideAll);
    g.delete_layer(0);
    let seen = g.page.flatten();
    g.page.add_layer("hidden");
    let mut props = g.page.layers[1].props.clone();
    props.visible = false;
    g.page.set_props(1, props);
    assert!(g.flatten_image());
    assert!(g.page.layers[0].grey.is_none());
    assert_eq!(g.page.flatten(), seen);
}

#[test]
fn duplicate_layer_copies_the_mask() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    grey(&mut e, &[(1, 1)], 7);
    e.duplicate_layer();
    assert_eq!(e.page.layers.len(), 3);
    assert_eq!(e.page.layers[2].mask_at(1, 1), Some(7));
}

#[test]
fn crop_and_resize_carry_the_masks() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    let places: Vec<(i32, i32)> = (0..16).map(|x| (x, 0)).collect();
    for &(x, y) in &places {
        grey(&mut e, &[(x, y)], (x * 16) as u8);
    }
    let snap = resize::crop(&e.page, Rect::new(4, 0, 12, 16), None).unwrap();
    e.replace_whole("Crop", snap);
    assert_eq!((e.page.width, e.page.height), (8, 16));
    let g = e.page.layers[1].grey.as_ref().unwrap();
    assert_eq!(g.grey.len(), 8 * 16);
    assert_eq!(e.page.layers[1].mask_at(0, 0), Some(64));
    assert_eq!(e.page.layers[1].mask_at(7, 0), Some(176));
    e.undo();
    assert_eq!(e.page.layers[1].mask_at(4, 0), Some(64));
    let o = ResizeOptions { method: Method::Nearest, ..Default::default() };
    let snap = resize::resize(&e.page, (32, 32), &o).unwrap();
    e.replace_whole("Resize", snap);
    assert_eq!(e.page.layers[1].grey.as_ref().unwrap().grey.len(), 32 * 32);
    assert_eq!(e.page.layers[1].mask_at(8, 0), Some(64));
    assert_eq!(e.page.layers[1].mask_at(9, 0), Some(64));
    // A canvas made bigger: the new places show.
    e.undo();
    let snap = resize::canvas(&e.page, (20, 16), (0, 0), None).unwrap();
    e.replace_whole("Canvas size", snap);
    assert_eq!(e.page.layers[1].mask_at(4, 0), Some(64));
    assert_eq!(e.page.layers[1].mask_at(18, 0), Some(255));
}

fn zip_file(bytes: &[u8], path: &str) -> Vec<u8> {
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes.to_vec())).unwrap();
    zip.read_path(path).unwrap().unwrap()
}

#[test]
fn an_ora_round_trip_keeps_masks_and_the_attributes_other_programs_read() {
    let mut e = colours();
    e.add_mask(MaskStart::ShowAll);
    grey(&mut e, &[(3, 3)], 0);
    grey(&mut e, &[(4, 3)], 90);
    e.page.select_layer(0);
    e.add_mask(MaskStart::HideAll);
    e.set_mask_on(false);
    let mut props = e.page.layers[1].props.clone();
    props.opacity = 60;
    e.page.set_props(1, props);
    let bytes = files::ora_bytes(&e.page).unwrap();
    let stack = String::from_utf8(zip_file(&bytes, "stack.xml")).unwrap();
    assert!(stack.contains("xmlns:limoniter=\"https://limoniter.com/ns/paint\""));
    assert!(stack.contains("name=\"top\" src=\"data/layer1.png\" x=\"0\" y=\"0\" opacity=\"0.60\" visibility=\"visible\" composite-op=\"svg:src-over\""), "{stack}");
    assert!(stack.contains("limoniter:mask=\"data/mask1.png\""));
    assert!(stack.contains("limoniter:mask=\"data/mask0.png\" limoniter:mask-on=\"false\""));
    // Other programs read the layer as it is, unmasked, and the merged picture as it is seen.
    let layer = files::decode_rgba(&zip_file(&bytes, "data/layer1.png")).unwrap().2;
    assert_eq!(&layer[(3 * 16 + 3) * 4..(3 * 16 + 3) * 4 + 4], &[255, 0, 0, 255]);
    let merged = files::decode_rgba(&zip_file(&bytes, "mergedimage.png")).unwrap().2;
    assert_eq!(&merged[(3 * 16 + 3) * 4..(3 * 16 + 3) * 4 + 3], &[0, 0, 255]);
    let back = files::load_ora(bytes).unwrap();
    assert_eq!(back.layers[1].grey, e.page.layers[1].grey);
    assert_eq!(back.layers[0].grey, e.page.layers[0].grey);
    assert!(!back.layers[0].grey.as_ref().unwrap().on);
    assert_eq!(back.layers[1].props.opacity, 60);
    assert_eq!(back.flatten(), e.page.flatten());
}

#[test]
fn a_stack_written_by_another_program_with_its_own_attributes_opens_with_our_mask() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<image version="0.0.3" w="2" h="2" xmlns:krita="http://krita.org/namespaces/svg/krita" xmlns:limoniter="https://limoniter.com/ns/paint">
  <stack>
    <layer name="paint" src="data/a.png" krita:locked="false" opacity="1.0" limoniter:mask="data/a-mask.png" x="0" y="0"/>
  </stack>
</image>"#;
    let layer = files::rgba_png(2, 2, &[255, 0, 0, 255].repeat(4)).unwrap();
    let mask = super::ora_masks::grey_png(2, 2, &[0, 255, 255, 0]).unwrap();
    let zip = files::zip_of(&[("mimetype".into(), b"image/openraster".to_vec()), ("stack.xml".into(), xml.as_bytes().to_vec()), ("data/a.png".into(), layer), ("data/a-mask.png".into(), mask)]);
    let page = files::load_ora(zip).unwrap();
    assert_eq!(page.layers[0].grey.as_ref().map(|g| g.grey.clone()), Some(vec![0, 255, 255, 0]));
    let flat = page.flatten();
    assert_eq!(flat.alpha[0], 0);
    assert_eq!(flat.alpha[1], 255);
}

#[test]
fn a_ham_picture_works_its_values_out_again_for_the_mask() {
    let mut e = Editor::new(new_page(format::preset("amiga-ham6").unwrap()));
    e.page.add_layer("top");
    e.page.clear_layer(Some(Ink::Rgb([255, 255, 255])));
    let light = |e: &Editor, x: usize| {
        let c = rgb(e, x, 100);
        (u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) / 3
    };
    assert!(light(&e, 100) > 200);
    e.add_mask(MaskStart::HideAll);
    assert!(light(&e, 100) < 80, "the base colour shows: {}", light(&e, 100));
    grey(&mut e, &(100..120).map(|x| (x, 100)).collect::<Vec<_>>(), 255);
    assert!(light(&e, 110) > 200);
    assert!(light(&e, 60) < 80);
    e.undo();
    assert!(light(&e, 110) < 80);
}

#[test]
fn a_mask_stroke_on_a_cell_machine_keeps_the_cells_rules_and_undoes() {
    let mut e = Editor::new(new_page(format::preset("zx-spectrum").unwrap()));
    e.page.add_layer("top");
    e.page.stroke("ink", |p| p.plot_all(&(0..16).map(|x| (x, 0)).collect::<Vec<_>>(), Ink::Index(2)));
    e.add_mask(MaskStart::ShowAll);
    let n = e.page.undo_names().len();
    grey(&mut e, &[(0, 0), (1, 0)], 0);
    assert_eq!(e.page.undo_names().len(), n + 1);
    assert_ne!(index(&e, 0, 0), 2);
    assert_eq!(index(&e, 2, 0), 2);
    e.undo();
    assert_eq!(index(&e, 0, 0), 2);
}

// ---------- Selections ----------

fn drag(e: &mut Editor, from: (i32, i32), path: &[(i32, i32)], m: Mods) {
    e.press(from, Button::Left, m);
    for &p in path {
        e.drag(p, m);
    }
    e.release(*path.last().unwrap_or(&from), m);
}

fn count(e: &Editor) -> usize {
    e.selection.as_ref().map_or(0, Selection::count)
}

#[test]
fn shift_adds_and_alt_takes_away_with_every_shape() {
    let mut e = indexed(30, 30);
    let (add, take) = (Mods { shift: true, ..mods() }, Mods { alt: true, ..mods() });
    e.select_tool(Tool::Select(SelectShape::Rectangle));
    drag(&mut e, (0, 0), &[(4, 4)], mods());
    assert_eq!(count(&e), 25);
    drag(&mut e, (10, 10), &[(14, 14)], add);
    assert_eq!(count(&e), 50);
    drag(&mut e, (0, 0), &[(1, 1)], take);
    assert_eq!(count(&e), 46);
    e.select_tool(Tool::Select(SelectShape::Ellipse));
    drag(&mut e, (20, 0), &[(29, 9)], add);
    let with_ellipse = count(&e);
    assert!(with_ellipse > 46 + 60 && e.inside((24, 4)));
    drag(&mut e, (22, 2), &[(27, 7)], take);
    assert!(count(&e) < with_ellipse && !e.inside((24, 4)) && e.inside((20, 4)));
    e.select_tool(Tool::Select(SelectShape::Lasso));
    let before = count(&e);
    drag(&mut e, (0, 20), &[(5, 20), (5, 25), (0, 25)], add);
    assert_eq!(count(&e), before + 36);
    // A click away from the lasso's points puts them down, so the next press starts a new lasso.
    e.press((15, 28), Button::Left, mods());
    e.release((15, 28), mods());
    drag(&mut e, (0, 20), &[(2, 20), (2, 25), (0, 25)], take);
    assert_eq!(count(&e), before + 18);
    // The wand: a patch of white, added and then taken away.
    e.page.stroke("patch", |p| p.plot_all(&[(17, 27), (18, 27), (17, 28)], Ink::Index(1)));
    e.select_tool(Tool::Select(SelectShape::Wand));
    let before = count(&e);
    e.press((17, 27), Button::Left, add);
    e.release((17, 27), add);
    assert_eq!(count(&e), before + 3);
    e.press((17, 27), Button::Left, take);
    e.release((17, 27), take);
    assert_eq!(count(&e), before);
    e.invert_selection();
    assert_eq!(count(&e), 900 - before);
}

#[test]
fn colours_not_in_the_palette_are_selected_on_true_colour() {
    let mut e = Editor::new(new_page(format::preset("modern-icon-16").unwrap()));
    let in_palette = e.page.palette.get(1);
    e.page.stroke("dots", |p| {
        p.plot(0, 0, Ink::Rgb(in_palette));
        p.plot(1, 0, Ink::Rgb([1, 2, 3]));
        p.plot(2, 0, Ink::Rgb([200, 201, 202]));
    });
    assert!(e.select_not_in_palette());
    let s = e.selection.as_ref().unwrap();
    assert_eq!(s.count(), 2);
    assert!(s.contains(1, 0) && s.contains(2, 0) && !s.contains(0, 0));
    let mut i = indexed(4, 4);
    assert!(!i.select_not_in_palette(), "a palette picture has none");
}

#[test]
fn see_through_pixels_and_the_layers_pixels_are_selected() {
    let mut e = Editor::new(new_page(format::preset("modern-icon-16").unwrap()));
    e.page.stroke("dots", |p| p.plot_all(&[(0, 0), (5, 5)], Ink::Rgb(RED)));
    assert!(e.select_see_through());
    assert_eq!(count(&e), 256 - 2);
    assert!(e.select_layer_pixels());
    assert_eq!(count(&e), 2);
    assert!(e.inside((5, 5)));
}

#[test]
fn the_selection_copies_and_cuts_to_a_new_layer_in_one_step() {
    let mut e = indexed(8, 8);
    e.selection = Some(Selection::rectangle(8, 8, (1, 1), (2, 2)));
    let seen = e.page.flatten();
    let n = e.page.undo_names().len();
    assert!(e.selection_to_layer(false));
    assert_eq!(e.page.layers.len(), 3);
    assert_eq!(e.page.current, 2);
    assert_eq!((0..8).flat_map(|y| (0..8).map(move |x| (x, y))).filter(|&(x, y)| e.page.layers[2].alpha_at(x, y) > 0).count(), 4);
    assert_eq!(e.page.layers[2].ink_at(1, 1), Some(Ink::Index(2)));
    assert_eq!(e.page.flatten(), seen);
    assert_eq!(e.page.undo_names().len(), n + 1);
    e.undo();
    assert_eq!(e.page.layers.len(), 2);
    // A cut from an upper layer leaves it clear there; from the bottom, the background colour.
    assert!(e.selection_to_layer(true));
    assert_eq!(e.page.layers[1].alpha_at(1, 1), 0);
    assert_eq!(e.page.layers[2].ink_at(2, 2), Some(Ink::Index(2)));
    assert_eq!(e.page.flatten(), seen);
    e.page.select_layer(0);
    e.bg = 0;
    assert!(e.selection_to_layer(true));
    assert_eq!(e.page.layers[0].ink_at(1, 1), Some(Ink::Index(0)));
    assert_eq!(e.page.layers[1].ink_at(1, 1), Some(Ink::Index(3)));
}

#[test]
fn the_lassos_points_can_be_dragged_until_a_click_elsewhere() {
    let mut e = indexed(20, 20);
    e.select_tool(Tool::Select(SelectShape::Lasso));
    drag(&mut e, (2, 2), &[(10, 2), (10, 10), (2, 10)], mods());
    let first = count(&e);
    assert_eq!(first, 81);
    let points = e.lasso_points().unwrap().to_vec();
    assert!(points.contains(&(10, 10)) && points.len() <= 4, "{points:?}");
    // Dragging the corner out takes more in.
    drag(&mut e, (10, 10), &[(14, 14), (16, 16)], mods());
    assert!(count(&e) > first);
    assert!(e.inside((13, 13)) && e.inside((3, 3)));
    // A click elsewhere puts the points down.
    e.press((0, 19), Button::Left, mods());
    e.release((0, 19), mods());
    assert!(e.lasso_points().is_none());
}

#[test]
fn the_wand_takes_near_colours_by_its_tolerance() {
    let mut e = Editor::new(new_page(format::preset("modern-icon-16").unwrap()));
    e.page.clear_layer(Some(Ink::Rgb([0, 0, 0])));
    e.page.stroke("reds", |p| {
        p.plot(0, 0, Ink::Rgb([200, 0, 0]));
        p.plot(1, 0, Ink::Rgb([204, 0, 0]));
        p.plot(2, 0, Ink::Rgb([150, 0, 0]));
    });
    e.select_tool(Tool::Select(SelectShape::Wand));
    e.wand_contiguous = false;
    e.press((0, 0), Button::Left, mods());
    assert_eq!(count(&e), 1);
    e.select_aids.wand_tolerance = 3;
    e.press((0, 0), Button::Left, mods());
    assert_eq!(count(&e), 2);
    e.select_aids.wand_tolerance = 15;
    e.press((0, 0), Button::Left, mods());
    assert_eq!(count(&e), 3);
    e.select_aids.wand_tolerance = 100;
    e.press((0, 0), Button::Left, mods());
    assert_eq!(count(&e), 256);
    // A palette picture matches by index at nought, and by the colours' nearness above it.
    let mut f = Format::custom(4, 1, 4);
    f.palette = vec![[0, 0, 0], [200, 0, 0], [204, 0, 0], [0, 0, 255]];
    f.fixed = false;
    let mut i = Editor::new(Page::new(f));
    i.page.stroke("row", |p| {
        p.plot(1, 0, Ink::Index(1));
        p.plot(2, 0, Ink::Index(2));
        p.plot(3, 0, Ink::Index(3));
    });
    i.select_tool(Tool::Select(SelectShape::Wand));
    i.press((1, 0), Button::Left, mods());
    assert_eq!(count(&i), 1);
    i.select_aids.wand_tolerance = 3;
    i.press((1, 0), Button::Left, mods());
    assert_eq!(count(&i), 2);
}

#[test]
fn arrows_nudge_the_selections_pixels_as_one_step() {
    let mut e = indexed(12, 6);
    e.page.select_layer(0);
    e.page.stroke("dot", |p| p.plot(2, 2, Ink::Index(1)));
    e.bg = 0;
    e.select_tool(Tool::Select(SelectShape::Rectangle));
    e.selection = Some(Selection::rectangle(12, 6, (2, 2), (2, 2)));
    let n = e.page.undo_names().len();
    assert!(e.nudge(1, 0, false));
    assert!(e.nudge(1, 0, false));
    assert!(e.nudge(3, 0, false));
    assert!(e.nudge(-2, 1, false));
    // 1 + 1 + 3 - 2 across, 1 down.
    assert_eq!(e.page.layers[0].ink_at(5, 3), Some(Ink::Index(1)));
    assert_eq!(e.page.layers[0].ink_at(2, 2), Some(Ink::Index(0)));
    assert_eq!(e.page.layers[0].ink_at(4, 2), Some(Ink::Index(3)), "nothing is lost where it passed");
    assert!(e.inside((5, 3)) && !e.inside((2, 2)));
    assert_eq!(e.page.undo_names().len(), n + 1, "one step for the run");
    e.undo();
    assert_eq!(e.page.layers[0].ink_at(2, 2), Some(Ink::Index(1)));
    assert_eq!(e.page.layers[0].ink_at(5, 3), Some(Ink::Index(3)));
    // With another tool in hand the arrows don't touch the pixels.
    e.select_tool(Tool::Dotted);
    assert!(!e.nudge(1, 0, false));
}

#[test]
fn ctrl_and_the_arrows_nudge_the_layer_as_one_step() {
    let mut e = indexed(8, 8);
    let n = e.page.undo_names().len();
    assert!(!e.nudge(1, 0, false), "without Ctrl the view moves instead");
    assert!(e.nudge(1, 0, true));
    assert!(e.nudge(0, 2, true));
    assert_eq!(e.page.layers[1].props.offset, (1, 2));
    assert_eq!(e.page.undo_names().len(), n + 1);
    // Something else in between starts a new run.
    e.page.stroke("dot", |p| p.plot(3, 3, Ink::Index(1)));
    assert!(e.nudge(-1, 0, true));
    assert_eq!(e.page.layers[1].props.offset, (0, 2));
    assert_eq!(e.page.undo_names().len(), n + 3);
    e.undo();
    e.undo();
    e.undo();
    assert_eq!(e.page.layers[1].props.offset, (0, 0));
}

#[test]
fn nudged_part_transparent_pixels_keep_their_coverage_and_colour() {
    let mut e = colours();
    e.page.clear_layer(None);
    e.page.stroke("dot", |p| p.plot(2, 2, Ink::Rgb([10, 200, 30])));
    e.page.layers[1].mask[2 * 16 + 2] = 128;
    e.select_tool(Tool::Select(SelectShape::Rectangle));
    e.selection = Some(Selection::rectangle(16, 16, (2, 2), (2, 2)));
    assert!(e.nudge(1, 0, false));
    assert_eq!(e.page.layers[1].alpha_at(3, 2), 128, "still half there");
    assert_eq!(e.page.layers[1].alpha_at(2, 2), 0);
    assert_eq!(e.page.layers[1].ink_at(3, 2), Some(Ink::Rgb([10, 200, 30])));
    // A new run (something else was done between) takes it back again.
    e.page.stroke("other", |p| p.plot(9, 9, Ink::Rgb(RED)));
    assert!(e.nudge(-1, 0, false));
    assert_eq!(e.page.layers[1].alpha_at(2, 2), 128);
    assert_eq!(e.page.layers[1].alpha_at(3, 2), 0);
    assert_eq!(e.page.layers[1].ink_at(2, 2), Some(Ink::Rgb([10, 200, 30])));
}
