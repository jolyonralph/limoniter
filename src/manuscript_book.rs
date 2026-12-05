//! A manuscript as the panel, the corkboard and the status bar see it: the order file with every chapter read (from
//! its tab where it's open, else from its file), the words counted, today's progress, and the lists of notes and of
//! chapters not yet in the order. No window in here: the app's side hands in how to find a chapter open in a tab.

use crate::manuscript::{self, Chapter, Manuscript, Note, NoteKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How a chapter was last read, to know when it's changed: a tab's id and version, or a file's time and size.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stamp {
    Unread,
    Tab(u64, u64),
    File(Option<SystemTime>, u64),
    Missing,
}

#[derive(Clone, Debug)]
pub struct ChapterInfo {
    pub rel: String,
    pub path: PathBuf,
    pub parsed: Chapter,
    pub missing: bool,
    stamp: Stamp,
}

impl ChapterInfo {
    /// The title shown: the chapter's heading, or its file's name.
    pub fn title(&self) -> String {
        if !self.parsed.title.is_empty() {
            return self.parsed.title.clone();
        }
        Path::new(&self.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// How the app lets the book see a chapter that's open in a tab.
pub struct OpenTabs<'a> {
    /// A tab's id and version, for the file, if it's open.
    pub stamp: &'a dyn Fn(&Path) -> Option<(u64, u64)>,
    /// The tab's lines.
    pub lines: &'a dyn Fn(&Path) -> Vec<String>,
}

pub struct Book {
    pub ms: Manuscript,
    /// In the order of `ms.chapters`.
    pub chapters: Vec<ChapterInfo>,
    pub unlisted: Vec<String>,
    pub characters: Vec<Note>,
    pub places: Vec<Note>,
    pub total: usize,
    /// Words written today.
    pub written: usize,
    /// The order file has something to save (a day begun or counted).
    pub dirty: bool,
}

impl Book {
    pub fn open(root: &Path) -> Result<Self, String> {
        let ms = Manuscript::load(root)?;
        let mut book = Book { ms, chapters: Vec::new(), unlisted: Vec::new(), characters: Vec::new(), places: Vec::new(), total: 0, written: 0, dirty: false };
        book.rescan();
        Ok(book)
    }

    pub fn root(&self) -> &Path {
        &self.ms.root
    }

    /// The folders read again: the notes, and the chapters the order doesn't have.
    pub fn rescan(&mut self) {
        self.characters = self.ms.notes(NoteKind::Character);
        self.places = self.ms.notes(NoteKind::Place);
        self.unlisted = self.ms.unlisted();
    }

    /// Reads whatever's changed, counts the words and today's. Returns whether anything shown has.
    pub fn refresh(&mut self, tabs: &OpenTabs<'_>, today: &str) -> bool {
        let mut changed = false;
        // Chapters added, taken out or moved in the order: keep what's already read.
        if self.chapters.len() != self.ms.chapters.len() || self.chapters.iter().zip(&self.ms.chapters).any(|(c, rel)| c.rel != *rel) {
            let mut old = std::mem::take(&mut self.chapters);
            self.chapters = self
                .ms
                .chapters
                .iter()
                .map(|rel| match old.iter().position(|c| c.rel == *rel) {
                    Some(at) => old.swap_remove(at),
                    None => ChapterInfo { rel: rel.clone(), path: self.ms.chapter_path(rel), parsed: Chapter::default(), missing: false, stamp: Stamp::Unread },
                })
                .collect();
            changed = true;
        }
        for chapter in &mut self.chapters {
            let stamp = match (tabs.stamp)(&chapter.path) {
                Some((id, version)) => Stamp::Tab(id, version),
                None => match std::fs::metadata(&chapter.path) {
                    Ok(m) => Stamp::File(m.modified().ok(), m.len()),
                    Err(_) => Stamp::Missing,
                },
            };
            if stamp == chapter.stamp {
                continue;
            }
            let lines = match &stamp {
                Stamp::Tab(..) => Some((tabs.lines)(&chapter.path)),
                Stamp::File(..) => std::fs::read(&chapter.path).ok().map(|bytes| manuscript::split_lines(&String::from_utf8_lossy(&bytes)).0),
                _ => None,
            };
            chapter.missing = lines.is_none();
            chapter.parsed = lines.map(|l| manuscript::parse_lines(&l)).unwrap_or_default();
            chapter.stamp = stamp;
            changed = true;
        }
        let total: usize = self.chapters.iter().map(|c| c.parsed.words).sum();
        let (written, days_changed) = self.ms.count_day(total, today);
        if days_changed {
            self.dirty = true;
        }
        if total != self.total || written != self.written {
            changed = true;
        }
        (self.total, self.written) = (total, written);
        changed
    }

    pub fn status_text(&self) -> String {
        self.ms.status_text(self.total, self.written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> OpenTabs<'static> {
        OpenTabs { stamp: &|_| None, lines: &|_| Vec::new() }
    }

    #[test]
    fn a_book_reads_its_chapters_counts_words_and_a_day() {
        let dir = std::env::temp_dir().join(format!("limoniter-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ms = Manuscript::create(&dir, "B").unwrap();
        let second = ms.add_chapter("Two").unwrap();
        ms.save().unwrap();
        std::fs::write(ms.chapter_path(&ms.chapters[0]), "# One\n\nfour words go here\n\n* * *\n\nand two more\n").unwrap();
        std::fs::write(ms.chapter_path(&second), "# Two\n\nthree little words\n").unwrap();
        let mut book = Book::open(&dir).unwrap();
        assert!(book.refresh(&none(), "2026-12-04"));
        assert_eq!((book.total, book.written), (10, 0));
        assert_eq!(book.chapters[0].parsed.scenes.len(), 2);
        assert_eq!(book.chapters[1].title(), "Two");
        assert!(book.dirty);
        // A tab with more in it is read in place of the file, and the day counts the gain.
        let lines: Vec<String> = ["# Two", "", "three little words and four more"].iter().map(|s| s.to_string()).collect();
        let path = book.chapters[1].path.clone();
        let tabs = OpenTabs { stamp: &|p| (p == path).then_some((7, 1)), lines: &|_| lines.clone() };
        assert!(book.refresh(&tabs, "2026-12-04"));
        assert_eq!((book.total, book.written), (13, 3));
        assert!(!book.refresh(&tabs, "2026-12-04"));
        assert_eq!(book.status_text(), "3 today, 13 words");
        // Another day starts from where this ended.
        book.refresh(&tabs, "2026-12-05");
        assert_eq!(book.written, 0);
        assert_eq!(book.ms.days.len(), 2);
        // A chapter taken away from the disk is missing, and counts nothing.
        let _ = std::fs::remove_file(&path);
        book.refresh(&none(), "2026-12-05");
        assert!(book.chapters[1].missing);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
