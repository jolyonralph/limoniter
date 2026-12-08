use super::*;
use crate::midi_file::{read, tests::{file, track, tempo}};

/// A type 0 file of 96 ticks a quarter from (delta, bytes) events.
pub fn midi(events: &[(u32, Vec<u8>)]) -> MidiFile {
    read(&file(0, 96, &[track(events)])).unwrap()
}

fn on(key: u8) -> Vec<u8> {
    vec![0x90, key, 100]
}

fn off(key: u8) -> Vec<u8> {
    vec![0x80, key, 0]
}

fn options(target: Target) -> Options {
    Options { target, rows_per_beat: 4, quantise: 1.0, channels: 0xFFFF }
}

#[test]
fn a_scale_lands_on_rows_four_apart_on_one_track() {
    let keys = [60u8, 62, 64, 65, 67, 69, 71, 72];
    let mut ev = Vec::new();
    for k in keys {
        ev.push((0, on(k)));
        ev.push((96, off(k)));
    }
    let a = arrange(&midi(&ev), &options(Target::Pc8));
    assert_eq!(a.rows_per_beat, 4);
    assert_eq!(a.notes.len(), 8);
    for (i, n) in a.notes.iter().enumerate() {
        assert_eq!((n.row, n.end_row), (i * 4, i * 4 + 4));
        assert_eq!(n.note, keys[i] - 11, "middle C is C-4 (49)");
        assert_eq!(n.track, 0);
    }
    assert_eq!(a.total_rows, 32);
    assert_eq!(a.report.dropped, 0);
}

#[test]
fn a_chord_goes_over_tracks_and_the_inner_voices_go_first() {
    let mut ev = Vec::new();
    for k in [48u8, 52, 55, 60, 64, 67] {
        ev.push((0, on(k)));
    }
    for (i, k) in [48u8, 52, 55, 60, 64, 67].iter().enumerate() {
        ev.push((if i == 0 { 96 } else { 0 }, off(*k)));
    }
    let wide = arrange(&midi(&ev), &options(Target::Pc8));
    let mut tracks: Vec<usize> = wide.notes.iter().map(|n| n.track).collect();
    tracks.sort_unstable();
    assert_eq!(tracks, vec![0, 1, 2, 3, 4, 5]);
    let narrow = arrange(&midi(&ev), &options(Target::Amiga4));
    assert!(narrow.notes.len() <= 4);
    assert!(narrow.notes.iter().all(|n| n.track < 4));
    assert_eq!(narrow.report.dropped + narrow.report.shortened, 2);
    // Bass and melody are kept.
    let kept: Vec<u8> = narrow.notes.iter().map(|n| n.key).collect();
    assert!(kept.contains(&48) && kept.contains(&67), "{kept:?}");
}

#[test]
fn tempo_changes_become_rows_with_beats_a_minute() {
    let a = arrange(&midi(&[(0, tempo(500_000)), (0, on(60)), (384, off(60)), (0, tempo(1_000_000)), (0, on(62)), (96, off(62))]), &options(Target::Pc8));
    assert_eq!(a.tempos, vec![(0, 120.0), (16, 60.0)]);
    assert_eq!(speed_and_tempo_for_test(120.0, 4), (6, 120));
    assert_eq!(speed_and_tempo_for_test(60.0, 4), (6, 60));
    // A tempo no tempo byte reaches goes by the speed too.
    let (s, t) = speed_and_tempo_for_test(400.0, 4);
    assert!((f64::from(s) * 400.0 * 4.0 / 24.0 - f64::from(t)).abs() < 1.0);
}

fn speed_and_tempo_for_test(bpm: f64, rpb: u8) -> (u8, u8) {
    crate::midi_song::speed_and_tempo(bpm, rpb)
}

#[test]
fn the_sustain_pedal_holds_notes() {
    let a = arrange(&midi(&[(0, vec![0xB0, 64, 127]), (0, on(60)), (96, off(60)), (192, vec![0xB0, 64, 0])]), &options(Target::Pc8));
    assert_eq!((a.notes[0].row, a.notes[0].end_row), (0, 12));
    // Without it the note ends at its note off.
    let b = arrange(&midi(&[(0, on(60)), (96, off(60)), (192, vec![0xB0, 64, 0])]), &options(Target::Pc8));
    assert_eq!(b.notes[0].end_row, 4);
}

#[test]
fn a_held_bend_changes_the_note_and_a_moving_one_glides() {
    // A bend of +2 semitones (the default range) before the note, so it begins on the note two up.
    let a = arrange(&midi(&[(0, vec![0xE0, 0x7F, 0x7F]), (0, on(60)), (96, off(60))]), &options(Target::Pc8));
    assert_eq!(a.notes[0].note, 60 - 11 + 2);
    // A bend during the note glides.
    let b = arrange(&midi(&[(0, on(60)), (96, vec![0xE0, 0x7F, 0x7F]), (96, off(60))]), &options(Target::Pc8));
    assert_eq!(b.notes[0].note, 49);
    assert_eq!(b.glides.len(), 1);
    assert_eq!((b.glides[0].row, b.glides[0].note), (4, 51));
}

#[test]
fn channel_ten_is_drums_and_programs_choose_sounds() {
    let a = arrange(&midi(&[(0, vec![0xC1, 40]), (0, vec![0x91, 60, 100]), (0, vec![0x99, 36, 100]), (0, vec![0x99, 38, 100]), (48, vec![0x89, 36, 0])]), &options(Target::Pc8));
    assert!(a.sounds.contains(&Sound::Melodic { bank: 0, program: 40 }));
    assert!(a.sounds.contains(&Sound::Drum { key: 36 }));
    assert!(a.sounds.contains(&Sound::Drum { key: 38 }));
}

#[test]
fn volume_and_expression_scale_the_note() {
    let loud = arrange(&midi(&[(0, on(60)), (96, off(60))]), &options(Target::Pc8));
    let soft = arrange(&midi(&[(0, vec![0xB0, 7, 40]), (0, on(60)), (96, off(60))]), &options(Target::Pc8));
    assert!(soft.notes[0].volume < loud.notes[0].volume / 2, "{} {}", soft.notes[0].volume, loud.notes[0].volume);
}

#[test]
fn a_type_1_file_with_several_tracks_and_a_channel_choice() {
    let t0 = track(&[(0, tempo(500_000)), (0, vec![0xFF, 3, 4, b'T', b'e', b's', b't'])]);
    let t1 = track(&[(0, vec![0x90, 60, 100]), (96, vec![0x80, 60, 0])]);
    let t2 = track(&[(0, vec![0x91, 72, 100]), (96, vec![0x81, 72, 0])]);
    let f = read(&file(1, 96, &[t0, t1, t2])).unwrap();
    let a = arrange(&f, &options(Target::Pc8));
    assert_eq!(a.title, "Test");
    assert_eq!(a.notes.len(), 2);
    assert_ne!(a.notes[0].track, a.notes[1].track);
    let only = arrange(&f, &Options { channels: 0b10, ..options(Target::Pc8) });
    assert_eq!(only.notes.len(), 1);
    assert_eq!(only.report.left_out.len(), 15);
}

#[test]
fn off_grid_notes_make_the_rows_finer_and_quantising_can_be_gentle() {
    // Triplet eighths (32 ticks apart): four rows to a beat can't hold them; twelve can.
    let mut ev = Vec::new();
    for i in 0..6u8 {
        ev.push((if i == 0 { 0 } else { 32 }, on(60 + i)));
    }
    let a = arrange(&midi(&ev), &Options { rows_per_beat: 0, ..options(Target::Pc8) });
    assert!(a.rows_per_beat == 6 || a.rows_per_beat == 12, "{}", a.rows_per_beat);
    // A note a third of a row late: snapped it's on the row, gently it keeps part of the delay.
    let late = midi(&[(8, on(60)), (96, off(60))]);
    let snapped = arrange(&late, &options(Target::Pc8));
    assert_eq!((snapped.notes[0].row, snapped.notes[0].delay), (0, 0.0));
    let gentle = arrange(&late, &Options { quantise: 0.0, ..options(Target::Pc8) });
    assert_eq!(gentle.notes[0].row, 0);
    assert!(gentle.notes[0].delay > 0.2, "{}", gentle.notes[0].delay);
}

#[test]
fn nothing_goes_over_the_track_limit_in_a_dense_file() {
    let mut ev = Vec::new();
    for i in 0..200u32 {
        ev.push((if i % 3 == 0 { 24 } else { 0 }, on(30 + (i % 50) as u8)));
        if i % 2 == 0 {
            ev.push((0, off(30 + ((i + 7) % 50) as u8)));
        }
    }
    for target in Target::ALL {
        let a = arrange(&midi(&ev), &options(target));
        assert!(a.notes.iter().all(|n| n.track < target.tracks()));
        // No two notes on one track overlap.
        for t in 0..target.tracks() {
            let mut on_track: Vec<&Placed> = a.notes.iter().filter(|n| n.track == t).collect();
            on_track.sort_by_key(|n| n.row);
            for w in on_track.windows(2) {
                assert!(w[0].end_row <= w[1].row, "{target:?} track {t}");
            }
        }
    }
}
