//! The hidden About intro: its pieces decode, its marks are in order and each effect comes in at its mark, and the
//! picture is a function of the music's position. Nothing here opens a sound device or a window.

use super::*;
use eframe::egui::{Context, Event, Key, Modifiers, RawInput};

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(560.0, HEIGHT))
}

/// The scene with made-up levels, as a picture with no sound has it.
fn scene(total: f64, rect: Rect, assets: &Assets) -> Scene {
    super::scene(total, rect, assets, &made_up_levels(total))
}

fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// Each key pressed is let go again straight after, as a person's finger does (egui takes a press of a key still
/// held for the key repeating).
fn with_releases(events: Vec<Event>) -> Vec<Event> {
    events
        .into_iter()
        .flat_map(|event| match event {
            Event::Key { key, physical_key, pressed: true, repeat, modifiers } => vec![Event::Key { key, physical_key, pressed: true, repeat, modifiers }, Event::Key { key, physical_key, pressed: false, repeat: false, modifiers }],
            other => vec![other],
        })
        .collect()
}

/// One frame with these events; true if S A E was completed in it.
fn frame(ctx: &Context, trigger: &mut Trigger, events: Vec<Event>) -> bool {
    let mut done = false;
    let events = with_releases(events);
    let _ = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| done |= trigger.feed(ui.ctx(), false) == Some(Word::Sae));
    done
}

#[test]
fn the_pictures_decode() {
    let (w, h, _) = crate::about_demo::rgba_png(LOGO).expect("the logo decodes");
    assert_eq!((w, h), (1200, 277));
    let (w, h, _) = crate::about_demo::rgba_png(BOB_SHEET).expect("the bob sheet decodes");
    assert_eq!((w, h), bobs::SHEET);
    let ctx = Context::default();
    let made = assets(&ctx);
    assert!(made.logo.is_some() && made.bobs.is_some() && made.scroller.is_some());
}

#[test]
fn the_music_is_built_in_and_decodes() {
    for song in &SONGS {
        let mut player = crate::sound::SoundPlayer::new(song.bytes.to_vec(), song.file, 44_100).expect("the MP3 opens");
        let seconds = player.info.seconds.expect("it has a length");
        assert!((seconds - song.seconds).abs() < 0.05, "{}: {seconds} against {}", song.title, song.seconds);
        let mut out = vec![0.0f32; 44_100 * 2];
        player.render(&mut out);
        player.render(&mut out);
        assert!(out.iter().any(|s| s.abs() > 0.01), "{} makes sound", song.title);
    }
    assert_eq!(SONGS.iter().map(|s| s.title).collect::<Vec<_>>(), ["Share and Enjoy", "High as the Aces"], "in this order");
}

#[test]
fn every_letter_of_the_scroll_text_can_be_drawn() {
    for c in SCROLL_TEXT.chars() {
        assert!(c == ' ' || c == ':' || c == '\'' || crate::about_demo::FONT_CHARS.contains(c), "{c:?} isn't in the gold font");
    }
    // The apostrophe is the comma raised; the colon is two full stops, one above the other.
    let lit = |text: &str| {
        let (width, pixels) = crate::about_demo::message_pixels_styled(text, true).unwrap();
        (0..crate::about_demo::FONT_CELL).filter(|&y| (0..width).any(|x| pixels[(y * width + x) * 4 + 3] > 16)).collect::<Vec<_>>()
    };
    let (dot, colon, comma, apostrophe) = (lit("."), lit(":"), lit(","), lit("'"));
    assert!(colon.len() > dot.len() && colon.last() == dot.last() && colon[0] < dot[0], "two dots, the lower where a full stop is");
    assert!(apostrophe[0] < comma[0]);
    // The usual scroller's colon is as it was: a comma.
    let (w1, p1) = crate::about_demo::message_pixels(":").unwrap();
    let (w2, p2) = crate::about_demo::message_pixels(",").unwrap();
    assert_eq!((w1, p1), (w2, p2));
}

#[test]
fn the_songs_tables_are_in_order_and_inside_each_song() {
    let marks = [BARS_IN, LOGO_DROPS, SCROLLER_IN, BOBS_IN];
    assert!(marks.windows(2).all(|w| w[0] <= w[1]) && marks[0] > SONGS[0].bar_starts[0] && marks[3] < SONGS[0].seconds, "the once-only marks are in the first song");
    assert_eq!(SHAPES[0].0, BOBS_IN);
    for song in &SONGS {
        let (bars, shapes) = (song.bar_starts, song.shapes);
        assert!(bars.windows(2).all(|w| w[1] - w[0] > 2.0 && w[1] - w[0] < 2.5), "{}: bars are a little over 2 seconds", song.title);
        assert!(*bars.last().unwrap() < song.seconds && bars[0] >= 0.0, "{}", song.title);
        assert!(song.seconds - bars.last().unwrap() < 3.2, "{}: the last bar is the last", song.title);
        assert!(shapes.windows(2).all(|w| w[0].0 < w[1].0), "{}: shapes in order", song.title);
        assert!(shapes.iter().all(|(t, _)| *t >= 0.0 && *t <= song.seconds), "{}: shapes inside", song.title);
        assert_eq!(shapes.last().unwrap().0, song.seconds, "{}: the finale's shape holds to the end", song.title);
        assert!(shapes[..shapes.len() - 1].windows(2).all(|w| w[0].1 != w[1].1), "{}: each change is to another shape", song.title);
        // Each change of shape is on a bar line, or a fill just before one (the bar's own start or within a beat before).
        for (t, _) in &shapes[1..shapes.len() - 1] {
            let near = bars.iter().map(|b| t - b).filter(|d| (-0.35..=0.35).contains(d)).count();
            assert!(near > 0, "{}: the mark at {t} is within 0.35 s of a bar start", song.title);
        }
    }
    // Where one song ends the next begins with a different shape, so there is something to turn into.
    for i in 0..SONGS.len() - 1 {
        let (last, first) = (SONGS[i].shapes.last().unwrap().1, SONGS[i + 1].shapes[0].1);
        assert_ne!(last, first, "song {i} to the next");
    }
    // A round is the songs and the silent gap after them, which lasts from the second song's end to the end of the black.
    assert!((cycle_seconds() - SONGS.iter().map(|s| s.seconds).sum::<f64>() - GAP_SECONDS).abs() < 1e-9);
    assert!((SONGS[1].seconds + GAP_SECONDS - (OUTRO_AT + OUTRO_FADE_SECONDS + POPPLEDONGER_FADE_SECONDS + BLACK_SECONDS)).abs() < 1e-9);
    assert!(OUTRO_AT < SONGS[1].seconds && GAP_SECONDS > 0.0);
}

#[test]
fn a_time_in_the_intro_is_found_in_its_song_or_the_gap() {
    assert_eq!(locate(0.0), Place { song: 0, t: 0.0, finished: 0 });
    assert_eq!(locate(50.0).song, 0);
    let join = SONGS[0].seconds;
    assert_eq!(locate(join - 0.001).song, 0);
    let second = locate(join + 12.5);
    assert_eq!((second.song, second.finished), (1, 1));
    assert!((second.t - 12.5).abs() < 1e-9);
    let gap = locate(seconds_before(2) + 1.0);
    assert_eq!((gap.song, gap.finished), (2, 2), "the silent gap is the third place");
    assert!((gap.t - 1.0).abs() < 1e-9);
    let again = locate(cycle_seconds() + 3.0);
    assert_eq!((again.song, again.finished), (0, 3));
    assert!((again.t - 3.0).abs() < 1e-9);
    assert_eq!(locate(cycle_seconds() + join + 1.0).finished, 4);
    // The lengths the host adds up are the same ones the places are found from.
    for finished in 0..9u64 {
        assert_eq!(locate(seconds_before(finished) + 0.5).finished, finished);
        assert!((locate(seconds_before(finished) + 0.5).t - 0.5).abs() < 1e-9);
    }
}

#[test]
fn each_effect_is_absent_before_its_mark_and_present_after() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let before = |mark: f64| scene(mark - 0.05, screen(), &assets);
    let after = |mark: f64| scene(mark + 0.5, screen(), &assets);
    assert_eq!(scene(1.0, screen(), &assets), Scene::default(), "black at first");
    assert!(before(BARS_IN).bars.is_empty() && !after(BARS_IN).bars.is_empty());
    assert!(before(LOGO_DROPS).logo.is_empty() && !after(LOGO_DROPS).logo.is_empty());
    assert!(before(BOBS_IN).bobs.is_empty() && !after(BOBS_IN).bobs.is_empty());
    assert!(before(SCROLLER_IN).scroller.is_empty() && !after(SCROLLER_IN).scroller.is_empty());
    // Each comes in after the one before, so the bars are there for the logo (and the scroller comes in with it).
    let early = scene(LOGO_DROPS + 0.5, screen(), &assets);
    assert!(!early.bars.is_empty() && early.bobs.is_empty() && !early.scroller.is_empty());
}

/// The times at which a song changes into another with the picture going on (the gap's end is a restart instead).
fn joins() -> Vec<f64> {
    vec![seconds_before(1)]
}

#[test]
fn a_position_draws_the_same_frame_and_at_the_change_of_song_it_all_carries_on() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    assert_eq!(scene(50.0, screen(), &assets), scene(50.0, screen(), &assets));
    assert_ne!(scene(50.0, screen(), &assets), scene(50.5, screen(), &assets));
    for join in joins() {
        // The music goes on to the next song: everything stays, rather than going back to black.
        for t in [join - 0.3, join - 0.01, join + 0.01, join + 0.3] {
            let now = scene(t, screen(), &assets);
            assert!(!now.bars.is_empty() && !now.logo.is_empty() && !now.bobs.is_empty() && !now.scroller.is_empty(), "something is missing at {t}");
        }
        // And nothing jumps at the join: the logo's ripple goes on from where it was, as tight as anywhere else.
        let (end, start) = (ripple_amplitude(join - 0.01), ripple_amplitude(join + 0.01));
        assert!((end - start).abs() < 0.2, "{end} then {start} at {join}");
        let (end, start) = (bar_position(join - 0.01), bar_position(join + 0.01));
        assert!(start > end && start - end < 0.02, "the bars go on: {end} then {start}");
    }
}

#[test]
fn the_first_songs_bars_are_its_own_and_the_count_goes_on_into_the_second_song() {
    for i in [0, 10, 40, 66] {
        assert!((bar_position(BAR_STARTS[i]) - i as f64).abs() < 1e-9);
    }
    // Always going on, never back, through the change of song, to the end of the round.
    let mut last = bar_position(0.0);
    let mut t = 0.01;
    while t < cycle_seconds() - 0.02 {
        let now = bar_position(t);
        assert!(now > last && now - last < 0.03, "at {t}: {last} then {now}");
        last = now;
        t += 0.01;
    }
    // Every round is the same.
    assert!((bar_position(cycle_seconds() + 20.0) - bar_position(20.0)).abs() < 1e-9);
    assert!((bar_position(3.0 * cycle_seconds() + 200.0) - bar_position(200.0)).abs() < 1e-9);
}

#[test]
fn the_second_song_has_the_bars_brighten_on_its_own_beats() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let brightness = |t: f64| -> u32 {
        scene(t, screen(), &assets)
            .bars
            .iter()
            .map(|shape| match shape {
                Shape::Rect(rect) => u32::from(rect.fill.r()) + u32::from(rect.fill.g()) + u32::from(rect.fill.b()),
                _ => 0,
            })
            .sum()
    };
    let second = &SONGS[1];
    let start = SONGS[0].seconds;
    for i in [10, 30, 60, 80] {
        let bar = second.bar_starts[i + 1] - second.bar_starts[i];
        // On the beat the bars are brightest; most of a beat later they're dim.
        let on = brightness(start + second.bar_starts[i] + 0.002);
        let off = brightness(start + second.bar_starts[i] + bar / 4.0 * 0.9);
        assert!(on > off, "bar {i}: {on} against {off}");
        // The pulse at that time is the second song's, which is not what the first song's table would say.
        let t = second.bar_starts[i] + bar / 4.0 * 0.9;
        assert!(second.pulse(t) < 0.01);
        // The first song, on the same time in its own, is quite another beat; the picture uses the one playing.
        let place = locate(start + t);
        assert_eq!(place.song, 1);
    }
    for i in [0, 20, 66] {
        assert!(SONGS[1].pulse(SONGS[1].bar_starts[i]) > 0.99 && SONGS[1].pulse(SONGS[1].bar_starts[i] + (SONGS[1].bar_starts[i + 1] - SONGS[1].bar_starts[i]) / 4.0 + 0.001) > 0.99, "bar {i}");
    }
}

/// Where each ball is drawn, in the order they're drawn (the quads' top left corners).
fn balls_at(total: f64, assets: &Assets) -> Vec<Pos2> {
    match &scene(total, screen(), assets).bobs[0] {
        Shape::Mesh(mesh) => mesh.vertices.chunks(4).map(|q| q[0].pos).collect(),
        _ => panic!("the bobs are a mesh"),
    }
}

#[test]
fn at_a_change_of_song_the_bobs_morph_into_the_next_songs_first_shape_without_a_jump() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    // How far the balls of one picture are from the nearest balls of the other (the drawing order changes with depth).
    let far = |a: &[Pos2], b: &[Pos2]| a.iter().map(|p| b.iter().map(|q| (*p - *q).length()).fold(f32::MAX, f32::min)).fold(0.0f32, f32::max);
    for (n, join) in joins().into_iter().enumerate() {
        // Nothing jumps from a hundredth of a second before to a hundredth after: the balls move only as fast as they turn.
        let (before, after) = (balls_at(join - 0.01, &assets), balls_at(join + 0.01, &assets));
        assert!(far(&before, &after) < 4.0, "join {n}: jumped {}", far(&before, &after));
        // Then they turn into the next song's first shape, over MORPH_SECONDS.
        let (early, middle, late) = (balls_at(join + 0.1, &assets), balls_at(join + MORPH_SECONDS / 2.0, &assets), balls_at(join + MORPH_SECONDS + 0.1, &assets));
        assert!(far(&early, &middle) > 10.0 && far(&middle, &late) > 10.0, "join {n}: morphing");
        // The shape settled in is the first of the song that began, and the one left was the last of the song before.
        let song = locate(join + 1.0).song;
        let (_, first) = SONGS[song].shapes[0];
        let (_, last) = SONGS[(song + SONGS.len() - 1) % SONGS.len()].shapes.last().copied().unwrap();
        assert_ne!(first, last);
        assert_eq!(before.len(), late.len());
    }
}

#[test]
fn the_scroller_goes_at_the_usual_intros_speed() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let left = |t: f64| -> f32 {
        scene(t, screen(), &assets)
            .scroller
            .iter()
            .filter_map(|s| match s {
                Shape::Mesh(mesh) => mesh.vertices.iter().map(|v| v.pos.x).reduce(f32::min),
                _ => None,
            })
            .fold(f32::MAX, f32::min)
    };
    // Its first letter comes in from the right edge at `SCROLL_SPEED` points a second.
    let (a, b) = (left(SCROLLER_IN + 1.0), left(SCROLLER_IN + 2.0));
    assert!(((a - b) - SCROLL_SPEED as f32).abs() < 3.0, "{a} then {b}");
}

#[test]
fn the_text_makes_one_pass_between_coming_in_and_the_end_fade() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let (_, width) = assets.scroller.as_ref().expect("the scroller is made");
    let shown = *width as f32 * SCROLL_SCALE;
    let fade_starts = SONGS[0].seconds + OUTRO_AT;
    let needed = f64::from(shown + SCROLL_VIEW_WIDTH) / (fade_starts - SCROLLER_IN);
    assert!((SCROLL_SPEED - needed).abs() < 0.2, "the text is {shown} points wide: SCROLL_SPEED should be {needed:.2}, not {SCROLL_SPEED}");
    // The last letter leaves the left edge as the fade starts: a second before, it is still within a second's travel of it.
    let period = shown + SCROLL_VIEW_WIDTH;
    let before = scroller_travelled(fade_starts - 1.0, shown, SCROLL_VIEW_WIDTH);
    assert!(before > period - 1.5 * SCROLL_SPEED as f32 && before < period, "{before} of {period}");
    // And the sign-off is on the screen just before then.
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(SCROLL_VIEW_WIDTH, HEIGHT));
    assert!(!super::scene(fade_starts - 3.0, screen, &assets, &Levels::default()).scroller.is_empty());
    // Once it has gone, it stays gone: the start of the text doesn't come round again while everything fades.
    let drawn = |t: f64| super::scene(t, screen, &assets, &Levels::default()).scroller.iter().any(|shape| matches!(shape, Shape::Mesh(mesh) if !mesh.vertices.is_empty()));
    assert!(drawn(fade_starts - 3.0), "the sign-off shows before the fade");
    assert!(!drawn(fade_starts + 1.0), "nothing of the text shows once the fade has started");
}

#[test]
fn the_logo_drops_with_a_bounce_then_ripples() {
    assert_eq!(fall_and_bounce(0.0), 0.0);
    assert_eq!(fall_and_bounce(1.0), 1.0);
    assert!((fall_and_bounce(0.3) - 1.0).abs() < 1e-6, "it lands");
    assert!((31..100).any(|i| fall_and_bounce(i as f32 / 100.0) < 0.85), "and bounces back up");
    assert!((90..100).all(|i| fall_and_bounce(i as f32 / 100.0) > 0.95), "settling");
    let ctx = Context::default();
    let assets = assets(&ctx);
    let top = |t: f64| match &scene(t, screen(), &assets).logo[0] {
        Shape::Mesh(mesh) => mesh.vertices.iter().map(|v| v.pos.y).fold(f32::MAX, f32::min),
        _ => panic!("the logo is a mesh"),
    };
    assert!(top(LOGO_DROPS + 0.05) < top(LOGO_DROPS + 4.0) - 100.0, "it falls into place");
    let lefts = |t: f64| match &scene(t, screen(), &assets).logo[0] {
        Shape::Mesh(mesh) => mesh.vertices.iter().map(|v| v.pos.x).fold(f32::MAX, f32::min),
        _ => 0.0,
    };
    assert!(lefts(LOGO_DROPS + 5.0) < lefts(LOGO_DROPS + 0.1), "the strips are offset once it has settled");
}

#[test]
fn the_beat_pulses_on_the_bars_measured_in_the_music() {
    let song = &SONGS[0];
    for i in [0, 10, 40, 66] {
        assert!(song.pulse(BAR_STARTS[i]) > 0.99, "bar {i}");
        let bar = BAR_STARTS[i + 1] - BAR_STARTS[i];
        assert!(song.pulse(BAR_STARTS[i] + bar / 4.0 * 0.9) < 0.01);
        assert!(song.pulse(BAR_STARTS[i] + bar / 4.0 + 0.001) > 0.99, "and on each beat of it");
    }
}

#[test]
fn s_a_e_in_order_in_either_case_switches_and_the_keys_are_taken() {
    let ctx = Context::default();
    let mut trigger = Trigger::default();
    assert!(!frame(&ctx, &mut trigger, vec![key(Key::S)]));
    assert!(!frame(&ctx, &mut trigger, vec![key(Key::A), Event::Text("A".into())]));
    let mut taken = Vec::new();
    let _ = ctx.run_ui(RawInput { events: vec![key(Key::E), Event::Text("e".into()), key(Key::Escape)], ..Default::default() }, |ui| {
        assert_eq!(trigger.feed(ui.ctx(), false), Some(Word::Sae));
        taken = ui.ctx().input(|i| i.events.clone());
    });
    assert_eq!(taken, vec![key(Key::Escape)], "S, A and E don't go on to anything else");
    // Out of order, or with another key between, it doesn't.
    for wrong in [vec![Key::S, Key::E, Key::A], vec![Key::S, Key::A, Key::X, Key::E], vec![Key::A, Key::S, Key::E]] {
        let mut trigger = Trigger::default();
        let fired = wrong.into_iter().any(|k| frame(&Context::default(), &mut trigger, vec![key(k)]));
        assert!(!fired);
    }
    // All three in one frame, and again to switch back.
    let mut trigger = Trigger::default();
    assert!(frame(&Context::default(), &mut trigger, vec![key(Key::S), key(Key::A), key(Key::E)]));
}

#[test]
fn nothing_happens_while_a_text_field_has_the_keyboard() {
    let ctx = Context::default();
    let mut trigger = Trigger::default();
    let mut left = 0;
    let _ = ctx.run_ui(RawInput { events: with_releases(vec![key(Key::S), key(Key::A), key(Key::E), Event::Text("e".into())]), ..Default::default() }, |ui| {
        assert_eq!(trigger.feed(ui.ctx(), true), None);
        left = ui.ctx().input(|i| i.events.len());
    });
    assert_eq!(left, 7, "and the keys are left for the text field");
    // Typed again with no text field, the letters count from the start.
    assert!(frame(&ctx, &mut trigger, vec![key(Key::S), key(Key::A), key(Key::E)]));
}

#[test]
fn the_bars_fade_up_from_black_as_they_come_in() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let brightness = |t: f64| -> u32 {
        scene(t, screen(), &assets)
            .bars
            .iter()
            .map(|shape| match shape {
                Shape::Rect(rect) => u32::from(rect.fill.r()) + u32::from(rect.fill.g()) + u32::from(rect.fill.b()),
                _ => 0,
            })
            .sum()
    };
    // The same moment in the beat, so only the fade differs.
    let start = BARS_IN + 0.1;
    let bar = BAR_STARTS.partition_point(|b| *b <= start) - 1;
    let later = |t: f64| t + BAR_STARTS[bar + 4] - BAR_STARTS[bar];
    let (first, last) = (brightness(start), brightness(later(start)));
    assert!(first > 0 || last > 0);
    assert!(first * 3 < last, "dim at first: {first} then {last}");
    let half = BARS_IN + FADE_IN_SECONDS / 2.0;
    let (mid, mid_full) = (brightness(half), brightness(later(half)));
    assert!(mid < mid_full && mid > first, "and rising: {first} < {mid} < {mid_full}");
}

#[test]
fn the_logo_keeps_its_proportions_and_the_ripple_is_gentle() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let bounds = |t: f64| match &scene(t, screen(), &assets).logo[0] {
        Shape::Mesh(mesh) => {
            let xs = mesh.vertices.iter().map(|v| v.pos.x);
            let ys = mesh.vertices.iter().map(|v| v.pos.y);
            (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max), ys.clone().fold(f32::MAX, f32::min), ys.fold(f32::MIN, f32::max))
        }
        _ => panic!("the logo is a mesh"),
    };
    // Settled and not yet rippling: the picture's own 1200 by 277.
    let (x0, x1, y0, y1) = bounds(LOGO_DROPS + DROP_SECONDS);
    assert!(((y1 - y0) / (x1 - x0) - 277.0 / 1200.0).abs() < 0.002, "{} by {}", x1 - x0, y1 - y0);
    // Rippling, no strip is further than the peak amplitude from where it would be.
    let (r0, r1, _, _) = bounds(BAR_STARTS[13]);
    assert!((r0 - x0).abs() <= RIPPLE_PEAK_POINTS + 0.5 && (r1 - x1).abs() <= RIPPLE_PEAK_POINTS + 0.5, "{r0} {r1} against {x0} {x1}");
}

#[test]
fn there_are_some_balls_and_all_of_them_are_drawn_over_the_logo() {
    assert!((24..=40).contains(&bobs::BALLS));
    let ctx = Context::default();
    let assets = assets(&ctx);
    let drawn = scene(40.0, screen(), &assets);
    let Shape::Mesh(balls) = &drawn.bobs[0] else { panic!("a mesh") };
    assert_eq!(balls.vertices.len(), bobs::BALLS * 4, "a quad each");
    // Drawn after the logo in the same scene (the order `show` draws the layers in): the logo, then the balls.
    assert!(!drawn.logo.is_empty());
}

#[test]
fn the_ripple_goes_still_to_seven_to_fifteen_and_back_on_bar_marks() {
    let at_bar = |bar: f64| ripple_amplitude(BAR_STARTS[bar as usize]);
    // Still until the cycle starts, then the stages, a bar mark each.
    assert_eq!(ripple_amplitude(LOGO_DROPS + DROP_SECONDS), 0.0);
    let start = RIPPLE_START_BAR;
    assert!(at_bar(start).abs() < 1e-4);
    assert!((at_bar(start + 4.0) - 7.5).abs() < 1e-3);
    assert!((at_bar(start + 8.0) - 15.0).abs() < 1e-3);
    assert!((at_bar(start + 12.0) - 7.5).abs() < 1e-3);
    assert!(at_bar(start + 16.0).abs() < 1e-3, "and still again, ready to go round");
    assert!((at_bar(start + 20.0) - 7.5).abs() < 1e-3, "the cycle loops");
    // Never above the peak, and smooth: no jump from one hundredth of a second to the next.
    let all: Vec<f32> = (0..(cycle_seconds() * 100.0) as i32 - 2).map(|i| ripple_amplitude(f64::from(i) * 0.01)).collect();
    assert!(all.iter().all(|a| (0.0..=RIPPLE_PEAK_POINTS + 1e-3).contains(a)));
    assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2));
    assert!(RIPPLE_CYCLE.windows(2).all(|w| w[0].0 < w[1].0) && RIPPLE_CYCLE.last().unwrap().0 == RIPPLE_CYCLE_BARS);
}

#[test]
fn the_wave_is_fifty_points_long_and_travels_up_the_logo() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    // At the peak: the offset of a strip depends on its row, repeating every 50 points.
    let t = BAR_STARTS[13];
    let offsets = |t: f64| -> Vec<(f32, f32)> {
        match &scene(t, screen(), &assets).logo[0] {
            // Every quad has four vertices; its top-left one gives the row's top and its left.
            Shape::Mesh(mesh) => mesh.vertices.chunks(4).map(|q| (q[0].pos.y, q[0].pos.x)).collect(),
            _ => panic!("a mesh"),
        }
    };
    let rows = offsets(t);
    let first = rows[0];
    let again = rows.iter().find(|(y, _)| ((y - first.0) - RIPPLE_WAVELENGTH).abs() < 0.01).expect("a row 50 points down");
    assert!((again.1 - first.1).abs() < 0.01, "the same offset a wavelength down");
    assert!(rows.windows(2).all(|w| (w[1].1 - w[0].1).abs() < 2.5), "neighbouring rows differ only slightly");
    // Moving up: a little later the crest that was at a row is at a row above it.
    let crest = |rows: &[(f32, f32)]| rows[..50].iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    let (before, after) = (crest(&rows), crest(&offsets(t + 0.5)));
    let wave = RIPPLE_WAVELENGTH;
    assert!(((before - after).rem_euclid(wave) - (RIPPLE_CYCLES_PER_SECOND as f32 * 0.5 * wave)).abs() < 2.0, "up by about {} points: {before} to {after}", RIPPLE_CYCLES_PER_SECOND as f32 * 0.5 * wave);
}

/// Where the second song starts, in the intro's time.
fn second_song() -> f64 {
    seconds_before(1)
}

fn rect_colours(shapes: &[Shape]) -> Vec<(Rect, Color32)> {
    shapes.iter().filter_map(|s| if let Shape::Rect(r) = s { Some((r.rect, r.fill)) } else { None }).collect()
}

fn picture_bounds(shapes: &[Shape]) -> Rect {
    let Shape::Mesh(mesh) = &shapes[0] else { panic!("a mesh") };
    mesh.calc_bounds()
}

#[test]
fn the_equaliser_is_in_the_second_song_only_and_fades_up_and_out_with_the_rest() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let on = |t: f64| !scene(t, screen(), &assets).equaliser.is_empty();
    for t in [0.0, 50.0, 100.0, 160.0] {
        assert!(!on(t), "{t}");
    }
    let join = second_song();
    assert!(on(join + 0.5) && on(join + 40.0) && on(join + OUTRO_AT - 0.1));
    // Fading up over the first bar: dimmer after a little than after the bar.
    let bright = |t: f64| rect_colours(&scene(t, screen(), &assets).equaliser).iter().map(|(_, c)| u32::from(c.g())).max().unwrap_or(0);
    assert!(bright(join + 1.0) < bright(join + 4.0));
    // Fading out with everything else from where the music dies away, and gone when the fade is over.
    assert!(on(join + OUTRO_AT + 0.2) && bright(join + OUTRO_AT + 0.2) > bright(join + OUTRO_AT + 1.2));
    assert!(!on(join + OUTRO_AT + OUTRO_FADE_SECONDS + 0.05));
    // And back in the next round at the same mark.
    assert!(!on(cycle_seconds() + 20.0) && on(cycle_seconds() + join + 0.5));
}

#[test]
fn the_equaliser_has_sixteen_columns_green_below_red_above_and_more_dashes_for_higher_levels() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let t = second_song() + 50.0;
    let draw = |level: f32| {
        let levels = Levels { bars: [level; EQ_COLUMNS], peaks: [level; EQ_COLUMNS], ..Levels::default() };
        rect_colours(&super::scene(t, screen(), &assets, &levels).equaliser)
    };
    let full = draw(1.0);
    let mut lefts: Vec<i32> = full.iter().map(|(r, _)| r.left().round() as i32).collect();
    lefts.sort_unstable();
    lefts.dedup();
    assert_eq!(lefts.len(), 16);
    let (width, height) = (screen().width(), screen().height());
    assert!(full.iter().all(|(r, _)| r.left() >= 0.0 && r.right() <= width && r.top() >= 0.0 && r.bottom() <= height));
    let lowest = full.iter().max_by(|a, b| a.0.bottom().total_cmp(&b.0.bottom())).unwrap().1;
    let highest = full.iter().min_by(|a, b| a.0.top().total_cmp(&b.0.top())).unwrap().1;
    assert!(lowest.g() > lowest.r() && lowest.g() > 100, "green at the bottom: {lowest:?}");
    assert!(highest.r() > highest.g() * 2 && highest.r() > 100, "red at the top: {highest:?}");
    // From the bottom of the whole screen to its top.
    assert!(full.iter().map(|(r, _)| r.bottom()).fold(0.0, f32::max) > height - 4.0);
    assert!(full.iter().map(|(r, _)| r.top()).fold(height, f32::min) < 12.0);
    let (low, mid) = (draw(0.2).len(), draw(0.6).len());
    assert!(low < mid && mid < full.len(), "{low} {mid} {}", full.len());
    assert_eq!(draw(0.0).len(), 0);
}

#[test]
fn a_peak_dash_hangs_over_a_falling_level_then_falls() {
    let mut levels = Levels::default();
    levels.update(&[1.0; EQ_COLUMNS], 0.02);
    assert_eq!(levels.bars[0], 1.0);
    levels.update(&[0.0; EQ_COLUMNS], 0.1);
    assert!(levels.bars[0] < 1.0 && levels.bars[0] > 0.5, "falls smoothly: {}", levels.bars[0]);
    assert_eq!(levels.peaks[0], 1.0, "the peak hangs");
    for _ in 0..20 {
        levels.update(&[0.0; EQ_COLUMNS], 0.1);
    }
    assert!(levels.peaks[0] < 0.5 && levels.bars[0] == 0.0);
}

#[test]
fn the_equaliser_is_drawn_behind_the_bars() {
    let order = ["equaliser", "bars", "logo", "poppledonger", "scroller", "bobs"];
    let source = include_str!("about_sae.rs");
    let layers = source.split("for layer in [").nth(1).unwrap().split(']').next().unwrap().replace("scene.", "");
    let drawn: Vec<&str> = layers.split(',').map(str::trim).collect();
    assert_eq!(drawn, order);
}

#[test]
fn made_up_levels_are_the_same_for_the_same_time_and_move() {
    let t = second_song() + 30.0;
    assert_eq!(made_up_levels(t), made_up_levels(t));
    assert_ne!(made_up_levels(t), made_up_levels(t + 0.7));
}

/// The poppledonger's picture, on screen at `t` (None when there is none).
fn pop_bounds(t: f64, assets: &Assets) -> Option<Rect> {
    let drawn = scene(t, screen(), assets);
    (!drawn.poppledonger.is_empty()).then(|| picture_bounds(&drawn.poppledonger))
}

#[test]
fn the_poppledonger_comes_in_at_his_mark_and_bounces_a_bar_at_a_time_on_a_trampoline() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let join = second_song();
    let mark = join + POPPLEDONGER_IN;
    assert!(pop_bounds(mark - 0.05, &assets).is_none() && pop_bounds(mark - 30.0, &assets).is_none());
    assert!(pop_bounds(mark + 0.3, &assets).is_some());
    let bottom = screen().bottom();
    let stalks_top = bottom - (HEIGHT - POPPLEDONGER_MARGIN) * STALKS_ROW / POPPLEDONGER_SIZE.1;
    // The first bounce starts and ends at the stalks: it starts fully below the edge, and the mark is a bar start.
    assert!(SONGS[1].bar_starts.iter().any(|b| (*b - POPPLEDONGER_IN).abs() < 1e-9));
    let start = pop_bounds(mark + 0.001, &assets).unwrap();
    assert!(start.top() >= bottom - 0.5, "fully below the edge at the start: {start:?}");
    // At each later bar start only the stalks show.
    let bars = SONGS[1].bar_starts;
    let first = bars.iter().position(|b| *b >= POPPLEDONGER_IN).unwrap();
    for (n, bar) in bars.iter().enumerate().skip(first + 1).take(6) {
        let shown = pop_bounds(join + bar + 0.001, &assets).unwrap_or_else(|| panic!("bar {n} shows him"));
        assert!((shown.top() - stalks_top).abs() < 1.5, "bar {n}: top {} against {stalks_top}", shown.top());
    }
    // At the peak he is nearly the intro's whole height, centred, his cut feet at or below the bottom.
    for n in [first, first + 3] {
        let peak = pop_bounds(join + (bars[n] + bars[n + 1]) / 2.0, &assets).unwrap();
        assert!(peak.bottom() >= bottom - 0.5 && peak.bottom() <= bottom + 3.0, "{peak:?}");
        assert!(peak.height() >= HEIGHT - 12.0 && peak.height() <= HEIGHT);
        assert!(peak.top() < 12.0);
        assert!((peak.center().x - screen().center().x).abs() < 0.5);
    }
    // Rising, slowing to the peak and falling: the middle is above the quarter points.
    let (a, b) = (bars[first + 2], bars[first + 3]);
    let y = |f: f64| pop_bounds(join + a + (b - a) * f, &assets).unwrap().top();
    assert!(y(0.25) > y(0.5) && y(0.75) > y(0.5) && y(0.1) > y(0.25));
}

#[test]
fn the_poppledonger_is_over_the_logo_and_under_the_scroller_and_bobs() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let drawn = scene(second_song() + POPPLEDONGER_IN + 5.0, screen(), &assets);
    assert!(!drawn.logo.is_empty() && !drawn.poppledonger.is_empty() && !drawn.scroller.is_empty() && !drawn.bobs.is_empty());
}

/// Everything on the screen except the poppledonger, as a count of shapes.
fn others(drawn: &Scene) -> usize {
    drawn.equaliser.len() + drawn.bars.len() + drawn.logo.len() + drawn.scroller.len() + drawn.bobs.len()
}

fn pop_alpha(t: f64, assets: &Assets) -> u8 {
    let drawn = scene(t, screen(), assets);
    let Some(Shape::Mesh(mesh)) = drawn.poppledonger.first() else { return 0 };
    mesh.vertices[0].color.a()
}

/// How bright the bars are (the sum of their colours), for how far the rest has faded.
fn bar_light(t: f64, assets: &Assets) -> u32 {
    rect_colours(&scene(t, screen(), assets).bars).iter().map(|(_, c)| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b())).sum()
}

#[test]
fn the_ending_fades_everything_else_first_then_he_is_alone_and_fades_then_black_and_silence() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    let join = second_song();
    let at = |t: f64| join + t;
    // Before the music dies away all of it shows, and he's at full strength.
    let before = scene(at(OUTRO_AT - 0.1), screen(), &assets);
    assert!(!before.equaliser.is_empty() && !before.bars.is_empty() && !before.logo.is_empty() && !before.scroller.is_empty() && !before.bobs.is_empty());
    assert_eq!(pop_alpha(at(OUTRO_AT - 0.1), &assets), 255);
    // Half way through the fade: the rest dimmer, but he is still at full brightness.
    let half = at(OUTRO_AT + OUTRO_FADE_SECONDS / 2.0);
    let (full_bars, half_bars) = (bar_light(at(OUTRO_AT - 0.01), &assets), bar_light(half, &assets));
    assert!(half_bars < full_bars * 3 / 4 && half_bars > full_bars / 4, "{half_bars} of {full_bars}");
    assert_eq!(pop_alpha(half, &assets), 255);
    // The others are gone (nothing drawn) while he is still there at full strength, bouncing.
    let alone = at(OUTRO_AT + OUTRO_FADE_SECONDS);
    assert_eq!(others(&scene(alone, screen(), &assets)), 0);
    assert_eq!(pop_alpha(alone, &assets), 255);
    // He bounces on past the song's end, and fades out.
    let past_end = at(SONGS[1].seconds + 0.2);
    assert!(pop_bounds(past_end, &assets).is_some());
    let fading = at(OUTRO_AT + OUTRO_FADE_SECONDS + POPPLEDONGER_FADE_SECONDS / 2.0);
    let a = pop_alpha(fading, &assets);
    assert!(a > 60 && a < 200, "{a}");
    // Then the black: nothing at all, until the round is over.
    let black = at(OUTRO_AT + OUTRO_FADE_SECONDS + POPPLEDONGER_FADE_SECONDS + 0.05);
    assert_eq!(scene(black, screen(), &assets), Scene::default());
    assert_eq!(scene(cycle_seconds() - 0.05, screen(), &assets), Scene::default());
    let black_start = OUTRO_AT + OUTRO_FADE_SECONDS + POPPLEDONGER_FADE_SECONDS;
    assert!((SONGS[1].seconds + GAP_SECONDS - black_start - BLACK_SECONDS).abs() < 1e-9);
}

#[test]
fn the_restart_draws_exactly_what_the_first_round_drew() {
    let ctx = Context::default();
    let assets = assets(&ctx);
    // The picture repeats exactly every round: the same position in the next round draws the very same frame, at every
    // moment that matters from the first black to the end.
    for t in [0.0, 1.0, BARS_IN + 0.3, LOGO_DROPS + 0.5, BOBS_IN + 3.0, SCROLLER_IN + 7.0, 100.0, 160.0, second_song() + 90.0, second_song() + POPPLEDONGER_IN + 3.0, second_song() + OUTRO_AT + 1.0, cycle_seconds() - 0.5] {
        for rounds in 1..=3 {
            let later = t + rounds as f64 * cycle_seconds();
            assert_eq!(scene(t, screen(), &assets), scene(later, screen(), &assets), "{t} in round {rounds}");
        }
    }
    // The first seconds after the restart are black, then the bars come in, as the first time.
    let restart = cycle_seconds();
    assert_eq!(scene(restart + 1.0, screen(), &assets), Scene::default());
    assert!(scene(restart + BARS_IN - 0.05, screen(), &assets).bars.is_empty() && !scene(restart + BARS_IN + 0.5, screen(), &assets).bars.is_empty());
    assert!(!scene(restart + LOGO_DROPS + 0.5, screen(), &assets).logo.is_empty());
    assert!(scene(restart + BOBS_IN - 0.05, screen(), &assets).bobs.is_empty() && !scene(restart + BOBS_IN + 0.5, screen(), &assets).bobs.is_empty());
    // The scroller starts from its first letter again: at its mark the text is just off the right edge.
    let first = scene(restart + SCROLLER_IN + 0.05, screen(), &assets);
    assert_eq!(first, scene(SCROLLER_IN + 0.05, screen(), &assets));
    // The ripple and bar count are the first round's.
    assert!((ripple_amplitude(restart + 50.0) - ripple_amplitude(50.0)).abs() < 1e-6);
}

#[test]
fn the_poppledonger_picture_is_the_one_in_the_notes() {
    let (w, h, _) = crate::about_demo::rgba_png(POPPLEDONGER).expect("it decodes");
    assert_eq!((w as f32, h as f32), POPPLEDONGER_SIZE);
}

#[test]
fn s_u_n_o_is_its_own_word_and_both_can_share_the_s() {
    let ctx = Context::default();
    let mut trigger = Trigger::default();
    let mut got = Vec::new();
    // S A, then S U N O, then S A E: the S that breaks one word starts the other.
    for k in [Key::S, Key::A, Key::S, Key::U, Key::N, Key::O, Key::S, Key::A, Key::E] {
        let _ = ctx.run_ui(RawInput { events: with_releases(vec![key(k)]), ..Default::default() }, |ui| {
            if let Some(word) = trigger.feed(ui.ctx(), false) {
                got.push(word);
            }
        });
    }
    assert_eq!(got, [Word::Suno, Word::Sae]);
    // U, N and O are taken too, and their typed text with them.
    let mut left = Vec::new();
    let _ = Context::default().run_ui(RawInput { events: vec![key(Key::U), Event::Text("u".into()), key(Key::Escape)], ..Default::default() }, |ui| {
        let _ = trigger.feed(ui.ctx(), false);
        left = ui.ctx().input(|i| i.events.clone());
    });
    assert_eq!(left, vec![key(Key::Escape)]);
}
