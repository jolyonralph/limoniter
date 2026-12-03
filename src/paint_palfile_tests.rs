//! Load palette file in every mode: the writers read back by the readers, the colours fitted to each kind of machine,
//! remap or keep the indexes, and one undo step.

use super::paint_host::PaintAct;
use super::*;
use crate::paint::format::preset;
use crate::paint::page::{Page, Surface};
use crate::paint::palette::Rgb;
use crate::paint::palette_formats as formats;
use crate::paint::palette_match::{self, Way};

fn page_of(id: &str) -> Page {
    Page::new(preset(id).unwrap())
}

fn app_on(id: &str) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(preset(id).unwrap());
    app
}

fn page(app: &mut Limoniter) -> &mut Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

/// Sixty-four colours that are not on any machine's levels.
fn many(n: usize) -> Vec<Rgb> {
    (0..n).map(|i| [(i * 37 % 256) as u8, (i * 91 % 256) as u8, (i * 53 % 256) as u8]).collect()
}

#[test]
fn every_writer_is_read_back_by_the_readers_with_names() {
    let colours = vec![[10, 20, 30], [250, 251, 252], [0, 128, 255]];
    let names = vec![Some("Dark".to_string()), None, Some("Sky".to_string())];
    let g = formats::read(formats::gpl("Mine", &colours, Some(&names), Some("a note")).as_bytes()).unwrap();
    assert_eq!((g.colours.clone(), g.names.clone(), g.note.as_deref()), (colours.clone(), names.clone(), Some("a note")));
    let a = formats::read(&formats::ase("Mine", &colours, Some(&names))).unwrap();
    assert_eq!((a.colours.clone(), a.names.clone(), a.title.as_deref()), (colours.clone(), names, Some("Mine")));
    assert_eq!(paint_import::read_palette_file(formats::hex(&colours).as_bytes()), Some(colours.clone()));
    assert_eq!(paint_import::read_palette_file(paint_shared_palette::jasc(&colours).as_bytes()), Some(colours.clone()));
    assert_eq!(paint_import::read_palette_file(&paint_shared_palette::act(&colours)), Some(colours.clone()));
    let twelve = vec![[17, 34, 51], [255, 0, 170]];
    let source = paint_shared_palette::source("p", &twelve, paint_shared_palette::Words::Amiga12);
    assert_eq!(paint_import::read_palette_file(source.as_bytes()), Some(twelve));
    // The bitplane converter's reader takes the new ones too.
    assert_eq!(crate::amiga_planar::read_palette(&formats::ase("x", &colours, None)), Some(colours.clone()));
    assert_eq!(crate::amiga_planar::read_palette(formats::hex(&colours).as_bytes()), Some(colours));
}

#[test]
fn the_save_form_follows_the_extension() {
    let colours = vec![[17, 34, 51], [68, 85, 102]];
    let words = paint_shared_palette::Words::Amiga12;
    for ext in ["gpl", "pal", "act", "hex", "ase", "s"] {
        let (bytes, path) = paint_palfile_host::palette_bytes(&PathBuf::from(format!("x.{ext}")), "T", &colours, words);
        assert_eq!(path, PathBuf::from(format!("x.{ext}")));
        assert_eq!(paint_import::read_palette_file(&bytes), Some(colours.clone()), "{ext}");
    }
    let (_, path) = paint_palfile_host::palette_bytes(&PathBuf::from("plain"), "T", &colours, words);
    assert_eq!(path, PathBuf::from("plain.gpl"));
}

#[test]
fn ocs_snaps_to_twelve_bits_and_colours_that_land_together_are_pulled_apart() {
    let mut p = page_of("amiga-lores-pal");
    let file = vec![[250, 3, 3], [255, 0, 0], [0, 255, 0]];
    let plan = palette_match::plan(&p, &file, None);
    assert_eq!(plan.way, Way::Levels);
    let got: Vec<Rgb> = plan.pairs.iter().map(|x| x.becomes).collect();
    assert!(got.iter().all(|c| c.iter().all(|v| v % 17 == 0)), "{got:?}");
    assert_eq!(got[0], [255, 0, 0]);
    assert_ne!(got[1], got[0], "the second red is moved to a different colour");
    assert!(palette_match::apply(&mut p, &plan, false));
    assert_eq!(p.palette.colours[..3], got[..]);
    // The rest of the palette was left alone.
    assert_eq!(p.palette.colours[3], page_of("amiga-lores-pal").palette.colours[3]);
}

#[test]
fn sixty_four_colours_onto_thirty_two_places_pick_a_covering_subset() {
    let p = page_of("amiga-lores-pal");
    let places = p.palette.len();
    let file = many(64);
    let plan = palette_match::plan(&p, &file, None);
    assert!(plan.merged);
    assert_eq!(plan.set, places);
    let mut distinct = plan.palette.colours.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), places, "every place has its own colour");
    // Every file colour is served by something near it: better than the first 32 alone would.
    let error = |palette: &[Rgb]| -> f32 {
        file.iter().map(|&c| palette.iter().map(|&q| crate::quantise::distance(crate::quantise::oklab(crate::quantise::as_f32(c)), crate::quantise::oklab(crate::quantise::as_f32(q)))).fold(f32::MAX, f32::min)).sum()
    };
    assert!(error(&plan.palette.colours) < error(&file[..places]));
}

#[test]
fn ega_gives_distinct_colours_of_its_pool() {
    let p = page_of("pc-ega-320");
    assert!(!p.palette.pool.is_empty());
    let file = vec![[250, 10, 10], [255, 0, 0], [248, 5, 8], [0, 0, 250]];
    let plan = palette_match::plan(&p, &file, None);
    assert_eq!(plan.way, Way::Pool);
    let got: Vec<Rgb> = plan.pairs.iter().map(|x| x.becomes).collect();
    assert!(got.iter().all(|c| p.palette.pool.contains(c)));
    let mut d = got.clone();
    d.sort_unstable();
    d.dedup();
    assert_eq!(d.len(), got.len(), "{got:?}");
}

#[test]
fn mega_drive_banks_are_filled_in_order_with_see_through_kept() {
    let mut p = page_of("mega-drive-320");
    let (count, size) = p.format.cells.unwrap().banks.unwrap();
    let before = p.palette.clone();
    let file = many(20);
    let plan = palette_match::plan(&p, &file, None);
    assert_eq!(plan.way, Way::Banks);
    for b in 0..count {
        assert_eq!(plan.palette.colours[b * size], before.colours[b * size], "bank {b}'s see-through colour is as it was");
    }
    // Bank 0 took the first colours, from its second place; the 16th colour began bank 1 (15 a bank).
    assert_eq!(plan.pairs[0].place, Some(1));
    assert_eq!(plan.pairs[14].place, Some(15));
    assert_eq!(plan.pairs[15].place, Some(size as u8 + 1));
    // A file of one bank's size can go into a chosen bank.
    let one = palette_match::plan(&p, &file[..15], Some(2));
    assert_eq!(one.pairs[0].place, Some(2 * size as u8 + 1));
    assert_eq!(one.palette.colours[..2 * size], before.colours[..2 * size]);
    assert!(palette_match::apply(&mut p, &one, true));
    assert_eq!(p.palette.colours[2 * size + 1], one.pairs[0].becomes);
}

#[test]
fn the_nes_keeps_its_shared_backdrop() {
    let p = page_of("nes");
    let (count, size) = p.format.cells.unwrap().banks.unwrap();
    assert_eq!((count, size), (4, 4));
    let plan = palette_match::plan(&p, &many(9), None);
    for b in 0..count {
        assert_eq!(plan.palette.colours[b * size], p.palette.colours[b * size]);
    }
    assert_eq!(plan.set, 9);
    assert!(plan.palette.colours.iter().all(|c| p.palette.pool.contains(c)));
}

#[test]
fn ham_base_colours_change_and_the_picture_is_encoded_again() {
    let mut p = page_of("amiga-ham6");
    assert!(p.is_ham());
    let before = p.palette.clone();
    let file = many(16);
    let plan = palette_match::plan(&p, &file, None);
    assert_eq!(plan.way, Way::Ham);
    assert!(palette_match::apply(&mut p, &plan, true));
    assert_eq!(p.palette.colours, plan.palette.colours);
    assert!(p.undo().is_some());
    assert_eq!(p.palette, before, "one undo puts the base back");
}

#[test]
fn true_colour_takes_the_colours_as_swatches() {
    let mut p = page_of("modern-icon-16");
    let file = many(10);
    let plan = palette_match::plan(&p, &file, None);
    assert_eq!(plan.way, Way::TrueColour);
    assert!(palette_match::apply(&mut p, &plan, true));
    assert_eq!(p.palette.colours, file);
}

#[test]
fn the_spectrum_is_refused_and_the_nearest_machine_colour_shown() {
    let mut p = page_of("zx-spectrum");
    let plan = palette_match::plan(&p, &[[250, 0, 0], [0, 0, 200]], None);
    assert_eq!(plan.way, Way::Fixed);
    assert!(plan.refused.is_some());
    assert!(p.format.fixed);
    let before = p.palette.clone();
    assert!(!palette_match::apply(&mut p, &plan, true));
    assert_eq!(p.palette, before);
    // Each file colour's nearest is a colour the machine has.
    assert!(plan.pairs.iter().all(|x| p.palette.colours.contains(&x.becomes)));
}

#[test]
fn extra_halfbrite_changes_the_first_half_only() {
    let p = page_of("amiga-ehb");
    let plan = palette_match::plan(&p, &many(40), None);
    assert_eq!(plan.set, 32);
    assert_eq!(plan.palette.colours.len(), p.palette.len());
    for i in 0..32 {
        assert_eq!(plan.palette.colours[32 + i], crate::paint::palette::half(plan.palette.colours[i]));
    }
}

#[test]
fn remapping_follows_the_colours_and_keeping_the_indexes_does_not() {
    let file = vec![[0, 0, 0], [0, 0, 255], [255, 255, 0]];
    for remap in [true, false] {
        let mut p = page_of("amiga-lores-pal");
        // Index 1 is whatever the starting palette has; draw with it and with 2.
        let (c1, c2) = (p.palette.colours[1], p.palette.colours[2]);
        if let Surface::Indexed(v) = &mut p.layers[0].surface {
            v[0] = 1;
            v[1] = 2;
        }
        let plan = palette_match::plan(&p, &file, None);
        assert!(palette_match::apply(&mut p, &plan, remap));
        let Surface::Indexed(v) = &p.layers[0].surface else { panic!() };
        if remap {
            // Each pixel still looks like itself: the nearest of the new colours.
            let near = |c: Rgb| p.palette.colours[usize::from(p.palette.nearest(c))];
            assert_eq!(p.palette.colours[usize::from(v[0])], near(c1));
            assert_eq!(p.palette.colours[usize::from(v[1])], near(c2));
        } else {
            assert_eq!((v[0], v[1]), (1, 2));
        }
        // One undo step takes the palette and the pixels back.
        assert!(p.undo().is_some());
        assert_eq!(p.palette.colours[1], c1);
        let Surface::Indexed(v) = &p.layers[0].surface else { panic!() };
        assert_eq!((v[0], v[1]), (1, 2));
    }
}

#[test]
fn cells_are_kept_legal_when_the_picture_is_remapped() {
    let mut p = page_of("mega-drive-320");
    let (_, size) = p.format.cells.unwrap().banks.unwrap();
    if let Surface::Indexed(v) = &mut p.layers[0].surface {
        // A tile of bank 1's colours.
        for (i, px) in v.iter_mut().take(8).enumerate() {
            *px = (size + 1 + i % 3) as u8;
        }
    }
    let plan = palette_match::plan(&p, &many(30), None);
    assert!(palette_match::apply(&mut p, &plan, true));
    let rule = p.format.cells.unwrap();
    let Surface::Indexed(v) = &p.layers[0].surface else { panic!() };
    assert!(crate::paint::banks::valid(&rule, Some(p.background), &v[..8]));
}

#[test]
fn the_menu_opens_the_box_and_use_is_one_undo_step() {
    let mut app = app_on("amiga-lores-pal");
    let before = page(&mut app).palette.clone();
    app.open_paint_palfile("pretty.hex".into(), formats::hex(&[[255, 0, 0], [0, 255, 0], [0, 0, 255]]).as_bytes());
    assert!(app.paint_palfile.is_some());
    assert_eq!(app.paint_palfile.as_ref().unwrap().plan().set, 3);
    let ctx = Context::default();
    // Leave the box set to "Keep the indexes" and press Use through the same path the button takes.
    app.paint_palfile.as_mut().unwrap().set_remap(false);
    let b = app.paint_palfile.take().unwrap();
    let at = app.active;
    assert!(app.docs[at].paint.as_deref_mut().unwrap().editor.use_palette_plan(b.plan(), false));
    assert_eq!(page(&mut app).palette.colours[..3], [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    app.docs[at].paint.as_deref_mut().unwrap().editor.undo();
    assert_eq!(page(&mut app).palette, before);
    // The box draws.
    app.open_paint_palfile("pretty.hex".into(), formats::hex(&[[255, 0, 0]]).as_bytes());
    ctx.run_ui(Default::default(), |ui| app.paint_palfile_window(ui.ctx())).textures_delta.clear();
    assert!(app.paint_palfile.is_some());
    assert!(PaintAct::LoadPalette != PaintAct::SavePalette);
}

#[test]
fn the_library_uses_the_same_matching() {
    let mut p = page_of("amiga-lores-pal");
    let n = crate::paint::palette_tools::use_palette(&mut p, &[[250, 3, 3], [255, 0, 0]], &[], false);
    assert_eq!(n, 2);
    assert_ne!(p.palette.colours[0], p.palette.colours[1]);
    assert!(p.palette.colours[..2].iter().all(|c| c.iter().all(|v| v % 17 == 0)));
}
