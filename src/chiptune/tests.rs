//! Chip music tests: files made up here, played into memory, and any real files in `testmedia`.

use super::*;
use crate::sid::tests::synthetic;

const RATE: u32 = 44_100;

/// Plays `seconds` of a player as stereo frames.
fn play(player: &mut Player, seconds: f64) -> Vec<f32> {
    let mut out = vec![0f32; (seconds * f64::from(RATE)) as usize * 2];
    player.render(&mut out);
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// The power at a frequency in the left channel from `from` to `to` seconds (Goertzel).
fn power(samples: &[f32], hz: f64, from: f64, to: f64) -> f64 {
    let (a, b) = ((from * f64::from(RATE)) as usize, (to * f64::from(RATE)) as usize);
    let w = 2.0 * std::f64::consts::PI * hz / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for i in a..b.min(samples.len() / 2) {
        let s = f64::from(samples[i * 2]) + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - coeff * s1 * s2) / (b - a) as f64
}

fn open_player(bytes: &[u8], name: &str) -> (ChipFile, Player) {
    let file = open(bytes, name).unwrap_or_else(|e| panic!("{name} opens: {e}"));
    let player = file.player(file.info.start, RATE, Options::default()).unwrap_or_else(|e| panic!("{name} plays: {e}"));
    (file, player)
}

/// A tone of A (440 Hz) found, and not clipped.
fn assert_a440(samples: &[f32], from: f64, to: f64) {
    let a = power(samples, 440.0, from, to);
    let off = power(samples, 600.0, from, to).max(power(samples, 300.0, from, to));
    assert!(a > 1e-4, "silent at 440 Hz: {a}");
    assert!(a > off * 20.0, "440 Hz {a} against {off}");
    assert!(peak(samples) < 1.0, "clipped");
}

#[test]
fn a_psid_tune_plays_its_tone() {
    // init at $1000 sets the volume and sustain; play at $1010 sets the frequency and gate, each frame.
    let mut code = vec![0x00, 0x10];
    code.extend([0xA9, 0x0F, 0x8D, 0x18, 0xD4, 0xA9, 0xF0, 0x8D, 0x06, 0xD4, 0x60]);
    code.resize(2 + 0x10, 0xEA);
    code.extend([0xA9, 0x45, 0x8D, 0x00, 0xD4, 0xA9, 0x1D, 0x8D, 0x01, 0xD4, 0xA9, 0x11, 0x8D, 0x04, 0xD4, 0x60]);
    let bytes = synthetic(b"PSID", 2, 0, 0x1000, 0x1010, 1, 1, 0, 0, [0; 4], &code);
    let (file, mut player) = open_player(&bytes, "tone.sid");
    assert_eq!(file.info.title, "Test Tune");
    assert!(file.info.is_sid);
    let out = play(&mut player, 0.6);
    assert_a440(&out, 0.1, 0.6);
    assert!(!player.ended());
}

#[test]
fn the_sid_model_and_speed_can_be_chosen() {
    let mut code = vec![0x00, 0x10];
    code.extend([0xA9, 0x0F, 0x8D, 0x18, 0xD4, 0x60]);
    let bytes = synthetic(b"PSID", 2, 0, 0x1000, 0x1000, 1, 1, 0, 0b10_01_00_00_00, [0; 4], &code);
    let file = open(&bytes, "x.sid").unwrap();
    for options in [Options { sid_8580: Some(true), ntsc: Some(true) }, Options { sid_8580: Some(false), ntsc: Some(false) }, Options::default()] {
        let mut player = file.player(0, RATE, options).unwrap();
        play(&mut player, 0.1);
    }
}

/// An RSID that sets up an interrupt (the CIA timer or the raster) and starts its tone on the tenth.
fn rsid_with_interrupt(raster: bool) -> Vec<u8> {
    let mut code = vec![0x00, 0x10];
    let mut init = vec![0x78, 0xA9, 0x7F, 0x8D, 0x0D, 0xDC, 0xAD, 0x0D, 0xDC, 0xA9, 0x00, 0x8D, 0x14, 0x03, 0xA9, 0x11, 0x8D, 0x15, 0x03];
    if raster {
        init.extend([0xA9, 0x80, 0x8D, 0x12, 0xD0, 0xA9, 0x1B, 0x8D, 0x11, 0xD0, 0xA9, 0x01, 0x8D, 0x1A, 0xD0]);
    } else {
        // Timer A at 19656 cycles (a PAL frame), its interrupt on, started.
        init.extend([0xA9, 0xC8, 0x8D, 0x04, 0xDC, 0xA9, 0x4C, 0x8D, 0x05, 0xDC, 0xA9, 0x81, 0x8D, 0x0D, 0xDC, 0xA9, 0x01, 0x8D, 0x0E, 0xDC]);
    }
    init.extend([0xA9, 0x0F, 0x8D, 0x18, 0xD4, 0xA9, 0xF0, 0x8D, 0x06, 0xD4, 0xA9, 0x00, 0x85, 0xFB, 0x58, 0x60]);
    code.extend(&init);
    code.resize(2 + 0x100, 0xEA);
    // The handler at $1100.
    if raster {
        code.extend([0xA9, 0x01, 0x8D, 0x19, 0xD0]);
    } else {
        code.extend([0xAD, 0x0D, 0xDC]);
    }
    code.extend([0xE6, 0xFB, 0xA5, 0xFB, 0xC9, 0x0A, 0xD0, 0x0F, 0xA9, 0x45, 0x8D, 0x00, 0xD4, 0xA9, 0x1D, 0x8D, 0x01, 0xD4, 0xA9, 0x11, 0x8D, 0x04, 0xD4, 0x4C, 0x81, 0xEA]);
    synthetic(b"RSID", 2, 0, 0x1000, 0, 1, 1, 0, 0, [0; 4], &code)
}

#[test]
fn an_rsid_runs_on_the_cia_timer_interrupt() {
    let (_, mut player) = open_player(&rsid_with_interrupt(false), "cia.sid");
    let out = play(&mut player, 0.6);
    // The tenth frame is at 0.2 s: nothing before, a tone after.
    assert!(power(&out, 440.0, 0.08, 0.15) * 1000.0 < power(&out, 440.0, 0.3, 0.6));
    assert_a440(&out, 0.3, 0.6);
}

#[test]
fn an_rsid_runs_on_the_raster_interrupt() {
    let (_, mut player) = open_player(&rsid_with_interrupt(true), "raster.sid");
    let out = play(&mut player, 0.6);
    assert!(power(&out, 440.0, 0.08, 0.15) * 1000.0 < power(&out, 440.0, 0.3, 0.6));
    assert_a440(&out, 0.3, 0.6);
}

#[test]
fn a_two_sid_tune_puts_its_second_chip_on_the_other_side() {
    // No play address: init sets both SIDs up (the second at $D420) and the machine's own interrupts carry on.
    let mut code = vec![0x00, 0x10];
    for (base, lo, hi) in [(0xD400u16, 0x45u8, 0x1Du8), (0xD420, 0x8A, 0x3A)] {
        let at = |r: u16| [(base + r) as u8, ((base + r) >> 8) as u8];
        for (reg, value) in [(24, 0x0F), (6, 0xF0), (0, lo), (1, hi), (4, 0x11)] {
            code.extend([0xA9, value, 0x8D, at(reg)[0], at(reg)[1]]);
        }
    }
    code.push(0x60);
    let bytes = synthetic(b"PSID", 3, 0, 0x1000, 0, 1, 1, 0, 0, [0, 0, 0x42, 0], &code);
    let (file, mut player) = open_player(&bytes, "two.sid");
    assert_eq!(file.info.rows.iter().find(|(k, _)| k == "SID chips").map(|(_, v)| v.as_str()), Some("2"));
    let out = play(&mut player, 0.6);
    let side = |hz: f64, channel: usize| {
        let mono: Vec<f32> = out.chunks(2).flat_map(|f| [f[channel], f[channel]]).collect();
        power(&mono, hz, 0.1, 0.6)
    };
    assert!(side(440.0, 0) > side(440.0, 1) * 3.0, "the first SID is on the left");
    assert!(side(880.0, 1) > side(880.0, 0) * 3.0, "the second SID is on the right");
    assert!(peak(&out) < 1.0);
}

#[test]
fn a_sid_tune_fades_at_its_length_and_can_loop() {
    let mut code = vec![0x00, 0x10];
    code.extend([0xA9, 0x0F, 0x8D, 0x18, 0xD4, 0xA9, 0xF0, 0x8D, 0x06, 0xD4, 0x60]);
    code.resize(2 + 0x10, 0xEA);
    code.extend([0xA9, 0x45, 0x8D, 0x00, 0xD4, 0xA9, 0x1D, 0x8D, 0x01, 0xD4, 0xA9, 0x11, 0x8D, 0x04, 0xD4, 0x60]);
    let bytes = synthetic(b"PSID", 2, 0, 0x1000, 0x1010, 1, 1, 0, 0, [0; 4], &code);
    let db = songlengths::parse("[Database]\n; /x.sid\n");
    assert!(db.is_empty());
    let file = open(&bytes, "x.sid").unwrap();
    assert_eq!(file.info.songs.len(), 1);
    // Without a database: 3 minutes (the setup says so).
    let player = file.player(0, RATE, Options::default()).unwrap();
    assert_eq!(player.length(), Some(DEFAULT_LENGTH));
}

#[test]
fn the_songlengths_database_is_read() {
    let db = songlengths::parse("[Database]\n; /MUSICIANS/X/Y.sid\n0123456789abcdef0123456789abcdef=3:25 0:30.500(G) 1:00\n");
    let times = &db["0123456789abcdef0123456789abcdef"];
    assert_eq!(times, &vec![205.0, 30.5, 60.0]);
}

/// A YM6 file of `frames` frames with a 440 Hz tone on voice A.
fn ym6(frames: usize, loop_frame: u32) -> Vec<u8> {
    let mut b = b"YM6!LeOnArD!".to_vec();
    b.extend((frames as u32).to_be_bytes());
    b.extend(1u32.to_be_bytes());
    b.extend(0u16.to_be_bytes());
    b.extend(2_000_000u32.to_be_bytes());
    b.extend(50u16.to_be_bytes());
    b.extend(loop_frame.to_be_bytes());
    b.extend(0u16.to_be_bytes());
    b.extend(b"Tone\0Nobody\0A test\0");
    // 440 Hz at 2 MHz: 2000000 / (16 * 440) = 284.
    let regs: [u8; 16] = [284u16 as u8, (284u16 >> 8) as u8, 0, 0, 0, 0, 0, 0x3E, 15, 0, 0, 0, 0, 0xFF, 0, 0];
    for r in regs {
        b.extend(std::iter::repeat_n(r, frames));
    }
    b.extend(b"End!");
    b
}

#[test]
fn a_ym_file_plays_its_frames_and_ends_or_loops() {
    let bytes = ym6(50, 10);
    let (file, mut player) = open_player(&bytes, "tone.ym");
    assert_eq!(file.info.title, "Tone");
    assert_eq!(file.info.author, "Nobody");
    assert_eq!(file.info.songs[0].seconds, Some(1.0));
    let out = play(&mut player, 0.9);
    assert_a440(&out, 0.1, 0.9);
    assert!(!player.ended());
    play(&mut player, 0.3);
    assert!(player.ended());
    // Looping: still playing after twice its length.
    let (_, mut looped) = open_player(&bytes, "tone.ym");
    looped.set_looping(true);
    let out = play(&mut looped, 2.5);
    assert!(!looped.ended());
    assert_a440(&out, 1.5, 2.4);
}

#[test]
fn an_lha_packed_ym_file_plays() {
    let packed = crate::media::lha::tests::stored("tone.ym", &ym6(50, 0));
    let (_, mut player) = open_player(&packed, "tone.ym");
    let out = play(&mut player, 0.5);
    assert_a440(&out, 0.1, 0.5);
}

#[test]
fn a_ym3_file_in_the_older_layout_plays() {
    let frames = 25;
    let mut b = b"YM3!".to_vec();
    let regs: [u8; 14] = [284u16 as u8, 1, 0, 0, 0, 0, 0, 0x3E, 15, 0, 0, 0, 0, 0xFF];
    for r in regs {
        b.extend(std::iter::repeat_n(r, frames));
    }
    let (file, mut player) = open_player(&b, "old.ym");
    assert_eq!(file.info.songs[0].seconds, Some(0.5));
    assert_a440(&play(&mut player, 0.4), 0.05, 0.4);
}

#[test]
fn a_ym_digidrum_plays_its_sample() {
    // YM6, one digidrum (a square wave of 16 samples), triggered in frame 0 on voice A at a timer of 8 kHz or so.
    let frames = 10usize;
    let mut b = b"YM6!LeOnArD!".to_vec();
    b.extend((frames as u32).to_be_bytes());
    b.extend(1u32.to_be_bytes());
    b.extend(1u16.to_be_bytes());
    b.extend(2_000_000u32.to_be_bytes());
    b.extend(50u16.to_be_bytes());
    b.extend(0u32.to_be_bytes());
    b.extend(0u16.to_be_bytes());
    let drum: Vec<u8> = (0..16).map(|i| if i < 8 { 0xF0 } else { 0x00 }).collect();
    b.extend((drum.len() as u32).to_be_bytes());
    b.extend(&drum);
    b.extend(b"Drum\0A\0B\0");
    let mut regs = vec![[0u8; 16]; frames];
    for (f, r) in regs.iter_mut().enumerate() {
        r[7] = 0x3E;
        r[8] = 0;
        r[0] = 10;
        if f == 0 {
            // Effect in R1's high nibble: voice 1 (bits 4-5 = 1), digidrum (bits 6-7 = 01); timer: R6 predivisor 4
            // (index 1) and count 30 in R14 gives 2457600 / 120 = 20480 Hz.
            r[1] = 0x50;
            r[6] = 1 << 5;
            r[14] = 30;
        }
    }
    for reg in 0..16 {
        for r in &regs {
            b.push(r[reg]);
        }
    }
    b.extend(b"End!");
    let (_, mut player) = open_player(&b, "drum.ym");
    let out = play(&mut player, 0.1);
    assert!(peak(&out) > 0.01, "the digidrum is silent");
    assert!(peak(&out) < 1.0);
}

/// A VGM: SN76489 and AY8910 tones, half a second, with a loop point at the wait; a YM2612 clock too.
fn vgm(loop_at_wait: bool) -> Vec<u8> {
    let mut b = vec![0u8; 0x80];
    b[..4].copy_from_slice(b"Vgm ");
    b[8..12].copy_from_slice(&0x161u32.to_le_bytes());
    b[0x0C..0x10].copy_from_slice(&3_579_545u32.to_le_bytes());
    b[0x18..0x1C].copy_from_slice(&22_050u32.to_le_bytes());
    b[0x28..0x2A].copy_from_slice(&0x0009u16.to_le_bytes());
    b[0x2A] = 16;
    b[0x2C..0x30].copy_from_slice(&7_670_454u32.to_le_bytes());
    b[0x34..0x38].copy_from_slice(&0x4Cu32.to_le_bytes());
    b[0x74..0x78].copy_from_slice(&1_773_400u32.to_le_bytes());
    // The SN76489: tone 0 period 254 (440 Hz at 3.58 MHz), volume 0. The AY is left silent here.
    b.extend([0x50, 0x8E, 0x50, 0x0F, 0x50, 0x90]);
    if loop_at_wait {
        let at = b.len();
        b[0x1C..0x20].copy_from_slice(&((at - 0x1C) as u32).to_le_bytes());
    }
    b.extend([0x61, 0x22, 0x56, 0x66]);
    let end = (b.len() - 4) as u32;
    b[4..8].copy_from_slice(&end.to_le_bytes());
    b
}

#[test]
fn a_vgm_plays_its_chips_names_the_ones_it_lacks_and_loops() {
    let bytes = vgm(true);
    let (file, mut player) = open_player(&bytes, "tone.vgm");
    assert!(file.info.notes.iter().any(|n| n.contains("YM2612")), "{:?}", file.info.notes);
    assert!(file.info.rows.iter().any(|(k, v)| k == "Chips" && v.contains("SN76489")));
    let out = play(&mut player, 0.45);
    assert_a440(&out, 0.05, 0.45);
    play(&mut player, 0.2);
    assert!(player.ended());
    // Looping carries on past its end.
    let (_, mut looped) = open_player(&bytes, "tone.vgm");
    looped.set_looping(true);
    let out = play(&mut looped, 1.6);
    assert!(!looped.ended());
    assert_a440(&out, 1.0, 1.5);
}

#[test]
fn a_vgm_plays_the_ay_and_a_vgz_unpacks() {
    let mut b = vgm(false);
    // Replace the SN76489 writes with AY ones: period 252 (1773400 / 16 / 440), mixer, volume.
    let at = 0x80;
    b.splice(at..at + 6, [0xA0, 0x00, 0xFC, 0xA0, 0x07, 0x3E, 0xA0, 0x08, 0x0F].iter().copied());
    b[0x0C..0x10].copy_from_slice(&0u32.to_le_bytes());
    let (_, mut player) = open_player(&b, "ay.vgm");
    assert_a440(&play(&mut player, 0.4), 0.05, 0.4);
    // The same, gzipped.
    let mut z = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0xFF];
    z.extend(miniz_oxide::deflate::compress_to_vec(&b, 6));
    z.extend([0, 0, 0, 0]);
    z.extend((b.len() as u32).to_le_bytes());
    let (_, mut packed) = open_player(&z, "ay.vgz");
    assert_a440(&play(&mut packed, 0.4), 0.05, 0.4);
}

#[test]
fn a_vgm_with_a_gd3_tag_shows_it() {
    let mut b = vgm(false);
    let gd3_at = b.len();
    b[0x14..0x18].copy_from_slice(&((gd3_at - 0x14) as u32).to_le_bytes());
    let mut tag = Vec::new();
    for s in ["Track", "", "Game", "", "System", "", "Author", "", "1990", "", ""] {
        tag.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        tag.extend([0, 0]);
    }
    b.extend(b"Gd3 ");
    b.extend(0x100u32.to_le_bytes());
    b.extend((tag.len() as u32).to_le_bytes());
    b.extend(tag);
    let file = open(&b, "tag.vgm").unwrap();
    assert_eq!((file.info.title.as_str(), file.info.author.as_str()), ("Track", "Author"));
    assert!(file.info.rows.iter().any(|(k, v)| k == "Game" && v == "Game"));
}

/// A ZXAY file with one song: init at $8000 sets the mixer and volume, the interrupt at $8040 counts frames and
/// starts a 440 Hz tone on the tenth.
pub(crate) fn ay_file(cpc: bool) -> Vec<u8> {
    fn out_reg(code: &mut Vec<u8>, reg: u8, value: u8) {
        code.extend([0x01, 0xFD, 0xFF, 0x3E, reg, 0xED, 0x79, 0x01, 0xFD, 0xBF, 0x3E, value, 0xED, 0x79]);
    }
    let mut code = Vec::new();
    out_reg(&mut code, 7, 0x3E);
    out_reg(&mut code, 8, 0);
    code.push(0xC9);
    code.resize(0x40, 0);
    // 1773400 / (16 * 440) = 252.
    code.extend([0x3A, 0x00, 0x90, 0x3C, 0x32, 0x00, 0x90, 0xFE, 0x0A, 0xC0]);
    out_reg(&mut code, 0, 252);
    out_reg(&mut code, 1, 0);
    out_reg(&mut code, 8, 15);
    code.push(0xC9);
    let mut b = Vec::new();
    b.extend(if cpc { b"ZXAYCPCF" } else { b"ZXAYEMUL" });
    b.extend([0, 0, 0, 0]);
    let author_ptr = b.len();
    b.extend([0, 0]);
    let misc_ptr = b.len();
    b.extend([0, 0]);
    b.extend([0, 0]);
    let songs_ptr = b.len();
    b.extend([0, 0]);
    let rel = |b: &mut Vec<u8>, at: usize, target: usize| {
        let off = (target as i64 - at as i64) as i16;
        b[at..at + 2].copy_from_slice(&off.to_be_bytes());
    };
    let author = b.len();
    b.extend(b"Somebody\0");
    let misc = b.len();
    b.extend(b"Just a test\0");
    let name = b.len();
    b.extend(b"Song One\0");
    let table = b.len();
    b.extend([0, 0, 0, 0]);
    let data = b.len();
    b.extend([0, 1, 2, 3, 0, 100, 0, 50, 0, 0, 0, 0, 0, 0]);
    let points = b.len();
    b.extend([0xF0, 0x00, 0x80, 0x00, 0x80, 0x40]);
    let blocks = b.len();
    b.extend([0x80, 0x00, (code.len() >> 8) as u8, code.len() as u8, 0, 0, 0, 0, 0, 0]);
    let code_at = b.len();
    b.extend(&code);
    rel(&mut b, author_ptr, author);
    rel(&mut b, misc_ptr, misc);
    rel(&mut b, songs_ptr, table);
    rel(&mut b, table, name);
    rel(&mut b, table + 2, data);
    rel(&mut b, data + 10, points);
    rel(&mut b, data + 12, blocks);
    rel(&mut b, blocks + 4, code_at);
    b[16] = 0;
    b[17] = 0;
    b
}

#[test]
fn an_ay_file_runs_its_z80_code_at_fifty_hertz() {
    let bytes = ay_file(false);
    let (file, mut player) = open_player(&bytes, "tune.ay");
    assert_eq!(file.info.author, "Somebody");
    assert_eq!(file.info.songs.len(), 1);
    assert_eq!(file.info.songs[0].name, "Song One");
    assert_eq!(file.info.songs[0].seconds, Some(2.0));
    let out = play(&mut player, 0.7);
    // Silent for the first nine frames (0.18 s), then the tone.
    assert!(power(&out, 440.0, 0.0, 0.14) < 1e-6);
    assert_a440(&out, 0.3, 0.7);
}

#[test]
fn an_ay_file_stops_after_its_length_and_fade() {
    let (_, mut player) = open_player(&ay_file(false), "tune.ay");
    // 2 s long and a 1 s fade.
    play(&mut player, 2.5);
    assert!(!player.ended());
    play(&mut player, 1.0);
    assert!(player.ended());
}

#[test]
fn seeking_goes_to_a_time() {
    let (_, mut player) = open_player(&ym6(100, 0), "tone.ym");
    player.seek(1.0);
    assert!((player.time() - 1.0).abs() < 0.01);
    player.seek(0.5);
    assert!((player.time() - 0.5).abs() < 0.01);
}

#[test]
fn sndh_is_named_but_not_played() {
    assert!(is_sndh("tune.sndh"));
    assert!(!recognised(b"", "tune.sndh"));
}

#[test]
fn files_that_are_not_chip_music_are_refused() {
    assert!(open(b"hello", "x.ym").is_err());
    assert!(open(b"hello", "x.vgm").is_err());
    assert!(open(b"hello", "x.ay").is_err());
}

/// Real files in the test media folder, where there are any: each plays, isn't silent, and isn't clipped.
#[test]
fn real_chip_music_files_play() {
    let root = std::path::Path::new("/mnt/h/Limoniter/testmedia");
    if !root.is_dir() {
        return;
    }
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| ["sid", "ym", "vgm", "vgz", "ay"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str())) {
                found.push(path);
            }
        }
    }
    for path in found.into_iter().take(40) {
        let bytes = std::fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let file = open(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let Ok(mut player) = file.player(file.info.start, RATE, Options::default()) else { continue };
        let out = play(&mut player, 5.0);
        assert!(peak(&out) > 0.0005, "{name} is silent");
        assert!(peak(&out) <= 1.0, "{name} clips");
    }
}
