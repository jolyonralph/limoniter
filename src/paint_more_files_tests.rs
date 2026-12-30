//! The window's side of Paint's other files: Workbench icons, Photoshop, Degas and Aseprite pictures opened and saved
//! through the tab, the icon's kind box, and the sprite, SVG, PDF and disk image boxes drawing and saving.

use super::paint_more_files_host::{MoreReply, MoreState};
use super::*;

fn sized() -> egui::RawInput {
    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() }
}

fn frame(app: &mut Limoniter, ctx: &Context) {
    let mut output = ctx.run_ui(sized(), |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

fn app_on(id: &str) -> (Limoniter, Context) {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let ctx = Context::default();
    app.open_paint_new(crate::paint::format::preset(id).unwrap());
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    (app, ctx)
}

fn tab(app: &mut Limoniter) -> &mut paint_screen::PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-paint-more-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn photoshop_and_degas_pictures_are_saved_and_opened_by_their_names() {
    let dir = temp("files");
    let (mut app, _ctx) = app_on("st-low");
    let index = app.active;
    app.paint_demo(false);
    let before = crate::paint::flatten::flatten(&tab(&mut app).editor.page).index;
    for name in ["a.pi1", "a.pc1", "a.psd"] {
        let path = dir.join(name);
        assert!(app.paint_write(index, &path), "{name}");
        let mut other = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        other.new_document();
        assert!(other.open_paint_file(&path), "{name} opens");
        let page = &tab(&mut other).editor.page;
        assert_eq!(crate::paint::flatten::flatten(page).rgba(None), crate::paint::flatten::flatten(&tab(&mut app).editor.page).rgba(None), "{name} comes back as it was");
        if name != "a.psd" {
            assert_eq!(page.format.id, "st-low");
            assert_eq!(crate::paint::flatten::flatten(page).index, before);
        }
    }
    // A NEOchrome or Aseprite picture can be opened, not saved.
    assert!(!app.paint_write(index, &dir.join("a.neo")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_icon_asks_its_kind_first_and_is_saved_as_that_kind() {
    let dir = temp("icon");
    let (mut app, ctx) = app_on("amiga-lores-pal");
    let index = app.active;
    app.paint_demo(false);
    let path = dir.join("Thing.info");
    assert!(!app.paint_write_asking(index, &path, true));
    assert!(app.paint_box.is_some() && !path.exists(), "the box is up");
    frame(&mut app, &ctx);
    let mut b = app.paint_box.take().unwrap();
    assert!(matches!(b.more_mut(), Some(MoreState::Icon(_))));
    app.paint_more_reply(b, MoreReply::Go);
    assert!(app.paint_box.is_none(), "saved, so the box is gone");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(crate::paint::icon_file::make_of(&bytes), Some(crate::amiga_icon::Make::Classic4));
    assert_eq!(app.docs[index].path.as_deref(), Some(path.as_path()));
    // Saved over again (no box now), the icon keeps its kind, and an opened icon has its picture as a layer.
    assert!(app.paint_write(index, &path));
    let mut other = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    other.new_document();
    assert!(other.open_paint_file(&path));
    assert_eq!(tab(&mut other).editor.page.palette.colours.len(), 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_export_boxes_draw_and_what_they_cannot_make_is_not_offered() {
    let (mut app, ctx) = app_on("amiga-lores-pal");
    assert!(!app.paint_can(paint_host::PaintAct::ExportSprites), "32 colours are too many for sprites");
    assert!(!app.paint_can(paint_host::PaintAct::ExportSham), "a SHAM picture is made from HAM6");
    let page = app.docs[app.active].paint.as_deref().unwrap().editor.page.clone();
    let wide = crate::paint::page::Page::new(crate::paint::format::preset("amiga-aaa-sprite-128").unwrap());
    for state in [MoreState::svg(), MoreState::pdf(), MoreState::disk("pic"), MoreState::sprites(&page, "pic"), MoreState::sprites(&wide, "pic")] {
        app.open_paint_more(state);
        assert!(app.paint_box.is_some());
        frame(&mut app, &ctx);
        let b = app.paint_box.take().unwrap();
        app.paint_more_reply(b, MoreReply::Close);
        assert!(app.paint_box.is_none());
    }
    let (ham, _) = app_on("amiga-ham6");
    assert!(ham.paint_can(paint_host::PaintAct::ExportSham));
}

#[test]
fn a_picture_is_saved_into_a_disk_image_with_the_box() {
    let dir = temp("disk");
    let (mut app, ctx) = app_on("amiga-lores-pal");
    app.paint_demo(false);
    let disk = dir.join("work.adf");
    std::fs::write(&disk, crate::paint::adf_save::blank_disk(crate::media::write::Blank::AmigaDd, "Work")).unwrap();
    app.open_paint_more(MoreState::disk("castle"));
    frame(&mut app, &ctx);
    let mut b = app.paint_box.take().unwrap();
    if let Some(MoreState::Disk(d)) = b.more_mut() {
        d.set_disk(disk.clone(), std::fs::read(&disk).unwrap());
        d.set_folder("Art");
    }
    app.paint_more_reply(b, MoreReply::Go);
    assert!(app.paint_box.is_none());
    let folders = crate::paint::adf_save::folders(&std::fs::read(&disk).unwrap()).unwrap();
    assert_eq!(folders, ["Art"]);
    let _ = std::fs::remove_dir_all(dir);
}
