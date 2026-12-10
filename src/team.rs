//! Teams: people working on the same repository from different places, each with their own copy, and their AI
//! sessions, kept aware of each other. This module is the contract between the two halves:
//!
//! - **the engine** (`team_*.rs`): identities, the team's key, invites, envelopes signed and encrypted, carried by Git
//!   (each member's own hidden ref) and later by a relay or peer to peer, on a thread of its own;
//! - **the window** (`team_host.rs` and friends): the Team panel, flags in the Explorer and on tabs, messages, files
//!   sent, the Memory panel, and the team tools agents call.
//!
//! The window only ever reads [`TeamState`] and sends [`Action`]s; the engine turns actions into envelopes and what
//! arrives into changes of the state. [`Team::loopback`] is a team with no network at all, for tests and screenshots:
//! what's sent comes straight back as if the others had seen it. See `wt/DESIGN-team.md` for the whole design.
//!
//! Nothing here holds a key or talks to the network; the engine does, and it never gives the team's key to a server.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// A member: who they are to the others. The id is their public key's fingerprint, so it can't be taken over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// A colour for their flags and messages, as 0xRRGGBB, chosen when they join.
    pub colour: u32,
    /// Their time zone's offset from UTC in minutes, for "it's 18:40 for Pavel".
    pub utc_offset: i32,
}

/// What a member is doing, as their Limoniter last said.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Presence {
    pub online: bool,
    pub status: Status,
    /// The branch they're on, and how far ahead and behind its upstream.
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// The file in front, repository-relative, only if they chose to share it.
    pub file: Option<String>,
    pub last_seen: Option<SystemTime>,
    /// Whether they let the others' agents give their agents tasks. Carried in presence, which the engine repeats,
    /// so someone who joins later learns it too.
    #[serde(default)]
    pub accepts_agent_tasks: bool,
    /// Their iroh endpoint id, for direct links, when they use the team's relay. Filled in by the engine: the
    /// window leaves it empty.
    #[serde(default)]
    pub direct: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Working,
    Focused,
    Away,
}

/// A file someone has said they're working on. Never a lock: it's there so the others know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flag {
    /// Repository-relative, with forward slashes.
    pub path: String,
    pub by: String,
    pub note: String,
    pub since: SystemTime,
    pub until: Option<SystemTime>,
    /// Made by Limoniter from uncommitted changes rather than by the person.
    pub automatic: bool,
}

/// Lines someone has changed and not yet pushed, for overlap warnings. Only the ranges travel, never the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    pub by: String,
    /// 1-based, inclusive, in the file as it is at their `base` commit.
    pub lines: Vec<(u32, u32)>,
    pub base: String,
}

/// A place in the code a message can point at: opens in the reader's copy, with a compare if theirs differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLink {
    pub path: String,
    pub lines: Option<(u32, u32)>,
    pub commit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub from: String,
    /// None for the whole team.
    pub to: Option<String>,
    pub text: String,
    pub links: Vec<CodeLink>,
    pub sent: SystemTime,
    /// Written by an agent (its session's name), not typed by the person. Shown as such, and never taken as an order
    /// unless the receiver allowed the other side's agents to give tasks.
    pub agent: Option<String>,
}

/// Something sent to someone: a file, a selection, or uncommitted changes as a patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel {
    pub id: String,
    pub from: String,
    pub to: Option<String>,
    pub kind: ParcelKind,
    /// The name it was sent under, and the repository-relative path it came from, if any (for comparing with ours).
    pub name: String,
    pub path: Option<String>,
    pub sent: SystemTime,
    /// Where the engine put it on this computer once it arrived.
    pub saved: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParcelKind {
    File,
    Selection,
    Patch,
    Bundle,
}

/// A task given to someone or to someone's agent, which goes on the receiver's task board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenTask {
    pub id: String,
    pub from: String,
    pub to: String,
    pub title: String,
    pub details: String,
    pub by_agent: Option<String>,
}

/// A shared memory entry arriving before its commit does (the file itself lives in `.limoniter/memory/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryNews {
    pub file: String,
    pub by: String,
    pub text: String,
}

/// How each way of reaching the others is doing, for the panel's footer.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Links {
    pub git: LinkState,
    pub relay: LinkState,
    pub direct: LinkState,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum LinkState {
    #[default]
    Off,
    Connecting,
    Up { last: Option<SystemTime> },
    /// Working, but through a branch (`limoniter-team/<team>/<member>`), because the host refused Limoniter's hidden
    /// refs.
    Branch { last: Option<SystemTime> },
    Failing(String),
}

impl LinkState {
    pub fn is_up(&self) -> bool {
        matches!(self, LinkState::Up { .. } | LinkState::Branch { .. })
    }

    /// The state in a few words, for the panel.
    pub fn words(&self) -> String {
        match self {
            LinkState::Off => crate::i18n::tr("Off").to_string(),
            LinkState::Connecting => crate::i18n::tr("Connecting\u{2026}").to_string(),
            LinkState::Up { .. } => crate::i18n::tr("Working").to_string(),
            LinkState::Branch { .. } => crate::i18n::tr("Working, through a branch: the host refuses Limoniter's hidden refs").to_string(),
            LinkState::Failing(why) => crate::i18n::tf!("Not working: {why}"),
        }
    }
}

/// Everything the window shows. The engine keeps it up to date; the window only reads it.
#[derive(Clone, Debug, Default)]
pub struct TeamState {
    pub name: String,
    pub me: String,
    pub members: BTreeMap<String, Member>,
    pub presence: BTreeMap<String, Presence>,
    pub flags: Vec<Flag>,
    pub changed: Vec<Changed>,
    pub messages: Vec<Message>,
    pub parcels: Vec<Parcel>,
    pub tasks: Vec<GivenTask>,
    pub memory: Vec<MemoryNews>,
    pub links: Links,
    /// Whether the others' agents may give this person's agents tasks (asked when joining; changeable).
    pub accept_agent_tasks: bool,
    /// Envelopes refused (tampered, replayed, from outside the team, or a used invite), dropped silently and counted.
    pub dropped: u32,
    /// Something the person should know about the team, such as a parcel too big to send.
    pub problem: Option<String>,
    /// Whether what had arrived before this run is in, so what arrives from now on is news (for notifications).
    pub caught_up: bool,
}

impl TeamState {
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.get(id)
    }

    /// Whether a member lets the others' agents give their agents tasks: mine from my own switch, theirs from what
    /// their presence last said.
    pub fn accepts_agent_tasks(&self, id: &str) -> bool {
        if id == self.me { self.accept_agent_tasks } else { self.presence.get(id).is_some_and(|p| p.accepts_agent_tasks) }
    }

    /// Flags on a file by anyone but me, newest first.
    pub fn flags_on(&self, path: &str) -> Vec<&Flag> {
        let mut found: Vec<&Flag> = self.flags.iter().filter(|f| f.path == path && f.by != self.me).collect();
        found.sort_by_key(|f| std::cmp::Reverse(f.since));
        found
    }

    /// The others' changed ranges in a file that overlap mine: (who, their range, my range).
    pub fn overlaps(&self, path: &str) -> Vec<(String, (u32, u32), (u32, u32))> {
        let mine: Vec<(u32, u32)> = self.changed.iter().filter(|c| c.by == self.me && c.path == path).flat_map(|c| c.lines.iter().copied()).collect();
        let mut found = Vec::new();
        for theirs in self.changed.iter().filter(|c| c.by != self.me && c.path == path) {
            for &a in &theirs.lines {
                for &b in &mine {
                    if a.0 <= b.1 && b.0 <= a.1 {
                        found.push((theirs.by.clone(), a, b));
                    }
                }
            }
        }
        found
    }
}

/// What the window asks of the engine. Sending never waits: the engine queues it and the state shows when it's gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Presence(Presence),
    Flag { path: String, note: String, until: Option<SystemTime> },
    Unflag { path: String },
    /// My uncommitted changes, as line ranges, worked out by the window from Git (automatic flags and overlaps).
    Changed(Vec<Changed>),
    Message { to: Option<String>, text: String, links: Vec<CodeLink>, agent: Option<String> },
    /// A file's bytes (or a selection's text, or a patch) to send. Large ones are refused by Git and wait for a relay.
    Send {
        to: Option<String>,
        kind: ParcelKind,
        name: String,
        path: Option<String>,
        #[serde(with = "crate::team_envelope::base64_bytes")]
        bytes: Vec<u8>,
    },
    Task { to: String, title: String, details: String, by_agent: Option<String> },
    /// A shared memory file written or changed here, sent at once so the others have it before the commit.
    Memory { file: String, text: String },
    AcceptAgentTasks(bool),
}

/// Who I am, when making or joining a team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMember {
    pub name: String,
    pub colour: u32,
    pub utc_offset: i32,
}

/// The engine as the window holds it. `Team::open` and friends belong to the engine (`team_engine.rs`); `loopback`
/// is complete here, so the window can be built and tested without a network.
pub struct Team {
    pub state: TeamState,
    kind: Kind,
}

enum Kind {
    Loopback { sent: Vec<Action>, relay: Option<String> },
    /// The engine's own handle: its thread, its channels, and the keys invites are made with.
    Engine(Box<crate::team_engine::Handle>),
}

impl Team {
    /// The team this repository's copy belongs to, if it has joined one, with its engine started.
    pub fn open(repo: &std::path::Path) -> Option<Team> {
        Team::open_or_why(repo).ok().flatten()
    }

    /// The same, saying why a copy that is in a team couldn't be opened (its keys gone from the secret store, say).
    pub fn open_or_why(repo: &std::path::Path) -> Result<Option<Team>, String> {
        let Some(home) = crate::team_store::Home::system() else { return Ok(None) };
        crate::team_engine::open(&home, repo, None)
    }

    /// Makes a team for this repository with me as its first member, and an invite code for the next. The code is a
    /// secret: whoever has it can join.
    pub fn create(repo: &std::path::Path, team_name: &str, me: NewMember) -> Result<(Team, String), String> {
        crate::team_engine::create(&crate::team_engine::system_home()?, repo, team_name, me, None)
    }

    /// Joins the team an invite code is for, from this repository's copy.
    pub fn join(repo: &std::path::Path, code: &str, me: NewMember) -> Result<Team, String> {
        crate::team_engine::join(&crate::team_engine::system_home()?, repo, code, me, None)
    }

    /// An invite code for one more person, to be sent to them privately.
    pub fn invite(&mut self, for_name: &str) -> Result<String, String> {
        match &self.kind {
            Kind::Loopback { .. } => Ok(format!("limoniter-team:loopback-{for_name}")),
            Kind::Engine(handle) => handle.invite(for_name),
        }
    }

    /// The engine's team, as `team_engine` starts it.
    pub(crate) fn with_engine(state: TeamState, handle: crate::team_engine::Handle) -> Team {
        Team { state, kind: Kind::Engine(Box::new(handle)) }
    }

    /// How often to look for news from the others, in seconds (15 to 300; 30 at first). Kept for this copy.
    pub fn set_poll_seconds(&mut self, seconds: u32) {
        if let Kind::Engine(handle) = &mut self.kind {
            handle.set_poll_seconds(seconds);
        }
    }

    pub fn poll_seconds(&self) -> u32 {
        match &self.kind {
            Kind::Engine(handle) => handle.poll_seconds(),
            Kind::Loopback { .. } => crate::team_store::DEFAULT_POLL,
        }
    }

    /// Takes this copy out of the team on this computer: its keys, its saved state and its line in `teams.json` go
    /// (the inbox stays).
    pub fn leave(mut self) -> Result<(), String> {
        match &mut self.kind {
            Kind::Engine(handle) => handle.leave(),
            Kind::Loopback { .. } => Ok(()),
        }
    }

    /// Looks for news now rather than at the next poll.
    pub fn poll_now(&mut self) {
        if let Kind::Engine(handle) = &mut self.kind {
            handle.poll_now();
        }
    }

    /// Tries one way of reaching the others again now: Git fetches, the relay asks at once, direct links dial again.
    pub fn check_now(&mut self, kind: crate::team_link::LinkKind) {
        if let Kind::Engine(handle) = &mut self.kind {
            handle.check_now(kind);
        }
    }

    /// Uses my pass for the team's relay from now on (kept in the system's secret store), or, given None, stops
    /// using the relay. The relay link and direct links start (or stop) at once; Git carries on regardless.
    pub fn use_relay(&mut self, pass: Option<&str>) -> Result<(), String> {
        let pass = pass.map(crate::team_relay::RelayPass::parse).transpose()?;
        match &mut self.kind {
            Kind::Engine(handle) => handle.use_relay(pass),
            Kind::Loopback { relay, .. } => {
                let up = if pass.is_some() { LinkState::Up { last: None } } else { LinkState::Off };
                self.state.links.relay = up.clone();
                self.state.links.direct = up;
                *relay = pass.map(|p| p.address.shown());
            }
        }
        Ok(())
    }

    /// Whether I have a pass for the team's relay.
    pub fn relay_in_use(&self) -> bool {
        match &self.kind {
            Kind::Engine(handle) => handle.relay_on(),
            Kind::Loopback { relay, .. } => relay.is_some(),
        }
    }

    /// The team's relay, as "host:port", if the team has one (from my pass, or from the invite I joined with).
    pub fn relay_address(&self) -> Option<String> {
        match &self.kind {
            Kind::Engine(handle) => handle.relay_address(),
            Kind::Loopback { relay, .. } => relay.clone(),
        }
    }

    /// A team with no network: I'm `me`, the others are listed, and everything I send is applied as if delivered.
    pub fn loopback(name: &str, me: Member, others: Vec<Member>) -> Team {
        let mut state = TeamState { name: name.to_string(), me: me.id.clone(), ..TeamState::default() };
        for member in std::iter::once(me).chain(others) {
            state.presence.insert(member.id.clone(), Presence { online: true, ..Presence::default() });
            state.members.insert(member.id.clone(), member);
        }
        state.links.git = LinkState::Up { last: None };
        Team { state, kind: Kind::Loopback { sent: Vec::new(), relay: None } }
    }

    /// Asks the engine to do something. It shows in the state at once, and goes to the others in the background.
    /// In a loopback team it's kept for tests too.
    pub fn act(&mut self, action: Action) {
        match &mut self.kind {
            Kind::Loopback { sent, .. } => {
                sent.push(action.clone());
                let me = self.state.me.clone();
                apply(&mut self.state, &me, action, SystemTime::now());
            }
            Kind::Engine(handle) => handle.act(&mut self.state, action),
        }
    }

    /// What a loopback team was asked to send, for tests.
    pub fn sent(&self) -> &[Action] {
        match &self.kind {
            Kind::Loopback { sent, .. } => sent,
            Kind::Engine(_) => &[],
        }
    }

    /// Plays something as if another member had done it (loopback only), for tests and screenshots.
    pub fn pretend(&mut self, from: &str, action: Action) {
        apply(&mut self.state, from, action, SystemTime::now());
    }

    /// Brings in what has arrived; true if anything changed. Called once a frame by the window.
    pub fn tick(&mut self) -> bool {
        match &mut self.kind {
            Kind::Loopback { .. } => false,
            Kind::Engine(handle) => handle.tick(&mut self.state),
        }
    }
}

impl Drop for Team {
    /// Stops the engine cleanly: it tells the others I've gone, if it can within a few seconds.
    fn drop(&mut self) {
        if let Kind::Engine(handle) = &mut self.kind {
            handle.stop(Duration::from_secs(3));
        }
    }
}

/// How an action by `from` changes the state, wherever it was done: the engine uses this for what arrives too.
pub fn apply(state: &mut TeamState, from: &str, action: Action, now: SystemTime) {
    let id = || format!("{from}-{}", now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or(Duration::ZERO).as_nanos());
    match action {
        Action::Presence(presence) => {
            state.presence.insert(from.to_string(), Presence { last_seen: Some(now), ..presence });
        }
        Action::Flag { path, note, until } => {
            state.flags.retain(|f| !(f.path == path && f.by == from && !f.automatic));
            state.flags.push(Flag { path, by: from.to_string(), note, since: now, until, automatic: false });
        }
        Action::Unflag { path } => state.flags.retain(|f| !(f.path == path && f.by == from && !f.automatic)),
        Action::Changed(changed) => {
            state.changed.retain(|c| c.by != from);
            state.flags.retain(|f| !(f.by == from && f.automatic));
            for c in &changed {
                state.flags.push(Flag { path: c.path.clone(), by: from.to_string(), note: String::new(), since: now, until: None, automatic: true });
            }
            state.changed.extend(changed.into_iter().map(|c| Changed { by: from.to_string(), ..c }));
        }
        Action::Message { to, text, links, agent } => state.messages.push(Message { id: id(), from: from.to_string(), to, text, links, sent: now, agent }),
        Action::Send { to, kind, name, path, .. } => state.parcels.push(Parcel { id: id(), from: from.to_string(), to, kind, name, path, sent: now, saved: None }),
        Action::Task { to, title, details, by_agent } => state.tasks.push(GivenTask { id: id(), from: from.to_string(), to, title, details, by_agent }),
        Action::Memory { file, text } => {
            state.memory.retain(|m| m.file != file);
            state.memory.push(MemoryNews { file, by: from.to_string(), text });
        }
        Action::AcceptAgentTasks(on) => {
            if from == state.me {
                state.accept_agent_tasks = on;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> Member {
        Member { id: id.into(), name: name.into(), colour: 0x3366cc, utc_offset: 0 }
    }

    fn pair() -> Team {
        Team::loopback("Limoniter", member("j", "Jolyon"), vec![member("p", "Pavel")])
    }

    #[test]
    fn flags_are_others_only_newest_first_and_replace_their_own() {
        let mut team = pair();
        team.act(Action::Flag { path: "src/app.rs".into(), note: "mine".into(), until: None });
        assert!(team.state.flags_on("src/app.rs").is_empty(), "my own flag isn't a warning to me");
        team.pretend("p", Action::Flag { path: "src/app.rs".into(), note: "refactoring".into(), until: None });
        team.pretend("p", Action::Flag { path: "src/app.rs".into(), note: "still refactoring".into(), until: None });
        let flags = team.state.flags_on("src/app.rs");
        assert_eq!(flags.len(), 1, "a second flag replaces the first");
        assert_eq!(flags[0].note, "still refactoring");
        team.pretend("p", Action::Unflag { path: "src/app.rs".into() });
        assert!(team.state.flags_on("src/app.rs").is_empty());
    }

    #[test]
    fn overlapping_changes_are_found_and_make_automatic_flags() {
        let mut team = pair();
        team.act(Action::Changed(vec![Changed { path: "src/app.rs".into(), by: String::new(), lines: vec![(4000, 4100)], base: "abc".into() }]));
        team.pretend("p", Action::Changed(vec![Changed { path: "src/app.rs".into(), by: String::new(), lines: vec![(10, 20), (4050, 4080)], base: "abc".into() }]));
        assert_eq!(team.state.overlaps("src/app.rs"), vec![("p".to_string(), (4050, 4080), (4000, 4100))]);
        assert!(team.state.flags_on("src/app.rs").iter().all(|f| f.automatic));
        // New changes replace the old, and their automatic flags with them.
        team.pretend("p", Action::Changed(Vec::new()));
        assert!(team.state.overlaps("src/app.rs").is_empty());
        assert!(team.state.flags_on("src/app.rs").is_empty());
    }

    #[test]
    fn a_loopback_team_keeps_what_was_sent() {
        let mut team = pair();
        team.act(Action::Message { to: Some("p".into()), text: "look at line 12".into(), links: vec![CodeLink { path: "src/a.rs".into(), lines: Some((12, 12)), commit: None }], agent: None });
        assert_eq!(team.sent().len(), 1);
        assert_eq!(team.state.messages[0].from, "j");
        team.act(Action::AcceptAgentTasks(true));
        assert!(team.state.accept_agent_tasks);
        team.pretend("p", Action::AcceptAgentTasks(false));
        assert!(team.state.accept_agent_tasks, "only I can change mine");
        assert!(team.state.accepts_agent_tasks("j"));
        assert!(!team.state.accepts_agent_tasks("p"), "nothing said yet");
        team.pretend("p", Action::Presence(Presence { online: true, accepts_agent_tasks: true, ..Presence::default() }));
        assert!(team.state.accepts_agent_tasks("p"), "theirs comes with their presence");
    }
}
