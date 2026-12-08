use super::*;

fn full_scale(v: i64) -> f64 {
    v as f64 / 32768.0
}

#[test]
fn the_set_has_every_kind_the_brief_names_and_each_one_is_made_in_code() {
    let all = all();
    let count = |folder: &str| all.iter().filter(|s| s.folder == folder).count();
    assert_eq!([count("Drums"), count("Bass"), count("Leads"), count("Pads"), count("Keys"), count("Chip"), count("FX")], [10, 4, 4, 3, 2, 6, 4]);
    let mut names: Vec<_> = all.iter().map(|s| (s.folder, s.ins.name.clone())).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all.len(), "no two alike");
    // Made, not loaded: twice gives the same numbers, and each says what it is and that it is free.
    let again = super::all();
    for (a, b) in all.iter().zip(&again) {
        assert_eq!(a.ins.data, b.ins.data, "{}", a.ins.name);
        assert!(a.ins.source.tags.iter().any(|(k, v)| k == "Licence" && v.contains("CC0")), "{}", a.ins.name);
        assert!(a.ins.comment.contains("CC0") && a.ins.comment.contains("in code"), "{}", a.ins.name);
        assert!(a.ins.source.path.is_empty(), "no file behind {}", a.ins.name);
    }
}

#[test]
fn the_set_is_small() {
    let bytes: usize = all().iter().map(|s| s.ins.to_wav().len()).sum();
    assert!(bytes < 2_000_000, "{bytes} bytes");
}

#[test]
fn levels_are_near_minus_one_db_with_no_dc_and_nothing_silent() {
    for s in all() {
        let i = &s.ins;
        let peak = i.data.iter().map(|&v| i64::from(v).abs()).max().unwrap();
        let db = 20.0 * full_scale(peak).log10();
        assert!((-1.3..=-0.5).contains(&db), "{}: peak {db:.2} dBFS", i.name);
        // What sustains is what counts: the loop's own stretch, or the whole of a sound that doesn't loop.
        let body = i.looped.map_or(&i.data[..], |l| &i.data[l.start..l.end]);
        let mean = body.iter().map(|&v| i64::from(v)).sum::<i64>() as f64 / body.len() as f64;
        assert!(mean.abs() / 32768.0 < 0.004, "{}: DC {:.4}", i.name, mean / 32768.0);
        assert!(i.data.len() < 40_000 && i.data.len() >= 32, "{}: {} frames", i.name, i.data.len());
        if !i.looped.is_some() {
            assert!(i.data[0].abs() < 600 && i.data[i.data.len() - 1].abs() < 600, "{} starts and ends at rest", i.name);
        }
    }
}

#[test]
fn pitched_ones_are_c4_and_looped_ones_join_without_a_step() {
    for s in all() {
        let i = &s.ins;
        let pitched = !matches!(s.folder, "Drums" | "FX") && i.name != "Chip noise";
        assert_eq!(i.note, pitched.then_some(60.0), "{}", i.name);
        let bits = if s.folder == "Chip" { 8 } else { 16 };
        assert_eq!(i.bits, bits, "{}", i.name);
        if s.folder == "Chip" {
            assert!(i.data.iter().all(|v| v % 256 == 0), "{} is 8-bit", i.name);
            assert!(i.looped.is_some_and(|l| l.start == 0 && l.end == i.data.len()), "{} loops whole", i.name);
        }
        if let Some(l) = i.looped {
            assert!(l.end > l.start && l.end <= i.data.len(), "{}", i.name);
            let body = &i.data[l.start..l.end];
            let step = (i64::from(i.data[l.end - 1]) - i64::from(i.data[l.start])).abs();
            let worst = body.windows(2).map(|w| (i64::from(w[1]) - i64::from(w[0])).abs()).max().unwrap();
            // A chip wave is one cycle looped whole, so its join is its own wrap (a saw falls there by nature).
            assert!(s.folder == "Chip" || step <= worst, "{}: a step of {step} at the join, steps inside go to {worst}", i.name);
        } else {
            assert!(!pitched || matches!(i.name.as_str(), "Pluck bass" | "FM bell" | "Electric piano"), "{} should loop", i.name);
        }
    }
}

#[test]
fn a_cycle_is_a_whole_number_of_frames_at_the_note() {
    // The rate is made for it, so the note comes out at C-4 to a tiny fraction of a cent.
    for s in all().iter().filter(|s| s.ins.looped.is_some() && s.ins.note.is_some()) {
        let i = &s.ins;
        let l = i.looped.unwrap();
        let period = if s.folder == "Chip" { 32 } else { 64 };
        assert_eq!((l.end - l.start) % period, 0, "{}", i.name);
        let hz = f64::from(i.rate) / period as f64;
        let cents = 1200.0 * (hz / 261.625_565_3).log2();
        assert!(cents.abs() < 0.2, "{}: {cents} cents", i.name);
    }
}

#[test]
fn they_survive_being_written_as_wav_files_with_their_note_and_loop() {
    for s in all() {
        let back = Instrument::from_wav(&s.ins.to_wav(), "x").unwrap();
        assert_eq!((back.name.as_str(), back.note, back.looped, back.bits, back.rate), (s.ins.name.as_str(), s.ins.note, s.ins.looped, s.ins.bits, s.ins.rate));
        assert_eq!(back.data, s.ins.data);
    }
}
