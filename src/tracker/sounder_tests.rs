//! Notes played live against the same notes written in a song and played by the player.

use super::*;
use crate::engine::tests::memory_asked;
use crate::tracker::doc::{Instr, KEY_OFF, Module, Slot, Step, Target};
use crate::tracker::play::Player;

const RATE: u32 = 48_000;

/// A made-up sound: a falling one with some tone to it, whole numbers of cycles in its loop.
fn sample(looped: bool, amiga: bool) -> Slot {
    let data: Vec<i16> = (0..4096).map(|i| ((f64::from(i) * std::f64::consts::TAU / 64.0).sin() * 20_000.0 + f64::from(i % 64) * 100.0) as i16 & !255).collect();
    let mut slot = Slot { data, volume: 48, wide: false, ..Slot::empty() };
    if amiga {
        slot.loop_len = 2;
    }
    if looped {
        slot.set_loop(amiga, 2048, 1024);
    }
    slot
}

fn module(target: Target, slot: Slot) -> Module {
    let mut m = Module::new(target);
    if target.is_amiga() {
        m.slots[2] = slot;
    } else {
        m.instruments[2] = Instr::with_sample(slot);
    }
    m
}

fn plan(m: &Module) -> Plan {
    let up = if m.target.is_amiga() { 36 } else { 0 };
    Plan { instrument: 3, shift: 0, range: (1 + up, m.target.caps().max_note + up), smooth: false, cuts: false, pads: None, volumes: m.volumes() }
}

fn live(m: &Module) -> Sounder {
    let mut sounder = Sounder::new(Arc::new(m.sounds().unwrap()), plan(m));
    sounder.set_rate(RATE.into());
    sounder
}

fn hear(sounder: &mut Sounder, place: usize, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    for at in (0..frames).step_by(256) {
        let to = (at + 256).min(frames);
        sounder.render(place, &mut l[at..to], &mut r[at..to]);
    }
    (l, r)
}

fn played(m: &Module, frames: usize) -> Vec<f32> {
    let mut player = Player::new(Arc::new(m.to_song().unwrap()), RATE);
    let mut out = vec![0.0; frames * 2];
    player.render(&mut out);
    out
}

#[test]
fn a_key_sounds_as_the_note_it_writes_will() {
    for (target, notes) in [(Target::Amiga(4), [1u8, 13, 22, 36]), (Target::Pc(8), [25, 49, 58, 80])] {
        for looped in [false, true] {
            for finetune in [0i8, 5, -3] {
                for note in notes {
                    let mut slot = sample(looped, target.is_amiga());
                    slot.finetune = finetune;
                    let mut m = module(target, slot);
                    m.patterns[0].steps[0] = Step { note, sample: 3, ..Step::default() };
                    let wrote = played(&m, 20_000);
                    let mut s = live(&m);
                    s.start(5, note + if target.is_amiga() { 36 } else { 0 }, 127);
                    let (l, r) = hear(&mut s, 5, 20_000);
                    // The song's first Amiga track is on the left, and the key in the middle: as loud there but for a
                    // rounding, as the middle's 128 in 255.
                    let share = if target.is_amiga() { 255.0 / 254.0 } else { 1.0 };
                    let worst = wrote.as_chunks::<2>().0.iter().zip(&l).map(|(w, l)| (w[0] - l * share).abs()).fold(0.0, f32::max);
                    let loudest = r.iter().fold(0.0f32, |a, s| a.max(s.abs()));
                    assert!(loudest > 0.05, "{target:?} note {note} is heard");
                    assert!(worst < 2e-4, "{target:?} note {note} looped {looped} finetune {finetune}: {worst}");
                }
            }
        }
    }
}

/// An instrument with an envelope that holds at its second point and then falls, and a fade.
fn with_envelope() -> Instr {
    let mut i = Instr::with_sample(sample(true, false));
    for (at, (tick, value)) in [(0u16, 64u16), (6, 40), (40, 0)].into_iter().enumerate() {
        i.header[129 + at * 4..131 + at * 4].copy_from_slice(&tick.to_le_bytes());
        i.header[131 + at * 4..133 + at * 4].copy_from_slice(&value.to_le_bytes());
    }
    (i.header[225], i.header[227], i.header[233]) = (3, 1, 3);
    i.header[239..241].copy_from_slice(&512u16.to_le_bytes());
    i
}

#[test]
fn letting_go_plays_the_envelope_out_as_a_note_off_does() {
    let mut m = Module::new(Target::Pc(8));
    m.instruments[2] = with_envelope();
    m.patterns[0].steps[0] = Step { note: 49, sample: 3, ..Step::default() };
    // Row 4 is 24 ticks of 960 samples in.
    m.patterns[0].steps[4 * 8] = Step { note: KEY_OFF, ..Step::default() };
    let (off, all) = (24 * 960, 100 * 960);
    let wrote = played(&m, all);
    let mut s = live(&m);
    s.start(0, 49, 127);
    let (mut l, _) = hear(&mut s, 0, off);
    s.release(0);
    l.extend(hear(&mut s, 0, all - off).0);
    let worst = wrote.as_chunks::<2>().0.iter().zip(&l).map(|(w, l)| (w[0] - l).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-4, "{worst}");
    assert!(l[off - 400..off].iter().any(|s| s.abs() > 0.03), "held till it's let go");
    assert!(l[all - 960..].iter().all(|s| s.abs() < 1e-4), "and then over");
    assert!(!s.render(0, &mut [0.0; 64], &mut [0.0; 64]), "and its place is free");
}

#[test]
fn a_note_with_no_envelope_stops_if_it_loops_and_plays_out_if_it_doesnt() {
    for target in [Target::Amiga(4), Target::Pc(8)] {
        for (looped, cuts) in [(true, false), (false, false), (false, true)] {
            let m = module(target, sample(looped, target.is_amiga()));
            let mut s = live(&m);
            s.control(Control::Setting(CUTS, u8::from(cuts).into()));
            s.start(1, 49, 127);
            hear(&mut s, 1, 2000);
            s.release(1);
            hear(&mut s, 1, 600);
            let goes_on = s.render(1, &mut [0.0; 256], &mut [0.0; 256]);
            assert_eq!(goes_on, !looped && (!cuts || target.is_amiga()), "{target:?} {looped} {cuts}");
        }
    }
}

#[test]
fn touch_goes_by_its_square_and_several_notes_sound_at_once() {
    assert_eq!([touch(64, 127), touch(64, 90), touch(64, 1), touch(0, 127), touch(40, 64)], [64, 32, 1, 0, 10]);
    let m = module(Target::Pc(8), sample(true, false));
    let mut s = live(&m);
    let loud = |s: &mut Sounder, place, velocity| {
        s.start(place, 49, velocity);
        hear(s, place, 2000).0.iter().fold(0.0f32, |a, v| a.max(v.abs()))
    };
    let (hard, soft) = (loud(&mut s, 0, 127), loud(&mut s, 1, 64));
    assert!((soft / hard - 12.0 / 48.0).abs() < 0.01, "{soft} {hard}");
    for (place, key) in [(2, 49), (3, 53), (4, 56)] {
        s.start(place, key, 100);
    }
    assert!((0..5).all(|place| s.render(place, &mut [0.0; 256], &mut [0.0; 256])));
}

#[test]
fn what_changes_is_told_to_the_engine_and_comes_to_the_same() {
    let m = module(Target::Pc(8), sample(true, false));
    let told = Plan { pads: Some(Box::new([(0, 49); PADS])), ..plan(&m) };
    let mut want = Plan { instrument: 1, shift: -12, smooth: true, cuts: true, volumes: vec![17], ..told.clone() };
    want.pads.as_mut().unwrap()[40] = (200, 96);
    let mut now = told.clone();
    for change in want.changes(&told) {
        now.obey(change);
    }
    assert_eq!(now, want);
    assert!(want.changes(&now).is_empty());
}

#[test]
fn volumes_are_in_the_order_the_song_has_its_samples() {
    let mut m = Module::new(Target::Pc(8));
    m.instruments[0] = Instr::with_sample(Slot { volume: 11, ..sample(true, false) });
    let mut two = Instr::with_sample(Slot { volume: 22, ..sample(true, false) });
    two.samples.push(Slot { volume: 33, ..sample(false, false) });
    // Its upper keys play the second.
    (two.header[27], two.header[33 + 60]) = (2, 1);
    m.instruments[4] = two;
    let song = m.sounds().unwrap();
    assert_eq!(m.volumes(), song.samples.iter().map(|s| s.volume).collect::<Vec<_>>());
    assert_eq!((m.instruments[4].sample_for(60), m.instruments[4].sample_for(61)), (0, 1));
}

#[test]
fn the_sound_thread_never_allocates() {
    let mut m = module(Target::Pc(8), sample(true, false));
    m.instruments[0] = with_envelope();
    let mut s = live(&m);
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
    let asked = memory_asked(|| {
        for round in 0..400usize {
            s.start(round % 20, 20 + (round % 70) as u8, 90);
            s.control(Control::Setting(INSTRUMENT, if round % 3 == 0 { 1.0 } else { 3.0 }));
            s.control(Control::Bend(round as i16));
            s.release((round + 7) % 20);
            for place in 0..20 {
                s.render(place, &mut l, &mut r);
            }
        }
    });
    assert_eq!(asked, 0);
}
