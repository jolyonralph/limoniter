//! Spotify's Web API, as far as Limoniter uses it: what is sent and read, with no network in it. The network is
//! reached through one small trait (`Http`), so tests use a fake. Spotify plays the sound; Limoniter is its remote
//! (Spotify Connect), so nothing here ever touches Spotify's audio.

use serde_json::{Value, json};

/// Where the Web API is.
pub const API: &str = "https://api.spotify.com/v1";
/// Where tokens are asked for.
pub const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// Where the person is sent to say yes.
pub const AUTHORISE_URL: &str = "https://accounts.spotify.com/authorize";

/// One request: the method, the whole address, headers, and a body (empty for none).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Req {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What came back.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// The network. `Err` is for not getting an answer at all.
pub trait Http: Send + Sync {
    fn request(&self, req: &Req) -> Result<Resp, String>;
}

/// The real thing, over ureq (as the rest of Limoniter fetches).
pub struct UreqHttp;

impl Http for UreqHttp {
    fn request(&self, req: &Req) -> Result<Resp, String> {
        use std::io::Read;
        let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(std::time::Duration::from_secs(15))).build();
        let agent = ureq::Agent::new_with_config(config);
        let mut built = ureq::http::Request::builder().method(ureq::http::Method::from_bytes(req.method.as_bytes()).map_err(|e| e.to_string())?).uri(&req.url);
        for (name, value) in &req.headers {
            built = built.header(name.as_str(), value.as_str());
        }
        built = built.header("User-Agent", "Limoniter");
        let sent = built.body(req.body.clone()).map_err(|e| e.to_string())?;
        let response = agent.run(sent).map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let headers = response.headers().iter().map(|(n, v)| (n.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let mut body = Vec::new();
        response.into_body().into_reader().take(8 << 20).read_to_end(&mut body).map_err(|e| e.to_string())?;
        Ok(Resp { status, headers, body })
    }
}

/// What can go wrong, to be told to the person in plain words (`words`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NotSignedIn,
    /// No answer from Spotify at all.
    Offline(String),
    /// Playback control is for Premium accounts.
    PremiumRequired,
    /// No Spotify app is open anywhere to play on.
    NoDevice,
    /// 429: wait this many seconds. `quota` when Spotify said the quota is used up.
    Slow { wait: u64, quota: bool },
    /// The sign-in no longer works.
    SignInEnded,
    /// Anything else Spotify said, with its status.
    Other(u16, String),
}

impl Problem {
    pub fn words(&self) -> String {
        use crate::i18n::{tf, tr};
        match self {
            Problem::NotSignedIn => tr("Not signed in to Spotify. Sign in from Settings, Sound, Spotify.").to_string(),
            Problem::Offline(_) => tr("Spotify can't be reached. Check the internet connection.").to_string(),
            Problem::PremiumRequired => tr("Spotify Premium is needed to control playback. A free account can browse, but can't play from here.").to_string(),
            Problem::NoDevice => tr("Open Spotify on a computer, phone or speaker first, then choose it as the device.").to_string(),
            Problem::Slow { wait, quota: true } => tf!("Spotify says this app has used its quota for now. Trying again in {wait} seconds."),
            Problem::Slow { wait, quota: false } => tf!("Spotify asks to slow down. Trying again in {wait} seconds."),
            Problem::SignInEnded => tr("Spotify's sign-in has ended. Sign in again from Settings, Sound, Spotify.").to_string(),
            Problem::Other(status, message) if message.is_empty() => tf!("Spotify answered with an error ({status})."),
            Problem::Other(status, message) => tf!("Spotify answered with an error ({status}): {message}"),
        }
    }
}

/// Percent-encoding for a query value or a form field.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The reverse, for the callback's query.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if bytes.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) => {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap_or(b'?'));
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads a Spotify error body: its reason (`PREMIUM_REQUIRED`, `NO_ACTIVE_DEVICE`, `QUOTA_EXCEEDED`) and message.
pub fn error_of(body: &Value) -> (String, String) {
    let error = &body["error"];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    // Either `{"error":{"status":403,"message":"..","reason":".."}}` or the token endpoint's `{"error":"..","error_description":".."}`.
    match error {
        Value::Object(_) => (text(&error["reason"]), text(&error["message"])),
        Value::String(s) => (s.clone(), text(&body["error_description"])),
        _ => (String::new(), String::new()),
    }
}

/// What a failed answer means.
pub fn problem_from(resp: &Resp) -> Problem {
    let body = resp.json();
    let (reason, message) = error_of(&body);
    let upper = reason.to_uppercase();
    match resp.status {
        401 => Problem::SignInEnded,
        403 if upper == "PREMIUM_REQUIRED" || message.to_lowercase().contains("premium required") => Problem::PremiumRequired,
        404 if upper == "NO_ACTIVE_DEVICE" || message.to_lowercase().contains("no active device") => Problem::NoDevice,
        429 => {
            let wait = resp.header("retry-after").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(5);
            Problem::Slow { wait, quota: upper == "QUOTA_EXCEEDED" }
        }
        status => Problem::Other(status, message),
    }
}

// ---------- What Spotify describes ----------

/// A picture at an address, as wide as Spotify says.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Image {
    pub url: String,
    pub width: u32,
}

/// The picture nearest `want` pixels wide, preferring one at least that wide.
pub fn pick_image(images: &[Image], want: u32) -> Option<&Image> {
    let big = images.iter().filter(|i| i.width >= want).min_by_key(|i| i.width);
    big.or_else(|| images.iter().max_by_key(|i| i.width)).or(images.first())
}

fn images_of(v: &Value) -> Vec<Image> {
    v.as_array().map(|a| a.iter().filter_map(|i| Some(Image { url: i["url"].as_str()?.to_string(), width: i["width"].as_u64().unwrap_or(0) as u32 })).collect()).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub length_ms: u64,
    /// Where it is on open.spotify.com.
    pub link: String,
    pub images: Vec<Image>,
}

impl Track {
    pub fn parse(v: &Value) -> Option<Track> {
        let name = v["name"].as_str()?;
        let artists = v["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).or_else(|| v["show"]["publisher"].as_str().map(str::to_string)).unwrap_or_default();
        let images = if v["album"]["images"].is_array() { images_of(&v["album"]["images"]) } else { images_of(&v["images"]) };
        Some(Track {
            uri: v["uri"].as_str().unwrap_or_default().to_string(),
            name: name.to_string(),
            artists,
            album: v["album"]["name"].as_str().or_else(|| v["show"]["name"].as_str()).unwrap_or_default().to_string(),
            length_ms: v["duration_ms"].as_u64().unwrap_or(0),
            link: v["external_urls"]["spotify"].as_str().unwrap_or_default().to_string(),
            images,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Playlist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub owner: String,
    pub total: u64,
    pub link: String,
}

impl Playlist {
    pub fn parse(v: &Value) -> Option<Playlist> {
        Some(Playlist {
            id: v["id"].as_str()?.to_string(),
            uri: v["uri"].as_str().unwrap_or_default().to_string(),
            name: v["name"].as_str().unwrap_or_default().to_string(),
            owner: v["owner"]["display_name"].as_str().unwrap_or_default().to_string(),
            // The count sits under `tracks` and, since 2026, under `items`.
            total: v["items"]["total"].as_u64().or_else(|| v["tracks"]["total"].as_u64()).unwrap_or(0),
            link: v["external_urls"]["spotify"].as_str().unwrap_or_default().to_string(),
        })
    }
}

/// One page of a list, and where the next is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub next: bool,
}

pub fn playlists_page(v: &Value) -> Page<Playlist> {
    let items: Vec<Playlist> = v["items"].as_array().map(|a| a.iter().filter_map(Playlist::parse).collect()).unwrap_or_default();
    Page { items, total: v["total"].as_u64().unwrap_or(0), next: v["next"].is_string() }
}

/// A page of a playlist's items or of the liked songs. An item is `{"track": {...}}` or, in the newer shape, `{"item": {...}}`;
/// one that has gone (null) is skipped, as is a local file that Spotify can't play.
pub fn tracks_page(v: &Value) -> Page<Track> {
    let items = v["items"].as_array().map(|a| a.iter().filter_map(|i| Track::parse(if i["item"].is_object() { &i["item"] } else { &i["track"] })).filter(|t| !t.uri.is_empty() && !t.uri.starts_with("spotify:local:")).collect()).unwrap_or_default();
    Page { items, total: v["total"].as_u64().unwrap_or(0), next: v["next"].is_string() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    Context,
    Track,
}

impl Repeat {
    pub fn word(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::Context => "context",
            Repeat::Track => "track",
        }
    }

    pub fn from_word(word: &str) -> Repeat {
        match word {
            "context" => Repeat::Context,
            "track" => Repeat::Track,
            _ => Repeat::Off,
        }
    }

    /// What a click on the repeat button goes to.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::Context,
            Repeat::Context => Repeat::Track,
            Repeat::Track => Repeat::Off,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub active: bool,
    pub volume: Option<u8>,
}

impl Device {
    pub fn parse(v: &Value) -> Option<Device> {
        Some(Device {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            name: v["name"].as_str()?.to_string(),
            kind: v["type"].as_str().unwrap_or_default().to_string(),
            active: v["is_active"].as_bool().unwrap_or(false),
            volume: v["volume_percent"].as_u64().map(|p| p.min(100) as u8),
        })
    }
}

pub fn devices_of(v: &Value) -> Vec<Device> {
    v["devices"].as_array().map(|a| a.iter().filter_map(Device::parse).collect()).unwrap_or_default()
}

/// What the player is doing.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Player {
    pub device: Option<Device>,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub progress_ms: u64,
    pub track: Option<Track>,
    pub context: String,
}

impl Player {
    pub fn parse(v: &Value) -> Option<Player> {
        if !v.is_object() {
            return None;
        }
        Some(Player {
            device: Device::parse(&v["device"]),
            playing: v["is_playing"].as_bool().unwrap_or(false),
            shuffle: v["shuffle_state"].as_bool().unwrap_or(false),
            repeat: Repeat::from_word(v["repeat_state"].as_str().unwrap_or("off")),
            progress_ms: v["progress_ms"].as_u64().unwrap_or(0),
            track: Track::parse(&v["item"]),
            context: v["context"]["uri"].as_str().unwrap_or_default().to_string(),
        })
    }
}

/// `/me`: the name to show.
pub fn display_name(v: &Value) -> String {
    v["display_name"].as_str().filter(|s| !s.is_empty()).or_else(|| v["id"].as_str()).unwrap_or_default().to_string()
}

// ---------- What is asked ----------

pub fn api(path: &str) -> String {
    format!("{API}{path}")
}

/// `/me/player/NAME?device_id=ID&k=v`.
pub fn player_path(name: &str, device: Option<&str>, query: &[(&str, String)]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(device) = device.filter(|d| !d.is_empty()) {
        parts.push(format!("device_id={}", encode(device)));
    }
    parts.extend(query.iter().map(|(k, v)| format!("{k}={}", encode(v))));
    let tail = if name.is_empty() { String::new() } else { format!("/{name}") };
    let query = if parts.is_empty() { String::new() } else { format!("?{}", parts.join("&")) };
    format!("/me/player{tail}{query}")
}

/// The body of "start playing": a context (a playlist, album) from a track, or a list of tracks from one; none to resume.
pub fn play_body(context: Option<&str>, uris: &[String], from: Option<&str>) -> Option<Value> {
    let offset = from.map(|uri| json!({ "uri": uri }));
    match (context.filter(|c| !c.is_empty()), uris.is_empty()) {
        (Some(context), _) => {
            let mut body = json!({ "context_uri": context });
            if let Some(offset) = offset {
                body["offset"] = offset;
            }
            Some(body)
        }
        (None, false) => {
            let mut body = json!({ "uris": uris });
            if let Some(offset) = offset {
                body["offset"] = offset;
            }
            Some(body)
        }
        (None, true) => None,
    }
}

/// Where a track or playlist is on the web, from its URI (`spotify:playlist:ID`), for "Open in Spotify".
pub fn web_link(uri: &str) -> Option<String> {
    let mut parts = uri.split(':');
    (parts.next()? == "spotify").then_some(())?;
    let kind = parts.next()?;
    let id = parts.next()?;
    (!id.is_empty() && kind != "local" && kind.chars().all(|c| c.is_ascii_lowercase())).then(|| format!("https://open.spotify.com/{kind}/{id}"))
}
