//! One file playing in several places is one playback. This says which file is which (the same physical file, by its
//! canonical path, and as long as it's the file that was loaded or played), what a playback of a whole file looks like
//! to the views that follow it, and which playback a view is to follow. It knows nothing of the players or the
//! window (see `app::play_link_host`, which asks the players, and routes the controls to the one that is playing).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A file's length and modified time.
pub type Stamp = (u64, Option<SystemTime>);

/// The stamp of the file at a path, now.
pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// One file as it was when it was loaded or played: where it is, by its canonical path, and the stamp it had. Two
/// spellings of a path (`..`, a link, another case on Windows) are one file; a copy is another; a file that has
/// changed on disk is no longer the file that was loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileId {
    canon: String,
    stamp: Stamp,
}

impl FileId {
    /// The file at `path` with the stamp it had when it was read or played.
    pub fn new(path: &Path, stamp: Stamp) -> Option<FileId> {
        let canon: PathBuf = std::fs::canonicalize(path).ok()?;
        let canon = canon.to_string_lossy().into_owned();
        // Windows doesn't tell two cases of a name apart.
        let canon = if cfg!(windows) { canon.to_lowercase() } else { canon };
        Some(FileId { canon, stamp })
    }

    /// The file at `path` as it is on disk now (for a file that is being played, seen as it starts).
    pub fn now(path: &Path) -> Option<FileId> {
        FileId::new(path, stamp_of(path)?)
    }

    /// A document's file: only while the document has no unsaved changes and the file on disk is still what it
    /// loaded (the same length and modified time); otherwise it is not the file, or not yet.
    pub fn of_document(path: Option<&Path>, loaded: Option<Stamp>, modified: bool) -> Option<FileId> {
        let (path, loaded) = (path?, loaded?);
        if modified || stamp_of(path)? != loaded {
            return None;
        }
        FileId::new(path, loaded)
    }
}

/// Where a file is playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    LimAmp,
    /// The preview of a module or sound file.
    Preview,
    /// The tracker, playing the song.
    Tracker,
    SoundEditor,
}

/// A whole file being played (or held paused) by one player.
#[derive(Clone, Debug)]
pub struct Playing {
    pub file: FileId,
    pub who: Who,
    /// The document whose player it is, for the previews, the tracker and the sound editor.
    pub doc: Option<u64>,
    pub seconds: f64,
    /// For a module: where in the song.
    pub order: usize,
    pub row: usize,
    pub module: bool,
    /// For chip music: the song, from 0.
    pub song: Option<usize>,
    pub length: Option<f64>,
    pub paused: bool,
    /// The sound is being heard: not paused.
    pub sounding: bool,
}

/// What a view asks of the one playback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ctl {
    Resume,
    /// Pause if it sounds, resume if it's paused.
    Toggle,
    Stop,
    Seek(f64),
    /// A module's order and row.
    SeekPlace(usize, usize),
}

/// The playback a view of `file` follows, when the view's own player is `own` (with its document, if it has one):
/// one that's sounding in another player, unless the view's own is sounding; with no player of its own for the
/// file, a paused one in another (to be resumed rather than started a second time). None: the view is its own.
pub fn pick<'a>(all: &'a [Playing], file: &FileId, own: Who, own_doc: Option<u64>) -> Option<&'a Playing> {
    let is_own = |p: &Playing| p.who == own && (own == Who::LimAmp || p.doc == own_doc);
    let same: Vec<&Playing> = all.iter().filter(|p| p.file == *file).collect();
    let mine = same.iter().find(|p| is_own(p));
    let others = || same.iter().filter(|p| !is_own(p));
    if mine.is_some_and(|p| p.sounding) {
        return None;
    }
    if let Some(p) = others().find(|p| p.sounding) {
        return Some(p);
    }
    if mine.is_none() { others().next().copied() } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-play-link-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn playing(file: &FileId, who: Who, doc: Option<u64>, sounding: bool) -> Playing {
        Playing { file: file.clone(), who, doc, seconds: 1.0, order: 0, row: 0, module: false, song: None, length: Some(10.0), paused: !sounding, sounding }
    }

    #[test]
    fn two_spellings_of_a_path_are_one_file_and_a_copy_is_not() {
        let a = temp("one.wav", b"abcd");
        let copy = temp("copy.wav", b"abcd");
        let roundabout = a.parent().unwrap().join("sub").join("..").join("one.wav");
        let id = |p: &Path| FileId::now(p).unwrap();
        assert_eq!(id(&a), id(&roundabout));
        assert_ne!(id(&a), id(&copy));
    }

    #[test]
    fn a_document_links_only_when_saved_and_unchanged_on_disk() {
        let path = temp("doc.wav", b"abcd");
        let stamp = stamp_of(&path).unwrap();
        assert_eq!(FileId::of_document(Some(&path), Some(stamp), false), FileId::now(&path));
        assert!(FileId::of_document(Some(&path), Some(stamp), true).is_none(), "unsaved changes");
        assert!(FileId::of_document(None, Some(stamp), false).is_none(), "no file");
        std::fs::write(&path, b"abcdefgh").unwrap();
        assert!(FileId::of_document(Some(&path), Some(stamp), false).is_none(), "the file has changed on disk");
    }

    #[test]
    fn a_view_follows_another_players_sound_unless_its_own_is_sounding() {
        let file = FileId::now(&temp("pick.wav", b"abcd")).unwrap();
        let other = FileId::now(&temp("elsewhere.wav", b"abcd")).unwrap();
        let all = vec![playing(&file, Who::LimAmp, None, true), playing(&other, Who::Preview, Some(1), true)];
        assert_eq!(pick(&all, &file, Who::SoundEditor, Some(2)).map(|p| p.who), Some(Who::LimAmp));
        assert!(pick(&all, &file, Who::LimAmp, None).is_none(), "its own");
        assert!(pick(&all, &other, Who::SoundEditor, Some(2)).is_some_and(|p| p.who == Who::Preview));
        // The view's own is paused (LimAmp took the speakers): it follows the one that sounds.
        let all = vec![playing(&file, Who::LimAmp, None, true), playing(&file, Who::SoundEditor, Some(2), false)];
        assert_eq!(pick(&all, &file, Who::SoundEditor, Some(2)).map(|p| p.who), Some(Who::LimAmp));
        // Everything is paused: its own, if it has one; otherwise whichever holds the file.
        let all = vec![playing(&file, Who::LimAmp, None, false), playing(&file, Who::SoundEditor, Some(2), false)];
        assert!(pick(&all, &file, Who::SoundEditor, Some(2)).is_none());
        assert_eq!(pick(&all, &file, Who::Preview, Some(3)).map(|p| p.who), Some(Who::LimAmp));
        // Another document's editor is not this one's own.
        assert!(pick(&all, &file, Who::SoundEditor, Some(9)).is_some());
    }
}
