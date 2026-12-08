use super::*;

fn testmedia(path: &str) -> Option<Vec<u8>> {
    let beside = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../testmedia").join(path);
    std::fs::read(beside).or_else(|_| std::fs::read(std::path::Path::new("/mnt/h/Limoniter/testmedia").join(path))).ok()
}

/// Stereo frames of two tones with a little noise, silence in the middle.
fn music(seconds: f32, rate: u32) -> Vec<f32> {
    let mut seed = 12345u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 8_388_608.0 - 1.0
    };
    let n = (seconds * rate as f32) as usize;
    (0..n)
        .flat_map(|i| {
            let t = i as f32 / rate as f32;
            let on = if (n / 3..n / 2).contains(&i) { 0.0 } else { 1.0 };
            let l = on * (0.4 * (t * 440.0 * std::f32::consts::TAU).sin() + 0.1 * (t * 3000.0 * std::f32::consts::TAU).sin() + 0.02 * noise());
            let r = on * (0.3 * (t * 660.0 * std::f32::consts::TAU).sin() + 0.02 * noise());
            [l, r]
        })
        .collect()
}

fn tone(freq: f64, rate: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f64 / rate * freq * std::f64::consts::TAU).sin() as f32 * 0.5).collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// What a sound file decodes to (stereo frames at its own rate), through Limoniter's own player.
fn decode(bytes: &[u8], name: &str, rate: u32) -> Vec<f32> {
    let mut player = crate::sound::SoundPlayer::new(bytes.to_vec(), name, rate).unwrap();
    let mut out = Vec::new();
    let mut block = vec![0f32; 2 * 4096];
    while !player.ended() {
        player.render(&mut block);
        out.extend_from_slice(&block);
        if out.len() > 2 * 44_100 * 60 {
            break;
        }
    }
    out
}

fn settings(format: Format, rate: f64, bits: u8, channels: Channels) -> Settings {
    let mut s = Settings { format, rate, bits, channels, dither: Dither::None, ..Settings::default() };
    s.fix();
    s
}

#[test]
fn the_resampler_keeps_a_tone_below_the_new_nyquist_and_removes_one_above() {
    let rate = 44_100.0;
    let n = 44_100;
    let kept = resample(&tone(1000.0, rate, n), rate, 8000.0);
    let ratio = rms(&kept[200..kept.len() - 200]) / rms(&tone(1000.0, rate, n));
    assert!((ratio - 1.0).abs() < 0.02, "{ratio}");
    let near = resample(&tone(3500.0, rate, n), rate, 8000.0);
    assert!(rms(&near[200..near.len() - 200]) / rms(&tone(3500.0, rate, n)) > 0.9);
    for above in [4600.0, 6000.0, 10_000.0, 18_000.0] {
        let gone = resample(&tone(above, rate, n), rate, 8000.0);
        let db = 20.0 * (rms(&gone[200..gone.len() - 200]) / rms(&tone(above, rate, n))).log10();
        assert!(db < -60.0, "{above} Hz only {db} dB down");
    }
    assert_eq!(kept.len(), n * 8000 / 44_100);
}

#[test]
fn going_up_keeps_the_sound() {
    let up = resample(&tone(440.0, 8000.0, 8000), 8000.0, 44_100.0);
    assert_eq!(up.len(), 44_100);
    let want = tone(440.0, 44_100.0, 44_100);
    let err: f64 = up[2000..40_000].iter().zip(&want[2000..40_000]).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>() / 38_000.0;
    assert!(err.sqrt() < 0.002, "{}", err.sqrt());
}

#[test]
fn dither_hides_the_steps_and_shaping_moves_the_noise_up() {
    // A quiet tone at 8 bits: the plain rounding's error follows the tone, dither's doesn't.
    let x: Vec<f32> = tone(300.0, 44_100.0, 44_100).iter().map(|v| v * 0.02).collect();
    let error = |d: Dither| -> Vec<f32> {
        let q = quantise(std::slice::from_ref(&x), 8, d);
        q[0].iter().zip(&x).map(|(&q, &x)| q as f32 / 128.0 - x).collect()
    };
    let plain = error(Dither::None);
    let tpdf = error(Dither::Tpdf);
    let shaped = error(Dither::Shaped);
    // Correlation of the error with the tone itself.
    let corr = |e: &[f32]| (e.iter().zip(&x).map(|(a, b)| f64::from(a * b)).sum::<f64>() / e.len() as f64) / (rms(e) * rms(&x));
    assert!(corr(&plain).abs() > corr(&tpdf).abs() * 3.0, "{} {}", corr(&plain), corr(&tpdf));
    assert!(rms(&tpdf) > rms(&plain));
    // The shaped noise has less in the low half of the band than the flat dither's.
    let low = |e: &[f32]| rms(&resample(e, 44_100.0, 4000.0));
    assert!(low(&shaped) < low(&tpdf) * 0.6, "{} {}", low(&shaped), low(&tpdf));
    // No dither at all is the same sound each time.
    assert_eq!(quantise(std::slice::from_ref(&x), 8, Dither::None), quantise(std::slice::from_ref(&x), 8, Dither::None));
}

#[test]
fn four_bit_sound_has_sixteen_levels() {
    let x: Vec<f32> = tone(200.0, 8000.0, 8000).iter().map(|v| v * 1.9).collect();
    let q = quantise(&[x], 4, Dither::Tpdf);
    assert!(q[0].iter().all(|&v| (-8..=7).contains(&v)));
    let mut seen: Vec<i32> = q[0].clone();
    seen.sort_unstable();
    seen.dedup();
    assert!(seen.len() >= 12);
}

#[test]
fn presets_set_what_the_machines_have() {
    let mut s = Settings::default();
    let find = |name: &str| PRESETS.iter().position(|p| p.name.starts_with(name)).unwrap();
    s.apply_preset(find("Amiga, note C-3"));
    assert_eq!((s.rate, s.bits, s.channels, s.format), (16_574.0, 8, Channels::Mono, Format::Svx));
    s.apply_preset(find("Amiga, the highest"));
    assert_eq!(s.rate, 28_867.0);
    for (name, rate) in [("Atari ST (6258", 6258.0), ("Atari ST (12517", 12_517.0), ("Atari STE (25033", 25_033.0), ("Atari STE (50066", 50_066.0)] {
        s.apply_preset(find(name));
        assert_eq!((s.rate, s.bits, s.format), (rate, 8, Format::Avr));
    }
    s.apply_preset(find("SoundBlaster (11025"));
    assert_eq!((s.rate, s.format), (11_025.0, Format::Voc));
    s.apply_preset(find("Mac"));
    assert_eq!(s.rate, 22_254.5);
    s.apply_preset(find("C64 digi ("));
    assert_eq!((s.bits, s.rate), (4, 8000.0));
    s.apply_preset(find("ZX Spectrum"));
    assert_eq!(s.bits, 4);
    s.apply_preset(find("Telephone"));
    assert_eq!((s.rate, s.coding, s.format), (8000.0, Coding::MuLaw, Format::Au));
    s.apply_preset(find("CD"));
    assert_eq!((s.rate, s.bits, s.channels, s.format, s.coding), (44_100.0, 16, Channels::Stereo, Format::Wav, Coding::Pcm));
    // Custom leaves the choices as they are.
    s.rate = 12_345.0;
    s.apply_preset(CUSTOM);
    assert_eq!(s.rate, 12_345.0);
}

#[test]
fn the_choices_are_remembered_as_text() {
    let mut s = Settings { format: Format::Flac, rate: 22_050.0, bits: 24, channels: Channels::Left, dither: Dither::Shaped, normalise: Some(-1.0), trim: true, fade: 2.5, length: Length::Loops(3), mp3_kbps: 128, ..Settings::default() };
    s.fix();
    assert_eq!(Settings::from_text(&s.to_text()), s);
    s.length = Length::Seconds(90.0);
    s.format = Format::Svx;
    s.svx_packed = true;
    s.fix();
    assert_eq!(Settings::from_text(&s.to_text()), s);
}

#[test]
fn the_channels_trim_normalise_and_fade_are_made() {
    let rate = 8000;
    let mut frames = vec![0f32; 2 * 2000];
    frames.extend((0..4000).flat_map(|i| {
        let v = (i as f32 * 0.05).sin() * 0.25;
        [v, -v * 0.5]
    }));
    frames.extend(vec![0f32; 2 * 2000]);
    let mut s = settings(Format::Wav, 8000.0, 16, Channels::Left);
    s.trim = true;
    s.normalise = Some(-6.0);
    s.fade = 0.25;
    let p = prepare(&frames, rate, &s);
    assert_eq!(p.channels.len(), 1);
    assert!((3990..=4000).contains(&p.frames()), "{}", p.frames());
    let peak = p.channels[0].iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.49 && peak <= 0.502, "{peak}");
    assert!(p.channels[0].last().unwrap().abs() < 0.01);
    s.channels = Channels::Mono;
    let m = prepare(&frames, rate, &Settings { trim: false, normalise: None, fade: 0.0, ..s.clone() });
    assert!((m.channels[0][2500] - (frames[5000] + frames[5001]) * 0.5).abs() < 1e-6);
    s.channels = Channels::Right;
    let r = prepare(&frames, rate, &Settings { trim: false, normalise: None, fade: 0.0, ..s });
    assert_eq!(r.channels[0][2500], frames[5001]);
}

fn encode_as(s: &Settings, frames: &[f32]) -> Encoded {
    encode(frames, 44_100, s).unwrap()
}

/// The error between what was meant and what the file holds, in dB below full scale.
fn error_db(a: &[f32], b: &[f32]) -> f64 {
    // The player drops the last frame or two of a file, so they aren't compared.
    let n = a.len().min(b.len()).saturating_sub(8);
    let e: f64 = a[..n].iter().zip(&b[..n]).map(|(x, y)| f64::from(x - y).powi(2)).sum::<f64>() / n as f64;
    10.0 * e.max(1e-20).log10()
}

#[test]
fn wav_aiff_au_and_flac_read_back() {
    let frames = music(2.0, 44_100);
    for (format, name) in [(Format::Wav, "a.wav"), (Format::Aiff, "a.aiff"), (Format::Au, "a.au"), (Format::Flac, "a.flac")] {
        for bits in [8u8, 16, 24] {
            let s = settings(format, 44_100.0, bits, Channels::Stereo);
            let e = encode_as(&s, &frames);
            let back = decode(&e.bytes, name, 44_100);
            assert!(back.len() >= frames.len(), "{name} {bits}");
            let db = error_db(&back, &frames);
            // Each bit is 6 dB; rounding noise is about 1/12 of a step squared.
            let limit = -(6.02 * f64::from(bits)) - 4.0 + 6.0;
            if db >= limit {
                let n = back.len().min(frames.len());
                let worst = (0..n).max_by(|&a, &b| (back[a] - frames[a]).abs().total_cmp(&(back[b] - frames[b]).abs())).unwrap();
                panic!("{name} at {bits} bits: {db} dB, wanted under {limit}; lengths {} {}; worst at {worst}: {} against {}; first {:?} {:?}", back.len(), frames.len(), back[worst], frames[worst], &back[100..104], &frames[100..104]);
            }
            let info = crate::sound::info(&e.bytes, name).unwrap();
            assert_eq!((info.rate, info.channels), (44_100, 2), "{name}");
        }
    }
    // Float WAV and au are exact.
    for (format, name) in [(Format::Wav, "f.wav"), (Format::Au, "f.au")] {
        let s = settings(format, 44_100.0, 32, Channels::Stereo);
        let back = decode(&encode_as(&s, &frames).bytes, name, 44_100);
        assert!(error_db(&back, &frames) < -140.0, "{name}");
    }
}

#[test]
fn flac_is_lossless_and_smaller() {
    let frames = music(3.0, 44_100);
    for bits in [8u8, 16, 24] {
        let s = settings(Format::Flac, 44_100.0, bits, Channels::Stereo);
        let e = encode_as(&s, &frames);
        let p = prepare(&frames, 44_100, &s);
        let q = quantise(&p.channels, bits, Dither::None);
        let back = decode(&e.bytes, "x.flac", 44_100);
        let scale = (1i64 << (bits - 1)) as f32;
        for i in 0..q[0].len() - 4 {
            assert_eq!(back[2 * i], q[0][i] as f32 / scale, "left {i} at {bits}");
            assert_eq!(back[2 * i + 1], q[1][i] as f32 / scale, "right {i} at {bits}");
        }
        let raw = q[0].len() * 2 * (usize::from(bits) / 8);
        assert!(e.bytes.len() < raw, "{} against {raw}", e.bytes.len());
    }
    // Mono, and a rate that isn't a usual one.
    let s = settings(Format::Flac, 11_025.0, 16, Channels::Mono);
    let e = encode_as(&s, &frames);
    assert_eq!(crate::sound::info(&e.bytes, "m.flac").unwrap().rate, 11_025);
    // Four-bit sound is kept as the 8-bit file with sixteen levels.
    let s = settings(Format::Flac, 8000.0, 4, Channels::Mono);
    let e = encode_as(&s, &frames);
    let back = decode(&e.bytes, "four.flac", 8000);
    let mut levels: Vec<i32> = back.iter().step_by(2).map(|v| (v * 128.0).round() as i32).collect();
    levels.sort_unstable();
    levels.dedup();
    assert!(levels.len() <= 16 && levels.iter().all(|l| l % 16 == 0), "{levels:?}");
}

#[test]
fn a_real_module_goes_through_flac_exactly() {
    let Some(module) = testmedia("trackers/space_debris.mod") else { return };
    let frames = crate::music_export::render(&module, "space_debris.mod", &[]).unwrap();
    let frames = &frames[..frames.len().min(2 * 44_100 * 20)];
    let s = settings(Format::Flac, 44_100.0, 16, Channels::Stereo);
    let e = encode(frames, 44_100, &s).unwrap();
    let back = decode(&e.bytes, "m.flac", 44_100);
    let p = prepare(frames, 44_100, &s);
    let q = quantise(&p.channels, 16, Dither::None);
    for i in 0..q[0].len() - 4 {
        assert_eq!(back[2 * i], q[0][i] as f32 / 32768.0);
    }
    assert!(e.bytes.len() < q[0].len() * 4 * 3 / 4, "{}", e.bytes.len());
}

#[test]
fn companded_sound_is_close_to_the_original() {
    let frames = music(1.0, 44_100);
    for (format, name) in [(Format::Au, "u.au"), (Format::Wav, "u.wav")] {
        for coding in [Coding::MuLaw, Coding::ALaw] {
            let mut s = settings(format, 8000.0, 16, Channels::Mono);
            s.coding = coding;
            s.fix();
            let e = encode_as(&s, &frames);
            let back = decode(&e.bytes, name, 8000);
            let p = prepare(&frames, 44_100, &s);
            let want: Vec<f32> = p.channels[0].iter().flat_map(|&v| [v, v]).collect();
            let db = error_db(&back, &want);
            assert!(db < -38.0, "{name} {coding:?} {db}");
            assert!(e.bytes.len() < 8000 * 2 + 100);
        }
    }
}

#[test]
fn eight_svx_reads_back_with_its_header_and_packing() {
    let frames = music(2.0, 44_100);
    let mut s = settings(Format::Svx, 16_574.0, 8, Channels::Stereo);
    assert_eq!(s.channels, Channels::Mono);
    let plain = encode_as(&s, &frames);
    let pcm = crate::sound::read_8svx(&plain.bytes).unwrap();
    assert_eq!(pcm.rate, 16_574);
    let p = prepare(&frames, 44_100, &s);
    assert_eq!(pcm.samples.len(), p.frames());
    for (a, b) in pcm.samples.iter().zip(&p.channels[0]) {
        assert!((a - b).abs() <= 1.0 / 128.0 + 1e-6);
    }
    // VHDR: a one-shot sound has no repeat part; a looped one repeats all of it.
    let vhdr = &plain.bytes[20..20 + 20];
    assert_eq!(u32::from_be_bytes(vhdr[0..4].try_into().unwrap()) as usize, p.frames());
    assert_eq!(u32::from_be_bytes(vhdr[4..8].try_into().unwrap()), 0);
    assert_eq!(vhdr[15], 0);
    s.svx_loop = true;
    let looped = encode_as(&s, &frames);
    let vhdr = &looped.bytes[20..20 + 20];
    assert_eq!(u32::from_be_bytes(vhdr[0..4].try_into().unwrap()), 0);
    assert_eq!(u32::from_be_bytes(vhdr[4..8].try_into().unwrap()) as usize, p.frames());
    // Packed: about half the size, and it unpacks to something close for a smooth sound.
    s.svx_loop = false;
    s.svx_packed = true;
    let packed = encode_as(&s, &frames);
    assert!(packed.bytes.len() < plain.bytes.len() * 6 / 10, "{} {}", packed.bytes.len(), plain.bytes.len());
    let back = crate::sound::read_8svx(&packed.bytes).unwrap();
    assert!(back.samples.len() >= p.frames());
    // A slow tone follows within a few steps.
    let slow: Vec<f32> = tone(200.0, 44_100.0, 44_100).iter().flat_map(|&v| [v, v]).collect();
    let packed = encode_as(&s, &slow);
    let back = crate::sound::read_8svx(&packed.bytes).unwrap();
    let want = prepare(&slow, 44_100, &s);
    let err = error_db(&back.samples, &want.channels[0]);
    assert!(err < -30.0, "{err}");
}

#[test]
fn voc_reads_back_in_each_form() {
    let frames = music(1.0, 44_100);
    let s = settings(Format::Voc, 11_025.0, 8, Channels::Mono);
    let e = encode_as(&s, &frames);
    let back = crate::sound::read_voc(&e.bytes).unwrap();
    // The rate is the nearest the sound block holds.
    assert!((f64::from(back.rate) - s.file_rate()).abs() < 1.0);
    assert!((f64::from(back.rate) - 11_025.0).abs() < 100.0);
    let want = prepare(&frames, 44_100, &s);
    assert_eq!(back.samples.len(), want.frames());
    assert!(error_db(&back.samples, &want.channels[0]) < -38.0);
    for (bits, channels) in [(16u8, Channels::Mono), (8, Channels::Stereo), (16, Channels::Stereo)] {
        let s = settings(Format::Voc, 22_050.0, bits, channels);
        let e = encode_as(&s, &frames);
        let back = crate::sound::read_voc(&e.bytes).unwrap();
        assert_eq!((back.rate, back.channels), (22_050, channels.count()));
        let want = prepare(&frames, 44_100, &s);
        assert_eq!(back.samples.len(), want.frames() * channels.count());
        let flat: Vec<f32> = (0..want.frames()).flat_map(|i| want.channels.iter().map(move |c| c[i])).collect();
        assert!(error_db(&back.samples, &flat) < if bits == 8 { -38.0 } else { -80.0 });
    }
}

#[test]
fn avr_and_raw_hold_the_samples() {
    let frames = music(1.0, 44_100);
    let s = settings(Format::Avr, 12_517.0, 8, Channels::Stereo);
    let e = encode_as(&s, &frames);
    let b = &e.bytes;
    assert_eq!(&b[..4], b"2BIT");
    assert_eq!(b.len(), 128 + (e.seconds * 12_517.0).round() as usize * 2);
    assert_eq!(u16::from_be_bytes([b[12], b[13]]), 0xFFFF);
    assert_eq!(u16::from_be_bytes([b[14], b[15]]), 8);
    assert_eq!(u32::from_be_bytes([b[22], b[23], b[24], b[25]]) & 0xFF_FFFF, 12_517);
    let p = prepare(&frames, 44_100, &s);
    assert_eq!(b[128] as i8, quantise(&p.channels, 8, Dither::None)[0][0] as i8);
    // Raw: the choices of sign, order and depth.
    let mut s = settings(Format::Raw, 8000.0, 16, Channels::Mono);
    let p = prepare(&frames, 44_100, &s);
    let q = quantise(&p.channels, 16, Dither::None);
    let le = encode_as(&s, &frames).bytes;
    s.raw_big_endian = true;
    let be = encode_as(&s, &frames).bytes;
    s.raw_signed = false;
    let ube = encode_as(&s, &frames).bytes;
    for i in [0usize, 100, 1000, 3000] {
        assert_eq!(i16::from_le_bytes([le[2 * i], le[2 * i + 1]]), q[0][i] as i16);
        assert_eq!(i16::from_be_bytes([be[2 * i], be[2 * i + 1]]), q[0][i] as i16);
        assert_eq!(u16::from_be_bytes([ube[2 * i], ube[2 * i + 1]]), (q[0][i] + 32768) as u16);
    }
    assert_eq!(le.len(), q[0].len() * 2);
    let mut s = settings(Format::Raw, 8000.0, 8, Channels::Mono);
    s.raw_signed = false;
    let eight = encode_as(&s, &frames).bytes;
    assert_eq!(eight.len(), q[0].len());
    let s4 = settings(Format::Raw, 8000.0, 4, Channels::Mono);
    let four = encode_as(&s4, &frames).bytes;
    assert!(four.iter().all(|&b| (b as i8) >= -8 && (b as i8) <= 7));
    assert_eq!(four.len(), q[0].len());
    let s24 = settings(Format::Raw, 8000.0, 24, Channels::Mono);
    assert_eq!(encode_as(&s24, &frames).bytes.len(), q[0].len() * 3);
}

#[test]
fn companding_round_trips_through_the_readers() {
    for v in (-32_768i32..32_768).step_by(97) {
        for (enc, coding) in [(formats::ulaw as fn(i16) -> u8, 1u32), (formats::alaw, 27)] {
            let mut au = b".snd".to_vec();
            for x in [24u32, 1, coding, 8000, 1] {
                au.extend_from_slice(&x.to_be_bytes());
            }
            au[8..12].copy_from_slice(&1u32.to_be_bytes());
            au.push(enc(v as i16));
            let back = crate::sound::read_au(&au).unwrap().samples[0] * 32768.0;
            // Within a step: the steps grow with the sound.
            let step = f64::from(v.abs()).max(256.0) / 16.0 + 16.0;
            assert!((f64::from(back) - f64::from(v)).abs() <= step, "{v} came back {back}");
        }
    }
}

#[test]
fn the_rates_the_formats_keep_are_the_nearest_they_can() {
    let mut s = settings(Format::Voc, 22_254.5, 8, Channels::Mono);
    assert!((s.file_rate() - 22_222.0).abs() < 100.0);
    s.format = Format::Aiff;
    assert_eq!(s.file_rate(), 22_254.5);
    // AIFF's 80-bit rate reads back exactly.
    let e = encode_as(&s, &music(0.5, 44_100));
    let info = crate::sound::info(&e.bytes, "mac.aiff").unwrap();
    assert!((i64::from(info.rate) - 22_254).abs() <= 1);
}

/// The signal-to-noise (dB) of `decoded` against `source` (mono, any delay up to `max_lag` taken out), and the lag.
fn snr_aligned(source: &[f32], decoded: &[f32], max_lag: usize) -> (f64, usize, f64) {
    let from = 8000.min(source.len() / 4);
    let span = 40_000.min(source.len() / 2);
    let mut best = (f64::MAX, 0usize);
    for lag in 0..max_lag {
        if from + span + lag > decoded.len() {
            break;
        }
        let e: f64 = (0..span).step_by(3).map(|i| f64::from(source[from + i] - decoded[from + i + lag]).powi(2)).sum();
        if e < best.0 {
            best = (e, lag);
        }
    }
    let lag = best.1;
    let n = source.len().min(decoded.len().saturating_sub(lag)).saturating_sub(from);
    let (mut sig, mut err, mut cross, mut dec) = (0f64, 0f64, 0f64, 0f64);
    for i in 0..n {
        let (s, d) = (f64::from(source[from + i]), f64::from(decoded[from + i + lag]));
        sig += s * s;
        err += (s - d).powi(2);
        cross += s * d;
        dec += d * d;
    }
    let gain = cross / dec.max(1e-30);
    (10.0 * (sig / err.max(1e-30)).log10(), lag, gain)
}

fn left(frames: &[f32]) -> Vec<f32> {
    frames.chunks(2).map(|c| c[0]).collect()
}

/// The frames of an MP3 (headers found by walking sizes from the first), as sizes and header words.
fn mp3_frames(bytes: &[u8]) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let h = u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(h >> 21, 0x7FF, "no sync at {at}");
        let version = (h >> 19) & 3;
        let layer = (h >> 17) & 3;
        assert_eq!(layer, 1, "not Layer III");
        let br = ((h >> 12) & 15) as usize;
        let sr = ((h >> 10) & 3) as usize;
        let pad = ((h >> 9) & 1) as usize;
        let (rates, table): ([u32; 3], [u32; 15]) = match version {
            3 => ([44_100, 48_000, 32_000], [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320]),
            2 => ([22_050, 24_000, 16_000], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]),
            _ => ([11_025, 12_000, 8000], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]),
        };
        let k = if version == 3 { 144_000 } else { 72_000 };
        let len = (k * table[br] / rates[sr]) as usize + pad;
        out.push((len, h));
        at += len;
    }
    assert_eq!(at, bytes.len(), "the frames don't add up to the file");
    out
}

#[test]
fn mp3_frames_parse_and_decode_to_the_tone() {
    let rate = 44_100;
    let frames: Vec<f32> = (0..rate * 2).flat_map(|i| [(i as f32 * 440.0 / rate as f32 * std::f32::consts::TAU).sin() * 0.5, (i as f32 * 660.0 / rate as f32 * std::f32::consts::TAU).sin() * 0.3]).collect();
    let mut s = settings(Format::Mp3, 44_100.0, 16, Channels::Stereo);
    s.mp3_kbps = 192;
    let e = encode_as(&s, &frames);
    let parsed = mp3_frames(&e.bytes);
    assert!(parsed.len() >= 76, "{}", parsed.len());
    let back = decode(&e.bytes, "t.mp3", 44_100);
    let (snr, lag, gain) = snr_aligned(&left(&frames), &left(&back), 3000);
    eprintln!("tone: snr {snr:.1} dB, lag {lag}, gain {gain:.3}");
    assert!((gain - 1.0).abs() < 0.05, "gain {gain}");
    assert!(snr > 20.0, "{snr}");
}

#[test]
fn mp3_on_a_real_module_at_each_bit_rate() {
    let Some(module) = testmedia("trackers/space_debris.mod") else { return };
    let frames = crate::music_export::render(&module, "space_debris.mod", &[]).unwrap();
    let frames = &frames[..frames.len().min(2 * 44_100 * 25)];
    let mut report = String::new();
    let mut last = 0.0;
    for kbps in [128u32, 192, 256, 320] {
        let mut s = settings(Format::Mp3, 44_100.0, 16, Channels::Stereo);
        s.mp3_kbps = kbps;
        let t = std::time::Instant::now();
        let e = encode(frames, 44_100, &s).unwrap();
        let took = t.elapsed().as_secs_f64();
        let parsed = mp3_frames(&e.bytes);
        let back = decode(&e.bytes, "m.mp3", 44_100);
        let (snr, lag, gain) = snr_aligned(&left(frames), &left(&back), 3000);
        let (snr_r, _, _) = snr_aligned(&frames.chunks(2).map(|c| c[1]).collect::<Vec<_>>(), &back.chunks(2).map(|c| c[1]).collect::<Vec<_>>(), 3000);
        let kbit = e.bytes.len() as f64 * 8.0 / e.seconds / 1000.0;
        report += &format!("{kbps} kbit/s: {} frames, {kbit:.1} kbit/s real, SNR left {snr:.1} dB right {snr_r:.1} dB, lag {lag}, gain {gain:.3}, {took:.1} s to make\n", parsed.len());
        assert!(snr > last - 0.5, "{report}");
        last = snr;
    }
    eprintln!("{report}");
    assert!(last > 18.0, "{report}");
}

#[test]
fn mp3_at_the_lower_mpeg_2_rates_and_in_mono() {
    let module = testmedia("trackers/space_debris.mod");
    let source = match &module {
        Some(m) => crate::music_export::render(m, "space_debris.mod", &[]).unwrap(),
        None => music(8.0, 44_100),
    };
    let source = &source[..source.len().min(2 * 44_100 * 12)];
    let mut report = String::new();
    for (rate, channels, kbps) in [(48_000.0, Channels::Stereo, 192u32), (32_000.0, Channels::Stereo, 128), (24_000.0, Channels::Stereo, 96), (22_050.0, Channels::Mono, 64), (16_000.0, Channels::Mono, 48), (11_025.0, Channels::Mono, 32), (8000.0, Channels::Mono, 24)] {
        let mut s = settings(Format::Mp3, rate, 16, channels);
        s.mp3_kbps = kbps;
        let e = encode(source, 44_100, &s).unwrap();
        let parsed = mp3_frames(&e.bytes);
        let info = crate::sound::info(&e.bytes, "x.mp3").unwrap();
        assert_eq!((f64::from(info.rate), info.channels), (rate, channels.count()), "{rate}");
        let back = decode(&e.bytes, "x.mp3", rate as u32);
        let want = prepare(source, 44_100, &s);
        let (snr, lag, gain) = snr_aligned(&want.channels[0], &left(&back), 3000);
        report += &format!("{rate} Hz {channels:?} {kbps} kbit/s: {} frames, SNR {snr:.1} dB, lag {lag}, gain {gain:.3}\n", parsed.len());
        assert!(snr > 12.0 && (gain - 1.0).abs() < 0.08, "{report}");
    }
    eprintln!("{report}");
}

#[test]
fn vorbis_pages_parse_and_the_sound_decodes() {
    let rate = 44_100;
    let frames = music(4.0, rate);
    let mut s = settings(Format::Vorbis, 44_100.0, 16, Channels::Stereo);
    s.vorbis_quality = 6.0;
    let e = encode_as(&s, &frames);
    let pages = vorbis::ogg::parse(&e.bytes).unwrap();
    assert!(pages.len() > 3);
    assert_eq!(pages[0].0 & 2, 2, "the first page begins the stream");
    assert_eq!(&pages[0].2[0][..7], b"\x01vorbis");
    assert_eq!(&pages[1].2[0][..7], b"\x03vorbis");
    assert_eq!(&pages[1].2[1][..7], b"\x05vorbis");
    let last = pages.last().unwrap();
    assert_eq!(last.0 & 4, 4, "the last page ends the stream");
    assert_eq!(last.1, 4 * 44_100);
    let granules: Vec<i64> = pages.iter().map(|p| p.1).collect();
    assert!(granules.windows(2).all(|w| w[0] <= w[1]));
    let info = crate::sound::info(&e.bytes, "x.ogg").unwrap();
    assert_eq!((info.rate, info.channels), (44_100, 2));
    let back = decode(&e.bytes, "x.ogg", 44_100);
    let (snr, lag, gain) = snr_aligned(&left(&frames), &left(&back), 3000);
    eprintln!("vorbis q6 on the test tones: SNR {snr:.1} dB, lag {lag}, gain {gain:.3}");
    assert_eq!(lag, 0);
    assert!((gain - 1.0).abs() < 0.05 && snr > 18.0, "{snr} {gain}");
    // Mono, other rates and silence.
    for (rate, channels) in [(22_050.0, Channels::Mono), (8000.0, Channels::Mono), (48_000.0, Channels::Stereo)] {
        let s = settings(Format::Vorbis, rate, 16, channels);
        let e = encode_as(&s, &frames);
        let info = crate::sound::info(&e.bytes, "x.ogg").unwrap();
        assert_eq!((f64::from(info.rate), info.channels), (rate, channels.count()));
        let back = decode(&e.bytes, "x.ogg", rate as u32);
        let want = prepare(&frames, 44_100, &s);
        let (snr, _, gain) = snr_aligned(&want.channels[0], &left(&back), 3000);
        assert!(snr > 12.0 && (gain - 1.0).abs() < 0.08, "{rate} {snr} {gain}");
    }
    let quiet = vec![0f32; 2 * 20_000];
    let e = encode_as(&settings(Format::Vorbis, 44_100.0, 16, Channels::Stereo), &quiet);
    assert!(decode(&e.bytes, "q.ogg", 44_100).iter().all(|v| v.abs() < 1e-4));
}

#[test]
fn vorbis_on_a_real_module_at_each_quality() {
    let Some(module) = testmedia("trackers/space_debris.mod") else { return };
    let frames = crate::music_export::render(&module, "space_debris.mod", &[]).unwrap();
    let frames = &frames[..frames.len().min(2 * 44_100 * 25)];
    let mut report = String::new();
    let (mut last_snr, mut last_size) = (0.0, 0);
    for q in [1.0f32, 3.0, 5.0, 7.0, 9.0] {
        let mut s = settings(Format::Vorbis, 44_100.0, 16, Channels::Stereo);
        s.vorbis_quality = q;
        let t = std::time::Instant::now();
        let e = encode(frames, 44_100, &s).unwrap();
        let took = t.elapsed().as_secs_f64();
        let back = decode(&e.bytes, "m.ogg", 44_100);
        let (snr, lag, gain) = snr_aligned(&left(frames), &left(&back), 3000);
        let kbit = e.bytes.len() as f64 * 8.0 / e.seconds / 1000.0;
        report += &format!("q{q}: {kbit:.1} kbit/s, SNR {snr:.1} dB, lag {lag}, gain {gain:.3}, {took:.1} s to make\n");
        assert!(snr > last_snr && e.bytes.len() > last_size, "{report}");
        (last_snr, last_size) = (snr, e.bytes.len());
    }
    eprintln!("{report}");
    assert!(last_snr > 25.0, "{report}");
}

/// Positions of sharp attacks in a mono signal: a 128-sample stretch much louder than the 1024 before it.
fn attacks(x: &[f32]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut p = 2048;
    while p + 1024 < x.len() {
        let e: f64 = x[p..p + 128].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / 128.0;
        let before: f64 = x[p - 1024..p].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / 1024.0;
        if e > 8.0 * before + 1e-6 && e > 2e-3 {
            out.push(p);
            p += 4096;
        } else {
            p += 64;
        }
    }
    out
}

/// The median error energy in the 570 samples before each attack against the attack's own energy, in dB; and how
/// many attacks there were.
fn pre_echo(src: &[f32], dec: &[f32], lag: usize) -> (usize, f64) {
    let mut v: Vec<f64> = attacks(src)
        .into_iter()
        .filter(|&p| p >= 700 && p + 600 + lag < dec.len())
        .map(|p| {
            let err: f64 = (p - 600..p - 30).map(|i| f64::from(dec[i + lag] - src[i]).powi(2)).sum();
            let sig: f64 = (p..p + 576).map(|i| f64::from(src[i]).powi(2)).sum();
            10.0 * (err.max(1e-12) / sig.max(1e-12)).log10()
        })
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v.len(), v.get(v.len() / 2).copied().unwrap_or(0.0))
}

#[test]
fn mp3_short_blocks_cut_the_pre_echo_before_drum_hits() {
    let Some(module) = testmedia("trackers/cgi-bass.it") else { return };
    let frames = crate::music_export::render(&module, "cgi-bass.it", &[]).unwrap();
    let frames = &frames[..frames.len().min(2 * 44_100 * 20)];
    let s = settings(Format::Mp3, 44_100.0, 16, Channels::Stereo);
    let p = prepare(frames, 44_100, &s);
    let mut report = String::new();
    for kbps in [128u32, 192] {
        let mut result = Vec::new();
        for switching in [false, true] {
            let bytes = mp3::encode_with(&p, kbps, switching).unwrap();
            let frames_found = mp3_frames(&bytes);
            let back = decode(&bytes, "x.mp3", 44_100);
            let (snr, lag, gain) = snr_aligned(&p.channels[0], &left(&back), 3000);
            let (n, echo) = pre_echo(&p.channels[0], &left(&back), lag);
            report += &format!("{kbps} kbit/s, {}: {} frames, SNR {snr:.1} dB, gain {gain:.3}, pre-echo {echo:.1} dB over {n} attacks\n", if switching { "short blocks" } else { "long only" }, frames_found.len());
            result.push((snr, echo, n));
        }
        assert!(result[1].2 > 20, "{report}");
        assert!(result[1].1 < result[0].1 - 3.0, "short blocks should cut the pre-echo: {report}");
        assert!(result[1].0 > result[0].0 - 1.5, "{report}");
    }
    eprintln!("{report}");
}

#[test]
fn vorbis_short_blocks_cut_the_pre_echo_before_drum_hits() {
    let Some(module) = testmedia("trackers/cgi-bass.it") else { return };
    let frames = crate::music_export::render(&module, "cgi-bass.it", &[]).unwrap();
    let frames = &frames[..frames.len().min(2 * 44_100 * 20)];
    let s = settings(Format::Vorbis, 44_100.0, 16, Channels::Stereo);
    let p = prepare(frames, 44_100, &s);
    let mut report = String::new();
    let mut result = Vec::new();
    for switching in [false, true] {
        let bytes = vorbis::encode_with(&p, 5.0, switching).unwrap();
        let pages = vorbis::ogg::parse(&bytes).unwrap();
        assert_eq!(pages.last().unwrap().1, p.frames() as i64);
        let back = decode(&bytes, "x.ogg", 44_100);
        let (snr, lag, gain) = snr_aligned(&p.channels[0], &left(&back), 3000);
        let (n, echo) = pre_echo(&p.channels[0], &left(&back), lag);
        let kbit = bytes.len() as f64 * 8.0 / p.seconds() / 1000.0;
        report += &format!("q5, {}: {kbit:.1} kbit/s, SNR {snr:.1} dB, lag {lag}, gain {gain:.3}, pre-echo {echo:.1} dB over {n} attacks\n", if switching { "short blocks" } else { "long only" });
        assert_eq!(lag, 0, "{report}");
        assert!((gain - 1.0).abs() < 0.05, "{report}");
        result.push((snr, echo, n));
    }
    eprintln!("{report}");
    assert!(result[1].2 > 20, "{report}");
    assert!(result[1].1 < result[0].1 - 2.0, "short blocks should cut the pre-echo: {report}");
    assert!(result[1].0 > result[0].0 - 1.5, "{report}");
}
