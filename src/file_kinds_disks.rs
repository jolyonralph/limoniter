//! File properties for disk images and archives (`file_kinds`): what's in them. The readers are the disk, tape and
//! archive browser's own (`media`); this walks what they list (the whole tree, as paths) and adds what each format
//! says of itself beyond its files (`file_kinds_disks_fs`: an Amiga disk's boot block and free blocks, a FAT disk's
//! parameters, a 1541 disk's free blocks, the geometry of the common floppies), and for ZIP and LHA archives the
//! packed sizes, methods and CRCs their directories keep.
//!
//! Quick: it's called on the window's thread. Opening an image reads its directory structures a part at a time;
//! images whose reader has to unpack the whole file first (DMS, gzipped, flux, Teledisk and so on) are only read up
//! to `MOST_WHOLE_READ_BYTES`, and the walk stops at `MOST_ENTRIES` entries or `MOST_WALK` of time, saying so.

use crate::i18n::{tf, tr};
use crate::image_meta::{Report, Section, Table};
use crate::media::{self, ArchiveRow, Entry, FileSource, Source, Volume};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most entries put in the contents table; the totals of what was walked are still true to what was read.
const MOST_ENTRIES: usize = 20_000;
/// The longest the walk of a big image's folders goes on.
const MOST_WALK: Duration = Duration::from_millis(1500);
/// The folders deeper than this aren't followed (a damaged image can loop).
const MOST_DEPTH: usize = 40;
/// Images whose reader reads the whole file are only opened up to this size.
const MOST_WHOLE_READ_BYTES: u64 = 32 * 1024 * 1024;
/// Endings whose readers read what they need a part at a time, whatever the size.
const PARTWISE: [&str; 35] = [
    "zip", "lha", "lzh", "adf", "iso", "d64", "d71", "d81", "img", "ima", "vfd", "vhd", "hdf", "trd", "scl", "ssd", "dsd", "ads", "adm", "adl", "atr", "xfd", "st", "dsk", "hfs", "do", "po", "2mg", "2img", "hdv", "bin", "cdr", "cpm", "mgt", "sad",
];

pub fn report(path: &Path, name: &str) -> Option<Report> {
    let source = FileSource::open(path).ok()?;
    let len = source.len();
    let head = source.read_vec(0, len.min(0x8800) as usize).ok()?;
    if !media::is_image(name, &head, len) {
        return None;
    }
    let source: Arc<dyn Source> = Arc::new(source);
    // A reader that fails must never take File properties down.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(source, name, &head))).ok()
}

/// The report for an image or archive, from its bytes.
pub(crate) fn build(source: Arc<dyn Source>, name: &str, head: &[u8]) -> Report {
    let len = source.len();
    let ending = Path::new(name).extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    let mut summary: Vec<(String, String)> = vec![(tr("File size").into(), size_text(len))];

    if matches!(ending.as_str(), "zip" | "rp9") && head.starts_with(b"PK") {
        return archive_report(summary, crate::media::zip::Zip::open(source).map(|z| (z.rows(), if z.is_zip64() { "ZIP64" } else { "ZIP" })), len);
    }
    if crate::media::lha::looks_like_lha(head) {
        return archive_report(summary, crate::media::lha::Lha::open(source).map(|l| (l.rows(), "LHA")), len);
    }

    if len > MOST_WHOLE_READ_BYTES && !PARTWISE.contains(&ending.as_str()) {
        summary.push((tr("Contents").into(), tf!("Not read: this kind of image is read whole, and it's over {} MB.", MOST_WHOLE_READ_BYTES / (1024 * 1024))));
        return Report { summary, ..Report::default() };
    }

    // What the format says beyond its files, from the bytes themselves.
    let extra = crate::file_kinds_disks_fs::rows(&*source, head, &ending);

    let volume = match media::open(source, name) {
        Ok(volume) => volume,
        Err(problem) => {
            summary.insert(0, (tr("Format").into(), tf!("{} (not read as an image)", ending.to_uppercase())));
            summary.extend(extra);
            summary.push((tr("Problem").into(), problem));
            return Report { summary, ..Report::default() };
        }
    };
    summary.insert(0, (tr("Format").into(), volume.describe()));
    summary.extend(extra);

    let walked = walk(&*volume);
    summary.push((tr("Files").into(), grouped(walked.files)));
    if walked.folders > 0 {
        summary.push((tr("Folders").into(), grouped(walked.folders)));
    }
    summary.push((tr("Size of the files").into(), size_text(walked.bytes)));
    if walked.stopped {
        summary.push((tr("Listed").into(), tf!("The first {} entries only: the image has more.", grouped(walked.listed))));
    }
    for note in volume.notes() {
        summary.push((tr("Note").into(), note));
    }
    for problem in &walked.problems {
        summary.push((tr("Problem").into(), problem.clone()));
    }

    let mut sections = Vec::new();
    for info in volume.info() {
        sections.push(Section { title: info.title, rows: info.rows, tables: Vec::new() });
    }
    if !walked.rows.is_empty() {
        let table = Table { title: tr("Contents").into(), columns: vec![tr("Path").into(), tr("Size").into(), tr("Type").into(), tr("Details").into()], rows: walked.rows };
        sections.push(Section { title: tr("Contents").into(), rows: Vec::new(), tables: vec![table] });
    }
    Report { summary, sections, ..Report::default() }
}

struct Walked {
    rows: Vec<Vec<String>>,
    files: usize,
    folders: usize,
    bytes: u64,
    /// Entries put in the table.
    listed: usize,
    /// The walk ended before the image did.
    stopped: bool,
    problems: Vec<String>,
}

/// Every file and folder in the image, as paths, folders before what's in them.
fn walk(volume: &dyn Volume) -> Walked {
    let started = Instant::now();
    let mut out = Walked { rows: Vec::new(), files: 0, folders: 0, bytes: 0, listed: 0, stopped: false, problems: Vec::new() };
    // Each folder still to read, with its path and depth; popped last-in, so the order stays the image's own.
    let mut todo: Vec<(Option<Entry>, String, usize)> = vec![(None, String::new(), 0)];
    while let Some((dir, prefix, depth)) = todo.pop() {
        if out.listed >= MOST_ENTRIES || started.elapsed() > MOST_WALK {
            out.stopped = true;
            break;
        }
        let entries = match volume.list(dir.as_ref()) {
            Ok(entries) => entries,
            Err(problem) => {
                if out.problems.len() < 8 {
                    let place = if prefix.is_empty() { tr("The top level").to_string() } else { prefix.clone() };
                    out.problems.push(tf!("{} couldn't be read, so what's in it isn't listed: {}", place, problem));
                }
                continue;
            }
        };
        let mut subfolders = Vec::new();
        for entry in entries {
            if out.listed >= MOST_ENTRIES {
                out.stopped = true;
                break;
            }
            let path = if prefix.is_empty() { entry.name.clone() } else { format!("{prefix}/{}", entry.name) };
            if entry.is_dir {
                out.folders += 1;
                out.rows.push(vec![format!("{path}/"), String::new(), tr(&entry.kind).to_string(), entry.detail.clone()]);
                if depth < MOST_DEPTH {
                    subfolders.push((Some(entry), path, depth + 1));
                }
            } else {
                out.files += 1;
                out.bytes += entry.size;
                out.rows.push(vec![path, entry.size.to_string(), tr(&entry.kind).to_string(), entry.detail.clone()]);
            }
            out.listed += 1;
        }
        todo.extend(subfolders.into_iter().rev());
    }
    out
}

/// An archive's report from its own directory: packed and unpacked sizes, ratio, methods, CRCs.
fn archive_report(mut summary: Vec<(String, String)>, rows: Result<(Vec<ArchiveRow>, &'static str), String>, len: u64) -> Report {
    let (rows, kind) = match rows {
        Ok(found) => found,
        Err(problem) => {
            summary.insert(0, (tr("Format").into(), tr("Archive").into()));
            summary.push((tr("Problem").into(), problem));
            return Report { summary, ..Report::default() };
        }
    };
    let files: Vec<&ArchiveRow> = rows.iter().filter(|r| !r.path.ends_with('/')).collect();
    let (unpacked, packed): (u64, u64) = files.iter().fold((0, 0), |(u, p), r| (u + r.size, p + r.packed));
    summary.insert(0, (tr("Format").into(), tf!("{} archive", kind)));
    summary.push((tr("Files").into(), grouped(files.len())));
    // Folders the archive has no entry for are still in the paths.
    let mut folders = std::collections::BTreeSet::new();
    for r in &rows {
        let mut at = String::new();
        let mut parts: Vec<&str> = r.path.split('/').collect();
        let last = parts.pop().unwrap_or("");
        for part in parts.into_iter().chain(std::iter::once(last).filter(|_| r.path.ends_with('/'))) {
            if !part.is_empty() {
                at.push_str(part);
                at.push('/');
                folders.insert(at.clone());
            }
        }
    }
    if !folders.is_empty() {
        summary.push((tr("Folders").into(), grouped(folders.len())));
    }
    summary.push((tr("Unpacked size").into(), size_text(unpacked)));
    summary.push((tr("Packed size").into(), size_text(packed)));
    if unpacked > 0 {
        summary.push((tr("Ratio").into(), tf!("{}% saved (packed to {}% of the original)", percent(unpacked.saturating_sub(packed), unpacked), percent(packed, unpacked))));
    }
    summary.push((tr("Archive overhead").into(), size_text(len.saturating_sub(packed))));
    let mut methods: Vec<(String, usize)> = Vec::new();
    for r in &files {
        match methods.iter_mut().find(|(m, _)| *m == r.method) {
            Some(found) => found.1 += 1,
            None => methods.push((r.method.clone(), 1)),
        }
    }
    if !methods.is_empty() {
        summary.push((tr("Methods").into(), methods.iter().map(|(m, n)| format!("{m} \u{D7} {n}")).collect::<Vec<_>>().join(", ")));
    }
    let encrypted = files.iter().filter(|r| r.encrypted).count();
    if encrypted > 0 {
        summary.push((tr("Encrypted files").into(), grouped(encrypted)));
    }
    if rows.len() > MOST_ENTRIES {
        summary.push((tr("Listed").into(), tf!("The first {} entries only: the archive has more.", grouped(MOST_ENTRIES))));
    }
    let table = Table {
        title: tr("Contents").into(),
        columns: vec![tr("Path").into(), tr("Size").into(), tr("Packed").into(), tr("Saved %").into(), tr("Method").into(), tr("Date").into(), tr("CRC").into(), tr("Attributes").into()],
        rows: rows
            .iter()
            .take(MOST_ENTRIES)
            .map(|r| {
                let folder = r.path.ends_with('/');
                vec![
                    r.path.clone(),
                    if folder { String::new() } else { r.size.to_string() },
                    if folder { String::new() } else { r.packed.to_string() },
                    if folder || r.size == 0 { String::new() } else { percent(r.size.saturating_sub(r.packed), r.size) },
                    r.method.clone(),
                    r.date.clone(),
                    r.crc.map(|c| if kind == "LHA" { format!("{c:04X}") } else { format!("{c:08X}") }).unwrap_or_default(),
                    if r.encrypted { tr("Encrypted").to_string() } else if folder { tr("Folder").to_string() } else { String::new() },
                ]
            })
            .collect(),
    };
    let sections = if table.rows.is_empty() { Vec::new() } else { vec![Section { title: tr("Contents").into(), rows: Vec::new(), tables: vec![table] }] };
    Report { summary, sections, ..Report::default() }
}

/// A percentage of `whole`, to one place.
fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0".into();
    }
    format!("{:.1}", part as f64 * 100.0 / whole as f64)
}

pub(crate) fn grouped(n: usize) -> String {
    crate::data_view::grouped(n)
}

/// A size in bytes, with its larger unit when there is one: 901,120 bytes (880.0 KB).
pub(crate) fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let value = bytes as f64;
    let big = match value {
        _ if value >= KB * KB * KB => format!("{:.1} GB", value / (KB * KB * KB)),
        _ if value >= KB * KB => format!("{:.1} MB", value / (KB * KB)),
        _ if value >= KB => format!("{:.1} KB", value / KB),
        _ => String::new(),
    };
    let exact = tf!("{} bytes", grouped(bytes as usize));
    if big.is_empty() { exact } else { format!("{exact} ({big})") }
}

#[cfg(test)]
#[path = "file_kinds_disks_tests.rs"]
mod tests;
