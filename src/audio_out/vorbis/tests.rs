use super::*;

#[test]
fn the_fast_mdct_matches_the_definition() {
    let n = 64;
    let m = mdct::Mdct::new(n);
    let x: Vec<f32> = (0..2 * n).map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0).collect();
    let mut fast = vec![0f64; n];
    m.forward(&x, &mut fast);
    let slow = mdct::direct(&x, n, m.window());
    for (a, b) in fast.iter().zip(&slow) {
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }
}

#[test]
fn coupling_can_be_undone() {
    for l in -20..=20 {
        for r in -20..=20 {
            let (m, a) = couple(l, r);
            assert_eq!(uncouple(m, a), (l, r), "{l} {r} -> {m} {a}");
        }
    }
}

#[test]
fn the_codes_fill_the_tree() {
    let counts = [50u64, 20, 10, 10, 5, 3, 1, 1, 0, 7];
    let book = Book::from_counts(&counts, 1, 0, 1.0);
    // Kraft's sum of the used entries is one, and no code is another's start.
    let kraft: f64 = book.lengths.iter().filter(|&&l| l > 0).map(|&l| 0.5f64.powi(i32::from(l))).sum();
    assert!((kraft - 1.0).abs() < 1e-12, "{kraft}");
    for i in 0..counts.len() {
        for j in 0..counts.len() {
            let (li, lj) = (u32::from(book.lengths[i]), u32::from(book.lengths[j]));
            if i != j && li > 0 && lj > 0 && li <= lj {
                assert_ne!(book.codes[i], book.codes[j] >> (lj - li), "{i} {j}");
            }
        }
    }
    assert_eq!(book.lengths[8], 0);
}
