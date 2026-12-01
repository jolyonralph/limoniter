//! Tracker modules from Modland, an archive anyone can read without an account or a key: its `allmods.zip` lists every
//! module as a size and a path (`Format/Author/Title.ext`), which is fetched when the person asks, kept in Limoniter's
//! folder, and searched here. A module is only fetched when one is asked for, kept under a safe name in Limoniter's own
//! `modules` folder, and only if it's a kind Limoniter plays. Modules are the work of their authors.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The archive's name and home page, shown beside everything from it.
pub const ARCHIVE_NAME: &str = "Modland";
pub const ARCHIVE_SITE: &str = "https://modland.com/";

/// The zip that lists every file, and the folder the files themselves are in.
pub const INDEX_URL: &str = "https://ftp.modland.com/allmods.zip";
pub const FILE_BASE: &str = "https://ftp.modland.com/pub/modules/";

/// The most a module may be, the most the zip may be, and the most its list may be once unpacked, in bytes.
pub const MOST_MODULE: u64 = 16 << 20;
const MOST_ZIP: u64 = 32 << 20;
const MOST_LIST: usize = 160 << 20;

/// How long a kept list is used before a fresh one is asked for, in seconds.
const FRESH_FOR: u64 = 7 * 24 * 3600;

/// How many matches a search shows.
pub const MOST_RESULTS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Where it is in the archive, `Format/Author/Title.ext`.
    pub path: String,
    pub bytes: u64,
    /// Lower case, for searching.
    lower: String,
}

impl Entry {
    /// The tracker it was made in: Protracker, Fasttracker 2...
    pub fn format(&self) -> &str {
        self.path.split('/').next().unwrap_or("")
    }

    /// The author's folder, when the path has one.
    pub fn author(&self) -> &str {
        let mut parts = self.path.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(_), Some(author), Some(_)) => author,
            _ => "",
        }
    }

    /// The file's name, as the archive has it.
    pub fn file(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("")
    }

    /// The name without its ending.
    pub fn title(&self) -> &str {
        let file = self.file();
        file.rsplit_once('.').map_or(file, |(t, _)| t)
    }
}

/// Reads the list: a size, a tab, a path on each line. Lines that aren't a module Limoniter plays, or whose path
/// could go out of a folder, are left out.
pub fn parse_index(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let (size, path) = line.split_once('\t')?;
            let path = path.trim_end_matches(['\r', '\n']);
            if !crate::theme_music::is_module(Path::new(path)) || path.split('/').any(|p| p.is_empty() || p == "." || p == "..") || path.contains(['\\', '\0']) {
                return None;
            }
            Some(Entry { bytes: size.trim().parse().ok()?, lower: path.to_lowercase(), path: path.to_string() })
        })
        .collect()
}

/// The entries whose path has every word typed (in any case): the author, the title, or the tracker. At most
/// `MOST_RESULTS`, by place in the list.
pub fn search(entries: &[Entry], typed: &str) -> Vec<usize> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    entries.iter().enumerate().filter(|(_, e)| words.iter().all(|w| e.lower.contains(w.as_str()))).map(|(i, _)| i).take(MOST_RESULTS).collect()
}

/// The name a module is saved under: the author and the title, with anything that isn't a letter, a digit, a space or
/// one of `-_.()` made an underscore, and the ending kept. Never empty, never a path.
pub fn saved_name(entry: &Entry) -> String {
    let (author, title) = (entry.author(), entry.title());
    let ending = entry.file().rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    let clean = |s: &str| -> String { s.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '_' }).collect::<String>().trim_matches([' ', '.']).to_string() };
    let stem = if author.is_empty() { clean(title) } else { format!("{} - {}", clean(author), clean(title)) };
    let stem: String = stem.chars().take(100).collect();
    let stem = if stem.trim().is_empty() { "module".to_string() } else { stem };
    format!("{stem}.{ending}")
}

/// The address of a module: its path with the characters a web address needs escaped.
pub fn url_of(entry: &Entry) -> String {
    let mut out = String::from(FILE_BASE);
    for (i, part) in entry.path.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        for b in part.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                out.push(b as char);
            } else {
                out += &format!("%{b:02X}");
            }
        }
    }
    out
}

/// Where the modules are kept: a `modules` folder beside the ambient tracks' `sounds`.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("LIMONITER_MODULES") {
        return Some(folder.into());
    }
    crate::ambient::folder().and_then(|sounds| sounds.parent().map(|p| p.join("modules")))
}

/// Where a module is (or will be) kept.
pub fn path_of(folder: &Path, entry: &Entry) -> PathBuf {
    folder.join(saved_name(entry))
}

/// Something to read from: a web address, or (for the tests) `file://`.
fn open(address: &str) -> Result<(Box<dyn Read + Send>, Option<u64>), String> {
    if let Some(path) = address.strip_prefix("file://") {
        let file = std::fs::File::open(path).map_err(|e| crate::i18n::tf!("{address} couldn't be read: {e}"))?;
        let size = file.metadata().ok().map(|m| m.len());
        return Ok((Box::new(file), size));
    }
    let agent = format!("Limoniter/{}", env!("CARGO_PKG_VERSION"));
    let response = ureq::get(address).header("User-Agent", agent.as_str()).call().map_err(|e| crate::i18n::tf!("{address} couldn't be reached: {e}"))?;
    let size = response.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    Ok((Box::new(response.into_body().into_reader()), size))
}

/// Reads at most `most` bytes, refusing more, and stopping when `stop` is set.
fn read_limited(mut reader: impl Read, most: u64, stop: &AtomicBool, done: &AtomicU64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(crate::i18n::tr("Stopped.").to_string());
        }
        let got = reader.read(&mut buffer).map_err(|e| crate::i18n::tf!("The download stopped: {e}"))?;
        if got == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buffer[..got]);
        done.store(out.len() as u64, Ordering::Relaxed);
        if out.len() as u64 > most {
            return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
        }
    }
}

/// The one file inside a zip, unpacked: stored or deflated, the first entry only.
pub fn unzip_first(zip: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || crate::i18n::tr("The list from the archive isn't what was expected.").to_string();
    if zip.len() < 30 || &zip[..4] != b"PK\x03\x04" {
        return Err(bad());
    }
    let word = |at: usize| u16::from_le_bytes([zip[at], zip[at + 1]]) as usize;
    let start = 30 + word(26) + word(28);
    let data = zip.get(start..).ok_or_else(bad)?;
    match word(8) {
        0 => {
            let size = u32::from_le_bytes([zip[18], zip[19], zip[20], zip[21]]) as usize;
            data.get(..size).map(<[u8]>::to_vec).ok_or_else(bad)
        }
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MOST_LIST).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

/// Where the kept copy of the list is.
fn cache_file(folder: &Path) -> PathBuf {
    folder.join("modland-index.txt")
}

/// The list kept from before, if there is one (however old).
pub fn cached(folder: &Path) -> Option<Vec<Entry>> {
    let text = std::fs::read_to_string(cache_file(folder)).ok()?;
    Some(parse_index(&text)).filter(|e| !e.is_empty())
}

fn is_fresh(folder: &Path) -> bool {
    std::fs::metadata(cache_file(folder)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() < FRESH_FOR)
}

/// The list: the kept copy if it's under a week old, else fetched from `address`, unpacked and kept. `done` counts
/// the bytes fetched.
pub fn fetch_index(address: &str, folder: &Path, done: &AtomicU64, stop: &AtomicBool) -> Result<Vec<Entry>, String> {
    if is_fresh(folder)
        && let Some(entries) = cached(folder)
    {
        return Ok(entries);
    }
    let (reader, _) = open(address)?;
    let zip = read_limited(reader, MOST_ZIP, stop, done)?;
    let text = unzip_first(&zip)?;
    let entries = parse_index(&String::from_utf8_lossy(&text));
    if entries.is_empty() {
        return Err(crate::i18n::tr("The list from the archive has no modules in it.").to_string());
    }
    // Only the modules Limoniter plays are kept, so that the copy is small.
    let kept: String = entries.iter().map(|e| format!("{}\t{}\n", e.bytes, e.path)).collect();
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The modules folder couldn't be made: {e}"))?;
    let _ = std::fs::write(cache_file(folder), kept);
    Ok(entries)
}

/// Downloads a module into a folder under its saved name. Refused if it isn't a kind Limoniter plays, is too big, or
/// is empty; `stop` set leaves nothing half-written. A module already there is kept as it is.
pub fn download(entry: &Entry, address: &str, folder: &Path, done: &AtomicU64, stop: &AtomicBool) -> Result<PathBuf, String> {
    let target = path_of(folder, entry);
    if !crate::theme_music::is_module(&target) {
        return Err(crate::i18n::tf!("{} isn't a kind of module Limoniter plays.", entry.file()));
    }
    if std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Ok(target);
    }
    if entry.bytes > MOST_MODULE {
        return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
    }
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The modules folder couldn't be made: {e}"))?;
    let (reader, size) = open(address)?;
    if size.is_some_and(|s| s > MOST_MODULE) {
        return Err(crate::i18n::tr("That's bigger than Limoniter will fetch.").to_string());
    }
    done.store(0, Ordering::Relaxed);
    let bytes = read_limited(reader, MOST_MODULE, stop, done)?;
    if bytes.is_empty() {
        return Err(crate::i18n::tf!("{} came back empty.", entry.file()));
    }
    let partial = folder.join(format!("{}.part", saved_name(entry)));
    let written = std::fs::File::create(&partial).and_then(|mut f| f.write_all(&bytes).and_then(|()| f.flush())).and_then(|()| std::fs::rename(&partial, &target));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(crate::i18n::tf!("{} couldn't be saved: {e}", entry.file()));
    }
    Ok(target)
}

#[cfg(test)]
#[path = "module_archive_tests.rs"]
mod tests;
