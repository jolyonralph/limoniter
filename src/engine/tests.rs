//! The engine, run as the speakers would run it but into buffers.

use super::command::Command;
use super::instrument::{Control, Instrument, Part, Shape, Sine};
use super::player::{Engine, Moment};
use super::remote::{Going, Remote, engine, render, render_in_blocks};
use super::song::{ControlData, NoteData, SongData, TempoMap};
use super::speakers::{Blocks, Feed};
use super::{SLOTS, VOICES};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

/// Counts what this thread asks of memory while it's told to, so the sound thread's rule can be tested. Tests only;
/// there's no safe way to write an allocator, and these only pass on to the system's.
struct Counting;

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

fn count() {
    let _ = WATCHED.try_with(|watched| {
        if watched.get() {
            let _ = ASKED.try_with(|asked| asked.set(asked.get() + 1));
        }
    });
}

// SAFETY: each call goes to the system's allocator just as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(at, layout, size) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// How many times `what` allocates or frees.
pub fn memory_asked(what: impl FnOnce()) -> u64 {
    ASKED.set(0);
    WATCHED.set(true);
    what();
    WATCHED.set(false);
    ASKED.get()
}

/// Sounds 1 from a note's first sample to the last before it's let go, so where it is can be read off.
struct Block(Vec<bool>);

impl Block {
    fn part() -> Part {
        Part::new(Block(vec![false; SLOTS]))
    }
}

impl Instrument for Block {
    fn set_rate(&mut self, _rate: f64) {}
    fn start(&mut self, place: usize, _key: u8, velocity: u8) {
        self.0[place] = velocity > 0;
    }
    fn release(&mut self, place: usize) {
        self.0[place] = false;
    }
    fn render(&mut self, place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        if self.0[place] {
            left.iter_mut().chain(right).for_each(|s| *s += 0.25);
        }
        self.0[place]
    }
    fn level(&self, place: usize) -> f32 {
        if self.0[place] { 0.25 } else { 0.0 }
    }
}

/// Everything wrong an instrument's sound could be.
struct Broken(u32);

impl Instrument for Broken {
    fn set_rate(&mut self, _rate: f64) {}
    fn start(&mut self, _place: usize, _key: u8, _velocity: u8) {}
    fn release(&mut self, _place: usize) {}
    fn render(&mut self, _place: usize, left: &mut [f32], right: &mut [f32]) -> bool {
        for s in left.iter_mut().chain(right) {
            self.0 += 1;
            *s = [f32::NAN, f32::INFINITY, f32::MAX, f32::NEG_INFINITY, f32::MIN][self.0 as usize % 5];
        }
        true
    }
    fn level(&self, _place: usize) -> f32 {
        f32::NAN
    }
}

fn note(part: u8, key: u8, start: u32, length: u32) -> NoteData {
    NoteData { part, key, velocity: 100, start, length }
}

fn song(notes: Vec<NoteData>) -> SongData {
    SongData { beat: 480, notes, ..SongData::default() }
}

/// Makes `frames` in blocks of a size, and gives the left side.
fn run(engine: &mut Engine, frames: usize, block: usize) -> Vec<f32> {
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
        engine.render(l, r);
    }
    left
}

fn playing(data: &SongData, parts: Vec<Part>) -> (Engine, Remote) {
    let (engine, mut remote) = engine(parts, 48_000);
    remote.set_song(data);
    assert!(remote.play());
    (engine, remote)
}

/// Where the sound starts and stops being there.
fn edges(sound: &[f32]) -> Vec<usize> {
    (0..=sound.len()).filter(|&i| (i > 0 && sound[i - 1] != 0.0) != (i < sound.len() && sound[i] != 0.0)).collect()
}

/// Random numbers that are the same each run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(sides)) as u32
    }
}

fn busy_song() -> SongData {
    let mut dice = Dice(0x1234_5678_9abc);
    let notes = (0..600).map(|_| NoteData { part: dice.roll(3) as u8, key: 40 + dice.roll(50) as u8, velocity: 1 + dice.roll(127) as u8, start: dice.roll(4000), length: dice.roll(900) }).collect();
    let controls = (0..80).map(|_| ControlData { part: dice.roll(3) as u8, tick: dice.roll(4000), control: Control::Bend(dice.roll(16_000) as i16 - 8000) }).collect();
    let tempos = (0..20).map(|_| (dice.roll(4000), 200_000 + dice.roll(900_000))).collect();
    SongData { beat: 480, tempos, notes, controls, end: 0 }
}

fn three_sines() -> Vec<Part> {
    let mut parts = vec![Part::new(Sine::held()), Part::new(Sine::held()), Part::new(Sine::click())];
    parts[0].pan = -0.5;
    parts[1].level = 0.7;
    parts
}

#[test]
fn a_tempo_map_is_exact_and_goes_both_ways() {
    let map = TempoMap::new(480, &[(960, 250_000), (960, 1_000_000), (1440, 333_333)], 44_100);
    assert_eq!((map.sample(0), map.sample(480), map.sample(960)), (0, 22_050, 44_100));
    assert_eq!(map.sample(1440), 88_200, "the later of two changes at one tick");
    assert_eq!(map.sample(1920), 88_200 + 14_700);
    // Ten hours at an awkward tempo: no drift from the sum done at once.
    let map = TempoMap::new(96, &[(0, 333_333)], 48_000);
    assert_eq!(map.sample(10_368_000), (10_368_000u128 * 333_333 * 48_000 / 96_000_000) as u64);
    for tick in [0, 1, 95, 96, 12_345, 10_368_000] {
        let at = map.sample(tick);
        assert_eq!(map.tick_begun(at), tick);
        assert!((map.tick(at) - f64::from(tick)).abs() < 0.01);
    }
}

#[test]
fn notes_start_and_stop_on_their_exact_sample_at_any_block_size_and_tempo() {
    let data = SongData { tempos: vec![(0, 500_000), (700, 431_017), (1500, 789_001)], ..song(vec![note(0, 60, 1, 333), note(0, 61, 701, 400), note(0, 62, 1499, 3), note(0, 63, 1777, 0)]) };
    let map = TempoMap::new(480, &data.tempos, 48_000);
    let mut expected: Vec<usize> = data.notes.iter().flat_map(|n| [map.sample(n.start) as usize, map.sample(n.start + n.length) as usize]).collect();
    // The last has no length, and sounds for a sample.
    *expected.last_mut().unwrap() += 1;
    for block in [1, 7, 64, 441, 480, 1024, 5000] {
        let (mut engine, _remote) = playing(&data, vec![Block::part()]);
        assert_eq!(edges(&run(&mut engine, 120_000, block)), expected, "in blocks of {block}");
        assert!(!engine.playing(), "it stops at its end");
    }
}

#[test]
fn blocks_of_64_and_1024_give_the_same_sound() {
    let data = busy_song();
    let small = render_in_blocks(&data, three_sines(), 48_000, 64);
    for block in [1024, 333, 4096] {
        let other = render_in_blocks(&data, three_sines(), 48_000, block);
        assert!(small == other, "blocks of {block}");
    }
    assert!(small == render(&data, three_sines(), 48_000), "an export is the same");
    assert!(small.0.iter().any(|s| s.abs() > 0.2) && small.0 != small.1);
    // So many notes that some are taken away: still the same.
    let mut dice = Dice(99);
    let crowd = song((0..700).map(|i| note(0, 30 + (i % 90) as u8, dice.roll(1500), 200 + dice.roll(2000))).collect());
    assert!(render_in_blocks(&crowd, three_sines(), 48_000, 64) == render_in_blocks(&crowd, three_sines(), 48_000, 1024));
}

#[test]
fn a_loop_goes_round_on_its_exact_samples() {
    let data = song(vec![note(0, 60, 0, 100), note(0, 61, 480, 100), note(0, 62, 900, 500)]);
    let (mut engine, mut remote) = playing(&data, vec![Block::part()]);
    remote.set_loop(Some((480, 960)));
    let sound = run(&mut engine, 24_000 * 4, 1000);
    // 50 samples to a tick. The note over the loop's end is let go there, and the loop's first starts on that sample,
    // so the two run together.
    assert_eq!(edges(&sound), [0, 5000, 24_000, 29_000, 45_000, 53_000, 69_000, 77_000, 93_000, 96_000]);
    remote.set_loop(None);
    run(&mut engine, 100_000, 1000);
    assert!(!engine.playing());
}

#[test]
fn stop_seek_and_play_again() {
    let data = song(vec![note(0, 60, 0, 480), note(0, 61, 960, 480)]);
    let (mut engine, mut remote) = playing(&data, vec![Block::part()]);
    assert_eq!(edges(&run(&mut engine, 1000, 64)), [0, 1000]);
    assert!(remote.playing() && (remote.position() - 20.0).abs() < 1e-6 && remote.voices() == 1 && remote.peak() == 0.25);
    remote.stop();
    assert!(run(&mut engine, 1000, 64).iter().all(|s| *s == 0.0));
    assert!(!remote.playing() && (remote.position() - 20.0).abs() < 1e-6, "it stays where it stopped");
    remote.seek(950);
    remote.play();
    assert_eq!(edges(&run(&mut engine, 30_000, 64)), [500, 24_500]);
}

#[test]
fn a_seek_puts_the_controllers_as_they_would_be() {
    let bent = ControlData { part: 0, tick: 100, control: Control::Bend(8191) };
    let back = ControlData { part: 0, tick: 2000, control: Control::Bend(0) };
    let data = SongData { controls: vec![bent, back], ..song(vec![note(0, 69, 1000, 900), note(0, 69, 2000, 900)]) };
    let crossings = |tick| {
        let (mut engine, mut remote) = playing(&data, vec![Part::new(Sine::held())]);
        remote.seek(tick);
        run(&mut engine, 24_000, 512).windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    };
    assert!((245..=248).contains(&crossings(1000)), "two semitones up: {}", crossings(1000));
    assert!((218..=221).contains(&crossings(2000)), "and back: {}", crossings(2000));
}

#[test]
fn live_notes_play_from_the_next_block_whatever_the_song_does() {
    let (mut engine, mut remote) = engine(vec![Block::part()], 48_000);
    remote.note_on(0, 60, 100);
    remote.note_on(9, 60, 100);
    assert_eq!(edges(&run(&mut engine, 256, 64)), [0, 256], "a part that isn't there is passed over");
    remote.stop();
    assert_eq!(edges(&run(&mut engine, 256, 64)), [0, 256], "stopping the song leaves it");
    remote.note_off(0, 60);
    assert!(run(&mut engine, 256, 64).iter().all(|s| *s == 0.0) && engine.silent());
}

#[test]
fn a_crowd_keeps_to_128_voices_and_takes_the_right_ones() {
    let (mut engine, mut remote) = engine(vec![Part::new(Sine::new(Shape { attack: 0.005, decay: 1.0, sustain: 1.0, release: 5.0 }))], 48_000);
    for key in 0..VOICES as u8 {
        assert!(remote.note_on(0, key, if key == 40 { 10 } else { 100 }));
    }
    run(&mut engine, 4800, 480);
    assert_eq!(engine.sounding(), VOICES);
    // Two let go: the quieter of them makes room, though others are older.
    remote.note_off(0, 30);
    remote.note_off(0, 40);
    remote.note_on(0, 20, 100);
    run(&mut engine, 480, 480);
    assert_eq!(engine.sounding(), VOICES);
    assert_eq!(engine.keys_for_test().iter().filter(|k| **k == 40).count(), 0);
    remote.note_on(0, 20, 100);
    run(&mut engine, 480, 480);
    assert!(!engine.keys_for_test().contains(&30) && engine.keys_for_test().contains(&0));
    // None let go now: the oldest.
    remote.note_on(0, 20, 100);
    run(&mut engine, 480, 480);
    assert!(!engine.keys_for_test().contains(&0) && engine.keys_for_test().contains(&1));
    // Far too many at once: no more than there's room for, and nothing breaks.
    for _ in 0..3 {
        for key in 0..127 {
            remote.note_on(0, key, 100);
        }
    }
    run(&mut engine, 64, 64);
    assert_eq!(engine.sounding(), VOICES);
}

#[test]
fn a_note_taken_away_fades_without_a_click() {
    // Low, steady notes, the last of them loud. A click is a step between samples far beyond what the waves make.
    let (mut engine, mut remote) = engine(vec![Part::new(Sine::new(Shape { attack: 0.02, decay: 1.0, sustain: 1.0, release: 1.0 }))], 48_000);
    remote.note_on(0, 45, 127);
    for _ in 1..VOICES {
        remote.note_on(0, 33, 4);
    }
    let before = run(&mut engine, 9600, 480);
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let usual = step(&before[4800..]);
    // Taken where the wave is far from nought, where cutting it off would be at its worst.
    while run(&mut engine, 1, 1)[0].abs() < 0.4 {}
    remote.note_on(0, 33, 4);
    let after = run(&mut engine, 4800, 480);
    assert!(after[0].abs() > 0.4 && after[400..].iter().all(|s| s.abs() < 0.2), "it did go");
    assert!(step(&after) < usual * 1.5, "{} where {usual} is usual", step(&after));
}

#[test]
fn an_edited_song_carries_on_from_the_same_place() {
    let before = song(vec![note(0, 60, 0, 960), note(0, 61, 480, 960), note(0, 62, 1900, 10)]);
    let (mut engine, remote) = playing(&before, vec![Block::part()]);
    let sound = run(&mut engine, 30_000, 500);
    assert_eq!((sound[23_999], sound[24_000]), (0.25, 0.5));
    // At tick 600 the second note is taken out, the first made shorter, and one moved.
    remote.set_song(&song(vec![note(0, 60, 0, 700), note(0, 62, 800, 100)]));
    let sound = run(&mut engine, 30_000, 500);
    assert_eq!(edges(&sound), [0, 5000, 10_000, 15_000]);
    assert!(sound[..5000].iter().all(|s| *s == 0.25), "the note taken out stops, and the other goes on");
    // Twice the tempo, and finer ticks: the same place in the music.
    let (mut engine, remote) = playing(&before, vec![Block::part()]);
    run(&mut engine, 24_000, 500);
    remote.set_song(&SongData { beat: 960, tempos: vec![(0, 250_000)], ..song(vec![note(0, 60, 0, 1920), note(0, 62, 1920, 96)]) });
    assert_eq!(edges(&run(&mut engine, 24_000, 500)), [0, 12_000 + 1200]);
    assert!(!engine.playing());
}

#[test]
fn a_new_song_is_the_one_that_plays() {
    let (mut engine, mut remote) = engine(vec![Block::part()], 48_000);
    for start in [100, 200, 300] {
        remote.set_song(&song(vec![note(0, 60, start, 100)]));
    }
    remote.seek(0);
    remote.play();
    assert_eq!(edges(&run(&mut engine, 30_000, 512)), [15_000, 20_000]);
}

#[test]
fn new_instruments_take_over_and_the_old_ones_fade() {
    let (mut engine, mut remote) = engine(vec![Block::part()], 48_000);
    remote.note_on(0, 60, 100);
    assert_eq!(run(&mut engine, 480, 480)[479], 0.25);
    remote.set_parts(vec![Block::part()]);
    remote.note_on(0, 61, 100);
    let sound = run(&mut engine, 480, 480);
    assert!(sound[0] > 0.45 && sound.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.01));
    assert_eq!(sound[479], 0.25, "only the new one is left");
    // The old ones come back to be freed, and more can follow.
    for _ in 0..4 {
        remote.set_parts(vec![Block::part()]);
        run(&mut engine, 960, 480);
    }
    assert!(engine.silent());
    remote.note_on(0, 61, 100);
    assert_eq!(run(&mut engine, 480, 480)[479], 0.25);
}

#[test]
fn level_pan_and_mute() {
    let sides = |change: fn(&mut Remote)| {
        let (mut engine, mut remote) = engine(vec![Block::part()], 48_000);
        remote.note_on(0, 60, 100);
        run(&mut engine, 480, 480);
        change(&mut remote);
        let (mut left, mut right) = (vec![0.0; 9600], vec![0.0; 9600]);
        engine.render(&mut left, &mut right);
        assert!(left.windows(2).chain(right.windows(2)).all(|w| (w[1] - w[0]).abs() < 0.01), "it moves smoothly");
        (left[9599], right[9599])
    };
    assert_eq!(sides(|r| assert!(r.level(0, 0.5))), (0.125, 0.125));
    assert_eq!(sides(|r| assert!(r.master_level(0.5))), (0.125, 0.125));
    assert_eq!(sides(|r| assert!(r.mute(0, true))), (0.0, 0.0));
    assert_eq!(sides(|r| assert!(r.panic())), (0.0, 0.0));
    let (left, right) = sides(|r| assert!(r.pan(0, -1.0)));
    assert!((left - 0.25 * 2f32.sqrt()).abs() < 1e-4 && right < 1e-4);
    assert_eq!(sides(|r| assert!(r.level(0, f32::NAN) && r.pan(0, f32::INFINITY) && r.level(200, 0.1))), (0.25, 0.25), "nonsense is put right");
}

#[test]
fn nothing_is_ever_not_a_number_or_over_full_scale() {
    let (mut engine, mut remote) = engine(vec![Part::new(Broken(0)), Part::new(Sine::held())], 48_000);
    remote.level(0, 1e30);
    remote.level(1, 8.0);
    for key in 0..200 {
        remote.note_on(key % 2, key, 127);
    }
    for block in [1, 64, 5000] {
        assert!(run(&mut engine, 20_000, block).iter().all(|s| s.is_finite() && s.abs() <= super::mixer::CEILING));
    }
    // Once the loud ones are gone the limiter lets go, and quiet sound is as it was.
    remote.panic();
    run(&mut engine, 96_000, 480);
    remote.set_parts(vec![Block::part()]);
    remote.note_on(0, 60, 1);
    assert_eq!(run(&mut engine, 4800, 480)[4799], 0.25);
    // Odd songs: nothing in them, nothing but a length, and the ends of every range.
    assert_eq!(render(&SongData::default(), vec![], 48_000).0.len(), 0);
    assert_eq!(render(&SongData { beat: 480, end: 480, ..SongData::default() }, vec![], 48_000).0.len(), 24_000);
    let odd = SongData { tempos: vec![(0, 0), (5, 0)], ..song(vec![note(255, 255, 3, u32::MAX), note(0, 255, u32::MAX, u32::MAX)]) };
    assert!(render(&SongData { beat: 0, ..odd }, three_sines(), 1).0.iter().all(|s| s.is_finite()));
}

#[test]
fn every_order_survives_the_ring_and_a_full_ring_says_so() {
    let controls = [Control::Controller(64, 127), Control::Bend(-8192), Control::Bend(8191), Control::Pressure(9), Control::KeyPressure(60, 3), Control::Program(127)];
    let mut orders = vec![Command::Play, Command::Stop, Command::Seek(u32::MAX), Command::Loop(7, u32::MAX), Command::NoLoop, Command::NoteOn { part: 63, key: 127, velocity: 1, stamp: u64::MAX }, Command::NoteOff { part: 1, key: 2 }];
    orders.extend(controls.map(|control| Command::Control { part: 5, control }));
    orders.extend([Command::Level(3, 0.5), Command::Pan(4, -1.0), Command::Mute(5, true), Command::Mute(5, false), Command::MasterLevel(2.0), Command::Panic, Command::CountIn { part: 63, bar: 12, beat: 11, whole: u64::MAX, each: u32::MAX, first: 1 }]);
    for order in orders {
        assert_eq!(Command::unpack(order.pack()), Some(order));
    }
    assert_eq!(Command::unpack([0, 0, 0]), None);
    let (mut sender, mut receiver) = super::ring::ring(4);
    for i in 0..10 {
        assert_eq!(sender.push([i, i, i]), i < 4);
    }
    assert_eq!((receiver.pop(), receiver.waiting()), (Some([0, 0, 0]), 3));
    // Across two threads, all there and in order.
    let (mut sender, mut receiver) = super::ring::ring(64);
    let sending = std::thread::spawn(move || {
        for i in 0..200_000u64 {
            while !sender.push([i, !i, i * 3]) {
                std::thread::yield_now();
            }
        }
    });
    for i in 0..200_000u64 {
        let got = loop {
            if let Some(got) = receiver.pop() {
                break got;
            }
            std::thread::yield_now();
        };
        assert_eq!(got, [i, !i, i * 3]);
    }
    sending.join().unwrap();
}

#[test]
fn a_measured_key_gives_its_wait_and_the_systems_delay() {
    let (engine, mut remote) = engine(vec![Part::new(Sine::click())], 48_000);
    let blocks = Arc::new(Blocks::default());
    let mut feed = Feed::new(engine, blocks.clone());
    let mut data = vec![0i16; 960];
    assert_eq!(blocks.sizes(), None);
    remote.note_on_measured(0, 84, 100, 1_000_000);
    feed.fill(&mut data, 2, Moment { asked: 8_000_000, delay: 20_000_000, heard: 0 });
    let answer = remote.answer().unwrap();
    assert_eq!((answer.stamp, answer.wait, answer.delay), (1_000_000, 7_000_000, 20_000_000));
    assert_eq!(remote.answer(), None);
    assert!(data.iter().any(|s| s.abs() > 1000) && data.as_chunks::<2>().0.iter().all(|[l, r]| l == r));
    for frames in [480, 480, 480, 480, 441, 512] {
        feed.fill(&mut vec![0f32; frames * 6], 6, Moment::default());
    }
    assert_eq!(blocks.sizes(), Some((441, 512)), "the first few are left out");
    feed.fill(&mut [0u16; 3000], 1, Moment::default());
    assert_eq!(blocks.sizes(), Some((441, 3000)));
}

#[test]
fn it_counts_in_and_says_where_the_song_is_when_its_heard() {
    let (mut engine, mut remote) = engine(vec![Part::new(Sine::held()), Part::new(super::drums::Drums::new())], 48_000);
    remote.set_song(&song(vec![note(0, 60, 480, 480)]));
    remote.set_loop(Some((480, 960)));
    remote.seek(480);
    // Two beats of a hundredth of a second, the first after a thousandth.
    remote.count_in(1, (4, 3), 960, 480, 48);
    let (mut left, mut right) = (vec![0f32; 60_000], vec![0f32; 60_000]);
    let mut told = Vec::new();
    for (i, (l, r)) in left.chunks_mut(600).zip(right.chunks_mut(600)).enumerate() {
        engine.at_moment(Moment { heard: 5_000_000 + i as u64 * 12_500_000, ..Moment::default() });
        engine.render(l, r);
        told.extend(std::iter::from_fn(|| remote.place()));
    }
    assert_eq!(left.iter().position(|s| *s != 0.0).map(|at| (48..60).contains(&at)), Some(true));
    let nanos = |sample: u64| 5_000_000 + sample * 1_000_000_000 / 48_000;
    let jumps: Vec<(u64, f64, Going)> = told.iter().filter(|p| p.jumped).map(|p| (p.heard, p.tick, p.going)).collect();
    // A crotchet at the usual tempo is 24,000 samples.
    let wanted = [(nanos(0), 480.0, Going::CountIn), (nanos(960), 480.0, Going::Playing), (nanos(24_960), 480.0, Going::Playing), (nanos(48_960), 480.0, Going::Playing)];
    assert_eq!(jumps, wanted);
    assert_eq!((told[0].at, told[1].at), (960, 360), "what's left of the count-in");
    assert!(told.len() >= 100 && told.windows(2).all(|w| w[0].heard < w[1].heard));
    remote.stop();
    engine.at_moment(Moment { heard: nanos(60_000), ..Moment::default() });
    engine.render(&mut [0.0; 64], &mut [0.0; 64]);
    assert_eq!(remote.place().map(|p| (p.going, p.jumped)), Some((Going::Stopped, true)));
    // A file that's being written has nobody to tell.
    engine.at_moment(Moment::default());
    remote.play();
    engine.render(&mut [0.0; 64], &mut [0.0; 64]);
    assert_eq!(remote.place(), None);
}

#[test]
fn the_sound_thread_never_allocates_or_frees() {
    assert!(memory_asked(|| drop(std::hint::black_box(vec![1u8]))) >= 2, "the counting works");
    let data = busy_song();
    let (engine, mut remote) = playing(&data, three_sines());
    let mut feed = Feed::new(engine, Arc::new(Blocks::default()));
    let mut out = vec![0f32; 2 * 3000];
    let mut dice = Dice(7);
    for round in 0..600usize {
        // The window's side of it, which may.
        match round % 12 {
            0 => remote.set_song(&data),
            3 => remote.set_parts(three_sines()),
            5 => assert!(remote.seek(dice.roll(4000)) && remote.play()),
            7 => assert!(remote.set_loop((round % 24 == 7).then_some((300, 900)))),
            9 => assert!(remote.stop() && remote.play() && remote.level(1, 0.3) && remote.pan(0, 0.2) && remote.control(0, Control::Bend(50))),
            10 => assert!(remote.count_in(1, (4, 2), 9000, 2000, 100)),
            11 if round % 5 == 0 => assert!(remote.panic()),
            _ => {}
        }
        for _ in 0..dice.roll(60) {
            remote.note_on_measured(dice.roll(3) as u8, dice.roll(128) as u8, 90, 5);
        }
        while remote.answer().is_some() {}
        let frames = 1 + dice.roll(3000) as usize;
        let asked = memory_asked(|| feed.fill(&mut out[..frames * 2], 2, Moment { heard: 1 + round as u64, ..Moment::default() }));
        // Nobody looks at the places half the time, so there's no room for them.
        while round > 300 && remote.place().is_some() {}
        assert_eq!(asked, 0, "in round {round}");
    }
}

#[test]
fn songs_and_instruments_can_be_changed_from_another_thread_while_it_plays() {
    let (mut engine, mut remote) = playing(&busy_song(), three_sines());
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let over = done.clone();
    let window = std::thread::spawn(move || {
        let data = busy_song();
        for i in 0..300 {
            remote.set_song(&data);
            if i % 3 == 0 {
                remote.set_parts(three_sines());
            }
            remote.seek(i * 10);
            remote.play();
            std::thread::yield_now();
        }
        remote.set_song(&song(vec![note(0, 60, 0, 100_000)]));
        remote.set_parts(vec![Block::part()]);
        remote.seek(0);
        remote.play();
        over.store(true, std::sync::atomic::Ordering::Release);
        remote
    });
    while !done.load(std::sync::atomic::Ordering::Acquire) {
        assert!(run(&mut engine, 256, 64).iter().all(|s| s.is_finite()));
    }
    let remote = window.join().unwrap();
    // The last ones given are the ones playing, if not at the very next block.
    for _ in 0..4 {
        run(&mut engine, 960, 480);
        remote.tidy();
    }
    // Long enough for the limiter to come all the way back, if what played before was loud.
    assert_eq!(run(&mut engine, 96_000, 480)[95_999], 0.25);
}
