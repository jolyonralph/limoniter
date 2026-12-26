use super::*;
use crate::theme_music::MusicPrefs;
use eframe::egui::{Color32, Vec2};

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
    // Each leap takes off somewhere in the first half of the display, from the same generator, and comes down exactly
    // half the width further on.
    let mut dolphin = car::Dolphin::new(42);
    let mut starts = Vec::new();
    for _ in 0..(900 * 30) {
        if dolphin.advance(1.0 / 30.0, true) {
            let (from, to) = dolphin.span(200.0);
            assert!((0.0..=100.0).contains(&from), "{from}");
            assert!((to - from - 100.0).abs() < 1e-3, "{from} to {to}");
            assert!(to <= 200.0);
            starts.push(from);
        }
    }
    assert_eq!(starts.len(), times.len());
    assert!(starts.windows(2).any(|w| w[0] != w[1]), "from different places: {starts:?}");
    assert!(starts.iter().any(|s| *s < 50.0) && starts.iter().any(|s| *s > 50.0), "{starts:?}");
    let mut again = Vec::new();
    let mut dolphin = car::Dolphin::new(42);
    for _ in 0..(900 * 30) {
        if dolphin.advance(1.0 / 30.0, true) {
            again.push(dolphin.span(200.0).0);
        }
    }
    assert_eq!(again, starts, "the same seed, the same places");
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
    // The ribbons ease apart for stereo and back together when the sound turns mono, never jumping.
    let quiet = levels(&[0.0; 8], &[0.0; 8]);
    let mut ribbons = spatial::Ribbons::new(1);
    let wide = Inputs { bands: [&quiet, &quiet], samples: [&tone, &silent], rate: RATE, playing: true };
    for _ in 0..60 {
        ribbons.advance(&wide, SpatialPrefs::default(), 1.0 / 30.0);
    }
    assert!(ribbons.separation > 0.95, "{}", ribbons.separation);
    let mono = Inputs { samples: [&tone, &tone], ..wide };
    let mut before = ribbons.separation;
    for _ in 0..90 {
        ribbons.advance(&mono, SpatialPrefs::default(), 1.0 / 30.0);
        assert!(ribbons.separation <= before && before - ribbons.separation < 0.15, "{before} to {}", ribbons.separation);
        before = ribbons.separation;
    }
    assert!(ribbons.separation < 0.01);
}

#[test]
fn each_ribbon_follows_its_own_part_of_the_spectrum() {
    // Forty bands, 60 Hz to 12 kHz: bass is the first seven, air the last five or so.
    let only = |from: usize, to: usize| -> Vec<f32> { (0..40).map(|b| if (from..to).contains(&b) { 0.9 } else { 0.0 }).collect() };
    let bass = spatial::band_energies(&only(0, 7), spatial::RIBBONS);
    assert!(bass[0] > 0.85 && bass[1..].iter().all(|e| *e < 0.05), "{bass:?}");
    let air = spatial::band_energies(&only(35, 40), spatial::RIBBONS);
    assert!(air[4] > 0.85 && air[..4].iter().all(|e| *e < 0.05), "{air:?}");
    let mids = spatial::band_energies(&only(17, 28), spatial::RIBBONS);
    assert!(mids[2] > 0.85 && mids[0] == 0.0 && mids[4] == 0.0, "{mids:?}");
    assert_eq!(spatial::band_energies(&[], spatial::RIBBONS), vec![0.0; spatial::RIBBONS]);
    // Every part has a band even when there are few.
    assert!(spatial::band_energies(&[1.0; 5], spatial::RIBBONS).iter().all(|e| *e == 1.0));
    // The ribbons' swings: the bass ribbon's grows with the bass, the others stay calm.
    let low = levels(&only(0, 7), &only(0, 7));
    let mut ribbons = spatial::Ribbons::new(2);
    let calm: Vec<f32> = (0..spatial::RIBBONS).map(|i| ribbons.amplitude(i)).collect();
    let inputs = Inputs { bands: [&low, &low], samples: [&[], &[]], rate: RATE, playing: true };
    for _ in 0..10 {
        ribbons.advance(&inputs, SpatialPrefs::default(), 1.0 / 30.0);
    }
    assert!(ribbons.strands[0].level > 0.85, "quick to follow: {}", ribbons.strands[0].level);
    assert!(ribbons.amplitude(0) > calm[0] * 4.0, "{} from {}", ribbons.amplitude(0), calm[0]);
    for (i, calm) in calm.iter().enumerate().skip(1) {
        assert!((ribbons.amplitude(i) - calm).abs() < 0.02, "ribbon {i}: {}", ribbons.amplitude(i));
    }
    // The colours drift with where the music's weight is.
    assert!(spatial::centroid(&only(0, 7)) < 0.1 && spatial::centroid(&only(35, 40)) > 0.9);
    assert_eq!(spatial::centroid(&[0.0; 8]), 0.5);
}

#[test]
fn a_beat_is_a_sudden_jump_and_sends_a_pulse_along_its_ribbon() {
    let dt = 1.0 / 30.0;
    let mut onsets = spatial::Onsets::default();
    let mut beats = Vec::new();
    // Quiet, then a hit in the bass, held: one beat, at the hit.
    for frame in 0..30 {
        let level = if frame < 10 { 0.1 } else { 0.7 };
        beats.push(onsets.feed(&[level, 0.1, 0.1, 0.1, 0.1], dt)[0]);
    }
    assert_eq!(beats.iter().filter(|b| **b).count(), 1, "{beats:?}");
    assert!(beats[10]);
    // A slow swell is no beat.
    let mut onsets = spatial::Onsets::default();
    assert!((0..60).all(|f| !onsets.feed(&[f as f32 / 60.0, 0.0, 0.0, 0.0, 0.0], dt)[0]));
    // Two hits closer together than the gap between beats are one beat; spaced further apart, two.
    let hits = |gap: usize| {
        let mut onsets = spatial::Onsets::default();
        (0..40).filter(|f| onsets.feed(&[if *f == 5 || *f == 5 + gap { 0.8 } else { 0.1 }, 0.0, 0.0, 0.0, 0.0], dt)[0]).count()
    };
    assert_eq!(hits(2), 1);
    assert_eq!(hits(12), 2);
    // Only the part that jumped has a beat.
    let mut onsets = spatial::Onsets::default();
    onsets.feed(&[0.1; 5], dt);
    assert_eq!(onsets.feed(&[0.1, 0.1, 0.1, 0.8, 0.1], dt), vec![false, false, false, true, false]);
    // On a beat the ribbon gets a pulse that runs along it, and a bloom that fades.
    let quiet = levels(&[0.0; 40], &[0.0; 40]);
    let hit = levels(&[0.9; 40], &[0.9; 40]);
    let mut ribbons = spatial::Ribbons::new(3);
    let before = Inputs { bands: [&quiet, &quiet], samples: [&[], &[]], rate: RATE, playing: true };
    ribbons.advance(&before, SpatialPrefs::default(), dt);
    ribbons.advance(&Inputs { bands: [&hit, &hit], ..before }, SpatialPrefs::default(), dt);
    assert!(ribbons.strands.iter().all(|s| s.pulses.len() == 1 && s.bloom > 0.8), "{:?}", ribbons.strands);
    let start = ribbons.strands[0].pulses[0];
    for _ in 0..10 {
        ribbons.advance(&Inputs { bands: [&hit, &hit], ..before }, SpatialPrefs::default(), dt);
    }
    assert!(ribbons.strands[0].pulses[0] > start + 0.3, "the pulse travels");
    assert!(ribbons.strands[0].bloom < 0.3, "the bloom is brief");
    assert!(ribbons.settling());
    // Paused, it all comes to rest.
    let paused = Inputs { playing: false, ..before };
    for _ in 0..300 {
        ribbons.advance(&paused, SpatialPrefs::default(), dt);
    }
    assert!(!ribbons.settling());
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
    assert!(waveform.placed(10_000.0, 0.0).all(|(_, level)| (level - 0.5).abs() < 1e-4));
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
fn the_1990s_analyser_climbs_through_the_classic_colours_as_limamp_draws_it() {
    // Row by row from the foot: green, then yellow and orange, then red at the top.
    let (foot, top) = (chunky::row_colour(0), chunky::row_colour(15));
    assert!(foot.g() > foot.r() * 3, "green at the foot: {foot:?}");
    assert!(top.r() > top.g() * 3, "red at the top: {top:?}");
    let middle = chunky::row_colour(8);
    assert!(middle.r() > 150 && middle.g() > 100 && middle.b() < 60, "yellow to orange between: {middle:?}");
    assert_eq!(chunky::row_colour(30), chunky::row_colour(15), "no row is past the top colour");
    // The background black, its dots dark grey, the peaks light grey, the scope's middle white.
    assert_eq!(chunky::colour(0), Color32::BLACK);
    let (dots, peaks) = (chunky::colour(1), chunky::colour(23));
    assert!(dots.r() < 60 && dots.g() < 60 && dots.b() < 60);
    assert!(peaks.r() == peaks.g() && peaks.g() == peaks.b() && peaks.r() > 120, "{peaks:?}");
    assert_eq!(chunky::colour(18), Color32::WHITE);
    // LimAmp's own analyser: a tone lifts its bars, and with nothing playing they fall to rest.
    let tone = sine(1000.0, 0.8, 4096);
    let quiet = levels(&[], &[]);
    let mut analysers = chunky::Analysers::default();
    let playing = Inputs { bands: [&quiet, &quiet], samples: [&tone, &tone], rate: RATE, playing: true };
    analysers.advance(&playing);
    assert!(analysers.channels.iter().all(|a| a.bars.iter().any(|b| *b > 8.0)) && analysers.settling());
    for _ in 0..80 {
        analysers.advance(&Inputs { playing: false, ..playing });
    }
    assert!(!analysers.settling());
}

#[test]
fn the_1990s_display_fills_whatever_space_it_has() {
    for (w, h) in [(640.0, 60.0), (300.0, 56.0), (1900.0, 70.0), (1000.0, 600.0), (200.0, 400.0), (90.0, 40.0)] {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(w, h));
            let l = chunky::layout(rect, ppp);
            assert!(((l.pixel * ppp).round() - l.pixel * ppp).abs() < 1e-3, "whole screen pixels: {l:?}");
            assert!(l.rows as f32 * l.pixel >= h - 0.01, "to the top: {w}x{h} {l:?}");
            for half in l.halves {
                let bars = (l.bars * 4 - 1) as f32 * l.pixel;
                assert!(bars <= half.width() + 0.01 && half.width() - bars < 5.0 * l.pixel, "from edge to middle, with less than a bar to spare: {w}x{h} {l:?}");
            }
            assert_eq!((l.halves[0].left(), l.halves[1].right()), (rect.left(), rect.right()));
            assert!(l.rows >= 16 || h < 16.0, "{l:?}");
        }
    }
    // More bars are more of the sound, not the same ones wider: two low notes a third apart are told apart.
    let (low, high) = (sine(110.0, 0.8, 4096), sine(140.0, 0.8, 4096));
    let quiet = levels(&[], &[]);
    let mut analysers = chunky::Analysers::default();
    let ctx = egui::Context::default();
    let inputs = Inputs { bands: [&quiet, &quiet], samples: [&low, &high], rate: RATE, playing: true };
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 60.0));
        chunky::paint(ui.painter(), rect, &mut analysers, &inputs, false);
    });
    analysers.advance(&inputs);
    let loudest = |a: &chunky::Analyser| a.bars.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap().0;
    assert!(analysers.channels[0].bars.len() > 40, "{}", analysers.channels[0].bars.len());
    assert!(loudest(&analysers.channels[0]) < loudest(&analysers.channels[1]));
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
                let controls = Controls { time: 3.0, length: Some(10.0), paused: !playing, looping: playing, volume: 60, muted: playing, scope: playing, car_colour: 3, keys: Default::default(), car_name: playing, remaining: playing, spatial: SpatialPrefs { aurora: width > 1000.0, immersive: playing, ..Default::default() } };
                state.advance(decade, &inputs, &controls, 1.0 / 30.0);
                state.leap_now();
                if width > 1000.0 {
                    state.faceplate_off();
                }
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(width, 60.0));
                    let shown = state.show(ui, rect, decade, &inputs, &controls);
                    assert!(shown.actions.is_empty());
                });
                let shapes = output.shapes.len();
                // The 1990s look is its black display and one mesh, of all its pixels: at least its dots, 8 rows of them.
                let expected = match decade {
                    Decade::Eighties => 0,
                    Decade::Nineties => 2,
                    _ => 3,
                };
                if decade == Decade::Nineties {
                    let pixels: usize = output.shapes.iter().map(|s| if let egui::Shape::Mesh(mesh) = &s.shape { mesh.vertices.len() / 4 } else { 0 }).sum();
                    assert!(pixels >= 8 * 12, "{width} {playing}: {pixels} pixels");
                }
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
    // The old switch is still read, and has no say: the display is always there.
    assert!(older.read("text_spectrum", "false"));
    assert_eq!(older, MusicPrefs::default());
    assert!(!MusicPrefs::default().to_settings().contains("text_spectrum"));
    // The colour and the volume are kept too, and kept in range.
    let chosen = MusicPrefs { car_colour: 5, preview_volume: 35, ..MusicPrefs::default() };
    let mut back = MusicPrefs::default();
    for line in chosen.to_settings().lines() {
        let (name, value) = line.split_once('=').unwrap();
        back.read(name, value);
    }
    assert_eq!((back.car_colour, back.preview_volume), (5, 35));
    assert_eq!((MusicPrefs::default().car_colour, MusicPrefs::default().preview_volume), (0, 100));
    back.read("spectrum_car_colour", "9");
    back.read("preview_volume", "250");
    assert_eq!((back.car_colour, back.preview_volume), (CAR_COLOURS as u8 - 1, 100));
}

#[test]
fn the_car_stereo_presets_light_the_display_in_six_colours() {
    assert_eq!(CAR_COLOURS, 6);
    let palettes: Vec<car::Palette> = (0..CAR_COLOURS as u8).map(car::palette).collect();
    for (i, p) in palettes.iter().enumerate() {
        assert_eq!(p.lit, car::COLOURS[i], "the outlines are the colour itself");
        // Windows dimmer, peak lights and the dolphin paler, the unlit dots darker: all of the same colour.
        let sum = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        assert!(sum(p.dim) < sum(p.lit) && sum(p.unlit) < sum(p.dim) && sum(p.background) < sum(p.unlit));
        assert!(sum(p.light) > sum(p.lit) && sum(p.sprite) >= sum(p.light));
    }
    let blue = palettes[0].lit;
    assert!(blue.b() > blue.r() && blue.b() > blue.g(), "the first is electric blue");
    let amber = palettes[2].lit;
    assert!(amber.r() > amber.g() && amber.g() > amber.b(), "the third amber");
    assert!(palettes.windows(2).all(|w| w[0].lit != w[1].lit), "each different");
    assert_eq!(car::palette(99), palettes[5], "out of range is the last");
}

#[test]
fn the_knob_turns_the_volume_a_detent_at_a_time_and_mutes() {
    assert_eq!(step_volume(50, 1), 55);
    assert_eq!(step_volume(50, -2), 40);
    assert_eq!(step_volume(52, 1), 55, "from between detents, to the next");
    assert_eq!(step_volume(52, -1), 50);
    assert_eq!(step_volume(95, 5), 100);
    assert_eq!(step_volume(5, -3), 0);
    assert_eq!(step_volume(0, 0), 0);
    assert_eq!(gain(100, false), 1.0);
    assert_eq!(gain(0, false), 0.0);
    assert_eq!(gain(100, true), 0.0, "muted is silent at any volume");
    assert!(gain(50, false) > 0.2 && gain(50, false) < 0.3, "a curve, so half is clearly quieter");
    // A drag round the knob: 270 degrees is the whole range, twenty detents; part of a detent waits for the rest.
    let mut car = car::Car::new(1);
    assert_eq!(car.turn(13.5 * 3.0 + 5.0, 0.0), 3);
    assert_eq!(car.turn(9.0, 0.0), 1, "the 5 left over and 9 more make one");
    assert_eq!(car.turn(-27.5, 0.0), -2);
    // The scroll wheel: a notch a detent.
    assert_eq!(car.turn(0.0, 2.0), 2);
    assert_eq!(car.turn(0.0, -0.5), 0);
    assert_eq!(car.turn(0.0, -0.6), -1);
    assert!(car.flash > 0.0 && car.settling(), "the volume shows on the display a moment");
    car.advance(2.0, false, false);
    assert!(!car.settling());
    // The display's font has what it needs: VOL, MUTE and the digits.
    for c in "VOLMUTE0123456789".chars() {
        assert!(!car::text_dots(&c.to_string()).is_empty(), "{c}");
    }
    assert_eq!(car::text_dots("I").len(), 3 + 1 + 1 + 1 + 3);
}

#[test]
fn the_faceplate_comes_off_and_goes_back() {
    let mut car = car::Car::new(4);
    assert!(!car.detached && car.off == 0.0);
    car.detach();
    assert!(car.settling(), "falling away");
    car.advance(0.2, false, false);
    assert!(car.off > 0.0 && car.off < 1.0);
    car.advance(0.5, false, false);
    assert_eq!(car.off, 1.0);
    assert!(!car.settling(), "off, and still");
    car.attach();
    car.advance(0.1, false, false);
    assert!(car.off < 1.0 && car.settling());
    car.advance(1.0, false, false);
    assert_eq!(car.off, 0.0);
    assert!(!car.settling());
}

#[test]
fn the_whole_waveform_is_the_loudest_of_each_stretch() {
    // A thousand frames in ten buckets: loud for the first half, quiet after.
    let frames: Vec<f32> = (0..1000).flat_map(|i| {
        let level = if i < 500 { 0.8 } else { 0.1 };
        let v = if i % 2 == 0 { level } else { -level * 0.5 };
        [v, -v]
    }).collect();
    let mut whole = pocket::Summary::new(1000, 10);
    whole.feed(&frames);
    let buckets = whole.finish();
    assert_eq!(buckets.len(), 10);
    assert!(buckets[..5].iter().all(|b| (b - 0.8).abs() < 1e-6) && buckets[5..].iter().all(|b| (b - 0.1).abs() < 1e-6), "{buckets:?}");
    // Fed in odd pieces, the same.
    let mut pieces = pocket::Summary::new(1000, 10);
    for chunk in frames.chunks(2 * 37) {
        pieces.feed(chunk);
    }
    assert_eq!(pieces.finish(), buckets);
    // A track that ends early (its file said it was longer) is spread over the whole waveform, not left with a
    // silent end; one that isn't a whole number of stretches keeps its end.
    let mut short = pocket::Summary::new(1000, 10);
    short.feed(&frames[..2 * 250]);
    assert_eq!(short.finish(), vec![0.8; 10]);
    let mut ragged = pocket::Summary::new(95, 10);
    ragged.feed(&[0.5; 2 * 95]);
    assert_eq!(ragged.finish(), vec![0.5; 10]);
    // The made-up music, worked out as the 2010s look does: its kick is loud all through.
    let overview = pocket::overview_of(demo::sound(), "Decades.wav", 10.0).expect("it plays");
    assert_eq!(overview.len(), pocket::BUCKETS);
    assert!(overview.iter().all(|b| *b > 0.05 && *b <= 1.0), "{:?}", &overview[pocket::BUCKETS - 10..]);
    assert!(overview.iter().any(|b| *b > 0.5), "the kicks stand out");
    // A click across the waveform is a time across the track.
    assert_eq!(pocket::time_at(150.0, 100.0, 200.0, 60.0), 15.0);
    assert_eq!(pocket::time_at(50.0, 100.0, 200.0, 60.0), 0.0);
    assert_eq!(pocket::time_at(900.0, 100.0, 200.0, 60.0), 60.0);
}

/// A field with the pointer at `at` (strip heights from the middle), as it is after a moment there.
fn pointed(at: Vec2) -> field::Field {
    let mut f = field::Field::default();
    for _ in 0..30 {
        f.advance(1.0 / 30.0, false);
        f.point(Some(at));
    }
    f.advance(1.0 / 30.0, false);
    f
}

#[test]
fn the_pointer_pulls_the_ribbons_towards_it_less_the_further_away_they_are() {
    assert_eq!(field::gravity(0.0), 1.0);
    assert!((field::gravity(field::PULL_REACH) - 0.5).abs() < 1e-6);
    let pulls: Vec<f32> = (0..20).map(|k| field::gravity(k as f32 * 0.25)).collect();
    assert!(pulls.windows(2).all(|w| w[1] < w[0]), "{pulls:?}");
    assert!(field::gravity(5.0) < 0.02);
    let f = pointed(vec2(0.0, 0.0));
    assert!(f.presence > 0.95);
    let (near, near_glow) = f.pull(vec2(0.3, 0.0));
    let (far, far_glow) = f.pull(vec2(3.0, 0.0));
    assert!(near.x < 0.0 && far.x < 0.0, "towards the pointer");
    assert!(near_glow > far_glow * 5.0, "the nearest strands glow brightest: {near_glow} {far_glow}");
    assert!(far.length() / 3.0 < near.length() / 0.3, "the pull falls away with distance");
    // A ribbon bends towards a pointer held above its middle; its ends, far from it, hardly move.
    let quiet = levels(&[0.0; 40], &[0.0; 40]);
    let inputs = Inputs { bands: [&quiet, &quiet], samples: [&[], &[]], rate: RATE, playing: false };
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 60.0));
    let mut ribbons = spatial::Ribbons::new(5);
    ribbons.advance(&inputs, SpatialPrefs::default(), 1.0 / 30.0);
    let before = ribbons.centre_line(0, area, SpatialPrefs::default(), 40);
    ribbons.field = pointed(vec2(0.0, -0.4));
    let after = ribbons.centre_line(0, area, SpatialPrefs::default(), 40);
    assert!(after[20].y < before[20].y - 3.0, "the middle rises to it: {} to {}", before[20].y, after[20].y);
    assert!((after[0] - before[0]).length() < (after[20] - before[20]).length() / 3.0);
    // When it leaves, the pull fades smoothly away, and then nothing moves.
    let mut f = pointed(vec2(0.5, 0.0));
    f.point(None);
    f.advance(1.0 / 30.0, false);
    assert!(f.presence > 0.5 && f.settling(false), "it fades rather than snapping: {}", f.presence);
    for _ in 0..120 {
        f.advance(1.0 / 30.0, false);
    }
    assert_eq!(f.presence, 0.0);
    assert!(!f.settling(false));
}

#[test]
fn a_quick_movement_leaves_a_wake_of_ripples_that_fades() {
    let mut f = field::Field::default();
    f.advance(1.0 / 60.0, false);
    f.point(Some(vec2(0.0, 0.0)));
    // Slowly about: no wake.
    for k in 1..30 {
        f.advance(1.0 / 60.0, false);
        f.point(Some(vec2(k as f32 * 0.01, 0.0)));
    }
    assert!(f.wakes.is_empty());
    // A flick: a wake, where the pointer got to.
    f.advance(1.0 / 60.0, false);
    f.point(Some(vec2(0.6, 0.0)));
    assert_eq!(f.wakes.len(), 1);
    assert!(f.wakes[0].strength > 0.5);
    let strengths: Vec<f32> = (0..16).map(|k| field::wake_strength(k as f32 * 0.1)).collect();
    assert!(strengths.windows(2).all(|w| w[1] < w[0]) && strengths[0] == 1.0);
    assert_eq!(field::wake_strength(field::WAKE_LIFE), 0.0);
    // Its ripples run along the ribbons from where it was left, and die away.
    f.advance(0.1, false);
    let front = 0.6 + 0.1 * field::WAKE_TRAVEL;
    let early = (0..40).map(|k| f.ripple(vec2(front - 0.5 + k as f32 * 0.025, 0.0)).abs()).fold(0.0, f32::max);
    assert!(early > 0.01, "{early}");
    for _ in 0..60 {
        f.advance(1.0 / 30.0, false);
    }
    assert!(f.wakes.is_empty() && f.ripple(vec2(1.0, 0.0)) == 0.0);
}

#[test]
fn a_click_sends_a_shockwave_out_from_where_it_was() {
    let mut f = field::Field::default();
    let origin = vec2(1.0, 0.2);
    f.click(origin);
    f.advance(0.3, false);
    let radius = field::shock_radius(0.3);
    assert!((radius - 0.3 * field::SHOCK_TRAVEL).abs() < 1e-6);
    // Strongest on its ring, pushing outwards from the click; little at the middle or far beyond.
    let on_ring = origin + vec2(radius, 0.0);
    let (push, lit) = f.shove(on_ring);
    assert!(push.x > 0.0 && lit > 0.4, "{push:?} {lit}");
    assert!(f.shove(origin + vec2(0.05, 0.0)).0.length() < push.length() / 10.0);
    assert!(f.shove(origin + vec2(radius + 1.5, 0.0)).0.length() < push.length() / 10.0);
    let along: Vec<f32> = (0..30).map(|k| field::shock_push(k as f32 * 0.1, 0.3)).collect();
    let peak = along.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    assert!((peak as f32 * 0.1 - radius).abs() <= 0.1, "{peak}");
    assert!(field::shock_push(field::shock_radius(0.1), 0.1) > field::shock_push(field::shock_radius(0.8), 0.8), "weaker as it spreads");
    for _ in 0..40 {
        f.advance(1.0 / 30.0, false);
    }
    assert!(f.shocks.is_empty());
}

#[test]
fn a_drag_turns_the_field_in_depth_and_it_eases_back() {
    let mut f = field::Field::default();
    f.drag(0.3, 0.1);
    for _ in 0..30 {
        f.advance(1.0 / 30.0, false);
    }
    assert_eq!((f.yaw, f.pitch), (0.3, 0.1), "held while dragging");
    f.drag(5.0, -5.0);
    assert_eq!((f.yaw, f.pitch), (field::MOST_YAW, -field::MOST_PITCH), "within limits");
    f.release();
    f.advance(0.4, false);
    assert!(f.yaw < field::MOST_YAW * 0.5 && f.yaw > 0.0, "easing back: {}", f.yaw);
    assert!(f.settling(false));
    for _ in 0..90 {
        f.advance(1.0 / 30.0, false);
    }
    assert!(f.yaw.abs() < 0.01 && f.pitch.abs() < 0.01 && !f.settling(false));
    // Turned, it's a real projection: one end comes nearer and looks bigger, the other goes back.
    let mut turned = field::Field::default();
    turned.drag(0.5, 0.0);
    let view = field::View::new(pos2(300.0, 30.0), 600.0, 60.0, &turned);
    let (right, near) = view.project([250.0, 0.0, 0.0]);
    let (left, far) = view.project([-250.0, 0.0, 0.0]);
    assert!(near != far && (near > 1.0) != (far > 1.0), "{near} {far}");
    assert!((right.x - 300.0).abs() != (300.0 - left.x).abs());
    // Pitched, strands at different depths part up and down.
    let mut pitched = field::Field::default();
    pitched.drag(0.0, 0.4);
    let view = field::View::new(pos2(300.0, 30.0), 600.0, 60.0, &pitched);
    assert!((view.project([0.0, 0.0, 30.0]).0.y - view.project([0.0, 0.0, -30.0]).0.y).abs() > 10.0);
}

#[test]
fn the_scroll_wheel_pushes_the_strands_back_or_brings_them_forward_within_limits() {
    let mut f = field::Field::default();
    f.scroll(-2.0);
    assert!((f.depth_wanted - 2.0 * field::DEPTH_STEP).abs() < 1e-6, "down pushes back");
    f.scroll(-100.0);
    assert_eq!(f.depth_wanted, field::DEEPEST);
    f.scroll(100.0);
    assert_eq!(f.depth_wanted, field::NEAREST);
    for _ in 0..90 {
        f.advance(1.0 / 30.0, false);
    }
    assert!((f.depth - field::NEAREST).abs() < 0.01);
    let scale = |depth: f32| {
        let mut f = field::Field::default();
        f.depth = depth;
        field::View::new(pos2(0.0, 0.0), 600.0, 60.0, &f).project([0.0, 0.0, 0.0]).1
    };
    assert!(scale(field::DEEPEST) < 1.0 && scale(field::NEAREST) > 1.0 && scale(0.0) == 1.0);
}

#[test]
fn head_tracking_leans_the_field_towards_the_pointer() {
    let mut f = field::Field::default();
    for _ in 0..60 {
        f.point(Some(vec2(3.0, 0.5)));
        f.advance(1.0 / 30.0, true);
    }
    assert!(f.yaw > 0.2 && f.pitch > 0.1, "{} {}", f.yaw, f.pitch);
    let mut plain = field::Field::default();
    for _ in 0..60 {
        plain.point(Some(vec2(3.0, 0.5)));
        plain.advance(1.0 / 30.0, false);
    }
    assert_eq!((plain.yaw, plain.pitch), (0.0, 0.0), "without it, only a drag turns the field");
    // The pointer gone, it straightens up.
    f.point(None);
    for _ in 0..90 {
        f.advance(1.0 / 30.0, true);
    }
    assert!(f.yaw.abs() < 0.01);
}

#[test]
fn each_option_changes_what_the_ribbons_do() {
    let bands = levels(&[0.6; 40], &[0.6; 40]);
    let inputs = Inputs { bands: [&bands, &bands], samples: [&[], &[]], rate: RATE, playing: true };
    // Immersive: eight ribbons, each from its own finer part of the spectrum.
    let mut ribbons = spatial::Ribbons::new(9);
    let immersive = SpatialPrefs { immersive: true, ..Default::default() };
    assert_eq!((SpatialPrefs::default().ribbons(), immersive.ribbons()), (5, 8));
    ribbons.advance(&inputs, immersive, 1.0 / 30.0);
    assert_eq!(ribbons.strands.len(), 8);
    assert_eq!(spatial::band_energies(&[0.5; 40], 8).len(), 8);
    ribbons.advance(&inputs, SpatialPrefs::default(), 1.0 / 30.0);
    assert_eq!(ribbons.strands.len(), 5);
    // Adaptive: the cover's dominant colours, or the ribbons' own without a cover (or with a grey one).
    let red_and_blue: Vec<u8> = (0..64).flat_map(|i| if i < 40 { [220, 30, 30, 255] } else { [30, 40, 220, 255] }).collect();
    let colours = spatial::dominant_colours(&red_and_blue);
    assert_eq!(colours.len(), 2, "{colours:?}");
    assert!(colours[0].h < 0.03 || colours[0].h > 0.97, "the most of it first: red, {}", colours[0].h);
    assert!((colours[1].h - 0.66).abs() < 0.04, "then blue, {}", colours[1].h);
    assert!(spatial::dominant_colours(&[128; 64 * 4]).is_empty(), "grey gives none");
    let adaptive = SpatialPrefs { adaptive: true, ..Default::default() };
    assert!(spatial::palette(adaptive, Some(&colours)).is_some());
    assert!(spatial::palette(SpatialPrefs::default(), Some(&colours)).is_none(), "only when chosen");
    assert!(spatial::palette(adaptive, None).is_none() && spatial::palette(adaptive, Some(&[])).is_none(), "iridescent without a cover");
    // Calm, balanced, energetic: the swing, the pulse and the sparks.
    let swing = |energy: spatial::Energy| {
        let mut r = spatial::Ribbons::new(1);
        let prefs = SpatialPrefs { energy, ..Default::default() };
        for _ in 0..20 {
            r.advance(&inputs, prefs, 1.0 / 30.0);
        }
        r.amplitude(0)
    };
    let (calm, balanced, energetic) = (swing(spatial::Energy::Calm), swing(spatial::Energy::Balanced), swing(spatial::Energy::Energetic));
    assert!(calm < balanced && balanced < energetic, "{calm} {balanced} {energetic}");
    assert!(spatial::Energy::Calm.pulse() < spatial::Energy::Energetic.pulse());
    let sparks = |energy: spatial::Energy| {
        let treble = levels(&[0.9; 40], &[0.9; 40]);
        let mut r = spatial::Ribbons::new(4);
        let prefs = SpatialPrefs { energy, ..Default::default() };
        let mut most = 0;
        for _ in 0..60 {
            r.advance(&Inputs { bands: [&treble, &treble], ..inputs }, prefs, 1.0 / 30.0);
            most = most.max(r.sparkles());
        }
        most
    };
    assert!(sparks(spatial::Energy::Calm) < sparks(spatial::Energy::Energetic), "{} {}", sparks(spatial::Energy::Calm), sparks(spatial::Energy::Energetic));
    assert_eq!(spatial::Energy::Calm.next().next().next(), spatial::Energy::Calm);
    // Aurora: the ribbons hang down the glass rather than running across it.
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 60.0));
    let mut r = spatial::Ribbons::new(2);
    let aurora = SpatialPrefs { aurora: true, ..Default::default() };
    r.advance(&inputs, aurora, 1.0 / 30.0);
    let span = |line: &[Pos2]| {
        let (xs, ys): (Vec<f32>, Vec<f32>) = line.iter().map(|p| (p.x, p.y)).unzip();
        (xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max) - ys.iter().copied().fold(f32::MAX, f32::min))
    };
    let (across, down) = span(&r.centre_line(2, area, aurora, 30));
    assert!(down > 40.0 && across < down, "a curtain: {across} across, {down} down");
    let (across, down) = span(&r.centre_line(2, area, SpatialPrefs::default(), 30));
    assert!(across > 400.0 && down < across / 4.0, "a ribbon: {across} across, {down} down");
    // Head tracking: the pill's option is what the field leans with.
    let head = SpatialPrefs { head_tracking: true, ..Default::default() };
    let mut r = spatial::Ribbons::new(3);
    for _ in 0..40 {
        r.field.point(Some(vec2(-3.0, 0.0)));
        r.advance(&inputs, head, 1.0 / 30.0);
    }
    assert!(r.field.yaw < -0.2);
}

#[test]
fn the_spatial_options_are_kept_in_the_settings() {
    let defaults = SpatialPrefs::default();
    assert_eq!((defaults.head_tracking, defaults.immersive, defaults.adaptive, defaults.energy, defaults.aurora), (false, false, false, spatial::Energy::Balanced, false));
    for bits in 0..32u8 {
        let chosen = SpatialPrefs { head_tracking: bits & 1 != 0, immersive: bits & 2 != 0, adaptive: bits & 4 != 0, energy: [spatial::Energy::Calm, spatial::Energy::Balanced, spatial::Energy::Energetic][usize::from(bits % 3)], aurora: bits & 16 != 0 };
        let prefs = MusicPrefs { spatial: chosen, ..MusicPrefs::default() };
        let mut back = MusicPrefs::default();
        for line in prefs.to_settings().lines() {
            let (name, value) = line.split_once('=').unwrap();
            assert!(back.read(name, value), "{name}");
        }
        assert_eq!(back.spatial, chosen);
    }
    let mut odd = SpatialPrefs::default();
    assert!(odd.read("spatial_energy", "furious"));
    assert_eq!(odd.energy, spatial::Energy::Balanced, "an energy it doesn't know is left as it was");
    // Each pill changes its own option, and the energy pill goes round the three.
    let mut prefs = SpatialPrefs::default();
    for pill in spatial::OPTIONS {
        let next = pill.toggled(prefs);
        assert_ne!(next, prefs, "{pill:?}");
        prefs = next;
    }
    assert!(prefs.head_tracking && prefs.immersive && prefs.adaptive && prefs.aurora && prefs.energy == spatial::Energy::Energetic);
}

#[test]
fn zero_springs_each_wheel_back_by_its_nearer_way() {
    let mut deck = deck::Deck::default();
    let keys = deck::Keys::default();
    let began = deck::Zeroing::new([1.0, 8.0, 5.5]);
    assert_eq!(began.left(), [1.0, -2.0, -4.5], "down from 1, and up through 9 from 8");
    assert!(!deck.settling(keys));
    deck.zero(100.0);
    assert!(deck.reset == 100.0 && deck.settling(keys), "it's drawn until they've landed");
    for _ in 0..40 {
        deck.advance(1.0 / 60.0, keys);
    }
    assert!(!deck.settling(keys));
}

#[test]
fn rewinding_stops_at_the_next_000_back() {
    assert!((deck::rewind_stop(120.0, 50.0) - 50.0).abs() < 1e-6);
    // At 000, or before where it was set, it goes on to the start of the tape.
    assert_eq!(deck::rewind_stop(50.0, 50.0), 0.0);
    assert_eq!(deck::rewind_stop(30.0, 50.0), 0.0);
    assert_eq!(deck::rewind_stop(30.0, 0.0), 0.0);
    // A long tape's counter has been right round, and it's 000 there too.
    let stop = deck::rewind_stop(3600.0, 100.0);
    let reads = deck::counter(stop, 100.0);
    assert!(stop > 2000.0 && (reads < 1e-6 || reads > 1000.0 - 1e-6), "{stop} {reads}");
}

#[test]
fn the_tape_counter_counts_reel_turns_from_where_it_was_set() {
    // About one every two seconds at first, slowing as the take-up reel fills.
    let start = deck::reel_turns(1.0) - deck::reel_turns(0.0);
    let later = deck::reel_turns(1801.0) - deck::reel_turns(1800.0);
    assert!((0.55..=0.6).contains(&start), "{start}");
    assert!((0.4..=0.45).contains(&later), "{later}");
    assert_eq!(deck::reel_turns(0.0), 0.0);
    // Set to 000 at a place, it reads the turns since; rewound past it, it goes round to 999 and below.
    assert_eq!(deck::counter(100.0, 100.0), 0.0);
    let ahead = deck::counter(160.0, 100.0);
    assert!((30.0..=35.0).contains(&ahead), "{ahead}");
    let behind = deck::counter(95.0, 100.0);
    assert!((996.0..1000.0).contains(&behind), "{behind}");
    // 999 wraps round to 000.
    let far = deck::counter(3000.0 + 900.0, 0.0);
    assert!(far < 1000.0 && deck::reel_turns(3900.0) > 1000.0);
    // Set so as to read a number, it does.
    for (position, reading) in [(600.0, 0.0), (600.0, 98.8), (600.0, 512.25), (2.0, 98.8)] {
        let reset = deck::reset_for(position, reading);
        assert!((deck::counter(position, reset) - reading).abs() < 1e-6, "{position} {reading}");
    }
}

#[test]
fn the_counter_wheels_roll_into_the_next_digit_and_carry() {
    assert_eq!(deck::wheels(0.0), [0.0, 0.0, 0.0]);
    assert_eq!(deck::wheels(98.5), [0.0, 9.0, 8.5], "the units wheel turns smoothly, mid-count too");
    let rolling = deck::wheels(98.875);
    assert!((rolling[2] - 8.875).abs() < 1e-4 && rolling[1] == 9.0, "{rolling:?}: the tens wait for the carry");
    let carrying = deck::wheels(99.9);
    assert!((carrying[2] - 9.9).abs() < 1e-3 && (carrying[1] - 9.9).abs() < 1e-3 && (carrying[0] - 0.9).abs() < 1e-3, "{carrying:?}: the others are dragged round with the units, at its speed");
    // The tens start turning as the units leave 9, and not before.
    assert_eq!(deck::wheels(18.99)[1], 1.0);
    assert!((deck::wheels(19.25)[1] - 1.25).abs() < 1e-4);
    assert_eq!(deck::wheels(98.99)[0], 0.0, "the hundreds wait for 99");
    assert_eq!(deck::wheels(100.0), [1.0, 0.0, 0.0]);
    let top = deck::wheels(999.95);
    assert!(top.iter().all(|w| *w > 9.5), "{top:?}: all three rolling round to 000");
}

#[test]
fn the_deck_keys_latch_as_a_decks_do() {
    use deck::{Key, Keys};
    let stopped = Keys::default();
    let playing = stopped.press(Key::Play);
    assert!(playing.play && playing.playing() && playing.down(Key::Play));
    // PAUSE latches and holds the tape; again, and it lets go.
    let paused = playing.press(Key::Pause);
    assert!(paused.down(Key::Pause) && paused.down(Key::Play) && !paused.playing());
    assert!(paused.press(Key::Pause).playing());
    // STOP lets every key up, and itself never stays down.
    let wound = playing.press(Key::Pause).press(Key::FFwd);
    assert_eq!(wound.press(Key::Stop), Keys::default());
    assert!(!Keys::default().press(Key::Stop).down(Key::Stop));
    // REW lets PLAY up and winds; PLAY then stops the winding and plays.
    let rewinding = playing.press(Key::Rew);
    assert_eq!((rewinding.wind, rewinding.play), (-1, false));
    assert!(rewinding.down(Key::Rew) && !rewinding.playing());
    let back = rewinding.press(Key::Play);
    assert!(back.playing() && back.wind == 0);
    // The same winding key again lets it up; the other turns the winding round.
    assert_eq!(rewinding.press(Key::Rew).wind, 0);
    assert_eq!(rewinding.press(Key::FFwd).wind, 1);
    // What a press let up, for its lighter clunk.
    assert!(rewinding.released_by(rewinding.press(Key::Stop)));
    assert!(!stopped.released_by(stopped.press(Key::Play)));
    // A key goes down over a few frames and springs back up.
    let mut keys = deck::Deck::default();
    keys.advance(0.04, playing);
    assert!(keys.travel[1] > 0.0 && keys.travel[1] < 1.0 && keys.settling(playing));
    keys.advance(0.2, playing);
    assert_eq!(keys.travel[1], 1.0);
    assert!(!keys.settling(playing));
    keys.stop_pressed();
    keys.advance(0.1, stopped);
    assert!(keys.travel[2] > 0.5, "STOP is down a moment");
    keys.advance(0.4, stopped);
    assert_eq!(keys.travel, [0.0; 5], "and every key is up");
}

#[test]
fn the_head_unit_shows_artist_and_song_as_a_2000s_one_would() {
    let track = |artist: &str, title: &str| Track { title: title.to_string(), artist: artist.to_string(), tagged: true };
    assert_eq!(car::head_unit_text(&track("Björk", "Jóga")), "Bj?rk - J?ga");
    assert_eq!(car::head_unit_text(&track("Sigur Rós", "Hoppípolla")), "Sigur R?s - Hopp?polla");
    assert_eq!(car::head_unit_text(&track("坂本龍一", "Merry Christmas Mr. Lawrence")), "???? - Merry Christmas ");
    assert_eq!(car::head_unit_text(&track("Daft Punk", "One More Time 🎉")), "Daft Punk - One More Time ?");
    // Each part cut to 16 on its own, after the replacing: exactly 16 kept, 17 cut.
    assert_eq!(car::head_unit_text(&track("ABCDEFGHIJKLMNOP", "abcdefghijklmnopq")), "ABCDEFGHIJKLMNOP - abcdefghijklmnop");
    assert_eq!(car::head_unit_text(&track("ééééééééééééééééé", "x")), "???????????????? - x");
    // Missing parts.
    assert_eq!(car::head_unit_text(&track("", "Song")), "Song");
    assert_eq!(car::head_unit_text(&track("Artist", "")), "Artist");
    assert_eq!(car::head_unit_text(&Track { title: "file name".into(), artist: String::new(), tagged: false }), "TRACK 01");
    assert_eq!(car::head_unit_text(&track("", "")), "TRACK 01");
    // The playing time: m:ss, and mm:ss from ten minutes.
    assert_eq!(car::head_unit_time(0.0), "0:00");
    assert_eq!(car::head_unit_time(65.4), "1:05");
    assert_eq!(car::head_unit_time(605.0), "10:05");
    // The lettering has every printable character, and stands a `?` in for anything else.
    for c in ' '..='~' {
        assert!(c == ' ' || !car::wide_dots(&c.to_string()).is_empty(), "{c:?}");
    }
    assert_eq!(car::wide_dots("é"), car::wide_dots("?"));
    assert_eq!(car::wide_width("ab"), 11);
    // The name scrolls while it plays, and stands still when paused.
    let mut stereo = car::Car::new(1);
    stereo.advance(1.0, true, true);
    assert!((stereo.scroll - car::SCROLL_SPEED).abs() < 1e-4);
    stereo.advance(1.0, false, true);
    assert!((stereo.scroll - car::SCROLL_SPEED).abs() < 1e-4);
}

#[test]
fn limamps_time_and_buttons_fit_between_the_1990s_displays_only_when_there_is_room() {
    // LimAmp's own size (115 by 35 of its points) and a margin: below it, they're left out.
    assert_eq!(chunky::controls_scale(vec2(126.0, 40.0)), None, "too narrow");
    assert_eq!(chunky::controls_scale(vec2(200.0, 36.0)), None, "too low");
    assert_eq!(chunky::controls_scale(vec2(127.0, 37.0)), Some(1.0));
    assert_eq!(chunky::controls_scale(vec2(200.0, 80.0)), Some(1.5), "larger in half steps");
    assert_eq!(chunky::controls_scale(vec2(1000.0, 400.0)), Some(3.0), "and no larger than three times");
}

/// Runs a look for two frames with the pointer at `at` (and a click there on the second, if asked): what it asked for,
/// whether the pointer is over a control, and the cursor it asked for.
fn look_run(ctx: &egui::Context, state: &mut State, decade: Decade, rect: Rect, only: bool, at: Pos2, click: bool) -> (Shown, egui::CursorIcon) {
    let tone = sine(220.0, 0.6, 4096);
    let busy = levels(&[0.9, 0.7, 0.5, 0.3, 0.6, 0.8, 0.4, 0.2], &[1.0; 8]);
    let inputs = Inputs { bands: [&busy, &busy], samples: [&tone, &tone], rate: RATE, playing: true };
    let controls = Controls { time: 3.0, length: Some(10.0), volume: 60, ..Controls::default() };
    let mut result = (Shown::default(), egui::CursorIcon::Default);
    for frame in 0..3 {
        let mut events = vec![egui::Event::PointerMoved(at)];
        if click && frame == 1 {
            events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        }
        if click && frame == 2 {
            events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        }
        let mut shown = Shown::default();
        let output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            shown = if only { state.show_display_only(ui, rect, decade, &inputs, &controls) } else { state.show(ui, rect, decade, &inputs, &controls) };
        });
        result = (shown, output.platform_output.cursor_icon);
    }
    result
}

#[test]
fn display_only_draws_no_controls_in_any_of_the_six_looks_and_the_previews_own_are_unchanged() {
    use eframe::egui::Id;
    let rects = [deck::KEY_RECTS, deck::COUNTER_RECT, car::KNOB_RECT, car::PRESETS_RECT, car::RELEASE_RECT, car::DISPLAY_RECT, chunky::TIME_RECT, chunky::BUTTON_RECTS, pocket::WAVEFORM_RECT, pocket::PLAY_RECT, pocket::REPEAT_RECT, spatial::PILL_RECTS];
    let drawn = |ctx: &egui::Context| -> Vec<&'static str> { rects.into_iter().filter(|name| ctx.data(|d| d.get_temp::<Rect>(Id::unique(*name)).is_some() || d.get_temp::<Vec<Rect>>(Id::unique(*name)).is_some())).collect() };
    for decade in Decade::ALL {
        if decade == Decade::Eighties {
            continue;
        }
        // A strip as wide and as tall as the preview gives each look (the 1970s one tall enough for its whole deck).
        let tall = match decade {
            Decade::Seventies => 150.0,
            // (As tall as the preview's usual strip: LimAmp's time and buttons need room in the middle.)
            Decade::Nineties => 60.0,
            _ => 70.0,
        };
        let (only_rect, own_rect) = (Rect::from_min_size(pos2(10.0, 10.0), vec2(640.0, if decade == Decade::Seventies { deck::display_only_height(640.0) } else { tall })), Rect::from_min_size(pos2(10.0, 10.0), vec2(640.0, tall)));
        // The preview's own: its controls are there, and (somewhere on the strip) they answer the pointer.
        let ctx = egui::Context::default();
        let mut state = State::new(3, None);
        look_run(&ctx, &mut state, decade, own_rect, false, pos2(11.0, 11.0), false);
        assert!(!drawn(&ctx).is_empty(), "{decade:?}: the preview's own look has its controls");
        let mut answered = false;
        for k in 0..60 {
            let at = pos2(10.0 + 640.0 * (k % 15) as f32 / 14.0, 10.0 + tall * (k / 15) as f32 / 3.0);
            let (shown, _) = look_run(&ctx, &mut state, decade, own_rect, false, at, true);
            answered |= shown.over_control || !shown.actions.is_empty();
        }
        assert!(answered, "{decade:?}: and they answer the pointer");
        // For looking at only: none drawn, nothing asked for, nothing under the pointer, and no hand, grab or crosshair.
        let ctx = egui::Context::default();
        let mut state = State::new(3, None);
        for k in 0..60 {
            let at = pos2(10.0 + 640.0 * (k % 15) as f32 / 14.0, 10.0 + only_rect.height() * (k / 15) as f32 / 3.0);
            let (shown, cursor) = look_run(&ctx, &mut state, decade, only_rect, true, at, true);
            assert!(shown.actions.is_empty() && !shown.over_control, "{decade:?} at {at:?}: {shown:?}");
            assert_eq!(cursor, egui::CursorIcon::Default, "{decade:?} at {at:?}");
        }
        assert!(drawn(&ctx).is_empty(), "{decade:?}: no control was drawn: {:?}", drawn(&ctx));
    }
    // The 1980s look is drawn by the display's own code, which leaves out its links for looking at only.
    assert_eq!(deck::display_only_height(1036.0), deck::DISPLAY_ONLY_HEIGHT);
    assert!(display_only_height(Decade::Seventies, 640.0, 56.0) >= 56.0 && display_only_height(Decade::Seventies, 300.0, 56.0) == 56.0, "narrow, the meters alone");
    assert_eq!(display_only_height(Decade::Noughties, 640.0, 56.0), 56.0);
}
