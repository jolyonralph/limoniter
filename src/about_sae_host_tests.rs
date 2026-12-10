//! The hidden About intro in the window: S A E in the About box switches it and its music, closing the box ends it.
//! No test opens a sound device (the music is started with no speakers).

use super::super::tests::{app_with, draw};
use super::super::{Dialog, Limoniter};
use eframe::egui::{Context, Event, Key, Modifiers};

/// A key pressed and let go again, as a person's finger does it.
fn tap(key: Key) -> Vec<Event> {
    [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).to_vec()
}

fn about_open() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.about();
    draw(&mut app, &ctx, vec![]);
    assert!(matches!(app.dialog, Dialog::About { .. }));
    (app, ctx)
}

/// S A E typed: the usual intro starts to fade out.
fn type_sae_only(app: &mut Limoniter, ctx: &Context) {
    for k in [Key::S, Key::A, Key::E] {
        draw(app, ctx, tap(k));
    }
}

/// S A E typed and the fade let run its course, so the SAE intro and its music have begun.
fn type_sae(app: &mut Limoniter, ctx: &Context) {
    type_sae_only(app, ctx);
    app.about_sae.fade_from = Some(-1000.0);
    draw(app, ctx, vec![]);
}

#[test]
fn s_a_e_switches_the_intro_and_the_music_on_and_off() {
    let (mut app, ctx) = about_open();
    assert!(!app.about_sae.on);
    type_sae(&mut app, &ctx);
    assert!(app.about_sae.on && app.about_sae.music.is_some(), "the music starts");
    assert!(matches!(app.dialog, Dialog::About { .. }));
    type_sae_only(&mut app, &ctx);
    assert!(!app.about_sae.on && app.about_sae.music.is_none(), "and stops");
}

#[test]
fn closing_the_box_stops_it_and_the_next_opening_is_the_usual_intro() {
    let (mut app, ctx) = about_open();
    type_sae(&mut app, &ctx);
    assert!(app.about_sae.on);
    app.dialog = Dialog::None;
    draw(&mut app, &ctx, vec![]);
    assert!(!app.about_sae.on && app.about_sae.music.is_none());
    app.about();
    draw(&mut app, &ctx, vec![]);
    assert!(!app.about_sae.on, "the usual intro");
}

#[test]
fn the_usual_intro_fades_out_before_the_sae_intro_starts() {
    use crate::about_sae::FADE_OUT_SECONDS;
    let (mut app, ctx) = about_open();
    type_sae_only(&mut app, &ctx);
    // Typed: no music yet, and the usual intro is the one drawn, fading.
    assert!(!app.about_sae.on && app.about_sae.music.is_none());
    let from = app.about_sae.fade_from.expect("the fade has begun");
    assert_eq!(app.about_sae.fade(from), Some(0.0));
    let half = app.about_sae.fade(from + FADE_OUT_SECONDS / 2.0).unwrap();
    assert!((half - 0.5).abs() < 1e-6);
    assert_eq!(app.about_sae.fade(from + FADE_OUT_SECONDS * 3.0), Some(1.0));
    assert!(app.about_sae.position(from).is_none(), "still the usual intro");
    // Part-way through it is still drawn, but dimmer: the same shapes and a black veil over them.
    let shapes = |dim: f32| {
        let mut count = 0;
        let mut veil = 0u8;
        let output = ctx.run_ui(super::super::tests::input(vec![]), |ui| crate::about_demo::show_dimmed(ui, "Hello", dim));
        for clipped in &output.shapes {
            count += 1;
            if let eframe::egui::Shape::Rect(rect) = &clipped.shape
                && rect.fill.a() > 0
                && rect.fill.a() < 255
                && rect.fill.r() == 0
            {
                veil = veil.max(rect.fill.a());
            }
        }
        (count, veil)
    };
    let (full_count, full_veil) = shapes(0.0);
    let (half_count, half_veil) = shapes(0.5);
    assert!(half_count > full_count / 2 && half_count >= full_count, "the intro is still drawn: {half_count} of {full_count}");
    assert!(half_veil > full_veil && (120..=135).contains(&half_veil), "dimmer: {half_veil}");
    // Once the fade is over the SAE intro is showing, with its music.
    app.about_sae.fade_from = Some(from - FADE_OUT_SECONDS - 0.1);
    draw(&mut app, &ctx, vec![]);
    assert!(app.about_sae.on && app.about_sae.music.is_some());
    assert!(app.about_sae.fade(from + 100.0).is_none() && app.about_sae.position(0.0).is_some());
    // Typing it again in the middle of the fade goes back to the usual intro.
    let (mut app, ctx) = about_open();
    type_sae_only(&mut app, &ctx);
    type_sae_only(&mut app, &ctx);
    assert!(!app.about_sae.on && app.about_sae.fade_from.is_none());
}

#[test]
fn other_keys_do_nothing_and_the_picture_follows_the_music() {
    let (mut app, ctx) = about_open();
    for k in [Key::S, Key::E, Key::A, Key::X] {
        draw(&mut app, &ctx, tap(k));
    }
    assert!(!app.about_sae.on);
    type_sae(&mut app, &ctx);
    let at = |app: &Limoniter| app.about_sae.position(0.0).unwrap();
    assert!(at(&app) < 0.01);
    app.about_sae.music.as_mut().unwrap().advance(3.0);
    assert!((at(&app) - 3.0).abs() < 0.1, "the position is the music's: {}", at(&app));
}

#[test]
fn the_typed_letters_do_not_reach_the_editor_behind() {
    let (mut app, ctx) = about_open();
    for k in [Key::S, Key::A, Key::E] {
        draw(&mut app, &ctx, [tap(k), vec![Event::Text(format!("{k:?}").to_lowercase())]].concat());
    }
    assert_eq!(app.docs[app.active].text.all_lines().concat(), "");
}

#[test]
fn another_sound_has_the_intro_give_way() {
    let (mut app, ctx) = about_open();
    type_sae(&mut app, &ctx);
    app.about_sae.music.as_mut().unwrap().advance(0.5);
    assert!(app.sounds_heard_for_test().contains(&crate::one_sound::Kind::AboutDemo));
    app.silence(crate::one_sound::Kind::AboutDemo);
    assert!(!app.about_sae.on);
}

#[test]
fn the_notes_files_never_mention_it() {
    for file in ["FEATURES.md", "IDEAS.md", "WHATS-NEW.md"] {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap_or_default().to_lowercase();
        assert!(!text.contains("easter egg") && !text.contains("type s a e") && !text.contains("typing s a e") && !text.contains("about_sae") && !text.contains("about-sae"), "{file}");
    }
}

/// The intro's time, and how many songs the music says have finished.
fn now(app: &Limoniter) -> (f64, u64) {
    (app.about_sae.position(0.0).unwrap(), app.about_sae.music.as_ref().unwrap().songs_finished())
}

/// Plays the silent music on by `seconds`, in pieces as the window would.
fn play(app: &mut Limoniter, seconds: f64) {
    let mut left = seconds;
    while left > 0.0 {
        let step = left.min(5.0);
        app.about_sae.music.as_mut().unwrap().advance(step);
        left -= step;
    }
}

#[test]
fn the_second_song_follows_the_first_then_a_silent_gap_and_the_first_again_with_the_time_going_on() {
    use crate::about_sae::{GAP_SECONDS, SONGS, cycle_seconds, locate};
    let (mut app, ctx) = about_open();
    type_sae(&mut app, &ctx);
    let mut elapsed = 0.0;
    // Up to just before the first song ends: still the first, and the time is what has been played.
    let one = SONGS[0].seconds;
    play(&mut app, one - 1.0);
    elapsed += one - 1.0;
    let (at, finished) = now(&app);
    assert_eq!(finished, 0);
    assert!((at - elapsed).abs() < 0.1, "{at} against {elapsed}");
    assert_eq!(locate(at).song, 0);
    // Past its end: the second song is playing, and the time went on.
    play(&mut app, 3.0);
    elapsed += 3.0;
    let (at, finished) = now(&app);
    assert_eq!(finished, 1, "the first song has finished");
    assert!((at - elapsed).abs() < 0.2, "{at} against {elapsed}");
    assert_eq!(locate(at).song, 1);
    assert!((locate(at).t - 2.0).abs() < 0.2, "two seconds into it: {}", locate(at).t);
    // To just before the second song's end, and past it: the silent gap.
    let two = SONGS[1].seconds;
    play(&mut app, two - 2.0 - 1.0);
    elapsed += two - 2.0 - 1.0;
    assert_eq!(now(&app).1, 1);
    play(&mut app, 2.0);
    elapsed += 2.0;
    let (at, finished) = now(&app);
    assert_eq!(finished, 2, "the second song has finished");
    assert!((at - elapsed).abs() < 0.3, "{at} against {elapsed}");
    assert_eq!(locate(at).song, 2, "in the gap");
    // Through the gap: the first song again, exactly one round on.
    play(&mut app, GAP_SECONDS - 1.0 + 2.0);
    elapsed += GAP_SECONDS - 1.0 + 2.0;
    let (at, finished) = now(&app);
    assert_eq!(finished, 3, "the gap is over");
    assert!((at - elapsed).abs() < 0.3, "{at} against {elapsed}");
    assert!((at - cycle_seconds() - 2.0).abs() < 0.3, "two seconds into the second round: {at}");
    assert_eq!(locate(at).song, 0);
}

#[test]
fn the_equaliser_levels_come_from_the_music_and_with_no_sound_from_the_position() {
    let (mut app, ctx) = about_open();
    type_sae(&mut app, &ctx);
    // Nothing played yet: made up from the position, the same each time.
    let first = app.about_sae.look(0.0).unwrap();
    assert_eq!(first, app.about_sae.look(0.0).unwrap());
    assert_eq!(first.1, crate::about_sae::made_up_levels(first.0));
    // Once the music has played, they come from what it played (the tap), and follow it as it goes on.
    play(&mut app, 30.0);
    let (_, heard) = app.about_sae.look(1.0).unwrap();
    assert_ne!(heard, crate::about_sae::made_up_levels(30.0));
    assert!(heard.bars.iter().any(|b| *b > 0.0), "{heard:?}");
    let tap = app.about_sae.music.as_ref().unwrap().tap_samples().unwrap();
    let mut expected = crate::about_sae::Levels::default();
    expected.update(&crate::about_sae::bands(&tap.0, tap.1), 1.0 / 60.0);
    assert_eq!(heard.bars, expected.bars);
}

#[test]
fn s_u_n_o_opens_the_two_songs_as_tabs_to_save_and_closes_the_box() {
    let (mut app, ctx) = about_open();
    let before = app.docs.len();
    for k in [Key::S, Key::U, Key::N, Key::O] {
        draw(&mut app, &ctx, tap(k));
    }
    draw(&mut app, &ctx, vec![]);
    assert!(!matches!(app.dialog, Dialog::About { .. }), "the box closes, so the tabs are in view");
    let names: Vec<String> = app.docs.iter().map(|d| d.untitled.clone()).collect();
    assert!(names.iter().any(|n| n == "Share and Enjoy.mp3"), "{names:?}");
    assert!(names.iter().any(|n| n == "High as the Aces.mp3"), "{names:?}");
    assert!(app.docs.len() > before);
    assert!(!app.about_sae.on, "the intro isn't started by it");
}
