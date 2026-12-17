use super::super::limamp_host::{Act, Transport};
use super::super::tests::{app_with, draw};
use super::*;
use crate::limamp::ListRef;
use crate::theme_audio::lock;

/// A short WAV of a steady tone, in a folder of its own for these tests, a file for each call.
fn tone(name: &str, hertz: f32) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-autodj-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 30)
        .flat_map(|i| {
            let v = (i as f32 * hertz / rate as f32 * std::f32::consts::TAU).sin() * 0.4;
            [v, v]
        })
        .collect();
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{made}-{name}"));
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

/// An app with LimAmp's list holding some tones, and the Auto DJ tab in front.
fn with_tab(names: &[&str]) -> (Limoniter, egui::Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    app.limamp_run(Act::Toggle);
    let list = app.limamp.prefs.list.name().to_string();
    let files: Vec<String> = names.iter().enumerate().map(|(i, n)| tone(n, 200.0 + 60.0 * i as f32)).collect();
    app.limamp.own.get_mut(&list).unwrap().extend(files);
    app.limamp_run(Act::AutoDjTab);
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

/// Draws frames until `done` is true of the app, or a few seconds pass.
fn until(app: &mut Limoniter, ctx: &egui::Context, done: impl Fn(&mut Limoniter) -> bool) -> bool {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(8) {
        draw(app, ctx, Vec::new());
        // The speakers aren't there: the mixer is rendered to memory, as the sound would be taken from it.
        let mut out = vec![0.0f32; 1024];
        lock(&app.theme_music.engine.mixer).render(&mut out);
        if done(app) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

#[test]
fn the_tab_opens_once_from_the_menu_and_the_command_and_is_not_a_file() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    assert!(app.docs[app.active].autodj.is_some(), "Show the Auto DJ tab brings it to the front");
    let count = |app: &Limoniter| app.docs.iter().filter(|d| d.autodj.is_some()).count();
    assert_eq!(count(&app), 1);
    app.limamp_run(Act::AutoDjTab);
    assert_eq!(count(&app), 1, "asked again, the one open is shown");
    assert!(!app.save(app.active), "there's no file to save it as");
    // It's in the menus (LimAmp's own, and so the command box finds it).
    assert!(crate::app::menus::every_command().iter().any(|f| matches!(f.command, super::super::Command::LimAmp(Act::AutoDjTab)) && f.path.contains("Auto DJ")), "the command box can find it");
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn the_tab_shows_the_list_limamp_plays_and_follows_a_change_of_track() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    let files = app.limamp_files();
    let model = app.autodj_model();
    assert_eq!(model.rows.iter().map(|r| r.file.clone()).collect::<Vec<_>>(), files, "the list LimAmp plays, in its order");
    assert_eq!(model.current, None, "nothing playing yet");
    app.limamp_run(Act::Play);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)), "the first track is on");
    let on = app.autodj_model();
    assert_eq!((on.decks[0].row, on.decks[1].row), (Some(0), Some(1)), "a on deck A, b cued on B");
    // The next track: the tab follows.
    app.limamp_run(Act::Next);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(1)), "and follows the change");
    let on = app.autodj_model();
    assert_eq!(on.decks[1].row, Some(1), "b is on deck B now");
    // The person's own playlist changing is seen too.
    let list = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&list).unwrap().push(tone("d.wav", 500.0));
    assert_eq!(app.autodj_model().rows.len(), 4);
}

#[test]
fn the_dial_sets_the_mode_for_the_playlist_and_tells_the_mixer() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    let list = app.limamp.prefs.list.clone();
    assert_eq!(app.limamp.autodj.of(&list).mode, crate::autodj::Mode::Off);
    app.autodj_ask(Ask::Mode(crate::autodj::Mode::Smooth));
    assert_eq!(app.limamp.autodj.of(&list).mode, crate::autodj::Mode::Smooth);
    assert_eq!(lock(&app.theme_music.engine.mixer).autodj().mode, crate::autodj::Mode::Smooth);
    assert_eq!(app.autodj_model().choice.mode, crate::autodj::Mode::Smooth);
    // Another playlist keeps its own.
    app.limamp.own.add("Party", &[]);
    app.limamp.prefs.list = ListRef::Own("Party".into());
    assert_eq!(app.autodj_model().choice.mode, crate::autodj::Mode::Off);
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn a_transition_changed_by_hand_goes_into_the_by_hand_part_and_back_to_automatic_clears_it() {
    use crate::autodj::Kind;
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav"]);
    app.autodj_ask(Ask::Mode(crate::autodj::Mode::Smooth));
    let files = app.limamp_files();
    let shelf = lock(&app.theme_music.engine.mixer).shelf();
    // Not listened to yet: nothing to put it in.
    let hand = Hand { kind: Kind::Overlap, length: 3.0, at: Some(10.0) };
    app.autodj_ask(Ask::Hand(files[0].clone(), Some(hand)));
    assert!(!app.autodj_model().links[0].analysed && app.autodj_model().links[0].hand.is_none());
    let analysed = |file: &str| crate::autodj_store::Analysis { file: file.to_string(), silence: crate::autodj_store::Silence { version: 1, length: 30.0, made: false, start: crate::autodj_store::Sure::new(0.2, 90), end: crate::autodj_store::Sure::new(29.0, 90) }, ..Default::default() };
    shelf.put(&files[0], analysed(&files[0]));
    shelf.put(&files[1], analysed(&files[1]));
    assert!(app.autodj_model().links[0].analysed && app.autodj_model().links[0].hand.is_none());
    app.autodj_ask(Ask::Hand(files[0].clone(), Some(hand)));
    let model = app.autodj_model();
    assert_eq!(model.links[0].hand, Some(hand), "it's in the track's by-hand part");
    assert!(shelf.peek(&files[0]).unwrap().by_hand.iter().any(|l| l.starts_with("transition overlap 3.0")));
    let plan = model.links[0].plan.unwrap();
    assert_eq!((plan.kind, plan.mix_at, plan.confidence), (Kind::Overlap, 10.0, 100), "and the plan is by it: {plan:?}");
    draw(&mut app, &ctx, Vec::new());
    // Set back to automatic.
    app.autodj_ask(Ask::Hand(files[0].clone(), None));
    let model = app.autodj_model();
    assert!(model.links[0].hand.is_none() && shelf.peek(&files[0]).unwrap().by_hand.is_empty(), "cleared");
    assert_ne!(model.links[0].plan.unwrap().confidence, 100, "Auto DJ's own again");
}

#[test]
fn files_dropped_on_the_tab_join_limamps_list_and_elsewhere_they_do_not() {
    let (mut app, ctx) = with_tab(&["a.wav"]);
    let before = app.limamp_files().len();
    let (new1, new2) = (tone("n1.wav", 330.0), tone("n2.wav", 440.0));
    let rect = app.docs[app.active].autodj.as_ref().unwrap().rect;
    assert!(rect.width() > 100.0, "the tab was drawn");
    // Over the tab.
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(rect.center())]);
    assert!(app.drop_on_autodj_tab(&ctx, &[std::path::PathBuf::from(&new1), std::path::PathBuf::from(&new2)]));
    let files = app.limamp_files();
    assert_eq!(files.len(), before + 2, "both join the list");
    assert!(files.contains(&new1) && files.contains(&new2));
    assert_eq!(app.autodj_model().rows.len(), before + 2, "and the mix shows them");
    // Nothing dropped isn't a drop, and off the tab it isn't the tab's.
    assert!(!app.drop_on_autodj_tab(&ctx, &[]));
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(pos2(-50.0, -50.0))]);
    assert!(!app.drop_on_autodj_tab(&ctx, &[std::path::PathBuf::from(tone("n3.wav", 550.0))]));
    assert_eq!(app.limamp_files().len(), before + 2);
}

#[test]
fn the_tab_draws_wide_and_narrow_in_every_decade_and_in_the_middle_of_a_transition() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    app.limamp.demo_tab = Some((None, None));
    for decade in Decade::ALL {
        app.prefs.theme_music.decade = decade;
        for width in [None, Some(420.0), Some(260.0)] {
            app.limamp.demo_tab = Some((width, if width.is_some() { Some(300.0) } else { None }));
            draw(&mut app, &ctx, Vec::new());
            draw(&mut app, &ctx, Vec::new());
        }
    }
    assert_eq!(app.limamp.state, Transport::Stopped);
}

#[test]
fn the_transition_editor_draws_for_automatic_set_by_hand_and_unanalysed_transitions() {
    use crate::autodj::Kind;
    let ctx = egui::Context::default();
    let mut model = crate::autodj_tab::demo(Choice { mode: Mode::Smooth, ..Choice::default() });
    model.links[1].hand = Some(Hand { kind: Kind::Overlap, length: 2.0, at: Some(100.0) });
    model.links[2].hand = Some(Hand { kind: Kind::Gapless, length: 0.0, at: None });
    model.links[3].analysed = false;
    for i in 0..model.links.len() {
        let mut asks = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| transition_editor(ui, &model, i, &mut asks));
        assert!(asks.is_empty(), "drawing it asks for nothing: {asks:?}");
    }
    // Out of range is ignored.
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| transition_editor(ui, &model, 99, &mut Vec::new()));
}

/// Puts a cover `size` pixels across into a track's own tags, so each track's picture can be told apart.
fn give_cover(path: &str, size: u32) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let mut tags = crate::sound_tags::read(&bytes).unwrap();
    let png = crate::cover_art::tests::png_of(size, size);
    tags.pictures.push(crate::sound_tags::Picture { kind: 3, media_type: "image/png".into(), description: String::new(), bytes: png.clone().into() });
    std::fs::write(path, crate::sound_tags::write(&bytes, &tags).unwrap()).unwrap();
    png
}

#[test]
fn each_deck_shows_its_own_tracks_cover_read_from_its_own_file() {
    let (mut app, ctx) = with_tab(&["a.wav", "b.wav", "c.wav"]);
    let files = app.limamp_files();
    let pngs: Vec<Vec<u8>> = files.iter().enumerate().map(|(i, f)| give_cover(f, 4 + 4 * i as u32)).collect();
    let tab_of = |app: &Limoniter| app.docs.iter().find_map(|d| d.autodj.as_ref()).map(|t| (t.pictures.clone(), t.covers.iter().filter(|(_, c)| c.is_some()).count(), t.cover_for.clone()));
    let picture = |app: &Limoniter, f: &str| tab_of(app).and_then(|(p, _, _)| p.get(f).cloned().flatten()).map(|p| p.bytes.to_vec());
    app.limamp_run(Act::Play);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(0)), "the first track is on");
    // Both decks' covers: A's own and the cued B's own (the cued deck used to get none).
    assert!(until(&mut app, &ctx, |a| tab_of(a).is_some_and(|(p, _, _)| p.contains_key(&files[0]) && p.contains_key(&files[1]))), "both decks' covers are read");
    assert_eq!(picture(&app, &files[0]).as_deref(), Some(&pngs[0][..]), "deck A shows a's cover");
    assert_eq!(picture(&app, &files[1]).as_deref(), Some(&pngs[1][..]), "deck B shows b's cover, not another's");
    assert!(tab_of(&app).unwrap().1 >= 2, "both made into pictures for the decks");
    // The next track: its own cover, never the one before (the player runs ahead of what's heard).
    app.limamp_run(Act::Next);
    assert!(until(&mut app, &ctx, |a| a.autodj_model().current == Some(1) && tab_of(a).is_some_and(|(_, _, c)| c.as_deref() == Some(files[1].as_str()))), "the decade looks get b's cover");
    assert!(until(&mut app, &ctx, |a| tab_of(a).is_some_and(|(p, _, _)| p.contains_key(&files[2]))), "and the next cued track's");
    assert_eq!(picture(&app, &files[2]).as_deref(), Some(&pngs[2][..]));
    assert_eq!(picture(&app, &files[1]).as_deref(), Some(&pngs[1][..]), "b's is still b's");
}
