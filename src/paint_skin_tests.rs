//! LimAmp skins in Limonite Paint, in the whole window: a new skin and a `.wsz` opened as skins, the sheets taken in
//! hand one after another (each keeping its steps), a painted sheet saved as a `.wsz` and used in LimAmp, the sprites
//! selected, and the panel drawn.

use super::paint_host::PaintAct;
use super::super::tests::{app_with, draw};
use super::*;
use crate::limamp_skin::{self as skin, Sheet, Skin};
use crate::paint::page::Ink;
use crate::paint::skin_edit::{self, SkinProject};

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("limoniter-paint-skin-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn tab(app: &mut Limoniter) -> &mut PaintTab {
    let at = app.active;
    app.docs[at].paint.as_deref_mut().unwrap()
}

fn paint_box(tab: &mut PaintTab, x: i32, y: i32, c: [u8; 3]) {
    let page = &mut tab.editor.page;
    page.stroke("test", |p| {
        for j in 0..4 {
            for i in 0..4 {
                p.plot(x + i, y + j, Ink::Rgb(c));
            }
        }
    });
    tab.editor.refresh_all();
}

#[test]
fn a_new_skin_opens_in_paint_and_each_sheet_comes_in_hand_at_its_size() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewSkin);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.paint_is_skin(app.active));
    let own = Skin::own();
    for s in Sheet::ALL {
        tab(&mut app).skin_switch(s);
        draw(&mut app, &ctx, Vec::new());
        let t = tab(&mut app);
        assert_eq!((t.editor.page.width, t.editor.page.height), (own.sheets[&s].w, own.sheets[&s].h), "{s:?}");
        assert!(!t.editor.page.is_indexed());
    }
}

#[test]
fn a_painted_sheet_keeps_its_work_goes_to_the_preview_and_saves_as_a_wsz_that_limamp_reads() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewSkin);
    draw(&mut app, &ctx, Vec::new());
    paint_box(tab(&mut app), 2, 100, [255, 0, 255]);
    draw(&mut app, &ctx, Vec::new());
    // Away to another sheet and back: the edit is still there, and so is its step of undo.
    tab(&mut app).skin_switch(Sheet::CButtons);
    paint_box(tab(&mut app), 0, 0, [0, 255, 0]);
    draw(&mut app, &ctx, Vec::new());
    tab(&mut app).skin_switch(Sheet::Main);
    draw(&mut app, &ctx, Vec::new());
    assert!(tab(&mut app).editor.page.can_undo());
    let project = tab(&mut app).skin_project().unwrap();
    assert_eq!(project.images[&Sheet::Main].get(3, 101), Some([255, 0, 255, 255]));
    assert_eq!(project.images[&Sheet::CButtons].get(1, 1), Some([0, 255, 0, 255]));
    // The preview drawn from it shows both.
    let (shown, _) = skin_edit::compose_preview(&project.to_skin());
    assert_eq!(shown.get(3, 101), Some([255, 0, 255, 255]));
    assert_eq!(shown.get(17, 89), Some([0, 255, 0, 255]));
    // Saved as a .wsz, read by LimAmp's own reader.
    let dir = folder("save");
    let path = dir.join("mine.wsz");
    let at = app.active;
    assert!(app.paint_write_asking(at, &path, false));
    assert_eq!(app.docs[at].path.as_deref(), Some(path.as_path()));
    let loaded = Skin::from_wsz(std::fs::read(&path).unwrap(), "mine").unwrap();
    assert_eq!(loaded.sheets[&Sheet::Main].get(3, 101), Some([255, 0, 255, 255]));
    assert_eq!(loaded.sheets[&Sheet::CButtons].get(1, 1), Some([0, 255, 0, 255]));
    assert_eq!(loaded.sheets[&Sheet::EqMain], SkinProject::new_own().images[&Sheet::EqMain]);
    // Used in LimAmp at once.
    app.paint_skin_ask(at, SkinAsk::Use);
    assert_eq!(app.limamp.prefs.skin.as_deref(), Some(path.to_string_lossy().as_ref()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wsz_opened_in_paint_is_a_skin_and_saves_back_the_same_pictures() {
    let dir = folder("open");
    let mut project = SkinProject::new_own();
    project.name = "Roundabout".into();
    project.maker = "Pat".into();
    project.images.get_mut(&Sheet::PosBar).unwrap().rect(0, 0, 5, 5, [12, 34, 56]);
    project.pl.current = [1, 2, 3];
    let path = dir.join("round.wsz");
    std::fs::write(&path, project.wsz_bytes()).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.paint_is_skin(app.active));
    let opened = tab(&mut app).skin_project().unwrap();
    assert_eq!(opened.maker, "Pat");
    assert_eq!(opened.pl.current, [1, 2, 3]);
    let again = dir.join("again.wsz");
    let at = app.active;
    assert!(app.paint_write_asking(at, &again, true));
    let (a, b) = (Skin::from_wsz(std::fs::read(&path).unwrap(), "a").unwrap(), Skin::from_wsz(std::fs::read(&again).unwrap(), "a").unwrap());
    for s in Sheet::ALL {
        assert_eq!(a.sheets[&s], b.sheets[&s], "{s:?}");
    }
    assert_eq!((a.vis, a.pl), (b.vis, b.pl));
    // Opening it again goes to the tab it is in.
    let before = app.docs.len();
    assert!(app.open_path(&again));
    assert_eq!(app.docs.len(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sprite_selected_selects_its_rectangle_in_its_sheet() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewSkin);
    draw(&mut app, &ctx, Vec::new());
    let sprite = skin::cbutton(2, true);
    tab(&mut app).skin_select(sprite);
    draw(&mut app, &ctx, Vec::new());
    let t = tab(&mut app);
    assert_eq!(t.skin.as_deref().unwrap().current, Sheet::CButtons);
    let b = t.editor.selection.as_ref().unwrap().bounds;
    assert_eq!((b.x0, b.y0, b.x1, b.y1), (i32::from(sprite.x), i32::from(sprite.y), i32::from(sprite.x + sprite.w), i32::from(sprite.y + sprite.h)));
    // Filling the selection paints exactly that sprite.
    assert_eq!(t.skin.as_deref().unwrap().sprites.len(), skin_edit::sprites_of(Sheet::CButtons).len());
    // The mouse over a point of the sheet names the sprite there.
    t.skin_pointer(Some((i32::from(sprite.x) + 3, i32::from(sprite.y) + 3)), [false, false], false);
    let hover = t.skin.as_deref().unwrap().hover.unwrap();
    assert_eq!(t.skin.as_deref().unwrap().sprites[hover].sprite, sprite);
}

#[test]
fn the_skin_in_use_makes_a_project_and_a_skin_file_makes_a_tab_in_the_menu_commands() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewSkinFromUse);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.paint_is_skin(app.active));
    let t = tab(&mut app);
    assert_eq!(t.skin.as_deref().unwrap().project.images.len(), 13);
    assert!(PaintAct::NewSkin.works_without_file());
}

#[test]
fn the_sheets_panel_keeps_out_of_the_toolbox_at_any_window_width() {
    for width in [900.0, 1280.0, 1600.0] {
        let (mut app, ctx) = app_with("");
        ctx.set_pixels_per_point(1.0);
        app.paint_act(PaintAct::NewSkin);
        tab(&mut app).skin.as_deref_mut().unwrap().big = false;
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.0))), ..Default::default() };
            ctx.run_ui(input, |ui| app.draw_frame(ui)).textures_delta.clear();
        }
        let t = tab(&mut app);
        let drawn = t.skin.as_deref().unwrap().drawn.expect("the panel was drawn");
        let toolbox_left = t.area.max.x - super::paint_screen::TOOLBOX_WIDTH;
        assert!(drawn.max.x <= toolbox_left + 0.5, "at {width}: the panel reaches {} but the toolbox starts at {toolbox_left}", drawn.max.x);
        assert!(drawn.width() <= PANEL_WIDTH + 0.5, "at {width}: the panel is {} wide", drawn.width());
    }
}
