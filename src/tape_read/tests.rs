use super::*;
use crate::media::tape_sound;

/// Samples of a tape sound (8 bit, 44100 Hz) as floats.
fn samples_of(wav: &[u8]) -> Vec<f32> {
    wav[44..].iter().map(|b| (f32::from(*b) - 128.0) / 128.0).collect()
}

/// A small, repeatable noise.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0
    }

    /// Roughly Gaussian, with this spread.
    fn gauss(&mut self, sigma: f32) -> f32 {
        (0..4).map(|_| self.next()).sum::<f32>() * 0.866 * sigma
    }
}

/// What a worn, slow or noisy recording does to a tape's sound.
#[derive(Clone, Copy, Default)]
struct Wear {
    noise: f32,
    fade: bool,
    /// The deck's speed as a share of the right one (0 for exact).
    speed: f64,
    wow: f64,
    invert: bool,
    /// The recording's rate, and whether it's quantised to 8 bits.
    rate: u32,
}

/// The sound with the wear on it, and its rate.
fn worn(samples: &[f32], wear: Wear) -> (Vec<f32>, u32) {
    let rate_in = 44_100.0;
    let rate = if wear.rate == 0 { 44_100 } else { wear.rate };
    let speed = if wear.speed == 0.0 { 1.0 } else { wear.speed };
    let n_out = (samples.len() as f64 / speed * f64::from(rate) / rate_in) as usize;
    let mut out = Vec::with_capacity(n_out);
    let mut noise = Noise(7);
    let mut pos = 0.0f64;
    for j in 0..n_out {
        let t = j as f64 / f64::from(rate);
        let local = speed * (1.0 + wear.wow * (2.0 * std::f64::consts::PI * 0.7 * t).sin());
        pos += local * rate_in / f64::from(rate);
        let i = pos as usize;
        if i + 1 >= samples.len() {
            break;
        }
        // Where the rate drops, the samples are averaged over what they cover.
        let width = (rate_in / f64::from(rate)).max(1.0) as usize;
        let mut v = 0.0;
        for k in 0..width {
            v += samples[(i + k).min(samples.len() - 1)];
        }
        v /= width as f32;
        let fade = if wear.fade { 1.0 - 0.75 * (j as f32 / n_out as f32) } else { 1.0 };
        let mut x = v * fade * 0.8 + noise.gauss(wear.noise);
        if wear.invert {
            x = -x;
        }
        if wear.rate != 0 {
            x = ((x * 127.0).round() / 127.0).clamp(-1.0, 1.0);
        }
        out.push(x);
    }
    (out, rate)
}

fn tape_read(bytes: &[u8], name: &str, wear: Wear) -> (Reading, Edges) {
    let made = tape_sound::make(bytes, name).unwrap();
    let (samples, rate) = worn(&samples_of(&made.signal.wav()), wear);
    let options = Options::default();
    let e = edges(&samples, rate, &options);
    (read(&e, &options), e)
}

fn wears() -> Vec<(&'static str, Wear)> {
    vec![
        ("clean", Wear::default()),
        ("noisy", Wear { noise: 0.06, ..Wear::default() }),
        ("fading", Wear { fade: true, ..Wear::default() }),
        ("two percent slow", Wear { speed: 0.98, ..Wear::default() }),
        ("two percent fast", Wear { speed: 1.02, ..Wear::default() }),
        ("wow", Wear { wow: 0.015, ..Wear::default() }),
        ("inverted", Wear { invert: true, ..Wear::default() }),
        ("22 kHz 8 bit", Wear { rate: 22_050, ..Wear::default() }),
        ("everything", Wear { noise: 0.04, fade: true, speed: 0.985, wow: 0.01, invert: true, rate: 22_050 }),
    ]
}

fn tap_of(blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut tap = Vec::new();
    for block in blocks {
        tap.extend_from_slice(&(block.len() as u16).to_le_bytes());
        tap.extend_from_slice(block);
    }
    tap
}

fn with_checksum(mut block: Vec<u8>) -> Vec<u8> {
    let sum = block.iter().fold(0u8, |a, b| a ^ b);
    block.push(sum);
    block
}

fn spectrum_tap() -> Vec<u8> {
    let mut header = vec![0u8, 3];
    header.extend(b"CODE      ");
    header.extend([200, 0, 0, 0x80, 0, 0]);
    let data: Vec<u8> = std::iter::once(0xFF).chain((0..200u32).map(|i| (i * 7 % 251) as u8)).collect();
    let mut header2 = vec![0u8, 0];
    header2.extend(b"SECOND    ");
    header2.extend([40, 0, 10, 0, 40, 0]);
    let data2: Vec<u8> = std::iter::once(0xFF).chain((0..40u32).map(|i| (i * 13 % 256) as u8)).collect();
    tap_of(&[with_checksum(header), with_checksum(data), with_checksum(header2), with_checksum(data2)])
}

#[test]
fn spectrum_tapes_read_back_the_same_blocks_however_they_were_worn() {
    let tap = spectrum_tap();
    for (what, wear) in wears() {
        let (reading, _) = tape_read(&tap, "game.tap", wear);
        assert_eq!(reading.machine, Machine::Spectrum, "{what}");
        assert_eq!(reading.good(), 4, "{what}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
        assert_eq!(images::tap(&reading), tap, "{what}");
    }
}

#[test]
fn a_spectrum_tzx_has_standard_blocks_where_the_speed_is_near_and_turbo_blocks_where_it_is_not() {
    let tap = spectrum_tap();
    let (reading, e) = tape_read(&tap, "game.tap", Wear { speed: 0.98, ..Wear::default() });
    let img = image(&reading, &e).unwrap();
    assert_eq!(img.ending, "tzx");
    assert!(img.bytes.starts_with(b"ZXTape!\x1A"));
    // A TZX is made into sound and read again: the same blocks.
    let again = tape_sound::make(&img.bytes, "x.tzx").unwrap();
    let (samples, rate) = worn(&samples_of(&again.signal.wav()), Wear::default());
    let options = Options::default();
    let back = read(&edges(&samples, rate, &options), &options);
    assert_eq!(images::tap(&back), tap);
    // Far from the right speed: the timings are measured and kept.
    let (reading, e) = tape_read(&tap, "game.tap", Wear { speed: 0.85, ..Wear::default() });
    assert_eq!(reading.good(), 4);
    let img = image(&reading, &e).unwrap();
    assert!(img.bytes.windows(1).any(|b| b[0] == 0x11));
    assert!(reading.blocks.iter().all(|b| b.speed > 1.1), "{:?}", reading.blocks.iter().map(|b| b.speed).collect::<Vec<_>>());
}

#[test]
fn a_damaged_stretch_gives_a_bad_block_that_is_said_and_kept() {
    let tap = spectrum_tap();
    let made = tape_sound::make(&tap, "game.tap").unwrap();
    let mut samples = samples_of(&made.signal.wav());
    // A dropout in the second block's data: the first header is 1.5 s long, so go to the sound of the data.
    let clean_reading = {
        let options = Options::default();
        read(&edges(&samples, 44_100, &options), &options)
    };
    let data = &clean_reading.blocks[1];
    let middle = ((data.end - 0.6) * 44_100.0) as usize;
    for s in &mut samples[middle..middle + 900] {
        *s = 0.0;
    }
    let options = Options::default();
    let reading = read(&edges(&samples, 44_100, &options), &options);
    assert_eq!(reading.real().count(), 4);
    assert_eq!(reading.bad(), 1);
    assert!(!reading.blocks[1].good && !reading.blocks[1].problem.is_empty());
    assert!(reading.summary().contains('1'), "{}", reading.summary());
    // The bad block is in the TZX as it sounded, so nothing is lost.
    let e = edges(&samples, 44_100, &options);
    let tzx = image(&reading, &e).unwrap().bytes;
    assert!(tzx.contains(&0x18));
}

fn prg() -> Vec<u8> {
    let mut prg = vec![0x01, 0x08];
    prg.extend((0..300u32).map(|i| (i * 11 % 253) as u8));
    prg
}

#[test]
fn commodore_programs_read_back_equal() {
    let prg = prg();
    for (what, wear) in wears() {
        let (reading, _) = tape_read(&prg, "game.prg", wear);
        assert_eq!(reading.machine, Machine::Commodore, "{what}");
        assert_eq!(reading.good(), 2, "{what}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
        let found = files(&reading);
        assert_eq!(found.len(), 1, "{what}");
        assert_eq!(found[0].bytes, prg, "{what}");
        assert!(found[0].name.to_lowercase().starts_with("game"));
    }
}

#[test]
fn a_commodore_block_with_one_bad_copy_is_good_and_with_both_bad_is_bad() {
    let prg = prg();
    let made = tape_sound::make(&prg, "game.prg").unwrap();
    let samples = samples_of(&made.signal.wav());
    let options = Options::default();
    let clean = read(&edges(&samples, 44_100, &options), &options);
    let data = clean.blocks[1].clone();
    // The first copy of the data block is the first half of it.
    let third = ((data.start + 3.7) * 44_100.0) as usize;
    let mut one = samples.clone();
    for s in &mut one[third..third + 400] {
        *s = 0.0;
    }
    let reading = read(&edges(&one, 44_100, &options), &options);
    assert_eq!(reading.blocks.len(), 2);
    assert!(reading.blocks[1].good, "{:?}", reading.blocks[1].problem);
    assert!(!reading.blocks[1].note.is_empty());
    let found = files(&reading);
    assert_eq!(found[0].bytes, prg);
    let mut both = one.clone();
    let late = ((data.end - 1.2) * 44_100.0) as usize;
    for s in &mut both[late..late + 400] {
        *s = 0.0;
    }
    let reading = read(&edges(&both, 44_100, &options), &options);
    assert!(reading.bad() >= 1);
    assert!(files(&reading).iter().all(|f| !f.good));
}

#[test]
fn a_commodore_tap_of_the_whole_recording_is_made() {
    let prg = prg();
    let (reading, e) = tape_read(&prg, "game.prg", Wear { speed: 0.98, ..Wear::default() });
    let tap = image(&reading, &e).unwrap().bytes;
    assert!(tap.starts_with(b"C64-TAPE-RAW"));
    assert_eq!(tap[12], 1);
    let size = u32::from_le_bytes([tap[16], tap[17], tap[18], tap[19]]) as usize;
    assert_eq!(size, tap.len() - 20);
    // Short pulses are $30 (352 us at 985248 Hz is 347 cycles, 43 eighths): $2B or so.
    assert!(tap[100..5000].iter().filter(|b| (0x2A..=0x2D).contains(*b)).count() > 4000, "{:?}", &tap[100..140]);
}

fn bbc_block(name: &str, number: u16, data: &[u8], last: bool) -> Vec<u8> {
    let mut header = name.as_bytes().to_vec();
    header.push(0);
    header.extend(0x1900u32.to_le_bytes());
    header.extend(0x1900u32.to_le_bytes());
    header.extend(number.to_le_bytes());
    header.extend((data.len() as u16).to_le_bytes());
    header.push(if last { 0x80 } else { 0 });
    header.extend([0; 4]);
    let mut out = vec![b'*'];
    out.extend(&header);
    out.extend(acorn::crc(&header).to_be_bytes());
    if !data.is_empty() {
        out.extend(data);
        out.extend(acorn::crc(data).to_be_bytes());
    }
    out
}

fn uef_of(blocks: &[Vec<u8>], slow: bool) -> Vec<u8> {
    let mut out = b"UEF File!\0\x0A\x00".to_vec();
    if slow {
        out.extend([0x17, 0x01, 2, 0, 0, 0, 0x2C, 0x01]);
    }
    for block in blocks {
        out.extend([0x10, 0x01, 2, 0, 0, 0, 0xDC, 0x05]);
        out.extend([0x00, 0x01]);
        out.extend((block.len() as u32).to_le_bytes());
        out.extend(block);
    }
    out
}

fn uef_data(uef: &[u8]) -> Vec<Vec<u8>> {
    let mut at = 12;
    let mut blocks = Vec::new();
    while at + 6 <= uef.len() {
        let id = u16::from_le_bytes([uef[at], uef[at + 1]]);
        let len = u32::from_le_bytes([uef[at + 2], uef[at + 3], uef[at + 4], uef[at + 5]]) as usize;
        if id == 0x0100 {
            blocks.push(uef[at + 6..at + 6 + len].to_vec());
        }
        at += 6 + len;
    }
    blocks
}

fn bbc_blocks() -> Vec<Vec<u8>> {
    let data: Vec<u8> = (0..300u32).map(|i| (i * 5 % 251) as u8).collect();
    vec![bbc_block("PROG", 0, &data[..256], false), bbc_block("PROG", 1, &data[256..], true), bbc_block("DATA", 0, b"hello tape", true)]
}

#[test]
fn bbc_tapes_read_back_the_same_chunks_at_1200_and_300_baud() {
    for slow in [false, true] {
        let blocks = bbc_blocks();
        let uef = uef_of(&blocks, slow);
        for (what, wear) in wears() {
            if slow && wear.rate != 0 {
                continue;
            }
            let (reading, e) = tape_read(&uef, "prog.uef", wear);
            assert_eq!(reading.machine, Machine::Bbc, "{what} {slow}");
            assert_eq!(reading.good(), 3, "{what} {slow}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
            assert_eq!(reading.slow, slow);
            let img = image(&reading, &e).unwrap();
            assert_eq!(uef_data(&img.bytes), blocks, "{what} {slow}");
        }
    }
}

#[test]
fn a_bbc_block_with_a_bad_crc_is_kept_and_said() {
    let mut blocks = bbc_blocks();
    let n = blocks[0].len();
    blocks[0][n - 3] ^= 0x55;
    let (reading, e) = tape_read(&uef_of(&blocks, false), "prog.uef", Wear::default());
    assert_eq!(reading.blocks.len(), 3);
    assert_eq!(reading.bad(), 1);
    assert!(reading.blocks[0].problem.contains("CRC"));
    assert_eq!(uef_data(&image(&reading, &e).unwrap().bytes), blocks);
    let found = files(&reading);
    assert!(found.iter().any(|f| f.name.contains("-bad")));
}

fn msx_cas() -> Vec<u8> {
    let mark = [0x1F, 0xA6, 0xDE, 0xBA, 0xCC, 0x13, 0x7D, 0x74];
    let mut cas = Vec::new();
    cas.extend(mark);
    cas.extend([0xD3; 10]);
    cas.extend(b"TEST  ");
    cas.extend(mark);
    cas.extend((0..200u32).map(|i| (i * 3 % 256) as u8));
    cas
}

#[test]
fn msx_cassettes_read_back_equal() {
    let cas = msx_cas();
    for (what, wear) in wears() {
        let (reading, e) = tape_read(&cas, "test.cas", wear);
        assert_eq!(reading.machine, Machine::Msx, "{what}");
        assert_eq!(reading.good(), 2, "{what}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
        assert_eq!(image(&reading, &e).unwrap().bytes, cas, "{what}");
    }
}

#[test]
fn zx81_and_zx80_programs_read_back_equal_and_are_told_apart() {
    let p = crate::zx81_program::program(&["10 PRINT \"HI\"", "20 GOTO 10"]).unwrap();
    // A ZX81 tape has no pilot to settle on, so the hiss it's tried with is half the others'.
    let quieter = || wears().into_iter().map(|(what, wear)| (what, Wear { noise: wear.noise / 2.0, ..wear }));
    for (what, wear) in quieter() {
        let (reading, e) = tape_read(&p, "hello.p", wear);
        assert_eq!(reading.machine, Machine::Zx81, "{what}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
        assert_eq!(reading.good(), 1, "{what}: {:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
        assert_eq!(image(&reading, &e).unwrap().bytes, p, "{what}");
        assert_eq!(image(&reading, &e).unwrap().ending, "p");
    }
    let o = crate::zx80_program::program(&["10 PRINT \"HI\""]).unwrap();
    for (what, wear) in quieter() {
        let (reading, e) = tape_read(&o, "hello.o", wear);
        assert_eq!(reading.machine, Machine::Zx80, "{what}");
        assert_eq!(image(&reading, &e).unwrap().bytes, o, "{what}");
    }
}

#[test]
fn a_cpc_style_fast_block_is_read_with_its_timings() {
    // A turbo block as a CDT holds it: pilot 2000, both syncs 855, 0 bits 855 and 1 bits 1710.
    let data: Vec<u8> = std::iter::once(0x2C).chain((0..120u32).map(|i| (i * 9 % 256) as u8)).collect();
    let mut block = vec![0x11];
    for v in [2000u16, 855, 855, 855, 1710, 4000] {
        block.extend(v.to_le_bytes());
    }
    block.push(8);
    block.extend(1000u16.to_le_bytes());
    block.extend((data.len() as u32).to_le_bytes()[..3].to_vec());
    block.extend(&data);
    let mut cdt = b"ZXTape!\x1A\x01\x14".to_vec();
    cdt.extend(&block);
    let (reading, e) = tape_read(&cdt, "game.cdt", Wear { speed: 0.99, ..Wear::default() });
    assert_eq!(reading.machine, Machine::Cpc, "{:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
    assert_eq!(reading.blocks.len(), 1);
    assert_eq!(reading.blocks[0].bytes, data);
    assert_eq!(image(&reading, &e).unwrap().ending, "cdt");
}

#[test]
fn each_machine_is_found_by_itself_and_hiss_alone_finds_nothing() {
    let cases: Vec<(Vec<u8>, &str, Machine)> = vec![(spectrum_tap(), "a.tap", Machine::Spectrum), (prg(), "a.prg", Machine::Commodore), (uef_of(&bbc_blocks(), false), "a.uef", Machine::Bbc), (msx_cas(), "a.cas", Machine::Msx)];
    for (bytes, name, machine) in cases {
        let (reading, _) = tape_read(&bytes, name, Wear { noise: 0.03, ..Wear::default() });
        assert_eq!(reading.machine, machine, "{name}");
    }
    let mut noise = Noise(3);
    let hiss: Vec<f32> = (0..44_100 * 5).map(|_| noise.gauss(0.05)).collect();
    let options = Options::default();
    let reading = read(&edges(&hiss, 44_100, &options), &options);
    assert_eq!(reading.real().count(), 0, "{:?}", reading.blocks.iter().map(|b| (&b.label, &b.problem)).collect::<Vec<_>>());
}

#[test]
fn a_sound_file_is_loaded_in_any_depth_and_either_channel() {
    // A 16-bit stereo WAV with the tape on the right channel and hiss on the left.
    let tap = spectrum_tap();
    let made = tape_sound::make(&tap, "a.tap").unwrap();
    let mono = samples_of(&made.signal.wav());
    let mut noise = Noise(5);
    let mut wav = Vec::new();
    let data_len = (mono.len() * 4) as u32;
    wav.extend(b"RIFF");
    wav.extend((36 + data_len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 2, 0]);
    wav.extend(44_100u32.to_le_bytes());
    wav.extend((44_100u32 * 4).to_le_bytes());
    wav.extend([4, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(data_len.to_le_bytes());
    for x in &mono {
        wav.extend(((noise.gauss(0.01) * 32767.0) as i16).to_le_bytes());
        wav.extend(((x * 0.7 * 32767.0) as i16).to_le_bytes());
    }
    let recording = load(&wav, "tape.wav").unwrap();
    assert_eq!(recording.channels.len(), 2);
    assert_eq!(recording.rate, 44_100);
    let options = Options::default();
    let channel = better_channel(&recording, None);
    assert_eq!(channel, 1);
    let reading = read(&edges(&recording.channels[channel], recording.rate, &options), &options);
    assert_eq!(images::tap(&reading), tap);
}

#[test]
fn a_recording_fed_in_chunks_of_any_size_gives_the_same_edges_and_the_same_tape() {
    let tap = spectrum_tap();
    let made = tape_sound::make(&tap, "game.tap").unwrap();
    let (samples, rate) = worn(&samples_of(&made.signal.wav()), Wear { noise: 0.03, fade: true, wow: 0.01, ..Wear::default() });
    let options = Options::default();
    let whole = edges(&samples, rate, &options);
    let expected = read(&whole, &options);
    for size in [1usize, 7, 441, 4096, 100_000] {
        let mut finder = EdgeFinder::new(rate, &options);
        let mut live_blocks = 0;
        for (n, chunk) in samples.chunks(size).enumerate() {
            finder.push(chunk);
            // Reading what's come so far, as a live tape does, never disturbs what comes after.
            if size >= 4096 && n % 50 == 0 {
                live_blocks = read(&finder.edges, &options).real().count();
            }
        }
        assert_eq!(finder.edges.times, whole.times, "chunks of {size}");
        assert_eq!(finder.edges.first_rising, whole.first_rising);
        let got = read(&finder.edges, &options);
        assert_eq!(images::tap(&got), images::tap(&expected));
        assert!(live_blocks <= 4);
    }
}

/// The user's own recordings of a Spectrum tape, read only if they're there.
const REAL: [&str; 2] = ["/mnt/h/visitor master 1.wav", "/mnt/h/visitorbak.wav"];

/// Prints what the reader makes of the real recordings: run with `--ignored --nocapture`.
#[test]
#[ignore = "looks at the user's own recordings, and says what it finds"]
fn examine_the_real_recordings() {
    for path in REAL {
        let Ok(bytes) = std::fs::read(path) else {
            println!("{path}: not here");
            continue;
        };
        let recording = load(&bytes, path).unwrap();
        let channel = better_channel(&recording, None);
        let samples = &recording.channels[channel];
        println!("== {path}: {} channels, {} Hz, {:.1} s, channel {channel}", recording.channels.len(), recording.rate, recording.seconds());
        let window = recording.rate as usize * 10;
        for (n, w) in samples.chunks(window).enumerate() {
            let peak = w.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
            let mean = w.iter().sum::<f32>() / w.len() as f32;
            println!("  {:>4} s: peak {peak:.3} mean {mean:+.3}", n * 10);
        }
        let options = Options::default();
        let e = edges(samples, recording.rate, &options);
        println!("  {} edges, first rising {}", e.times.len(), e.first_rising);
        let mut hist = std::collections::BTreeMap::new();
        for p in e.pulses() {
            *hist.entry(((p * 1e6) / 50.0) as u32 * 50).or_insert(0u32) += 1;
        }
        let top: Vec<String> = hist.iter().filter(|(_, c)| **c > e.times.len() as u32 / 200).map(|(k, c)| format!("{k}us:{c}")).collect();
        println!("  pulse lengths: {}", top.join(" "));
        let reading = read(&e, &options);
        println!("  {} ({} good, {} bad; also {:?})", reading.summary(), reading.good(), reading.bad(), reading.others);
        for b in &reading.blocks {
            let t = &b.timing;
            println!(
                "  {:7.2}-{:7.2} {:<34} {:>6} bytes {} speed {:.3} pilot {:.0}us x{} sync {:.0}/{:.0} bits {:.0}/{:.0} {}",
                b.start,
                b.end,
                b.label,
                b.bytes.len(),
                if b.good { "good" } else { "BAD " },
                b.speed,
                t.pilot * 1e6,
                t.pilots,
                t.sync1 * 1e6,
                t.sync2 * 1e6,
                t.zero * 1e6,
                t.one * 1e6,
                b.problem
            );
        }
    }
}

/// Prints the pulses of the real recordings in some detail, to see what's on them.
#[test]
#[ignore = "looks at the user's own recordings, and says what it finds"]
fn explore_the_real_recordings() {
    let which: usize = std::env::var("TAPE_FILE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let Ok(bytes) = std::fs::read(REAL[which]) else { return };
    let recording = load(&bytes, REAL[which]).unwrap();
    let samples = &recording.channels[0];
    for (label, options) in [("filter", Options::default()), ("no filter, level 15%", Options { filter: false, threshold: 0.15, ..Options::default() }), ("filter, level 50%", Options { threshold: 0.5, ..Options::default() })] {
        let e = edges(samples, recording.rate, &options);
        let p = e.pulses();
        println!("== {label}: {} edges", e.times.len());
        // Runs of near-equal pulses.
        let mut runs = Vec::new();
        let mut i = 0;
        while i < p.len() {
            let mut reference = p[i];
            let mut j = i;
            while j < p.len() && (p[j] - reference).abs() <= 0.15 * reference {
                reference += (p[j] - reference) * 0.02;
                j += 1;
            }
            if j - i >= 50 {
                runs.push((i, j, reference));
            }
            i = j.max(i + 1);
        }
        println!("  {} runs of 50 or more equal pulses", runs.len());
        for (i, j, mean) in runs.iter().take(30) {
            println!("   at {:7.2} s: {:5} pulses of {:.0} us", e.times[*i], j - i, mean * 1e6);
        }
        if label == "filter" {
            for (n, (i, j, _)) in runs.iter().take(3).enumerate() {
                let show = |from: usize, to: usize| p[from..to.min(p.len())].iter().map(|x| format!("{:.0}", x * 1e6)).collect::<Vec<_>>().join(" ");
                println!("  run {n}: before the end: {}", show(j.saturating_sub(10), *j));
                println!("  run {n}: after: {}", show(*j, j + 90));
                println!("  run {n}: its start: {}", show(*i, i + 20));
            }
            for at in [20.0, 60.0, 100.0, 150.0] {
                let k = e.times.partition_point(|t| *t < at);
                println!("  at {at} s: {}", p[k..(k + 60).min(p.len())].iter().map(|x| format!("{:.0}", x * 1e6)).collect::<Vec<_>>().join(" "));
            }
        }
    }
}

/// Prints the runs of equal pairs of pulses (pilot tones) on the real recordings, and what follows each.
#[test]
#[ignore = "looks at the user's own recordings, and says what it finds"]
fn explore_the_pilots_on_the_real_recordings() {
    for (which, path) in REAL.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let recording = load(&bytes, path).unwrap();
        let e = edges(&recording.channels[0], recording.rate, &Options::default());
        let p = e.pulses();
        let q: Vec<f64> = p.windows(2).map(|w| w[0] + w[1]).collect();
        println!("== file {which}: {} pulses", p.len());
        let mut i = 0;
        let mut shown = 0;
        let mut total = 0;
        while i < q.len() {
            let mut reference = q[i];
            let mut j = i;
            while j < q.len() && (q[j] - reference).abs() <= 0.12 * reference {
                reference += (q[j] - reference) * 0.02;
                j += 1;
            }
            if j - i >= 60 && (0.0003..0.003).contains(&reference) {
                total += 1;
                if shown < 40 {
                    shown += 1;
                    let after: Vec<String> = p[j..(j + 24).min(p.len())].iter().map(|x| format!("{:.0}", x * 1e6)).collect();
                    println!("  {:7.2} s: {:5} pairs of {:4.0} us (pulse {:.0}); after: {}", e.times[i], j - i, reference * 1e6, reference * 5e5, after.join(" "));
                }
            }
            i = j.max(i + 1);
        }
        println!("  {total} runs in all");
    }
}

/// Prints some raw samples of the real recordings, to see the wave's shape.
#[test]
#[ignore = "looks at the user's own recordings, and says what it finds"]
fn explore_the_waveform_of_the_real_recordings() {
    for (which, path) in REAL.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let recording = load(&bytes, path).unwrap();
        let s = &recording.channels[0];
        for at in [150.0f64, 60.0, 100.0] {
            let from = (at * f64::from(recording.rate)) as usize;
            let shown: Vec<String> = s[from..from + 240].iter().map(|x| format!("{:.0}", x * 100.0)).collect();
            println!("file {which} at {at} s: {}", shown.join(" "));
        }
    }
}

/// Prints the pulses at some places of the real recordings.
#[test]
#[ignore = "looks at the user's own recordings, and says what it finds"]
fn explore_places_on_the_real_recordings() {
    let places: [(usize, f64); 18] = [(1, 15.6), (1, 16.2), (1, 16.9), (1, 18.5), (0, 15.6), (0, 16.4), (0, 29.8), (0, 30.0), (0, 30.3), (0, 100.0), (0, 125.3), (0, 188.2), (0, 189.9), (0, 289.0), (1, 20.0), (1, 20.35), (1, 204.0), (1, 229.5)];
    for (which, at) in places {
        let Ok(bytes) = std::fs::read(REAL[which]) else { continue };
        let recording = load(&bytes, REAL[which]).unwrap();
        let e = edges(&recording.channels[0], recording.rate, &Options::default());
        let p = e.pulses();
        let k = e.times.partition_point(|t| *t < at);
        println!("file {which} at {at}: {}", p[k..(k + 110).min(p.len())].iter().map(|x| format!("{:.0}", x * 1e6)).collect::<Vec<_>>().join(" "));
    }
}

fn clean_reading(tap: &[u8]) -> Reading {
    let made = tape_sound::make(tap, "game.tap").unwrap();
    let options = Options::default();
    read(&edges(&samples_of(&made.signal.wav()), 44_100, &options), &options)
}

#[test]
fn a_block_bad_in_one_recording_is_mended_from_the_other_whole_or_byte_by_byte() {
    let tap = spectrum_tap();
    let clean = clean_reading(&tap);
    assert_eq!(clean.good(), 4);
    // The data block is bad in the first recording and fine in the second.
    let (mut first, second) = (clean.clone(), clean.clone());
    first.blocks[1].bytes[10] ^= 0x55;
    first.blocks[1].good = false;
    first.blocks[1].problem = "The checksum is wrong.".into();
    let done = repair(&mut first, &second);
    assert_eq!((done.replaced, done.joined, done.still_bad), (1, 0, 0));
    assert_eq!(images::tap(&first), tap);
    assert!(first.blocks[1].good && !first.blocks[1].note.is_empty());
    // Bad in both, in different places: each byte from the copy that read it more clearly.
    let (mut first, mut second) = (clean.clone(), clean.clone());
    for (copy, at) in [(&mut first, 10usize), (&mut second, 120)] {
        let b = &mut copy.blocks[1];
        b.bytes[at] ^= 0x0F;
        b.confidence[at] = 5;
        b.good = false;
    }
    let done = repair(&mut first, &second);
    assert_eq!((done.replaced, done.joined, done.still_bad), (0, 1, 0), "{:?}", done.notes);
    assert_eq!(images::tap(&first), tap);
    // Bad in the same place in both, so there's nothing to take: still bad, and said.
    let (mut first, mut second) = (clean.clone(), clean);
    for copy in [&mut first, &mut second] {
        copy.blocks[1].bytes[50] ^= 0xFF;
        copy.blocks[1].good = false;
    }
    let done = repair(&mut first, &second);
    assert_eq!(done.still_bad, 1);
    assert!(!first.blocks[1].good);
}

#[test]
fn the_users_recordings_of_a_spectrum_tape_read_as_found_when_they_are_there() {
    let mut readings = Vec::new();
    for path in REAL {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let recording = load(&bytes, path).unwrap();
        let options = Options::default();
        let reading = read(&edges(&recording.channels[0], recording.rate, &options), &options);
        assert_eq!(reading.machine, Machine::Spectrum, "{path}");
        let names: Vec<&str> = reading.blocks.iter().filter(|b| b.good).map(|b| b.label.as_str()).collect();
        for want in ["VISITOR", "viscode1", "viscode2", "viscode3"] {
            assert!(names.iter().any(|n| n.ends_with(want)), "{path}: {want} in {names:?}");
        }
        // Each header is followed by its data, which has the length the header gives.
        let good_data: Vec<usize> = reading.blocks.iter().filter(|b| b.good && b.bytes.first() == Some(&0xFF)).map(|b| b.bytes.len()).collect();
        assert!(good_data.contains(&2308), "{path}: the data of viscode1 in {good_data:?}");
        assert!(reading.good() >= 6, "{path}: {}", reading.summary());
        readings.push(reading);
    }
    if let [master, backup] = &mut readings[..] {
        // Mending one from the other never makes it worse.
        let before = master.good();
        let done = repair(master, backup);
        assert!(master.good() >= before, "{:?}", done.notes);
    }
}

/// A VZ tape, as the VZ's CSAVE would sound, is read back into the `.vz` file it was made from, and not taken for
/// another machine's.
#[test]
fn a_vz_recording_is_read_into_its_vz_file() {
    let program = crate::msbasic_z80::tokenise(&["10 PRINT \"TAPE\"", "20 GOTO 10"], crate::msbasic_z80::Dialect::Vz).unwrap();
    let file = crate::msbasic_z80::vz_file("TAPED", crate::msbasic_z80::VZ_BASIC, crate::msbasic_z80::VZ_TEXT, &program);
    let clock = 3_579_500.0;
    let signal = crate::vz200::tape_signal(&file, clock as u64).unwrap();
    let mut times = Vec::new();
    let (mut t, mut level) = (0.0, false);
    for (length, high) in signal {
        if high != level {
            times.push(t);
            level = high;
        }
        t += f64::from(length) / clock;
    }
    let edges = Edges { times, first_rising: true };
    let reading = read(&edges, &Options::default());
    assert_eq!(reading.machine, Machine::Vz);
    assert_eq!(reading.blocks.len(), 1);
    let image = image(&reading, &edges).unwrap();
    assert_eq!((image.ending, image.bytes), ("vz", file));
}
