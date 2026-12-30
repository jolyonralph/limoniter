//! What's put in a machine's CD-ROM drive: a disc's image, or this computer's own drive with whatever disc is in it.
//!
//! An image is an ISO of 2048-byte blocks or a BIN of whole sectors, by itself or named by a CUE sheet, or either in a ZIP. This computer's
//! drive is read as the system lets any program read one, block by block, and looked at now and then for another disc.

use crate::i18n::{tf, tr};
use limoniter_amiga::aaa::cdrom::{Disc, Kind, Track};
use limoniter_amiga::aaa::{cue, harddisk::Blocks};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const BLOCK: u64 = 2048;
/// Read from a real drive at once, as it takes longest to find the place.
const AHEAD: u64 = 32 * BLOCK;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum From {
    Image(PathBuf),
    /// One of this computer's drives, as `host_drives` names it.
    Host(String),
}

/// What's in the drive, and what was last taken out.
#[derive(Default)]
pub struct Bay {
    pub holds: Option<From>,
    pub last: Option<From>,
    /// Looks at this computer's drive, while that's what it is.
    pub watch: Option<Watch>,
}

impl Bay {
    /// What it holds, in a few words: None if it's empty.
    pub fn name(&self) -> Option<String> {
        match self.holds.as_ref()? {
            From::Image(path) => Some(path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
            From::Host(drive) => {
                let title = self.watch.as_ref().and_then(Watch::title);
                Some(format!("{drive} {}", title.unwrap_or_else(|| tr("empty").into())))
            }
        }
    }

    pub fn is_host(&self, drive: &str) -> bool {
        self.holds == Some(From::Host(drive.into()))
    }
}

/// A file or a drive's blocks, with what was last read of it if it's a drive.
struct Source {
    file: std::fs::File,
    length: u64,
    ahead: Option<(u64, Vec<u8>)>,
}

impl Blocks for Source {
    fn length(&self) -> u64 {
        self.length
    }

    fn read(&mut self, at: u64, to: &mut [u8]) -> bool {
        let Some((from, kept)) = &mut self.ahead else {
            return self.file.seek(SeekFrom::Start(at)).and_then(|_| self.file.read_exact(to)).is_ok();
        };
        let end = at + to.len() as u64;
        if end > self.length {
            return false;
        }
        if at < *from || end > *from + kept.len() as u64 {
            // Whole blocks, which is all that a drive can be asked for.
            *from = at / BLOCK * BLOCK;
            let most = (self.length - *from).min(AHEAD.max(end.next_multiple_of(BLOCK) - *from));
            kept.resize(most as usize, 0);
            if self.file.seek(SeekFrom::Start(*from)).and_then(|_| self.file.read_exact(kept)).is_err() {
                kept.clear();
                return false;
            }
        }
        let start = (at - *from) as usize;
        to.copy_from_slice(&kept[start..start + to.len()]);
        true
    }

    fn write(&mut self, _: u64, _: &[u8]) -> bool {
        false
    }
}

/// Something with a disc's bytes in it, and how many there are.
type Bytes = (Box<dyn Blocks>, u64);

fn opened(path: &Path) -> std::io::Result<Bytes> {
    let file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    Ok((Box::new(Source { file, length, ahead: None }), length))
}

fn ends_in(name: &str, ending: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

/// Whether a disc's files are where they'd be: the first of its descriptors, by either way of keeping blocks, has CD001
/// a byte on.
fn has_files((blocks, length): &mut Bytes) -> bool {
    [16 * BLOCK, 16 * 2352 + 16, 16 * 2352 + 24].into_iter().any(|at| {
        let mut words = [0; 6];
        at + 6 <= *length && blocks.read(at, &mut words) && words[1..] == *b"CD001"
    })
}

/// An image's disc, if it's one the drive can make something of; if not, why not.
pub fn image(path: &Path) -> Result<Disc, String> {
    let failed = |path: &Path, e: std::io::Error| tf!("{} couldn't be read: {e}", path.display());
    let name = path.to_string_lossy();
    if ends_in(&name, "cue") {
        let sheet = std::fs::read(path).map_err(|e| failed(path, e))?;
        return by_sheet(&name, &String::from_utf8_lossy(&sheet), |name| opened(&path.with_file_name(name)).ok());
    }
    if ends_in(&name, "zip") {
        return zipped(path);
    }
    let mut bytes = opened(path).map_err(|e| failed(path, e))?;
    if !has_files(&mut bytes) {
        // It may be a disc of music, which only its sheet says.
        let sheet = path.with_extension("cue");
        if sheet.is_file() {
            return image(&sheet);
        }
        return Err(tf!("{} isn't a CD's image that the Amiga can read: it takes one with an ISO 9660 file system (ISO, or BIN), or a CUE sheet with the files it names beside it.", path.display()));
    }
    Disc::new(bytes.0).ok_or_else(|| tf!("{} is too short to be a disc.", path.display()))
}

/// Whether a file is a CD's image, told without reading much of it, for F9 to know what to do with it. A BIN is many other
/// things too, so it must have a CD's file system; a ZIP is one if it has a CUE sheet or an ISO in it.
pub fn is_image(path: &Path) -> bool {
    let name = path.to_string_lossy();
    let ends = |endings: &[&str]| endings.iter().any(|ending| ends_in(&name, ending));
    if ends(&["cue"]) {
        let sheet = std::fs::read(path).unwrap_or_default();
        let sheet = String::from_utf8_lossy(&sheet).to_uppercase();
        return sheet.contains("FILE ") && sheet.contains("TRACK ");
    }
    if ends(&["zip"]) {
        let zip = crate::media::FileSource::open(path).and_then(|file| crate::media::zip::Zip::open(Arc::new(file)));
        return zip.is_ok_and(|zip| zip.file_names().iter().any(|name| ends_in(name, "cue") || ends_in(name, "iso")));
    }
    ends(&["iso", "bin", "img"]) && opened(path).is_ok_and(|mut bytes| has_files(&mut bytes))
}

/// The disc in a ZIP: the first CUE sheet's, or the first image's if there's no sheet. It's unpacked into memory, where it
/// stays while it's in the drive.
fn zipped(path: &Path) -> Result<Disc, String> {
    let zip = crate::media::zip::Zip::open(Arc::new(crate::media::FileSource::open(path)?))?;
    let mut names = zip.file_names();
    // A Mac puts a small file beside each, of the same ending, that has only what the Finder knows of it.
    names.retain(|name| !name.rsplit('/').next().is_some_and(|name| name.starts_with("._")));
    names.sort();
    let read = |name: &str| zip.read_path(name).unwrap_or_else(|| Err(tr("That file isn't in the archive.").into())).map_err(|why| format!("{name}: {why}"));
    let whole = |name: &str| format!("{} \u{203A} {name}", path.display());
    if let Some(sheet) = names.iter().find(|name| ends_in(name, "cue")) {
        let folder = &sheet[..sheet.rfind('/').map_or(0, |at| at + 1)];
        let mut trouble = None;
        let disc = by_sheet(&whole(sheet), &String::from_utf8_lossy(&read(sheet)?), |name| {
            // Windows, where most sheets are made, doesn't mind which case a name's in.
            let wanted = format!("{folder}{name}").to_lowercase();
            let bytes = read(names.iter().find(|name| name.to_lowercase() == wanted)?).map_err(|why| trouble = Some(why)).ok()?;
            let length = bytes.len() as u64;
            Some((Box::new(bytes) as Box<dyn Blocks>, length))
        });
        return disc.map_err(|why| trouble.unwrap_or(why));
    }
    for name in names.iter().filter(|name| ["iso", "bin", "img"].iter().any(|ending| ends_in(name, ending))) {
        let bytes = read(name)?;
        let length = bytes.len() as u64;
        let mut bytes: Bytes = (Box::new(bytes), length);
        if has_files(&mut bytes)
            && let Some(disc) = Disc::new(bytes.0)
        {
            return Ok(disc);
        }
    }
    Err(tf!("{} has no CD's image in it that the Amiga can read: it takes a CUE sheet with the files it names, or an ISO or a BIN with an ISO 9660 file system.", path.display()))
}

/// The disc a CUE sheet says how to make of the files beside it, which `open` finds by their names.
fn by_sheet(sheet_is: &str, sheet: &str, mut open: impl FnMut(&str) -> Option<Bytes>) -> Result<Disc, String> {
    let mut images: Vec<Box<dyn Blocks>> = Vec::new();
    let inside = |named: &cue::Named| {
        // Only beside it: a sheet from somewhere else has no business with other folders.
        let (mut blocks, length) = open(named.name.rsplit(['/', '\\']).next().unwrap_or(&named.name))?;
        let place = if named.wave {
            let mut head = vec![0; length.min(1 << 16) as usize];
            if !blocks.read(0, &mut head) {
                return None;
            }
            let (from, samples) = cue::wave(&head)?;
            (from, samples.min(length.checked_sub(from)?))
        } else {
            (0, length)
        };
        images.push(blocks);
        Some(place)
    };
    let (_, tracks) = cue::read(sheet, inside).map_err(|wrong| match wrong {
        cue::Wrong::Empty => tf!("{sheet_is} doesn't say which file its disc is in, or where its tracks begin."),
        cue::Wrong::Kind(kind) => tf!("{sheet_is} has something of a kind that can't be played or read: {kind}. It can have BINARY, MOTOROLA and WAVE files."),
        cue::Wrong::Line(line) => tf!("{sheet_is} has a line that can't be right: {line}"),
        cue::Wrong::File(name) => tf!("{sheet_is} needs the file {name}, which isn't beside it, is shorter than its tracks, or isn't sound as a CD has it (16 bits, stereo, 44,100 a second)."),
    })?;
    Disc::of(images, tracks).ok_or_else(|| tf!("{sheet_is} has tracks that aren't one after another."))
}

/// This computer's CD, DVD and Blu-ray drives, looked for again every few seconds.
pub fn host_drives() -> Vec<String> {
    static FOUND: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    if cfg!(test) {
        return Vec::new();
    }
    let mut found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if found.as_ref().is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(4)) {
        *found = Some((Instant::now(), look()));
    }
    found.as_ref().map(|(_, drives)| drives.clone()).unwrap_or_default()
}

#[cfg(windows)]
fn look() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u8).filter(|n| mask & (1 << n) != 0).map(|n| char::from(b'A' + n));
    let is_disc = |letter: &char| {
        let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain(Some(0)).collect();
        // 5 is one for CDs, whatever else it takes, and an image Windows itself has open.
        unsafe { GetDriveTypeW(windows::core::PCWSTR(root.as_ptr())) == 5 }
    };
    letters.filter(is_disc).map(|letter| format!("{letter}:")).collect()
}

/// The device macOS says is a drive's disc, which is there only while a disc is.
#[cfg(target_os = "macos")]
fn disc_device() -> Option<String> {
    let said = crate::platform::command("drutil").arg("status").output().ok()?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    let at = said.find("/dev/disk")?;
    said[at..].split_whitespace().next().map(|name| name.replace("/dev/disk", "/dev/rdisk"))
}

#[cfg(target_os = "macos")]
fn look() -> Vec<String> {
    let said = crate::platform::command("drutil").arg("list").output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
    // A heading, and then a numbered line for each.
    if said.lines().any(|line| line.trim_start().starts_with("1 ")) { vec!["CD".into()] } else { Vec::new() }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn look() -> Vec<String> {
    let entries = std::fs::read_dir("/sys/block").into_iter().flatten().flatten();
    let mut found: Vec<String> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with("sr")).map(|name| format!("/dev/{name}")).collect();
    found.sort();
    found
}

/// What the system calls a drive to read all of it.
#[cfg(windows)]
fn device(drive: &str) -> Option<String> {
    Some(if drive.starts_with('\\') { drive.into() } else { format!("\\\\.\\{drive}") })
}

#[cfg(target_os = "macos")]
fn device(_: &str) -> Option<String> {
    disc_device()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn device(drive: &str) -> Option<String> {
    Some(drive.into())
}

/// A disc in this computer's drive: what tells it from another, its name, and its tracks.
struct Found {
    known: Vec<u8>,
    title: String,
    disc: Box<dyn FnOnce() -> Option<Disc> + Send>,
}

/// The disc that's in a drive, if one is that this can read: one with files, or, on Windows, one of music.
fn in_drive(device: &str) -> Option<Found> {
    let mut file = std::fs::File::open(device).ok()?;
    let contents = music::contents(&file);
    let mut first = vec![0; BLOCK as usize];
    let files = file.seek(SeekFrom::Start(16 * BLOCK)).and_then(|_| file.read_exact(&mut first)).is_ok() && first[..6] == *b"\x01CD001";
    if let Some(contents) = contents.filter(|tracks| tracks.iter().any(|track| matches!(track.kind, Kind::Sound { .. }))) {
        let known = contents.iter().flat_map(|track| [track.block, track.blocks].map(u32::to_be_bytes)).flatten().collect();
        let title = if files { title(&first) } else { tr("Music CD").to_string() };
        let end = contents.last().map_or(0, |track| u64::from(track.block + track.blocks));
        let sound = file.try_clone().ok()?;
        let disc = move || {
            let data = Source { file, length: end * BLOCK, ahead: Some((0, Vec::new())) };
            let blocks = move |block: u64| music::read(&sound, block, AT_ONCE.min(end.saturating_sub(block)));
            Disc::of(vec![Box::new(data), Box::new(Ahead::start(blocks, end)?)], contents)
        };
        return Some(Found { known, title, disc: Box::new(disc) });
    }
    if !files {
        return None;
    }
    // A device doesn't say how long it is, and this does.
    let length = u64::from(u32::from_be_bytes([first[84], first[85], first[86], first[87]])) * BLOCK;
    let title = title(&first);
    Some(Found { known: first, title, disc: Box::new(move || Disc::new(Box::new(Source { file, length, ahead: Some((0, Vec::new())) }))) })
}

/// Blocks of sound asked of a drive at once: a third of a second's.
const AT_ONCE: u64 = 24;
const SOUND_BLOCK: u64 = 2352;

/// Sound from a drive, with the next piece always being read while this one's played, so that nothing waits for it.
struct Ahead {
    end: u64,
    ask: std::sync::mpsc::Sender<u64>,
    answers: std::sync::mpsc::Receiver<(u64, Option<Vec<u8>>)>,
    /// Pieces that have come, by their first block, and those that have been asked for and haven't.
    here: Vec<(u64, Option<Vec<u8>>)>,
    coming: Vec<u64>,
}

impl Ahead {
    /// `read` gives the blocks from one on, AT_ONCE of them or as many as there are, as they are on the disc.
    fn start(mut read: impl FnMut(u64) -> Option<Vec<u8>> + Send + 'static, end: u64) -> Option<Ahead> {
        let (ask, asked) = std::sync::mpsc::channel();
        let (answer, answers) = std::sync::mpsc::channel();
        let work = move || {
            while let Ok(piece) = asked.recv() {
                if answer.send((piece, read(piece))).is_err() {
                    return;
                }
            }
        };
        std::thread::Builder::new().name("CD sound".into()).spawn(work).ok()?;
        Some(Ahead { end, ask, answers, here: Vec::new(), coming: Vec::new() })
    }

    fn want(&mut self, piece: u64) {
        if piece < self.end && !self.coming.contains(&piece) && self.here.iter().all(|(at, _)| *at != piece) {
            self.coming.push(piece);
            let _ = self.ask.send(piece);
        }
    }

    fn take(&mut self, (piece, bytes): (u64, Option<Vec<u8>>)) {
        self.coming.retain(|at| *at != piece);
        // This piece, the next, and one that's being looked at by the way.
        if self.here.len() == 4 {
            self.here.remove(0);
        }
        self.here.push((piece, bytes));
    }

    fn piece(&mut self, piece: u64) -> Option<&[u8]> {
        self.want(piece);
        while self.here.iter().all(|(at, _)| *at != piece) {
            let answer = self.answers.recv().ok()?;
            self.take(answer);
        }
        let found = self.here.iter().position(|(at, _)| *at == piece)?;
        if self.here[found].1.is_none() {
            // It's asked for again another time.
            self.here.remove(found);
            return None;
        }
        self.want(piece + AT_ONCE);
        self.here[found].1.as_deref()
    }
}

impl Blocks for Ahead {
    fn length(&self) -> u64 {
        self.end * SOUND_BLOCK
    }

    fn read(&mut self, at: u64, to: &mut [u8]) -> bool {
        let (block, within) = (at / SOUND_BLOCK, (at % SOUND_BLOCK) as usize);
        let first = block / AT_ONCE * AT_ONCE;
        let from = ((block - first) * SOUND_BLOCK) as usize + within;
        let Some(bytes) = self.piece(first).and_then(|piece| piece.get(from..from + to.len())) else { return false };
        to.copy_from_slice(bytes);
        true
    }

    fn write(&mut self, _: u64, _: &[u8]) -> bool {
        false
    }
}

/// The tracks a table of contents has: each one's first block and whether it's data, and then the disc's end. What's in
/// them is in two images: the drive's data and its sound.
#[cfg_attr(not(windows), allow(dead_code))]
fn tracks(table: &[(u32, bool)]) -> Option<Vec<Track>> {
    let track = |pair: &[(u32, bool)]| {
        let [(block, data), (next, next_data)] = [pair[0], pair[1]];
        // Two seconds that are neither come before a track of the other kind.
        let gap = if data != next_data { 150 } else { 0 };
        let blocks = next.checked_sub(block)?.checked_sub(gap).filter(|blocks| *blocks > 0)?;
        let kind = if data { Kind::Data { step: BLOCK, first: 0 } } else { Kind::Sound { high_first: false } };
        Some(Track { block, blocks, kind, image: usize::from(!data), at: u64::from(block) * if data { BLOCK } else { SOUND_BLOCK } })
    };
    let mut table = table.to_vec();
    // The end's of the last one's kind.
    let last = table.len().checked_sub(2)?;
    table[last + 1].1 = table[last].1;
    table.windows(2).map(track).collect()
}

/// A music CD, by the two questions Windows has for a drive about one.
#[cfg(windows)]
mod music {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;

    const READ_TOC: u32 = 0x2_4000;
    const RAW_READ: u32 = 0x2_403E;

    /// How many bytes came, if it went well.
    fn ask(file: &std::fs::File, what: u32, with: &[u8], to: &mut [u8]) -> Option<usize> {
        let mut came = 0;
        let with = (!with.is_empty()).then_some((with.as_ptr().cast::<c_void>(), with.len() as u32));
        // Both buffers outlive the call, which isn't an overlapped one.
        let done = unsafe { DeviceIoControl(HANDLE(file.as_raw_handle()), what, with.map(|with| with.0), with.map_or(0, |with| with.1), Some(to.as_mut_ptr().cast()), to.len() as u32, Some(&mut came), None) };
        done.ok().map(|()| came as usize)
    }

    pub fn contents(file: &std::fs::File) -> Option<Vec<super::Track>> {
        // A length, the first track and the last, and eight bytes for each and for the end.
        let mut table = [0; 4 + 100 * 8];
        let came = ask(file, READ_TOC, &[], &mut table)?;
        let count = usize::from(table[3].checked_sub(table[2])?) + 2;
        let entries = table.get(4..4 + count * 8).filter(|_| came >= 4 + count * 8)?;
        let entry = |entry: &[u8]| (((u32::from(entry[5]) * 60 + u32::from(entry[6])) * 75 + u32::from(entry[7])).saturating_sub(150), entry[1] & 4 != 0);
        super::tracks(&entries.chunks(8).map(entry).collect::<Vec<_>>())
    }

    pub fn read(file: &std::fs::File, block: u64, count: u64) -> Option<Vec<u8>> {
        // Where, as if its blocks were 2048 bytes; how many; and 2, for sound.
        let with = [&(block * 2048).to_le_bytes()[..], &(count as u32).to_le_bytes(), &2u32.to_le_bytes()].concat();
        let mut to = vec![0; (count * super::SOUND_BLOCK) as usize];
        (ask(file, RAW_READ, &with, &mut to)? == to.len()).then_some(to)
    }
}

/// Elsewhere only a disc's files are read.
#[cfg(not(windows))]
mod music {
    pub fn contents(_: &std::fs::File) -> Option<Vec<super::Track>> {
        None
    }

    pub fn read(_: &std::fs::File, _: u64, _: u64) -> Option<Vec<u8>> {
        None
    }
}

/// A disc's name, from its first descriptor.
fn title(first: &[u8]) -> String {
    let name = String::from_utf8_lossy(&first[40..72]).trim_matches([' ', '\0']).to_string();
    if name.is_empty() { "CD-ROM".into() } else { name }
}

/// Looks at a drive of this computer's until it's dropped.
pub struct Watch {
    title: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
}

impl Watch {
    /// `change` is told of each disc that's gone in, and of none when it's come out.
    pub fn start(drive: &str, change: impl Fn(Option<Disc>) + Send + 'static) -> Result<Watch, String> {
        let watch = Watch { title: Arc::default(), stop: Arc::default() };
        let (told, stop, drive) = (watch.title.clone(), watch.stop.clone(), drive.to_string());
        let look = move || {
            let mut known: Option<Vec<u8>> = None;
            while !stop.load(Relaxed) {
                let found = device(&drive).and_then(|device| in_drive(&device));
                if known.as_ref() != found.as_ref().map(|found| &found.known) {
                    // The one that was in has to be seen to go, for whoever's reading it.
                    let title = |title| *told.lock().unwrap_or_else(PoisonError::into_inner) = title;
                    if known.take().is_some() {
                        title(None);
                        change(None);
                    }
                    if let Some(found) = found {
                        title(Some(found.title.clone()));
                        known = Some(found.known);
                        change((found.disc)());
                    }
                }
                for _ in 0..10 {
                    if stop.load(Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            }
        };
        std::thread::Builder::new().name("CD drive".into()).spawn(look).map_err(|e| tf!("This computer's drive couldn't be read: {e}"))?;
        Ok(watch)
    }

    pub fn title(&self) -> Option<String> {
        self.title.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc of 20 blocks with nothing on it but its name, each block's first byte its number.
    fn disc(name: &str) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..20 * BLOCK).map(|n| if n % BLOCK == 0 { (n / BLOCK) as u8 } else { 0 }).collect();
        let first = &mut bytes[16 * BLOCK as usize..];
        first[..6].copy_from_slice(b"\x01CD001");
        first[40..72].fill(b' ');
        first[40..40 + name.len()].copy_from_slice(name.as_bytes());
        first[84..88].copy_from_slice(&20u32.to_be_bytes());
        bytes
    }

    #[test]
    fn an_image_is_taken_by_itself_or_by_its_cue_sheet() {
        let folder = std::env::temp_dir().join(format!("limoniter-cd-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let at = |name: &str| folder.join(name);
        std::fs::write(at("a.iso"), disc("A")).unwrap();
        let raw: Vec<u8> = disc("B").chunks(2048).flat_map(|block| {
            let mut sector = vec![0; 2352];
            sector[1..11].fill(255);
            sector[15] = 1;
            sector[16..2064].copy_from_slice(block);
            sector
        }).collect();
        std::fs::write(at("a disc.bin"), raw).unwrap();
        std::fs::write(at("b.cue"), "REM made here\r\nFILE \"D:\\elsewhere\\a disc.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n").unwrap();
        std::fs::write(at("c.cue"), "TRACK 01 AUDIO\n").unwrap();
        std::fs::write(at("d.iso"), vec![0; 60_000]).unwrap();
        assert_eq!(["a.iso", "a disc.bin", "b.cue"].map(|name| image(&at(name)).unwrap().blocks()), [20; 3]);
        assert!(["c.cue", "d.iso", "none.iso"].iter().all(|name| image(&at(name)).is_err()));
        // One of music, whether it's the sheet that's chosen or the file.
        std::fs::write(at("m.bin"), vec![0; 90 * 2352]).unwrap();
        std::fs::write(at("m.cue"), "FILE m.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:01:00\n").unwrap();
        for name in ["m.cue", "m.bin"] {
            assert_eq!(image(&at(name)).unwrap().tracks().iter().map(|track| (track.block, track.blocks)).collect::<Vec<_>>(), [(0, 75), (75, 15)]);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A program and its music, as a demo might be given away: from a ZIP, by its sheet if it has one.
    #[test]
    fn a_disc_comes_out_of_a_zip() {
        let path = std::env::temp_dir().join(format!("limoniter-cd-{}.zip", std::process::id()));
        let zip = |files: &[(&str, Vec<u8>)]| {
            std::fs::write(&path, crate::coming_from::test_support::stored_zip(files)).unwrap();
            image(&path).map(|disc| disc.tracks().iter().map(|track| (track.block, track.blocks)).collect::<Vec<_>>())
        };
        let sheet = b"FILE \"Demo.BIN\" BINARY\nTRACK 01 MODE1/2048\nINDEX 01 00:00:00\nFILE music.bin BINARY\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n".to_vec();
        let both = [("Demo/demo.bin", disc("DEMO")), ("Demo/._demo.cue", vec![0; 9]), ("Demo/demo.cue", sheet.clone()), ("Demo/music.bin", vec![7; 30 * 2352]), ("Demo/readme.txt", vec![b'x'])];
        assert_eq!(zip(&both).unwrap(), [(0, 20), (20, 30)]);
        let mut found = image(&path).unwrap();
        let mut samples = [[0; 2]; 588];
        assert!(found.sound(20, &mut samples) && samples == [[0x0707; 2]; 588] && !found.sound(19, &mut samples));
        assert_eq!(zip(&[("a.bin", vec![0; 5000]), ("b.iso", disc("B"))]).unwrap(), [(0, 20)]);
        // What its sheet names has to be in it, beside the sheet.
        assert!(zip(&[("demo.bin", disc("DEMO")), ("x/music.bin", vec![7; 30 * 2352]), ("demo.cue", sheet)]).unwrap_err().contains("music.bin"));
        assert!(zip(&[("readme.txt", vec![b'x'])]).is_err());
        std::fs::write(&path, b"PK").unwrap();
        assert!(image(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    /// With a file for the drive, which is opened and read the same way.
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn a_disc_in_this_computers_drive_is_seen_to_come_and_go() {
        let path = std::env::temp_dir().join(format!("limoniter-cd-drive-{}", std::process::id()));
        std::fs::write(&path, disc("FIRST")).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let name = if cfg!(windows) { format!("\\\\?\\{}", path.display()) } else { path.display().to_string() };
        let watch = Watch::start(&name, move |disc| tell.send(disc.map(|disc| disc.blocks())).unwrap()).unwrap();
        let next = || told.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!((next(), watch.title().as_deref()), (Some(20), Some("FIRST")));
        std::fs::write(&path, disc("SECOND")).unwrap();
        assert_eq!((next(), next(), watch.title().as_deref()), (None, Some(20), Some("SECOND")));
        // A music CD, or none, is nothing to read.
        std::fs::write(&path, b"").unwrap();
        assert_eq!((next(), watch.title()), (None, None));
        drop(watch);
        assert!(told.recv_timeout(Duration::from_secs(20)).is_err(), "it's stopped");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_drive_is_read_in_whole_blocks_and_no_further_than_its_disc() {
        let path = std::env::temp_dir().join(format!("limoniter-cd-ahead-{}", std::process::id()));
        std::fs::write(&path, disc("A")).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut source = Source { file, length: 20 * BLOCK, ahead: Some((0, Vec::new())) };
        let mut byte = [0];
        for block in [0, 3, 19, 7, 16] {
            assert!(source.read(block * BLOCK, &mut byte));
            assert_eq!(u64::from(byte[0]), if block == 16 { 1 } else { block });
        }
        assert!(!source.read(20 * BLOCK, &mut byte));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_table_of_contents_is_made_tracks() {
        let made = tracks(&[(0, true), (1000, false), (3000, false), (4000, false)]).unwrap();
        assert_eq!(made.iter().map(|track| (track.block, track.blocks, track.image, track.at)).collect::<Vec<_>>(), [(0, 850, 0, 0), (1000, 2000, 1, 2_352_000), (3000, 1000, 1, 7_056_000)]);
        assert!(tracks(&[(500, false), (400, false)]).is_none() && tracks(&[(500, false)]).is_none());
    }

    #[test]
    fn sound_is_read_ahead_of_what_plays() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        let read = move |block: u64| {
            seen.lock().unwrap().push(block);
            // One piece can't be read.
            (block != 3 * AT_ONCE).then(|| (block..(block + AT_ONCE).min(130)).flat_map(|n| vec![n as u8; SOUND_BLOCK as usize]).collect())
        };
        let mut sound = Ahead::start(read, 130).unwrap();
        let mut bytes = vec![0; SOUND_BLOCK as usize];
        for block in (0..130).filter(|block| block / AT_ONCE != 3).chain([5, 129]) {
            assert!(sound.read(block * SOUND_BLOCK, &mut bytes), "{block}");
            assert!(bytes.iter().all(|&byte| u64::from(byte) == block));
        }
        assert!(!sound.read(80 * SOUND_BLOCK, &mut bytes) && !sound.read(130 * SOUND_BLOCK, &mut bytes));
        drop(sound);
        let asked = asked.lock().unwrap();
        // In order, each once, till it was asked to go back.
        assert_eq!(asked[..6], [0, 1, 2, 3, 4, 5].map(|n| n * AT_ONCE));
    }
}
