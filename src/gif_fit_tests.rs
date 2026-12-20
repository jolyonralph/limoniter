use super::*;
use crate::gif::read;
use crate::moving::Moving;

/// A small deterministic generator.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (self.0 >> 16) as usize % below
    }
}

const DISPOSALS: [Disposal; 4] = [Disposal::Unspecified, Disposal::Keep, Disposal::Background, Disposal::Previous];

/// A random animation: frames anywhere, with every disposal, tables of their own, and see-through parts. `most` is
/// how many colours a table has at most.
fn random(dice: &mut Dice, width: usize, height: usize, most: usize, solid: bool) -> Vec<u8> {
    let colours = |dice: &mut Dice| -> Vec<[u8; 3]> {
        let count = 1 + dice.roll(most);
        (0..count).map(|_| [dice.roll(256) as u8, dice.roll(256) as u8, dice.roll(256) as u8]).collect()
    };
    let shared = colours(dice);
    let loops = [None, Some(0), Some(3)][dice.roll(3)];
    let mut w = Writer::new(width, height, Some(&shared), 0, 0, loops);
    w.block(b"\x21\xFE\x02hi\x00");
    for n in 0..1 + dice.roll(9) {
        let whole = solid && n == 0;
        let (x, y) = if whole { (0, 0) } else { (dice.roll(width), dice.roll(height)) };
        let (fw, fh) = if whole { (width, height) } else { (1 + dice.roll(width - x + 2), 1 + dice.roll(height - y + 2)) };
        let own = (dice.roll(2) == 0).then(|| colours(dice));
        let count = own.as_ref().unwrap_or(&shared).len();
        let transparent = (!whole && dice.roll(2) == 0).then(|| dice.roll(count) as u8);
        let flat = dice.roll(2) == 0;
        let one = dice.roll(count) as u8;
        let indexes: Vec<u8> = (0..fw * fh).map(|_| if flat { one } else { dice.roll(count) as u8 }).collect();
        let disposal = DISPOSALS[if solid { dice.roll(2) } else { dice.roll(4) }];
        w.frame(&Frame { x, y, width: fw, height: fh, delay: dice.roll(40) as u16, disposal, waits: false, transparent, table: own.map(Cow::Owned), indexes: indexes.into() });
    }
    w.finish()
}

fn wanted(width: usize, height: usize, how: How, at: [f64; 2]) -> Wanted {
    Wanted { width, height, how, at, sharp: true, spare: None, join: false, clip: None, one_palette: false }
}

fn made(gif: &Gif, wanted: &Wanted) -> Gif {
    let gif = read(make(gif, wanted, &Progress::default()).unwrap()).unwrap();
    assert_eq!(gif.trouble, None);
    gif
}

/// Every frame as it's shown, clear pixels all the same.
fn shown(gif: &Gif) -> Vec<Vec<[u8; 4]>> {
    let mut c = Composer::new(gif.clone());
    let all = (0..gif.frames.len()).map(|n| c.draw(n).as_chunks::<4>().0.to_vec()).collect();
    assert_eq!(c.trouble(), None);
    all
}

/// The plain answer: each whole frame, each new pixel taken from the nearest old one.
fn plain(gif: &Gif, wanted: &Wanted) -> Vec<Vec<[u8; 4]>> {
    let p = place((gif.width, gif.height), wanted);
    let spare = wanted.spare.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
    shown(gif)
        .iter()
        .map(|canvas| {
            (0..wanted.width * wanted.height)
                .map(|n| {
                    let x = ((n % wanted.width) as f64 + 0.5 - p.left) * (gif.width as f64 / p.width);
                    let y = ((n / wanted.width) as f64 + 0.5 - p.top) * (gif.height as f64 / p.height);
                    if x < 0.0 || y < 0.0 || x >= gif.width as f64 || y >= gif.height as f64 { spare } else { canvas[y as usize * gif.width + x as usize] }
                })
                .collect()
        })
        .collect()
}

fn same_timing(a: &Gif, b: &Gif) {
    assert_eq!((a.frames.len(), a.loops, a.comments()), (b.frames.len(), b.loops, b.comments()));
    assert!(a.frames.iter().zip(&b.frames).all(|(a, b)| a.delay == b.delay));
}

#[test]
fn random_animations_cropped_and_fitted_are_the_plain_answer_frame_by_frame() {
    let mut dice = Dice(11);
    for round in 0..500 {
        let (w, h) = (1 + dice.roll(14), 1 + dice.roll(14));
        let solid = round % 3 == 0;
        // Few enough colours that all the frames' together fit one table.
        let gif = read(random(&mut dice, w, h, 12, solid)).unwrap();
        for how in How::ALL {
            let mut want = wanted(1 + dice.roll(18), 1 + dice.roll(18), how, [dice.roll(5) as f64 / 4.0, dice.roll(5) as f64 / 4.0]);
            want.spare = (dice.roll(2) == 0).then_some([9, 8, 7]);
            let new = made(&gif, &want);
            assert_eq!((new.width, new.height), (want.width, want.height));
            same_timing(&gif, &new);
            let (ours, right) = (shown(&new), plain(&gif, &want));
            for n in 0..ours.len() {
                assert!(ours[n] == right[n], "round {round}, {want:?}, {w} by {h}, frame {n}");
            }
            // Joined, what's seen at each moment is the same, in no more frames.
            let joined = made(&gif, &Wanted { join: true, ..want.clone() });
            assert!(joined.frames.len() <= new.frames.len());
            assert_eq!(joined.length(), new.length());
            let moments = |gif: &Gif, frames: Vec<Vec<[u8; 4]>>| -> Vec<Vec<[u8; 4]>> { gif.frames.iter().zip(frames).flat_map(|(f, s)| vec![s; played(f.delay) as usize]).collect() };
            assert!(moments(&joined, shown(&joined)) == moments(&new, ours), "round {round}, {want:?} joined");
        }
    }
}

#[test]
fn cropping_loses_no_colour_with_256_in_every_frame() {
    let mut dice = Dice(5);
    let mut w = Writer::new(40, 30, None, 0, 0, Some(0));
    for n in 0..4 {
        let table: Vec<[u8; 3]> = (0..=255).map(|i| [i, n * 50, dice.roll(256) as u8]).collect();
        let indexes: Vec<u8> = (0..1200).map(|i| (i % 256) as u8).collect();
        w.frame(&Frame { x: 0, y: 0, width: 40, height: 30, delay: 7, disposal: Disposal::Keep, waits: false, transparent: None, table: Some(table.into()), indexes: indexes.into() });
    }
    let gif = read(w.finish()).unwrap();
    let want = wanted(20, 30, How::Crop, [0.5, 0.0]);
    let new = made(&gif, &want);
    assert_eq!(new.frames[2].table, gif.frames[2].table, "its own table, as it was");
    assert!(shown(&new) == plain(&gif, &want));
    // Filling the same height needs no scaling, so it's the same cut.
    assert_eq!(make(&gif, &Wanted { how: How::Fill, sharp: false, ..want.clone() }, &Progress::default()), make(&gif, &want, &Progress::default()));
    // Twice the size with sharp pixels keeps all 256 in each frame too.
    let twice = wanted(80, 60, How::Stretch, [0.0, 0.0]);
    assert!(shown(&made(&gif, &twice)) == plain(&gif, &twice));
}

#[test]
fn the_nine_places_keep_the_right_pixels() {
    // Each pixel's colour is its place: 6 by 5, cut to 2 by 2.
    let table: Vec<[u8; 3]> = (0..30).map(|n| [n % 6 * 10, n / 6 * 10, 0]).collect();
    let mut w = Writer::new(6, 5, Some(&table), 0, 0, None);
    w.frame(&Frame { x: 0, y: 0, width: 6, height: 5, delay: 0, disposal: Disposal::Keep, waits: false, transparent: None, table: None, indexes: (0..30).collect::<Vec<u8>>().into() });
    let gif = read(w.finish()).unwrap();
    for (row, top) in [0u8, 1, 3].into_iter().enumerate() {
        for (col, left) in [0u8, 2, 4].into_iter().enumerate() {
            let new = made(&gif, &wanted(2, 2, How::Crop, [col as f64 / 2.0, row as f64 / 2.0]));
            let right: Vec<[u8; 4]> = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| [(left + x) * 10, (top + y) * 10, 0, 255]).to_vec();
            assert_eq!(shown(&new)[0], right, "row {row}, column {col}");
        }
    }
}

#[test]
fn any_animation_to_80_by_80_from_the_top() {
    // A tall picture: the top half blue with a red square that moves, the bottom half green.
    let table = [[0, 0, 200], [0, 200, 0], [200, 0, 0], [0, 0, 0]];
    let mut w = Writer::new(160, 320, Some(&table), 0, 0, Some(0));
    let back: Vec<u8> = (0..160 * 320).map(|n| u8::from(n / 160 >= 160)).collect();
    w.frame(&Frame { x: 0, y: 0, width: 160, height: 320, delay: 12, disposal: Disposal::Keep, waits: false, transparent: None, table: None, indexes: back.into() });
    for n in 0..5 {
        w.frame(&Frame { x: n * 20, y: 40, width: 40, height: 40, delay: 5 + n as u16, disposal: Disposal::Previous, waits: false, transparent: None, table: None, indexes: vec![2; 1600].into() });
    }
    let gif = read(w.finish()).unwrap();
    for sharp in [false, true] {
        let new = made(&gif, &Wanted { sharp, ..wanted(80, 80, How::Fill, [0.5, 0.0]) });
        assert_eq!((new.width, new.height), (80, 80));
        same_timing(&gif, &new);
        for (n, frame) in shown(&new).iter().enumerate() {
            // Smoothing mixes the last row or two with what's just past the cut.
            assert!(frame.iter().all(|p| p[3] == 255) && frame[..78 * 80].iter().all(|p| p[1] == 0), "frame {n}: nothing of the green bottom half");
            let reds = frame.iter().filter(|p| p[0] > 150).count();
            assert!(if n == 0 { reds == 0 } else { reds.abs_diff(400) < 40 }, "frame {n} has its square: {reds}");
        }
        // Only what changed is written.
        assert!(new.frames[1..].iter().all(|f| f.width <= 50 && f.height <= 24), "{:?}", new.frames[2]);
    }
}

#[test]
fn smooth_scaling_keeps_flat_colours_hard_edges_and_whatever_stands_still() {
    let mut dice = Dice(77);
    // A noisy back that stands still, and a disc that moves over it, see-through round the outside.
    let table: Vec<[u8; 3]> = (0..255).map(|_| [dice.roll(256) as u8, dice.roll(256) as u8, dice.roll(256) as u8]).collect();
    let mut w = Writer::new(120, 90, Some(&table), 0, 0, Some(0));
    let back: Vec<u8> = (0..120 * 90).map(|n| if (n % 120) < 10 { 255 } else { dice.roll(255) as u8 }).collect();
    w.frame(&Frame { x: 0, y: 0, width: 120, height: 90, delay: 4, disposal: Disposal::Keep, waits: false, transparent: Some(255), table: None, indexes: back.into() });
    for n in 0..8 {
        w.frame(&Frame { x: 10 + n * 4, y: 30, width: 20, height: 20, delay: 4, disposal: Disposal::Previous, waits: false, transparent: None, table: None, indexes: vec![n as u8; 400].into() });
    }
    let gif = read(w.finish()).unwrap();
    let new = made(&gif, &Wanted { sharp: false, ..wanted(50, 50, How::Fill, [0.0, 0.5]) });
    let frames = shown(&new);
    assert!(frames.iter().flatten().all(|p| p[3] == 0 || p[3] == 255));
    assert!(frames[0][0][3] == 0 && frames[0][20][3] == 255);
    // Nothing above or below the disc's path ever changes.
    for (n, frame) in frames.iter().enumerate() {
        assert!(frame[..14 * 50] == frames[0][..14 * 50] && frame[32 * 50..] == frames[0][32 * 50..], "frame {n} flickers");
    }
    // One colour all over stays that colour.
    let mut w = Writer::new(33, 21, Some(&[[123, 45, 67]]), 0, 0, None);
    w.frame(&Frame { x: 0, y: 0, width: 33, height: 21, delay: 4, disposal: Disposal::Keep, waits: false, transparent: None, table: None, indexes: vec![0; 33 * 21].into() });
    let one = read(w.finish()).unwrap();
    for (width, height) in [(80, 80), (7, 5), (1, 1), (33, 100)] {
        assert!(shown(&made(&one, &Wanted { sharp: false, ..wanted(width, height, How::Stretch, [0.5; 2]) }))[0].iter().all(|p| *p == [123, 45, 67, 255]));
    }
}

#[test]
fn many_colours_shrunk_smoothly_come_out_near_the_truth() {
    // A gradient whose colours change through the frames: more than one table holds.
    let mut w = Writer::new(100, 100, None, 0, 0, Some(0));
    for n in 0..6usize {
        let table: Vec<[u8; 3]> = (0..256).map(|i| [(i / 16 * 17) as u8, (i % 16 * 17) as u8, (n * 50) as u8]).collect();
        let indexes: Vec<u8> = (0..10_000).map(|i| ((i / 100 * 16 / 100) * 16 + i % 100 * 16 / 100) as u8).collect();
        w.frame(&Frame { x: 0, y: 0, width: 100, height: 100, delay: 9, disposal: Disposal::Background, waits: false, transparent: None, table: Some(table.into()), indexes: indexes.into() });
    }
    let gif = read(w.finish()).unwrap();
    let want = Wanted { sharp: false, ..wanted(90, 70, How::Stretch, [0.5; 2]) };
    let new = made(&gif, &want);
    let off = |frames: Vec<Vec<[u8; 4]>>, right: &[Vec<[u8; 4]>]| frames.iter().flatten().zip(right.iter().flatten()).map(|(a, b)| distance(oklab(as_f32([a[0], a[1], a[2]])), oklab(as_f32([b[0], b[1], b[2]]))).sqrt()).sum::<f32>() / (6.0 * 6300.0);
    let error = off(shown(&new), &plain(&gif, &want));
    assert!(error < 3.0, "{error} off on average");
}

#[test]
fn a_frame_outside_the_crop_takes_its_time_and_joining_gives_it_to_the_one_before() {
    let mut w = Writer::new(20, 20, Some(&[[1, 2, 3], [4, 5, 6]]), 0, 0, Some(0));
    let mut put = |x: usize, side: usize, delay: u16| w.frame(&Frame { x, y: x, width: side, height: side, delay, disposal: Disposal::Keep, waits: false, transparent: None, table: None, indexes: vec![u8::from(x > 0); side * side].into() });
    put(0, 20, 1);
    put(15, 5, 30);
    put(5, 5, 9);
    let gif = read(w.finish()).unwrap();
    let want = wanted(10, 10, How::Crop, [0.0, 0.0]);
    let new = made(&gif, &want);
    same_timing(&gif, &new);
    let frames = shown(&new);
    assert!(frames[0] == frames[1] && frames[1] != frames[2]);
    let joined = made(&gif, &Wanted { join: true, ..want });
    assert_eq!(joined.frames.iter().map(|f| f.delay).collect::<Vec<_>>(), [40, 9], "a delay of 1 plays as 10");
}

#[test]
fn a_damaged_gif_is_cropped_as_it_shows() {
    let mut dice = Dice(8);
    for _ in 0..60 {
        let whole = random(&mut dice, 12, 12, 12, true);
        let end = 40 + dice.roll(whole.len() - 40);
        let Ok(gif) = read(&whole[..end]) else { continue };
        for how in [How::Crop, How::Stretch] {
            let want = wanted(7, 9, how, [0.5, 0.0]);
            let new = made(&gif, &want);
            let mut c = Composer::new(gif.clone());
            let last = gif.frames.len() - 1;
            c.draw(last);
            let p = place((12, 12), &want);
            let right: Vec<[u8; 4]> = (0..63).map(|n| c.canvas().as_chunks::<4>().0[((((n / 7) as f64 + 0.5 - p.top) * 12.0 / p.height) as usize) * 12 + (((n % 7) as f64 + 0.5 - p.left) * 12.0 / p.width) as usize]).collect();
            assert!(shown(&new)[last] == right);
        }
    }
}

#[test]
fn shapes_are_read_and_the_largest_that_fits_is_worked_out() {
    assert_eq!(ratio("16:9"), Some((16.0, 9.0)));
    assert_eq!(ratio(" 21 / 9 "), Some((21.0, 9.0)));
    assert_eq!(ratio("1.85"), Some((1.85, 1.0)));
    assert!(["", "0:4", "a:b", "1:2:3", "-1", "1:0"].iter().all(|t| ratio(t).is_none()));
    assert_eq!(largest((640, 480), (16.0, 9.0)), (640, 360));
    assert_eq!(largest((640, 480), (9.0, 16.0)), (270, 480));
    assert_eq!(largest((640, 480), (1.0, 1.0)), (480, 480));
    assert_eq!(largest((5, 1000), (1000.0, 1.0)), (5, 1));
    assert!(is_pixel_art(2, 1, &[1, 2, 3, 255, 0, 0, 0, 0]) && !is_pixel_art(400, 1, &[0; 1600]));
}

#[test]
fn it_stops_when_told_to_and_refuses_the_impossible() {
    let gif = read(random(&mut Dice(1), 9, 9, 4, true)).unwrap();
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(make(&gif, &wanted(5, 5, How::Crop, [0.0; 2]), &progress).is_err());
    assert!(make(&gif, &wanted(0, 5, How::Crop, [0.0; 2]), &Progress::default()).is_err());
    assert!(make(&gif, &wanted(MOST_SIDE, MOST_SIDE, How::Fit, [0.0; 2]), &Progress::default()).is_err());
}

/// Cropped and resized files written out beside what they should show, for other programs to read:
/// LIMONITER_GIF_OUT is the folder, and LIMONITER_GIF_IN more GIFs to do the same with.
#[test]
#[ignore = "writes files for ffmpeg and Pillow to check"]
fn files_for_other_programs_to_read() {
    let out = std::path::PathBuf::from(std::env::var_os("LIMONITER_GIF_OUT").expect("LIMONITER_GIF_OUT"));
    let mut sources: Vec<(String, Vec<u8>)> = Vec::new();
    let mut dice = Dice(99);
    for n in 0..40 {
        sources.push((format!("random{n}"), random(&mut dice, 30 + n, 50 - n, if n % 4 == 0 { 256 } else { 12 }, n % 2 == 0)));
    }
    if let Some(folder) = std::env::var_os("LIMONITER_GIF_IN") {
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            if file.path().extension().is_some_and(|e| e == "gif") {
                sources.push((file.path().file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read(file.path()).unwrap()));
            }
        }
    }
    for (name, bytes) in sources {
        let gif = read(bytes.clone()).unwrap();
        std::fs::write(out.join(format!("{name}.gif")), &bytes).unwrap();
        for (n, how) in How::ALL.into_iter().enumerate() {
            let want = Wanted { sharp: n % 2 == 1, ..wanted(80, 80, how, [0.5, 0.0]) };
            let started = std::time::Instant::now();
            let made = make(&gif, &want, &Progress::default()).unwrap();
            println!("{name} {how:?}: {} frames, {} to {} bytes in {:?}", gif.frames.len(), bytes.len(), made.len(), started.elapsed());
            std::fs::write(out.join(format!("{name}-{how:?}.gif")), &made).unwrap();
            let new = read(made).unwrap();
            let flat: Vec<u8> = shown(&new).into_iter().flatten().flatten().collect();
            std::fs::write(out.join(format!("{name}-{how:?}.rgba")), flat).unwrap();
            std::fs::write(out.join(format!("{name}-{how:?}.txt")), new.frames.iter().map(|f| f.delay.to_string()).collect::<Vec<_>>().join(" ")).unwrap();
        }
        let flat: Vec<u8> = shown(&gif).into_iter().flatten().flatten().collect();
        std::fs::write(out.join(format!("{name}.rgba")), flat).unwrap();
        // Clips of it, at its own size: from part of the way in, one frame alone, and to the last frame.
        let count = gif.frames.len();
        for (first, last) in [(count / 3, count * 2 / 3), (count / 2, count / 2), (count / 2, count - 1), (0, count / 2)] {
            let want = Wanted { clip: Some((first, last)), ..wanted(gif.width, gif.height, How::Crop, [0.5; 2]) };
            let progress = Progress::default();
            let made = make(&gif, &want, &progress).unwrap();
            let fewer = if progress.fewer.load(std::sync::atomic::Ordering::Relaxed) { "-fewer" } else { "" };
            println!("{name} clip {first} to {last}: {} to {} bytes{fewer}", bytes.len(), made.len());
            std::fs::write(out.join(format!("{name}-clip-{first}-{last}{fewer}.gif")), &made).unwrap();
        }
    }
}

/// Every frame as it's shown, put together without `Composer`: each from a clean screen, following the rules plainly.
fn by_hand(gif: &Gif) -> Vec<Vec<[u8; 4]>> {
    let mut screen = vec![[0u8; 4]; gif.width * gif.height];
    let mut all = Vec::new();
    for frame in &gif.frames {
        let before = screen.clone();
        let inside = |n: usize| {
            let (x, y) = (frame.x + n % frame.width, frame.y + n / frame.width);
            (x < gif.width && y < gif.height).then(|| y * gif.width + x)
        };
        for (n, index) in gif.indexes(frame).0.into_iter().enumerate() {
            if let (Some(at), Some(i)) = (inside(n), index.filter(|i| Some(*i) != frame.transparent)) {
                let [r, g, b] = gif.colours(frame).get(usize::from(i)).copied().unwrap_or_default();
                screen[at] = [r, g, b, 255];
            }
        }
        all.push(screen.clone());
        match frame.disposal {
            Disposal::Background => (0..frame.width * frame.height).filter_map(inside).for_each(|at| screen[at] = [0; 4]),
            Disposal::Previous => screen = before,
            _ => {}
        }
    }
    all
}

#[test]
fn clips_of_random_animations_are_the_frames_they_were_with_every_disposal() {
    let mut dice = Dice(77);
    let (mut begun, mut redrawn) = (std::collections::HashSet::new(), 0);
    for round in 0..1500 {
        let (w, h) = (1 + dice.roll(14), 1 + dice.roll(14));
        let gif = read(random(&mut dice, w, h, 12, round % 3 == 0)).unwrap();
        // A first frame larger than the screen makes the screen larger.
        let (w, h) = (gif.width, gif.height);
        let count = gif.frames.len();
        let first = dice.roll(count);
        // Often to the last frame, and often one frame alone.
        let last = [count - 1, first, first + dice.roll(count - first)][dice.roll(3)];
        let clip = Some((first, last));
        let whole = by_hand(&gif);
        let new = made(&gif, &Wanted { clip, ..wanted(w, h, How::Fill, [0.5; 2]) });
        assert_eq!(by_hand(&new), whole[first..=last], "round {round}, frames {first} to {last} of {count}");
        assert_eq!(by_hand(&new), shown(&new));
        assert!(new.frames.iter().all(|f| f.table.is_none()), "so few colours need no tables but the one");
        assert_eq!((new.loops, new.comments()), (gif.loops, gif.comments()));
        assert!(new.frames.iter().map(|f| f.delay).eq(gif.frames[first..=last].iter().map(|f| f.delay)), "each frame's own time");
        if first > 0 && last > first {
            begun.insert(format!("{:?}", gif.frames[first].disposal));
            let keep = [0, 0, w, h];
            redrawn += usize::from(matches!(begins(&gif, (first, last), keep), Begins::Cannot));
        }
        // Cropped and scaled at once, it's the same clip of the whole thing cropped and scaled.
        let want = Wanted { clip, ..wanted(1 + dice.roll(20), 1 + dice.roll(20), How::ALL[dice.roll(4)], [0.0, 1.0]) };
        assert_eq!(by_hand(&made(&gif, &want)), plain(&gif, &want)[first..=last], "round {round}: {want:?}");
        // Joining the same frames keeps the pictures and the time they take.
        let joined = made(&gif, &Wanted { join: true, ..want.clone() });
        assert_eq!(joined.length(), gif.frames[first..=last].iter().map(|f| crate::gif::played(f.delay)).sum::<u32>());
    }
    assert!(begun.len() == 4 && redrawn > 20, "every disposal began a clip ({begun:?}), and {redrawn} had to be redrawn");
}

#[test]
fn a_clip_from_the_first_frame_keeps_the_file_as_it_was_and_all_of_them_is_no_clip() {
    // One table for all, as a frame's own can make the one for all another.
    let mut dice = Dice(5);
    let mut w = Writer::new(12, 9, Some(&[[200, 0, 0], [0, 200, 0], [0, 0, 200], [9, 9, 9]]), 0, 0, Some(0));
    for n in 0..7 {
        let (width, height) = if n == 0 { (12, 9) } else { (1 + dice.roll(12), 1 + dice.roll(9)) };
        w.frame(&Frame { x: 0, y: 0, width, height, delay: 5, disposal: Disposal::Keep, waits: false, transparent: (n > 0).then_some(3), table: None, indexes: (0..width * height).map(|_| dice.roll(if n == 0 { 3 } else { 4 }) as u8).collect::<Vec<u8>>().into() });
    }
    let gif = read(w.finish()).unwrap();
    let count = gif.frames.len();
    assert!(count > 3);
    let all = wanted(12, 9, How::Crop, [0.5; 2]);
    let plain = make(&gif, &all, &Progress::default()).unwrap();
    assert_eq!(make(&gif, &Wanted { clip: Some((0, count - 1)), ..all.clone() }, &Progress::default()).unwrap(), plain);
    let short = make(&gif, &Wanted { clip: Some((0, count - 2)), ..all.clone() }, &Progress::default()).unwrap();
    assert_eq!(short[..short.len() - 1], plain[..short.len() - 1], "byte for byte, without the last frame");
    // Numbers past the end are brought back to it.
    assert_eq!(made(&gif, &Wanted { clip: Some((count + 5, 2)), ..all }).frames.len(), 1);
}

#[test]
fn a_clip_that_begins_with_more_colours_than_a_frame_holds_says_so() {
    // Two frames side by side, each with 256 colours of its own, kept on the screen together.
    let mut w = Writer::new(32, 16, None, 0, 0, Some(0));
    for half in 0..3usize {
        let table: Vec<[u8; 3]> = (0..256).map(|n| [n as u8, (half * 90) as u8, 255 - n as u8]).collect();
        let x = half % 2 * 16;
        w.frame(&Frame { x, y: 0, width: 16, height: 16, delay: 5, disposal: Disposal::Keep, waits: false, transparent: None, table: Some(table.into()), indexes: (0..=255).collect::<Vec<u8>>().into() });
    }
    let gif = read(w.finish()).unwrap();
    let progress = Progress::default();
    let want = Wanted { clip: Some((1, 2)), ..wanted(32, 16, How::Crop, [0.5; 2]) };
    let new = read(make(&gif, &want, &progress).unwrap()).unwrap();
    assert!(progress.fewer.load(Ordering::Relaxed));
    let (was, now) = (by_hand(&gif), by_hand(&new));
    let off = was[1].iter().zip(&now[0]).flat_map(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c]))).max().unwrap();
    assert!(off <= 24, "the nearest colours: {off} off at most");
    assert!((0..16).all(|y| now[1][y * 32..][..16] == was[2][y * 32..][..16]), "what's drawn after is exact");
}

#[test]
fn a_redrawn_clips_colours_are_chosen_from_its_own_frames() {
    // 400 frames of one colour each: far too many for one table, while any 60 of them fit.
    let colour = |n: usize| [(n % 20 * 13) as u8, (n / 20 * 12) as u8, (n * 7 % 256) as u8];
    let mut w = Writer::new(12, 12, None, 0, 0, Some(0));
    for n in 0..400 {
        w.frame(&Frame { x: 0, y: 0, width: 12, height: 12, delay: 4, disposal: Disposal::Keep, waits: false, transparent: None, table: Some(vec![colour(n), [0; 3]].into()), indexes: vec![0; 144].into() });
    }
    let gif = read(w.finish()).unwrap();
    // Scaled smoothly, so it's redrawn with one palette for all.
    let want = Wanted { sharp: false, ..wanted(7, 7, How::Fill, [0.5; 2]) };
    let all = shown(&made(&gif, &want));
    assert!((0..400).any(|n| all[n][0][..3] != colour(n)), "the whole doesn't fit one table");
    for first in [0, 170, 340] {
        let clip = made(&gif, &Wanted { clip: Some((first, first + 59)), ..want.clone() });
        for (n, frame) in by_hand(&clip).iter().enumerate() {
            let [r, g, b] = colour(first + n);
            assert!(frame.iter().all(|p| *p == [r, g, b, 255]), "frame {n} from {first}");
        }
        assert!(clip.frames.iter().all(|f| f.table.is_none()), "one table does for all of them");
        assert!((60..=64).contains(&clip.table.as_ref().unwrap().len()), "and holds only the clip's colours");
    }
}
