//! Spotify as a remote: the signed-in client (tokens kept fresh, rate limits honoured), what the panel shows (the
//! snapshot), and the thread that does all the web calls so that the window never waits. Every call goes through
//! `spotify_api::Http` and the secret store through `spotify_auth::Secrets`, so tests use fakes and nothing here
//! needs the network. Spotify plays the sound; this only sends it commands (Spotify Connect).

use crate::spotify_api::{self as api, Device, Http, Player, Playlist, Problem, Repeat, Req, Track};
use crate::spotify_auth::{self as auth, Pending, Secrets, Tokens};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The list key for the liked songs.
pub const LIKED: &str = "liked";

/// Opens the sign-in page.
pub type Opener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

// ---------- The client ----------

/// The signed-in side of the Web API: a token to send, refreshed before it runs out, and a wait when Spotify says slow down.
pub struct Client {
    http: Arc<dyn Http>,
    secrets: Arc<dyn Secrets>,
    pub client_id: String,
    access: Option<(String, Instant)>,
    refresh: Option<String>,
    backoff: Option<Instant>,
    strikes: u32,
}

/// How early before it runs out an access token is replaced.
const EARLY: Duration = Duration::from_secs(60);

impl Client {
    pub fn new(http: Arc<dyn Http>, secrets: Arc<dyn Secrets>, client_id: &str) -> Client {
        Client { http, secrets, client_id: client_id.trim().to_string(), access: None, refresh: None, backoff: None, strikes: 0 }
    }

    pub fn has_refresh(&mut self) -> bool {
        if self.refresh.is_none() && !self.client_id.is_empty() {
            self.refresh = self.secrets.get();
        }
        self.refresh.is_some()
    }

    fn take(&mut self, tokens: Tokens) {
        self.access = Some((tokens.access, Instant::now() + Duration::from_secs(tokens.expires_in)));
        if let Some(refresh) = tokens.refresh {
            // Kept for next time. If the store won't take it, this run still works.
            let _ = self.secrets.set(&refresh);
            self.refresh = Some(refresh);
        }
    }

    /// Gives the code from the browser to Spotify, for tokens.
    pub fn finish_sign_in(&mut self, pending: &Pending, code: &str) -> Result<(), Problem> {
        let tokens = auth::token_call(self.http.as_ref(), &auth::exchange_request(&self.client_id, code, &pending.verifier))?;
        self.take(tokens);
        Ok(())
    }

    pub fn sign_out(&mut self) {
        self.access = None;
        self.refresh = None;
        self.backoff = None;
        self.strikes = 0;
        self.secrets.clear();
    }

    fn token(&mut self) -> Result<String, Problem> {
        if let Some((token, until)) = &self.access
            && Instant::now() + EARLY < *until
        {
            return Ok(token.clone());
        }
        if !self.has_refresh() {
            return Err(Problem::NotSignedIn);
        }
        let refresh = self.refresh.clone().unwrap_or_default();
        match auth::token_call(self.http.as_ref(), &auth::refresh_request(&self.client_id, &refresh)) {
            Ok(tokens) => {
                self.take(tokens);
                Ok(self.access.as_ref().map(|(t, _)| t.clone()).unwrap_or_default())
            }
            Err(Problem::SignInEnded) => {
                self.sign_out();
                Err(Problem::SignInEnded)
            }
            Err(other) => Err(other),
        }
    }

    /// How long Spotify has asked to be left alone, if it has.
    pub fn waiting(&self) -> Option<u64> {
        self.backoff.map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1).filter(|_| self.backoff.is_some_and(|t| t > Instant::now()))
    }

    /// A call to the Web API: `path` follows `/v1`. A body is JSON. What comes back is its JSON (null if it has none).
    pub fn call(&mut self, method: &'static str, path: &str, body: Option<&Value>) -> Result<Value, Problem> {
        if let Some(wait) = self.waiting() {
            return Err(Problem::Slow { wait, quota: false });
        }
        let mut again = true;
        loop {
            let token = self.token()?;
            let mut headers = vec![("Authorization".to_string(), format!("Bearer {token}"))];
            if body.is_some() {
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
            }
            let req = Req { method, url: api::api(path), headers, body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default() };
            let resp = self.http.request(&req).map_err(Problem::Offline)?;
            match resp.status {
                200..=299 => {
                    self.strikes = 0;
                    return Ok(resp.json());
                }
                // The token was refused: one more try with a new one.
                401 if again => {
                    again = false;
                    self.access = None;
                }
                429 => {
                    let Problem::Slow { wait, quota } = api::problem_from(&resp) else { return Err(Problem::Other(429, String::new())) };
                    // Backs off at least as long as asked, longer each time it happens again.
                    self.strikes = (self.strikes + 1).min(8);
                    let wait = wait.max(1 << self.strikes).min(300);
                    self.backoff = Some(Instant::now() + Duration::from_secs(wait));
                    return Err(Problem::Slow { wait, quota });
                }
                _ => return Err(api::problem_from(&resp)),
            }
        }
    }

    /// A picture's bytes, from Spotify's image server (no token goes there).
    pub fn picture(&self, url: &str) -> Option<Vec<u8>> {
        let resp = self.http.request(&Req { method: "GET", url: url.to_string(), ..Req::default() }).ok()?;
        (resp.status == 200).then_some(resp.body)
    }
}

// ---------- What the panel shows ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Account {
    #[default]
    SignedOut,
    /// The browser has the sign-in page open and Limoniter is waiting for it.
    Waiting,
    SignedIn,
}

/// A cover, small and decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    pub size: [usize; 2],
    pub rgba: Arc<Vec<u8>>,
}

/// A playlist's tracks, as many as have been fetched.
#[derive(Clone, Debug, Default)]
pub struct TrackList {
    pub tracks: Vec<Track>,
    pub total: u64,
    pub more: bool,
    pub loading: bool,
    /// The first page has come (or failed to), so it isn't asked for again by itself.
    pub loaded: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub account: Account,
    pub name: String,
    pub playlists: Vec<Playlist>,
    pub playlists_loaded: bool,
    pub lists: HashMap<String, TrackList>,
    pub player: Option<Player>,
    /// When `player` was read, so that the position can go on moving between reads.
    pub player_at: Option<Instant>,
    pub devices: Vec<Device>,
    pub devices_loaded: bool,
    /// The device chosen to play on; empty for whichever is active.
    pub chosen_device: String,
    pub problem: Option<Problem>,
    /// A message of our own (the sign-in couldn't start).
    pub note: Option<String>,
    pub covers: HashMap<String, Cover>,
}

impl Snapshot {
    pub fn signed_in(&self) -> bool {
        self.account == Account::SignedIn
    }

    /// Where the track has got to now, in milliseconds.
    pub fn progress_ms(&self) -> u64 {
        let Some(p) = &self.player else { return 0 };
        let gone = if p.playing { self.player_at.map_or(0, |t| t.elapsed().as_millis() as u64) } else { 0 };
        let length = p.track.as_ref().map_or(u64::MAX, |t| t.length_ms);
        (p.progress_ms + gone).min(length)
    }

    /// The device to send play to: the one chosen, else the active one, else the first.
    pub fn device_to_play_on(&self) -> Option<String> {
        let ids = |d: &Device| (!d.id.is_empty()).then(|| d.id.clone());
        if !self.chosen_device.is_empty() && self.devices.iter().any(|d| d.id == self.chosen_device) {
            return Some(self.chosen_device.clone());
        }
        if let Some(d) = self.player.as_ref().and_then(|p| p.device.as_ref()).and_then(ids) {
            return Some(d);
        }
        self.devices.iter().find(|d| d.active).and_then(ids).or_else(|| self.devices.first().and_then(ids))
    }

    /// What's wrong that the person should be told: a problem from a call, else no device.
    pub fn trouble(&self) -> Option<Problem> {
        if !self.signed_in() {
            return None;
        }
        self.problem.clone().or_else(|| (self.devices_loaded && self.devices.is_empty() && self.player.as_ref().is_none_or(|p| p.device.is_none())).then_some(Problem::NoDevice))
    }
}

/// What the window asks the thread to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    SignIn,
    CancelSignIn,
    SignOut,
    ClientId(String),
    /// Playlists and devices read again.
    Refresh,
    Tracks { key: String, offset: u64 },
    Play { context: Option<String>, uris: Vec<String>, from: Option<String> },
    Resume,
    Pause,
    Next,
    Previous,
    Seek(u64),
    Volume(u8),
    Shuffle(bool),
    Repeat(Repeat),
    Transfer(String),
    Devices,
    Cover(String),
}

/// The pieces the thread works with, apart from the thread itself: tests drive this directly.
pub struct Core {
    pub client: Client,
    pub snap: Snapshot,
    pub pending: Option<Pending>,
    }

const PAGE: u64 = 50;
const MOST_PLAYLIST_PAGES: u64 = 20;
const COVER_SIDE: usize = 160;
const MOST_COVERS: usize = 24;

impl Core {
    pub fn new(client: Client) -> Core {
        Core { client, snap: Snapshot::default(), pending: None }
    }

    fn fail(&mut self, problem: Problem) {
        if problem == Problem::SignInEnded {
            self.snap = Snapshot { account: Account::SignedOut, note: Some(problem.words()), ..Snapshot::default() };
        } else {
            self.snap.problem = Some(problem);
        }
    }

    /// With a refresh token kept from before, signs in again quietly.
    pub fn restore(&mut self) {
        if self.client.client_id.is_empty() || !self.client.has_refresh() {
            return;
        }
        self.after_sign_in();
    }

    /// Reads who it is and what there is to play, once there are tokens.
    fn after_sign_in(&mut self) {
        match self.client.call("GET", "/me", None) {
            Ok(me) => {
                self.snap.account = Account::SignedIn;
                self.snap.name = api::display_name(&me);
                self.snap.problem = None;
                self.snap.note = None;
                self.load_playlists();
                self.load_devices();
                self.poll();
            }
            Err(p) => self.fail(p),
        }
    }

    pub fn begin_sign_in(&mut self) -> Option<Pending> {
        if self.client.client_id.is_empty() {
            return None;
        }
        let pending = auth::begin(&self.client.client_id);
        self.pending = Some(pending.clone());
        self.snap.account = Account::Waiting;
        self.snap.note = None;
        Some(pending)
    }

    /// The browser came back (or didn't).
    pub fn callback(&mut self, state: &str, result: Result<String, auth::CallbackError>) {
        let Some(pending) = self.pending.clone().filter(|p| p.state == state) else { return };
        self.pending = None;
        match result {
            Err(e) => {
                self.snap.account = Account::SignedOut;
                self.snap.note = Some(e.words());
            }
            Ok(code) => match self.client.finish_sign_in(&pending, &code) {
                Ok(()) => self.after_sign_in(),
                Err(p) => {
                    self.snap.account = Account::SignedOut;
                    self.snap.note = Some(p.words());
                }
            },
        }
    }

    pub fn cancel_sign_in(&mut self) {
        self.pending = None;
        if self.snap.account == Account::Waiting {
            self.snap.account = Account::SignedOut;
        }
    }

    pub fn sign_out(&mut self) {
        self.client.sign_out();
        self.pending = None;
        self.snap = Snapshot::default();
    }

    pub fn load_playlists(&mut self) {
        let mut all = Vec::new();
        for page in 0..MOST_PLAYLIST_PAGES {
            match self.client.call("GET", &format!("/me/playlists?limit={PAGE}&offset={}", page * PAGE), None) {
                Ok(v) => {
                    let got = api::playlists_page(&v);
                    let (empty, next) = (got.items.is_empty(), got.next);
                    all.extend(got.items);
                    if !next || empty {
                        break;
                    }
                }
                Err(p) => {
                    self.fail(p);
                    break;
                }
            }
        }
        self.snap.playlists = all;
        self.snap.playlists_loaded = true;
    }

    pub fn load_tracks(&mut self, key: &str, offset: u64) {
        let path = if key == LIKED { format!("/me/tracks?limit={PAGE}&offset={offset}") } else { format!("/playlists/{}/items?limit={PAGE}&offset={offset}", api::encode(key)) };
        let entry = self.snap.lists.entry(key.to_string()).or_default();
        if offset == 0 {
            *entry = TrackList::default();
        }
        entry.loading = true;
        match self.client.call("GET", &path, None) {
            Ok(v) => {
                let got = api::tracks_page(&v);
                let entry = self.snap.lists.entry(key.to_string()).or_default();
                // A page read twice (two asks at once) isn't added twice.
                if offset as usize == entry.tracks.len() || offset == 0 {
                    entry.tracks.extend(got.items);
                    entry.more = got.next;
                    entry.total = got.total;
                }
                entry.loading = false;
                entry.loaded = true;
            }
            Err(p) => {
                if let Some(e) = self.snap.lists.get_mut(key) {
                    e.loading = false;
                    e.loaded = true;
                    e.more = false;
                }
                self.fail(p);
            }
        }
    }

    pub fn load_devices(&mut self) {
        match self.client.call("GET", "/me/player/devices", None) {
            Ok(v) => {
                self.snap.devices = api::devices_of(&v);
                self.snap.devices_loaded = true;
            }
            Err(p) => self.fail(p),
        }
    }

    /// Looks at the player. Nothing playing anywhere is an answer, not a problem.
    pub fn poll(&mut self) {
        if !self.snap.signed_in() {
            return;
        }
        match self.client.call("GET", "/me/player", None) {
            Ok(v) => {
                self.snap.player = Player::parse(&v);
                self.snap.player_at = Some(Instant::now());
                if !matches!(self.snap.problem, Some(Problem::Slow { .. })) || self.client.waiting().is_none() {
                    self.snap.problem = None;
                }
            }
            Err(p) => self.fail(p),
        }
    }

    fn command(&mut self, method: &'static str, path: String, body: Option<Value>) -> bool {
        match self.client.call(method, &path, body.as_ref()) {
            Ok(_) => {
                self.snap.problem = None;
                true
            }
            Err(p) => {
                self.fail(p);
                false
            }
        }
    }

    pub fn handle(&mut self, cmd: Cmd) {
        // The commands that need a signed-in account.
        let needs = !matches!(cmd, Cmd::SignIn | Cmd::CancelSignIn | Cmd::SignOut | Cmd::ClientId(_));
        if needs && !self.snap.signed_in() {
            return;
        }
        match cmd {
            Cmd::SignIn | Cmd::CancelSignIn => {}
            Cmd::SignOut => self.sign_out(),
            Cmd::ClientId(id) => {
                let id = id.trim().to_string();
                if id != self.client.client_id {
                    self.sign_out();
                    self.client.client_id = id;
                }
            }
            Cmd::Refresh => {
                self.load_playlists();
                self.load_devices();
                self.poll();
            }
            Cmd::Tracks { key, offset } => self.load_tracks(&key, offset),
            Cmd::Play { context, uris, from } => {
                let device = self.snap.device_to_play_on();
                let body = api::play_body(context.as_deref(), &uris, from.as_deref());
                if self.command("PUT", api::player_path("play", device.as_deref(), &[]), body) {
                    if let Some(p) = self.snap.player.as_mut() {
                        p.playing = true;
                    }
                    self.poll();
                }
            }
            Cmd::Resume => {
                let device = self.snap.device_to_play_on();
                if self.command("PUT", api::player_path("play", device.as_deref(), &[]), None)
                    && let Some(p) = self.snap.player.as_mut()
                {
                    p.playing = true;
                }
            }
            Cmd::Pause => {
                if self.command("PUT", api::player_path("pause", None, &[]), None)
                    && let Some(p) = self.snap.player.as_mut()
                {
                    p.playing = false;
                }
            }
            Cmd::Next => {
                if self.command("POST", api::player_path("next", None, &[]), None) {
                    self.poll();
                }
            }
            Cmd::Previous => {
                if self.command("POST", api::player_path("previous", None, &[]), None) {
                    self.poll();
                }
            }
            Cmd::Seek(ms) => {
                if self.command("PUT", api::player_path("seek", None, &[("position_ms", ms.to_string())]), None)
                    && let Some(p) = self.snap.player.as_mut()
                {
                    p.progress_ms = ms;
                    self.snap.player_at = Some(Instant::now());
                }
            }
            Cmd::Volume(v) => {
                let v = v.min(100);
                if self.command("PUT", api::player_path("volume", None, &[("volume_percent", v.to_string())]), None)
                    && let Some(d) = self.snap.player.as_mut().and_then(|p| p.device.as_mut())
                {
                    d.volume = Some(v);
                }
            }
            Cmd::Shuffle(on) => {
                if self.command("PUT", api::player_path("shuffle", None, &[("state", on.to_string())]), None)
                    && let Some(p) = self.snap.player.as_mut()
                {
                    p.shuffle = on;
                }
            }
            Cmd::Repeat(mode) => {
                if self.command("PUT", api::player_path("repeat", None, &[("state", mode.word().to_string())]), None)
                    && let Some(p) = self.snap.player.as_mut()
                {
                    p.repeat = mode;
                }
            }
            Cmd::Transfer(id) => {
                self.snap.chosen_device.clone_from(&id);
                let body = serde_json::json!({ "device_ids": [id], "play": self.snap.player.as_ref().is_some_and(|p| p.playing) });
                if self.command("PUT", api::player_path("", None, &[]), Some(body)) {
                    self.load_devices();
                    self.poll();
                }
            }
            Cmd::Devices => self.load_devices(),
            Cmd::Cover(url) => self.load_cover(&url),
        }
    }

    fn load_cover(&mut self, url: &str) {
        if self.snap.covers.contains_key(url) {
            return;
        }
        if self.snap.covers.len() >= MOST_COVERS {
            self.snap.covers.clear();
        }
        let cover = self.client.picture(url).and_then(|b| crate::geo_tiles::decode_tile(&b)).filter(|(w, h, _)| *w > 0 && *h > 0).map(|(w, h, rgba)| shrink([w, h], &rgba));
        // A picture that can't be had is kept as nothing, so it isn't asked for over and over.
        self.snap.covers.insert(url.to_string(), cover.unwrap_or(Cover { size: [0, 0], rgba: Arc::new(Vec::new()) }));
    }
}

/// A picture scaled down (taking the nearest pixel) to fit `COVER_SIDE`.
fn shrink(size: [usize; 2], rgba: &[u8]) -> Cover {
    let [w, h] = size;
    let scale = (w.max(h) as f32 / COVER_SIDE as f32).max(1.0);
    let (nw, nh) = (((w as f32 / scale) as usize).max(1), ((h as f32 / scale) as usize).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = (((x as f32 * scale) as usize).min(w - 1), ((y as f32 * scale) as usize).min(h - 1));
            let at = (sy * w + sx) * 4;
            out.extend_from_slice(rgba.get(at..at + 4).unwrap_or(&[0, 0, 0, 255]));
        }
    }
    Cover { size: [nw, nh], rgba: Arc::new(out) }
}

// ---------- The thread ----------

enum Msg {
    Cmd(Cmd),
    Callback { state: String, result: Result<String, auth::CallbackError> },
    Stop,
}

/// How long the browser is waited for.
const SIGN_IN_WAIT: Duration = Duration::from_secs(180);

/// The thread, and the last thing it saw. Without a thread (`idle`), nothing is asked of Spotify.
pub struct Spotify {
    shared: Arc<Mutex<Snapshot>>,
    tx: Option<Sender<Msg>>,
    /// How often the player is looked at, in milliseconds.
    every: Arc<AtomicU64>,
    asked: Mutex<HashSet<String>>,
    closing: Arc<AtomicBool>,
}

/// While the panel is shown, and when it isn't.
pub const FAST: Duration = Duration::from_millis(1000);
pub const SLOW: Duration = Duration::from_millis(5000);

impl Spotify {
    pub fn idle() -> Spotify {
        Spotify { shared: Arc::new(Mutex::new(Snapshot::default())), tx: None, every: Arc::new(AtomicU64::new(SLOW.as_millis() as u64)), asked: Mutex::new(HashSet::new()), closing: Arc::new(AtomicBool::new(false)) }
    }

    /// Starts the thread. `wake` is called when what's shown has changed.
    pub fn start(http: Arc<dyn Http>, secrets: Arc<dyn Secrets>, opener: Opener, client_id: &str, wake: impl Fn() + Send + Sync + 'static) -> Spotify {
        let mut me = Spotify::idle();
        let (tx, rx) = mpsc::channel();
        let (shared, every, closing, own_tx) = (Arc::clone(&me.shared), Arc::clone(&me.every), Arc::clone(&me.closing), tx.clone());
        let id = client_id.to_string();
        let spawned = std::thread::Builder::new().name("spotify".into()).spawn(move || {
            let core = Core::new(Client::new(http, secrets, &id));
            run(core, &shared, &rx, &own_tx, &opener, &wake, &every, &closing);
        });
        me.tx = spawned.ok().map(|_| tx);
        me
    }

    pub fn is_running(&self) -> bool {
        self.tx.is_some()
    }

    /// Reads the snapshot (briefly: don't wait on anything inside).
    pub fn view<R>(&self, f: impl FnOnce(&Snapshot) -> R) -> R {
        let held = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&held)
    }

    pub fn signed_in(&self) -> bool {
        self.view(Snapshot::signed_in)
    }

    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Cmd(cmd));
        }
    }

    pub fn set_every(&self, every: Duration) {
        self.every.store(every.as_millis() as u64, Ordering::Relaxed);
    }

    /// Asks for a track list's next page, once (the list says it's loading until it's come).
    pub fn want_tracks(&self, key: &str) {
        let offset = {
            let mut held = self.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let list = held.lists.entry(key.to_string()).or_default();
            if list.loading || (list.loaded && !list.more) {
                return;
            }
            list.loading = true;
            list.tracks.len() as u64
        };
        self.send(Cmd::Tracks { key: key.to_string(), offset });
    }

    /// The same list read again from its start.
    pub fn reload_tracks(&self, key: &str) {
        if let Ok(mut held) = self.shared.lock() {
            held.lists.remove(key);
        }
        self.want_tracks(key);
    }

    /// A cover to have ready, asked for once.
    pub fn want_cover(&self, url: &str) {
        if self.view(|s| s.covers.contains_key(url)) {
            if let Ok(mut asked) = self.asked.lock() {
                asked.remove(url);
            }
            return;
        }
        if self.asked.lock().is_ok_and(|mut a| a.insert(url.to_string())) {
            self.send(Cmd::Cover(url.to_string()));
        }
    }

    /// A stand-in with no thread: the snapshot is set by hand and the commands come out of the receiver.
    #[cfg(test)]
    pub fn for_test() -> (Spotify, Receiver<Cmd>) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let (commands, out) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Msg::Cmd(c)) = rx.recv() {
                let _ = commands.send(c);
            }
        });
        let mut me = Spotify::idle();
        me.tx = Some(tx);
        (me, out)
    }

    #[cfg(test)]
    pub fn set(&self, f: impl FnOnce(&mut Snapshot)) {
        f(&mut self.shared.lock().unwrap());
    }
}

impl Drop for Spotify {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Stop);
        }
    }
}

/// Waits for the browser at the loopback address, then tells the thread what came. It stops when `stop` or `closing` is set.
fn listen(pending: &Pending, tx: &Sender<Msg>, stop: &Arc<AtomicBool>, closing: &Arc<AtomicBool>) -> Result<(), String> {
    use std::net::TcpListener;
    let listener = TcpListener::bind(("127.0.0.1", auth::PORT)).map_err(|e| crate::i18n::tf!("The sign-in can't listen on port {} ({e}). Another program may be using it.", auth::PORT))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (state, tx, stop, closing) = (pending.state.clone(), tx.clone(), Arc::clone(stop), Arc::clone(closing));
    std::thread::Builder::new()
        .name("spotify-sign-in".into())
        .spawn(move || {
            let began = Instant::now();
            while !stop.load(Ordering::Relaxed) && !closing.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        match auth::serve_callback(&mut stream, &state) {
                            // Another request to the port (the browser asking for its icon): carry on waiting.
                            Err(auth::CallbackError::NotCallback) => {}
                            result => {
                                let _ = tx.send(Msg::Callback { state, result });
                                return;
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if began.elapsed() > SIGN_IN_WAIT {
                            let _ = tx.send(Msg::Callback { state, result: Err(auth::CallbackError::NoCode) });
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => return,
                }
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
fn run(mut core: Core, shared: &Mutex<Snapshot>, rx: &Receiver<Msg>, tx: &Sender<Msg>, opener: &Opener, wake: &dyn Fn(), every: &AtomicU64, closing: &Arc<AtomicBool>) {
    let mut stop: Option<Arc<AtomicBool>> = None;
    core.restore();
    publish(&core, shared, true, wake);
    let mut wait = Duration::from_millis(every.load(Ordering::Relaxed));
    loop {
        let before = core.snap.player.clone();
        match rx.recv_timeout(wait) {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Msg::Callback { state, result }) => core.callback(&state, result),
            Ok(Msg::Cmd(Cmd::SignIn)) => {
                if core.snap.account != Account::Waiting
                    && let Some(pending) = core.begin_sign_in()
                {
                    let flag = Arc::new(AtomicBool::new(false));
                    stop = Some(Arc::clone(&flag));
                    let started = listen(&pending, tx, &flag, closing).and_then(|()| opener(&pending.url));
                    if let Err(why) = started {
                        core.cancel_sign_in();
                        core.snap.note = Some(why);
                    }
                }
            }
            Ok(Msg::Cmd(Cmd::CancelSignIn)) => {
                if let Some(flag) = stop.take() {
                    flag.store(true, Ordering::Relaxed);
                }
                core.cancel_sign_in();
            }
            Ok(Msg::Cmd(cmd)) => {
                let quick = matches!(cmd, Cmd::Play { .. } | Cmd::Next | Cmd::Previous | Cmd::Pause | Cmd::Resume | Cmd::Transfer(_));
                core.handle(cmd);
                // Spotify answers a command a moment late: look again soon.
                if quick {
                    wait = Duration::from_millis(350);
                    publish(&core, shared, true, wake);
                    continue;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if core.snap.signed_in() && core.client.waiting().is_none() {
                    core.poll();
                }
            }
        }
        wait = Duration::from_millis(every.load(Ordering::Relaxed));
        let fast = wait <= Duration::from_millis(1500);
        let changed = fast || before.as_ref().map(|p| (p.playing, p.shuffle, p.repeat, p.track.clone(), p.device.clone())) != core.snap.player.as_ref().map(|p| (p.playing, p.shuffle, p.repeat, p.track.clone(), p.device.clone()));
        publish(&core, shared, changed, wake);
    }
}

fn publish(core: &Core, shared: &Mutex<Snapshot>, wake_up: bool, wake: &dyn Fn()) {
    if let Ok(mut held) = shared.lock() {
        *held = core.snap.clone();
    }
    if wake_up {
        wake();
    }
}

/// A cover texture's key and pixels for a track, if the cover has been fetched.
pub fn cover_for<'a>(snap: &'a Snapshot, track: &'a Track) -> Option<(&'a str, &'a Cover)> {
    let image = api::pick_image(&track.images, 200)?;
    let cover = snap.covers.get(&image.url).filter(|c| c.size[0] > 0)?;
    Some((image.url.as_str(), cover))
}

#[cfg(test)]
#[path = "spotify_tests.rs"]
mod tests;
