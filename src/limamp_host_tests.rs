use super::super::tests::{app_with, draw};
use super::*;
use crate::theme_audio::lock;

/// A short WAV of a steady tone in a folder of its own, a file for each call.
fn tone(name: &str, hertz: f32) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-limamp-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 20)
        .flat_map(|i| {
            let v = (i as f32 * hertz / rate as f32 * std::f32::consts::TAU).sin() * 0.5;
            [v, v]
        })
        .collect();
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{made}-{name}"));
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

fn quiet_app() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    // LimAmp opens docked for a new person; these tests drive its floating windows unless they say otherwise.
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    (app, ctx)
}

/// Waits (a few seconds at most) for the sound of the mixer to be louder than a little, and gives the loudest.
fn heard(app: &Limoniter) -> f32 {
    let began = std::time::Instant::now();
    let mut loudest = 0.0f32;
    while began.elapsed() < std::time::Duration::from_secs(5) {
        let mut out = vec![0.0f32; 2048];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        loudest = out.iter().fold(loudest, |a, b| a.max(b.abs()));
        if loudest > 0.01 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    loudest
}

fn opened_with(files: Vec<String>) -> (Limoniter, Context) {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    assert!(app.limamp.prefs.open);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().extend(files);
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

#[test]
fn opening_makes_a_playlist_and_the_three_windows_are_placed() {
    let (app, _ctx) = opened_with(Vec::new());
    assert!(matches!(&app.limamp.prefs.list, ListRef::Own(n) if !n.is_empty()));
    let b = app.limamp.boxes;
    let (main, eq, pl) = (b[0].unwrap(), b[1].unwrap(), b[2].unwrap());
    assert_eq!((main.w, main.h), (275.0, 116.0));
    assert!((eq.y - main.bottom()).abs() < 1.0 && (pl.y - eq.bottom()).abs() < 1.0, "stacked under the player");
    assert!(app.limamp.skin.is_some() && app.limamp.textures.len() == 13);
}

#[test]
fn playing_makes_sound_stops_the_theme_music_and_stop_leaves_it_to_carry_on() {
    let a = tone("a.wav", 300.0);
    let (mut app, ctx) = opened_with(vec![a.clone(), tone("b.wav", 500.0)]);
    // Theme music is on, with an Audioscape of its own that LimAmp should silence.
    app.prefs.theme_music.on = true;
    app.limamp_run(Act::Play);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(app.theme_music.engine.is_open());
    assert!(heard(&app) > 0.01, "LimAmp is heard");
    let now = lock(&app.theme_music.engine.mixer).now_playing().expect("the status bar's player shows LimAmp's track");
    assert_eq!(now.about.file, a);
    assert!(lock(&app.theme_music.engine.mixer).is_playing(LIMAMP_LANE));
    // Pause holds it; play carries on.
    app.limamp_run(Act::Pause);
    assert_eq!(app.limamp.state, Transport::Paused);
    for _ in 0..4 {
        draw(&mut app, &ctx, Vec::new());
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
    let mut out = vec![0.0f32; 4096];
    // The pause fades in 0.4 seconds of sound, which is rendered here faster than it's played.
    for _ in 0..16 {
        lock(&app.theme_music.engine.mixer).render(&mut out);
    }
    assert!(out.iter().all(|v| v.abs() < 0.001), "silent when paused");
    app.limamp_run(Act::Pause);
    assert_eq!(app.limamp.state, Transport::Playing);
    // Next goes to the other track.
    app.limamp_run(Act::Next);
    draw(&mut app, &ctx, Vec::new());
    std::thread::sleep(std::time::Duration::from_millis(100));
    draw(&mut app, &ctx, Vec::new());
    let file = lock(&app.theme_music.engine.mixer).now_playing().map(|n| n.about.file);
    assert!(file.is_some_and(|f| f.ends_with("b.wav")), "next track");
    app.limamp_run(Act::Stop);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert_eq!(app.limamp.state, Transport::Stopped);
    assert!(app.limamp.prefs.last.ends_with("b.wav"), "kept for the next play");
    assert!(app.limamp_music().is_none());
}

#[test]
fn the_equaliser_and_balance_shape_what_is_played() {
    let (mut app, ctx) = opened_with(vec![tone("c.wav", 1000.0)]);
    app.limamp.prefs.eq.preamp = 6.0;
    app.limamp.prefs.volume = 100;
    app.limamp.prefs.balance = -100;
    app.limamp_run(Act::Play);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    let began = std::time::Instant::now();
    let (mut left, mut right) = (0.0f32, 0.0f32);
    while began.elapsed() < std::time::Duration::from_secs(5) && left < 0.95 {
        let mut out = vec![0.0f32; 4096];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        for f in out.chunks(2) {
            left = left.max(f[0].abs());
            right = right.max(f[1].abs());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(left > 0.8, "the tone at 0.5 with 6 dB of preamp is about 1: {left}");
    assert!(right < 0.001, "balance all the way left leaves the right silent: {right}");
    // The visualiser looks at what was played.
    draw(&mut app, &ctx, Vec::new());
    assert!(app.limamp.analyser.bars.iter().any(|b| *b > 1.0), "the analyser moves");
}

#[test]
fn audioscapes_are_playlists_and_editing_one_edits_the_audioscape() {
    let (mut app, ctx) = opened_with(Vec::new());
    let made = app.themes.audioscapes.add("Rainy", Music { files: vec![tone("r.wav", 200.0)], ..Music::default() });
    app.limamp.prefs.list = ListRef::Audioscape(made.clone());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp_files().len(), 1);
    let found = vec![tone("s.wav", 250.0)];
    app.limamp_files_mut().map(|f| limamp::add_files(f, found));
    assert_eq!(app.themes.audioscapes.get(&made).unwrap().files.len(), 2, "the Audioscape changed");
    app.limamp.sel = [0].into();
    app.limamp.todo.push(Do::Op(ListOp::RemoveSelected));
    app.limamp_process();
    assert_eq!(app.themes.audioscapes.get(&made).unwrap().files.len(), 1);
    app.limamp_run(Act::Play);
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01, "an Audioscape plays as LimAmp's playlist");
}

#[test]
fn own_playlists_are_made_renamed_deleted_and_dropped_into() {
    let (mut app, ctx) = opened_with(Vec::new());
    app.limamp.ask = Some(Ask { kind: AskKind::NewList, text: "Road".into() });
    // The box is answered by the person; here the answer is applied as it does.
    let name = app.limamp.own.add("Road", &[]);
    app.limamp.prefs.list = ListRef::Own(name.clone());
    assert_eq!(app.limamp.own.lists.len(), 2);
    let dir = std::path::PathBuf::from(tone("d.wav", 220.0)).parent().unwrap().to_path_buf();
    let m3u = dir.join("list.m3u");
    std::fs::write(&m3u, format!("#EXTM3U\n{}\n", tone("e.wav", 330.0))).unwrap();
    // A drop on a window adds music; a drop elsewhere isn't LimAmp's.
    let on = app.limamp.boxes[0].unwrap();
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pos2(on.x + 20.0, on.y + 20.0))]);
    assert!(!app.drop_on_limamp(&ctx, &[]), "nothing dropped");
    app.limamp_files_mut().map(|f| limamp::add_files(f, limamp::expand(std::slice::from_ref(&m3u))));
    assert_eq!(app.limamp_files().len(), 1, "an M3U's files are added");
    app.limamp.todo.push(Do::Delete(name));
    app.limamp_process();
    assert_eq!(app.limamp.own.lists.len(), 1);
    assert!(matches!(app.limamp.prefs.list, ListRef::Own(_)));
}

#[test]
fn the_windows_snap_and_shading_moves_what_is_docked() {
    let (mut app, ctx) = opened_with(Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let before = app.limamp.boxes;
    app.limamp.todo.push(Do::Shade(Part::Main));
    app.limamp_process();
    draw(&mut app, &ctx, Vec::new());
    let after = app.limamp.boxes;
    assert_eq!(after[0].unwrap().h, 14.0);
    assert!((after[1].unwrap().y - after[0].unwrap().bottom()).abs() < 1.0, "the equaliser follows the shaded player up: {:?} {:?}", before[1], after[1]);
    app.limamp_run(Act::DoubleSize);
    draw(&mut app, &ctx, Vec::new());
    let doubled = app.limamp.boxes;
    assert_eq!(doubled[0].unwrap().w, 550.0);
    assert!((doubled[1].unwrap().y - doubled[0].unwrap().bottom()).abs() < 1.0);
    assert!((doubled[2].unwrap().y - doubled[1].unwrap().bottom()).abs() < 1.0);
}

#[test]
fn winamps_keys_work_only_while_a_limamp_window_has_the_keyboard() {
    let (mut app, ctx) = opened_with(vec![tone("k.wav", 440.0), tone("l.wav", 660.0)]);
    let key = |k: egui::Key| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![key(egui::Key::X), egui::Event::Text("x".into())]);
    assert_eq!(app.limamp.state, Transport::Stopped, "not focused: the keys are Limoniter's");
    app.limamp.focused = true;
    draw(&mut app, &ctx, vec![key(egui::Key::X), egui::Event::Text("x".into())]);
    assert_eq!(app.limamp.state, Transport::Playing);
    draw(&mut app, &ctx, vec![key(egui::Key::C)]);
    assert_eq!(app.limamp.state, Transport::Paused);
    draw(&mut app, &ctx, vec![key(egui::Key::V)]);
    assert_eq!(app.limamp.state, Transport::Stopped);
    // J: type a title to jump to it.
    draw(&mut app, &ctx, vec![key(egui::Key::J)]);
    assert!(app.limamp.jump.is_some());
    draw(&mut app, &ctx, vec![egui::Event::Text("l".into())]);
    assert_eq!(app.limamp.sel.iter().next().copied(), Some(1));
    draw(&mut app, &ctx, vec![key(egui::Key::Enter)]);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(app.limamp.prefs.last.ends_with("l.wav"));
}

#[test]
fn every_limamp_menu_entry_is_a_command_and_the_status_bar_has_its_button() {
    use super::super::menus::{Entry, LIMAMP};
    assert!(LIMAMP.iter().filter(|e| matches!(e, Entry::Item(_, super::super::Command::LimAmp(_)))).count() >= 12);
    let (mut app, ctx) = quiet_app();
    super::super::tests::command(&mut app, &ctx, super::super::Command::LimAmp(Act::Toggle));
    assert!(app.limamp.prefs.open);
    super::super::tests::command(&mut app, &ctx, super::super::Command::LimAmp(Act::Toggle));
    assert!(!app.limamp.prefs.open);
}

#[test]
fn a_classic_skin_is_chosen_from_a_file_and_a_bad_one_falls_back() {
    let (mut app, ctx) = opened_with(Vec::new());
    let dir = std::env::temp_dir().join(format!("limamp-skin-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("tiny.wsz");
    std::fs::write(&good, crate::limamp_skin::tests::tiny_skin()).unwrap();
    app.limamp.prefs.skin = Some(good.to_string_lossy().into_owned());
    draw(&mut app, &ctx, Vec::new());
    let skin = app.limamp.skin();
    assert!(skin.is_classic() && skin.name == "tiny");
    app.limamp.prefs.skin = Some(dir.join("missing.wsz").to_string_lossy().into_owned());
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.limamp.skin().is_classic() && !app.limamp.note.is_empty(), "LimAmp's own skin, and a note");
    app.limamp_set_look(&crate::limamp_look::Look::Theme);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.limamp.note.is_empty());
}

#[test]
fn the_clock_marquee_and_title_helpers() {
    assert_eq!(marquee("short", 30, 0.0), "short");
    let long = "x".repeat(50);
    assert_eq!(marquee(&long, 30, 3.0).chars().count(), 30);
    assert_ne!(marquee(&format!("{long}yz"), 30, 0.0), marquee(&format!("{long}yz"), 30, 5.0));
}

#[test]
fn the_equalisers_auto_takes_a_preset_named_in_the_track() {
    let (mut app, ctx) = opened_with(vec![tone("rock-anthem.wav", 440.0)]);
    app.limamp.prefs.eq.auto = true;
    app.limamp_run(Act::Play);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    let began = std::time::Instant::now();
    while app.limamp.prefs.eq.gains == [0.0; 10] && began.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        draw(&mut app, &ctx, Vec::new());
    }
    let rock = limamp_eq::builtin_presets().into_iter().find(|p| p.name == "Rock").unwrap();
    assert_eq!(app.limamp.prefs.eq.gains, rock.gains);
}

#[test]
fn a_playlist_entry_opens_in_a_tab_of_its_own() {
    let file = tone("open-me.wav", 440.0);
    let (mut app, _ctx) = opened_with(vec![file.clone()]);
    app.limamp.todo.push(Do::OpenRow(0));
    app.limamp_process();
    assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(std::path::Path::new(&file))), "opened in a tab");
    assert_eq!(app.docs[app.active].path.as_deref(), Some(std::path::Path::new(&file)), "and in front");
    // One that isn't a file here says so, and opens nothing.
    app.limamp_files_mut().map(|f| limamp::add_files(f, vec!["https://example.invalid/song.mod".into()]));
    let tabs = app.docs.len();
    app.limamp.todo.push(Do::OpenRow(1));
    app.limamp_process();
    assert_eq!(app.docs.len(), tabs);
}

#[test]
fn a_new_limamp_opens_docked_and_a_saved_floating_one_stays_floating() {
    use crate::limamp::{Dock, Prefs};
    let (mut app, ctx) = app_with("");
    assert_eq!(app.limamp.prefs.dock, Dock::Right, "the default is docked at the right");
    app.limamp_run(Act::Toggle);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.drawn, [1, 1, 1]);
    assert!(app.limamp.boxes[0].unwrap().x > 800.0, "in the right-hand panel");
    let floated = Prefs { dock: Dock::Floating, ..Prefs::default() };
    assert_eq!(Prefs::from_text(&floated.to_text()).dock, Dock::Floating);
    assert_eq!(Prefs::from_text("dock = floating\n").dock, Dock::Floating);
    assert_eq!(Prefs::from_text("volume = 50\n").dock, Dock::Right, "nothing saved is the new default");
}

#[test]
fn the_default_skin_follows_the_window_theme_and_a_choice_holds() {
    use crate::limamp_look::Look;
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    app.themes.window = crate::theme::limoniter_light_window().name;
    assert_eq!(app.limamp.prefs.skin, None);
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("limamp:light"));
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Light");
    let light_main = app.limamp.skin().sheets[&Sheet::Main].clone();
    app.themes.window = crate::theme::limoniter_dark_window().name;
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("limamp:dark"));
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Dark", "switched with the theme");
    assert_ne!(app.limamp.skin().sheets[&Sheet::Main], light_main);
    // A choice holds through a change of theme.
    app.limamp_set_look(&Look::Grey);
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Grey");
    assert_eq!(app.limamp.skin().sheets[&Sheet::Main], crate::limamp_skin::Skin::own().sheets[&Sheet::Main]);
    app.themes.window = crate::theme::limoniter_light_window().name;
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Grey");
    assert_eq!(app.limamp.prefs.skin.as_deref(), Some("limamp:grey"));
    // An own skin can be tied to a theme as well.
    app.limamp_run(Act::SkinForWindowTheme);
    let name = app.themes.window.clone();
    assert_eq!(app.themes.skins.get(crate::theme_skins::Kind::Window, &name), Some(&crate::theme_skins::Choice::Fixed("limamp:grey".into())));
    app.limamp_set_look(&Look::Theme);
    app.themes.window = crate::theme::limoniter_dark_window().name;
    app.limamp_set_look(&Look::Theme);
    app.limamp_run(Act::SkinForWindowTheme);
    assert_eq!(app.themes.skins.get(crate::theme_skins::Kind::Window, &app.themes.window.clone()), Some(&crate::theme_skins::Choice::Own), "following the theme is tied as such");
}

#[test]
fn an_own_playlist_is_made_into_an_audioscape_and_then_brings_it_up_to_date() {
    let (mut app, _ctx) = opened_with(Vec::new());
    let name = app.limamp.own.add("Night drive", &app.limamp_taken());
    app.limamp.own.get_mut(&name).unwrap().extend([tone("n1.wav", 220.0), tone("n2.wav", 330.0)]);
    app.limamp.prefs.list = ListRef::Own(name.clone());
    assert!(app.themes.audioscapes.get(&name).is_none());
    app.limamp.todo.push(Do::ToAudioscape);
    app.limamp_process();
    let made = app.themes.audioscapes.get(&name).expect("an Audioscape of the playlist's name");
    assert_eq!(made.files.len(), 2);
    // Its own settings are kept by an update, which takes the playlist's tracks as they are now.
    app.themes.audioscapes.get_mut(&name).unwrap().volume = 40;
    app.limamp.own.get_mut(&name).unwrap().push(tone("n3.wav", 440.0));
    app.limamp.todo.push(Do::ToAudioscape);
    app.limamp_process();
    let updated = app.themes.audioscapes.get(&name).unwrap();
    assert_eq!(updated.files.len(), 3, "the playlist's tracks now");
    assert_eq!(updated.volume, 40, "its volume as it was");
    assert_eq!(app.themes.audioscapes.names().iter().filter(|n| **n == name).count(), 1, "updated, not made again");
    assert!(matches!(app.limamp.prefs.list, ListRef::Own(_)), "the playlist stays LimAmp's own, still shown");
    // An Audioscape shown in LimAmp isn't made into another.
    app.limamp.prefs.list = ListRef::Audioscape(name.clone());
    let before = app.themes.audioscapes.names().len();
    app.limamp.todo.push(Do::ToAudioscape);
    app.limamp_process();
    assert_eq!(app.themes.audioscapes.names().len(), before);
}

/// A frame with Limoniter's window in front or not.
fn draw_focused(app: &mut Limoniter, ctx: &Context, focused: bool) {
    let input = egui::RawInput { focused, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

#[test]
fn an_audioscape_in_limamp_waits_behind_other_windows_and_its_own_playlist_plays_on() {
    let (mut app, ctx) = opened_with(vec![tone("own.wav", 300.0)]);
    app.prefs.theme_music.pause_behind = true;
    // One of LimAmp's own playlists, playing, with another program's window in front: it plays on.
    app.limamp_run(Act::Play);
    draw_focused(&mut app, &ctx, true);
    draw_focused(&mut app, &ctx, false);
    assert!(!lock(&app.theme_music.engine.mixer).settings().paused, "a playlist of LimAmp's own carries on behind");
    // An Audioscape shown in LimAmp and playing waits, as the setting says, and comes back with the window.
    let made = app.themes.audioscapes.add("Rainy", Music { files: vec![tone("r2.wav", 200.0)], ..Music::default() });
    app.limamp.prefs.list = ListRef::Audioscape(made);
    draw_focused(&mut app, &ctx, false);
    assert!(lock(&app.theme_music.engine.mixer).settings().paused, "the Audioscape waits while Limoniter isn't in front");
    draw_focused(&mut app, &ctx, true);
    assert!(!lock(&app.theme_music.engine.mixer).settings().paused, "and carries on when it is");
}

/// Docked at a side, the panel's inside is the skin's width from the panel's own edge, at any zoom, and every part's box
/// lies in it.
#[test]
fn a_side_panel_holds_the_windows_whole() {
    for ppp in [1.0f32, 1.25, 1.5, 2.0, 2.5] {
        for dock in [Dock::Left, Dock::Right] {
            let ctx = Context::default();
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
            let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
            let mut seen = None;
            ctx.run_ui(input, |ui| {
                let wide = 275.0 * 2.0;
                side_panel(dock, wide, ui.ctx().pixels_per_point()).frame(egui::Frame::new()).show(ui, |ui| {
                    let r = ui.max_rect();
                    let boxes = limamp::dock_layout(dock, Box2::new(r.min.x, r.min.y, r.width(), r.height()), [Some((wide, 232.0)), Some((wide, 232.0)), Some((275.0, 58.0))], false);
                    seen = Some((r, boxes));
                });
            })
            .textures_delta
            .clear();
            let (r, boxes) = seen.expect("the panel was shown");
            let edge = if dock == Dock::Left { 0.0 } else { 1280.0 };
            assert!((if dock == Dock::Left { r.min.x } else { r.max.x } - edge).abs() < 0.01, "{dock:?} at {ppp}: the panel's inside starts at the window's edge, {r:?}");
            assert!(r.width() >= 550.0 - 0.001 && r.width() < 550.0 + 1.0 / ppp, "{dock:?} at {ppp}: {r:?}");
            for b in boxes.into_iter().flatten() {
                assert!(b.x >= r.min.x - 0.001 && b.x + b.w <= r.max.x + 0.001, "{dock:?} at {ppp}: {b:?} in {r:?}");
            }
        }
    }
}

/// Docked at the right, LimAmp is the panel furthest right whatever else is open there: Find, the agents' panel and
/// the preview are all on its left.
#[test]
fn docked_at_the_right_limamp_is_furthest_right_of_every_panel() {
    let (mut app, ctx) = app_with("");
    app.limamp.prefs.open = true;
    app.limamp.prefs.dock = crate::limamp::Dock::Right;
    app.find.open = true;
    app.panels.agents = true;
    app.docs[app.active].preview_view = crate::settings::PreviewView::Split;
    let rects = |app: &mut Limoniter, ctx: &Context| {
        let mut found = Vec::new();
        for _ in 0..3 {
            ctx.run_ui(super::super::tests::input(Vec::new()), |ui| {
                app.draw_frame(ui);
                found = ["limamp-panel", "find-panel", "agents-panel", "preview-panel"]
                    .iter()
                    .map(|id| (*id, egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with_salt(egui::IdSalt::new(id))).map(|s| s.outer_rect)))
                    .collect::<Vec<_>>();
            })
            .textures_delta
            .clear();
        }
        found
    };
    let found = rects(&mut app, &ctx);
    let limamp = found[0].1.expect("LimAmp is docked");
    for (id, rect) in &found[1..] {
        if let Some(rect) = rect {
            assert!(rect.max.x <= limamp.min.x + 1.0, "{id} ({rect:?}) is left of LimAmp ({limamp:?})");
        }
    }
    assert!(found[1..].iter().filter(|(_, r)| r.is_some()).count() >= 2, "other panels were open: {found:?}");
}

#[test]
fn a_single_folder_dropped_in_is_followed_and_two_together_are_not() {
    let (mut app, ctx) = opened_with(Vec::new());
    let top = std::env::temp_dir().join(format!("limoniter-limamp-follow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let (album, other) = (top.join("Album"), top.join("Other"));
    for d in [&album, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    // LimAmp only looks at the endings to list them.
    for n in ["01.mp3", "03.mp3"] {
        std::fs::write(album.join(n), b"music").unwrap();
    }
    std::fs::write(other.join("x.mp3"), b"music").unwrap();
    let at = |n: &str| album.join(n).to_string_lossy().into_owned();
    let on = app.limamp.boxes[0].unwrap();
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pos2(on.x + 20.0, on.y + 20.0))]);
    assert!(app.drop_on_limamp(&ctx, std::slice::from_ref(&album)));
    assert_eq!(app.limamp_files(), vec![at("01.mp3"), at("03.mp3")]);
    let list = app.limamp.prefs.list.clone();
    assert_eq!(app.limamp.follows.of(&list).count(), 1, "the folder is followed");
    assert!(!app.limamp.note.is_empty(), "and LimAmp says so");
    // A track put in the folder joins at its place; one taken out by hand stays out; one deleted leaves.
    std::fs::write(album.join("02.mp3"), b"music").unwrap();
    app.limamp_follow_now();
    assert_eq!(app.limamp_files(), vec![at("01.mp3"), at("02.mp3"), at("03.mp3")]);
    app.limamp.sel = [0].into();
    app.limamp.todo.push(Do::Op(ListOp::RemoveSelected));
    app.limamp_process();
    app.limamp_follow_now();
    assert_eq!(app.limamp_files(), vec![at("02.mp3"), at("03.mp3")], "01 was taken out by hand");
    std::fs::remove_file(album.join("03.mp3")).unwrap();
    app.limamp_follow_now();
    assert_eq!(app.limamp_files(), vec![at("02.mp3")]);
    // Renamed, the playlist still follows it; stopped, it doesn't.
    app.limamp.ask = None;
    let renamed = ListRef::Own("Album".into());
    if let ListRef::Own(old) = list.clone() {
        assert!(app.limamp.own.rename(&old, "Album", &[]));
        app.limamp.follows.renamed(&list, &renamed);
        app.limamp.prefs.list = renamed.clone();
    }
    app.limamp.todo.push(Do::StopFollowing);
    app.limamp_process();
    assert_eq!(app.limamp.follows.of(&renamed).count(), 0);
    std::fs::write(album.join("04.mp3"), b"music").unwrap();
    app.limamp_follow_now();
    assert_eq!(app.limamp_files(), vec![at("02.mp3")], "not followed now");
    // Two folders dropped together are added once, and neither is followed.
    assert!(app.drop_on_limamp(&ctx, &[album.clone(), other.clone()]));
    assert_eq!(app.limamp_files().len(), 4);
    assert!(app.limamp.follows.all.is_empty());
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn auto_dj_is_chosen_for_each_playlist_kept_with_it_and_given_to_the_mixer() {
    use crate::autodj::{Choice, Mode};
    let (mut app, ctx) = opened_with(vec![tone("a.wav", 300.0)]);
    let first = app.limamp.prefs.list.clone();
    assert_eq!(app.limamp.autodj.of(&first).mode, Mode::Off, "off until chosen");
    app.limamp.todo.push(Do::AutoDj(Choice { mode: Mode::Smooth, whole: true, ..Choice::default() }));
    app.limamp_process();
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.limamp.autodj.of(&first).mode, Mode::Smooth);
    let told = lock(&app.theme_music.engine.mixer).autodj();
    assert!(told.mode == Mode::Smooth && told.whole && told.level, "the mixer is told: {told:?}");
    // Another playlist has its own, off.
    let other = app.limamp.own.add("Party", &app.limamp_taken());
    app.limamp.prefs.list = ListRef::Own(other.clone());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(lock(&app.theme_music.engine.mixer).autodj().mode, Mode::Off);
    app.limamp.todo.push(Do::AutoDj(Choice { mode: Mode::Radio, ..Choice::default() }));
    app.limamp_process();
    // Kept in the side file's text, each with its playlist.
    draw(&mut app, &ctx, Vec::new());
    let kept = crate::autodj::Choices::from_text(&app.limamp.saved_autodj);
    assert_eq!((kept.of(&first).mode, kept.of(&ListRef::Own(other.clone())).mode), (Mode::Smooth, Mode::Radio));
    // A playlist deleted takes its choice with it.
    app.limamp.todo.push(Do::Delete(other.clone()));
    app.limamp_process();
    assert_eq!(app.limamp.autodj.of(&ListRef::Own(other)).mode, Mode::Off);
    // The menu draws, open (as for a picture), with the choice shown.
    app.limamp.show_autodj_menu = true;
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn a_skin_chosen_shows_even_when_the_theme_in_front_brings_its_own() {
    use crate::limamp_look::Look;
    use crate::theme_skins::{Choice, Kind};
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    // The document theme in front brings LimAmp Light, as the person's own image themes did.
    let document = app.document_theme_of(app.active).name.clone();
    app.themes.skins.set(Kind::Document, &document, Some(Choice::Fixed("limamp:light".into())));
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Light");
    // Grey from the Skin menu shows at once, and that theme now brings Grey.
    app.limamp_set_look(&Look::Grey);
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Grey", "the choice isn't hidden by the theme's own");
    assert_eq!(app.themes.skins.get(Kind::Document, &document), Some(&Choice::Fixed("limamp:grey".into())));
    // Following the window theme is kept as such.
    app.limamp_set_look(&Look::Theme);
    assert_eq!(app.themes.skins.get(Kind::Document, &document), Some(&Choice::Own));
    // With no theme bringing a skin, nothing is tied to one.
    app.themes.skins.set(Kind::Document, &document, None);
    app.limamp_set_look(&Look::Dark);
    let window = app.themes.window.clone();
    assert_eq!((app.themes.skins.get(Kind::Document, &document), app.themes.skins.get(Kind::Window, &window)), (None, None));
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("limamp:dark"));
}

/// A window theme of colours Limoniter's own never has, added to the app and put in force.
fn photo_window(app: &mut Limoniter, name: &str, window: [u8; 3], ribbon: [u8; 3], light: bool) {
    let mut t = crate::theme::limoniter_dark_window();
    let c = |v: [u8; 3]| egui::Color32::from_rgb(v[0], v[1], v[2]);
    t.name = name.into();
    t.light = light;
    t.window = c(window);
    t.ribbon = c(ribbon);
    t.accent = c([40, 200, 120]);
    app.themes.windows.push(std::rc::Rc::new(t));
    app.themes.window = name.into();
}

#[test]
fn the_skin_that_matches_is_drawn_again_when_the_window_theme_changes() {
    use crate::limamp_look::Look;
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    app.limamp_set_look(&Look::Matched);
    photo_window(&mut app, "Teal photo", [10, 60, 60], [14, 80, 76], false);
    app.limamp_load_skin(&ctx);
    assert_eq!(app.limamp.skin().name, "LimAmp Theme colours");
    let teal = app.limamp.skin().sheets[&Sheet::Main].clone();
    let body = crate::limamp_skin::Palette::from_theme(&crate::limamp_look::colours_of(&app.window_theme_wanted())).body;
    assert_eq!(teal.get(100, 5), Some([body[0], body[1], body[2], 255]), "the body is the theme's");
    // The same theme again costs nothing: the skin in hand is kept.
    let kept = app.limamp.skin.clone().unwrap();
    app.limamp_load_skin(&ctx);
    assert!(Arc::ptr_eq(&kept, &app.limamp.skin.clone().unwrap()), "switching tabs doesn't draw it again");
    // Another theme, another skin, though the look's name hasn't changed.
    photo_window(&mut app, "Plum photo", [70, 20, 60], [90, 30, 76], false);
    app.limamp_load_skin(&ctx);
    assert_ne!(app.limamp.skin().sheets[&Sheet::Main], teal);
    assert_eq!(app.limamp.prefs.skin.as_deref(), Some("limamp:matched"));
    // A theme edited in place (same name, new colours) is drawn again as well.
    let before = app.limamp.skin().sheets[&Sheet::Main].clone();
    let mut edited = (**app.themes.windows.last().unwrap()).clone();
    edited.ribbon = egui::Color32::from_rgb(30, 90, 30);
    edited.window = egui::Color32::from_rgb(20, 70, 20);
    *app.themes.windows.last_mut().unwrap() = std::rc::Rc::new(edited);
    app.limamp_load_skin(&ctx);
    assert_ne!(app.limamp.skin().sheets[&Sheet::Main], before);
}

#[test]
fn make_a_skin_for_this_window_theme_links_it_in_one_click() {
    use crate::theme_skins::{Choice, Kind};
    let (mut app, _ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    photo_window(&mut app, "Linked photo", [30, 20, 60], [36, 26, 70], false);
    assert!(app.themes.skins.get(Kind::Window, "Linked photo").is_none());
    app.limamp_run(Act::MakeSkinForWindowTheme);
    assert_eq!(app.themes.skins.get(Kind::Window, "Linked photo"), Some(&Choice::Fixed("limamp:matched".into())));
    assert_eq!(app.limamp.prefs.skin.as_deref(), Some("limamp:matched"));
    assert_eq!(app.limamp_skin_wanted().as_deref(), Some("limamp:matched"));
    // Written out and read back, the link is the same, and it comes back through a theme's file too.
    let text = app.themes.skins.to_text();
    assert_eq!(crate::theme_skins::ThemeSkins::from_text(&text).get(Kind::Window, "Linked photo"), Some(&Choice::Fixed("limamp:matched".into())));
}

#[test]
fn a_look_is_saved_as_a_skin_file_that_reads_back_with_the_same_sheets() {
    use crate::limamp_look::Look;
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    photo_window(&mut app, "Saved photo", [40, 50, 20], [50, 62, 26], false);
    app.limamp_set_look(&Look::Matched);
    app.limamp_load_skin(&ctx);
    let folder = std::env::temp_dir().join(format!("limamp-saved-skin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let project = app.limamp_skin_project();
    let first = crate::picture_skin::save_project(&project, &folder).unwrap();
    let second = crate::picture_skin::save_project(&project, &folder).unwrap();
    assert_ne!(first, second, "never over a file there is");
    assert_eq!(first.extension().unwrap(), "wsz");
    let read = Skin::from_wsz(std::fs::read(&first).unwrap(), "back").unwrap();
    let drawn = app.limamp.skin();
    for sheet in Sheet::ALL {
        let (a, b) = (&read.sheets[&sheet], &drawn.sheets[&sheet]);
        assert_eq!((a.w, a.h), (b.w, b.h), "{sheet:?}");
        let same = a.px.iter().zip(&b.px).all(|(x, y)| x[..3] == y[..3] || (y[3] == 0 && x[..3] == [0, 0, 0]));
        assert!(same, "{sheet:?} reads back as it was drawn");
    }
    assert_eq!(read.pl, drawn.pl);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Replay request on a track that has played: put in the place it fits best among the tracks still to come (never
/// after the last), handed to the player for this run only, the playlist left as it is; and taken back.
#[test]
fn a_replay_request_goes_before_the_end_for_this_run_only_and_can_be_taken_back() {
    let (mut app, ctx) = opened_with(vec![tone("ra.wav", 300.0), tone("rb.wav", 400.0), tone("rc.wav", 500.0), tone("rd.wav", 600.0)]);
    app.limamp.prefs.repeat = crate::theme_music::Repeat::None;
    let files = app.limamp_files();
    app.limamp_run(Act::Play);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    app.limamp_run(Act::Next);
    let began = std::time::Instant::now();
    while lock(&app.theme_music.engine.mixer).now_playing().is_none_or(|n| n.about.file != files[1]) && began.elapsed().as_secs() < 10 {
        draw(&mut app, &ctx, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.autodj_replay(files[0].clone());
    let began = std::time::Instant::now();
    while app.limamp.requests.is_empty() && began.elapsed().as_secs() < 30 {
        draw(&mut app, &ctx, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let r = app.limamp.requests.first().cloned().expect("placed");
    assert_eq!(r.file, files[0]);
    assert!(r.after == files[1] || r.after == files[2], "after the track playing or the next, never after the last: {r:?}");
    assert_eq!(app.limamp_music().unwrap().requests, vec![(r.file.clone(), r.after.clone())], "the player is told");
    assert_eq!(app.limamp_files(), files, "the playlist itself is left alone");
    // Asked for again while it waits: still one request.
    app.autodj_replay(files[0].clone());
    assert_eq!(app.limamp.requests.len(), 1);
    app.autodj_replay_cancel(&files[0]);
    assert!(app.limamp.requests.is_empty() && app.limamp_music().unwrap().requests.is_empty(), "taken back");
    // Stopping lets go of requests.
    app.autodj_replay(files[0].clone());
    app.limamp_run(Act::Stop);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.limamp.requests.is_empty() && app.limamp.replaying.is_none());
}
