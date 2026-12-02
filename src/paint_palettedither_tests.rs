//! Paint's palette tools, dither and see-through background in the window: the Palette menu, choosing several
//! colours, Adjust these colours as one undo step, the dither kept in the settings, a New picture with a see-through
//! background on every machine, and saving see-through places as the box's choices say.

use super::paint_host::PaintAct;
use super::paint_palette_host::AdjustBox;
use super::*;
use crate::paint::format::{Format, preset};
use crate::paint::page::{Ink, Page};
use crate::paint::palette::Palette;
use crate::paint::seethrough::{Choice, Handling};

fn app_on(id: &str) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(preset(id).unwrap());
    app
}

fn tab(app: &mut Limoniter) -> &mut paint_screen::PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_palette_menu_has_the_library_and_the_tools_and_they_are_offered() {
    let names: Vec<&str> = menus::PAINT_PALETTE.iter().filter_map(|e| if let menus::Entry::Item(n, _) | menus::Entry::Keyed(n, _, _) = e { Some(*n) } else { None }).collect();
    assert!(names.iter().any(|n| n.starts_with("Palettes")) && names.iter().any(|n| n.starts_with("Adjust these colours")) && names.contains(&"Dither"));
    let app = app_on("amiga-lores-pal");
    assert!(app.paint_can(PaintAct::Palettes) && app.paint_can(PaintAct::AdjustColours));
    assert!(PaintAct::Palettes.works_without_file());
}

#[test]
fn opening_the_library_and_the_adjust_box() {
    let mut app = app_on("amiga-lores-pal");
    app.paint_act(PaintAct::Palettes);
    assert!(app.paint_palettes.is_some());
    tab(&mut app).palette_sel = vec![1, 2, 3];
    app.paint_act(PaintAct::AdjustColours);
    assert!(app.paint_adjust.is_some());
}

#[test]
fn adjusting_the_chosen_colours_is_live_one_undo_step_and_cancel_puts_it_back() {
    let mut app = app_on("amiga-lores-pal");
    tab(&mut app).palette_sel = vec![1, 2, 3];
    let before = tab(&mut app).editor.page.palette.clone();
    let mut b = AdjustBox::for_test(&mut app);
    b.set_hue(120.0);
    // Cancel: as it was, and nothing in the history.
    app.close_adjust_for_test(Box::new(b), false);
    assert_eq!(tab(&mut app).editor.page.palette, before);
    assert!(!tab(&mut app).editor.page.can_undo());
    tab(&mut app).palette_sel = vec![1, 2, 3];
    let mut b = AdjustBox::for_test(&mut app);
    b.set_hue(120.0);
    app.close_adjust_for_test(Box::new(b), true);
    let after = tab(&mut app).editor.page.palette.clone();
    assert_ne!(after, before);
    assert_eq!(after.get(0), before.get(0), "colour 0 wasn't chosen");
    tab(&mut app).editor.undo();
    assert_eq!(tab(&mut app).editor.page.palette, before, "one step undoes it");
    assert!(tab(&mut app).palette_sel.is_empty(), "the choice is cleared when the box ends");
}

#[test]
fn a_new_picture_can_start_see_through_on_every_machine() {
    let mut count = 0;
    for mut f in Format::presets() {
        if !super::paint_new_host::usable(&f) {
            continue;
        }
        f.starts_clear = true;
        let page = crate::paint::editor::new_page(f.clone());
        assert!(page.layers[0].mask.iter().all(|&m| m == 0), "{}", f.id);
        let flat = crate::paint::flatten::flatten(&page);
        assert!(flat.alpha.iter().all(|&a| a == 0), "{}: shown empty", f.id);
        count += 1;
    }
    assert!(count > 30);
}

#[test]
fn the_dither_is_kept_in_the_settings_and_new_pictures_take_it() {
    let mut app = app_on("amiga-lores-pal");
    app.paint_dither.on = true;
    app.paint_dither.choice = crate::paint::dither::Choice::Bayer(4, 5);
    app.paint_dither.custom.toggle(0, 1);
    let text = app.paint_dither.to_settings();
    let again = Limoniter::build(text, None, Some(PathBuf::from("never-written.png")));
    assert_eq!(again.paint_dither, app.paint_dither);
    let mut other = again;
    other.new_document();
    other.open_paint_new(preset("amiga-lores-pal").unwrap());
    assert!(tab(&mut other).editor.dither.on);
}

#[test]
fn the_dither_keys_and_menu_commands_switch_it() {
    let mut app = app_on("amiga-lores-pal");
    assert!(!tab(&mut app).editor.dither.on);
    tab(&mut app).editor.key_char('i');
    assert!(tab(&mut app).editor.dither.on);
    tab(&mut app).editor.key_char('I');
    assert!(tab(&mut app).editor.dither.invert);
    app.paint_act(PaintAct::DitherOn);
    assert!(!tab(&mut app).editor.dither.on);
    app.paint_act(PaintAct::DitherBox);
    assert!(tab(&mut app).dither_box);
    app.paint_act(PaintAct::FillType);
    assert!(tab(&mut app).fill_box);
}

/// A true-colour clear picture with two dots, on a tab.
fn clear_app() -> Limoniter {
    let mut f = preset("amiga-lores-pal").unwrap();
    f.starts_clear = true;
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.open_paint_new(f);
    let page: &mut Page = &mut tab(&mut app).editor.page;
    page.stroke("dots", |p| {
        p.plot(1, 1, Ink::Index(5));
        p.plot(2, 1, Ink::Index(6));
    });
    app
}

#[test]
fn saving_a_clear_picture_asks_and_remembers_and_save_as_asks_again() {
    let dir = folder("seeask");
    let mut app = clear_app();
    let index = app.active;
    let path = dir.join("a.png");
    assert!(!app.paint_write_asking(index, &path, false), "the box is put up and the save waits");
    assert!(app.paint_see.is_some() && !path.exists());
    app.paint_see = None;
    tab(&mut app).see_through = Some(Choice { handling: Handling::Keep, colour: 0, index: 0, inverted: false, colour_key: false });
    assert!(app.paint_write_asking(index, &path, false), "once chosen, Save doesn't ask");
    assert!(path.exists());
    assert!(!app.paint_write_asking(index, &path, true), "Save As does");
    assert!(app.paint_see.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_solid_picture_is_never_asked() {
    let dir = folder("sesolid");
    let mut app = app_on("amiga-lores-pal");
    let index = app.active;
    assert!(app.paint_write_asking(index, &dir.join("s.png"), true));
    assert!(app.paint_see.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn flatten_png_keep_and_sprite_write_what_they_say() {
    let dir = folder("sewrite");
    let mut app = clear_app();
    let index = app.active;
    let choice = |handling, colour, index, inverted| Some(Choice { handling, colour, index, inverted, colour_key: false });
    // Flatten onto colour 3: nothing see-through is left.
    tab(&mut app).see_through = choice(Handling::Flatten, 3, 0, false);
    let flat = dir.join("flat.png");
    assert!(app.paint_write(index, &flat));
    let back = crate::paint::files::load("flat.png", std::fs::read(&flat).unwrap()).unwrap();
    assert!(!crate::paint::files::has_transparency(&back));
    assert_eq!(back.layers[0].ink_at(0, 0), Some(Ink::Index(3)));
    // Keep: the alpha is in the file.
    tab(&mut app).see_through = choice(Handling::Keep, 3, 0, false);
    let keep = dir.join("keep.png");
    assert!(app.paint_write(index, &keep));
    let back = crate::paint::files::load("keep.png", std::fs::read(&keep).unwrap()).unwrap();
    let w = back.width;
    assert!(back.layers[0].mask[0] == 0 && back.layers[0].mask[w + 1] == 255);
    // Sprite: the picture has colour 2 in the clear places, and a mask file beside it.
    tab(&mut app).see_through = choice(Handling::Sprite, 3, 2, false);
    let sprite = dir.join("hero.png");
    assert!(app.paint_write(index, &sprite));
    let back = crate::paint::files::load("hero.png", std::fs::read(&sprite).unwrap()).unwrap();
    assert!(!crate::paint::files::has_transparency(&back));
    assert_eq!(back.layers[0].ink_at(0, 0), Some(Ink::Index(2)));
    assert_eq!(back.layers[0].ink_at(1, 1), Some(Ink::Index(5)));
    let mask = dir.join("hero_mask.png");
    let reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(&mask).unwrap())).read_info().unwrap();
    let w = reader.info().width as usize;
    let mut reader = reader;
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut buf).unwrap();
    let row = w.div_ceil(8);
    assert_eq!(buf[row] & 0b0110_0000, 0b0110_0000, "pixels 1 and 2 of the second row are solid");
    assert_eq!(buf[0], 0, "the first row is all clear");
    // Inverted, and as an IFF pair.
    tab(&mut app).see_through = choice(Handling::Sprite, 3, 0, true);
    let iff = dir.join("pair.iff");
    assert!(app.paint_write(index, &iff));
    let mask = crate::paint::files::load("pair_mask.iff", std::fs::read(dir.join("pair_mask.iff")).unwrap()).unwrap();
    assert_eq!(mask.layers[0].ink_at(1, 1), Some(Ink::Index(0)), "inverted: solid pixels are the clear ones");
    assert_eq!(mask.layers[0].ink_at(0, 0), Some(Ink::Index(1)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn choosing_swatches_uses_the_machines_levels_when_a_palette_is_used() {
    let mut app = app_on("amiga-lores-pal");
    let lib = crate::paint::palette_library::library().iter().find(|e| e.name == "DawnBringer 32").unwrap().clone();
    let n = tab(&mut app).editor.use_library_palette(&lib.colours, &[], true);
    assert!(n > 0);
    let p: Palette = tab(&mut app).editor.page.palette.clone();
    for c in &p.colours {
        assert!(c.iter().all(|v| v % 17 == 0), "{c:?} is a four-bit level");
    }
    tab(&mut app).editor.undo();
    assert_ne!(tab(&mut app).editor.page.palette, p);
}
