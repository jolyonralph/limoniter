//! What a team keeps on this computer, beside the settings and never in the repository: `teams.json` says which
//! repository copy belongs to which team; `teams/<team>/state.json` holds the roster, the sequence numbers seen and
//! my own; `teams/<team>/relay.json` how far the relay's mailbox has been read; `teams/<team>/inbox/` holds the
//! files the others sent. None of it is secret: the keys and the relay pass live in the system's secret store
//! (`team_keys`, `team_relay`, `team_direct`).

use crate::team_keys::{SecretStore, SystemSecrets};
use crate::team_roster::Entry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a person's teams are kept: the data folder and the secret store. Tests give each pretend person their own.
#[derive(Clone)]
pub struct Home {
    pub data: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
}

impl Home {
    pub fn system() -> Option<Home> {
        Some(Home { data: crate::settings::data_folder()?, secrets: Arc::new(SystemSecrets) })
    }

    fn teams_file(&self) -> PathBuf {
        self.data.join("teams.json")
    }

    pub fn team_folder(&self, team: &str) -> PathBuf {
        self.data.join("teams").join(team)
    }

    pub fn inbox(&self, team: &str) -> PathBuf {
        self.team_folder(team).join("inbox")
    }
}

pub const DEFAULT_POLL: u32 = 30;
pub const POLL_RANGE: std::ops::RangeInclusive<u32> = 15..=300;

fn default_poll() -> u32 {
    DEFAULT_POLL
}

/// One repository copy in a team.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoCopy {
    pub repo: PathBuf,
    pub team: String,
    /// The name of the remote the team shares, in this copy (each person may call it something else).
    pub remote: String,
    /// How often to look for news from the others, in seconds.
    #[serde(default = "default_poll")]
    pub poll_seconds: u32,
    #[serde(default)]
    pub accept_agent_tasks: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Copies {
    #[serde(default)]
    copies: Vec<RepoCopy>,
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    a == b || canonical(a) == canonical(b)
}

fn read_copies(home: &Home) -> Copies {
    std::fs::read(home.teams_file()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub fn copies(home: &Home) -> Vec<RepoCopy> {
    read_copies(home).copies
}

/// The team this repository copy is in, if any.
pub fn copy_of(home: &Home, repo: &Path) -> Option<RepoCopy> {
    read_copies(home).copies.into_iter().find(|c| same_folder(&c.repo, repo))
}

/// Adds or replaces a copy's line in `teams.json`.
pub fn put_copy(home: &Home, copy: &RepoCopy) -> Result<(), String> {
    let mut all = read_copies(home);
    all.copies.retain(|c| !same_folder(&c.repo, &copy.repo));
    all.copies.push(copy.clone());
    write_json(&home.teams_file(), &all)
}

pub fn remove_copy(home: &Home, repo: &Path) -> Result<(), String> {
    let mut all = read_copies(home);
    all.copies.retain(|c| !same_folder(&c.repo, repo));
    write_json(&home.teams_file(), &all)
}

/// What the engine keeps about a team between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub team: String,
    pub name: String,
    pub me: String,
    /// The shared remote's address, as given in invites (without any password).
    pub remote_url: String,
    pub roster: Vec<Entry>,
    /// The highest sequence number taken from each member, mine included.
    #[serde(default)]
    pub seen: BTreeMap<String, u64>,
    /// The last sequence number I used.
    #[serde(default)]
    pub seq: u64,
    /// Whether the host refused hidden refs, so this copy goes through a branch.
    #[serde(default)]
    pub branch: bool,
    /// The sequence numbers taken from each member within the hour below their newest, so that an envelope coming
    /// again by another link, even in a later run, is known for one taken already.
    #[serde(default)]
    pub lately: BTreeMap<String, Vec<u64>>,
    /// The team's relay, as invites carry it: its address and certificate, never a pass (that's in the secret store).
    #[serde(default)]
    pub relay: Option<String>,
}

pub fn load_saved(home: &Home, team: &str) -> Option<Saved> {
    let bytes = std::fs::read(home.team_folder(team).join("state.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save_saved(home: &Home, saved: &Saved) -> Result<(), String> {
    write_json(&home.team_folder(&saved.team).join("state.json"), saved)
}

/// Writes JSON beside the file first and then moves it in, so a crash never leaves half a file.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, text).map_err(|e| e.to_string())?;
    std::fs::rename(&beside, path).map_err(|e| e.to_string())
}

/// A file name that's safe on every system: no folders, nothing Windows refuses, not empty, not too long.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut clean: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(120).collect();
    clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if clean.is_empty() {
        clean = "parcel".to_string();
    }
    let stem = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4);
    if reserved { format!("_{clean}") } else { clean }
}

/// The names a parcel may be saved under, in order: `name.ext`, `name (2).ext`, `name (3).ext`…
fn candidates(folder: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (name[..dot].to_string(), name[dot..].to_string()),
        _ => (name.to_string(), String::new()),
    };
    let folder = folder.to_path_buf();
    (1..1000).map(move |n| if n == 1 { folder.join(format!("{stem}{ext}")) } else { folder.join(format!("{stem} ({n}){ext}")) })
}

/// Where a parcel with these bytes was already saved, if it was.
pub fn find_parcel(inbox: &Path, from: &str, name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let folder = inbox.join(safe_name(from));
    candidates(&folder, &safe_name(name)).take_while(|p| p.exists()).find(|p| std::fs::read(p).is_ok_and(|there| there == bytes))
}

/// Saves a parcel in the inbox, in a folder named after its sender, never over another file.
pub fn save_parcel(inbox: &Path, from: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if let Some(there) = find_parcel(inbox, from, name, bytes) {
        return Ok(there);
    }
    let folder = inbox.join(safe_name(from));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = candidates(&folder, &safe_name(name)).find(|p| !p.exists()).ok_or_else(|| crate::i18n::tr("There are too many files of that name in the team's inbox.").to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parcels_are_saved_safely_and_never_over_another() {
        let inbox = std::env::temp_dir().join(format!("limoniter-team-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&inbox);
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("a<b>.txt"), "a_b_.txt");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name(".."), "parcel");
        let first = save_parcel(&inbox, "Pavel", "notes.txt", b"one").unwrap();
        let again = save_parcel(&inbox, "Pavel", "notes.txt", b"one").unwrap();
        let other = save_parcel(&inbox, "Pavel", "notes.txt", b"two").unwrap();
        assert_eq!(first, again, "the same bytes again are the same file");
        assert_eq!(other.file_name().unwrap(), "notes (2).txt");
        assert_eq!(find_parcel(&inbox, "Pavel", "notes.txt", b"two"), Some(other));
        assert!(first.starts_with(inbox.join("Pavel")));
        let _ = std::fs::remove_dir_all(&inbox);
    }

    #[test]
    fn copies_are_found_by_folder() {
        let data = std::env::temp_dir().join(format!("limoniter-team-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let home = Home { data: data.clone(), secrets: Arc::new(crate::team_keys::FolderSecrets(data.join("secrets"))) };
        let copy = RepoCopy { repo: data.join("repo"), team: "0011223344556677".into(), remote: "origin".into(), poll_seconds: 30, accept_agent_tasks: false };
        put_copy(&home, &copy).unwrap();
        put_copy(&home, &RepoCopy { poll_seconds: 60, ..copy.clone() }).unwrap();
        assert_eq!(copies(&home).len(), 1, "the same copy is replaced, not added");
        assert_eq!(copy_of(&home, &data.join("repo")).map(|c| c.poll_seconds), Some(60));
        remove_copy(&home, &data.join("repo")).unwrap();
        assert!(copy_of(&home, &data.join("repo")).is_none());
        let _ = std::fs::remove_dir_all(&data);
    }
}
