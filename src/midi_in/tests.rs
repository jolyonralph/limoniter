use super::decoder::Decoder;
use super::listener::{Listener, Outlet};
use super::*;
use crate::engine::drums::Drums;
use crate::engine::instrument::{Part, Sine};
use crate::engine::player::Moment;
use crate::engine::remote::{Remote, engine};
use crate::engine::speakers::{Blocks, Feed};
use crate::engine::tests::memory_asked;
use std::time::Instant;

fn read(decoder: &mut Decoder, bytes: &[u8]) -> Vec<Message> {
    let mut got = Vec::new();
    decoder.read(bytes, |m| got.push(m));
    got
}

fn on(channel: u8, key: u8, velocity: u8) -> Message {
    Message::NoteOn { channel, key, velocity }
}

#[test]
fn every_kind_of_message_is_read_and_survives_the_ring() {
    let mut d = Decoder::default();
    let got = read(&mut d, &[0x90, 60, 100, 0x80, 60, 64, 0xA1, 61, 5, 0xB2, 74, 93, 0xC3, 7, 0xD4, 99, 0xE5, 0, 0, 0xE5, 127, 127, 0xE5, 0, 64, 0xF2, 1, 2, 0xF6, 0xFA]);
    let want = [
        on(0, 60, 100),
        Message::NoteOff { channel: 0, key: 60 },
        Message::KeyPressure { channel: 1, key: 61, value: 5 },
        Message::Controller { channel: 2, number: 74, value: 93 },
        Message::Program { channel: 3, number: 7 },
        Message::Pressure { channel: 4, value: 99 },
        Message::Bend { channel: 5, by: -8192 },
        Message::Bend { channel: 5, by: 8191 },
        Message::Bend { channel: 5, by: 0 },
        Message::Common(0xF2),
        Message::Common(0xF6),
        Message::Realtime(0xFA),
    ];
    assert_eq!(got, want);
    for m in want.into_iter().chain([Message::Exclusive { bytes: 1 << 20 }]) {
        assert_eq!(Message::unpack(m.pack()), Some(m));
        assert!(!m.words().is_empty());
    }
    assert_eq!(want[3].words(), "Knob: controller 74, channel 3, value 93");
    assert_eq!(want[0].words(), "Key or pad: C4 (60), channel 1, velocity 100");
}

#[test]
fn running_status_and_velocity_nothing() {
    let mut d = Decoder::default();
    assert_eq!(read(&mut d, &[0x93, 60, 100, 62, 90, 60, 0]), [on(3, 60, 100), on(3, 62, 90), Message::NoteOff { channel: 3, key: 60 }]);
    // Cut anywhere, it's the same.
    let bytes = [0x93, 60, 100, 62, 90, 0xB0, 1, 2, 1, 3];
    let whole = read(&mut Decoder::default(), &bytes);
    for cut in 0..bytes.len() {
        let mut d = Decoder::default();
        let mut got = read(&mut d, &bytes[..cut]);
        got.extend(read(&mut d, &bytes[cut..]));
        assert_eq!(got, whole);
    }
    // A common message ends it.
    assert_eq!(read(&mut d, &[0x90, 60, 100, 0xF3, 1, 62, 90]), [on(0, 60, 100), Message::Common(0xF3)]);
}

#[test]
fn clocks_in_the_middle_change_nothing() {
    let mut d = Decoder::default();
    assert_eq!(read(&mut d, &[0x90, 0xF8, 60, 0xFE, 100, 0xF9, 62, 0xFD, 90]), [Message::Realtime(0xF8), Message::Realtime(0xFE), on(0, 60, 100), on(0, 62, 90)]);
    assert_eq!(read(&mut d, &[0xF0, 1, 0xF8, 2, 0xF7]), [Message::Realtime(0xF8), Message::Exclusive { bytes: 2 }]);
}

#[test]
fn exclusive_messages_and_rubbish_are_passed_over() {
    let mut d = Decoder::default();
    // Bytes with no beginning, an end with no beginning, and bytes that mean nothing.
    assert_eq!(read(&mut d, &[1, 2, 3, 0xF7, 60, 0xF4, 5, 0xF5, 0x90, 60]), []);
    // A message cut off by another.
    assert_eq!(read(&mut d, &[0xB0, 7, 100]), [Message::Controller { channel: 0, number: 7, value: 100 }]);
    // One whose end was lost ends where the next begins, and its bytes aren't notes.
    assert_eq!(read(&mut d, &[0xF0, 60, 100, 60, 0x90, 60, 100]), [Message::Exclusive { bytes: 3 }, on(0, 60, 100)]);
    assert_eq!(read(&mut d, &[0xF0, 0xF0, 1, 0xF7, 60, 100]), [Message::Exclusive { bytes: 0 }, Message::Exclusive { bytes: 1 }], "and running status is over");
    // Anything at all, for a good while: nothing out of range, and good messages still read after it.
    let mut x = 1u32;
    for _ in 0..100_000 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        for m in read(&mut d, &[(x >> 24) as u8]) {
            match m {
                Message::NoteOn { channel, key, velocity } => assert!(channel < 16 && key < 128 && (1..128).contains(&velocity)),
                Message::Controller { channel, number, value } => assert!(channel < 16 && number < 128 && value < 128),
                Message::Bend { by, .. } => assert!((-8192..8192).contains(&by)),
                _ => {}
            }
        }
    }
    read(&mut d, &[0xF7]);
    assert_eq!(read(&mut d, &[0x90, 60, 100]), [on(0, 60, 100)]);
}

#[test]
fn alsas_names_lose_their_numbers() {
    assert_eq!(system::alsa_name("SMK-25 II:SMK-25 II MIDI 1 20:0"), "SMK-25 II MIDI 1");
    assert_eq!(system::alsa_name("Midi Through:Midi Through Port-0 14:0"), "Midi Through Port-0");
    assert_eq!(system::alsa_name("Synth:Out 128:3"), "Synth:Out");
    assert_eq!(system::alsa_name("Plain 12"), "Plain 12");
}

// The keyboards, with a made-up driver.

/// Waits for the inputs' own thread to do something.
fn soon(what: &str, done: impl Fn() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(20), "{what} never happened");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn status(inputs: &Inputs, name: &str) -> Option<Status> {
    inputs.shown().into_iter().find(|s| s.name == name).map(|s| s.status)
}

struct Rig {
    driver: MadeUp,
    inputs: Inputs,
    feed: Feed,
    remote: Remote,
}

const PLAY: Plan = Plan::Play { keys: 0, drums: 1 };

impl Rig {
    fn new() -> Rig {
        let driver = MadeUp::default();
        driver.plug("1", "Keys");
        let (engine, remote) = engine(vec![Part::new(Sine::held()), Part::new(Drums::new())], 48_000);
        Rig { inputs: Inputs::made_up(&driver), driver, feed: Feed::new(engine, Arc::new(Blocks::default())), remote }
    }

    fn open(&self, name: &str) {
        soon("opening", || status(&self.inputs, name) == Some(Status::Open));
    }

    /// Makes some sound: the loudest of it.
    fn loud(&mut self, frames: usize) -> f32 {
        let mut out = vec![0f32; frames * 2];
        for block in out.chunks_mut(960) {
            self.feed.fill(block, 2, Moment { asked: 1 << 40, delay: 1000, heard: 0 });
        }
        out.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    fn voices(&mut self) -> usize {
        self.loud(1);
        self.remote.voices()
    }
}

#[test]
fn a_keyboard_is_found_played_pulled_out_and_found_again() {
    let mut rig = Rig::new();
    assert!(rig.inputs.shown().is_empty(), "nobody has asked for them");
    let hold = rig.inputs.hold();
    rig.open("Keys");
    let playing = rig.inputs.play(rig.remote.lines(), None, PLAY);
    rig.driver.send("1", &[0x90, 60, 100, 64, 100]);
    assert!(rig.loud(4800) > 0.1 && rig.remote.voices() == 2);
    assert_eq!(rig.inputs.heard(), [("Keys".to_string(), on(0, 60, 100)), ("Keys".to_string(), on(0, 64, 100))]);
    // One plugged in later plays too, and has its own notes: letting go on one leaves the other's alone.
    rig.driver.plug("2", "Pads");
    rig.open("Pads");
    rig.driver.send("2", &[0x90, 60, 100]);
    assert_eq!(rig.voices(), 3);
    rig.driver.send("2", &[0x80, 60, 0]);
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 2);
    // Pulled out with keys and the pedal down: it's said, and it falls silent.
    rig.driver.send("1", &[0xB0, 64, 127, 0x80, 60, 0]);
    assert_eq!(rig.voices(), 2, "the pedal holds it");
    rig.driver.pull("1");
    soon("noticing", || status(&rig.inputs, "Keys") == Some(Status::Gone));
    soon("closing", || !rig.driver.is_open("1"));
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0);
    assert_eq!(rig.loud(480), 0.0);
    // Back, with another number of the system's.
    rig.driver.plug("7", "Keys");
    rig.open("Keys");
    assert_eq!(rig.inputs.shown().len(), 2);
    rig.driver.send("7", &[0x90, 60, 100]);
    assert_eq!(rig.voices(), 1);
    // The speakers are wanted for something else.
    drop(playing);
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0);
    rig.driver.send("7", &[0x90, 60, 100]);
    assert_eq!(rig.voices(), 0);
    drop(hold);
    soon("letting go", || !rig.driver.is_open("7") && !rig.driver.is_open("2"));
    // And asked for again.
    let _hold = rig.inputs.hold();
    rig.open("Keys");
}

#[test]
fn one_another_program_has_is_said_and_taken_up_later() {
    let rig = Rig::new();
    rig.driver.take("1", true);
    let _hold = rig.inputs.hold();
    soon("saying", || matches!(status(&rig.inputs, "Keys"), Some(Status::Trouble(why)) if why.contains("Another program")));
    rig.driver.take("1", false);
    rig.open("Keys");
    // Looking for them fails for a while.
    rig.driver.break_it(true);
    soon("saying", || rig.inputs.trouble().is_some());
    rig.driver.break_it(false);
    rig.open("Keys");
    assert_eq!(rig.inputs.trouble(), None);
}

#[test]
fn ticks_and_two_of_one_name() {
    let mut rig = Rig::new();
    rig.driver.plug("2", "Keys");
    rig.inputs.set_on("Keys", false);
    let _hold = rig.inputs.hold();
    rig.open("Keys (2)");
    assert_eq!(status(&rig.inputs, "Keys"), Some(Status::Off));
    assert!(!rig.driver.is_open("1"));
    let _playing = rig.inputs.play(rig.remote.lines(), None, PLAY);
    rig.inputs.set_on("Keys", true);
    rig.open("Keys");
    rig.driver.send("1", &[0x90, 60, 100]);
    assert_eq!(rig.voices(), 1);
    rig.inputs.set_on("Keys", false);
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0, "unticked, it lets go");
    soon("closing", || !rig.driver.is_open("1"));
}

#[test]
fn bend_pedal_and_the_orders_to_be_quiet() {
    let mut rig = Rig::new();
    let _hold = rig.inputs.hold();
    rig.open("Keys");
    let _playing = rig.inputs.play(rig.remote.lines(), None, PLAY);
    let send = |rig: &mut Rig, bytes: &[u8]| {
        rig.driver.send("1", bytes);
        rig.loud(48_000);
        rig.remote.voices()
    };
    assert_eq!(send(&mut rig, &[0xB0, 64, 127, 0x90, 60, 100, 60, 0]), 1);
    assert_eq!(send(&mut rig, &[0x90, 60, 100, 60, 0]), 1, "struck again, it's still one note");
    assert_eq!(send(&mut rig, &[0xB0, 64, 0]), 0);
    assert_eq!(send(&mut rig, &[0x90, 60, 100, 62, 100]), 2);
    assert_eq!(send(&mut rig, &[0xB0, 123, 0]), 0);
    assert_eq!(send(&mut rig, &[0xB0, 64, 127, 0x90, 60, 100, 0xB0, 123, 0]), 1);
    assert_eq!(send(&mut rig, &[0xB0, 121, 0]), 0, "everything put back");
    assert_eq!(send(&mut rig, &[0x90, 60, 100, 0xB0, 120, 0]), 0);
    // The bend wheel up as far as it goes is a whole tone.
    let rises = |rig: &mut Rig, bytes: &[u8]| {
        rig.driver.send("1", bytes);
        let mut out = vec![0f32; 48_000];
        rig.feed.fill(&mut out, 1, Moment::default());
        out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64
    };
    let plain = rises(&mut rig, &[0x90, 69, 100]);
    assert!((plain - 440.0).abs() < 2.0, "{plain}");
    let bent = rises(&mut rig, &[0xE0, 127, 127]);
    assert!((bent - 493.9).abs() < 2.0, "{bent}");
}

#[test]
fn pads_play_drums_and_keys_dont() {
    let mut rig = Rig::new();
    let _hold = rig.inputs.hold();
    rig.open("Keys");
    let _playing = rig.inputs.play(rig.remote.lines(), None, PLAY);
    // Without the keys' part, only the drums can be heard.
    rig.remote.mute(0, true);
    rig.driver.send("1", &[0x90, 36, 100]);
    rig.loud(4800);
    assert_eq!(rig.loud(480), 0.0);
    rig.driver.send("1", &[0x99, 36, 100, 0x89, 36, 0]);
    assert!(rig.loud(480) > 0.1, "channel 10 at once");
    rig.loud(96_000);
    // One learned on the keys' channel, and the same note on another channel is still a key.
    let routes = rig.inputs.routes("Keys");
    routes.set_pad(0, 36, PadSound { drum: 38, level: 1.0, answers: 0.0 });
    rig.driver.send("1", &[0x80, 36, 0]);
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0, "a key held as it became a pad is let go where it was");
    rig.driver.send("1", &[0x91, 36, 100]);
    assert_eq!(rig.loud(480), 0.0);
    rig.driver.send("1", &[0x90, 36, 1]);
    let soft = rig.loud(24_000);
    rig.driver.send("1", &[0x90, 36, 127]);
    let hard = rig.loud(24_000);
    assert!(soft > 0.3 && (soft - hard).abs() < 1e-3, "it answers to nothing: {soft} {hard}");
    routes.keep_note(0, 36);
    rig.driver.send("1", &[0x90, 36, 127]);
    assert_eq!(rig.loud(4800), 0.0, "a button makes no sound");
    assert_eq!(rig.inputs.heard().last().unwrap().1, on(0, 36, 127), "and the window knows of it");
}

#[test]
fn a_pads_level_and_touch() {
    let pad = |level, answers| PadSound { drum: 36, level, answers };
    for hit in [1, 64, 127] {
        assert_eq!(pad(1.0, 1.0).velocity(hit), hit);
        assert_eq!(pad(1.0, 0.0).velocity(hit), 127);
        assert_eq!(pad(0.0, 0.5).velocity(hit), 0);
        assert_eq!(pad(0.25, 0.0).velocity(hit), 64, "a quarter as loud is half the velocity");
    }
    assert!(pad(1.0, 0.5).velocity(1) < pad(1.0, 0.5).velocity(127));
}

#[test]
fn the_closed_hi_hat_stops_the_open_one() {
    let after = |notes: &[u8]| {
        let mut rig = Rig::new();
        let mut live = rig.remote.lines().take(None).unwrap();
        live.note_on(1, 46, 127);
        rig.loud(960);
        for note in notes {
            live.note_on(1, *note, 1);
        }
        rig.loud(480);
        (rig.loud(960), rig.remote.voices())
    };
    let (open, _) = after(&[]);
    assert!(open > 0.1);
    assert!(after(&[42]).0 < open / 50.0 && after(&[44]).0 < open / 50.0);
    assert_eq!(after(&[42]).1, 1);
    assert!(after(&[38]).0 > open / 2.0, "the snare doesn't");
}

#[test]
fn keys_are_timed_on_the_speakers_clock() {
    let mut rig = Rig::new();
    let _hold = rig.inputs.hold();
    rig.open("Keys");
    let clock = Clock { then: Instant::now(), said: 5_000_000_000 };
    let playing = rig.inputs.play(rig.remote.lines(), Some(clock), Plan::Click);
    rig.driver.send("1", &[0x99, 36, 100, 0x99, 36, 0, 0xB0, 74, 1]);
    let now = clock.now();
    rig.remote.note_on_measured(0, 84, 100, now);
    rig.feed.fill(&mut [0f32; 960], 2, Moment { asked: now + 1_000_000, delay: 7_000_000, heard: 0 });
    let mut answers: Vec<_> = std::iter::from_fn(|| rig.remote.answer()).collect();
    answers.sort_by_key(|a| a.from);
    assert_eq!(answers.len(), 2);
    assert_eq!((answers[0].from, answers[0].wait, answers[0].delay), (0, 1_000_000, 7_000_000));
    assert!(answers[1].from > 0 && answers[1].delay == 7_000_000);
    assert!((1_000_000..20_000_000_000).contains(&answers[1].wait) && answers[1].stamp >= 5_000_000_000);
    drop(playing);
}

#[test]
fn neither_thread_allocates_while_keyboards_play() {
    let (engine, mut remote) = engine(vec![Part::new(Sine::held()), Part::new(Drums::new())], 48_000);
    let mut feed = Feed::new(engine, Arc::new(Blocks::default()));
    let lines = remote.lines();
    let make = || {
        let routes = Arc::new(Routes::default());
        routes.set_pad(0, 40, PadSound { drum: 46, level: 0.5, answers: 0.5 });
        let outlet = Arc::new(Mutex::new(Outlet { live: lines.take(None), plan: PLAY }));
        (Listener::new(outlet.clone(), routes, ring(64).0), outlet)
    };
    let mut keyboards: Vec<_> = (0..3).map(|_| make()).collect();
    let mut x = 7u32;
    let mut dice = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 24) as u8
    };
    let mut out = vec![0f32; 2000];
    for round in 0..500 {
        for (listener, _) in &mut keyboards {
            // Notes and controllers, and now and then rubbish.
            let bytes: Vec<u8> = (0..20).flat_map(|_| [[0x90, 0x99, 0x80, 0xB0, 0xE0, 0xF0, dice()][usize::from(dice() % 7)], dice() & 127, dice() & 127]).collect();
            assert_eq!(memory_asked(|| listener.hear(&bytes)), 0, "the driver's thread, in round {round}");
        }
        assert_eq!(memory_asked(|| feed.fill(&mut out, 2, Moment::default())), 0, "in round {round}");
        assert!(out.iter().all(|s| s.is_finite()));
        // Another plugged in, and one pulled out with its notes down.
        if round % 10 == 9 {
            keyboards.remove(0);
            assert_eq!(memory_asked(|| feed.fill(&mut out, 2, Moment::default())), 0);
            keyboards.push(make());
            assert!(keyboards[2].1.lock().unwrap().live.is_some(), "lines come back to be used again");
        }
    }
    drop(keyboards);
    for _ in 0..200 {
        feed.fill(&mut out, 2, Moment::default());
    }
    assert_eq!(remote.voices(), 0);
    assert!(remote.note_on(0, 60, 1));
}

#[test]
fn a_key_tapped_within_one_block_is_heard() {
    let mut rig = Rig::new();
    let mut live = rig.remote.lines().take(None).unwrap();
    live.note_on(0, 69, 127);
    live.note_off(0, 69);
    assert!(rig.loud(480) > 0.2);
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0);
}

#[test]
fn a_driver_that_falls_over_is_left_until_its_wanted_again() {
    let rig = Rig::new();
    rig.driver.set_panics(true);
    let hold = rig.inputs.hold();
    soon("giving up", || rig.driver.panicked() == GIVE_UP);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(rig.driver.panicked(), GIVE_UP);
    assert!(rig.inputs.trouble().is_some());
    rig.driver.set_panics(false);
    drop(hold);
    soon("ending", || !lock(&rig.inputs.0.state).running);
    let _hold = rig.inputs.hold();
    rig.open("Keys");
}

#[test]
fn lines_run_out_and_come_back() {
    let mut rig = Rig::new();
    let lines = rig.remote.lines();
    let mut all: Vec<_> = std::iter::from_fn(|| lines.take(None)).collect();
    assert_eq!(all.len(), crate::engine::live::LINES);
    all[3].note_on(0, 60, 100);
    let mut numbers: Vec<u8> = all.iter().map(|l| l.number()).collect();
    numbers.dedup();
    assert_eq!(numbers, (1..=16).collect::<Vec<u8>>());
    all.remove(3);
    assert!(lines.take(None).is_none(), "its note hasn't been let go yet");
    // The engine hears its note, and lets go of it, and the line is anyone's.
    rig.loud(48_000);
    assert_eq!(rig.remote.voices(), 0);
    assert_eq!(lines.take(None).unwrap().number(), 4);
}
