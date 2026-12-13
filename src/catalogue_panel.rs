//! What the Software catalogue panel knows and does, apart from how it's drawn (`catalogue_host.rs`): the words
//! typed and the filters, the search that follows them (after a short wait, on a thread of its own), the results
//! shown a page at a time, the pictures beside them (fetched one at a time, and only for the rows that are shown),
//! and getting and updating each source.
//!
//! It talks to `catalogue.rs`, never to one source, so every source that's added shows up here by itself.

use crate::catalogue::{self, Download, FileKind, Hit, Job, Query, Source, Status};
use crate::i18n::{tf, tr};
use eframe::egui::ColorImage;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many results are shown before "Show more".
pub const PAGE: usize = 40;
/// How long after the last keystroke the search starts.
pub const WAIT: Duration = Duration::from_millis(300);

/// A picture's place: its source and its number there (a hit's own number for a thumbnail, a file's for an entry's pictures).
pub type Key = (&'static str, i64);

/// Which entries a filter lets through, by whether their files can be had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Availability {
    #[default]
    Any,
    /// Files that can be fetched.
    Available,
    /// Owners who don't allow them to be given away.
    Denied,
    /// Released, but nobody has found a copy.
    Missing,
    /// Printed to be typed in, and nobody has done it.
    NotTypedIn,
}

impl Availability {
    pub const ALL: [Availability; 5] = [Availability::Any, Availability::Available, Availability::Denied, Availability::Missing, Availability::NotTypedIn];

    pub fn words(self) -> &'static str {
        match self {
            Availability::Any => tr("Any"),
            Availability::Available => tr("Files to fetch"),
            Availability::Denied => tr("Not to be given away"),
            Availability::Missing => tr("Not found yet"),
            Availability::NotTypedIn => tr("Not typed in yet"),
        }
    }

    fn statuses(self) -> Vec<Status> {
        match self {
            Availability::Any => Vec::new(),
            Availability::Available => vec![Status::Available],
            Availability::Denied => vec![Status::Denied],
            Availability::Missing => vec![Status::Missing],
            Availability::NotTypedIn => vec![Status::NotTypedIn],
        }
    }
}

/// What narrows a search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    /// Only this source (its id).
    pub source: Option<&'static str>,
    /// Limoniter's machine id.
    pub machine: Option<String>,
    pub genre: Option<String>,
    /// The years as typed.
    pub from: String,
    pub to: String,
    pub availability: Availability,
    pub type_ins_only: bool,
}

impl Filters {
    /// The query for some words and these filters.
    pub fn query(&self, text: &str) -> Query {
        let year = |s: &str| s.trim().parse::<i32>().ok().filter(|y| (1900..=2100).contains(y));
        let years = match (year(&self.from), year(&self.to)) {
            (None, None) => None,
            (from, to) => Some((from.unwrap_or(1900), to.unwrap_or(2100))),
        };
        Query { text: text.trim().to_string(), machine: self.machine.clone(), genre: self.genre.clone(), years, status: self.availability.statuses(), type_ins_only: self.type_ins_only, most: 0 }
    }

    /// Whether any filter is on.
    pub fn any(&self) -> bool {
        *self != Filters::default()
    }
}

/// What the panel says about a source: what it is, and whether it's here.
#[derive(Clone, Debug)]
pub struct SourceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: String,
    pub size: u64,
    pub credit: String,
    pub installed: bool,
    /// Its version and date, once it's here.
    pub about: Option<String>,
    pub machines: &'static [&'static str],
}

/// "27 MB", or "4 KB" for the little ones.
pub fn size_words(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{} MB", (bytes as f64 / 1_000_000.0).round() as u64) } else { format!("{} KB", bytes.div_ceil(1000)) }
}

// ---------- Pictures ----------

/// A picture fetched for a screen, drawn: a Spectrum screen with its border, or another picture decoded.
pub fn load_image(path: &Path, border: Option<u8>) -> Result<ColorImage, String> {
    match crate::zxdb::picture(path, border)? {
        catalogue::Picture::Drawn(image) => Ok(image),
        catalogue::Picture::Encoded { bytes, .. } if bytes.starts_with(b"GIF8") => {
            let picture = crate::catalogue_gif::decode(&bytes)?;
            Ok(ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.pixels))
        }
        catalogue::Picture::Encoded { bytes, ending } => {
            let name = format!("picture.{ending}");
            let format = crate::pictures::detect(&name, &bytes).ok_or_else(|| tr("Limoniter can't show this kind of picture.").to_string())?;
            let picture = crate::pictures::decode_named(format, &name, &bytes)?;
            Ok(ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba))
        }
    }
}

enum Slot {
    Loading,
    /// Fetched and drawn, waiting for the window to turn it into a texture; None when it couldn't be.
    Done,
}

/// The pictures being fetched, one at a time, for what's on show. The window says which pictures it shows each
/// frame (`show`); `tick` fetches the first of those it hasn't got.
pub struct Thumbs {
    sources: Vec<Arc<dyn Source>>,
    wanted: Vec<(Key, Download)>,
    state: HashMap<Key, Slot>,
    job: Option<(Key, Job<ColorImage>)>,
    finished: Vec<(Key, Option<ColorImage>)>,
    /// What has been asked of the sources, for the tests to see.
    pub fetched: Vec<Key>,
}

impl Thumbs {
    pub fn new(sources: Vec<Arc<dyn Source>>) -> Thumbs {
        Thumbs { sources, wanted: Vec::new(), state: HashMap::new(), job: None, finished: Vec::new(), fetched: Vec::new() }
    }

    /// A picture that's on show now. Fetched in its turn, if it isn't here already.
    pub fn show(&mut self, key: Key, download: &Download) {
        if !self.state.contains_key(&key) && !self.wanted.iter().any(|(k, _)| *k == key) {
            self.wanted.push((key, download.clone()));
        }
    }

    /// Whether the picture has been fetched (or tried), so it needn't be asked for.
    pub fn known(&self, key: &Key) -> bool {
        matches!(self.state.get(key), Some(Slot::Done))
    }

    /// Hears from the fetch under way, and starts the next. Pictures not shown since the last tick are forgotten.
    pub fn tick(&mut self) {
        if let Some((key, job)) = &self.job
            && let Some(result) = job.result()
        {
            let key = *key;
            self.state.insert(key, Slot::Done);
            self.finished.push((key, result.ok()));
            self.job = None;
        }
        let wanted = std::mem::take(&mut self.wanted);
        if self.job.is_some() {
            return;
        }
        let Some((key, download)) = wanted.into_iter().find(|(k, _)| !self.state.contains_key(k)) else { return };
        let Some(source) = catalogue::source(&self.sources, key.0).cloned() else { return };
        self.state.insert(key, Slot::Loading);
        self.fetched.push(key);
        let border = download.border;
        self.job = Some((key, Job::start("catalogue-picture", move |progress| {
            let path = source.fetch_file(&download, progress)?;
            load_image(&path, border)
        })));
    }

    /// The pictures that have arrived since last asked, each with its picture or None if it couldn't be had.
    pub fn take_finished(&mut self) -> Vec<(Key, Option<ColorImage>)> {
        std::mem::take(&mut self.finished)
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

// ---------- The panel ----------

/// Getting a source under way.
pub struct Getting {
    pub source: &'static str,
    pub job: Job<()>,
}

/// The search box, the filters, the results and the sources.
pub struct PanelState {
    sources: Vec<Arc<dyn Source>>,
    pub query: String,
    pub filters: Filters,
    /// What was typed or chosen last, and when, for the wait before searching.
    seen: Query,
    changed: Instant,
    /// What the results are for, or are being looked for.
    asked: Option<Query>,
    search: Option<(Query, Job<Vec<Hit>>)>,
    pub hits: Vec<Hit>,
    /// How many of the hits are shown.
    pub shown: usize,
    pub problem: Option<String>,
    /// A search has finished for what's typed now.
    pub done: bool,
    pub infos: Vec<SourceInfo>,
    pub getting: Option<Getting>,
    /// What was said about each source last (why getting it failed, that it's here now).
    pub said: HashMap<&'static str, String>,
    /// A newer version of a source that's out, by source.
    pub updates: HashMap<&'static str, String>,
    checked: HashSet<&'static str>,
    checking: Option<(&'static str, Job<Option<String>>)>,
    genres: Vec<String>,
    genres_for: Vec<&'static str>,
    pub thumbs: Thumbs,
    /// The search box should have the keyboard.
    pub focus_search: bool,
    /// The person's own folders, looked through and matched to the sources (`collection.rs`).
    pub collection: crate::collection_panel::CollectionPanel,
}

impl PanelState {
    pub fn new(sources: Vec<Arc<dyn Source>>) -> PanelState {
        let mut state = PanelState {
            thumbs: Thumbs::new(sources.clone()),
            sources,
            query: String::new(),
            filters: Filters::default(),
            seen: Query::default(),
            changed: Instant::now(),
            asked: None,
            search: None,
            hits: Vec::new(),
            shown: PAGE,
            problem: None,
            done: false,
            infos: Vec::new(),
            getting: None,
            said: HashMap::new(),
            updates: HashMap::new(),
            checked: HashSet::new(),
            checking: None,
            genres: Vec::new(),
            genres_for: Vec::new(),
            focus_search: true,
            collection: crate::collection_panel::CollectionPanel::new(crate::collection::folder()),
        };
        state.refresh_infos();
        state
    }

    fn refresh_infos(&mut self) {
        self.infos = self
            .sources
            .iter()
            .map(|s| SourceInfo { id: s.id(), name: s.name(), summary: s.summary(), size: s.download_size(), credit: s.credit(), installed: s.installed(), about: s.about(), machines: s.machines() })
            .collect();
    }

    /// Whether any source is here to be searched.
    pub fn any_installed(&self) -> bool {
        self.infos.iter().any(|i| i.installed)
    }

    /// The machines the installed sources cover (Limoniter's ids), in the order they're first met, for the filter.
    pub fn machines(&self) -> Vec<&'static str> {
        let mut all: Vec<&'static str> = Vec::new();
        for info in self.infos.iter().filter(|i| i.installed && self.filters.source.is_none_or(|s| s == i.id)) {
            for m in info.machines {
                if !all.contains(m) {
                    all.push(m);
                }
            }
        }
        all
    }

    /// The genres of the sources searched, for the filter (read once, then kept).
    pub fn genres(&mut self) -> &[String] {
        let asked: Vec<&'static str> = self.infos.iter().filter(|i| i.installed && self.filters.source.is_none_or(|s| s == i.id)).map(|i| i.id).collect();
        if self.genres_for != asked {
            let mut all: Vec<String> = Vec::new();
            for source in self.sources.iter().filter(|s| asked.contains(&s.id())) {
                for genre in source.genres().unwrap_or_default() {
                    if !all.contains(&genre) {
                        all.push(genre);
                    }
                }
            }
            self.genres = all;
            self.genres_for = asked;
        }
        &self.genres
    }

    /// The query for what's typed and chosen now.
    pub fn wanted(&self) -> Query {
        self.filters.query(&self.query)
    }

    /// Whether there's anything to look for: some words, or a filter.
    fn worth_asking(&self) -> bool {
        let q = self.wanted();
        !q.text.is_empty() || q.machine.is_some() || q.genre.is_some() || q.years.is_some() || !q.status.is_empty() || q.type_ins_only
    }

    fn searched_sources(&self) -> Vec<Arc<dyn Source>> {
        self.sources.iter().filter(|s| self.filters.source.is_none_or(|id| id == s.id())).cloned().collect()
    }

    /// Does what's due: hears from the jobs, starts the search once typing has paused, starts the checks for a newer
    /// source. `now` is the time, so the tests can say it.
    pub fn tick(&mut self, now: Instant) {
        // Getting a source.
        if let Some(getting) = &self.getting
            && let Some(result) = getting.job.result()
        {
            let id = getting.source;
            match result {
                Ok(()) => {
                    let name = self.sources.iter().find(|s| s.id() == id).map_or(id, |s| s.name());
                    self.said.insert(id, tf!("{name} is ready."));
                    self.updates.remove(id);
                    self.asked = None;
                    self.genres_for.clear();
                }
                Err(why) => {
                    self.said.insert(id, why);
                }
            }
            self.getting = None;
            self.refresh_infos();
        }
        // The search.
        if let Some((query, job)) = &self.search
            && let Some(result) = job.result()
        {
            let query = query.clone();
            self.search = None;
            if self.asked.as_ref() == Some(&query) {
                match result {
                    Ok(hits) => {
                        self.hits = hits;
                        self.problem = None;
                    }
                    Err(why) => {
                        self.hits.clear();
                        self.problem = Some(why);
                    }
                }
                self.done = true;
            }
        }
        let want = self.wanted();
        if want != self.seen {
            self.seen = want.clone();
            self.changed = now;
            self.done = false;
        }
        if self.worth_asking() {
            if self.asked.as_ref() != Some(&want) && self.search.is_none() && now.saturating_duration_since(self.changed) >= WAIT {
                self.start_search(want);
            }
        } else if self.asked.is_some() || !self.hits.is_empty() {
            self.asked = None;
            self.hits.clear();
            self.problem = None;
            self.shown = PAGE;
        }
        // Looking for a newer copy of each source that's here, once each time the program runs (a source asks the web
        // at most as often as it allows).
        if self.checking.is_none() && self.getting.is_none() {
            let next = self.sources.iter().find(|s| s.installed() && !self.checked.contains(s.id())).cloned();
            if let Some(source) = next {
                self.checked.insert(source.id());
                let id = source.id();
                self.checking = Some((id, Job::start("catalogue-update-check", move |_| source.check_for_update())));
            }
        }
        if let Some((id, job)) = &self.checking
            && let Some(result) = job.result()
        {
            if let Ok(Some(version)) = result {
                self.updates.insert(id, version);
            }
            self.checking = None;
        }
        self.thumbs.tick();
        // The person's folders: once a look through them has finished, the collection is asked afresh.
        if self.collection.tick(&self.sources) {
            self.asked = None;
            self.refresh_infos();
        }
    }

    /// The panel's "Your collection" section; the entry the person asked to open, if any.
    pub fn draw_collection(&mut self, ui: &mut eframe::egui::Ui) -> Option<(i64, String)> {
        crate::collection_panel::draw(ui, &mut self.collection, &self.sources)
    }

    fn start_search(&mut self, query: Query) {
        self.asked = Some(query.clone());
        self.shown = PAGE;
        let sources = self.searched_sources();
        let asking = query.clone();
        self.search = Some((query, Job::start("catalogue-search", move |_| catalogue::search(&sources, &asking))));
    }

    /// Whether a search is waiting out the pause or running, so the window should look again soon.
    pub fn busy(&self) -> bool {
        self.search.is_some() || self.getting.is_some() || self.collection.busy() || self.checking.is_some() || self.thumbs.busy() || (self.worth_asking() && self.asked.as_ref() != Some(&self.wanted()))
    }

    /// Whether a search is under way, or waiting to start, for the "Searching…" line.
    pub fn searching(&self) -> bool {
        self.worth_asking() && !self.done
    }

    /// Shows another page of results.
    pub fn show_more(&mut self) {
        self.shown = (self.shown + PAGE).min(self.hits.len().max(PAGE));
    }

    /// The hits on show.
    pub fn visible(&self) -> &[Hit] {
        &self.hits[..self.shown.min(self.hits.len())]
    }

    /// Starts getting (or updating) a source on a thread.
    pub fn get(&mut self, id: &'static str) {
        if self.getting.is_some() {
            return;
        }
        let Some(source) = catalogue::source(&self.sources, id).cloned() else { return };
        self.said.remove(id);
        self.getting = Some(Getting { source: id, job: Job::start("catalogue-get", move |progress| source.fetch_or_update(progress)) });
        // Its progress is shown from the job's.
    }

    /// Asks the source being got to stop.
    pub fn stop_getting(&self) {
        if let Some(getting) = &self.getting {
            getting.job.progress.stop();
        }
    }

    /// Where getting has got to, in words.
    pub fn getting_words(&self) -> Option<String> {
        self.getting.as_ref().map(|g| g.job.progress.describe())
    }

    /// The fraction of the way through getting, when known.
    pub fn getting_fraction(&self) -> Option<f32> {
        self.getting.as_ref().and_then(|g| g.job.progress.fraction())
    }

    /// The source's name, from its id.
    pub fn name_of(&self, id: &str) -> String {
        self.infos.iter().find(|i| i.id == id).map_or_else(|| id.to_string(), |i| i.name.to_string())
    }

    /// Every source's credit, once each, for the panel's foot.
    pub fn credits(&self) -> Vec<String> {
        self.infos.iter().filter(|i| i.installed || self.getting.as_ref().is_some_and(|g| g.source == i.id)).map(|i| match &i.about { Some(about) => format!("{} ({about})", i.credit), None => i.credit.clone() }).collect()
    }
}

/// The line under a result: year, publisher, machine, and the source's name.
pub fn hit_line(hit: &Hit, source_name: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(year) = hit.year {
        parts.push(year.to_string());
    }
    if let Some(publisher) = &hit.publisher {
        parts.push(publisher.clone());
    }
    if let Some(machine) = &hit.machine {
        parts.push(machine.clone());
    }
    parts.push(source_name.to_string());
    parts.join(" \u{B7} ")
}

/// Whether a download is a screen worth a thumbnail.
pub fn is_screen(download: &Download) -> bool {
    matches!(download.kind, FileKind::RunningScreen | FileKind::LoadingScreen)
}

/// What a hit was found by, in words, when it's not simply its title.
pub fn why_words(hit: &Hit) -> Option<String> {
    use crate::catalogue::Why;
    match &hit.why {
        Why::Alias(name) => Some(tf!("also known as {name}")),
        Why::Author(name) => Some(tf!("by {name}")),
        Why::Publisher(name) => Some(tf!("published by {name}")),
        _ => None,
    }
}

#[cfg(test)]
#[path = "catalogue_panel_tests.rs"]
pub(crate) mod tests;
