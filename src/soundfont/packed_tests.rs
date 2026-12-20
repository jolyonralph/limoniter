use super::*;
use crate::soundfont::player::tests::{varied, with_low};
use crate::soundfont::tests::{chunk, tiny};
use std::time::Instant;

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        Temp(std::env::temp_dir().join(format!("limoniter-packed-{}-{name}", std::process::id())))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.0);
    }
}

fn file_of(bytes: &[u8], name: &str) -> Source {
    let file = Temp::new(name);
    std::fs::write(&file.0, bytes).unwrap();
    Source::open(&file.0).unwrap()
}

fn packed(source: &Source) -> Vec<u8> {
    let mut zip = Writer::new(Vec::new());
    pack(source, About { path: "A font.sf2".into(), ..About::default() }, "fonts/1", &mut zip, &Watch::default()).unwrap();
    zip.finish().unwrap()
}

fn reader(bytes: &[u8], name: &str) -> Reader {
    let file = Temp::new(name);
    std::fs::write(&file.0, bytes).unwrap();
    Reader::open(std::fs::File::open(&file.0).unwrap()).unwrap()
}

fn back(zip: &Reader) -> (Vec<u8>, Vec<String>) {
    let about = about(zip, "fonts/1").unwrap();
    let (whole, bad) = unpack(zip, "fonts/1", &about, &Watch::default()).unwrap();
    let mut out = Vec::new();
    whole.write(&mut out).unwrap();
    (out, bad)
}

#[test]
fn every_byte_comes_back() {
    // With something after the end, a chunk nobody knows, and a byte too many in the samples.
    let mut odd = with_low(&varied());
    odd.extend(chunk(b"junk", b"more"));
    odd.extend(b"and this");
    let mut cut_short = varied();
    cut_short.truncate(cut_short.len() - 3);
    let mut uneven = tiny();
    let at = uneven.windows(4).position(|w| w == b"smpl").unwrap() + 4;
    uneven[at] -= 1;
    for (i, bytes) in [tiny(), varied(), with_low(&varied()), odd, cut_short, uneven].into_iter().enumerate() {
        let zip = packed(&file_of(&bytes, &format!("a{i}")));
        let zip = reader(&zip, &format!("b{i}"));
        assert!(back(&zip) == (bytes.clone(), Vec::new()), "{i}");
        // And from memory, as one that came in a song is packed again.
        let about = about(&zip, "fonts/1").unwrap();
        let (whole, _) = unpack(&zip, "fonts/1", &about, &Watch::default()).unwrap();
        let again = packed(&Source::Whole(Arc::new(whole)));
        assert!(back(&reader(&again, &format!("c{i}"))).0 == bytes, "{i}");
    }
}

#[test]
fn each_piece_is_packed_as_suits_it_and_equal_ones_once() {
    let bytes = varied();
    let zip = reader(&packed(&file_of(&bytes, "d")), "e");
    let about = about(&zip, "fonts/1").unwrap();
    let kinds = |ending: &str| about.pieces.iter().filter(|p| p.file.ends_with(ending)).count();
    assert!(kinds(".flac") > 0 && kinds(".pcm") > 0, "{:?}", about.pieces);
    let files: HashSet<&str> = about.pieces.iter().map(|p| &p.file[..]).collect();
    assert!(files.len() < about.pieces.len(), "{:?}", about.pieces);
    assert_eq!(zip.names().count(), files.len() + 2);
    let (sized, sure) = size(&file_of(&bytes, "f"), true, &Watch::default()).unwrap();
    let real = packed(&file_of(&bytes, "g")).len() as u64;
    assert!(sure && sized.abs_diff(real) < real / 20 + 600, "{sized} for {real}");
}

#[test]
fn what_is_damaged_is_named_and_the_rest_is_whole() {
    let bytes = varied();
    let zip = packed(&file_of(&bytes, "h"));
    let there = about(&reader(&zip, "i"), "fonts/1").unwrap();
    let piece = there.pieces.iter().max_by_key(|p| p.count).unwrap();
    let mut bad = zip.clone();
    let at = bad.windows(piece.file.len()).position(|w| w == piece.file.as_bytes()).unwrap() + 2000;
    bad[at] ^= 0x10;
    let (out, names) = back(&reader(&bad, "j"));
    assert_eq!(names, ["wav"]);
    assert_eq!(out.len(), bytes.len());
    let wrong: Vec<usize> = (0..out.len()).filter(|i| out[*i] != bytes[*i]).collect();
    assert!(!wrong.is_empty() && wrong[wrong.len() - 1] - wrong[0] < piece.count * 2, "more than that piece is wrong");
    // Nothing in a damaged one stops the program.
    for i in (0..zip.len()).step_by(97) {
        let mut bad = zip.clone();
        bad[i] ^= 0xFF;
        let zip = reader(&bad, "k");
        if let Some(there) = about(&zip, "fonts/1") {
            _ = unpack(&zip, "fonts/1", &there, &Watch::default());
        }
    }
}

#[test]
fn it_stops_when_told_and_keeps_to_four_gigabytes() {
    let source = file_of(&varied(), "l");
    let watch = Watch::default();
    watch.stop();
    let mut zip = Writer::new(Vec::new());
    assert_eq!(pack(&source, About::default(), "fonts/1", &mut zip, &watch), Err(Fail::Stopped));
    assert!(matches!(size(&source, true, &watch), Err(Fail::Stopped)));
    // However long the work takes, it's taken in order.
    let mut order = Vec::new();
    let work = |i: usize| {
        std::thread::sleep(std::time::Duration::from_micros((i as u64 * 7919) % 300));
        Ok(i)
    };
    in_order(200, work, |i, done| { assert_eq!(i, done); order.push(i); Ok(()) }).unwrap();
    assert_eq!(order, (0..200).collect::<Vec<_>>());
    assert_eq!(in_order(200, work, |i, _| if i == 50 { Err(Fail::Stopped) } else { Ok(()) }), Err(Fail::Stopped));
}

/// For trying real ones by hand: `LIMONITER_FONTS` is a list of files, with `|` between. Nothing's written but in the
/// temporary folder.
#[test]
#[ignore]
fn real_ones_by_hand() {
    for path in std::env::var("LIMONITER_FONTS").unwrap().split('|').map(Path::new) {
        let source = Source::open(path).unwrap();
        let whole_len = source.places().len;
        let began = Instant::now();
        let (guess, sure) = size(&source, true, &Watch::default()).unwrap();
        let sized = began.elapsed();
        let temp = Temp::new("real");
        let began = Instant::now();
        let mut zip = Writer::new(std::io::BufWriter::new(std::fs::File::create(&temp.0).unwrap()));
        pack(&source, About::default(), "fonts/1", &mut zip, &Watch::default()).unwrap();
        zip.finish().unwrap().flush().unwrap();
        let packed = began.elapsed();
        let len = std::fs::metadata(&temp.0).unwrap().len();
        let zip = Reader::open(std::fs::File::open(&temp.0).unwrap()).unwrap();
        let there = about(&zip, "fonts/1").unwrap();
        let flacs = there.pieces.iter().filter(|p| p.file.ends_with("flac")).count();
        let files = zip.names().count();
        let began = Instant::now();
        let (whole, bad) = unpack(&zip, "fonts/1", &there, &Watch::default()).unwrap();
        let read = began.elapsed();
        assert!(bad.is_empty());
        // Compared as it comes, so that there's no third copy of a big one.
        struct Same(std::io::BufReader<std::fs::File>, u64);
        impl Write for Same {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                let mut theirs = vec![0; b.len()];
                self.0.read_exact(&mut theirs)?;
                assert!(theirs == b, "different near {}", self.1);
                self.1 += b.len() as u64;
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let mut same = Same(std::io::BufReader::new(std::fs::File::open(path).unwrap()), 0);
        whole.write(&mut same).unwrap();
        assert_eq!(same.1, whole_len);
        println!("{}: {:.1} MB, packed {:.1} MB ({:.0}%) in {packed:.1?}; guessed {:.1} (sure {sure}) in {sized:.1?}; {} pieces, {flacs} FLAC, {files} files; read back in {read:.1?}, byte for byte", path.file_name().unwrap().to_string_lossy(), whole_len as f64 / 1e6, len as f64 / 1e6, len as f64 * 100.0 / whole_len as f64, guess as f64 / 1e6, there.pieces.len());
    }
    #[cfg(target_os = "linux")]
    println!("{}", std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with("VmHWM")).unwrap());
}
