use super::*;

fn flat(w: usize, h: usize, c: [u8; 4]) -> Image {
    Image { width: w, height: h, rgba: (0..w * h).flat_map(|_| c).collect() }
}

fn opts(by: By, w: usize, h: usize) -> Options {
    Options { by, width: w, height: h, ..Options::default() }
}

#[test]
fn sizes_follow_the_way_they_are_asked() {
    assert_eq!(target_size(400, 200, &opts(By::Width, 100, 0)), (100, 50));
    assert_eq!(target_size(400, 200, &opts(By::Height, 0, 100)), (200, 100));
    assert_eq!(target_size(400, 200, &Options { by: By::Percent, percent: 25.0, ..Options::default() }), (100, 50));
    assert_eq!(target_size(400, 200, &opts(By::Box, 100, 100)), (100, 50), "fit");
    assert_eq!(target_size(400, 200, &Options { mode: Mode::Fill, ..opts(By::Box, 100, 100) }), (100, 100));
    assert_eq!(target_size(400, 200, &Options { mode: Mode::Exact, ..opts(By::Box, 30, 70) }), (30, 70));
    assert_eq!(target_size(10, 10, &Options { never_enlarge: true, ..opts(By::Width, 50, 0) }), (10, 10));
    assert_eq!(target_size(10, 10, &opts(By::Width, 100_000, 0)).0, MOST_SIDE);
}

#[test]
fn a_flat_picture_stays_flat_and_alpha_keeps_its_colour() {
    let img = flat(16, 12, [200, 100, 50, 255]);
    let small = resize(&img, 5, 4);
    assert!(small.rgba.chunks(4).all(|p| p == [200, 100, 50, 255]), "{:?}", &small.rgba[..8]);
    let half = flat(8, 8, [10, 20, 30, 128]);
    let big = resize(&half, 20, 20);
    assert!(big.rgba.chunks(4).all(|p| p[3] == 128 && (i32::from(p[0]) - 10).abs() <= 1 && (i32::from(p[2]) - 30).abs() <= 1), "{:?}", &big.rgba[..4]);
}

#[test]
fn a_two_colour_picture_halves_to_the_middle_colours_at_the_edge() {
    // Left half black, right half white, halved: left pixel black, right white.
    let mut img = flat(8, 2, [0, 0, 0, 255]);
    for y in 0..2 {
        for x in 4..8 {
            img.rgba[(y * 8 + x) * 4..][..3].copy_from_slice(&[255, 255, 255]);
        }
    }
    let small = resize(&img, 4, 1);
    let r: Vec<u8> = small.rgba.chunks(4).map(|p| p[0]).collect();
    assert!(r[0] < 20 && r[3] > 235 && r[1] < r[2], "{r:?}");
}

#[test]
fn fill_crops_the_middle() {
    let mut img = flat(40, 10, [255, 0, 0, 255]);
    for y in 0..10 {
        for x in 15..25 {
            img.rgba[(y * 40 + x) * 4..][..4].copy_from_slice(&[0, 0, 255, 255]);
        }
    }
    let out = make(&img, &Options { mode: Mode::Fill, ..opts(By::Box, 10, 10) });
    assert_eq!((out.width, out.height), (10, 10));
    assert!(out.rgba.chunks(4).all(|p| p[2] > 250 && p[0] < 5), "the middle ten columns are all blue");
}

#[test]
fn each_format_writes_and_reads_back() {
    let mut img = flat(32, 24, [30, 120, 200, 255]);
    img.rgba[0..4].copy_from_slice(&[255, 0, 0, 255]);
    let png = encode(&img, &Options::default()).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(crate::quantise::read_picture("a.png", &png).unwrap(), img);
    let webp = encode(&img, &Options { format: Format::WebP, ..Options::default() }).unwrap();
    assert!(crate::quantise::is_webp(&webp));
    assert_eq!(crate::quantise::read_picture("a.webp", &webp).unwrap(), img, "lossless");
    let jpeg = encode(&img, &Options { format: Format::Jpeg, quality: 90, ..Options::default() }).unwrap();
    let back = crate::quantise::read_picture("a.jpg", &jpeg).unwrap();
    assert_eq!((back.width, back.height), (32, 24));
    let p = &back.rgba[(12 * 32 + 16) * 4..][..3];
    assert!((i32::from(p[2]) - 200).abs() < 12 && (i32::from(p[0]) - 30).abs() < 12, "{p:?}");
}

#[test]
fn convert_says_both_sizes_and_the_batch_never_writes_over_the_original() {
    let img = flat(40, 20, [1, 2, 3, 255]);
    let png = encode(&img, &Options::default()).unwrap();
    let made = convert("x.png", &png, &opts(By::Width, 20, 0)).unwrap();
    assert_eq!((made.from, made.to), ((40, 20), (20, 10)));
    assert!(convert("x.png", b"nonsense", &Options::default()).is_err());
    assert_eq!(output_name("photos/cat.JPG", (20, 10), Format::WebP), "cat-20x10.webp");
    let dir = std::env::temp_dir().join(format!("limoniter-resize-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a-40x20.png");
    std::fs::write(&file, &png).unwrap();
    std::fs::write(dir.join("bad.png"), b"nope").unwrap();
    let lines = batch(&[file.clone(), dir.join("bad.png")], None, &Options { by: By::Percent, percent: 100.0, ..Options::default() });
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("40\u{d7}20") && !lines[1].contains("40\u{d7}20"), "{lines:?}");
    assert_eq!(std::fs::read(&file).unwrap(), png);
    assert!(dir.join("a-40x20-40x20.png").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_picture_is_written_as_avif() {
    let mut rgba = Vec::new();
    for y in 0..16u8 {
        for x in 0..16u8 {
            rgba.extend_from_slice(&[x * 16, y * 16, 128, if x < 8 { 255 } else { 128 }]);
        }
    }
    let img = Image { width: 16, height: 16, rgba };
    let avif = encode(&img, &Options { format: Format::Avif, quality: 70, ..Options::default() }).unwrap();
    // An ISO base media file: its first box is `ftyp`, of brand `avif`.
    assert_eq!(&avif[4..8], b"ftyp");
    assert_eq!(&avif[8..12], b"avif");
    assert!(avif.len() > 100);
}
