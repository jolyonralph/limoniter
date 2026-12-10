//! The preview's display over music in the Decade slider's looks: drawn from a sound playing with no speakers.

use super::super::tests::{app_with, draw};
use super::*;
use crate::decade_display::Decade;
use eframe::egui::Context;

/// The made-up music the pictures use, open in a tab and playing silently from two seconds in.
fn playing() -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    app.open_bytes_as_new("Decades.wav", crate::decade_display::demo::sound());
    app.play_silent_at(2.0);
    assert!(app.music.as_ref().is_some_and(|m| m.is_sounding()), "{:?}", app.music_note);
    (app, ctx)
}

fn strip(ctx: &Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(DECADE_STRIP)))
}

fn click(app: &mut Limoniter, ctx: &Context, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![button(true)]);
    draw(app, ctx, vec![button(false)]);
    draw(app, ctx, Vec::new());
}

#[test]
fn a_click_on_the_1990s_look_swaps_spectra_and_oscilloscopes_and_is_remembered() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Nineties;
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    let rect = strip(&ctx).expect("the 1990s look is drawn over the music");
    assert!(!app.prefs.theme_music.decade_scope);
    click(&mut app, &ctx, rect.center());
    assert!(app.prefs.theme_music.decade_scope, "a click shows the oscilloscopes");
    assert!(app.current_settings().contains("spectrum_decade_scope=true"), "and is kept with the settings");
    click(&mut app, &ctx, rect.center());
    assert!(!app.prefs.theme_music.decade_scope, "another, the spectra again");
    assert!(app.current_settings().contains("spectrum_decade=1990s\nspectrum_decade_scope=false"));
    // In another look a click does what it always did: nothing.
    app.prefs.theme_music.decade = Decade::Tens;
    draw(&mut app, &ctx, Vec::new());
    click(&mut app, &ctx, strip(&ctx).unwrap().center());
    assert!(!app.prefs.theme_music.decade_scope);
}

#[test]
fn the_1980s_look_is_the_text_spectrum_and_the_others_draw_in_its_place() {
    let (mut app, ctx) = playing();
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(strip(&ctx).is_none(), "the 1980s is the text spectrum, drawn as text");
    app.prefs.theme_music.decade = Decade::Seventies;
    for _ in 0..10 {
        draw(&mut app, &ctx, Vec::new());
    }
    let rect = strip(&ctx).expect("the 1970s look takes the strip");
    assert!(rect.height() >= 56.0 && rect.width() > 100.0, "{rect:?}");
    let music = app.music.as_ref().unwrap();
    assert!(music.recent[0].len() >= 1024, "the looks are given the latest sound");
    assert!(music.looks.settling(Decade::Seventies) || music.is_sounding());
    // Switched off, neither shows.
    app.prefs.theme_music.text_spectrum = false;
    ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::unique(DECADE_STRIP)));
    draw(&mut app, &ctx, Vec::new());
    assert!(strip(&ctx).is_none());
}

#[test]
fn the_made_up_music_carries_its_cover_for_the_2010s_glass() {
    let info = crate::sound::info(&crate::decade_display::demo::sound(), "Decades.wav").unwrap();
    assert!(info.cover.is_some());
    assert_eq!((info.channels, info.rate), (2, crate::decade_display::demo::RATE));
    let (mut app, _) = playing();
    assert!(app.music.as_mut().is_some_and(|m| m.looks.has_cover()));
}
