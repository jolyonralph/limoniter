//! Your collection: the old programs on this computer, found by looking through folders the person chooses, and
//! matched against the catalogues by their checksums. The lists (TOSEC, No-Intro, ZXDB, Atari Legend) hold no files,
//! so this is how an entry gets its Open and Run: from the person's own copy.
//!
//! - **Folders**: any number, anywhere (also WSL and network paths). Each is looked through on a worker thread
//!   (`scan`), reporting progress and stopping when asked. A rescan reads again only the files whose size or
//!   modification time changed, or all of them when a catalogue has been updated since (`stamp`).
//! - **Which files**: those whose endings are the ones the catalogues' files have (`wanted_endings`), and the files
//!   inside `.zip`s, since TOSEC sets are often one game to a zip. Very large files and unreadable ones are left out
//!   and counted.
//! - **Matching**: each file's CRC-32, MD5 and SHA-1 are worked out once and kept. Every catalogue installed is then
//!   asked what the file is (`catalogue::recognise`, which confirms a cheap CRC-32 and size by a stronger checksum),
//!   and the sure answers are kept as the file's matches.
//! - **Keeping**: `catalogue/collection.sqlite` in Limoniter's data folder. It's the person's own and goes nowhere.
//! - **As a source**: `Collection` is one of the catalogue's sources, so a search finds what the person has (matched
//!   files by their entries' titles, the others by file name), its entry page offers the file, and the other
//!   sources' entry pages list the files that are theirs (`Source::owned`).

use crate::catalogue::{Availability, Download, Entry, Hit, Label, Note, Progress, Query, Source, Stage, Status, Why};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const SOURCE_ID: &str = "collection";
pub const NAME: &str = "Your collection";

/// The version of how the collection is kept: one kept differently is made again (it holds only what can be found
/// again by looking through the folders).
const FORMAT: &str = "1";
/// The biggest file read to be matched; a tape, a disk or a cartridge is far smaller.
pub const MOST_FILE: u64 = 128 << 20;
/// The deepest a folder is followed down.
const MOST_DEPTH: usize = 40;
/// The most hits a search gives when it isn't told.
const MOST_HITS: usize = 200;
/// Endings of files that are never programs, whatever the lists call their files.
const NOT_PROGRAMS: &[&str] = &["txt", "nfo", "diz", "doc", "pdf", "jpg", "jpeg", "png", "gif", "bmp", "xml", "dat", "htm", "html", "md", "ini", "cfg", "mp3", "wav", "ogg", "flac", "mp4", "avi", "exe", "dll", "iso", "sqlite", "db", "json", "csv", "log"];

type Answer<T> = Result<T, String>;

fn problem(e: rusqlite::Error) -> String {
    crate::i18n::tf!("Your collection couldn't be read: {e}")
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Where the collection is kept: with the other catalogues.
pub fn folder() -> Option<PathBuf> {
    crate::catalogue_dat::folder()
}

pub fn database_path(folder: &Path) -> PathBuf {
    folder.join("collection.sqlite")
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS folders (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, added INTEGER, scanned INTEGER);
CREATE TABLE IF NOT EXISTS seen (
    id INTEGER PRIMARY KEY, folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE, path TEXT NOT NULL,
    size INTEGER NOT NULL, mtime INTEGER NOT NULL, stamp TEXT NOT NULL, UNIQUE (folder_id, path));
CREATE TABLE IF NOT EXISTS files (
    id INTEGER PRIMARY KEY, seen_id INTEGER NOT NULL REFERENCES seen(id) ON DELETE CASCADE, folder_id INTEGER NOT NULL,
    path TEXT NOT NULL, inner TEXT, name TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
    crc INTEGER NOT NULL, md5 TEXT NOT NULL, sha1 TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS files_seen ON files (seen_id);
CREATE INDEX IF NOT EXISTS files_crc ON files (crc, size);
CREATE TABLE IF NOT EXISTS matches (
    id INTEGER PRIMARY KEY, file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE, source TEXT NOT NULL,
    entry INTEGER NOT NULL, title TEXT NOT NULL, year INTEGER, publisher TEXT, machine TEXT, machines TEXT NOT NULL,
    list_name TEXT);
CREATE INDEX IF NOT EXISTS matches_file ON matches (file_id);
CREATE INDEX IF NOT EXISTS matches_entry ON matches (source, entry);
";

/// Opens the collection to be written to, making it (or making it again, when it was kept differently).
fn open_for_writing(folder: &Path) -> Answer<Connection> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", folder.display()))?;
    let path = database_path(folder);
    let db = Connection::open(&path).map_err(problem)?;
    db.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA synchronous = OFF; PRAGMA foreign_keys = ON;").map_err(problem)?;
    db.busy_timeout(std::time::Duration::from_secs(10)).map_err(problem)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);").map_err(problem)?;
    let format: Option<String> = db.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).optional().map_err(problem)?;
    if format.as_deref().is_some_and(|f| f != FORMAT) {
        drop(db);
        let _ = std::fs::remove_file(&path);
        return open_for_writing(folder);
    }
    db.execute_batch(SCHEMA).map_err(problem)?;
    db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('format', ?1)", [FORMAT]).map_err(problem)?;
    Ok(db)
}

// ---------- Checksums and matching ----------

/// A file's checksums, each worked out once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sums {
    pub crc: u32,
    pub md5: String,
    pub sha1: String,
}

impl Sums {
    pub fn of(bytes: &[u8]) -> Sums {
        use crate::dev_hash::{Kind, hash};
        Sums { crc: crate::dev_hash::crc32(bytes), md5: hash(Kind::Md5, bytes), sha1: hash(Kind::Sha1, bytes) }
    }
}

/// What every catalogue (but the collection) is at now, as one piece of text: a file matched against another is
/// matched again. A catalogue that says nothing about its version is known by its name alone.
pub fn stamp(sources: &[Arc<dyn Source>]) -> String {
    let mut parts: Vec<String> = sources.iter().filter(|s| s.id() != SOURCE_ID && s.installed()).map(|s| format!("{}={}", s.id(), s.about().unwrap_or_default())).collect();
    parts.sort();
    parts.join(";")
}

/// The endings of the files worth looking at: those the catalogues' files have. They come from what the catalogues
/// say (their table of endings, ZXDB's, and every ending the checksum lists' own file names have), not from a list
/// of this feature's own.
pub fn wanted_endings(catalogues: &Path) -> HashSet<String> {
    let mut endings: HashSet<String> = crate::catalogue_dat::known_endings().chain(crate::zxdb::PROGRAM_ENDINGS.iter().copied()).map(str::to_string).collect();
    endings.extend(crate::catalogue_dat::DatSource::new(catalogues.to_path_buf()).file_endings());
    endings.insert("zip".to_string());
    for not in NOT_PROGRAMS {
        endings.remove(*not);
    }
    endings
}

fn ending_of(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

/// The last part of a path, whichever way it's separated.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// What a catalogue knows a file as, for keeping.
struct Found {
    source: &'static str,
    entry: i64,
    title: String,
    year: Option<i32>,
    publisher: Option<String>,
    machine: Option<String>,
    machines: String,
    list_name: Option<String>,
}

/// Asks the catalogues what a file is, keeping the sure answers (the whole file's checksum and size are the
/// catalogue's own record of one of its files), and the name each list gives the file when it says.
fn identify(sources: &[Arc<dyn Source>], bytes: &[u8], name: &str, sums: &Sums) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for hit in crate::catalogue::recognise(sources, bytes, name).into_iter().filter(|h| h.why.certainty() >= 3 && h.source != SOURCE_ID) {
        if found.iter().any(|f| f.source == hit.source && f.entry == hit.id) {
            continue;
        }
        let list_name = crate::catalogue::source(sources, hit.source).and_then(|s| s.entry(hit.id).ok().flatten()).and_then(|entry| {
            let by_sum = entry.downloads.iter().find(|d| d.md5.as_deref() == Some(sums.md5.as_str()));
            let by_size = entry.downloads.iter().find(|d| d.size == Some(bytes.len() as u64) && d.kind.is_program());
            by_sum.or(by_size).map(|d| d.name.clone())
        });
        found.push(Found {
            source: hit.source,
            entry: hit.id,
            title: hit.title,
            year: hit.year,
            publisher: hit.publisher,
            machine: hit.machine,
            machines: format!(",{},", hit.machines.join(",")),
            list_name,
        });
    }
    found
}

// ---------- Looking through folders ----------

/// What a scan has found so far, for the panel to show; the counts are the scan's own.
#[derive(Debug, Default)]
pub struct Live {
    /// Files looked at (read, or found unchanged).
    pub looked: AtomicU64,
    /// Files to look at.
    pub total: AtomicU64,
    /// The file being read.
    pub current: Mutex<String>,
}

impl Live {
    pub fn words(&self) -> String {
        let (looked, total) = (self.looked.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        let current = self.current.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if total == 0 {
            return crate::i18n::tr("Looking through the folders\u{2026}").to_string();
        }
        if current.is_empty() { crate::i18n::tf!("{looked} of {total} files") } else { crate::i18n::tf!("{looked} of {total} files: {current}") }
    }
}

/// What a scan did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// Files read (and their checksums worked out).
    pub read: u64,
    /// Files left as they were, because nothing about them had changed.
    pub unchanged: u64,
    /// Files that couldn't be read, and folders that couldn't be looked through.
    pub unreadable: u64,
    /// Files too big to be one of these programs.
    pub too_big: u64,
    /// Files that are gone from their folders, taken out.
    pub gone: u64,
    /// Whether the scan was stopped before the end.
    pub stopped: bool,
}

impl ScanReport {
    pub fn describe(&self) -> String {
        let mut line = if self.stopped {
            crate::i18n::tf!("Stopped: {} files read, {} left as they were.", self.read, self.unchanged)
        } else {
            crate::i18n::tf!("Done: {} files read, {} left as they were.", self.read, self.unchanged)
        };
        if self.gone > 0 {
            line.push(' ');
            line.push_str(&crate::i18n::tf!("{} no longer there.", self.gone));
        }
        if self.too_big > 0 {
            line.push(' ');
            line.push_str(&crate::i18n::tf!("{} too big to be a program.", self.too_big));
        }
        if self.unreadable > 0 {
            line.push(' ');
            line.push_str(&crate::i18n::tf!("{} couldn't be read.", self.unreadable));
        }
        line
    }
}

/// A file to look at.
struct Candidate {
    path: PathBuf,
    size: u64,
    /// When it was last changed, in milliseconds.
    mtime: i64,
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// The files under a folder worth looking at, and how many places couldn't be looked into. Doesn't follow a link to
/// a folder (it could lead round in a circle).
fn walk(root: &Path, wanted: &HashSet<String>, progress: &Progress) -> (Vec<Candidate>, u64) {
    let mut found = Vec::new();
    let mut failed = 0;
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((folder, depth)) = stack.pop() {
        if progress.stopping() {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            failed += 1;
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < MOST_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !wanted.contains(&ending_of(&name)) {
                continue;
            }
            // A link to a file is followed; a link to a folder is not.
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if meta.is_file() {
                found.push(Candidate { path, size: meta.len(), mtime: mtime_of(&meta) });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    (found, failed)
}

/// What a file on disk came to, ready to be kept.
struct Read {
    /// One row for the file, or several for a zip's files.
    rows: Vec<Row>,
}

struct Row {
    inner: Option<String>,
    name: String,
    size: u64,
    sums: Sums,
    found: Vec<Found>,
}

/// Reads one file: its checksums and what the catalogues say it is; for a zip, the zip and then each of its files
/// of the endings wanted. A zip is kept as a row only when a catalogue knows the zip itself.
fn read_file(candidate: &Candidate, sources: &[Arc<dyn Source>], wanted: &HashSet<String>, report: &mut ScanReport) -> Option<Read> {
    if candidate.size > MOST_FILE {
        report.too_big += 1;
        return None;
    }
    let bytes = match std::fs::read(&candidate.path) {
        Ok(bytes) => bytes,
        Err(_) => {
            report.unreadable += 1;
            return None;
        }
    };
    let name = candidate.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let sums = Sums::of(&bytes);
    let found = identify(sources, &bytes, &name, &sums);
    let mut rows = Vec::new();
    if ending_of(&name) != "zip" {
        rows.push(Row { inner: None, name, size: bytes.len() as u64, sums, found });
        return Some(Read { rows });
    }
    if !found.is_empty() {
        rows.push(Row { inner: None, name: name.clone(), size: bytes.len() as u64, sums, found });
    }
    match crate::media::zip::Zip::open(Arc::new(bytes)) {
        Ok(zip) => {
            for member in zip.rows() {
                if member.path.ends_with('/') || member.encrypted || member.size > MOST_FILE || !wanted.contains(&ending_of(&member.path)) || ending_of(&member.path) == "zip" {
                    if member.size > MOST_FILE {
                        report.too_big += 1;
                    }
                    continue;
                }
                match zip.read_path(&member.path) {
                    Some(Ok(inner_bytes)) => {
                        let inner_name = base_name(&member.path).to_string();
                        let inner_sums = Sums::of(&inner_bytes);
                        let inner_found = identify(sources, &inner_bytes, &inner_name, &inner_sums);
                        rows.push(Row { inner: Some(member.path.clone()), name: inner_name, size: inner_bytes.len() as u64, sums: inner_sums, found: inner_found });
                    }
                    Some(Err(_)) => report.unreadable += 1,
                    None => {}
                }
            }
        }
        Err(_) => report.unreadable += 1,
    }
    Some(Read { rows })
}

/// A folder the person has chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderInfo {
    pub id: i64,
    pub path: String,
    /// Files looked at in it.
    pub files: u64,
    /// When it was last looked through (seconds), 0 for never.
    pub scanned: i64,
}

/// How many files there are, by what became of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub matched: u64,
    pub unmatched: u64,
}

/// A file no catalogue knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    pub id: i64,
    pub name: String,
    pub place: String,
    pub size: u64,
}

/// The place a file is, in words: its path, and the zip's path with the file's name inside it when it's in one.
fn place_words(path: &str, inner: Option<&str>) -> String {
    match inner {
        Some(inner) => crate::i18n::tf!("{inner} in {path}"),
        None => path.to_string(),
    }
}

/// The person's collection: the database of folders, files and matches, and what's done with it.
pub struct Collection {
    folder: PathBuf,
}

impl Collection {
    pub fn new(folder: PathBuf) -> Collection {
        Collection { folder }
    }

    fn open(&self) -> Answer<Connection> {
        let path = database_path(&self.folder);
        if !path.is_file() {
            return Err(crate::i18n::tr("Nothing has been added to your collection yet.").to_string());
        }
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(problem)?;
        db.busy_timeout(std::time::Duration::from_secs(5)).map_err(problem)?;
        let format: Option<String> = db.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).optional().map_err(problem)?;
        if format.as_deref() != Some(FORMAT) {
            return Err(crate::i18n::tr("Your collection was kept differently; please look through your folders again.").to_string());
        }
        Ok(db)
    }

    /// The folders chosen, in the order they were added.
    pub fn folders(&self) -> Answer<Vec<FolderInfo>> {
        let Ok(db) = self.open() else { return Ok(Vec::new()) };
        let mut statement = db.prepare("SELECT f.id, f.path, COALESCE(f.scanned, 0), (SELECT COUNT(*) FROM seen s WHERE s.folder_id = f.id) FROM folders f ORDER BY f.id").map_err(problem)?;
        let rows = statement.query_map([], |r| Ok(FolderInfo { id: r.get(0)?, path: r.get(1)?, scanned: r.get(2)?, files: r.get::<_, i64>(3)?.max(0) as u64 })).map_err(problem)?;
        rows.collect::<Result<_, _>>().map_err(problem)
    }

    /// Adds a folder to look through. One inside a folder already chosen is already covered, and one that holds
    /// folders already chosen takes their place. Says whether it was added.
    pub fn add_folder(&self, path: &Path) -> Answer<bool> {
        if !path.is_dir() {
            return Err(crate::i18n::tf!("{} isn't a folder that can be found.", path.display()));
        }
        let db = open_for_writing(&self.folder)?;
        let chosen: Vec<(i64, String)> = {
            let mut statement = db.prepare("SELECT id, path FROM folders").map_err(problem)?;
            statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(problem)?.collect::<Result<_, _>>().map_err(problem)?
        };
        if chosen.iter().any(|(_, p)| path.starts_with(p)) {
            return Ok(false);
        }
        for (id, _) in chosen.iter().filter(|(_, p)| Path::new(p).starts_with(path)) {
            db.execute("DELETE FROM folders WHERE id = ?1", [id]).map_err(problem)?;
        }
        db.execute("INSERT INTO folders (path, added) VALUES (?1, ?2)", params![path.to_string_lossy(), now()]).map_err(problem)?;
        Ok(true)
    }

    /// Takes a folder away, and every file found in it.
    pub fn remove_folder(&self, id: i64) -> Answer<()> {
        let db = open_for_writing(&self.folder)?;
        db.execute("DELETE FROM folders WHERE id = ?1", [id]).map_err(problem)?;
        Ok(())
    }

    /// How many files are matched and how many not.
    pub fn counts(&self) -> Answer<Counts> {
        let Ok(db) = self.open() else { return Ok(Counts::default()) };
        let total: i64 = db.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0)).map_err(problem)?;
        let matched: i64 = db.query_row("SELECT COUNT(DISTINCT file_id) FROM matches", [], |r| r.get(0)).map_err(problem)?;
        Ok(Counts { matched: matched.max(0) as u64, unmatched: (total - matched).max(0) as u64 })
    }

    /// The files no catalogue knows, by name.
    pub fn unmatched(&self, most: usize, skip: usize) -> Answer<Vec<Unknown>> {
        let Ok(db) = self.open() else { return Ok(Vec::new()) };
        let mut statement = db
            .prepare("SELECT f.id, f.name, f.path, f.inner, f.size FROM files f WHERE NOT EXISTS (SELECT 1 FROM matches m WHERE m.file_id = f.id) ORDER BY lower(f.name), f.id LIMIT ?1 OFFSET ?2")
            .map_err(problem)?;
        let rows = statement
            .query_map(params![most as i64, skip as i64], |r| {
                let (path, inner): (String, Option<String>) = (r.get(2)?, r.get(3)?);
                Ok(Unknown { id: r.get(0)?, name: r.get(1)?, place: place_words(&path, inner.as_deref()), size: r.get::<_, i64>(4)?.max(0) as u64 })
            })
            .map_err(problem)?;
        rows.collect::<Result<_, _>>().map_err(problem)
    }

    /// Whether some file was matched when the catalogues were other than they are now.
    pub fn stale(&self, sources: &[Arc<dyn Source>]) -> bool {
        let Ok(db) = self.open() else { return false };
        db.query_row("SELECT EXISTS (SELECT 1 FROM seen WHERE stamp != ?1)", [stamp(sources)], |r| r.get::<_, bool>(0)).unwrap_or(false)
    }

    /// Looks through some folders (every one when `only` is empty), keeping what it finds. `sources` are the
    /// catalogues to match against. Stops soon after `progress` is told to, leaving what's kept whole.
    pub fn scan(&self, only: &[i64], sources: &[Arc<dyn Source>], progress: &Progress, live: &Live) -> Answer<ScanReport> {
        let mut db = open_for_writing(&self.folder)?;
        let sources: Vec<Arc<dyn Source>> = sources.iter().filter(|s| s.id() != SOURCE_ID).cloned().collect();
        let stamp = stamp(&sources);
        let wanted = wanted_endings(&self.folder);
        let mut report = ScanReport::default();
        progress.begin(Stage::Starting, 0);

        let folders: Vec<(i64, String)> = {
            let mut statement = db.prepare("SELECT id, path FROM folders ORDER BY id").map_err(problem)?;
            statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(problem)?.collect::<Result<Vec<_>, _>>().map_err(problem)?
        };
        let folders: Vec<(i64, String)> = folders.into_iter().filter(|(id, _)| only.is_empty() || only.contains(id)).collect();

        // First, what's there, so that the progress can say how much there is to do.
        let mut work: Vec<(i64, Vec<Candidate>, bool)> = Vec::new();
        for (id, path) in &folders {
            let root = Path::new(path);
            // A folder that can't be reached (a network share that's down, a drive that's out) keeps what was found.
            let reachable = root.is_dir();
            let (candidates, failed) = if reachable { walk(root, &wanted, progress) } else { (Vec::new(), 0) };
            if !reachable {
                report.unreadable += 1;
            }
            report.unreadable += failed;
            work.push((*id, candidates, reachable && failed == 0 && !progress.stopping()));
        }
        let total: u64 = work.iter().map(|(_, c, _)| c.len() as u64).sum();
        live.total.store(total, Ordering::Relaxed);
        live.looked.store(0, Ordering::Relaxed);
        progress.begin(Stage::Converting, total);

        'folders: for (folder_id, candidates, complete) in &work {
            let known: HashMap<String, (i64, i64, i64, String)> = {
                let mut statement = db.prepare("SELECT path, id, size, mtime, stamp FROM seen WHERE folder_id = ?1").map_err(problem)?;
                statement
                    .query_map([folder_id], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?))))
                    .map_err(problem)?
                    .collect::<Result<_, _>>()
                    .map_err(problem)?
            };
            let mut present: HashSet<String> = HashSet::new();
            for candidate in candidates {
                if progress.stopping() {
                    report.stopped = true;
                    break 'folders;
                }
                let key = candidate.path.to_string_lossy().into_owned();
                present.insert(key.clone());
                let done = live.looked.fetch_add(1, Ordering::Relaxed) + 1;
                progress.set_done(done);
                if known.get(&key).is_some_and(|(_, size, mtime, was)| *size == candidate.size as i64 && *mtime == candidate.mtime && *was == stamp) {
                    report.unchanged += 1;
                    continue;
                }
                *live.current.lock().unwrap_or_else(|e| e.into_inner()) = candidate.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let Some(read) = read_file(candidate, &sources, &wanted, &mut report) else { continue };
                report.read += 1;
                let tx = db.transaction().map_err(problem)?;
                tx.execute("DELETE FROM seen WHERE folder_id = ?1 AND path = ?2", params![folder_id, key]).map_err(problem)?;
                tx.execute("INSERT INTO seen (folder_id, path, size, mtime, stamp) VALUES (?1, ?2, ?3, ?4, ?5)", params![folder_id, key, candidate.size as i64, candidate.mtime, stamp]).map_err(problem)?;
                let seen_id = tx.last_insert_rowid();
                for row in &read.rows {
                    tx.execute(
                        "INSERT INTO files (seen_id, folder_id, path, inner, name, size, mtime, crc, md5, sha1) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![seen_id, folder_id, key, row.inner, row.name, row.size as i64, candidate.mtime, i64::from(row.sums.crc), row.sums.md5, row.sums.sha1],
                    )
                    .map_err(problem)?;
                    let file_id = tx.last_insert_rowid();
                    for f in &row.found {
                        tx.execute(
                            "INSERT INTO matches (file_id, source, entry, title, year, publisher, machine, machines, list_name) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![file_id, f.source, f.entry, f.title, f.year, f.publisher, f.machine, f.machines, f.list_name],
                        )
                        .map_err(problem)?;
                    }
                }
                tx.commit().map_err(problem)?;
            }
            // What's no longer in the folder goes, when the whole folder could be looked through.
            if *complete {
                for (id, ..) in known.iter().filter(|(p, _)| !present.contains(*p)).map(|(_, v)| v) {
                    db.execute("DELETE FROM seen WHERE id = ?1", [id]).map_err(problem)?;
                    report.gone += 1;
                }
            }
            db.execute("UPDATE folders SET scanned = ?1 WHERE id = ?2", params![now(), folder_id]).map_err(problem)?;
        }
        *live.current.lock().unwrap_or_else(|e| e.into_inner()) = String::new();
        report.stopped |= progress.stopping();
        Ok(report)
    }

    // ---------- Asking ----------

    fn hit(&self, row: &rusqlite::Row, why: Why, score: i64) -> rusqlite::Result<Hit> {
        let name: String = row.get(1)?;
        let title: Option<String> = row.get(3)?;
        let machines: Option<String> = row.get(7)?;
        Ok(Hit {
            source: SOURCE_ID,
            id: row.get(0)?,
            title: title.unwrap_or(name),
            year: row.get::<_, Option<i64>>(4)?.map(|y| y as i32),
            publisher: row.get(5)?,
            machine: row.get(6)?,
            machines: machines.map(|m| machine_ids(&m)).unwrap_or_default(),
            genre: None,
            availability: Availability { status: Status::Available, text: crate::i18n::tr("In your collection").to_string() },
            screen: None,
            why,
            score,
        })
    }

    /// One of the person's files as a download of this source's: fetching it gives its place (unpacking it first
    /// when it's inside a zip).
    fn download_of(&self, id: i64, name: &str, size: u64, md5: &str, path: &str, inner: Option<&str>) -> Download {
        Download {
            id,
            entry: id,
            kind: crate::catalogue_dat::kind_of_name(name),
            kind_text: crate::i18n::tr("File in your collection").to_string(),
            machine: None,
            size: Some(size),
            md5: Some(md5.to_string()),
            link: place_words(path, inner),
            url: None,
            name: name.to_string(),
            fetchable: true,
            refused: None,
            release: 0,
            year: None,
            demo: false,
            border: None,
            comments: Some(place_words(path, inner)),
        }
    }
}

fn machine_ids(text: &str) -> Vec<&'static str> {
    text.split(',').filter_map(crate::running::Machine::from_id).map(crate::running::Machine::id).collect()
}

/// A word to look for in a `LIKE`, with its wildcards made plain.
fn like(word: &str) -> String {
    let mut out = String::from("%");
    for c in word.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

const HIT_COLUMNS: &str = "f.id, f.name, f.size, m.title, m.year, m.publisher, m.machine, m.machines";

impl Source for Collection {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn credit(&self) -> String {
        crate::i18n::tr("Your collection: your own files, found in the folders you chose and matched by checksum. It stays on this computer.").to_string()
    }

    fn machines(&self) -> &'static [&'static str] {
        crate::catalogue_dat::MACHINES
    }

    fn installed(&self) -> bool {
        self.open().is_ok_and(|db| db.query_row("SELECT EXISTS (SELECT 1 FROM files)", [], |r| r.get::<_, bool>(0)).unwrap_or(false))
    }

    fn fetch_or_update(&self, _progress: &Progress) -> Answer<()> {
        Err(crate::i18n::tr("Your collection is made by choosing folders for it to look through.").to_string())
    }

    fn about(&self) -> Option<String> {
        let db = self.open().ok()?;
        let files: i64 = db.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0)).ok()?;
        let folders: i64 = db.query_row("SELECT COUNT(*) FROM folders", [], |r| r.get(0)).ok()?;
        Some(crate::i18n::tf!("{files} files in {folders} folders"))
    }

    fn summary(&self) -> String {
        crate::i18n::tr("The old programs in folders you choose on this computer, matched to the catalogues by their checksums.").to_string()
    }

    fn search(&self, query: &Query) -> Answer<Vec<Hit>> {
        // Nothing here has a genre, and nothing is a type-in or missing.
        if query.genre.is_some() || query.type_ins_only || (!query.status.is_empty() && !query.status.contains(&Status::Available)) {
            return Ok(Vec::new());
        }
        let db = self.open()?;
        let words: Vec<String> = query.text.split_whitespace().map(like).collect();
        let mut sql = format!("SELECT {HIT_COLUMNS} FROM files f LEFT JOIN matches m ON m.file_id = f.id WHERE 1 = 1");
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        for word in &words {
            sql.push_str(" AND (f.name LIKE ? ESCAPE '\\' OR m.title LIKE ? ESCAPE '\\' OR m.publisher LIKE ? ESCAPE '\\')");
            for _ in 0..3 {
                values.push(word.clone().into());
            }
        }
        if let Some(machine) = &query.machine {
            sql.push_str(" AND m.machines LIKE ?");
            values.push(format!("%,{machine},%").into());
        }
        if let Some((from, to)) = query.years {
            sql.push_str(" AND m.year BETWEEN ? AND ?");
            values.push(i64::from(from).into());
            values.push(i64::from(to).into());
        }
        sql.push_str(" ORDER BY f.id, m.id");
        let mut statement = db.prepare(&sql).map_err(problem)?;
        let lowered = query.text.trim().to_lowercase();
        let mut seen: HashSet<i64> = HashSet::new();
        let mut hits: Vec<Hit> = Vec::new();
        let rows = statement
            .query_map(rusqlite::params_from_iter(values), |row| {
                let id: i64 = row.get(0)?;
                if !seen.insert(id) {
                    return Ok(None);
                }
                let matched = row.get::<_, Option<String>>(3)?.is_some();
                let name: String = row.get(1)?;
                let why = if words.is_empty() {
                    Why::Listed
                } else if matched {
                    Why::Title
                } else {
                    Why::FileName(name.clone())
                };
                let title = row.get::<_, Option<String>>(3)?.unwrap_or(name).to_lowercase();
                let score = 100 + if matched { 500 } else { 0 } + if !lowered.is_empty() && title.starts_with(&lowered) { 200 } else { 0 };
                Ok(Some(self.hit(row, why, score)?))
            })
            .map_err(problem)?;
        for row in rows {
            hits.extend(row.map_err(problem)?);
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
        hits.truncate(if query.most > 0 { query.most } else { MOST_HITS });
        Ok(hits)
    }

    fn entry(&self, id: i64) -> Answer<Option<Entry>> {
        let db = self.open()?;
        let row = db
            .query_row("SELECT name, size, md5, sha1, crc, path, inner FROM files WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<String>>(6)?))
            })
            .optional()
            .map_err(problem)?;
        let Some((name, size, md5, sha1, crc, path, inner)) = row else { return Ok(None) };
        struct M {
            source: String,
            title: String,
            year: Option<i32>,
            publisher: Option<String>,
            machine: Option<String>,
            machines: String,
            list_name: Option<String>,
        }
        let matches: Vec<M> = {
            let mut statement = db.prepare("SELECT source, title, year, publisher, machine, machines, list_name FROM matches WHERE file_id = ?1 ORDER BY id").map_err(problem)?;
            statement
                .query_map([id], |r| Ok(M { source: r.get(0)?, title: r.get(1)?, year: r.get::<_, Option<i64>>(2)?.map(|y| y as i32), publisher: r.get(3)?, machine: r.get(4)?, machines: r.get(5)?, list_name: r.get(6)? }))
                .map_err(problem)?
                .collect::<Result<_, _>>()
                .map_err(problem)?
        };
        let mut download = self.download_of(id, &name, size.max(0) as u64, &md5, &path, inner.as_deref());
        download.machine = matches.first().and_then(|m| m.machine.clone());
        download.year = matches.first().and_then(|m| m.year);
        let mut notes = vec![Note { kind: crate::i18n::tr("Where it is").to_string(), text: place_words(&path, inner.as_deref()) }, Note { kind: crate::i18n::tr("Checksums").to_string(), text: format!("CRC-32 {:08x}, MD5 {md5}, SHA-1 {sha1}", crc.max(0) as u32) }];
        if matches.is_empty() {
            notes.push(Note { kind: crate::i18n::tr("Not matched").to_string(), text: crate::i18n::tr("None of the catalogues here has a file with these checksums.").to_string() });
        }
        for m in &matches {
            let source_name = crate::catalogue::all().iter().find(|s| s.id() == m.source).map_or_else(|| m.source.clone(), |s| s.name().to_string());
            let mut text = match m.year {
                Some(year) => crate::i18n::tf!("{title} ({year})", title = m.title),
                None => m.title.clone(),
            };
            if let Some(list_name) = &m.list_name {
                text = crate::i18n::tf!("{text}, named {list_name} in the list");
            }
            notes.push(Note { kind: source_name, text });
        }
        let first = matches.first();
        let machines = first.map(|m| machine_ids(&m.machines)).unwrap_or_default();
        Ok(Some(Entry {
            source: SOURCE_ID,
            id,
            title: first.map_or_else(|| name.clone(), |m| m.title.clone()),
            machine: first.and_then(|m| m.machine.clone()),
            machines,
            year: first.and_then(|m| m.year),
            genre: None,
            players: None,
            language: None,
            availability: Availability { status: Status::Available, text: crate::i18n::tr("In your collection").to_string() },
            authors: Vec::new(),
            releases: first
                .map(|m| vec![crate::catalogue::Release { number: 0, year: m.year, month: None, day: None, publishers: m.publisher.clone().map(|name| crate::catalogue::LabelRef { id: 0, name }).into_iter().collect(), price: None }])
                .unwrap_or_default(),
            aliases: Vec::new(),
            downloads: vec![download],
            references: Vec::new(),
            relations: Vec::new(),
            remakes: Vec::new(),
            notes,
        }))
    }

    fn label(&self, _id: i64) -> Answer<Option<Label>> {
        Ok(None)
    }

    fn recognise(&self, bytes: &[u8], _name: &str) -> Answer<Vec<Hit>> {
        let db = self.open()?;
        let crc = crate::dev_hash::crc32(bytes);
        let mut statement = db.prepare(&format!("SELECT {HIT_COLUMNS}, f.md5, f.sha1 FROM files f LEFT JOIN matches m ON m.file_id = f.id WHERE f.crc = ?1 AND f.size = ?2 ORDER BY f.id, m.id")).map_err(problem)?;
        let (mut md5, mut sha1) = (None::<String>, None::<String>);
        let mut seen: HashSet<i64> = HashSet::new();
        let mut hits = Vec::new();
        let rows = statement.query_map(params![i64::from(crc), bytes.len() as i64], |row| Ok((self.hit(row, Why::Checksum, 1000)?, row.get::<_, String>(8)?, row.get::<_, String>(9)?))).map_err(problem)?;
        for row in rows {
            let (hit, their_md5, their_sha1) = row.map_err(problem)?;
            if seen.contains(&hit.id) {
                continue;
            }
            // The CRC-32 and size are the cheap way in; a stronger checksum confirms it.
            let ours = sha1.get_or_insert_with(|| crate::dev_hash::hash(crate::dev_hash::Kind::Sha1, bytes));
            let theirs = md5.get_or_insert_with(|| crate::dev_hash::hash(crate::dev_hash::Kind::Md5, bytes));
            if *ours == their_sha1 && *theirs == their_md5 {
                seen.insert(hit.id);
                hits.push(hit);
            }
        }
        Ok(hits)
    }

    /// Gives the file's place, unpacking it from its zip first when it's inside one.
    fn fetch_file(&self, download: &Download, progress: &Progress) -> Answer<PathBuf> {
        let db = self.open()?;
        let row = db
            .query_row("SELECT path, inner, size FROM files WHERE id = ?1", [download.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?)))
            .optional()
            .map_err(problem)?;
        let Some((path, inner, size)) = row else { return Err(crate::i18n::tr("That file isn't in your collection any more.").to_string()) };
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err(crate::i18n::tf!("{} isn't there any more. Look through your folders again to update your collection.", path.display()));
        }
        let Some(inner) = inner else { return Ok(path) };
        let target_folder = self.folder.join("collection-files");
        let target = target_folder.join(format!("{}-{}", download.id, crate::zxdb::safe_name(base_name(&inner))));
        if std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == size.max(0) as u64) {
            return Ok(target);
        }
        progress.begin(Stage::Converting, 0);
        let bytes = std::fs::read(&path).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", path.display()))?;
        let zip = crate::media::zip::Zip::open(Arc::new(bytes))?;
        let inside = match zip.read_path(&inner) {
            Some(Ok(bytes)) => bytes,
            Some(Err(e)) => return Err(e),
            None => return Err(crate::i18n::tf!("{inner} isn't in {} any more.", path.display())),
        };
        std::fs::create_dir_all(&target_folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", target_folder.display()))?;
        let partial = target.with_extension("part");
        std::fs::write(&partial, &inside).and_then(|()| std::fs::rename(&partial, &target)).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", target.display()))?;
        Ok(target)
    }

    fn owned(&self, source: &str, entry: i64) -> Vec<Download> {
        if source == SOURCE_ID {
            return Vec::new();
        }
        let Ok(db) = self.open() else { return Vec::new() };
        let Ok(mut statement) = db.prepare("SELECT DISTINCT f.id, f.name, f.size, f.md5, f.path, f.inner FROM matches m JOIN files f ON f.id = m.file_id WHERE m.source = ?1 AND m.entry = ?2 ORDER BY f.id") else { return Vec::new() };
        let Ok(rows) = statement.query_map(params![source, entry], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?))) else { return Vec::new() };
        rows.flatten().map(|(id, name, size, md5, path, inner)| self.download_of(id, &name, size.max(0) as u64, &md5, &path, inner.as_deref())).collect()
    }
}

#[cfg(test)]
#[path = "collection_tests.rs"]
mod tests;
