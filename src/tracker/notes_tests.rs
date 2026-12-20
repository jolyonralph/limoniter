use super::*;
use crate::engine::remote::render;
use crate::midi_play::studio::{Fonts, Layout, parts};
use crate::tracker::doc::{Instr, KEY_OFF, Pattern, Slot, Step, Target};

const RATE: u32 = 48_000;

fn tone(frames: usize, period: f64, loud: f64) -> Vec<i16> {
    (0..frames).map(|i| ((i as f64 / period * std::f64::consts::TAU).sin() * loud) as i16 & !255).collect()
}

/// A tone that goes round, a short one that doesn't, and (on the PC) one with an envelope that takes a while to go.
pub fn module(target: Target, rows: usize) -> Module {
    let amiga = target.is_amiga();
    let mut m = Module::new(target);
    let slot = |data: Vec<i16>, looped: bool| {
        let mut slot = Slot { volume: 48, pan: 128, loop_len: 2, data, ..Slot::empty() };
        let n = slot.data.len();
        slot.set_loop(amiga, if looped { n / 2 } else { 0 }, if looped { n / 2 } else { 0 });
        slot
    };
    m.put_slot(1, slot(tone(6400, 32.0, 24_000.0), true));
    m.put_slot(2, slot(tone(1200, 25.0, 24_000.0), false));
    if !amiga {
        let mut instr = Instr::with_sample(slot(tone(6400, 64.0, 24_000.0), true));
        instr.set_volume_envelope(&[(0, 64), (10, 64), (20, 0)], 0, 1000);
        m.instruments[2] = instr;
    }
    let names = ["Tone", "Short", "Slow"];
    names.iter().take(if amiga { 2 } else { 3 }).enumerate().for_each(|(i, n)| m.set_slot_name(i + 1, n));
    m.patterns = vec![Pattern::new(rows, m.channels())];
    (m.speed, m.tempo) = (6, 125);
    m
}

pub fn put(m: &mut Module, row: usize, channel: usize, step: Step) {
    let channels = m.channels();
    m.patterns[0].steps[row * channels + channel] = step;
}

pub fn step(note: u8, sample: u8, effect: u8, param: u8) -> Step {
    Step { note, sample, effect, param, ..Step::default() }
}

/// As the tracker plays it.
pub fn played(m: &Module, seconds: f64) -> [Vec<f32>; 2] {
    let mut player = Player::new(Arc::new(m.to_song().unwrap()), RATE);
    let mut out = vec![0.0; (seconds * f64::from(RATE)) as usize * 2];
    player.render(&mut out);
    [0, 1].map(|side| out.iter().skip(side).step_by(2).copied().collect())
}

/// As the piano roll plays it.
pub fn rolled(song: &MidiSong, seconds: f64) -> [Vec<f32>; 2] {
    let layout = Layout::new(song);
    let mut fonts = Fonts::default();
    fonts.chosen = || None;
    let (mut left, mut right) = render(&layout.data(song, &|_| false), parts(&layout.seats, &mut fonts, None).0, RATE);
    let n = (seconds * f64::from(RATE)) as usize;
    left.resize(n, 0.0);
    right.resize(n, 0.0);
    [left, right]
}

fn loud(sound: &[f32]) -> f32 {
    (sound.iter().map(|s| s * s).sum::<f32>() / sound.len().max(1) as f32).sqrt()
}

fn turns(sound: &[f32]) -> i32 {
    sound.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as i32
}

/// That two sound alike: as loud on each side, and as high, in each fiftieth of a second. A tenth of the loudest is let
/// by, and a few of the stretches, where a note begins a moment before or after the edge of one.
fn alike(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2], what: &str) {
    let most = a.iter().flatten().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(most > 0.01, "{what}: nothing's heard");
    let mut odd = Vec::new();
    let mut all = 0;
    for side in 0..2 {
        for (i, (x, y)) in a[side].chunks(960).zip(b[side].chunks(960)).enumerate() {
            all += 1;
            let (x_loud, y_loud) = (loud(x), loud(y));
            let pitch = x_loud < most * 0.05 || (turns(x) - turns(y)).abs() <= 1;
            // One that stops in this stretch may do so in another few thousandths of a second.
            let near = if x_loud.max(y_loud) < most * 0.2 { 0.12 } else { 0.04 };
            if (x_loud - y_loud).abs() > most * near || !pitch {
                odd.push((side, i, x_loud, y_loud, turns(x), turns(y)));
            }
        }
    }
    assert!(odd.len() * 25 <= all, "{what}: {} of {all}, {most}: {:?}", odd.len(), &odd[..odd.len().min(12)]);
}

fn made(m: &Module) -> (MidiSong, Vec<String>) {
    let (song, told) = to_roll(m, "song").unwrap();
    assert!(song.damage.is_empty(), "{:?}", song.damage);
    (song, told)
}

fn check(m: &Module, seconds: f64, what: &str) -> (MidiSong, Vec<String>) {
    let (song, told) = made(m);
    alike(&played(m, seconds), &rolled(&song, seconds), what);
    // And after it's been kept in a file.
    let back = MidiSong::read_text(&song.text()).unwrap();
    assert!(back.damage.is_empty(), "{what}: {:?}", back.damage);
    for (a, b) in back.tracks.iter().zip(&song.tracks) {
        if let (crate::midi_doc::setup::Instrument::Sampled(a), crate::midi_doc::setup::Instrument::Sampled(b)) = (&a.setup.instrument, &b.setup.instrument) {
            let (x, y) = (a.module(), b.module());
            assert_eq!((&a.name, a.cuts, x.speed, x.tempo, x.channels(), &x.title_text(), x.patterns.len()), (&b.name, b.cuts, y.speed, y.tempo, y.channels(), &y.title_text(), y.patterns.len()));
            assert!(x.slots.iter().zip(&y.slots).all(|(a, b)| a == b) && x.slots.len() == y.slots.len() && x.instruments == y.instruments, "{what}: {} {}", x.slots.len(), y.slots.len());
            assert!(x == y, "{what}");
        }
        assert!(a.setup == b.setup, "{what}: {} {:?} {:?}", a.name(), (a.setup.level, a.setup.pan, &a.setup.rest), (b.setup.level, b.setup.pan, &b.setup.rest));
    }
    (song, told)
}

#[test]
fn plain_notes_are_where_they_were_and_a_track_to_an_instrument() {
    for target in [Target::Amiga(4), Target::Pc(8)] {
        let c = if target.is_amiga() { 13 } else { 49 };
        let mut m = module(target, 32);
        for (row, up) in [(0, 0), (4, 4), (8, 7), (12, 12)] {
            put(&mut m, row, 0, step(c + up, 1, 0, 0));
            put(&mut m, row + 2, 1, step(c + up, 2, 0xC, 20 + up));
        }
        put(&mut m, 16, 0, step(0, 0, 0xC, 0));
        let (song, told) = check(&m, 4.2, &format!("{target:?}"));
        assert!(told.is_empty(), "{told:?}");
        assert_eq!(song.tracks.iter().skip(1).map(|t| t.name()).collect::<Vec<_>>(), ["Tone", "Short"]);
        let notes: Vec<(u8, u64, u8)> = song.tracks[1].notes.iter().map(|n| (n.key, n.start.tick, n.velocity)).collect();
        assert_eq!(notes, [(60, 0, 110), (64, 960, 110), (67, 1920, 110), (72, 2880, 110)]);
        assert_eq!(song.tracks[1].notes[3].end.unwrap().at.tick, 3840, "its volume is 0 from row 16");
        // The short one is over when its sample is.
        let short = &song.tracks[2].notes[0];
        assert!((200..=360).contains(&(short.end.unwrap().at.tick - short.start.tick)), "{short:?}");
    }
}

#[test]
fn slides_vibrato_and_pans_are_heard() {
    for target in [Target::Amiga(4), Target::Pc(8)] {
        let c = if target.is_amiga() { 13 } else { 49 };
        let mut m = module(target, 48);
        put(&mut m, 0, 0, step(c, 1, 0, 0));
        (1..8).for_each(|r| put(&mut m, r, 0, step(0, 0, 0xA, 0x01)));
        (9..14).for_each(|r| put(&mut m, r, 0, step(0, 0, 0xA, 0x10)));
        put(&mut m, 16, 0, step(c + 5, 1, 0, 0));
        (17..22).for_each(|r| put(&mut m, r, 0, step(0, 0, 1, 4)));
        put(&mut m, 24, 0, step(c, 0, 3, 8));
        (25..32).for_each(|r| put(&mut m, r, 0, step(0, 0, 3, 0)));
        put(&mut m, 32, 0, step(c + 7, 1, 4, 0x48));
        (33..40).for_each(|r| put(&mut m, r, 0, step(0, 0, 4, 0)));
        if !target.is_amiga() {
            put(&mut m, 40, 0, step(c, 1, 8, 0x10));
            put(&mut m, 44, 0, step(0, 0, 8, 0xE0));
        }
        let (song, told) = check(&m, 5.7, &format!("{target:?}"));
        assert!(told.is_empty(), "{told:?}");
        assert!(song.tracks[1].points.len() > 50);
    }
}

#[test]
fn speeds_tempos_delays_and_loops_are_in_time() {
    for target in [Target::Amiga(4), Target::Pc(8)] {
        let c = if target.is_amiga() { 13 } else { 49 };
        let mut m = module(target, 40);
        for (i, row) in (0..40).step_by(4).enumerate() {
            put(&mut m, row, 0, step(c + i as u8, 2, 0, 0));
        }
        put(&mut m, 8, 1, step(0, 0, 0xF, 3));
        put(&mut m, 16, 1, step(0, 0, 0xF, 100));
        put(&mut m, 18, 1, step(0, 0, 0xE, 0xE3));
        put(&mut m, 24, 2, step(0, 0, 0xE, 0x60));
        put(&mut m, 27, 2, step(0, 0, 0xE, 0x62));
        put(&mut m, 29, 1, step(c, 2, 0xE, 0xD2));
        let (song, _) = check(&m, 5.0, &format!("{target:?}"));
        // Through the loop three times.
        assert_eq!(song.tracks[1].notes.len(), 10 + 2 + 1);
    }
}

#[test]
fn an_envelope_is_let_go_of_and_stopped_by_the_next_note() {
    let mut m = module(Target::Pc(8), 32);
    put(&mut m, 0, 0, step(49, 3, 0, 0));
    put(&mut m, 4, 0, step(KEY_OFF, 0, 0, 0));
    put(&mut m, 12, 0, step(56, 3, 0, 0));
    put(&mut m, 16, 0, step(KEY_OFF, 0, 0, 0));
    put(&mut m, 17, 0, step(61, 1, 0, 0));
    put(&mut m, 20, 0, step(49, 3, 0, 0));
    put(&mut m, 24, 0, step(52, 3, 0xC, 30));
    check(&m, 3.8, "an envelope");
}

#[test]
fn notes_that_would_share_a_slide_have_tracks_of_their_own() {
    let mut m = module(Target::Pc(8), 32);
    // A chord on one track; and then one of two that slides.
    for (channel, note) in [(0, 49), (1, 53), (2, 56)] {
        put(&mut m, 0, channel, step(note, 1, 0, 0));
        put(&mut m, 8, channel, step(KEY_OFF, 0, 0, 0));
    }
    put(&mut m, 12, 0, step(49, 1, 0, 0));
    put(&mut m, 12, 1, step(56, 1, 0, 0));
    (13..20).for_each(|r| put(&mut m, r, 1, step(0, 0, 2, 6)));
    let (song, _) = check(&m, 3.8, "tracks of their own");
    assert_eq!(song.tracks.iter().skip(1).map(|t| (t.name(), t.notes.len())).collect::<Vec<_>>(), [("Tone".to_string(), 4), ("Tone 2".to_string(), 1)]);
}

#[test]
fn what_midi_has_nothing_for_is_told_of() {
    let mut m = module(Target::Pc(8), 32);
    put(&mut m, 0, 0, step(49, 1, 0, 0x47));
    put(&mut m, 1, 0, step(0, 0, 0, 0x47));
    put(&mut m, 4, 0, step(49, 1, 9, 2));
    put(&mut m, 8, 0, step(49, 2, 0xE, 0x93));
    let (song, told) = made(&m);
    let said = told.join(" ");
    assert!(said.contains("2 rows") && said.contains("start here: 1") && said.contains("their own: 1"), "{said}");
    // The one struck again is there as two.
    assert_eq!(song.tracks[2].notes.len(), 2);
    assert!(to_roll(&module(Target::Pc(8), 32), "x").is_err(), "there's nothing in it");
}

#[test]
fn more_tracks_than_channels_go_to_another_port() {
    let mut m = module(Target::Pc(32), 64);
    let one = m.instruments[0].clone();
    m.instruments = vec![one; 24];
    for i in 0..24 {
        put(&mut m, i * 2, i, step(49, i as u8 + 1, 0xC, 40));
        put(&mut m, i * 2 + 1, i, step(KEY_OFF, 0, 0, 0));
    }
    let (song, _) = check(&m, 7.0, "ports");
    assert_eq!(song.tracks.len(), 25);
    assert!(song.tracks.iter().all(|t| t.channels() & 1 << 9 == 0), "the tenth is for drums");
}

/// By hand: LIMONITER_MODULES names modules, with `|` between.
#[test]
#[ignore = "reads modules the person names"]
fn by_hand_real_modules() {
    for path in std::env::var("LIMONITER_MODULES").unwrap().split('|') {
        let (m, _) = Module::open(&std::fs::read(path).unwrap(), path).unwrap();
        let began = std::time::Instant::now();
        let (song, told) = made(&m);
        let took = began.elapsed();
        let seconds = 60.0;
        let (a, b) = (played(&m, seconds), rolled(&song, seconds));
        let most = a[0].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let levels: Vec<(f32, f32)> = a[0].chunks(4800).zip(b[0].chunks(4800)).map(|(x, y)| (loud(x), loud(y))).collect();
        let apart = levels.iter().map(|(x, y)| (x - y).abs() / most).sum::<f32>() / levels.len() as f32;
        println!("{path}: {took:?}, {} tracks, {} notes, {} points, {} bytes as text; levels {:.2}% apart on average", song.tracks.len(), song.tracks.iter().map(|t| t.notes.len()).sum::<usize>(), song.tracks.iter().map(|t| t.points.len()).sum::<usize>(), song.text().len(), apart * 100.0);
        told.iter().for_each(|t| println!("    {t}"));
    }
}
