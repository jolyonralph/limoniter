use super::super::tests::{app_with, draw};
use super::*;
use crate::theme_music::Music;
use super::super::Command;

/// A short WAV of a steady tone, written to a folder of its own.
fn tone(name: &str, hertz: f32) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-theme-music-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 20)
        .flat_map(|i| {
            let v = (i as f32 * hertz / rate as f32 * std::f32::consts::TAU).sin() * 0.5;
            [v, v]
        })
        .collect();
    // A file of its own each time: tests running at once that wrote the same name could read one half-written.
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{made}-{name}"));
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

/// A copy of the first document theme under a new name, linked to an Audioscape of the same name that holds the music.
fn theme_with(app: &mut Limoniter, name: &str, music: Option<Music>) {
    let mut theme = (*app.themes.documents[0]).clone();
    theme.name = name.to_string();
    app.themes.documents.push(Rc::new(theme));
    if let Some(music) = music {
        let made = app.themes.audioscapes.add(name, music);
        app.themes.audioscapes.link(name, &made);
    }
}

fn quiet_app() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    // Other tests running at the same time make sound through the speaker module, which would duck these.
    app.prefs.theme_music.duck = false;
    (app, ctx)
}

/// Waits (for up to a few seconds) for a theme's thread to have made some sound, and gives the loudest of it.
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

#[test]
fn theme_music_is_off_until_chosen_and_nothing_runs() {
    let (mut app, ctx) = quiet_app();
    assert!(!app.prefs.theme_music.on);
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("rain.wav", 300.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.theme_music.engine.is_open(), "no speakers opened");
    assert!(lock(&app.theme_music.engine.mixer).is_idle(), "nothing decoding");
}

#[test]
fn the_music_of_the_theme_in_front_plays_and_a_theme_without_any_lets_it_go() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.fade_tenths = 5;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("rain.wav", 300.0)], ..Music::default() }));
    theme_with(&mut app, "Plain", None);
    theme_with(&mut app, "Empty", Some(Music::default()));
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.engine.is_open());
    assert!(heard(&app) > 0.01, "the tone is mixed");
    assert_eq!(lock(&app.theme_music.engine.mixer).decoding(), 1);
    for name in ["Plain", "Empty"] {
        app.doc().theme_override = Some(name.into());
        draw(&mut app, &ctx, Vec::new());
        // Half a second of fading out, rendered.
        let mut out = vec![0.0f32; 44_100 * 2];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        draw(&mut app, &ctx, Vec::new());
        assert!(!app.theme_music.engine.is_open(), "{name}: with no music, the speakers are let go of");
        assert!(lock(&app.theme_music.engine.mixer).is_idle());
        app.doc().theme_override = Some("Rainy".into());
        draw(&mut app, &ctx, Vec::new());
        assert!(app.theme_music.engine.is_open());
    }
}

#[test]
fn switching_themes_crossfades_and_each_remembers_where_it_was() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.fade_tenths = 10;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("rain.wav", 300.0)], ..Music::default() }));
    theme_with(&mut app, "Windy", Some(Music { files: vec![tone("wind.wav", 500.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01);
    app.doc().theme_override = Some("Windy".into());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(lock(&app.theme_music.engine.mixer).decoding(), 2, "both at once while they cross");
    // More than the fade's length is played out.
    let mut out = vec![0.0f32; 44_100 * 2 * 2];
    lock(&app.theme_music.engine.mixer).render(&mut out);
    assert_eq!(lock(&app.theme_music.engine.mixer).decoding(), 1, "the old one has gone");
    let places = lock(&app.theme_music.engine.mixer).places();
    assert!(places["Rainy"].file.ends_with("rain.wav"), "Rainy's place is kept: {places:?}");
    assert!(places.contains_key("Windy"));
}

#[test]
fn a_theme_whose_files_are_all_missing_is_silent_without_trouble() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    theme_with(&mut app, "Gone", Some(Music { files: vec!["/nowhere/at/all.mp3".into()], ..Music::default() }));
    app.doc().theme_override = Some("Gone".into());
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert_eq!(app.theme_music.skipped(), ["/nowhere/at/all.mp3"]);
    assert!(lock(&app.theme_music.engine.mixer).now_playing().is_none());
}

#[test]
fn the_commands_pause_skip_and_turn_off() {
    let (mut app, _ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.theme_music_run(Act::Pause);
    assert!(app.theme_music.paused);
    app.theme_music_run(Act::Pause);
    assert!(!app.theme_music.paused);
    app.theme_music_run(Act::TurnOff);
    assert!(!app.prefs.theme_music.on);
    // They're in the Theme menu, so Find a command finds them.
    let labels: Vec<&str> = super::super::menus::AUDIOSCAPE.iter().filter_map(|e| if let super::super::menus::Entry::Item(label, Command::ThemeMusic(_)) = e { Some(*label) } else { None }).collect();
    assert_eq!(labels.len(), 4, "{labels:?}");
    assert!(super::super::menus::THEME.iter().any(|e| matches!(e, super::super::menus::Entry::Sub("Theme Audioscape", _))));
}

#[test]
fn a_status_bar_choice_is_done_at_the_next_frame() {
    let (mut app, ctx) = quiet_app();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(ACT_KEY), Act::Pause));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.paused);
}

#[test]
fn the_audioscape_section_adds_files_folders_and_drops_to_the_linked_audioscape() {
    let (mut app, ctx) = quiet_app();
    theme_with(&mut app, "Mine", Some(Music::default()));
    let dir = std::env::temp_dir().join(format!("limoniter-theme-music-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["two.ogg", "one.mp3", "readme.txt"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    app.open_theme_box(theme_host::ThemePage::Documents);
    if let Dialog::Themes(state) = &mut app.dialog {
        state.document = "Mine".into();
    }
    draw(&mut app, &ctx, Vec::new());
    let rect = match &app.dialog {
        Dialog::Themes(state) => state.music.rect,
        _ => None,
    };
    assert!(rect.is_some(), "the list is drawn for a theme with an Audioscape");
    // A drop with the pointer over the section goes in; anywhere else it doesn't.
    let at = rect.unwrap().center();
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    assert!(app.drop_on_theme_music(&ctx, std::slice::from_ref(&dir)));
    let music = app.themes.audioscapes.get("Mine").unwrap().clone();
    let names: Vec<String> = music.files.iter().map(|f| file_name(f)).collect();
    assert_eq!(names, ["one.mp3", "two.ogg"], "a folder's music files, sorted by name");
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn a_built_in_theme_can_be_linked_and_a_theme_with_no_link_takes_no_drop() {
    let (mut app, ctx) = quiet_app();
    app.open_theme_box(theme_host::ThemePage::Documents);
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.drop_on_theme_music(&ctx, &[PathBuf::from("/x/a.mp3")]), "no list is shown over a theme with no Audioscape");
    let built_in = app.themes.documents[0].name.clone();
    assert!(app.themes.is_built_in_document(&built_in));
    let made = app.themes.audioscapes.add(&built_in, Music { files: vec![tone("built.wav", 300.0)], ..Music::default() });
    app.themes.audioscapes.link(&built_in, &made);
    app.prefs.theme_music.on = true;
    app.doc().theme_override = Some(built_in);
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01, "a theme that comes with Limoniter plays its Audioscape without being copied");
}

#[test]
fn two_themes_linked_to_one_audioscape_keep_playing_without_a_restart() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.fade_tenths = 10;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("shared.wav", 300.0)], ..Music::default() }));
    theme_with(&mut app, "Stormy", None);
    app.themes.audioscapes.link("Stormy", "Rainy");
    assert_eq!(app.themes.audioscapes.used_by("Rainy"), 2);
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01);
    app.doc().theme_override = Some("Stormy".into());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(lock(&app.theme_music.engine.mixer).decoding(), 1, "no second copy to crossfade to");
    let places = lock(&app.theme_music.engine.mixer).places();
    assert_eq!(places.keys().collect::<Vec<_>>(), ["Rainy"], "kept by the Audioscape's name, not the theme's: {places:?}");
    // Unlinked, the second theme lets the music go.
    app.themes.audioscapes.unlink("Stormy");
    draw(&mut app, &ctx, Vec::new());
    let mut out = vec![0.0f32; 44_100 * 2 * 2];
    lock(&app.theme_music.engine.mixer).render(&mut out);
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.theme_music.engine.is_open());
}

#[test]
fn music_in_a_saved_theme_becomes_a_linked_audioscape_when_settings_are_read() {
    let music = Music { files: vec!["/m/rain.mp3".into()], shuffle: true, ..Music::default() };
    let theme = format!("kind = document\nname = Old rainy\nlight = no\nsyntax = Limoniter Dark\n{}", music.to_text());
    let settings = format!("custom_theme={}\n", theme.trim_end().replace('\n', "\u{1}"));
    let themes = theme_host::Themes::from_settings(&settings, false);
    assert_eq!(themes.audioscapes.linked("Old rainy"), Some("Old rainy"));
    assert_eq!(themes.audioscapes.get("Old rainy"), Some(&music));
    assert!(themes.document_named("Old rainy").unwrap().music.is_none(), "the theme no longer carries it");
    assert!(!themes.to_settings().contains("music_"), "and doesn't write it");
}

#[test]
fn places_kept_under_a_themes_name_move_to_its_audioscape() {
    let mut all = crate::theme_music::Audioscapes::default();
    all.add("Rainy", Music::default());
    all.migrate("Rainy", Music { files: vec!["a.mp3".into()], ..Music::default() });
    assert_eq!(all.moved_places, [("Rainy".to_string(), "Rainy (2)".to_string())]);
}

#[test]
fn switching_to_a_tab_whose_theme_has_no_audioscape_fades_the_music_out_and_back_resumes() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.fade_tenths = 5;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("tabs.wav", 300.0)], ..Music::default() }));
    theme_with(&mut app, "Plain", None);
    app.new_document();
    assert!(app.docs.len() >= 2);
    let (a, b) = (0, app.docs.len() - 1);
    app.docs[a].theme_override = Some("Rainy".into());
    app.docs[b].theme_override = Some("Plain".into());
    app.active = a;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.engine.is_open());
    assert!(heard(&app) > 0.01);
    // Some of the track is played, so that there's a place to come back to.
    let began = std::time::Instant::now();
    while lock(&app.theme_music.engine.mixer).places().get("Rainy").is_none_or(|p| p.seconds < 1.0) && began.elapsed() < std::time::Duration::from_secs(5) {
        let mut out = vec![0.0f32; 4096];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let before = lock(&app.theme_music.engine.mixer).places()["Rainy"].seconds;
    assert!(before >= 1.0, "played on for a while: {before}");
    app.active = b;
    draw(&mut app, &ctx, Vec::new());
    let mut out = vec![0.0f32; 44_100 * 2];
    lock(&app.theme_music.engine.mixer).render(&mut out);
    let tail = out[out.len() - 200..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(tail < 0.001, "faded out by the end of the crossfade: {tail}");
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.theme_music.engine.is_open(), "the speakers are let go of");
    app.active = a;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.engine.is_open());
    assert!(heard(&app) > 0.01, "back on the first tab the music plays again");
    let places = lock(&app.theme_music.engine.mixer).places();
    assert!(places["Rainy"].seconds >= before, "from where it was ({before}), not the start: {places:?}");
}

#[test]
fn the_time_is_minutes_and_seconds_or_hours_past_an_hour() {
    assert_eq!(clock_of(0.0), "0:00");
    assert_eq!(clock_of(83.9), "1:23");
    assert_eq!(clock_of(296.0), "4:56");
    assert_eq!(clock_of(3723.0), "1:02:03");
    assert_eq!(clock_of(-4.0), "0:00");
}

/// Draws the player once and gives what's chosen in it.
fn draw_player(ctx: &Context, now: &crate::theme_audio::Now) -> Option<Act> {
    let mut chosen = None;
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        chosen = player(ui, now, false, Repeat::List, false, false);
    });
    chosen
}

#[test]
fn the_player_draws_with_a_picture_without_one_and_without_a_length() {
    let ctx = Context::default();
    let png = crate::cover_art::tests::png_of(200, 200);
    let mut now = crate::theme_audio::Now {
        about: crate::theme_audio::About {
            title: "A very long title that goes on and on and on until it has to wrap".into(),
            artist: "The Band".into(),
            seconds: Some(296.0),
            cover: Some(crate::sound::Picture { media_type: "image/png".into(), bytes: png.into() }),
            file: "/m/a.mp3".into(),
        },
        heard: 83.0,
    };
    assert!(draw_player(&ctx, &now).is_none(), "nothing is chosen by drawing");
    assert!(ctx.data(|d| d.get_temp::<(String, Option<egui::TextureHandle>)>(egui::Id::unique("theme-music-cover"))).is_some_and(|(f, t)| f == "/m/a.mp3" && t.is_some()), "the picture is made once, for the file");
    now.about.cover = None;
    now.about.artist.clear();
    now.about.file = "/m/b.mp3".into();
    assert!(draw_player(&ctx, &now).is_none());
    now.about.seconds = None;
    assert!(draw_player(&ctx, &now).is_none());
    // A picture that can't be read is no picture, and isn't read again each frame.
    now.about.cover = Some(crate::sound::Picture { media_type: "image/gif".into(), bytes: b"GIF89a".to_vec().into() });
    assert!(draw_player(&ctx, &now).is_none());
}

#[test]
fn seeking_from_the_player_moves_the_music_that_is_playing() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("seeking.wav", 300.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01);
    let now = lock(&app.theme_music.engine.mixer).now_playing().expect("playing");
    assert!(now.about.title.ends_with("seeking"), "{}", now.about.title);
    assert!((now.about.seconds.unwrap() - 20.0).abs() < 0.1, "{:?}", now.about.seconds);
    app.theme_music_run(Act::Seek(100));
    let began = std::time::Instant::now();
    let mut at = 0.0;
    while began.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        at = lock(&app.theme_music.engine.mixer).now_playing().map_or(0.0, |n| n.heard);
        if at >= 9.9 {
            break;
        }
    }
    assert!((9.9..12.0).contains(&at), "the music went to ten seconds in: {at}");
}

/// As a person does it: the note in the status bar clicked opens the player, and its pause button pauses.
#[test]
fn clicking_the_note_opens_the_player_and_its_pause_button_pauses() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("player.wav", 300.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    let note_key = egui::Id::unique("test-theme-music-note");
    let pause_key = egui::Id::unique("test-theme-music-pause");
    let mut note = None;
    for _ in 0..50 {
        draw(&mut app, &ctx, Vec::new());
        let _ = heard(&app);
        note = ctx.data(|d| d.get_temp::<egui::Rect>(note_key));
        if note.is_some() {
            break;
        }
    }
    let note = note.expect("the note is shown while music plays");
    let click = |at: egui::Pos2| {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(note.center())]);
    draw(&mut app, &ctx, click(note.center()));
    draw(&mut app, &ctx, Vec::new());
    let pause = ctx.data(|d| d.get_temp::<egui::Rect>(pause_key)).expect("the player opened");
    assert!(pause.bottom() <= note.top() + 1.0, "it opens above the note: {pause:?} over {note:?}");
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pause.center())]);
    draw(&mut app, &ctx, click(pause.center()));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.paused, "the pause button paused it");
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(pause_key)).is_some(), "and the player stays open");
}

#[test]
fn the_loop_and_shuffle_acts_change_the_front_audioscape_and_keep_it() {
    let (mut app, _ctx) = quiet_app();
    theme_with(&mut app, "Rainy", Some(Music { files: vec!["/m/a.mp3".into()], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    let music = |app: &Limoniter| app.themes.audioscapes.get("Rainy").unwrap().clone();
    assert_eq!(music(&app).repeat(), Repeat::List);
    app.theme_music_run(Act::LoopMode);
    assert_eq!(music(&app).repeat(), Repeat::Track);
    app.theme_music_run(Act::LoopMode);
    assert_eq!(music(&app).repeat(), Repeat::None);
    app.theme_music_run(Act::LoopMode);
    assert_eq!(music(&app).repeat(), Repeat::List);
    assert!(!music(&app).shuffle);
    app.theme_music_run(Act::Shuffle);
    assert!(music(&app).shuffle);
    app.theme_music_run(Act::LoopMode);
    // What's kept for the Audioscape says so, and reads back the same.
    let kept = crate::theme_music::Audioscapes::from_text(&app.themes.audioscapes.to_text());
    assert_eq!(kept.get("Rainy"), Some(&music(&app)));
    assert!(kept.get("Rainy").unwrap().shuffle && kept.get("Rainy").unwrap().repeat_one);
}

/// As a person does it: the repeat and shuffle buttons of the open player, clicked.
#[test]
fn clicking_the_repeat_and_shuffle_buttons_changes_the_audioscape_without_closing_the_player() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("buttons.wav", 300.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    let key = |name: &str| egui::Id::unique(name);
    let mut note = None;
    for _ in 0..50 {
        draw(&mut app, &ctx, Vec::new());
        let _ = heard(&app);
        note = ctx.data(|d| d.get_temp::<egui::Rect>(key("test-theme-music-note")));
        if note.is_some() {
            break;
        }
    }
    let note = note.expect("the note is shown while music plays");
    let click = |at: egui::Pos2| {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(note.center())]);
    draw(&mut app, &ctx, click(note.center()));
    draw(&mut app, &ctx, Vec::new());
    let loop_at = ctx.data(|d| d.get_temp::<egui::Rect>(key("test-theme-music-loop"))).expect("the player has a repeat button");
    let shuffle_at = ctx.data(|d| d.get_temp::<egui::Rect>(key("test-theme-music-shuffle"))).expect("and a shuffle button");
    let pause_at = ctx.data(|d| d.get_temp::<egui::Rect>(key("test-theme-music-pause"))).unwrap();
    assert!(loop_at.right() < pause_at.left() && pause_at.right() < shuffle_at.left(), "repeat and shuffle are at either end of the row");
    assert!(loop_at.width() >= 30.0 && pause_at.width() >= 56.0, "the buttons are wide");
    for (at, what) in [(loop_at, "repeat"), (shuffle_at, "shuffle")] {
        draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at.center())]);
        draw(&mut app, &ctx, click(at.center()));
        draw(&mut app, &ctx, Vec::new());
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(key("test-theme-music-pause"))).is_some(), "the player stays open after {what}");
    }
    let music = app.themes.audioscapes.get("Rainy").unwrap();
    assert!(music.shuffle && music.repeat() == Repeat::Track, "{music:?}");
    // The music wasn't started again: the same lane is still the only one.
    assert_eq!(lock(&app.theme_music.engine.mixer).decoding(), 1);
}

/// The keyboard's media keys work the Audioscape while Limoniter has the keyboard; Keep playing is the setting.
#[test]
fn the_media_keys_and_keep_playing() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    theme_with(&mut app, "Rainy", Some(Music { files: vec![tone("keys.wav", 300.0)], ..Music::default() }));
    app.doc().theme_override = Some("Rainy".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.engine.is_open());
    let key = |key: egui::Key| vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
    draw(&mut app, &ctx, key(egui::Key::MediaPlayPause));
    assert!(app.theme_music.paused, "play/pause paused it");
    draw(&mut app, &ctx, key(egui::Key::MediaPlayPause));
    assert!(!app.theme_music.paused, "and played it again");
    draw(&mut app, &ctx, key(egui::Key::MediaStop));
    assert!(app.theme_music.paused, "stop pauses it");
    let behind = app.prefs.theme_music.pause_behind;
    app.theme_music_run(Act::KeepPlaying);
    assert_eq!(app.theme_music.pause_behind_now, Some(!behind), "the player's box changes it for this session");
    assert_eq!(app.prefs.theme_music.pause_behind, behind, "and leaves Settings' saved choice as it was");
}

#[test]
fn pausing_is_kept_until_played_again() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    draw(&mut app, &ctx, Vec::new());
    app.theme_music_run(Act::Pause);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.prefs.theme_music.paused, "pausing is a setting kept");
    assert!(app.current_settings().contains("theme_music_paused=true"));
    // The next run starts paused.
    let (mut again, ctx) = app_with("");
    again.prefs.theme_music = app.prefs.theme_music;
    draw(&mut again, &ctx, Vec::new());
    assert!(again.theme_music.paused);
    again.theme_music_run(Act::Pause);
    draw(&mut again, &ctx, Vec::new());
    assert!(!again.prefs.theme_music.paused, "played again, it stays playing");
}

/// An Audioscape "Calm" holding one tone, shown in the Themes box for a theme linked to it.
fn editing_box(app: &mut Limoniter, files: Vec<String>) {
    theme_with(app, "Calm", Some(Music { files, ..Music::default() }));
    app.open_theme_box(theme_host::ThemePage::Documents);
    if let Dialog::Themes(state) = &mut app.dialog {
        state.document = "Calm".into();
    }
}

fn box_state(app: &mut Limoniter) -> &mut theme_host::ThemeBox {
    match &mut app.dialog {
        Dialog::Themes(state) => state,
        _ => panic!("the Themes box closed"),
    }
}

#[test]
fn a_tracks_open_asks_open_path_for_the_kept_file_and_a_missing_one_is_greyed() {
    let (mut app, ctx) = quiet_app();
    let real = tone("kept.wav", 300.0);
    editing_box(&mut app, vec![real.clone(), "/no/such/track.mp3".into()]);
    draw(&mut app, &ctx, Vec::new());
    let tabs = app.docs.len();
    box_state(&mut app).music.want_open = Some(PathBuf::from(&real));
    draw(&mut app, &ctx, Vec::new());
    assert!(box_state(&mut app).music.want_open.is_none(), "done");
    assert!(app.docs.iter().any(|d| d.path.as_deref().is_some_and(|p| p.ends_with(std::path::Path::new(&real).file_name().unwrap()))));
    assert!(app.docs.len() > tabs || app.docs.len() == 1);
    // The menu of a missing track is greyed: nothing it could ask for is asked for.
    let mut state = MusicEditor::default();
    let mut ran = false;
    let _ = ctx.run_ui(Default::default(), |ui| {
        track_menu(ui, "/no/such/track.mp3", false, &mut state);
        ran = true;
    });
    assert!(ran && state.want_open.is_none() && state.want_show.is_none());
}

#[test]
fn previewing_an_audioscape_plays_it_even_when_off_and_stops_on_stop_and_when_the_box_closes() {
    let (mut app, ctx) = quiet_app();
    assert!(!app.prefs.theme_music.on);
    editing_box(&mut app, vec![tone("one.wav", 300.0), tone("two.wav", 500.0)]);
    draw(&mut app, &ctx, Vec::new());
    box_state(&mut app).music.want_preview = Some(None);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.preview.as_ref().is_some_and(|p| p.audioscape == "Calm" && p.track.is_none()));
    assert!(app.theme_music.engine.is_open());
    assert!(heard(&app) > 0.01, "sound even with Audioscapes off");
    assert_eq!(box_state(&mut app).music.previewing, Some(("Calm".to_string(), None)), "the button says Stop");
    // Stop.
    box_state(&mut app).music.want_stop_preview = true;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.preview.is_none());
    // One track, then another preview replaces it; closing the box stops it.
    box_state(&mut app).music.want_preview = Some(Some(1));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.theme_music.preview.as_ref().map(|p| (p.track, p.music.files.len())), Some((Some(1), 1)));
    box_state(&mut app).music.want_preview = Some(None);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.theme_music.preview.as_ref().map(|p| p.track), Some(None));
    app.close_dialog();
    draw(&mut app, &ctx, Vec::new());
    assert!(app.theme_music.preview.is_none(), "closing the box stops it");
}

#[test]
fn a_preview_pauses_the_themes_own_audioscape_which_carries_on_after() {
    let (mut app, ctx) = quiet_app();
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.fade_tenths = 1;
    editing_box(&mut app, vec![tone("calm.wav", 300.0)]);
    app.themes.audioscapes.add("Other", Music { files: vec![tone("other.wav", 700.0)], ..Music::default() });
    app.doc().theme_override = Some("Calm".into());
    draw(&mut app, &ctx, Vec::new());
    assert!(heard(&app) > 0.01);
    box_state(&mut app).music.current = "Other".into();
    box_state(&mut app).music.want_preview = Some(None);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(lock(&app.theme_music.engine.mixer).is_playing(PREVIEW_LANE));
    // The preview's place isn't kept as a theme's.
    app.theme_music_save_places();
    box_state(&mut app).music.want_stop_preview = true;
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(!lock(&app.theme_music.engine.mixer).is_playing(PREVIEW_LANE));
    assert!(lock(&app.theme_music.engine.mixer).is_playing("Calm"), "the theme's Audioscape carries on");
}

#[test]
fn a_preview_from_the_boxes_pauses_the_audioscape() {
    use super::held;
    assert!(held(true, false, false), "a module or ambient track being heard first pauses it");
    assert!(held(true, true, false), "even an Audioscape preview gives way to it");
    assert!(!held(false, false, false), "and with nothing else playing, it plays");
    assert!(held(false, false, true), "paused by the person, it stays paused");
    assert!(!held(false, true, true), "but an Audioscape's own preview is heard regardless");
}

#[test]
fn a_preview_stops_when_its_box_goes() {
    use super::preview_box_open;
    let (mut app, ctx) = app_with("");
    assert!(!preview_box_open(&app.dialog));
    app.open_theme_box(super::super::theme_host::ThemePage::Audioscapes);
    let Dialog::Themes(state) = &mut app.dialog else { panic!("the Themes box") };
    state.music.want_modules = true;
    draw(&mut app, &ctx, Vec::new());
    assert!(preview_box_open(&app.dialog), "the modules box is open");
    app.close_dialog();
    assert!(!preview_box_open(&app.dialog), "closing the Themes box closes the box that plays previews, so the tick stops them");
}
