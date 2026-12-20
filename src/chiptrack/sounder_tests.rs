//! Chip instruments played live against the same notes written in a song.

use super::*;
use crate::chiptrack::Machine;
use crate::chiptrack::export::ChipPlayer;
use crate::engine::tests::memory_asked;

const RATE: u32 = 48_000;

fn plan() -> Plan {
    Plan { instrument: 1, shift: 0, range: (1, MAX_NOTE), smooth: false, cuts: false, pads: None, volumes: Vec::new() }
}

fn live(song: &ChipSong) -> Sounder {
    let mut s = Sounder::new(song, plan());
    s.set_rate(RATE.into());
    s
}

fn hear(s: &mut Sounder, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    for at in (0..frames).step_by(256) {
        let to = (at + 256).min(frames);
        s.echo((&[], &[]), &mut l[at..to], &mut r[at..to]);
    }
    (l, r)
}

/// How many times a second it goes up through its middle.
fn pitch(sound: &[f32]) -> f64 {
    let middle = sound.iter().sum::<f32>() / sound.len() as f32;
    let ups: Vec<usize> = (1..sound.len()).filter(|i| sound[i - 1] < middle && sound[*i] >= middle).collect();
    (ups.len() - 1) as f64 * f64::from(RATE) / (ups[ups.len() - 1] - ups[0]) as f64
}

const MACHINES: [Machine; 5] = [Machine::Spectrum128, Machine::AtariSt, Machine::Next, Machine::MasterSystem, Machine::Atari2600];

#[test]
fn a_key_is_the_pitch_and_loudness_of_the_note_it_writes() {
    for machine in MACHINES {
        for note in [37, 46] {
            let mut song = ChipSong::new(machine);
            *song.cell_mut(0, 0, 0).unwrap() = Cell { note, instrument: 1, volume: touch(127), ..Cell::default() };
            let mut player = ChipPlayer::new(&song, RATE);
            let mut wrote = vec![0.0; 8000 * 2];
            player.render(&mut wrote);
            let wrote: Vec<f32> = wrote.as_chunks::<2>().0.iter().map(|w| w[0] + w[1]).collect();
            let mut s = live(&song);
            s.start(9, note, 127);
            let (l, r) = hear(&mut s, 8000);
            let played: Vec<f32> = l.iter().zip(&r).map(|(l, r)| l + r).collect();
            let (a, b) = (pitch(&wrote[1000..]), pitch(&played[1000..]));
            assert!((a / b - 1.0).abs() < 0.002, "{machine:?} {note}: {a} {b}");
            let loud = |s: &[f32]| (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
            assert!((loud(&wrote) / loud(&played) - 1.0).abs() < 0.05, "{machine:?} {} {}", loud(&wrote), loud(&played));
        }
    }
}

#[test]
fn a_chip_has_only_so_many_notes_and_the_oldest_gives_way() {
    let mut s = live(&ChipSong::new(Machine::Spectrum128));
    for (place, key) in [(0, 40), (1, 44), (2, 47)] {
        s.start(place, key, 100);
    }
    let on = |s: &mut Sounder| (0..5).filter(|p| s.render(*p, &mut [], &mut [])).collect::<Vec<_>>();
    assert_eq!(on(&mut s), [0, 1, 2]);
    s.start(3, 50, 100);
    assert_eq!(on(&mut s), [1, 2, 3]);
    s.release(2);
    s.start(4, 52, 100);
    assert_eq!(on(&mut s), [1, 3, 4]);
    for place in 0..5 {
        s.release(place);
    }
    let (l, r) = hear(&mut s, 48_000);
    assert!(l[40_000..].iter().chain(&r[40_000..]).all(|v| v.abs() < 0.01), "silent when it's all let go");
    assert!(!s.echo((&[], &[]), &mut [0.0; 64], &mut [0.0; 64]), "and costs nothing then");
}

#[test]
fn the_sound_thread_never_allocates() {
    for machine in MACHINES {
        let mut s = live(&ChipSong::new(machine));
        let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
        let asked = memory_asked(|| {
            for round in 0..600usize {
                s.control(Control::Setting(0, (round % 5 + 1) as f32));
                s.start(round % 7, 20 + (round % 60) as u8, 90);
                s.release((round + 3) % 7);
                s.echo((&[], &[]), &mut l, &mut r);
            }
        });
        assert_eq!(asked, 0, "{machine:?}");
    }
}
