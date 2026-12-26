use super::*;
use crate::engine::drums::Drums;
use crate::engine::instrument::{Part, Sine};
use crate::engine::remote::engine;
use crate::engine::speakers::{Blocks, Feed};
use eframe::egui::{Event, Rect};
use std::path::PathBuf;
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
    // Nothing was heard, and it says why, until the page is left.
    assert!(shown.contains("so the keys and pads make no sound"), "{shown}");
    // No test has speakers, so it says so.
    panel.try_it();
    assert!(!panel.sounding() && words(&mut panel, &ctx, Vec::new()).contains("There's no sound device"));
    // Another page: the keyboard is let go.
    panel.before_frame(&ctx);
    panel.before_frame(&ctx);
    wait(|| !driver.is_open("1"));
    assert!(!words(&mut panel, &ctx, Vec::new()).contains("make no sound"));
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

/// Has the SoundFont read, and draws the page until it has been: on a busy computer that goes on in the background.
fn read_font(panel: &mut Panel, ctx: &Context) {
    let begun = Instant::now();
    panel.parts();
    while panel.keys.is_reading().is_some() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
        panel.look_at_reading();
    }
    words(panel, ctx, Vec::new());
}

/// A SoundFont of two sounds, written where only this test looks.
fn font_at() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("limoniter-keys-{}.sf2", std::process::id())))
}

#[test]
fn the_keys_play_the_soundfont_chosen_or_the_plain_tone() {
    let ctx = Context::default();
    let (mut panel, ..) = plugged();
    panel.keys.font_at = || None;
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Choose a SoundFont"));
    assert!(panel.keys.now() == Keys::Plain && panel.parts().len() == 2);

    let path = font_at().unwrap();
    std::fs::write(&path, crate::soundfont::tests::tiny()).unwrap();
    panel.keys.font_at = font_at;
    let shown = words(&mut panel, &ctx, Vec::new());
    assert!(shown.contains("The SoundFont's first sound") && panel.keys.font.is_none(), "not read until it's wanted");
    read_font(&mut panel, &ctx);
    // How loud a note is half a second on, when only a looped sound would still be there.
    let mut heard = |choice: Option<Keys>| {
        if choice.is_some() {
            panel.choose(choice);
        }
        let (mut made, mut remote) = engine(panel.parts(), 48_000);
        if let Keys::Font(bank, program) = panel.keys.now() {
            remote.control(KEYS, crate::soundfont::player::choose(bank, program));
        }
        remote.note_on(KEYS, 60, 100);
        let (mut left, mut right) = (vec![0f32; 24_000], vec![0f32; 24_000]);
        made.render(&mut left, &mut right);
        (panel.keys.now(), left[23_000..].iter().fold(0f32, |most, s| most.max(s.abs())))
    };
    let (first, loud) = heard(None);
    assert!(first == Keys::Font(0, 5) && loud > 0.01);
    assert_eq!(heard(Some(Keys::Font(128, 0))), (Keys::Font(128, 0), 0.0));
    assert!(heard(Some(Keys::Plain)).1 > 0.01);
    panel.choose(Some(Keys::Font(0, 5)));
    assert!(words(&mut panel, &ctx, Vec::new()).contains("Test Sine"));
    // One that can't be read: the plain tone, and why.
    std::fs::write(&path, b"not one").unwrap();
    panel.keys.font = None;
    read_font(&mut panel, &ctx);
    let shown = words(&mut panel, &ctx, Vec::new());
    std::fs::remove_file(path).unwrap();
    assert!(panel.keys.now() == Keys::Plain && shown.contains("This isn't a SoundFont 2 file"), "{shown}");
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
    assert_eq!(buttons.len(), USUAL.len());
    click(&mut panel, &ctx, buttons[PAN]);
    assert_eq!(panel.learner.learning().map(|c| c.id), Some("pan"));
    driver.send("1", &[0xB0, 74, 10, 74, 11, 74, 12]);
    let shown = words(&mut panel, &ctx, Vec::new());
    assert!(shown.contains("Controller 74") && !shown.contains("Turn a knob now"), "{shown}");
    assert_eq!(places(&mut panel, &ctx, "Assign controller", Vec::new()).len(), USUAL.len() - 1);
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

#[test]
fn the_keys_play_the_fm_synthesizer_with_no_soundfont() {
    let ctx = Context::default();
    let (mut panel, driver, _) = plugged();
    panel.keys.font_at = || None;
    let shown = words(&mut panel, &ctx, Vec::new());
    assert!(shown.contains("The keys play") && shown.contains("A plain tone") && !shown.contains("Brightness"));
    wait(|| driver.is_open("1"));
    // The list has them, under their own heading.
    let list = places(&mut panel, &ctx, "A plain tone", Vec::new())[0];
    click(&mut panel, &ctx, list);
    let open = words(&mut panel, &ctx, Vec::new());
    assert!(open.contains("FM synthesizer") && open.contains("Electric piano"), "{open}");
    let bell = places(&mut panel, &ctx, "Bell", Vec::new())[0];
    click(&mut panel, &ctx, bell);
    assert!(panel.keys.now() == Keys::Fm(2) && panel.keys.name() == "Bell");
    let shown = words(&mut panel, &ctx, Vec::new());
    for part in ["Brightness", "Bite", "Attack", "Release", "Width", "Space", "50%"] {
        assert!(shown.contains(part), "{part} in {shown}");
    }
    assert_eq!(places(&mut panel, &ctx, "Assign controller", Vec::new()).len(), SYNTH.len());

    // They sound, and the simple controls reach them.
    let heard = |panel: &mut Panel, change: Option<f32>| {
        let (mut made, mut remote) = engine(panel.parts(), 48_000);
        remote.control(KEYS, crate::fm::patch::choose(2));
        if let Some(value) = change {
            remote.control(KEYS, patch::change(synth_setting(BRIGHTNESS).unwrap().0, value));
        }
        remote.note_on(KEYS, 60, 100);
        let (mut left, mut right) = (vec![0f32; 24_000], vec![0f32; 24_000]);
        made.render(&mut left, &mut right);
        left
    };
    let bell = heard(&mut panel, None);
    assert!(bell.iter().any(|s| s.abs() > 0.1) && heard(&mut panel, Some(0.5)) == bell && heard(&mut panel, Some(0.9)) != bell);
}

#[test]
fn the_synthesizers_knobs_are_kept_apart() {
    let ctx = Context::default();
    let (mut panel, driver, _) = plugged();
    panel.keys.font_at = || None;
    words(&mut panel, &ctx, Vec::new());
    wait(|| driver.is_open("1"));
    let turn = |panel: &mut Panel, knob: u8, values: std::ops::Range<u8>| {
        values.for_each(|v| driver.send("1", &[0xB0, knob, v]));
        words(panel, &ctx, Vec::new())
    };
    // Two knobs for the plain tone.
    for (which, knob) in [(LEVEL, 30), (ATTACK, 31)] {
        panel.learner.learn(CONTROLS[which]);
        turn(&mut panel, knob, 60..64);
    }
    panel.choose(Some(Keys::Fm(0)));
    let has = |panel: &Panel, set: &str, id: &str| panel.learner.book.keyboards["SMK-25 II"].sets.get(set).is_some_and(|entries| entries.iter().any(|e| e.control == id));
    // The level's knob goes on working, and the attack's works the synthesizer's attack.
    assert!(turn(&mut panel, 31, 50..80).contains("Controller 31"));
    assert!((panel.values[FM_ATTACK] - 79.0 / 127.0).abs() < 1e-6 && panel.values[ATTACK] == 0.005, "{}", panel.values[FM_ATTACK]);
    // That knob is given to the brightness: here it's only that, and the plain tone still has it.
    panel.learner.learn(CONTROLS[BRIGHTNESS]);
    turn(&mut panel, 31, 60..64);
    turn(&mut panel, 31, 60..100);
    assert!((panel.values[BRIGHTNESS] - 99.0 / 127.0).abs() < 1e-6 && (panel.values[FM_ATTACK] - 79.0 / 127.0).abs() < 1e-6);
    assert!(has(&panel, "synth", "brightness") && has(&panel, "try-it", "attack") && panel.learner.learned("attack").is_empty());
    // One of the shared ones is learned for both, and takes the knob off the synthesizer's.
    panel.learner.learn(CONTROLS[PAN]);
    turn(&mut panel, 31, 60..64);
    assert!(has(&panel, "try-it", "pan") && !has(&panel, "synth", "pan") && !has(&panel, "synth", "brightness"));
    // Another sound is heard as it was made, and the plain tone has its controls back.
    panel.choose(Some(Keys::Fm(1)));
    assert_eq!(panel.values[BRIGHTNESS..=SPACE], [0.5; 6]);
    panel.choose(Some(Keys::Plain));
    assert!(!words(&mut panel, &ctx, Vec::new()).contains("Brightness"));
    assert!(!panel.learner.learned("pan").is_empty() && !panel.learner.learned("level").is_empty());
}
