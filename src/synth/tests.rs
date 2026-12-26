//! The tab without a window round it: its history, its keys and knobs, and the screen worked by a pretend mouse.

use super::*;
use crate::fm::patch::*;
use crate::midi_in::{Inputs, MadeUp, Message};
use eframe::egui::{self, Context, Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use std::time::{Duration, Instant};

fn quiet_tab() -> SynthTab {
    let mut tab = SynthTab::default();
    tab.silent_for_picture();
    tab
}

struct Screen {
    ctx: Context,
    size: egui::Vec2,
    time: f64,
}

impl Screen {
    fn new(width: f32, height: f32) -> Screen {
        let mut screen = Screen { ctx: Context::default(), size: vec2(width, height), time: 0.0 };
        screen.ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        screen.time = 1.0;
        screen
    }

    fn draw(&mut self, tab: &mut SynthTab, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.5;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), events, focused: true, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| {
            tab.before_frame();
            let free = !ui.ctx().text_edit_focused();
            tab.computer_keys(&ui.ctx().clone(), free);
            tab.draw(ui, false);
        });
        out.textures_delta.clear();
        out
    }

    /// Where some words are on the screen.
    fn find(&mut self, tab: &mut SynthTab, words: &str) -> Pos2 {
        let out = self.draw(tab, vec![]);
        texts(&out).into_iter().find(|(text, _)| text == words).unwrap_or_else(|| panic!("{words} isn't there: {:?}", texts(&out).iter().map(|t| &t.0).collect::<Vec<_>>())).1.center()
    }

    fn drag(&mut self, tab: &mut SynthTab, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.draw(tab, vec![Event::PointerMoved(from)]);
        self.draw(tab, vec![button(from, true)]);
        for part in [0.25, 0.5, 0.75, 1.0] {
            self.draw(tab, vec![Event::PointerMoved(from + (to - from) * part)]);
        }
        self.draw(tab, vec![button(to, false)]);
        self.draw(tab, vec![]);
    }
}

fn texts(out: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    fn within(shape: &egui::Shape, clip: egui::Rect, found: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => found.push((t.galley.text().to_string(), t.visual_bounding_rect().intersect(clip))),
            egui::Shape::Vec(all) => all.iter().for_each(|s| within(s, clip, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    out.shapes.iter().for_each(|s| within(&s.shape, s.clip_rect, &mut found));
    found
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }
}

#[test]
fn a_change_is_one_step_back_and_one_forward() {
    let mut tab = quiet_tab();
    assert!(!tab.is_modified() && !tab.can_undo());
    let was = tab.patch().clone();
    for level in [0.1, 0.2, 0.3] {
        tab.set(op(0, LEVEL), level);
        tab.settle_when_still(true);
    }
    tab.settle_when_still(false);
    assert!(tab.is_modified());
    tab.undo();
    assert_eq!(tab.patch(), &was);
    assert!(!tab.can_undo() && !tab.is_modified());
    tab.redo();
    assert_eq!(tab.patch().get(op(0, LEVEL)), 0.3);
}

#[test]
fn a_surprise_can_be_gone_back_from_and_nothing_is_lost() {
    let mut tab = quiet_tab();
    tab.set(CUTOFF, 900.0);
    let mine = tab.patch().clone();
    tab.surprise(1);
    let first = tab.patch().clone();
    assert!(first != mine && tab.can_go_back());
    tab.set(BRIGHTNESS, 0.7);
    tab.settle();
    tab.surprise(2);
    tab.go_back();
    assert_eq!(tab.patch().get(BRIGHTNESS), 0.7, "as it was left");
    tab.go_back();
    assert_eq!(tab.patch(), &mine);
}

#[test]
fn changes_to_a_file_are_asked_about_before_another_sound_takes_its_place() {
    let mut tab = quiet_tab();
    tab.mark_saved(Path::new("mine.limfm"));
    tab.choose_ours(1);
    assert!(tab.waiting.is_none(), "nothing to lose");
    tab.undo();
    tab.set(CUTOFF, 900.0);
    tab.choose_ours(2);
    assert!(tab.waiting.is_some() && tab.path().is_some());
    tab.mark_saved(Path::new("mine.limfm"));
    tab.go_on();
    assert!(tab.path().is_none() && !tab.is_modified());
}

#[test]
fn keys_sound_while_its_drawn_and_stop_when_it_isnt() {
    let driver = MadeUp::default();
    driver.plug("1", "Keys");
    let inputs = Inputs::made_up(&driver);
    let mut tab = SynthTab::default();
    let mut engine = tab.playing.test(&inputs);
    let mut screen = Screen::new(1280.0, 620.0);
    screen.draw(&mut tab, vec![]);
    let mut loud = || {
        let (mut left, mut right) = (vec![0.0f32; 9600], vec![0.0f32; 9600]);
        engine.render(&mut left, &mut right);
        left.iter().chain(&right).fold(0.0f32, |most, s| most.max(s.abs()))
    };
    assert_eq!(loud(), 0.0);
    screen.draw(&mut tab, vec![key(Key::Z, true)]);
    assert!(tab.is_held(60));
    assert!(loud() > 0.01);
    screen.draw(&mut tab, vec![]);
    assert!(tab.is_sounding());
    screen.draw(&mut tab, vec![key(Key::Z, false)]);
    assert!(!tab.is_held(60));
    // Silence is sent like any other change, and is heard.
    (0..OPS).for_each(|i| tab.set(op(i, HEARD), 0.0));
    screen.draw(&mut tab, vec![key(Key::X, true)]);
    for _ in 0..20 {
        loud();
    }
    assert!(loud() < 1e-3);
    // Another tab in front: a frame without this one drawn.
    tab.before_frame();
    tab.before_frame();
    assert!(!tab.is_held(62) && !tab.playing.has_sound());
}

#[test]
fn stop_all_sound_silences_what_a_pedal_and_an_echo_hold() {
    let driver = MadeUp::default();
    driver.plug("1", "Keys");
    let inputs = Inputs::made_up(&driver);
    let mut tab = SynthTab::default();
    let mut engine = tab.playing.test(&inputs);
    let mut screen = Screen::new(1280.0, 620.0);
    for (place, value) in [(ECHO, 1.0), (REVERB, 1.0)] {
        tab.set(place, value);
    }
    screen.draw(&mut tab, vec![]);
    // Another thread opens the keyboard, and what's played before that isn't heard.
    let begun = Instant::now();
    while !inputs.in_words().0.contains("Ready") {
        assert!(begun.elapsed() < Duration::from_secs(20), "the keyboard never opened");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut loud = |frames: usize| {
        let (mut left, mut right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        engine.render(&mut left, &mut right);
        left.iter().chain(&right).fold(0.0f32, |most, s| most.max(s.abs()))
    };
    let play = |bytes: &[u8]| driver.send("1", bytes);
    for by_key in [false, true] {
        // The pedal goes down and is never let go of, as when its plug's pulled out.
        play(&[0xB0, 64, 127]);
        play(&[0x90, 60, 100]);
        loud(9600);
        play(&[0x80, 60, 0]);
        assert!(loud(48_000) > 0.005, "the pedal holds it");
        if by_key {
            screen.draw(&mut tab, vec![key(Key::Escape, true)]);
            screen.draw(&mut tab, vec![key(Key::Escape, false)]);
        } else {
            let at = screen.find(&mut tab, "\u{25A0} Stop all sound");
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            screen.draw(&mut tab, vec![Event::PointerMoved(at)]);
            screen.draw(&mut tab, vec![button(true)]);
            screen.draw(&mut tab, vec![button(false)]);
        }
        loud(4800);
        let left = loud(9600);
        assert!(left < 1e-5, "all of it has stopped: {left}, by the key: {by_key}");
        assert!(!tab.is_sounding() && !tab.is_held(60));
        // The next note plays, and ends when it's let go of.
        play(&[0x90, 64, 100]);
        assert!(loud(9600) > 0.005);
        play(&[0x80, 64, 0]);
        for _ in 0..20 {
            loud(48_000);
        }
        assert!(!tab.is_sounding(), "the pedal has let go");
    }
}

#[test]
fn the_octave_moves_and_a_held_key_lets_go_of_its_own_note() {
    let mut tab = quiet_tab();
    let mut screen = Screen::new(1280.0, 620.0);
    screen.draw(&mut tab, vec![key(Key::Q, true)]);
    assert!(tab.is_held(72));
    screen.draw(&mut tab, vec![key(Key::PageUp, true), key(Key::PageUp, false), key(Key::Z, true)]);
    assert!(tab.is_held(72), "both play it");
    screen.draw(&mut tab, vec![key(Key::Q, false)]);
    assert!(tab.is_held(72), "Z still does");
    screen.draw(&mut tab, vec![key(Key::Z, false)]);
    assert!(!tab.is_held(72));
    (0..20).for_each(|_| drop(screen.draw(&mut tab, vec![key(Key::PageDown, true), key(Key::PageDown, false), key(Key::M, true), key(Key::M, false)])));
    assert_eq!(tab.octave, 0);
}

#[test]
fn a_knob_learns_a_setting_and_moves_it() {
    let mut tab = quiet_tab();
    let control = settings::control(CUTOFF).unwrap();
    tab.learner.learn(*control);
    let turn = |tab: &mut SynthTab, value| tab.hear("Keys", Message::Controller { channel: 0, number: 30, value });
    (60..70).for_each(|v| turn(&mut tab, v));
    assert!(!tab.learner.learned(control.id).is_empty());
    for v in (0..=127).chain((0..=127).rev()) {
        turn(&mut tab, v);
    }
    assert!(tab.patch().get(CUTOFF) < 30.0, "{}", tab.patch().get(CUTOFF));
    tab.settle();
    tab.undo();
    assert!(!tab.can_undo(), "a knob's whole turn is one change");
}

#[test]
fn every_page_fits_at_every_size() {
    for (width, height) in [(700.0, 420.0), (1270.0, 520.0), (1270.0, 620.0), (1900.0, 950.0), (2500.0, 1300.0)] {
        let mut screen = Screen::new(width, height);
        let mut tab = quiet_tab();
        let all = [Section::Operator, Section::Filter, Section::Loudness, Section::Pitch, Section::Waves, Section::Routes, Section::Whole];
        for synth in Synth::ALL {
            tab.change_synth(synth);
            for (page, section) in all.into_iter().map(|s| (Page::Full, s)).chain([(Page::Simple, Section::Operator)]) {
                (tab.page, tab.section) = (page, section);
                (0..3).for_each(|_| drop(screen.draw(&mut tab, vec![])));
                let out = screen.draw(&mut tab, vec![]);
                let found = texts(&out);
                assert!(found.len() > 30);
                for (text, rect) in found {
                    assert!(rect.width() <= 0.0 || rect.left() >= -1.0 && rect.right() <= width + 1.0, "{text} at {rect:?} in {width} ({synth:?}, {page:?}, {section:?})");
                }
            }
        }
    }
}

#[test]
fn dragging_one_operator_to_another_joins_them_as_one_change() {
    let mut tab = quiet_tab();
    tab.page = Page::Full;
    tab.arrange(31);
    let before = tab.patch().clone();
    let mut screen = Screen::new(1270.0, 620.0);
    (0..4).for_each(|_| drop(screen.draw(&mut tab, vec![])));
    // The large numbers in the blocks: they're the last of each on the left side of the page.
    let out = screen.draw(&mut tab, vec![]);
    let block = |n: &str| texts(&out).into_iter().filter(|(t, r)| t == n && r.left() > 190.0 && r.left() < 660.0 && r.top() < 480.0).map(|t| t.1.center()).next_back().unwrap();
    screen.drag(&mut tab, block("1"), block("3"));
    assert!(tab.patch().get(joins(0, 2)) > 0.0, "joined");
    tab.undo();
    assert_eq!(tab.patch(), &before);
}

#[test]
fn a_bar_is_dragged_typed_in_and_worked_by_the_arrows() {
    let mut tab = quiet_tab();
    (tab.page, tab.section) = (Page::Full, Section::Whole);
    tab.set(DRIVE, 0.2);
    tab.settle();
    let mut screen = Screen::new(1270.0, 620.0);
    let at = screen.find(&mut tab, settings::label(DRIVE));
    screen.drag(&mut tab, at, at + vec2(60.0, 0.0));
    let dragged = tab.patch().get(DRIVE);
    assert!(dragged > 0.4, "{dragged}");
    tab.undo();
    assert_eq!(tab.patch().get(DRIVE), 0.2, "the drag was one change");

    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    screen.draw(&mut tab, vec![Event::PointerMoved(at), button(true)]);
    screen.draw(&mut tab, vec![button(false)]);
    // The arrows are the bar's from the frame after it's chosen.
    screen.draw(&mut tab, vec![]);
    screen.draw(&mut tab, vec![key(Key::ArrowRight, true)]);
    assert!(tab.patch().get(DRIVE) > 0.2);
    screen.draw(&mut tab, vec![key(Key::Enter, true)]);
    screen.draw(&mut tab, vec![]);
    screen.draw(&mut tab, vec![Event::Text("75".into())]);
    screen.draw(&mut tab, vec![key(Key::Enter, true)]);
    screen.draw(&mut tab, vec![]);
    assert!((tab.patch().get(DRIVE) - 0.75).abs() < 1e-3, "{}", tab.patch().get(DRIVE));
    assert!(tab.ui_is_idle());
}

#[test]
fn the_mouse_plays_the_piano_and_slides() {
    let mut tab = quiet_tab();
    let mut screen = Screen::new(1270.0, 620.0);
    let c4 = screen.find(&mut tab, "C4");
    let button = |pressed| Event::PointerButton { pos: c4, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    screen.draw(&mut tab, vec![Event::PointerMoved(c4)]);
    screen.draw(&mut tab, vec![button(true)]);
    assert_eq!(tab.held_by(Held::Mouse), [60]);
    let c5 = screen.find(&mut tab, "C5");
    screen.draw(&mut tab, vec![Event::PointerMoved(pos2(c5.x, c5.y))]);
    assert_eq!(tab.held_by(Held::Mouse), [72]);
    screen.draw(&mut tab, vec![button(false)]);
    screen.draw(&mut tab, vec![]);
    assert!(tab.held_by(Held::Mouse).is_empty());
}

#[test]
fn each_synthesizer_keeps_its_sound_when_another_is_chosen() {
    let mut tab = quiet_tab();
    assert_eq!(tab.synth(), Synth::Fm);
    tab.choose_ours(2);
    tab.change_synth(Synth::Analogue);
    let first = crate::fm::sounds::first_of(Synth::Analogue);
    assert_eq!((tab.synth(), tab.origin().from), (Synth::Analogue, From::Ours(first)), "its first sound, to begin with");
    tab.choose_ours(first + 3);
    tab.set(CUTOFF, 1234.0);
    tab.settle();
    let mine = tab.patch().clone();
    tab.change_synth(Synth::Fm);
    assert_eq!(tab.patch(), &ours(2).0.patch);
    tab.change_synth(Synth::Analogue);
    assert_eq!(tab.patch(), &mine, "as it was left");
    tab.undo();
    assert_eq!(tab.synth(), Synth::Fm, "undo goes back");
    tab.change_synth(Synth::Analogue);
    tab.surprise(3);
    assert_eq!(tab.synth(), Synth::Analogue, "a surprise is the same synthesizer's");
}

#[test]
fn a_click_chooses_the_synthesizer_and_its_sounds_are_listed() {
    let mut tab = quiet_tab();
    let mut screen = Screen::new(1270.0, 620.0);
    (0..3).for_each(|_| drop(screen.draw(&mut tab, vec![])));
    let at = screen.find(&mut tab, settings::synth_name(Synth::Analogue));
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    screen.draw(&mut tab, vec![Event::PointerMoved(at)]);
    screen.draw(&mut tab, vec![button(true)]);
    screen.draw(&mut tab, vec![button(false)]);
    assert_eq!(tab.synth(), Synth::Analogue);
    let words: Vec<String> = texts(&screen.draw(&mut tab, vec![])).into_iter().map(|t| t.0).collect();
    assert!(words.iter().any(|w| w == "Rubber bass") && !words.iter().any(|w| w == "Marimba" || w == "DX7 file\u{2026}"), "{words:?}");
}
