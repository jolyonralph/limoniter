//! The relay link: envelopes carried by the team's own relay, `limoniter-relay` (see wt/DESIGN-team.md, "Phase 2
//! contract"), which hands on what arrives at once and keeps a mailbox for whoever is offline.
//!
//! Each person has a pass of their own for the relay, `limoniter-relay://HOST[:PORT]/?pass=PASS[&fp=SHA256]`, kept in
//! the system's secret store and never in a file. The relay only ever sees envelopes, sealed with the team's key, which
//! it never has. My envelopes go up with `POST post/{team}/{me}`, my latest presence and how I joined with `PUT`; the
//! others' come down by a long poll on `GET collect/{team}`, on a thread of the link's own, so they arrive within a
//! moment of being sent and the engine's thread is never held up waiting for them.
//!
//! A relay without a domain name has a self-signed certificate. Its pass then carries the certificate's SHA-256 (`fp`),
//! and the link trusts that one certificate and nothing else ([`Pinned`]) instead of asking the web's authorities.

use crate::i18n::{tf, tr};
use crate::team::LinkState;
use crate::team_envelope::MAX_LEN;
use crate::team_keys::SecretStore;
use crate::team_link::{Link, LinkKind, Outbox, Posted, Received, Wake};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};
use ureq::unversioned::transport::{Buffers, ConnectProxyConnector, ConnectionDetails, Connector, Either, LazyBuffers, NextTimeout, TcpConnector, Transport, TransportAdapter};

pub const SCHEME: &str = "limoniter-relay://";
/// The port a pass means when it names none.
pub const DEFAULT_PORT: u16 = 443;
/// How long the relay is asked to hold a collect open when there's nothing new (the contract allows up to 25 s).
pub const LONG_POLL: u64 = 25;
/// What a relay that hasn't said otherwise is taken to accept, as the contract's own example does.
const DEFAULT_LARGEST: usize = MAX_LEN;

/// Where the team's relay is: what invites carry, and what's left of a pass without the pass itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayAddress {
    pub host: String,
    pub port: u16,
    /// The SHA-256 of the relay's own certificate, for one without a domain name.
    pub fp: Option<[u8; 32]>,
}

impl RelayAddress {
    /// The host as it goes in a web address: an IPv6 address in brackets.
    fn host_in_url(&self) -> String {
        if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() }
    }

    /// The relay's web address, `https://HOST:PORT`, which the mailbox calls are under.
    pub fn base(&self) -> String {
        format!("https://{}:{}", self.host_in_url(), self.port)
    }

    /// The address as invites carry it: no pass in it.
    pub fn to_text(&self) -> String {
        let mut text = format!("{SCHEME}{}:{}/", self.host_in_url(), self.port);
        if let Some(fp) = &self.fp {
            text.push_str(&format!("?fp={}", crate::team_keys::hex(fp)));
        }
        text
    }

    /// "203.0.113.7:7457", for the person.
    pub fn shown(&self) -> String {
        format!("{}:{}", self.host_in_url(), self.port)
    }

    /// The address an invite carried, if it's one.
    pub fn parse(text: &str) -> Result<RelayAddress, String> {
        parse(text).map(|(address, _)| address)
    }
}

/// My pass for the team's relay. Its `Debug` never shows the pass.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayPass {
    pub address: RelayAddress,
    pass: String,
}

impl RelayPass {
    /// A pass as pasted (spaces and line breaks are passed over).
    pub fn parse(text: &str) -> Result<RelayPass, String> {
        match parse(text)? {
            (address, Some(pass)) => Ok(RelayPass { address, pass }),
            (_, None) => Err(tr("That's the relay's address, without a pass in it. Ask whoever runs the relay for your own pass.").to_string()),
        }
    }

    /// The whole pass, for the secret store and nowhere else.
    pub fn to_text(&self) -> String {
        let mut text = format!("{SCHEME}{}:{}/?pass={}", self.address.host_in_url(), self.address.port, escape(&self.pass));
        if let Some(fp) = &self.address.fp {
            text.push_str(&format!("&fp={}", crate::team_keys::hex(fp)));
        }
        text
    }

    /// The pass itself, sent to the relay as `Authorization: Bearer PASS`.
    pub fn secret(&self) -> &str {
        &self.pass
    }
}

impl std::fmt::Debug for RelayPass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RelayPass({}, pass hidden)", self.address.shown())
    }
}

/// `%XX` in a query's value, as a pass may have been written.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A pass's characters that can't stand in a query as they are, as `%XX`.
fn escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A certificate's SHA-256 as written in a pass: 64 hex digits, with or without colons between pairs.
fn fingerprint(text: &str) -> Option<[u8; 32]> {
    let digits: String = text.chars().filter(|c| *c != ':').collect();
    if digits.len() != 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut fp = [0u8; 32];
    for (n, byte) in fp.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[n * 2..n * 2 + 2], 16).ok()?;
    }
    Some(fp)
}

/// Reads a relay address or pass: the address, and the pass if there is one.
pub fn parse(text: &str) -> Result<(RelayAddress, Option<String>), String> {
    let not_one = || tr("That isn't a relay pass. A pass starts with \u{201C}limoniter-relay://\u{201D}.").to_string();
    let damaged = || tr("The relay's address in that pass is damaged. Copy all of it again.").to_string();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = compact.get(..SCHEME.len()).filter(|s| s.eq_ignore_ascii_case(SCHEME)).map(|_| &compact[SCHEME.len()..]).ok_or_else(not_one)?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (host, tail) = v6.split_once(']').ok_or_else(damaged)?;
        (host.to_string(), tail.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    let port = match port {
        Some(port) => port.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(damaged)?,
        None => DEFAULT_PORT,
    };
    let host_ok = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c));
    if !host_ok {
        return Err(damaged());
    }
    let query = after.split_once('?').map_or("", |(_, q)| q);
    let (mut pass, mut fp) = (None, None);
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "pass" if !value.is_empty() => pass = Some(unescape(value)),
            "fp" => fp = Some(fingerprint(&unescape(value)).ok_or_else(|| tr("The certificate's fingerprint in that pass is damaged. Copy all of it again.").to_string())?),
            _ => {}
        }
    }
    Ok((RelayAddress { host: host.to_ascii_lowercase(), port, fp }, pass))
}

// ---------- The pass in the secret store ----------

fn account(team: &str) -> String {
    format!("team {team} relay")
}

pub fn save_pass(store: &dyn SecretStore, team: &str, pass: &RelayPass) -> Result<(), String> {
    store.set(&account(team), &pass.to_text()).map_err(|e| tf!("Couldn't keep the relay pass in the system's secret store.\n\n{e}"))
}

pub fn load_pass(store: &dyn SecretStore, team: &str) -> Option<RelayPass> {
    store.get(&account(team)).and_then(|text| RelayPass::parse(&text).ok())
}

pub fn forget_pass(store: &dyn SecretStore, team: &str) {
    store.remove(&account(team));
}

// ---------- Trusting a self-signed certificate by its fingerprint ----------

/// Trusts a server whose certificate has exactly this SHA-256, and no other: no authority, name or dates are asked
/// about (a self-signed certificate has none worth asking). The handshake's signatures are still checked, so only the
/// holder of that certificate's private key gets through.
#[derive(Debug)]
pub struct Pinned {
    fp: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
    /// Set when a certificate was refused, so the link can say why in words.
    refused: Arc<AtomicBool>,
}

impl Pinned {
    pub fn new(fp: [u8; 32], provider: Arc<rustls::crypto::CryptoProvider>) -> Pinned {
        Pinned { fp, provider, refused: Arc::new(AtomicBool::new(false)) }
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _intermediates: &[CertificateDer<'_>], _name: &ServerName<'_>, _ocsp: &[u8], _now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if Sha256::digest(end_entity.as_ref()).as_slice() == self.fp {
            Ok(ServerCertVerified::assertion())
        } else {
            self.refused.store(true, Ordering::SeqCst);
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// ureq's TLS step, with a pinned certificate instead of the web's authorities (ureq has no setting for that).
#[derive(Debug)]
struct PinnedTls {
    config: Arc<rustls::ClientConfig>,
}

impl<In: Transport> Connector<In> for PinnedTls {
    type Out = Either<In, PinnedTransport>;

    fn connect(&self, details: &ConnectionDetails, chained: Option<In>) -> Result<Option<Self::Out>, ureq::Error> {
        let Some(transport) = chained else { return Ok(None) };
        if !details.needs_tls() || transport.is_tls() {
            return Ok(Some(Either::A(transport)));
        }
        let host = details.uri.host().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_string();
        let name = ServerName::try_from(host).map_err(|_| ureq::Error::Tls("the relay's name"))?;
        let mut conn = ClientConnection::new(self.config.clone(), name)?;
        let mut sock = TransportAdapter::new(transport.boxed(), details.current_time.clone());
        sock.set_timeout(details.timeout);
        conn.complete_io(&mut sock)?;
        let buffers = LazyBuffers::new(details.config.input_buffer_size(), details.config.output_buffer_size());
        Ok(Some(Either::B(PinnedTransport { buffers, stream: StreamOwned { conn, sock } })))
    }
}

struct PinnedTransport {
    buffers: LazyBuffers,
    stream: StreamOwned<ClientConnection, TransportAdapter>,
}

impl std::fmt::Debug for PinnedTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PinnedTransport")
    }
}

impl Transport for PinnedTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.stream.get_mut().set_timeout(timeout);
        let output = &self.buffers.output()[..amount];
        self.stream.write_all(output)?;
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        self.stream.get_mut().set_timeout(timeout);
        let input = self.buffers.input_append_buf();
        let amount = self.stream.read(input)?;
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }

    fn is_open(&mut self) -> bool {
        self.stream.get_mut().get_mut().is_open()
    }

    fn is_tls(&self) -> bool {
        true
    }
}

// ---------- The mailbox calls ----------

/// What `GET hello` says.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Hello {
    #[serde(default)]
    pub version: String,
    /// The team's iroh relay, for the direct link: the same server, usually at the same address.
    #[serde(default)]
    pub iroh_relay: Option<String>,
    #[serde(default)]
    pub limits: Limits,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
pub struct Limits {
    /// The largest envelope the relay takes, in bytes.
    #[serde(default)]
    pub envelope: Option<usize>,
    /// How many days the mailbox keeps envelopes.
    #[serde(default)]
    pub days: Option<u32>,
}

impl Hello {
    /// What the relay said, in words, for the box that tests a pass.
    pub fn words(&self) -> String {
        let version = if self.version.is_empty() { "?".to_string() } else { self.version.clone() };
        let megabytes = self.limits.envelope.map_or_else(|| "?".to_string(), |n| format!("{:.0}", n as f64 / (1024.0 * 1024.0)));
        let days = self.limits.days.map_or_else(|| "?".to_string(), |d| d.to_string());
        tf!("The relay answered: version {version}, envelopes up to {megabytes} MB, kept for {days} days.")
    }
}

#[derive(Serialize)]
struct PostBody<'a> {
    seq: u64,
    time: u64,
    text: &'a str,
}

#[derive(Deserialize)]
struct Collected {
    cursor: serde_json::Value,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    place: String,
    text: String,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    message: String,
}

/// Why a call failed.
#[derive(Debug)]
enum Failure {
    /// The relay answered with an error status, and what it said.
    Refused(u16, String),
    /// It couldn't be reached, or its answer couldn't be read.
    Network(String),
}

/// The relay's HTTPS client, with my pass.
struct Client {
    agent: ureq::Agent,
    base: String,
    shown: String,
    pass: String,
    /// Set by a pinned certificate check that failed.
    refused: Option<Arc<AtomicBool>>,
}

impl Client {
    fn new(pass: &RelayPass) -> Client {
        let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(15))).build();
        let (agent, refused) = match pass.address.fp {
            Some(fp) => {
                let provider = Arc::new(rustls::crypto::ring::default_provider());
                let pinned = Pinned::new(fp, provider.clone());
                let refused = pinned.refused.clone();
                let tls = rustls::ClientConfig::builder_with_provider(provider)
                    .with_safe_default_protocol_versions()
                    .map(|b| b.dangerous().with_custom_certificate_verifier(Arc::new(pinned)).with_no_client_auth());
                match tls {
                    Ok(tls) => {
                        let connector = ().chain(ConnectProxyConnector::default()).chain(TcpConnector::default()).chain(PinnedTls { config: Arc::new(tls) });
                        (ureq::Agent::with_parts(config, connector, ureq::unversioned::resolver::DefaultResolver::default()), Some(refused))
                    }
                    // ring always has TLS 1.2 and 1.3; if it somehow hadn't, nothing is trusted rather than everything.
                    Err(_) => (ureq::Agent::new_with_config(config), Some(Arc::new(AtomicBool::new(true)))),
                }
            }
            None => (ureq::Agent::new_with_config(config), None),
        };
        Client { agent, base: pass.address.base(), shown: pass.address.shown(), pass: pass.pass.clone(), refused }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/limoniter/v1/{path}", self.base)
    }

    /// What the relay's answer means, or why there wasn't one. Never mentions the pass.
    fn answer(&self, result: Result<ureq::http::Response<ureq::Body>, ureq::Error>, limit: u64) -> Result<Vec<u8>, Failure> {
        let mut response = match result {
            Ok(response) => response,
            Err(e) => {
                if self.refused.as_ref().is_some_and(|r| r.swap(false, Ordering::SeqCst)) {
                    return Err(Failure::Network(tr("The relay's certificate isn't the one in your pass, so nothing was sent to it. If the relay has been set up again, ask for a new pass.").to_string()));
                }
                return Err(Failure::Network(tf!("The relay at {} can't be reached: {e}", self.shown)));
            }
        };
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(limit).read_to_vec();
        if (200..300).contains(&status) {
            return body.map_err(|e| Failure::Network(tf!("The relay's answer couldn't be read: {e}")));
        }
        let said = body.ok().and_then(|b| serde_json::from_slice::<Said>(&b).ok()).map(|s| s.message).filter(|m| !m.trim().is_empty());
        Err(Failure::Refused(status, said.unwrap_or_default()))
    }

    fn get(&self, path: &str, wait: Duration, limit: u64) -> Result<Vec<u8>, Failure> {
        let request = self.agent.get(&self.url(path)).config().timeout_global(Some(wait)).build().header("Authorization", &format!("Bearer {}", self.pass));
        self.answer(request.call(), limit)
    }

    fn send(&self, put: bool, path: &str, posted: &Posted) -> Result<(), Failure> {
        let body = serde_json::to_vec(&PostBody { seq: posted.seq, time: posted.time, text: &posted.text }).map_err(|e| Failure::Network(e.to_string()))?;
        // A minute, and a minute more for each 4 MB: big parcels take a while on a slow line.
        let wait = Duration::from_secs(60 + (body.len() / (4 << 20)) as u64 * 60);
        let url = self.url(path);
        let request = if put { self.agent.put(&url) } else { self.agent.post(&url) };
        let request = request.config().timeout_global(Some(wait)).build().header("Authorization", &format!("Bearer {}", self.pass)).header("Content-Type", "application/json");
        self.answer(request.send(&body[..]), 64 * 1024).map(|_| ())
    }

    fn hello(&self) -> Result<Hello, Failure> {
        let body = self.get("hello", Duration::from_secs(20), 64 * 1024)?;
        serde_json::from_slice(&body).map_err(|_| Failure::Network(tf!("{} answered, but not as a Limoniter relay does.", self.shown)))
    }

    fn collect(&self, team: &str, cursor: Option<&str>, wait: u64) -> Result<(Option<String>, Vec<Received>), Failure> {
        let mut path = format!("collect/{team}?wait={wait}");
        if let Some(cursor) = cursor {
            path.push_str(&format!("&after={}", escape(cursor)));
        }
        // An answer may hold many envelopes, each up to the largest there is.
        let body = self.get(&path, Duration::from_secs(wait + 60), (MAX_LEN as u64) * 4)?;
        let collected: Collected = serde_json::from_slice(&body).map_err(|_| Failure::Network(tr("The relay's answer couldn't be read.").to_string()))?;
        let cursor = match collected.cursor {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) => Some(s),
            other => Some(other.to_string()),
        };
        let items = collected.items.into_iter().filter(|i| i.text.len() <= MAX_LEN).map(|i| Received { place: i.place, text: i.text.into_bytes() }).collect();
        Ok((cursor, items))
    }
}

/// A refusal in words: the relay's own, or one for its status.
fn refusal_words(status: u16, said: &str) -> String {
    let ours = match status {
        401 => tr("The relay doesn't know your pass (it may have been taken back). Ask whoever runs the relay for a new one.").to_string(),
        403 => tr("The relay refused: your pass is already used by another member of the team.").to_string(),
        413 => tr("The relay refused something as too large.").to_string(),
        _ => tf!("The relay answered with an error ({status})."),
    };
    if said.is_empty() { ours } else { tf!("The relay said: {said}") }
}

fn failure_words(failure: &Failure) -> String {
    match failure {
        Failure::Refused(status, said) => refusal_words(*status, said),
        Failure::Network(words) => words.clone(),
    }
}

/// Asks a relay who it is with my pass: what Tools › Team › Use a relay does before using one.
pub fn hello(pass: &RelayPass) -> Result<Hello, String> {
    Client::new(pass).hello().map_err(|f| failure_words(&f))
}

// ---------- The link ----------

/// What the link and its long poll share.
#[derive(Default)]
struct Inbox {
    items: Vec<Received>,
    cursor: Option<String>,
    hello: Option<Hello>,
    error: Option<String>,
    last: Option<SystemTime>,
    /// A collect has come back since the link started.
    answered: bool,
    stop: bool,
    /// Try again now, rather than after the wait.
    now: bool,
}

struct Mailbox {
    inbox: Mutex<Inbox>,
    nudge: Condvar,
}

impl Mailbox {
    fn lock(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What the link keeps between runs, beside the team's state: how far my envelopes have gone up, and where the
/// mailbox was read to. Never the pass.
#[derive(Default, Serialize, Deserialize)]
struct Progress {
    relay: String,
    posted: u64,
    cursor: Option<String>,
}

pub struct RelayLink {
    client: Client,
    team: String,
    me: String,
    address: RelayAddress,
    mailbox: Arc<Mailbox>,
    /// Where `Progress` is kept.
    file: PathBuf,
    posted: u64,
    saved_cursor: Option<String>,
    presence: Option<u64>,
    join: Option<u64>,
    push_error: Option<String>,
    push_last: Option<SystemTime>,
    problem: Option<String>,
}

/// Something the link calls once it knows the relay, with what it said (the direct link wants its iroh relay).
pub type OnHello = Box<dyn Fn(&Hello) + Send>;

impl RelayLink {
    /// The link for my pass. `folder` is the team's own (for `relay.json`); `start` is my last sequence number, so a
    /// relay used for the first time is given what I send from now on rather than all my recent envelopes again
    /// (Git has those). `wake` is called when something arrives or the link's state changes.
    pub fn new(pass: &RelayPass, team: &str, me: &str, folder: PathBuf, start: u64, wake: Wake, on_hello: Option<OnHello>) -> RelayLink {
        let file = folder.join("relay.json");
        let progress: Progress = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let same = progress.relay == pass.address.shown();
        let (posted, cursor) = if same { (progress.posted, progress.cursor) } else { (start, None) };
        let mailbox = Arc::new(Mailbox { inbox: Mutex::new(Inbox { cursor: cursor.clone(), ..Inbox::default() }), nudge: Condvar::new() });
        let link = RelayLink {
            client: Client::new(pass),
            team: team.to_string(),
            me: me.to_string(),
            address: pass.address.clone(),
            mailbox: mailbox.clone(),
            file,
            posted,
            saved_cursor: cursor,
            presence: None,
            join: None,
            push_error: None,
            push_last: None,
            problem: None,
        };
        link.save_progress();
        let client = Client::new(pass);
        let team = team.to_string();
        let started = std::thread::Builder::new().name("limoniter-team-relay".into()).spawn(move || long_poll(client, team, mailbox, wake, on_hello));
        if let Err(e) = started {
            link.mailbox.lock().error = Some(tf!("The relay's link couldn't be started: {e}"));
        }
        link
    }

    fn save_progress(&self) {
        let progress = Progress { relay: self.address.shown(), posted: self.posted, cursor: self.saved_cursor.clone() };
        if let Ok(text) = serde_json::to_vec_pretty(&progress) {
            if let Some(parent) = self.file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let beside = self.file.with_extension("json.new");
            if std::fs::write(&beside, text).is_ok() {
                let _ = std::fs::rename(&beside, &self.file);
            }
        }
    }

    /// The largest envelope this relay takes, as it said.
    pub fn largest(&self) -> usize {
        self.mailbox.lock().hello.as_ref().and_then(|h| h.limits.envelope).unwrap_or(DEFAULT_LARGEST)
    }

    fn put(&mut self, path: String, posted: &Posted) -> Result<(), String> {
        self.client.send(true, &path, posted).map_err(|f| failure_words(&f))
    }
}

impl Drop for RelayLink {
    /// The long poll ends when its call comes back (within half a minute), and gives nothing more.
    fn drop(&mut self) {
        self.mailbox.lock().stop = true;
        self.mailbox.nudge.notify_all();
    }
}

/// The waits after a failure, growing, so a relay that's down isn't asked again and again.
const BACKOFF: [u64; 6] = [2, 5, 10, 20, 40, 60];

/// The link's own thread: says hello once, then collects with a long poll, again and again.
fn long_poll(client: Client, team: String, mailbox: Arc<Mailbox>, wake: Wake, on_hello: Option<OnHello>) {
    let mut failures = 0usize;
    loop {
        let (need_hello, cursor, wait) = {
            let inbox = mailbox.lock();
            if inbox.stop {
                return;
            }
            // The first collect comes back at once with what's waiting; after that, each waits for news.
            (inbox.hello.is_none(), inbox.cursor.clone(), if inbox.answered { LONG_POLL } else { 0 })
        };
        let result = if need_hello {
            client.hello().map(|hello| {
                if let Some(on_hello) = &on_hello {
                    on_hello(&hello);
                }
                mailbox.lock().hello = Some(hello);
                None
            })
        } else {
            client.collect(&team, cursor.as_deref(), wait).map(Some)
        };
        let mut inbox = mailbox.lock();
        if inbox.stop {
            return;
        }
        match result {
            Ok(collected) => {
                let was = (inbox.error.is_some(), inbox.answered);
                inbox.error = None;
                failures = 0;
                if let Some((cursor, items)) = collected {
                    inbox.answered = true;
                    inbox.last = Some(SystemTime::now());
                    if cursor.is_some() {
                        inbox.cursor = cursor;
                    }
                    let news = !items.is_empty();
                    inbox.items.extend(items);
                    drop(inbox);
                    if news || was != (false, true) {
                        wake();
                    }
                }
            }
            Err(failure) => {
                inbox.error = Some(failure_words(&failure));
                drop(inbox);
                wake();
                let wait = Duration::from_secs(BACKOFF[failures.min(BACKOFF.len() - 1)]);
                failures += 1;
                let inbox = mailbox.lock();
                let (mut inbox, _) = mailbox.nudge.wait_timeout_while(inbox, wait, |i| !i.stop && !i.now).unwrap_or_else(|e| e.into_inner());
                inbox.now = false;
            }
        }
    }
}

impl Link for RelayLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Relay
    }

    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String> {
        // While the relay can't be reached, the engine isn't held up trying: the long poll keeps asking, and once it
        // answers the engine publishes again.
        if let Some(why) = self.mailbox.lock().error.clone() {
            return Err(why);
        }
        let largest = self.largest();
        let mut result = Ok(());
        if let Some(presence) = outbox.presence.filter(|p| self.presence != Some(p.seq)) {
            match self.put(format!("presence/{}/{}", self.team, self.me), presence) {
                Ok(()) => self.presence = Some(presence.seq),
                Err(why) => result = Err(why),
            }
        }
        if result.is_ok()
            && let Some(join) = outbox.join.filter(|j| self.join != Some(j.seq))
        {
            match self.put(format!("join/{}/{}", self.team, self.me), join) {
                Ok(()) => self.join = Some(join.seq),
                Err(why) => result = Err(why),
            }
        }
        let before = self.posted;
        if result.is_ok() {
            for posted in outbox.recent.iter().filter(|p| p.seq > before) {
                if posted.text.len() > largest {
                    self.problem = Some(tf!("Something you sent is larger than the relay takes ({} MB at most), so it went only to those reached directly.", largest / (1024 * 1024)));
                    self.posted = self.posted.max(posted.seq);
                    continue;
                }
                match self.client.send(false, &format!("post/{}/{}", self.team, self.me), posted) {
                    Ok(()) => self.posted = self.posted.max(posted.seq),
                    Err(Failure::Refused(413, said)) => {
                        self.problem = Some(refusal_words(413, &said));
                        self.posted = self.posted.max(posted.seq);
                    }
                    Err(failure) => {
                        result = Err(failure_words(&failure));
                        break;
                    }
                }
            }
        }
        if self.posted != before {
            self.save_progress();
        }
        match &result {
            Ok(()) => {
                self.push_error = None;
                self.push_last = Some(SystemTime::now());
            }
            Err(why) => self.push_error = Some(why.clone()),
        }
        result
    }

    fn collect(&mut self) -> Result<Vec<Received>, String> {
        let (items, cursor, answered, error) = {
            let mut inbox = self.mailbox.lock();
            (std::mem::take(&mut inbox.items), inbox.cursor.clone(), inbox.answered, inbox.error.clone())
        };
        if cursor != self.saved_cursor && !items.is_empty() {
            self.saved_cursor = cursor;
            self.save_progress();
        }
        match (answered, error) {
            // Nothing has come back yet: what comes first may include what's been seen before.
            (false, error) => Err(error.unwrap_or_else(|| tr("Connecting\u{2026}").to_string())),
            (true, Some(error)) if items.is_empty() => Err(error),
            _ => Ok(items),
        }
    }

    fn local(&mut self) -> Vec<Received> {
        Vec::new()
    }

    fn state(&self) -> LinkState {
        let inbox = self.mailbox.lock();
        if let Some(why) = self.push_error.as_ref().or(inbox.error.as_ref()) {
            return LinkState::Failing(why.clone());
        }
        if !inbox.answered {
            return LinkState::Connecting;
        }
        let last = match (inbox.last, self.push_last) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        LinkState::Up { last }
    }

    fn check_now(&mut self) {
        let mut inbox = self.mailbox.lock();
        inbox.now = true;
        drop(inbox);
        self.mailbox.nudge.notify_all();
    }

    fn take_problem(&mut self) -> Option<String> {
        self.problem.take()
    }
}

#[cfg(test)]
#[path = "team_relay_tests.rs"]
pub(crate) mod tests;
