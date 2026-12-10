//! The running relay: one TCP port with TLS, whose HTTP requests go to the mailbox (`/limoniter/v1/…`) or to iroh's
//! relay service (`/relay`, and its `/ping` probe), and iroh's QUIC address discovery on UDP beside it.
//!
//! iroh-relay's own server has a port for its relay and its own few pages, which can't take the mailbox's long
//! polls, so here the relay is built as a service (iroh-relay's `RelayService`, made to be put inside another HTTP
//! server) and our own accept loop hands it the requests that are its. TLS is ours too, so the self-signed
//! certificate and Let's Encrypt's (through the same ACME crate iroh-relay uses) serve both alike.
//!
//! [`Server`] runs it all on a thread of its own, with its own tokio runtime, so Limoniter can start and stop it
//! (Team › Host the relay here) without any of it reaching the window's thread; the program runs the same.

use crate::access::{Gate, Online, PassAccess, PassIndex};
use crate::api;
use crate::certs;
use crate::pass::{Bindings, PassLink};
use crate::settings::Settings;
use crate::store::{Limits, Stats, Store};
use crate::util::{self, Log};
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::Service as _;
use hyper_util::rt::{TokioIo, TokioTimer};
use iroh_relay::KeyCache;
use iroh_relay::server::http_server::{RelayService, RelayServiceWithNotify};
use iroh_relay::server::streams::MaybeTlsStream;
use n0_future::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore, watch};

pub(crate) type BytesBody = iroh_relay::server::http_server::BytesBody;

/// How long a connection has to finish its TLS handshake.
const HANDSHAKE_TIME: Duration = Duration::from_secs(10);
/// The most connections at once, so a flood can't use up the server's files.
const MOST_CONNECTIONS: usize = 4096;
pub const STATUS_FILE: &str = "status.json";

/// What the mailbox's requests share.
pub(crate) struct Shared {
    pub(crate) settings: Settings,
    pub(crate) gate: Arc<Gate>,
    pub(crate) bindings: Mutex<Bindings>,
    pub(crate) store: Mutex<Store>,
    /// Each team's latest cursor, for collects waiting for something new.
    waiters: Mutex<HashMap<String, watch::Sender<u64>>>,
    pub(crate) log: Log,
    pub(crate) stop: watch::Receiver<bool>,
    pub(crate) quic_port: Option<u16>,
}

impl Shared {
    pub(crate) fn watch(&self, team: &str) -> watch::Receiver<u64> {
        let mut waiters = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        waiters.entry(team.to_string()).or_insert_with(|| watch::channel(0).0).subscribe()
    }

    pub(crate) fn notify(&self, team: &str, cursor: u64) {
        if let Some(sender) = self.waiters.lock().unwrap_or_else(|e| e.into_inner()).get(team) {
            sender.send_replace(cursor);
        }
    }
}

/// Where the relay is, once it's listening.
#[derive(Clone, Debug)]
pub struct Running {
    pub local_addr: SocketAddr,
    pub quic_addr: Option<SocketAddr>,
    /// The self-signed certificate's fingerprint; none with a domain.
    pub fingerprint: Option<String>,
    pub settings: Settings,
}

impl Running {
    /// The port people reach it on: the one set, or the one it was given (asked for as 0, in tests).
    pub fn port(&self) -> u16 {
        if self.settings.port == 0 { self.local_addr.port() } else { self.settings.port }
    }

    /// A pass as the link people are given.
    pub fn link(&self, pass: &str) -> PassLink {
        let host = self.settings.public_host();
        let host = if host.is_empty() { "localhost".to_string() } else { host };
        PassLink { host, port: self.port(), pass: pass.to_string(), fp: self.fingerprint.clone() }
    }
}

/// How the relay is doing, written to `status.json` every few seconds for the `status` command (and given to
/// Limoniter's window directly).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub pid: u32,
    pub started: u64,
    pub written: u64,
    pub running: bool,
    pub address: String,
    pub port: u16,
    pub quic_port: Option<u16>,
    pub fingerprint: Option<String>,
    /// Where its certificate stands: self-signed, from Let's Encrypt, or waiting for it.
    pub certificate: String,
    pub passes: usize,
    pub online: Vec<OnlineEntry>,
    pub mailbox: Stats,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineEntry {
    pub name: String,
    /// Their Limoniter's connections to the iroh relay.
    pub direct: usize,
    /// Whether they're waiting for envelopes now.
    pub waiting: bool,
    pub last: u64,
}

/// Someone counts as online if they're connected, or were seen in the last two minutes.
const ONLINE_SECONDS: u64 = 120;

fn online_entries(online: &Online, now: u64) -> Vec<OnlineEntry> {
    let mut entries: Vec<OnlineEntry> = online
        .seen
        .iter()
        .map(|(name, last)| OnlineEntry { name: name.clone(), direct: online.relay.values().filter(|(n, _)| n == name).count(), waiting: online.waiting.contains_key(name), last: *last })
        .filter(|e| e.direct > 0 || e.waiting || now.saturating_sub(e.last) < ONLINE_SECONDS)
        .collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

/// TLS for each connection: the certificate kept here, or Let's Encrypt's (whose acceptor also answers its checks).
#[derive(Clone)]
enum Tls {
    Manual(tokio_rustls::TlsAcceptor),
    Acme(tokio_rustls_acme::AcmeAcceptor, Arc<rustls::ServerConfig>),
}

/// Everything bound and ready, before it starts taking connections.
struct Bound {
    shared: Arc<Shared>,
    listener: TcpListener,
    tls: Tls,
    relay: RelayService,
    quic: Option<iroh_relay::server::Server>,
    certificate: Arc<Mutex<String>>,
    running: Running,
    started: u64,
}

/// The relay running on a thread of its own; dropping it (or `stop`) stops it.
pub struct Server {
    running: Running,
    log: Log,
    status: Arc<Mutex<Status>>,
    stop: Option<watch::Sender<bool>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Starts the relay, returning once it's listening (or saying why it couldn't). Its log is kept for
    /// [`Server::log_lines`] and not printed.
    pub fn start(settings: Settings) -> Result<Server, String> {
        Server::start_with_log(settings, Log::new(false))
    }

    pub(crate) fn start_with_log(settings: Settings, log: Log) -> Result<Server, String> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = watch::channel(false);
        let status = Arc::new(Mutex::new(Status::default()));
        let (thread_log, thread_status) = (log.clone(), status.clone());
        let thread = std::thread::Builder::new()
            .name("limoniter-relay".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("limoniter-relay").enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("The relay couldn't start its runtime: {e}")));
                        return;
                    }
                };
                match runtime.block_on(bind(settings, thread_log, stop_rx)) {
                    Ok(bound) => {
                        let _ = ready_tx.send(Ok(bound.running.clone()));
                        runtime.block_on(serve(bound, thread_status));
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
                runtime.shutdown_timeout(Duration::from_secs(2));
            })
            .map_err(|e| format!("The relay couldn't start its thread: {e}"))?;
        let running = ready_rx.recv().map_err(|_| "The relay stopped as it started.".to_string())??;
        Ok(Server { running, log, status, stop: Some(stop_tx), thread: Some(thread) })
    }

    pub fn running(&self) -> &Running {
        &self.running
    }

    /// What the relay has done lately, oldest first.
    pub fn log_lines(&self) -> Vec<String> {
        self.log.lines()
    }

    /// How it's doing, as of a few seconds ago.
    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Whether its thread is still going.
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Stops it, and waits until it has.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(true);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Listens on all of the computer's addresses (IPv6 and IPv4 at once where the system allows, else IPv4), or the
/// one given. Windows keeps an IPv6 socket to IPv6 alone, so there it's IPv4's addresses, which a team on one network
/// or on Tailscale uses.
async fn listen(settings: &Settings) -> Result<TcpListener, String> {
    let failed = |e: std::io::Error, addr: SocketAddr| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            format!("Port {} is already in use on this computer: is the relay running already, or another program on it? Choose another port in the settings.", addr.port())
        } else if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!("The relay isn't allowed to use port {} (ports below 1024 need permission).", addr.port())
        } else {
            format!("The relay couldn't listen on {addr}: {e}")
        }
    };
    if !settings.listen.trim().is_empty() {
        let ip: IpAddr = settings.listen.trim().trim_matches(['[', ']']).parse().map_err(|_| format!("The address to listen on, {}, isn't an IP address.", settings.listen))?;
        let addr = SocketAddr::new(ip, settings.port);
        return TcpListener::bind(addr).await.map_err(|e| failed(e, addr));
    }
    let v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), settings.port);
    if cfg!(windows) {
        return TcpListener::bind(v4).await.map_err(|e| failed(e, v4));
    }
    let v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), settings.port);
    match TcpListener::bind(v6).await {
        Ok(listener) => Ok(listener),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse || e.kind() == std::io::ErrorKind::PermissionDenied => Err(failed(e, v6)),
        Err(_) => TcpListener::bind(v4).await.map_err(|e| failed(e, v4)),
    }
}

/// Sets up the TLS for a domain: Let's Encrypt, through the ACME crate iroh-relay uses for its own certificates.
/// Its acceptor answers Let's Encrypt's TLS-ALPN-01 check on the relay's own port, which Let's Encrypt makes on port
/// 443. The certificate is kept in `acme/` and renewed before it runs out.
fn acme(settings: &Settings, log: &Log, certificate: &Arc<Mutex<String>>) -> Result<(Tls, rustls::ServerConfig), String> {
    let provider = certs::provider();
    let client = iroh_relay::tls::CaTlsConfig::embedded().client_config(provider.clone()).map_err(|e| format!("Let's Encrypt can't be reached securely: {e}"))?;
    let contact: Vec<String> = Some(settings.contact.trim()).filter(|c| !c.is_empty()).map(|c| if c.starts_with("mailto:") { c.to_string() } else { format!("mailto:{c}") }).into_iter().collect();
    let mut state = tokio_rustls_acme::AcmeConfig::new_with_client_tls_config([settings.domain.as_str()], Arc::new(client))
        .contact(contact)
        .cache(tokio_rustls_acme::caches::DirCache::new(settings.data.join("acme")))
        .directory_lets_encrypt(!settings.staging)
        .state();
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_cert_resolver(state.resolver());
    let acceptor = state.acceptor();
    let (log, certificate, domain) = (log.clone(), certificate.clone(), settings.domain.clone());
    tokio::spawn(async move {
        while let Some(event) = state.next().await {
            let line = match event {
                Ok(tokio_rustls_acme::EventOk::DeployedNewCert) => Some(format!("Let's Encrypt gave a certificate for {domain}.")),
                Ok(tokio_rustls_acme::EventOk::DeployedCachedCert) => Some(format!("Using the Let's Encrypt certificate kept for {domain}.")),
                Ok(_) => None,
                Err(e) => {
                    log.warn(format!("Let's Encrypt: {e}. It will try again. It needs {domain} to point at this server, and port 443 open to the internet."));
                    if let Ok(mut c) = certificate.lock() {
                        *c = format!("problem: {e}");
                    }
                    None
                }
            };
            if let Some(line) = line {
                log.info(line);
                if let Ok(mut c) = certificate.lock() {
                    *c = "from Let's Encrypt".into();
                }
            }
        }
    });
    let config = Arc::new(config);
    Ok((Tls::Acme(acceptor, config.clone()), (*config).clone()))
}

async fn bind(settings: Settings, log: Log, stop: watch::Receiver<bool>) -> Result<Bound, String> {
    let data = settings.data.clone();
    util::make_folder(&data, true).map_err(|e| format!("The relay's folder {} couldn't be made: {e}", data.display()))?;
    let gate = Arc::new(Gate { data: data.clone(), passes: RwLock::new(PassIndex::load(&data)?), online: Mutex::new(Online::default()) });
    let bindings = Bindings::load(&data)?;
    let mut store = Store::open(&data, Limits { days: settings.days, team_days: settings.team_days, pass_limit: settings.pass_limit })?;
    store.expire(util::now());
    let listener = listen(&settings).await?;
    let local_addr = listener.local_addr().map_err(|e| e.to_string())?;
    let certificate = Arc::new(Mutex::new(String::new()));
    let (tls, server_config, fingerprint) = if settings.domain.is_empty() {
        let names: Vec<String> = Some(settings.address.clone()).into_iter().collect();
        let kept = certs::load_or_make(&data, &names)?;
        let config = kept.server_config()?;
        *certificate.lock().unwrap_or_else(|e| e.into_inner()) = "self-signed".into();
        (Tls::Manual(tokio_rustls::TlsAcceptor::from(Arc::new(config.clone()))), config, Some(kept.fingerprint()))
    } else {
        *certificate.lock().unwrap_or_else(|e| e.into_inner()) = "waiting for Let's Encrypt".into();
        let (tls, config) = acme(&settings, &log, &certificate)?;
        (tls, config, None)
    };
    let mut relay = RelayService::builder().access(Arc::new(PassAccess(gate.clone()))).key_cache(KeyCache::new(4096));
    // With a domain there's one address the relay is reached by, so iroh's newest protocol (which signs it) can be
    // offered. Without one, people may reach it by several (a local address, a public one), so it isn't.
    if !settings.domain.is_empty()
        && let Ok(url) = settings.domain_relay_url().parse::<iroh_base::RelayUrl>()
        && let Ok(urls) = iroh_relay::server::RelayUrls::new([url])
    {
        relay = relay.relay_urls(urls);
    }
    let relay = relay.build().map_err(|e| format!("The iroh relay couldn't be set up: {e}"))?;
    // iroh's address discovery, on UDP beside it: not having it only makes direct links less likely, so a problem
    // is said in the log rather than stopping the relay.
    let quic = if settings.quic_port == 0 {
        None
    } else {
        let mut config = iroh_relay::server::ServerConfig::default();
        let mut quic = iroh_relay::server::QuicConfig::new(SocketAddr::new(local_addr.ip(), settings.quic_port));
        quic.server_config = Some(server_config);
        config.quic = Some(quic);
        match iroh_relay::server::Server::spawn(config).await {
            Ok(server) => Some(server),
            Err(e) => {
                log.warn(format!("iroh's address discovery couldn't use UDP port {}: {e}. Direct links will still work, but less often.", settings.quic_port));
                None
            }
        }
    };
    let quic_addr = quic.as_ref().and_then(|q| q.quic_addr());
    let running = Running { local_addr, quic_addr, fingerprint, settings: settings.clone() };
    let shared = Arc::new(Shared { settings, gate, bindings: Mutex::new(bindings), store: Mutex::new(store), waiters: Mutex::new(HashMap::new()), log, stop, quic_port: quic_addr.map(|a| a.port()) });
    Ok(Bound { shared, listener, tls, relay, quic, certificate, running, started: util::now() })
}

async fn serve(bound: Bound, status: Arc<Mutex<Status>>) {
    let Bound { shared, listener, tls, relay, quic, certificate, running, started } = bound;
    let log = shared.log.clone();
    let quic_text = running.quic_addr.map_or(String::new(), |a| format!(", and UDP port {} for iroh's address discovery", a.port()));
    log.info(format!("Limoniter team relay {} is listening on TCP port {}{quic_text}.", crate::VERSION, running.local_addr.port()));
    let housekeeping = tokio::spawn(housekeeping(shared.clone(), relay.clone(), running.clone(), certificate, status.clone(), started));
    let limit = Arc::new(Semaphore::new(MOST_CONNECTIONS));
    let mut stop = shared.stop.clone();
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    let Ok(permit) = limit.clone().try_acquire_owned() else { continue };
                    let (shared, relay, tls) = (shared.clone(), relay.clone(), tls.clone());
                    tokio::spawn(async move {
                        connection(shared, relay, tls, stream).await;
                        drop(permit);
                    });
                }
                // Out of files, most likely: wait a moment rather than spin.
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
        }
    }
    log.info("The relay is stopping.");
    relay.shutdown().await;
    if let Some(quic) = quic {
        let _ = quic.shutdown().await;
    }
    let _ = housekeeping.await;
}

async fn connection(shared: Arc<Shared>, relay: RelayService, tls: Tls, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let accepted = tokio::time::timeout(HANDSHAKE_TIME, async {
        match tls {
            Tls::Manual(acceptor) => acceptor.accept(stream).await.ok(),
            Tls::Acme(acceptor, config) => match acceptor.accept(stream).await {
                // None was one of Let's Encrypt's checks, answered.
                Ok(Some(start)) => start.into_stream(config).await.ok(),
                _ => None,
            },
        }
    })
    .await;
    let Ok(Some(stream)) = accepted else { return };
    // iroh's relay takes the connection over once it's upgraded, and expects to find it as its own stream type.
    let io = TokioIo::new(MaybeTlsStream::Tls(stream));
    let service = hyper::service::service_fn(move |req: Request<Incoming>| {
        let (shared, relay) = (shared.clone(), relay.clone());
        async move { Ok::<_, Infallible>(dispatch(shared, relay, req).await) }
    });
    let _ = hyper::server::conn::http1::Builder::new().timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(30)).serve_connection(io, service).with_upgrades().await;
}

fn plain(status: StatusCode, text: &'static str) -> Response<BytesBody> {
    Response::builder()
        .status(status)
        .header("content-type", "text/plain; charset=utf-8")
        .header("access-control-allow-origin", "*")
        .body(Box::new(Full::new(Bytes::from_static(text.as_bytes()))) as BytesBody)
        .unwrap_or_else(|_| Response::new(Box::new(Full::new(Bytes::new())) as BytesBody))
}

async fn dispatch(shared: Arc<Shared>, relay: RelayService, req: Request<Incoming>) -> Response<BytesBody> {
    let path = req.uri().path().to_string();
    if path.starts_with(api::PREFIX) {
        return api::handle(shared, req).await;
    }
    match path.as_str() {
        "/relay" => RelayServiceWithNotify::with_timeout(relay, Arc::new(Notify::new()), Duration::from_secs(30)).call(req).await.unwrap_or_else(|_| plain(StatusCode::BAD_REQUEST, "That isn't a relay connection.")),
        "/ping" => plain(StatusCode::OK, ""),
        "/generate_204" => plain(StatusCode::NO_CONTENT, ""),
        "/healthz" => plain(StatusCode::OK, "ok"),
        "/robots.txt" => plain(StatusCode::OK, "User-agent: *\nDisallow: /\n"),
        "/" | "/index.html" => plain(StatusCode::OK, "This is a Limoniter team relay. Limoniter uses it with a relay pass (Team > Join a relay...): see https://limoniter.com/\n"),
        _ => api::error(StatusCode::NOT_FOUND, "not_found", "There's nothing at that address on this relay."),
    }
}

/// Every two seconds: the passes read again if they've changed (closing the iroh relay connections of any that
/// were revoked); every ten, the status written; every ten minutes, old envelopes dropped.
async fn housekeeping(shared: Arc<Shared>, relay: RelayService, running: Running, certificate: Arc<Mutex<String>>, status: Arc<Mutex<Status>>, started: u64) {
    let mut stop = shared.stop.clone();
    let status_path = shared.settings.data.join(STATUS_FILE);
    let mut tick: u64 = 0;
    loop {
        let stopping = tokio::select! {
            _ = stop.changed() => true,
            _ = tokio::time::sleep(Duration::from_secs(2)) => false,
        };
        tick += 1;
        if !stopping {
            let changed = shared.gate.passes.write().map(|mut p| p.reload_if_changed(&shared.settings.data)).unwrap_or(false);
            if changed {
                close_revoked(&shared, &relay);
            }
            if tick.is_multiple_of(300) {
                let gone = shared.store.lock().map(|mut s| s.expire(util::now())).unwrap_or_default();
                if !gone.is_empty() {
                    if let Ok(mut bindings) = shared.bindings.lock() {
                        gone.iter().for_each(|team| {
                            bindings.forget_team(team);
                        });
                        let _ = bindings.save();
                    }
                    shared.log.info(format!("{} team(s) with nothing new for {} days were cleared away.", gone.len(), shared.settings.team_days));
                }
                shared.waiters.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, sender| sender.receiver_count() > 0);
            }
        }
        if stopping || tick == 1 || tick.is_multiple_of(5) {
            let now = util::now();
            let current = Status {
                version: crate::VERSION.into(),
                pid: std::process::id(),
                started,
                written: now,
                running: !stopping,
                address: running.settings.public_host(),
                port: running.port(),
                quic_port: running.quic_addr.map(|a| a.port()),
                fingerprint: running.fingerprint.clone(),
                certificate: certificate.lock().map(|c| c.clone()).unwrap_or_default(),
                passes: shared.gate.passes.read().map(|p| p.count()).unwrap_or(0),
                online: shared.gate.online.lock().map(|o| online_entries(&o, now)).unwrap_or_default(),
                mailbox: shared.store.lock().map(|s| s.stats()).unwrap_or_default(),
            };
            let _ = util::write_atomic(&status_path, serde_json::to_string_pretty(&current).unwrap_or_default().as_bytes(), false);
            if let Ok(mut s) = status.lock() {
                *s = current;
            }
        }
        if stopping {
            break;
        }
    }
}

/// Closes the iroh relay connections made with passes that are no longer working.
fn close_revoked(shared: &Shared, relay: &RelayService) {
    let revoked: Vec<_> = {
        let Ok(passes) = shared.gate.passes.read() else { return };
        let Ok(online) = shared.gate.online.lock() else { return };
        online.relay.iter().filter(|(_, (name, _))| !passes.is_active(name)).map(|(conn, (name, endpoint))| (*conn, name.clone(), *endpoint)).collect()
    };
    for (conn, name, endpoint) in revoked {
        relay.clients().disconnect(endpoint, Some(conn));
        shared.log.info(format!("{name}'s pass was revoked, so their connection to the iroh relay was closed."));
    }
}
