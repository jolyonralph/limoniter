use super::*;
use crate::tracker::doc::{Module, Target};

fn tone(n: usize, rate: f64, hz: f64) -> Vec<i16> {
    (0..n).map(|i| ((std::f64::consts::TAU * hz * i as f64 / rate).sin() * 20_000.0) as i16).collect()
}

fn ins(bits: u8, rate: u32, hz: f64, note: Option<f64>) -> Instrument {
    let data: Vec<i16> = tone(8000, f64::from(rate), hz).into_iter().map(|v| if bits == 8 { (v >> 8) << 8 } else { v }).collect();
    Instrument { name: "Tone".into(), rate, bits, data, note, looped: Some(InsLoop { pingpong: false, start: 1000, end: 5000 }), ..Instrument::default() }
}

/// The pitch a PC slot gives its key (MIDI), for a sound of `cycles` per frame, as the player works it out.
fn pc_pitch(slot: &Slot, rate: f64, cycles_per_frame: f64, key: i32) -> f64 {
    let frames_per_second = 8363.0 * 2f64.powf((f64::from(key) + f64::from(slot.relative) + f64::from(slot.finetune) / 128.0 - 60.0) / 12.0);
    let hz = cycles_per_frame * frames_per_second;
    let _ = rate;
    69.0 + 12.0 * (hz / 440.0).log2()
}

#[test]
fn an_instrument_in_an_xm_slot_plays_each_key_as_its_own_note() {
    // A 440 Hz sound at 44.1 kHz, which the file calls A4 (a little sharp: 69.2).
    let i = ins(16, 44_100, 440.0 * 2f64.powf(0.2 / 12.0), Some(69.2));
    let placed = to_slot(&i, false, Fit::default());
    let s = &placed.slot;
    assert!(s.wide && s.data == i.data, "kept as it is");
    let cycles = 440.0 * 2f64.powf(0.2 / 12.0) / 44_100.0;
    for key in [48, 60, 69, 72] {
        let got = pc_pitch(s, 44_100.0, cycles, key);
        assert!((got - f64::from(key)).abs() < 0.02, "key {key} gave {got}");
    }
    assert!(s.loops(false) && (s.loop_start, s.loop_len) == (1000, 4000));
    assert_eq!(s.name_text(), "Tone");
    // It's a song the player reads.
    let mut m = Module::new(Target::Pc(8));
    m.put_slot(1, s.clone());
    assert!(m.to_song().is_ok());
}

#[test]
fn with_no_note_the_middle_key_plays_the_sound_as_it_was() {
    let i = ins(16, 22_050, 300.0, None);
    let s = to_slot(&i, false, Fit::default()).slot;
    let got = pc_pitch(&s, 22_050.0, 300.0 / 22_050.0, 60);
    assert!((got - (69.0 + 12.0 * (300.0f64 / 440.0).log2())).abs() < 0.02);
}

#[test]
fn a_sound_too_far_from_the_song_rate_is_brought_to_it() {
    let i = ins(16, 192_000, 440.0, Some(21.0));
    let p = to_slot(&i, false, Fit::default());
    assert!(!p.report.is_empty());
    assert!(p.slot.data.len() < i.data.len() / 20);
}

#[test]
fn an_8_bit_instrument_goes_into_a_mod_slot_exactly_and_a_16_bit_one_with_dither() {
    let eight = ins(8, 8287, 200.0, None);
    let p = to_slot(&eight, true, Fit::default());
    assert!(!p.slot.wide);
    assert_eq!(p.slot.data, eight.data, "nothing lost");
    assert_eq!(p.slot.name_text(), "Tone");
    assert!(p.slot.loops(true) && (p.slot.loop_start, p.slot.loop_len) == (1000, 4000));
    let wide = ins(16, 8287, 200.0, None);
    let p = to_slot(&wide, true, Fit::default());
    assert!(p.slot.data.iter().all(|v| v % 256 == 0), "8-bit values");
    assert!(!p.report.is_empty());
    let mut m = Module::new(Target::Amiga(4));
    m.put_slot(1, p.slot);
    assert!(m.to_song().is_ok());
}

#[test]
fn in_a_mod_the_middle_key_plays_the_notes_pitch_by_moving_the_sound() {
    // 440 Hz at 44.1 kHz, called A4: on the middle key (C) it must sound as 440 Hz played 9 semitones down.
    let i = ins(16, 44_100, 440.0, Some(69.0));
    let p = to_slot(&i, true, Fit::default());
    assert!(p.slot.data.len().is_multiple_of(2));
    let hz_in_data = 440.0 * i.data.len() as f64 / (p.slot.data.len() as f64);
    // The data's cycles per frame, played at 8287 frames a second, on the key the note is on.
    let cycles = hz_in_data / 44_100.0 * 1.0;
    let played_on_c = cycles * 8287.0;
    let expected = 440.0 * 2f64.powf((60.0 - 69.0) / 12.0);
    // On C (key 60), the sound is A shifted down to C: 261.63 Hz.
    assert!((played_on_c - expected).abs() / expected < 0.01, "{played_on_c} vs {expected}");
    // Its length is that much longer (a lower pitch is a longer sample).
    assert!(p.slot.data.len() > i.data.len() * 8287 / 44_100);
}

#[test]
fn a_slot_taken_out_remembers_its_module_and_slot_and_comes_back_the_same() {
    let mut s = Slot { volume: 64, pan: 128, ..Slot::empty() };
    s.set_name("Snare");
    s.data = tone(600, 8287.0, 300.0).into_iter().map(|v| (v >> 8) << 8).collect();
    s.set_loop(true, 100, 400);
    let i = from_slot(&s, true, "chords.mod", 7);
    assert_eq!((i.name.as_str(), i.bits, i.rate, i.note), ("Snare", 8, 8287, None));
    assert_eq!((i.source.module.as_str(), i.source.slot, i.source.sample_name.as_str()), ("chords.mod", 7, "Snare"));
    assert_eq!(i.looped, Some(InsLoop { pingpong: false, start: 100, end: 500 }));
    let back = to_slot(&Instrument::from_wav(&i.to_wav(), "x").unwrap(), true, Fit::default()).slot;
    assert_eq!(back.data, s.data);
    assert_eq!((back.loop_start, back.loop_len), (100, 400));
    // A PC sample with a relative note has the note it says.
    let mut pc = Slot { volume: 64, pan: 128, wide: true, kind: 16, relative: -3, finetune: 64, ..Slot::empty() };
    pc.data = tone(600, 8363.0, 300.0);
    let i = from_slot(&pc, false, "x.xm", 2);
    assert!((i.note.unwrap() - 62.5).abs() < 1e-9);
    let again = to_slot(&i, false, Fit::default()).slot;
    assert_eq!((again.relative, again.finetune), (-3, 64));
}
