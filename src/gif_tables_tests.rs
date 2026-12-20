use super::*;
use crate::gif::{Composer, Disposal};
use crate::gif_fit::{How, Progress, Wanted, make};
use crate::moving::Moving;

fn shown(bytes: &[u8]) -> Vec<Vec<[u8; 4]>> {
    let gif = read(bytes.to_vec()).unwrap();
    assert_eq!(gif.trouble, None);
    let mut c = Composer::new(gif.clone());
    (0..gif.frames.len()).map(|n| c.draw(n).as_chunks::<4>().0.to_vec()).collect()
}

/// How many frames have a table of their own.
fn own(bytes: &[u8]) -> usize {
    read(bytes.to_vec()).unwrap().frames.iter().filter(|f| f.table.is_some()).count()
}

fn frame(indexes: Vec<u8>, transparent: Option<u8>, table: Option<Vec<Colour>>) -> Frame<'static> {
    Frame { x: 0, y: 0, width: 16, height: 16, delay: 5, disposal: Disposal::Keep, waits: false, transparent, table: table.map(Cow::Owned), indexes: indexes.into() }
}

fn gif(table: Option<&[Colour]>, frames: Vec<Frame<'_>>) -> Vec<u8> {
    let mut w = Writer::new(16, 16, table, 7, 0, Some(0));
    frames.iter().for_each(|f| w.frame(f));
    w.finish()
}

fn wanted(clip: Option<(usize, usize)>, one_palette: bool) -> Wanted {
    Wanted { width: 16, height: 16, how: How::Crop, at: [0.5; 2], sharp: true, spare: None, join: false, clip, one_palette }
}

fn colours(add: u8) -> Vec<Colour> {
    (0..=255).map(|n: u8| [n, n.wrapping_mul(3), add]).collect()
}

#[test]
fn a_table_that_says_nothing_new_is_never_written() {
    let all = colours(0);
    // The first frame's table is the one for all over again, the second's is that backwards, and the third's a part.
    let backwards: Vec<Colour> = all.iter().rev().copied().collect();
    let made = gif(Some(&all), vec![frame((0..=255).collect(), None, Some(all.clone())), frame((0..=255).collect(), None, Some(backwards)), frame((0..=255).map(|n| n % 4).collect(), Some(3), Some(all[40..44].to_vec())), frame((0..=255).rev().collect(), None, None)]);
    assert_eq!(own(&made), 3);
    let new = settle(made.clone(), Rule::AsNeeded).unwrap();
    assert_eq!((own(&new), shown(&new)), (0, shown(&made)));
    let (was, now) = (read(made).unwrap(), read(new).unwrap());
    assert_eq!((now.table, now.background, now.loops), (was.table, 7, Some(0)), "the one for all is as it was");
}

#[test]
fn colours_that_fit_one_table_get_one_and_those_that_dont_keep_theirs() {
    let some = |add: u8| -> Vec<Colour> { (0..100u8).map(|n| [n, 255 - n, add]).collect() };
    let frames = |adds: &[u8]| adds.iter().map(|a| frame((0..=255).map(|n| n % 100).collect(), None, Some(some(*a)))).collect::<Vec<_>>();
    let two = gif(None, frames(&[1, 2]));
    let new = settle(two.clone(), Rule::AsNeeded).unwrap();
    assert_eq!((own(&new), shown(&new)), (0, shown(&two)));
    let three = gif(None, frames(&[1, 2, 3]));
    assert_eq!(settle(three.clone(), Rule::AsNeeded).unwrap(), three, "300 colours don't fit, and there's none for all");
    assert_eq!(settle(three, Rule::One), None);
    // With one for all, only the frame it can't show has its own.
    let mixed = gif(Some(&some(1)), frames(&[2, 1, 3]));
    let new = settle(mixed.clone(), Rule::AsNeeded).unwrap();
    assert_eq!((own(&new), shown(&new)), (2, shown(&mixed)));
    assert!(read(new).unwrap().frames[1].table.is_none());
}

/// Sixteen strips in turn on a whole picture, with one table of 256 colours.
fn strips(clear_corner: bool) -> Vec<u8> {
    let mut w = Writer::new(16, 16, Some(&colours(9)), 0, 0, Some(0));
    w.frame(&frame((0..=255).map(|n| if clear_corner && n == 0 { 17 } else { n }).collect(), clear_corner.then_some(17), None));
    for n in 0..8u8 {
        w.frame(&Frame { y: usize::from(n) * 2, height: 2, ..frame((0..32).map(|i| i + n * 5).collect(), None, None) });
    }
    w.finish()
}

#[test]
fn a_clips_rebuilt_first_frame_uses_the_table_for_all() {
    for clear_corner in [false, true] {
        let whole = strips(clear_corner);
        let gif = read(whole.clone()).unwrap();
        for (first, last) in [(0, 8), (0, 3), (3, 7), (5, 8), (4, 4)] {
            let new = make(&gif, &wanted(Some((first, last)), false), &Progress::default()).unwrap();
            assert_eq!(own(&new), 0, "{first} to {last}");
            assert_eq!(shown(&new), shown(&whole)[first..=last]);
        }
    }
}

#[test]
fn a_first_frame_with_every_colour_and_a_gap_takes_the_nearest_to_the_table_there_is() {
    // All 256 colours drawn over two frames, and a pixel nothing reaches: one more than there are numbers.
    let mut w = Writer::new(16, 17, Some(&colours(9)), 0, 0, None);
    for part in 0..3u8 {
        let indexes = (0..=255u8).map(|n| if part == 0 { n / 2 } else { n }).collect();
        w.frame(&Frame { ..frame(indexes, None, None) });
    }
    let whole = w.finish();
    let progress = Progress::default();
    let want = Wanted { height: 17, ..wanted(Some((1, 2)), false) };
    let new = make(&read(whole.clone()).unwrap(), &want, &progress).unwrap();
    assert_eq!(own(&new), 0);
    let (was, now) = (shown(&whole), shown(&new));
    assert_eq!(now[0].iter().filter(|p| p[3] == 0).count(), 16, "the gap stays a gap");
    assert!(was[1].iter().zip(&now[0]).all(|(a, b)| (0..3).all(|c| a[c].abs_diff(b[c]) < 16)));
}

#[test]
fn one_palette_for_every_frame_leaves_no_other_and_one_number_for_see_through() {
    // Three frames of 256 colours each, and then one that's partly see-through.
    let mut frames: Vec<Frame<'_>> = (0..3).map(|n| frame((0..=255).collect(), None, Some(colours(n * 80)))).collect();
    frames.push(frame((0..=255).map(|n| n / 8).collect(), Some(5), Some(colours(200))));
    let whole = gif(None, frames);
    let source = read(whole.clone()).unwrap();
    let tables = own(&make(&source, &wanted(None, false), &Progress::default()).unwrap());
    assert_eq!(tables, 4, "without it, each keeps its own");
    for want in [wanted(None, true), wanted(Some((1, 3)), true), Wanted { width: 9, height: 11, how: How::Fill, sharp: false, ..wanted(None, true) }, Wanted { width: 32, height: 32, how: How::Fill, ..wanted(None, true) }] {
        let progress = Progress::default();
        let new = make(&source, &want, &progress).unwrap();
        let made = read(new.clone()).unwrap();
        assert_eq!(own(&new), 0, "{want:?}");
        let clear = made.frames[0].transparent;
        assert!(clear.is_some() && made.frames.iter().all(|f| f.transparent == clear), "{want:?}");
        // The background is a colour that's drawn, and not see-through.
        let table = made.table.clone().unwrap();
        assert!(Some(made.background) != clear && shown(&new).iter().flatten().any(|p| p[3] != 0 && p[..3] == table[usize::from(made.background)]));
        if want.width == 16 {
            let (first, last) = want.clip.unwrap_or((0, 3));
            let off = shown(&whole)[first..=last].iter().flatten().zip(shown(&new).iter().flatten()).map(|(a, b)| (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).max().unwrap()).max().unwrap();
            assert!(off < 60, "still near: {off}");
        }
    }
    // When they all fit, nothing is lost by it.
    let few = strips(false);
    let new = make(&read(few.clone()).unwrap(), &wanted(None, true), &Progress::default()).unwrap();
    assert_eq!((own(&new), shown(&new)), (0, shown(&few)));
}

#[test]
fn a_full_small_table_grows_rather_than_lose_a_colour() {
    // Four colours, all drawn, and a frame with a table of its own that has a gap as well.
    let four = [[1, 2, 3], [200, 0, 0], [0, 200, 0], [0, 0, 200]];
    let mut last = four.to_vec();
    last.push([0; 3]);
    let made = gif(Some(&four), vec![frame((0..=255).map(|n| n % 4).collect(), None, None), frame((0..=255).map(|n| n % 5).collect(), Some(4), Some(last))]);
    for rule in [Rule::AsNeeded, Rule::Nearest, Rule::One] {
        let new = settle(made.clone(), rule).unwrap();
        assert_eq!((own(&new), shown(&new)), (0, shown(&made)), "{rule:?}");
    }
}
