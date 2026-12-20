//! Recording with a made-up keyboard, a made-up clock, and the engine with no speakers: each key's struck at a moment
//! that's known, so its place in the song is too.

use super::choices::{Choices, Metronome};
use super::super::RollTab;
use crate::engine::live::set_now;
use crate::engine::player::{Engine, Moment};
use crate::midi_doc::edit::{Edit, NewNote};
use crate::midi_doc::{MidiSong, What};
use crate::engine::instrument::Control;
use crate::midi_in::{Inputs, MadeUp};
use crate::synth::Held;
use std::time::Duration;

/// From making a block to its being heard.
const LATENCY: f64 = 0.037;
/// 10 ms.
const BLOCK: usize = 480;

struct Band {
    tab: RollTab,
    engine: Engine,
    keys: MadeUp,
    /// In seconds.
    now: f64,
    /// When the song was heard to begin, once it's been told to.
    began: f64,
    coming: Vec<(f64, Vec<u8>)>,
    /// How many blocks go by between two looks by the window.
    frame: usize,
    loud: f32,
}

fn nanos(seconds: f64) -> u64 {
    (seconds * 1e9).round() as u64
}

fn on(key: u8) -> Vec<u8> {
    vec![0x90, key, 90]
}

fn off(key: u8) -> Vec<u8> {
    vec![0x80, key, 0]
}

impl Band {
    fn new() -> Band {
        Band::with(|_| {})
    }

    fn with(change: impl FnOnce(&mut MidiSong)) -> Band {
        set_now(nanos(100.0));
        let mut song = MidiSong::new();
        change(&mut song);
        let mut tab = RollTab::new(song, None, "Test".into());
        tab.playing.fonts.chosen = || None;
        tab.silent_for_picture();
        let keys = MadeUp::default();
        keys.plug("1", "Keys");
        let engine = tab.engine_for_test(&Inputs::made_up(&keys));
        tab.in_front();
        let begun = std::time::Instant::now();
        while !keys.is_open("1") || !tab.playing.inputs().unwrap().in_words().0.contains("Ready") {
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
        tab.record.choices.count_in = 0;
        let mut band = Band { tab, engine, keys, now: 100.0, began: 0.0, coming: Vec::new(), frame: 3, loud: 0.0 };
        band.run(0.1);
        band
    }

    /// Records, with the song heard to begin after the count-in, which lasts so long.
    fn record(&mut self, count_in: f64) {
        self.tab.record_or_not();
        assert!(self.tab.is_recording(), "{:?}", self.tab.said);
        self.began = self.now + LATENCY + count_in;
    }

    fn play(&mut self) {
        self.tab.play();
        self.began = self.now + LATENCY;
    }

    /// What the keyboard is to send, so many seconds after the song's begun.
    fn at(&mut self, seconds: f64, bytes: Vec<u8>) {
        self.coming.push((self.began + seconds, bytes));
    }

    fn note(&mut self, key: u8, from: f64, to: f64) {
        self.at(from, on(key));
        self.at(to, off(key));
    }

    fn run(&mut self, seconds: f64) {
        self.coming.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.loud = 0.0;
        let blocks = (seconds * 48_000.0 / BLOCK as f64).round() as usize;
        for i in 0..blocks {
            let next = self.now + BLOCK as f64 / 48_000.0;
            set_now(nanos(self.now));
            let (mut left, mut right) = ([0f32; BLOCK], [0f32; BLOCK]);
            self.engine.at_moment(Moment { asked: 0, delay: nanos(LATENCY), heard: nanos(self.now + LATENCY) });
            self.engine.render(&mut left, &mut right);
            self.loud = left.iter().fold(self.loud, |m, s| m.max(s.abs()));
            while self.coming.first().is_some_and(|c| c.0 < next) {
                let (at, bytes) = self.coming.remove(0);
                assert!(at >= self.now - 1e-6, "{at} is past");
                set_now(nanos(at));
                self.keys.send("1", &bytes);
            }
            self.now = next;
            set_now(nanos(self.now));
            if i % self.frame == self.frame - 1 || i + 1 == blocks {
                self.tab.in_front();
            }
        }
    }

    /// The key, beginning and end of each note of the chosen track.
    fn notes(&self) -> Vec<(u8, u64, u64)> {
        let mut all: Vec<_> = self.tab.song.tracks[self.tab.track].notes.iter().map(|n| (n.key, n.start.tick, n.end.unwrap().at.tick)).collect();
        all.sort_by_key(|n| (n.1, n.0));
        all
    }

    fn controls(&self) -> Vec<(u64, Control)> {
        let of = |p: &crate::midi_doc::Point| if let What::Control { control, .. } = p.what { (!matches!(control, Control::Program(_))).then_some((p.at.tick, control)) } else { None };
        self.tab.song.tracks[self.tab.track].points.iter().filter_map(of).collect()
    }

    /// Each within a tick of where it should be.
    fn are(&self, wanted: &[(u8, f64, f64)]) {
        let notes = self.notes();
        let near = |a: u64, b: f64| (a as f64 - b).abs() <= 1.0;
        assert!(notes.len() == wanted.len() && notes.iter().zip(wanted).all(|(n, w)| n.0 == w.0 && near(n.1, w.1) && near(n.2, w.2)), "{notes:?}\nand not {wanted:?}");
    }
}

fn tempo(song: &mut MidiSong, changes: &[(u64, f64)]) {
    let edits: Vec<Edit> = changes.iter().map(|(tick, bpm)| Edit::AddPoint(0, *tick, What::Tempo((60e6 / bpm).round() as u32))).collect();
    song.edit(&edits).unwrap();
}

fn old(key: u8, start: u64, length: u64) -> NewNote {
    NewNote { channel: 0, key, velocity: 80, start, length: Some(length), release: 64 }
}

#[test]
fn notes_land_where_they_were_heard_at_any_tempo() {
    for bpm in [40.0, 97.3, 120.0, 237.0] {
        let mut band = Band::with(|song| tempo(song, &[(0, bpm)]));
        band.record(0.0);
        let ticks = |seconds: f64| seconds * bpm / 60.0 * 480.0;
        let played = [(60, 0.2, 0.31), (64, 0.5037, 0.9), (67, 0.5041, 2.75), (72, 3.333, 3.4)];
        played.iter().for_each(|(key, from, to)| band.note(*key, *from, *to));
        band.run(4.0);
        band.tab.stop();
        band.are(&played.map(|(key, from, to)| (key, ticks(from), ticks(to))));
        assert!(!band.tab.is_recording() && !band.tab.is_playing());
        // It's all one step, though it was written as it went.
        band.tab.undo();
        assert!(band.notes().is_empty());
        band.tab.redo();
        assert_eq!(band.notes().len(), 4);
    }
}

#[test]
fn and_through_a_change_of_tempo_from_the_middle_of_a_song() {
    // Two crotchets at 120 from tick 960, and then 90.
    let mut band = Band::with(|song| tempo(song, &[(0, 60.0), (960, 120.0), (1920, 90.0)]));
    band.tab.go_to(960);
    band.record(0.0);
    band.note(60, 0.25, 0.75);
    band.note(62, 0.95, 1.05);
    band.note(64, 2.0, 3.0);
    band.run(3.5);
    band.tab.stop();
    let slow = |seconds: f64| 1920.0 + (seconds - 1.0) * 1.5 * 480.0;
    band.are(&[(60, 960.0 + 240.0, 960.0 + 720.0), (62, 960.0 + 912.0, slow(1.05)), (64, slow(2.0), slow(3.0))]);
}

#[test]
fn a_window_thats_held_up_loses_nothing_and_the_persons_correction_counts() {
    let mut band = Band::new();
    band.tab.record.choices.later = -20;
    band.record(0.0);
    band.frame = 10_000;
    band.note(60, 0.5, 1.0);
    band.note(62, 9.0, 9.5);
    band.run(10.0);
    band.tab.stop();
    band.are(&[(60, 460.8, 940.8), (62, 8620.8, 9100.8)]);
}

#[test]
fn the_count_in_is_counted_and_what_is_struck_a_little_early_is_on_the_first_beat() {
    let mut band = Band::new();
    band.tab.record.choices.count_in = 1;
    band.record(2.0);
    // Tried out in the count-in and over, meant for the first beat, the same but short, and held from well before.
    band.note(50, -1.5, -1.0);
    band.note(60, -0.06, 0.5);
    band.note(62, -0.05, -0.01);
    band.note(64, -0.9, 0.25);
    band.note(65, 0.5, 1.0);
    band.run(1.0);
    assert!(band.loud > 0.02, "it counts: {}", band.loud);
    assert_eq!(band.tab.position(), 0.0);
    assert!(band.tab.recording_words().unwrap().contains('3'), "{:?}", band.tab.recording_words());
    band.run(3.0);
    assert!(band.tab.position() > 480.0);
    band.tab.stop();
    band.are(&[(60, 0.0, 480.0), (62, 0.0, 38.4), (64, 0.0, 240.0), (65, 480.0, 960.0)]);
    // Stopped in the count-in, there's nothing.
    let mut band = Band::new();
    band.tab.record.choices.count_in = 2;
    band.record(4.0);
    band.at(-0.5, on(60));
    band.run(3.8);
    band.tab.stop();
    assert!(band.notes().is_empty() && !band.tab.is_modified());
}

#[test]
fn round_a_loop_each_pass_is_added_and_undone_by_itself() {
    let mut band = Band::new();
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    band.record(0.0);
    band.note(60, 0.5, 0.75);
    // Held past the end of the loop, it's ended there.
    band.note(62, 1.5, 2.3);
    band.note(64, 3.0, 3.25);
    // Struck just before the loop begins again, it's the next pass's first.
    band.note(65, 3.97, 4.25);
    band.run(5.0);
    assert!(band.tab.is_recording() && band.tab.position() < 1920.0);
    band.tab.stop();
    let (first, second, third) = ([(60, 480.0, 720.0), (62, 1440.0, 1920.0)], (64, 960.0, 1200.0), (65, 0.0, 240.0));
    band.are(&[third, first[0], second, first[1]]);
    band.tab.undo();
    band.are(&[first[0], second, first[1]]);
    band.tab.undo();
    band.are(&first);
    band.tab.undo();
    assert!(band.notes().is_empty());
}

#[test]
fn passes_can_be_takes_to_choose_from() {
    let mut band = Band::with(|song| _ = song.edit(&[Edit::AddNote(1, old(40, 0, 100))]));
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    band.tab.record.choices.takes = true;
    band.record(0.0);
    band.note(60, 0.5, 0.75);
    // Nothing in the second pass, so there's no take of it.
    band.note(62, 4.5, 4.75);
    band.note(64, 7.0, 7.25);
    band.run(8.5);
    band.tab.stop();
    assert_eq!(band.tab.takes(), Some((3, Some(2))));
    let there = (40, 0.0, 100.0);
    band.are(&[there, (64, 960.0, 1200.0)]);
    // A take that's been worked on is as it was left.
    let id = band.tab.song.tracks[1].notes.iter().find(|n| n.key == 64).unwrap().id;
    band.tab.change_notes(&[(id, old(65, 960, 240))], false);
    band.tab.choose_take(0);
    band.are(&[there, (60, 480.0, 720.0)]);
    band.tab.choose_take(2);
    band.are(&[there, (65, 960.0, 1200.0)]);
    band.tab.undo();
    assert_eq!(band.tab.takes(), Some((3, Some(0))));
    band.tab.undo();
    band.tab.undo();
    assert_eq!(band.tab.takes(), Some((3, Some(2))));
    band.tab.undo();
    band.are(&[there, (62, 480.0, 720.0)]);
}

#[test]
fn a_take_isnt_heard_under_the_next() {
    let mut band = Band::new();
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    let heard = |band: &mut Band| {
        band.record(0.0);
        band.note(60, 0.5, 1.0);
        band.run(2.3);
        band.run(0.2);
        let before = band.loud;
        band.run(0.3);
        let after = band.loud;
        band.tab.stop();
        (before, after)
    };
    let (before, after) = heard(&mut band);
    assert!(after > before + 0.01, "added to: {before} {after}");
    let mut band = Band::new();
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    band.tab.record.choices.takes = true;
    let (before, after) = heard(&mut band);
    assert!(after < before + 0.005, "{before} {after}");
}

#[test]
fn replacing_clears_what_is_under_it_and_no_more() {
    let there = [(40, 0, 900), (41, 960, 100), (42, 1440, 100), (43, 2400, 100), (44, 3360, 100)];
    let song = |song: &mut MidiSong| _ = song.edit(&there.map(|(k, s, l)| Edit::AddNote(1, old(k, s, l)))).unwrap();
    let mut band = Band::with(song);
    band.tab.record.choices.replace = true;
    band.record(0.0);
    band.note(60, 0.5, 1.2);
    band.note(62, 1.25, 2.0);
    band.run(3.0);
    band.tab.stop();
    // The first is cut short where the new begins; those after it are there still.
    band.are(&[(40, 0.0, 480.0), (60, 480.0, 1152.0), (62, 1200.0, 1920.0), (43, 2400.0, 2500.0), (44, 3360.0, 3460.0)]);
    band.tab.undo();
    assert_eq!(band.notes(), there.map(|(k, s, l)| (k, s, s + l)));
    // And added, they're all there.
    let mut band = Band::with(song);
    band.record(0.0);
    band.note(60, 0.5, 1.2);
    band.run(2.0);
    band.tab.stop();
    assert_eq!(band.notes().len(), 6);
}

#[test]
fn nothing_is_left_hanging_or_lost() {
    // By a stop.
    let mut band = Band::new();
    band.record(0.0);
    band.at(0.5, on(60));
    band.at(0.6, vec![0xB0, 64, 127]);
    band.run(1.5);
    band.tab.stop();
    let end = (1.5 - LATENCY) * 960.0;
    band.are(&[(60, 480.0, end)]);
    assert_eq!(band.controls(), [(576, Control::Controller(64, 127)), (end.round() as u64, Control::Controller(64, 0))]);
    // By the keyboard being pulled out, with the song going on.
    let mut band = Band::new();
    band.record(0.0);
    band.at(0.5, on(60));
    band.run(1.0);
    band.keys.pull("1");
    let begun = std::time::Instant::now();
    while band.tab.playing.inputs().unwrap().in_words().0.contains("Ready") {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    band.run(1.0);
    assert!(band.tab.is_recording());
    let end = band.notes()[0].2 as f64;
    assert!((900.0..1060.0).contains(&end), "{end}");
    band.tab.stop();
    assert_eq!(band.notes().len(), 1);
    // By the tab being left, choosing another track, or the song being saved.
    for what in 0..3 {
        let mut band = Band::with(|song| _ = song.add_track(2, false));
        let track = band.tab.track;
        band.record(0.0);
        band.at(0.5, on(60));
        band.run(1.0);
        match what {
            0 => band.tab.let_go(),
            1 => band.tab.choose_track(track + 1),
            _ => {
                let path = std::env::temp_dir().join(format!("limoniter-record-{}.mid", std::process::id()));
                band.tab.save(&path).unwrap();
                assert!(!band.tab.is_modified());
                std::fs::remove_file(&path).unwrap();
            }
        }
        assert!(!band.tab.is_recording());
        band.tab.choose_track(track);
        band.are(&[(60, 480.0, (1.0 - LATENCY) * 960.0)]);
    }
}

#[test]
fn it_records_past_the_end_and_undo_while_it_does_takes_it_back() {
    let mut band = Band::with(|song| _ = song.edit(&[Edit::AddNote(1, old(40, 0, 100))]).unwrap());
    band.record(0.0);
    band.note(60, 5.0, 5.5);
    band.run(6.0);
    assert!(band.tab.is_playing() && band.notes().len() == 2);
    band.tab.undo();
    assert!(!band.tab.is_recording() && band.notes().len() == 1);
    band.run(0.1);
    assert!(!band.tab.is_playing(), "which is past its end");
    // It can be begun as it plays too, with no count-in, and stopped with the song going on.
    let mut band = Band::with(|song| _ = song.edit(&[Edit::AddNote(1, old(40, 0, 9600))]).unwrap());
    band.tab.record.choices.count_in = 2;
    band.play();
    band.note(59, 0.5, 0.6);
    band.run(1.0);
    band.tab.record_or_not();
    band.note(60, 1.5, 2.0);
    band.run(1.5);
    band.tab.record_or_not();
    band.note(61, 2.6, 2.8);
    band.run(0.5);
    assert!(band.tab.is_playing());
    band.are(&[(40, 0.0, 9600.0), (60, 1440.0, 1920.0)]);
}

#[test]
fn wheels_and_pedals_are_recorded_without_what_nobody_could_hear() {
    let mut band = Band::with(|song| {
        let wheel = |tick, value| Edit::AddPoint(1, tick, What::Control { channel: 0, control: Control::Controller(1, value) });
        song.edit(&[Edit::AddNote(1, old(40, 0, 9600)), wheel(0, 10), wheel(1200, 20), wheel(4800, 30)]).unwrap();
    });
    band.record(0.0);
    // The wheel, up and back over two seconds, a message each thousandth of a second with the same value many times.
    for i in 0..=2000 {
        let value = (127.0 * (f64::from(i) / 2000.0 * std::f64::consts::PI).sin()) as u8;
        band.at(0.5 + f64::from(i) / 1000.0, vec![0xB0, 1, value]);
    }
    // A bend that trembles, and one that's let go.
    for i in 0..100 {
        band.at(3.0 + f64::from(i) / 1000.0, vec![0xE0, 64 + i % 3, 64]);
    }
    band.at(3.5, vec![0xE0, 0, 96]);
    band.at(3.6, vec![0xE0, 0, 64]);
    // A sound that's chosen on the keyboard isn't part of it.
    band.at(3.7, vec![0xC0, 5]);
    band.run(4.5);
    band.tab.stop();
    let wheel: Vec<(u64, u8)> = band.controls().into_iter().filter_map(|(t, c)| if let Control::Controller(1, v) = c { Some((t, v)) } else { None }).collect();
    assert!((200..=258).contains(&wheel.len()), "each value once: {}", wheel.len());
    assert!(wheel.first() == Some(&(0, 10)) && wheel.last() == Some(&(4800, 30)) && !wheel.contains(&(1200, 20)), "what's outside is as it was");
    let at = |tick: u64| f64::from(wheel.iter().rev().find(|w| w.0 <= tick).unwrap().1);
    for i in (0..=1900).step_by(50) {
        let meant = 127.0 * (f64::from(i) / 2000.0 * std::f64::consts::PI).sin();
        assert!((at(480 + (f64::from(i) * 0.96) as u64) - meant).abs() <= 2.0, "{i}");
    }
    let bends: Vec<(u64, Control)> = band.controls().into_iter().filter(|c| matches!(c.1, Control::Bend(_))).collect();
    assert!(bends.len() <= 6 && bends.ends_with(&[(3360, Control::Bend(4096)), (3456, Control::Bend(0))]), "{bends:?}");
    assert!(!band.tab.song.tracks[1].points.iter().any(|p| matches!(p.what, What::Control { control: Control::Program(5), .. })));
}

#[test]
fn a_pedal_held_round_a_loop_is_down_in_each_pass_that_has_anything() {
    let mut band = Band::new();
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    band.record(0.0);
    band.at(0.25, vec![0xB0, 64, 127]);
    band.note(60, 0.5, 0.75);
    band.note(62, 2.5, 2.75);
    band.at(3.0, vec![0xB0, 64, 0]);
    band.run(4.5);
    band.tab.stop();
    let (down, up) = (Control::Controller(64, 127), Control::Controller(64, 0));
    let controls = band.controls();
    assert!(controls.contains(&(0, down)) && controls.contains(&(960, up)), "{controls:?}");
    assert_eq!(controls.last(), Some(&(1920, up)));
}

#[test]
fn a_wheel_thats_held_goes_on_sounding_as_the_song_is_written() {
    // Each time the engine's given the song again, the wheel mustn't spring back.
    let mut band = Band::with(|song| {
        let bend = Edit::AddPoint(1, 0, What::Control { channel: 0, control: Control::Bend(0) });
        song.edit(&[Edit::AddNote(1, old(40, 0, 100)), bend]).unwrap();
    });
    band.tab.set_instrument(1, crate::midi_doc::setup::Instrument::Made(80));
    band.record(0.0);
    band.at(0.2, vec![0xE0, 127, 127]);
    band.note(60, 0.3, 0.5);
    band.note(64, 0.6, 0.8);
    band.run(1.5);
    let bends: Vec<(u64, Control)> = band.controls().into_iter().filter(|c| c.0 > 0).collect();
    assert_eq!(bends, [(192, Control::Bend(8191))], "and it's still down");
    band.tab.stop();
    assert_eq!(band.controls().last().unwrap().1, Control::Bend(0));
}

#[test]
fn notes_can_be_moved_to_the_grid_as_they_come_or_afterwards() {
    let mut band = Band::new();
    band.tab.snap = super::super::time::Snap::Note(4, false);
    band.tab.record.choices.quantise = true;
    band.record(0.0);
    // Late, and early enough that the beat's still to come when it's over.
    band.note(60, 0.54, 0.8);
    band.note(62, 0.8, 0.85);
    band.run(2.0);
    band.tab.stop();
    band.are(&[(60, 480.0, 729.6), (62, 960.0, 1008.0)]);
    let mut band = Band::new();
    band.tab.snap = super::super::time::Snap::Note(8, false);
    band.record(0.0);
    band.note(60, 0.54, 0.8);
    band.run(1.0);
    band.tab.stop();
    band.are(&[(60, 518.4, 768.0)]);
    band.tab.pick_all();
    band.tab.quantise();
    band.are(&[(60, 480.0, 729.6)]);
}

#[test]
fn what_was_just_played_can_be_kept() {
    // With the song stopped, from the cursor: the last go at it, after a silence.
    let mut band = Band::new();
    band.tab.keep_played();
    assert!(band.notes().is_empty() && !band.tab.has_played());
    band.tab.go_to(960);
    band.began = band.now;
    band.note(50, 0.1, 0.5);
    band.note(60, 4.0, 4.5);
    band.note(62, 4.5, 5.25);
    band.run(6.0);
    assert!(!band.tab.is_modified() && band.tab.has_played());
    band.tab.keep_played();
    band.are(&[(60, 960.0, 1440.0), (62, 1440.0, 2160.0)]);
    assert!(!band.tab.has_played());
    band.tab.undo();
    assert!(band.notes().is_empty());

    // While it played, where it was played, though it's been stopped since.
    let mut band = Band::with(|song| _ = song.edit(&[Edit::AddNote(1, old(40, 0, 9600))]).unwrap());
    band.began = band.now;
    band.note(50, 0.1, 0.5);
    band.run(1.0);
    band.play();
    band.note(60, 1.0, 1.5);
    band.at(2.0, on(62));
    band.run(2.5);
    band.tab.stop();
    band.run(0.5);
    band.tab.keep_played();
    band.are(&[(40, 0.0, 9600.0), (60, 960.0, 1440.0), (62, 1920.0, 2400.0)]);

    // Round a loop, the last time through each part of it.
    let mut band = Band::new();
    (band.tab.marked, band.tab.looping) = (Some((0, 1920)), true);
    band.play();
    band.note(60, 0.5, 0.75);
    band.note(61, 1.5, 1.75);
    band.note(62, 2.5, 2.75);
    band.note(63, 3.0, 3.25);
    band.run(3.5);
    band.tab.keep_played();
    assert!(band.tab.is_playing());
    band.are(&[(62, 480.0, 720.0), (63, 960.0, 1200.0), (61, 1440.0, 1680.0)]);
}

#[test]
fn pads_go_to_the_drums_and_the_computers_keys_are_recorded_too() {
    let mut band = Band::new();
    band.record(0.0);
    band.at(0.5, vec![0x99, 38, 100]);
    band.at(0.6, vec![0x89, 38, 0]);
    band.run(1.0);
    band.tab.stop();
    assert!(band.notes().is_empty() && band.tab.said.as_ref().is_some_and(|s| s.1), "there's no track for them");
    band.tab.add_track(true);
    let drums = band.tab.track;
    band.tab.choose_track(1);
    band.tab.go_to(0);
    band.record(0.0);
    band.at(0.5, vec![0x99, 38, 100]);
    band.at(0.6, vec![0x89, 38, 0]);
    band.run(0.8);
    band.tab.press(Held::Computer, 72, 100);
    band.run(0.2);
    band.tab.release_key(Held::Computer, 72);
    band.run(0.1);
    band.tab.stop();
    band.are(&[(72, (0.8 - LATENCY) * 960.0, (1.0 - LATENCY) * 960.0)]);
    band.tab.choose_track(drums);
    band.are(&[(38, 480.0, 576.0)]);
    assert_eq!(band.tab.song.tracks[drums].notes[0].channel, 9);
    band.tab.undo();
    assert!(band.notes().is_empty(), "both were one step");
}

#[test]
fn the_metronome_follows_the_bars_and_is_never_part_of_the_song() {
    let mut band = Band::with(|song| {
        song.set_signature(0, 3, 4);
        let first = song.tracks.iter().position(|t| !t.others.is_empty()).unwrap();
        let mut next = song.tracks[first].others[0].clone();
        (next.at.tick, next.bytes) = (1440, vec![0xFF, 0x58, 4, 6, 3, 24, 8]);
        song.tracks[first].others.push(next);
        song.edit(&[Edit::AddNote(1, old(40, 0, 2880))]).unwrap();
    });
    band.run(0.1);
    let clicks: Vec<(u32, bool)> = band.tab.clicks(2880).iter().map(|n| (n.start, n.key == 76)).collect();
    let accents: Vec<u32> = clicks.iter().filter(|c| c.1).map(|c| c.0).collect();
    assert_eq!(accents, [0, 1440]);
    assert_eq!(clicks.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 480, 960, 1440, 1680, 1920, 2160, 2400, 2640]);
    band.tab.set_mute(1, true);
    let loud = |band: &mut Band, when: Metronome, record: bool| {
        band.tab.record.choices.metronome = when;
        band.tab.go_to(0);
        if record { band.tab.record_or_not() } else { band.tab.play() }
        band.run(0.5);
        let loud = band.loud;
        band.tab.stop();
        band.run(0.5);
        loud
    };
    assert_eq!([loud(&mut band, Metronome::Off, false), loud(&mut band, Metronome::Off, true), loud(&mut band, Metronome::Recording, false)], [0.0; 3]);
    let (recording, always) = (loud(&mut band, Metronome::Recording, true), loud(&mut band, Metronome::Always, false));
    assert!(recording > 0.02 && always > 0.02, "{recording} {always}");
    band.tab.record.choices.click = 0.1;
    let quiet = loud(&mut band, Metronome::Always, false);
    assert!(quiet < always * 0.3, "{quiet} {always}");
    assert!(band.tab.song.tracks.iter().all(|t| t.notes.len() < 2) && band.notes().len() == 1);
}

#[test]
fn going_somewhere_else_as_it_records_goes_on_there() {
    let mut band = Band::with(|song| _ = song.edit(&[Edit::AddNote(1, old(40, 0, 9600))]).unwrap());
    band.record(0.0);
    band.at(0.5, on(60));
    band.run(1.0);
    let moved = band.now + LATENCY;
    band.tab.go_to(4800);
    band.run(0.2);
    band.coming.push((moved + 0.5, on(62)));
    band.coming.push((moved + 0.75, off(62)));
    band.run(1.0);
    assert!(band.tab.is_recording());
    band.tab.stop();
    band.are(&[(40, 0.0, 9600.0), (60, 480.0, 960.0), (62, 5280.0, 5520.0)]);
    band.tab.undo();
    band.are(&[(40, 0.0, 9600.0), (60, 480.0, 960.0)]);
}

#[test]
fn choices_are_kept() {
    let choices = Choices { count_in: 2, metronome: Metronome::Always, click: 0.4, replace: true, takes: true, quantise: true, later: -35 };
    assert_eq!(Choices::from_text(&choices.to_text()), choices);
    assert_eq!(Choices::from_text("later=9999\ncount-in=x\nnew=1\n"), Choices { later: 200, ..Choices::default() });
}
