use super::*;
use crate::engine::remote::Answer;

fn answer(wait_ms: u64, delay_ms: u64) -> Answer {
    Answer { from: 0, stamp: 1, wait: wait_ms * 1_000_000, delay: delay_ms * 1_000_000 }
}

fn key(key: Key, repeat: bool) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat, modifiers: egui::Modifiers::NONE }
}

/// Draws one frame, and gives the words on it.
fn frame(tester: &mut Tester, ctx: &Context, events: Vec<Event>) -> String {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(520.0, 900.0));
    let raw = egui::RawInput { screen_rect: Some(screen), events, ..egui::RawInput::default() };
    let mut output = ctx.run_ui(raw, |ui| {
        tester.take_keys(ui.ctx());
        tester.draw(ui);
    });
    output.textures_delta.clear();
    let mut words = String::new();
    fn add(shape: &egui::Shape, words: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                words.push_str(text.galley.text());
                words.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| add(s, words)),
            _ => {}
        }
    }
    output.shapes.iter().for_each(|s| add(&s.shape, &mut words));
    words
}

#[test]
fn the_sizes_offered_are_those_the_system_allows() {
    assert_eq!(delay::sizes(None), Vec::<u32>::new());
    assert_eq!(delay::sizes(Some((100, 600))), [128, 256, 512]);
    assert_eq!(delay::sizes(Some((1, 1 << 20))).first(), Some(&16));
}

#[test]
fn the_figures_add_up() {
    assert_eq!(figures(&[]), None);
    let f = figures(&[answer(2, 10), answer(8, 20)]).unwrap();
    assert_eq!((f.wait, f.longest_wait, f.delay, f.total, f.longest_total), (5.0, 8.0, 15.0, 20.0, 28.0));
}

#[test]
fn the_window_and_the_copied_text_say_which_is_measured() {
    let mut tester = Tester::default();
    tester.made_up();
    let words = frame(&mut tester, &Context::default(), Vec::new());
    for part in ["Made-up speakers, 48000 Hz, 2 channels", "480 samples (10.0 ms)", "measured", "the system's own word", "20.0 ms", "Last key", "3 times", "Not counted"] {
        assert!(words.contains(part), "{part} in {words}");
    }
    let text = tester.report.as_ref().unwrap().text();
    for part in ["Block the system gives (measured): 480 samples (10.0 ms)", "Key to its block (measured): 4.8 ms", "Output delay (the system's own word): 20.0 ms", "Together: 24.8 ms", "Block size asked for: 128", "Not counted"] {
        assert!(text.contains(part), "{part} in {text}");
    }
}

#[test]
fn with_no_speakers_it_says_so_and_holds_nothing() {
    // No test opens a sound device (see `sound_device`), so both buttons find none.
    for start in [|t: &mut Tester| t.measure(None, Vec::new(), true), Tester::listen] {
        let mut tester = Tester::default();
        start(&mut tester);
        assert!(!tester.sounding() && matches!(tester.doing, Doing::Nothing));
        assert!(frame(&mut tester, &Context::default(), Vec::new()).contains("There's no sound device to play through."));
    }
}

#[test]
fn a_size_thats_refused_is_noted() {
    let mut tester = Tester::default();
    tester.made_up();
    tester.measure(Some(64), vec![128], false);
    let rows = &tester.report.as_ref().unwrap().rows;
    assert!(rows.len() == 4 && rows.iter().filter(|r| r.trouble.is_some()).count() == 2);
    assert!(matches!(tester.doing, Doing::Nothing));
}

#[test]
fn listening_takes_every_key_and_stops_at_escape_or_on_another_page() {
    let ctx = Context::default();
    let mut tester = Tester { doing: Doing::Listening, drawn: true, ..Tester::default() };
    let mut seen = 9;
    let mut look = |tester: &mut Tester, events: Vec<Event>| {
        let raw = egui::RawInput { events, ..egui::RawInput::default() };
        let mut output = ctx.run_ui(raw, |ui| {
            tester.take_keys(ui.ctx());
            seen = ui.ctx().input(|i| i.events.len());
        });
        output.textures_delta.clear();
        seen
    };
    assert_eq!(look(&mut tester, vec![key(Key::A, false), Event::Text("a".into()), key(Key::A, true)]), 0);
    assert!(matches!(tester.doing, Doing::Listening));
    tester.drawn = true;
    assert_eq!(look(&mut tester, vec![key(Key::Escape, false)]), 0, "Settings doesn't close too");
    assert!(matches!(tester.doing, Doing::Nothing));
    assert_eq!(look(&mut tester, vec![key(Key::A, false)]), 1, "the keys are the window's again");
    let mut tester = Tester { doing: Doing::Listening, ..Tester::default() };
    assert_eq!(look(&mut tester, vec![key(Key::A, false)]), 1);
    assert!(matches!(tester.doing, Doing::Nothing), "its page wasn't drawn");
}
