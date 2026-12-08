//! The HVSC Songlengths database (`Songlengths.md5`): how long each song of each tune plays, found by the md5 of
//! the tune. The person chooses the file once; Limoniter keeps where it is beside its settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

type Db = HashMap<String, Vec<f64>>;

static DB: Mutex<Option<(PathBuf, Arc<Db>)>> = Mutex::new(None);

/// A time as the database writes it: `3:25`, `3:25.123`, with a trailing `(G)` or the like.
fn parse_time(text: &str) -> Option<f64> {
    let text = text.split('(').next()?.trim();
    let (minutes, seconds) = text.split_once(':')?;
    Some(minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?)
}

/// Reads the database's text: lines of `md5=time time ...`, with comments (`;`) and a `[Database]` heading.
pub fn parse(text: &str) -> Db {
    let mut db = Db::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('[') {
            continue;
        }
        if let Some((key, times)) = line.split_once('=')
            && key.len() == 32
            && key.bytes().all(|b| b.is_ascii_hexdigit())
        {
            db.insert(key.to_ascii_lowercase(), times.split_whitespace().filter_map(parse_time).collect());
        }
    }
    db
}

/// Chooses the database to use: its file, or none.
pub fn choose(path: Option<&Path>) -> Result<usize, String> {
    let mut guard = DB.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(path) = path else {
        *guard = None;
        return Ok(0);
    };
    let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The file couldn't be read ({e})."))?;
    let db = parse(&String::from_utf8_lossy(&bytes));
    if db.is_empty() {
        return Err(crate::i18n::tr("That file has no song lengths in it (Songlengths.md5 has lines of a 32-digit md5, =, and times).").into());
    }
    let n = db.len();
    *guard = Some((path.to_path_buf(), Arc::new(db)));
    Ok(n)
}

/// The file chosen now.
pub fn chosen() -> Option<PathBuf> {
    DB.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(p, _)| p.clone())
}

/// Loads the database whose path is kept in a small file, if none is chosen yet.
pub fn load_kept(kept: &Path) {
    if chosen().is_some() {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(kept) {
        let path = PathBuf::from(text.trim());
        if path.is_file() {
            let _ = choose(Some(&path));
        }
    }
}

/// Keeps the choice in a small file (or forgets it).
pub fn keep(kept: &Path, path: Option<&Path>) {
    match path {
        Some(p) => {
            let _ = std::fs::write(kept, p.to_string_lossy().as_bytes());
        }
        None => {
            let _ = std::fs::remove_file(kept);
        }
    }
}

/// How long a song (from 0) plays, by any of the md5s the tune could be known by.
pub fn lookup(md5s: &[String], song: usize) -> Option<f64> {
    let guard = DB.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, db) = guard.as_ref()?;
    md5s.iter().find_map(|m| db.get(m)).and_then(|times| times.get(song)).copied()
}
