//! The direct link: members' Limoniters connected to each other with iroh (QUIC, encrypted end to end, through
//! routers by hole punching), and through the team's own relay when no direct path can be found. Nothing goes to
//! n0's servers: the team's relay is the only relay, and n0's discovery is off, so a member is found only by the
//! endpoint id their own signed presence gave, at the team's relay.
//!
//! iroh is asynchronous; the rest of Limoniter isn't. So the link owns a thread that owns a tokio runtime, and the
//! engine talks to it by channels: commands in, envelopes and the link's state out (the iroh evaluation's prototype).
//!
//! I keep a connection open to each member who's online, and send my new envelopes on it as length-prefixed frames
//! (four bytes, big-endian, then the envelope), a stream at a time, ALPN `limoniter/team/1`. Connections to me are
//! taken only from endpoints that a member's signed presence named; any other is closed at once. Envelopes too big
//! for Git (parcels over 2 MB) wait for a member who isn't connected, for up to an hour, since only this link and
//! the relay can carry them.

use crate::i18n::{tf, tr};
use crate::team::LinkState;
use crate::team_envelope::{GIT_MAX_LEN, MAX_LEN};
use crate::team_keys::SecretStore;
use crate::team_link::{Link, LinkKind, Outbox, Posted, Received, Wake};
use crate::team_relay::{Pinned, RelayPass};
use iroh::endpoint::{Connection, presets};
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayMode, RelayUrl, SecretKey, Watcher};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub const ALPN: &[u8] = b"limoniter/team/1";
/// How long a big envelope waits for a member who isn't connected.
const PENDING_FOR: Duration = Duration::from_secs(60 * 60);
/// The waits between tries to reach a member, growing.
const BACKOFF: [u64; 6] = [1, 2, 5, 10, 20, 30];

/// How the endpoint is set up: as it is for people, or held to this computer for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirectOptions {
    /// Only the loopback address, no port mapping on the router, and no address discovery at the relay: nothing
    /// leaves this computer.
    pub loopback: bool,
    /// Everything through the relay, with no direct paths at all, so that when the relay goes, this link goes too.
    pub relay_only: bool,
}

// ---------- My endpoint's key in the secret store ----------

fn account(team: &str) -> String {
    format!("team {team} direct")
}

/// My endpoint's secret key for a team, kept beside my identity's in the secret store; made the first time.
pub fn endpoint_key(store: &dyn SecretStore, team: &str) -> Result<SecretKey, String> {
    if let Some(text) = store.get(&account(team))
        && let Ok(bytes) = crate::conversions::base64_decode(&text)
        && let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return Ok(SecretKey::from_bytes(&bytes));
    }
    let key = SecretKey::generate();
    store.set(&account(team), &crate::conversions::base64_encode(&key.to_bytes(), false)).map_err(|e| tf!("Couldn't keep the direct link's key in the system's secret store.\n\n{e}"))?;
    Ok(key)
}

pub fn forget_endpoint_key(store: &dyn SecretStore, team: &str) {
    store.remove(&account(team));
}

// ---------- What the link and its thread share ----------

#[derive(Default)]
struct Shared {
    items: Vec<Received>,
    state: LinkState,
    /// Members I'm connected to now.
    connected: BTreeSet<String>,
    /// Connections refused because they weren't from a member.
    strangers: u32,
    last: Option<SystemTime>,
}

type Locked<T> = Arc<Mutex<T>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An envelope as it goes on the wire.
#[derive(Clone)]
struct Frame {
    seq: u64,
    /// When it was sent, in milliseconds since 1970 (for how long a big one may wait).
    time: u64,
    bytes: Arc<[u8]>,
}

impl Frame {
    fn of(posted: &Posted) -> Frame {
        Frame { seq: posted.seq, time: posted.time, bytes: Arc::from(posted.text.as_bytes()) }
    }

    fn big(&self) -> bool {
        self.bytes.len() > GIT_MAX_LEN
    }

    fn expired(&self) -> bool {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        now.saturating_sub(self.time) > PENDING_FOR.as_millis() as u64
    }
}

enum Command {
    /// The team's iroh relay, as the relay's hello gave it: the endpoint starts once it's known.
    Relay(String),
    Peers(BTreeMap<String, EndpointId>),
    Frames(Vec<Frame>),
    Presence(Frame),
    CheckNow,
    Stop,
}

pub struct DirectLink {
    id: EndpointId,
    commands: UnboundedSender<Command>,
    shared: Locked<Shared>,
    /// The highest sequence number handed to the thread.
    posted: u64,
    presence: Option<u64>,
    peers: BTreeMap<String, EndpointId>,
}

impl DirectLink {
    /// The link, with my key and pass (the pass lets me use the team's relay; its certificate's fingerprint, if any,
    /// is pinned). It sends what I post after `start`. The endpoint starts when the relay's address is known: now, if
    /// `relay` is given, or when [`DirectLink::relay_setter`]'s function is called with it.
    pub fn new(key: SecretKey, pass: &RelayPass, start: u64, wake: Wake, options: DirectOptions, relay: Option<String>) -> DirectLink {
        let id = key.public();
        let (commands, receiver) = unbounded_channel();
        let shared: Locked<Shared> = Arc::new(Mutex::new(Shared { state: LinkState::Connecting, ..Shared::default() }));
        let actor = Actor {
            key,
            auth: pass.secret().to_string(),
            fp: pass.address.fp,
            options,
            shared: shared.clone(),
            wake,
            endpoint: None,
            relay: None,
            peers: BTreeMap::new(),
            by_id: Arc::new(Mutex::new(HashMap::new())),
            dialers: HashMap::new(),
            conns: Arc::new(Mutex::new(HashMap::new())),
            presence: Arc::new(Mutex::new(None)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            nudge: Arc::new(Notify::new()),
        };
        let thread_shared = shared.clone();
        let started = std::thread::Builder::new().name("limoniter-team-direct".into()).spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("limoniter-team-iroh").enable_all().build();
            match runtime {
                Ok(runtime) => runtime.block_on(actor.run(receiver)),
                Err(e) => lock(&thread_shared).state = LinkState::Failing(tf!("The direct link couldn't be started: {e}")),
            }
        });
        if let Err(e) = started {
            lock(&shared).state = LinkState::Failing(tf!("The direct link couldn't be started: {e}"));
        }
        if let Some(relay) = relay {
            let _ = commands.send(Command::Relay(relay));
        }
        DirectLink { id, commands, shared, posted: start, presence: None, peers: BTreeMap::new() }
    }

    /// A function that gives the link the team's iroh relay, for the relay link to call once its hello is in.
    pub fn relay_setter(&self) -> impl Fn(&str) + Send + 'static {
        let commands = self.commands.clone();
        move |url: &str| {
            let _ = commands.send(Command::Relay(url.to_string()));
        }
    }

    pub fn endpoint_id(&self) -> String {
        self.id.to_string()
    }

    /// Members connected now.
    #[cfg(test)]
    pub fn connected(&self) -> BTreeSet<String> {
        lock(&self.shared).connected.clone()
    }

    /// How many connections from outside the team were refused.
    #[cfg(test)]
    pub fn strangers(&self) -> u32 {
        lock(&self.shared).strangers
    }
}

impl Drop for DirectLink {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

impl Link for DirectLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Direct
    }

    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String> {
        if let Some(presence) = outbox.presence.filter(|p| self.presence != Some(p.seq)) {
            self.presence = Some(presence.seq);
            let _ = self.commands.send(Command::Presence(Frame::of(presence)));
        }
        let frames: Vec<Frame> = outbox.recent.iter().filter(|p| p.seq > self.posted && p.text.len() <= MAX_LEN).map(Frame::of).collect();
        if let Some(last) = frames.iter().map(|f| f.seq).max() {
            self.posted = last;
            let _ = self.commands.send(Command::Frames(frames));
        }
        match self.state() {
            LinkState::Failing(why) => Err(why),
            _ => Ok(()),
        }
    }

    fn collect(&mut self) -> Result<Vec<Received>, String> {
        Ok(std::mem::take(&mut lock(&self.shared).items))
    }

    fn local(&mut self) -> Vec<Received> {
        Vec::new()
    }

    fn state(&self) -> LinkState {
        let shared = lock(&self.shared);
        match &shared.state {
            LinkState::Up { .. } => LinkState::Up { last: shared.last },
            other => other.clone(),
        }
    }

    fn address(&self) -> Option<String> {
        Some(self.endpoint_id())
    }

    fn peers(&mut self, peers: &BTreeMap<String, String>) {
        let parsed: BTreeMap<String, EndpointId> = peers.iter().filter_map(|(member, id)| id.parse::<EndpointId>().ok().filter(|id| *id != self.id).map(|id| (member.clone(), id))).collect();
        if parsed != self.peers {
            self.peers = parsed.clone();
            let _ = self.commands.send(Command::Peers(parsed));
        }
    }

    fn check_now(&mut self) {
        let _ = self.commands.send(Command::CheckNow);
    }
}

// ---------- The thread ----------

struct Actor {
    key: SecretKey,
    auth: String,
    fp: Option<[u8; 32]>,
    options: DirectOptions,
    shared: Locked<Shared>,
    wake: Wake,
    endpoint: Option<Endpoint>,
    relay: Option<RelayUrl>,
    peers: BTreeMap<String, EndpointId>,
    /// Members by their endpoint id, for taking connections.
    by_id: Locked<HashMap<EndpointId, String>>,
    /// The task keeping a connection to each member.
    dialers: HashMap<String, (EndpointId, tokio::task::JoinHandle<()>)>,
    conns: Locked<HashMap<String, Connection>>,
    presence: Locked<Option<Frame>>,
    /// Big envelopes waiting for members who weren't connected.
    pending: Locked<HashMap<String, Vec<Frame>>>,
    /// Told when the person asks to check now, so the dialers stop waiting.
    nudge: Arc<Notify>,
}

/// Something to say about iroh's error, without its internals.
fn plain(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Actor {
    fn set_state(&self, state: LinkState) {
        let mut shared = lock(&self.shared);
        if shared.state != state {
            if matches!(state, LinkState::Up { .. }) && shared.last.is_none() {
                shared.last = Some(SystemTime::now());
            }
            shared.state = state;
            drop(shared);
            (self.wake)();
        }
    }

    async fn bind(&mut self, url: &str) {
        let url: RelayUrl = match url.parse() {
            Ok(url) => url,
            Err(_) => return self.set_state(LinkState::Failing(tf!("The relay gave an address for direct links that isn't one: {url}"))),
        };
        if let Some(old) = self.endpoint.take() {
            old.close().await;
        }
        let mut config = RelayConfig::from(url.clone()).with_auth_token(self.auth.clone());
        if self.options.loopback || self.options.relay_only {
            config.quic = None;
        }
        let mut builder = Endpoint::builder(presets::Minimal).secret_key(self.key.clone()).alpns(vec![ALPN.to_vec()]).relay_mode(RelayMode::Custom(config.into()));
        if let Some(fp) = self.fp {
            builder = builder.ca_tls_config(CaTlsConfig::custom_server_cert_verifier(Arc::new(move |provider| Ok(Arc::new(Pinned::new(fp, provider)) as Arc<dyn rustls::client::danger::ServerCertVerifier>))));
        }
        if self.options.relay_only {
            builder = builder.clear_ip_transports();
        } else if self.options.loopback {
            builder = match builder.clear_ip_transports().bind_addr("127.0.0.1:0") {
                Ok(builder) => builder,
                Err(e) => return self.set_state(LinkState::Failing(plain(e))),
            };
        }
        if self.options.loopback || self.options.relay_only {
            builder = builder.portmapper_config(iroh::endpoint::PortmapperConfig::Disabled);
        }
        match builder.bind().await {
            Ok(endpoint) => {
                self.relay = Some(url);
                self.watch_relay(&endpoint);
                self.endpoint = Some(endpoint);
                // Everyone's dialled again, through the new endpoint.
                for (_, (_, task)) in self.dialers.drain() {
                    task.abort();
                }
                self.dial_all();
            }
            Err(e) => self.set_state(LinkState::Failing(tf!("The direct link couldn't start: {}", plain(e)))),
        }
    }

    /// Follows whether the endpoint is connected to the team's relay, which is what the link's state shows.
    fn watch_relay(&self, endpoint: &Endpoint) {
        let mut watcher = endpoint.home_relay_status();
        let shared = self.shared.clone();
        let wake = self.wake.clone();
        tokio::spawn(async move {
            loop {
                let statuses = watcher.get();
                let state = match statuses.first() {
                    Some(status) if status.is_connected() => LinkState::Up { last: None },
                    Some(status) => match (status.auth_denied_reason(), status.last_error()) {
                        (Some(_), _) => LinkState::Failing(tr("The team's relay refused your pass for direct links.").to_string()),
                        (None, Some(e)) => LinkState::Failing(tf!("The team's relay can't be reached for direct links: {e}")),
                        (None, None) => LinkState::Connecting,
                    },
                    None => LinkState::Connecting,
                };
                {
                    let mut locked = lock(&shared);
                    if locked.state != state {
                        if matches!(state, LinkState::Up { .. }) && locked.last.is_none() {
                            locked.last = Some(SystemTime::now());
                        }
                        locked.state = state;
                        drop(locked);
                        wake();
                    }
                }
                if watcher.updated().await.is_err() {
                    break;
                }
            }
        });
    }

    fn dial_all(&mut self) {
        let (Some(endpoint), Some(relay)) = (self.endpoint.clone(), self.relay.clone()) else { return };
        // Those no longer wanted, or now at another id, are let go.
        let wanted = self.peers.clone();
        self.dialers.retain(|member, (id, task)| {
            let keep = wanted.get(member) == Some(id);
            if !keep {
                task.abort();
            }
            keep
        });
        lock(&self.conns).retain(|member, conn| {
            let keep = wanted.get(member) == Some(&conn.remote_id());
            if !keep {
                conn.close(0u32.into(), b"gone");
            }
            keep
        });
        for (member, id) in wanted {
            if self.dialers.contains_key(&member) {
                continue;
            }
            let dialer = Dialer {
                endpoint: endpoint.clone(),
                relay: relay.clone(),
                member: member.clone(),
                id,
                conns: self.conns.clone(),
                presence: self.presence.clone(),
                pending: self.pending.clone(),
                shared: self.shared.clone(),
                wake: self.wake.clone(),
                nudge: self.nudge.clone(),
            };
            self.dialers.insert(member, (id, tokio::spawn(dialer.run())));
        }
        lock(&self.shared).connected.retain(|m| self.peers.contains_key(m));
    }

    /// Sends frames to every member connected now; big ones wait for the rest.
    fn send(&self, frames: Vec<Frame>) {
        let conns: Vec<(String, Connection)> = lock(&self.conns).iter().map(|(m, c)| (m.clone(), c.clone())).collect();
        let connected: BTreeSet<&String> = conns.iter().map(|(m, _)| m).collect();
        let big: Vec<Frame> = frames.iter().filter(|f| f.big()).cloned().collect();
        if !big.is_empty() {
            let mut pending = lock(&self.pending);
            for member in self.peers.keys().filter(|m| !connected.contains(m)) {
                pending.entry(member.clone()).or_default().extend(big.iter().cloned());
            }
        }
        for (member, conn) in conns {
            let frames = frames.clone();
            let pending = self.pending.clone();
            let shared = self.shared.clone();
            tokio::spawn(async move {
                if send_frames(&conn, &frames).await.is_ok() {
                    lock(&shared).last = Some(SystemTime::now());
                } else {
                    // Lost with the connection: the big ones wait for the next.
                    let big: Vec<Frame> = frames.into_iter().filter(Frame::big).collect();
                    if !big.is_empty() {
                        lock(&pending).entry(member).or_default().extend(big);
                    }
                }
            });
        }
    }

    async fn run(mut self, mut commands: UnboundedReceiver<Command>) {
        loop {
            let accept = async {
                match &self.endpoint {
                    Some(endpoint) => endpoint.accept().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                command = commands.recv() => match command {
                    None | Some(Command::Stop) => break,
                    Some(Command::Relay(url)) => {
                        if self.relay.as_ref().is_none_or(|r| r.to_string().trim_end_matches('/') != url.trim_end_matches('/')) {
                            self.bind(&url).await;
                        }
                    }
                    Some(Command::Peers(peers)) => {
                        *lock(&self.by_id) = peers.iter().map(|(member, id)| (*id, member.clone())).collect();
                        lock(&self.pending).retain(|member, _| peers.contains_key(member));
                        self.peers = peers;
                        self.dial_all();
                    }
                    Some(Command::Frames(frames)) => self.send(frames),
                    Some(Command::Presence(frame)) => {
                        *lock(&self.presence) = Some(frame.clone());
                        self.send(vec![frame]);
                    }
                    Some(Command::CheckNow) => self.nudge.notify_waiters(),
                },
                incoming = accept => {
                    let Some(incoming) = incoming else { break };
                    let taker = Taker { by_id: self.by_id.clone(), shared: self.shared.clone(), wake: self.wake.clone() };
                    tokio::spawn(taker.take(incoming));
                }
            }
        }
        for (_, (_, task)) in self.dialers.drain() {
            task.abort();
        }
        if let Some(endpoint) = self.endpoint.take() {
            let _ = tokio::time::timeout(Duration::from_secs(3), endpoint.close()).await;
        }
    }
}

/// Writes frames on a new stream, and waits until the other side has read them all.
async fn send_frames(conn: &Connection, frames: &[Frame]) -> Result<(), String> {
    let mut stream = conn.open_uni().await.map_err(plain)?;
    for frame in frames {
        let len = u32::try_from(frame.bytes.len()).map_err(plain)?;
        stream.write_all(&len.to_be_bytes()).await.map_err(plain)?;
        stream.write_all(&frame.bytes).await.map_err(plain)?;
    }
    stream.finish().map_err(plain)?;
    match stream.stopped().await {
        Ok(None) => Ok(()),
        Ok(Some(code)) => Err(format!("stopped ({code})")),
        Err(e) => Err(plain(e)),
    }
}

/// Keeps a connection to one member: connects, sends my presence and what waited for them, holds it until it
/// closes, and tries again after a wait.
struct Dialer {
    endpoint: Endpoint,
    relay: RelayUrl,
    member: String,
    id: EndpointId,
    conns: Locked<HashMap<String, Connection>>,
    presence: Locked<Option<Frame>>,
    pending: Locked<HashMap<String, Vec<Frame>>>,
    shared: Locked<Shared>,
    wake: Wake,
    nudge: Arc<Notify>,
}

impl Dialer {
    async fn run(self) {
        let mut failures = 0usize;
        loop {
            let addr = EndpointAddr::new(self.id).with_relay_url(self.relay.clone());
            if let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(30), self.endpoint.connect(addr, ALPN)).await {
                lock(&self.conns).insert(self.member.clone(), conn.clone());
                lock(&self.shared).connected.insert(self.member.clone());
                (self.wake)();
                let mut first: Vec<Frame> = lock(&self.presence).iter().cloned().collect();
                let waiting: Vec<Frame> = lock(&self.pending).remove(&self.member).unwrap_or_default().into_iter().filter(|f| !f.expired()).collect();
                first.extend(waiting.iter().cloned());
                if !first.is_empty() && send_frames(&conn, &first).await.is_err() && !waiting.is_empty() {
                    lock(&self.pending).entry(self.member.clone()).or_default().extend(waiting);
                }
                let opened = Some(SystemTime::now());
                conn.closed().await;
                {
                    let mut conns = lock(&self.conns);
                    if conns.get(&self.member).is_some_and(|c| c.stable_id() == conn.stable_id()) {
                        conns.remove(&self.member);
                    }
                }
                lock(&self.shared).connected.remove(&self.member);
                (self.wake)();
                // A connection that held for a while was fine: the next try needn't wait long.
                if opened.and_then(|o| o.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(60)) {
                    failures = 0;
                }
            }
            let wait = Duration::from_secs(BACKOFF[failures.min(BACKOFF.len() - 1)]);
            failures += 1;
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.nudge.notified() => failures = 0,
            }
        }
    }
}

/// Takes a connection made to me: a member's, by the endpoint id their presence gave, or nobody's.
struct Taker {
    by_id: Locked<HashMap<EndpointId, String>>,
    shared: Locked<Shared>,
    wake: Wake,
}

impl Taker {
    async fn take(self, incoming: iroh::endpoint::Incoming) {
        let Ok(accepting) = incoming.accept() else { return };
        let Ok(conn) = accepting.await else { return };
        let member = lock(&self.by_id).get(&conn.remote_id()).cloned();
        let Some(member) = member.filter(|_| conn.alpn() == ALPN) else {
            lock(&self.shared).strangers += 1;
            conn.close(1u32.into(), b"not in the team");
            return;
        };
        while let Ok(stream) = conn.accept_uni().await {
            let (member, shared, wake) = (member.clone(), self.shared.clone(), self.wake.clone());
            tokio::spawn(read_frames(stream, member, shared, wake));
        }
    }
}

/// Reads frames from a stream until it ends: each is handed to the engine as from `member`.
async fn read_frames(mut stream: iroh::endpoint::RecvStream, member: String, shared: Locked<Shared>, wake: Wake) {
    loop {
        let mut len = [0u8; 4];
        if stream.read_exact(&mut len).await.is_err() {
            return;
        }
        let len = u32::from_be_bytes(len) as usize;
        if len > MAX_LEN {
            let _ = stream.stop(1u32.into());
            return;
        }
        let mut text = vec![0u8; len];
        if stream.read_exact(&mut text).await.is_err() {
            return;
        }
        {
            let mut shared = lock(&shared);
            shared.items.push(Received { place: member.clone(), text });
            shared.last = Some(SystemTime::now());
        }
        wake();
    }
}

#[cfg(test)]
#[path = "team_direct_tests.rs"]
pub(crate) mod tests;
