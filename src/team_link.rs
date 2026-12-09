//! The ways envelopes travel between members, behind one trait, so that adding the relay and direct links (phase 2)
//! is new code rather than changed code. Today there's one: Git (`team_git`).

use crate::team::LinkState;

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

pub trait Link: Send {
    fn kind(&self) -> LinkKind;
    /// Sends my envelopes where the others can have them.
    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String>;
    /// Fetches, and gives what's new from everyone.
    fn collect(&mut self) -> Result<Vec<Received>, String>;
    /// What's already on this computer from earlier runs, without the network: read once, at the start.
    fn local(&mut self) -> Vec<Received>;
    fn state(&self) -> LinkState;
}
