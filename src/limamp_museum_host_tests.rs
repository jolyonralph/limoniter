use super::super::tests::{app_with, draw};
use super::*;
use crate::limamp::{Dock, Prefs};
use super::super::limamp_host::Act;
use crate::limamp_museum::{Demo, Fetch};

fn quiet_app() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    // LimAmp opens docked for a new person; these tests drive its floating windows unless they say otherwise.
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    (app, ctx)
}

/// Draws frames until `done` is true (the fetching threads answer in their own time), a few seconds at most.
fn until(app: &mut Limoniter, ctx: &Context, done: impl Fn(&Limoniter) -> bool) {
    let began = Instant::now();
    while !done(app) && began.elapsed() < Duration::from_secs(8) {
        draw(app, ctx, Vec::new());
        std::thread::sleep(Duration::from_millis(30));
    }
    draw(app, ctx, Vec::new());
}

fn with_demo_museum(app: &mut Limoniter) {
    app.limamp.museum.museum = Some(Museum { fetch: Arc::new(crate::limamp_museum::Demo), cache: Cache::default() });
    app.limamp.museum.open = true;
    app.limamp.prefs.open = true;
}

#[test]
fn the_skin_shown_is_the_document_themes_then_the_window_themes_then_limamps_own() {
    let (mut app, ctx) = quiet_app();
    app.new_document();
    app.docs[0].theme_override = Some("Dracula".into());
    app.docs[1].theme_override = Some("GitHub Light".into());
    app.active = 0;
    app.themes.window = "Nord".into();
    app.limamp.prefs.skin = Some("/skins/own-choice.wsz".into());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("/skins/own-choice.wsz"), "no theme names one: LimAmp's own choice");
    app.themes.skins.set(Kind::Window, "Nord", Some(Choice::File("/skins/window.wsz".into())));
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("/skins/window.wsz"));
    app.themes.skins.set(Kind::Document, "Dracula", Some(Choice::File("/skins/dracula.wsz".into())));
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("/skins/dracula.wsz"));
    // Switching tabs switches the skin.
    app.active = 1;
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("/skins/window.wsz"), "the other document's theme has none, so the window theme's");
    app.themes.skins.set(Kind::Document, "GitHub Light", Some(Choice::Own));
    let own = crate::limamp_look::Look::Theme.resolved(app.window_theme_wanted().light).setting();
    assert!(own.as_deref().is_some_and(|s| s.starts_with("limamp:")));
    assert_eq!(app.limamp_skin_wanted(), own, "a document theme can say LimAmp's own over the window theme's");
    app.active = 0;
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("/skins/dracula.wsz"));
}

#[test]
fn the_menu_gives_the_skin_to_the_window_theme_or_the_document_theme() {
    let (mut app, _ctx) = quiet_app();
    app.docs[0].theme_override = Some("Dracula".into());
    app.themes.window = "Nord".into();
    app.limamp.prefs.skin = Some("/skins/a.wsz".into());
    app.limamp_run(Act::SkinForWindowTheme);
    assert_eq!(app.themes.skins.get(Kind::Window, "Nord"), Some(&Choice::File("/skins/a.wsz".into())));
    app.limamp.prefs.skin = None;
    app.limamp_run(Act::SkinForDocumentTheme);
    assert_eq!(app.themes.skins.get(Kind::Document, "Dracula"), Some(&Choice::File("/skins/a.wsz".into())), "what is worn now: the window theme's skin");
}

#[test]
fn docked_or_floating_is_remembered_and_drawn_once() {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.prefs.dock, Dock::Floating);
    assert_eq!(app.limamp.drawn, [1, 1, 1], "floating: each part once");
    app.limamp_run(Act::DockToggle);
    assert_eq!(app.limamp.prefs.dock, Dock::Right, "first docking goes to the right");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.drawn, [1, 1, 1], "docked: each part once, not also floating");
    let boxes = app.limamp.boxes;
    assert!(boxes[0].unwrap().x > 800.0 && boxes[1].unwrap().y > boxes[0].unwrap().y, "stacked in the right-hand panel");
    // At a side the panel is LimAmp's own width, and dragging its edge doesn't widen it.
    assert_eq!(boxes[2].unwrap().w, boxes[0].unwrap().w, "the playlist is as wide as the player: the panel is no wider");
    let edge = egui::pos2(boxes[0].unwrap().x - 1.0, boxes[0].unwrap().y + 200.0);
    let press = |pressed| egui::Event::PointerButton { pos: edge, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(edge), press(true)]);
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(edge - egui::vec2(200.0, 0.0))]);
    draw(&mut app, &ctx, vec![press(false)]);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.boxes[2].unwrap().w, boxes[0].unwrap().w, "still LimAmp's width after a drag at its edge");
    app.limamp_run(Act::DockBottom);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.drawn, [1, 1, 1]);
    let b = app.limamp.boxes;
    assert!(b[1].unwrap().x > b[0].unwrap().x && b[2].unwrap().x > b[1].unwrap().x, "side by side at the bottom");
    let text = app.limamp.prefs.to_text();
    let again = Prefs::from_text(&text);
    assert_eq!((again.dock, again.side), (Dock::Bottom, Dock::Bottom));
    app.limamp_run(Act::DockToggle);
    assert_eq!(app.limamp.prefs.dock, Dock::Floating);
    app.limamp_run(Act::DockToggle);
    assert_eq!(app.limamp.prefs.dock, Dock::Bottom, "back to the side it was at");
    // Double size and shade work docked.
    app.limamp_run(Act::DoubleSize);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.boxes[0].unwrap().h, 232.0);
    app.limamp.prefs.shade[0] = true;
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.boxes[0].unwrap().h, 28.0);
}

#[test]
fn view_panels_shows_and_hides_the_docked_player() {
    let (mut app, _ctx) = quiet_app();
    assert!(!app.flag_on(super::super::menus::Flag::LimAmpPanel));
    app.limamp_run(Act::DockPanel);
    assert!(app.flag_on(super::super::menus::Flag::LimAmpPanel));
    app.limamp_run(Act::Toggle);
    assert!(!app.flag_on(super::super::menus::Flag::LimAmpPanel));
}

#[test]
fn the_box_browses_a_museum_a_page_at_a_time_and_marks_nsfw_by_the_three_way_choice() {
    let (mut app, ctx) = quiet_app();
    with_demo_museum(&mut app);
    until(&mut app, &ctx, |a| !a.limamp.museum.browse.is_empty());
    let m = &app.limamp.museum;
    assert_eq!(m.browse.len(), 40, "one page of 40");
    assert_eq!(m.count, 60);
    let (no, left) = m.shown(Nsfw::No);
    assert_eq!(no.len() + left, 40);
    assert!(left > 0 && no.iter().all(|s| !s.nsfw));
    let (only, left_only) = m.shown(Nsfw::Only);
    assert!(only.iter().all(|s| s.nsfw) && only.len() == left);
    assert_eq!(left_only, no.len());
    assert_eq!(m.shown(Nsfw::Allowed), (m.browse.clone(), 0));
    // Screenshots are fetched for what's in view only, a few at once.
    until(&mut app, &ctx, |a| a.limamp.museum.shots.values().any(|s| matches!(s, Shot::Ready(_))));
    assert!(app.limamp.museum.shots.len() < 40, "not every screenshot, only the visible rows'");
}

#[test]
fn a_search_goes_through_the_same_choice_and_use_this_skin_needs_a_real_download() {
    let (mut app, ctx) = quiet_app();
    with_demo_museum(&mut app);
    app.limamp.museum.query = "lemon".into();
    app.limamp.museum.ask_search(&ctx, "lemon".into());
    until(&mut app, &ctx, |a| !a.limamp.museum.searching);
    let (shown, left_out) = app.limamp.museum.shown(Nsfw::No);
    assert!(!shown.is_empty() && shown.iter().all(|s| s.name.to_lowercase().contains("lemon") && !s.nsfw));
    let (only, _) = app.limamp.museum.shown(Nsfw::Only);
    assert!(only.iter().all(|s| s.nsfw));
    assert_eq!(shown.len() + left_out, app.limamp.museum.found.len());
    // The demo museum has nothing to download: a clear note, and the skin is unchanged.
    let md5 = shown[0].md5.clone();
    app.limamp.museum.ask_download(&ctx, &md5);
    until(&mut app, &ctx, |a| a.limamp.museum.downloading.is_none());
    app.limamp_museum_box(&ctx);
    assert_eq!(app.limamp.prefs.skin, None);
}

#[test]
fn a_downloaded_skin_is_written_to_the_skins_folder_and_used() {
    let dir = std::env::temp_dir().join(format!("limoniter-museum-skins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut app, ctx) = quiet_app();
    with_demo_museum(&mut app);
    app.limamp.museum.folder = Some(dir.clone());
    // Send a finished download the way the thread would.
    let tx = app.limamp.museum.chan.get_or_insert_with(channel).0.clone();
    tx.send(Msg::Downloaded("a".repeat(32), Ok(("Calm-aaaaaaaa.wsz".into(), b"PKxx".to_vec())))).unwrap();
    draw(&mut app, &ctx, Vec::new());
    let path = dir.join("Calm-aaaaaaaa.wsz");
    assert!(path.exists());
    assert_eq!(app.limamp.prefs.skin.as_deref(), Some(path.to_string_lossy().as_ref()));
    assert_eq!(installed_in(Some(&dir)).len(), 1);
    assert_eq!(tail_of("Calm-aaaaaaaa"), Some("aaaaaaaa"));
    assert_eq!(tail_of("Calm"), None);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = Demo;
}

#[test]
fn an_unreachable_museum_says_so_and_still_lists_what_is_downloaded() {
    struct Down;
    impl Fetch for Down {
        fn post(&self, _: &str, _: &str, _: &str) -> Result<Vec<u8>, String> {
            Err("no network".into())
        }
        fn get(&self, _: &str, _: &str, _: usize) -> Result<Vec<u8>, String> {
            Err("no network".into())
        }
    }
    let (mut app, ctx) = quiet_app();
    app.limamp.museum.museum = Some(Museum { fetch: Arc::new(Down), cache: Cache::default() });
    app.limamp.museum.open = true;
    app.limamp.prefs.open = true;
    until(&mut app, &ctx, |a| !a.limamp.museum.error.is_empty());
    assert!(app.limamp.museum.error.contains("no network"));
    assert!(app.limamp.museum.browse.is_empty());
    let calls = app.limamp.museum.busy;
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.museum.busy, calls, "it doesn't keep asking while there's an error");
}

/// A click (press, then release a frame later) at a point of the window, with the frames after it drawn.
fn click_at(app: &mut Limoniter, ctx: &Context, at: egui::Pos2) {
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![press(true)]);
    draw(app, ctx, vec![press(false)]);
    for _ in 0..4 {
        draw(app, ctx, Vec::new());
    }
}

/// Where the dock button on the main window's title bar is on the screen.
fn dock_button_at(app: &Limoniter) -> egui::Pos2 {
    let b = app.limamp.boxes[0].expect("the main window is drawn");
    let s = b.w / 275.0;
    egui::pos2(b.x + 237.5 * s, b.y + 7.5 * s)
}

#[test]
fn the_title_bars_dock_button_docks_and_floats_and_stays_so() {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.prefs.dock, Dock::Floating);
    let at = dock_button_at(&app);
    click_at(&mut app, &ctx, at);
    assert_ne!(app.limamp.prefs.dock, Dock::Floating, "docked by the click");
    assert!(app.limamp.prefs.open, "and still open");
    // Docked, its own button floats it again, and it stays open.
    let at = dock_button_at(&app);
    click_at(&mut app, &ctx, at);
    assert_eq!(app.limamp.prefs.dock, Dock::Floating, "floated by the click");
    assert!(app.limamp.prefs.open, "and still open");
}

/// The words drawn in a frame with no input.
fn words_drawn(app: &mut Limoniter, ctx: &Context) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn a_right_click_on_limamp_opens_its_menu_with_the_skins() {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let skins = crate::i18n::tr("Dock at the left").to_string();
    assert!(!words_drawn(&mut app, &ctx).contains(&skins), "no menu before the click");
    // A part of the main window with no control on it (beside the kbps and kHz).
    let b = app.limamp.boxes[0].expect("the main window is drawn");
    let s = b.w / 275.0;
    let at = egui::pos2(b.x + 140.0 * s, b.y + 45.0 * s);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    draw(&mut app, &ctx, vec![press(true)]);
    draw(&mut app, &ctx, vec![press(false)]);
    draw(&mut app, &ctx, Vec::new());
    let words = words_drawn(&mut app, &ctx);
    assert!(words.contains(&skins) && words.contains(&crate::i18n::tr("Skin").to_string()), "the menu is open, with the Skin submenu");
}
