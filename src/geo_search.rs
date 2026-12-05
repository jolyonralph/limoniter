//! Place search with OpenStreetMap's Nominatim, kept to its usage policy (operations.osmfoundation.org/policies/
//! nominatim/): one request a second at most (a search typed meanwhile waits its turn, and only the latest waits),
//! a User-Agent that names Limoniter, its version and website, results kept (in memory and on disk for a week) so the
//! same search isn't asked twice, and "© OpenStreetMap contributors" shown with the results.
//!
//! Only runs when "Online map services" is on. Fetching goes through `geo_tiles::Fetch`, so tests use a fake and never
//! touch the network. No window here.

use crate::geo_tiles::{Fetch, Reply, USER_AGENT};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SEARCH_URL: &str = "https://nominatim.openstreetmap.org/search";
pub const CREDIT: &str = "\u{A9} OpenStreetMap contributors";
pub const CREDIT_LINK: &str = "https://www.openstreetmap.org/copyright";
/// The policy's least gap between two requests.
pub const GAP: Duration = Duration::from_secs(1);
/// How long a result is kept on disk.
pub const KEEP_SECS: u64 = 7 * 24 * 3600;
/// Most places taken from one answer.
pub const MOST_PLACES: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// "city", "river", "peak"...
    pub kind: String,
    /// West, south, east, north, when the place has an extent.
    pub bbox: Option<[f64; 4]>,
}

/// The same search however it was typed: lower case, spaces squeezed.
pub fn normalise(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn search_url(query: &str) -> String {
    format!("{SEARCH_URL}?q={}&format=jsonv2&limit={MOST_PLACES}", escape(&normalise(query)).replace("%20", "+"))
}

/// What the answer to a search holds. An error message from the server, or text that isn't an answer, is an Err.
pub fn parse_results(json: &str) -> Result<Vec<Place>, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let Some(list) = value.as_array() else {
        let why = value.get("error").map(|e| e.to_string()).unwrap_or_default();
        return Err(why.trim_matches('"').to_string());
    };
    let number = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
    let mut places = Vec::new();
    for item in list {
        let (Some(lat), Some(lon)) = (number(item.get("lat")), number(item.get("lon"))) else { continue };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            continue;
        }
        let text = |k: &str| item.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let name = match text("display_name") {
            n if n.is_empty() => text("name"),
            n => n,
        };
        // Nominatim gives south, north, west, east.
        let bbox = item.get("boundingbox").and_then(|b| b.as_array()).and_then(|b| {
            let n: Vec<f64> = b.iter().filter_map(|v| number(Some(v))).collect();
            (n.len() == 4 && n[0] <= n[1] && n[2] <= n[3] && n[0] >= -90.0 && n[1] <= 90.0 && n[2] >= -180.0 && n[3] <= 180.0).then_some([n[2], n[0], n[3], n[1]])
        });
        let bbox = bbox.filter(|b| b[0] < b[2] || b[1] < b[3]);
        places.push(Place { name, lat, lon, kind: [text("type"), text("category")].into_iter().find(|t| !t.is_empty()).unwrap_or_default(), bbox });
        if places.len() == MOST_PLACES {
            break;
        }
    }
    Ok(places)
}

/// How soon a request may go, by the clock it's given.
#[derive(Default)]
pub struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    /// How long to wait before the next request.
    pub fn wait(&self, now: Instant) -> Duration {
        self.last.map_or(Duration::ZERO, |t| GAP.saturating_sub(now.saturating_duration_since(t)))
    }

    pub fn used(&mut self, now: Instant) {
        self.last = Some(now);
    }
}

/// Where a search has got to.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    /// Waiting for the one-a-second limit.
    Queued(Duration),
    Searching,
    Found { query: String, places: Vec<Place> },
    Failed(String),
}

#[derive(Default)]
struct Shared {
    inflight: bool,
    /// Answers in this session, by normalised query.
    memory: HashMap<String, Vec<Place>>,
    outcome: Option<Result<(String, Vec<Place>), String>>,
}

pub struct Searcher {
    fetch: Arc<dyn Fetch>,
    folder: PathBuf,
    clock: fn() -> u64,
    shared: Arc<Mutex<Shared>>,
    throttle: Throttle,
    /// The search waiting its turn (typing another replaces it).
    queued: Option<String>,
    status: Status,
    /// Requests made over the network, for tests and the tooltip.
    pub requests: usize,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Searcher {
    pub fn new(fetch: Arc<dyn Fetch>, folder: &Path) -> Self {
        Self::with_clock(fetch, folder, crate::geo_tiles::now_secs)
    }

    pub fn with_clock(fetch: Arc<dyn Fetch>, folder: &Path, clock: fn() -> u64) -> Self {
        Searcher { fetch, folder: folder.to_path_buf(), clock, shared: Arc::new(Mutex::new(Shared::default())), throttle: Throttle::default(), queued: None, status: Status::Idle, requests: 0 }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether `tick` has anything to do (so the window keeps asking for frames).
    pub fn busy(&self) -> bool {
        // An answer that's come in but not yet been taken by `tick` counts too, so the map is drawn again to show it.
        self.queued.is_some() || {
            let shared = lock(&self.shared);
            shared.inflight || shared.outcome.is_some()
        }
    }

    /// Asks for a search. It goes at the next `tick` that the limit allows; typing another meanwhile replaces it.
    pub fn search(&mut self, query: &str) {
        if normalise(query).is_empty() {
            return;
        }
        self.queued = Some(query.to_string());
        self.status = Status::Queued(Duration::ZERO);
    }

    fn disk_path(&self, key: &str) -> PathBuf {
        // FNV-1a, so the name is short and safe whatever was typed.
        let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        self.folder.join(format!("{hash:016x}.json"))
    }

    fn kept(&self, key: &str) -> Option<Vec<Place>> {
        let text = std::fs::read_to_string(self.disk_path(key)).ok()?;
        let (head, body) = text.split_once('\n')?;
        let (expires, stored_key) = head.strip_prefix("expires=")?.split_once(' ')?;
        (expires.parse::<u64>().ok()? > (self.clock)() && stored_key == key).then(|| parse_results(body).ok()).flatten()
    }

    /// Moves things on: shows an answer that has come, answers from what's kept, or starts the queued request if the
    /// limit allows. Call every frame while `busy`.
    pub fn tick(&mut self, now: Instant) {
        if let Some(outcome) = lock(&self.shared).outcome.take() {
            self.status = match outcome {
                Ok((query, places)) => Status::Found { query, places },
                Err(why) => Status::Failed(why),
            };
        }
        let Some(query) = self.queued.clone() else { return };
        let key = normalise(&query);
        let memory = lock(&self.shared).memory.get(&key).cloned();
        if let Some(places) = memory.or_else(|| self.kept(&key)) {
            lock(&self.shared).memory.insert(key, places.clone());
            self.queued = None;
            self.status = Status::Found { query, places };
            return;
        }
        let wait = self.throttle.wait(now);
        if lock(&self.shared).inflight || !wait.is_zero() {
            self.status = Status::Queued(wait.max(Duration::from_millis(1)));
            return;
        }
        self.queued = None;
        self.throttle.used(now);
        self.requests += 1;
        self.status = Status::Searching;
        lock(&self.shared).inflight = true;
        let (fetch, shared, path, clock, url) = (self.fetch.clone(), self.shared.clone(), self.disk_path(&key), self.clock, search_url(&query));
        std::thread::spawn(move || {
            let result = match fetch.get(&url, USER_AGENT, None) {
                Ok(Reply::Tile { bytes, .. }) => String::from_utf8(bytes).map_err(|e| e.to_string()).and_then(|body| parse_results(&body).map(|places| (body, places))),
                Ok(Reply::NotModified { .. }) => Err("not modified".to_string()),
                Err(why) => Err(why),
            };
            let mut s = lock(&shared);
            s.inflight = false;
            s.outcome = Some(match result {
                Ok((body, places)) => {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(&path, format!("expires={} {key}\n{body}", clock() + KEEP_SECS));
                    s.memory.insert(key, places.clone());
                    Ok((query, places))
                }
                Err(why) => Err(why),
            });
        });
    }
}

#[cfg(test)]
#[path = "geo_search_tests.rs"]
mod tests;
