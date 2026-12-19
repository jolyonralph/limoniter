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
    for part in ["SMK-25 II", "Ready", "Knob: controller 74, channel 1, value 93", "Key or pad: C4 (60)", "Set up the knobs", "Set up the pads"] {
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
    panel.learner.learn_each(&CONTROLS);
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Turn the knob or move the slider for Level"));
    let escape = || Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    assert!(!words(&mut panel, &ctx, vec![escape()]).contains("Turn the knob"));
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
    assert!(words(&mut panel, &ctx, Vec::new()).contains("controller 64 on channel 1"));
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
