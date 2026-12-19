//! Figures rather than tests, run by hand in a release build:
//! `cargo test --release fm::tests::measure -- --ignored --nocapture --test-threads 1`

use super::*;

/// Six sines, one pushing the next in two threes, one of them itself: what a busy DX7 sound is.
fn busy() -> Patch {
    let mut p = Patch::default();
    for i in 0..OPS {
        p.set(op(i, RATIO), [1.0, 2.0, 3.0, 1.0, 7.0, 1.0][i]);
        p.set(op(i, HEARD), if i % 3 == 0 { 1.0 } else { 0.0 });
    }
    for (a, b, by) in [(2, 1, 1.5), (1, 0, 2.0), (5, 4, 1.0), (4, 3, 1.2), (5, 5, 0.8)] {
        p.set(joins(a, b), by);
    }
    p
}

#[test]
#[ignore = "by hand"]
fn what_it_costs() {
    let all: Vec<(usize, f32)> = (0..OPS * OPS).map(|i| (joins(0, 0) + i, 0.4)).collect();
    let table: Vec<(usize, f32)> = (0..OPS).map(|i| (op(i, WAVE), 9.0)).collect();
    let filter = [(FILTER, 1.0), (STEEP, 1.0), (CUTOFF, 3000.0), (RESONANCE, 0.3), (FILTER_DEPTH, 1.0)];
    let wheel = [(route(0, FROM), 1.0), (route(0, TO), TUNE as f32), (route(0, AMOUNT), 0.005)];
    let deep = [(route(0, FROM), 1.0), (route(0, TO), joins(1, 0) as f32), (route(0, AMOUNT), 0.05)];
    let cases: Vec<(&str, Patch)> = vec![
        ("six sines, two chains, one pushing itself", busy()),
        ("the same, with the filter", with(busy(), &filter)),
        ("the same, with vibrato", with(busy(), &wheel)),
        ("the same, with a route to the matrix", with(busy(), &deep)),
        ("the same, with brightness moved", with(busy(), &[(BRIGHTNESS, 0.7)])),
        ("the same, with drive", with(busy(), &[(DRIVE, 0.5)])),
        ("the same, with two copies", with(busy(), &[(UNISON, 2.0)])),
        ("the same, with eight copies", with(busy(), &[(UNISON, 8.0)])),
        ("six saws from the tables", with(busy(), &table)),
        ("the whole matrix, all pushing all", with(busy(), &all)),
        ("the filter, drive, stereo and two copies", with(with(busy(), &filter), &[(UNISON, 2.0), (DRIVE, 0.4)])),
    ];
    let run = |name: &str, patch: Patch, quality: Quality, notes: u8| {
        let (mut engine, mut remote) = engine(vec![Part::new(Fm::new(Arc::new([patch]), quality))], 48_000);
        (0..notes).for_each(|n| assert!(remote.note_on(0, 30 + n, 90)));
        let (mut left, mut right) = (vec![0.0; 480], vec![0.0; 480]);
        (0..10).for_each(|_| engine.render(&mut left, &mut right));
        let mut times: Vec<f64> = (0..300)
            .map(|_| {
                let began = std::time::Instant::now();
                engine.render(&mut left, &mut right);
                began.elapsed().as_secs_f64() * 100.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}, {notes} notes, {quality:?}: {:.1}% of a core (the middle block), {:.1}% the longest", times[150] * 100.0, times[299] * 100.0);
    };
    for (name, patch) in &cases {
        run(name, patch.clone(), Quality::Live, 64);
    }
    run(cases[0].0, busy(), Quality::Export, 64);
    run(cases[0].0, busy(), Quality::Live, 1);
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        run(sound.id, patch.clone(), Quality::Live, 64);
    }
    let began = std::time::Instant::now();
    std::hint::black_box(waves::make());
    println!("the tables are made in {:?}", began.elapsed());
    println!("a voice is {} bytes", size_of::<Voice>());
}

/// What folds back where it can be heard: how strong all that isn't a harmonic is beside the whole.
#[test]
#[ignore = "by hand"]
fn what_folds_back() {
    let chain = |ratio: f32, push: f32| plain(&[(op(1, RATIO), ratio), (joins(1, 0), push)]);
    let cases: Vec<(&str, Patch)> = vec![
        ("ratio 1 pushing by 2", chain(1.0, 2.0)),
        ("ratio 1 pushing by 6", chain(1.0, 6.0)),
        ("ratio 3 pushing by 5", chain(3.0, 5.0)),
        ("ratio 7 pushing by 3", chain(7.0, 3.0)),
        ("ratio 14 pushing by 1", chain(14.0, 1.0)),
        ("three in a chain by 3 and 3", plain(&[(op(1, RATIO), 2.0), (op(2, RATIO), 3.0), (joins(1, 0), 3.0), (joins(2, 1), 3.0)])),
        ("itself by 1", plain(&[(joins(0, 0), 1.0)])),
        ("itself by 12.6", plain(&[(joins(0, 0), DEEPEST)])),
        ("a saw", plain(&[(op(0, WAVE), 9.0)])),
        ("a saw pushed by 2", with(chain(1.0, 2.0), &[(op(0, WAVE), 9.0)])),
    ];
    for key in [72, 84, 96, 108] {
        for (name, patch) in &cases {
            let of = |quality| {
                let mut f = Fm::new(Arc::new([patch.clone()]), quality);
                astray(&note(&mut f, (key, 127), 4800 + 65_536, 0).0[4800..], hertz(key))
            };
            println!("{:.0} Hz, {name}: {:.0} dB at 1x, {:.0} at 2x, {:.0} at 4x", hertz(key), of(Quality::Once), of(Quality::Live), of(Quality::Export));
        }
    }
}

/// How loud and bright each sound is, for whoever makes one.
#[test]
#[ignore = "by hand"]
fn what_the_sounds_are_like() {
    for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
        let keys: Vec<String> = [36, 48, 60, 72, 84]
            .iter()
            .map(|key| {
                let (l, r) = note(&mut fm(patch), (*key, 100), 65_536, 96_000);
                let best = l.chunks(4800).map(rms).fold(0.0, f64::max);
                let end = l.iter().rposition(|s| s.abs() > 1e-3).unwrap_or(0);
                format!("{:.3} peak {:.2} {:.0} then {:.0} Hz, ends {:.1} s", best, peak(&l).max(peak(&r)), centre(&l[..8192]), centre(&l[32_768..65_536]), end as f64 / 48_000.0)
            })
            .collect();
        println!("{:16} {}", sound.id, keys.join(" | "));
    }
}
