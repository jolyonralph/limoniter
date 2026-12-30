use super::ham_encode::*;
use crate::paint::ilbm::{self, Mode};
use crate::quantise::Dither;
use std::time::Instant;

type Rgb = [u8; 3];

fn noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / 16_777_216.0
}

/// A photo-like picture: smooth colour fields, soft blobs and a little grain.
fn photo(w: usize, h: usize) -> Vec<Rgb> {
    let mut seed = 7;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let blob = |cx: f32, cy: f32, r: f32| (1.0 - (((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() / r)).clamp(0.0, 1.0);
            let a = blob(0.3, 0.4, 0.35);
            let b = blob(0.75, 0.6, 0.3);
            let c = [
                60.0 + 120.0 * fx + 80.0 * a,
                90.0 + 90.0 * fy + 100.0 * b - 40.0 * a,
                160.0 - 80.0 * fx + 60.0 * a * b + 70.0 * b,
            ];
            out.push(c.map(|v| (v + (noise(&mut seed) - 0.5) * 6.0).clamp(0.0, 255.0) as u8));
        }
    }
    out
}

fn palette(bits: u32) -> Vec<Rgb> {
    let n = 1usize << bits;
    (0..n)
        .map(|i| {
            let (r, g, b) = ((i * 7) % 16, (i * 5 + 3) % 16, (i * 11 + 1) % 16);
            [r, g, b].map(|v| (v * 17) as u8)
        })
        .collect()
}

fn encode(rgb: &[Rgb], w: usize, pal: &[Rgb], bits: u32, o: &Options) -> Vec<u16> {
    let mut values = vec![0u16; rgb.len()];
    encode_rows(rgb, w, pal, bits, &mut values, 0..rgb.len() / w, &|_| 0, o);
    values
}

#[test]
fn decode_agrees_with_the_ilbm_decoder() {
    for bits in [4u32, 6] {
        let pal = palette(bits);
        let all: Vec<u16> = (0..1u32 << (bits + 2)).map(|v| v as u16).collect();
        // Every value, after a few different held colours.
        for lead in [0u16, 5, (1 << bits) | 9, (2 << bits) | 3, (3 << bits) | 7, 1 << bits | 1] {
            let mut values = vec![lead];
            values.extend(&all);
            let w = values.len();
            let mut expect = Vec::new();
            ilbm::shade(&values.iter().map(|&v| v as u8).collect::<Vec<u8>>(), &pal, Mode::Ham(bits), w, |_, c| expect.push(c));
            assert_eq!(decode(&values, w, &pal, bits), expect, "bits {bits} lead {lead}");
        }
    }
}

#[test]
fn pictures_from_ham_values_come_back() {
    for bits in [4u32, 6] {
        let pal = palette(bits);
        let (w, h) = (24, 6);
        let mut seed = 3;
        let mut values = vec![0u16; w * h];
        for row in values.chunks_mut(w) {
            let mut held = pal[0];
            for v in row.iter_mut() {
                // Colour changes that really change: a new base colour, or another level.
                let control = (noise(&mut seed) * 4.0) as u32;
                let data = (noise(&mut seed) * (1u32 << bits) as f32) as u16;
                let candidate = (control << bits) as u16 | data;
                let next = decode(&[candidate], 1, &pal, bits)[0];
                if next == held {
                    // A base colour that is different.
                    *v = (0..1u16 << bits).find(|&i| pal[i as usize] != held).unwrap_or(0);
                } else {
                    *v = candidate;
                }
                held = apply_one(&pal, bits, held, *v);
            }
        }
        let rgb = decode(&values, w, &pal, bits);
        for look in [0, 3] {
            let o = Options { look_ahead: look, ..Options::quick() };
            let back = encode(&rgb, w, &pal, bits, &o);
            assert_eq!(decode(&back, w, &pal, bits), rgb, "bits {bits} look {look}");
            assert_eq!(error(&rgb, &back, w, &pal, bits), 0.0);
        }
    }
}

fn apply_one(pal: &[Rgb], bits: u32, held: Rgb, v: u16) -> Rgb {
    // Decode one value on top of a held colour by decoding it after a value that sets that colour is not possible
    // in general, so replay: the held colour only matters for modifies.
    let control = u32::from(v) >> bits;
    let data = (v & ((1 << bits) - 1)) as u8;
    let mut c = held;
    let level = |old: u8| if bits == 4 { (data << 4) | data } else { (data << 2) | (old & 3) };
    match control {
        0 => c = pal[data as usize],
        1 => c[2] = level(held[2]),
        2 => c[0] = level(held[0]),
        _ => c[1] = level(held[1]),
    }
    c
}

/// A picture of hard vertical bars of saturated colours.
fn bars(w: usize, h: usize) -> Vec<Rgb> {
    let colours: [Rgb; 6] = [[200, 40, 40], [30, 190, 60], [40, 60, 220], [230, 220, 30], [20, 20, 20], [180, 90, 200]];
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let mut c = colours[(x / 7 + y / 16) % 6];
            c[0] = c[0].saturating_add((x % 3) as u8 * 3);
            out.push(c);
        }
    }
    out
}

#[test]
fn look_ahead_lowers_the_error_on_hard_edges() {
    let (w, h) = (96, 16);
    let rgb = bars(w, h);
    for bits in [4u32, 6] {
        let pal = palette(bits);
        let e0 = error(&rgb, &encode(&rgb, w, &pal, bits, &Options::quick()), w, &pal, bits);
        let e3 = error(&rgb, &encode(&rgb, w, &pal, bits, &Options { look_ahead: 3, ..Options::quick() }), w, &pal, bits);
        println!("bits {bits}: look 0 {e0:.4}, look 3 {e3:.4}");
        assert!(e3 < e0, "bits {bits}: {e3} !< {e0}");
    }
    // And on a palette that serves the bars badly.
    let pal = palette(4);
    let e0 = error(&rgb, &encode(&rgb, w, &pal, 4, &Options::quick()), w, &pal, 4);
    let e3 = error(&rgb, &encode(&rgb, w, &pal, 4, &Options { look_ahead: 3, ..Options::quick() }), w, &pal, 4);
    println!("poor palette: look 0 {e0:.4}, look 3 {e3:.4}");
    assert!(e3 < e0);
}

/// The error of a picture after averaging 4x4 blocks of it and of what's shown.
fn blurred_error(rgb: &[Rgb], shown: &[Rgb], w: usize) -> f32 {
    let h = rgb.len() / w;
    let mut sum = 0.0;
    let mut n = 0.0;
    for by in 0..h / 4 {
        for bx in 0..w / 4 {
            let mean = |p: &[Rgb]| -> [f32; 3] {
                let mut m = [0.0f32; 3];
                for y in 0..4 {
                    for x in 0..4 {
                        let c = p[(by * 4 + y) * w + bx * 4 + x];
                        (0..3).for_each(|i| m[i] += f32::from(c[i]) / 16.0);
                    }
                }
                crate::quantise::oklab(m)
            };
            sum += crate::quantise::distance(mean(rgb), mean(shown)).sqrt();
            n += 1.0;
        }
    }
    sum / n
}

#[test]
fn dithering_a_gradient_lowers_the_blurred_error() {
    let (w, h) = (128, 32);
    let rgb: Vec<Rgb> = (0..w * h).map(|i| { let v = 40.0 + (i % w) as f32 * 0.9; [v as u8, (v * 0.8) as u8, (v * 0.6 + 20.0) as u8] }).collect();
    let pal = palette(4);
    let plain = encode(&rgb, w, &pal, 4, &Options { look_ahead: 2, ..Options::quick() });
    let plain_err = blurred_error(&rgb, &decode(&plain, w, &pal, 4), w);
    for dither in [Dither::FloydSteinberg, Dither::Atkinson, Dither::Ordered, Dither::BlueNoise] {
        let o = Options { look_ahead: 2, dither, strength: 0.8 };
        let values = encode(&rgb, w, &pal, 4, &o);
        let e = blurred_error(&rgb, &decode(&values, w, &pal, 4), w);
        println!("{dither:?}: {e:.4} against {plain_err:.4}");
    }
    let o = Options { look_ahead: 2, dither: Dither::FloydSteinberg, strength: 0.8 };
    let dithered = blurred_error(&rgb, &decode(&encode(&rgb, w, &pal, 4, &o), w, &pal, 4), w);
    assert!(dithered < plain_err, "{dithered} !< {plain_err}");
}

#[test]
fn rows_are_encoded_from_x_and_the_left_is_kept() {
    let (w, h) = (64, 8);
    let rgb = photo(w, h);
    let pal = base_palette(&rgb, w, 4, &[], &Options::quick());
    for o in [Options::quick(), Options::best()] {
        let mut values = vec![0xA5u16 & 0x3F; w * h];
        let before = values.clone();
        encode_rows(&rgb, w, &pal, 4, &mut values, 2..6, &|row| row * 5, &o);
        for y in 0..h {
            for x in 0..w {
                let done = (2..6).contains(&y) && x >= y * 5;
                if !done {
                    assert_eq!(values[y * w + x], before[y * w + x], "({x}, {y})");
                }
            }
        }
        // The encoded part continues from the held colour the kept left part gives.
        let mut all = vec![0u16; w * h];
        encode_rows(&rgb, w, &pal, 4, &mut all, 0..h, &|_| 0, &Options { look_ahead: o.look_ahead, ..Options::quick() });
        if o.dither == Dither::None {
            let mut again = all.clone();
            encode_rows(&rgb, w, &pal, 4, &mut again, 0..h, &|_| 20, &o);
            assert_eq!(again, all);
        }
    }
}

#[test]
fn base_palette_beats_the_plain_palette() {
    let (w, h) = (96, 64);
    let rgb = photo(w, h);
    for bits in [4u32, 6] {
        let pixels: Vec<[f32; 3]> = rgb.iter().map(|&c| c.map(f32::from)).collect();
        let snap = |c: [f32; 3]| c.map(|v| if bits == 4 { ((v / 17.0).round() as u8) * 17 } else { v.round() as u8 });
        let plain = crate::quantise::find_palette(&pixels, &vec![None; 1 << bits], &snap, None);
        let ham = base_palette(&rgb, w, bits, &[], &Options::best());
        let q = Options::quick();
        let ep = error(&rgb, &encode(&rgb, w, &plain, bits, &q), w, &plain, bits);
        let eh = error(&rgb, &encode(&rgb, w, &ham, bits, &q), w, &ham, bits);
        println!("bits {bits}: plain {ep:.4}, HAM-aware {eh:.4}");
        assert!(eh <= ep);
        assert_eq!(ham.len(), 1 << bits);
    }
    // A picture of flat patches, where the colours that matter are the rare ones.
    let mut seed = 11;
    let patches: Vec<Rgb> = {
        let colours: Vec<Rgb> = (0..40).map(|_| [(noise(&mut seed) * 255.0) as u8, (noise(&mut seed) * 255.0) as u8, (noise(&mut seed) * 255.0) as u8]).collect();
        let mut out = Vec::new();
        for y in 0..64usize {
            for x in 0..96usize {
                out.push(colours[((x / 6) * 7 + (y / 8) * 3 + (x / 11) * (y / 5)) % 40]);
            }
        }
        out
    };
    for bits in [4u32, 6] {
        let pixels: Vec<[f32; 3]> = patches.iter().map(|&c| c.map(f32::from)).collect();
        let snap = |c: [f32; 3]| c.map(|v| if bits == 4 { ((v / 17.0).round() as u8) * 17 } else { v.round() as u8 });
        let plain = crate::quantise::find_palette(&pixels, &vec![None; 1 << bits], &snap, None);
        let ham = base_palette(&patches, 96, bits, &[], &Options::best());
        let q = Options::quick();
        let ep = error(&patches, &encode(&patches, 96, &plain, bits, &q), 96, &plain, bits);
        let eh = error(&patches, &encode(&patches, 96, &ham, bits, &q), 96, &ham, bits);
        println!("patches, bits {bits}: plain {ep:.4}, HAM-aware {eh:.4}");
        assert!(if bits == 4 { eh < ep } else { eh <= ep });
    }
    // Fixed colours stay.
    let fixed = [Some([17u8, 34, 51]), None, Some([255, 255, 255])];
    let pal = base_palette(&rgb, w, 4, &fixed, &Options::best());
    assert_eq!(pal[0], [17, 34, 51]);
    assert_eq!(pal[2], [255, 255, 255]);
    assert!(pal.iter().all(|c| c.iter().all(|v| v % 17 == 0)));
}

#[test]
fn ham8_is_near_exact_on_a_photo() {
    let (w, h) = (96, 64);
    let rgb = photo(w, h);
    let pal = base_palette(&rgb, w, 6, &[], &Options::quick());
    let values = encode(&rgb, w, &pal, 6, &Options { look_ahead: 2, ..Options::quick() });
    let e = error(&rgb, &values, w, &pal, 6);
    println!("HAM8 photo error {e:.4}");
    assert!(e < 0.01, "{e}");
}

#[test]
fn quick_encode_of_a_screen_is_fast() {
    let (w, h) = (320, 256);
    let rgb = photo(w, h);
    for bits in [4u32, 6] {
        let pal = base_palette(&rgb, w, bits, &[], &Options::quick());
        // The fastest of a few runs, so a busy machine (another build at the same time) doesn't fail it.
        let mut values = Vec::new();
        let mut quick = std::time::Duration::MAX;
        for _ in 0..5 {
            let start = Instant::now();
            values = encode(&rgb, w, &pal, bits, &Options::quick());
            quick = quick.min(start.elapsed());
        }
        let e0 = error(&rgb, &values, w, &pal, bits);
        let start = Instant::now();
        let best = encode(&rgb, w, &pal, bits, &Options::best());
        let slow = start.elapsed();
        let e1 = error(&rgb, &best, w, &pal, bits);
        println!("bits {bits}: quick {quick:?} error {e0:.4}; best {slow:?} error {e1:.4}");
        if !cfg!(debug_assertions) {
            // About 35 ms alone on Windows and less on Linux; the whole suite running beside it on Windows takes it
            // to 55-70 ms, so the bound is generous and still catches a real slowdown.
            assert!(quick.as_millis() < 100, "{quick:?}");
        }
    }
}
