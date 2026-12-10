//! The ways envelopes travel between members, behind one trait: Git (`team_git`), the team's relay (`team_relay`) and
//! direct connections between members (`team_direct`). The engine sends each envelope on every link that's up, and
//! takes each once, whichever way it comes.

use crate::team::LinkState;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Git,
    Relay,
    Direct,
}

/// One envelope of mine, sealed, as the links carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posted {
    pub seq: u64,
    /// When it was sent, in milliseconds since 1970.
    pub time: u64,
    pub text: String,
}

/// Everything of mine a link may need. One that keeps a whole copy (Git's ref) rewrites it from this; one that sends
/// single envelopes (a relay) sends those it hasn't sent yet.
pub struct Outbox<'a> {
    /// My latest presence: only the latest is ever kept.
    pub presence: Option<&'a Posted>,
    /// How I joined, kept for as long as I'm in the team, so members who come later can check me.
    pub join: Option<&'a Posted>,
    /// Everything else from the last seven days (at most `RECENT_MAX`), oldest first.
    pub recent: &'a [Posted],
}

/// How many recent envelopes are kept, and for how long.
pub const RECENT_MAX: usize = 500;
pub const RECENT_DAYS: u64 = 7;

/// An envelope as it arrived, with whose place it was found in (for Git, the member its ref is named after). Each
/// envelope is given once per run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub place: String,
    pub text: Vec<u8>,
}

/// Called by a link, from any thread, when something has arrived or its state has changed, so the engine looks at
/// once rather than at its next poll.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A wake that does nothing, for an engine driven step by step (tests).
pub fn no_wake() -> Wake {
    Arc::new(|| {})
}

/// The largest parcel the relay and direct links carry (Git's is `team_git::PARCEL_LIMIT`).
pub const BIG_PARCEL: usize = 50 * 1024 * 1024;

pub trait Link: Send {
    fn kind(&self) -> LinkKind;
    /// Sends my envelopes where the others can have them.
    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String>;
    /// Fetches, and gives what's new from everyone.
    fn collect(&mut self) -> Result<Vec<Received>, String>;
    /// What's already on this computer from earlier runs, without the network: read once, at the start.
    fn local(&mut self) -> Vec<Received>;
    fn state(&self) -> LinkState;
    /// How the others reach me on this link, if they need telling (the direct link's endpoint id), for my presence.
    fn address(&self) -> Option<String> {
        None
    }
    /// The members to keep in touch with, online now: their id, and the address their own signed presence gave.
    fn peers(&mut self, _peers: &BTreeMap<String, String>) {}
    /// Tries again now, rather than after the wait that follows a failure.
    fn check_now(&mut self) {}
    /// Something the person should know about what the link did (a parcel too big for the relay), given once.
    fn take_problem(&mut self) -> Option<String> {
        None
    }
}
