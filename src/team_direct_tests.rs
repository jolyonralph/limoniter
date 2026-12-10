//! Direct links on this computer: an iroh relay of the tests' own (iroh's relay server, in this process, with a
//! self-signed certificate the passes pin, and access only for the passes given), and endpoints bound to the loopback
//! address with no port mapping. Nothing goes to n0's servers or beyond this computer.

use super::*;
use crate::team_relay::tests::{server_config, test_cert};
use iroh_relay::server::{Access, AccessControl, CertConfig, ClientRequest, RelayConfig as ServerRelay, RelayUrls, Server, ServerConfig, TlsConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::net::Ipv4Addr;
use std::time::Instant;

/// Lets in only those whose relay pass is one of these.
#[derive(Debug)]
struct Passes(Vec<String>);

impl AccessControl for Passes {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        if request.auth_token().is_some_and(|token| self.0.contains(&token)) { Access::Allow } else { Access::Deny { reason: Some("unknown pass".into()) } }
    }
}

/// An iroh relay for the tests, as the team's relay server runs one.
pub(crate) struct IrohRelay {
    runtime: Option<tokio::runtime::Runtime>,
    server: Option<Server>,
    pub url: String,
}

impl IrohRelay {
    pub(crate) fn start(cert: &CertificateDer<'static>, key: &PrivateKeyDer<'static>, passes: &[&str]) -> IrohRelay {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let tls_config = server_config(cert, key);
        let passes = Passes(passes.iter().map(|p| p.to_string()).collect());
        let server = runtime.block_on(async move {
            let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let tls = TlsConfig::from_https_listener(listener, CertConfig::Manual { server_config: tls_config }).unwrap();
            let url = format!("https://{}", tls.https_bind_addr);
            let mut relay = ServerRelay::new((Ipv4Addr::LOCALHOST, 0));
            relay.tls = Some(tls);
            relay.key_cache_capacity = Some(1024);
            relay.access = Arc::new(passes);
            relay.relay_urls = Some(RelayUrls::new([url.parse().unwrap()]).unwrap());
            let mut config = ServerConfig::default();
            config.relay = Some(relay);
            Server::spawn(config).await.unwrap()
        });
        let url = format!("https://127.0.0.1:{}", server.https_addr().unwrap().port());
        IrohRelay { runtime: Some(runtime), server: Some(server), url }
    }

    /// The relay goes away.
    pub(crate) fn stop(&mut self) {
        if let (Some(runtime), Some(server)) = (self.runtime.take(), self.server.take()) {
            let _ = runtime.block_on(server.shutdown());
            runtime.shutdown_background();
        }
    }
}

impl Drop for IrohRelay {
    fn drop(&mut self) {
        self.stop();
    }
}

fn wait_until(what: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what}");
}

fn posted(seq: u64, text: &str) -> Posted {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    Posted { seq, time: now, text: text.to_string() }
}

/// A pass for the team's relay; its address is the mailbox's, which these tests don't use.
fn pass(pass: &str, fp: &[u8; 32]) -> RelayPass {
    RelayPass::parse(&format!("limoniter-relay://127.0.0.1:9/?pass={pass}&fp={}", crate::team_keys::hex(fp))).unwrap()
}

const HERE: DirectOptions = DirectOptions { loopback: true, relay_only: false };

#[test]
fn direct_links_carry_a_message_and_a_parcel_and_refuse_strangers() {
    let (cert, key, fp) = test_cert();
    let relay = IrohRelay::start(&cert, &key, &["pass-a", "pass-b", "pass-x"]);
    let url = Some(relay.url.clone());
    let mut a = DirectLink::new(SecretKey::generate(), &pass("pass-a", &fp), 0, crate::team_link::no_wake(), HERE, url.clone());
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woken.clone();
    let mut b = DirectLink::new(SecretKey::generate(), &pass("pass-b", &fp), 0, Arc::new(move || _ = w.fetch_add(1, std::sync::atomic::Ordering::SeqCst)), HERE, url.clone());
    wait_until("both at the team's relay, its certificate pinned", 20, || a.state().is_up() && b.state().is_up());
    assert_ne!(a.endpoint_id(), b.endpoint_id());

    // Each is told the other's id, as their signed presence would give it; they connect.
    a.peers(&BTreeMap::from([("b".to_string(), b.endpoint_id())]));
    b.peers(&BTreeMap::from([("a".to_string(), a.endpoint_id())]));
    wait_until("connected both ways", 20, || a.connected().contains("b") && b.connected().contains("a"));

    // A message, with my presence.
    a.publish(&Outbox { presence: Some(&posted(1, "presence")), join: None, recent: &[posted(2, "Hello, Pavel")] }).unwrap();
    let mut got = Vec::new();
    wait_until("the message", 10, || {
        got.extend(b.collect().unwrap());
        got.len() >= 2
    });
    let texts: Vec<&[u8]> = got.iter().map(|r| r.text.as_slice()).collect();
    assert!(texts.contains(&&b"presence"[..]) && texts.contains(&&b"Hello, Pavel"[..]), "{:?}", got.len());
    assert!(got.iter().all(|r| r.place == "a"), "taken as from the member whose endpoint it is");
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst) > 0, "the engine is woken");

    // A 5 MB parcel's envelope, whole.
    let big: String = (0..5 * 1024 * 1024).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    a.publish(&Outbox { presence: None, join: None, recent: &[posted(2, "Hello, Pavel"), posted(3, &big)] }).unwrap();
    let mut got = Vec::new();
    wait_until("the parcel", 20, || {
        got.extend(b.collect().unwrap());
        !got.is_empty()
    });
    assert_eq!(got.len(), 1, "only what's new goes");
    assert!(got[0].text == big.as_bytes(), "the parcel arrives whole");

    // A stranger with a pass for the relay, but in nobody's presence: its connections are refused at once.
    let mut x = DirectLink::new(SecretKey::generate(), &pass("pass-x", &fp), 0, crate::team_link::no_wake(), HERE, url.clone());
    wait_until("the stranger at the relay", 20, || x.state().is_up());
    x.peers(&BTreeMap::from([("a".to_string(), a.endpoint_id())]));
    wait_until("the stranger refused", 20, || a.strangers() > 0);
    x.publish(&Outbox { presence: Some(&posted(9, "let me in")), join: None, recent: &[posted(10, "let me in")] }).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(a.collect().unwrap().is_empty(), "nothing from the stranger reached the engine");

    // A pass the relay doesn't take, and a certificate that isn't the pinned one: neither link comes up.
    let refused = DirectLink::new(SecretKey::generate(), &pass("not-a-pass", &fp), 0, crate::team_link::no_wake(), HERE, url.clone());
    let other = DirectLink::new(SecretKey::generate(), &pass("pass-a", &test_cert().2), 0, crate::team_link::no_wake(), HERE, url.clone());
    std::thread::sleep(Duration::from_secs(3));
    assert!(!refused.state().is_up(), "a pass the relay doesn't know: {:?}", refused.state());
    assert!(!other.state().is_up(), "another certificate than the pinned one: {:?}", other.state());
    drop((x, refused, other));
    drop((a, b));
}

#[test]
fn the_endpoint_key_is_kept_in_the_secret_store() {
    let dir = std::env::temp_dir().join(format!("limoniter-direct-key-{}", std::process::id()));
    let store = crate::team_keys::FolderSecrets(dir.clone());
    let first = endpoint_key(&store, "0123456789abcdef").unwrap();
    let again = endpoint_key(&store, "0123456789abcdef").unwrap();
    assert_eq!(first.public(), again.public(), "the same endpoint id from run to run");
    forget_endpoint_key(&store, "0123456789abcdef");
    assert_ne!(endpoint_key(&store, "0123456789abcdef").unwrap().public(), first.public());
    let _ = std::fs::remove_dir_all(dir);
}
