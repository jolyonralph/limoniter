use super::*;
use crate::soundfont::SoundFont;
use crate::soundfont::player::tests::{varied, sound_alike, with_low};
use std::sync::Arc;

fn read(bytes: &[u8], name: &str) -> (Source, Arc<Bank>) {
    let path = std::env::temp_dir().join(format!("limoniter-part-{}-{name}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let source = Source::open(&path).unwrap();
    std::fs::remove_file(&path).ok();
    (source, ready(Arc::new(SoundFont::read(bytes).unwrap())))
}

fn written(part: &Whole) -> Vec<u8> {
    let mut out = Vec::new();
    part.write(&mut out).unwrap();
    out
}

#[test]
fn a_part_sounds_the_same_and_is_a_soundfont() {
    let bytes = varied();
    let (source, bank) = read(&bytes, "a");
    // The last two are for what it hasn't got, which other sounds stand in for.
    for (i, wanted) in [vec![(0, 0)], vec![(0, 5)], vec![(8, 5), (128, 0)], vec![(0, 30)], vec![(0, 0), (0, 5), (8, 5), (0, 30), (128, 0)], vec![(0, 99)], vec![(8, 0), (128, 40)]].into_iter().enumerate() {
        let wanted: Sounds = wanted.into_iter().collect();
        let part = cut(&source, &bank, &wanted).unwrap();
        let file = written(&part);
        assert!(file.len() < bytes.len(), "{i}");
        // Read as anyone would read it.
        let again = ready(Arc::new(SoundFont::read(&file).unwrap()));
        for sound in &wanted {
            assert!(sound_alike(&bank, &again, *sound), "{i}: {sound:?}");
        }
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize + 8, file.len());
    }
}

#[test]
fn only_what_is_used_comes_and_all_that_is_linked() {
    let (source, bank) = read(&varied(), "b");
    let part = cut(&source, &bank, &Sounds::from([(8, 5)])).unwrap();
    assert_eq!(part.font.presets.len(), 1);
    assert_eq!(part.font.instruments.len(), 1);
    // The noise, the steady one, and the other side of the noise, which no zone has.
    assert_eq!(part.font.headers.len(), 3);
    let file = written(&part);
    let at = file.windows(4).rposition(|w| w == b"shdr").unwrap() + 8;
    let link = |i: usize| (le16(&file, at + i * 46 + 42), le16(&file, at + i * 46 + 44));
    assert_eq!((link(0), link(1).1, link(2)), ((2, 4), 1, (0, 2)));
    assert_eq!(part.font.headers[2].end - part.font.headers[2].start, 3000);
    // A part of a part is as good.
    let drums = cut(&source, &bank, &Sounds::from([(128, 0), (0, 5)])).unwrap();
    let (again, small) = (Source::Whole(Arc::new(drums)), Sounds::from([(128, 0)]));
    let Source::Whole(whole) = &again else { unreachable!() };
    let from_part = cut(&again, &ready(whole.font.clone()), &small).unwrap();
    assert!(written(&from_part) == written(&cut(&source, &bank, &small).unwrap()));
    assert!(cut(&source, &bank, &Sounds::from([(0, 77)])).is_err());
}

#[test]
fn the_third_bytes_go_with_their_samples() {
    let bytes = with_low(&varied());
    let (source, bank) = read(&bytes, "c");
    let part = cut(&source, &bank, &Sounds::from([(0, 5), (0, 30)])).unwrap();
    let file = written(&part);
    let places = Places::find(&mut std::io::Cursor::new(&file)).unwrap().unwrap();
    assert_eq!(places.low.end - places.low.start, places.count() as u64);
    let from = Places::find(&mut std::io::Cursor::new(&bytes)).unwrap().unwrap();
    let low = |file: &[u8], places: &Places, at: u32, count: u32| file[places.low.start as usize + at as usize..][..count as usize].to_vec();
    for (new, old) in [(1, 1), (2, 2), (3, 3), (4, 4), (7, 8)] {
        let (new, old) = (&part.font.headers[new], &bank.font.headers[old]);
        assert_eq!(new.end - new.start, old.end - old.start);
        assert!(low(&file, &places, new.start, new.end - new.start) == low(&bytes, &from, old.start, old.end - old.start));
    }
}

/// Every sound of real SoundFonts by itself, as `packed::tests::real_ones_by_hand`.
#[test]
#[ignore]
fn real_parts_by_hand() {
    for path in std::env::var("LIMONITER_FONTS").unwrap().split('|').map(std::path::Path::new) {
        let source = Source::open(path).unwrap();
        let bank = ready(Arc::new(SoundFont::read_from(&mut std::fs::File::open(path).unwrap()).unwrap()));
        let (sounds, began) = (bank.sounds(), std::time::Instant::now());
        let (mut failed, mut biggest) = (Vec::new(), 0);
        for sound in &sounds {
            match cut(&source, &bank, &Sounds::from([(sound.bank, sound.program)])) {
                Ok(part) => biggest = biggest.max(part.places.len),
                Err(why) => failed.push(format!("{} {}: {why}", sound.bank, sound.program)),
            }
        }
        let some: Vec<_> = sounds.iter().step_by(sounds.len().div_ceil(12)).map(|s| (s.bank, s.program)).collect();
        let part = cut(&source, &bank, &some.iter().copied().collect()).unwrap();
        let part = ready(Arc::new(SoundFont::read(&written(&part)).unwrap()));
        // Some sounds have nothing to play on any of the keys tried.
        let alike = some.iter().filter(|s| std::panic::catch_unwind(|| sound_alike(&bank, &part, **s)).unwrap_or(true)).count();
        println!("{}: {} sounds, each cut in {:.1?} on average, the biggest {:.1} MB, not cut: {failed:?}; {alike} of {} alike", path.file_name().unwrap().to_string_lossy(), sounds.len(), began.elapsed() / sounds.len() as u32, biggest as f64 / 1e6, some.len());
        assert_eq!(alike, some.len());
    }
}
