use super::*;

const RATE: f64 = 44_100.0;

/// Stereo, interleaved, from two channels.
fn interleave(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).flat_map(|(a, b)| [*a, *b]).collect()
}

fn tones(freqs: &[f64], seconds: f64) -> Vec<f32> {
    let n = (seconds * RATE) as usize;
    (0..n).map(|i| (freqs.iter().map(|f| (TAU * f * i as f64 / RATE).sin()).sum::<f64>() * 0.25 / freqs.len() as f64 * 2.0) as f32).collect()
}

/// The ways that keep the pitch.
const KEEPING: [Way; 2] = [Way::Steady, Way::Crisp];

/// Runs stereo sound through a stretcher at a speed, in blocks as the deck does, to the end.
fn run(way: Way, stereo: &[f32], speed: f64) -> Vec<f32> {
    let mut s = Stretcher::new(way, 2, RATE);
    s.set_speed(speed);
    let mut out = Vec::new();
    let mut block = vec![0.0f32; 1024];
    for chunk in stereo.chunks(4096) {
        s.push(chunk);
        loop {
            let n = s.pull(&mut block);
            out.extend_from_slice(&block[..n * 2]);
            if n == 0 {
                break;
            }
        }
    }
    s.finish_input();
    while !s.done() {
        let n = s.pull(&mut block);
        out.extend_from_slice(&block[..n * 2]);
        if n == 0 && !s.done() {
            break;
        }
    }
    out
}

fn left(stereo: &[f32]) -> Vec<f64> {
    stereo.as_chunks::<2>().0.iter().map(|f| f64::from(f[0])).collect()
}

fn right(stereo: &[f32]) -> Vec<f64> {
    stereo.as_chunks::<2>().0.iter().map(|f| f64::from(f[1])).collect()
}

/// How much of a stretch of sound is outside narrow bands around the frequencies it should have, in dB: the
/// distortion, smearing and warble a stretcher adds to steady notes.
fn noise_db(x: &[f64], from: usize, freqs: &[f64]) -> f64 {
    let size = 16_384;
    let fft = Fft::new(size);
    // A Blackman-Harris window: its own leakage is under -90 dB, so what's measured is the stretcher's.
    let window = |i: usize| {
        let a = TAU * i as f64 / size as f64;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let mut re: Vec<f64> = (0..size).map(|i| x.get(from + i).copied().unwrap_or(0.0) * window(i)).collect();
    let mut im = vec![0.0; size];
    fft.run(&mut re, &mut im, false);
    let (mut inside, mut outside) = (0.0, 0.0);
    for k in 1..size / 2 {
        let e = re[k] * re[k] + im[k] * im[k];
        let hz = k as f64 * RATE / size as f64;
        if freqs.iter().any(|f| (hz - f).abs() <= 12.0) {
            inside += e;
        } else {
            outside += e;
        }
    }
    10.0 * (outside / inside.max(1e-30)).log10()
}

#[test]
fn at_its_own_speed_the_sound_comes_through_as_it_was() {
    let mut seed = 7u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
    };
    let l: Vec<f32> = (0..30_000).map(|_| noise()).collect();
    let r: Vec<f32> = (0..30_000).map(|_| noise()).collect();
    let input = interleave(&l, &r);
    for way in Way::ALL {
        let out = run(way, &input, 1.0);
        assert_eq!(out.len(), input.len(), "the same length");
        let worst = out.iter().zip(&input).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "{way:?}: it differs by {worst}");
    }
}

#[test]
fn chords_stay_clean_and_in_tune_at_a_changed_speed() {
    // A major chord with an octave above, in both channels: what a beatmatched track is full of.
    let chord = [220.0, 277.18, 329.63, 440.0, 554.37];
    let x = tones(&chord, 6.0);
    let input = interleave(&x, &x);
    for (way, speed) in KEEPING.into_iter().flat_map(|w| [1.03, 0.97, 1.06].map(|s| (w, s))) {
        let new = left(&run(way, &input, speed));
        let n = noise_db(&new, 44_100, &chord);
        println!("STRETCHFIGURES {way:?} chord at {speed}: {n:.1} dB outside the notes");
        // (Crisp joins pieces of the original, which five bare sine waves show up more than any music does.)
        let most = if way == Way::Crisp { -15.0 } else { -50.0 };
        assert!(n < most, "{way:?} at {speed}: {n:.1} dB");
        // The length is the input's over the speed, and the notes are where they were.
        let expected = x.len() as f64 / speed;
        assert!((new.len() as f64 - expected).abs() < expected * 0.01, "{} against {expected}", new.len());
    }
    // One note alone keeps its pitch to well under a cent.
    let a = tones(&[440.0], 4.0);
    for way in KEEPING {
        let out = left(&run(way, &interleave(&a, &a), 1.05));
        let found = crate::sound_pitch::detect(&out[22_050..66_150].iter().map(|v| *v as f32).collect::<Vec<_>>(), RATE).expect("a pitch");
        assert!((found.hz - 440.0).abs() < 0.5, "{way:?}: {}", found.hz);
    }
}

/// Clicks every half a second (a short burst each), the drum hits of a beat.
fn clicks(seconds: f64) -> (Vec<f32>, Vec<usize>) {
    let n = (seconds * RATE) as usize;
    let mut x = vec![0.0f32; n];
    let mut at = Vec::new();
    let mut t = 11_025;
    while t + 200 < n {
        for j in 0..90 {
            x[t + j] = (0.8 * (-(j as f64) / 20.0).exp() * (TAU * 2_500.0 * j as f64 / RATE).sin()) as f32;
        }
        at.push(t);
        t += 22_050;
    }
    (x, at)
}

/// For each click: how much sound comes before it (from 30 ms to 4 ms before its peak), against the click itself.
fn pre_echo_db(x: &[f64]) -> (usize, f64) {
    let mut worst = f64::MIN;
    let mut found = 0;
    let mut i = 0;
    let loudest = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    while i < x.len() {
        if x[i].abs() > loudest * 0.3 {
            let peak = (i..(i + 200).min(x.len())).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap_or(i);
            let energy = |a: usize, b: usize| x[a.min(x.len())..b.min(x.len())].iter().map(|v| v * v).sum::<f64>();
            let before = energy(peak.saturating_sub(1323), peak.saturating_sub(176));
            let own = energy(peak.saturating_sub(40), peak + 160);
            worst = worst.max(10.0 * (before / own.max(1e-30)).log10());
            found += 1;
            i = peak + 8000;
        } else {
            i += 1;
        }
    }
    (found, worst)
}

#[test]
fn drum_hits_stay_single_and_sharp() {
    let (x, at) = clicks(6.0);
    let input = interleave(&x, &x);
    for (way, speed) in Way::ALL.into_iter().flat_map(|w| [1.04, 0.96].map(|s| (w, s))) {
        let (count, echo) = pre_echo_db(&left(&run(way, &input, speed)));
        println!("STRETCHFIGURES {way:?} clicks at {speed}: {count}, pre-echo {echo:.1} dB");
        assert_eq!(count, at.len(), "{way:?}: each hit once, at {speed}");
        assert!(echo < -24.0, "at {speed}: {echo:.1} dB before the hits");
    }
}

#[test]
fn the_stereo_picture_is_kept() {
    // The right channel a little behind the left (a sound to one side), and a second sound only on the right, in
    // opposite phase to the left's: the differences between the channels are what must survive.
    let n = (5.0 * RATE) as usize;
    let delay = 13usize;
    let l: Vec<f32> = (0..n).map(|i| (0.3 * (TAU * 330.0 * i as f64 / RATE).sin()) as f32).collect();
    let r: Vec<f32> = (0..n).map(|i| (0.3 * (TAU * 330.0 * i.saturating_sub(delay) as f64 / RATE).sin() - 0.2 * (TAU * 523.25 * i as f64 / RATE).sin()) as f32).collect();
    for way in KEEPING {
        let out = run(way, &interleave(&l, &r), 1.04);
        let (ol, or) = (left(&out), right(&out));
        // The phase between the channels at 330 Hz, from a stretch in the middle, as it was.
        let phase_at = |x: &[f64], hz: f64| {
            let (mut s, mut c) = (0.0, 0.0);
            for (i, v) in x[44_100..88_200].iter().enumerate() {
                let a = TAU * hz * i as f64 / RATE;
                s += v * a.sin();
                c += v * a.cos();
            }
            c.atan2(s)
        };
        let before = wrap(phase_at(&r.iter().map(|v| f64::from(*v)).collect::<Vec<_>>(), 330.0) - phase_at(&l.iter().map(|v| f64::from(*v)).collect::<Vec<_>>(), 330.0));
        let after = wrap(phase_at(&or, 330.0) - phase_at(&ol, 330.0));
        println!("STRETCHFIGURES stereo: phase between the channels {before:.3} before, {after:.3} after");
        assert!(wrap(after - before).abs() < 0.05, "{before} against {after}");
        // The sound only on the right stays off the left.
        assert!(noise_db(&ol, 44_100, &[330.0]) < -35.0, "{way:?}: the right's own note has leaked into the left");
    }
}

#[test]
fn the_position_says_where_the_sound_being_given_is_from_as_the_speed_moves() {
    let (x, at) = clicks(12.0);
    for way in Way::ALL {
        let mut s = Stretcher::new(way, 2, RATE);
        s.push(&interleave(&x, &x));
        s.finish_input();
        // Pulled a little at a time, as the deck does, with the position asked for each time and the speed moving as the
        // beat lock moves it (up to 5% fast and back).
        let (mut out, mut places) = (Vec::new(), Vec::new());
        let mut block = vec![0.0f32; 64 * 2];
        loop {
            s.set_speed(1.0 + 0.05 * ((out.len() as f64 / RATE) / 3.0).sin().abs());
            let place = s.position();
            let n = s.pull(&mut block);
            if n == 0 {
                break;
            }
            for j in 0..n {
                out.push(f64::from(block[j * 2]));
                places.push(place);
            }
        }
        // Each click's peak, in the input and in the output, and where the position said the output's was from.
        let peak_in = |t: usize| (t..t + 90).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap();
        let loudest = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let mut found = Vec::new();
        let mut i = 0;
        while i < out.len() {
            if out[i].abs() > loudest * 0.3 {
                let peak = (i..(i + 200).min(out.len())).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
                // The block's position moved on to the peak at about the speed of the moment.
                let block_start = peak - peak % 64;
                found.push(places[peak] + (peak - block_start) as f64 * 1.025);
                i = peak + 8000;
            } else {
                i += 1;
            }
        }
        assert_eq!(found.len(), at.len(), "{way:?}: every click comes out once");
        let worst = found.iter().zip(&at).map(|(p, t)| (p - peak_in(*t) as f64).abs()).fold(0.0, f64::max);
        println!("STRETCHFIGURES {way:?} position: furthest {:.2} ms from the click", worst / RATE * 1000.0);
        assert!(worst < 0.002 * RATE, "{way:?}: {:.2} ms out", worst / RATE * 1000.0);
    }
}

#[test]
fn a_speed_changed_as_it_plays_makes_no_click() {
    let x = tones(&[300.0], 8.0);
    for way in Way::ALL {
        let mut s = Stretcher::new(way, 2, RATE);
        s.push(&interleave(&x, &x));
        s.finish_input();
        let mut out = Vec::new();
        let mut block = vec![0.0f32; 512 * 2];
        let mut k = 0;
        loop {
            s.set_speed(if k % 7 < 3 { 1.0 } else { 1.0 + 0.002 * f64::from(k % 13) });
            let n = s.pull(&mut block);
            if n == 0 {
                break;
            }
            out.extend(block[..n * 2].as_chunks::<2>().0.iter().map(|f| f64::from(f[0])));
            k += 1;
        }
        // A steady sine's steepest step is 2π·300/44100 of its height; nothing much steeper appears.
        let steepest = TAU * 300.0 / RATE * 0.5;
        let worst = out[2048..out.len() - 4096].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        assert!(worst < steepest * 1.3, "{way:?}: {worst} against {steepest}");
    }
}

#[test]
fn a_minute_of_stereo_takes_a_fraction_of_a_second() {
    let x = tones(&[110.0, 440.0, 1234.0], 60.0);
    let input = interleave(&x, &x);
    for way in Way::ALL {
        let started = std::time::Instant::now();
        let out = run(way, &input, 1.03);
        let took = started.elapsed();
        println!("STRETCHFIGURES {way:?} a minute of stereo in {took:?}");
        assert!(out.len() > 2_500_000);
        // (Far more than it takes, for a busy machine: it only has to keep well ahead of the sound.)
        assert!(took < std::time::Duration::from_secs(20), "{way:?}: {took:?}");
    }
}

#[test]
fn hi_hats_over_a_held_chord_stay_sharp() {
    // A held chord, loud, with short hi-hat ticks (noise bursts from 6 kHz up, much quieter) every half a second:
    // a hit only in the top band.
    let n = (6.0 * RATE) as usize;
    let chord = tones(&[220.0, 277.18, 329.63], 6.0);
    let mut seed = 3u32;
    let mut hats = vec![0.0f64; n];
    let mut t = 11_025;
    let mut ticks = 0;
    while t + 600 < n {
        ticks += 1;
        let mut last = 0.0;
        for j in 0..500 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5;
            // A crude high pass: the difference of white noise.
            hats[t + j] = (white - last) * 0.25 * (-(j as f64) / 60.0).exp();
            last = white;
        }
        t += 22_050;
    }
    let x: Vec<f32> = chord.iter().zip(&hats).map(|(c, h)| c + *h as f32).collect();
    // The hats alone, out of the output: the top band (a sharp high pass, as the difference of differences).
    let top = |y: &[f64]| y.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect::<Vec<f64>>();
    for (way, speed) in KEEPING.into_iter().flat_map(|w| [1.03, 0.97].map(|s| (w, s))) {
        let out = left(&run(way, &interleave(&x, &x), speed));
        let (count, echo) = pre_echo_db(&top(&out));
        println!("STRETCHFIGURES {way:?} hats at {speed}: {count} found, smeared before them {echo:.1} dB");
        assert_eq!(count, ticks, "{way:?} at {speed}");
        // (The worst of them all: now and then Crisp has to join right at a hit.)
        let most = if way == Way::Crisp { -10.0 } else { -15.0 };
        assert!(echo < most, "{way:?} at {speed}: {echo:.1} dB");
    }
}

#[test]
fn the_turntable_moves_the_pitch_with_the_speed_and_adds_nothing() {
    let a = tones(&[440.0], 4.0);
    let out = left(&run(Way::Turntable, &interleave(&a, &a), 1.05));
    let noise = noise_db(&out, 44_100, &[462.0]);
    println!("STRETCHFIGURES Turntable a note at 1.05: {noise:.1} dB outside it");
    assert!(noise < -70.0, "{noise:.1} dB");
    assert!((out.len() as f64 - a.len() as f64 / 1.05).abs() < 3.0);
    // What has no room at the new speed is kept out, rather than folded back as a lower note.
    let high = tones(&[21_500.0], 2.0);
    let out = left(&run(Way::Turntable, &interleave(&high, &high), 1.1));
    let loudest = out[4410..out.len() - 4410].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(loudest < 0.05, "{loudest}");
}

#[test]
fn back_at_its_own_speed_the_sound_is_the_original_again() {
    // After a blend the track eases back to its own speed, and what the stretcher did to it must not stay.
    let x = tones(&[220.0, 277.18, 329.63, 1318.5], 24.0);
    for way in KEEPING {
        let mut s = Stretcher::new(way, 2, RATE);
        s.push(&interleave(&x, &x));
        s.finish_input();
        let mut block = vec![0.0f32; 2 * 4410];
        let mut worst = 0.0f64;
        for k in 0..200 {
            s.set_speed(if k < 40 { 1.04 } else { 1.0 });
            let from = s.position();
            let n = s.pull(&mut block);
            if k < 180 {
                continue;
            }
            for j in 0..n {
                worst = worst.max((f64::from(block[2 * j]) - f64::from(x[from.round() as usize + j])).abs());
            }
        }
        println!("STRETCHFIGURES {way:?} back at its own speed: {worst:.6} from the original");
        assert!(worst < 0.01, "{way:?}: {worst}");
    }
}

#[test]
fn each_way_is_kept_by_its_word() {
    for way in Way::ALL {
        assert_eq!(Way::from_word(way.word()), Some(way));
        assert!(!way.label().is_empty() && !way.about().is_empty());
    }
    assert_eq!(Way::from_word("wobbly"), None);
    assert_eq!(Way::default(), Way::Steady);
}
