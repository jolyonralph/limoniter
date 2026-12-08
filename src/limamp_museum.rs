//! The Winamp Skin Museum (skins.webamp.org, by Jordan Eldredge; the skins come from the Internet Archive's winampskins
//! collection): the questions its page asks, what comes back, what's kept on disk, and the checks on a downloaded skin.
//! It has no documented API, so Limoniter is a polite guest: only what's on show is fetched, a page at a time, each
//! thing is kept for a week, and a User-Agent names Limoniter. Fetching goes through `Fetch`, so tests never touch the
//! network. No window here (see `limamp_museum_host`).

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;

pub const MUSEUM: &str = "https://skins.webamp.org/";
pub const GRAPHQL: &str = "https://skins.webamp.org/graphql";
pub const ARCHIVE: &str = "https://archive.org/details/winampskins";
pub const USER_AGENT: &str = concat!("Limoniter/", env!("CARGO_PKG_VERSION"), " (text editor; https://limoniter.com)");
/// Skins asked for at a time.
pub const PAGE: usize = 40;
/// The most a skin's file, or a screenshot, may be.
pub const MOST_WSZ: usize = 2 << 20;
pub const MOST_SHOT: usize = 1 << 20;
/// How long what was fetched is kept on disk, in seconds.
pub const KEEP_SECS: u64 = 7 * 24 * 3600;

/// What skins the museum marks NSFW are shown, for browsing and for searching alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Nsfw {
    /// Left out (the usual).
    #[default]
    No,
    Allowed,
    Only,
}

impl Nsfw {
    #[cfg(test)]
    pub const ALL: [Nsfw; 3] = [Nsfw::No, Nsfw::Allowed, Nsfw::Only];

    pub fn id(self) -> &'static str {
        match self {
            Nsfw::No => "no",
            Nsfw::Allowed => "allowed",
            Nsfw::Only => "only",
        }
    }

    pub fn from_id(id: &str) -> Nsfw {
        match id {
            "allowed" => Nsfw::Allowed,
            "only" => Nsfw::Only,
            _ => Nsfw::No,
        }
    }

    /// Whether a skin shows, given whether the museum marks it NSFW.
    pub fn shows(self, marked: bool) -> bool {
        match self {
            Nsfw::No => !marked,
            Nsfw::Allowed => true,
            Nsfw::Only => marked,
        }
    }

    /// The skins that show, and how many were left out.
    pub fn filter(self, skins: Vec<SkinRef>) -> (Vec<SkinRef>, usize) {
        let before = skins.len();
        let kept: Vec<SkinRef> = skins.into_iter().filter(|s| self.shows(s.nsfw)).collect();
        let left_out = before - kept.len();
        (kept, left_out)
    }
}

/// A skin in a page or a search: enough to show its screenshot and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkinRef {
    pub md5: String,
    pub name: String,
    pub nsfw: bool,
}

/// One page of the museum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// How many skins the museum has in all.
    pub count: usize,
    pub skins: Vec<SkinRef>,
}

/// A skin in full.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub filename: String,
    pub download_url: String,
    pub screenshot_url: String,
    pub readme: String,
    pub nsfw: bool,
    pub museum_url: String,
}

pub fn screenshot_url(md5: &str) -> String {
    format!("https://r2.webampskins.org/screenshots/{md5}.png")
}

/// A skin's own page in the museum.
pub fn museum_page(md5: &str) -> String {
    format!("{MUSEUM}skin/{md5}/")
}

/// An md5 as the museum writes it: 32 hex digits.
pub fn is_md5(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

const PAGE_QUERY: &str = "query MuseumPage($offset: Int, $first: Int) { skins(offset: $offset, first: $first, sort: MUSEUM) { count nodes { md5 filename(normalize_extension: true) nsfw } } }";
const SEARCH_QUERY: &str = "query SearchQuery($query: String!) { search_classic_skins(query: $query, first: 500) { filename(normalize_extension: true) md5 nsfw } }";
const SKIN_QUERY: &str = "query Skin($md5: String!) { fetch_skin_by_md5(md5: $md5) { filename download_url screenshot_url readme_text nsfw museum_url } }";

pub fn page_request(offset: usize, first: usize) -> String {
    json!({"operationName": "MuseumPage", "query": PAGE_QUERY, "variables": {"offset": offset, "first": first}}).to_string()
}

pub fn search_request(query: &str) -> String {
    json!({"operationName": "SearchQuery", "query": SEARCH_QUERY, "variables": {"query": normalise(query)}}).to_string()
}

pub fn skin_request(md5: &str) -> String {
    json!({"operationName": "Skin", "query": SKIN_QUERY, "variables": {"md5": md5}}).to_string()
}

/// The same search however it was typed: lower case, spaces squeezed.
pub fn normalise(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn data(json: &[u8]) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(json).map_err(|e| crate::i18n::tf!("The museum's answer wasn't understood ({e})."))?;
    if let Some(first) = v.get("errors").and_then(|e| e.as_array()).and_then(|e| e.first()) {
        let why = first.get("message").and_then(|m| m.as_str()).unwrap_or("?");
        return Err(crate::i18n::tf!("The museum said: {why}"));
    }
    v.get("data").cloned().ok_or_else(|| crate::i18n::tr("The museum's answer had nothing in it.").to_string())
}

fn skin_ref(node: &Value) -> Option<SkinRef> {
    let md5 = node.get("md5")?.as_str()?.to_lowercase();
    if !is_md5(&md5) {
        return None;
    }
    let file = node.get("filename").and_then(|f| f.as_str()).unwrap_or("");
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let name = name.strip_suffix(".wsz").or_else(|| name.strip_suffix(".WSZ")).unwrap_or(name);
    Some(SkinRef { md5, name: if name.is_empty() { "?".into() } else { name.chars().take(80).collect() }, nsfw: node.get("nsfw").and_then(|n| n.as_bool()).unwrap_or(false) })
}

pub fn parse_page(json: &[u8]) -> Result<Page, String> {
    let d = data(json)?;
    let skins = d.get("skins").ok_or_else(|| crate::i18n::tr("The museum's answer had no skins.").to_string())?;
    let list: Vec<SkinRef> = skins.get("nodes").and_then(|n| n.as_array()).map(|a| a.iter().filter_map(skin_ref).collect()).unwrap_or_default();
    let count = skins.get("count").and_then(|c| c.as_u64()).map_or(list.len(), |c| c as usize);
    Ok(Page { count, skins: list })
}

pub fn parse_search(json: &[u8]) -> Result<Vec<SkinRef>, String> {
    let d = data(json)?;
    Ok(d.get("search_classic_skins").and_then(|n| n.as_array()).map(|a| a.iter().filter_map(skin_ref).collect()).unwrap_or_default())
}

pub fn parse_detail(json: &[u8]) -> Result<Detail, String> {
    let d = data(json)?;
    let s = d.get("fetch_skin_by_md5").filter(|s| !s.is_null()).ok_or_else(|| crate::i18n::tr("The museum doesn't have that skin.").to_string())?;
    let text = |k: &str| s.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    Ok(Detail { filename: text("filename"), download_url: text("download_url"), screenshot_url: text("screenshot_url"), readme: text("readme_text"), nsfw: s.get("nsfw").and_then(|n| n.as_bool()).unwrap_or(false), museum_url: text("museum_url") })
}

/// A skin's file is a zip that holds `main.bmp`; anything else (or anything large) is refused.
pub fn check_wsz(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MOST_WSZ {
        return Err(crate::i18n::tr("That skin is larger than 2 MB, so it was not kept.").to_string());
    }
    if !bytes.starts_with(b"PK") {
        return Err(crate::i18n::tr("That isn't a skin file (it isn't a zip).").to_string());
    }
    let zip = crate::media::zip::Zip::open(Arc::new(bytes.to_vec())).map_err(|_| crate::i18n::tr("That isn't a skin file (the zip can't be read).").to_string())?;
    if zip.file_names().iter().any(|n| n.rsplit(['/', '\\']).next().is_some_and(|b| b.eq_ignore_ascii_case("main.bmp"))) {
        Ok(())
    } else {
        Err(crate::i18n::tr("That isn't a classic skin (it has no main.bmp).").to_string())
    }
}

/// A file name for a skin kept on disk: its name from the museum made safe, then its md5, so that two skins that share
/// a name stay apart.
pub fn file_name(name: &str, md5: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '_' }).collect();
    let safe = safe.trim().trim_matches('.').chars().take(60).collect::<String>();
    let tail: String = md5.chars().filter(char::is_ascii_hexdigit).take(8).collect();
    format!("{}-{tail}.wsz", if safe.is_empty() { "skin".to_string() } else { safe })
}

// ---------------------------------------------------------------------------------------------------------------
// Fetching

pub trait Fetch: Send + Sync {
    /// A POST of JSON; the body of the answer.
    fn post(&self, url: &str, body: &str, user_agent: &str) -> Result<Vec<u8>, String>;
    /// A GET; the body of the answer, no longer than `most` bytes (more is an error).
    fn get(&self, url: &str, user_agent: &str, most: usize) -> Result<Vec<u8>, String>;
}

/// The real thing, over ureq (as the rest of Limoniter fetches).
pub struct Http;

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(std::time::Duration::from_secs(20))).build())
}

fn body_of(response: ureq::http::Response<ureq::Body>, most: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(crate::i18n::tf!("The museum answered {status}."));
    }
    let mut bytes = Vec::new();
    response.into_body().into_reader().take(most as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > most {
        return Err(crate::i18n::tr("The answer was larger than it should be, so it was dropped.").to_string());
    }
    Ok(bytes)
}

impl Fetch for Http {
    fn post(&self, url: &str, body: &str, user_agent: &str) -> Result<Vec<u8>, String> {
        let response = agent().post(url).header("User-Agent", user_agent).header("Content-Type", "application/json").send(body).map_err(|e| e.to_string())?;
        body_of(response, 8 << 20)
    }

    fn get(&self, url: &str, user_agent: &str, most: usize) -> Result<Vec<u8>, String> {
        let response = agent().get(url).header("User-Agent", user_agent).call().map_err(|e| e.to_string())?;
        body_of(response, most)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The disk cache

/// What's been fetched, kept for a week in a folder (none: nothing is kept, as in tests).
#[derive(Clone, Debug, Default)]
pub struct Cache {
    pub dir: Option<PathBuf>,
}

impl Cache {
    /// The file a thing is kept in: what kind it is and its id (a search is by its normalised words, hashed).
    pub fn key(kind: &str, id: &str) -> String {
        let id = if kind == "search" {
            let digest = Sha256::digest(normalise(id).as_bytes());
            digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
        } else {
            id.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect::<String>()
        };
        let ending = if kind == "shot" { "png" } else if kind == "wsz" { "wsz" } else { "json" };
        format!("{kind}-{id}.{ending}")
    }

    /// What's kept under a key if it's under a week old at `now` (seconds since 1970).
    pub fn read(&self, key: &str, now: u64) -> Option<Vec<u8>> {
        let path = self.dir.as_ref()?.join(key);
        let kept = std::fs::metadata(&path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        if now.saturating_sub(kept) > KEEP_SECS {
            return None;
        }
        std::fs::read(path).ok()
    }

    pub fn write(&self, key: &str, bytes: &[u8]) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join(key), bytes);
        }
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Asking the museum, with the cache in front.
#[derive(Clone)]
pub struct Museum {
    pub fetch: Arc<dyn Fetch>,
    pub cache: Cache,
}

impl Museum {
    fn asked(&self, kind: &str, id: &str, body: &str, now: u64) -> Result<Vec<u8>, String> {
        let key = Cache::key(kind, id);
        if let Some(kept) = self.cache.read(&key, now) {
            return Ok(kept);
        }
        let answer = self.fetch.post(GRAPHQL, body, USER_AGENT)?;
        // Only an answer that reads is kept.
        if data(&answer).is_ok() {
            self.cache.write(&key, &answer);
        }
        Ok(answer)
    }

    pub fn page(&self, offset: usize, now: u64) -> Result<Page, String> {
        parse_page(&self.asked("page", &offset.to_string(), &page_request(offset, PAGE), now)?)
    }

    pub fn search(&self, query: &str, now: u64) -> Result<Vec<SkinRef>, String> {
        parse_search(&self.asked("search", query, &search_request(query), now)?)
    }

    pub fn detail(&self, md5: &str, now: u64) -> Result<Detail, String> {
        if !is_md5(md5) {
            return Err(crate::i18n::tr("That isn't a skin the museum knows.").to_string());
        }
        parse_detail(&self.asked("skin", md5, &skin_request(md5), now)?)
    }

    /// A skin's screenshot, as PNG bytes.
    pub fn screenshot(&self, md5: &str, now: u64) -> Result<Vec<u8>, String> {
        if !is_md5(md5) {
            return Err(crate::i18n::tr("That isn't a skin the museum knows.").to_string());
        }
        let key = Cache::key("shot", md5);
        if let Some(kept) = self.cache.read(&key, now) {
            return Ok(kept);
        }
        let bytes = self.fetch.get(&screenshot_url(md5), USER_AGENT, MOST_SHOT)?;
        if !bytes.starts_with(b"\x89PNG") {
            return Err(crate::i18n::tr("The screenshot wasn't a picture.").to_string());
        }
        self.cache.write(&key, &bytes);
        Ok(bytes)
    }

    /// A skin's file, checked: its name for the disk and its bytes.
    pub fn download(&self, md5: &str, now: u64) -> Result<(String, Vec<u8>), String> {
        let detail = self.detail(md5, now)?;
        if !detail.download_url.starts_with("https://") {
            return Err(crate::i18n::tr("The museum gave no address to download that skin from.").to_string());
        }
        let bytes = self.fetch.get(&detail.download_url, USER_AGENT, MOST_WSZ)?;
        check_wsz(&bytes)?;
        let name = detail.filename.rsplit(['/', '\\']).next().unwrap_or("skin").trim_end_matches(".wsz").trim_end_matches(".WSZ").to_string();
        Ok((file_name(&name, md5), bytes))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A made-up museum, for pictures of the box and for tests

/// A museum of 60 made-up skins with plain coloured screenshots; nothing is downloaded. Used for pictures (and tests).
pub struct Demo;

impl Demo {
    pub fn md5(i: usize) -> String {
        format!("{:032x}", 0xdead_beef_u128 * (i as u128 + 1) * 7919)
    }

    fn all() -> Vec<(String, String, bool)> {
        const NAMES: [&str; 12] = ["Lemon Zest", "Midnight Amp", "Brushed Steel", "Neon Rain", "Cassette Deck", "Pocket Radio", "Deep Space", "Tape Hiss", "Sunset Strip", "Mint Condition", "Orange Peel", "Static"];
        (0..60).map(|i| (Self::md5(i), format!("{} {}", NAMES[i % 12], i / 12 + 1), i % 9 == 4)).collect()
    }

    fn node(item: &(String, String, bool)) -> Value {
        json!({"md5": item.0, "filename": format!("{}.wsz", item.1), "nsfw": item.2})
    }

    fn picture(md5: &str) -> Vec<u8> {
        let seed = u32::from_str_radix(&md5[md5.len() - 6..], 16).unwrap_or(1);
        let (r, g, b) = ((seed >> 16) as u8 | 60, (seed >> 8) as u8 | 60, seed as u8 | 60);
        let (w, h) = (275u32, 116u32);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let band = if y < 14 { 1.25 } else if (30..60).contains(&y) && (40..170).contains(&x) { 0.35 } else { 0.8 + 0.2 * ((x / 6 + y / 6) % 2) as f32 };
                px.extend([(f32::from(r) * band).min(255.0) as u8, (f32::from(g) * band).min(255.0) as u8, (f32::from(b) * band).min(255.0) as u8]);
            }
        }
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let _ = writer.write_image_data(&px);
        }
        out
    }
}

impl Fetch for Demo {
    fn post(&self, _url: &str, body: &str, _user_agent: &str) -> Result<Vec<u8>, String> {
        let request: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        let vars = &request["variables"];
        let all = Self::all();
        let answer = match request["operationName"].as_str() {
            Some("MuseumPage") => {
                let offset = vars["offset"].as_u64().unwrap_or(0) as usize;
                let first = vars["first"].as_u64().unwrap_or(40) as usize;
                json!({"data": {"skins": {"count": all.len(), "nodes": all.iter().skip(offset).take(first).map(Self::node).collect::<Vec<_>>()}}})
            }
            Some("SearchQuery") => {
                let q = vars["query"].as_str().unwrap_or("").to_lowercase();
                json!({"data": {"search_classic_skins": all.iter().filter(|s| s.1.to_lowercase().contains(&q)).map(Self::node).collect::<Vec<_>>()}})
            }
            _ => {
                let md5 = vars["md5"].as_str().unwrap_or("");
                match all.iter().find(|s| s.0 == md5) {
                    Some(s) => json!({"data": {"fetch_skin_by_md5": {"filename": format!("{}.wsz", s.1), "download_url": format!("https://example.invalid/{md5}.wsz"), "screenshot_url": screenshot_url(md5), "readme_text": format!("{}\n\nA made-up skin for a picture of the box.\nBy nobody in particular.", s.1), "nsfw": s.2, "museum_url": museum_page(md5)}}}),
                    None => json!({"data": {"fetch_skin_by_md5": null}}),
                }
            }
        };
        Ok(answer.to_string().into_bytes())
    }

    fn get(&self, url: &str, _user_agent: &str, _most: usize) -> Result<Vec<u8>, String> {
        match url.strip_prefix("https://r2.webampskins.org/screenshots/").and_then(|r| r.strip_suffix(".png")) {
            Some(md5) => Ok(Self::picture(md5)),
            None => Err(crate::i18n::tr("The demo museum has nothing to download.").to_string()),
        }
    }
}

#[cfg(test)]
#[path = "limamp_museum_tests.rs"]
mod tests;
