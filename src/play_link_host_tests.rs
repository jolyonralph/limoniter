//! One file playing in several places is one playback, in the whole window: LimAmp, the preview's music, the tracker
//! and the sound editor with the same file open. No test opens a sound device (the players are silent or fake).

use super::super::limamp_host::{Act, Transport};
use super::super::music_host::Music;
use super::super::sound_edit_host::SoundCmd;
use super::super::tests::{app_with, draw};
use super::super::tracker_screen::PlayKind;
use super::*;
use crate::play_link::Ctl;
use crate::tracker::doc::{Module, Target};
use eframe::egui::Context;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-play-link-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Each call its own file: the tests run side by side.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    dir.join(format!("{}-{name}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

fn tone(name: &str) -> PathBuf {
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 20)
        .flat_map(|i| {
            let v = (i as f32 * 300.0 / rate as f32 * std::f32::consts::TAU).sin() * 0.5;
            [v, v]
        })
        .collect();
    let path = scratch(name);
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path
}

fn module(name: &str) -> PathBuf {
    let path = scratch(name);
    std::fs::write(&path, Module::new(Target::Amiga(4)).to_bytes()).unwrap();
    path
}

/// A YM file (chip music) with a tone, thirty seconds.
fn chip(name: &str) -> PathBuf {
    let frames = 1500usize;
    let mut b = b"YM6!LeOnArD!".to_vec();
    b.extend((frames as u32).to_be_bytes());
    b.extend(1u32.to_be_bytes());
    b.extend(0u16.to_be_bytes());
    b.extend(2_000_000u32.to_be_bytes());
    b.extend(50u16.to_be_bytes());
    b.extend(0u32.to_be_bytes());
    b.extend(0u16.to_be_bytes());
    b.extend(b"Tone\0Nobody\0A test\0");
    let regs: [u8; 16] = [284u16 as u8, (284u16 >> 8) as u8, 0, 0, 0, 0, 0, 0x3E, 15, 0, 0, 0, 0, 0xFF, 0, 0];
    for r in regs {
        b.extend(std::iter::repeat_n(r, frames));
    }
    b.extend(b"End!");
    let path = scratch(name);
    std::fs::write(&path, b).unwrap();
    path
}

fn quiet_app() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    (app, ctx)
}

fn frames(app: &mut Limoniter, ctx: &Context) {
    for _ in 0..3 {
        draw(app, ctx, Vec::new());
    }
}

/// Lets the mixer play until LimAmp's track has been heard to a time (a few seconds at most).
fn heard_to(app: &Limoniter, seconds: f64) -> bool {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(8) {
        let mut out = vec![0.0f32; 1024];
        let mut mixer = lock(&app.theme_music.engine.mixer);
        mixer.render(&mut out);
        if mixer.now_playing().is_some_and(|n| n.heard >= seconds) {
            return true;
        }
        drop(mixer);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    false
}

/// Lets the mixer play until LimAmp is on a particular file, heard to a time (a few seconds at most).
fn heard_file_to(app: &Limoniter, file: &std::path::Path, seconds: f64) -> bool {
    let wanted = file.to_string_lossy();
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(8) {
        let mut out = vec![0.0f32; 1024];
        let mut mixer = lock(&app.theme_music.engine.mixer);
        mixer.render(&mut out);
        if mixer.now_playing().is_some_and(|n| n.about.file == wanted && n.heard >= seconds) {
            return true;
        }
        drop(mixer);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    false
}

/// LimAmp playing a file of its own list.
fn limamp_plays(files: &[&PathBuf]) -> (Limoniter, Context) {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().extend(files.iter().map(|f| f.to_string_lossy().into_owned()));
    draw(&mut app, &ctx, Vec::new());
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    (app, ctx)
}

/// A document with a file's path, as a file open in the preview is.
fn preview_doc(app: &mut Limoniter, path: &std::path::Path) -> usize {
    let mut doc = Document::new(path.file_name().unwrap().to_string_lossy().into_owned());
    doc.path = Some(path.to_path_buf());
    doc.disk_stamp = file_stamp(path);
    app.docs.push(doc);
    app.docs.len() - 1
}

fn sound_doc(app: &mut Limoniter, path: &std::path::Path) -> usize {
    let bytes = std::fs::read(path).unwrap();
    app.sound_open_bytes(&bytes, &path.file_name().unwrap().to_string_lossy(), Some(path.to_path_buf()));
    app.active
}

fn tracker_doc(app: &mut Limoniter, path: &std::path::Path) -> usize {
    let bytes = std::fs::read(path).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let (module, said) = Module::open(&bytes, &name).unwrap();
    app.open_tracker(crate::tracker::ops::Editor::new(module), Some(path.to_path_buf()), Some(name), said);
    app.active
}

/// What the preview of a document plays: music with no speakers, for the file as it was when it began.
fn preview_plays(app: &mut Limoniter, index: usize, path: &std::path::Path) {
    let bytes = std::fs::read(path).unwrap();
    let mut music = Music::start_silent(app.docs[index].id, bytes, &path.file_name().unwrap().to_string_lossy()).unwrap();
    music.file = app.doc_file_id(index);
    app.music = Some(music);
}

fn who(app: &Limoniter, index: usize, own: Who) -> Option<Who> {
    app.link_for_doc(index, own).map(|p| p.who)
}

#[test]
fn a_sound_in_limamp_is_seen_moving_in_the_preview_and_the_editor_and_worked_from_either() {
    let path = tone("a.wav");
    let (mut app, ctx) = limamp_plays(&[&path]);
    let editor = sound_doc(&mut app, &path);
    let preview = preview_doc(&mut app, &path);
    assert!(heard_to(&app, 1.0));
    frames(&mut app, &ctx);
    assert_eq!(who(&app, editor, Who::SoundEditor), Some(Who::LimAmp));
    assert_eq!(who(&app, preview, Who::Preview), Some(Who::LimAmp));
    let p = app.link_for_doc(preview, Who::Preview).unwrap();
    assert!(p.sounding && p.seconds >= 1.0 && p.length.is_some_and(|l| l > 19.0), "{p:?}");
    let follow = app.sound_follow(editor).unwrap();
    assert!(follow.sounding && (follow.frame as f64 - p.seconds * 8000.0).abs() < 8000.0 * 0.5, "{} {}", follow.frame, p.seconds);
    // The preview's Pause is LimAmp's: it is held, and the views show it so.
    app.link_do(&p, Ctl::Toggle);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused);
    assert!(app.link_for_doc(editor, Who::SoundEditor).is_some_and(|p| p.paused));
    // The editor's Play resumes it rather than starting a second playback.
    app.sound_exec(editor, SoundCmd::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(app.docs[editor].sound.as_ref().unwrap().playing.is_none(), "no second playback in the editor");
    // A click on the editor's wave moves LimAmp's track.
    let p = app.link_for_doc(editor, Who::SoundEditor).unwrap();
    app.link_do(&p, Ctl::Seek(12.0));
    assert!(heard_to(&app, 11.9));
    frames(&mut app, &ctx);
    assert!(app.link_for_doc(preview, Who::Preview).unwrap().seconds >= 11.9);
    // Stop from the editor stops LimAmp, and the views let go.
    app.sound_exec(editor, SoundCmd::Stop);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Stopped);
    assert!(app.link_for_doc(preview, Who::Preview).is_none() && app.sound_follow(editor).is_none());
}

#[test]
fn a_copy_an_edited_document_and_a_changed_file_do_not_link_and_saving_links_again() {
    let path = tone("b.wav");
    let copy = scratch("b-copy.wav");
    std::fs::copy(&path, &copy).unwrap();
    let (mut app, ctx) = limamp_plays(&[&path]);
    let editor = sound_doc(&mut app, &path);
    let of_copy = sound_doc(&mut app, &copy);
    let spelled = path.parent().unwrap().join("..").join(path.parent().unwrap().file_name().unwrap()).join(path.file_name().unwrap());
    let other_spelling = preview_doc(&mut app, &spelled);
    assert!(heard_to(&app, 0.5));
    frames(&mut app, &ctx);
    assert!(who(&app, editor, Who::SoundEditor).is_some());
    assert!(who(&app, other_spelling, Who::Preview).is_some(), "another spelling of the path is the same file");
    assert!(who(&app, of_copy, Who::SoundEditor).is_none(), "a copy of the song is another file");
    // An edit breaks the link at once.
    app.docs[editor].sound.as_mut().unwrap().run(SoundCmd::Reverse, &mut None);
    assert!(app.docs[editor].is_modified());
    frames(&mut app, &ctx);
    assert!(app.sound_follow(editor).is_none());
    assert_eq!(app.limamp.state, Transport::Playing, "LimAmp carries on with the file");
    // Saved, the file is new: LimAmp plays it afresh, and it links again.
    assert!(app.sound_save(editor));
    assert!(!app.docs[editor].is_modified());
    app.limamp_run(Act::Stop);
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert!(heard_to(&app, 0.3));
    frames(&mut app, &ctx);
    assert_eq!(who(&app, editor, Who::SoundEditor), Some(Who::LimAmp));
    // The file changing on disk behind the document's back unlinks it.
    std::fs::write(&path, [0u8; 1]).unwrap();
    assert!(who(&app, other_spelling, Who::Preview).is_none());
}

#[test]
fn limamp_follows_a_preview_playing_its_track_and_its_controls_work_that() {
    let path = tone("c.wav");
    let (mut app, ctx) = limamp_plays(&[&path]);
    assert!(heard_to(&app, 0.3));
    app.limamp_run(Act::Pause);
    frames(&mut app, &ctx);
    let preview = preview_doc(&mut app, &path);
    preview_plays(&mut app, preview, &path);
    app.music.as_mut().unwrap().advance(2.0);
    frames(&mut app, &ctx);
    let follow = app.play_link.limamp_follow.clone().expect("LimAmp follows the preview");
    assert_eq!(follow.who, Who::Preview);
    assert!(follow.sounding && follow.seconds >= 1.9);
    // Pause in LimAmp holds the preview's music; Play carries it on.
    app.limamp_run(Act::Pause);
    frames(&mut app, &ctx);
    assert!(app.music.as_ref().unwrap().state().1, "the preview is held");
    assert!(app.play_link.limamp_follow.as_ref().is_some_and(|p| p.paused), "still followed while held");
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert!(!app.music.as_ref().unwrap().state().1);
    // LimAmp's seek bar moves it, and its Stop stops it (and itself).
    app.link_do(&app.play_link.limamp_follow.clone().unwrap(), Ctl::Seek(9.0));
    assert!((app.music.as_ref().unwrap().state().0 - 9.0).abs() < 0.5);
    app.limamp_run(Act::Stop);
    frames(&mut app, &ctx);
    assert!(app.music.is_none() && app.limamp.state == Transport::Stopped);
}

#[test]
fn the_tracker_follows_a_module_in_limamp_and_its_play_buttons_work_it() {
    let path = module("d.mod");
    let (mut app, ctx) = limamp_plays(&[&path]);
    let tracker = tracker_doc(&mut app, &path);
    assert!(heard_to(&app, 1.5));
    frames(&mut app, &ctx);
    let tab = app.docs[tracker].tracker.as_ref().unwrap();
    assert!(tab.following.is_some() && tab.playing == Some(PlayKind::Song), "the PLAY lamp and the status line follow");
    assert!(tab.editor.row > 0 || tab.editor.position > 0, "the marker has moved with the song");
    // Play from the row: LimAmp goes to that place.
    app.docs[tracker].tracker.as_mut().unwrap().editor.row = 20;
    app.tracker_play(tracker, Some(PlayKind::Song), true);
    let began = std::time::Instant::now();
    let mut row = 0;
    while row < 20 && began.elapsed() < std::time::Duration::from_secs(8) {
        frames(&mut app, &ctx);
        heard_to(&app, 0.1);
        row = app.play_link.all.iter().find(|p| p.who == Who::LimAmp).map_or(0, |p| p.row);
    }
    assert!(row >= 20, "LimAmp's song went to the row ({row})");
    // Stop in the tracker stops the one playback.
    app.tracker_play(tracker, None, false);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Stopped);
    assert!(app.docs[tracker].tracker.as_ref().unwrap().following.is_none());
}

#[test]
fn the_preview_and_the_tracker_follow_each_other() {
    let path = module("e.mod");
    let (mut app, ctx) = quiet_app();
    let tracker = tracker_doc(&mut app, &path);
    let preview = preview_doc(&mut app, &path);
    // The tracker plays its song.
    let bytes = std::fs::read(&path).unwrap();
    let mut music = Music::start_silent(app.docs[tracker].id, bytes.clone(), "e.mod").unwrap();
    music.who = Who::Tracker;
    app.music = Some(music);
    app.docs[tracker].tracker.as_mut().unwrap().playing = Some(PlayKind::Song);
    app.music.as_mut().unwrap().advance(1.5);
    frames(&mut app, &ctx);
    let p = app.link_for_doc(preview, Who::Preview).expect("the preview follows the tracker");
    assert_eq!(p.who, Who::Tracker);
    assert!(p.module && p.seconds >= 1.4 && (p.order, p.row) != (0, 0), "{p:?}");
    // Its pause and its slider work the tracker's music.
    app.link_do(&p, Ctl::Toggle);
    assert!(app.music.as_ref().unwrap().state().1);
    app.link_do(&p, Ctl::SeekPlace(0, 30));
    assert_eq!(app.music.as_ref().unwrap().place().map(|p| p.row), Some(30));
    app.link_do(&p, Ctl::Resume);
    assert!(!app.music.as_ref().unwrap().state().1);
    // The other way: the preview plays, and the tracker (in front) follows it.
    app.music = None;
    preview_plays(&mut app, preview, &path);
    app.music.as_mut().unwrap().advance(2.0);
    app.active = tracker;
    frames(&mut app, &ctx);
    let tab = app.docs[tracker].tracker.as_ref().unwrap();
    assert!(tab.following.is_some() && tab.playing == Some(PlayKind::Song));
    assert!(tab.editor.row > 0 || tab.editor.position > 0);
    // Stop in the tracker stops the preview's music. Play song, held, carries on; sounding, it starts again.
    app.music.as_mut().unwrap().set_paused(true);
    frames(&mut app, &ctx);
    app.tracker_play(tracker, Some(PlayKind::Song), false);
    assert!(!app.music.as_ref().unwrap().state().1, "Play resumed it");
    frames(&mut app, &ctx);
    app.tracker_play(tracker, Some(PlayKind::Song), false);
    assert!(app.music.as_ref().unwrap().state().0 < 0.5, "Play song from the start");
    app.tracker_play(tracker, None, false);
    assert!(app.music.is_none());
}

#[test]
fn the_preview_and_the_sound_editor_follow_each_other() {
    let path = tone("f.wav");
    let (mut app, ctx) = quiet_app();
    let editor = sound_doc(&mut app, &path);
    let preview = preview_doc(&mut app, &path);
    // The editor plays the whole sound; the preview follows.
    app.sound_exec(editor, SoundCmd::Play);
    app.docs[editor].sound.as_ref().unwrap().playing.as_ref().unwrap().advance(2.0);
    frames(&mut app, &ctx);
    let p = app.link_for_doc(preview, Who::Preview).expect("the preview follows the editor");
    assert_eq!(p.who, Who::SoundEditor);
    assert!(p.seconds > 1.9 && p.sounding);
    app.link_do(&p, Ctl::Toggle);
    assert!(app.docs[editor].sound.as_ref().unwrap().playing.as_ref().unwrap().paused());
    assert!(!app.docs[editor].sound.as_ref().unwrap().is_playing(), "held, so not heard");
    app.link_do(&p, Ctl::Seek(15.0));
    assert!((app.docs[editor].sound.as_ref().unwrap().playing.as_ref().unwrap().position() as f64 - 15.0 * 8000.0).abs() < 100.0);
    app.link_do(&p, Ctl::Stop);
    assert!(app.docs[editor].sound.as_ref().unwrap().playing.is_none());
    // The other way: the preview's music, and the editor follows, pauses and seeks it.
    preview_plays(&mut app, preview, &path);
    app.music.as_mut().unwrap().advance(3.0);
    app.active = editor;
    frames(&mut app, &ctx);
    let follow = app.docs[editor].sound.as_ref().unwrap().follow.clone().expect("the editor's line follows");
    assert!(follow.sounding && follow.frame as f64 > 2.9 * 8000.0 && follow.says == "Playing in the preview");
    app.sound_exec(editor, SoundCmd::PlayToggle);
    assert!(app.music.as_ref().unwrap().state().1, "Pause from the editor");
    app.sound_exec(editor, SoundCmd::Stop);
    assert!(app.music.is_none());
}

#[test]
fn a_selection_a_loop_and_a_pattern_stay_the_views_own() {
    let path = tone("g.wav");
    let (mut app, ctx) = limamp_plays(&[&path]);
    let editor = sound_doc(&mut app, &path);
    assert!(heard_to(&app, 0.5));
    frames(&mut app, &ctx);
    // Play selection takes the speakers: LimAmp gives way, and it isn't the one playback.
    app.docs[editor].sound.as_mut().unwrap().select(1000, 4000);
    app.sound_exec(editor, SoundCmd::PlaySelection);
    frames(&mut app, &ctx);
    assert!(app.docs[editor].sound.as_ref().unwrap().is_playing());
    assert_eq!(app.limamp.state, Transport::Paused, "the speakers went to the selection");
    assert!(!app.play_link.all.iter().any(|p| p.who == Who::SoundEditor), "a selection isn't the whole file");
    // The same with a loop.
    app.docs[editor].sound.as_mut().unwrap().stop();
    app.sound_exec(editor, SoundCmd::PlayLoop);
    assert!(app.docs[editor].sound.as_ref().unwrap().is_playing() && !app.docs[editor].sound.as_ref().unwrap().play_whole);
    // Play pattern isn't sent to the playback in LimAmp.
    let path = module("g.mod");
    app.limamp_run(Act::Stop);
    let tracker = tracker_doc(&mut app, &path);
    let (mut app2, ctx2) = limamp_plays(&[&path]);
    let t2 = tracker_doc(&mut app2, &path);
    assert!(heard_to(&app2, 0.5));
    frames(&mut app2, &ctx2);
    app2.tracker_play(t2, Some(PlayKind::Pattern), false);
    frames(&mut app2, &ctx2);
    assert_eq!(app2.limamp.state, Transport::Playing, "Play pattern is the tracker's own, not LimAmp's");
    let _ = tracker;
}

#[test]
fn limamp_moving_on_ends_the_following() {
    let (a, b) = (tone("h1.wav"), tone("h2.wav"));
    let (mut app, ctx) = limamp_plays(&[&a, &b]);
    let editor = sound_doc(&mut app, &a);
    assert!(heard_to(&app, 0.5));
    frames(&mut app, &ctx);
    assert!(app.sound_follow(editor).is_some());
    app.limamp_run(Act::Next);
    // The track before was heard past 0.2 s already, so this waits for the next one itself.
    assert!(heard_file_to(&app, &b, 0.2), "LimAmp gets to the next track");
    frames(&mut app, &ctx);
    assert!(app.sound_follow(editor).is_none(), "LimAmp is on the next track now");
    let other = sound_doc(&mut app, &b);
    frames(&mut app, &ctx);
    assert!(app.sound_follow(other).is_some());
}

#[test]
fn chip_music_shares_its_song_between_the_preview_and_limamp() {
    let path = chip("i.ym");
    let (mut app, ctx) = limamp_plays(&[&path]);
    let preview = preview_doc(&mut app, &path);
    assert!(heard_to(&app, 1.0));
    frames(&mut app, &ctx);
    let p = app.link_for_doc(preview, Who::Preview).expect("the preview follows LimAmp's chip music");
    assert_eq!((p.who, p.song), (Who::LimAmp, Some(0)));
    app.link_do(&p, Ctl::Seek(10.0));
    assert!(heard_to(&app, 9.9));
    // The preview plays it, and LimAmp (held on the same file) shows its song and time.
    app.limamp_run(Act::Pause);
    frames(&mut app, &ctx);
    preview_plays(&mut app, preview, &path);
    app.music.as_mut().unwrap().advance(2.0);
    frames(&mut app, &ctx);
    let follow = app.play_link.limamp_follow.clone().expect("LimAmp follows the preview");
    assert_eq!((follow.who, follow.song), (Who::Preview, Some(0)));
    assert!(follow.seconds >= 1.9);
}

#[test]
fn the_preview_of_a_track_playing_in_limamp_shows_the_display_over_it_from_limamps_sound() {
    let path = tone("display.wav");
    let (mut app, ctx) = limamp_plays(&[&path]);
    assert!(app.open_path(&path));
    let preview = app.active;
    app.prefs.theme_music.decade = crate::decade_display::Decade::Nineties;
    ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::unique(super::music_host::DECADE_STRIP)));
    assert!(heard_to(&app, 1.0));
    frames(&mut app, &ctx);
    assert_eq!(who(&app, preview, Who::Preview), Some(Who::LimAmp));
    assert!(app.music.is_none(), "the preview didn't start a second playback");
    let linked = app.play_link.display.as_ref().expect("the display is drawn over the preview");
    assert_eq!(linked.doc, app.docs[preview].id);
    assert!(linked.display.whole_levels.levels.iter().any(|l| *l > 0.0), "LimAmp's sound is in the bars: {:?}", linked.display.whole_levels.levels);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(super::music_host::DECADE_STRIP))).is_some(), "the 1990s look is drawn");
    // Paused in LimAmp, the bars fall.
    let p = app.link_for_doc(preview, Who::Preview).unwrap();
    app.link_do(&p, Ctl::Toggle);
    for _ in 0..90 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert_eq!(app.limamp.state, Transport::Paused);
    let linked = app.play_link.display.as_ref().unwrap();
    assert!(linked.display.whole_levels.levels.iter().all(|l| *l < 0.05), "{:?}", linked.display.whole_levels.levels);
}

#[test]
fn the_1970s_deck_over_limamp_winds_the_tape_and_sends_limamp_where_it_stopped() {
    use crate::decade_display::deck::Key;
    let path = scratch("wound.mp3");
    std::fs::write(&path, b"tape").unwrap();
    let file = crate::play_link::FileId::now(&path).unwrap();
    let at = |seconds: f64, sounding: bool| Playing { file: file.clone(), who: Who::LimAmp, doc: None, seconds, order: 0, row: 0, module: false, song: None, length: Some(180.0), paused: !sounding, sounding };
    let mut deck = LinkedDeck::default();
    assert!(deck.keys(&at(30.0, true)).down(Key::Play));

    // F.FWD while it plays: LimAmp is paused, the key stays down, and the counter winds on, faster as the motor
    // spins up, while LimAmp stays where it was.
    assert_eq!(deck.press(Key::FFwd, &at(30.0, true)), vec![Ctl::Toggle]);
    let held = at(30.0, false);
    let keys = deck.keys(&held);
    assert!(keys.down(Key::FFwd) && !keys.down(Key::Play) && !keys.playing());
    let mut last = deck.time(&held);
    let mut steps = Vec::new();
    for _ in 0..60 {
        assert!(deck.tick(&held, 1.0 / 30.0).is_empty());
        let now = deck.time(&held);
        steps.push(now - last);
        last = now;
    }
    assert!(steps.windows(2).all(|w| w[1] >= w[0] - 1e-9), "speeding up: {steps:?}");
    assert!(last > 45.0 && last < 30.0 + 2.0 * crate::tape_cue::WIND_SPEED, "wound to {last}");

    // PLAY: the winding lets go, the motor runs down, then LimAmp goes there and plays on.
    assert!(deck.press(Key::Play, &held).is_empty());
    let mut sent = Vec::new();
    for _ in 0..60 {
        sent.extend(deck.tick(&held, 1.0 / 30.0));
        if !deck.winding() {
            break;
        }
    }
    // A little further on, as the motor ran down.
    let Ctl::Seek(stopped) = sent[0] else { panic!("{sent:?}") };
    assert!(sent.len() == 2 && sent[1] == Ctl::Resume && stopped > last && stopped < last + 5.0, "{sent:?}");
    assert!(deck.keys(&at(stopped, true)).playing());

    // REW, then REW again: it stops winding and stays stopped, with PLAY up, until PLAY is pressed.
    assert_eq!(deck.press(Key::Rew, &at(90.0, true)), vec![Ctl::Toggle]);
    let held = at(90.0, false);
    for _ in 0..30 {
        deck.tick(&held, 1.0 / 30.0);
    }
    assert!(deck.time(&held) < 80.0);
    assert!(deck.press(Key::Rew, &held).is_empty());
    let mut sent = Vec::new();
    while deck.winding() {
        sent.extend(deck.tick(&held, 1.0 / 30.0));
    }
    assert!(matches!(sent[..], [Ctl::Seek(s)] if s < 80.0), "{sent:?}");
    let keys = deck.keys(&at(70.0, false));
    assert!(!keys.down(Key::Play) && !keys.down(Key::Rew));
    assert_eq!(deck.press(Key::Play, &at(70.0, false)), vec![Ctl::Resume]);

    // Rewinding stops where the counter was set to 000.
    deck.zeroed(60.0);
    deck.press(Key::Rew, &at(70.0, true));
    let mut sent = Vec::new();
    for _ in 0..120 {
        sent.extend(deck.tick(&at(70.0, false), 1.0 / 30.0));
    }
    assert!(matches!(sent[..], [Ctl::Seek(s)] if (s - 60.0).abs() < 1e-6), "{sent:?}");
    deck.zeroed(0.0);

    // Rewinding to the start of the tape stops there by itself.
    deck.press(Key::Rew, &at(5.0, true));
    let held = at(5.0, false);
    let mut sent = Vec::new();
    for _ in 0..120 {
        sent.extend(deck.tick(&held, 1.0 / 30.0));
    }
    assert!(matches!(sent[..], [Ctl::Seek(s)] if s == 0.0), "{sent:?}");

    // LimAmp played by its own button while the tape winds: the deck follows it.
    deck.press(Key::FFwd, &at(20.0, false));
    deck.tick(&at(20.0, false), 0.1);
    assert!(deck.tick(&at(20.0, true), 0.1).is_empty());
    assert!(!deck.winding() && deck.keys(&at(20.0, true)).playing());
}
