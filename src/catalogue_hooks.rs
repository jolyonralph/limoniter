//! The small places the catalogue helps outside its own panel and pages: knowing a tape, disk or snapshot that's
//! opened, naming a tape read from a recording, and noting that a game's title is taken. Each asks every source
//! through `catalogue.rs`, and none of them waits for the answer on the window's thread.

use crate::catalogue::{self, Hit, Job, Source};
use crate::i18n::tf;
use std::path::Path;
use std::sync::Arc;

/// The biggest file looked at to be recognised: a tape, a disk or a snapshot is far smaller.
pub const MOST_RECOGNISED: u64 = 64 << 20;

/// The endings of the files a catalogue can know.
const ENDINGS: [&str; 16] = ["tap", "tzx", "z80", "sna", "szx", "dsk", "trd", "scl", "mgt", "img", "nex", "p", "o", "81", "80", "zip"];

/// Whether a file's name is one a catalogue could know.
pub fn worth_recognising(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.contains(&ending.to_ascii_lowercase().as_str()))
}

/// What a file turned out to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recognised {
    pub source: &'static str,
    pub id: i64,
    pub title: String,
    pub year: Option<i32>,
    /// For a Spectrum tape the catalogue lists for the 128K: that Spectrum (see `tape_model`).
    pub model: Option<crate::tape_model::Model>,
}

impl Recognised {
    fn of(hit: &Hit, name: &str) -> Recognised {
        let model = crate::tape_model::from_catalogue(hit.machine.as_deref(), &hit.machines, name);
        Recognised { source: hit.source, id: hit.id, title: hit.title.clone(), year: hit.year, model }
    }

    /// "Manic Miner (1983), in ZXDB".
    pub fn words(&self, source_name: &str) -> String {
        match self.year {
            Some(year) => tf!("{title} ({year}), in {source_name}", title = self.title),
            None => tf!("{title}, in {source_name}", title = self.title),
        }
    }
}

/// What a file on disk is, if a catalogue knows it. Reads the file, so this belongs on a thread.
pub fn recognise_path(sources: &[Arc<dyn Source>], path: &Path) -> Option<Recognised> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if !worth_recognising(&name) || std::fs::metadata(path).ok()?.len() > MOST_RECOGNISED {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    catalogue::recognise(sources, &bytes, &name).first().map(|hit| Recognised::of(hit, &name))
}

/// Recognises a file on a thread of its own, so opening it is never slowed.
pub fn start_recognising(sources: Vec<Arc<dyn Source>>, path: std::path::PathBuf) -> Job<Option<Recognised>> {
    Job::start("catalogue-recognise", move |_| Ok(recognise_path(&sources, &path)))
}

/// A name for a file from a title: "Manic Miner (1983)", without anything a file name can't hold.
pub fn file_name_for(title: &str, year: Option<i32>) -> String {
    let clean: String = title.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '-' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    match year {
        Some(year) if !clean.is_empty() => format!("{clean} ({year})"),
        _ => clean,
    }
}

/// The name for a tape image read from a recording, when a catalogue knows what's on it: the entry it matches.
pub fn tape_name(sources: &[Arc<dyn Source>], image: &[u8], name: &str) -> Option<String> {
    let hit = catalogue::recognise(sources, image, name).into_iter().next()?;
    let named = file_name_for(&hit.title, hit.year);
    (!named.is_empty()).then_some(named)
}

/// How many titles there are called this (the same words, in any case), by source, for the note on naming a game.
pub fn titles_called(sources: &[Arc<dyn Source>], title: &str) -> Vec<(&'static str, usize)> {
    let wanted = title.trim().to_lowercase();
    if wanted.len() < 3 {
        return Vec::new();
    }
    let query = catalogue::Query { text: title.trim().to_string(), most: 200, ..catalogue::Query::default() };
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for source in sources.iter().filter(|s| s.installed() && !s.on_request_only()) {
        let Ok(hits) = source.search(&query) else { continue };
        let same = hits.iter().filter(|h| h.why == catalogue::Why::Title && h.title.trim().to_lowercase() == wanted).count();
        if same > 0 {
            counts.push((source.id(), same));
        }
    }
    counts
}

/// The note under a game's name: "ZXDB has 3 titles called Arena". None when there are none.
pub fn title_note(sources: &[Arc<dyn Source>], title: &str) -> Option<String> {
    let found = titles_called(sources, title);
    if found.is_empty() {
        return None;
    }
    let parts: Vec<String> = found
        .iter()
        .map(|(id, count)| {
            let name = catalogue::source(sources, id).map_or(*id, |s| s.name());
            if *count == 1 { tf!("{name} has a title called {title}", title = title.trim()) } else { tf!("{name} has {count} titles called {title}", title = title.trim()) }
        })
        .collect();
    Some(parts.join("; "))
}

/// Looks for the titles on a thread of its own.
pub fn start_title_note(sources: Vec<Arc<dyn Source>>, title: String) -> Job<Option<String>> {
    Job::start("catalogue-title-note", move |_| Ok(title_note(&sources, &title)))
}

#[cfg(test)]
#[path = "catalogue_hooks_tests.rs"]
mod tests;
