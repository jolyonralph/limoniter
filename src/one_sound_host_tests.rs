//! One sound at once, in the whole window: each pair that matters, with the players' silent or fake outputs (no test
//! opens a sound device).

use super::super::tests::{app_with, draw};
use super::super::limamp_host::{Act, Transport};
use super::super::music_host::Music;
use super::*;
use crate::theme_audio::lock;
use crate::theme_music::Music as Scape;
use eframe::egui::Context;
use std::rc::Rc;

fn tone_file(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("limoniter-one-sound-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 8000u32;
    let frames: Vec<f32> = (0..rate * 20)
        .flat_map(|i| {
            let v = (i as f32 * 300.0 / rate as f32 * std::f32::consts::TAU).sin() * 0.5;
            [v, v]
        })
        .collect();
    // Each call its own file: the tests run side by side, and one rewriting a file another's LimAmp is opening
    // made that one stop.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("{n}-{name}"));
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

fn wav_bytes() -> Vec<u8> {
    let frames: Vec<f32> = (0..8000 * 10).flat_map(|i| [(i as f32 * 0.05).sin() * 0.4; 2]).collect();
    crate::music_export::wav(&frames, 8000)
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

/// LimAmp playing one tone.
fn limamp_playing() -> (Limoniter, Context) {
    let (mut app, ctx) = quiet_app();
    app.limamp_run(Act::Toggle);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().push(tone_file("one.wav"));
    draw(&mut app, &ctx, Vec::new());
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    (app, ctx)
}

/// A tab's music (what the side Preview panel plays): the tab's own document id.
fn tab_music(app: &mut Limoniter) {
    let id = app.docs[app.active].id;
    app.music = Some(Music::start_silent(id, wav_bytes(), "t.wav").unwrap());
}

#[test]
fn the_synthesizer_is_played_along_with_limamp() {
    let (mut app, ctx) = limamp_playing();
    app.show_synth();
    frames(&mut app, &ctx);
    let inputs = crate::midi_in::Inputs::made_up(&crate::midi_in::MadeUp::default());
    let mut engine = app.synth_tab().unwrap().playing.test(&inputs);
    app.synth_tab().unwrap().press(crate::synth::Held::Midi, 60, 100);
    let (mut left, mut right) = (vec![0.0; 4800], vec![0.0; 4800]);
    engine.render(&mut left, &mut right);
    assert!(app.synth_tab().unwrap().is_sounding());
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing, "the music goes on under the notes");
    // And beginning the music again doesn't end them.
    app.limamp_run(Act::Pause);
    frames(&mut app, &ctx);
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(app.synth_tab().unwrap().is_held(60));
}

#[test]
fn the_side_preview_pauses_limamp_which_plays_on_when_asked() {
    let (mut app, ctx) = limamp_playing();
    tab_music(&mut app);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused, "LimAmp gave way");
    assert!(app.music.as_ref().unwrap().is_sounding(), "the preview is the sound");
    // The person plays LimAmp again: now it's the newest, and the preview stops.
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(!app.music.as_ref().is_some_and(Music::is_sounding), "the preview gave way");
}

fn audioscape_app() -> (Limoniter, Context) {
    let (mut app, ctx) = quiet_app();
    let mut theme = (*app.themes.documents[0]).clone();
    theme.name = "Rainy".to_string();
    app.themes.documents.push(Rc::new(theme));
    let made = app.themes.audioscapes.add("Rainy", Scape { files: vec![tone_file("rain.wav")], ..Scape::default() });
    app.themes.audioscapes.link("Rainy", &made);
    app.doc().theme_override = Some("Rainy".into());
    app.prefs.theme_music.on = true;
    app.prefs.theme_music.paused = false;
    app.theme_music.paused = false;
    app.prefs.theme_music.pause_behind = false;
    frames(&mut app, &ctx);
    (app, ctx)
}

#[test]
fn the_audioscape_is_held_under_the_side_preview_and_comes_back_after() {
    let (mut app, ctx) = audioscape_app();
    assert!(!lock(&app.theme_music.engine.mixer).settings().paused, "the Audioscape plays");
    tab_music(&mut app);
    frames(&mut app, &ctx);
    assert!(lock(&app.theme_music.engine.mixer).settings().paused, "held, not just quieter");
    assert!(!lock(&app.theme_music.engine.mixer).settings().ducked);
    // The preview ends: the Audioscape waits a moment, then fades back in.
    app.music = None;
    frames(&mut app, &ctx);
    assert!(lock(&app.theme_music.engine.mixer).settings().paused, "still waiting");
    app.one_sound.last_other = Some(std::time::Instant::now() - std::time::Duration::from_secs(5));
    frames(&mut app, &ctx);
    assert!(!lock(&app.theme_music.engine.mixer).settings().paused, "it carries on");
}

#[test]
fn a_new_audioscape_preview_pauses_limamp() {
    let (mut app, ctx) = limamp_playing();
    let made = app.themes.audioscapes.add("Calm", Scape { files: vec![tone_file("calm.wav")], ..Scape::default() });
    app.start_audioscape_preview(&made, None);
    app.dialog = super::super::Dialog::Themes(Default::default());
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused);
}

fn wave() -> crate::sound_edit::Wave {
    crate::sound_edit::Wave { rate: 8000.0, chans: vec![(0..16000).map(|i| (i as f32 * 0.05).sin() * 0.4).collect()] }
}

#[test]
fn the_sound_editors_play_and_limamp_give_way_to_each_other() {
    let (mut app, ctx) = limamp_playing();
    app.new_document();
    app.sound_open_bytes(&wav_bytes(), "tone.wav", None);
    frames(&mut app, &ctx);
    let at = app.active;
    let player = crate::sound_play::Player::new(&wave(), 0, 16000, false);
    app.docs[at].sound.as_mut().unwrap().playing = Some(crate::sound_play::Playback::silent(player));
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused, "LimAmp gave way to the editor");
    assert!(app.docs[at].sound.as_ref().unwrap().is_playing());
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert!(!app.docs[at].sound.as_ref().unwrap().is_playing(), "the editor's play stopped for LimAmp");
}

#[test]
fn the_sound_effects_designer_pauses_limamp() {
    let (mut app, ctx) = limamp_playing();
    let mut editor = crate::sfx_designer::Editor::default();
    editor.play_silent(vec![0.1; 44_100]);
    app.sound_effects = Some(Box::new(editor));
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused);
    assert!(app.sound_effects.as_ref().unwrap().is_playing());
}

fn spectrum() -> crate::zx_machine::BuiltIn {
    let run = crate::running::Runnable::from_listing(&["10 PAUSE 0"], crate::basic::Machine::Spectrum, "test").unwrap();
    crate::zx_machine::BuiltIn::start_with(&run, Some(crate::speaker::Speaker::fake())).unwrap()
}

fn run_machine(app: &mut Limoniter, machine: crate::zx_machine::BuiltIn) {
    let doc_id = app.docs[app.active].id;
    let run = crate::running::Runnable::from_listing(&["10 PAUSE 0"], crate::basic::Machine::Spectrum, "test").unwrap();
    app.running.sessions.push(super::super::run_host::Session { target: "Built in".into(), machine: run.machine, file: run.name.clone(), kind: SessionKind::BuiltIn { machine: Box::new(machine), doc_id, run: Box::new(run), texture: None, error: None }, started: std::time::Instant::now() });
}

fn machine_hushed(app: &Limoniter) -> bool {
    matches!(&app.running.sessions[0].kind, SessionKind::BuiltIn { machine, .. } if !machine.heard())
}

#[test]
fn a_machine_started_over_limamp_takes_the_speakers_and_gives_them_back() {
    let (mut app, ctx) = limamp_playing();
    run_machine(&mut app, spectrum());
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Paused, "the machine is the newest");
    assert!(!machine_hushed(&app));
    // LimAmp played again: it's newest, and the machine is muted (it keeps running).
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(machine_hushed(&app), "muted for LimAmp");
    assert_eq!(app.running.sessions.len(), 1, "but still running");
    // LimAmp stops: the machine is heard again.
    app.limamp_run(Act::Stop);
    frames(&mut app, &ctx);
    assert!(!machine_hushed(&app), "heard again");
}

#[test]
fn a_game_is_hushed_under_a_newer_sound_and_heard_again_after() {
    let (mut app, ctx) = quiet_app();
    app.open_gamekit(crate::gamekit::game::Game::new_platformer("Test"), None);
    let at = app.active;
    {
        let tab = app.docs[at].gamekit.as_mut().unwrap();
        let mut play = crate::gamekit::play::Play::new(&tab.game);
        play.audio.fake_voice();
        tab.play = Some(Box::new(play));
    }
    let sounding = |app: &Limoniter| app.docs[at].gamekit.as_ref().unwrap().play.as_ref().unwrap().audio.sounding();
    frames(&mut app, &ctx);
    assert!(sounding(&app), "the game is heard");
    // LimAmp is played: it's newer, and the game is hushed (it keeps running).
    app.limamp_run(Act::Toggle);
    let name = app.limamp.prefs.list.name().to_string();
    app.limamp.own.get_mut(&name).unwrap().push(tone_file("game.wav"));
    draw(&mut app, &ctx, Vec::new());
    app.limamp_run(Act::Play);
    frames(&mut app, &ctx);
    assert_eq!(app.limamp.state, Transport::Playing);
    assert!(!sounding(&app), "hushed for LimAmp");
    assert!(app.docs[at].gamekit.as_ref().unwrap().play.is_some(), "still running");
    app.limamp_run(Act::Stop);
    frames(&mut app, &ctx);
    app.docs[at].gamekit.as_mut().unwrap().play.as_mut().unwrap().audio.fake_voice();
    frames(&mut app, &ctx);
    assert!(sounding(&app), "heard again");
}

#[test]
fn a_recording_monitor_gives_way_and_is_turned_off() {
    let (mut app, ctx) = quiet_app();
    app.new_document();
    app.sound_open_bytes(&wav_bytes(), "tone.wav", None);
    frames(&mut app, &ctx);
    let at = app.active;
    let mut rb = super::super::sound_edit_screen::RecordBox { devices: Vec::new(), device: 0, stereo: false, rate: 44_100.0, monitor: true, recorder: Some(crate::sound_record::Recorder::fake(44_100.0, false)), level: 0.0, seconds: 0.0, error: String::new(), done: None };
    rb.monitor = true;
    app.docs[at].sound.as_mut().unwrap().dialog = Some(super::super::sound_edit_screen::Dlg::Record(Box::new(rb)));
    frames(&mut app, &ctx);
    assert!(matches!(&app.docs[at].sound.as_ref().unwrap().dialog, Some(super::super::sound_edit_screen::Dlg::Record(rb)) if rb.monitoring()));
    // A preview starts: it's newer, and the monitor is turned off.
    tab_music(&mut app);
    frames(&mut app, &ctx);
    assert!(matches!(&app.docs[at].sound.as_ref().unwrap().dialog, Some(super::super::sound_edit_screen::Dlg::Record(rb)) if !rb.monitoring()));
}

#[test]
fn keys_pressed_to_hear_their_delay_go_nowhere_else() {
    use super::super::Dialog;
    use eframe::egui::{Event, Key, Modifiers};
    let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let (mut app, ctx) = quiet_app();
    let state = super::super::settings::WindowState { find: "measure the delay".into(), delay: Box::new(crate::sound_delay::Tester::listening_for_test()), ..Default::default() };
    app.dialog = Dialog::Settings(state);
    let listens = |app: &Limoniter| match &app.dialog {
        Dialog::Settings(state) => Some((state.delay.listens(), state.find.clone())),
        _ => None,
    };
    let find = "measure the delay".to_string();
    draw(&mut app, &ctx, vec![key(Key::A), Event::Text("a".into())]);
    assert_eq!(listens(&app), Some((true, find.clone())));
    // Escape ends the listening; the next one closes Settings, as ever.
    draw(&mut app, &ctx, vec![key(Key::Escape)]);
    assert_eq!(listens(&app), Some((false, find)));
    draw(&mut app, &ctx, vec![key(Key::Escape)]);
    assert_eq!(listens(&app), None);
}
