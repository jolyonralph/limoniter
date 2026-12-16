//! Limoniter's own Chrome or Edge window for web pages. F9 on a page opens it in a browser window of its own, with a
//! profile kept beside Limoniter's settings, and talks to it through Chrome's DevTools protocol over a WebSocket on
//! 127.0.0.1 only. That lets the window come back where it was last put (kept for each project), lets the next F9
//! reload the page rather than open another, and lets the page's console show in the Output panel, each message
//! with a link to the file and line it came from.
//!
//! The protocol's here; what the window does with it is in dev_browser_host.rs.

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

// ---------- Finding the browser ----------

/// Where a Chromium browser is on this computer: Chrome or Edge, in the usual places for the system. Under WSL
/// Limoniter is a Linux program, so only a Linux browser counts, and none is reached for on the Windows side.
pub fn find_browser() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let places = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"];
        let programs = [r"Google\Chrome\Application\chrome.exe", r"Microsoft\Edge\Application\msedge.exe"];
        for program in programs {
            for variable in places {
                if let Some(base) = std::env::var_os(variable) {
                    let path = Path::new(&base).join(program);
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let apps = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge", "/Applications/Chromium.app/Contents/MacOS/Chromium"];
        apps.iter().map(PathBuf::from).find(|p| p.is_file())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "microsoft-edge-stable"].iter().find_map(|name| crate::program_search::find(name))
    }
}

// ---------- Where the window was put ----------

/// A browser window's place: where it is, how big, and whether it's normal, maximised or full screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounds {
    pub left: i64,
    pub top: i64,
    pub width: i64,
    pub height: i64,
    /// "normal", "maximized", "fullscreen" or "minimized", as the protocol says them.
    pub state: String,
}

impl Bounds {
    fn from_json(v: &Value) -> Option<Bounds> {
        let number = |name: &str| v.get(name).and_then(Value::as_i64);
        Some(Bounds { left: number("left").unwrap_or(0), top: number("top").unwrap_or(0), width: number("width")?, height: number("height")?, state: v.get("windowState").and_then(Value::as_str).unwrap_or("normal").to_string() })
    }

    /// What `Browser.setWindowBounds` is given. A maximised or full screen window is told only its state: the size
    /// the person last gave it is for when it's normal again.
    fn to_json(&self) -> Value {
        if self.state == "normal" { json!({ "left": self.left, "top": self.top, "width": self.width, "height": self.height, "windowState": "normal" }) } else { json!({ "windowState": self.state }) }
    }
}

/// The windows' places, for each project (or folder, with no project), in a small file beside the settings.
pub struct BoundsStore {
    path: PathBuf,
}

impl BoundsStore {
    pub fn new(path: PathBuf) -> Self {
        BoundsStore { path }
    }

    fn read(&self) -> Vec<(String, Bounds)> {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let key = parts.next()?.to_string();
                let state = parts.next()?.to_string();
                let mut number = || parts.next()?.parse::<i64>().ok();
                Some((key, Bounds { left: number()?, top: number()?, width: number()?, height: number()?, state }))
            })
            .collect()
    }

    pub fn get(&self, key: &str) -> Option<Bounds> {
        self.read().into_iter().find(|(k, _)| k == key).map(|(_, b)| b)
    }

    pub fn set(&self, key: &str, bounds: &Bounds) {
        let key = key.replace(['\t', '\n', '\r'], " ");
        let mut all = self.read();
        all.retain(|(k, _)| *k != key);
        all.push((key, bounds.clone()));
        let text: String = all.iter().map(|(k, b)| format!("{k}\t{}\t{}\t{}\t{}\t{}\n", b.state, b.left, b.top, b.width, b.height)).collect();
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&self.path, text);
    }
}

// ---------- The DevTools protocol ----------

/// What went wrong with a call: the browser said no (the window may just be gone), or the connection's lost.
#[derive(Debug)]
pub enum Failure {
    Said(String),
    Lost(String),
}

impl Failure {
    pub fn text(&self) -> &str {
        match self {
            Failure::Said(t) | Failure::Lost(t) => t,
        }
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// A connection to a browser's DevTools, with the events that came while a call waited for its answer kept.
pub struct Cdp {
    socket: Socket,
    next: u64,
    events: VecDeque<Value>,
}

/// The WebSocket address in what `/json/version` answers.
pub fn socket_address(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body).ok()?.get("webSocketDebuggerUrl")?.as_str().map(str::to_string)
}

fn http_get(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    // Chrome may keep the connection open, so the answer ends where its Content-Length says, not at the close.
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(split) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..split]).to_lowercase();
            let wanted = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|n| n.trim().parse::<usize>().ok());
            let body = &bytes[split + 4..];
            if wanted.is_some_and(|n| body.len() >= n) {
                return Ok(String::from_utf8_lossy(&body[..wanted.unwrap_or(0)]).into_owned());
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
            Err(e) => return Err(e.to_string()),
        }
    }
    bytes.windows(4).position(|w| w == b"\r\n\r\n").map(|split| String::from_utf8_lossy(&bytes[split + 4..]).into_owned()).ok_or_else(|| "no answer".to_string())
}

fn waiting(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

impl Cdp {
    /// Connects to the browser listening for DevTools on this port of this computer.
    pub fn connect(port: u16) -> Result<Cdp, String> {
        let body = http_get(port, "/json/version")?;
        let address = socket_address(&body).ok_or_else(|| "the browser gave no DevTools address".to_string())?;
        Cdp::connect_to(&address)
    }

    pub fn connect_to(address: &str) -> Result<Cdp, String> {
        let (socket, _) = tungstenite::connect(address).map_err(|e| e.to_string())?;
        if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
        }
        Ok(Cdp { socket, next: 1, events: VecDeque::new() })
    }

    /// Reads one message: None if none came in time.
    fn read(&mut self) -> Result<Option<Value>, Failure> {
        match self.socket.read() {
            Ok(Message::Text(text)) => Ok(serde_json::from_str(text.as_str()).ok()),
            Ok(Message::Close(_)) => Err(Failure::Lost("the browser closed the connection".into())),
            Ok(_) => Ok(None),
            Err(e) if waiting(&e) => Ok(None),
            Err(e) => Err(Failure::Lost(e.to_string())),
        }
    }

    /// Makes a call, for the page's session if one is given, and waits for its answer.
    pub fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value, Failure> {
        let id = self.next;
        self.next += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        self.socket.send(Message::text(message.to_string())).map_err(|e| Failure::Lost(e.to_string()))?;
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(15) {
            let Some(reply) = self.read()? else { continue };
            if reply.get("id").and_then(Value::as_u64) == Some(id) {
                return match reply.get("error") {
                    Some(error) => Err(Failure::Said(error.get("message").and_then(Value::as_str).unwrap_or("the browser said no").to_string())),
                    None => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
                };
            }
            if reply.get("method").is_some() {
                self.events.push_back(reply);
            }
        }
        Err(Failure::Lost(format!("no answer to {method}")))
    }

    /// The next event the browser sent, waiting a little for one.
    pub fn next_event(&mut self) -> Result<Option<Value>, Failure> {
        if let Some(event) = self.events.pop_front() {
            return Ok(Some(event));
        }
        Ok(self.read()?.filter(|m| m.get("method").is_some()))
    }
}

// ---------- The page's console ----------

/// The words of one console argument, as the console would show them.
fn argument_text(arg: &Value) -> String {
    match arg.get("value") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => arg.get("unserializableValue").or_else(|| arg.get("description")).and_then(Value::as_str).or_else(|| arg.get("type").and_then(Value::as_str)).unwrap_or("").to_string(),
    }
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() && let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The place a message came from, as "file:line:column" for the Output panel to link, if the page's address is one
/// of the folder's files: `line` and `column` count from 0, as the browser does.
fn place(url: &str, line: Option<i64>, column: Option<i64>, address: &str, root: &Path) -> Option<String> {
    let origin = address.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let rest = url.strip_prefix(&origin).filter(|_| !origin.is_empty() && origin.starts_with("http"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or("").trim_start_matches('/');
    let file = root.join(percent_decoded(rest));
    if !file.is_file() {
        return None;
    }
    Some(format!("{}:{}:{}", file.display(), line.unwrap_or(0) + 1, column.unwrap_or(0) + 1))
}

fn one_line(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 400 { format!("{}\u{2026}", flat.chars().take(400).collect::<String>()) } else { flat }
}

/// A console message, exception or log entry as a line of the Output panel: "file:line:column: kind: words" when
/// it came from a file of the folder being served (so it can be clicked to go there), else "kind: words".
pub fn console_line(event: &Value, address: &str, root: &Path) -> Option<String> {
    let params = event.get("params")?;
    let number = |v: &Value, name: &str| v.get(name).and_then(Value::as_i64);
    let (location, kind, words, url) = match event.get("method")?.as_str()? {
        "Runtime.consoleAPICalled" => {
            let kind = params.get("type")?.as_str()?;
            if matches!(kind, "clear" | "endGroup") {
                return None;
            }
            let words = params.get("args").and_then(Value::as_array).map(|a| a.iter().map(argument_text).collect::<Vec<_>>().join(" ")).unwrap_or_default();
            let frame = params.pointer("/stackTrace/callFrames/0");
            let url = frame.and_then(|f| f.get("url")).and_then(Value::as_str).unwrap_or("").to_string();
            let location = frame.and_then(|f| place(&url, number(f, "lineNumber"), number(f, "columnNumber"), address, root));
            (location, format!("console.{}", if kind == "warning" { "warn" } else { kind }), words, url)
        }
        "Runtime.exceptionThrown" => {
            let details = params.get("exceptionDetails")?;
            let words = details.pointer("/exception/description").and_then(Value::as_str).and_then(|d| d.lines().next()).or_else(|| details.get("text").and_then(Value::as_str)).unwrap_or("").to_string();
            let frame = details.pointer("/stackTrace/callFrames/0");
            let url = details.get("url").and_then(Value::as_str).or_else(|| frame.and_then(|f| f.get("url")).and_then(Value::as_str)).unwrap_or("").to_string();
            let (line, column) = if details.get("lineNumber").is_some() { (number(details, "lineNumber"), number(details, "columnNumber")) } else { (frame.and_then(|f| number(f, "lineNumber")), frame.and_then(|f| number(f, "columnNumber"))) };
            (place(&url, line, column, address, root), crate::i18n::tr("error").to_string(), words, url)
        }
        "Log.entryAdded" => {
            let entry = params.get("entry")?;
            let url = entry.get("url").and_then(Value::as_str).unwrap_or("").to_string();
            let level = entry.get("level").and_then(Value::as_str).unwrap_or("info");
            let words = entry.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            (place(&url, number(entry, "lineNumber"), None, address, root), level.to_string(), words, url)
        }
        _ => return None,
    };
    let words = one_line(&words);
    Some(match location {
        Some(place) => format!("{place}: {kind}: {words}"),
        None if !url.is_empty() && !url.starts_with("about:") => format!("{kind}: {words} ({url})"),
        None => format!("{kind}: {words}"),
    })
}

// ---------- The window ----------

/// A page to show: its address, the key its window's place is kept under, the folder its files are in (to turn the
/// console's addresses into files), and where the window was last put.
#[derive(Clone, Debug)]
pub struct Open {
    pub address: String,
    pub key: String,
    pub root: PathBuf,
    pub saved: Option<Bounds>,
}

/// What the window tells Limoniter.
#[derive(Debug, PartialEq)]
pub enum Out {
    Line(String),
    /// The window was moved, resized, maximised or made full screen: its key and its place.
    Moved(String, Bounds),
}

/// One browser window being driven: the page's target and session, and the last place seen.
pub struct Driver {
    cdp: Cdp,
    target: Option<String>,
    session: String,
    window: i64,
    address: String,
    key: String,
    root: PathBuf,
    seen: Option<Bounds>,
    normal: Option<Bounds>,
    asked: Instant,
}

impl Driver {
    /// Takes over the browser's first page when it was just started (`fresh`), else opens a window of its own in a
    /// browser that's already running.
    pub fn start(mut cdp: Cdp, open: &Open, fresh: bool) -> Result<Driver, Failure> {
        cdp.call("Target.setDiscoverTargets", json!({ "discover": true }), None)?;
        let existing = if fresh {
            let targets = cdp.call("Target.getTargets", json!({}), None)?;
            targets.get("targetInfos").and_then(Value::as_array).and_then(|list| list.iter().find(|t| t.get("type").and_then(Value::as_str) == Some("page"))).and_then(|t| t.get("targetId")).and_then(Value::as_str).map(str::to_string)
        } else {
            None
        };
        let mut driver = Driver { cdp, target: None, session: String::new(), window: 0, address: String::new(), key: open.key.clone(), root: open.root.clone(), seen: None, normal: None, asked: Instant::now() };
        driver.attach(existing, open)?;
        Ok(driver)
    }

    /// Attaches to a page (making a window for a new one), puts the window where it was, and starts its console.
    fn attach(&mut self, existing: Option<String>, open: &Open) -> Result<(), Failure> {
        let target = match existing {
            Some(id) => id,
            None => {
                let made = self.cdp.call("Target.createTarget", json!({ "url": "about:blank", "newWindow": true }), None)?;
                made.get("targetId").and_then(Value::as_str).ok_or_else(|| Failure::Said("no page was made".into()))?.to_string()
            }
        };
        let attached = self.cdp.call("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None)?;
        self.session = attached.get("sessionId").and_then(Value::as_str).ok_or_else(|| Failure::Said("no session".into()))?.to_string();
        let window = self.cdp.call("Browser.getWindowForTarget", json!({ "targetId": target }), None)?;
        self.window = window.get("windowId").and_then(Value::as_i64).unwrap_or(0);
        self.target = Some(target);
        self.seen = window.get("bounds").and_then(Bounds::from_json);
        self.normal = self.seen.clone().filter(|b| b.state == "normal");
        self.place(open.saved.as_ref())?;
        for method in ["Runtime.enable", "Log.enable", "Page.enable"] {
            self.cdp.call(method, json!({}), Some(&self.session.clone()))?;
        }
        Ok(())
    }

    /// Puts the window where it was last put, if it was.
    fn place(&mut self, saved: Option<&Bounds>) -> Result<(), Failure> {
        let Some(saved) = saved else { return Ok(()) };
        self.cdp.call("Browser.setWindowBounds", json!({ "windowId": self.window, "bounds": saved.to_json() }), None)?;
        if saved.state == "normal" {
            self.normal = Some(saved.clone());
        }
        self.seen = Some(saved.clone());
        Ok(())
    }

    /// Shows a page: the one that's open reloaded (or taken to the new address), the window brought to the front;
    /// or a new window if the person closed it.
    pub fn show(&mut self, open: &Open) -> Result<(), Failure> {
        let reopen = self.target.is_none();
        if reopen {
            self.attach(None, open)?;
        } else if open.key != self.key {
            self.place(open.saved.as_ref())?;
        }
        let same = self.address == open.address && !reopen;
        self.address = open.address.clone();
        self.key = open.key.clone();
        self.root = open.root.clone();
        let session = self.session.clone();
        if same {
            self.cdp.call("Page.reload", json!({ "ignoreCache": true }), Some(&session))?;
        } else {
            self.cdp.call("Page.navigate", json!({ "url": open.address }), Some(&session))?;
        }
        self.cdp.call("Page.bringToFront", json!({}), Some(&session))?;
        Ok(())
    }

    /// Handles what the browser has sent, and now and then asks where the window is. An error means the browser has
    /// gone.
    pub fn pump(&mut self, out: &mut Vec<Out>) -> Result<(), Failure> {
        while let Some(event) = self.cdp.next_event()? {
            let method = event.get("method").and_then(Value::as_str).unwrap_or("");
            let ours = event.get("sessionId").and_then(Value::as_str).is_none_or(|s| s == self.session);
            match method {
                "Target.targetDestroyed" if event.pointer("/params/targetId").and_then(Value::as_str) == self.target.as_deref() => self.target = None,
                "Target.detachedFromTarget" if event.pointer("/params/sessionId").and_then(Value::as_str) == Some(self.session.as_str()) => self.target = None,
                _ if ours => out.extend(console_line(&event, &self.address, &self.root).map(Out::Line)),
                _ => {}
            }
        }
        if self.target.is_some() && self.asked.elapsed() >= Duration::from_millis(1000) {
            self.asked = Instant::now();
            match self.cdp.call("Browser.getWindowBounds", json!({ "windowId": self.window }), None) {
                Ok(reply) => {
                    if let Some(now) = reply.get("bounds").and_then(Bounds::from_json)
                        && self.seen.as_ref() != Some(&now)
                    {
                        self.seen = Some(now.clone());
                        // A maximised window keeps the size it had when normal, for when it's let go.
                        let keep = if now.state == "normal" {
                            self.normal = Some(now.clone());
                            now
                        } else {
                            Bounds { state: now.state.clone(), ..self.normal.clone().unwrap_or(now) }
                        };
                        out.push(Out::Moved(self.key.clone(), keep));
                    }
                }
                Err(Failure::Said(_)) => self.target = None,
                Err(lost) => return Err(lost),
            }
        }
        Ok(())
    }
}

// ---------- Starting and keeping the browser ----------

/// What the thread that drives a window is asked.
pub enum Cmd {
    Open(Open),
    /// Ends the browser itself (Limoniter leaves it open when it lets go; a test shuts its own).
    #[cfg(test)]
    Quit,
}

/// What it says back.
#[derive(Debug)]
pub enum Event {
    Out(Out),
    /// The window couldn't be made; the address, to be opened in the default browser instead.
    Failed(String, String),
    /// The browser was closed; the next page needs a new one.
    Gone,
}

/// A browser window being driven by a thread of its own.
pub struct Browser {
    commands: Sender<Cmd>,
    pub events: Receiver<Event>,
}

impl Browser {
    /// Starts (or joins) the browser with the profile, and shows the first page in it.
    pub fn start(program: PathBuf, profile: PathBuf, first: Open, wake: impl Fn() + Send + 'static) -> Browser {
        let (commands, command_rx) = channel();
        let (event_tx, events) = channel();
        std::thread::spawn(move || {
            let address = first.address.clone();
            let mut connected = false;
            let result = drive(&program, &profile, first, &command_rx, &event_tx, &wake, &mut connected);
            let event = match result {
                Ok(()) => None,
                Err(_) if connected => Some(Event::Gone),
                Err(why) => Some(Event::Failed(why, address)),
            };
            if let Some(event) = event {
                let _ = event_tx.send(event);
                wake();
            }
        });
        Browser { commands, events }
    }

    /// Closes the browser.
    #[cfg(test)]
    pub fn quit(&self) {
        let _ = self.commands.send(Cmd::Quit);
    }

    /// Shows another page. False if the thread has ended, and a new browser is needed.
    pub fn show(&self, open: Open) -> bool {
        self.commands.send(Cmd::Open(open)).is_ok()
    }
}

fn free_port() -> Option<u16> {
    std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?.local_addr().ok().map(|a| a.port())
}

/// The arguments that start the browser with its own profile and a DevTools port for this computer only.
pub fn launch_args(profile: &Path, port: u16, saved: Option<&Bounds>) -> Vec<String> {
    let mut args = vec![
        format!("--user-data-dir={}", profile.display()),
        format!("--remote-debugging-port={port}"),
        "--remote-debugging-address=127.0.0.1".to_string(),
        format!("--remote-allow-origins=http://127.0.0.1:{port}"),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
    ];
    if std::env::var_os("LIMONITER_BROWSER_HEADLESS").is_some() {
        args.push("--headless=new".to_string());
        // Only for trying it by hand as root, where Chrome refuses to start with its sandbox.
        args.push("--no-sandbox".to_string());
    }
    if let Some(b) = saved.filter(|b| b.state == "normal") {
        args.push(format!("--window-position={},{}", b.left, b.top));
        args.push(format!("--window-size={},{}", b.width, b.height));
    }
    args.push("about:blank".to_string());
    args
}

/// Connects to the browser the profile already has running, or starts one.
fn connect_or_launch(program: &Path, profile: &Path, saved: Option<&Bounds>) -> Result<(Cdp, bool), String> {
    let running = std::fs::read_to_string(profile.join("DevToolsActivePort")).ok().and_then(|t| t.lines().next().and_then(|l| l.trim().parse::<u16>().ok()));
    if let Some(cdp) = running.and_then(|port| Cdp::connect(port).ok()) {
        return Ok((cdp, false));
    }
    let port = free_port().ok_or_else(|| "no port was free".to_string())?;
    let mut child = crate::platform::command(program).args(launch_args(profile, port, saved)).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(20) {
        if let Ok(cdp) = Cdp::connect(port) {
            return Ok((cdp, true));
        }
        // A browser that handed the job to one already running ends at once, without listening.
        if child.try_wait().ok().flatten().is_some() {
            return Err("the browser ended without listening".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("the browser didn't start listening".to_string())
}

fn drive(program: &Path, profile: &Path, first: Open, commands: &Receiver<Cmd>, events: &Sender<Event>, wake: &dyn Fn(), connected: &mut bool) -> Result<(), String> {
    let (cdp, fresh) = connect_or_launch(program, profile, first.saved.as_ref())?;
    let mut driver = Driver::start(cdp, &first, fresh).map_err(|f| f.text().to_string())?;
    *connected = true;
    driver.show(&first).map_err(|f| f.text().to_string())?;
    let mut out = Vec::new();
    loop {
        loop {
            match commands.try_recv() {
                Ok(Cmd::Open(open)) => driver.show(&open).map_err(|f| f.text().to_string())?,
                #[cfg(test)]
                Ok(Cmd::Quit) => {
                    let _ = driver.cdp.call("Browser.close", json!({}), None);
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
                // Limoniter has let go of the browser: it's left open for the person.
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        driver.pump(&mut out).map_err(|f| f.text().to_string())?;
        if !out.is_empty() {
            for item in out.drain(..) {
                let _ = events.send(Event::Out(item));
            }
            wake();
        }
    }
}

#[cfg(test)]
#[path = "dev_browser_tests.rs"]
mod tests;
