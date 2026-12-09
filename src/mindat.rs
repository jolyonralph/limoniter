//! mindat.org localities on the map: mindat's locality outlines searched by name or number, and one fetched as
//! GeoJSON to open as a new map or add to the one in front (mindat's polygon API, agreed with the mindat.org session).
//!
//! Kept polite as mindat asks: a search goes only once typing has stopped for 300 ms and only from 2 characters,
//! answers are remembered for the session, and fetched outlines are kept on disk for a day. Only runs while "Online
//! map services" is on (the map makes a `Finder` only then). No window here; requests go through `mindat_web`.

use crate::geo_formats::{Feat, G};
use crate::mindat_web::{Answer, Progress, Server, Web};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const CREDIT: &str = "\u{A9} mindat.org";
pub const CREDIT_LINK: &str = "https://www.mindat.org/";
/// Results asked for at a time.
pub const PAGE: u64 = 25;
/// The shortest name searched for.
pub const SHORTEST: usize = 2;
/// How long typing must have stopped before a search goes.
pub const QUIET: Duration = Duration::from_millis(300);
/// How long a fetched outline is kept on disk.
pub const KEEP_SECS: u64 = 24 * 3600;

/// One locality a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Locality {
    pub id: u64,
    pub name: String,
    /// Its whole place: "Cornwall, England, UK".
    pub path: String,
    /// West, south, east, north.
    pub bbox: Option<[f64; 4]>,
    /// "Polygon", "MultiPolygon"...
    pub geometry: String,
    /// mindat's outline is approximate.
    pub estimated: bool,
    /// mindat only has the locality's box.
    pub bounds_only: bool,
    pub url: String,
    /// Where its outline is fetched from.
    pub gjson: String,
}

impl Locality {
    /// A locality known only by its number (a link, or a search by number before its answer).
    pub fn numbered(id: u64) -> Locality {
        Locality { id, name: crate::i18n::tf!("Locality {id}"), path: String::new(), bbox: None, geometry: String::new(), estimated: false, bounds_only: false, url: format!("https://www.mindat.org/loc-{id}.html"), gjson: String::new() }
    }
}

/// One page of a search's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub total: u64,
    pub offset: u64,
    pub more: bool,
    pub results: Vec<Locality>,
}

/// What's typed, as it will be asked: a number is a locality's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Id(u64),
    Name(String),
}

/// What a search box's text asks for, or None while it's too short.
pub fn asked(text: &str) -> Option<Asked> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        return text.parse().ok().filter(|id| *id > 0).map(Asked::Id);
    }
    (text.chars().count() >= SHORTEST).then_some(Asked::Name(text))
}

/// The address of a search, or None if the text is too short to search for.
pub fn search_url(server: &Server, text: &str, offset: u64) -> Option<String> {
    let what = match asked(text)? {
        Asked::Id(id) => format!("id={id}"),
        Asked::Name(name) => format!("q={}", crate::mindat_web::encode(&name)),
    };
    Some(server.url(&format!("/loc_polygon_search.php?{what}&limit={PAGE}&offset={offset}")))
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(|f| f.as_bool().unwrap_or_else(|| f.as_i64().is_some_and(|n| n != 0)))
}

/// What a search answered.
pub fn parse_page(answer: &Answer) -> Result<Page, String> {
    if answer.status == 400 && answer.error().is_some_and(|(code, _)| code == "query_too_short") {
        return Err(crate::i18n::tf!("Type at least {SHORTEST} letters, or a locality's number."));
    }
    if answer.status != 200 {
        return Err(answer.problem());
    }
    let value: Value = serde_json::from_slice(&answer.body).map_err(|_| crate::i18n::tr("mindat.org's answer wasn't one Limoniter could read.").to_string())?;
    let list = value.get("results").and_then(Value::as_array).ok_or_else(|| crate::i18n::tr("mindat.org's answer wasn't one Limoniter could read.").to_string())?;
    let mut results = Vec::new();
    for item in list {
        let Some(id) = number(item.get("id")).filter(|n| *n >= 1.0).map(|n| n as u64) else { continue };
        let bbox = item.get("bbox").and_then(Value::as_array).and_then(|b| {
            let n: Vec<f64> = b.iter().filter_map(|v| number(Some(v))).collect();
            (n.len() == 4 && n[0] <= n[2] && n[1] <= n[3] && n[0] >= -180.0 && n[2] <= 180.0 && n[1] >= -90.0 && n[3] <= 90.0).then_some([n[0], n[1], n[2], n[3]])
        });
        let name = match text(item, "name") {
            n if n.is_empty() => text(item, "path").split(',').next().unwrap_or_default().trim().to_string(),
            n => n,
        };
        results.push(Locality { id, name, path: text(item, "path"), bbox, geometry: text(item, "geometry"), estimated: flag(item, "estimated"), bounds_only: flag(item, "bounds_only"), url: text(item, "url"), gjson: text(item, "gjson") });
    }
    let total = number(value.get("total")).map_or(results.len() as u64, |n| n as u64);
    let offset = number(value.get("offset")).map_or(0, |n| n as u64);
    let more = value.get("more").and_then(Value::as_bool).unwrap_or(offset + (results.len() as u64) < total);
    Ok(Page { total, offset, more, results })
}

/// An outline's address with `format=feature`, which mindat needs to give a Feature with its properties (without it
/// the same address is the old download its own editors use).
pub fn with_feature_format(url: &str) -> String {
    let (before, fragment) = url.split_once('#').map_or((url, ""), |(b, f)| (b, f));
    let has = before.split_once('?').is_some_and(|(_, query)| query.split('&').any(|part| part == "format=feature"));
    let mut out = if has { before.to_string() } else if before.contains('?') { format!("{before}&format=feature") } else { format!("{before}?format=feature") };
    if !fragment.is_empty() {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

/// The locality number in an outline's address (`/gjson-840.html`).
pub fn id_in(url: &str) -> Option<u64> {
    let after = url.split("/gjson-").nth(1)?;
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Where a locality's outline is fetched: its `gjson` as the search gave it, with `format=feature` added if it
/// isn't there, asked of the server the search went to (so mindat's test server answers for itself). An address
/// that isn't an outline's is not used: the outline is then asked for by number.
pub fn export_url(server: &Server, locality: &Locality) -> String {
    let path = locality.gjson.find("://").map_or(locality.gjson.as_str(), |at| {
        let rest = &locality.gjson[at + 3..];
        rest.find('/').map_or("", |slash| &rest[slash..])
    });
    if path.starts_with("/gjson-") && id_in(path).is_some() {
        with_feature_format(&server.url(path))
    } else {
        outline_url(server, locality.id)
    }
}

/// A locality's outline by its number.
pub fn outline_url(server: &Server, id: u64) -> String {
    server.url(&format!("/gjson-{id}.html?format=feature"))
}

/// A fetched outline, ready for the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub feats: Vec<Feat>,
    /// The locality it's the outline of (another, when the one asked for has been merged into it).
    pub id: u64,
    /// The number asked for, when mindat sent the request on to a merged locality.
    pub moved_from: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fetched {
    Outline(Outline),
    /// mindat has no outline for it: what to tell the person.
    NoOutline(String),
}

fn no_outline(locality: &Locality) -> String {
    crate::i18n::tf!("mindat.org has no outline for {}.", locality.name)
}

/// What fetching an outline answered. Besides mindat's Feature, this takes the old download that live mindat may
/// still give (a bare geometry, or an empty answer meaning there's no outline), giving it the properties the search
/// knew, so it reads the same either way.
pub fn parse_outline(answer: &Answer, locality: &Locality) -> Result<Fetched, String> {
    match answer.status {
        200 => {}
        404 => {
            return Ok(Fetched::NoOutline(match answer.error() {
                Some((_, message)) if !message.is_empty() => message,
                _ => no_outline(locality),
            }));
        }
        400 => return Err(answer.error().filter(|(code, _)| code == "bad_id").map_or_else(|| answer.problem(), |_| crate::i18n::tr("mindat.org says that isn't a locality's number.").to_string())),
        _ => return Err(answer.problem()),
    }
    let body = answer.text();
    let body = body.trim().trim_start_matches('\u{FEFF}');
    if body.is_empty() || body == "null" {
        return Ok(Fetched::NoOutline(no_outline(locality)));
    }
    let value: Value = serde_json::from_str(body).map_err(|_| crate::i18n::tr("mindat.org's outline wasn't GeoJSON that Limoniter could read.").to_string())?;
    let id = id_in(&answer.url).unwrap_or(locality.id);
    let mut feats = Vec::new();
    collect(&value, &mut feats);
    let old_download = value.get("type").and_then(Value::as_str).is_some_and(|t| t != "Feature" && t != "FeatureCollection");
    feats.retain(|f| f.geom.is_some());
    if feats.is_empty() {
        return Ok(Fetched::NoOutline(no_outline(locality)));
    }
    for f in &mut feats {
        if old_download {
            // The old download has only the shape: the search told what it is.
            f.id = Some(Value::from(id));
            f.props.insert("id".into(), Value::from(id));
            f.props.insert("name".into(), Value::from(locality.name.clone()));
            if !locality.path.is_empty() {
                f.props.insert("path".into(), Value::from(locality.path.clone()));
            }
            f.props.insert("url".into(), Value::from(format!("https://www.mindat.org/loc-{id}.html")));
            f.props.insert("estimated".into(), Value::from(locality.estimated));
        }
        f.props.entry("attribution").or_insert_with(|| Value::from("mindat.org"));
    }
    Ok(Fetched::Outline(Outline { feats, id, moved_from: (id != locality.id).then_some(locality.id) }))
}

fn collect(v: &Value, out: &mut Vec<Feat>) {
    match v.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => {
            for f in v.get("features").and_then(Value::as_array).into_iter().flatten() {
                collect(f, out);
            }
        }
        Some(_) => out.extend(crate::geo_formats::feat_from_value(v)),
        None => {}
    }
}

/// Whether a map's features came from mindat.org, so its credit is shown.
pub fn from_mindat(props: &[(String, String)]) -> bool {
    props.iter().any(|(k, v)| k == "attribution" && v.trim().trim_matches('"').eq_ignore_ascii_case("mindat.org"))
}

/// What to tell the person about an outline as it goes onto a map (already translated).
pub fn notes(outline: &Outline, locality: &Locality) -> Vec<String> {
    let mut said = Vec::new();
    if let Some(old) = outline.moved_from {
        said.push(crate::i18n::tf!("Locality {old} has been merged into {} on mindat.org; that is the outline shown.", outline.id));
    }
    let estimated = outline.feats.iter().any(|f| f.props.get("estimated").is_some_and(|v| v.as_bool() == Some(true))) || locality.estimated;
    if estimated {
        said.push(crate::i18n::tr("mindat.org says this outline is estimated: an approximate boundary.").to_string());
    }
    let bounds = outline.feats.iter().any(|f| f.props.get("bounds_only").is_some_and(|v| v.as_bool() == Some(true))) || locality.bounds_only;
    if bounds {
        said.push(crate::i18n::tr("mindat.org only has this locality's bounding box.").to_string());
    }
    if outline.feats.iter().any(|f| f.geom.as_ref().is_some_and(|g| matches!(g, G::Line(_) | G::MultiLine(_)))) {
        said.push(crate::i18n::tr("This locality is a line (a vein or a river), not an area.").to_string());
    }
    said
}

/// A tab's or file's name for a locality: its name, with nothing a file name can't have.
pub fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() { "mindat".to_string() } else { clean }
}

/// Outlines kept on disk for a day, by the address they were fetched from.
pub struct Kept {
    pub folder: PathBuf,
    pub clock: fn() -> u64,
}

impl Kept {
    fn path(&self, url: &str) -> PathBuf {
        // FNV-1a, so the name is short and safe whatever the address.
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        self.folder.join(format!("{hash:016x}.geojson"))
    }

    /// The answer kept for an address, if it's still fresh.
    pub fn load(&self, url: &str) -> Option<Answer> {
        let text = std::fs::read_to_string(self.path(url)).ok()?;
        let (head, rest) = text.split_once('\n')?;
        let (from, body) = rest.split_once('\n')?;
        let (expires, asked) = head.strip_prefix("expires=")?.split_once(' ')?;
        (expires.parse::<u64>().ok()? > (self.clock)() && asked == url).then(|| Answer { status: 200, body: body.as_bytes().to_vec(), url: from.strip_prefix("from=").unwrap_or(url).to_string() })
    }

    pub fn store(&self, url: &str, answer: &Answer) {
        let _ = std::fs::create_dir_all(&self.folder);
        let _ = std::fs::write(self.path(url), format!("expires={} {url}\nfrom={}\n{}", (self.clock)() + KEEP_SECS, answer.url, answer.text()));
    }
}

/// Waits for typing to stop.
#[derive(Default)]
pub struct Debounce {
    pending: Option<(String, Instant)>,
}

impl Debounce {
    pub fn typed(&mut self, text: &str, now: Instant) {
        self.pending = Some((text.to_string(), now));
    }

    /// The text, once typing has stopped for long enough.
    pub fn due(&mut self, now: Instant) -> Option<String> {
        let ready = self.pending.as_ref().is_some_and(|(_, at)| now.saturating_duration_since(*at) >= QUIET);
        if ready { self.pending.take().map(|(text, _)| text) } else { None }
    }

    /// The text now, without waiting (Enter was pressed).
    pub fn now(&mut self) -> Option<String> {
        self.pending.take().map(|(text, _)| text)
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
}

/// What the search box has to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    /// Typed, but too little to search for yet.
    TooShort,
    Searching,
    Found { text: String, page: Page },
    Failed(String),
}

/// What's to be done with an outline once it has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    NewMap,
    AddHere,
}

type Slot<T> = Arc<Mutex<Option<T>>>;

fn lock<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An outline being fetched.
pub struct Job {
    pub locality: Locality,
    pub purpose: Purpose,
    pub progress: Arc<Progress>,
    slot: Slot<Result<Fetched, String>>,
}

/// One map's locality search: what's typed, the search going or its answer, and an outline being fetched.
pub struct Finder {
    web: Arc<dyn Web>,
    server: Server,
    kept: Option<Kept>,
    /// What's in the box.
    pub query: String,
    debounce: Debounce,
    /// Each search is numbered, so an answer that comes after a newer search was asked for is dropped.
    asked: u64,
    answer: Slot<(u64, String, String, Result<Page, String>)>,
    searching: bool,
    status: Status,
    /// Answers in this session, by address.
    memory: Arc<Mutex<HashMap<String, Page>>>,
    job: Option<Job>,
    done: Option<(Locality, Purpose, Result<Fetched, String>)>,
    /// Requests made over the network, for the tests.
    pub requests: usize,
}

impl Finder {
    /// `folder` is where outlines are kept for a day (None keeps nothing).
    pub fn new(web: Arc<dyn Web>, server: Server, folder: Option<&Path>) -> Finder {
        Self::with_clock(web, server, folder, crate::geo_tiles::now_secs)
    }

    pub fn with_clock(web: Arc<dyn Web>, server: Server, folder: Option<&Path>, clock: fn() -> u64) -> Finder {
        Finder { web, server, kept: folder.map(|f| Kept { folder: f.to_path_buf(), clock }), query: String::new(), debounce: Debounce::default(), asked: 0, answer: Arc::new(Mutex::new(None)), searching: false, status: Status::Idle, memory: Arc::default(), job: None, done: None, requests: 0 }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether anything is waiting or going, so the window keeps drawing.
    pub fn busy(&self) -> bool {
        self.debounce.waiting() || self.searching || self.job.is_some() || self.done.is_some()
    }

    /// The box's text has changed: a search goes once typing stops.
    pub fn typed(&mut self, now: Instant) {
        // Anything asked before is now out of date.
        self.asked += 1;
        self.searching = false;
        if self.query.trim().is_empty() {
            self.debounce = Debounce::default();
            self.status = Status::Idle;
        } else if asked(&self.query).is_none() {
            self.debounce = Debounce::default();
            self.status = Status::TooShort;
        } else {
            self.debounce.typed(&self.query, now);
        }
    }

    /// Searches for what's typed straight away (Enter).
    pub fn search_now(&mut self) {
        let text = self.debounce.now().unwrap_or_else(|| self.query.clone());
        self.start(&text, 0);
    }

    /// Another page of the same search.
    pub fn page(&mut self, offset: u64) {
        if let Status::Found { text, .. } = &self.status {
            let text = text.clone();
            self.start(&text, offset);
        }
    }

    /// Closes the results.
    pub fn close(&mut self) {
        self.asked += 1;
        self.searching = false;
        self.debounce = Debounce::default();
        self.status = Status::Idle;
    }

    fn start(&mut self, text: &str, offset: u64) {
        let Some(url) = search_url(&self.server, text, offset) else {
            self.status = if text.trim().is_empty() { Status::Idle } else { Status::TooShort };
            return;
        };
        self.asked += 1;
        if let Some(page) = lock(&self.memory).get(&url).cloned() {
            self.searching = false;
            self.status = Status::Found { text: text.to_string(), page };
            return;
        }
        self.searching = true;
        self.status = Status::Searching;
        self.requests += 1;
        let (web, slot, memory, number, text) = (self.web.clone(), self.answer.clone(), self.memory.clone(), self.asked, text.to_string());
        std::thread::spawn(move || {
            let page = web.get(&url, None).and_then(|answer| parse_page(&answer));
            if let Ok(page) = &page {
                lock(&memory).insert(url.clone(), page.clone());
            }
            *lock(&slot) = Some((number, url, text, page));
        });
    }

    /// Moves things on: a search goes once typing has stopped, an answer or an outline that's come is taken in.
    pub fn tick(&mut self, now: Instant) {
        if let Some(text) = self.debounce.due(now) {
            self.start(&text, 0);
        }
        if let Some((number, _, text, page)) = lock(&self.answer).take()
            && number == self.asked
        {
            self.searching = false;
            self.status = match page {
                Ok(page) => Status::Found { text, page },
                Err(why) => Status::Failed(why),
            };
        }
        let came = self.job.as_ref().and_then(|job| lock(&job.slot).take());
        if let Some(result) = came
            && let Some(job) = self.job.take()
        {
            self.done = Some((job.locality, job.purpose, result));
        }
    }

    /// Fetches a locality's outline (or takes it from what's kept), for the purpose given.
    pub fn fetch(&mut self, locality: Locality, purpose: Purpose) {
        let url = export_url(&self.server, &locality);
        if let Some(answer) = self.kept.as_ref().and_then(|k| k.load(&url)) {
            let result = parse_outline(&answer, &locality);
            if matches!(result, Ok(Fetched::Outline(_))) {
                self.done = Some((locality, purpose, result));
                return;
            }
        }
        self.requests += 1;
        let progress = Arc::new(Progress::default());
        let slot: Slot<Result<Fetched, String>> = Arc::new(Mutex::new(None));
        let (web, put, shown, kept) = (self.web.clone(), slot.clone(), progress.clone(), self.kept.as_ref().map(|k| Kept { folder: k.folder.clone(), clock: k.clock }));
        let asked_for = locality.clone();
        std::thread::spawn(move || {
            let result = web.get(&url, Some(&shown)).and_then(|answer| {
                let fetched = parse_outline(&answer, &asked_for);
                if let (Ok(Fetched::Outline(_)), Some(kept)) = (&fetched, kept) {
                    kept.store(&url, &answer);
                }
                fetched
            });
            *lock(&put) = Some(result);
        });
        self.job = Some(Job { locality, purpose, progress, slot });
    }

    /// The outline being fetched, and how far it has got.
    pub fn fetching(&self) -> Option<(&Locality, (u64, Option<u64>))> {
        self.job.as_ref().map(|j| (&j.locality, j.progress.now()))
    }

    /// An outline that has come (or why it didn't), to be put on a map.
    pub fn take_fetched(&mut self) -> Option<(Locality, Purpose, Result<Fetched, String>)> {
        self.done.take()
    }
}

#[cfg(test)]
#[path = "mindat_tests.rs"]
mod tests;
