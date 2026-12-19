use super::*;
use std::cell::RefCell;

const LEVEL: Control = Control::fader("level", "Level", 0.0, 2.0);
const PAN: Control = Control::fader("pan", "Pan", -1.0, 1.0);
const TIME: Control = Control::ratio("time", "Attack", 0.001, 1.0);
const MUTE: Control = Control::switch("mute", "Mute");
const GO: Control = Control::button("go", "Panic");
const ALL: [Control; 5] = [LEVEL, PAN, TIME, MUTE, GO];

/// A window with five controls, each kept as its place, and the presses it got.
struct Window {
    learner: Learner,
    places: RefCell<BTreeMap<&'static str, f64>>,
    pressed: usize,
}

impl Window {
    fn new() -> Window {
        Window::with(Book::default(), &["test"])
    }

    fn with(book: Book, sets: &[&str]) -> Window {
        Window { learner: Learner::new(book, sets), places: RefCell::new(ALL.iter().map(|c| (c.id, 0.5)).collect()), pressed: 0 }
    }

    fn take(&mut self, message: Message) {
        let changes = self.learner.hear("Keys", message, &ALL, |c| self.places.borrow()[c.id]);
        for (control, change) in changes {
            match change {
                Change::To(place) => drop(self.places.borrow_mut().insert(control.id, place)),
                Change::Set(on) => drop(self.places.borrow_mut().insert(control.id, f64::from(u8::from(on)))),
                Change::Pressed => self.pressed += 1,
            }
        }
    }

    fn turn(&mut self, number: u8, values: &[u8]) {
        values.iter().for_each(|&value| self.take(Message::Controller { channel: 0, number, value }));
    }

    fn at(&self, control: Control) -> f64 {
        self.places.borrow()[control.id]
    }

    fn put(&self, control: Control, place: f64) {
        self.places.borrow_mut().insert(control.id, place);
    }

    fn entry(&self, control: Control) -> Entry {
        self.learner.learned(control.id).first().expect("it was learned").1.clone()
    }
}

#[test]
fn values_and_places_go_both_ways() {
    for control in ALL {
        for place in [0.0, 0.1, 0.5, 0.99, 1.0] {
            assert!((control.place(control.value(place)) - place).abs() < 1e-9);
        }
        assert_eq!((control.value(-1.0), control.value(2.0)), (control.low, control.high));
    }
    assert!((TIME.value(0.5) - 0.0316).abs() < 0.001);
    assert_eq!(TIME.place(f64::NAN), 0.0);
}

#[test]
fn a_knob_is_learned_by_turning_it_and_picks_the_control_up() {
    let mut w = Window::new();
    w.learner.learn(LEVEL);
    assert!(w.learner.asks().unwrap().contains("Level"));
    // Another knob knocked in passing isn't it, nor a key.
    w.turn(10, &[3]);
    w.take(Message::NoteOn { channel: 0, key: 60, velocity: 1 });
    assert!(w.learner.said.contains("wants a knob"));
    w.turn(74, &[10, 11]);
    assert!(w.learner.learning().is_some());
    w.turn(74, &[12]);
    assert!(w.learner.learning().is_none());
    assert_eq!(w.entry(LEVEL).source, Source::Knob { channel: 0, number: 74 });
    // It's well below the control, which stays until the knob gets there.
    w.turn(74, &[13, 30, 50]);
    assert_eq!(w.at(LEVEL), 0.5);
    assert!((w.learner.waiting(&LEVEL).unwrap() - 50.0 / 127.0).abs() < 1e-9);
    w.turn(74, &[80]);
    assert!((w.at(LEVEL) - 80.0 / 127.0).abs() < 1e-9, "it went past between two messages");
    assert_eq!(w.learner.waiting(&LEVEL), None);
    w.turn(74, &[127, 0]);
    assert_eq!(w.at(LEVEL), 0.0, "and has hold of it");
    // Moved on the screen, it's to be picked up again.
    w.put(LEVEL, 0.8);
    w.turn(74, &[5]);
    assert_eq!(w.at(LEVEL), 0.8);
    w.turn(74, &[101]);
    assert!((w.at(LEVEL) - 101.0 / 127.0).abs() < 1e-9, "near enough");
    // Another channel's 74 is another knob.
    w.take(Message::Controller { channel: 1, number: 74, value: 0 });
    assert!(w.at(LEVEL) > 0.7);
    // Or it jumps.
    w.learner.book.keyboard("Keys").jump = true;
    w.put(LEVEL, 0.9);
    w.turn(74, &[0]);
    assert_eq!(w.at(LEVEL), 0.0);
    // The other way round.
    w.learner.set_how("Keys", "level", How::Place, true);
    w.turn(74, &[0]);
    assert_eq!(w.at(LEVEL), 1.0);
}

#[test]
fn endless_knobs_are_guessed_and_step() {
    for (values, how, up, down) in [
        (vec![1, 1, 1], How::Wrap, 1, 127),
        (vec![127, 127, 126, 127, 127], How::Wrap, 2, 126),
        (vec![65, 65, 65, 63], How::Around64, 65, 63),
        (vec![1, 1, 1, 65, 65, 1, 1], How::Sign, 1, 65),
    ] {
        let mut w = Window::new();
        w.learner.learn(LEVEL);
        w.turn(20, &values);
        assert_eq!(w.entry(LEVEL).how, how, "{values:?}");
        w.put(LEVEL, 0.5);
        w.turn(20, &[up]);
        let stepped = w.at(LEVEL);
        assert!(stepped > 0.5 && stepped < 0.52, "{values:?}");
        w.turn(20, &[down]);
        assert!((w.at(LEVEL) - 0.5).abs() < 1e-9);
        (0..200).for_each(|_| w.turn(20, &[down]));
        assert_eq!(w.at(LEVEL), 0.0);
    }
    // Knobs with ends aren't, wherever they're turned.
    for values in [vec![0, 1, 2, 3], vec![62, 63, 64, 65], vec![127, 126, 125], vec![5, 5, 6, 7, 8], vec![64, 64, 64]] {
        assert_eq!(guess(&values), How::Place, "{values:?}");
    }
    // Turned so fast at first that it looked like one with ends, it's put right as it goes on.
    let mut w = Window::new();
    w.learner.learn(LEVEL);
    w.turn(20, &[1, 2, 3]);
    assert_eq!(w.entry(LEVEL).how, How::Place);
    w.turn(20, &[1; 10]);
    assert_eq!(w.entry(LEVEL).how, How::Wrap);
    // But not once the person has said.
    let mut w = Window::new();
    w.learner.learn(LEVEL);
    w.turn(20, &[1, 2, 3]);
    w.learner.set_how("Keys", "level", How::Place, false);
    w.turn(20, &[1; 10]);
    assert_eq!(w.entry(LEVEL).how, How::Place);
}

#[test]
fn fourteen_bits_either_way_round() {
    for low_first in [false, true] {
        let mut w = Window::new();
        w.learner.book.keyboard("Keys").jump = true;
        w.learner.learn(PAN);
        let send = |w: &mut Window, value: u16| {
            let (high, low) = ((value >> 7) as u8, (value & 127) as u8);
            for (number, value) in if low_first { [(37, low), (5, high)] } else { [(5, high), (37, low)] } {
                w.turn(number, &[value]);
            }
        };
        (4000..4004).for_each(|v| send(&mut w, v));
        assert_eq!(w.entry(PAN).source, Source::Fine { channel: 0, number: 5, low_first });
        for value in [0, 1, 8191, 16382, 16383] {
            send(&mut w, value);
            assert!((w.at(PAN) - f64::from(value) / 16383.0).abs() < 1e-9, "{value}");
        }
    }
}

#[test]
fn numbered_parameters() {
    let mut w = Window::new();
    w.learner.book.keyboard("Keys").jump = true;
    let send = |w: &mut Window, parameter: (u8, u8), value: u16| {
        w.turn(99, &[parameter.0]);
        w.turn(98, &[parameter.1]);
        w.turn(6, &[(value >> 7) as u8]);
        w.turn(38, &[(value & 127) as u8]);
    };
    w.learner.learn(TIME);
    (500..504).for_each(|v| send(&mut w, (2, 3), v));
    assert_eq!(w.entry(TIME).source, Source::Parameter { channel: 0, number: 2 * 128 + 3, fine: true });
    send(&mut w, (2, 3), 16383);
    assert_eq!(w.at(TIME), 1.0);
    // Another parameter by the same controllers is another knob, and a registered one is none.
    send(&mut w, (2, 4), 0);
    w.turn(101, &[0]);
    w.turn(100, &[0]);
    w.turn(6, &[0]);
    assert_eq!(w.at(TIME), 1.0);
    // Up and down by one.
    w.turn(99, &[2]);
    w.turn(98, &[3]);
    w.turn(97, &[0, 0]);
    assert!((w.at(TIME) - 125.0 / 127.0).abs() < 1e-9);
    w.turn(96, &[0]);
    assert!((w.at(TIME) - 126.0 / 127.0).abs() < 1e-9);
    // With no finer half, the top is still the top.
    let mut w = Window::new();
    w.learner.book.keyboard("Keys").jump = true;
    w.learner.learn(TIME);
    w.turn(99, &[1]);
    w.turn(98, &[1]);
    w.turn(6, &[1, 2, 3, 127]);
    assert_eq!((w.entry(TIME).source, w.at(TIME)), (Source::Parameter { channel: 0, number: 129, fine: false }, 1.0));
}

#[test]
fn several_one_after_another_and_one_knob_each() {
    let mut w = Window::new();
    w.learner.learn_each(&[LEVEL, PAN, TIME]);
    w.turn(20, &[1, 5, 9, 13, 17, 21, 25]);
    assert_eq!(w.learner.learning(), Some(&PAN), "the knob still turning isn't taken for the next");
    w.learner.skip();
    w.turn(21, &[1, 5, 9]);
    assert!(w.learner.learning().is_none() && w.learner.learned("pan").is_empty());
    assert_eq!(w.entry(TIME).source, Source::Knob { channel: 0, number: 21 });
    // Given to another control, it leaves the one it had.
    w.learner.learn(PAN);
    w.turn(21, &[1, 5, 9]);
    assert!(w.learner.learned("time").is_empty());
    assert!(w.learner.said.contains("before"));
    w.learner.forget("pan");
    assert!(w.learner.learned("pan").is_empty());
}

#[test]
fn pads_and_buttons_for_switches() {
    let hit = |w: &mut Window, key| {
        w.take(Message::NoteOn { channel: 9, key, velocity: 90 });
        w.take(Message::NoteOff { channel: 9, key });
    };
    let mut w = Window::new();
    w.learner.learn(MUTE);
    hit(&mut w, 40);
    assert_eq!(w.pressed, 0, "learning isn't pressing");
    hit(&mut w, 40);
    hit(&mut w, 41);
    assert_eq!(w.pressed, 1);
    w.learner.set_how("Keys", "mute", How::Follow, false);
    w.take(Message::NoteOn { channel: 9, key: 40, velocity: 90 });
    assert_eq!(w.at(MUTE), 1.0);
    w.take(Message::NoteOff { channel: 9, key: 40 });
    assert_eq!((w.at(MUTE), w.pressed), (0.0, 1));
    // A button that sends a controller, with or without a word as it comes up.
    w.learner.learn(GO);
    w.turn(50, &[127, 0]);
    w.pressed = 0;
    w.turn(50, &[127, 0, 127, 0, 127, 127]);
    assert_eq!(w.pressed, 4);
    // A slider going by is one press.
    w.turn(50, &[10, 40, 63, 64, 70, 90, 127]);
    assert_eq!(w.pressed, 5);
}

#[test]
fn a_single_sounds_set_comes_first() {
    let mut book = Book::default();
    let sets = &mut book.keyboard("Keys").sets;
    sets.insert("all".into(), vec![Entry::new("level", Source::Knob { channel: 0, number: 1 }, How::Place), Entry::new("pan", Source::Knob { channel: 0, number: 2 }, How::Place)]);
    sets.insert("one".into(), vec![Entry::new("time", Source::Knob { channel: 0, number: 1 }, How::Place)]);
    book.keyboard("Keys").jump = true;
    let mut w = Window::with(book.clone(), &["one", "all"]);
    w.turn(1, &[127]);
    w.turn(2, &[127]);
    assert_eq!((w.at(LEVEL), w.at(PAN), w.at(TIME)), (0.5, 1.0, 1.0));
    let mut w = Window::with(book, &["all"]);
    w.turn(1, &[127]);
    assert_eq!((w.at(LEVEL), w.at(TIME)), (1.0, 0.5));
}

#[test]
fn pads_are_set_up_by_hitting_them() {
    let mut w = Window::new();
    let on = |channel, key| Message::NoteOn { channel, key, velocity: 100 };
    w.take(on(0, 36));
    assert!(w.learner.book.keyboards.is_empty());
    w.learner.set_up_pads();
    assert!(w.learner.wants_a_key());
    w.take(on(0, 60));
    [36, 37, 36].iter().for_each(|k| w.take(on(0, *k)));
    w.take(on(9, 51));
    let pads = &w.learner.book.keyboards["Keys"].pads;
    assert_eq!(pads.iter().map(|p| (p.channel, p.key, p.drum)).collect::<Vec<_>>(), [(0, 36, 36), (0, 37, 38), (9, 51, 51)]);
    assert_eq!(w.learner.pad_shown, Some(("Keys".into(), 9, 51)));
    // Those on the keys' channel can't be told from keys, and it's said; the one on 10 can.
    assert!(w.learner.same_as_a_key("Keys", 0, 36).unwrap().contains("C2"));
    assert_eq!(w.learner.same_as_a_key("Keys", 9, 51), None);
    w.learner.stop();
    w.take(on(0, 45));
    assert_eq!(w.learner.book.keyboards["Keys"].pads.len(), 3);
    w.learner.forget_pad("Keys", 0, 36);
    assert_eq!(w.learner.book.keyboards["Keys"].pads.len(), 2);
}

#[test]
fn every_pad_gets_a_drum() {
    let mut pads = Vec::new();
    for key in 0..60 {
        let drum = next_drum(&pads);
        assert!((35..=81).contains(&drum));
        pads.push(Pad::new(0, key, drum));
    }
    let given: std::collections::BTreeSet<u8> = pads.iter().map(|p| p.drum).collect();
    assert_eq!(given.len(), 47, "each once before any twice");
}

#[test]
fn the_book_comes_back_as_it_was_and_keeps_what_it_doesnt_know() {
    let folder = std::env::temp_dir().join(format!("limoniter-midi-book-{}", std::process::id()));
    let path = folder.join("midi-keyboards.json");
    let mut book = Book::at(&path);
    let k = book.keyboard("SMK-25 II");
    (k.off, k.jump) = (true, true);
    k.pads.push(Pad { level: 0.5, answers: 0.25, ..Pad::new(9, 36, 38) });
    let sources = [Source::Knob { channel: 15, number: 74 }, Source::Fine { channel: 0, number: 5, low_first: true }, Source::Parameter { channel: 1, number: 9999, fine: true }, Source::Note { channel: 9, key: 40 }];
    k.sets.insert("try-it".into(), sources.into_iter().map(|s| Entry { backwards: true, ..Entry::new("level", s, How::Around64) }).collect());
    book.save().unwrap();
    assert!(!path.exists(), "nothing to save");
    book.changed = true;
    book.save().unwrap();
    assert_eq!(Book::at(&path).keyboards, book.keyboards);

    // From a newer Limoniter.
    let newer = r#"{"later": 1, "keyboards": {"K": {"off": false, "colour": "red", "pads": [{"channel": 10, "note": 36, "drum": 38, "sample": "bang.wav"}, {"strip": 3}],
        "sets": {"synth": [{"control": "level", "channel": 1, "controller": 7, "how": "place", "curve": 2}, {"control": "x", "by": "gesture"}], "other": [{"control": "y", "by": "breath"}]}}}}"#;
    let book = Book::read(newer).unwrap();
    assert_eq!((book.keyboards["K"].pads.len(), book.keyboards["K"].sets["synth"].len()), (1, 1));
    let again = book.write();
    for kept in ["later", "colour", "bang.wav", "strip", "curve", "gesture", "breath"] {
        assert!(again.contains(kept), "{kept}");
    }
    // Numbers out of range are kept and not used.
    assert!(Book::read(r#"{"keyboards": {"K": {"pads": [{"channel": 17, "note": 1, "drum": 1}, {"channel": 1, "note": 200, "drum": 1}]}}}"#).unwrap().keyboards["K"].pads.is_empty());

    // One that can't be read is put aside, not lost.
    std::fs::write(&path, "{ half").unwrap();
    let mut book = Book::at(&path);
    assert!(book.keyboards.is_empty());
    book.keyboard("K").off = true;
    book.changed = true;
    book.save().unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("midi-keyboards.json.damaged")).unwrap(), "{ half");
    assert!(Book::at(&path).keyboards["K"].off);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_smk_25s_knobs_are_plain_ones() {
    // They send controllers 30 to 37, and 32 to 63 can also be the finer halves of 0 to 31.
    for number in 30..=37 {
        let mut w = Window::new();
        w.learner.learn(LEVEL);
        w.turn(number, &[70, 69, 68, 64, 60]);
        assert_eq!(w.entry(LEVEL).source, Source::Knob { channel: 0, number });
        assert_eq!(w.entry(LEVEL).how, How::Place);
        assert!((w.at(LEVEL) - 60.0 / 127.0).abs() < 1e-9);
    }
}
