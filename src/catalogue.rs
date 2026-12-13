//! Catalogues of old software, as one: the databases Limoniter can look titles up in, each a `Source`, with the
//! types they all answer in. ZXDB (the open database of Sinclair software, `zxdb.rs`) is the first; other machines'
//! databases come later as further sources, so everything that looks things up (the catalogue panel, an entry's page,
//! recognising a file that's opened, Load from paper, the agents' tool) talks to this module, never to one source.
//!
//! - **Finding**: `search` asks every source that's installed and covers the machine asked about, and merges what
//!   they find, best first. `recognise` asks them all what a file is, the ones on this computer first.
//! - **An entry** is known by its source and its number there (`Hit::source`, `Hit::id`); two sources' entries for the
//!   same game stay separate.
//! - **Machines** are Limoniter's own ids (`crate::running::Machine::id`: "spectrum48", "zx81", "next"...), so a
//!   filter means the same whichever source answers; each entry also keeps its source's own words for its machine.
//! - **Files** an entry points to are other people's: `Download::fetchable` says whether Limoniter may fetch one, and
//!   `Download::refused` says why not when it mayn't.
//! - **Long work** (getting a source, fetching a file) is given a `Progress` to report into and to be stopped by, and
//!   is run on a thread of its own with `Job::start`.
//!
//! Every source's data is someone's work: show `Source::credit` wherever it's shown.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};

/// A catalogue Limoniter can look things up in. Everything returns quickly except `fetch_or_update`,
/// `check_for_update` and `fetch_file`, which go to the web and belong on a worker thread (`Job::start`).
pub trait Source: Send + Sync {
    /// Its short name in entries' identities and settings ("zxdb"); never changes.
    fn id(&self) -> &'static str;
    /// Its name as shown ("ZXDB").
    fn name(&self) -> &'static str;
    /// The line shown wherever its data is, naming it and its licence.
    fn credit(&self) -> String;
    /// The machines it covers, as Limoniter's own ids.
    fn machines(&self) -> &'static [&'static str];
    /// Whether it's here to be asked (a database fetched and converted, for a source kept on this computer).
    fn installed(&self) -> bool;
    /// Whether it lives on the web rather than on this computer: those are asked after the ones here.
    fn online(&self) -> bool {
        false
    }
    /// Whether every question goes to the web, so it's asked only when the person has chosen it as the one catalogue
    /// to search, never along with the others (as typing a name in the panel, or the agents' tool, would).
    fn on_request_only(&self) -> bool {
        false
    }
    /// Gets it, or a newer copy of it, reporting into `progress` and stopping when asked.
    fn fetch_or_update(&self, progress: &Progress) -> Result<(), String>;
    /// Whether a newer copy than the one here is out: its version, if so. Asks the web at most as often as the
    /// source allows (ZXDB: once a month), answering None in between.
    fn check_for_update(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// What the source has about the one here: its version and when it was made, for the panel's footer.
    fn about(&self) -> Option<String> {
        None
    }
    /// What it is, in a sentence or two, for the panel's offer to get it (its licence included).
    fn summary(&self) -> String {
        self.credit()
    }
    /// About how many bytes getting it fetches, for the button ("Get ZXDB, 27 MB"); 0 when it isn't known.
    fn download_size(&self) -> u64 {
        0
    }

    /// Every genre it knows, in order, for a filter's list (`Query::genre`).
    fn genres(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    /// Titles found for a query, best first (`Hit::score`).
    fn search(&self, query: &Query) -> Result<Vec<Hit>, String>;
    /// Everything about one entry.
    fn entry(&self, id: i64) -> Result<Option<Entry>, String>;
    /// An author's or publisher's works.
    fn label(&self, id: i64) -> Result<Option<Label>, String>;
    /// What a file is, from its bytes and its name; the surest way found first (`Hit::why`).
    fn recognise(&self, bytes: &[u8], name: &str) -> Result<Vec<Hit>, String>;
    /// Fetches one of an entry's files into Limoniter's own folder (unpacking a zip), and says where it is.
    fn fetch_file(&self, download: &Download, progress: &Progress) -> Result<PathBuf, String>;

    /// The magazines it knows, for sources that know them.
    fn magazines(&self) -> Result<Vec<Magazine>, String> {
        Ok(Vec::new())
    }
    /// A magazine's issues, in the order they came out.
    fn issues(&self, _magazine: i64) -> Result<Vec<Issue>, String> {
        Ok(Vec::new())
    }
    /// One issue.
    fn issue(&self, _id: i64) -> Result<Option<Issue>, String> {
        Ok(None)
    }
    /// The issues that best fit a magazine's name (as read from a cover, so it may be a little wrong) and, when
    /// known, its number, year and month; best first.
    fn find_issue(&self, _magazine: &str, _number: Option<i32>, _year: Option<i32>, _month: Option<u32>) -> Result<Vec<Issue>, String> {
        Ok(Vec::new())
    }
    /// The programs printed in an issue to be typed in, in page order.
    fn type_ins(&self, _issue: i64) -> Result<Vec<TypeIn>, String> {
        Ok(Vec::new())
    }
    /// The issue a file (a magazine's PDF) was remembered as, by its checksum.
    fn recognise_issue(&self, _bytes: &[u8]) -> Result<Option<Issue>, String> {
        Ok(None)
    }
    /// Remembers that a file (a magazine's PDF) is an issue, once the person has said so, for next time.
    fn remember_issue(&self, _bytes: &[u8], _issue: i64) -> Result<(), String> {
        Ok(())
    }
    /// The person's own files that are this other source's entry, for "In your collection" on its page. Only the
    /// person's collection answers; each is a download of the collection's own, to be fetched from it.
    fn owned(&self, _source: &str, _entry: i64) -> Vec<Download> {
        Vec::new()
    }
}

/// What to look for. Empty text with a filter lists what the filter lets through, best known first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// Words from a title, an alternative title, an author's or a publisher's name.
    pub text: String,
    /// Only entries for this machine (Limoniter's id: "spectrum48", "spectrum128", "zx81"...).
    pub machine: Option<String>,
    /// Only entries whose genre starts with this ("Arcade Game" takes in "Arcade Game: Platform").
    pub genre: Option<String>,
    /// Only entries first out in these years, both included.
    pub years: Option<(i32, i32)>,
    /// Only entries with one of these statuses; empty for any.
    pub status: Vec<Status>,
    /// Only programs printed in a magazine or a book to be typed in.
    pub type_ins_only: bool,
    /// The most hits wanted; 0 for the source's own limit.
    pub most: usize,
}

/// One title found.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub source: &'static str,
    pub id: i64,
    pub title: String,
    pub year: Option<i32>,
    /// The first publisher of the first release.
    pub publisher: Option<String>,
    /// The machine in the source's own words ("ZX-Spectrum 48K").
    pub machine: Option<String>,
    /// The machines it runs on, as Limoniter's own ids; empty when Limoniter has none of them.
    pub machines: Vec<&'static str>,
    pub genre: Option<String>,
    pub availability: Availability,
    /// A picture to show beside it: its running screen, else its loading screen.
    pub screen: Option<Download>,
    /// How it was found.
    pub why: Why,
    /// For ordering: higher is better. Only comparable within one search.
    pub score: i64,
}

/// How a hit was found: what matched, for the list to say ("also known as…", "by…").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its title.
    Title,
    /// One of its other titles.
    Alias(String),
    /// An author's name.
    Author(String),
    /// A publisher's name.
    Publisher(String),
    /// Listed by the filters alone, with no words to match.
    Listed,
    /// The whole file's checksum and size are the source's own record of one of its files.
    Checksum,
    /// The file (or one inside it) was fetched by Limoniter before, from this entry.
    KnownFile,
    /// The file's name (or one inside it) is one of its files' names.
    FileName(String),
    /// A name on the tape's headers is its title.
    TapeName(String),
}

impl Why {
    /// How sure the finding is, from 3 (the very file) down to 0 (words matched).
    pub fn certainty(&self) -> u8 {
        match self {
            Why::Checksum | Why::KnownFile => 3,
            Why::FileName(_) => 2,
            Why::TapeName(_) => 1,
            _ => 0,
        }
    }
}

/// Whether an entry can be had, in general terms, with the source's own words for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    pub status: Status,
    /// The source's own words ("Distribution denied - still for sale").
    pub text: String,
}

impl Availability {
    /// Whether its programs may be fetched: not when its owner has said they mayn't be given away.
    pub fn programs_fetchable(&self) -> bool {
        self.status != Status::Denied
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Preserved, and its files may be had.
    Available,
    /// Preserved somewhere else, not by the source.
    Elsewhere,
    /// Its owner doesn't allow it to be given away (or it's still for sale).
    Denied,
    /// Never released (and not recovered since).
    NeverReleased,
    /// Released, but nobody has found a copy yet.
    Missing,
    /// Printed to be typed in, and nobody has typed it in yet.
    NotTypedIn,
    /// The source keeps it only as a duplicate of another entry.
    Duplicate,
    /// The source doesn't say.
    Unknown,
}

/// Everything about one entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub source: &'static str,
    pub id: i64,
    pub title: String,
    /// The machine in the source's own words.
    pub machine: Option<String>,
    /// The machines it runs on, as Limoniter's own ids.
    pub machines: Vec<&'static str>,
    /// The year it first came out.
    pub year: Option<i32>,
    pub genre: Option<String>,
    /// The most players at once.
    pub players: Option<u32>,
    pub language: Option<String>,
    pub availability: Availability,
    pub authors: Vec<Credit>,
    /// The first release (the original) first, then each re-release.
    pub releases: Vec<Release>,
    /// Its other titles.
    pub aliases: Vec<String>,
    pub downloads: Vec<Download>,
    /// Where magazines wrote about it, printed it or advertised it, by date.
    pub references: Vec<Reference>,
    pub relations: Vec<Relation>,
    pub remakes: Vec<Remake>,
    pub notes: Vec<Note>,
}

impl Entry {
    /// Its first release's publishers.
    pub fn publishers(&self) -> Vec<&LabelRef> {
        self.releases.first().map(|r| r.publishers.iter().collect()).unwrap_or_default()
    }

    /// Its screens, inlays and other pictures, in the order the source keeps them.
    pub fn pictures(&self) -> Vec<&Download> {
        self.downloads.iter().filter(|d| d.kind.is_picture()).collect()
    }

    /// The picture to show for it: its running screen, else its loading screen.
    pub fn screen(&self) -> Option<&Download> {
        let first = |kind| self.downloads.iter().find(|d| d.kind == kind);
        first(FileKind::RunningScreen).or_else(|| first(FileKind::LoadingScreen))
    }

    /// Its programs (tapes, snapshots, disks...) that may be fetched.
    pub fn programs(&self) -> Vec<&Download> {
        self.downloads.iter().filter(|d| d.kind.is_program() && d.fetchable).collect()
    }
}

/// A person, a team or a company, by its number in the source and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelRef {
    pub id: i64,
    pub name: String,
}

/// An author of an entry: who, the team they were in for it, and what they did (code, graphics, music...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub label: LabelRef,
    pub team: Option<LabelRef>,
    pub roles: Vec<String>,
}

/// One release: the original is number 0, re-releases count up from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub number: i64,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    pub publishers: Vec<LabelRef>,
    /// Its price as written ("£5.95"; the amount and the currency's code for currencies without a sign here).
    pub price: Option<String>,
}

/// A file an entry points to: a tape, a screen, an inlay's scan, its instructions...
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// The source's number for it.
    pub id: i64,
    /// The entry it belongs to.
    pub entry: i64,
    pub kind: FileKind,
    /// The kind in the source's own words ("Tape image").
    pub kind_text: String,
    pub machine: Option<String>,
    pub size: Option<u64>,
    /// Its MD5 checksum, in lower-case hex, when the source records one.
    pub md5: Option<String>,
    /// Where the source says it is, as it says it.
    pub link: String,
    /// Its web address, when there's one Limoniter knows.
    pub url: Option<String>,
    /// Its file name.
    pub name: String,
    /// Whether Limoniter may fetch it (and can).
    pub fetchable: bool,
    /// Why it mayn't be fetched, when it mayn't.
    pub refused: Option<String>,
    /// Which release it's from (0 the original).
    pub release: i64,
    pub year: Option<i32>,
    /// A demo, not the whole program.
    pub demo: bool,
    /// For a Spectrum screen: the border's colour (0 to 7).
    pub border: Option<u8>,
    /// The source's note on it ("(different)", "ULAplus version").
    pub comments: Option<String>,
}

/// What a file is for, in general terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Tape,
    Snapshot,
    Disk,
    /// A cartridge's or a ROM's dump.
    Cartridge,
    /// An archive of a program's files.
    Archive,
    LoadingScreen,
    RunningScreen,
    OpeningScreen,
    /// An inlay, a cover or a scan of the cassette or the box.
    Inlay,
    Instructions,
    Map,
    Advert,
    Music,
    /// Pokes for infinite lives and the like.
    Pokes,
    SourceCode,
    /// A web page about it rather than a file.
    Link,
    Other,
}

impl FileKind {
    /// A program, to load or run: what a denied entry's owner doesn't allow to be given away.
    pub fn is_program(self) -> bool {
        matches!(self, FileKind::Tape | FileKind::Snapshot | FileKind::Disk | FileKind::Cartridge | FileKind::Archive | FileKind::SourceCode)
    }

    pub fn is_picture(self) -> bool {
        matches!(self, FileKind::LoadingScreen | FileKind::RunningScreen | FileKind::OpeningScreen | FileKind::Inlay | FileKind::Advert | FileKind::Map)
    }
}

/// Where a magazine mentioned an entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// What it was, in the source's words: "Review", "Type-in", "Advert"...
    pub kind: String,
    pub type_in: bool,
    pub magazine_id: i64,
    pub magazine: String,
    pub issue_id: i64,
    /// The issue as named ("17", "Christmas Special 1984/85").
    pub issue: String,
    pub year: Option<i32>,
    pub month: Option<u32>,
    /// The printed page number (0 when not known).
    pub page: u32,
    /// The web address of that page's scan, when the magazine's pages are scanned one by one.
    pub page_url: Option<String>,
    /// The web address of the whole issue's PDF, when there is one.
    pub issue_pdf: Option<String>,
    /// Where it first appeared (a type-in printed first here, say).
    pub original: bool,
}

/// How two entries are related, from this one's side ("Inspired by", "Mod(s)"...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub kind: String,
    pub entry: i64,
    pub title: String,
}

/// A modern remake on another machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remake {
    pub title: String,
    /// Its web address, when there's one.
    pub url: Option<String>,
    pub authors: Option<String>,
    pub platforms: Option<String>,
    pub years: Option<String>,
}

/// A note on an entry: awards, known errors, remarks...
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub kind: String,
    pub text: String,
}

/// An author or a publisher, and what they made or published.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub source: &'static str,
    pub id: i64,
    pub name: String,
    /// "Person", "Nickname", "Company"...
    pub kind: Option<String>,
    pub country: Option<String>,
    pub wikipedia: Option<String>,
    pub site: Option<String>,
    /// Their works, as author (`Why::Author`) or publisher (`Why::Publisher`), by year.
    pub works: Vec<Hit>,
}

/// A magazine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Magazine {
    pub source: &'static str,
    pub id: i64,
    pub name: String,
    /// The country's code (ISO 3166: "GB", "ES").
    pub country: Option<String>,
    /// The language's code (ISO 639-1: "en").
    pub language: Option<String>,
    /// "Paper", "Electronic"... in the source's words.
    pub kind: Option<String>,
    pub site: Option<String>,
    pub issues: u32,
}

/// One issue of a magazine.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub source: &'static str,
    pub id: i64,
    pub magazine_id: i64,
    pub magazine: String,
    pub number: Option<i32>,
    pub volume: Option<i32>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    /// A special issue's name ("Christmas Special 1984/85").
    pub special: Option<String>,
    /// A supplement's name ("Playing Tips Special").
    pub supplement: Option<String>,
    /// The page the cover is (1 unless the scans start elsewhere).
    pub cover_page: u32,
    /// The web address of the whole issue's PDF, when there is one.
    pub pdf: Option<String>,
    /// The web address of an English translation's PDF, when there is one.
    pub translation: Option<String>,
    /// The web address of a page's scan, with `{pN}` where the page number goes, padded to N digits; see `page_scan`.
    pub page_pattern: Option<String>,
    /// Other files for the issue: its cover, contents, covertape, an electronic magazine's own files.
    pub files: Vec<Download>,
}

impl Issue {
    /// The web address of a page's scan, when the pages are scanned one by one.
    pub fn page_scan(&self, page: u32) -> Option<String> {
        let pattern = self.page_pattern.as_deref()?;
        let start = pattern.find("{p")?;
        let end = start + pattern[start..].find('}')?;
        let width: usize = pattern[start + 2..end].parse().unwrap_or(1);
        Some(format!("{}{page:0width$}{}", &pattern[..start], &pattern[end + 1..]))
    }

    /// The issue as named: its number (with its volume), or the special issue's or supplement's name.
    pub fn name(&self) -> String {
        let mut name = match (self.volume, self.number) {
            (Some(volume), Some(number)) => crate::i18n::tf!("volume {volume}, number {number}"),
            (None, Some(number)) => number.to_string(),
            _ => String::new(),
        };
        for extra in [&self.special, &self.supplement].into_iter().flatten() {
            if !name.is_empty() {
                name.push_str(", ");
            }
            name.push_str(extra);
        }
        name
    }

    /// When it came out, in words ("March 1984").
    pub fn date(&self) -> String {
        date_words(self.year, self.month, self.day)
    }
}

/// A picture fetched, ready to show: a Spectrum screen drawn, or another picture's bytes as they are (GIF, PNG,
/// JPEG), with its ending, for the window to decode.
#[derive(Clone)]
pub enum Picture {
    Drawn(eframe::egui::ColorImage),
    Encoded { bytes: Vec<u8>, ending: String },
}

/// A program printed in a magazine to be typed in, with the page it starts on.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeIn {
    pub page: u32,
    /// What the source calls the reference ("Type-in", "BASIC"...).
    pub kind: String,
    pub entry: Entry,
}

/// The English names of the months, for the web addresses magazines' scans are at (never translated).
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A month's name in the person's language (each written out, so that the translations' catalogue finds them).
pub fn month_word(month: u32) -> Option<&'static str> {
    use crate::i18n::tr;
    Some(match month {
        1 => tr("January"),
        2 => tr("February"),
        3 => tr("March"),
        4 => tr("April"),
        5 => tr("May"),
        6 => tr("June"),
        7 => tr("July"),
        8 => tr("August"),
        9 => tr("September"),
        10 => tr("October"),
        11 => tr("November"),
        12 => tr("December"),
        _ => return None,
    })
}

/// A date as much of it as is known, in words: "1984", "March 1984", "3 March 1984".
pub fn date_words(year: Option<i32>, month: Option<u32>, day: Option<u32>) -> String {
    let month_name = month.and_then(month_word).map(str::to_string);
    match (year, month_name, day) {
        (Some(y), Some(m), Some(d)) => crate::i18n::tf!("{d} {m} {y}"),
        (Some(y), Some(m), None) => crate::i18n::tf!("{m} {y}"),
        (Some(y), None, _) => y.to_string(),
        (None, Some(m), _) => m,
        _ => String::new(),
    }
}

// ---------- Asking every source ----------

/// The catalogues Limoniter has, kept in Limoniter's data folder: one shared set for the whole program, so a source's
/// open database is opened once.
pub fn all() -> &'static [Arc<dyn Source>] {
    static ALL: OnceLock<Vec<Arc<dyn Source>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut sources: Vec<Arc<dyn Source>> = Vec::new();
        if let Some(folder) = crate::zxdb::folder() {
            sources.push(Arc::new(crate::zxdb::Zxdb::new(folder)));
        }
        if let Some(folder) = crate::atari_legend::folder() {
            sources.push(Arc::new(crate::atari_legend::AtariLegend::new(folder)));
        }
        if let Some(folder) = crate::catalogue_dat::folder() {
            sources.push(Arc::new(crate::catalogue_dat::DatSource::new(folder)));
        }
        if let Some(folder) = crate::collection::folder() {
            sources.push(Arc::new(crate::collection::Collection::new(folder)));
        }
        if let Some(folder) = crate::scene::folder() {
            sources.push(Arc::new(crate::scene::Scene::new(folder)));
        }
        sources
    })
}

/// The source with this id among these.
pub fn source<'a>(sources: &'a [Arc<dyn Source>], id: &str) -> Option<&'a Arc<dyn Source>> {
    sources.iter().find(|s| s.id() == id)
}

/// Searches every installed source whose machines fit the query's, and merges what they find, best first. A source
/// that fails doesn't hide the others' hits; it's an error only when every source asked failed.
pub fn search(sources: &[Arc<dyn Source>], query: &Query) -> Result<Vec<Hit>, String> {
    // A catalogue that's asked only on request is asked when it's the only one given.
    let alone = sources.len() == 1;
    let asked: Vec<&Arc<dyn Source>> = sources.iter().filter(|s| (alone || !s.on_request_only()) && s.installed() && query.machine.as_deref().is_none_or(|m| s.machines().contains(&m))).collect();
    let mut hits = Vec::new();
    let mut problem = None;
    let mut answered = false;
    for source in asked {
        match source.search(query) {
            Ok(found) => {
                answered = true;
                hits.extend(found);
            }
            Err(e) => problem = problem.or(Some(e)),
        }
    }
    if !answered && let Some(problem) = problem {
        return Err(problem);
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    if query.most > 0 {
        hits.truncate(query.most);
    }
    Ok(hits)
}

/// What a file is, asking every installed source (those on this computer first); the surest findings first.
pub fn recognise(sources: &[Arc<dyn Source>], bytes: &[u8], name: &str) -> Vec<Hit> {
    let mut asked: Vec<&Arc<dyn Source>> = sources.iter().filter(|s| s.installed()).collect();
    asked.sort_by_key(|s| s.online());
    let mut hits: Vec<Hit> = asked.iter().flat_map(|s| s.recognise(bytes, name).unwrap_or_default()).collect();
    // Stable, so each source's own order stays within the same certainty.
    hits.sort_by_key(|h| std::cmp::Reverse(h.why.certainty()));
    hits
}

// ---------- Long work ----------

/// What long work is doing, for a progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Starting,
    /// Fetching from the web: `done` of `total` bytes.
    Fetching,
    /// Reading what was fetched into Limoniter's own form: `done` of `total` bytes.
    Converting,
    /// Making the indexes that searches use (no amounts).
    Indexing,
    Finished,
}

/// Long work's progress, shared with the window that shows it; and the window's way to stop it.
#[derive(Debug, Default)]
pub struct Progress {
    stage: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
}

impl Progress {
    pub fn stage(&self) -> Stage {
        match self.stage.load(Ordering::Relaxed) {
            1 => Stage::Fetching,
            2 => Stage::Converting,
            3 => Stage::Indexing,
            4 => Stage::Finished,
            _ => Stage::Starting,
        }
    }

    /// Moves on to a stage, with how much it has to do (0 when not known).
    pub fn begin(&self, stage: Stage, total: u64) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.stage.store(stage as u8, Ordering::Relaxed);
    }

    pub fn set_done(&self, done: u64) {
        self.done.store(done, Ordering::Relaxed);
    }

    /// How much is done and of how much (0 when not known).
    pub fn amounts(&self) -> (u64, u64) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }

    /// How far through the stage, from 0 to 1, when that's known.
    pub fn fraction(&self) -> Option<f32> {
        let (done, total) = self.amounts();
        (total > 0).then(|| (done as f64 / total as f64).min(1.0) as f32)
    }

    /// Asks the work to stop; it stops soon, leaving nothing half-made.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The stage in words, with the amounts when known ("Fetching: 12.3 of 27.2 MB").
    pub fn describe(&self) -> String {
        let (done, total) = self.amounts();
        let mb = |n: u64| format!("{:.1}", n as f64 / 1_000_000.0);
        let stage = match self.stage() {
            Stage::Starting => crate::i18n::tr("Starting…"),
            Stage::Fetching => crate::i18n::tr("Fetching"),
            Stage::Converting => crate::i18n::tr("Converting"),
            Stage::Indexing => crate::i18n::tr("Making the indexes…"),
            Stage::Finished => crate::i18n::tr("Finished."),
        };
        match self.stage() {
            Stage::Fetching | Stage::Converting if total > 0 => crate::i18n::tf!("{stage}: {} of {} MB", mb(done), mb(total)),
            Stage::Fetching | Stage::Converting => crate::i18n::tf!("{stage}: {} MB", mb(done)),
            _ => stage.to_string(),
        }
    }
}

/// Long work on a thread of its own, its progress shared: the window polls `result` each frame.
pub struct Job<T> {
    pub progress: Arc<Progress>,
    answer: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Job<T> {
    /// Starts `work` on a thread named `name`.
    pub fn start(name: &str, work: impl FnOnce(&Progress) -> Result<T, String> + Send + 'static) -> Job<T> {
        let progress = Arc::new(Progress::default());
        let (send, answer) = channel();
        let shared = progress.clone();
        let started = std::thread::Builder::new().name(name.into()).spawn(move || {
            let result = work(&shared);
            shared.begin(Stage::Finished, 0);
            let _ = send.send(result);
        });
        if let Err(e) = started {
            let (send, failed) = channel();
            let _ = send.send(Err(crate::i18n::tf!("The work couldn't be started: {e}")));
            return Job { progress, answer: failed };
        }
        Job { progress, answer }
    }

    /// The work's answer once it has finished; None while it's still going.
    pub fn result(&self) -> Option<Result<T, String>> {
        match self.answer.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(crate::i18n::tr("The work stopped unexpectedly.").to_string())),
        }
    }
}

#[cfg(test)]
#[path = "catalogue_tests.rs"]
mod tests;
