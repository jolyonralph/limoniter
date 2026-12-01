//! Limoniter's own ambient tracks: a list of them (a `sounds.json`) is fetched when asked for, and the tracks the
//! person ticks are downloaded into Limoniter's `sounds` folder, each checked against the SHA-256 the list gives, so
//! that a damaged or swapped file is refused. Nothing here runs until the person opens the box and asks.
//!
//! The list's format (version 1):
//! `{ "version": 1, "tracks": [ { "file", "url", "name", "style", "seconds", "bytes", "sha256", "licence", "credit" } ] }`

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Where the list is: beside the tracks, in the GitHub release repository for them.
pub const LIST_URL: &str = "https://raw.githubusercontent.com/jolyonralph/limoniter-music/main/sounds.json";

/// The most the list itself can be, in bytes.
const MOST_LIST: u64 = 2 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub file: String,
    pub url: String,
    pub name: String,
    pub style: String,
    pub seconds: u64,
    pub bytes: u64,
    pub sha256: String,
    pub licence: String,
    pub credit: String,
}

/// Reads the list. A track missing a file name, address or checksum, or whose file name would go outside the
/// folder, is left out.
pub fn parse_list(text: &str) -> Result<Vec<Track>, String> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(|_| crate::i18n::tr("The list of tracks isn't what was expected.").to_string())?;
    if json["version"].as_u64() != Some(1) {
        return Err(crate::i18n::tr("The list of tracks is from a newer Limoniter than this one.").into());
    }
    let words = |t: &serde_json::Value, key: &str| t[key].as_str().unwrap_or("").trim().to_string();
    let tracks = json["tracks"]
        .as_array()
        .ok_or(crate::i18n::tr("The list of tracks is empty."))?
        .iter()
        .map(|t| Track { file: words(t, "file"), url: words(t, "url"), name: words(t, "name"), style: words(t, "style"), seconds: t["seconds"].as_u64().unwrap_or(0), bytes: t["bytes"].as_u64().unwrap_or(0), sha256: words(t, "sha256").to_ascii_lowercase(), licence: words(t, "licence"), credit: words(t, "credit") })
        .filter(|t| safe_file_name(&t.file) && !t.url.is_empty() && t.sha256.len() == 64 && t.sha256.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|mut t| {
            if t.name.is_empty() {
                t.name = t.file.clone();
            }
            t
        })
        .collect();
    Ok(tracks)
}

/// A file name that stays in the folder it's put in.
pub fn safe_file_name(file: &str) -> bool {
    !file.is_empty() && file != "." && file != ".." && !file.contains(['/', '\\', ':', '\0']) && crate::theme_music::is_music_file(Path::new(file))
}

/// The tracks' styles in the order the list first gives them, each with the tracks (by place in the list) in it.
pub fn by_style(tracks: &[Track]) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, track) in tracks.iter().enumerate() {
        match groups.iter_mut().find(|(style, _)| *style == track.style) {
            Some((_, members)) => members.push(i),
            None => groups.push((track.style.clone(), vec![i])),
        }
    }
    groups
}

/// Where the downloaded tracks are kept: a `sounds` folder beside the themes folder.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("LIMONITER_SOUNDS") {
        return Some(folder.into());
    }
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|dir| dir.join("sounds"))
}

/// Where a track is (or will be) kept.
pub fn path_of(folder: &Path, track: &Track) -> PathBuf {
    folder.join(&track.file)
}

/// Whether a track is already downloaded whole (the size the list says), so that it works offline.
pub fn is_downloaded(folder: &Path, track: &Track) -> bool {
    std::fs::metadata(path_of(folder, track)).is_ok_and(|m| m.is_file() && (track.bytes == 0 || m.len() == track.bytes))
}

/// Something to read from: a web address, or (for the tests, and for lists kept locally) `file://` or a path.
fn open(address: &str) -> Result<(Box<dyn Read + Send>, Option<u64>), String> {
    let local = address.strip_prefix("file://").or_else(|| (!address.contains("://")).then_some(address));
    if let Some(path) = local {
        let file = std::fs::File::open(path).map_err(|e| crate::i18n::tf!("{address} couldn't be read: {e}"))?;
        let size = file.metadata().ok().map(|m| m.len());
        return Ok((Box::new(file), size));
    }
    let response = ureq::get(address).header("User-Agent", "Limoniter").call().map_err(|e| crate::i18n::tf!("{address} couldn't be reached: {e}"))?;
    let size = response.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    Ok((Box::new(response.into_body().into_reader()), size))
}

/// Fetches the list from an address.
pub fn fetch_list(address: &str) -> Result<Vec<Track>, String> {
    let (reader, _) = open(address)?;
    let mut text = String::new();
    reader.take(MOST_LIST).read_to_string(&mut text).map_err(|e| crate::i18n::tf!("The list of tracks couldn't be read: {e}"))?;
    parse_list(&text)
}

/// The hex of a SHA-256.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads one track into the folder, checking its SHA-256: a file that differs is deleted and refused. `done`
/// counts the bytes so far, and `stop` set makes it stop and leave nothing half-written.
pub fn download(track: &Track, folder: &Path, done: &AtomicU64, stop: &AtomicBool) -> Result<PathBuf, String> {
    if !safe_file_name(&track.file) {
        return Err(crate::i18n::tf!("{} isn't a name Limoniter will save a track under.", track.file));
    }
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The sounds folder couldn't be made: {e}"))?;
    let (mut reader, _) = open(&track.url)?;
    let target = path_of(folder, track);
    let partial = folder.join(format!("{}.part", track.file));
    let result = (|| {
        let mut file = std::fs::File::create(&partial).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", track.file))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        done.store(0, Ordering::Relaxed);
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(crate::i18n::tr("Stopped.").to_string());
            }
            let got = reader.read(&mut buffer).map_err(|e| crate::i18n::tf!("The download stopped: {e}"))?;
            if got == 0 {
                break;
            }
            hasher.update(&buffer[..got]);
            file.write_all(&buffer[..got]).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", track.file))?;
            done.fetch_add(got as u64, Ordering::Relaxed);
        }
        file.flush().map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", track.file))?;
        let sum = hex(&hasher.finalize());
        if sum != track.sha256 {
            return Err(crate::i18n::tf!("{} was refused: what came isn't the file the list describes (its checksum differs).", track.name));
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            std::fs::rename(&partial, &target).map_err(|e| crate::i18n::tf!("{} couldn't be saved: {e}", track.file))?;
            Ok(target)
        }
        Err(why) => {
            let _ = std::fs::remove_file(&partial);
            Err(why)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-ambient-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sum(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    fn list_for(dir: &Path, files: &[(&str, &[u8], &str)]) -> String {
        let tracks: Vec<String> = files
            .iter()
            .map(|(name, bytes, style)| {
                std::fs::write(dir.join(format!("src-{name}")), bytes).unwrap();
                format!(r#"{{"file":"{name}","url":"file://{}","name":"Track {name}","style":"{style}","seconds":60,"bytes":{},"sha256":"{}","licence":"CC0","credit":"Made with Suno"}}"#, dir.join(format!("src-{name}")).display().to_string().replace('\\', "/"), bytes.len(), sum(bytes))
            })
            .collect();
        format!(r#"{{"version":1,"tracks":[{}]}}"#, tracks.join(","))
    }

    #[test]
    fn the_list_is_read_grouped_by_style_in_the_order_given() {
        let dir = temp("list");
        let text = list_for(&dir, &[("a.ogg", b"aaa", "Rain and lo-fi"), ("b.ogg", b"bbb", "Deep space"), ("c.ogg", b"ccc", "Rain and lo-fi")]);
        let tracks = parse_list(&text).unwrap();
        assert_eq!(tracks.len(), 3);
        assert_eq!((tracks[0].licence.as_str(), tracks[0].credit.as_str(), tracks[0].seconds, tracks[0].bytes), ("CC0", "Made with Suno", 60, 3));
        let groups = by_style(&tracks);
        assert_eq!(groups, [("Rain and lo-fi".to_string(), vec![0, 2]), ("Deep space".to_string(), vec![1])]);
    }

    #[test]
    fn unsafe_or_incomplete_entries_and_other_versions_are_refused() {
        let good = "a".repeat(64);
        let text = format!(r#"{{"version":1,"tracks":[{{"file":"../evil.ogg","url":"x","sha256":"{good}"}},{{"file":"sub/x.ogg","url":"x","sha256":"{good}"}},{{"file":"ok.ogg","url":"x","sha256":"short"}},{{"file":"fine.ogg","url":"x","sha256":"{good}"}},{{"file":"notes.txt","url":"x","sha256":"{good}"}}]}}"#);
        let tracks = parse_list(&text).unwrap();
        assert_eq!(tracks.iter().map(|t| t.file.as_str()).collect::<Vec<_>>(), ["fine.ogg"]);
        assert_eq!(tracks[0].name, "fine.ogg", "a track with no name goes by its file");
        assert!(parse_list(r#"{"version":2,"tracks":[]}"#).is_err());
        assert!(parse_list("not json").is_err());
    }

    #[test]
    fn a_download_is_checked_and_kept_and_marked_as_there() {
        let dir = temp("get");
        let sounds = dir.join("sounds");
        let tracks = parse_list(&list_for(&dir, &[("rain.ogg", b"pretend this is a long song", "Rain")])).unwrap();
        assert!(!is_downloaded(&sounds, &tracks[0]));
        let done = AtomicU64::new(0);
        let path = download(&tracks[0], &sounds, &done, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"pretend this is a long song");
        assert_eq!(done.load(Ordering::Relaxed), 27);
        assert!(is_downloaded(&sounds, &tracks[0]));
        assert!(!sounds.join("rain.ogg.part").exists(), "no half-file is left");
    }

    #[test]
    fn a_file_whose_checksum_differs_is_refused_and_not_kept() {
        let dir = temp("bad");
        let sounds = dir.join("sounds");
        let mut tracks = parse_list(&list_for(&dir, &[("rain.ogg", b"the real one", "Rain")])).unwrap();
        std::fs::write(dir.join("src-rain.ogg"), b"swapped for another").unwrap();
        let why = download(&tracks[0], &sounds, &AtomicU64::new(0), &AtomicBool::new(false)).unwrap_err();
        assert!(why.contains("checksum"), "{why}");
        assert!(!sounds.join("rain.ogg").exists() && !sounds.join("rain.ogg.part").exists());
        tracks[0].sha256 = sum(b"swapped for another");
        assert!(download(&tracks[0], &sounds, &AtomicU64::new(0), &AtomicBool::new(false)).is_ok(), "the same file with the right sum is fine");
    }

    #[test]
    fn stop_leaves_nothing_half_written() {
        let dir = temp("stop");
        let sounds = dir.join("sounds");
        let tracks = parse_list(&list_for(&dir, &[("rain.ogg", &[7u8; 300_000], "Rain")])).unwrap();
        let why = download(&tracks[0], &sounds, &AtomicU64::new(0), &AtomicBool::new(true)).unwrap_err();
        assert!(!why.is_empty());
        assert!(std::fs::read_dir(&sounds).unwrap().next().is_none(), "nothing was left");
    }

    #[test]
    fn a_list_is_fetched_from_a_local_file() {
        let dir = temp("fetch");
        let text = list_for(&dir, &[("a.ogg", b"a", "One")]);
        std::fs::write(dir.join("sounds.json"), text).unwrap();
        assert_eq!(fetch_list(&format!("file://{}", dir.join("sounds.json").display().to_string().replace('\\', "/"))).unwrap().len(), 1);
        assert!(fetch_list(&dir.join("nothing.json").to_string_lossy()).is_err());
    }

    #[test]
    fn a_list_is_fetched_from_a_fake_server_and_a_track_followed_through_a_redirect() {
        use std::net::TcpListener;
        let dir = temp("server");
        let body = b"ogg-ish bytes".to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let list = format!(r#"{{"version":1,"tracks":[{{"file":"s.ogg","url":"http://127.0.0.1:{port}/moved","name":"S","style":"Z","seconds":1,"bytes":{},"sha256":"{}","licence":"CC0","credit":"c"}}]}}"#, body.len(), sum(&body));
        let served = body.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut request = [0u8; 2048];
                let got = stream.read(&mut request).unwrap_or(0);
                let first = String::from_utf8_lossy(&request[..got]).lines().next().unwrap_or("").to_string();
                let reply: Vec<u8> = if first.contains("/sounds.json") {
                    [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", list.len()).as_bytes(), list.as_bytes()].concat()
                } else if first.contains("/moved") {
                    format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/real.ogg\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
                } else {
                    [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", served.len()).as_bytes(), &served].concat()
                };
                let _ = stream.write_all(&reply);
            }
        });
        let tracks = fetch_list(&format!("http://127.0.0.1:{port}/sounds.json")).unwrap();
        let path = download(&tracks[0], &dir.join("sounds"), &AtomicU64::new(0), &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), body);
        server.join().unwrap();
    }

    /// The real list, checked once by hand: LIMONITER_REAL_SOUNDS names a copy of it.
    #[test]
    fn the_real_list_reads_when_one_is_given() {
        let Some(path) = std::env::var_os("LIMONITER_REAL_SOUNDS") else { return };
        let tracks = parse_list(&std::fs::read_to_string(path).unwrap()).unwrap();
        let groups = by_style(&tracks);
        assert_eq!(tracks.len(), 13);
        assert_eq!(groups.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), ["Rain and lo-fi", "Deep space", "Chiptune ambient", "Amiga demoscene chill", "Japanese ocean", "Warm pastoral", "Analogue dreams"]);
        assert!(tracks.iter().all(|t| t.licence == "CC0" && t.credit == "Made with Suno" && t.bytes > 0));
    }
}
