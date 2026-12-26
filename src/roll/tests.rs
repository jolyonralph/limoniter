//! The piano roll without a window round it: worked by a pretend mouse and keyboard, and heard through the engine with
//! no speakers.

use super::*;
use crate::engine::player::Engine;
use crate::fm::sounds::patches;
use crate::midi_doc::setup::{FmSound, Keep, LOUDEST};
use crate::midi_in::{Inputs, MadeUp};
use eframe::egui::{self, Context, Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use std::sync::Arc;

/// A track of crotchets going up from C4, after one for the tempo.
fn song(notes: usize) -> MidiSong {
    let mut song = MidiSong::new();
    let t = (0..song.tracks.len()).find(|t| !song.is_conductor(*t)).unwrap();
    let edits: Vec<Edit> = (0..notes).map(|i| Edit::AddNote(t, note(60 + (i % 12) as u8, i as u64 * 480, 480))).collect();
    if !edits.is_empty() {
        song.edit(&edits).unwrap();
    }
    song
}

fn note(key: u8, start: u64, length: u64) -> NewNote {
    NewNote { channel: 0, key, velocity: 96, start, length: Some(length), release: 64 }
}

fn quiet(song: MidiSong) -> RollTab {
    let mut tab = RollTab::new(song, None, "Test".into());
    tab.playing.fonts.chosen = || None;
    tab.silent_for_picture();
    tab
}

/// Each note of the chosen track: key, start, length, velocity.
fn notes(tab: &RollTab) -> Vec<(u8, u64, u64, u8)> {
    tab.song.tracks[tab.track].notes.iter().map(|n| (n.key, n.start.tick, n.end.unwrap().at.tick - n.start.tick, n.velocity)).collect()
}

struct Screen {
    ctx: Context,
    size: egui::Vec2,
    time: f64,
    held: Modifiers,
}

impl Screen {
    fn new(tab: &mut RollTab) -> Screen {
        let screen = Screen { ctx: Context::default(), size: vec2(1280.0, 800.0), time: 1.0, held: Modifiers::NONE };
        screen.ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        let mut screen = screen;
        screen.draw(tab, vec![]);
        screen.draw(tab, vec![]);
        screen
    }

    fn draw(&mut self, tab: &mut RollTab, mut events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.5;
        events.insert(0, Event::ModifiersChanged(self.held));
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), events, focused: true, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| {
            tab.before_frame();
            let free = !ui.ctx().text_edit_focused() && !egui::Popup::is_any_open(ui.ctx());
            tab.keys(&ui.ctx().clone(), free);
            tab.draw(ui, false);
        });
        out.textures_delta.clear();
        out
    }

    fn button(&self, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: self.held }
    }

    fn click(&mut self, tab: &mut RollTab, at: Pos2) {
        self.draw(tab, vec![Event::PointerMoved(at)]);
        self.time -= 0.45;
        self.draw(tab, vec![self.button(at, true)]);
        self.time -= 0.45;
        self.draw(tab, vec![self.button(at, false)]);
    }

    fn double_click(&mut self, tab: &mut RollTab, at: Pos2) {
        self.click(tab, at);
        self.time -= 0.48;
        self.draw(tab, vec![self.button(at, true)]);
        self.time -= 0.45;
        self.draw(tab, vec![self.button(at, false)]);
    }

    /// Takes hold, and moves there, without letting go.
    fn pull(&mut self, tab: &mut RollTab, from: Pos2, to: Pos2) {
        self.draw(tab, vec![Event::PointerMoved(from)]);
        self.draw(tab, vec![self.button(from, true)]);
        for part in [0.25, 0.5, 0.75, 1.0] {
            self.draw(tab, vec![Event::PointerMoved(from + (to - from) * part)]);
        }
    }

    fn drag(&mut self, tab: &mut RollTab, from: Pos2, to: Pos2) {
        self.pull(tab, from, to);
        self.draw(tab, vec![self.button(to, false)]);
        self.draw(tab, vec![]);
    }

    fn press(&mut self, tab: &mut RollTab, key: Key) {
        let event = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: self.held };
        let (down, up) = (event(true), event(false));
        self.draw(tab, vec![down]);
        self.draw(tab, vec![up]);
    }

    fn find(&mut self, tab: &mut RollTab, words: &str) -> Pos2 {
        let out = self.draw(tab, vec![]);
        let all = texts(&out);
        all.iter().find(|(text, _)| text == words).unwrap_or_else(|| panic!("{words} isn't there: {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>())).1.center()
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

/// A tick and a key, on the screen.
fn at(tab: &RollTab, tick: f64, key: u8) -> Pos2 {
    let view = tab.view.unwrap();
    tab.ui.area.min + vec2(view.x(tick), view.y(key) + view.row / 2.0)
}

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

// Notes.

#[test]
fn a_double_click_adds_a_note_and_the_draw_tool_drags_its_length() {
    let mut tab = quiet(song(0));
    let mut s = Screen::new(&mut tab);
    let to = at(&tab, 500.0, 64);
    s.double_click(&mut tab, to);
    assert_eq!(notes(&tab), [(64, 480, 120, 96)], "on the semiquaver it's in");
    assert!(tab.is_modified() && tab.picked.len() == 1);
    tab.tool = Tool::Draw;
    let (from, to) = (at(&tab, 970.0, 67), at(&tab, 1430.0, 67));
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab)[1], (67, 960, 480, 96));
    // The next is as long as that.
    let to = at(&tab, 1925.0, 60);
    s.click(&mut tab, to);
    assert_eq!(notes(&tab)[2], (60, 1920, 480, 96));
    tab.undo();
    tab.undo();
    tab.undo();
    assert!(notes(&tab).is_empty() && !tab.is_modified());
}

#[test]
fn a_note_moves_and_copies_and_keeps_to_time_or_pitch() {
    let mut tab = quiet(song(1));
    let mut s = Screen::new(&mut tab);
    let (from, to) = (at(&tab, 200.0, 60), at(&tab, 200.0 + 490.0, 64));
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab), [(64, 480, 480, 96)], "snapped, and one place up for each row");
    tab.undo();
    assert_eq!(notes(&tab), [(60, 0, 480, 96)], "the whole drag is one step");
    s.held = Modifiers::SHIFT;
    let further = to + vec2(0.0, 48.0);
    s.drag(&mut tab, from, further);
    assert_eq!(notes(&tab), [(60, 480, 480, 96)], "Shift keeps to the way it's gone further");
    tab.undo();
    s.held = CTRL;
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab), [(60, 0, 480, 96), (64, 480, 480, 96)], "Ctrl leaves the first and moves a copy");
    tab.undo();
    s.held = Modifiers::ALT;
    let to = at(&tab, 233.0, 60);
    s.drag(&mut tab, from, to);
    let start = notes(&tab)[0].1;
    assert!((30..37).contains(&start), "Alt goes between the snap's places: {start}");
}

#[test]
fn both_ends_of_a_note_can_be_dragged() {
    let mut tab = quiet(song(1));
    let mut s = Screen::new(&mut tab);
    let (from, to) = (at(&tab, 474.0, 60), at(&tab, 715.0, 60));
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab), [(60, 0, 720, 96)]);
    let (from, to) = (at(&tab, 5.0, 60), at(&tab, 238.0, 60));
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab), [(60, 240, 480, 96)], "its end stays");
    let (from, to) = (at(&tab, 714.0, 60), at(&tab, 10.0, 60));
    s.drag(&mut tab, from, to);
    assert_eq!(notes(&tab), [(60, 240, 120, 96)], "never shorter than a step");
}

#[test]
fn notes_are_chosen_by_a_click_a_box_and_ctrl() {
    let mut tab = quiet(song(4));
    let mut s = Screen::new(&mut tab);
    let spot = |tab: &RollTab, i: u8| at(tab, f64::from(i) * 480.0 + 240.0, 60 + i);
    let to = spot(&tab, 0);
    s.click(&mut tab, to);
    assert_eq!(tab.picked.len(), 1);
    s.held = CTRL;
    let to = spot(&tab, 2);
    s.click(&mut tab, to);
    assert_eq!(tab.picked.len(), 2);
    s.click(&mut tab, to);
    assert_eq!(tab.picked.len(), 1, "and takes one away");
    s.held = Modifiers::NONE;
    let (from, to) = (at(&tab, 600.0, 70), at(&tab, 1700.0, 60));
    s.drag(&mut tab, from, to);
    let keys: Vec<u8> = tab.picked_notes().iter().map(|n| n.key).collect();
    assert_eq!(keys, [61, 62, 63], "everything the box touches");
    let empty = at(&tab, 600.0, 72);
    s.click(&mut tab, empty);
    assert!(tab.picked.is_empty());
    s.held = CTRL;
    s.press(&mut tab, Key::A);
    assert_eq!(tab.picked.len(), 4);
}

#[test]
fn the_keys_nudge_delete_and_play() {
    let mut tab = quiet(song(2));
    let mut s = Screen::new(&mut tab);
    tab.pick_all();
    s.press(&mut tab, Key::ArrowRight);
    s.press(&mut tab, Key::ArrowRight);
    s.press(&mut tab, Key::ArrowUp);
    assert_eq!(notes(&tab), [(61, 240, 480, 96), (62, 720, 480, 96)]);
    tab.undo();
    assert_eq!(notes(&tab), [(60, 0, 480, 96), (61, 480, 480, 96)], "nudges that follow at once are one step");
    s.held = Modifiers::SHIFT;
    s.press(&mut tab, Key::ArrowDown);
    assert_eq!(notes(&tab)[0].0, 48);
    s.held = Modifiers::NONE;
    s.press(&mut tab, Key::ArrowLeft);
    assert_eq!(notes(&tab)[0].1, 0, "not before the beginning");
    s.press(&mut tab, Key::Delete);
    assert!(notes(&tab).is_empty());
    s.held = CTRL;
    s.press(&mut tab, Key::Z);
    assert_eq!(notes(&tab).len(), 2);
    s.press(&mut tab, Key::Y);
    assert!(notes(&tab).is_empty());
    s.held = Modifiers::NONE;
    s.press(&mut tab, Key::Space);
    assert!(tab.is_playing());
    s.press(&mut tab, Key::Space);
    assert!(!tab.is_playing());
}

#[test]
fn notes_are_cut_copied_and_pasted_at_the_place() {
    let mut tab = quiet(song(2));
    let mut s = Screen::new(&mut tab);
    tab.pick_all();
    let out = s.draw(&mut tab, vec![Event::Copy]);
    let text = out.platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).unwrap();
    tab.go_to(1920);
    s.draw(&mut tab, vec![Event::Paste(text.clone())]);
    assert_eq!(notes(&tab).len(), 4);
    assert_eq!(notes(&tab)[2..], [(60, 1920, 480, 96), (61, 2400, 480, 96)]);
    assert_eq!(tab.place, 2880, "the next goes after");
    assert_eq!(tab.picked.len(), 2, "what's been pasted is chosen");
    s.draw(&mut tab, vec![Event::Cut]);
    assert_eq!(notes(&tab).len(), 2);
    // In a song with another beat, they're as long as they sound.
    let file = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xFF\x2F\0";
    let mut other = quiet(MidiSong::read(file).unwrap());
    assert!(other.paste(&text) && notes(&other) == [(60, 0, 96, 96), (61, 96, 96, 96)]);
    assert!(!other.paste("words") && other.said.is_some());
}

#[test]
fn the_strip_sets_velocities_in_one_step() {
    let mut tab = quiet(song(4));
    let mut s = Screen::new(&mut tab);
    let strip = tab.ui.strip;
    let spot = |tab: &RollTab, tick: f64, part: f32| pos2(at(tab, tick, 60).x + 1.0, strip.bottom() - (strip.height() - 6.0) * part);
    let (from, to) = (spot(&tab, 0.0, 0.2), spot(&tab, 1440.0, 1.0));
    s.drag(&mut tab, from, to);
    let hard: Vec<u8> = notes(&tab).iter().map(|n| n.3).collect();
    assert!(hard[0] < 35 && hard[3] > 120 && hard.is_sorted(), "{hard:?}");
    tab.undo();
    assert!(notes(&tab).iter().all(|n| n.3 == 96));
    // With one chosen, the others are left alone.
    let second = tab.song.tracks[tab.track].notes[1].id;
    tab.picked = HashSet::from([second]);
    s.drag(&mut tab, from, to);
    let hard: Vec<u8> = notes(&tab).iter().map(|n| n.3).collect();
    assert!(hard[1] != 96 && [hard[0], hard[2], hard[3]] == [96; 3], "{hard:?}");
}

#[test]
fn a_drag_given_up_changes_nothing() {
    let mut tab = quiet(song(1));
    let mut s = Screen::new(&mut tab);
    let undo = tab.can_undo();
    let (from, to) = (at(&tab, 200.0, 60), at(&tab, 900.0, 66));
    s.pull(&mut tab, from, to);
    assert!(tab.ui.drag.is_some());
    s.press(&mut tab, Key::Escape);
    s.draw(&mut tab, vec![s.button(to, false)]);
    assert_eq!(notes(&tab), [(60, 0, 480, 96)]);
    assert_eq!(tab.can_undo(), undo);
}

#[test]
fn the_wheel_zooms_in_time_and_in_pitch_round_the_pointer() {
    let mut tab = quiet(song(4));
    let mut s = Screen::new(&mut tab);
    let spot = at(&tab, 960.0, 62);
    let before = tab.view.unwrap();
    s.draw(&mut tab, vec![Event::PointerMoved(spot)]);
    s.draw(&mut tab, vec![Event::Zoom(1.5)]);
    let view = tab.view.unwrap();
    assert!(view.scale > before.scale * 1.4 && view.row == before.row);
    assert!((at(&tab, 960.0, 62).x - spot.x).abs() < 1.0, "what's under the pointer stays there");
    s.held = Modifiers::SHIFT;
    s.draw(&mut tab, vec![Event::Zoom(1.3)]);
    let view = tab.view.unwrap();
    assert!(view.row > before.row * 1.2 && (at(&tab, 960.0, 62).y - spot.y).abs() < view.row);
}

// Tracks.

#[test]
fn tracks_are_added_named_moved_and_removed() {
    let mut tab = quiet(song(2));
    let mut s = Screen::new(&mut tab);
    let button = s.find(&mut tab, "+ Drums");
    s.click(&mut tab, button);
    assert!(tab.is_drums(tab.track) && tab.tracks_shown().len() == 2);
    let out = s.draw(&mut tab, vec![]);
    assert!(texts(&out).iter().any(|(t, _)| t.contains("snare") || t.contains("Snare")), "the drums are named down the side");
    let name = tab.track_name(tab.track);
    let spot = s.find(&mut tab, &name);
    s.double_click(&mut tab, spot);
    s.draw(&mut tab, vec![]);
    s.draw(&mut tab, vec![Event::Text("Beat".into())]);
    s.press(&mut tab, Key::Enter);
    assert_eq!(tab.track_name(tab.track), "Beat");
    let (first, last) = (tab.tracks_shown()[0], tab.tracks_shown()[1]);
    tab.move_track(last, first);
    assert_eq!((tab.track_name(first).as_str(), tab.track), ("Beat", first), "the chosen track stays chosen");
    tab.remove_track(first);
    assert_eq!(tab.tracks_shown().len(), 1);
    tab.remove_track(tab.track);
    assert_eq!(tab.tracks_shown().len(), 1, "the last one stays");
    tab.undo();
    assert_eq!(tab.track_name(first), "Beat");
}

#[test]
fn a_track_is_dragged_by_its_number_to_another_place() {
    let mut tab = quiet(song(1));
    let t = tab.track;
    tab.rename_track(t, "One");
    tab.add_track(false);
    tab.rename_track(tab.track, "Two");
    let mut s = Screen::new(&mut tab);
    let (one, two) = (s.find(&mut tab, "One"), s.find(&mut tab, "Two"));
    let handle = pos2(8.0 + 6.0 + 5.0 + 10.0, two.y);
    s.drag(&mut tab, handle, pos2(handle.x, one.y));
    assert_eq!(tab.tracks_shown().iter().map(|t| tab.track_name(*t)).collect::<Vec<_>>(), ["Two", "One"]);
}

#[test]
fn an_instrument_is_chosen_from_the_menu_and_undone() {
    let mut tab = quiet(song(1));
    let mut s = Screen::new(&mut tab);
    let spot = s.find(&mut tab, "Acoustic grand piano \u{25BE}");
    s.click(&mut tab, spot);
    for words in ["Synthesizer", "FM"] {
        let spot = s.find(&mut tab, words);
        s.click(&mut tab, spot);
    }
    let spot = s.find(&mut tab, "Marimba");
    s.click(&mut tab, spot);
    assert!(matches!(tab.instrument(tab.track), Instrument::Fm(sound) if sound.name == "Marimba"));
    s.draw(&mut tab, vec![]);
    s.find(&mut tab, "FM: Marimba \u{25BE}");
    tab.set_program(tab.track, 40);
    assert_eq!(tab.instrument(tab.track), &Instrument::Song, "the song's own choice is what plays then");
    s.find(&mut tab, "Violin \u{25BE}");
    tab.undo();
    tab.undo();
    s.find(&mut tab, "Acoustic grand piano \u{25BE}");
}

// Files.

#[test]
fn a_midi_file_says_what_it_would_leave_out() {
    let mut tab = quiet(song(2));
    let (midi, own) = (Path::new("a.mid"), Path::new("a.limsong"));
    assert_eq!(tab.would_lose(midi), None);
    tab.set_program(tab.track, 40);
    assert_eq!(tab.would_lose(midi), None, "the song asks for that itself");
    tab.set_instrument(tab.track, fm(0));
    assert!(tab.would_lose(midi).is_some() && tab.would_lose(own).is_none());
    tab.set_instrument(tab.track, Instrument::Song);
    tab.set_mix(tab.track, 0.5, 0.0, false);
    assert!(tab.would_lose(midi).is_some());
}

fn fm(which: usize) -> Instrument {
    Instrument::Fm(Arc::new(FmSound { name: format!("Sound {which}"), patch: patches()[which].clone(), rest: Vec::new() }))
}

// Heard.

struct Ear {
    engine: Engine,
    keyboard: MadeUp,
}

impl Ear {
    fn new(tab: &mut RollTab) -> Ear {
        let keyboard = MadeUp::default();
        keyboard.plug("1", "SMK-25 II");
        let inputs = Inputs::made_up(&keyboard);
        Ear { engine: tab.engine_for_test(&inputs), keyboard }
    }

    /// So many seconds of sound, drawn as they go, and how loud each side of it is.
    fn hear(&mut self, tab: &mut RollTab, seconds: f32) -> (f32, f32) {
        let mut all = [0f64; 2];
        let blocks = (seconds * 48_000.0 / 480.0) as usize;
        let (mut left, mut right) = ([0f32; 480], [0f32; 480]);
        for _ in 0..blocks {
            self.engine.render(&mut left, &mut right);
            tab.in_front();
            for (sum, side) in all.iter_mut().zip([&left, &right]) {
                *sum += side.iter().map(|s| f64::from(s * s)).sum::<f64>();
            }
        }
        let size = |sum: f64| ((sum / (blocks * 480).max(1) as f64).sqrt()) as f32;
        (size(all[0]), size(all[1]))
    }
}

#[test]
fn an_edit_is_heard_at_once_while_it_plays() {
    let mut tab = quiet(song(0));
    tab.add_notes(&[note(60, 0, 120), note(60, 480 * 40, 120)]);
    let mut ear = Ear::new(&mut tab);
    tab.play();
    ear.hear(&mut tab, 2.0);
    let silence = ear.hear(&mut tab, 0.3).0;
    let here = tab.position() as u64;
    assert!(tab.is_playing() && here > 480 * 3, "{here}");
    tab.add_notes(&[note(60, here + 60, 480)]);
    let loud = ear.hear(&mut tab, 0.5).0;
    assert!(tab.is_playing() && loud > 0.01 && loud > silence * 5.0, "{silence} {loud}");
}

#[test]
fn it_stops_where_it_is_and_at_its_end_goes_back_to_where_it_began() {
    let mut tab = quiet(song(4));
    let mut ear = Ear::new(&mut tab);
    tab.go_to(480);
    tab.play();
    ear.hear(&mut tab, 0.6);
    assert!(tab.playing.trouble.is_none() && tab.position() > 700.0, "{}", tab.position());
    tab.stop();
    let place = tab.place;
    assert!(place > 700 && !tab.is_playing());
    ear.hear(&mut tab, 0.2);
    assert_eq!(tab.position(), place as f64);
    tab.go_to(480);
    tab.play();
    ear.hear(&mut tab, 6.0);
    assert!(!tab.is_playing());
    assert_eq!(tab.place, 480);
}

#[test]
fn the_loop_goes_round_what_is_marked() {
    let mut tab = quiet(song(16));
    let mut ear = Ear::new(&mut tab);
    tab.marked = Some((480, 960));
    tab.looping = true;
    tab.go_to(480);
    tab.play();
    for _ in 0..30 {
        ear.hear(&mut tab, 0.1);
        assert!(tab.is_playing() && (470.0..970.0).contains(&tab.position()), "{}", tab.position());
    }
}

#[test]
fn all_three_kinds_of_instrument_play_in_one_song() {
    let font = std::env::temp_dir().join(format!("limoniter-roll-{}.sf2", std::process::id()));
    std::fs::write(&font, crate::soundfont::tests::tiny()).unwrap();
    let mut tab = quiet(song(1));
    tab.add_track(false);
    tab.add_track(false);
    let shown = tab.tracks_shown();
    for t in &shown {
        tab.choose_track(*t);
        if tab.song.tracks[*t].notes.is_empty() {
            let new = NewNote { channel: tab.channel(), ..note(60, 0, 960) };
            tab.add_notes(&[new]);
        }
    }
    tab.choose_track(shown[0]);
    tab.set_instrument(shown[0], Instrument::Made(0));
    tab.set_instrument(shown[1], fm(0));
    tab.choose_track(shown[2]);
    tab.use_font(font.clone());
    assert!(matches!(tab.instrument(shown[2]), Instrument::Font(_)), "{:?}", tab.said);
    let mut ear = Ear::new(&mut tab);
    let mut heard = Vec::new();
    for alone in &shown {
        shown.iter().for_each(|t| tab.set_solo(*t, t == alone));
        ear.hear(&mut tab, 1.5);
        tab.go_to(0);
        tab.play();
        heard.push(ear.hear(&mut tab, 0.4).0);
        tab.stop();
    }
    assert!(heard.iter().all(|h| *h > 0.003), "each alone: {heard:?}, {:?}", tab.playing.missing);
    assert_eq!(tab.playing.missing, None);
    // With the font gone, it says so, and the song still plays.
    std::fs::remove_file(&font).unwrap();
    let mut fonts = crate::midi_play::studio::Fonts::default();
    fonts.chosen = || None;
    let (parts, missing) = studio::parts(&tab.shown.layout.seats, &mut fonts, None);
    assert!(parts.len() == 4 && missing.is_some());
}

#[test]
fn level_pan_mute_and_instrument_are_heard_as_they_change() {
    let mut tab = quiet(song(0));
    let t = tab.track;
    tab.set_instrument(t, fm(6));
    tab.add_notes(&[note(60, 0, 480 * 60)]);
    let mut ear = Ear::new(&mut tab);
    tab.play();
    // The note played as the instrument was chosen lasts by the clock, and this is quicker than that.
    tab.release_all(Held::Trial);
    ear.hear(&mut tab, 0.5);
    let whole = ear.hear(&mut tab, 0.5);
    tab.set_mix(t, 0.25, 0.0, false);
    ear.hear(&mut tab, 0.2);
    let quiet = ear.hear(&mut tab, 0.5);
    assert!(quiet.0 < whole.0 * 0.4 && quiet.0 > whole.0 * 0.1, "{whole:?} {quiet:?}");
    tab.set_mix(t, LOUDEST, -1.0, false);
    ear.hear(&mut tab, 0.2);
    let left = ear.hear(&mut tab, 0.5);
    assert!(left.0 > left.1 * 3.0, "all but its echo in the room: {left:?}");
    tab.undo();
    tab.undo();
    ear.hear(&mut tab, 0.2);
    let again = ear.hear(&mut tab, 0.5);
    assert!((again.0 / whole.0 - 1.0).abs() < 0.3, "undone, and heard as it was: {whole:?} {again:?}");
    tab.set_mute(t, true);
    ear.hear(&mut tab, 2.0);
    assert!(ear.hear(&mut tab, 0.3).0 < whole.0 * 0.02 && tab.is_playing());
}

#[test]
fn the_keyboard_plays_the_chosen_track_and_its_pads_the_drums_over_the_song() {
    let mut tab = quiet(song(0));
    let first = tab.track;
    tab.add_notes(&[note(60, 480 * 60, 480)]);
    tab.set_mix(first, 1.0, -1.0, false);
    tab.add_track(false);
    let second = tab.track;
    tab.set_mix(second, 1.0, 1.0, false);
    tab.choose_track(first);
    let mut ear = Ear::new(&mut tab);
    tab.in_front();
    let begun = Instant::now();
    while !ear.keyboard.is_open("1") || !tab.playing.inputs().unwrap().in_words().0.contains("Ready") {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    tab.play();
    ear.hear(&mut tab, 0.3);
    let key = |on: bool, channel: u8, key: u8| if on { [0x90 | channel, key, 100] } else { [0x80 | channel, key, 0] };
    ear.keyboard.send("1", &key(true, 0, 60));
    let left = ear.hear(&mut tab, 0.3);
    assert!(left.0 > 0.01 && left.0 > left.1 * 5.0, "the first track's own side: {left:?}");
    assert!(tab.is_held(60) && tab.is_playing());
    // Changing track with the key down lets go of it, and the next plays the other.
    tab.choose_track(second);
    ear.hear(&mut tab, 2.0);
    ear.keyboard.send("1", &key(false, 0, 60));
    ear.keyboard.send("1", &key(true, 0, 64));
    ear.hear(&mut tab, 0.05);
    let right = ear.hear(&mut tab, 0.3);
    assert!(right.1 > 0.01 && right.1 > right.0 * 5.0, "{right:?}");
    ear.keyboard.send("1", &key(false, 0, 64));
    ear.hear(&mut tab, 2.5);
    let before = ear.hear(&mut tab, 0.2);
    ear.keyboard.send("1", &key(true, 9, 38));
    let drum = ear.hear(&mut tab, 0.2);
    assert!(drum.0 > before.0 + 0.005 && drum.1 > before.1 + 0.005, "a pad's a drum, in the middle: {before:?} {drum:?}");
    assert!(tab.is_playing(), "and the song goes on");
}

#[test]
fn the_computers_keys_and_the_side_play_the_chosen_track() {
    let mut tab = quiet(song(0));
    let mut s = Screen::new(&mut tab);
    let event = |pressed| Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed, repeat: false, modifiers: Modifiers::NONE };
    s.draw(&mut tab, vec![event(true)]);
    assert!(tab.is_held(60));
    s.draw(&mut tab, vec![event(false)]);
    assert!(!tab.is_held(60));
    let side = pos2(tab.ui.area.left() - 20.0, at(&tab, 0.0, 67).y);
    s.draw(&mut tab, vec![Event::PointerMoved(side)]);
    s.draw(&mut tab, vec![s.button(side, true)]);
    s.draw(&mut tab, vec![]);
    assert!(tab.is_held(67));
    s.draw(&mut tab, vec![s.button(side, false)]);
    s.draw(&mut tab, vec![]);
    assert!(!tab.is_held(67) && !tab.is_modified(), "playing isn't writing");
}

#[test]
fn out_of_sight_it_lets_go_of_everything() {
    let mut tab = quiet(song(8));
    let mut s = Screen::new(&mut tab);
    tab.play();
    s.draw(&mut tab, vec![]);
    assert!(tab.playing.is_holding() && tab.is_playing());
    tab.before_frame();
    tab.before_frame();
    assert!(!tab.playing.is_holding() && !tab.is_playing());
}

// Big songs.

#[test]
fn a_hundred_thousand_notes_are_drawn_quickly_however_far_out() {
    let mut big = song(0);
    let t = (0..big.tracks.len()).find(|t| !big.is_conductor(*t)).unwrap();
    let edits: Vec<Edit> = (0..100_000u64).map(|i| Edit::AddNote(t, note((30 + i * 7 % 70) as u8, i * 30, 60))).collect();
    big.edit(&edits).unwrap();
    let mut tab = quiet(big);
    let mut s = Screen::new(&mut tab);
    let mut slowest = std::time::Duration::ZERO;
    for scale in [1e-6, 3e-4, 0.002, 0.01, 0.1, 0.5] {
        tab.view.as_mut().unwrap().scale = scale;
        tab.view.as_mut().unwrap().row = 5.0;
        s.draw(&mut tab, vec![]);
        let began = Instant::now();
        let out = s.draw(&mut tab, vec![]);
        slowest = slowest.max(began.elapsed());
        let shapes: usize = tab.ui.shapes;
        assert!(shapes < 30_000, "{scale}: {shapes} shapes");
        drop(out);
    }
    println!("slowest frame {slowest:?}");
    assert!(slowest.as_millis() < 100, "{slowest:?}");
    // Moving one note isn't slow either, though the song's made again for the engine.
    let _ear = Ear::new(&mut tab);
    let id = tab.song.tracks[tab.track].notes[50_000].id;
    tab.picked = HashSet::from([id]);
    let began = Instant::now();
    tab.nudge(1, 0);
    tab.send();
    println!("an edit {:?}", began.elapsed());
    assert!(began.elapsed().as_millis() < 400, "{:?}", began.elapsed());
}

fn wait_for(tab: &mut RollTab, what: &str, done: impl Fn(&mut RollTab) -> bool) {
    let began = Instant::now();
    while !done(tab) {
        assert!(began.elapsed() < Duration::from_secs(60), "still waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_song_is_saved_with_its_soundfonts_and_plays_without_them() {
    let folder = std::env::temp_dir().join(format!("limoniter-roll-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (font, path) = (folder.join("Tiny.sf2"), folder.join("Song.limsong"));
    std::fs::write(&font, crate::soundfont::tests::tiny()).unwrap();
    let mut tab = quiet(song(3));
    tab.use_font(font.clone());
    wait_for(&mut tab, "the SoundFont", |t| { t.playing.fonts.look(); t.look_at_font(); t.font_coming.is_none() });
    assert!(matches!(tab.instrument(tab.track), Instrument::Font(_)), "{:?}", tab.said);
    // As it is, it's only named.
    tab.save(&path).unwrap();
    assert!(!tab.is_saving() && std::fs::read(&path).unwrap().starts_with(b"Limoniter song"));
    // The window says how big each would be, and what's chosen there is a change to the song.
    tab.keeping.open = true;
    let mut screen = Screen::new(&mut tab);
    wait_for(&mut tab, "the sizes", |t| t.sizes().of.iter().all(|s| matches!(s, Some(Ok((size, true))) if *size > 0)));
    assert_eq!((tab.sizes().fonts.len(), tab.sizes().fonts[0].words.name.as_str()), (1, "Tiny test font"));
    screen.draw(&mut tab, vec![]);
    tab.set_keep(Keep::Used);
    tab.keeping.open = false;
    assert!(tab.is_modified());
    tab.save(&path).unwrap();
    assert!(tab.is_saving() && tab.save(&path).is_err());
    wait_for(&mut tab, "saving", RollTab::look_at_saving);
    assert_eq!((tab.is_modified(), tab.take_saved()), (false, Some(path.clone())), "{:?}", tab.said);
    // A change made while it's being saved is still to be saved.
    tab.save(&path).unwrap();
    tab.set_tempo(77.0, false);
    wait_for(&mut tab, "saving", RollTab::look_at_saving);
    assert!(tab.is_modified());
    std::fs::remove_file(&font).unwrap();
    let mut tab = RollTab::open(&path).unwrap();
    tab.playing.fonts.chosen = || None;
    tab.silent_for_picture();
    let mut ear = Ear::new(&mut tab);
    wait_for(&mut tab, "what came in the song", |t| { t.send(); t.playing.fonts.arrived > 0 || t.playing.fonts.ready(&font).is_some() });
    assert_eq!(tab.playing.missing, None);
    tab.play();
    assert!(ear.hear(&mut tab, 0.4).0 > 0.003);
    assert!(tab.playing.fonts.inside.fonts()[0].about.sounds.is_some());
    // It's nowhere else now, so saving without it is asked about first.
    assert_eq!(tab.would_lose(&path), None);
    let told = |tab: &mut RollTab| {
        wait_for(tab, "the SoundFont's line", |t| !t.sizes().fonts.is_empty());
        let font = tab.sizes().fonts.remove(0);
        (font.kept, font.here, font.came)
    };
    assert_eq!(told(&mut tab), (Some(false), false, true));
    tab.set_keep(Keep::No);
    assert!(tab.would_lose(&path).is_some_and(|w| w.contains("Tiny.sf2")));
    tab.save(&path).unwrap();
    assert_eq!(told(&mut tab), (None, false, true));
    // It's still here till the tab's closed, and can be put back.
    tab.keep_fonts();
    assert_eq!((tab.keep(), tab.would_lose(&path)), (Keep::Used, None));
    tab.save(&path).unwrap();
    wait_for(&mut tab, "saving", RollTab::look_at_saving);
    assert_eq!(told(&mut tab), (Some(false), false, true));
    std::fs::remove_dir_all(&folder).unwrap();
}
