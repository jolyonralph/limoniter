//! Now playing: what another program is playing, read from the system's media controls (Windows' media session,
//! MPRIS on Linux), and the courtesy that pauses it while Limoniter makes a sound. The system is reached through
//! one small trait (`Backend`) so tests use a fake; its calls block, so they run on a thread of their own that polls
//! about twice a second. The window only reads the last state and sends commands.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the strip can ask the other program to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
}

/// A cover picture as the system gave it, or small and decoded for drawing.
#[derive(Clone, Debug)]
pub enum Art {
    /// A picture file to read (an MPRIS `file://` art URL).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only MPRIS names a picture file"))]
    File(PathBuf),
    /// A PNG or JPEG as the system handed it over.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only Windows hands over the picture itself"))]
    Encoded(Arc<[u8]>),
    /// Width, height and RGBA bytes, small enough to keep as a texture.
    Pixels([usize; 2], Arc<Vec<u8>>),
}

#[derive(Clone, Debug)]
pub struct Cover {
    /// Says which picture it is, so that one already decoded isn't decoded again.
    pub key: String,
    pub art: Art,
}

impl PartialEq for Cover {
    fn eq(&self, other: &Cover) -> bool {
        self.key == other.key
    }
}

/// The session another program has open with the system.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Track {
    /// The program's name, as the system gives it.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position: Option<Duration>,
    pub length: Option<Duration>,
    pub cover: Option<Cover>,
}

impl Track {
    /// "Title · Artist", or just the title.
    pub fn line(&self) -> String {
        match (self.title.is_empty(), self.artist.is_empty()) {
            (_, true) => self.title.clone(),
            (true, false) => self.artist.clone(),
            (false, false) => format!("{} \u{B7} {}", self.title, self.artist),
        }
    }

    /// The same track, whatever the position and whether it plays.
    fn same_as(&self, other: &Track) -> bool {
        self.app == other.app && self.title == other.title && self.artist == other.artist && self.album == other.album
    }
}

/// "m:ss" for a time.
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    if seconds >= 3600 { format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60) } else { format!("{}:{:02}", seconds / 60, seconds % 60) }
}

/// The system, as far as this goes: the current session, and what it can be told. Made and used on the thread that
/// polls, so it needn't be `Send` itself.
pub trait Backend {
    /// The session to show, if another program has one.
    fn poll(&mut self) -> Option<Track>;
    fn send(&mut self, command: Command);
}

enum Msg {
    Command(Command),
    Stop,
}

/// The thread that polls, and the last thing it saw.
pub struct NowPlaying {
    shared: Arc<Mutex<Option<Track>>>,
    tx: Option<Sender<Msg>>,
}

/// How often the system is asked.
pub const POLL_EVERY: Duration = Duration::from_millis(500);

impl NowPlaying {
    /// Nothing is asked: no session is shown. (How it stays until the first frame, and in every test.)
    pub fn idle() -> NowPlaying {
        NowPlaying { shared: Arc::new(Mutex::new(None)), tx: None }
    }

    /// Starts polling. `make` builds the backend on the new thread; `wake` is called when what's shown has changed.
    pub fn start(make: impl FnOnce() -> Box<dyn Backend> + Send + 'static, wake: impl Fn() + Send + 'static, every: Duration) -> NowPlaying {
        let shared = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let seen = Arc::clone(&shared);
        let spawned = std::thread::Builder::new().name("now-playing".into()).spawn(move || poll_loop(make(), &seen, &rx, &wake, every));
        NowPlaying { shared, tx: spawned.ok().map(|_| tx) }
    }

    pub fn is_running(&self) -> bool {
        self.tx.is_some()
    }

    /// The last session seen.
    pub fn current(&self) -> Option<Track> {
        self.shared.lock().ok().and_then(|t| t.clone())
    }

    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Command(command));
        }
    }

    /// A stand-in with no thread: the session is set by hand and the commands come out of the receiver.
    #[cfg(test)]
    pub fn for_test() -> (NowPlaying, Receiver<Command>) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let (commands, out) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Msg::Command(c)) = rx.recv() {
                let _ = commands.send(c);
            }
        });
        (NowPlaying { shared: Arc::new(Mutex::new(None)), tx: Some(tx) }, out)
    }

    #[cfg(test)]
    pub fn set(&self, track: Option<Track>) {
        *self.shared.lock().unwrap() = track;
    }
}

impl Drop for NowPlaying {
    fn drop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Stop);
        }
    }
}

fn poll_loop(mut backend: Box<dyn Backend>, shared: &Mutex<Option<Track>>, rx: &Receiver<Msg>, wake: &dyn Fn(), every: Duration) {
    let mut wait = every;
    let mut decoded: Option<(String, Option<Art>)> = None;
    loop {
        match rx.recv_timeout(wait) {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Msg::Command(command)) => {
                backend.send(command);
                // The player answers a moment late: look again soon.
                wait = Duration::from_millis(200).min(every);
            }
            Err(RecvTimeoutError::Timeout) => wait = every,
        }
        let mut now = backend.poll();
        if let Some(cover) = now.as_mut().and_then(|t| t.cover.as_mut()) {
            small_cover(cover, &mut decoded);
        }
        let Ok(mut held) = shared.lock() else { return };
        let changed = match (held.as_ref(), now.as_ref()) {
            (Some(a), Some(b)) => !a.same_as(b) || a.playing != b.playing || a.cover != b.cover,
            (None, None) => false,
            _ => true,
        };
        *held = now;
        drop(held);
        if changed {
            wake();
        }
    }
}

/// How big a cover is kept, each side at most.
const COVER_SIDE: usize = 64;

/// Turns a cover into its small decoded form, remembering the last one so that a picture isn't read again every poll.
fn small_cover(cover: &mut Cover, last: &mut Option<(String, Option<Art>)>) {
    if matches!(cover.art, Art::Pixels(..)) {
        return;
    }
    let art = match last {
        Some((key, art)) if *key == cover.key => art.clone(),
        _ => {
            let bytes: Option<Vec<u8>> = match &cover.art {
                Art::File(path) => std::fs::metadata(path).ok().filter(|m| m.len() <= 16 << 20).and_then(|_| std::fs::read(path).ok()),
                Art::Encoded(bytes) => Some(bytes.to_vec()),
                Art::Pixels(..) => None,
            };
            let art = bytes.and_then(|b| crate::geo_tiles::decode_tile(&b)).map(|(w, h, rgba)| shrink([w, h], &rgba));
            *last = Some((cover.key.clone(), art.clone()));
            art
        }
    };
    match art {
        Some(art) => cover.art = art,
        None => cover.art = Art::Pixels([0, 0], Arc::new(Vec::new())),
    }
}

/// A picture scaled down (by taking the nearest pixel) to fit `COVER_SIDE`.
fn shrink(size: [usize; 2], rgba: &[u8]) -> Art {
    let [w, h] = size;
    let scale = (w.max(h) as f32 / COVER_SIDE as f32).max(1.0);
    let (nw, nh) = (((w as f32 / scale) as usize).max(1), ((h as f32 / scale) as usize).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = (((x as f32 * scale) as usize).min(w - 1), ((y as f32 * scale) as usize).min(h - 1));
            let at = (sy * w + sx) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    Art::Pixels([nw, nh], Arc::new(out))
}

/// How long after a command a session is still allowed to say what it did before.
const SETTLE: Duration = Duration::from_millis(1800);

/// The courtesy: another program's music is paused while Limoniter plays, and played again after, but only if
/// Limoniter paused it and it's still paused. The person pausing, playing or changing it meanwhile means no resume.
#[derive(Debug, Default)]
pub struct Courtesy {
    sounding: bool,
    ours: Option<Paused>,
}

#[derive(Debug)]
struct Paused {
    track: Track,
    at: Instant,
}

impl Courtesy {
    /// Whether it holds another program's music paused.
    pub fn holding(&self) -> bool {
        self.ours.is_some()
    }

    /// Looks at the moment: whether the courtesy is wanted, whether Limoniter makes a sound, and the other program's
    /// session. What to tell the session, if anything.
    pub fn tick(&mut self, now: Instant, wanted: bool, sounding: bool, other: Option<&Track>) -> Option<Command> {
        let began = sounding && !self.sounding;
        self.sounding = sounding;
        if !wanted {
            self.ours = None;
            return None;
        }
        if let Some(held) = &self.ours {
            let settled = now.duration_since(held.at) >= SETTLE;
            match other {
                // The session went, or is another track now: the person has moved on.
                None => self.ours = None,
                Some(t) if !t.same_as(&held.track) => self.ours = None,
                // Playing again, after it's had time to say it paused: the person pressed play.
                Some(t) if t.playing && settled => self.ours = None,
                Some(t) if !sounding && !t.playing => {
                    self.ours = None;
                    return Some(Command::Play);
                }
                Some(_) => {}
            }
            // Silent but the session still says playing, inside the settling time: look again next time.
            return None;
        }
        if began && let Some(t) = other.filter(|t| t.playing) {
            self.ours = Some(Paused { track: t.clone(), at: now });
            return Some(Command::Pause);
        }
        None
    }
}

/// The player to show of several MPRIS ones: Spotify's, otherwise one playing, otherwise the first. Each is its name
/// (the part after `org.mpris.MediaPlayer2.`) and whether it plays.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only MPRIS has several players to pick from"))]
pub fn pick_player(players: &[(String, bool)]) -> Option<usize> {
    let lower = |i: usize| players[i].0.to_lowercase();
    (0..players.len()).find(|&i| lower(i).starts_with("spotify")).or_else(|| (0..players.len()).find(|&i| players[i].1)).or(if players.is_empty() { None } else { Some(0) })
}

/// The program's name made readable: Windows' ids look like `SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify` or `chrome.exe`.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows' ids need tidying"))]
pub fn friendly_app(id: &str) -> String {
    let name = id.rsplit('!').next().unwrap_or(id);
    let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(name);
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The track named in `LIMONITER_FAKE_NOW_PLAYING` ("Title|Artist|Album|App", marked playing), for trying the strip
/// and for pictures of it without a program playing.
pub fn fake_from(setting: &str) -> Track {
    let mut parts = setting.split('|').map(str::to_string);
    let mut next = || parts.next().unwrap_or_default();
    Track { title: next(), artist: next(), album: next(), app: next(), playing: true, position: Some(Duration::from_secs(83)), length: Some(Duration::from_secs(214)), cover: None }
}

/// A backend that always reports one track (see `fake_from`).
pub struct Fixed(pub Track);

impl Backend for Fixed {
    fn poll(&mut self) -> Option<Track> {
        Some(self.0.clone())
    }

    fn send(&mut self, command: Command) {
        match command {
            Command::Play => self.0.playing = true,
            Command::Pause => self.0.playing = false,
            Command::Next | Command::Previous => {}
        }
    }
}

/// The real backend for this system. Where there's none (macOS, for now) it never sees a session.
pub fn system_backend() -> Box<dyn Backend> {
    #[cfg(windows)]
    {
        Box::new(crate::now_playing_windows::Windows::default())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(crate::now_playing_mpris::Mpris::default())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Box::new(Silent)
    }
}

/// A backend that sees no session.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code, reason = "only where there is no system backend"))]
pub struct Silent;

impl Backend for Silent {
    fn poll(&mut self) -> Option<Track> {
        None
    }

    fn send(&mut self, _command: Command) {}
}

#[cfg(test)]
#[path = "now_playing_tests.rs"]
mod tests;
