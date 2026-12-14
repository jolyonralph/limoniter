//! Playlists that follow a folder. A single folder dropped on a LimAmp playlist (or chosen with Add a folder) is
//! remembered with the playlist: music put in the folder later joins the list, at its place by name among the
//! folder's tracks, and music taken out of the folder leaves it. A track removed from the list by hand stays out,
//! though its file is still there: what was in the folder last time is remembered, and only what's new is added.
//!
//! The folders are looked at every few seconds on a thread of their own. A folder that can't be read (a network
//! drive or a USB stick that isn't there) is passed over, not taken as empty. What's followed is kept in a file
//! beside the playlists, so an older Limoniter reading the playlists isn't confused by it.

use crate::limamp::ListRef;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// How often the followed folders are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(4);

/// A folder a playlist follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    pub list: ListRef,
    pub folder: PathBuf,
    /// The names of the music files that were in the folder when it was last looked at.
    pub seen: BTreeSet<String>,
}

/// Every folder followed, by every playlist.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Follows {
    pub all: Vec<Followed>,
}

impl Follows {
    /// The folders `list` follows.
    pub fn of<'a>(&'a self, list: &'a ListRef) -> impl Iterator<Item = &'a Followed> + 'a {
        self.all.iter().filter(move |f| f.list == *list)
    }

    /// `list` follows `folder` from now, with what's in it now taken as seen.
    pub fn follow(&mut self, list: ListRef, folder: PathBuf, seen: BTreeSet<String>) {
        self.all.retain(|f| !(f.list == list && f.folder == folder));
        self.all.push(Followed { list, folder, seen });
    }

    /// `list` follows no folder any more.
    pub fn stop(&mut self, list: &ListRef) {
        self.all.retain(|f| f.list != *list);
    }

    /// A playlist renamed: its folders go with it.
    pub fn renamed(&mut self, old: &ListRef, new: &ListRef) {
        for f in self.all.iter_mut().filter(|f| f.list == *old) {
            f.list = new.clone();
        }
    }

    /// Each folder followed, once.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for f in &self.all {
            if !out.contains(&f.folder) {
                out.push(f.folder.clone());
            }
        }
        out
    }

    /// A line for each folder (`own` or `audioscape`, the playlist's name and the folder, between tabs), and under it
    /// the names seen in it, each after a tab.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for f in &self.all {
            let (kind, name) = match &f.list {
                ListRef::Own(n) => ("own", n),
                ListRef::Audioscape(n) => ("audioscape", n),
            };
            let one_line = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            out.push_str(&format!("{kind}\t{}\t{}\n", one_line(name), one_line(&f.folder.to_string_lossy())));
            for name in &f.seen {
                out.push_str(&format!("\t{}\n", one_line(name)));
            }
        }
        out
    }

    pub fn from_text(text: &str) -> Follows {
        let mut all: Vec<Followed> = Vec::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix('\t') {
                if let Some(f) = all.last_mut()
                    && !name.is_empty()
                {
                    f.seen.insert(name.to_string());
                }
                continue;
            }
            let mut parts = line.splitn(3, '\t');
            let (Some(kind), Some(name), Some(folder)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let list = match kind {
                "own" => ListRef::Own(name.to_string()),
                "audioscape" => ListRef::Audioscape(name.to_string()),
                _ => continue,
            };
            if !folder.trim().is_empty() {
                all.push(Followed { list, folder: PathBuf::from(folder), seen: BTreeSet::new() });
            }
        }
        Follows { all }
    }
}

/// Where what's followed is kept: beside the playlists. Never in tests.
pub fn follows_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("limamp-followed.txt"))
}

/// The names of the music files in `folder` (not in its folders), or None when it can't be read.
pub fn music_names(folder: &Path) -> Option<BTreeSet<String>> {
    let entries = std::fs::read_dir(folder).ok()?;
    let mut names = BTreeSet::new();
    for e in entries.flatten() {
        let path = e.path();
        let file = e.file_type().is_ok_and(|t| t.is_file() || (t.is_symlink() && path.is_file()));
        if file && crate::limamp::playable(&path) {
            names.insert(e.file_name().to_string_lossy().into_owned());
        }
    }
    Some(names)
}

/// Brings `files` up to date with what's in `folder` now (`now`, the music files' names) against what was seen there
/// last time: what's new joins at its place by name among the folder's tracks (after the last one that comes before
/// it, or before the first of them, or at the end when there are none); what's gone leaves. Whether `files` changed.
pub fn bring_up_to_date(files: &mut Vec<String>, folder: &Path, seen: &mut BTreeSet<String>, now: BTreeSet<String>) -> bool {
    let path_of = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let in_folder = |f: &str| Path::new(f).parent() == Some(folder);
    let key_of = |f: &str| Path::new(f).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut changed = false;
    for name in seen.difference(&now) {
        let gone = path_of(name);
        let before = files.len();
        files.retain(|f| *f != gone);
        changed |= files.len() != before;
    }
    let mut new: Vec<&String> = now.difference(seen).collect();
    new.sort_by_key(|n| n.to_lowercase());
    for name in new {
        let path = path_of(name);
        if files.contains(&path) {
            continue;
        }
        let key = name.to_lowercase();
        let ours: Vec<usize> = files.iter().enumerate().filter(|(_, f)| in_folder(f)).map(|(i, _)| i).collect();
        let at = match ours.iter().rev().find(|&&i| key_of(&files[i]) < key) {
            Some(&i) => i + 1,
            None => ours.first().copied().unwrap_or(files.len()),
        };
        files.insert(at, path);
        changed = true;
    }
    *seen = now;
    changed
}

/// What a followed folder holds now, from the looker.
pub type Seen = (PathBuf, BTreeSet<String>);

/// A thread that looks at each followed folder every few seconds and says what's in one when that changes. It stops
/// when the looker is dropped.
pub struct Looker {
    folders: Arc<Mutex<Vec<PathBuf>>>,
    pub found: Receiver<Seen>,
}

impl Looker {
    /// Starts looking at `folders`; `wake` is called after anything is said, so the window draws it.
    pub fn start(folders: Vec<PathBuf>, wake: impl Fn() + Send + 'static) -> Looker {
        let shared = Arc::new(Mutex::new(folders));
        let weak = Arc::downgrade(&shared);
        let (tx, found) = channel();
        // A thread that can't be made leaves the folders unfollowed until the next start: nothing else depends on it.
        let _ = std::thread::Builder::new().name("limamp-follow".into()).spawn(move || look(&weak, &tx, &wake));
        Looker { folders: shared, found }
    }

    /// The folders to look at from now.
    pub fn set(&self, folders: &[PathBuf]) {
        let mut held = self.folders.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *held != folders {
            *held = folders.to_vec();
        }
    }
}

fn look(folders: &Weak<Mutex<Vec<PathBuf>>>, tx: &Sender<Seen>, wake: &dyn Fn()) {
    let mut last: HashMap<PathBuf, BTreeSet<String>> = HashMap::new();
    loop {
        let Some(shared) = folders.upgrade() else { return };
        let now = shared.lock().map_or_else(|e| e.into_inner().clone(), |f| f.clone());
        drop(shared);
        let mut said = false;
        for folder in now {
            let Some(names) = music_names(&folder) else { continue };
            if last.get(&folder) != Some(&names) {
                last.insert(folder.clone(), names.clone());
                if tx.send((folder, names)).is_err() {
                    return;
                }
                said = true;
            }
        }
        if said {
            wake();
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> BTreeSet<String> {
        n.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn new_music_joins_at_its_place_gone_music_leaves_and_what_was_taken_out_by_hand_stays_out() {
        let folder = Path::new("/music/album");
        let at = |n: &str| folder.join(n).to_string_lossy().into_owned();
        let other = "/elsewhere/single.mp3".to_string();
        // The person put a track of their own first, and took 03 out by hand.
        let mut files = vec![other.clone(), at("01.mp3"), at("04.mp3")];
        let mut seen = names(&["01.mp3", "03.mp3", "04.mp3"]);
        // 02 and 05 put in the folder; 01 deleted from it.
        let changed = bring_up_to_date(&mut files, folder, &mut seen, names(&["02.mp3", "03.mp3", "04.mp3", "05.mp3"]));
        assert!(changed);
        assert_eq!(files, vec![other.clone(), at("02.mp3"), at("04.mp3"), at("05.mp3")], "03 stays out; 02 before 04, 05 after");
        assert_eq!(seen, names(&["02.mp3", "03.mp3", "04.mp3", "05.mp3"]));
        // Looked at again with nothing new: nothing changes.
        assert!(!bring_up_to_date(&mut files, folder, &mut seen, names(&["02.mp3", "03.mp3", "04.mp3", "05.mp3"])));
        // One that sorts first goes before the folder's first track, not before the person's own.
        assert!(bring_up_to_date(&mut files, folder, &mut seen, names(&["00.mp3", "02.mp3", "03.mp3", "04.mp3", "05.mp3"])));
        assert_eq!(files[..2], [other, at("00.mp3")]);
        // A list with nothing from the folder takes the new one at the end.
        let mut bare = vec!["/elsewhere/a.mp3".to_string()];
        let mut none = BTreeSet::new();
        assert!(bring_up_to_date(&mut bare, folder, &mut none, names(&["x.mp3"])));
        assert_eq!(bare, vec!["/elsewhere/a.mp3".to_string(), at("x.mp3")]);
    }

    #[test]
    fn what_is_followed_is_kept_as_text_and_follows_a_rename() {
        let mut follows = Follows::default();
        follows.follow(ListRef::Own("Road".into()), PathBuf::from("/music/road trip"), names(&["a.mp3", "b c.ogg"]));
        follows.follow(ListRef::Audioscape("Calm".into()), PathBuf::from("/music/calm"), BTreeSet::new());
        let back = Follows::from_text(&follows.to_text());
        assert_eq!(back, follows);
        follows.renamed(&ListRef::Own("Road".into()), &ListRef::Own("Drive".into()));
        assert_eq!(follows.of(&ListRef::Own("Drive".into())).count(), 1);
        assert_eq!(follows.folders().len(), 2);
        // Following the same folder again doesn't make two.
        follows.follow(ListRef::Own("Drive".into()), PathBuf::from("/music/road trip"), BTreeSet::new());
        assert_eq!(follows.all.len(), 2);
        follows.stop(&ListRef::Own("Drive".into()));
        assert_eq!(follows.all.len(), 1);
        // A folder that isn't there is passed over, not taken as empty.
        assert_eq!(music_names(Path::new("/no/such/folder/at/all")), None);
    }
}
