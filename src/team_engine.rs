//! The team engine: making, joining and opening teams, and a thread of its own that owns the links. The window talks
//! to it only through channels, by way of [`Handle`]: `act` queues, `tick` takes in what has arrived.
//!
//! [`Engine`] is the engine without its thread, which tests drive step by step. It turns my actions into envelopes
//! (`team_envelope`) kept in an outbox, hands the outbox to each link to publish, and opens what the links collect:
//! each envelope must be signed by a member (or be a join with a good invite), be for this team, and carry a sequence
//! number higher than the last one seen from its sender. Anything else is dropped silently and counted.
//!
//! What arrived in earlier runs is read again at the start, from this copy's own refs, so the messages are back
//! without asking the network; it's taken as history (no parcel saved again), and only once.

use crate::git;
use crate::i18n::{tf, tr};
use crate::team::{Action, LinkState, Member, NewMember, Presence, Team, TeamState, apply};
use crate::team_envelope::{self, Body, Opened, Refusal};
use crate::team_git::{GitLink, PARCEL_LIMIT};
use crate::team_invite::{self, same_repository, without_password};
use crate::team_keys::{ContentKey, Identity, TeamSecrets, hex, random};
use crate::team_link::{Link, LinkKind, Outbox, Posted, RECENT_DAYS, RECENT_MAX, Received};
use crate::team_roster::{Entry, Refused, Roster};
use crate::team_store::{self, Home, POLL_RANGE, RepoCopy, Saved};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn system_home() -> Result<Home, String> {
    Home::system().ok_or_else(|| tr("Limoniter has no data folder to keep the team in.").to_string())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn at_ms(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

/// How often the engine does things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// How often to fetch the others' news.
    pub poll: Duration,
    /// How long a change waits before it's pushed, so a burst goes in one push. Messages don't wait.
    pub debounce: Duration,
    /// How often my presence is sent again when nothing else has been, so the others know I'm still here.
    pub heartbeat: Duration,
    /// How long without news before someone is shown as offline.
    pub offline_after: Duration,
}

impl Timing {
    pub fn every(seconds: u32) -> Timing {
        let poll = Duration::from_secs(u64::from(seconds.clamp(*POLL_RANGE.start(), *POLL_RANGE.end())));
        Timing { poll, debounce: Duration::from_secs(3), heartbeat: Duration::from_secs(180), offline_after: Duration::from_secs(600).max(poll * 3) }
    }
}

/// What the window's side and the engine's thread both need: the team's facts, my keys, the roster, and my last
/// sequence number (taken on the window's side, so what I send shows at once with the id it will keep).
pub struct Shared {
    pub team: String,
    pub name: String,
    pub me: String,
    pub remote_url: String,
    secrets: TeamSecrets,
    roster: Mutex<Roster>,
    seq: AtomicU64,
    /// Held while a sequence number is taken and its envelope queued, so the engine never sends a higher number
    /// before a lower one the window has already taken (the others would then refuse the lower one as a replay).
    order: Mutex<()>,
}

impl Shared {
    /// The next sequence number: higher than the last, and never below the clock in milliseconds, so it keeps rising
    /// even if this computer's saved state were lost.
    pub fn next_seq(&self) -> u64 {
        let now = now_ms();
        let mut last = self.seq.load(Ordering::SeqCst);
        loop {
            let next = (last + 1).max(now);
            match self.seq.compare_exchange_weak(last, next, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return next,
                Err(actual) => last = actual,
            }
        }
    }

    pub fn roster(&self) -> MutexGuard<'_, Roster> {
        self.roster.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn invite(&self, for_name: &str) -> Result<String, String> {
        let roster = self.roster().clone();
        team_invite::make(&self.team, &self.name, &self.secrets.key, &self.secrets.identity, &roster, &self.remote_url, for_name)
    }

    fn seal(&self, seq: u64, time: u64, body: &Body) -> Result<Posted, String> {
        let text = team_envelope::seal(&self.team, &self.secrets.identity, &self.secrets.key, seq, time, body)?;
        Ok(Posted { seq, time, text })
    }
}

/// What the engine tells the window.
#[derive(Debug)]
pub enum Event {
    /// Something a member did (parcels without their bytes, and where they were saved).
    Arrived { from: String, seq: u64, time: u64, action: Action, saved: Option<PathBuf> },
    /// Someone new is in the team.
    Member(Member),
    Link(LinkKind, LinkState),
    /// How many envelopes have been refused in this run.
    Dropped(u32),
    Problem(String),
    /// What had arrived before this run is in.
    CaughtUp,
}

/// Where envelopes being taken in came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// This copy's own refs, read at the start: history, and nothing counted (it was counted the first time).
    Start,
    /// The first fetch of the run: what was seen in earlier runs may come again, as history.
    CatchingUp,
    Live,
}

/// Why a parcel is refused before it goes anywhere, if it is.
fn parcel_refusal(name: &str, size: usize) -> Option<String> {
    (size > PARCEL_LIMIT).then(|| {
        let megabytes = format!("{:.1}", size as f64 / (1024.0 * 1024.0));
        tf!("\u{201C}{name}\u{201D} is {megabytes} MB, too big to send through Git (2 MB at most). Sending it needs the team's relay.")
    })
}

/// The engine, without its thread.
pub struct Engine {
    home: Home,
    shared: Arc<Shared>,
    saved: Saved,
    links: Vec<Box<dyn Link>>,
    presence: Option<Posted>,
    my_presence: Presence,
    join: Option<Posted>,
    recent: Vec<Posted>,
    /// (sender, sequence number) taken in this run.
    taken: HashSet<(String, u64)>,
    /// The highest sequence numbers seen as this run began: what's at or below them is history.
    earlier: BTreeMap<String, u64>,
    catching_up: bool,
    dropped: u32,
    refusals: Vec<Refusal>,
    /// Events found along the way, given with the next batch.
    notes: Vec<Event>,
}

impl Engine {
    pub fn new(home: Home, shared: Arc<Shared>, saved: Saved, links: Vec<Box<dyn Link>>) -> Engine {
        let earlier = saved.seen.clone();
        Engine {
            home,
            shared,
            saved,
            links,
            presence: None,
            my_presence: Presence { online: true, ..Presence::default() },
            join: None,
            recent: Vec::new(),
            taken: HashSet::new(),
            earlier,
            catching_up: true,
            dropped: 0,
            refusals: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Why envelopes were refused in this run, for tests.
    pub fn refusals(&self) -> &[Refusal] {
        &self.refusals
    }

    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Reads what this copy already has, then sends how I joined (if I just did) and that I'm here.
    pub fn begin(&mut self, join: Option<Entry>) -> Vec<Event> {
        let mut received = Vec::new();
        for link in &mut self.links {
            received.extend(link.local());
        }
        let mut events = self.take(received, Mode::Start);
        if let Some(entry) = join {
            let seq = self.shared.next_seq();
            match self.shared.seal(seq, now_ms(), &Body::Join(entry)) {
                Ok(posted) => {
                    self.join = Some(posted);
                    let me = self.shared.me.clone();
                    self.mark(&me, seq);
                }
                Err(why) => events.push(Event::Problem(why)),
            }
        }
        let presence = self.my_presence.clone();
        events.extend(self.post(self.shared.next_seq(), now_ms(), Action::Presence(presence)));
        events
    }

    /// Seals one of my actions into the outbox; the next publish sends it.
    pub fn post(&mut self, seq: u64, time: u64, action: Action) -> Vec<Event> {
        if let Action::Send { name, bytes, .. } = &action
            && let Some(why) = parcel_refusal(name, bytes.len())
        {
            return vec![Event::Problem(why)];
        }
        let presence = if let Action::Presence(p) = &action { Some(p.clone()) } else { None };
        match self.shared.seal(seq, time, &Body::Act(action)) {
            Ok(posted) if presence.is_some() => self.presence = Some(posted),
            Ok(posted) => self.recent.push(posted),
            Err(why) => return vec![Event::Problem(why)],
        }
        if let Some(presence) = presence {
            self.my_presence = presence;
        }
        let me = self.shared.me.clone();
        self.mark(&me, seq);
        // The sequence number is saved before the envelope can leave, so it's never used twice.
        self.persist().into_iter().collect()
    }

    /// My presence again, newly signed, to say I'm still here.
    pub fn heartbeat(&mut self) -> Vec<Event> {
        let presence = self.my_presence.clone();
        self.post(self.shared.next_seq(), now_ms(), Action::Presence(presence))
    }

    /// Says I've gone, and sends it.
    pub fn going(&mut self) -> Vec<Event> {
        let presence = Presence { online: false, ..self.my_presence.clone() };
        let mut events = self.post(self.shared.next_seq(), now_ms(), Action::Presence(presence));
        events.extend(self.publish());
        events
    }

    /// Gives the outbox to every link.
    pub fn publish(&mut self) -> Vec<Event> {
        let cutoff = now_ms().saturating_sub(RECENT_DAYS * 24 * 60 * 60 * 1000);
        self.recent.retain(|p| p.time >= cutoff);
        let excess = self.recent.len().saturating_sub(RECENT_MAX);
        self.recent.drain(..excess);
        let outbox = Outbox { presence: self.presence.as_ref(), join: self.join.as_ref(), recent: &self.recent };
        let mut events = Vec::new();
        for link in &mut self.links {
            let _ = link.publish(&outbox);
            events.push(Event::Link(link.kind(), link.state()));
        }
        let branch = self.links.iter().any(|l| matches!(l.state(), LinkState::Branch { .. }));
        if branch && !self.saved.branch {
            self.saved.branch = true;
            events.extend(self.persist());
        }
        events
    }

    /// Fetches from every link and takes in what's new.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let mut fetched = false;
        let mode = if self.catching_up { Mode::CatchingUp } else { Mode::Live };
        for index in 0..self.links.len() {
            let result = self.links[index].collect();
            events.push(Event::Link(self.links[index].kind(), self.links[index].state()));
            if let Ok(received) = result {
                fetched = true;
                events.extend(self.take(received, mode));
            }
        }
        if fetched {
            self.catching_up = false;
        }
        events
    }

    fn mark(&mut self, from: &str, seq: u64) {
        self.taken.insert((from.to_string(), seq));
        let mark = self.saved.seen.entry(from.to_string()).or_insert(0);
        *mark = (*mark).max(seq);
        if from == self.shared.me {
            self.shared.seq.fetch_max(seq, Ordering::SeqCst);
        }
    }

    fn persist(&mut self) -> Option<Event> {
        self.saved.seq = self.saved.seq.max(self.shared.seq.load(Ordering::SeqCst));
        self.saved.roster = self.shared.roster().list();
        team_store::save_saved(&self.home, &self.saved).err().map(Event::Problem)
    }

    fn refuse(&mut self, why: Refusal, mode: Mode) {
        if mode != Mode::Start {
            self.dropped += 1;
        }
        if self.refusals.len() < 200 {
            self.refusals.push(why);
        }
    }

    /// Whether an envelope's number is news (false), history (true), or a replay.
    fn fresh(&self, from: &str, seq: u64, mode: Mode) -> Result<bool, Refusal> {
        if self.taken.contains(&(from.to_string(), seq)) {
            return Err(Refusal::Replayed);
        }
        if seq > self.saved.seen.get(from).copied().unwrap_or(0) {
            return Ok(false);
        }
        if mode != Mode::Live && seq <= self.earlier.get(from).copied().unwrap_or(0) {
            return Ok(true);
        }
        Err(Refusal::Replayed)
    }

    fn open(&self, received: &Received) -> Result<Opened, Refusal> {
        let roster = self.shared.roster();
        let opened = team_envelope::open(&received.text, &self.shared.team, &self.shared.secrets.key, &roster)?;
        // Each member writes only their own place; an envelope found in someone else's was put there by another.
        if opened.from != received.place {
            return Err(Refusal::WrongPlace);
        }
        Ok(opened)
    }

    /// Takes in a batch of envelopes.
    fn take(&mut self, received: Vec<Received>, mode: Mode) -> Vec<Event> {
        let dropped = self.dropped;
        let mut events = Vec::new();
        let me = self.shared.me.clone();
        let mut opened = Vec::new();
        let mut waiting = Vec::new();
        for r in received {
            match self.open(&r) {
                Ok(o) => opened.push((o, r)),
                // Perhaps a newcomer's, whose join is in this same batch.
                Err(Refusal::NotMember) => waiting.push(r),
                Err(why) => self.refuse(why, mode),
            }
        }
        // My own envelopes come back from the remote after each push; they're mine, not replays.
        opened.retain(|(o, _)| !(o.from == me && self.taken.contains(&(me.clone(), o.seq))));

        // Joins first, oldest first, in rounds: one may rest on another (invited by someone who has just joined).
        let (mut joins, mut acts): (Vec<_>, Vec<_>) = opened.into_iter().partition(|(o, _)| matches!(o.body, Body::Join(_)));
        joins.sort_by(|(a, _), (b, _)| (a.time, &a.from).cmp(&(b.time, &b.from)));
        loop {
            let before = joins.len();
            let mut later = Vec::new();
            for (o, r) in joins {
                match self.take_join(&o, &r, mode) {
                    Ok(event) => events.extend(event),
                    Err(Refusal::Join(Refused::BadTicket)) => later.push((o, r)),
                    Err(why) => self.refuse(why, mode),
                }
            }
            joins = later;
            if joins.is_empty() || joins.len() == before {
                break;
            }
        }
        for _ in joins {
            self.refuse(Refusal::Join(Refused::BadTicket), mode);
        }
        for r in waiting {
            match self.open(&r) {
                Ok(o) => acts.push((o, r)),
                Err(why) => self.refuse(why, mode),
            }
        }

        acts.sort_by(|(a, _), (b, _)| (&a.from, a.seq).cmp(&(&b.from, b.seq)));
        for (o, r) in acts {
            match self.take_act(o, &r, mode) {
                Ok(event) => events.extend(event),
                Err(why) => self.refuse(why, mode),
            }
        }
        events.append(&mut self.notes);
        events.extend(self.persist());
        if self.dropped != dropped {
            events.push(Event::Dropped(self.dropped));
        }
        events
    }

    fn take_join(&mut self, o: &Opened, r: &Received, mode: Mode) -> Result<Option<Event>, Refusal> {
        let Body::Join(entry) = &o.body else { return Err(Refusal::Malformed) };
        self.fresh(&o.from, o.seq, mode)?;
        let me = self.shared.me.clone();
        let admitted = {
            let mut roster = self.shared.roster();
            let already = roster.get(&entry.id).is_some();
            match roster.admit(entry.clone()) {
                Ok(()) => Ok(!already),
                Err(Refused::TokenUsed) => {
                    // If I came in with that same invite, and they used it first, the others will have taken them.
                    if let Some(mine) = roster.get(&me)
                        && mine.token == entry.token
                        && (o.time, &entry.id) < (self.join.as_ref().map_or(u64::MAX, |j| j.time), &me)
                    {
                        self.notes.push(Event::Problem(tr("Someone else joined with the invite you used before you did, so the others won't hear from you. Leave the team, and join again with a new invite.").to_string()));
                    }
                    Err(Refusal::Join(Refused::TokenUsed))
                }
                Err(why) => Err(Refusal::Join(why)),
            }
        }?;
        self.mark(&o.from, o.seq);
        if o.from == me && self.join.is_none() {
            self.join = Some(Posted { seq: o.seq, time: o.time, text: String::from_utf8_lossy(&r.text).into_owned() });
        }
        Ok(admitted.then(|| Event::Member(entry.member())))
    }

    fn take_act(&mut self, o: Opened, r: &Received, mode: Mode) -> Result<Vec<Event>, Refusal> {
        let Body::Act(action) = o.body else { return Err(Refusal::Malformed) };
        let history = self.fresh(&o.from, o.seq, mode)?;
        self.mark(&o.from, o.seq);
        let me = self.shared.me.clone();
        if o.from == me {
            if matches!(action, Action::Presence(_)) {
                // My own presence is shown as it is now, not as an earlier run left it.
                return Ok(Vec::new());
            }
            if mode == Mode::Start && !self.recent.iter().any(|p| p.seq == o.seq) {
                // What I sent in earlier runs goes on being published for as long as it's recent.
                self.recent.push(Posted { seq: o.seq, time: o.time, text: String::from_utf8_lossy(&r.text).into_owned() });
                self.recent.sort_by_key(|p| p.seq);
            }
        }
        let mut events = Vec::new();
        let (action, saved) = match action {
            Action::Send { to, kind, name, path, bytes } => {
                let for_me = o.from != me && to.as_ref().is_none_or(|to| *to == me);
                let saved = if for_me { self.save_parcel(&o.from, &name, &bytes, history, &mut events) } else { None };
                (Action::Send { to, kind, name, path, bytes: Vec::new() }, saved)
            }
            other => (other, None),
        };
        events.push(Event::Arrived { from: o.from, seq: o.seq, time: o.time, action, saved });
        Ok(events)
    }

    /// Puts a parcel in the inbox (or, for history, finds where it was put).
    fn save_parcel(&self, from: &str, name: &str, bytes: &[u8], history: bool, events: &mut Vec<Event>) -> Option<PathBuf> {
        let inbox = self.home.inbox(&self.shared.team);
        let sender = self.shared.roster().get(from).map_or_else(|| from.to_string(), |e| e.name.clone());
        if history {
            return team_store::find_parcel(&inbox, &sender, name, bytes);
        }
        match team_store::save_parcel(&inbox, &sender, name, bytes) {
            Ok(path) => Some(path),
            Err(why) => {
                events.push(Event::Problem(tf!("\u{201C}{name}\u{201D} from {sender} couldn't be saved: {why}")));
                None
            }
        }
    }
}

/// Applies something that arrived (or that I did) to the state, giving it the id it keeps everywhere: sender and
/// sequence number.
pub fn apply_numbered(state: &mut TeamState, from: &str, seq: u64, time: u64, action: Action, saved: Option<PathBuf>) {
    let when = at_ms(time).min(SystemTime::now());
    let counts = (state.messages.len(), state.parcels.len(), state.tasks.len());
    apply(state, from, action, when);
    let id = format!("{from}-{seq}");
    if state.messages.len() > counts.0
        && let Some(message) = state.messages.last_mut()
    {
        message.id = id.clone();
    }
    if state.parcels.len() > counts.1
        && let Some(parcel) = state.parcels.last_mut()
    {
        parcel.id = id.clone();
        parcel.saved = saved;
    }
    if state.tasks.len() > counts.2
        && let Some(task) = state.tasks.last_mut()
    {
        task.id = id;
    }
}

/// Shows as offline those not heard from for a while. True if anyone changed.
fn mark_offline(state: &mut TeamState, after: Duration, now: SystemTime) -> bool {
    let mut changed = false;
    let me = state.me.clone();
    for (id, presence) in state.presence.iter_mut() {
        let quiet = presence.last_seen.is_none_or(|seen| now.duration_since(seen).unwrap_or(Duration::ZERO) > after);
        if *id != me && presence.online && quiet {
            presence.online = false;
            changed = true;
        }
    }
    changed
}

enum Command {
    Post { seq: u64, time: u64, action: Action },
    Poll,
    SetPoll(Duration),
    Stop,
}

/// Messages and what goes with them are pushed at once; the rest waits a moment, for company.
fn urgent(action: &Action) -> bool {
    matches!(action, Action::Message { .. } | Action::Task { .. } | Action::Send { .. } | Action::Memory { .. })
}

/// The engine's thread: takes commands, pushes when due, fetches every so often.
struct Runner {
    engine: Engine,
    timing: Timing,
    commands: Receiver<Command>,
    events: Sender<Event>,
    push_at: Option<Instant>,
    next_poll: Instant,
    next_beat: Instant,
    stopping: bool,
}

impl Runner {
    fn send(&self, events: Vec<Event>) {
        for event in events {
            let _ = self.events.send(event);
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Post { seq, time, action } => {
                let wait = if urgent(&action) { Duration::ZERO } else { self.timing.debounce };
                if matches!(action, Action::Presence(_)) {
                    self.next_beat = Instant::now() + self.timing.heartbeat;
                }
                let events = self.engine.post(seq, time, action);
                self.send(events);
                let at = Instant::now() + wait;
                self.push_at = Some(self.push_at.map_or(at, |p| p.min(at)));
            }
            Command::Poll => self.next_poll = Instant::now(),
            Command::SetPoll(every) => {
                self.timing.poll = every;
                self.next_poll = self.next_poll.min(Instant::now() + every);
            }
            Command::Stop => self.stopping = true,
        }
    }

    /// Takes every command already queued, so a burst goes out in one push.
    fn drain(&mut self) {
        loop {
            match self.commands.try_recv() {
                Ok(command) => self.obey(command),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.stopping = true;
                    break;
                }
            }
        }
    }

    /// Does something that takes a sequence number of its own, after everything the window has numbered already.
    fn in_order(&mut self, what: impl FnOnce(&mut Engine) -> Vec<Event>) {
        let shared = self.engine.shared().clone();
        let _order = shared.order.lock().unwrap_or_else(|e| e.into_inner());
        self.drain();
        let events = what(&mut self.engine);
        self.send(events);
    }

    fn run(mut self, join: Option<Entry>, done: Sender<()>) {
        self.in_order(|engine| engine.begin(join));
        let mut caught_up = false;
        while !self.stopping {
            let wake = self.push_at.map_or(self.next_poll, |at| at.min(self.next_poll)).min(self.next_beat);
            match self.commands.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(command) => {
                    self.obey(command);
                    self.drain();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.stopping = true,
            }
            if self.stopping {
                break;
            }
            let now = Instant::now();
            if self.next_beat <= now {
                self.in_order(Engine::heartbeat);
                self.next_beat = now + self.timing.heartbeat;
                self.push_at = Some(now);
            }
            if self.push_at.is_some_and(|at| at <= now) {
                self.push_at = None;
                let events = self.engine.publish();
                self.send(events);
            }
            if self.next_poll <= now {
                let events = self.engine.poll();
                self.send(events);
                if !caught_up {
                    caught_up = true;
                    self.send(vec![Event::CaughtUp]);
                }
                self.next_poll = Instant::now() + self.timing.poll;
            }
        }
        // Whatever was queued before stopping goes out with my goodbye.
        self.in_order(Engine::going);
        let _ = done.send(());
    }
}

/// The engine as the window holds it.
pub struct Handle {
    shared: Arc<Shared>,
    home: Home,
    copy: RepoCopy,
    commands: Sender<Command>,
    events: Receiver<Event>,
    done: Receiver<()>,
    thread: Option<JoinHandle<()>>,
    offline_after: Duration,
    checked: Instant,
}

impl Handle {
    pub fn invite(&self, for_name: &str) -> Result<String, String> {
        self.shared.invite(for_name)
    }

    pub fn act(&mut self, state: &mut TeamState, action: Action) {
        let me = self.shared.me.clone();
        match action {
            Action::AcceptAgentTasks(on) => {
                // A choice of mine, kept with this copy: nobody else needs it.
                apply(state, &me, Action::AcceptAgentTasks(on), SystemTime::now());
                self.copy.accept_agent_tasks = on;
                if let Err(why) = team_store::put_copy(&self.home, &self.copy) {
                    state.problem = Some(why);
                }
            }
            Action::Send { name, bytes, .. } if parcel_refusal(&name, bytes.len()).is_some() => state.problem = parcel_refusal(&name, bytes.len()),
            action => {
                let _order = self.shared.order.lock().unwrap_or_else(|e| e.into_inner());
                let seq = self.shared.next_seq();
                let time = now_ms();
                let shown = match &action {
                    Action::Send { to, kind, name, path, .. } => Action::Send { to: to.clone(), kind: *kind, name: name.clone(), path: path.clone(), bytes: Vec::new() },
                    other => other.clone(),
                };
                apply_numbered(state, &me, seq, time, shown, None);
                let _ = self.commands.send(Command::Post { seq, time, action });
            }
        }
    }

    pub fn tick(&mut self, state: &mut TeamState) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            changed = true;
            match event {
                Event::Arrived { from, seq, time, action, saved } => apply_numbered(state, &from, seq, time, action, saved),
                Event::Member(member) => {
                    state.presence.entry(member.id.clone()).or_default();
                    state.members.insert(member.id.clone(), member);
                }
                Event::Link(LinkKind::Git, link) => state.links.git = link,
                Event::Link(LinkKind::Relay, link) => state.links.relay = link,
                Event::Link(LinkKind::Direct, link) => state.links.direct = link,
                Event::Dropped(count) => state.dropped = count,
                Event::Problem(problem) => state.problem = Some(problem),
                Event::CaughtUp => state.caught_up = true,
            }
        }
        if self.checked.elapsed() >= Duration::from_secs(1) {
            self.checked = Instant::now();
            changed |= mark_offline(state, self.offline_after, SystemTime::now());
        }
        changed
    }

    pub fn set_poll_seconds(&mut self, seconds: u32) {
        let seconds = seconds.clamp(*POLL_RANGE.start(), *POLL_RANGE.end());
        self.copy.poll_seconds = seconds;
        let _ = team_store::put_copy(&self.home, &self.copy);
        let _ = self.commands.send(Command::SetPoll(Duration::from_secs(u64::from(seconds))));
    }

    pub fn poll_seconds(&self) -> u32 {
        self.copy.poll_seconds
    }

    pub fn poll_now(&mut self) {
        let _ = self.commands.send(Command::Poll);
    }

    /// Asks the thread to stop, and waits for it up to `wait` (it says I've gone first, which takes a push).
    pub fn stop(&mut self, wait: Duration) {
        if self.thread.is_none() {
            return;
        }
        let _ = self.commands.send(Command::Stop);
        if self.done.recv_timeout(wait).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
        self.thread = None;
    }

    /// Takes this copy out of the team on this computer: its line in `teams.json`, its saved state and its keys go;
    /// the inbox stays. The others still list me until phase 2 tells them.
    pub fn leave(&mut self) -> Result<(), String> {
        self.stop(Duration::from_secs(3));
        team_store::remove_copy(&self.home, &self.copy.repo)?;
        TeamSecrets::forget(&*self.home.secrets, &self.shared.team);
        let _ = std::fs::remove_file(self.home.team_folder(&self.shared.team).join("state.json"));
        Ok(())
    }
}

/// The remote a team shares through, in this copy: the one at `wanted` when joining, otherwise `origin` (or the only
/// one). Gives its name and address.
fn shared_remote(repo: &Path, wanted: Option<&str>) -> Result<(String, String), String> {
    if git::run(repo, &["rev-parse", "--git-dir"]).is_err() {
        return Err(tr("This folder isn't a Git repository. A team shares its news through the repository's remote.").to_string());
    }
    let names: Vec<String> = git::run(repo, &["remote"])?.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    if names.is_empty() {
        return Err(tr("This repository has no remote. A team needs one that everyone can push to, such as one on GitHub.").to_string());
    }
    let url_of = |name: &str| git::run(repo, &["remote", "get-url", name]).map(|url| url.trim().to_string());
    match wanted {
        Some(wanted) => names
            .iter()
            .find_map(|name| url_of(name).ok().filter(|url| same_repository(url, wanted)).map(|url| (name.clone(), url)))
            .ok_or_else(|| tf!("None of this copy's remotes is the team's repository, {wanted}. Add it as a remote, then join again.")),
        None => {
            let name = names.iter().find(|n| *n == "origin").unwrap_or(&names[0]).clone();
            let url = url_of(&name)?;
            Ok((name, url))
        }
    }
}

/// A name as typed, trimmed and not too long; `empty` says what's wrong when there's none.
fn checked_name(name: &str, empty: String) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() { Err(empty) } else { Ok(name.chars().take(80).collect()) }
}

/// The copy's folder as an absolute path, for `teams.json` and for running git in. (Not `canonicalize`, whose `\\?\`
/// form on Windows isn't a folder every program can start in.)
fn absolute(repo: &Path) -> PathBuf {
    std::path::absolute(repo).unwrap_or_else(|_| repo.to_path_buf())
}

/// A copy's team, ready for its engine: what `teams.json`, the saved state and the secret store hold, and my join
/// if I've only just made it.
pub struct Prepared {
    pub copy: RepoCopy,
    pub saved: Saved,
    secrets: TeamSecrets,
    pub join: Option<Entry>,
}

impl Engine {
    /// The engine for a prepared copy, with its Git link.
    pub fn of(home: &Home, prepared: Prepared) -> Result<(Engine, RepoCopy, Option<Entry>), String> {
        let Prepared { copy, saved, secrets, join } = prepared;
        let roster = Roster::checked(&saved.team, saved.roster.clone());
        if roster.get(&saved.me).is_none() || secrets.identity.id() != saved.me {
            return Err(tr("This copy's place in the team couldn't be checked. Leave the team, and join again with a new invite.").to_string());
        }
        let first_seq = saved.seq.max(saved.seen.get(&saved.me).copied().unwrap_or(0));
        let shared = Arc::new(Shared {
            team: saved.team.clone(),
            name: saved.name.clone(),
            me: saved.me.clone(),
            remote_url: saved.remote_url.clone(),
            secrets,
            roster: Mutex::new(roster),
            seq: AtomicU64::new(first_seq),
            order: Mutex::new(()),
        });
        let link = GitLink::new(&copy.repo, &copy.remote, &saved.team, &saved.me, saved.branch);
        Ok((Engine::new(home.clone(), shared, saved, vec![Box::new(link)]), copy, join))
    }
}

/// Starts the engine for a prepared copy on its own thread, and gives the window's team.
fn start(home: &Home, prepared: Prepared, timing: Option<Timing>) -> Result<Team, String> {
    let (engine, copy, join) = Engine::of(home, prepared)?;
    let timing = timing.unwrap_or_else(|| Timing::every(copy.poll_seconds));
    let shared = engine.shared().clone();
    let mut state = TeamState { name: shared.name.clone(), me: shared.me.clone(), accept_agent_tasks: copy.accept_agent_tasks, ..TeamState::default() };
    for entry in shared.roster().entries() {
        state.members.insert(entry.id.clone(), entry.member());
        state.presence.insert(entry.id.clone(), Presence::default());
    }
    state.presence.insert(shared.me.clone(), Presence { online: true, last_seen: Some(SystemTime::now()), ..Presence::default() });
    state.links.git = LinkState::Connecting;

    let (commands, command_rx) = mpsc::channel();
    let (event_tx, events) = mpsc::channel();
    let (done_tx, done) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("limoniter-team".into())
        .spawn(move || {
            let now = Instant::now();
            let runner = Runner { engine, timing, commands: command_rx, events: event_tx, push_at: Some(now), next_poll: now, next_beat: now + timing.heartbeat, stopping: false };
            runner.run(join, done_tx);
        })
        .map_err(|e| tf!("The team's engine couldn't be started: {e}"))?;
    let handle = Handle { shared, home: home.clone(), copy, commands, events, done, thread: Some(thread), offline_after: timing.offline_after, checked: Instant::now() };
    Ok(Team::with_engine(state, handle))
}

/// The team this copy is in, if any, ready to start.
pub fn prepare_open(home: &Home, repo: &Path) -> Result<Option<Prepared>, String> {
    let Some(copy) = team_store::copy_of(home, repo) else { return Ok(None) };
    let saved = team_store::load_saved(home, &copy.team).ok_or_else(|| tr("This copy's team details are missing from Limoniter's data folder. Leave the team, and join again with a new invite.").to_string())?;
    let secrets = TeamSecrets::load(&*home.secrets, &copy.team)?;
    Ok(Some(Prepared { copy, saved, secrets, join: None }))
}

/// Makes a team with me in it, for this copy: my keys and the team's go into the secret store, the rest beside the
/// settings.
pub fn prepare_create(home: &Home, repo: &Path, team_name: &str, me: NewMember) -> Result<Prepared, String> {
    let team_name = checked_name(team_name, tr("A team needs a name.").to_string())?;
    let me = NewMember { name: checked_name(&me.name, tr("Say what the others should call you.").to_string())?, ..me };
    if team_store::copy_of(home, repo).is_some() {
        return Err(tr("This copy of the repository is in a team already.").to_string());
    }
    let (remote, url) = shared_remote(repo, None)?;
    let team = hex(&random(8)?);
    let secrets = TeamSecrets { identity: Identity::generate()?, key: ContentKey::generate()? };
    secrets.save(&*home.secrets, &team)?;
    let roster = Roster::founded(&team, Entry::signed(&team, &secrets.identity, &me, None));
    let saved = Saved { team: team.clone(), name: team_name, me: secrets.identity.id(), remote_url: without_password(&url), roster: roster.list(), ..Saved::default() };
    team_store::save_saved(home, &saved)?;
    let copy = RepoCopy { repo: absolute(repo), team, remote, poll_seconds: team_store::DEFAULT_POLL, accept_agent_tasks: false };
    team_store::put_copy(home, &copy)?;
    Ok(Prepared { copy, saved, secrets, join: None })
}

/// Joins the team an invite is for, from this copy: makes my keys, takes the roster, and has my join ready to send.
pub fn prepare_join(home: &Home, repo: &Path, code: &str, me: NewMember) -> Result<Prepared, String> {
    let invite = team_invite::read(code)?;
    let me = NewMember { name: checked_name(&me.name, tr("Say what the others should call you.").to_string())?, ..me };
    if team_store::copy_of(home, repo).is_some() {
        return Err(tr("This copy of the repository is in a team already.").to_string());
    }
    if team_store::copies(home).iter().any(|c| c.team == invite.team) {
        return Err(tr("This computer is in that team already, through another copy of the repository.").to_string());
    }
    let (remote, _) = shared_remote(repo, Some(&invite.remote))?;
    let secrets = TeamSecrets { identity: Identity::generate()?, key: invite.key };
    let entry = Entry::signed(&invite.team, &secrets.identity, &me, Some((&invite.inviter, &invite.token, &invite.ticket)));
    let mut roster = invite.roster;
    roster.admit(entry.clone()).map_err(|_| tr("That invite doesn't check out: it may have been changed. Ask for a new one.").to_string())?;
    secrets.save(&*home.secrets, &invite.team)?;
    let saved = Saved { team: invite.team.clone(), name: invite.name, me: entry.id.clone(), remote_url: invite.remote, roster: roster.list(), ..Saved::default() };
    team_store::save_saved(home, &saved)?;
    let copy = RepoCopy { repo: absolute(repo), team: invite.team, remote, poll_seconds: team_store::DEFAULT_POLL, accept_agent_tasks: false };
    team_store::put_copy(home, &copy)?;
    Ok(Prepared { copy, saved, secrets, join: Some(entry) })
}

/// The team this copy is in, if any, with its engine started.
pub fn open(home: &Home, repo: &Path, timing: Option<Timing>) -> Result<Option<Team>, String> {
    prepare_open(home, repo)?.map(|prepared| start(home, prepared, timing)).transpose()
}

/// Makes a team with me in it, for this copy, starts it, and gives an invite for the next person.
pub fn create(home: &Home, repo: &Path, team_name: &str, me: NewMember, timing: Option<Timing>) -> Result<(Team, String), String> {
    let mut made = start(home, prepare_create(home, repo, team_name, me)?, timing)?;
    let code = made.invite("")?;
    Ok((made, code))
}

/// Joins the team an invite is for, from this copy, and starts it.
pub fn join(home: &Home, repo: &Path, code: &str, me: NewMember, timing: Option<Timing>) -> Result<Team, String> {
    start(home, prepare_join(home, repo, code, me)?, timing)
}

#[cfg(test)]
#[path = "team_engine_tests.rs"]
mod tests;
