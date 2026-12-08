//! Putting NextSync's dot commands on a ZX Spectrum Next's SD card: Jari Komppa's `.sync` (with its `.syncfast` and
//! `.syncslow`) and Julien Clauzel's `.sync5` (ZX-Next-Unite), and the file that tells them where Limoniter is, so
//! `.sync` and `.sync5` find it without the address being typed. The downloads are only made when the person presses
//! Install, and are given into everything here as bytes, so nothing in this file needs the network except `download`.
//! The box is in `next_install_host`.

use crate::deploy::{self, Drive, Payload, Stamp};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

/// NextSync 1.2, a fixed release.
pub const NEXTSYNC_ZIP: &str = "https://github.com/Threetwosevensixseven/specnext/releases/download/nextsync_v1.2/nextsync12.zip";
/// The hash that release's zip has; anything else is refused.
pub const NEXTSYNC_SHA256: &str = "2357fd4a6979be515f228142b9abef422cb2dcfe243302d652844c4595d415a1";
/// The newest ZX-Next-Unite release's `.sync5`. It moves with each release, so it's checked by what's in it.
pub const SYNC5_URL: &str = "https://github.com/jclauzel/ZX-Next-Unite/releases/latest/download/sync5";

/// What goes on the card, as paths from its root.
pub const SYNC: &str = "dot/sync";
pub const SYNCFAST: &str = "dot/syncfast";
pub const SYNCSLOW: &str = "dot/syncslow";
pub const SYNC5: &str = "dot/sync5";
pub const CONFIG: &str = "sys/config/nextsync.cfg";
/// The program that does `.sync` and then starts what was sent (see `next_run`).
pub const SYNCRUN: &str = crate::next_run::SYNCRUN_ON_CARD;

/// The six files, in the order they're listed.
pub const FILES: [&str; 6] = [SYNC, SYNCFAST, SYNCSLOW, SYNC5, CONFIG, SYNCRUN];

/// The dot commands, as downloaded and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dots {
    pub sync: Vec<u8>,
    pub syncfast: Vec<u8>,
    pub syncslow: Vec<u8>,
    pub sync5: Vec<u8>,
    /// What `.sync5` says it is, such as "NextSync 5.9.19".
    pub version: String,
}

/// The lowercase hex of a SHA-256.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// One file out of a zip, found by its path inside.
fn from_zip(zip: &[u8], inside: &str) -> Result<Vec<u8>, String> {
    let volume = crate::media::open(Arc::new(zip.to_vec()), "nextsync12.zip")?;
    let mut dir: Option<crate::media::Entry> = None;
    let parts: Vec<&str> = inside.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        let entries = volume.list(dir.as_ref())?;
        let found = entries.into_iter().find(|e| e.name.eq_ignore_ascii_case(part)).ok_or_else(|| crate::i18n::tf!("NextSync's download has no {inside} in it."))?;
        if i + 1 == parts.len() {
            return volume.read(&found);
        }
        dir = Some(found);
    }
    Err(crate::i18n::tf!("NextSync's download has no {inside} in it."))
}

/// `.sync`, `.syncfast` and `.syncslow` out of NextSync 1.2's zip, once its hash is checked against the pinned one
/// (a test gives its own, for a zip made by hand).
fn unpack_checked(zip: &[u8], hash: &str) -> Result<[Vec<u8>; 3], String> {
    if sha256_hex(zip) != hash {
        return Err(crate::i18n::tr("The NextSync download isn't the one expected (its checksum is different), so nothing was written.").into());
    }
    let mut out = [Vec::new(), Vec::new(), Vec::new()];
    for (slot, name) in out.iter_mut().zip(["dot/sync", "dot/syncfast", "dot/syncslow"]) {
        *slot = from_zip(zip, name)?;
        if slot.is_empty() {
            return Err(crate::i18n::tf!("{name} in NextSync's download is empty."));
        }
    }
    Ok(out)
}

/// What a downloaded `.sync5` says it is ("NextSync 5.9.19"), when it looks like the real one: between 8 and 64 KB,
/// and holding its banner and its credit.
pub fn check_sync5(bytes: &[u8]) -> Result<String, String> {
    if !(8 * 1024..=64 * 1024).contains(&bytes.len()) {
        return Err(crate::i18n::tf!(".sync5's download is {} bytes, which is not the size of a dot command, so nothing was written.", bytes.len()));
    }
    let find = |needle: &[u8]| bytes.windows(needle.len()).position(|w| w == needle);
    let banner = find(b"NextSync ");
    if banner.is_none() || find(b"Clauzel/Komppa").is_none() {
        return Err(crate::i18n::tr(".sync5's download isn't what was expected (it doesn't say NextSync and Clauzel/Komppa), so nothing was written.").into());
    }
    // The first "NextSync " followed by a version number.
    let mut from = 0;
    while let Some(at) = bytes[from..].windows(9).position(|w| w == b"NextSync ") {
        let start = from + at + 9;
        let number: String = bytes[start..].iter().take_while(|b| b.is_ascii_digit() || **b == b'.').map(|b| *b as char).collect();
        if number.chars().any(|c| c.is_ascii_digit()) {
            return Ok(format!("NextSync {}", number.trim_end_matches('.')));
        }
        from = start;
    }
    Ok("NextSync".into())
}

/// Fetches an address, as Limoniter does everything: its name and version in the User-Agent, nothing else.
pub fn download(address: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent = format!("Limoniter/{}", env!("CARGO_PKG_VERSION"));
    let response = ureq::get(address).header("User-Agent", agent.as_str()).call().map_err(|e| crate::i18n::tf!("{address} couldn't be reached: {e}"))?;
    response.into_body().with_config().limit(limit).read_to_vec().map_err(|e| crate::i18n::tf!("{address} couldn't be downloaded: {e}"))
}

/// Both downloads, checked. Only called when Install is pressed.
pub fn fetch() -> Result<Dots, String> {
    let zip = download(NEXTSYNC_ZIP, 1 << 20)?;
    let sync5 = download(SYNC5_URL, 1 << 20)?;
    dots_from(&zip, sync5)
}

/// The dots from what was downloaded; the same as `fetch` with the bytes given in.
pub fn dots_from(zip: &[u8], sync5: Vec<u8>) -> Result<Dots, String> {
    dots_checked(zip, NEXTSYNC_SHA256, sync5)
}

fn dots_checked(zip: &[u8], hash: &str, sync5: Vec<u8>) -> Result<Dots, String> {
    let [sync, syncfast, syncslow] = unpack_checked(zip, hash)?;
    let version = check_sync5(&sync5)?;
    Ok(Dots { sync, syncfast, syncslow, sync5, version })
}

/// The address, as the dot commands read it: only the address, nothing around it.
pub fn config_bytes(address: &str) -> Result<Vec<u8>, String> {
    let address = address.trim();
    if address.is_empty() {
        return Err(crate::i18n::tr("Give this computer's address, for the Next to find Limoniter by.").into());
    }
    if address.len() > 255 || address.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == ':') {
        return Err(crate::i18n::tr("The address is only the computer's address, such as 192.168.1.20: no port, spaces or quotes.").into());
    }
    Ok(address.as_bytes().to_vec())
}

/// Whether a drive or folder is a Next's card: it has `nextzxos`, or both `sys` and `dot`, at its root.
pub fn is_next_card(root: &Path) -> bool {
    let has = |name: &str| std::fs::read_dir(root).is_ok_and(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_dir()));
    has("nextzxos") || (has("sys") && has("dot"))
}

/// The drives that are a Next's card, first; then the others, which can be chosen for a card not recognised.
pub fn order_cards(drives: &[Drive]) -> Vec<(Drive, bool)> {
    let mut out: Vec<(Drive, bool)> = drives.iter().map(|d| (d.clone(), is_next_card(&d.root))).collect();
    out.sort_by_key(|(_, next)| !*next);
    out
}

/// A file as it stands on the card now.
pub fn there(root: &Path, file: &str) -> Option<Stamp> {
    deploy::stamp_of_file(&root.join(file))
}

/// What was done to each file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub file: &'static str,
    /// The old file was kept under this name.
    pub kept: Option<String>,
}

/// Writes the ticked files onto the card (a folder holding its root). A file already there is moved to `name.bak`
/// (an older .bak goes), and the new one is written under a temporary name, flushed, and renamed.
pub fn write_all(root: &Path, dots: &Dots, address: &str, tick: &[bool; 6]) -> Result<Vec<Done>, String> {
    let config = if tick[4] { Some(config_bytes(address)?) } else { None };
    let mut done = Vec::new();
    for (index, file) in FILES.iter().enumerate() {
        if !tick[index] {
            continue;
        }
        let data = match index {
            0 => dots.sync.clone(),
            1 => dots.syncfast.clone(),
            2 => dots.syncslow.clone(),
            3 => dots.sync5.clone(),
            4 => config.clone().unwrap_or_default(),
            _ => crate::next_run::syncrun(),
        };
        let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
        let folder = root.join(folder);
        let target = folder.join(name);
        let mut kept = None;
        if target.is_file() {
            let backup = folder.join(format!("{name}.bak"));
            let _ = std::fs::remove_file(&backup);
            std::fs::copy(&target, &backup).map_err(|e| crate::i18n::tf!("Couldn't keep the old {file} as {name}.bak.\n\n{e}"))?;
            kept = Some(format!("{name}.bak"));
        }
        let result = deploy::write_into(&folder, name, &Payload::Bytes(Arc::new(data)), None, true, &AtomicU64::new(0), &AtomicBool::new(false));
        if let Err(failure) = result {
            return Err(match failure {
                deploy::Failure::Failed(problem) => problem,
                _ => crate::i18n::tf!("Couldn't write {file}."),
            });
        }
        done.push(Done { file, kept });
    }
    Ok(done)
}

/// A day, as the box shows a file's date: 2026-12-05.
pub fn date_text(modified: u64) -> String {
    let (y, m, d) = crate::data_view::civil_from_days((modified / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A card chosen as a folder: it's treated as a drive.
pub fn folder_drive(path: PathBuf) -> Drive {
    let label = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    Drive { root: path, label, removable: false, device: None }
}

#[cfg(test)]
#[path = "next_install_tests.rs"]
mod tests;
