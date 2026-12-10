//! The relay link against a small relay of the tests' own ([`FakeRelay`]), which keeps the contract in
//! wt/DESIGN-team.md ("Phase 2 contract") over HTTPS on this computer, with a self-signed certificate the passes pin.
//! Nothing here reaches the network beyond this computer.

use super::*;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

/// A self-signed certificate for 127.0.0.1, its private key, and its SHA-256: what a relay without a domain has.
pub(crate) fn test_cert() -> (CertificateDer<'static>, PrivateKeyDer<'static>, [u8; 32]) {
    let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string(), "localhost".to_string()]).unwrap();
    let der = made.cert.der().clone();
    let fp: [u8; 32] = Sha256::digest(der.as_ref()).into();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    (der, key, fp)
}

pub(crate) fn server_config(cert: &CertificateDer<'static>, key: &PrivateKeyDer<'static>) -> rustls::ServerConfig {
    rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key.clone_key())
        .unwrap()
}

/// What the fake relay holds.
#[derive(Default)]
struct Held {
    passes: HashSet<String>,
    /// Each pass, bound on first use to the member it posts as, in each team.
    bound: HashMap<(String, String), String>,
    /// The mailbox: (team, position, kind, place, text). Presences and joins are kept once each per member.
    items: Vec<(String, u64, &'static str, String, String)>,
    next: u64,
    largest: usize,
    iroh_relay: Option<String>,
    /// Calls made, as "METHOD path" (without the query), for tests.
    calls: Vec<String>,
    /// Every target and Authorization header seen, to check the pass only ever went in the header.
    paths: Vec<String>,
    refuse_posts: bool,
}

/// A relay for the tests, keeping the phase 2 contract: hello, post, presence, join and collect (a long poll).
pub(crate) struct FakeRelay {
    pub addr: SocketAddr,
    pub fp: [u8; 32],
    held: Arc<(Mutex<Held>, Condvar)>,
    stop: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

fn status_words(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Service Unavailable",
    }
}

impl FakeRelay {
    /// A relay with its own certificate, taking these passes.
    pub(crate) fn start(passes: &[&str]) -> FakeRelay {
        let (cert, key, fp) = test_cert();
        FakeRelay::start_with(passes, &cert, &key, fp)
    }

    /// A relay with the given certificate (the same one an iroh relay in the test uses, as one server would).
    pub(crate) fn start_with(passes: &[&str], cert: &CertificateDer<'static>, key: &PrivateKeyDer<'static>, fp: [u8; 32]) -> FakeRelay {
        let config = Arc::new(server_config(cert, key));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let held = Arc::new((Mutex::new(Held { passes: passes.iter().map(|p| p.to_string()).collect(), largest: MAX_LEN, ..Held::default() }), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let open = Arc::new(Mutex::new(Vec::new()));
        let (h, s, o) = (held.clone(), stop.clone(), open.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                if let Ok(clone) = stream.try_clone() {
                    o.lock().unwrap().push(clone);
                }
                let (config, held, stop) = (config.clone(), h.clone(), s.clone());
                std::thread::spawn(move || {
                    let Ok(conn) = rustls::ServerConnection::new(config) else { return };
                    serve(StreamOwned::new(conn, stream), &held, &stop);
                });
            }
        });
        FakeRelay { addr, fp, held, stop, open }
    }

    pub(crate) fn pass(&self, pass: &str) -> String {
        format!("limoniter-relay://127.0.0.1:{}/?pass={pass}&fp={}", self.addr.port(), crate::team_keys::hex(&self.fp))
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.0.lock().unwrap()
    }

    pub(crate) fn set_iroh_relay(&self, url: &str) {
        self.held().iroh_relay = Some(url.to_string());
    }

    pub(crate) fn set_largest(&self, bytes: usize) {
        self.held().largest = bytes;
    }

    pub(crate) fn refuse_posts(&self, refuse: bool) {
        self.held().refuse_posts = refuse;
    }

    pub(crate) fn calls(&self) -> Vec<String> {
        self.held().calls.clone()
    }

    pub(crate) fn paths(&self) -> Vec<String> {
        self.held().paths.clone()
    }

    /// The relay goes away: it stops answering, and the calls waiting are cut off.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.held.1.notify_all();
        for stream in self.open.lock().unwrap().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let _ = TcpStream::connect(self.addr);
    }
}

impl Drop for FakeRelay {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One request on one connection, answered, then the connection closed.
fn serve(stream: StreamOwned<rustls::ServerConnection, TcpStream>, held: &(Mutex<Held>, Condvar), stop: &AtomicBool) {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() || first.is_empty() {
        return;
    }
    let mut parts = first.split_whitespace();
    let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    let (mut length, mut auth) = (0usize, String::new());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "authorization" => auth = value.trim().to_string(),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let (status, answer) = answer(&method, &target, &auth, &body, held, stop);
    let text = serde_json::to_vec(&answer).unwrap();
    let head = format!("HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status_words(status), text.len());
    let mut stream = reader.into_inner();
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&text);
    let _ = stream.flush();
    stream.conn.send_close_notify();
    let _ = stream.conn.complete_io(&mut stream.sock);
}

fn refused(status: u16, error: &str, message: &str) -> (u16, serde_json::Value) {
    (status, serde_json::json!({ "error": error, "message": message }))
}

fn answer(method: &str, target: &str, auth: &str, body: &[u8], held: &(Mutex<Held>, Condvar), stop: &AtomicBool) -> (u16, serde_json::Value) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query: HashMap<&str, &str> = query.split('&').filter_map(|p| p.split_once('=')).collect();
    let mut guard = held.0.lock().unwrap();
    guard.calls.push(format!("{method} {path}"));
    guard.paths.push(format!("{target} {auth}"));
    let Some(pass) = auth.strip_prefix("Bearer ").filter(|p| guard.passes.contains(*p)).map(String::from) else {
        return refused(401, "unauthorised", "That pass isn't known here.");
    };
    let rest: Vec<&str> = path.trim_start_matches("/limoniter/v1/").split('/').collect();
    match (method, rest.as_slice()) {
        ("GET", ["hello"]) => (200, serde_json::json!({ "version": "0.22.0-test", "iroh_relay": guard.iroh_relay, "limits": { "envelope": guard.largest, "days": 14 } })),
        ("POST", ["post", team, member]) | ("PUT", ["presence" | "join", team, member]) => {
            let kind = match rest[0] {
                "post" => "post",
                "presence" => "presence",
                _ => "join",
            };
            if guard.refuse_posts {
                return refused(503, "unavailable", "The relay is resting.");
            }
            let bound = guard.bound.entry((pass, team.to_string())).or_insert_with(|| member.to_string()).clone();
            if bound != *member {
                return refused(403, "forbidden", "This pass belongs to another member of the team.");
            }
            let Ok(posted) = serde_json::from_slice::<serde_json::Value>(body) else { return refused(400, "bad", "That isn't JSON.") };
            let text = posted["text"].as_str().unwrap_or("").to_string();
            if text.len() > guard.largest {
                return refused(413, "too_large", "That envelope is larger than this relay takes.");
            }
            if kind != "post" {
                guard.items.retain(|(t, _, k, place, _)| !(t == team && *k == kind && place == member));
            }
            guard.next += 1;
            let position = guard.next;
            guard.items.push((team.to_string(), position, kind, member.to_string(), text));
            held.1.notify_all();
            (200, serde_json::json!({ "ok": true }))
        }
        ("GET", ["collect", team]) => {
            let after: u64 = query.get("after").and_then(|a| a.parse().ok()).unwrap_or(0);
            let wait = Duration::from_secs(query.get("wait").and_then(|w| w.parse().ok()).unwrap_or(0u64).min(25));
            let until = Instant::now() + wait;
            loop {
                let items: Vec<serde_json::Value> = guard.items.iter().filter(|(t, position, ..)| t == team && *position > after).map(|(_, _, _, place, text)| serde_json::json!({ "place": place, "text": text })).collect();
                let cursor = guard.items.iter().filter(|(t, ..)| t == team).map(|(_, position, ..)| *position).max().unwrap_or(after).max(after);
                let now = Instant::now();
                if !items.is_empty() || now >= until || stop.load(Ordering::SeqCst) {
                    return (200, serde_json::json!({ "cursor": cursor.to_string(), "items": items }));
                }
                guard = held.1.wait_timeout(guard, until - now).unwrap().0;
            }
        }
        _ => refused(404, "not_found", "No such call."),
    }
}

/// Waits for something, up to ten seconds.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn posted(seq: u64, text: &str) -> Posted {
    Posted { seq, time: seq, text: text.to_string() }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-relay-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A wake that counts.
fn counter() -> (Arc<AtomicUsize>, Wake) {
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    (
        count,
        Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }),
    )
}

const TEAM: &str = "0123456789abcdef";

#[test]
fn passes_and_addresses_are_read_and_the_pass_never_shows() {
    let fp = format!("4F:1A{}:9C", ":00".repeat(29));
    let pass = RelayPass::parse(&format!("  limoniter-relay://203.0.113.7:7457/?pass=k7Qx%2Bz&fp={fp}\n")).unwrap();
    assert_eq!(pass.address.host, "203.0.113.7");
    assert_eq!(pass.address.port, 7457);
    assert_eq!(pass.secret(), "k7Qx+z");
    assert_eq!(pass.address.fp.unwrap()[0], 0x4f);
    assert_eq!(pass.address.base(), "https://203.0.113.7:7457");
    assert_eq!(RelayPass::parse(&pass.to_text()).unwrap(), pass, "the whole pass reads back");
    assert!(!format!("{pass:?}").contains("k7Qx"), "debugging never shows the pass");
    assert!(!pass.address.to_text().contains("k7Qx"), "nor does the address invites carry");
    assert_eq!(RelayAddress::parse(&pass.address.to_text()).unwrap(), pass.address);

    let named = RelayPass::parse("limoniter-relay://Team.Example.com/?pass=abc").unwrap();
    assert_eq!((named.address.host.as_str(), named.address.port, named.address.fp), ("team.example.com", 443, None));
    let v6 = RelayPass::parse("limoniter-relay://[2001:db8::7]:7457/?pass=abc").unwrap();
    assert_eq!(v6.address.base(), "https://[2001:db8::7]:7457");

    assert!(RelayPass::parse("https://203.0.113.7:7457/?pass=abc").unwrap_err().contains("isn't a relay pass"));
    assert!(RelayPass::parse("limoniter-relay://203.0.113.7:7457/").unwrap_err().contains("without a pass"));
    assert!(RelayPass::parse("limoniter-relay://203.0.113.7:7457/?pass=a&fp=12ab").unwrap_err().contains("fingerprint"));
    assert!(RelayPass::parse("limoniter-relay://203.0.113.7:99999/?pass=a").unwrap_err().contains("damaged"));
    assert!(RelayPass::parse("limoniter-relay://bad%host/?pass=a").unwrap_err().contains("damaged"));
}

#[test]
fn the_pass_is_kept_in_the_secret_store() {
    let dir = scratch("store");
    let store = crate::team_keys::FolderSecrets(dir.clone());
    let pass = RelayPass::parse("limoniter-relay://relay.example.com:7457/?pass=secret-words").unwrap();
    save_pass(&store, TEAM, &pass).unwrap();
    assert_eq!(load_pass(&store, TEAM), Some(pass));
    forget_pass(&store, TEAM);
    assert_eq!(load_pass(&store, TEAM), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_relay_link_posts_collects_and_hears_at_once() {
    let relay = FakeRelay::start(&["pass-j", "pass-p"]);
    let dir = scratch("post");
    let (j_wakes, j_wake) = counter();
    let (p_wakes, p_wake) = counter();
    let mut j = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("j"), 0, j_wake, None);
    let mut p = RelayLink::new(&RelayPass::parse(&relay.pass("pass-p")).unwrap(), TEAM, "pppppppppppppppp", dir.join("p"), 0, p_wake, None);
    wait_until("both links answered", || j.state().is_up() && p.state().is_up());
    assert!(j_wakes.load(Ordering::SeqCst) > 0, "the link says when it's up");
    assert!(p.collect().unwrap().is_empty(), "an empty mailbox at first");

    // Jolyon's presence, join and two envelopes go up; Pavel has them all, in Jolyon's place.
    let (presence, join) = (posted(10, "presence"), posted(5, "join"));
    let recent = [posted(11, "one"), posted(12, "two")];
    j.publish(&Outbox { presence: Some(&presence), join: Some(&join), recent: &recent }).unwrap();
    let mut got = Vec::new();
    wait_until("Pavel's copy hears", || {
        got.extend(p.collect().unwrap());
        got.len() == 4
    });
    let texts: Vec<String> = got.iter().map(|r| String::from_utf8(r.text.clone()).unwrap()).collect();
    assert_eq!(texts, ["presence", "join", "one", "two"]);
    assert!(got.iter().all(|r| r.place == "jjjjjjjjjjjjjjjj"));

    // Published again, nothing goes twice.
    let calls = relay.calls().len();
    j.publish(&Outbox { presence: Some(&presence), join: Some(&join), recent: &recent }).unwrap();
    assert_eq!(relay.calls().len(), calls, "only what hasn't gone yet is sent");

    // Pavel's long poll is waiting at the relay; something new reaches him at once, not at the poll's end.
    std::thread::sleep(Duration::from_millis(300));
    let woken = p_wakes.load(Ordering::SeqCst);
    let sent_at = Instant::now();
    j.publish(&Outbox { presence: Some(&presence), join: Some(&join), recent: &[posted(11, "one"), posted(12, "two"), posted(13, "three")] }).unwrap();
    wait_until("the long poll to bring it", || p_wakes.load(Ordering::SeqCst) > woken);
    assert!(sent_at.elapsed() < Duration::from_secs(5), "within moments, well inside the 25-second poll");
    let got = p.collect().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text, b"three");
    let collects = relay.calls().iter().filter(|c| c.starts_with("GET /limoniter/v1/collect/")).count();
    assert!(collects < 20, "the link waits at the relay rather than asking again and again ({collects} collects)");

    // Opened again, the mailbox is read on from where it was, and what went up isn't sent again.
    drop(p);
    let mut again = RelayLink::new(&RelayPass::parse(&relay.pass("pass-p")).unwrap(), TEAM, "pppppppppppppppp", dir.join("p"), 0, Arc::new(|| {}), None);
    wait_until("the link answered again", || again.state().is_up());
    assert!(again.collect().unwrap().is_empty(), "what was read before isn't given again");
    drop(j);
    let mut j = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("j"), 0, Arc::new(|| {}), None);
    let posts = || relay.calls().iter().filter(|c| c.starts_with("POST")).count();
    let before = posts();
    j.publish(&Outbox { presence: None, join: None, recent: &[posted(11, "one"), posted(12, "two"), posted(13, "three"), posted(14, "four")] }).unwrap();
    assert_eq!(posts(), before + 1, "only the new one goes");

    // The pass only ever travelled in the Authorization header, never in an address.
    for seen in relay.paths() {
        let (path, auth) = seen.split_once(' ').unwrap();
        assert!(!path.contains("pass-"), "{path}");
        assert!(auth.is_empty() || auth.starts_with("Bearer pass-"));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_relays_refusals_are_said_in_words() {
    let relay = FakeRelay::start(&["pass-j", "pass-p"]);
    let dir = scratch("refusals");

    // A pass the relay doesn't know.
    let wrong = RelayLink::new(&RelayPass::parse(&relay.pass("not-a-pass")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("w"), 0, Arc::new(|| {}), None);
    wait_until("the refusal", || matches!(wrong.state(), LinkState::Failing(_)));
    let LinkState::Failing(why) = wrong.state() else { unreachable!() };
    assert!(why.contains("That pass isn't known here."), "{why}");
    assert!(!why.contains("not-a-pass"), "the words never hold the pass");
    assert!(hello(&RelayPass::parse(&relay.pass("not-a-pass")).unwrap()).unwrap_err().contains("isn't known"));

    // Posting as someone else, once the pass is bound to its first member.
    let mut j = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("j"), 0, Arc::new(|| {}), None);
    j.publish(&Outbox { presence: Some(&posted(1, "mine")), join: None, recent: &[] }).unwrap();
    let mut posing = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "pppppppppppppppp", dir.join("x"), 0, Arc::new(|| {}), None);
    let why = posing.publish(&Outbox { presence: Some(&posted(2, "theirs")), join: None, recent: &[] }).unwrap_err();
    assert!(why.contains("another member"), "{why}");
    assert!(matches!(posing.state(), LinkState::Failing(_)));

    // Too large: passed over, and said once, while the rest still goes.
    relay.set_largest(1000);
    let posts = || relay.calls().iter().filter(|c| c.starts_with("POST")).count();
    let mut j = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("j2"), 0, Arc::new(|| {}), None);
    wait_until("hello", || j.largest() == 1000);
    j.publish(&Outbox { presence: None, join: None, recent: &[posted(3, &"x".repeat(2000)), posted(4, "small")] }).unwrap();
    assert!(j.take_problem().is_some_and(|p| p.contains("larger than the relay takes")));
    assert!(j.take_problem().is_none(), "said once");
    assert_eq!(posts(), 1, "the small one went");
    // A relay whose limit isn't known yet: its 413 is taken the same way.
    let mut late = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("j3"), 0, Arc::new(|| {}), None);
    late.publish(&Outbox { presence: None, join: None, recent: &[posted(5, &"y".repeat(2000))] }).unwrap();
    assert!(late.take_problem().is_some_and(|p| p.contains("larger than")));

    // A relay that isn't there.
    relay.stop();
    let gone = RelayLink::new(&RelayPass::parse(&relay.pass("pass-j")).unwrap(), TEAM, "jjjjjjjjjjjjjjjj", dir.join("g"), 0, Arc::new(|| {}), None);
    wait_until("the failure", || matches!(gone.state(), LinkState::Failing(_)));
    let LinkState::Failing(why) = gone.state() else { unreachable!() };
    assert!(why.contains("can't be reached"), "{why}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pinned_certificate_passes_and_any_other_is_refused() {
    let relay = FakeRelay::start(&["pass-j"]);
    let good = RelayPass::parse(&relay.pass("pass-j")).unwrap();
    assert!(hello(&good).unwrap().words().contains("version 0.22.0-test"));

    // Another relay's fingerprint: refused before the pass is sent.
    let other = test_cert().2;
    let wrong = RelayPass { address: RelayAddress { fp: Some(other), ..good.address.clone() }, ..good.clone() };
    let before = relay.calls().len();
    let why = hello(&wrong).unwrap_err();
    assert!(why.contains("certificate isn't the one in your pass"), "{why}");
    assert_eq!(relay.calls().len(), before, "nothing reached the relay");

    // No fingerprint: the web's authorities are asked, and a self-signed certificate isn't theirs.
    let unpinned = RelayPass { address: RelayAddress { fp: None, ..good.address.clone() }, ..good };
    assert!(hello(&unpinned).unwrap_err().contains("can't be reached"));
}
