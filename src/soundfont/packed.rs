//! A SoundFont packed small inside another file (a song's: see `midi_doc::inside`), with nothing lost: every byte of it
//! comes back as it was.
//!
//! Nearly all of a SoundFont is its samples. They're cut where the font says each begins and ends, and each piece is
//! kept as FLAC or deflated, whichever comes out smaller. Pieces that are the same are kept once. The rest of the file,
//! which is all but the samples, is deflated as it stands. What's been packed is unpacked again there and then, to see
//! that it's the same.

use super::{Places, SoundFont, Words, read_samples};
use crate::i18n::{tf, tr};
use crate::zip_pack::{DEFLATED, Reader, STORED, Writer};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};

/// A bank and program: bank 128 is the drum kits.
pub type Sounds = BTreeSet<(u16, u8)>;

/// The most samples in a piece, so that several are worked on at once and it can be stopped between them.
const MOST: usize = 1 << 22;
/// About the most pieces, as a zip has room for 65,535 files: past this, the small ones share.
const PIECES: usize = 20_000;
/// How much is really packed to tell how big the whole of something bigger would be.
const TRIED: usize = 24 << 20;
const FIRST: &str = "Limoniter SoundFont 1";
const ABOUT: &str = "about.txt";
const REST: &str = "rest.bin";

/// How far some work has come, in bytes, and whether it's to stop.
#[derive(Default)]
pub struct Watch {
    stop: AtomicBool,
    done: AtomicU64,
    all: AtomicU64,
}

impl Watch {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn expect(&self, more: u64) {
        self.all.fetch_add(more, Ordering::Relaxed);
    }

    fn step(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }

    /// From 0 to 1.
    pub fn progress(&self) -> f32 {
        let all = self.all.load(Ordering::Relaxed).max(1);
        (self.done.load(Ordering::Relaxed) as f32 / all as f32).min(1.0)
    }
}

/// Why something wasn't finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    Stopped,
    Wrong(String),
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        if e.kind() == std::io::ErrorKind::FileTooLarge {
            return Fail::Wrong(tr("With its SoundFonts in it, the song would be more than 4 GB, which is more than its kind of file can be. Keep only the sounds it uses, or none.").to_string());
        }
        Fail::Wrong(e.to_string())
    }
}

/// A SoundFont in memory, with all that's needed to make its file again.
pub struct Whole {
    pub places: Places,
    /// The file without its samples.
    pub(super) rest: Vec<u8>,
    pub font: Arc<SoundFont>,
    pub(super) low: Vec<u8>,
}

/// Where a SoundFont is to be had from.
pub enum Source {
    File(Mutex<std::fs::File>, Places),
    Whole(Arc<Whole>),
}

impl Places {
    /// Where the samples are, in the order they're in the file.
    fn cuts(&self) -> Vec<Range<u64>> {
        let mut cuts: Vec<Range<u64>> = [&self.samples, &self.low].into_iter().filter(|r| r.start < r.end).cloned().collect();
        cuts.sort_by_key(|r| r.start);
        cuts
    }

    /// What's round them.
    fn between(&self) -> Vec<Range<u64>> {
        let mut at = 0;
        let mut out = Vec::new();
        for cut in self.cuts().into_iter().chain(std::iter::once(self.len..self.len)) {
            out.push(at..cut.start);
            at = cut.end;
        }
        out
    }

    /// A place in the file, in what's left when the samples are taken out.
    fn in_rest(&self, at: u64) -> usize {
        (at - self.cuts().iter().filter(|c| c.end <= at).map(|c| c.end - c.start).sum::<u64>()) as usize
    }

    /// Whether they make sense, as those read from a damaged file may not.
    fn sound(&self) -> bool {
        let within = |r: &Range<u64>| r.start <= r.end && r.end <= self.len;
        let apart = self.cuts().windows(2).all(|w| w[0].end <= w[1].start);
        let clear = |r: &Range<u64>| self.cuts().iter().all(|c| r.end <= c.start || r.start >= c.end);
        let count = self.samples.end.wrapping_sub(self.samples.start);
        self.len <= u64::from(u32::MAX) + 8
            && [&self.info, &self.tables, &self.samples, &self.low].into_iter().all(within)
            && count.is_multiple_of(2)
            && (self.low.is_empty() || self.low.end - self.low.start == count / 2)
            && apart
            && clear(&self.info)
            && clear(&self.tables)
    }
}

impl Whole {
    pub(super) fn new(places: Places, rest: Vec<u8>, samples: Vec<i16>, low: Vec<u8>) -> Result<Whole, String> {
        let part = |r: &Range<u64>| rest.get(places.in_rest(r.start)..places.in_rest(r.end)).unwrap_or(&[]);
        let mut font = SoundFont::of_tables(part(&places.info), part(&places.tables))?;
        font.samples = samples;
        Ok(Whole { places, font: Arc::new(font), rest, low })
    }

    /// The file again, byte for byte.
    pub fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut rest = &self.rest[..];
        let cuts = self.places.cuts();
        for (i, between) in self.places.between().into_iter().enumerate() {
            let (some, more) = rest.split_at(((between.end - between.start) as usize).min(rest.len()));
            out.write_all(some)?;
            rest = more;
            match cuts.get(i) {
                Some(cut) if *cut == self.places.samples => {
                    for some in self.font.samples.chunks(1 << 16) {
                        out.write_all(&some.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
                    }
                }
                Some(_) => out.write_all(&self.low)?,
                None => {}
            }
        }
        Ok(())
    }
}

impl Source {
    pub fn open(path: &Path) -> Result<Source, String> {
        let wrong = |e: std::io::Error| tf!("The SoundFont couldn't be read ({e}).");
        let mut file = std::fs::File::open(path).map_err(wrong)?;
        let places = Places::find(&mut file).map_err(wrong)?.filter(|p| p.count() > 0);
        let places = places.ok_or_else(|| tr("This isn't a SoundFont 2 file: it doesn't start RIFF, sfbk.").to_string())?;
        Ok(Source::File(Mutex::new(file), places))
    }

    pub fn places(&self) -> &Places {
        match self {
            Source::File(_, places) => places,
            Source::Whole(whole) => &whole.places,
        }
    }

    fn bytes(&self, at: &Range<u64>) -> std::io::Result<Vec<u8>> {
        match self {
            Source::File(file, _) => Places::bytes(&mut *file.lock().unwrap_or_else(PoisonError::into_inner), at),
            // Only ever asked for what's outside the samples.
            Source::Whole(w) => Ok(w.rest[w.places.in_rest(at.start)..w.places.in_rest(at.end)].to_vec()),
        }
    }

    pub(super) fn info(&self) -> std::io::Result<Vec<u8>> {
        self.bytes(&self.places().info)
    }

    pub(super) fn tables(&self) -> std::io::Result<Vec<u8>> {
        self.bytes(&self.places().tables)
    }

    fn rest(&self) -> std::io::Result<Vec<u8>> {
        match self {
            Source::File(..) => Ok(self.places().between().iter().map(|r| self.bytes(r)).collect::<Result<Vec<_>, _>>()?.concat()),
            Source::Whole(whole) => Ok(whole.rest.clone()),
        }
    }

    /// Some of the samples, and the third byte of each if there is one.
    pub(super) fn samples(&self, at: Range<usize>) -> std::io::Result<(Vec<i16>, Vec<u8>)> {
        match self {
            Source::File(file, places) => {
                let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
                file.seek(SeekFrom::Start(places.samples.start + at.start as u64 * 2))?;
                let samples = read_samples(&mut *file, at.len())?;
                let mut low = vec![0; if places.low.is_empty() { 0 } else { at.len() }];
                if !low.is_empty() {
                    file.seek(SeekFrom::Start(places.low.start + at.start as u64))?;
                    file.read_exact(&mut low)?;
                }
                Ok((samples, low))
            }
            Source::Whole(whole) => Ok((whole.font.samples[at.clone()].to_vec(), if whole.low.is_empty() { Vec::new() } else { whole.low[at].to_vec() })),
        }
    }

    /// What it says of itself.
    pub fn words(&self) -> Words {
        Words::read(&self.info().unwrap_or_default())
    }
}

/// Enough to know a SoundFont's file again: how long it is, and a sum of its beginning and of its end, where its
/// instruments are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Print {
    len: u64,
    start: u32,
    end: u32,
}

impl Print {
    pub fn of(path: &Path) -> Option<Print> {
        const SOME: u64 = 1 << 16;
        let mut file = std::fs::File::open(path).ok()?;
        let len = file.seek(SeekFrom::End(0)).ok()?;
        let start = Places::bytes(&mut file, &(0..len.min(SOME))).ok()?;
        let end = Places::bytes(&mut file, &(len.saturating_sub(SOME)..len)).ok()?;
        Some(Print { len, start: crate::dev_hash::crc32(&start), end: crate::dev_hash::crc32(&end) })
    }
}

/// What's said of a packed SoundFont beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Where its file was, which is what the song calls it by.
    pub path: PathBuf,
    /// The sounds it was kept for. None is the whole of it.
    pub sounds: Option<Sounds>,
    /// The file it's from, whole or not.
    pub print: Print,
    places: Places,
    pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    file: String,
    count: usize,
    /// Of the samples as they are, so that each is known to be right.
    crc: u32,
}

impl About {
    /// For one that's still to be packed.
    pub fn new(path: &Path, print: Print, sounds: Option<Sounds>) -> About {
        About { path: path.to_path_buf(), print, sounds, ..About::default() }
    }

    fn text(&self) -> String {
        let mut out = format!("{FIRST}\npath = {}\n", self.path.display());
        if let Some(sounds) = &self.sounds {
            let list: Vec<String> = sounds.iter().map(|(bank, program)| format!("{bank}:{program}")).collect();
            _ = writeln!(out, "sounds = {}", list.join(" "));
        }
        _ = writeln!(out, "from = {} {:08X} {:08X}", self.print.len, self.print.start, self.print.end);
        let p = &self.places;
        _ = writeln!(out, "length = {}", p.len);
        for (name, at) in [("info", &p.info), ("tables", &p.tables), ("samples", &p.samples), ("low", &p.low)] {
            _ = writeln!(out, "{name} = {} {}", at.start, at.end);
        }
        self.pieces.iter().for_each(|p| _ = writeln!(out, "piece = {} {} {:08X}", p.file, p.count, p.crc));
        out
    }

    fn read(text: &str) -> Option<About> {
        let mut lines = text.lines();
        (lines.next()? == FIRST).then_some(())?;
        let mut about = About::default();
        for (name, said) in lines.filter_map(|l| l.split_once(" = ")) {
            let mut words = said.split(' ');
            let mut range = || Some(words.next()?.parse().ok()?..words.next()?.parse().ok()?);
            let p = &mut about.places;
            match name {
                "path" => about.path = PathBuf::from(said),
                "sounds" => about.sounds = Some(said.split_whitespace().map(|s| s.split_once(':').and_then(|(b, p)| Some((b.parse().ok()?, p.parse().ok()?)))).collect::<Option<_>>()?),
                "from" => {
                    let mut words = said.split(' ');
                    about.print = Print { len: words.next()?.parse().ok()?, start: u32::from_str_radix(words.next()?, 16).ok()?, end: u32::from_str_radix(words.next()?, 16).ok()? };
                }
                "length" => p.len = said.parse().ok()?,
                "info" => p.info = range()?,
                "tables" => p.tables = range()?,
                "samples" => p.samples = range()?,
                "low" => p.low = range()?,
                "piece" => about.pieces.push(Piece { file: words.next()?.to_string(), count: words.next()?.parse().ok()?, crc: u32::from_str_radix(words.next()?, 16).ok()? }),
                // A later Limoniter's.
                _ => {}
            }
        }
        let count = about.pieces.iter().try_fold(0usize, |n, p| n.checked_add(p.count).filter(|_| p.count <= MOST))?;
        (about.places.sound() && count == about.places.count()).then_some(about)
    }
}

/// The samples as bytes, their third bytes after them.
fn raw(samples: &[i16], low: &[u8]) -> Vec<u8> {
    samples.iter().flat_map(|v| v.to_le_bytes()).chain(low.iter().copied()).collect()
}

/// A FLAC's samples, if it's a whole one of one channel with so many.
fn unflac(bytes: &[u8], bits: u32, count: usize) -> Option<Vec<i32>> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
    use symphonia::core::{io::MediaSourceStream, meta::MetadataOptions};
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("flac");
    let mut reader = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).ok()?;
    let params = reader.first_track_known_codec(TrackType::Audio)?.codec_params.as_ref()?.audio()?.clone();
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default()).ok()?;
    let mut out: Vec<i32> = Vec::with_capacity(count);
    let mut some: Vec<i32> = Vec::new();
    while let Ok(Some(packet)) = reader.next_packet() {
        let heard = decoder.decode(&packet).ok()?;
        (heard.spec().channels().count() == 1).then_some(())?;
        heard.copy_to_vec_interleaved(&mut some);
        (out.len() + some.len() <= count).then_some(())?;
        out.extend(some.iter().map(|v| v >> (32 - bits)));
    }
    (out.len() == count).then_some(out)
}

/// A piece packed: how, its body, and the sum and length of what the zip has in it.
struct Done {
    method: u16,
    body: Vec<u8>,
    crc: u32,
    size: u64,
    /// The sum of the samples themselves, and what tells one piece from every other.
    raw_crc: u32,
    print: [u8; 32],
}

fn pack_piece(samples: &[i16], low: &[u8], rate: u32) -> Done {
    let raw = raw(samples, low);
    let raw_crc = crate::dev_hash::crc32(&raw);
    let print = Sha256::digest(&raw).into();
    let (bits, wide): (u8, Vec<i32>) = if low.is_empty() { (16, samples.iter().map(|v| i32::from(*v)).collect()) } else { (24, samples.iter().zip(low).map(|(v, low)| i32::from(*v) << 8 | i32::from(*low)).collect()) };
    let deflated = miniz_oxide::deflate::compress_to_vec(&raw, 6);
    if !wide.is_empty() {
        // The rate's only for whoever listens to the FLAC by itself: it has room for so much.
        let rate = if (1000..=655_350).contains(&rate) { rate } else { 44_100 };
        let chans = [wide];
        let body = crate::audio_out::flac::encode(&chans, rate, bits);
        if body.len() < deflated.len() && unflac(&body, bits.into(), samples.len()).as_deref() == Some(&chans[0][..]) {
            return Done { method: STORED, crc: crate::dev_hash::crc32(&body), size: body.len() as u64, body, raw_crc, print };
        }
    }
    Done { method: DEFLATED, body: deflated, crc: raw_crc, size: raw.len() as u64, raw_crc, print }
}

/// Where to cut the samples: wherever one begins or ends, and the rate of the one that begins there.
fn cut_up(font: &SoundFont, count: usize) -> Vec<(Range<usize>, u32)> {
    let mut at: BTreeMap<usize, u32> = BTreeMap::from([(0, 44_100), (count, 0)]);
    for h in &font.headers {
        at.entry((h.end as usize).min(count)).or_insert(44_100);
    }
    for h in font.headers.iter().filter(|h| (h.start as usize) < count) {
        at.insert(h.start as usize, h.rate);
    }
    let least = count / PIECES;
    let mut out: Vec<(Range<usize>, u32)> = Vec::new();
    let places: Vec<(usize, u32)> = at.into_iter().collect();
    for pair in places.windows(2) {
        let (mut from, to, rate) = (pair[0].0, pair[1].0, pair[0].1);
        if let Some((last, _)) = out.last_mut()
            && last.len() < least
            && to - last.start <= MOST
        {
            last.end = to;
            continue;
        }
        while from < to {
            let next = to.min(from + MOST);
            out.push((from..next, rate));
            from = next;
        }
    }
    out
}

/// Does `work` on several threads, and gives what comes of it to `take` in order. Only a few are ever waiting.
fn in_order<T: Send>(count: usize, work: impl Fn(usize) -> Result<T, Fail> + Sync, mut take: impl FnMut(usize, T) -> Result<(), Fail>) -> Result<(), Fail> {
    let threads = threads().min(count.max(1));
    // The next to be worked on, how many have been taken, and whether it's all over.
    let state = (Mutex::new((0usize, 0usize, false)), Condvar::new());
    let lock = || state.0.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|scope| {
        let (send, receive) = mpsc::channel();
        for _ in 0..threads {
            let (send, work, state, lock) = (send.clone(), &work, &state, &lock);
            scope.spawn(move || loop {
                let i = {
                    let mut now = lock();
                    while !now.2 && now.0 < count && now.0 >= now.1 + threads * 2 {
                        now = state.1.wait(now).unwrap_or_else(PoisonError::into_inner);
                    }
                    if now.2 || now.0 >= count {
                        return;
                    }
                    now.0 += 1;
                    now.0 - 1
                };
                if send.send((i, work(i))).is_err() {
                    return;
                }
            });
        }
        drop(send);
        let mut waiting = BTreeMap::new();
        let mut next = 0;
        let mut all = || {
            while next < count {
                let Ok((i, done)) = receive.recv() else { return Err(Fail::Stopped) };
                waiting.insert(i, done?);
                while let Some(done) = waiting.remove(&next) {
                    take(next, done)?;
                    next += 1;
                    lock().1 = next;
                    state.1.notify_all();
                }
            }
            Ok(())
        };
        let ended = all();
        lock().2 = true;
        state.1.notify_all();
        ended
    })
}

/// Leaves the window's own thread, and the sound's, something to run on.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(2)).clamp(1, 12)
}

/// Packs a SoundFont into a folder of a zip. What comes back is what's said of it there.
pub fn pack(source: &Source, mut about: About, folder: &str, zip: &mut Writer<impl Write>, watch: &Watch) -> Result<About, Fail> {
    let font = SoundFont::of_tables(&source.info()?, &source.tables()?).map_err(Fail::Wrong)?;
    let rest = source.rest()?;
    zip.add_packed(&format!("{folder}/{REST}"), DEFLATED, crate::dev_hash::crc32(&rest), rest.len() as u64, &miniz_oxide::deflate::compress_to_vec(&rest, 6))?;
    let pieces = cut_up(&font, source.places().count());
    let mut known: HashMap<[u8; 32], String> = HashMap::new();
    about.places = source.places().clone();
    about.pieces.clear();
    in_order(
        pieces.len(),
        |i| {
            if watch.stopped() {
                return Err(Fail::Stopped);
            }
            let (samples, low) = source.samples(pieces[i].0.clone())?;
            Ok(pack_piece(&samples, &low, pieces[i].1))
        },
        |i, done| {
            let next = known.len() + 1;
            let mut new = false;
            let file = known.entry(done.print).or_insert_with(|| {
                new = true;
                format!("{next:05}.{}", if done.method == STORED { "flac" } else { "pcm" })
            });
            if new {
                zip.add_packed(&format!("{folder}/{file}"), done.method, done.crc, done.size, &done.body)?;
            }
            let count = pieces[i].0.len();
            about.pieces.push(Piece { file: file.clone(), count, crc: done.raw_crc });
            watch.step(count as u64 * 2);
            Ok(())
        },
    )?;
    let text = about.text();
    zip.add_packed(&format!("{folder}/{ABOUT}"), DEFLATED, crate::dev_hash::crc32(text.as_bytes()), text.len() as u64, &miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6))?;
    Ok(about)
}

/// How big it'd be packed, and whether that's certain. With `soon`, only some of a big one is tried, as all of it may
/// take some seconds.
pub fn size(source: &Source, soon: bool, watch: &Watch) -> Result<(u64, bool), Fail> {
    let font = SoundFont::of_tables(&source.info()?, &source.tables()?).map_err(Fail::Wrong)?;
    let rest = miniz_oxide::deflate::compress_to_vec(&source.rest()?, 6).len() as u64;
    let count = source.places().count();
    let mut pieces = cut_up(&font, count);
    let whole = !soon || count <= TRIED;
    if !whole {
        // A little from every so far through it, each within one sample, so that long ones count for what they are.
        let some = TRIED / 400;
        pieces = (0..400)
            .filter_map(|i| {
                let from = (count as u64 * i / 400) as usize;
                let (at, rate) = pieces.get(pieces.partition_point(|(at, _)| at.end <= from))?;
                Some((from..at.end.min(from + some), *rate))
            })
            .collect();
    }
    let (mut known, mut tried, mut packed) = (HashSet::new(), 0, 0u64);
    in_order(
        pieces.len(),
        |i| {
            if watch.stopped() {
                return Err(Fail::Stopped);
            }
            let (samples, low) = source.samples(pieces[i].0.clone())?;
            Ok(pack_piece(&samples, &low, pieces[i].1))
        },
        |i, done| {
            tried += pieces[i].0.len();
            if known.insert(done.print) {
                // With its name in the zip, twice.
                packed += done.body.len() as u64 + 130;
            }
            Ok(())
        },
    )?;
    let packed = if whole { packed } else { (packed as f64 * count as f64 / tried.max(1) as f64) as u64 };
    Ok((rest + packed + 500, whole))
}

/// What's said of the SoundFont in a folder of a zip, if that can be read.
pub fn about(zip: &Reader, folder: &str) -> Option<About> {
    About::read(&String::from_utf8(zip.read(&format!("{folder}/{ABOUT}"), 1 << 26)?).ok()?)
}

/// Copies one that's packed already from another zip, under another path if need be. False if any of it's damaged, and
/// then that folder's no good.
pub fn copy(from: &Reader, folder: &str, about: &About, to: &str, zip: &mut Writer<impl Write>, watch: &Watch) -> Result<bool, Fail> {
    let mut seen = HashSet::new();
    let files = [REST].into_iter().chain(about.pieces.iter().map(|p| &p.file[..])).filter(|f| seen.insert(*f)).collect::<Vec<_>>();
    for file in files {
        if watch.stopped() {
            return Err(Fail::Stopped);
        }
        let name = format!("{folder}/{file}");
        let Some((found, method, body)) = from.packed(&name) else { return Ok(false) };
        let right = if method == STORED { crate::dev_hash::crc32(&body) == found.crc } else { from.read(&name, u64::from(u32::MAX)).is_some() };
        if !right {
            return Ok(false);
        }
        zip.add_packed(&format!("{to}/{file}"), method, found.crc, found.size, &body)?;
        watch.step(body.len() as u64);
    }
    let text = about.text();
    zip.add_packed(&format!("{to}/{ABOUT}"), DEFLATED, crate::dev_hash::crc32(text.as_bytes()), text.len() as u64, &miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6))?;
    Ok(true)
}

/// Unpacks one, and says which of its samples couldn't be read: those are silent.
pub fn unpack(zip: &Reader, folder: &str, about: &About, watch: &Watch) -> Result<(Whole, Vec<String>), Fail> {
    let damaged = || Fail::Wrong(tr("What the song has of it is damaged.").to_string());
    let places = &about.places;
    let expected = places.len - places.cuts().iter().map(|c| c.end - c.start).sum::<u64>();
    let rest = zip.read(&format!("{folder}/{REST}"), expected).filter(|r| r.len() as u64 == expected).ok_or_else(damaged)?;
    let count = places.count();
    let (mut samples, mut low) = (Vec::new(), Vec::new());
    let short = |_| Fail::Wrong(tr("There isn't enough memory for it.").to_string());
    samples.try_reserve_exact(count).map_err(short)?;
    samples.resize(count, 0i16);
    if !places.low.is_empty() {
        low.try_reserve_exact(count).map_err(short)?;
        low.resize(count, 0u8);
    }
    let mut jobs = Vec::new();
    let (mut more, mut more_low, mut at) = (&mut samples[..], &mut low[..], 0);
    for piece in &about.pieces {
        let (some, after) = more.split_at_mut(piece.count);
        let (some_low, after_low) = more_low.split_at_mut(if more_low.is_empty() { 0 } else { piece.count });
        jobs.push((piece, at, some, some_low));
        (more, more_low, at) = (after, after_low, at + piece.count);
    }
    let jobs = Mutex::new(jobs.into_iter());
    let bad = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| loop {
                let next = jobs.lock().unwrap_or_else(PoisonError::into_inner).next();
                let Some((piece, at, samples, low)) = next.filter(|_| !watch.stopped()) else { return };
                if unpack_piece(zip, folder, piece, samples, low).is_none() {
                    samples.fill(0);
                    low.fill(0);
                    bad.lock().unwrap_or_else(PoisonError::into_inner).push(at..at + piece.count);
                }
                watch.step(piece.count as u64 * 2);
            });
        }
    });
    if watch.stopped() {
        return Err(Fail::Stopped);
    }
    let whole = Whole::new(places.clone(), rest, samples, low).map_err(Fail::Wrong)?;
    let bad = bad.into_inner().unwrap_or_else(PoisonError::into_inner);
    let mut names: Vec<String> = whole.font.headers.iter().filter(|h| bad.iter().any(|b| (h.start as usize) < b.end && b.start < h.end as usize)).map(|h| h.name.clone()).collect();
    if names.is_empty() && !bad.is_empty() {
        names.push(tr("what's between its samples").to_string());
    }
    Ok((whole, names))
}

fn unpack_piece(zip: &Reader, folder: &str, piece: &Piece, samples: &mut [i16], low: &mut [u8]) -> Option<()> {
    let bytes = samples.len() * if low.is_empty() { 2 } else { 3 };
    let name = format!("{folder}/{}", piece.file);
    if piece.file.ends_with(".flac") {
        let bits = if low.is_empty() { 16 } else { 24 };
        let body = zip.read(&name, bytes as u64 * 2 + 1024)?;
        let heard = unflac(&body, bits, samples.len())?;
        for (i, v) in heard.iter().enumerate() {
            samples[i] = (v >> (bits - 16)) as i16;
            if let Some(low) = low.get_mut(i) {
                *low = *v as u8;
            }
        }
    } else {
        let body = zip.read(&name, bytes as u64).filter(|b| b.len() == bytes)?;
        let (wide, last) = body.split_at(samples.len() * 2);
        samples.iter_mut().zip(wide.as_chunks::<2>().0).for_each(|(v, b)| *v = i16::from_le_bytes(*b));
        low.copy_from_slice(last);
    }
    (crate::dev_hash::crc32(&raw(samples, low)) == piece.crc).then_some(())
}

#[cfg(test)]
#[path = "packed_tests.rs"]
mod tests;
