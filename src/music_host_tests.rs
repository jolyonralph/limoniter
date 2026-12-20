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
    // On the left display (the middle may hold LimAmp's time and buttons).
    let display = rect.left_center() + egui::vec2(rect.width() * 0.25, 0.0);
    assert!(!app.prefs.theme_music.decade_scope);
    click(&mut app, &ctx, display);
    assert!(app.prefs.theme_music.decade_scope, "a click shows the oscilloscopes");
    assert!(app.current_settings().contains("spectrum_decade_scope=true"), "and is kept with the settings");
    click(&mut app, &ctx, display);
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
    assert!(music.display.recent[0].len() >= 1024, "the looks are given the latest sound");
    assert!(music.display.looks.settling(Decade::Seventies) || music.is_sounding());
}

fn rect(ctx: &Context, name: &str) -> egui::Rect {
    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(name))).unwrap_or_else(|| panic!("{name} is drawn"))
}

fn frames(app: &mut Limoniter, ctx: &Context, n: usize) {
    for _ in 0..n {
        draw(app, ctx, Vec::new());
    }
}

fn wheel(app: &mut Limoniter, ctx: &Context, at: egui::Pos2, notches: f32) {
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, notches), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: egui::Modifiers::NONE }]);
    draw(app, ctx, Vec::new());
}

#[test]
fn the_2000s_presets_light_the_display_in_their_colours_and_it_is_kept() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Noughties;
    frames(&mut app, &ctx, 3);
    let presets = rect(&ctx, crate::decade_display::car::PRESETS_RECT);
    for n in [2usize, 5, 0] {
        let at = egui::pos2(presets.left() + presets.width() * ((n % 3) as f32 + 0.5) / 3.0, presets.top() + presets.height() * ((n / 3) as f32 + 0.5) / 2.0);
        click(&mut app, &ctx, at);
        assert_eq!(app.prefs.theme_music.car_colour, n as u8, "button {}", n + 1);
        assert!(app.current_settings().contains(&format!("spectrum_car_colour={n}")));
    }
}

#[test]
fn the_2000s_knob_turns_the_volume_by_detents_and_its_middle_mutes() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Noughties;
    frames(&mut app, &ctx, 3);
    let knob = rect(&ctx, crate::decade_display::car::KNOB_RECT);
    assert_eq!(app.prefs.theme_music.preview_volume, 100);
    // Two notches of the wheel down: two detents quieter, with a click for each, heard as the next sound is mixed.
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(knob.center())]);
    draw(&mut app, &ctx, vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -2.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: egui::Modifiers::NONE }]);
    assert_eq!(app.prefs.theme_music.preview_volume, 90);
    assert!(app.current_settings().contains("preview_volume=90"));
    {
        let shared = lock(&app.music.as_ref().unwrap().shared);
        assert!((shared.level.gain - 0.81).abs() < 1e-4, "{}", shared.level.gain);
        assert_eq!(shared.level.clicks, 2, "the detents click");
    }
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(lock(&app.music.as_ref().unwrap().shared).level.clicks, 0, "and are heard");
    // Dragged a quarter turn anticlockwise round its rim: six or seven detents down.
    let (c, r) = (knob.center(), knob.width() / 2.0 - 4.0);
    let at = |degrees: f32| c + egui::vec2(degrees.to_radians().sin(), -degrees.to_radians().cos()) * r;
    let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at(0.0))]);
    draw(&mut app, &ctx, vec![press(at(0.0), true)]);
    for step in 1..=9 {
        draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at(-10.0 * step as f32))]);
    }
    draw(&mut app, &ctx, vec![press(at(-90.0), false)]);
    let volume = app.prefs.theme_music.preview_volume;
    assert!((55..=60).contains(&volume), "{volume}");
    // Pressed in the middle, it mutes, and again, it doesn't.
    click(&mut app, &ctx, c);
    assert!(lock(&app.music.as_ref().unwrap().shared).level.muted);
    click(&mut app, &ctx, c);
    assert!(!lock(&app.music.as_ref().unwrap().shared).level.muted);
    // The Sound menu's volume is the same one.
    assert_eq!(app.prefs.theme_music.preview_volume, volume);
}

#[test]
fn the_2000s_faceplate_comes_off_with_its_release_button_and_a_click_puts_it_back() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Noughties;
    frames(&mut app, &ctx, 3);
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::car::RELEASE_RECT).center());
    let car = |app: &mut Limoniter| (app.music.as_mut().unwrap().display.looks.car().detached, app.music.as_mut().unwrap().display.looks.car().off);
    assert!(car(&mut app).0, "off it comes");
    frames(&mut app, &ctx, 20);
    assert_eq!(car(&mut app), (true, 1.0), "and has fallen away");
    // The chassis isn't the faceplate: its knob does nothing now.
    let volume = app.prefs.theme_music.preview_volume;
    wheel(&mut app, &ctx, strip(&ctx).unwrap().left_center() + egui::vec2(30.0, 0.0), 3.0);
    assert_eq!(app.prefs.theme_music.preview_volume, volume);
    click(&mut app, &ctx, strip(&ctx).unwrap().center());
    assert!(!car(&mut app).0, "a click puts it back");
    frames(&mut app, &ctx, 20);
    assert_eq!(car(&mut app), (false, 0.0));
}

#[test]
fn the_2010s_waveform_is_the_whole_track_and_a_click_goes_to_that_time() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Tens;
    // Worked out in the background, the first time the look is shown.
    let mut tries = 0;
    while app.music.as_ref().unwrap().display.looks.overview().is_none() {
        draw(&mut app, &ctx, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(20));
        tries += 1;
        assert!(tries < 500, "the waveform is worked out");
    }
    let overview = app.music.as_ref().unwrap().display.looks.overview().unwrap();
    assert_eq!(overview.len(), crate::decade_display::pocket::BUCKETS);
    let waveform = rect(&ctx, crate::decade_display::pocket::WAVEFORM_RECT);
    click(&mut app, &ctx, egui::pos2(waveform.left() + waveform.width() * 0.25, waveform.center().y));
    let time = lock(&app.music.as_ref().unwrap().shared).source.time();
    assert!((2.4..=2.8).contains(&time), "a quarter of the way through ten seconds: {time}");
    // Its play icon pauses and plays the preview, and the control row's own button follows it.
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::pocket::PLAY_RECT).center());
    assert!(lock(&app.music.as_ref().unwrap().shared).paused);
    assert!(painted(&ctx, &mut app).iter().any(|w| w == "\u{25B6} Play"), "the row offers Play");
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::pocket::PLAY_RECT).center());
    assert!(!lock(&app.music.as_ref().unwrap().shared).paused);
    assert!(painted(&ctx, &mut app).iter().any(|w| w == "\u{23F8} Pause"), "and Pause again");
    // Its repeat icon is the row's Loop: on, and off again.
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::pocket::REPEAT_RECT).center());
    assert!(lock(&app.music.as_ref().unwrap().shared).looping);
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::pocket::REPEAT_RECT).center());
    assert!(!lock(&app.music.as_ref().unwrap().shared).looping);
    // And the other way: the row's Pause is the icon's, as both read the one player.
    lock(&app.music.as_ref().unwrap().shared).paused = true;
    draw(&mut app, &ctx, Vec::new());
    click(&mut app, &ctx, rect(&ctx, crate::decade_display::pocket::PLAY_RECT).center());
    assert!(!lock(&app.music.as_ref().unwrap().shared).paused, "paused from the row, played from the icon");
}

#[test]
fn the_sound_menu_has_the_volume_and_no_switch_for_the_display() {
    let (mut app, ctx) = playing();
    ctx.data_mut(|d| d.insert_temp(crate::fit::opened_menus_key(), vec!["Sound".to_string()]));
    frames(&mut app, &ctx, 3);
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|w| w == "Volume") && words.iter().any(|w| w == "Mute"), "{words:?}");
    assert!(!words.iter().any(|w| w == "Text spectrum"));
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

#[test]
fn the_made_up_music_carries_its_cover_for_the_2010s_glass() {
    let info = crate::sound::info(&crate::decade_display::demo::sound(), "Decades.wav").unwrap();
    assert!(info.cover.is_some());
    assert_eq!((info.channels, info.rate), (2, crate::decade_display::demo::RATE));
    let (mut app, _) = playing();
    assert!(app.music.as_mut().is_some_and(|m| m.display.looks.has_cover()));
}

#[test]
fn the_2020s_pills_choose_its_options_and_they_are_kept() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Twenties;
    frames(&mut app, &ctx, 3);
    let pills = ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::unique(crate::decade_display::spatial::PILL_RECTS))).expect("the pills are drawn");
    assert_eq!(pills.len(), crate::decade_display::spatial::OPTIONS.len());
    // Aurora, the last.
    click(&mut app, &ctx, pills[4].center());
    assert!(app.prefs.theme_music.spatial.aurora);
    assert!(app.current_settings().contains("spatial_aurora=true"));
    // The energy pill goes round: balanced, energetic, calm.
    let pills = ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::unique(crate::decade_display::spatial::PILL_RECTS))).unwrap();
    click(&mut app, &ctx, pills[3].center());
    assert_eq!(app.prefs.theme_music.spatial.energy, crate::decade_display::Energy::Energetic);
    assert!(app.current_settings().contains("spatial_energy=energetic"));
    // Immersive: eight ribbons from the next frame.
    let pills = ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::unique(crate::decade_display::spatial::PILL_RECTS))).unwrap();
    click(&mut app, &ctx, pills[1].center());
    frames(&mut app, &ctx, 2);
    assert_eq!(app.music.as_mut().unwrap().display.looks.ribbons().strands.len(), 8);
}

#[test]
fn the_2020s_glass_turns_with_a_drag_and_eases_back_and_a_click_sends_a_shockwave() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Twenties;
    frames(&mut app, &ctx, 3);
    let glass = strip(&ctx).unwrap();
    let at = glass.center() + egui::vec2(0.0, 10.0);
    let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at)]);
    assert!(app.music.as_mut().unwrap().display.looks.ribbons().field.pointer.is_some(), "the pointer is over the glass");
    draw(&mut app, &ctx, vec![press(at, true)]);
    for k in 1..=8 {
        draw(&mut app, &ctx, vec![egui::Event::PointerMoved(at + egui::vec2(k as f32 * 15.0, 0.0))]);
    }
    let yaw = app.music.as_mut().unwrap().display.looks.ribbons().field.yaw;
    assert!(yaw > 0.1, "dragged right, it turns: {yaw}");
    draw(&mut app, &ctx, vec![press(at + egui::vec2(120.0, 0.0), false)]);
    frames(&mut app, &ctx, 60);
    let field = &app.music.as_mut().unwrap().display.looks.ribbons().field;
    assert!(field.yaw.abs() < 0.02, "and eases back: {}", field.yaw);
    // A click, without moving: a shockwave from there.
    click(&mut app, &ctx, at);
    assert_eq!(app.music.as_mut().unwrap().display.looks.ribbons().field.shocks.len(), 1);
    // The pointer leaving lets everything settle.
    draw(&mut app, &ctx, vec![egui::Event::PointerGone]);
    frames(&mut app, &ctx, 120);
    assert!(app.music.as_mut().unwrap().display.looks.ribbons().field.presence == 0.0);
}

fn keys_of(ctx: &Context) -> Vec<egui::Rect> {
    ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::unique(crate::decade_display::deck::KEY_RECTS))).expect("the deck's keys are drawn")
}

fn tape(app: &Limoniter) -> (crate::decade_display::deck::Keys, bool, Option<f64>, f64) {
    let shared = lock(&app.music.as_ref().unwrap().shared);
    (shared.tape.keys, shared.paused, shared.tape.cue.as_ref().map(|c| c.position), shared.source.time())
}

#[test]
fn the_1970s_deck_and_the_control_row_work_the_one_player() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Seventies;
    frames(&mut app, &ctx, 3);
    let strip = strip(&ctx).unwrap();
    assert!(strip.height() > 100.0, "there's room for the whole deck: {strip:?}");
    let keys = keys_of(&ctx);
    assert_eq!(keys.len(), 5);
    let (k, paused, ..) = tape(&app);
    assert!(k.play && !paused, "playing, PLAY is down");
    // PAUSE latches and holds the music; the control row offers Play.
    click(&mut app, &ctx, keys[4].center());
    let (k, paused, ..) = tape(&app);
    assert!(k.held && k.play && paused);
    assert!(painted(&ctx, &mut app).iter().any(|w| w == "\u{25B6} Play"));
    assert!(lock(&app.music.as_ref().unwrap().shared).tape.effects.busy(), "with a clunk");
    click(&mut app, &ctx, keys[4].center());
    assert!(!tape(&app).1, "and lets go");
    // The control row's Pause is the same: the deck shows PAUSE latched; its Play lets it up.
    lock(&app.music.as_ref().unwrap().shared).paused = true;
    frames(&mut app, &ctx, 1);
    assert!(tape(&app).0.held);
    lock(&app.music.as_ref().unwrap().shared).paused = false;
    frames(&mut app, &ctx, 1);
    let (k, ..) = tape(&app);
    assert!(k.play && !k.held);
    // STOP lets every key up and stops.
    click(&mut app, &ctx, keys[2].center());
    let (k, paused, ..) = tape(&app);
    assert_eq!(k, crate::decade_display::deck::Keys::default());
    assert!(paused);
    // The counter's window sets it to 000 where the tape is.
    let counter = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(crate::decade_display::deck::COUNTER_RECT))).unwrap();
    click(&mut app, &ctx, counter.center());
    let time = tape(&app).3;
    assert!((app.music.as_mut().unwrap().display.looks.deck().reset - time).abs() < 0.2);
}

#[test]
fn zero_sets_the_counter_and_rewinding_stops_there() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Seventies;
    app.music.as_mut().unwrap().seek(3.0);
    frames(&mut app, &ctx, 3);
    let zero = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(crate::decade_display::deck::ZERO_RECT))).unwrap();
    click(&mut app, &ctx, zero.center());
    let reset = app.music.as_mut().unwrap().display.looks.deck().reset;
    assert!((reset - tape(&app).3).abs() < 0.2 && reset > 2.9, "{reset}");
    app.music.as_mut().unwrap().seek(9.0);
    frames(&mut app, &ctx, 1);
    let keys = keys_of(&ctx);
    click(&mut app, &ctx, keys[0].center());
    frames(&mut app, &ctx, 60);
    let (k, paused, cue, time) = tape(&app);
    assert!(cue.is_none() && paused && k == crate::decade_display::deck::Keys::default(), "REW has come up: {k:?} {cue:?}");
    assert!((time - reset).abs() < 0.05, "it stopped at 000: {time}, not {reset}");
    // Again, and it goes on back to the start.
    click(&mut app, &ctx, keys[0].center());
    frames(&mut app, &ctx, 60);
    assert!(tape(&app).3 < 0.05, "{}", tape(&app).3);
}

#[test]
fn fast_forward_winds_the_tape_on_till_play_or_the_end() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Seventies;
    frames(&mut app, &ctx, 3);
    let keys = keys_of(&ctx);
    let start = tape(&app).3;
    click(&mut app, &ctx, keys[3].center());
    let (k, paused, cue, _) = tape(&app);
    assert!(k.wind == 1 && !k.play && paused && cue.is_some(), "winding, with PLAY up");
    frames(&mut app, &ctx, 6);
    let wound = tape(&app).2.unwrap();
    assert!(wound > start + 1.5, "{start} to {wound}: far faster than playing");
    // PLAY: the motor runs down, and it plays on from where the tape got to.
    click(&mut app, &ctx, keys[1].center());
    frames(&mut app, &ctx, 20);
    let (k, paused, cue, time) = tape(&app);
    assert!(cue.is_none() && !paused && k.play && k.wind == 0, "{k:?} {cue:?}");
    assert!(time > wound - 0.5, "{time} after winding to {wound}");
    // Wound to the end, it stops there, the keys come up.
    click(&mut app, &ctx, keys[3].center());
    frames(&mut app, &ctx, 40);
    let (k, paused, cue, _) = tape(&app);
    assert!(cue.is_none() && paused && k == crate::decade_display::deck::Keys::default(), "{k:?} {cue:?}");
    let at = tape(&app).3;
    assert!(at > 9.9, "at the end: {at}");
    // Rewind goes back again.
    let keys = keys_of(&ctx);
    click(&mut app, &ctx, keys[0].center());
    frames(&mut app, &ctx, 6);
    let back = tape(&app).2.unwrap();
    assert!(back < 9.0, "{back}");
}

#[test]
fn a_click_on_the_2000s_display_swaps_the_skyline_for_the_scrolling_name() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Noughties;
    frames(&mut app, &ctx, 3);
    let display = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(crate::decade_display::car::DISPLAY_RECT))).unwrap();
    click(&mut app, &ctx, display.center());
    assert!(app.prefs.theme_music.car_name);
    assert!(app.current_settings().contains("spectrum_car_name=true"));
    click(&mut app, &ctx, display.center());
    assert!(!app.prefs.theme_music.car_name);
}

#[test]
fn the_1990s_limamp_buttons_work_the_preview_and_the_time_swaps() {
    let (mut app, ctx) = playing();
    app.prefs.theme_music.decade = Decade::Nineties;
    frames(&mut app, &ctx, 3);
    let buttons = ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(egui::Id::unique(crate::decade_display::chunky::BUTTON_RECTS))).expect("there's room for LimAmp's buttons");
    let state = |app: &Limoniter| {
        let shared = lock(&app.music.as_ref().unwrap().shared);
        (shared.paused, shared.source.time())
    };
    // Pause holds it, and again carries on.
    click(&mut app, &ctx, buttons[2].center());
    assert!(state(&app).0);
    click(&mut app, &ctx, buttons[2].center());
    assert!(!state(&app).0);
    // Previous: back to the start, playing on.
    click(&mut app, &ctx, buttons[0].center());
    let (paused, time) = state(&app);
    assert!(!paused && time < 0.3, "{time}");
    // Stop: stopped at the start; Play plays.
    frames(&mut app, &ctx, 10);
    click(&mut app, &ctx, buttons[3].center());
    let (paused, time) = state(&app);
    assert!(paused && time < 0.01, "{paused} {time}");
    click(&mut app, &ctx, buttons[1].center());
    assert!(!state(&app).0);
    // Next: to the end; Play then starts again from the beginning.
    click(&mut app, &ctx, buttons[4].center());
    assert!(state(&app).1 > 9.9);
    click(&mut app, &ctx, buttons[1].center());
    let (paused, time) = state(&app);
    assert!(!paused && time < 0.5, "{time}");
    // A click on the time swaps the time played for the time left, and is kept.
    let time = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(crate::decade_display::chunky::TIME_RECT))).unwrap();
    click(&mut app, &ctx, time.center());
    assert!(app.prefs.theme_music.decade_remaining);
    assert!(app.current_settings().contains("spectrum_remaining=true"));
    click(&mut app, &ctx, time.center());
    assert!(!app.prefs.theme_music.decade_remaining);
}

/// Where a piece of text was last drawn in the window.
fn text_at(app: &mut Limoniter, ctx: &Context, wanted: &str) -> Option<egui::Pos2> {
    fn look(shape: &egui::Shape, wanted: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == wanted => Some(t.visual_bounding_rect().center()),
            egui::Shape::Vec(all) => all.iter().rev().find_map(|s| look(s, wanted)),
            _ => None,
        }
    }
    let out = draw(app, ctx, Vec::new());
    out.shapes.iter().rev().find_map(|s| look(&s.shape, wanted))
}

#[test]
fn a_midi_file_plays_as_its_written_with_its_tracks_to_switch_off() {
    use crate::midi_file::tests::{file, track};
    let a = track(&[(0, vec![0xFF, 3, 4, b'L', b'e', b'a', b'd']), (0, vec![0xC0, 16]), (1, vec![0x90, 60, 100]), (960, vec![0x80, 60, 0])]);
    let b = track(&[(0, vec![0xFF, 3, 4, b'B', b'a', b's', b's']), (0, vec![0xC1, 16]), (0, vec![0x91, 40, 100]), (960, vec![0x81, 40, 0])]);
    let (mut app, ctx) = app_with("");
    app.open_bytes_as_new("song.mid", file(1, 96, &[a, b]));
    app.play_silent_at(0.0);
    let music = app.music.as_ref().expect("it plays");
    assert!(music.song.is_none(), "not as a module");
    assert_eq!(music.length().map(|l| (l * 1000.0).round()), Some(5005.0));
    assert_eq!(music.midi_rows().unwrap().iter().map(|r| r.name.clone()).collect::<Vec<_>>(), ["Lead", "Bass"]);
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    let menu = text_at(&mut app, &ctx, "Tracks").expect("the Tracks button is drawn");
    click(&mut app, &ctx, menu);
    let mute = text_at(&mut app, &ctx, "Mute").expect("the menu is open");
    click(&mut app, &ctx, mute);
    let music = app.music.as_mut().unwrap();
    // The last drawn is the Bass's. What's saved as audio leaves the same one out.
    assert_eq!(music.midi_rows().unwrap().iter().map(|r| r.mute).collect::<Vec<_>>(), [false, true]);
    assert_eq!(music.silenced, [false, true]);
    // It still seeks, pauses and ends like any other music.
    music.seek(4.0);
    assert_eq!(music.state().0, 4.0);
    music.advance(2.0);
    assert!(!music.is_sounding());
}
