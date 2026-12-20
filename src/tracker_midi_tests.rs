//! A MIDI keyboard that isn't there, played into the real window with each tracker in front.

use super::super::tracker_host::TrackerCmd;
use super::super::*;
use crate::tracker::play::Heard;
use crate::chiptrack::Machine;
use crate::midi_in::{Inputs, MadeUp};
use crate::tracker::doc::{Instr, KEY_OFF, Slot, Step, Target};
use egui::{Pos2, RawInput};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Desk {
    app: Limoniter,
    ctx: Context,
    keys: MadeUp,
}

impl Desk {
    fn new(cmd: TrackerCmd) -> Desk {
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        app.tracker_command(cmd);
        let keys = MadeUp::default();
        let inputs = Inputs::made_up(&keys);
        let doc = &mut app.docs[app.active];
        if let Some(tab) = &mut doc.tracker {
            tab.midi.made_up(inputs);
            for n in [1, 2, 3] {
                let data: Vec<i16> = (0..4096).map(|i| ((i % 64) * 512 - 16384) as i16).collect();
                let amiga = tab.editor.module.target.is_amiga();
                let mut slot = Slot { data, volume: 64, loop_len: if amiga { 2 } else { 0 }, ..Slot::empty() };
                slot.set_loop(amiga, 1024, 2048);
                if amiga { tab.editor.module.slots[n - 1] = slot } else { tab.editor.module.instruments[n - 1] = Instr::with_sample(slot) }
            }
        } else if let Some(tab) = &mut doc.chip {
            tab.midi.made_up(inputs);
        }
        let mut desk = Desk { app, ctx: Context::default(), keys };
        desk.keys.plug("1", "SMK-25 II");
        desk.until(|d| d.midi().engine.is_some());
        desk
    }

    fn frame(&mut self) {
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() };
        self.ctx.run_ui(input, |ui| self.app.draw_frame(ui)).textures_delta.clear();
    }

    fn until(&mut self, mut what: impl FnMut(&mut Desk) -> bool) {
        let began = Instant::now();
        while !what(self) {
            assert!(began.elapsed() < Duration::from_secs(10), "it never came");
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn midi(&mut self) -> &mut tracker_midi::Midi {
        let doc = &mut self.app.docs[self.app.active];
        match (&mut doc.tracker, &mut doc.chip) {
            (Some(tab), _) => &mut tab.midi,
            (_, Some(tab)) => &mut tab.midi,
            _ => panic!("no tracker"),
        }
    }

    fn tracker(&mut self) -> &mut tracker_screen::TrackerTab {
        self.app.docs[self.app.active].tracker.as_deref_mut().unwrap()
    }

    fn chip(&mut self) -> &mut chip_screen::ChipTab {
        self.app.docs[self.app.active].chip.as_deref_mut().unwrap()
    }

    /// Messages one after another, and a frame for the window to see them in.
    fn send(&mut self, messages: &[[u8; 3]]) {
        messages.iter().for_each(|m| self.keys.send("1", m));
        self.frame();
    }

    /// A note as a person plays it: pressed and let go, well apart from the next.
    fn play(&mut self, key: u8, velocity: u8) {
        std::thread::sleep(Duration::from_millis(90));
        self.send(&[[0x90, key, velocity]]);
        self.send(&[[0x80, key, 0]]);
    }

    fn loud(&mut self) -> f32 {
        let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
        let engine = self.midi().engine.as_mut().expect("there's an engine");
        engine.render(&mut l, &mut r);
        engine.render(&mut l, &mut r);
        l.iter().chain(&r).fold(0.0, |a: f32, s| a.max(s.abs()))
    }

    fn step(&mut self, row: usize, channel: usize) -> Step {
        self.tracker().editor.module.step(0, row, channel)
    }
}

const AMIGA: TrackerCmd = TrackerCmd::New(Target::Amiga(4));
const PC: TrackerCmd = TrackerCmd::New(Target::Pc(8));

#[test]
fn keys_are_heard_and_written_where_the_computers_would_be() {
    for (cmd, middle) in [(AMIGA, 13), (PC, 49)] {
        let mut d = Desk::new(cmd);
        d.tracker().editor.sample = 2;
        d.send(&[[0x90, 60, 127]]);
        assert!(d.loud() > 0.05);
        assert_eq!((d.step(0, 0).note, d.step(0, 0).sample, d.tracker().editor.row), (middle, 2, 1));
        d.send(&[[0x80, 60, 0]]);
        assert!(d.loud() < 0.01 || d.loud() < 0.01, "a sound that loops stops with its key");
        // Half as hard, and a fourth up.
        d.play(65, 64);
        let step = d.step(1, 0);
        assert_eq!(step.note, middle + 5);
        assert_eq!(if cmd == AMIGA { (step.effect, step.param) } else { (step.volume, 0) }, if cmd == AMIGA { (0xC, 16) } else { (0x20, 0) });
        assert_eq!((d.tracker().editor.row, d.step(2, 0)), (2, Step::default()), "letting go writes nothing unless it's asked to");
        // One undo a note.
        d.tracker().editor.undo();
        assert_eq!((d.step(1, 0), d.step(0, 0).note), (Step::default(), middle));
        // With Edit off it's only heard.
        d.tracker().editor.edit_mode = false;
        d.send(&[[0x90, 62, 100]]);
        assert!(d.loud() > 0.02);
        assert_eq!(d.step(2, 0), Step::default());
    }
}

#[test]
fn an_effect_thats_there_isnt_lost_to_the_volume() {
    let mut d = Desk::new(AMIGA);
    d.tracker().editor.module.patterns[0].steps[0] = Step { effect: 4, param: 0x37, ..Step::default() };
    d.play(60, 50);
    assert_eq!((d.step(0, 0).note, d.step(0, 0).effect, d.step(0, 0).param), (13, 4, 0x37));
}

#[test]
fn a_chord_goes_across_the_tracks_and_is_undone_whole() {
    let mut d = Desk::new(PC);
    d.tracker().editor.channel = 6;
    d.send(&[[0x90, 60, 100], [0x90, 64, 100], [0x90, 67, 100]]);
    assert_eq!([6, 7, 0].map(|c| d.step(0, c).note), [49, 53, 56]);
    assert_eq!((d.tracker().editor.row, d.tracker().editor.channel), (1, 6));
    let editor = &mut d.tracker().editor;
    assert!(editor.undo());
    assert!(!editor.is_modified());
    assert!(editor.module.patterns[0].steps.iter().all(|s| *s == Step::default()));
    // Without the choice they're one after another.
    d.midi().choices.chords = false;
    d.tracker().editor.goto(0, 0, 2, crate::tracker::ops::Field::Note);
    d.send(&[[0x90, 60, 100], [0x90, 64, 100]]);
    assert_eq!([d.step(0, 2).note, d.step(1, 2).note], [49, 53]);
}

#[test]
fn a_chord_with_more_notes_than_tracks_says_so() {
    let mut d = Desk::new(AMIGA);
    d.send(&[[0x90, 60, 100], [0x90, 62, 100], [0x90, 64, 100], [0x90, 65, 100], [0x90, 67, 100]]);
    assert_eq!([0, 1, 2, 3].map(|c| d.step(0, c).note), [13, 15, 17, 18]);
    assert!(d.tracker().said.contains("more notes"), "{}", d.tracker().said);
}

#[test]
fn a_note_off_is_written_where_its_key_is_let_go() {
    let mut d = Desk::new(PC);
    d.midi().choices.offs = true;
    d.play(60, 100);
    assert_eq!([d.step(0, 0).note, d.step(1, 0).note], [49, KEY_OFF]);
    assert_eq!(d.tracker().editor.row, 1, "the next note takes its place");
    d.tracker().editor.undo();
    assert_eq!([d.step(0, 0).note, d.step(1, 0).note], [0, 0], "the note and its end are one step");
    // With the pedal down it ends when the pedal comes up.
    d.tracker().editor.row = 0;
    std::thread::sleep(Duration::from_millis(90));
    d.send(&[[0xB0, 64, 127], [0x90, 60, 100], [0x80, 60, 0]]);
    assert_eq!(d.step(1, 0).note, 0);
    d.send(&[[0xB0, 64, 0]]);
    assert_eq!(d.step(1, 0).note, KEY_OFF);
    // An Amiga song has none.
    let mut d = Desk::new(AMIGA);
    d.midi().choices.offs = true;
    d.play(60, 100);
    assert_eq!([d.step(0, 0).note, d.step(1, 0).note], [13, 0]);
}

#[test]
fn keys_the_song_has_no_note_for_say_so() {
    let mut d = Desk::new(AMIGA);
    d.send(&[[0x90, 84, 100]]);
    assert!(d.tracker().said.contains("too high") && d.tracker().said.contains("B-3"), "{}", d.tracker().said);
    assert_eq!((d.step(0, 0), d.loud()), (Step::default(), 0.0));
    d.send(&[[0x90, 47, 100]]);
    assert!(d.tracker().said.contains("too low") && d.tracker().said.contains("C-1"), "{}", d.tracker().said);
}

#[test]
fn pads_play_the_instruments_in_order_until_theyre_given_others() {
    let mut d = Desk::new(PC);
    d.send(&[[0x99, 38, 127]]);
    assert_eq!((d.step(0, 0).note, d.step(0, 0).sample), (49, 3));
    assert!(d.loud() > 0.05);
    d.midi().choices.pads.insert((tracker_midi::Kind::Pc, 38), (1, 61));
    d.frame();
    std::thread::sleep(Duration::from_millis(90));
    d.send(&[[0x99, 38, 127]]);
    assert_eq!((d.step(1, 0).note, d.step(1, 0).sample), (61, 1));
    // One with nothing to play.
    d.midi().choices.pads.insert((tracker_midi::Kind::Pc, 40), (0, 49));
    d.send(&[[0x99, 40, 127]]);
    assert!(d.tracker().said.contains("no instrument"), "{}", d.tracker().said);
    // Pads that Settings has been taught are taken in the order they were.
    let learner = d.midi().learner().unwrap();
    learner.book.keyboard("SMK-25 II").pads = vec![crate::midi_learn::Pad::new(9, 50, 46), crate::midi_learn::Pad::new(9, 51, 36)];
    learner.touch();
    d.midi().choices.pads.clear();
    d.frame();
    std::thread::sleep(Duration::from_millis(90));
    d.send(&[[0x99, 51, 127]]);
    assert_eq!(d.step(2, 0).sample, 2);
}

/// The song playing, with no speakers: it's moved on by hand.
fn start(d: &mut Desk) {
    let at = d.app.active;
    let id = d.app.docs[at].id;
    let tab = d.app.docs[at].tracker.as_deref_mut().unwrap();
    let song = Arc::new(tab.editor.module.to_song().unwrap());
    d.app.music = Some(music_host::Music::silent_song(id, song));
    tab.playing = Some(tracker_screen::PlayKind::Song);
    (tab.played_revision, tab.played_settings) = (tab.editor.revision, tab.editor.settings);
}

/// The row a note's in, in the first pattern.
fn row_of(d: &mut Desk, note: u8) -> Option<usize> {
    d.tracker().editor.module.patterns[0].steps.iter().position(|s| s.note == note).map(|at| at / 8)
}

#[test]
fn notes_played_over_the_song_go_in_the_nearest_row() {
    // 120 ms a row: 20 ms into the sixth, and 20 before the seventh, which hasn't been mixed yet.
    for (into, row) in [(0.005, 5), (0.095, 6)] {
        let mut d = Desk::new(PC);
        d.midi().choices.offs = true;
        start(&mut d);
        d.app.music.as_mut().unwrap().advance_heard(0.12 * 5.0);
        d.app.music.as_mut().unwrap().advance_heard(into);
        d.app.music.as_mut().unwrap().advance_heard(0.001);
        d.send(&[[0x90, 60, 100], [0x90, 64, 100], [0x80, 60, 0]]);
        assert_eq!((row_of(&mut d, 49), row_of(&mut d, 53)), (Some(row), Some(row)), "{into}");
        // Let go at once, it ends in the row after its own, whichever was heard then.
        assert_eq!(row_of(&mut d, KEY_OFF), Some(row + 1), "{into}");
    }
}

#[test]
fn the_row_after_the_last_is_the_next_patterns_or_the_first_again() {
    let heard = Heard { position: 0, row: 63, since: 0.1, length: 0.12 };
    let mut d = Desk::new(PC);
    let tab = d.tracker();
    tab.editor.module.length = 2;
    for (kind, place) in [(tracker_screen::PlayKind::Song, (1, 0)), (tracker_screen::PlayKind::Pattern, (0, 0))] {
        tab.playing = Some(kind);
        assert_eq!(tab.midi.row_for(&heard, tab.row_after()), place);
    }
    // Before the middle it's the row itself.
    assert_eq!(tab.midi.row_for(&Heard { since: 0.05, ..heard }, tab.row_after()), (0, 63));
}

#[test]
fn without_the_choice_notes_go_in_the_row_being_heard() {
    let mut d = Desk::new(PC);
    (d.midi().choices.offs, d.midi().choices.nearest) = (true, false);
    start(&mut d);
    // Six ticks of a fiftieth of a second to a row.
    let ahead = |d: &mut Desk, seconds: f64| d.app.music.as_mut().unwrap().advance_heard(seconds);
    ahead(&mut d, 0.12 * 5.0 + 0.07);
    // Half a row has been mixed that isn't heard yet when the key goes down: it's the row heard that's written.
    ahead(&mut d, 0.12);
    d.send(&[[0x90, 60, 100], [0x90, 64, 100]]);
    let row = d.tracker().editor.module.patterns[0].steps.iter().position(|s| s.note == 49).unwrap() / 8;
    assert_eq!(row, 5, "not the row that's being mixed");
    assert_eq!(d.step(5, 1).note, 53);
    ahead(&mut d, 0.12 * 3.0);
    // The first is still held, so another goes beside it.
    std::thread::sleep(Duration::from_millis(90));
    d.send(&[[0x80, 64, 0], [0x90, 67, 100]]);
    let at = d.tracker().editor.module.patterns[0].steps.iter().position(|s| s.note == 56).unwrap();
    assert_eq!(at % 8, 1, "the track whose key is up");
    d.send(&[[0x80, 60, 0]]);
    let steps = d.tracker().editor.module.patterns[0].steps.clone();
    assert_eq!(steps.iter().skip(8 * 6).step_by(8).filter(|s| s.note == KEY_OFF).count(), 1);
    // And the song goes on with them in it, without a break.
    d.frame();
    let tab = d.tracker();
    assert_eq!(tab.editor.revision, tab.played_revision);
}

#[test]
fn knobs_move_the_instrument_its_volume_the_step_and_the_octave() {
    let mut d = Desk::new(PC);
    for (control, knob) in [(tracker_midi::INSTRUMENT, 30), (tracker_midi::VOLUME, 31), (tracker_midi::STEP, 32), (tracker_midi::OCTAVE, 33)] {
        d.midi().learner().unwrap().learn(control);
        d.send(&[[0xB0, knob, 60], [0xB0, knob, 61], [0xB0, knob, 62], [0xB0, knob, 63]]);
        assert!(!d.midi().learner().unwrap().learned(control.id).is_empty(), "{}", control.id);
    }
    let sweep = |d: &mut Desk, knob: u8, to: u8| {
        // Right over the knob's whole way and then to where it's wanted, so it takes hold wherever the control was.
        let all: Vec<[u8; 3]> = (0..=127).chain((to..127).rev()).map(|v| [0xB0, knob, v]).collect();
        all.chunks(40).for_each(|some| d.send(some));
    };
    sweep(&mut d, 30, 4);
    assert_eq!(d.tracker().editor.sample, 2);
    sweep(&mut d, 32, 127);
    sweep(&mut d, 33, 0);
    assert_eq!((d.tracker().editor.step, d.tracker().editor.octave), (16, 0));
    assert!(!d.tracker().editor.is_modified());
    sweep(&mut d, 31, 64);
    let volume = |d: &mut Desk| d.tracker().editor.module.slot(2).unwrap().volume;
    assert_eq!(volume(&mut d), 32);
    d.tracker().editor.undo();
    assert_eq!((volume(&mut d), d.tracker().editor.is_modified()), (64, false), "a turn is one undo step");
}

#[test]
fn the_keyboard_is_given_up_when_something_else_is_in_front() {
    let mut d = Desk::new(AMIGA);
    let tracker = d.app.active;
    assert!(d.midi().is_holding());
    d.app.new_document();
    d.until(|d| !d.keys.is_open("1"));
    d.app.active = tracker;
    d.until(|d| d.keys.is_open("1"));
    d.app.dialog = Dialog::Settings(settings::WindowState::default());
    d.frame();
    assert!(!d.midi().is_holding());
    d.app.dialog = Dialog::None;
    d.until(|d| d.midi().is_holding());
    // Another program has it: that's said, and nothing more is needed when it lets go.
    d.app.docs[tracker].tracker.as_deref_mut().unwrap().midi.let_go();
    d.keys.pull("1");
    d.until(|d| !d.keys.is_open("1"));
    d.keys.take("1", true);
    d.keys.plug("1", "SMK-25 II");
    d.until(|d| d.midi().words().is_some_and(|(w, wrong)| wrong && w.contains("Another program")));
    assert!(d.tracker().status_words().contains("Another program"));
    d.keys.take("1", false);
    d.until(|d| d.keys.is_open("1"));
}

#[test]
fn notes_written_dont_stop_the_ones_sounding_and_a_new_sample_is_heard() {
    let mut d = Desk::new(PC);
    d.send(&[[0x90, 60, 127]]);
    assert!(d.loud() > 0.05);
    for key in [62, 64, 65] {
        std::thread::sleep(Duration::from_millis(90));
        d.send(&[[0x90, key, 1]]);
        d.send(&[[0x80, key, 0]]);
        assert!(d.loud() > 0.05, "the first is still held");
    }
    d.send(&[[0x80, 60, 0]]);
    d.loud();
    d.tracker().editor.load_sample(Slot { data: vec![12_000; 64], volume: 64, ..Slot::empty() });
    d.tracker().editor.change_sample(|m, n| m.slot_mut(n).unwrap().set_loop(false, 0, 64));
    d.frame();
    d.frame();
    d.send(&[[0x90, 60, 127]]);
    d.loud();
    let (mut l, mut r) = (vec![0.0; 480], vec![0.0; 480]);
    d.midi().engine.as_mut().unwrap().render(&mut l, &mut r);
    assert!(l.iter().all(|s| (s - l[0]).abs() < 1e-4) && l[0] > 0.02, "the new one, which is all one level");
}

#[test]
fn the_chip_tracker_is_played_and_written_too() {
    let mut d = Desk::new(TrackerCmd::NewChip(Machine::Spectrum128));
    d.midi().choices.offs = true;
    d.send(&[[0x90, 60, 127], [0x90, 64, 1]]);
    assert!(d.loud() > 0.02);
    let song = &d.chip().editor.song;
    assert_eq!([0, 1].map(|t| (song.cell(0, 0, t).note, song.cell(0, 0, t).volume)), [(37, 16), (41, 2)]);
    d.send(&[[0x80, 60, 0]]);
    assert_eq!(d.chip().editor.song.cell(0, 1, 0).note, crate::chiptrack::NOTE_OFF);
    d.chip().editor.undo();
    assert!((0..3).all(|t| d.chip().editor.song.cell(0, 0, t).note == 0));
    d.send(&[[0x90, 12, 100]]);
    assert!(d.chip().said.contains("too low"), "{}", d.chip().said);
}

#[test]
fn choices_come_back_as_they_were_kept() {
    let mut choices = tracker_midi::Choices { volume: false, chords: false, offs: true, ..Default::default() };
    choices.pads.insert((tracker_midi::Kind::Chip, 40), (7, 30));
    choices.pads.insert((tracker_midi::Kind::Amiga, 36), (0, 13));
    assert_eq!(tracker_midi::Choices::from_text(&choices.to_text()), choices);
    assert_eq!(tracker_midi::Choices::from_text("pad=pc,200,1,1\npad=pc,40,1,0\nnonsense\npad=\n"), tracker_midi::Choices::default());
}

#[test]
fn its_window_draws_for_every_kind_of_song_and_opens_settings() {
    for cmd in [AMIGA, PC, TrackerCmd::NewChip(Machine::MasterSystem)] {
        let mut d = Desk::new(cmd);
        d.midi().open = true;
        for _ in 0..4 {
            d.frame();
        }
        assert!(d.midi().open);
    }
}
