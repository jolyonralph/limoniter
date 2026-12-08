//! The strip in the window, and the courtesy through the whole frame, with a fake session (no D-Bus, no Windows).

use super::super::limamp_host::{Act, Transport};
use super::super::tests::{app_with, draw};
use super::*;
use crate::now_playing::Cover;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

fn spotify(playing: bool) -> Track {
    Track { app: "Spotify".into(), title: "Blue Monday".into(), artist: "New Order".into(), album: "Power, Corruption & Lies".into(), playing, position: Some(Duration::from_secs(83)), length: Some(Duration::from_secs(449)), cover: None }
}

fn with_session(track: Option<Track>) -> (Limoniter, Context, Receiver<Command>) {
    let (mut app, ctx) = app_with("");
    let (np, commands) = NowPlaying::for_test();
    np.set(track);
    app.now_playing = np;
    (app, ctx, commands)
}

fn painted(ctx: &Context, app: &mut Limoniter) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let output = draw(app, ctx, Vec::new());
    let mut out = Vec::new();
    output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut out));
    out
}

fn rect(ctx: &Context, name: &str) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(name)))
}

fn click(app: &mut Limoniter, ctx: &Context, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![button(true)]);
    draw(app, ctx, vec![button(false)]);
    draw(app, ctx, Vec::new());
}

#[test]
fn the_strip_shows_the_title_and_artist_and_hides_without_a_session() {
    let (mut app, ctx, _) = with_session(Some(spotify(true)));
    draw(&mut app, &ctx, Vec::new());
    assert!(painted(&ctx, &mut app).iter().any(|t| t == "Blue Monday \u{B7} New Order"));
    assert!(rect(&ctx, "test-now-playing-play").is_some());
    let (mut none, ctx, _) = with_session(None);
    draw(&mut none, &ctx, Vec::new());
    assert!(!painted(&ctx, &mut none).iter().any(|t| t.contains("Blue Monday")));
    assert!(rect(&ctx, "test-now-playing-play").is_none(), "no buttons without a session");
}

#[test]
fn it_can_be_turned_off() {
    let (mut app, ctx, _) = with_session(Some(spotify(true)));
    app.prefs.theme_music.now_playing = false;
    draw(&mut app, &ctx, Vec::new());
    assert!(!painted(&ctx, &mut app).iter().any(|t| t.contains("Blue Monday")));
    assert!(rect(&ctx, "test-now-playing-next").is_none());
}

#[test]
fn the_buttons_send_their_commands() {
    let (mut app, ctx, commands) = with_session(Some(spotify(true)));
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    for (name, want) in [("test-now-playing-back", Command::Previous), ("test-now-playing-play", Command::Pause), ("test-now-playing-next", Command::Next)] {
        let at = rect(&ctx, name).unwrap_or_else(|| panic!("{name} is drawn")).center();
        click(&mut app, &ctx, at);
        assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(want), "{name}");
    }
    // Paused, the middle button plays.
    app.now_playing.set(Some(spotify(false)));
    draw(&mut app, &ctx, Vec::new());
    let at = rect(&ctx, "test-now-playing-play").unwrap().center();
    click(&mut app, &ctx, at);
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Play));
}

#[test]
fn clicking_the_title_opens_the_album_and_position() {
    let (mut app, ctx, _) = with_session(Some(spotify(true)));
    draw(&mut app, &ctx, Vec::new());
    let at = rect(&ctx, "test-now-playing-title").expect("the title is drawn").center();
    click(&mut app, &ctx, at);
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t == "Album: Power, Corruption & Lies"), "{words:?}");
    assert!(words.iter().any(|t| t == "1:23 / 7:29"));
    assert!(words.iter().any(|t| t == "Playing in Spotify"));
}

#[test]
fn a_narrow_window_shrinks_the_strip_to_its_buttons_and_then_hides_it() {
    let (mut app, ctx, _) = with_session(Some(spotify(true)));
    let at_width = |app: &mut Limoniter, ctx: &Context, w: f32| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, 700.0))), ..Default::default() };
        for _ in 0..2 {
            ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::unique("test-now-playing-title")));
            ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::unique("test-now-playing-play")));
            let _ = ctx.run_ui(input.clone(), |ui| app.draw_frame(ui));
        }
        (rect(ctx, "test-now-playing-title").is_some(), rect(ctx, "test-now-playing-play").is_some())
    };
    let seen: Vec<(f32, (bool, bool))> = (0..=20).map(|i| 1600.0 - 50.0 * i as f32).map(|w| (w, at_width(&mut app, &ctx, w))).collect();
    assert_eq!(seen[0].1, (true, true), "wide: the whole strip");
    assert!(seen.iter().any(|(_, s)| *s == (false, true)), "somewhere between it is only the buttons: {seen:?}");
    assert_eq!(seen[20].1, (false, false), "narrow: hidden");
    assert!(seen.iter().all(|(_, s)| *s != (true, false)), "never a title without its buttons");
    // And it only gets smaller as the window does.
    let rank = |s: (bool, bool)| u8::from(s.0) + u8::from(s.1);
    assert!(seen.windows(2).all(|w| rank(w[1].1) <= rank(w[0].1)), "{seen:?}");
}

/// Limoniter's own sound: LimAmp playing a short tone file would need a device, so the arbiter's input is used directly.
fn tick(app: &mut Limoniter, ctx: &Context, sounding: bool) {
    let heard: Vec<Kind> = if sounding { vec![Kind::TabMusic] } else { Vec::new() };
    app.now_playing_tick(ctx, &heard);
}

#[test]
fn another_programs_music_is_paused_while_limoniter_plays_and_resumed_after() {
    let (mut app, ctx, commands) = with_session(Some(spotify(true)));
    tick(&mut app, &ctx, true);
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
    app.now_playing.set(Some(spotify(false)));
    tick(&mut app, &ctx, true);
    tick(&mut app, &ctx, false);
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Play));
}

#[test]
fn nothing_is_paused_when_the_setting_is_off_or_the_person_has_changed_it() {
    let (mut app, ctx, commands) = with_session(Some(spotify(true)));
    app.prefs.theme_music.pause_others = false;
    tick(&mut app, &ctx, true);
    tick(&mut app, &ctx, false);
    assert!(commands.recv_timeout(Duration::from_millis(200)).is_err(), "off: nothing sent");
    let (mut app, ctx, commands) = with_session(Some(spotify(true)));
    tick(&mut app, &ctx, true);
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
    // The person chose another track while Limoniter played.
    let mut other = spotify(false);
    other.title = "Another".into();
    app.now_playing.set(Some(other));
    tick(&mut app, &ctx, true);
    tick(&mut app, &ctx, false);
    assert!(commands.recv_timeout(Duration::from_millis(200)).is_err(), "changed: not resumed");
}

#[test]
fn a_whole_frame_pauses_the_other_program_when_limamp_plays() {
    let (mut app, ctx, commands) = with_session(Some(spotify(true)));
    app.prefs.fade_window_theme = false;
    app.prefs.window_follows_document = false;
    // LimAmp "playing" with no device: the state the arbiter looks at.
    app.limamp_run(Act::Toggle);
    app.limamp.state = Transport::Playing;
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
}

#[test]
fn a_cover_is_drawn_when_there_is_one() {
    let mut track = spotify(true);
    track.cover = Some(Cover { key: "c".into(), art: Art::Pixels([2, 2], Arc::new(vec![200; 16])) });
    let (mut app, ctx, _) = with_session(Some(track.clone()));
    draw(&mut app, &ctx, Vec::new());
    assert!(cover_texture(&ctx, &track).is_some());
    assert!(cover_texture(&ctx, &spotify(true)).is_none());
}
