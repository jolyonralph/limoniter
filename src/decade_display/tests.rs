use super::*;
use crate::theme_music::MusicPrefs;

const RATE: u32 = 44_100;

fn sine(hz: f32, level: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f32 / RATE as f32 * hz * std::f32::consts::TAU).sin() * level).collect()
}

fn levels(values: &[f32], peaks: &[f32]) -> Smoothed {
    let mut s = Smoothed::default();
    s.levels = values.to_vec();
    s.peaks = peaks.to_vec();
    s
}

#[test]
fn a_vu_needle_reaches_99_percent_in_300_ms_and_overshoots_a_little() {
    for dt in [0.001, 1.0 / 60.0, 1.0 / 30.0] {
        let mut needle = tape::Needle::default();
        let reading = tape::deflection_of_vu(0.0);
        let (mut t, mut reached, mut most) = (0.0, None, 0.0f32);
        while t < 3.0 {
            needle.step(reading, dt);
            t += dt;
            if reached.is_none() && needle.at >= reading * 0.99 {
                reached = Some(t);
            }
            most = most.max(needle.at);
        }
        let reached = reached.expect("the needle gets there");
        assert!((0.3 - reached).abs() <= 0.03 + dt, "{dt}: 99% at {reached} s");
        let overshoot = most / reading - 1.0;
        assert!((0.008..=0.016).contains(&overshoot), "{dt}: overshoot {overshoot}");
        assert!((needle.at - reading).abs() < 1e-3, "and it settles");
    }
}

#[test]
fn the_meters_read_0_vu_for_the_reference_level_and_fall_back_to_the_peg() {
    // A sine's RMS is its peak over the root of two.
    let tone = sine(1000.0, tape::REFERENCE * std::f32::consts::SQRT_2, 4096);
    let quiet = levels(&[], &[]);
    let mut meters = tape::Meters::default();
    let playing = Inputs { bands: [&quiet, &quiet], samples: [&tone, &tone], rate: RATE, playing: true };
    for _ in 0..30 {
        meters.advance(&playing, 1.0 / 30.0);
    }
    for needle in meters.needles {
        assert!((needle.at - tape::deflection_of_vu(0.0)).abs() < 0.02, "{needle:?}");
    }
    assert_eq!(tape::deflection_of_vu(3.0), 1.0, "+3 VU is the end of the scale");
    assert!((tape::deflection_of_vu(-20.0) - 0.0708).abs() < 1e-3, "and -20 VU a fourteenth of the way");
    let paused = Inputs { playing: false, ..playing };
    meters.advance(&paused, 1.0 / 30.0);
    assert!(meters.settling(), "a falling needle wants the window drawn again");
    for _ in 0..60 {
        meters.advance(&paused, 1.0 / 30.0);
    }
    assert!(meters.needles.iter().all(|n| n.at < 1e-3) && !meters.settling(), "at rest on the peg: {:?}", meters.needles);
}

/// When a dolphin leaps over `seconds` played at 30 frames a second, with a pause (from, for) if given.
fn leaps(seed: u64, seconds: f32, pause: Option<(f32, f32)>) -> Vec<f32> {
    let mut dolphin = car::Dolphin::new(seed);
    let mut out = Vec::new();
    let dt = 1.0 / 30.0;
    let mut t = 0.0;
    while t < seconds {
        let playing = !pause.is_some_and(|(from, len)| t >= from && t < from + len);
        if dolphin.advance(dt, playing) {
            out.push(t);
        }
        t += dt;
    }
    out
}

#[test]
fn the_dolphin_leaps_every_20_to_60_seconds_of_playing_from_its_seed() {
    let times = leaps(42, 900.0, None);
    assert_eq!(times, leaps(42, 900.0, None), "the same seed, the same leaps");
    assert_ne!(times, leaps(43, 900.0, None), "another seed, other leaps");
    assert!((900.0 / car::LATEST) as usize <= times.len() && times.len() <= (900.0 / car::SOONEST) as usize + 1, "{times:?}");
    let slack = 1.0 / 30.0 + 1e-3;
    assert!(times[0] >= car::SOONEST - slack && times[0] <= car::LATEST + slack, "{times:?}");
    for gap in times.windows(2).map(|w| w[1] - w[0]) {
        assert!((car::SOONEST - slack..=car::LATEST + slack).contains(&gap), "{gap} between leaps");
    }
    // Paused, the wait stands still: a hundred seconds' pause before the first leap puts it a hundred seconds later.
    let paused = leaps(42, 900.0, Some((5.0, 100.0)));
    assert!((paused[0] - times[0] - 100.0).abs() <= slack, "{} then {}", times[0], paused[0]);
    // A leap is in the air for a while, and comes down even when paused.
    let mut dolphin = car::Dolphin::new(7);
    dolphin.leap_now();
    assert!(dolphin.leaping());
    dolphin.advance(car::LEAP_SECONDS / 2.0, false);
    assert!(dolphin.leaping());
    dolphin.advance(car::LEAP_SECONDS / 2.0 + 0.01, false);
    assert!(!dolphin.leaping());
}

#[test]
fn the_skyline_stands_on_the_bands() {
    let rows = 12;
    let quiet = car::skyline(&[0.0; 8], &[0.0; 8], 60, rows, 0);
    assert!(quiet.iter().all(|b| (1..=3).contains(&b.height) && b.light == 0), "a low city in the quiet: {quiet:?}");
    assert!(quiet.iter().any(|b| b.height > 1), "of different heights");
    assert!(car::skyline(&[1.0; 8], &[1.0; 8], 60, rows, 0).iter().all(|b| b.height == rows));
    assert!(car::skyline(&[0.5; 8], &[0.5; 8], 60, rows, 0).iter().all(|b| b.height == rows / 2));
    // Only the buildings over a loud band rise; the rest keep their few floors.
    let mut bands = [0.0; 4];
    bands[2] = 0.75;
    let city = car::skyline(&bands, &bands, 40, rows, 0);
    for b in &city {
        let band = ((b.x as f32 + b.width as f32 / 2.0) / 40.0 * 4.0) as usize;
        if band == 2 {
            assert_eq!(b.height, 9, "{b:?}");
        } else {
            assert!(b.height <= 3, "{b:?}");
        }
    }
    assert!(city.windows(2).all(|w| w[1].x == w[0].x + w[0].width + 1), "side by side, a dot apart");
    assert!(city.last().is_some_and(|b| b.x + b.width <= 40));
    // A peak above a building hangs a light there.
    let lit = car::skyline(&[0.25; 4], &[0.75; 4], 40, rows, 0);
    assert!(lit.iter().all(|b| b.height == 3 && b.light == 9), "{lit:?}");
    // Low notes are at the left.
    let ramp: Vec<f32> = (0..10).map(|i| i as f32 / 9.0).collect();
    let rising = car::skyline(&ramp, &ramp, 80, rows, 0);
    assert!(rising.first().unwrap().height <= 3 && rising.last().unwrap().height >= rows - 1, "{rising:?}");
}

#[test]
fn the_strands_part_for_stereo_and_merge_smoothly_towards_mono() {
    let tone = sine(440.0, 0.5, 2048);
    let silent = vec![0.0; 2048];
    assert_eq!(spatial::separation(&tone, &tone), 0.0, "mono is one strand");
    assert_eq!(spatial::separation(&silent, &silent), 0.0, "and so is silence");
    assert_eq!(spatial::separation(&tone, &silent), 1.0, "one channel alone is as wide as it goes");
    assert!(spatial::separation(&tone, &sine(660.0, 0.5, 2048)) > 0.9, "two unrelated sounds are wide");
    let near: Vec<f32> = tone.iter().map(|s| s * 0.99).collect();
    let nearly = spatial::separation(&tone, &near);
    assert!(nearly > 0.0 && nearly < 0.01, "nearly mono is nearly one strand: {nearly}");
    // As the right fades from the left's level to nothing, the strands part steadily.
    let steps: Vec<f32> = (0..=10).map(|k| spatial::separation(&tone, &tone.iter().map(|s| s * (1.0 - k as f32 * 0.1)).collect::<Vec<_>>())).collect();
    assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{steps:?}");
    assert!(steps[1] < 0.05 && steps[10] == 1.0, "{steps:?}");
    // The ribbon eases from two strands to one when the sound turns mono, never jumping.
    let quiet = levels(&[0.0; 8], &[0.0; 8]);
    let mut ribbon = spatial::Ribbon::default();
    let wide = Inputs { bands: [&quiet, &quiet], samples: [&tone, &silent], rate: RATE, playing: true };
    for _ in 0..60 {
        ribbon.advance(&wide, 1.0 / 30.0);
    }
    assert!(ribbon.separation > 0.95, "{}", ribbon.separation);
    let mono = Inputs { samples: [&tone, &tone], ..wide };
    let mut before = ribbon.separation;
    for _ in 0..90 {
        ribbon.advance(&mono, 1.0 / 30.0);
        assert!(ribbon.separation <= before && before - ribbon.separation < 0.15, "{before} to {}", ribbon.separation);
        before = ribbon.separation;
    }
    assert!(ribbon.separation < 0.01);
}

#[test]
fn bass_billows_and_treble_ripples_from_their_own_bands() {
    let low = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let high = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0];
    assert_eq!(spatial::bass_and_treble([&low, &low]), (1.0, 0.0));
    let (bass, treble) = spatial::bass_and_treble([&high, &high]);
    assert_eq!(bass, 0.0);
    assert!(treble > 0.6, "{treble}");
    assert_eq!(spatial::bass_and_treble([&[], &[]]), (0.0, 0.0));
}

#[test]
fn the_waveform_scrolls_left_away_from_the_centre_playhead() {
    let mut waveform = pocket::Waveform::default();
    waveform.push(1.0);
    for _ in 0..10 {
        waveform.push(0.0);
    }
    let placed: Vec<(f32, f32)> = waveform.placed(100.0, 0.0).collect();
    assert_eq!(placed[0], (100.0, 0.0), "the newest is at the playhead");
    assert_eq!(placed.iter().find(|p| p.1 == 1.0).map(|p| p.0), Some(100.0 - 10.0 * pocket::PITCH), "ten columns on, the loud one is ten pitches left");
    waveform.push(0.0);
    assert_eq!(waveform.placed(100.0, 0.0).find(|p| p.1 == 1.0).map(|p| p.0), Some(100.0 - 11.0 * pocket::PITCH), "and one more moves it one more");
    assert_eq!(waveform.placed(100.0, 80.0).count(), 7, "what's gone past the left edge isn't drawn");
    // A second of playing makes thirty columns, from the sound; paused, it stands still.
    let mut waveform = pocket::Waveform::default();
    let loud = vec![0.5; 4096];
    for _ in 0..20 {
        waveform.advance([&loud, &loud], RATE, 0.05, true);
    }
    let columns = waveform.placed(10_000.0, 0.0).count();
    assert!((29..=30).contains(&columns), "{columns}");
    assert!(waveform.placed(10_000.0, 0.0).all(|(_, level)| (level - 0.5f32.powf(0.6)).abs() < 1e-4));
    for _ in 0..20 {
        waveform.advance([&loud, &loud], RATE, 0.05, false);
    }
    assert_eq!(waveform.placed(10_000.0, 0.0).count(), columns);
    // It keeps no more than it could ever show.
    for _ in 0..pocket::MOST_COLUMNS + 50 {
        waveform.push(0.2);
    }
    assert_eq!(waveform.placed(1e6, 0.0).count(), pocket::MOST_COLUMNS);
}

#[test]
fn the_1990s_analyser_climbs_through_its_colours_and_its_scope_holds_still() {
    assert_eq!(chunky::bar_rows(0.0), 0);
    assert_eq!(chunky::bar_rows(1.0), chunky::ROWS);
    assert_eq!(chunky::bar_rows(0.5), chunky::ROWS / 2);
    let (bottom, top) = (chunky::row_colour(0), chunky::row_colour(chunky::ROWS - 1));
    assert!(bottom.g() > bottom.r() * 2, "green at the foot: {bottom:?}");
    assert!(top.r() > top.g() * 2, "red at the top: {top:?}");
    let middle = chunky::row_colour(chunky::ROWS / 2);
    assert!(middle.r() > 150 && middle.g() > 150, "yellow between: {middle:?}");
    // The scope starts where the wave rises through zero, so it's the same picture from one moment to the next.
    let wave = sine(441.0, 0.8, 4096);
    let (now, later) = (chunky::scope_rows(&wave[13..]), chunky::scope_rows(&wave[37..]));
    assert!(now.iter().zip(&later).all(|(a, b)| a.abs_diff(*b) <= 1), "{now:?}\n{later:?}");
    assert!(now.iter().max().unwrap() - now.iter().min().unwrap() >= chunky::ROWS - 4, "the wave fills the well: {now:?}");
    assert!(chunky::scope_rows(&[]).iter().all(|r| *r == (chunky::ROWS - 1) / 2 || *r == chunky::ROWS / 2), "silence is a flat line");
}

#[test]
fn bands_are_gathered_by_their_loudest() {
    assert_eq!(regroup(&[0.1, 0.5, 0.2, 0.9], 2), vec![0.5, 0.9]);
    assert_eq!(regroup(&[0.3, 0.6], 4), vec![0.3, 0.3, 0.6, 0.6]);
    assert_eq!(regroup(&[], 3), vec![0.0; 3]);
}

#[test]
fn every_look_draws_at_silence_and_playing_at_any_width() {
    let ctx = egui::Context::default();
    let tone = sine(220.0, 0.6, 4096);
    let busy = levels(&[0.9, 0.7, 0.5, 0.3, 0.6, 0.8, 0.4, 0.2], &[1.0; 8]);
    let quiet = levels(&[], &[]);
    let mut state = State::new(3, None);
    for decade in Decade::ALL {
        for playing in [false, true] {
            for width in [60.0, 180.0, 480.0, 1500.0] {
                let (bands, samples): (&Smoothed, &[f32]) = if playing { (&busy, &tone) } else { (&quiet, &[]) };
                let inputs = Inputs { bands: [bands, bands], samples: [samples, samples], rate: RATE, playing };
                state.advance(decade, &inputs, 1.0 / 30.0);
                state.leap_now();
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(width, 60.0));
                    state.paint(ui, rect, decade, &inputs, playing);
                });
                let shapes = output.shapes.len();
                let expected = if decade == Decade::Eighties { 0 } else { 3 };
                assert!(shapes >= expected, "{decade:?} {width} {playing}: {shapes} shapes");
            }
        }
    }
}

#[test]
fn the_slider_picks_a_decade_by_its_stops() {
    let ctx = egui::Context::default();
    let mut decade = Decade::default();
    assert_eq!(decade, Decade::Eighties);
    let frame = |decade: &mut Decade, events: Vec<egui::Event>| {
        let mut rect = Rect::NOTHING;
        let _ = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| rect = slider(ui, decade).rect);
        rect
    };
    let rect = frame(&mut decade, Vec::new());
    let stop = rect.width() / Decade::ALL.len() as f32;
    for (i, want) in Decade::ALL.iter().enumerate().rev() {
        let at = pos2(rect.left() + stop * (i as f32 + 0.5), rect.center().y);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(&mut decade, vec![egui::Event::PointerMoved(at)]);
        frame(&mut decade, vec![button(true)]);
        frame(&mut decade, vec![button(false)]);
        assert_eq!(decade, *want);
    }
    let names: Vec<&str> = Decade::ALL.iter().map(|d| d.name()).collect();
    assert_eq!(names, ["Tape deck", "Text mode", "Winamp", "Car stereo", "Pocket player", "Spatial audio"]);
    let labels: Vec<&str> = Decade::ALL.iter().map(|d| d.label()).collect();
    assert_eq!(labels, ["1970s", "1980s", "1990s", "2000s", "2010s", "2020s"]);
}

#[test]
fn the_decade_is_kept_in_the_settings_and_is_the_1980s_by_default() {
    let prefs = MusicPrefs::default();
    assert_eq!(prefs.decade, Decade::Eighties, "nothing changes for anyone who doesn't move the slider");
    assert!(!prefs.decade_scope);
    for decade in Decade::ALL {
        for scope in [false, true] {
            let chosen = MusicPrefs { decade, decade_scope: scope, ..MusicPrefs::default() };
            let mut back = MusicPrefs::default();
            for line in chosen.to_settings().lines() {
                let (name, value) = line.split_once('=').unwrap();
                back.read(name, value);
            }
            assert_eq!(back, chosen);
            assert_eq!(Decade::from_id(decade.id()), Some(decade));
        }
    }
    // Settings from before the slider, or from a later Limoniter with a decade this one doesn't know, keep the 1980s.
    let mut older = MusicPrefs::default();
    assert!(older.read("spectrum_decade", "1960s"));
    assert_eq!(older.decade, Decade::Eighties);
}
