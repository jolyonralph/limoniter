use super::edit::{CField, ChipEditor};
use super::export::{self, ChipPlayer};
use super::replay::{Replayer, divider};
use super::*;

fn song_with(machine: Machine, cells: &[(usize, usize, Cell)]) -> ChipSong {
    let mut s = ChipSong::new(machine);
    s.patterns[0].rows = 8;
    s.patterns[0].cells = vec![Cell::default(); 8 * machine.tracks()];
    for &(row, track, cell) in cells {
        *s.cell_mut(0, row, track).unwrap() = cell;
    }
    s
}

fn cell(note: u8, instrument: u8, effect: u8, param: u8) -> Cell {
    Cell { note, instrument, volume: 0, effect, param }
}

/// A flat instrument: full volume, plain tone.
fn flat(song: &mut ChipSong) {
    song.instruments = vec![Instrument::new("Flat")];
}

/// A replayer with the chip's registers kept as they stand, and what the last frame wrote.
struct Probe {
    r: Replayer,
    regs: std::collections::HashMap<u16, u8>,
    last: Vec<(u16, u8)>,
}

impl Probe {
    fn new(song: &ChipSong) -> Probe {
        Probe { r: Replayer::new(song), regs: Default::default(), last: Vec::new() }
    }
    fn frame(&mut self) -> &mut Probe {
        self.last = self.r.frame();
        for &(reg, val) in &self.last {
            self.regs.insert(reg, val);
        }
        self
    }
    fn frames(&mut self, n: usize) -> &mut Probe {
        for _ in 0..n {
            self.frame();
        }
        self
    }
    fn reg(&self, reg: u16) -> Option<u8> {
        self.regs.get(&reg).copied()
    }
    fn period(&self, lo: u16) -> Option<u16> {
        Some(u16::from(self.reg(lo)?) | u16::from(self.reg(lo + 1)?) << 8)
    }
    fn wrote(&self, reg: u16) -> Option<u8> {
        value_of(&self.last, reg)
    }
}

fn value_of(writes: &[(u16, u8)], reg: u16) -> Option<u8> {
    writes.iter().rev().find(|w| w.0 == reg).map(|w| w.1)
}

#[test]
fn ay_arpeggio_goes_through_its_notes_a_frame_at_a_time() {
    let mut s = song_with(Machine::Spectrum128, &[(0, 0, cell(49, 1, 0, 0x47))]);
    flat(&mut s);
    let mut p = Probe::new(&s);
    let expect = |semis: i32| divider(Machine::Spectrum128, 0, (49 + semis) * 16);
    assert_eq!(p.frame().period(0), Some(expect(0)));
    // The first frame writes the mixer (tone on A only) and the volume.
    assert_eq!(p.wrote(7), Some(0b0011_1110));
    assert_eq!(p.wrote(8), Some(15));
    assert_eq!(p.frame().period(0), Some(expect(4)));
    assert_eq!(p.frame().period(0), Some(expect(7)));
    assert_eq!(p.frame().period(0), Some(expect(0)));
    assert_eq!(p.frame().period(0), Some(expect(4)));
    // Unchanged registers aren't written again.
    assert!(p.wrote(8).is_none() && p.wrote(7).is_none());
}

#[test]
fn slides_move_the_period_every_tick_but_the_first() {
    let mut s = song_with(Machine::Cpc, &[(0, 1, cell(49, 1, 1, 8))]);
    flat(&mut s);
    let mut p = Probe::new(&s);
    let p0 = p.frame().period(2).unwrap();
    assert_eq!(p0, divider(Machine::Cpc, 0, 49 * 16));
    let p1 = p.frame().period(2).unwrap();
    assert_eq!(p1, divider(Machine::Cpc, 0, 49 * 16 + 8));
    let p2 = p.frame().period(2).unwrap();
    assert!(p2 < p1 && p1 < p0, "sliding up lowers the period");
    assert_eq!(p2, divider(Machine::Cpc, 0, 49 * 16 + 16));
}

#[test]
fn portamento_arrives_and_stops() {
    let mut s = song_with(Machine::Msx, &[(0, 0, cell(49, 1, 0, 0)), (1, 0, cell(51, 0, 3, 16))]);
    flat(&mut s);
    s.speed = 3;
    let mut p = Probe::new(&s);
    p.frames(3);
    assert_eq!(p.period(0), Some(divider(Machine::Msx, 0, 49 * 16)));
    // Two semitones is 32 fine units: two ticks of 16 get there, and it stays.
    p.frames(3);
    assert_eq!(p.period(0), Some(divider(Machine::Msx, 0, 51 * 16)));
    p.frames(4);
    assert_eq!(p.period(0), Some(divider(Machine::Msx, 0, 51 * 16)));
}

#[test]
fn the_hardware_envelope_is_written_when_a_note_starts() {
    let mut s = song_with(Machine::AtariSt, &[(0, 0, cell(37, 6, 0, 0))]);
    s.instruments = ["A", "B", "C", "D", "E", "F"].iter().map(|n| Instrument::new(n)).collect();
    s.instruments[5].envelope = Envelope { on: true, shape: 8, raw: true, value: 0x1234 };
    let mut p = Probe::new(&s);
    p.frame();
    assert_eq!(p.wrote(8), Some(0x10));
    assert_eq!(p.wrote(11), Some(0x34));
    assert_eq!(p.wrote(12), Some(0x12));
    assert_eq!(p.wrote(13), Some(8));
    // Not written again until another note starts.
    assert_eq!(p.frame().wrote(13), None);
    // In notes: the divider shifted down four bits.
    s.instruments[5].envelope = Envelope { on: true, shape: 10, raw: false, value: 0 };
    assert_eq!(Probe::new(&s).frame().period(11), Some(divider(Machine::AtariSt, 0, 37 * 16) >> 4));
}

#[test]
fn the_mix_table_turns_the_noise_on_and_the_volume_table_runs() {
    let mut s = song_with(Machine::Spectrum128, &[(0, 2, cell(40, 1, 0, 0))]);
    s.instruments = vec![Instrument::new("N")];
    s.instruments[0].tables[TableKind::Mix.index()] = Table { values: vec![3, 2], loop_start: 0, loop_end: 0 };
    s.instruments[0].tables[TableKind::Noise.index()] = Table { values: vec![7, 9], loop_start: 0, loop_end: 0 };
    s.instruments[0].tables[TableKind::Volume.index()] = Table { values: vec![15, 8, 4], loop_start: 0, loop_end: 0 };
    let mut p = Probe::new(&s);
    p.frame();
    assert_eq!(p.wrote(7), Some(0b0001_1011), "tone and noise on in C");
    assert_eq!(p.wrote(6), Some(7));
    p.frame();
    assert_eq!(p.wrote(7), Some(0b0001_1111), "tone off, noise on in C");
    assert_eq!(p.wrote(10), Some(8));
    assert_eq!(p.frame().wrote(10), Some(4));
}

#[test]
fn volume_slide_cut_delay_and_speed() {
    let mut s = song_with(Machine::Spectrum128, &[(0, 0, cell(49, 1, 0xA, 0x02)), (1, 0, cell(51, 1, 0xE, 0xC2)), (2, 0, cell(53, 1, 0xE, 0xD2)), (3, 0, cell(0, 0, 0xF, 3))]);
    flat(&mut s);
    s.speed = 4;
    let mut p = Probe::new(&s);
    assert_eq!(p.frame().reg(8), Some(15));
    assert_eq!(p.frame().reg(8), Some(13));
    assert_eq!(p.frame().reg(8), Some(11));
    assert_eq!(p.frame().reg(8), Some(9));
    // The row of the cut: sounding at ticks 0 and 1, silent from tick 2.
    assert_eq!(p.frame().period(0), Some(divider(Machine::Spectrum128, 0, 51 * 16)));
    assert_eq!(p.frame().reg(8), Some(9));
    assert_eq!(p.frame().reg(8), Some(0));
    p.frame();
    // The delayed note arrives on its tick 2, not before.
    assert_eq!(p.frame().reg(8), Some(0));
    assert_eq!(p.frame().period(0), Some(divider(Machine::Spectrum128, 0, 51 * 16)));
    assert_eq!(p.frame().period(0), Some(divider(Machine::Spectrum128, 0, 53 * 16)));
    assert_eq!(p.reg(8), Some(9));
    p.frame();
    p.frame();
    // Fxx changes the frames to a row from then on: the next row is 3 frames.
    assert_eq!(p.r.place(), (0, 3));
    p.frames(2);
    assert_eq!(p.r.place(), (0, 4));
}

#[test]
fn the_song_goes_to_its_restart_and_says_so() {
    let mut s = song_with(Machine::Cpc, &[]);
    s.speed = 2;
    s.patterns[0].rows = 4;
    s.patterns[0].cells.truncate(12);
    let mut r = Replayer::new(&s);
    for _ in 0..7 {
        r.frame();
        assert!(!r.looped);
    }
    r.frame();
    assert!(r.looped);
    assert_eq!(r.place(), (0, 0));
}

#[test]
fn sn76489_writes_latch_bytes_and_the_noise_register() {
    let mut s = song_with(Machine::MasterSystem, &[(0, 0, cell(49, 1, 0, 0)), (0, 3, cell(1, 6, 0, 0))]);
    s.instruments = starter_instruments(Machine::MasterSystem);
    let f = Replayer::new(&s).frame();
    let n = divider(Machine::MasterSystem, 0, 49 * 16);
    assert!(f.contains(&(0, 0x80 | (n & 15) as u8)));
    assert!(f.contains(&(0, (n >> 4) as u8)));
    assert!(f.contains(&(0, 0x90)), "tone 0 at full volume");
    assert!(f.contains(&(0, 0xE4)), "noise: white, fastest rate, as the Hat says");
    assert!(f.contains(&(0, 0xF0)), "the noise voice at full volume");
}

#[test]
fn tia_writes_waveform_divider_and_volume() {
    let mut s = song_with(Machine::Atari2600, &[(0, 1, cell(37, 1, 0, 0))]);
    flat(&mut s);
    let f = Replayer::new(&s).frame();
    assert_eq!(value_of(&f, 1), Some(4));
    assert_eq!(value_of(&f, 3), Some(divider(Machine::Atari2600, 4, 37 * 16) as u8));
    assert_eq!(value_of(&f, 5), Some(15));
    assert_eq!(value_of(&f, 4), Some(0));
}

#[test]
fn the_next_has_nine_tracks_in_three_ays() {
    let mut s = song_with(Machine::Next, &[(0, 0, cell(49, 1, 0, 0)), (0, 4, cell(50, 1, 0, 0)), (0, 8, cell(51, 1, 0, 0))]);
    flat(&mut s);
    let mut p = Probe::new(&s);
    p.frame();
    assert_eq!(p.period(0), Some(divider(Machine::Next, 0, 49 * 16)));
    assert_eq!(p.period(0x102), Some(divider(Machine::Next, 0, 50 * 16)));
    assert_eq!(p.period(0x204), Some(divider(Machine::Next, 0, 51 * 16)));
}

fn busy_song(machine: Machine) -> ChipSong {
    let mut s = ChipSong::new(machine);
    let tracks = machine.tracks();
    for t in 0..tracks {
        let inst = if machine.family() != Family::Tia && t == 3 { 6 } else { 1 + (t % 5) as u8 };
        for row in (0..16).step_by(4) {
            *s.cell_mut(0, row, t).unwrap() = cell(37 + (t as u8 * 3) + (row as u8 / 4) * 2, inst, 0, 0);
        }
    }
    s
}

#[test]
fn every_machine_renders_sound_that_is_not_silent_and_not_clipped() {
    for machine in Machine::ALL {
        let s = busy_song(machine);
        let mut p = ChipPlayer::new(&s, 44100);
        let mut out = vec![0.0f32; 44100 * 2];
        p.render(&mut out);
        let peak = out.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
        assert!(peak > 0.02, "{machine:?} is silent ({peak})");
        assert!(peak <= 1.0, "{machine:?} clips ({peak})");
        assert_eq!(p.replayer.levels().len(), match machine.family() { Family::Ay => machine.tracks(), Family::Sn => 4, Family::Tia => 2 });
    }
}

#[test]
fn rendering_a_song_once_ends_and_is_a_wav() {
    let s = busy_song(Machine::Bbc);
    let out = export::render_song(&s, 22050, 60.0);
    // 64 rows of 6 frames at 50 Hz is 7.68 seconds, and half a second of tail.
    let seconds = out.len() as f64 / 2.0 / 22050.0;
    assert!((8.0..8.4).contains(&seconds), "{seconds}");
    let w = export::wav(&s, 22050);
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(&w[8..12], b"WAVE");
}

#[test]
fn a_note_heard_as_it_is_entered_goes_through_the_same_output() {
    let s = ChipSong::new(Machine::Spectrum128);
    let a = export::audition(&s, 1, 49, 1);
    let mut p = ChipPlayer::new(&a, 44100);
    p.looping = false;
    let mut out = vec![0.0f32; 44100];
    p.render(&mut out);
    assert!(out.iter().any(|&v| v.abs() > 0.02));
    for _ in 0..10 {
        p.render(&mut out);
    }
    assert!(p.ended);
}

#[test]
fn the_song_file_round_trips_for_every_machine() {
    for machine in Machine::ALL {
        let mut s = busy_song(machine);
        s.title = "Tune \u{e9}".into();
        s.restart = 0;
        s.instruments[2].envelope = Envelope { on: true, shape: 10, raw: true, value: -300 };
        s.patterns.push(Pattern::new(32, machine.tracks()));
        s.order = vec![0, 1, 0];
        let bytes = file::write(&s);
        assert_eq!(file::read(&bytes).unwrap(), s, "{machine:?}");
        assert_eq!(file::write(&file::read(&bytes).unwrap()), bytes);
    }
}

#[test]
fn a_damaged_song_file_is_refused() {
    let bytes = file::write(&busy_song(Machine::Cpc));
    assert!(file::read(b"nothing").is_err());
    for cut in [5, 20, bytes.len() - 1] {
        assert!(file::read(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    let mut bad = bytes.clone();
    bad[4] = 77;
    assert!(file::read(&bad).is_err());
}

/// A VGM file read back into register writes with the sample times they came at.
fn read_vgm(b: &[u8]) -> (Vec<(u32, u8, u8, u8)>, u32) {
    assert_eq!(&b[..4], b"Vgm ");
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize, b.len() - 4);
    assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), 0x171);
    let start = 0x34 + u32::from_le_bytes(b[0x34..0x38].try_into().unwrap()) as usize;
    let (mut at, mut t, mut v) = (start, 0u32, Vec::new());
    loop {
        match b[at] {
            0x66 => break,
            0x50 => {
                v.push((t, 0x50, 0, b[at + 1]));
                at += 2;
            }
            0x4F => at += 2,
            0xA0 => {
                v.push((t, 0xA0, b[at + 1], b[at + 2]));
                at += 3;
            }
            0x61 => {
                t += u32::from(u16::from_le_bytes([b[at + 1], b[at + 2]]));
                at += 3;
            }
            0x62 => {
                t += 735;
                at += 1;
            }
            0x63 => {
                t += 882;
                at += 1;
            }
            other => panic!("unexpected command {other:#x}"),
        }
    }
    (v, t)
}

#[test]
fn vgm_for_the_ay_has_its_header_and_the_register_writes() {
    for machine in [Machine::Spectrum128, Machine::AtariSt, Machine::Msx] {
        let s = busy_song(machine);
        let (bytes, notes) = export::vgm(&s).unwrap();
        assert!(notes.is_empty());
        let clock = u32::from_le_bytes(bytes[0x74..0x78].try_into().unwrap());
        assert_eq!(clock, machine.clock());
        assert_eq!(bytes[0x78], if machine == Machine::AtariSt { 0x10 } else if machine == Machine::Msx { 0 } else { 1 });
        assert_eq!(u32::from_le_bytes(bytes[0x0C..0x10].try_into().unwrap()), 0, "no SN76489");
        let (writes, total) = read_vgm(&bytes);
        assert_eq!(total, u32::from_le_bytes(bytes[0x18..0x1C].try_into().unwrap()));
        assert_eq!(total, 64 * 6 * 44100 / u32::from(s.hz));
        // The same writes the replayer makes, frame by frame.
        let frames = export::frames_of(&s, 100_000);
        let direct: usize = frames.iter().map(Vec::len).sum();
        assert_eq!(writes.len(), direct);
        // The GD3 tag holds the chip's name.
        let gd3 = 0x14 + u32::from_le_bytes(bytes[0x14..0x18].try_into().unwrap()) as usize;
        assert_eq!(&bytes[gd3..gd3 + 4], b"Gd3 ");
    }
}

#[test]
fn vgm_played_back_makes_the_sound_the_song_makes() {
    for machine in [Machine::Spectrum128, Machine::MasterSystem, Machine::Bbc] {
        let s = busy_song(machine);
        let (bytes, _) = export::vgm(&s).unwrap();
        let (writes, total) = read_vgm(&bytes);
        let mut chip = machine.make_chip();
        let mut from_vgm = Vec::new();
        let mut done = 0u32;
        let mut i = 0;
        for target in (0..=total).step_by(44100 / s.hz as usize) {
            while i < writes.len() && writes[i].0 < target {
                let (_, cmd, reg, val) = writes[i];
                chip.write(if cmd == 0x50 { 0 } else { u16::from(reg) }, val);
                i += 1;
            }
            let n = (target - done) as usize;
            let mut block = vec![0.0f32; n * 2];
            chip.render(&mut block, 44100);
            from_vgm.extend(block.iter().map(|v| v * export::OUTPUT_GAIN));
            done = target;
        }
        let direct = {
            let mut p = ChipPlayer::new(&s, 44100);
            p.looping = false;
            let mut out = vec![0.0f32; from_vgm.len()];
            p.render(&mut out);
            out
        };
        assert_eq!(direct.len(), from_vgm.len());
        let diff = direct.iter().zip(&from_vgm).fold(0.0f32, |a, (x, y)| a.max((x - y).abs()));
        assert!(diff < 1e-6, "{machine:?} differs by {diff}");
    }
}

#[test]
fn vgm_for_the_sn76489_names_its_feedback_and_shift_width() {
    for (machine, feedback, width) in [(Machine::MasterSystem, 9u16, 16u8), (Machine::GameGear, 9, 16), (Machine::Bbc, 3, 15)] {
        let (bytes, _) = export::vgm(&busy_song(machine)).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[0x0C..0x10].try_into().unwrap()), machine.clock());
        assert_eq!(u16::from_le_bytes([bytes[0x28], bytes[0x29]]), feedback);
        assert_eq!(bytes[0x2A], width);
        assert_eq!(u32::from_le_bytes(bytes[0x74..0x78].try_into().unwrap()), 0, "no AY");
        assert_eq!(u32::from_le_bytes(bytes[0x24..0x28].try_into().unwrap()), 60.max(u32::from(machine.default_hz())).min(if machine == Machine::Bbc { 50 } else { 60 }));
    }
}

#[test]
fn vgm_says_what_it_cannot_hold() {
    let why = export::vgm(&busy_song(Machine::Atari2600)).unwrap_err();
    assert!(why.contains("TIA"));
    let (bytes, notes) = export::vgm(&busy_song(Machine::Next)).unwrap();
    assert_eq!(notes.len(), 1);
    assert!(u32::from_le_bytes(bytes[0x74..0x78].try_into().unwrap()) & 0x4000_0000 != 0);
}

#[test]
fn a_vgm_loop_point_follows_the_restart() {
    let mut s = busy_song(Machine::Cpc);
    s.patterns.push(Pattern::new(8, 3));
    s.order = vec![0, 1];
    s.restart = 1;
    let (bytes, _) = export::vgm(&s).unwrap();
    let loop_at = 0x1C + u32::from_le_bytes(bytes[0x1C..0x20].try_into().unwrap()) as usize;
    assert!(loop_at > 0x100 && loop_at < bytes.len());
    let samples = u32::from_le_bytes(bytes[0x20..0x24].try_into().unwrap());
    assert_eq!(samples, 8 * 6 * 44100 / 50);
}

#[test]
fn the_keys_write_notes_digits_and_undo() {
    let mut e = ChipEditor::new(ChipSong::new(Machine::Spectrum128));
    assert_eq!(e.piano(0), Some((37, 1)));
    assert_eq!(e.song.cell(0, 0, 0).note, 37);
    assert_eq!(e.row, 1);
    e.goto(0, 1, 0, CField::Effect);
    e.type_digit('4');
    e.type_digit('a');
    assert_eq!(e.song.cell(0, 1, 0).effect, 4);
    e.goto(0, 1, 0, CField::ParamHigh);
    e.type_digit('3');
    e.type_digit('c');
    assert_eq!(e.song.cell(0, 1, 0).param, 0x3C);
    e.goto(0, 2, 1, CField::Volume);
    e.type_digit('f');
    assert_eq!(e.song.cell(0, 2, 1).volume, 16);
    e.goto(0, 3, 0, CField::InstrumentLow);
    e.type_digit('7');
    assert_eq!(e.song.cell(0, 3, 0).instrument, 7);
    assert!(e.is_modified());
    while e.undo() {}
    assert_eq!(e.song, ChipSong::new(Machine::Spectrum128));
    assert!(e.redo());
    e.edit_mode = false;
    let before = e.song.clone();
    e.piano(5);
    assert_eq!(e.song, before, "heard, not written");
}

#[test]
fn instrument_tables_are_drawn_and_their_loops_kept() {
    let mut e = ChipEditor::new(ChipSong::new(Machine::Spectrum128));
    e.set_table_step(TableKind::Pitch, 3, 20);
    assert_eq!(e.current_instrument().unwrap().table(TableKind::Pitch).values, vec![0, 0, 0, 20]);
    e.set_table_step(TableKind::Pitch, 1, 500);
    assert_eq!(e.current_instrument().unwrap().table(TableKind::Pitch).values[1], 127);
    e.set_table_loop(TableKind::Pitch, 1, 3);
    let t = e.current_instrument().unwrap().table(TableKind::Pitch).clone();
    assert_eq!((t.next(0), t.next(1), t.next(2), t.next(3)), (1, 2, 1, 3));
    e.set_table_len(TableKind::Pitch, 2);
    let t = e.current_instrument().unwrap().table(TableKind::Pitch);
    assert_eq!((t.loop_start, t.loop_end), (1, 2), "the loop is cut to the table");
}

#[test]
fn a_new_song_has_instruments_for_its_chip_and_plays() {
    for machine in Machine::ALL {
        let s = ChipSong::new(machine);
        assert!(s.instruments.len() >= 6 && s.check().is_ok());
        assert_eq!(s.cell(0, 0, 0), Cell::default());
    }
}
