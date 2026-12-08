use super::*;

const RATE: f64 = 22_050.0;

fn quantise(v: &[f64]) -> Vec<i8> {
    v.iter().map(|x| (x / 256.0).round().clamp(-128.0, 127.0) as i8).collect()
}

fn snr(reference: &[f64], got: &[f64]) -> f64 {
    let sig: f64 = reference.iter().map(|v| v * v).sum();
    let err: f64 = reference.iter().zip(got).map(|(a, b)| (a - b) * (a - b)).sum();
    10.0 * (sig / err.max(1e-9)).log10()
}

fn sine(n: usize, f: f64, amp: f64) -> Vec<f64> {
    (0..n).map(|i| amp * (2.0 * PI * f * i as f64 / RATE).sin()).collect()
}

fn chirp(n: usize, f1: f64) -> Vec<f64> {
    let f0 = 100.0;
    let t = n as f64 / RATE;
    (0..n)
        .map(|i| {
            let s = i as f64 / RATE;
            29_000.0 * (2.0 * PI * (f0 * s + (f1 - f0) * s * s / (2.0 * t))).sin()
        })
        .collect()
}

fn piano(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let s = i as f64 / RATE;
            (1..=8).map(|h| 9000.0 / (h * h) as f64 * (-s * (1.5 + h as f64)).exp() * (2.0 * PI * 220.0 * h as f64 * s).sin()).sum::<f64>() * 2.2
        })
        .collect()
}

fn drum(n: usize) -> Vec<f64> {
    let mut seed = 12345u32;
    (0..n)
        .map(|i| {
            let s = i as f64 / RATE;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from(seed >> 16) / 32_768.0 - 1.0;
            let at = if i < 200 { 0.0 } else { 1.0 };
            at * (-(s - 200.0 / RATE) * 60.0).exp() * (14_000.0 * noise * 0.5 + 16_000.0 * (2.0 * PI * 90.0 * s).sin())
        })
        .collect()
}

fn plain() -> Options {
    Options { upsample: 1, dequantise: false, denoise: 0.0, normalise: false }
}

fn dq(denoise: f32) -> Options {
    Options { upsample: 1, dequantise: true, denoise, normalise: false }
}

fn as_f(r: &Restored) -> Vec<f64> {
    r.data.iter().map(|&v| f64::from(v)).collect()
}

fn gain_for(name: &str, original: &[f64], denoise: f32) -> f64 {
    let q = quantise(original);
    let before = snr(original, &as_f(&restore(&q, None, &plain())));
    let after = snr(original, &as_f(&restore(&q, None, &dq(denoise))));
    eprintln!("{name}: plain {before:.1} dB, restored {after:.1} dB (denoise {denoise}), +{:.1} dB", after - before);
    after - before
}

#[test]
fn fft_round_trip_and_tone() {
    let fft = Fft::new(256);
    let mut re: Vec<f64> = (0..256).map(|i| (2.0 * PI * 5.0 * i as f64 / 256.0).cos()).collect();
    let mut im = vec![0.0; 256];
    let start = re.clone();
    fft.run(&mut re, &mut im, false);
    assert!((re[5] - 128.0).abs() < 1e-9 && re[7].abs() < 1e-9);
    fft.run(&mut re, &mut im, true);
    assert!(re.iter().zip(&start).all(|(a, b)| (a - b).abs() < 1e-9));
}

#[test]
fn band_limited_signals_gain_at_least_six_db() {
    let n = 8192;
    for (name, signal) in [("sine", sine(n, 440.0, 30_000.0)), ("quiet sine", sine(n, 330.0, 9_000.0)), ("chirp to 1 kHz", chirp(n, 1000.0)), ("piano", piano(n))] {
        for denoise in [0.0, 0.3] {
            let g = gain_for(name, &signal, denoise);
            assert!(g >= 6.0, "{name} (denoise {denoise}) gained only {g:.1} dB");
        }
    }
}

#[test]
fn a_wide_chirp_gains_what_its_own_distortion_allows() {
    // A sweep to 2 kHz makes distortion all over 0 to 6 kHz, so there's less to take away than with a tone.
    for denoise in [0.0, 0.3] {
        let g = gain_for("chirp to 2 kHz", &chirp(8192, 2000.0), denoise);
        assert!(g >= 3.0, "gained only {g:.1} dB");
    }
}

#[test]
fn a_drum_burst_keeps_its_attack_and_gains_nothing_it_shouldnt_lose() {
    let n = 4096;
    let original = drum(n);
    let q = quantise(&original);
    let r = as_f(&restore(&q, None, &dq(0.3)));
    let g = gain_for("drum", &original, 0.3);
    assert!(g > -0.5, "the drum got worse by {g:.1} dB");
    // The attack: the first loud sample is where it was, give or take a few.
    let first = |v: &[f64]| v.iter().position(|x| x.abs() > 4000.0).unwrap();
    let (a, b) = (first(&original), first(&r));
    assert!(a.abs_diff(b) <= 3, "attack moved from {a} to {b}");
    // And the peak of the burst is kept to within a few percent.
    let peak = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    assert!((peak(&r) / peak(&original) - 1.0).abs() < 0.08);
}

#[test]
fn silence_stays_silent() {
    for options in [Options::default(), dq(0.5), Options { upsample: 4, ..Options::default() }] {
        let r = restore(&[0i8; 500], None, &options);
        assert!(r.data.iter().all(|&v| v == 0));
        assert_eq!(r.gain_db, 0.0);
    }
    // Silence before a sound stays silent there.
    let mut q = vec![0i8; 300];
    q.extend(quantise(&sine(1000, 500.0, 20_000.0)));
    let r = restore(&q, None, &dq(0.3));
    assert!(r.data[..200].iter().all(|v| v.abs() <= 40), "{:?}", &r.data[..200]);
}

#[test]
fn lengths_loops_and_pitch_after_upsampling() {
    let q = quantise(&sine(2000, 440.0, 25_000.0));
    for (up, shift) in [(1, 0), (2, 12), (4, 24)] {
        let o = Options { upsample: up, ..Options::default() };
        let r = restore(&q, None, &o);
        assert_eq!(r.data.len(), 2000 * up as usize);
        assert_eq!((r.looped, r.note_shift), (None, shift));
        let r = restore(&q, Some((500, 640)), &o);
        assert_eq!(r.data.len(), 1140 * up as usize);
        assert_eq!(r.looped, Some((500 * up as usize, 640 * up as usize)));
    }
    // The pitch: a 440 Hz sine at twice the rate crosses zero as often per second, so half as often per frame.
    let r = restore(&q, None, &Options { upsample: 2, ..Options::default() });
    let crossings = |v: &[i16]| v.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
    let base = crossings(&restore(&q, None, &Options { upsample: 1, ..Options::default() }).data);
    assert!(base.abs_diff(crossings(&r.data)) <= 1);
    // And the upsampled values at the old positions are the dequantised ones (no drift).
    let one = restore(&q, None, &Options { upsample: 1, normalise: false, denoise: 0.0, ..Options::default() });
    let two = restore(&q, None, &Options { upsample: 2, normalise: false, denoise: 0.0, ..Options::default() });
    assert!(one.data.iter().zip(two.data.iter().step_by(2)).all(|(a, b)| a == b));
}

#[test]
fn upsampling_interpolates_a_sine_closely() {
    let n = 4096;
    let fine: Vec<f64> = (0..2 * n).map(|i| 28_000.0 * (2.0 * PI * 440.0 * i as f64 / (2.0 * RATE)).sin()).collect();
    let q = quantise(&fine.iter().step_by(2).copied().collect::<Vec<_>>());
    let up = restore(&q, None, &Options { upsample: 2, dequantise: true, denoise: 0.0, normalise: false });
    let plain_up = restore(&q, None, &Options { upsample: 2, dequantise: false, denoise: 0.0, normalise: false });
    let (a, b) = (snr(&fine[100..2 * n - 100], &as_f(&up)[100..2 * n - 100]), snr(&fine[100..2 * n - 100], &as_f(&plain_up)[100..2 * n - 100]));
    eprintln!("sine upsampled x2: sinc only {b:.1} dB, restored {a:.1} dB");
    assert!(a > b + 5.0);
}

#[test]
fn loops_stay_seamless() {
    // A loop of exactly three cycles of a tone: the step at the loop point must be like any other step.
    let period = 100.0;
    let wave: Vec<f64> = (0..4000).map(|i| 24_000.0 * (2.0 * PI * i as f64 / period).sin() + 5_000.0 * (4.0 * PI * i as f64 / period).sin()).collect();
    let q = quantise(&wave);
    let (start, length) = (730, 600);
    for up in [1, 2, 4] {
        let r = restore(&q[..start + length], Some((start, length)), &Options { upsample: up, normalise: true, ..Options::default() });
        let (s, l) = r.looped.unwrap();
        let steps: Vec<i32> = (s..s + l).map(|i| (i32::from(r.data[if i + 1 == s + l { s } else { i + 1 }]) - i32::from(r.data[i])).abs()).collect();
        let at_seam = *steps.last().unwrap();
        let worst = *steps[..steps.len() - 1].iter().max().unwrap();
        eprintln!("loop x{up}: step at the seam {at_seam}, biggest elsewhere {worst}");
        assert!(at_seam <= worst + worst / 20 + 2, "x{up}: seam step {at_seam} against {worst}");
        // And the part before the loop runs into it without a jump.
        let join = (i32::from(r.data[s]) - i32::from(r.data[s - 1])).abs();
        assert!(join <= worst + worst / 20 + 2, "x{up}: join {join}");
    }
}

#[test]
fn normalise_uses_the_range_and_reports_the_gain() {
    let q = quantise(&sine(4000, 300.0, 3_000.0));
    let o = Options { upsample: 1, dequantise: true, denoise: 0.0, normalise: true };
    let r = restore(&q, None, &o);
    let peak = r.data.iter().map(|v| i32::from(v.abs())).max().unwrap();
    assert!((29_000..=29_400).contains(&peak), "{peak}");
    let want = 20.0 * (29_204.0f64 / 3_000.0).log10();
    assert!((f64::from(r.gain_db) - want).abs() < 1.0, "{} vs {want}", r.gain_db);
    // A DC offset goes.
    let off: Vec<i8> = q.iter().map(|&v| v.saturating_add(20)).collect();
    let r = restore(&off, None, &o);
    let mean = r.data.iter().map(|&v| f64::from(v)).sum::<f64>() / r.data.len() as f64;
    assert!(mean.abs() < 100.0, "{mean}");
    // A sample already full is not made louder.
    let loud = quantise(&sine(4000, 300.0, 32_500.0));
    assert!(restore(&loud, None, &o).gain_db < 0.5);
}

#[test]
fn tiny_and_odd_samples_dont_panic() {
    for n in [0usize, 1, 2, 3, 7, 31, 32, 33, 100] {
        let data: Vec<i8> = (0..n).map(|i| (i as i32 * 7 % 200 - 100) as i8).collect();
        for loop_ in [None, Some((0, n)), Some((n / 2, n / 2 + 1)), Some((n + 5, 4)), Some((0, 0))] {
            for up in [1, 2, 3, 4, 8] {
                let r = restore(&data, loop_, &Options { upsample: up, denoise: 1.0, ..Options::default() });
                assert!(r.data.len() >= n.min(1) || n == 0);
            }
        }
    }
}

#[test]
fn the_modules_in_testmedia_restore_cleanly() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../testmedia/trackers");
    let dir = if dir.exists() { dir } else { std::path::PathBuf::from("/mnt/h/Limoniter/testmedia/trackers") };
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut done = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !crate::protracker::named_as_module(&name) {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else { continue };
        let Ok(samples) = module_samples(&bytes, &name) else { continue };
        let jobs: Vec<_> = samples.iter().filter(|s| s.data.len() > 64).take(6).map(|s| (s.data.clone(), s.looped)).collect();
        let options = Options::default();
        for (job, r) in jobs.iter().zip(restore_all(&jobs, &options)) {
            assert_eq!(r.data.len(), job.0.len() * 2 - if let Some((s, l)) = job.1 { (job.0.len() - s - l) * 2 } else { 0 });
            let peak = r.data.iter().map(|v| i32::from(v.saturating_abs())).max().unwrap();
            assert!(peak <= 32_767);
            // No new energy above the band the sample had: the top quarter of the new spectrum, which the old
            // sample's Nyquist leaves empty, is well below the old band's content.
            let f: Vec<f32> = r.data.iter().map(|&v| f32::from(v)).collect();
            if f.len() >= 4096 && r.gain_db < 60.0 {
                let sp = spectrum(&f, 64);
                let low = sp[..32].iter().fold(f32::MIN, |m, v| m.max(*v));
                let high = sp[34..].iter().fold(f32::MIN, |m, v| m.max(*v));
                assert!(high < low - 30.0, "{name}: energy above the old band ({high} vs {low})");
            }
            if let Some((s, l)) = r.looped {
                let steps: Vec<i32> = (s..s + l).map(|i| (i32::from(r.data[if i + 1 == s + l { s } else { i + 1 }]) - i32::from(r.data[i])).abs()).collect();
                let worst = steps[..steps.len().saturating_sub(1)].iter().copied().max().unwrap_or(0);
                assert!(*steps.last().unwrap() <= worst * 2 + 600, "{name}: loop step");
            }
            done += 1;
        }
    }
    eprintln!("restored {done} module samples");
}
