use super::*;
use crate::engine::remote::engine;
use crate::engine::speakers::{Blocks, Feed};
use eframe::egui::{Event, Rect};
use std::sync::Arc;

fn words(panel: &mut Panel, ctx: &Context, events: Vec<Event>) -> String {
    let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(500.0, 1400.0))), events, ..egui::RawInput::default() };
    let mut output = ctx.run_ui(raw, |ui| {
        panel.before_frame(ui.ctx());
        panel.draw(ui);
    });
    output.textures_delta.clear();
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
    let mut words = String::new();
    output.shapes.iter().for_each(|s| add(&s.shape, &mut words));
    words
}

fn plugged() -> (Panel, MadeUp, Inputs) {
    let driver = MadeUp::default();
    driver.plug("1", "SMK-25 II");
    let inputs = Inputs::made_up(&driver);
    (Panel { inputs: Some(inputs.clone()), ..Panel::default() }, driver, inputs)
}

fn wait(done: impl Fn() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_page_says_what_arrives_and_lets_go_when_its_left() {
    let ctx = Context::default();
    let (mut panel, driver, _) = plugged();
    words(&mut panel, &ctx, Vec::new());
    wait(|| driver.is_open("1"));
    driver.send("1", &[0xB0, 74, 93, 0xF8, 0x90, 60, 100, 60, 0]);
    let shown = words(&mut panel, &ctx, Vec::new());
    for part in ["SMK-25 II", "Ready", "Knob: controller 74, channel 1, value 93", "Key or pad: C4 (60)", "Assign controller", "Set up the pads"] {
        assert!(shown.contains(part), "{part} in {shown}");
    }
    assert!(!shown.contains("Let go") && !shown.contains("Clock"));
    // No test has speakers, so it says so.
    panel.try_it();
    assert!(!panel.sounding() && words(&mut panel, &ctx, Vec::new()).contains("There's no sound device"));
    // Another page: the keyboard is let go.
    panel.before_frame(&ctx);
    panel.before_frame(&ctx);
    wait(|| !driver.is_open("1"));
}

#[test]
fn escape_ends_learning_and_goes_no_further() {
    let ctx = Context::default();
    let (mut panel, ..) = plugged();
    words(&mut panel, &ctx, Vec::new());
    panel.learner.learn(CONTROLS[LEVEL]);
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Turn a knob now"));
    let escape = || Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    assert!(!words(&mut panel, &ctx, vec![escape()]).contains("Turn a knob now"));
    assert!(!panel.learner.busy());
    assert!(!ctx.input(|i| i.key_pressed(Key::Escape)), "Settings doesn't close too");
    words(&mut panel, &ctx, vec![escape()]);
    assert!(ctx.input(|i| i.key_pressed(Key::Escape)), "and the next one does close it");
}

#[test]
fn a_learned_knob_moves_the_control_and_isnt_the_instruments_any_more() {
    let ctx = Context::default();
    let (mut panel, driver, inputs) = plugged();
    words(&mut panel, &ctx, Vec::new());
    wait(|| driver.is_open("1"));
    let (made, remote) = engine(vec![Part::new(Sine::held()), Part::new(Drums::new())], 48_000);
    let mut feed = Feed::new(made, Arc::new(Blocks::default()));
    let _playing = inputs.play(remote.lines(), None, Plan::Play { keys: KEYS, drums: DRUMS });
    let mut voices = |frames: usize| {
        (0..frames / 480).for_each(|_| feed.fill(&mut [0f32; 960], 2, Default::default()));
        remote.voices()
    };
    // The pedal's own controller, so that it can be told whether it got through to the notes.
    panel.learner.learn(CONTROLS[PAN]);
    driver.send("1", &[0xB0, 64, 100, 64, 101, 64, 102]);
    words(&mut panel, &ctx, Vec::new());
    driver.send("1", &[0xB0, 64, 0, 64, 127, 0x90, 60, 100, 60, 0]);
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Controller 64"));
    assert_eq!(panel.values[PAN], 1.0);
    assert_eq!(voices(48_000), 0, "it holds no notes now, though it was down when it was learned");

    // The pads, from the same keyboard.
    panel.learner.set_up_pads();
    words(&mut panel, &ctx, Vec::new());
    driver.send("1", &[0x90, 62, 100]);
    assert_eq!(voices(960), 0, "nothing plays while it's being told which is which");
    words(&mut panel, &ctx, Vec::new());
    driver.send("1", &[0x90, 36, 100]);
    let shown = words(&mut panel, &ctx, Vec::new());
    for part in ["Bass drum", "The keys are on channel 1 too, so the key C2", "Done"] {
        assert!(shown.contains(part), "{part} in {shown}");
    }
    panel.learner.stop();
    words(&mut panel, &ctx, Vec::new());
    driver.send("1", &[0x90, 36, 100]);
    assert_eq!(voices(960), 1);
    assert_eq!(voices(96_000), 0, "a drum ends by itself");
}

#[test]
fn unticking_is_kept() {
    let ctx = Context::default();
    let (mut panel, driver, inputs) = plugged();
    words(&mut panel, &ctx, Vec::new());
    wait(|| driver.is_open("1"));
    panel.learner.book.keyboard("SMK-25 II").off = true;
    panel.learner.touch();
    words(&mut panel, &ctx, Vec::new());
    wait(|| !driver.is_open("1") && inputs.shown()[0].status == Status::Off);
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Not used"));
}

/// Where a piece of text is drawn, counting from the top.
fn places(panel: &mut Panel, ctx: &Context, wanted: &str, events: Vec<Event>) -> Vec<egui::Pos2> {
    let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(500.0, 1400.0))), events, ..egui::RawInput::default() };
    let mut output = ctx.run_ui(raw, |ui| panel.draw(ui));
    output.textures_delta.clear();
    let mut found: Vec<egui::Pos2> = output.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { (t.galley.text() == wanted).then(|| t.visual_bounding_rect().center()) } else { None }).collect();
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    found
}

fn click(panel: &mut Panel, ctx: &Context, at: egui::Pos2) {
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
        places(panel, ctx, "", events);
    }
}

#[test]
fn each_control_has_a_button_that_gives_it_a_knob() {
    let ctx = Context::default();
    let (mut panel, driver, _) = plugged();
    words(&mut panel, &ctx, Vec::new());
    wait(|| driver.is_open("1"));
    let buttons = places(&mut panel, &ctx, "Assign controller", Vec::new());
    assert_eq!(buttons.len(), CONTROLS.len());
    click(&mut panel, &ctx, buttons[PAN]);
    assert_eq!(panel.learner.learning().map(|c| c.id), Some("pan"));
    driver.send("1", &[0xB0, 74, 10, 74, 11, 74, 12]);
    let shown = words(&mut panel, &ctx, Vec::new());
    assert!(shown.contains("Controller 74") && !shown.contains("Turn a knob now"), "{shown}");
    assert_eq!(places(&mut panel, &ctx, "Assign controller", Vec::new()).len(), CONTROLS.len() - 1);
    // Clicked again and once more: asked for another, and then left as it was.
    for learning in [true, false] {
        let at = places(&mut panel, &ctx, if learning { "Controller 74" } else { "Turn a knob now\u{2026}" }, Vec::new())[0];
        click(&mut panel, &ctx, at);
        assert_eq!(panel.learner.learning().is_some(), learning);
    }
    let cross = places(&mut panel, &ctx, "\u{2715}", Vec::new())[0];
    click(&mut panel, &ctx, cross);
    assert!(panel.learner.learned("pan").is_empty());
}
