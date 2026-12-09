//! Talking to mindat.org: which servers Limoniter will ask about localities, and the requests themselves.
//!
//! Only www.mindat.org is asked, over https, unless the person has allowed mindat's own test server on this computer
//! (127.0.0.1:8123, over http) in Settings, Maps. A link or an answer never adds a server: anything else is refused.
//! Requests say they come from Limoniter and its version and carry no cookies (ureq is built without them). A server
//! that sends a request elsewhere is followed only while it stays on the same server.
//!
//! No window here. The requests go through the `Web` trait; the real one is `HttpWeb`, and the tests run it against
//! a little server of their own on 127.0.0.1, never the network.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// mindat.org itself.
pub const LIVE_HOST: &str = "www.mindat.org";
/// mindat's test server, on this computer only, allowed by a setting that's off at first.
pub const TEST_HOST: &str = "127.0.0.1:8123";
/// What every request says it is, as mindat asks: Limoniter and its version, nothing about the person.
pub const USER_AGENT: &str = concat!("Limoniter/", env!("CARGO_PKG_VERSION"));
/// The most an answer may be. mindat's largest outlines are a few megabytes.
pub const MOST_BYTES: u64 = 64 << 20;
/// How many times a request may be sent on (a merged locality's outline is one step away).
pub const MOST_HOPS: usize = 5;

/// A server Limoniter may talk to: its host as a link names it, and where its pages are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    /// "https://www.mindat.org", with no slash at the end.
    pub base: String,
}

impl Server {
    pub fn live() -> Server {
        Server { host: LIVE_HOST.to_string(), base: format!("https://{LIVE_HOST}") }
    }

    pub fn test() -> Server {
        Server { host: TEST_HOST.to_string(), base: format!("http://{TEST_HOST}") }
    }

    /// The server searches go to: the test server when it's allowed, else mindat.org.
    pub fn for_search(test_server: bool) -> Server {
        if test_server { Server::test() } else { Server::live() }
    }

    /// A page on this server, by its path ("/gjson-840.html?format=feature").
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

/// The server a link names, if it's one Limoniter will talk to. Nothing else is: not a name that only starts or ends
/// like mindat's, not one with a user name or another port in it, and the test server only when it's allowed.
pub fn allowed(host: &str, test_server: bool) -> Result<Server, String> {
    let lower = host.trim().to_ascii_lowercase();
    if lower == LIVE_HOST {
        return Ok(Server::live());
    }
    if lower == TEST_HOST {
        return if test_server {
            Ok(Server::test())
        } else {
            Err(crate::i18n::tr("This link is for mindat's test server on this computer (127.0.0.1:8123). To allow it, turn on \"mindat.org test server\" in Settings, Maps.").to_string())
        };
    }
    let shown: String = host.chars().filter(|c| !c.is_control()).take(80).collect();
    Err(crate::i18n::tf!("This link names {shown} as the server, which isn't mindat.org, so nothing was fetched. Limoniter only opens localities from www.mindat.org."))
}

/// The setting under Maps, "mindat.org test server", is kept in this small file beside the settings, so an older
/// Limoniter that rewrites the settings can't drop it. It's off unless the file says otherwise.
const TEST_SERVER_FILE: &str = "mindat.txt";

pub fn test_server_in(text: &str) -> bool {
    text.lines().any(|line| line.trim() == "test_server=1")
}

/// Whether links and searches may go to mindat's test server on this computer.
pub fn test_server_allowed() -> bool {
    crate::settings::data_folder().and_then(|f| std::fs::read_to_string(f.join(TEST_SERVER_FILE)).ok()).is_some_and(|t| test_server_in(&t))
}

pub fn set_test_server(on: bool) {
    if let Some(folder) = crate::settings::data_folder() {
        let _ = std::fs::create_dir_all(&folder);
        let _ = std::fs::write(folder.join(TEST_SERVER_FILE), format!("test_server={}\n", u8::from(on)));
    }
}

/// Text made safe to go in a web address's query.
pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A web address's %XX made back into what they stand for ("+" too, as a space).
pub fn decode(text: &str) -> String {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 3 <= bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high * 16 + low);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// How far a download has got, for a progress bar. `total` is 0 while it isn't known.
#[derive(Debug, Default)]
pub struct Progress {
    pub got: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    /// Bytes so far, and the whole if the server said.
    pub fn now(&self) -> (u64, Option<u64>) {
        let total = self.total.load(Ordering::Relaxed);
        (self.got.load(Ordering::Relaxed), (total > 0).then_some(total))
    }
}

/// What a server said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    /// Where it was in the end, after any redirects.
    pub url: String,
}

impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The message of an error answer as mindat words it ({"error": ..., "message": ...}), and its code.
    pub fn error(&self) -> Option<(String, String)> {
        let value: serde_json::Value = serde_json::from_slice(&self.body).ok()?;
        let code = value.get("error")?.as_str()?.to_string();
        let message = value.get("message").and_then(|m| m.as_str()).unwrap_or_default().trim().to_string();
        Some((code, message))
    }

    /// What to tell the person about an answer that wasn't what was hoped for: mindat's own message if it gave one.
    pub fn problem(&self) -> String {
        match self.error() {
            Some((_, message)) if !message.is_empty() => message,
            Some((code, _)) => crate::i18n::tf!("mindat.org answered {} ({code}).", self.status),
            None => crate::i18n::tf!("mindat.org answered {}.", self.status),
        }
    }
}

/// Asking a server. The real one is `HttpWeb`; screenshots use a made-up one.
pub trait Web: Send + Sync {
    fn get(&self, url: &str, progress: Option<&Progress>) -> Result<Answer, String>;
    fn post(&self, url: &str, content_type: &str, body: &[u8]) -> Result<Answer, String>;
}

/// The real thing, over ureq (as the rest of Limoniter fetches), with no cookies.
pub struct HttpWeb;

/// Scheme, host and port of an address: what "the same server" means.
fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |i| i + 3);
    let end = url[after..].find(['/', '?', '#']).map_or(url.len(), |i| after + i);
    &url[..end]
}

/// Where a redirect's Location leads from `url`.
pub fn join(url: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    if location.starts_with("//") {
        let scheme = url.split("://").next().unwrap_or("https");
        return format!("{scheme}:{location}");
    }
    if location.starts_with('/') {
        return format!("{}{location}", origin(url));
    }
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let folder = path.rfind('/').filter(|at| *at >= origin(url).len()).map_or_else(|| format!("{path}/"), |at| path[..=at].to_string());
    format!("{folder}{location}")
}

impl HttpWeb {
    fn agent() -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(180)))
            .build();
        ureq::Agent::new_with_config(config)
    }

    fn read(response: ureq::http::Response<ureq::Body>, url: &str, progress: Option<&Progress>) -> Result<Answer, String> {
        let status = response.status().as_u16();
        if let Some(p) = progress {
            let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
            p.total.store(total, Ordering::Relaxed);
            p.got.store(0, Ordering::Relaxed);
        }
        let mut reader = response.into_body().into_with_config().limit(MOST_BYTES).reader();
        let mut body = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut chunk).map_err(|e| crate::i18n::tf!("The answer from mindat.org couldn't be read: {e}"))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
            if let Some(p) = progress {
                p.got.store(body.len() as u64, Ordering::Relaxed);
            }
        }
        Ok(Answer { status, body, url: url.to_string() })
    }
}

impl Web for HttpWeb {
    fn get(&self, url: &str, progress: Option<&Progress>) -> Result<Answer, String> {
        let mut url = url.to_string();
        for _ in 0..=MOST_HOPS {
            // A new agent each time, so nothing one answer set can ride along with the next request.
            let response = Self::agent().get(&url).header("User-Agent", USER_AGENT).header("Accept", "application/geo+json, application/json;q=0.9, */*;q=0.1").call().map_err(|e| crate::i18n::tf!("mindat.org couldn't be reached: {e}"))?;
            let status = response.status().as_u16();
            let location = response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(location) = location
            {
                let next = join(&url, &location);
                if origin(&next) != origin(&url) {
                    return Err(crate::i18n::tf!("mindat.org sent the request on to {next}, which is another server, so it wasn't followed."));
                }
                url = next;
                continue;
            }
            return Self::read(response, &url, progress);
        }
        Err(crate::i18n::tr("mindat.org sent the request on too many times.").to_string())
    }

    fn post(&self, url: &str, content_type: &str, body: &[u8]) -> Result<Answer, String> {
        let response = Self::agent().post(url).header("User-Agent", USER_AGENT).header("Content-Type", content_type).header("Accept", "application/json").send(body).map_err(|e| crate::i18n::tf!("mindat.org couldn't be reached: {e}"))?;
        Self::read(response, url, None)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A little server on this computer for the tests: `answer` makes each reply's whole text from the request's
    /// text, and every request is kept.
    pub(crate) fn serve(answer: impl Fn(&str) -> String + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut data = Vec::new();
                let mut buffer = [0u8; 65536];
                loop {
                    let n = stream.read(&mut buffer).unwrap_or(0);
                    data.extend_from_slice(&buffer[..n]);
                    if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
                        let length = head.split("content-length:").nth(1).and_then(|l| l.lines().next()).and_then(|l| l.trim().parse::<usize>().ok()).unwrap_or(0);
                        if data.len() >= end + 4 + length {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&data).into_owned();
                let reply = answer(&text);
                kept.lock().unwrap().push(text);
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (address, seen)
    }

    /// A whole reply with this status, type and body.
    pub(crate) fn reply(status: &str, content_type: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    pub(crate) fn moved(to: &str) -> String {
        format!("HTTP/1.1 301 Moved Permanently\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    }

    #[test]
    fn only_mindat_and_the_allowed_test_server_are_talked_to() {
        assert_eq!(allowed("www.mindat.org", false), Ok(Server::live()));
        assert_eq!(allowed("WWW.Mindat.org", false), Ok(Server::live()), "a host's capitals don't matter");
        assert_eq!(Server::live().base, "https://www.mindat.org");
        assert_eq!(allowed("127.0.0.1:8123", true), Ok(Server::test()));
        assert_eq!(Server::test().base, "http://127.0.0.1:8123");
        let off = allowed("127.0.0.1:8123", false).unwrap_err();
        assert!(off.contains("Settings"), "{off}");
        for bad in ["www.mindat.org.evil", "evil.www.mindat.org", "mindat.org", "user@www.mindat.org", "www.mindat.org@evil.com", "www.mindat.org:8080", "www.mindat.org:443", "www.mindat.org.", "127.0.0.1:8124", "127.0.0.1", "localhost:8123", "127.0.0.1:8123/x", "www.mindat.org/", "https://www.mindat.org", "", " "] {
            let said = allowed(bad, true).unwrap_err();
            assert!(said.contains("mindat") || said.is_empty(), "{bad}: {said}");
        }
    }

    #[test]
    fn the_test_server_is_off_unless_its_file_says_on() {
        assert!(!test_server_in(""));
        assert!(!test_server_in("test_server=0\n"));
        assert!(test_server_in("test_server=1\n"));
    }

    #[test]
    fn query_text_is_encoded_and_decoded() {
        assert_eq!(encode("K\u{151}v\u{e1}g\u{f3} 1&2"), "K%C5%91v%C3%A1g%C3%B3%201%262");
        assert_eq!(decode("127.0.0.1%3A8123"), "127.0.0.1:8123");
        assert_eq!(decode("K%C5%91v+x"), "K\u{151}v x");
        assert_eq!(decode("50%"), "50%", "a % with nothing after it is kept");
        assert_eq!(decode("%zz"), "%zz");
    }

    #[test]
    fn redirects_are_joined_to_where_they_came_from() {
        assert_eq!(join("https://www.mindat.org/gjson-13223.html?format=feature", "/gjson-5.html?format=feature"), "https://www.mindat.org/gjson-5.html?format=feature");
        assert_eq!(join("https://www.mindat.org/a/b.html", "c.html"), "https://www.mindat.org/a/c.html");
        assert_eq!(join("https://www.mindat.org/a", "https://evil.example/x"), "https://evil.example/x");
        assert_eq!(origin("http://127.0.0.1:8123/x?y"), "http://127.0.0.1:8123");
    }

    #[test]
    fn a_request_says_it_is_limoniter_sends_no_cookie_and_follows_a_move_on_the_same_server() {
        let (address, seen) = serve(|asked| if asked.starts_with("GET /old") { moved("/new?format=feature") } else { reply("200 OK", "application/json", "{\"ok\":true}") });
        let progress = Progress::default();
        let answer = HttpWeb.get(&format!("{address}/old"), Some(&progress)).unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.text(), "{\"ok\":true}");
        assert_eq!(answer.url, format!("{address}/new?format=feature"));
        assert_eq!(progress.now(), (11, Some(11)));
        let asked = seen.lock().unwrap().clone();
        assert_eq!(asked.len(), 2);
        for request in &asked {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains(&format!("user-agent: limoniter/{}", env!("CARGO_PKG_VERSION"))), "{request}");
            assert!(!lower.contains("cookie"), "{request}");
        }
    }

    #[test]
    fn a_move_to_another_server_is_not_followed() {
        let (address, seen) = serve(|_| moved("http://127.0.0.2:9/elsewhere"));
        let said = HttpWeb.get(&format!("{address}/x"), None).unwrap_err();
        assert!(said.contains("another server"), "{said}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_post_carries_its_type_and_body_and_an_error_answer_is_an_answer() {
        let (address, seen) = serve(|_| reply("422 Unprocessable Content", "application/json", "{\"error\":\"bad_geometry\",\"message\":\"Polygon 1, ring 1 is not closed.\"}"));
        let answer = HttpWeb.post(&format!("{address}/put"), "application/geo+json", b"{\"type\":\"Polygon\"}").unwrap();
        assert_eq!(answer.status, 422);
        assert_eq!(answer.error(), Some(("bad_geometry".to_string(), "Polygon 1, ring 1 is not closed.".to_string())));
        assert_eq!(answer.problem(), "Polygon 1, ring 1 is not closed.");
        let asked = seen.lock().unwrap()[0].clone();
        assert!(asked.starts_with("POST /put HTTP/1.1"), "{asked}");
        assert!(asked.to_ascii_lowercase().contains("content-type: application/geo+json"));
        assert!(asked.ends_with("{\"type\":\"Polygon\"}"));
        let plain = Answer { status: 500, body: b"oops".to_vec(), url: String::new() };
        assert_eq!(plain.problem(), "mindat.org answered 500.");
    }
}
