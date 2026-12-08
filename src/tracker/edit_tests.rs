use super::convert::{Convert, apply_restored, convert};
use super::doc::*;
use super::ops::{Editor, Field, piano_semitone};
use super::play::Player;
use super::view::{Layout, ScaleMode, fill_scale, scale_for, track_width};
use crate::sample_restore::Restored;
use std::sync::Arc;

fn amiga() -> Editor {
    Editor::new(Module::new(Target::Amiga(4)))
}

/// A square wave of 64 frames, looping, in slot 1.
fn square() -> Slot {
    let mut s = Slot { volume: 64, loop_len: 2, ..Slot::empty() };
    s.data = (0..64).map(|i| if i < 32 { 0x6000 } else { -0x6000 }).map(|v| (v >> 8) << 8).collect();
    s.set_name("square");
    s.set_loop(true, 0, 64);
    s
}

#[test]
fn the_piano_enters_notes_and_the_cursor_steps_down() {
    let mut e = amiga();
    e.sample = 1;
    let (note, sample) = e.piano(piano_semitone('z').unwrap()).unwrap();
    // The octave is ProTracker's 2: C-2 is the 13th note.
    assert_eq!((note, sample), (13, 1));
    assert_eq!(e.module.step(0, 0, 0).note, 13);
    assert_eq!(e.module.step(0, 0, 0).sample, 1);
    assert_eq!(e.row, 1);
    e.step = 2;
    e.piano(piano_semitone('u').unwrap());
    assert_eq!((e.module.step(0, 1, 0).note, e.row), (13 + 23, 3));
    assert_eq!(e.module.note_name(13), "C-2");
    // Not editing: heard, not entered.
    e.edit_mode = false;
    assert!(e.piano(0).is_some());
    assert_eq!(e.module.step(0, 3, 0).note, 0);
    // Notes outside the three octaves aren't made.
    e.edit_mode = true;
    e.octave = 3;
    assert_eq!(e.note_for(12), None);
    assert_eq!(e.note_for(11), Some(36));
}

#[test]
fn undo_and_redo_put_everything_back() {
    let mut e = amiga();
    assert!(!e.is_modified());
    e.piano(0);
    e.type_digit('1');
    assert!(e.is_modified());
    let after = e.module.clone();
    while e.undo() {}
    assert_eq!(e.module, Module::new(Target::Amiga(4)));
    assert!(!e.is_modified());
    while e.redo() {}
    assert_eq!(e.module, after);
    e.mark_saved();
    assert!(!e.is_modified());
    e.undo();
    assert!(e.is_modified());
}

#[test]
fn digits_go_into_the_sample_and_the_effect() {
    let mut e = amiga();
    e.module.slots[11] = square();
    e.goto(0, 0, 0, Field::SampleHigh);
    assert!(e.type_digit('0') && e.type_digit('b'));
    assert_eq!(e.module.step(0, 0, 0).sample, 0x0B);
    assert_eq!(e.field, Field::Effect);
    for c in ['c', '2', '0'] {
        assert!(e.type_digit(c));
    }
    let s = e.module.step(0, 0, 0);
    assert_eq!((s.effect, s.param), (0xC, 0x20));
    // After the last digit it's back on the note, a row down.
    assert_eq!((e.field, e.row), (Field::Note, 1));
    // A sample number past the module's samples isn't made.
    e.goto(0, 2, 0, Field::SampleHigh);
    e.type_digit('f');
    assert!(e.module.step(0, 2, 0).sample <= 31);
}

#[test]
fn rows_blocks_and_transposing() {
    let mut e = amiga();
    e.step = 1;
    for k in ['z', 'x', 'c'] {
        e.piano(piano_semitone(k).unwrap());
    }
    e.goto(0, 0, 0, Field::Note);
    e.insert_row();
    assert_eq!(e.module.step(0, 0, 0).note, 0);
    assert_eq!(e.module.step(0, 1, 0).note, 13);
    e.delete_row();
    assert_eq!(e.module.step(0, 0, 0).note, 13);
    // A block copied and pasted a track along.
    e.mark();
    e.move_rows(2);
    e.copy();
    e.unmark();
    e.goto(0, 0, 1, Field::Note);
    e.paste();
    assert_eq!(e.module.step(0, 2, 1).note, 17);
    e.goto(0, 0, 1, Field::Note);
    e.mark();
    e.move_rows(2);
    e.transpose(12);
    assert_eq!(e.module.step(0, 0, 1).note, 25);
    // Up past B-3 stays where it is.
    e.transpose(12);
    assert_eq!(e.module.step(0, 0, 1).note, 25);
    e.transpose(12);
    assert_eq!(e.module.step(0, 0, 1).note, 25);
    e.cut();
    assert_eq!(e.module.step(0, 0, 1).note, 0);
    e.unmark();
    e.goto(0, 0, 1, Field::Note);
    e.paste();
    assert_eq!(e.module.step(0, 0, 1).note, 25);
}

#[test]
fn the_order_and_the_patterns() {
    let mut e = amiga();
    e.new_pattern();
    assert_eq!((e.module.patterns.len(), e.pattern_number()), (2, 1));
    e.insert_position();
    assert_eq!((e.module.length, e.position), (2, 1));
    e.clone_pattern();
    assert_eq!(e.module.patterns.len(), 3);
    assert_eq!(e.module.order[1], 2);
    e.step_pattern_number(-1);
    assert_eq!(e.module.order[1], 1);
    e.delete_position();
    assert_eq!(e.module.length, 1);
    e.undo();
    assert_eq!(e.module.length, 2);
    // Saved, the patterns are the highest the order names.
    e.step_pattern_number(5);
    let bytes = e.module.to_bytes();
    assert_eq!(bytes.len(), 1084 + 7 * 1024);
}

#[test]
fn a_saved_song_reads_back_as_it_was() {
    let mut e = amiga();
    e.module.slots[0] = square();
    e.module.set_title("tune");
    e.sample = 1;
    e.piano(0);
    e.type_digit('x');
    let bytes = e.module.to_bytes();
    assert_eq!(&bytes[1080..1084], b"M.K.");
    let back = Module::read_mod(&bytes).unwrap();
    assert_eq!(back, e.module);
    assert_eq!(back.title_text(), "tune");
    let song = back.to_song().unwrap();
    assert_eq!(song.channels, 4);
    // An 8-track song is an 8CHN module.
    let eight = Module::new(Target::Amiga(8)).to_bytes();
    assert_eq!(&eight[1080..1084], b"8CHN");
    assert_eq!(Module::read_mod(&eight).unwrap().channels(), 8);
    // And a PC one an .xm that reads back.
    let mut pc = Editor::new(Module::new(Target::Pc(16)));
    pc.load_sample(Slot { wide: true, kind: 16, ..square() });
    pc.piano(0);
    let xm = pc.module.to_bytes();
    let again = Module::read_xm(&xm).unwrap();
    assert_eq!(again.channels(), 16);
    assert_eq!(again, pc.module);
    assert_eq!(again.to_song().unwrap().channels, 16);
}

#[test]
fn loops_and_samples_are_edited_with_undo() {
    let mut e = amiga();
    e.load_sample(square());
    e.set_sample_loop(10, 20);
    let s = e.module.slot(1).unwrap();
    assert_eq!((s.loop_start, s.loop_len), (10, 20));
    e.set_sample_loop(10, 1);
    assert!(!e.module.slot(1).unwrap().loops(true));
    e.set_volume(40);
    e.set_finetune(-3);
    assert_eq!((e.module.slot(1).unwrap().volume, e.module.slot(1).unwrap().finetune), (40, -3));
    e.undo();
    e.undo();
    assert_eq!(e.module.slot(1).unwrap().volume, 64);
    e.set_sample_name("new name");
    assert_eq!(e.module.slot_name(1), "new name");
}

#[test]
fn the_screen_is_laid_out_in_whole_pixels() {
    assert_eq!(scale_for(ScaleMode::Fill, 1000.0, 700.0), 2);
    assert_eq!(scale_for(ScaleMode::Fill, 400.0, 300.0), 1);
    assert_eq!(scale_for(ScaleMode::X3, 400.0, 300.0), 3);
    let caps = Target::Amiga(8).caps();
    let mut layout = Layout::new(400, 300, caps, 0, None);
    assert!(layout.visible < 8 && layout.visible >= 4);
    assert_eq!(layout.rows % 2, 1);
    layout.follow(7);
    assert_eq!(layout.first + layout.visible, 8);
    let wide = Layout::new(700, 300, caps, 0, None);
    assert_eq!(wide.visible, 8);
    assert_eq!(Layout::new(700, 300, caps, 0, Some(4)).visible, 4);
    // A click on the middle row's note in the second track.
    let x = wide.track_x(1) + 6;
    let y = wide.row_y(0) + 2;
    assert_eq!(wide.hit(x, y), Some((0, 1, Field::Note)));
    assert_eq!(wide.hit(wide.field_x(2, Field::ParamLow) + 1, wide.row_y(-2)), Some((-2, 2, Field::ParamLow)));
    assert_eq!(wide.hit(1, y), None);
}

#[test]
fn fill_picks_a_scale_for_the_tab_that_is_never_chunky() {
    let tw = track_width(&Target::Amiga(4).caps());
    // 1080p gets 3x, 720p 2x, 4K 6x; a small tab keeps what fits.
    assert_eq!(fill_scale(1920.0, 1000.0, 4, tw), 3);
    assert_eq!(fill_scale(1280.0, 640.0, 4, tw), 2);
    assert_eq!(fill_scale(3840.0, 2000.0, 4, tw), 6);
    assert_eq!(fill_scale(400.0, 300.0, 4, tw), 1);
    // The window's height still limits it.
    assert_eq!(fill_scale(1920.0, 450.0, 4, tw), 2);
    // Sixteen tracks on 1080p don't fit at 2x: they scroll at 2x rather than shrink to unreadable 1x.
    let tw16 = track_width(&Target::Pc(16).caps());
    assert_eq!(fill_scale(1920.0, 1000.0, 16, tw16), 2);
}

#[test]
fn a_wide_tab_has_a_side_panel_and_every_track() {
    let caps = Target::Amiga(8).caps();
    // 960 by 540 screen pixels (1080p at 2x): eight tracks and room for the sample list and the wave.
    let layout = Layout::new(960, 540, caps, 0, None);
    assert_eq!(layout.visible, 8);
    let side = layout.side().expect("room for a side panel");
    assert!(side.x >= layout.track_x(7) + layout.track_w);
    assert_eq!(side.x + side.w, 960);
    let (list, wave) = (layout.sample_list().unwrap(), layout.side_wave().unwrap());
    assert!(list.y + list.h <= wave.y && wave.y + wave.h <= 540);
    // The text of a wider track sits in its middle, and a click finds it there.
    let x = layout.field_x(3, Field::Note) + 1;
    assert_eq!(layout.hit(x, layout.row_y(0) + 1), Some((0, 3, Field::Note)));
    // No room, no panel: a narrow tab, and one where the tracks scroll.
    assert!(Layout::new(700, 300, caps, 0, None).side().is_none());
    assert!(Layout::new(400, 300, caps, 0, None).side().is_none());
    // Sixteen tracks scroll when they don't fit, with no panel.
    let sixteen = Layout::new(640, 360, Target::Pc(16).caps(), 0, None);
    assert!(sixteen.visible < 16 && sixteen.side().is_none());
    // ...and show all at once, with no scrolling, on a wide enough screen.
    assert_eq!(Layout::new(1500, 600, Target::Pc(16).caps(), 0, None).visible, 16);
}

// ---------- Convert ----------

fn tune() -> Module {
    let mut m = Module::new(Target::Amiga(4));
    m.slots[0] = square();
    for (row, c, note, fx, param) in [(0, 0, 13u8, 0u8, 0u8), (4, 1, 17, 0, 0), (8, 2, 20, 0xC, 0x30), (12, 3, 25, 0, 0), (16, 0, 13, 0xE, 0x93), (24, 1, 0, 0xE, 0xC1)] {
        m.patterns[0].steps[row * 4 + c] = Step { note, sample: u8::from(note > 0), effect: fx, param, ..Step::default() };
    }
    m.patterns[0].steps[28 * 4].effect = 0xF;
    m.patterns[0].steps[28 * 4].param = 4;
    m
}

fn render(song: super::Song, seconds: f64) -> Vec<f32> {
    let mut player = Player::new(Arc::new(song), 48_000);
    let mut out = vec![0.0; (48_000.0 * seconds) as usize * 2];
    player.render(&mut out);
    out
}

fn energy(out: &[f32]) -> (f32, f32) {
    out.as_chunks::<2>().0.iter().fold((0.0, 0.0), |(l, r), f| (l + f[0].abs(), r + f[1].abs()))
}

#[test]
fn an_amiga_song_made_a_pc_one_keeps_its_notes_effects_and_timing() {
    let m = tune();
    let made = convert(&m, Target::Pc(8), &Convert::default());
    let pc = &made.module;
    assert_eq!(pc.channels(), 8);
    // Every note and effect is where it was, in the PC's octaves.
    for r in 0..64 {
        for c in 0..4 {
            let (a, b) = (m.step(0, r, c), pc.step(0, r, c));
            assert_eq!(b.note, if a.note > 0 { a.note + 36 } else { 0 });
            assert_eq!((a.effect, a.param, a.sample), (b.effect, b.param, b.sample));
        }
        for c in 4..8 {
            assert!(Step { volume: 0, ..pc.step(0, r, c) }.is_empty());
        }
    }
    // Played, the two are the same sound (no width, so the panning is the same too).
    let (a, b) = (render(m.to_song().unwrap(), 5.0), render(pc.to_song().unwrap(), 5.0));
    assert_eq!(a.len(), b.len());
    let rises = |o: &[f32]| o.as_chunks::<2>().0.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count();
    let (ra, rb) = (rises(&a), rises(&b));
    assert!(ra > 100 && ra.abs_diff(rb) * 20 <= ra, "the same pitches played: {ra} and {rb}");
    let (ea, eb) = (energy(&a).0 + energy(&a).1, energy(&b).0 + energy(&b).1);
    assert!((ea - eb).abs() / ea < 0.15, "as loud: {ea} and {eb}");
    // The sample is 16-bit now, and says it.
    let slot = pc.slot(1).unwrap();
    assert!(slot.wide && slot.data.len() == 64);
    assert!(made.report.iter().any(|l| l.contains("restored")));
}

#[test]
fn the_amigas_hard_panning_is_made_gentler_by_a_setting() {
    let m = tune();
    let balance = |width: u8| {
        let pc = convert(&m, Target::Pc(8), &Convert { width, ..Convert::default() }).module;
        // Only the first track's note (left on the Amiga): its row alone.
        let mut only = Module::new(Target::Pc(8));
        only.instruments = pc.instruments.clone();
        only.patterns[0].steps[0] = pc.patterns[0].steps[0];
        only.patterns[0].steps[0].volume = pc.patterns[0].steps[0].volume;
        let (l, r) = energy(&render(only.to_song().unwrap(), 1.0));
        (l - r) / (l + r)
    };
    let (hard, gentle, none) = (balance(100), balance(50), balance(0));
    assert!(hard > 0.9, "hard left: {hard}");
    assert!(gentle > 0.1 && gentle < hard, "gentler: {gentle}");
    assert!(none.abs() < 0.05, "the middle: {none}");
}

#[test]
fn restoring_respects_the_shift_and_the_gain_it_is_given() {
    let mut s = Slot { volume: 64, relative: 2, ..Slot::empty() };
    // The loop given back is (start, length), as `sample_restore` gives it.
    apply_restored(&mut s, Restored { data: vec![1, 2, 3, 4], looped: Some((1, 2)), note_shift: -12, gain_db: 6.0 });
    assert!(s.wide);
    assert_eq!((s.relative, s.volume), (-10, 32));
    assert_eq!((s.loop_start, s.loop_len, s.kind & 3), (1, 2, 1));
    assert_eq!(s.data, vec![1, 2, 3, 4]);
    apply_restored(&mut s, Restored { data: vec![1, 2], looped: None, note_shift: 0, gain_db: 0.0 });
    assert_eq!((s.loop_len, s.kind & 3, s.volume), (0, 0, 32));
}

#[test]
fn going_back_down_lists_what_doesnt_fit() {
    let mut pc = Module::new(Target::Pc(16));
    let mut s = Slot { wide: true, kind: 16, volume: 64, ..Slot::empty() };
    s.data = (0..200_000).map(|i| ((i % 100) * 300) as i16 - 15_000).collect();
    pc.put_slot(1, s);
    pc.patterns[0].steps[0] = Step { note: 49, sample: 1, ..Step::default() };
    pc.patterns[0].steps[16] = Step { note: 90, sample: 1, ..Step::default() };
    pc.patterns[0].steps[32] = Step { note: KEY_OFF, effect: 0x10, ..Step::default() };
    pc.patterns[0].steps[8 * 16] = Step { note: 49, sample: 1, ..Step::default() };
    let made = convert(&pc, Target::Amiga(4), &Convert::default());
    let all = made.report.join("\n");
    assert!(all.contains("16 tracks don't fit in 4"), "{all}");
    assert!(all.contains("8-bit"), "{all}");
    assert!(all.contains("128 KB"), "{all}");
    assert!(all.contains("notes are left out"), "{all}");
    assert!(all.contains("no counterpart") || all.contains("effects"), "{all}");
    let m = &made.module;
    assert_eq!(m.channels(), 4);
    assert_eq!(m.slot(1).unwrap().data.len(), 131_070);
    assert_eq!(m.step(0, 0, 0).note, 13);
    // A saved .mod reads back.
    assert!(Module::read_mod(&m.to_bytes()).is_ok());
    // Four tracks to eight and back keeps everything.
    let four = tune();
    let eight = convert(&four, Target::Amiga(8), &Convert::default()).module;
    assert_eq!(&eight.to_bytes()[1080..1084], b"8CHN");
    let back = convert(&eight, Target::Amiga(4), &Convert::default());
    assert_eq!(back.module.patterns, four.patterns);
}

#[test]
fn a_wav_file_makes_a_sample() {
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36u32 + 8).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(8u32.to_le_bytes());
    for v in [0i16, 1000, -1000, 32000] {
        wav.extend(v.to_le_bytes());
    }
    let amiga = super::import::slot_from_file(&wav, "kick.wav", true).unwrap();
    assert_eq!((amiga.data.len(), amiga.name_text().as_str(), amiga.wide), (4, "kick", false));
    assert_eq!(amiga.data[3], 0x7D00);
    let pc = super::import::slot_from_file(&wav, "kick.wav", false).unwrap();
    assert!(pc.wide);
    assert_eq!(pc.data, vec![0, 1000, -1000, 32000]);
    assert!(super::import::slot_from_file(b"nothing", "x.txt", true).is_err());
    let back = super::import::wav_of(&pc, 8363);
    assert_eq!(super::import::read_wav(&back).unwrap(), pc.data);
}

#[test]
fn each_effect_of_a_song_sounds_the_same_after_converting() {
    let rises = |o: &[f32]| o.as_chunks::<2>().0.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() + o.as_chunks::<2>().0.windows(2).filter(|w| w[0][1] <= 0.0 && w[1][1] > 0.0).count();
    let mut bad = Vec::new();
    for (name, note, fx, param) in [("note", 13u8, 0u8, 0u8), ("high note", 25, 0, 0), ("low note", 1, 0, 0), ("volume", 17, 0xC, 0x20), ("retrig", 13, 0xE, 0x93), ("cut", 13, 0xE, 0xC2), ("delay", 13, 0xE, 0xD2), ("arpeggio", 13, 0, 0x37), ("porta up", 13, 1, 0x08), ("porta down", 13, 2, 0x08), ("vibrato", 13, 4, 0x48), ("finetune", 13, 0xE, 0x53), ("offset", 13, 9, 0x01)] {
        let mut m = Module::new(Target::Amiga(4));
        m.slots[0] = square();
        m.patterns[0].steps[0] = Step { note, sample: 1, effect: fx, param, ..Step::default() };
        let pc = convert(&m, Target::Pc(8), &Convert { width: 0, ..Convert::default() }).module;
        let (a, b) = (rises(&render(m.to_song().unwrap(), 1.5)), rises(&render(pc.to_song().unwrap(), 1.5)));
        if a.abs_diff(b) * 40 > a {
            bad.push(format!("{name}: {a} against {b}"));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
