use super::*;
use crate::engine::remote::engine;
use crate::engine::instrument::Control;
use crate::instrument_library::InsLoop;
use crate::midi_doc::setup::Instrument as Kind;
use crate::midi_doc::{MidiSong, Track};
use crate::tracker::play::Player;

const RATE: u32 = 48_000;

fn sine(frames: usize, period: f64) -> Vec<i16> {
    (0..frames).map(|i| ((i as f64 / period * std::f64::consts::TAU).sin() * 20_000.0) as i16).collect()
}

fn module(target: Target) -> Module {
    let mut m = Module::new(target);
    let mut slot = Slot { data: sine(6400, 32.0), volume: 48, pan: 128, loop_len: 2, wide: !target.is_amiga(), kind: if target.is_amiga() { 0 } else { 16 }, ..Slot::empty() };
    slot.set_name("a tone");
    if target.is_amiga() {
        slot.data.iter_mut().for_each(|s| *s &= !255);
    }
    slot.set_loop(target.is_amiga(), 3200, 3200);
    m.put_slot(3, slot);
    m
}

/// A part's own sound: one key held, after some controllers.
fn heard(sound: &Sampled, key: u8, velocity: u8, controls: &[Control]) -> (Vec<f32>, Vec<f32>) {
    let (mut engine, mut remote) = engine(vec![sound.part()], RATE);
    controls.iter().for_each(|c| assert!(remote.control(0, *c)));
    remote.note_on(0, key, velocity);
    let (mut left, mut right) = (vec![0.0; 24_000], vec![0.0; 24_000]);
    engine.render(&mut left, &mut right);
    (left, right)
}

fn loud(sound: &[f32]) -> f32 {
    (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt()
}

fn turns(sound: &[f32]) -> usize {
    sound.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
}

#[test]
fn a_modules_instrument_sounds_as_the_module_plays_it() {
    for (target, note) in [(Target::Amiga(4), 13), (Target::Pc(8), 49)] {
        let mut m = module(target);
        m.patterns[0].steps[0] = crate::tracker::doc::Step { note, sample: 3, ..Default::default() };
        let mut player = Player::new(Arc::new(m.to_song().unwrap()), RATE);
        let mut out = vec![0.0; 4800];
        player.render(&mut out);
        let sound = Sampled::of_module(&m, 3, "", false).unwrap();
        assert_eq!(sound.name, "a tone");
        let (left, right) = heard(&sound, 60, 127, &[]);
        // The louder side: an Amiga's tracks are to one side, which only makes the other quieter.
        let sum = |i: usize| (out[i * 2].abs().max(out[i * 2 + 1].abs()), left[i].abs().max(right[i].abs()));
        let (a, b) = (200..2400).map(sum).fold((0.0f32, 0.0f32), |(a, b), (x, y)| (a.max(x), b.max(y)));
        assert!((a / b - 1.0).abs() < 0.03, "{target:?}: {a} {b}");
        let one: Vec<f32> = out.chunks(2).map(|f| f[0] + f[1]).collect();
        assert_eq!(turns(&one), turns(&left[..2400]), "{target:?}");
    }
}

#[test]
fn it_comes_back_from_a_songs_file_whole_and_once() {
    let one = Kind::Sampled(Arc::new(Sampled::of_module(&module(Target::Amiga(4)), 3, "", true).unwrap()));
    let other = Kind::Sampled(Arc::new(Sampled::of_module(&module(Target::Pc(8)), 3, "", false).unwrap()));
    let mut song = MidiSong::new();
    for sound in [&one, &other, &one] {
        let mut track = Track::default();
        track.setup.instrument = sound.clone();
        song.tracks.push(track);
    }
    let text = song.text();
    let back = MidiSong::read_text(&text).unwrap();
    assert!(back.damage.is_empty(), "{:?}", back.damage);
    assert_eq!(back.tracks.iter().map(|t| &t.setup).collect::<Vec<_>>(), song.tracks.iter().map(|t| &t.setup).collect::<Vec<_>>());
    assert_eq!(back.text(), text);
    assert_eq!(text.matches("sample: track").count(), 1, "the third track has the first's");
    // What's been spoilt is said, and the song can't be saved over.
    let spoilt = text.replacen("sample: ", "sample: AAAA", 1);
    assert!(!MidiSong::read_text(&spoilt).unwrap().damage.is_empty());
    let last = text.replace(&format!("sample: track {}", back.tracks.len() - 2), "sample: track 99");
    assert!(!MidiSong::read_text(&last).unwrap().damage.is_empty());
}

#[test]
fn a_library_sound_plays_at_its_own_note_and_is_left_to_end() {
    // A C-5 at 44,100 in the library.
    let hertz = 523.251;
    let sound = Sound { name: "Bell".into(), rate: 44_100, bits: 16, data: sine(8820, 44_100.0 / hertz), note: Some(72.0), ..Sound::default() };
    let made = Sampled::of_library(&sound).unwrap();
    let (left, _) = heard(&made, 72, 100, &[]);
    assert!((turns(&left[..7200]) as f64 - hertz * 0.15).abs() < 2.0, "{}", turns(&left[..7200]));
    let (left, _) = heard(&made, 60, 100, &[]);
    assert!((turns(&left[..7200]) as f64 - hertz * 0.075).abs() < 2.0);
    for (cuts, goes_on) in [(false, true), (true, false)] {
        let made = Sampled { cuts, ..Sampled::of_library(&sound).unwrap() };
        let (mut engine, mut remote) = engine(vec![made.part()], RATE);
        remote.note_on(0, 72, 100);
        let (mut left, mut right) = (vec![0.0; 2400], vec![0.0; 2400]);
        engine.render(&mut left, &mut right);
        remote.note_off(0, 72);
        left.fill(0.0);
        right.fill(0.0);
        engine.render(&mut left, &mut right);
        assert_eq!(loud(&left[1200..]) > 0.01, goes_on);
    }
    let looped = Sound { looped: Some(InsLoop { pingpong: false, start: 0, end: 8820 }), ..sound };
    assert!(loud(&heard(&Sampled::of_library(&looped).unwrap(), 72, 100, &[]).0[20_000..]) > 0.01);
}

#[test]
fn a_tracks_controllers_are_heard() {
    let sound = Sampled::of_module(&module(Target::Pc(8)), 3, "", false).unwrap();
    let plain = heard(&sound, 60, 127, &[]);
    let same = |part: f32, wanted: f32| assert!((part - wanted).abs() < 0.02, "{part} {wanted}");
    let with = |number, value| heard(&sound, 60, 127, &[Control::Controller(number, value)]);
    same(loud(&with(7, 100).0) / loud(&plain.0), 1.0);
    same(loud(&with(7, 50).0) / loud(&plain.0), 0.25);
    same(loud(&with(11, 90).0) / loud(&plain.0), (90.0f32 / 127.0).powi(2));
    let (left, right) = with(10, 1);
    same(loud(&right) / loud(&plain.1), 0.0);
    same(loud(&left) / loud(&plain.0), 1.0);
    // The wheel goes two semitones, or as many as the song says.
    let up = heard(&sound, 60, 127, &[Control::Bend(8191)]);
    same(turns(&up.0) as f32 / turns(&plain.0) as f32, (2.0f32 / 12.0).exp2());
    let range = [Control::Controller(101, 0), Control::Controller(100, 0), Control::Controller(6, 12), Control::Bend(8191)];
    same(turns(&heard(&sound, 60, 127, &range).0) as f32 / turns(&plain.0) as f32, 2.0);
    // All sound off stops a note that's sounding.
    let (mut engine, mut remote) = engine(vec![sound.part()], RATE);
    remote.note_on(0, 60, 100);
    let (mut left, mut right) = (vec![0.0; 2400], vec![0.0; 2400]);
    engine.render(&mut left, &mut right);
    assert!(loud(&left) > 0.01);
    remote.control(0, Control::Controller(120, 0));
    left.fill(0.0);
    right.fill(0.0);
    engine.render(&mut left, &mut right);
    assert!(loud(&left[1200..]) < 1e-4);
}
