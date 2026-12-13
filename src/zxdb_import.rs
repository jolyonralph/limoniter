//! Getting ZXDB onto this computer: its official dump fetched from GitHub when the person asks (never on its own),
//! converted here into an SQLite database that `zxdb.rs` reads, and a newer dump offered at most once a month.
//!
//! The dump is MariaDB's, as HeidiSQL writes it: `CREATE TABLE IF NOT EXISTS` with MySQL's types and keys, then each
//! table's rows in `INSERT INTO … VALUES (…),(…);` statements of many rows, strings in single quotes with MySQL's
//! backslash escapes. It's read here as a stream, a statement and a row at a time (straight out of the zip, unpacked
//! as it's read), so the 143 MB of it is never held in memory. Each row goes into SQLite as it's read; the indexes
//! are made afterwards (faster than keeping them up to date row by row): every table keeps its primary key, every
//! `*_id` column used in joins gets an index, and a few tables of Limoniter's own (`lim_*`) are added for searching
//! (an FTS5 index over titles, other titles, people's and companies' names and magazines' names, or a plain table
//! searched with LIKE if this SQLite hasn't FTS5), for recognising files by name and tapes by their headers' names,
//! and for what's known about the conversion (`lim_meta`).
//!
//! Everything is written to a temporary file that's only put in place of the old database once it's whole, so an
//! interrupted fetch or conversion never leaves a broken one behind.
//!
//! ZXDB is Einar Saukas's and its contributors', under the Open Database License (ODbL 1.0; see
//! `data/licences/ODbL-1.0.txt`). Limoniter never ships it: each person fetches it from its own repository.

use crate::catalogue::{Progress, Stage};
use rusqlite::types::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The dump, zipped (27 MB; 143 MB unzipped).
pub const DUMP_URL: &str = "https://github.com/zxdb/ZXDB/raw/master/ZXDB_mysql.sql.zip";
/// GitHub's list of the commits that changed the dump, newest first: the first one's date says whether there's a
/// newer dump than the one here, and its message is ZXDB's version ("Version 1.0.248").
pub const COMMITS_URL: &str = "https://api.github.com/repos/zxdb/ZXDB/commits?path=ZXDB_mysql.sql.zip&per_page=1";

/// The most the zip may be, and the most a JSON answer may be, in bytes.
const MOST_ZIP: u64 = 256 << 20;
const MOST_ANSWER: u64 = 1 << 20;

/// How often the web is asked whether there's a newer dump, in seconds: a month.
pub const CHECK_EVERY: u64 = 30 * 24 * 3600;

/// The version of Limoniter's conversion, kept in `lim_meta`: a database converted differently is fetched again.
pub const FORMAT: &str = "1";

/// What's kept about the dump that was converted, beside the database (`zxdb.json`), and when the web was last asked
/// about a newer one.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    /// ZXDB's version, as its commit says ("Version 1.0.248").
    #[serde(default)]
    pub version: Option<String>,
    /// When the dump was committed to GitHub (ISO 8601, as GitHub gives it).
    #[serde(default)]
    pub committed: Option<String>,
    /// When the dump itself was made, from its zip ("2026-12-12 01:37").
    #[serde(default)]
    pub made: Option<String>,
    /// When the web was last asked about a newer dump, in seconds since 1970.
    #[serde(default)]
    pub checked: u64,
}

/// The newest dump on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// When it was committed (ISO 8601).
    pub committed: String,
    /// The commit's first line: ZXDB's version ("Version 1.0.248").
    pub name: String,
}

/// What a conversion did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    pub tables: usize,
    pub rows: u64,
    /// Rows left out because a row with the same primary key was there already (none, in a sound dump).
    pub skipped: u64,
    /// Whether searching uses FTS5 (else LIKE over a plain table).
    pub fts: bool,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---------- The web ----------

/// Something to read from: a web address, or (for the tests only) `file://`.
pub(crate) fn open(address: &str) -> Result<(Box<dyn Read + Send>, Option<u64>), String> {
    if let Some(path) = address.strip_prefix("file://") {
        if !cfg!(test) {
            return Err(crate::i18n::tf!("{address} isn't a web address."));
        }
        // A page's query ("?download=117:...") is only for the web; and on Windows `file:///C:/...` names `C:/...`.
        let path = path.split('?').next().unwrap_or(path);
        let path = if cfg!(windows) && path.starts_with('/') && path.as_bytes().get(2) == Some(&b':') { &path[1..] } else { path };
        let file = std::fs::File::open(path).map_err(|e| crate::i18n::tf!("{address} couldn't be read: {e}"))?;
        let size = file.metadata().ok().map(|m| m.len());
        return Ok((Box::new(file), size));
    }
    if !(address.starts_with("https://") || address.starts_with("http://")) {
        return Err(crate::i18n::tf!("{address} isn't a web address."));
    }
    if cfg!(test) {
        // The tests never go to the web: they fetch from files.
        return Err(format!("{address}: the tests never go to the web."));
    }
    let agent = format!("Limoniter/{}", env!("CARGO_PKG_VERSION"));
    // What's fetched is a file as it is (a zip, a gzipped dump): asked for as it is. Offered gzip, Atari Legend's server
    // sends its `.sql.gz` with Content-Encoding: gzip, and ureq then unpacks it on the way, so the gzip that was asked
    // for arrives as plain SQL.
    let response = ureq::get(address).header("User-Agent", agent.as_str()).header("Accept-Encoding", "identity").call().map_err(|e| crate::i18n::tf!("{address} couldn't be reached: {e}"))?;
    let size = response.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    Ok((Box::new(response.into_body().into_reader()), size))
}

/// Reads at most `most` bytes, refusing more, counting them into `progress` and stopping when it's asked to.
pub(crate) fn read_limited(mut reader: impl Read, most: u64, progress: &Progress) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if progress.stopping() {
            return Err(crate::i18n::tr("Stopped.").to_string());
        }
        let got = reader.read(&mut buffer).map_err(|e| crate::i18n::tf!("The download stopped: {e}"))?;
        if got == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buffer[..got]);
        progress.set_done(out.len() as u64);
        if out.len() as u64 > most {
            return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
        }
    }
}

/// Fetches an address into a file, by way of a `.part` file beside it, so a stopped fetch leaves nothing behind.
pub(crate) fn fetch_to_file(address: &str, target: &Path, most: u64, progress: &Progress) -> Result<(), String> {
    let (mut reader, size) = open(address)?;
    if size.is_some_and(|s| s > most) {
        return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
    }
    progress.begin(Stage::Fetching, size.unwrap_or(0));
    let partial = target.with_extension("part");
    let written = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&partial).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", partial.display()))?;
        let mut buffer = vec![0u8; 256 * 1024];
        let mut done = 0u64;
        loop {
            if progress.stopping() {
                return Err(crate::i18n::tr("Stopped.").to_string());
            }
            let got = reader.read(&mut buffer).map_err(|e| crate::i18n::tf!("The download stopped: {e}"))?;
            if got == 0 {
                break;
            }
            done += got as u64;
            if done > most {
                return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
            }
            file.write_all(&buffer[..got]).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", partial.display()))?;
            progress.set_done(done);
        }
        file.flush().map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", partial.display()))?;
        drop(file);
        std::fs::rename(&partial, target).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", target.display()))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// The newest dump on GitHub, from the commits that changed it.
pub fn newest_version(address: &str) -> Result<Version, String> {
    let (reader, _) = open(address)?;
    let bytes = read_limited(reader, MOST_ANSWER, &Progress::default())?;
    let answer: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| crate::i18n::tr("GitHub's answer about ZXDB wasn't what was expected.").to_string())?;
    let commit = &answer[0]["commit"];
    let committed = commit["committer"]["date"].as_str().or_else(|| commit["author"]["date"].as_str());
    let name = commit["message"].as_str().and_then(|m| m.lines().next()).unwrap_or("").trim().to_string();
    match committed {
        Some(date) => Ok(Version { committed: date.to_string(), name }),
        None => Err(crate::i18n::tr("GitHub's answer about ZXDB wasn't what was expected.").to_string()),
    }
}

// ---------- What's kept ----------

fn kept_path(folder: &Path) -> PathBuf {
    folder.join("zxdb.json")
}

/// What's kept about the dump here (nothing, before the first one).
pub fn kept(folder: &Path) -> Kept {
    std::fs::read(kept_path(folder)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn keep(folder: &Path, kept: &Kept) -> Result<(), String> {
    let text = serde_json::to_string_pretty(kept).unwrap_or_default();
    std::fs::write(kept_path(folder), text).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", kept_path(folder).display()))
}

/// Whether it's time to ask the web about a newer dump: there's a database here, and the web was last asked more
/// than a month ago.
pub fn check_due(folder: &Path, now: u64) -> bool {
    crate::zxdb::database_path(folder).is_file() && now.saturating_sub(kept(folder).checked) >= CHECK_EVERY
}

/// Asks the web, when it's due, whether there's a newer dump than the one here: the newer one, if so. Not due, it
/// answers None without asking. The asking is remembered either way, so it's at most once a month.
pub fn check_for_update(folder: &Path, address: &str, now: u64) -> Result<Option<Version>, String> {
    if !check_due(folder, now) {
        return Ok(None);
    }
    let mut kept = kept(folder);
    kept.checked = now;
    let newest = newest_version(address);
    keep(folder, &kept)?;
    let newest = newest?;
    // GitHub's dates are all in the same form (2026-12-12T04:48:21Z), so they compare as text.
    let newer = kept.committed.as_deref().is_none_or(|here| newest.committed.as_str() > here);
    Ok(newer.then_some(newest))
}

// ---------- Fetching and putting in place ----------

/// Fetches the dump and converts it into a temporary database in `folder`, ready for `install`. `commits` (GitHub's
/// list of the dump's commits) gives its version and date; without it, or if it can't be reached, the zip's own date
/// is kept. The zip is removed once it's converted.
pub fn fetch_and_convert(folder: &Path, dump: &str, commits: Option<&str>, progress: &Progress) -> Result<(PathBuf, Kept), String> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The ZXDB folder couldn't be made: {e}"))?;
    let version = commits.and_then(|address| newest_version(address).ok());
    let zip = folder.join("ZXDB_mysql.sql.zip");
    fetch_to_file(dump, &zip, MOST_ZIP, progress)?;
    let temp = folder.join("zxdb.sqlite.new");
    let made = zip_date(&zip);
    let kept = Kept { version: version.as_ref().map(|v| v.name.clone()), committed: version.map(|v| v.committed), made, checked: now() };
    let converted = convert_zip(&zip, &temp, &kept, progress);
    let _ = std::fs::remove_file(&zip);
    if let Err(e) = converted {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok((temp, kept))
}

/// Puts a converted database in place of the one here (which must not be open: on Windows a file that's open can't
/// be replaced), and keeps what's known about it.
pub fn install(temp: &Path, folder: &Path, kept: &Kept) -> Result<(), String> {
    let target = crate::zxdb::database_path(folder);
    let mut tries = 0;
    loop {
        match std::fs::rename(temp, &target) {
            Ok(()) => break,
            // Windows may still be letting go of the old file for a moment.
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => {
                let _ = std::fs::remove_file(temp);
                return Err(crate::i18n::tf!("The new ZXDB couldn't be put in place of the old one: {e}"));
            }
        }
    }
    keep(folder, kept)
}

// ---------- Unzipping as it's read ----------

/// The date and time of the first file in a zip, from its local header ("2026-12-12 01:37").
fn zip_date(zip: &Path) -> Option<String> {
    let mut header = [0u8; 30];
    std::fs::File::open(zip).ok()?.read_exact(&mut header).ok()?;
    if &header[..4] != b"PK\x03\x04" {
        return None;
    }
    let (time, date) = (u16::from_le_bytes([header[10], header[11]]), u16::from_le_bytes([header[12], header[13]]));
    Some(format!("{}-{:02}-{:02} {:02}:{:02}", 1980 + (date >> 9), (date >> 5) & 0xF, date & 0x1F, time >> 11, (time >> 5) & 0x3F))
}

/// A zip's first file, unpacked as it's read: from its local header on, a deflated stream ends by itself, so the
/// sizes (which may only be in a descriptor after it) aren't needed.
fn first_file_in_zip<'a>(mut zip: impl Read + 'a) -> Result<Box<dyn Read + 'a>, String> {
    let bad = || crate::i18n::tr("The ZXDB zip isn't what was expected.").to_string();
    let mut header = [0u8; 30];
    zip.read_exact(&mut header).map_err(|_| bad())?;
    if &header[..4] != b"PK\x03\x04" {
        return Err(bad());
    }
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let skip = u64::from(word(26)) + u64::from(word(28));
    std::io::copy(&mut (&mut zip).take(skip), &mut std::io::sink()).map_err(|_| bad())?;
    match word(8) {
        0 => {
            let size = u32::from_le_bytes([header[22], header[23], header[24], header[25]]);
            Ok(Box::new(zip.take(u64::from(size))))
        }
        8 => Ok(Box::new(Inflate::new(zip))),
        _ => Err(bad()),
    }
}

/// A gzip file's contents, unpacked as it's read: its header skipped (and its name, comment and extra fields), then
/// the deflated stream, which ends by itself.
pub(crate) fn gunzip<'a>(mut gz: impl Read + 'a) -> Result<Box<dyn Read + 'a>, String> {
    let bad = || crate::i18n::tr("That isn't a gzip file.").to_string();
    let mut header = [0u8; 10];
    gz.read_exact(&mut header).map_err(|_| bad())?;
    if header[..3] != [0x1f, 0x8b, 8] {
        return Err(bad());
    }
    let flags = header[3];
    let mut byte = [0u8; 1];
    let mut skip_to_zero = |gz: &mut dyn Read| -> Result<(), String> {
        loop {
            gz.read_exact(&mut byte).map_err(|_| bad())?;
            if byte[0] == 0 {
                return Ok(());
            }
        }
    };
    if flags & 4 != 0 {
        let mut length = [0u8; 2];
        gz.read_exact(&mut length).map_err(|_| bad())?;
        std::io::copy(&mut (&mut gz).take(u64::from(u16::from_le_bytes(length))), &mut std::io::sink()).map_err(|_| bad())?;
    }
    if flags & 8 != 0 {
        skip_to_zero(&mut gz)?;
    }
    if flags & 16 != 0 {
        skip_to_zero(&mut gz)?;
    }
    if flags & 2 != 0 {
        let mut crc = [0u8; 2];
        gz.read_exact(&mut crc).map_err(|_| bad())?;
    }
    Ok(Box::new(Inflate::new(gz)))
}

/// A deflated stream unpacked as it's read.
struct Inflate<R: Read> {
    input: R,
    state: Box<miniz_oxide::inflate::stream::InflateState>,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
    eof: bool,
    finished: bool,
}

impl<R: Read> Inflate<R> {
    fn new(input: R) -> Self {
        Inflate { input, state: miniz_oxide::inflate::stream::InflateState::new_boxed(miniz_oxide::DataFormat::Raw), buffer: vec![0; 256 * 1024], at: 0, end: 0, eof: false, finished: false }
    }
}

impl<R: Read> Read for Inflate<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        use miniz_oxide::{MZError, MZFlush, MZStatus};
        if self.finished || out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.at == self.end && !self.eof {
                self.end = self.input.read(&mut self.buffer)?;
                self.at = 0;
                self.eof = self.end == 0;
            }
            let flush = if self.eof { MZFlush::Finish } else { MZFlush::None };
            let result = miniz_oxide::inflate::stream::inflate(&mut self.state, &self.buffer[self.at..self.end], out, flush);
            self.at += result.bytes_consumed;
            match result.status {
                Ok(MZStatus::StreamEnd) => {
                    self.finished = true;
                    return Ok(result.bytes_written);
                }
                _ if result.bytes_written > 0 => return Ok(result.bytes_written),
                Ok(_) | Err(MZError::Buf) if !self.eof || result.bytes_consumed > 0 => continue,
                _ => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, crate::i18n::tr("The compressed file is damaged.").to_string())),
            }
        }
    }
}

/// Counts what's read through it into `progress`.
pub(crate) struct Counted<'a, R: Read> {
    pub(crate) input: R,
    pub(crate) progress: &'a Progress,
    pub(crate) done: u64,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let got = self.input.read(out)?;
        self.done += got as u64;
        self.progress.set_done(self.done);
        Ok(got)
    }
}

/// Converts the zipped dump into a database at `target` (replacing anything there).
pub fn convert_zip(zip: &Path, target: &Path, kept: &Kept, progress: &Progress) -> Result<Converted, String> {
    let file = std::fs::File::open(zip).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", zip.display()))?;
    let size = file.metadata().map_or(0, |m| m.len());
    progress.begin(Stage::Converting, size);
    // Counting the zip's bytes, as they're what the size is known of.
    let counted = Counted { input: std::io::BufReader::new(file), progress, done: 0 };
    let dump = first_file_in_zip(counted)?;
    convert_zxdb(dump, target, kept, progress)
}

/// Converts the dump (unzipped) into a database at `target` (replacing anything there).
pub fn convert(dump: impl Read, target: &Path, kept: &Kept, progress: &Progress) -> Result<Converted, String> {
    progress.begin(Stage::Converting, 0);
    let counted = Counted { input: dump, progress, done: 0 };
    convert_zxdb(counted, target, kept, progress)
}

// ---------- Reading the dump ----------

/// The dump's bytes, read a buffer at a time.
struct Bytes<R: Read> {
    input: R,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
}

fn read_problem(e: std::io::Error) -> String {
    crate::i18n::tf!("The dump couldn't be read: {e}")
}

fn unexpected(what: &str) -> String {
    crate::i18n::tf!("The dump isn't as expected: {what}")
}

impl<R: Read> Bytes<R> {
    fn new(input: R) -> Self {
        Bytes { input, buffer: vec![0; 256 * 1024], at: 0, end: 0 }
    }

    /// Makes sure there's a byte to look at; false at the end.
    fn fill(&mut self) -> Result<bool, String> {
        if self.at < self.end {
            return Ok(true);
        }
        loop {
            match self.input.read(&mut self.buffer) {
                Ok(got) => {
                    self.at = 0;
                    self.end = got;
                    return Ok(got > 0);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(read_problem(e)),
            }
        }
    }

    fn peek(&mut self) -> Result<Option<u8>, String> {
        Ok(if self.fill()? { Some(self.buffer[self.at]) } else { None })
    }

    fn next(&mut self) -> Result<Option<u8>, String> {
        let byte = self.peek()?;
        if byte.is_some() {
            self.at += 1;
        }
        Ok(byte)
    }

    /// Skips spaces, empty statements and comments (`-- …`, `# …` and `/* … */`, which is also where MySQL keeps
    /// the settings it only runs on versions that know them, `/*!40101 … */`). False at the end.
    fn skip_to_statement(&mut self) -> Result<bool, String> {
        loop {
            match self.peek()? {
                None => return Ok(false),
                Some(b' ' | b'\t' | b'\r' | b'\n' | b';') => self.at += 1,
                Some(b'#') => self.skip_line()?,
                Some(b'-') => {
                    self.at += 1;
                    if self.next()? != Some(b'-') {
                        return Err(unexpected("-"));
                    }
                    self.skip_line()?;
                }
                Some(b'/') => {
                    self.at += 1;
                    if self.next()? != Some(b'*') {
                        return Err(unexpected("/"));
                    }
                    loop {
                        match self.next()? {
                            None => return Ok(false),
                            Some(b'*') if self.peek()? == Some(b'/') => {
                                self.at += 1;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                Some(_) => return Ok(true),
            }
        }
    }

    fn skip_line(&mut self) -> Result<(), String> {
        while let Some(byte) = self.next()? {
            if byte == b'\n' {
                break;
            }
        }
        Ok(())
    }

    fn skip_spaces(&mut self) -> Result<(), String> {
        while let Some(b' ' | b'\t' | b'\r' | b'\n') = self.peek()? {
            self.at += 1;
        }
        Ok(())
    }

    /// The statement's first word, in capitals.
    fn word(&mut self) -> Result<String, String> {
        let mut word = String::new();
        while let Some(byte) = self.peek()? {
            if !byte.is_ascii_alphabetic() {
                break;
            }
            word.push(byte.to_ascii_uppercase() as char);
            self.at += 1;
        }
        Ok(word)
    }

    /// The rest of a statement, up to its `;` (left out), past anything quoted.
    fn rest_of_statement(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        let mut quote = None;
        while let Some(byte) = self.next()? {
            match (quote, byte) {
                (None, b';') => return Ok(()),
                (None, b'\'' | b'"' | b'`') => quote = Some(byte),
                (Some(q), b'\\') if q != b'`' => {
                    out.push(byte);
                    if let Some(escaped) = self.next()? {
                        out.push(escaped);
                    }
                    continue;
                }
                (Some(q), _) if byte == q => quote = None,
                _ => {}
            }
            out.push(byte);
        }
        Ok(())
    }

    /// An INSERT's words up to and including VALUES: the table's name and the columns, when it lists them.
    fn insert_header(&mut self) -> Result<String, String> {
        let mut header = Vec::new();
        let mut quoted = false;
        while let Some(byte) = self.next()? {
            header.push(byte);
            if byte == b'`' {
                quoted = !quoted;
            } else if !quoted && header.len() >= 6 && header[header.len() - 6..].eq_ignore_ascii_case(b"VALUES") {
                return Ok(String::from_utf8_lossy(&header[..header.len() - 6]).into_owned());
            }
            if header.len() > 1 << 20 {
                break;
            }
        }
        Err(unexpected("INSERT"))
    }

    /// A quoted string's text, the opening quote already read: MySQL's escapes (`\'`, `\\`, `\n`...) and a doubled
    /// quote undone.
    fn string(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        loop {
            if !self.fill()? {
                return Err(unexpected("'"));
            }
            let run = &self.buffer[self.at..self.end];
            let Some(found) = memchr::memchr2(b'\\', b'\'', run) else {
                out.extend_from_slice(run);
                self.at = self.end;
                continue;
            };
            out.extend_from_slice(&run[..found]);
            let special = run[found];
            self.at += found + 1;
            if special == b'\\' {
                match self.next()?.ok_or_else(|| unexpected("\\"))? {
                    b'0' => out.push(0),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'Z' => out.push(26),
                    // MySQL keeps the backslash before these two, which only mean something in LIKE's patterns.
                    escaped @ (b'%' | b'_') => out.extend_from_slice(&[b'\\', escaped]),
                    other => out.push(other),
                }
            } else if self.peek()? == Some(b'\'') {
                self.at += 1;
                out.push(b'\'');
            } else {
                return Ok(());
            }
        }
    }

    /// One value in a row: NULL, a number or a string.
    fn value(&mut self, text: &mut Vec<u8>) -> Result<Value, String> {
        self.skip_spaces()?;
        text.clear();
        if self.peek()? == Some(b'\'') {
            self.at += 1;
            self.string(text)?;
            return Ok(Value::Text(match String::from_utf8(std::mem::take(text)) {
                Ok(s) => s,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            }));
        }
        while let Some(byte) = self.peek()? {
            if matches!(byte, b',' | b')' | b' ' | b'\t' | b'\r' | b'\n') {
                break;
            }
            text.push(byte);
            self.at += 1;
        }
        let token = std::str::from_utf8(text).map_err(|_| unexpected("?"))?;
        Ok(if token.eq_ignore_ascii_case("NULL") {
            Value::Null
        } else if let Ok(number) = token.parse::<i64>() {
            Value::Integer(number)
        } else if let Ok(number) = token.parse::<f64>() {
            Value::Real(number)
        } else if token.eq_ignore_ascii_case("TRUE") {
            Value::Integer(1)
        } else if token.eq_ignore_ascii_case("FALSE") {
            Value::Integer(0)
        } else if token.is_empty() {
            return Err(unexpected("a value"));
        } else {
            Value::Text(token.to_string())
        })
    }
}

// ---------- Tables ----------

/// A table as the dump makes it: its columns, their SQLite types, and its primary key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Table {
    name: String,
    columns: Vec<(String, &'static str)>,
    key: Vec<String>,
}

/// The names in backticks, in order.
fn quoted_names(text: &str) -> Vec<String> {
    text.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// A name for SQLite, in double quotes.
fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// MySQL's column types as SQLite's: whole numbers, other numbers, bytes and (everything else) text.
fn sqlite_type(mysql: &str) -> &'static str {
    let mysql = mysql.to_ascii_lowercase();
    if mysql.contains("int") || mysql == "bit" || mysql == "bool" || mysql == "boolean" || mysql == "year" {
        "INTEGER"
    } else if ["decimal", "numeric", "float", "double", "real"].iter().any(|t| mysql.starts_with(t)) {
        "REAL"
    } else if mysql.contains("blob") || mysql.contains("binary") {
        "BLOB"
    } else {
        "TEXT"
    }
}

/// Splits a CREATE TABLE's body at its top-level commas, past anything quoted or in brackets.
fn split_items(body: &str) -> Vec<String> {
    let (mut items, mut current, mut depth, mut quote) = (Vec::new(), String::new(), 0i32, None::<char>);
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), '\\') if q != '`' => {
                current.push(c);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
                continue;
            }
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"' | '`') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                items.push(std::mem::take(&mut current).trim().to_string());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() {
        items.push(current.trim().to_string());
    }
    items
}

/// A CREATE statement (the words after CREATE): the table it makes, or None for anything else (a database, a view).
fn parse_create(text: &str) -> Option<Table> {
    let trimmed = text.trim_start();
    if !trimmed.get(..5).is_some_and(|w| w.eq_ignore_ascii_case("TABLE")) {
        return None;
    }
    let open = trimmed.find('(')?;
    let name = quoted_names(&trimmed[..open]).into_iter().next().or_else(|| trimmed[..open].split_whitespace().last().map(str::to_string))?;
    let close = trimmed.rfind(')')?;
    let mut table = Table { name, columns: Vec::new(), key: Vec::new() };
    for item in split_items(&trimmed[open + 1..close]) {
        if let Some(rest) = item.strip_prefix('`') {
            let Some((column, after)) = rest.split_once('`') else { continue };
            let kind: String = after.trim_start().chars().take_while(char::is_ascii_alphanumeric).collect();
            table.columns.push((column.to_string(), sqlite_type(&kind)));
        } else if item.get(..11).is_some_and(|w| w.eq_ignore_ascii_case("PRIMARY KEY")) {
            table.key = quoted_names(&item);
        }
    }
    (!table.columns.is_empty()).then_some(table)
}

impl Table {
    /// Whether its key is one whole-number column, which SQLite then keeps as the row's own number.
    fn integer_key(&self) -> Option<&str> {
        match self.key.as_slice() {
            [only] if self.columns.iter().any(|(c, t)| c == only && *t == "INTEGER") => Some(only),
            _ => None,
        }
    }

    fn create_sql(&self) -> String {
        let integer_key = self.integer_key();
        let mut parts: Vec<String> = self.columns.iter().map(|(c, t)| if Some(c.as_str()) == integer_key { format!("{} INTEGER PRIMARY KEY", ident(c)) } else { format!("{} {t}", ident(c)) }).collect();
        if integer_key.is_none() && !self.key.is_empty() {
            parts.push(format!("PRIMARY KEY ({})", self.key.iter().map(|k| ident(k)).collect::<Vec<_>>().join(", ")));
        }
        format!("CREATE TABLE {} ({})", ident(&self.name), parts.join(", "))
    }

    /// The indexes for joins: one on each `*_id` column that points at things (entries, labels, issues,
    /// magazines...), except where the primary key starts with it already. Not on those that point at a short list
    /// of kinds (`*type_id`, languages, countries, currencies, awards), which are looked up the other way and only
    /// make the database bigger.
    fn index_sql(&self) -> Vec<String> {
        let points_at_things = |column: &str| {
            let column = column.to_ascii_lowercase();
            column.ends_with("_id") && !column.ends_with("type_id") && !["language_id", "country_id", "country2_id", "currency_id", "award_id", "category_id"].contains(&column.as_str())
        };
        self.columns
            .iter()
            .map(|(c, _)| c)
            .filter(|c| points_at_things(c) && self.key.first() != Some(c))
            .map(|c| format!("CREATE INDEX {} ON {} ({})", ident(&format!("ix_{}_{c}", self.name)), ident(&self.name), ident(c)))
            .collect()
    }
}

// ---------- Converting ----------

/// What differs between one MariaDB dump and another: the converter below is shared by every catalogue that is
/// fetched as a dump (ZXDB, Atari Legend).
pub(crate) struct Profile<'a> {
    /// A table the dump must have, or it isn't the dump wanted.
    pub required: &'a str,
    /// Whether a table is kept; the others (people's e-mail addresses, password tokens, comments...) are read past
    /// and never stored.
    pub keep: &'a dyn Fn(&str) -> bool,
    /// Adds the source's own tables once the dump's are in (searching, names...); says whether searching uses FTS5.
    pub finish: &'a dyn Fn(&rusqlite::Connection, &HashMap<String, Table>, &Converted) -> rusqlite::Result<bool>,
}

/// ZXDB's dump into a database, with ZXDB's own tables added.
fn convert_zxdb(dump: impl Read, target: &Path, kept: &Kept, progress: &Progress) -> Result<Converted, String> {
    let finish = |db: &rusqlite::Connection, tables: &HashMap<String, Table>, converted: &Converted| add_own_tables(db, tables, kept, converted);
    convert_stream(dump, target, progress, &Profile { required: "entries", keep: &|_| true, finish: &finish })
}

/// Reads the dump statement by statement into a new database at `target`.
pub(crate) fn convert_stream(dump: impl Read, target: &Path, progress: &Progress, profile: &Profile) -> Result<Converted, String> {
    let _ = std::fs::remove_file(target);
    let fail = |e: rusqlite::Error| crate::i18n::tf!("The database couldn't be written: {e}");
    let result = (|| -> Result<Converted, String> {
        let db = rusqlite::Connection::open(target).map_err(fail)?;
        // Nothing needs to survive a crash part way: the file is thrown away and made again.
        db.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA cache_size = -32000; BEGIN;").map_err(fail)?;
        let mut converted = Converted::default();
        let mut tables: HashMap<String, Table> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut bytes = Bytes::new(dump);
        let mut statement = Vec::new();
        let mut text = Vec::new();
        let mut row: Vec<Value> = Vec::new();
        while bytes.skip_to_statement()? {
            let word = bytes.word()?;
            match word.as_str() {
                "INSERT" | "REPLACE" => {
                    let header = bytes.insert_header()?;
                    let names = quoted_names(&header);
                    let table_name = names.first().cloned().ok_or_else(|| unexpected("INSERT"))?;
                    if !(profile.keep)(&table_name) {
                        statement.clear();
                        bytes.rest_of_statement(&mut statement)?;
                        statement.clear();
                        continue;
                    }
                    let table = tables.get(&table_name).ok_or_else(|| unexpected(&table_name))?;
                    let columns: Vec<String> = if names.len() > 1 { names[1..].to_vec() } else { table.columns.iter().map(|(c, _)| c.clone()).collect() };
                    let sql = format!("INSERT OR IGNORE INTO {} ({}) VALUES ({})", ident(&table_name), columns.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", "), vec!["?"; columns.len()].join(", "));
                    let mut insert = db.prepare_cached(&sql).map_err(fail)?;
                    loop {
                        bytes.skip_spaces()?;
                        match bytes.next()? {
                            Some(b'(') => {}
                            Some(b',') => continue,
                            Some(b';') | None => break,
                            Some(other) => return Err(unexpected(&(other as char).to_string())),
                        }
                        row.clear();
                        loop {
                            row.push(bytes.value(&mut text)?);
                            bytes.skip_spaces()?;
                            match bytes.next()? {
                                Some(b',') => {}
                                Some(b')') => break,
                                _ => return Err(unexpected(&table_name)),
                            }
                        }
                        if row.len() != columns.len() {
                            return Err(unexpected(&table_name));
                        }
                        let changed = insert.execute(rusqlite::params_from_iter(row.iter())).map_err(fail)?;
                        converted.rows += 1;
                        converted.skipped += 1 - changed as u64;
                        if converted.rows.is_multiple_of(4096) && progress.stopping() {
                            return Err(crate::i18n::tr("Stopped.").to_string());
                        }
                    }
                }
                "CREATE" => {
                    statement.clear();
                    bytes.rest_of_statement(&mut statement)?;
                    if let Some(table) = parse_create(&String::from_utf8_lossy(&statement))
                        && (profile.keep)(&table.name)
                        && !tables.contains_key(&table.name)
                    {
                        db.execute(&table.create_sql(), []).map_err(fail)?;
                        order.push(table.name.clone());
                        tables.insert(table.name.clone(), table);
                    }
                }
                _ => {
                    // USE, SET, DROP, LOCK and the like: nothing to keep.
                    statement.clear();
                    bytes.rest_of_statement(&mut statement)?;
                }
            }
        }
        if !tables.contains_key(profile.required) {
            return Err(unexpected(profile.required));
        }
        progress.begin(Stage::Indexing, 0);
        for name in &order {
            for sql in tables[name].index_sql() {
                db.execute(&sql, []).map_err(fail)?;
            }
        }
        converted.tables = order.len();
        converted.fts = (profile.finish)(&db, &tables, &converted).map_err(fail)?;
        db.execute_batch("COMMIT; ANALYZE;").map_err(fail)?;
        Ok(converted)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(target);
    }
    result
}

/// Whether SQLite here has FTS5 (the one built into Limoniter has; the plain table is there in case one doesn't).
/// The tests can pretend it hasn't.
pub(crate) fn has_fts5(db: &rusqlite::Connection) -> bool {
    #[cfg(test)]
    if NO_FTS.with(std::cell::Cell::get) {
        return false;
    }
    db.execute_batch("CREATE VIRTUAL TABLE temp.lim_probe USING fts5(x); DROP TABLE temp.lim_probe;").is_ok()
}

#[cfg(test)]
thread_local! {
    /// Set by a test to convert as if SQLite hadn't FTS5.
    pub(crate) static NO_FTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Limoniter's own tables: what's known about the conversion, the search index, and the names files are recognised
/// by. Whether the search index is FTS5's.
fn add_own_tables(db: &rusqlite::Connection, tables: &HashMap<String, Table>, kept: &Kept, converted: &Converted) -> rusqlite::Result<bool> {
    let has = |name: &str| tables.contains_key(name);
    let fts = has_fts5(db);
    db.execute_batch(
        "CREATE TABLE lim_meta (key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE lim_titles (key TEXT NOT NULL, entry_id INTEGER NOT NULL);
         CREATE TABLE lim_names (name TEXT NOT NULL, download_id INTEGER NOT NULL);",
    )?;
    if fts {
        db.execute_batch("CREATE VIRTUAL TABLE lim_search USING fts5(text, kind UNINDEXED, ref UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');")?;
    } else {
        db.execute_batch("CREATE TABLE lim_search (text TEXT NOT NULL, kind TEXT NOT NULL, ref INTEGER NOT NULL, words TEXT NOT NULL);")?;
    }
    // What's searched: (the table, its kind in the index, the number it's known by, its text).
    let mut sources = vec![("entries", "e", "id", "title")];
    for (table, kind, number, text) in [("aliases", "a", "entry_id", "title"), ("labels", "l", "id", "name"), ("magazines", "m", "id", "name")] {
        if has(table) {
            sources.push((table, kind, number, text));
        }
    }
    {
        let mut add_search = db.prepare(if fts { "INSERT INTO lim_search (text, kind, ref) VALUES (?1, ?2, ?3)" } else { "INSERT INTO lim_search (text, kind, ref, words) VALUES (?1, ?2, ?3, ?4)" })?;
        let mut add_title = db.prepare("INSERT INTO lim_titles (key, entry_id) VALUES (?1, ?2)")?;
        for (table, kind, number, column) in sources {
            let mut rows = db.prepare(&format!("SELECT {}, {} FROM {}", ident(number), ident(column), ident(table)))?;
            let found: Vec<(i64, String)> = rows.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get::<_, Option<String>>(1)?.unwrap_or_default())))?.collect::<Result<_, _>>()?;
            for (id, text) in found {
                if fts {
                    add_search.execute(rusqlite::params![text, kind, id])?;
                } else {
                    add_search.execute(rusqlite::params![text, kind, id, format!(" {} ", crate::zxdb::words(&text).join(" "))])?;
                }
                if matches!(kind, "e" | "a") {
                    add_title.execute(rusqlite::params![crate::zxdb::title_key(&text), id])?;
                }
            }
        }
    }
    if has("downloads") {
        let mut add_name = db.prepare("INSERT INTO lim_names (name, download_id) VALUES (?1, ?2)")?;
        let mut rows = db.prepare("SELECT id, file_link FROM downloads")?;
        let found: Vec<(i64, String)> = rows.query_map([], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?.collect::<Result<_, _>>()?;
        for (id, link) in found {
            let name = crate::zxdb::file_name_key(link.rsplit('/').next().unwrap_or(""));
            if !name.is_empty() {
                add_name.execute(rusqlite::params![name, id])?;
            }
        }
        db.execute_batch("CREATE INDEX lim_downloads_md5 ON downloads (file_md5) WHERE file_md5 IS NOT NULL;")?;
    }
    db.execute_batch("CREATE INDEX lim_titles_key ON lim_titles (key); CREATE INDEX lim_names_name ON lim_names (name);")?;
    let meta = [
        ("format", Some(FORMAT.to_string())),
        ("search", Some(if fts { "fts5" } else { "plain" }.to_string())),
        ("version", kept.version.clone()),
        ("committed", kept.committed.clone()),
        ("made", kept.made.clone()),
        ("converted", Some(now().to_string())),
        ("rows", Some(converted.rows.to_string())),
        ("skipped", Some(converted.skipped.to_string())),
    ];
    for (key, value) in meta {
        db.execute("INSERT INTO lim_meta (key, value) VALUES (?1, ?2)", rusqlite::params![key, value])?;
    }
    Ok(fts)
}

#[cfg(test)]
#[path = "zxdb_import_tests.rs"]
mod tests;
