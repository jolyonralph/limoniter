//! The port checked against ymfm itself: each script below was run through ymfm's C++ (built apart, outside the
//! tree), and its first sounding samples and a hash of every sample written down here. Scripts are "w REG VAL" (hex)
//! register writes through the chip's ports and "s N" for N samples.

use super::*;

const OPL2MIX: &str = "chip 2 w 01 20 w 08 40 w BD C0 w 21 E2 w 41 8A w 61 A5 w 81 3B w E1 01 w 24 61 w 44 05 w 64 C4 w 84 26 w E4 02 w C1 0B w A1 45 w B1 2E w 22 C1 w 42 4F w 62 F3 w 82 F4 w E2 03 w 25 41 w 45 00 w 65 82 w 85 15 w E5 01 w C2 01 w A2 81 w B2 3D w 28 33 w 48 12 w 68 41 w 88 0F w 2B 34 w 4B 00 w 6B 53 w 8B 0F w C3 0E w A3 F0 w B3 26 s 5000 w B1 0E w B3 06 s 3000 w B2 1D s 2000";
const OPL3: &str = "chip 3 w 105 01 w 104 09 w 20 21 w 40 1A w 60 F2 w 80 54 w E0 04 w 23 01 w 43 10 w 63 F3 w 83 45 w E3 05 w 28 02 w 48 20 w 68 E4 w 88 33 w E8 06 w 2B 01 w 4B 00 w 6B F2 w 8B 46 w EB 07 w C0 15 w C3 21 w A0 44 w B0 32 w 120 01 w 140 00 w 160 F4 w 180 55 w 1E0 02 w 123 02 w 143 00 w 163 F4 w 183 55 w 1E3 03 w 126 01 w 146 08 w 166 F4 w 186 55 w 129 01 w 149 00 w 169 F4 w 189 55 w 1C0 A6 w 1C3 50 w 1A0 80 w 1B0 2A w 22 01 w 42 00 w 62 F3 w 82 44 w 25 01 w 45 00 w 65 F3 w 85 44 w C2 E1 w A2 10 w B2 2D s 6000 w B0 12 w 1B0 0A s 3000";
const PIANO: &str = "chip 2 w 01 20 w 20 01 w 40 10 w 60 F0 w 80 77 w A0 98 w 23 01 w 43 00 w 63 F0 w 83 77 w B0 31 s 3000 w B0 11 s 3000";
const RHYTHM: &str = "chip 2 w 01 20 w A6 57 w B6 09 w A7 57 w B7 09 w A8 01 w B8 0A w 30 01 w 50 0A w 70 F7 w 90 47 w 33 01 w 53 00 w 73 F6 w 93 48 w C6 00 w 31 01 w 51 00 w 71 F8 w 91 4C w 34 01 w 54 00 w 74 F7 w 94 37 w 32 05 w 52 00 w 72 F7 w 92 79 w 35 01 w 55 00 w 75 F8 w 95 26 w BD 20 s 200 w BD 3F s 4000 w BD 20 s 1000 w BD 35 s 3000";

/// Runs a script as the C++ harness did: the first 24 sounding samples (with their numbers) and the FNV-1a hash of
/// all four outputs of every sample, as little-endian 32-bit words.
fn run(script: &str) -> (Vec<(usize, [i32; 4])>, u64, usize) {
    let mut words = script.split_whitespace();
    assert_eq!(words.next(), Some("chip"));
    let revision = if words.next() == Some("3") { Revision::Opl3 } else { Revision::Opl2 };
    let mut chip = Opl::new(revision);
    let mut hash: u64 = 1_469_598_103_934_665_603;
    let mut first = Vec::new();
    let mut count = 0;
    while let Some(word) = words.next() {
        let mut hex = || u16::from_str_radix(words.next().unwrap_or("0"), 16).unwrap_or(0);
        match word {
            "w" => {
                let (register, value) = (hex(), hex());
                if register & 0x100 != 0 {
                    chip.write(2, register as u8);
                } else {
                    chip.write(0, register as u8);
                }
                chip.write(1, value as u8);
            }
            _ => {
                let n = words.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                for _ in 0..n {
                    let v = chip.generate();
                    for word in v {
                        for byte in (word as u32).to_le_bytes() {
                            hash ^= u64::from(byte);
                            hash = hash.wrapping_mul(1_099_511_628_211);
                        }
                    }
                    if first.len() < 24 && v.iter().any(|x| *x != 0) {
                        first.push((count, v));
                    }
                    count += 1;
                }
            }
        }
    }
    (first, hash, count)
}

fn check(script: &str, firsts: &[(usize, [i32; 4])], hash: u64, count: usize) {
    let (got, got_hash, got_count) = run(script);
    assert_eq!(got_count, count);
    assert_eq!(&got[..firsts.len()], firsts);
    assert_eq!(got_hash, hash, "{got_hash:016x}");
}

/// The AdLib programmer's guide's first note: a two-operator piano, keyed on and off.
#[test]
fn piano_as_ymfm() {
    check(PIANO, &[(0, [162, 0, 0, 0]), (1, [1292, 0, 0, 0]), (2, [2296, 0, 0, 0]), (3, [3192, 0, 0, 0]), (4, [3752, 0, 0, 0]), (5, [4048, 0, 0, 0])], 0x92f7_2388_6df7_3e49, 6000);
}

/// Waveforms, feedback, additive synthesis, key scaling, deep vibrato and tremolo, and the note-select bit.
#[test]
fn opl2_voices_as_ymfm() {
    check(OPL2MIX, &[(1, [46, 0, 0, 0]), (2, [89, 0, 0, 0]), (3, [123, 0, 0, 0]), (4, [147, 0, 0, 0]), (5, [158, 0, 0, 0]), (6, [1, 0, 0, 0])], 0xf8d1_5b66_94c0_75a3, 10000);
}

/// The five drums of rhythm mode, with the noise and the phase tricks of the hi-hat, snare and cymbal.
#[test]
fn rhythm_as_ymfm() {
    check(RHYTHM, &[(200, [96, 0, 0, 0]), (201, [752, 0, 0, 0]), (202, [-3456, 0, 0, 0]), (203, [574, 0, 0, 0]), (204, [-7728, 0, 0, 0]), (205, [3760, 0, 0, 0])], 0x5882_6706_c81b_7979, 8200);
}

/// The OPL3: four-operator channels in both banks, the eight waveforms, and the four outputs.
#[test]
fn opl3_as_ymfm() {
    check(OPL3, &[(0, [97, 0, 0, 0]), (1, [190, 28, 28, 28]), (2, [291, 164, 164, 164]), (3, [379, 430, 430, 430]), (4, [470, 752, 752, 752]), (5, [555, 1064, 1064, 1064])], 0xea90_e603_d21b_dcd8, 9000);
}

/// The AdLib's detection, as its programming guide gives it: timer 1 at FFh runs out in 80 microseconds and sets
/// bits 7 and 6 of the status, which reads 0 (with the OPL2's bits 1 and 2) before.
#[test]
fn timer_detection() {
    let mut chip = Opl::new(Revision::Opl2);
    chip.write_register(4, 0x60);
    chip.write_register(4, 0x80);
    assert_eq!(chip.read_status() & 0xE0, 0);
    assert_eq!(chip.read_status(), 0x06);
    chip.write_register(2, 0xFF);
    chip.write_register(4, 0x21);
    // 79 microseconds: not yet.
    let tick = |us: f64| (us * OSC_HZ / 1e6) as u64;
    chip.run(tick(79.0), |_, _, _| {});
    assert_eq!(chip.read_status() & 0xE0, 0);
    chip.run(tick(2.0), |_, _, _| {});
    assert_eq!(chip.read_status() & 0xE0, 0xC0);
    chip.write_register(4, 0x60);
    chip.write_register(4, 0x80);
    assert_eq!(chip.read_status() & 0xE0, 0);
    // The OPL3's status has no bits 1 and 2.
    assert_eq!(Opl::new(Revision::Opl3).read_status(), 0);
}

/// Timer 2 counts in 320-microsecond steps, and a masked timer sets nothing.
#[test]
fn timer_2_and_masks() {
    let mut chip = Opl::new(Revision::Opl2);
    chip.write_register(3, 0xFE); // two steps
    chip.write_register(4, 0x02);
    let tick = |us: f64| (us * OSC_HZ / 1e6) as u64;
    chip.run(tick(600.0), |_, _, _| {});
    assert_eq!(chip.read_status() & 0xE0, 0);
    chip.run(tick(50.0), |_, _, _| {});
    assert_eq!(chip.read_status() & 0xE0, 0xA0);
    chip.write_register(4, 0x80);
    chip.write_register(4, 0x42); // timer 1 masked, timer 2 running
    chip.write_register(2, 0xFF);
    chip.write_register(4, 0x43);
    chip.run(tick(100.0), |_, _, _| {});
    assert_eq!(chip.read_status() & 0x40, 0);
}

/// `run` makes a sample every 288 crystal ticks, at 49,716 a second.
#[test]
fn samples_at_the_chips_rate() {
    let mut chip = Opl::new(Revision::Opl2);
    let mut n = 0;
    chip.run(OSC_HZ as u64, |_, _, _| n += 1);
    assert_eq!(n, 49_715);
}
