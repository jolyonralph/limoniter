//! Instruments' programs: what each step does as a note plays, live as well, that they're kept in the file, and that the
//! emulated chips play the same as the tracker does.

use super::super::aaa::{Clock, Writer, pack};
use super::super::aaa_tests::{compare, heard, machine, meant, same_colour};
use super::super::doc::{KEY_OFF, Module, Slot, Step, Target};
use super::super::play::ticks::{self, Sound, Tick};
use super::*;

/// A sample of eight waves, each with more in it than the last, of 256 frames each; and a short knock.
fn song(program: &[Do], steps: &[(usize, usize, Step)]) -> Module {
    let mut m = Module::new(Target::Aaa);
    let waves: Vec<i16> = (0..2_048).map(|n| {
        let (wave, along) = (n / 256, f64::from(n % 256) / 256.0 * std::f64::consts::TAU);
        (0..=wave).map(|h| (along * f64::from(h * 2 + 1)).sin() * 9_000.0 / f64::from(h + 1)).sum::<f64>() as i16
    }).collect();
    let knock: Vec<i16> = (0..3_000).map(|n| ((f64::from(n) / 9.0).sin() * 20_000.0 * (-f64::from(n) / 700.0).exp()) as i16 & !0xFF).collect();
    for (n, data, wide, rate) in [(1, waves, true, 33_488), (2, knock, false, 16_744)] {
        let mut slot = Slot { data, wide, volume: 64, kind: if wide { 16 } else { 0 }, ..Slot::empty() };
        slot.set_rate(rate);
        m.put_slot(n, slot);
    }
    m.instruments[0].program = program.to_vec();
    m.tempo = 150;
    for &(row, track, step) in steps {
        m.patterns[0].steps[row * 8 + track] = step;
    }
    m
}

const NOTE: Step = Step { note: 49, sample: 1, volume: 0, effect: 0, param: 0, period: 0 };

/// The first track's ticks.
fn played(program: &[Do]) -> Vec<Tick> {
    ticks::work_out(&song(program, &[(0, 0, NOTE), (8, 0, Step { note: KEY_OFF, ..Step::default() })]).to_song().unwrap()).ticks
}

fn cents(tick: &Tick) -> i32 {
    ((tick.tracks[0].rate / 33_488.0).log2() * 1_200.0).round() as i32
}

#[test]
fn the_part_that_goes_round_moves_and_turns() {
    let ticks = played(&[Do::Part { start: 256, length: 256 }, Do::Wait(2), Do::Move { by: 130, ticks: 3 }, Do::Wait(20), Do::Move { by: -9_999, ticks: 0 }]);
    assert_eq!(ticks[0].tracks[0].sound, Sound::Struck { sample: 0, offset: 256, part: true });
    let starts: Vec<usize> = ticks[..11].iter().map(|tick| tick.tracks[0].round.unwrap().0).collect();
    assert_eq!(starts, [256, 256, 256, 386, 516, 646, 516, 386, 256, 386, 516]);
    assert!(ticks[1..11].iter().all(|tick| tick.tracks[0].sound == Sound::On));
    // It turns at the sample's ends, and goes past neither.
    assert_eq!([24, 25, 26].map(|n| ticks[n].tracks[0].round.unwrap()), [(1_792, 2_048), (0, 256), (1_792, 2_048)]);
}

#[test]
fn pitch_and_volume_change_as_they_are_told() {
    let ticks = played(&[Do::Note(1_200), Do::Volume(32), Do::Fade { to: 64, ticks: 4 }, Do::Part { start: 0, length: 256 }, Do::Wait(1), Do::Slide(-50), Do::Wait(4), Do::Slide(0), Do::Fixed { note: 37, above: 25 }, Do::Wait(1), Do::Note(0), Do::Vibrato { depth: 100, ticks: 4 }]);
    assert_eq!(ticks[..11].iter().map(cents).collect::<Vec<_>>(), [1_200, 1_200, 1_150, 1_100, 1_050, -1_175, 0, 100, 0, -100, 0]);
    assert_eq!(ticks[..6].iter().map(|tick| (tick.tracks[0].volume * 64.0).round() as i32).collect::<Vec<_>>(), [32, 40, 48, 56, 64, 64]);
    let ticks = played(&[Do::Part { start: 0, length: 256 }, Do::Glide { to: 350, ticks: 4 }, Do::Wait(6), Do::Glide { to: -50, ticks: 2 }, Do::Wait(4), Do::Vibrato { depth: -40, ticks: 4 }]);
    assert_eq!(ticks[..13].iter().map(cents).collect::<Vec<_>>(), [0, 88, 175, 262, 350, 350, 350, 150, -50, -50, -50, -90, -50]);
}

#[test]
fn it_repeats_and_strikes_other_samples_and_hears_the_key_let_go() {
    // The knock three times, the last two after it has fallen silent, and then what's done when the key's let go of.
    let ticks = played(&[Do::LetGo(5), Do::Sample(2), Do::Wait(15), Do::Repeat { to: 1, times: 2 }, Do::Hold(0), Do::Sample(1), Do::Part { start: 0, length: 512 }, Do::Fade { to: 0, ticks: 4 }, Do::Wait(4), Do::Stop]);
    let struck: Vec<(usize, usize)> = ticks.iter().enumerate().filter_map(|(n, tick)| match tick.tracks[0].sound {
        Sound::Struck { sample, .. } => Some((n, sample)),
        _ => None,
    }).collect();
    assert_eq!(struck, [(0, 1), (15, 1), (30, 1), (48, 0)]);
    assert_eq!((ticks[14].tracks[0].sound, ticks[52].tracks[0].sound, ticks[54].tracks[0].sound), (Sound::None, Sound::Off, Sound::None));
    // The other sample has a rate of its own.
    assert_eq!((ticks[0].tracks[0].rate.round(), ticks[48].tracks[0].rate.round()), (16_744.0, 33_488.0));
    assert_eq!((ticks[50].tracks[0].volume * 64.0).round(), 32.0);
    let held = [Do::Part { start: 0, length: 256 }, Do::Hold(0), Do::Volume(20), Do::Wait(5), Do::Volume(10)];
    let ticks = played(&held);
    assert_eq!([47, 48, 52, 53].map(|n| (ticks[n].tracks[0].volume * 64.0).round()), [64.0, 20.0, 20.0, 10.0]);
    // Not longer than it's told.
    let ticks = played(&[Do::Part { start: 0, length: 256 }, Do::Hold(7), Do::Volume(20)]);
    assert_eq!([6, 7].map(|n| (ticks[n].tracks[0].volume * 64.0).round()), [64.0, 20.0]);
    // Without a step for it, letting go ends the note as it always did.
    assert_eq!(played(&[Do::Part { start: 0, length: 256 }])[48].tracks[0].volume, 0.0);
    // One that never waits doesn't stop everything.
    assert_eq!(played(&[Do::Note(1), Do::Repeat { to: 0, times: 0 }]).len(), 384);
    assert_eq!((never_waits(&[Do::Note(1), Do::Repeat { to: 0, times: 0 }]), never_waits(&Ready::Chord.made(100))), (Some(1), None));
}

#[test]
fn steps_that_go_to_others_follow_them() {
    let mut program = vec![Do::LetGo(3), Do::Fade { to: 48, ticks: 12 }, Do::Repeat { to: 5, times: 0 }, Do::Fade { to: 0, ticks: 30 }, Do::Wait(30)];
    insert(&mut program, 1, Do::Note(1));
    assert_eq!((program[0], program[3]), (Do::LetGo(4), Do::Repeat { to: 6, times: 0 }));
    swap(&mut program, 4);
    assert_eq!((program[0], program[5]), (Do::LetGo(5), Do::Fade { to: 0, ticks: 30 }));
    remove(&mut program, 1);
    assert_eq!((program[0], program[2]), (Do::LetGo(4), Do::Repeat { to: 5, times: 0 }));
}

#[test]
fn programs_are_kept_in_the_file_and_only_for_the_aaa() {
    let program = [Do::Sample(2), Do::From(70_000), Do::Part { start: 1, length: 2 }, Do::Loop { start: 3, length: 90_000 }, Do::Move { by: -5, ticks: 6 }, Do::Volume(7), Do::Fade { to: 8, ticks: 900 }, Do::Note(-9), Do::Fixed { note: 10, above: -50 }, Do::Slide(-1_100), Do::Glide { to: 1_200, ticks: 9 }, Do::Hold(20), Do::Vibrato { depth: -12, ticks: 13 }, Do::Wait(14), Do::Repeat { to: 1, times: 15 }, Do::LetGo(3), Do::Stop];
    let m = song(&program, &[(0, 0, NOTE)]);
    let bytes = m.to_bytes();
    let back = Module::open(&bytes, "song.a8m").unwrap().0;
    assert_eq!((&back.instruments, back.to_bytes()), (&m.instruments, bytes.clone()));
    assert_eq!(m.to_song().unwrap().instruments[0].program, program);
    // Cut short anywhere, it's read as far as it goes.
    (bytes.len() - 150..bytes.len()).for_each(|n| _ = Module::open(&bytes[..n], "song.a8m"));
    let other = super::super::convert::convert(&m, Target::Pc(8), &super::super::convert::Convert::default());
    assert!(other.module.instruments[0].program.is_empty() && other.report.iter().any(|line| line.contains("programs")));
}

#[test]
fn a_program_is_a_step_to_undo_and_another_sample_leaves_it() {
    let mut editor = super::super::ops::Editor::new(song(&[], &[]));
    editor.sample = 1;
    editor.set_program(1, &Ready::Chord.made(2_048));
    assert_eq!(editor.module.instruments[0].program.len(), 7);
    editor.undo();
    assert!(editor.module.instruments[0].program.is_empty());
}

#[test]
fn it_plays_live_too() {
    use super::super::sounder::{Plan, Sounder};
    use crate::engine::instrument::Instrument;
    let sounder = |program: &[Do]| {
        let song = song(program, &[]).sounds().unwrap();
        let plan = Plan { instrument: 1, shift: -11, range: (1, 96), smooth: false, cuts: true, pads: None, volumes: vec![64; 2] };
        let mut sounder = Sounder::new(std::sync::Arc::new(song), plan);
        sounder.start(0, 60, 127);
        sounder
    };
    let loud = |sounder: &mut Sounder, ticks: usize| {
        let (mut left, mut right) = (vec![0.0; 800 * ticks], vec![0.0; 800 * ticks]);
        let more = sounder.render(0, &mut left, &mut right);
        (left.iter().fold(0.0f32, |most, v| most.max(v.abs())), more)
    };
    // Struck again after it has been silent.
    let mut echoes = sounder(&[Do::Sample(2), Do::Wait(30), Do::From(0), Do::Volume(32)]);
    let (first, _) = loud(&mut echoes, 20);
    assert_eq!(loud(&mut echoes, 5), (0.0, true));
    let (second, _) = loud(&mut echoes, 25);
    assert!((second / first - 0.5).abs() < 0.1, "{first} {second}");
    assert_eq!(loud(&mut echoes, 30), (0.0, false));
    // It fades when it's let go of, as its program says.
    let mut held = sounder(&[Do::Part { start: 0, length: 256 }, Do::Hold(0), Do::Fade { to: 0, ticks: 10 }, Do::Wait(10), Do::Stop]);
    assert!(loud(&mut held, 50).0 > 0.05);
    held.release(0);
    assert!(loud(&mut held, 5).0 > 0.05);
    loud(&mut held, 8);
    assert_eq!(loud(&mut held, 1), (0.0, false));
}

/// All the ready-made ones and some more, on the chips. Two voices, as the more that sound at once the more a hair's
/// difference in when each began changes what they come to together.
#[test]
fn the_chips_play_programs_as_the_tracker_does() {
    let ready = |ready: Ready| ready.made(2_048);
    let programs = [
        ("sweep", ready(Ready::Sweep)),
        ("chord", [vec![Do::Part { start: 512, length: 256 }], Ready::Chord.made(0)[..6].to_vec(), vec![Do::Repeat { to: 1, times: 0 }]].concat()),
        ("drum", [vec![Do::Sample(2)], ready(Ready::Drum)].concat()),
        ("echoes", [vec![Do::Sample(2)], ready(Ready::Echoes).into_iter().collect()].concat()),
        ("later", vec![Do::Loop { start: 1_536, length: 256 }, Do::Wait(12), Do::Loop { start: 256, length: 512 }, Do::Move { by: 64, ticks: 8 }, Do::Vibrato { depth: 30, ticks: 9 }]),
    ];
    std::thread::scope(|scope| {
        for (name, program) in programs {
            scope.spawn(move || {
                let steps: Vec<(usize, usize, Step)> = (0..64).step_by(8).map(|row| (row, row / 8 % 2, Step { note: 40 + (row / 4) as u8, ..NOTE })).collect();
                let song = song(&program, &steps).to_song().unwrap();
                let packed = pack(&song, Clock::Pal, Writer::Processor).unwrap();
                println!("{name}: at most {} writes, {:.1} on average, {} bytes, {} of samples", packed.most, packed.average, packed.song.len(), packed.samples.len());
                let heard = heard(&mut machine(&format!("program-{name}"), &packed, None, false), 7.0);
                let meant = meant(&song, 6.0);
                let ((_, loud), like) = (compare(name, &heard, &meant), same_colour(name, &heard, &meant));
                assert!(like > 0.95 && (0.9..1.1).contains(&loud), "{name}: {like:.3}, {loud:.3} as loud");
            });
        }
    });
}
