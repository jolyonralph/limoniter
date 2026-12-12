use super::*;

/// Decodes a WebP file with image-webp: width, height and RGBA.
fn decode(bytes: &[u8]) -> (usize, usize, Vec<u8>) {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).expect("a WebP file");
    let (w, h) = d.dimensions();
    let mut out = vec![0u8; d.output_buffer_size().expect("a size")];
    d.read_image(&mut out).expect("decodes");
    let rgba = if d.has_alpha() { out } else { out.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    (w as usize, h as usize, rgba)
}

/// The PSNR of the red, green and blue of two pictures, in dB.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let (mut sum, mut n) = (0f64, 0f64);
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        for c in 0..3 {
            let d = f64::from(p[c]) - f64::from(q[c]);
            sum += d * d;
            n += 1.0;
        }
    }
    if sum == 0.0 { 99.0 } else { 10.0 * (255.0 * 255.0 / (sum / n)).log10() }
}

/// A smooth diagonal gradient through several colours.
fn gradient(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            v.extend_from_slice(&[(255.0 * fx) as u8, (255.0 * fy) as u8, (255.0 * (1.0 - fx * fy)) as u8, 255]);
        }
    }
    v
}

/// Soft waves of colour whose scale doesn't depend on the picture's size.
fn waves(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            v.extend_from_slice(&[(128.0 + 100.0 * (fx / 40.0).sin()) as u8, (128.0 + 100.0 * (fy / 30.0).cos()) as u8, (128.0 + 80.0 * ((fx + fy) / 50.0).sin()) as u8, 255]);
        }
    }
    v
}

/// Something like a photograph: soft shapes, edges, texture and a little grain, from a fixed seed.
fn photo_like(w: usize, h: usize) -> Vec<u8> {
    let mut seed = 0x1234_5678u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let sky = [90.0 + 120.0 * fy, 140.0 + 80.0 * fy, 230.0 - 40.0 * fy];
            let hill = fy > 0.55 + 0.1 * (fx * 9.0).sin();
            let sun = ((fx - 0.7).powi(2) + (fy - 0.25).powi(2)).sqrt() < 0.08;
            let mut c = if sun {
                [250.0, 220.0, 120.0]
            } else if hill {
                let t = ((fx * 60.0).sin() * (fy * 45.0).cos()) * 25.0;
                [60.0 + t, 120.0 + t * 1.5, 50.0 + t * 0.5]
            } else {
                sky
            };
            let grain = (rand() % 17) as f32 - 8.0;
            for k in &mut c {
                *k = (*k + grain).clamp(0.0, 255.0);
            }
            v.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
    v
}

/// A picture with see-through parts: wholly clear on the left, fading across the middle, solid on the right.
fn with_alpha(w: usize, h: usize) -> Vec<u8> {
    let mut v = photo_like(w, h);
    for y in 0..h {
        for x in 0..w {
            let a = if x < w / 3 {
                0
            } else if x < 2 * w / 3 {
                ((x - w / 3) * 255 / (w / 3)) as u8 ^ (y as u8 & 7)
            } else {
                255
            };
            v[(y * w + x) * 4 + 3] = a;
        }
    }
    v
}

/// The chunk names of a RIFF WebP file, in order.
fn chunks(file: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut at = 12;
    while at + 8 <= file.len() {
        names.push(String::from_utf8_lossy(&file[at..at + 4]).into_owned());
        let len = u32::from_le_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
        at += 8 + len + len % 2;
    }
    assert_eq!(at, file.len(), "the chunks fill the file exactly");
    assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize, file.len() - 8, "the RIFF size is right");
    names
}

#[test]
fn quality_maps_as_cwebp_maps_it() {
    assert_eq!(quality_index(100), 0);
    assert_eq!(quality_index(0), 127);
    // cwebp's quantiser at its default quality of 75 is 26, and at 80 it is 19 (before its segments move them).
    assert_eq!(quality_index(75), 26);
    assert_eq!(quality_index(80), 19);
    for q in 1..=100 {
        assert!(quality_index(q) <= quality_index(q - 1), "{q}");
    }
    assert_eq!(filter_level(127), 63.min(tables::AC_STEP[127] / 4 * 300 / 256));
    assert_eq!(filter_level(0), 0, "no filtering at the finest quantiser");
}

#[test]
fn a_smooth_gradient_comes_back_over_35_db_at_80() {
    let (w, h) = (256, 192);
    let src = gradient(w, h);
    let file = encode(&src, w, h, 80).unwrap();
    assert_eq!(chunks(&file), ["VP8 "], "an opaque picture is a plain VP8 file");
    let (dw, dh, out) = decode(&file);
    assert_eq!((dw, dh), (w, h));
    let p = psnr(&src, &out);
    assert!(p > 35.0, "{p:.2} dB");
}

#[test]
fn a_photo_like_picture_comes_back_over_30_db_at_80() {
    let (w, h) = (320, 240);
    let src = photo_like(w, h);
    let file = encode(&src, w, h, 80).unwrap();
    let (_, _, out) = decode(&file);
    let p = psnr(&src, &out);
    assert!(p > 30.0, "{p:.2} dB");
    assert!(out.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

#[test]
fn higher_quality_is_never_much_worse() {
    let (w, h) = (192, 128);
    let src = photo_like(w, h);
    let mut last: Option<(u8, f64, usize)> = None;
    for q in [0, 10, 25, 40, 50, 60, 70, 75, 80, 85, 90, 95, 100] {
        let file = encode(&src, w, h, q).unwrap();
        let (_, _, out) = decode(&file);
        let p = psnr(&src, &out);
        if let Some((lq, lp, ls)) = last {
            assert!(p > lp - 0.3, "quality {q} gives {p:.2} dB, {lq} gave {lp:.2} dB");
            assert!(file.len() + 64 > ls, "quality {q} is {} bytes, {lq} was {ls}", file.len());
        }
        last = Some((q, p, file.len()));
    }
    let (_, best, _) = last.unwrap();
    // The grain and the fine coloured texture of the hills are what the half-size colour of every lossy WebP loses.
    assert!(best > 36.5, "quality 100 is close to the original: {best:.2} dB");
}

#[test]
fn lossy_is_much_smaller_than_lossless_for_a_photo() {
    let (w, h) = (1024, 768);
    let src = photo_like(w, h);
    let lossy = encode_choice(&src, w, h, Choice { lossy: true, quality: 80 }).unwrap();
    let lossless = encode_choice(&src, w, h, Choice::default()).unwrap();
    assert!(lossy.len() * 3 < lossless.len(), "lossy {} bytes, lossless {}", lossy.len(), lossless.len());
    let (_, _, back) = decode(&lossless);
    assert_eq!(back, src, "the lossless choice is still lossless");
}

#[test]
fn odd_sizes_come_back_whole() {
    for (w, h) in [(1, 1), (2, 1), (15, 17), (33, 1), (1, 40), (17, 16), (4097, 3)] {
        let src = waves(w, h);
        let file = encode(&src, w, h, 80).unwrap();
        let (dw, dh, out) = decode(&file);
        assert_eq!((dw, dh), (w, h));
        let worst = src.iter().zip(&out).map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs()).max().unwrap();
        assert!(worst < 40, "{w}x{h}: a channel is {worst} out");
        assert!(psnr(&src, &out) > 30.0, "{w}x{h}: {:.2} dB", psnr(&src, &out));
    }
    // A single pixel keeps its colour closely.
    let file = encode(&[200, 40, 90, 255], 1, 1, 90).unwrap();
    let (_, _, out) = decode(&file);
    assert!(out[..3].iter().zip([200, 40, 90]).all(|(&a, b)| (i32::from(a) - b).abs() <= 6), "{out:?}");
}

#[test]
fn transparency_is_kept_exactly() {
    let (w, h) = (100, 70);
    let src = with_alpha(w, h);
    let file = encode(&src, w, h, 75).unwrap();
    assert_eq!(chunks(&file), ["VP8X", "ALPH", "VP8 "]);
    assert_eq!(file[20] & 0x10, 0x10, "VP8X says there is alpha");
    assert_eq!(file[30] & 3, 1, "the alpha is compressed losslessly");
    let (dw, dh, out) = decode(&file);
    assert_eq!((dw, dh), (w, h));
    for (i, (a, b)) in src.as_chunks::<4>().0.iter().zip(out.as_chunks::<4>().0.iter()).enumerate() {
        assert!((i32::from(a[3]) - i32::from(b[3])).abs() <= 1, "pixel {i}: alpha {} came back {}", a[3], b[3]);
        if a[3] == 0 {
            assert_eq!(b[3], 0, "pixel {i} stays wholly see-through");
        }
    }
    // The solid part's colours come back as well as an opaque picture's.
    let solid = |v: &[u8]| v.chunks_exact(4 * w).flat_map(|row| row[4 * (2 * w / 3 + 2)..].to_vec()).collect::<Vec<u8>>();
    assert!(psnr(&solid(&src), &solid(&out)) > 30.0);
    // Odd sizes with alpha too.
    for (w, h) in [(1, 1), (33, 1), (15, 17)] {
        let src = with_alpha(w, h);
        let (_, _, out) = decode(&encode(&src, w, h, 50).unwrap());
        let alphas = |v: &[u8]| v.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<u8>>();
        assert_eq!(alphas(&out), alphas(&src), "{w}x{h}");
    }
}

#[test]
fn whole_block_modes_alone_still_make_a_good_frame() {
    // The fallback for very large pictures, whose sub-block modes wouldn't fit in the first partition.
    let (w, h) = (96, 80);
    let src = photo_like(w, h);
    let planes = yuv::from_rgba(&src, w, h);
    let q = quality_index(80);
    let cfg = frame::Config { segments: vec![frame::Segment::new(q, filter_level(q))], segment_map: Vec::new(), allow_i4: false };
    let vp8 = frame::encode(&planes, w, h, &cfg).unwrap();
    let (_, _, out) = decode(&riff(&[(b"VP8 ", vp8)]));
    assert!(psnr(&src, &out) > 28.0, "{:.2} dB", psnr(&src, &out));
}

/// The planes back to RGBA as a decoder makes them, with the colour smoothed up 9:3:3:1 from the nearest four.
fn planes_to_rgba(p: &yuv::Planes, w: usize, h: usize) -> Vec<u8> {
    let (ys, cs) = (p.y_stride(), p.uv_stride());
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let (cy, ny) = (y / 2, if y % 2 == 1 { (y / 2 + 1).min(ch - 1) } else { (y / 2).saturating_sub(1) });
        for x in 0..w {
            let (cx, nx) = (x / 2, if x % 2 == 1 { (x / 2 + 1).min(cw - 1) } else { (x / 2).saturating_sub(1) });
            let up = |c: &[u8]| (9.0 * f32::from(c[cy * cs + cx]) + 3.0 * f32::from(c[cy * cs + nx]) + 3.0 * f32::from(c[ny * cs + cx]) + f32::from(c[ny * cs + nx])) / 16.0 - 128.0;
            let (u, v) = (up(&p.u), up(&p.v));
            let l = 1.164 * (f32::from(p.y[y * ys + x]) - 16.0);
            for c in [l + 1.596 * v, l - 0.392 * u - 0.813 * v, l + 2.017 * u] {
                out.push(c.round().clamp(0.0, 255.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

#[test]
fn shared_colour_is_made_up_for_in_the_luma() {
    // Red writing on white: where a 2×2 block is shared by red and white, its one colour can't be right for both,
    // so each pixel's luma and the shared colour are chosen to bring both back as near as they can be.
    let (w, h) = (64, 64);
    let mut src = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            if (x / 3 + y / 5) % 2 == 0 {
                src[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[220, 20, 30]);
            }
        }
    }
    let planes = yuv::from_rgba(&src, w, h);
    let sharp = psnr(&src, &planes_to_rgba(&planes, w, h));
    // The plain way: the colour of each 2×2 block its average, each pixel's luma its own.
    let mut plain = yuv::from_rgba(&src, w, h);
    let (ys, cs) = (plain.y_stride(), plain.uv_stride());
    let px = |x: usize, y: usize, c: usize| f32::from(src[(y * w + x) * 4 + c]);
    for y in 0..h {
        for x in 0..w {
            plain.y[y * ys + x] = (16.0 + 0.257 * px(x, y, 0) + 0.504 * px(x, y, 1) + 0.098 * px(x, y, 2)).round() as u8;
        }
    }
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let avg = |c: usize| (px(2 * cx, 2 * cy, c) + px(2 * cx + 1, 2 * cy, c) + px(2 * cx, 2 * cy + 1, c) + px(2 * cx + 1, 2 * cy + 1, c)) / 4.0;
            let (r, g, b) = (avg(0), avg(1), avg(2));
            plain.u[cy * cs + cx] = (128.0 - 0.148 * r - 0.291 * g + 0.439 * b).round() as u8;
            plain.v[cy * cs + cx] = (128.0 + 0.439 * r - 0.368 * g - 0.071 * b).round() as u8;
        }
    }
    let naive = psnr(&src, &planes_to_rgba(&plain, w, h));
    assert!(sharp > naive + 2.0, "{sharp:.2} dB against {naive:.2} dB the plain way");
    // A flat colour is exactly what the plain way gives.
    let flat: Vec<u8> = (0..w * h).flat_map(|_| [30u8, 160, 90, 255]).collect();
    let planes = yuv::from_rgba(&flat, w, h);
    assert!(psnr(&flat, &planes_to_rgba(&planes, w, h)) > 45.0);
    // And the whole way through the encoder, the edges come back better than the plain conversion could give.
    let (_, _, out) = decode(&encode(&src, w, h, 95).unwrap());
    assert!(psnr(&src, &out) > naive, "{:.2} dB", psnr(&src, &out));
}

#[test]
fn busy_and_smooth_parts_get_their_own_segments() {
    // Smooth above, busy below: the busy part is quantised more coarsely than the smooth.
    let (w, h) = (128, 128);
    let mut src = gradient(w, h);
    let noisy = photo_like(w, h);
    let mut seed = 99u32;
    for y in h / 2..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let i = (y * w + x) * 4;
            for c in 0..3 {
                src[i + c] = noisy[i + c].wrapping_add((seed >> 24) as u8 & 63);
            }
        }
    }
    let planes = yuv::from_rgba(&src, w, h);
    let cfg = config(&planes, 80);
    assert_eq!(cfg.segments.len(), 4);
    let (smooth, busy) = (usize::from(cfg.segment_map[0]), usize::from(*cfg.segment_map.last().unwrap()));
    assert!(cfg.segments[busy].q_index > cfg.segments[smooth].q_index);
    assert!(cfg.segments[busy].q_index > quality_index(80) && cfg.segments[smooth].q_index < quality_index(80));
    let file = encode(&src, w, h, 80).unwrap();
    let (_, _, out) = decode(&file);
    assert!(psnr(&src, &out) > 25.0);
    let top = |v: &[u8]| v[..w * h * 2].to_vec();
    assert!(psnr(&top(&src), &top(&out)) > 38.0, "the smooth half: {:.2} dB", psnr(&top(&src), &top(&out)));
    // An even picture has one segment: there is nothing to share out.
    assert_eq!(config(&yuv::from_rgba(&gradient(w, h), w, h), 80).segments.len(), 1);
}

#[test]
fn bad_sizes_are_refused() {
    assert!(encode(&[], 0, 0, 80).is_err());
    assert!(encode(&[0; 8], 1, 1, 80).is_err());
    assert!(encode(&vec![0; 16384 * 4], 16384, 1, 80).is_err());
}

/// The seconds this thread has spent running, which a busy machine doesn't stretch as it does the time on the clock:
/// from the kernel where it says (Linux), otherwise the clock's.
#[cfg(not(debug_assertions))]
fn busy_seconds(clock: std::time::Instant) -> f64 {
    #[cfg(target_os = "linux")]
    if let Some(ns) = std::fs::read_to_string("/proc/thread-self/schedstat").ok().and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<u64>().ok())) {
        return ns as f64 / 1e9;
    }
    clock.elapsed().as_secs_f64()
}

#[cfg(not(debug_assertions))]
#[test]
fn a_large_photo_is_quick() {
    let (w, h) = (4000, 3000);
    let src = photo_like(w, h);
    let clock = std::time::Instant::now();
    let start = busy_seconds(clock);
    let file = encode(&src, w, h, 80).unwrap();
    let took = busy_seconds(clock) - start;
    eprintln!("4000x3000 at 80: {} bytes in {took:.2} s", file.len());
    // Elsewhere than Linux it's the clock's time, which a busy machine stretches (8.1 s once on CI's Intel Mac).
    let limit = if cfg!(target_os = "linux") { 8.0 } else { 16.0 };
    assert!(took < limit, "{took:.2} s");
    let (dw, dh, _) = decode(&file);
    assert_eq!((dw, dh), (w, h));
}
