use super::super::limamp_host::Act;
use super::super::tests::{app_with, draw};
use super::*;
use crate::autodj::{Choice, Mode};
use crate::autodj_pairs::Ends;
use crate::autodj_rules::{Shape, Wishes};
use crate::autodj_store::{Analysis, hand_lines};

/// A folder of the test's own, emptied first.
fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-djsethost-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An app with LimAmp open on a playlist of these files, each blank on the shelf (as if analysed).
fn app_on(files: &[String]) -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    app.limamp.prefs.dock = crate::limamp::Dock::Floating;
    app.limamp_run(Act::Toggle);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().extend(files.iter().cloned());
    let shelf = lock(&app.theme_music.engine.mixer).shelf();
    for f in files {
        shelf.put(f, Analysis { hash: format!("{:x}", f.len()), file: f.clone(), ..Analysis::default() });
    }
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

fn shelf_of(app: &Limoniter) -> Arc<Shelf> {
    lock(&app.theme_music.engine.mixer).shelf()
}

fn music(dir: &Path) -> Vec<String> {
    ["a.mp3", "b.mp3", "c.mp3"].iter().map(|n| {
        std::fs::write(dir.join(n), b"not really music").unwrap();
        dir.join(n).to_string_lossy().into_owned()
    }).collect()
}

fn make_set(dir: &Path) -> (Vec<String>, std::path::PathBuf) {
    let files = music(dir);
    let (mut app, _ctx) = app_on(&files);
    let list = app.limamp.prefs.list.clone();
    let choice = Choice { mode: Mode::Dj, level: false, whole: true, smooth: None, tempo: 10.0 };
    app.limamp.autodj.set(&list, choice);
    app.limamp.autodj.set_ends(&list, Ends { start: Some(files[1].clone()), end: None });
    app.limamp.autodj.set_wishes(&list, Wishes { pins: vec![(files[2].clone(), 2)], groups: Vec::new(), shape: Shape::BuildUp, ..Default::default() });
    let shelf = shelf_of(&app);
    assert!(shelf.lay_by_hand(&files[0], &["tempo 124.000".to_string(), "key 8A".to_string()]));
    assert!(shelf.lay_by_hand(&files[2], &["gain -3.0 dB".to_string()]));
    let path = dir.join("Friday.m3u8");
    app.save_dj_set_to(&path);
    assert!(app.limamp.note.starts_with("Saved the DJ set"), "{}", app.limamp.note);
    (files, path)
}

#[test]
fn a_set_saved_and_opened_in_another_app_is_a_playlist_of_its_own_with_its_rules_and_settings() {
    let dir = temp("round");
    let (files, path) = make_set(&dir);
    let (mut app, ctx) = app_on(&files);
    let before = app.limamp.prefs.list.clone();
    app.open_dj_set_from(&path);
    let list = app.limamp.prefs.list.clone();
    assert_ne!(list, before, "a playlist of its own");
    assert_eq!(list, ListRef::Own("Friday".into()));
    assert_eq!(app.limamp_files(), files, "the order");
    assert_eq!(app.limamp.autodj.of(&list), Choice { mode: Mode::Dj, level: false, whole: true, smooth: None, tempo: 10.0 });
    assert_eq!(app.limamp.autodj.ends_of(&list), Ends { start: Some(files[1].clone()), end: None });
    let w = app.limamp.autodj.wishes_of(&list);
    assert_eq!((w.pins, w.shape), (vec![(files[2].clone(), 2)], Shape::BuildUp));
    let shelf = shelf_of(&app);
    assert_eq!(shelf.hand_known(&files[0]), ["tempo 124.000", "key 8A"], "laid quietly: nothing here was set");
    assert_eq!(shelf.hand_known(&files[2]), ["gain -3.0 dB"]);
    assert!(shelf.hand_known(&files[1]).is_empty());
    assert!(matches!(app.dialog, Dialog::None), "nothing differed, so nothing was asked");
    // Opened again: the name is taken, so it gets a number.
    app.open_dj_set_from(&path);
    assert_eq!(app.limamp.prefs.list, ListRef::Own("Friday 2".into()));
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn settings_that_differ_are_asked_about_once_and_either_answer_works() {
    let dir = temp("ask");
    let (files, path) = make_set(&dir);
    for use_set in [true, false] {
        let (mut app, ctx) = app_on(&files);
        let shelf = shelf_of(&app);
        shelf.lay_by_hand(&files[0], &["tempo 62.000".to_string()]);
        shelf.lay_by_hand(&files[2], &["gain -3.0 dB".to_string()]);
        app.open_dj_set_from(&path);
        let Dialog::DjSetAsk(ask) = &app.dialog else { panic!("no question") };
        assert_eq!(ask.differ.len(), 1, "only the tempo differs; the same gain and the new key are no question");
        assert_eq!(shelf.hand_known(&files[0]), ["tempo 62.000", "key 8A"], "the key was laid quietly, the tempo waits");
        draw(&mut app, &ctx, Vec::new());
        assert!(matches!(app.dialog, Dialog::DjSetAsk(_)), "still waiting for the answer");
        app.answer_dj_set(use_set);
        assert!(matches!(app.dialog, Dialog::None));
        let tempo = if use_set { "tempo 124.000" } else { "tempo 62.000" };
        assert_eq!(shelf.hand_known(&files[0]), [tempo, "key 8A"], "use_set = {use_set}");
        assert_eq!(app.limamp.prefs.list, ListRef::Own("Friday".into()));
    }
}

#[test]
fn a_set_moved_with_its_music_and_a_missing_track_are_opened_as_the_playlist_does() {
    let dir = temp("moved");
    let (files, path) = make_set(&dir);
    // The whole folder moves, and one track is lost and another has gone to a folder below.
    let new = temp("moved-to");
    std::fs::copy(&path, new.join("Friday.m3u8")).unwrap();
    std::fs::write(new.join("a.mp3"), b"x").unwrap();
    std::fs::create_dir_all(new.join("sub")).unwrap();
    std::fs::write(new.join("sub").join("b.mp3"), b"x").unwrap();
    let (mut app, _ctx) = app_on(&files);
    app.open_dj_set_from(&new.join("Friday.m3u8"));
    let now = app.limamp_files();
    assert_eq!(now[0], new.join("a.mp3").to_string_lossy());
    assert_eq!(now[1], new.join("sub").join("b.mp3").to_string_lossy(), "found by its name below");
    assert_eq!(now.len(), 3, "the lost track stays in the list, as a missing file does in any playlist");
    assert!(app.limamp.note.contains('1') && app.limamp.note.contains("c"), "{}", app.limamp.note);
    let list = app.limamp.prefs.list.clone();
    assert_eq!(app.limamp.autodj.ends_of(&list).start.as_deref(), Some(now[1].as_str()), "the rules follow the tracks to where they were found");
    assert_eq!(hand_lines(&Analysis { by_hand: vec!["gain -3.0 dB".into()], ..Analysis::default() }), ["gain -3.0 dB"]);
}

#[test]
fn a_plain_playlist_file_is_not_a_set_and_a_set_is_seen_as_one() {
    let dir = temp("plain");
    let files = music(&dir);
    let plain = dir.join("plain.m3u8");
    std::fs::write(&plain, crate::limamp::write_m3u(&files.iter().map(|f| (f.clone(), None, "x".to_string())).collect::<Vec<_>>())).unwrap();
    assert_eq!(crate::limamp::dj_set_in(std::slice::from_ref(&plain)), None);
    assert_eq!(crate::limamp::read_playlist_file(&plain).unwrap(), files);
    let (_, set) = make_set(&temp("plain-set"));
    assert_eq!(crate::limamp::dj_set_in(std::slice::from_ref(&set)), Some(set.clone()));
    assert_eq!(crate::limamp::dj_set_in(&[set.clone(), plain]), None, "only one file at a time");
    // The set still plays as a plain playlist for the old reader.
    assert_eq!(crate::limamp::read_playlist_file(&set).unwrap().len(), 3);
}

#[test]
fn an_empty_playlist_saves_no_set_and_a_set_without_music_opens_nothing() {
    let (mut app, _ctx) = app_with("");
    app.limamp_run(Act::Toggle);
    app.save_dj_set();
    assert!(app.limamp.note.contains("empty"), "{}", app.limamp.note);
    let dir = temp("nomusic");
    let path = dir.join("none.m3u8");
    std::fs::write(&path, "#EXTM3U\n#LIMONITER-DJ version 1\nreadme.txt\n").unwrap();
    let lists = app.limamp.own.lists.len();
    app.open_dj_set_from(&path);
    assert_eq!(app.limamp.own.lists.len(), lists);
    assert!(app.limamp.note.contains("no music"));
}
