//! What an entry's page (a tab) knows and does, apart from how it's drawn (`catalogue_host.rs`): the entry or the
//! author's or publisher's works it shows, where it has been (a trail to go back along), what each of its files
//! offers (fetching nothing from an entry whose owner doesn't allow it), and the fetch under way.

use crate::catalogue::{self, Download, Entry, FileKind, Job, Label, Reference, Source, Status};
use crate::catalogue_panel::Thumbs;
use crate::i18n::{tf, tr};
use std::path::PathBuf;
use std::sync::Arc;

/// Something a page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Entry(&'static str, i64),
    /// An author's or a publisher's works.
    Label(&'static str, i64),
}

impl Target {
    pub fn source(&self) -> &'static str {
        match self {
            Target::Entry(s, _) | Target::Label(s, _) => s,
        }
    }
}

/// What the page holds now.
pub enum Content {
    Loading,
    Entry(Box<Entry>),
    Label(Box<Label>),
    Failed(String),
}

/// What's to be done with a file once it has been fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Opened in Limoniter, as any such file opens.
    Open,
    /// Run on the machine it's for.
    Run,
    /// An issue's PDF, opened at this page when the page is known (see `open_issue_pdf`).
    OpenIssue(Option<u32>),
    /// Sent to this device (its number in the list of devices).
    Send(usize),
}

/// A fetch under way, or just done.
pub struct Fetching {
    pub download: Download,
    pub then: Then,
    pub job: Job<PathBuf>,
}

/// A fetch that has finished.
pub struct Fetched {
    pub then: Then,
    pub result: Result<PathBuf, String>,
    /// For a Spectrum tape listed for the 128K: that Spectrum, with the catalogue's name (see `tape_model`).
    pub model: Option<(crate::tape_model::Model, String)>,
}

/// What one file of an entry offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub download: Download,
    /// It may be fetched and opened in Limoniter.
    pub open: bool,
    /// It's a program that can be run.
    pub run: bool,
    /// It's a program that can be sent to a device.
    pub send: bool,
    /// Why nothing is offered, when nothing is.
    pub why_not: Option<String>,
}

/// What each of the entry's files offers. A program whose owner doesn't allow it to be given away (or any file that
/// can't be fetched) offers nothing, and says why.
pub fn offers(entry: &Entry) -> Vec<Offer> {
    entry
        .downloads
        .iter()
        .map(|d| {
            let fetch = d.fetchable && d.kind != FileKind::Link;
            let program = fetch && d.kind.is_program();
            let runs = program && matches!(d.kind, FileKind::Tape | FileKind::Snapshot | FileKind::Disk);
            let why_not = if fetch { None } else { Some(d.refused.clone().unwrap_or_else(|| tr("Limoniter can't fetch this file.").to_string())) };
            Offer { download: d.clone(), open: fetch, run: runs, send: program, why_not }
        })
        .collect()
}

/// A sentence saying why an entry's programs aren't offered, when its owner doesn't allow them to be given away.
pub fn denied_words(entry: &Entry) -> Option<String> {
    if entry.availability.status != Status::Denied {
        return None;
    }
    Some(if entry.availability.text.is_empty() { tr("Its owner doesn't allow its programs to be given away, so none is offered here.").to_string() } else { tf!("{}: its owner doesn't allow its programs to be given away, so none is offered here.", entry.availability.text) })
}

/// A file as a download of its own (an issue's PDF, a page's scan), with the name it's kept under.
pub fn plain_download(name: &str, address: &str) -> Download {
    Download {
        id: 0,
        entry: 0,
        kind: FileKind::Other,
        kind_text: String::new(),
        machine: None,
        size: None,
        md5: None,
        link: address.to_string(),
        url: Some(address.to_string()),
        name: name.to_string(),
        fetchable: true,
        refused: None,
        release: 0,
        year: None,
        demo: false,
        border: None,
        comments: None,
    }
}

/// The ending of a web address's file ("pdf", "jpg"), when it has a sensible one.
fn address_ending(address: &str) -> Option<String> {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let last = path.rsplit('/').next().unwrap_or(path);
    let ending = last.rsplit_once('.')?.1.to_ascii_lowercase();
    (!ending.is_empty() && ending.len() <= 4 && ending.chars().all(|c| c.is_ascii_alphanumeric())).then_some(ending)
}

/// What a magazine's issue or one of its pages is kept under: the magazine, issue and page, in a name that's safe.
pub fn issue_file_name(reference: &Reference, page: bool) -> String {
    let address = if page { reference.page_url.as_deref() } else { reference.issue_pdf.as_deref() }.unwrap_or_default();
    let ending = address_ending(address).unwrap_or_else(|| if page { "jpg".to_string() } else { "pdf".to_string() });
    let stem = if page { format!("{} {} page {}", reference.magazine, reference.issue, reference.page) } else { format!("{} {}", reference.magazine, reference.issue) };
    format!("{}.{ending}", crate::zxdb::safe_name(&stem).trim_matches('_'))
}

/// The page of an entry or of someone's works.
pub struct EntryPage {
    sources: Vec<Arc<dyn Source>>,
    pub target: Target,
    /// Where the page has been, the one before last.
    pub trail: Vec<Target>,
    pub content: Content,
    load: Option<Job<Content>>,
    /// The entry's pictures, fetched one at a time as they're shown.
    pub pictures: Thumbs,
    pub fetching: Option<Fetching>,
    /// What was last said about a fetch (why it failed).
    pub said: Option<String>,
    /// The person's own files that are this entry (the collection, `collection.rs`): shown as "In your collection".
    pub owned: Vec<Download>,
    /// The search for this entry in the demoscene archive, once the person has asked for it (`scene_find.rs`).
    pub finder: crate::scene_find::Finder,
}

impl EntryPage {
    pub fn new(sources: Vec<Arc<dyn Source>>, target: Target) -> EntryPage {
        let mut page = EntryPage { pictures: Thumbs::new(sources.clone()), sources, target, trail: Vec::new(), content: Content::Loading, load: None, fetching: None, said: None, owned: Vec::new(), finder: Default::default() };
        page.load_target();
        page
    }

    fn load_target(&mut self) {
        let target = self.target;
        let Some(source) = catalogue::source(&self.sources, target.source()).cloned() else {
            self.content = Content::Failed(tr("That catalogue isn't here any more.").to_string());
            return;
        };
        self.content = Content::Loading;
        self.owned.clear();
        self.finder = Default::default();
        self.load = Some(Job::start("catalogue-entry", move |_| {
            Ok(match target {
                Target::Entry(_, id) => match source.entry(id) {
                    Ok(Some(entry)) => Content::Entry(Box::new(entry)),
                    Ok(None) => Content::Failed(tr("The catalogue has nothing with that number.").to_string()),
                    Err(e) => Content::Failed(e),
                },
                Target::Label(_, id) => match source.label(id) {
                    Ok(Some(label)) => Content::Label(Box::new(label)),
                    Ok(None) => Content::Failed(tr("The catalogue has nobody with that number.").to_string()),
                    Err(e) => Content::Failed(e),
                },
            })
        }));
    }

    /// Goes to another page, keeping this one to come back to.
    pub fn go(&mut self, target: Target) {
        if target == self.target {
            return;
        }
        self.trail.push(self.target);
        self.target = target;
        self.pictures = Thumbs::new(self.sources.clone());
        self.said = None;
        self.load_target();
    }

    /// Goes back to the page before.
    pub fn back(&mut self) {
        if let Some(target) = self.trail.pop() {
            self.target = target;
            self.pictures = Thumbs::new(self.sources.clone());
            self.said = None;
            self.load_target();
        }
    }

    /// The source on show.
    pub fn source(&self) -> Option<&Arc<dyn Source>> {
        catalogue::source(&self.sources, self.target.source())
    }

    /// The credit of the source whose data is shown.
    pub fn credit(&self) -> String {
        self.source().map(|s| s.credit()).unwrap_or_default()
    }

    /// Hears from the work under way. Returns a fetch that has just finished.
    pub fn tick(&mut self) -> Option<Fetched> {
        if let Some(job) = &self.load
            && let Some(result) = job.result()
        {
            self.content = result.unwrap_or_else(Content::Failed);
            self.load = None;
            // Asking the collection is a quick question of its own small database.
            if let (Content::Entry(_), Target::Entry(source, id)) = (&self.content, self.target) {
                self.owned = self.sources.iter().filter(|s| s.installed()).flat_map(|s| s.owned(source, id)).collect();
            }
        }
        self.pictures.tick();
        self.finder.tick();
        let done = self.fetching.as_ref().and_then(|f| f.job.result());
        let result = done?;
        let fetching = self.fetching.take()?;
        self.said = result.as_ref().err().cloned();
        // The file's own machine, else its title's, says which Spectrum a tape is for.
        let (title_words, ids) = match &self.content {
            Content::Entry(entry) => (entry.machine.clone(), entry.machines.clone()),
            _ => (None, Vec::new()),
        };
        let words = fetching.download.machine.clone().or(title_words);
        let source = self.source().map(|s| s.name().to_string()).unwrap_or_default();
        let model = crate::tape_model::from_catalogue(words.as_deref(), &ids, &fetching.download.name).map(|model| (model, source));
        Some(Fetched { then: fetching.then, result, model })
    }

    /// Whether anything is still being worked at.
    pub fn busy(&self) -> bool {
        self.load.is_some() || self.fetching.is_some() || self.pictures.busy() || self.finder.busy()
    }

    /// Starts fetching a file, to be opened, run or sent when it's here. Only one at a time.
    pub fn fetch(&mut self, download: Download, then: Then) {
        self.fetch_from(self.target.source(), download, then);
    }

    /// The same for a file of a named source (a page's scan, an issue's PDF).
    pub fn fetch_from(&mut self, source: &'static str, download: Download, then: Then) {
        if self.fetching.is_some() {
            return;
        }
        let Some(source) = catalogue::source(&self.sources, source).cloned() else { return };
        self.said = None;
        let asked = download.clone();
        self.fetching = Some(Fetching { download, then, job: Job::start("catalogue-fetch", move |progress| source.fetch_file(&asked, progress)) });
    }

    /// Looks for this entry in the demoscene archive (when the person asks), listing what may be it.
    pub fn find_in_scene(&mut self) {
        if let Content::Entry(entry) = &self.content
            && let Some(wanted) = crate::scene_find::wanted(entry)
        {
            self.finder.start(&self.sources, wanted);
        }
    }

    /// Asks the fetch under way to stop.
    pub fn stop(&self) {
        if let Some(f) = &self.fetching {
            f.job.progress.stop();
        }
    }
}

/// The magazine references of an entry grouped by what they were ("Type-in" first), each kind's in the order given.
pub fn grouped_references(entry: &Entry) -> Vec<(String, Vec<&Reference>)> {
    let mut groups: Vec<(String, Vec<&Reference>)> = Vec::new();
    for reference in &entry.references {
        match groups.iter_mut().find(|(k, _)| *k == reference.kind) {
            Some((_, list)) => list.push(reference),
            None => groups.push((reference.kind.clone(), vec![reference])),
        }
    }
    groups.sort_by_key(|(kind, list)| (!list.iter().any(|r| r.type_in), kind.clone()));
    groups
}

#[cfg(test)]
#[path = "catalogue_entry_tests.rs"]
pub(crate) mod tests;
