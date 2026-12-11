//! The window's side of teams: people working on the same repository from different places, each in their own copy
//! (see `team.rs` and wt/DESIGN-team.md). This holds the team for the repository that's open (`self.team`), and
//! does what the window does with it:
//!
//! - Tools › Team: making a team, joining one with a code, inviting someone (the code is a secret), leaving;
//! - telling the others where I am (presence), and, if the setting is on, which lines I've changed and not yet
//!   committed (`team_changes.rs`), so overlaps show before anyone pushes;
//! - flags: flagging a file as being worked on, the others' flags beside names, and a notice when editing one;
//! - sending a file, a selection or my uncommitted changes, and opening what arrives (a compare, a patch to apply);
//! - tasks given to me, put on the task board (`agent_team.rs`) or kept for me to look at;
//! - the shared memory arriving (`team_memory.rs`), and the offer to point Claude Code and Codex at it;
//! - Tools › Team › Use a relay: my pass for the team's relay, tested and then used (the relay and direct links);
//! - a short "while you were away" summary when the person comes back after an hour (`team_digest.rs`).
//!
//! The Team panel is in `team_panel.rs`, the Memory panel in `team_memory_panel.rs`, the agents' tools in
//! `team_tools.rs`. Nothing here talks to the network: the engine behind `Team` does.

use super::*;
use crate::team::{Action, Changed, CodeLink, GivenTask, Member, NewMember, Parcel, ParcelKind, Presence, Status, Team};
use crate::team_changes::Hunk;
use crate::team_view::{self, View};
use sha2::Digest;
use std::collections::{BTreeMap, HashSet};
use std::time::{Instant, SystemTime};

/// How often my changed lines are looked at again, besides each save.
const CHANGES_EVERY: Duration = Duration::from_secs(60);
/// How long without the person touching the window before what arrived meanwhile is summed up when they're back.
pub(super) const AWAY_FOR: Duration = Duration::from_secs(60 * 60);
/// How long the status bar says something has arrived.
const ARRIVAL_SHOWN: Duration = Duration::from_secs(12);

/// Colours offered for a member, as 0xRRGGBB.
pub(super) const COLOURS: [u32; 8] = [0x3366CC, 0xCC3333, 0x2E9E5B, 0xD98E04, 0x8E44AD, 0x16A2B8, 0xD3548A, 0x6B7A8F];

/// What Tools › Team (and the menus that send things) can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum TeamAct {
    New,
    Join,
    Invite,
    Leave,
    /// Flag the file in front as being worked on, or take my flag back.
    FlagThis,
    UnflagThis,
    /// Send the file in front, the selection, or my uncommitted changes as a patch: each asks to whom.
    SendFile,
    SendSelection,
    SendChanges,
    /// A new fact for the shared memory, in the Memory panel.
    NewMemory,
    /// The line in CLAUDE.md and the block in AGENTS.md that point Claude Code and Codex at the shared memory.
    ImportMemory,
    /// My pass for the team's relay: pasted, tested, then used.
    UseRelay,
    StopRelay,
}

impl TeamAct {
    pub(in crate::app) fn works_without_file(self) -> bool {
        matches!(self, TeamAct::New | TeamAct::Join | TeamAct::Invite | TeamAct::Leave | TeamAct::SendChanges | TeamAct::NewMemory | TeamAct::ImportMemory | TeamAct::UseRelay | TeamAct::StopRelay)
    }
}

/// The team's switches, in Tools › Team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum TeamSwitch {
    /// My changed lines sent, for automatic flags and overlap warnings.
    AutoFlags,
    /// The file in front shown to the others.
    ShareFile,
    /// The others' agents may give my agents tasks.
    AcceptAgentTasks,
}

/// The team's settings, kept in a file of their own beside the settings (an older Limoniter rewriting the settings
/// file leaves it alone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TeamPrefs {
    pub auto_flags: bool,
    pub share_file: bool,
    /// Repositories the offer to point Claude Code and Codex at the shared memory has been made for.
    pub memory_offered: Vec<PathBuf>,
}

impl Default for TeamPrefs {
    fn default() -> Self {
        TeamPrefs { auto_flags: true, share_file: false, memory_offered: Vec::new() }
    }
}

impl TeamPrefs {
    fn file() -> Option<PathBuf> {
        if cfg!(test) { None } else { settings_folder().map(|d| d.join("team-window.txt")) }
    }

    pub(super) fn from_text(text: &str) -> Self {
        let mut prefs = TeamPrefs::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key.trim() {
                "auto_flags" => prefs.auto_flags = value.trim() != "false",
                "share_file" => prefs.share_file = value.trim() == "true",
                "memory_offered" => prefs.memory_offered.push(PathBuf::from(value.trim())),
                _ => {}
            }
        }
        prefs
    }

    pub(super) fn to_text(&self) -> String {
        let mut text = format!("auto_flags={}\nshare_file={}\n", self.auto_flags, self.share_file);
        for path in &self.memory_offered {
            text += &format!("memory_offered={}\n", path.display());
        }
        text
    }

    fn load() -> Self {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::from_text(&t)).unwrap_or_default()
    }

    fn save(&self) {
        if let Some(file) = Self::file() {
            let _ = std::fs::write(file, self.to_text());
        }
    }
}

/// What the person has seen of the team, kept for each repository beside the settings, so after a restart (when the
/// engine brings the last days back) what was read stays read and tasks dealt with aren't put on the board again. Ids
/// are the same on every copy and after a restart (`<member>-<seq>`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Seen {
    /// Messages read.
    pub read: HashSet<String>,
    /// Parcels opened.
    pub opened: HashSet<String>,
    /// Messages, parcels and tasks already announced (or there before the window caught up).
    pub noticed: HashSet<String>,
    /// Tasks given to me that are dealt with: put on the task board, or dismissed.
    pub handled: HashSet<String>,
    /// Memory that arrived and has been written (or kept apart): its file and a digest of its text.
    pub memory: HashSet<String>,
}

impl Seen {
    fn file(repo: &Path) -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        let key: String = sha2::Sha256::digest(repo.to_string_lossy().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
        settings_folder().map(|d| d.join("team-seen").join(format!("{key}.txt")))
    }

    pub(super) fn from_text(text: &str) -> Self {
        let mut seen = Seen::default();
        for (kind, id) in text.lines().filter_map(|l| l.split_once(' ')) {
            let set = match kind {
                "read" => &mut seen.read,
                "opened" => &mut seen.opened,
                "noticed" => &mut seen.noticed,
                "handled" => &mut seen.handled,
                "memory" => &mut seen.memory,
                _ => continue,
            };
            set.insert(id.to_string());
        }
        seen
    }

    pub(super) fn to_text(&self) -> String {
        let mut lines = Vec::new();
        for (kind, set) in [("read", &self.read), ("opened", &self.opened), ("noticed", &self.noticed), ("handled", &self.handled), ("memory", &self.memory)] {
            let mut ids: Vec<&String> = set.iter().collect();
            ids.sort();
            lines.extend(ids.into_iter().map(|id| format!("{kind} {id}")));
        }
        lines.join("\n") + "\n"
    }

    /// Keeps only what's still in the team's state (the last days), so the file doesn't grow for ever.
    fn prune(&mut self, state: &crate::team::TeamState) {
        let ids: HashSet<&str> = state.messages.iter().map(|m| m.id.as_str()).chain(state.parcels.iter().map(|p| p.id.as_str())).chain(state.tasks.iter().map(|t| t.id.as_str())).collect();
        for set in [&mut self.read, &mut self.opened, &mut self.noticed, &mut self.handled] {
            set.retain(|id| ids.contains(id.as_str()));
        }
        let memory: HashSet<String> = state.memory.iter().map(|m| memory_key(&m.file, &m.text)).collect();
        self.memory.retain(|key| memory.contains(key));
    }

    fn load(repo: &Path) -> Self {
        Self::file(repo).and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::from_text(&t)).unwrap_or_default()
    }

    fn save(&self, repo: &Path) {
        if let Some(file) = Self::file(repo) {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(file, self.to_text());
        }
    }
}

/// How a piece of shared memory is known in the seen file: its file and a digest of its text.
fn memory_key(file: &str, text: &str) -> String {
    let digest: String = sha2::Sha256::digest(text.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    format!("{file}:{digest}")
}

/// How long a flag lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Until {
    Hour,
    Today,
    Unflagged,
}

/// What's being sent, waiting for the person to say to whom.
#[derive(Clone, Debug)]
pub(super) struct Sending {
    pub kind: ParcelKind,
    pub name: String,
    pub path: Option<String>,
    pub bytes: Vec<u8>,
    /// What it is, in words, for the box.
    pub about: String,
}

/// The team's boxes.
#[derive(Clone, Debug)]
pub(super) enum TeamDialog {
    New { team_name: String, my_name: String, colour: [u8; 3], accept: bool, problem: Option<String> },
    /// `pass`: my own pass for the team's relay, asked for when the invite names one.
    Join { code: String, my_name: String, colour: [u8; 3], accept: bool, pass: String, problem: Option<String> },
    Invite { name: String, code: Option<String>, problem: Option<String> },
    Leave,
    Flag { path: String, note: String, until: Until },
    Send { sending: Sending, to: Option<String> },
    Relay { pass: String },
    /// What arrived while the person was away, in lines.
    Digest { lines: Vec<String> },
}

/// The notice shown on editing a file someone else flagged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FlagNotice {
    pub path: String,
    pub by: String,
    pub words: String,
}

/// What's typed and chosen in the Team panel.
#[derive(Default)]
pub(super) struct PanelState {
    /// The conversation showing: None for the team's channel, or a member's id for messages with them.
    pub talking_to: Option<String>,
    pub typed: String,
    pub links: Vec<CodeLink>,
    pub task_to: Option<String>,
    pub task_title: String,
    pub task_details: String,
    pub giving: bool,
}

/// Everything the window keeps about the team, beside the team itself.
#[derive(Default)]
pub(super) struct TeamHost {
    /// The repository `self.team` is for.
    pub repo: Option<PathBuf>,
    /// The project folder last looked at, and the repository it's in.
    looked: Option<Option<PathBuf>>,
    project_repo: Option<PathBuf>,
    /// A team put here by hand (a test, or the screenshot's demo), kept whatever's open.
    pub held: bool,
    pub prefs: TeamPrefs,
    pub dialog: Option<TeamDialog>,
    /// Something changed, so the copy the Explorer and the agents read is put out again.
    pub dirty: bool,
    published: Option<Instant>,
    pub status: Status,
    sent_presence: Option<Presence>,
    /// My changed lines: being read, when last read, and what they were.
    changes_job: Option<std::sync::mpsc::Receiver<Result<crate::team_changes::Mine, String>>>,
    changes_at: Option<Instant>,
    pub my_hunks: BTreeMap<String, Vec<Hunk>>,
    sent_changed: Option<Vec<Changed>>,
    was_modified: HashSet<u64>,
    /// Files whose flag notice has been shown this session, and the one showing.
    noticed_flags: HashSet<String>,
    pub flag_notice: Option<FlagNotice>,
    /// Overlap notices put away, by file and whose.
    dismissed_overlaps: HashSet<(String, String, Vec<(u32, u32)>)>,
    /// What's been seen and dealt with, kept across runs; it has changed since it was last written, and when that was.
    pub seen: Seen,
    pub(super) seen_changed: bool,
    seen_saved: Option<Instant>,
    /// The team being opened in the background (the engine reads its keys and runs Git), for this repository.
    opening: Option<(PathBuf, std::sync::mpsc::Receiver<Result<Option<Team>, String>>)>,
    /// Why the repository's team couldn't be opened, if it couldn't; and the repositories that's been said for, so
    /// it's said in a box once a session.
    pub open_problem: Option<String>,
    told: HashSet<PathBuf>,
    /// The engine's last problem, so it's said once.
    said_problem: Option<String>,
    /// What the panel says about memory kept apart.
    pub memory_notes: Vec<String>,
    /// What the status bar says arrived, and when.
    pub arrival: Option<(String, Instant)>,
    /// Patches opened to look at: the file shown, and the parcel it came in.
    pub patches: Vec<(PathBuf, String)>,
    /// What applying a patch said, by its file.
    pub patch_said: Option<(PathBuf, String, bool)>,
    /// Whether each member lets the others' agents give their agents tasks, where that's known (see NOTES.md).
    pub accepting: BTreeMap<String, bool>,
    pub panel: PanelState,
    pub memory: super::team_memory_panel::MemoryPanel,
    /// A relay pass being tested (the text tested, and the answer to come), and the last answer, for that text.
    relay_test: Option<(String, std::sync::mpsc::Receiver<Result<String, String>>)>,
    pub relay_tested: Option<(String, Result<String, String>)>,
    /// When the person last touched the window, for the "while you were away" summary.
    pub active_at: Option<SystemTime>,
}

impl TeamHost {
    /// As the window starts: the team's settings read from their file.
    pub(super) fn new() -> Self {
        TeamHost { prefs: TeamPrefs::load(), ..TeamHost::default() }
    }

    /// A fresh one with the person's own choices, for a project that has just opened beside another (whose team
    /// waits behind with it: see `project_bar_host`).
    pub(super) fn keeping_prefs(prefs: TeamPrefs) -> Self {
        TeamHost { prefs, ..TeamHost::default() }
    }
}

/// Set by the status bar's team note when it's clicked, to open the Team panel.
pub(super) const STATUS_CLICKED: &str = "team-status-clicked";

/// A colour as three bytes, and back.
fn rgb_of(colour: u32) -> [u8; 3] {
    [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8]
}

fn colour_from(rgb: [u8; 3]) -> u32 {
    (u32::from(rgb[0]) << 16) | (u32::from(rgb[1]) << 8) | u32::from(rgb[2])
}

/// This computer's offset from UTC, in minutes.
fn my_utc_offset() -> i32 {
    chrono::Local::now().offset().local_minus_utc() / 60
}

/// The time it is for someone `offset` minutes from UTC, as "18:40".
pub(super) fn their_time(offset: i32) -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(i64::from(offset))).format("%H:%M").to_string()
}

/// A time as the person here reads it: "18:40", or with the day when it isn't today.
pub(super) fn local_time(when: SystemTime) -> String {
    let local: chrono::DateTime<chrono::Local> = when.into();
    if local.date_naive() == chrono::Local::now().date_naive() { local.format("%H:%M").to_string() } else { local.format("%d %b %H:%M").to_string() }
}

/// A short name for a parcel's kind.
pub(super) fn kind_words(kind: ParcelKind) -> &'static str {
    match kind {
        ParcelKind::File => crate::i18n::tr("a file"),
        ParcelKind::Selection => crate::i18n::tr("a selection"),
        ParcelKind::Patch => crate::i18n::tr("uncommitted changes"),
        ParcelKind::Bundle => crate::i18n::tr("a bundle"),
    }
}

/// Whether a message is one I'd see: the team's, or to or from me.
pub(super) fn visible_to_me(state: &crate::team::TeamState, message: &crate::team::Message) -> bool {
    message.to.is_none() || message.to.as_deref() == Some(state.me.as_str()) || message.from == state.me
}

/// The conversation a message belongs to, as I see it: None for the team's, or the other member's id.
pub(super) fn conversation_of(state: &crate::team::TeamState, message: &crate::team::Message) -> Option<String> {
    let to = message.to.as_ref()?;
    Some(if message.from == state.me { to.clone() } else { message.from.clone() })
}

impl Limoniter {
    // ---------- Following the repository ----------

    /// The repository the team should be the one for: the open project's, or else the file in front's. None means
    /// nothing has changed (so a file outside any repository doesn't close the team).
    fn team_repo_wanted(&mut self) -> Option<PathBuf> {
        let folder = self.project.as_ref().map(|p| p.folder());
        if self.teams.looked.as_ref() != Some(&folder) {
            self.teams.project_repo = folder.as_deref().and_then(crate::git::repository_of);
            self.teams.looked = Some(folder);
        }
        self.teams.project_repo.clone().or_else(|| self.git.repo.clone())
    }

    /// Opens the team of the repository that's open, when that changes.
    fn team_follow_repository(&mut self) {
        if self.teams.held {
            return;
        }
        let Some(wanted) = self.team_repo_wanted() else { return };
        if self.teams.repo.as_ref() == Some(&wanted) {
            return;
        }
        self.team_save_seen(true);
        self.team_let_go();
        self.teams.repo = Some(wanted.clone());
        self.team_reset();
        self.teams.dirty = true;
        // The tests of the whole program never open the person's teams.
        if cfg!(test) {
            return;
        }
        // Opening reads the keys and runs Git a few times, so it's done away from the window.
        let (tell, opened) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        let repo = wanted.clone();
        std::thread::spawn(move || {
            let _ = tell.send(Team::open_or_why(&repo));
            if let Some(ctx) = waker {
                ctx.request_repaint();
            }
        });
        self.teams.opening = Some((wanted, opened));
    }

    /// A team opened in the background, taken in; or why it couldn't be, said once.
    fn team_opened(&mut self) {
        let Some((repo, opened)) = &self.teams.opening else { return };
        let outcome = match opened.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Ok(None),
        };
        let repo = repo.clone();
        self.teams.opening = None;
        if self.teams.repo.as_ref() != Some(&repo) {
            return;
        }
        match outcome {
            Ok(Some(team)) => self.team_take(&repo, team),
            Ok(None) => {}
            Err(why) => {
                self.teams.open_problem = Some(why.clone());
                if self.teams.told.insert(repo) {
                    self.message("Team", crate::i18n::tf!("This repository's team couldn't be opened: {why}"));
                }
            }
        }
    }

    /// Forgets what was seen in the team before.
    fn team_reset(&mut self) {
        let prefs = std::mem::take(&mut self.teams.prefs);
        let (repo, held) = (self.teams.repo.take(), self.teams.held);
        let looked = (self.teams.looked.take(), self.teams.project_repo.take());
        let memory_panel = std::mem::take(&mut self.teams.memory);
        let told = std::mem::take(&mut self.teams.told);
        self.teams = TeamHost { prefs, repo, held, looked: looked.0, project_repo: looked.1, memory: memory_panel, told, dirty: true, ..TeamHost::default() };
        for doc in &mut self.docs {
            doc.text.team_marks.clear();
        }
    }

    /// The team for this repository, from now on: what was seen of it before is read back.
    fn team_take(&mut self, repo: &Path, team: Team) {
        self.team_save_seen(true);
        self.team_let_go();
        self.teams.repo = Some(repo.to_path_buf());
        self.team_reset();
        self.teams.seen = Seen::load(repo);
        self.team = Some(team);
        self.teams.dirty = true;
    }

    /// The team that was open is let go. Its engine says goodbye to the others as it stops, which can take a few
    /// seconds, so that's done away from the window.
    pub(super) fn team_let_go(&mut self) {
        if let Some(team) = self.team.take() {
            std::thread::spawn(move || drop(team));
        }
    }

    /// Puts a team here by hand, for this repository, whatever is open later: for the tests and the screenshot's demo.
    /// A loopback team has no history to catch up with.
    pub(super) fn team_hold(&mut self, repo: &Path, mut team: Team) {
        team.state.caught_up = true;
        self.team_take(repo, team);
        self.teams.held = true;
        // My changed lines are read at the next save, or a minute from now: a team put here by hand has them read
        // when it asks (the tests, the demo), so a read begun before never lands after.
        self.teams.changes_at = Some(Instant::now());
    }

    /// Asks the engine to do something, and notes that the team has changed.
    pub(super) fn team_act(&mut self, action: Action) {
        if let Some(team) = &mut self.team {
            team.act(action);
            self.teams.dirty = true;
        }
    }

    /// Plays something as if another member had done it (loopback teams only): for the tests and the demo.
    pub(super) fn team_pretend(&mut self, from: &str, action: Action) {
        if let Some(team) = &mut self.team {
            team.pretend(from, action);
            self.teams.dirty = true;
        }
    }

    /// The team's repository and the team, when there's both.
    pub(super) fn team_root(&self) -> Option<PathBuf> {
        self.team.as_ref().and(self.teams.repo.clone())
    }

    /// A path as the team names it: inside the repository, with forward slashes.
    pub(super) fn team_relative(&self, path: &Path) -> Option<String> {
        let root = self.team_root()?;
        team_view::relative_to(&root, path)
    }

    /// The file in front, as the team names it.
    fn team_front_relative(&self) -> Option<String> {
        if self.no_file() {
            return None;
        }
        self.docs[self.active].path.as_deref().and_then(|p| self.team_relative(p))
    }

    pub(super) fn team_member_name(&self, id: &str) -> String {
        self.team.as_ref().and_then(|t| t.state.member(id)).map_or_else(|| id.to_string(), |m| m.name.clone())
    }

    /// The others in the team, by name.
    pub(super) fn team_others(&self) -> Vec<Member> {
        let Some(team) = &self.team else { return Vec::new() };
        let mut others: Vec<Member> = team.state.members.values().filter(|m| m.id != team.state.me).cloned().collect();
        others.sort_by_key(|a| a.name.to_lowercase());
        others
    }

    // ---------- Each frame ----------

    /// Each frame: the team for the repository that's open, what has arrived, what to tell the others, and the
    /// copy the Explorer and the agents read.
    pub(super) fn team_frame(&mut self, ctx: &Context) {
        self.team_follow_repository();
        self.team_opened();
        let Some(team) = &mut self.team else {
            if self.teams.dirty || self.teams.published.is_some() {
                team_view::publish(None);
                self.teams.published = None;
                self.teams.dirty = false;
            }
            return;
        };
        if team.tick() {
            self.teams.dirty = true;
        }
        for action in team_view::take_queued() {
            self.team_act(action);
        }
        self.team_arrivals();
        self.team_presence();
        self.team_changes_tick();
        self.team_flag_notice();
        self.team_away_digest(ctx);
        self.team_save_seen(false);
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(STATUS_CLICKED))).unwrap_or(false) {
            self.panels.team = true;
        }
        // The copy is put out on a change, and each second besides, so nothing done to the team is missed for long.
        let due = self.teams.published.is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
        if self.teams.dirty || due {
            self.team_publish();
        }
        // The engine brings things in on a thread of its own; the window looks each second.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// Notes when the person touches the window; coming back after an hour or more, they're shown what arrived
    /// meanwhile, briefly (from what's here: no AI is asked).
    fn team_away_digest(&mut self, ctx: &Context) {
        let active = ctx.input(|i| {
            i.focused
                && i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::PointerButton { .. } | egui::Event::MouseWheel { .. } | egui::Event::PointerMoved(_)))
        });
        if !active {
            return;
        }
        let now = SystemTime::now();
        let Some(was) = self.teams.active_at.replace(now) else { return };
        self.team_came_back(was, now);
    }

    /// Shows the summary of what arrived since `was`, if the person was away long enough and anything did.
    pub(super) fn team_came_back(&mut self, was: SystemTime, now: SystemTime) {
        if now.duration_since(was).unwrap_or(Duration::ZERO) < AWAY_FOR || self.teams.dialog.is_some() {
            return;
        }
        let Some(team) = &self.team else { return };
        let lines = crate::team_digest::digest(&team.state, was, self.team_waiting_tasks().len());
        if !lines.is_empty() {
            self.teams.dialog = Some(TeamDialog::Digest { lines });
        }
    }

    /// Writes what was seen, when it has changed (at most every few seconds, unless `now`).
    pub(super) fn team_save_seen(&mut self, now: bool) {
        let due = now || self.teams.seen_saved.is_none_or(|at| at.elapsed() >= Duration::from_secs(3));
        if !(self.teams.seen_changed && due) {
            return;
        }
        let (Some(team), Some(repo)) = (&self.team, &self.teams.repo) else { return };
        // Only once the last days are in, or what's not back yet would be forgotten.
        if team.state.caught_up {
            self.teams.seen.prune(&team.state);
        }
        self.teams.seen.save(repo);
        self.teams.seen_changed = false;
        self.teams.seen_saved = Some(Instant::now());
    }

    /// Notes that something has been seen or dealt with.
    pub(super) fn team_seen(&mut self, change: impl FnOnce(&mut Seen) -> bool) {
        if change(&mut self.teams.seen) {
            self.teams.seen_changed = true;
        }
    }

    /// Puts out the copy of the team the Explorer, the tabs and the agents read, and marks overlaps in the margins.
    fn team_publish(&mut self) {
        let (Some(team), Some(root)) = (&self.team, &self.teams.repo) else { return };
        // Each member's own say, from their presence; what a demo or test pretends is laid over it.
        let mut accepting: BTreeMap<String, bool> = team.state.members.keys().map(|id| (id.clone(), team.state.accepts_agent_tasks(id))).collect();
        accepting.extend(self.teams.accepting.iter().map(|(k, v)| (k.clone(), *v)));
        accepting.insert(team.state.me.clone(), team.state.accept_agent_tasks);
        team_view::publish(Some(View { root: root.clone(), state: team.state.clone(), accepting }));
        self.teams.published = Some(Instant::now());
        self.teams.dirty = false;
        self.team_mark_overlaps();
    }

    /// The others' changed lines in each open file, where they overlap mine, in their colour in the margin.
    fn team_mark_overlaps(&mut self) {
        let Some(team) = &self.team else { return };
        let mut marks: Vec<Vec<(usize, usize, u32)>> = Vec::with_capacity(self.docs.len());
        for doc in &self.docs {
            let mut here = Vec::new();
            if let Some(relative) = doc.path.as_deref().and_then(|p| self.team_relative(p)) {
                let mine = self.teams.my_hunks.get(&relative).cloned().unwrap_or_default();
                let overlapping: HashSet<String> = team.state.overlaps(&relative).into_iter().map(|(who, ..)| who).collect();
                for changed in team.state.changed.iter().filter(|c| c.path == relative && overlapping.contains(&c.by)) {
                    let colour = team.state.member(&changed.by).map_or(0x808080, |m| m.colour);
                    for &range in &changed.lines {
                        let (a, b) = crate::team_changes::to_mine(range, &mine);
                        here.push((a.saturating_sub(1) as usize, b.saturating_sub(1) as usize, colour));
                    }
                }
            }
            marks.push(here);
        }
        for (doc, here) in self.docs.iter_mut().zip(marks) {
            if doc.text.team_marks != here {
                doc.text.team_marks = here;
            }
        }
    }

    /// What has arrived since the last look: messages, parcels, tasks and shared memory. What the engine brings back
    /// from before (until it has caught up) is taken in quietly, so a restart doesn't set off a flood of notices.
    fn team_arrivals(&mut self) {
        let Some(team) = &self.team else { return };
        let state = &team.state;
        let me = state.me.clone();
        let quiet = !state.caught_up;
        let mut words: Vec<String> = Vec::new();
        let mut fresh = Vec::new();
        let mut noticed = Vec::new();
        for message in state.messages.iter().filter(|m| m.from != me && visible_to_me(state, m) && !self.teams.seen.noticed.contains(&m.id)) {
            noticed.push(message.id.clone());
            let who = state.member(&message.from).map_or(message.from.as_str(), |m| m.name.as_str());
            let first: String = message.text.chars().take(60).collect();
            words.push(if message.agent.is_some() { crate::i18n::tf!("{who}'s agent: {first}") } else { format!("{who}: {first}") });
        }
        for parcel in state.parcels.iter().filter(|p| p.from != me && (p.to.is_none() || p.to.as_deref() == Some(me.as_str())) && !self.teams.seen.noticed.contains(&p.id)) {
            noticed.push(parcel.id.clone());
            let who = state.member(&parcel.from).map_or(parcel.from.as_str(), |m| m.name.as_str());
            words.push(crate::i18n::tf!("{who} sent you {}", parcel.name));
        }
        for task in state.tasks.iter().filter(|t| t.to == me && !self.teams.seen.noticed.contains(&t.id)) {
            noticed.push(task.id.clone());
            fresh.push(task.clone());
        }
        let memory: Vec<(String, String, String)> = state.memory.iter().filter(|m| m.by != me && !self.teams.seen.memory.contains(&memory_key(&m.file, &m.text))).map(|m| (m.file.clone(), m.by.clone(), m.text.clone())).collect();
        let accept = state.accept_agent_tasks;
        // Something the engine wants the person to know, said once.
        if let Some(problem) = state.problem.clone().filter(|p| self.teams.said_problem.as_ref() != Some(p)) {
            self.teams.said_problem = Some(problem.clone());
            words.push(problem);
        }
        if !noticed.is_empty() {
            self.team_seen(|seen| {
                seen.noticed.extend(noticed);
                true
            });
        }
        for task in fresh {
            let who = self.team_member_name(&task.from);
            // A task the others' agents gave goes on the board for mine when I let them; any other waits for me.
            if task.by_agent.is_some() && accept && !self.teams.seen.handled.contains(&task.id) {
                self.team_task_to_board(&task);
                words.push(crate::i18n::tf!("{who}'s agent gave your agents a task: {}", task.title));
            } else {
                words.push(crate::i18n::tf!("{who} gave you a task: {}", task.title));
            }
        }
        for (file, by, text) in memory {
            let key = memory_key(&file, &text);
            self.team_seen(|seen| seen.memory.insert(key));
            let Some(root) = self.teams.repo.clone() else { continue };
            let who = self.team_member_name(&by);
            // Empty text is a fact taken away by its sender.
            if text.is_empty() {
                match crate::team_memory::removed_elsewhere(&root, &file) {
                    Ok(true) => {
                        words.push(crate::i18n::tf!("{who} took a fact out of the shared memory: {file}"));
                        self.teams.memory.stale = true;
                    }
                    Ok(false) => {}
                    Err(problem) => self.teams.memory_notes.push(problem),
                }
                continue;
            }
            match crate::team_memory::receive(&root, &file, &who, &text) {
                Ok(crate::team_memory::Arrived::Written) => {
                    words.push(crate::i18n::tf!("{who} added to the shared memory: {}", crate::team_memory::parse(&file, &text).name));
                    self.teams.memory.stale = true;
                }
                Ok(crate::team_memory::Arrived::KeptApart(_)) => {
                    self.teams.memory_notes.push(crate::i18n::tf!("{who}'s version of {file} arrived while you have edits of your own there, so both are kept: choose in the Memory panel."));
                    words.push(crate::i18n::tf!("{who}'s version of {file} is kept apart from yours"));
                    self.teams.memory.stale = true;
                }
                Ok(_) => {}
                Err(problem) => self.teams.memory_notes.push(problem),
            }
        }
        if quiet {
            return;
        }
        if let Some(last) = words.last() {
            let more = if words.len() > 1 { crate::i18n::tf!(" (and {} more)", words.len() - 1) } else { String::new() };
            self.teams.arrival = Some((format!("{last}{more}"), Instant::now()));
        }
    }

    /// The tasks given to me that I haven't dealt with yet.
    pub(super) fn team_waiting_tasks(&self) -> Vec<&GivenTask> {
        let Some(team) = &self.team else { return Vec::new() };
        team.state.tasks.iter().filter(|t| t.to == team.state.me && !self.teams.seen.handled.contains(&t.id)).collect()
    }

    /// A task given to me put on the task board, for my agents.
    pub(super) fn team_task_to_board(&mut self, task: &GivenTask) {
        let who = self.team_member_name(&task.from);
        let by = match &task.by_agent {
            Some(agent) => crate::i18n::tf!("{who}'s agent ({agent})"),
            None => who,
        };
        crate::agent_team::team().add_task(&by, &task.title, &task.details, None);
        let id = task.id.clone();
        self.team_seen(|seen| seen.handled.insert(id));
    }

    /// Where I am, sent when it changes (the engine repeats the last one now and then, so the others know I'm here).
    fn team_presence(&mut self) {
        let Some(root) = self.teams.repo.clone() else { return };
        let status = self.git.status.as_ref().filter(|_| self.git.repo.as_deref() == Some(root.as_path()));
        let file = if self.teams.prefs.share_file { self.team_front_relative() } else { None };
        let presence = Presence {
            online: true,
            status: self.teams.status,
            branch: status.and_then(|s| s.branch.clone()).unwrap_or_default(),
            ahead: status.map_or(0, |s| s.ahead as u32),
            behind: status.map_or(0, |s| s.behind as u32),
            file,
            last_seen: None,
            // Sent with presence, so the others' give_task knows whether my agents take tasks from theirs.
            accepts_agent_tasks: self.team.as_ref().is_some_and(|t| t.state.accept_agent_tasks),
            // The engine puts in my endpoint id for direct links.
            direct: None,
        };
        if self.teams.sent_presence.as_ref() != Some(&presence) {
            self.teams.sent_presence = Some(presence.clone());
            self.team_act(Action::Presence(presence));
        }
    }

    /// My changed lines: read again after a save and every minute (in the background), and sent when they change.
    fn team_changes_tick(&mut self) {
        let Some(root) = self.teams.repo.clone() else { return };
        // A memory file saved in the editor goes to the others too, and the index follows it.
        let modified: HashSet<u64> = self.docs.iter().filter(|d| d.is_modified() && d.path.as_deref().is_some_and(|p| p.starts_with(&root))).map(|d| d.id).collect();
        let saved: Vec<PathBuf> = self.teams.was_modified.iter().filter(|id| !modified.contains(id)).filter_map(|id| self.docs.iter().find(|d| d.id == *id).and_then(|d| d.path.clone())).collect();
        self.teams.was_modified = modified;
        for path in &saved {
            self.team_memory_saved_in_editor(&root, path);
        }
        if !self.teams.prefs.auto_flags {
            // Switched off: what was sent is taken back, once.
            if self.teams.sent_changed.as_ref().is_some_and(|c| !c.is_empty()) {
                self.teams.sent_changed = Some(Vec::new());
                self.teams.my_hunks.clear();
                self.team_act(Action::Changed(Vec::new()));
            }
            return;
        }
        if let Some(job) = &self.teams.changes_job {
            match job.try_recv() {
                Ok(result) => {
                    self.teams.changes_job = None;
                    if let Ok((base, files)) = result {
                        self.team_changes_read(&base, files);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.teams.changes_job = None,
            }
        }
        let due = !saved.is_empty() || self.teams.changes_at.is_none_or(|at| at.elapsed() >= CHANGES_EVERY);
        if due && self.teams.changes_job.is_none() {
            self.teams.changes_at = Some(Instant::now());
            let (tell, job) = std::sync::mpsc::channel();
            self.teams.changes_job = Some(job);
            let waker = self.waker.clone();
            std::thread::spawn(move || {
                let _ = tell.send(crate::team_changes::read(&root));
                if let Some(ctx) = waker {
                    ctx.request_repaint();
                }
            });
        }
    }

    /// My changed lines as just read: kept for the margins, and sent if they're not what was sent last.
    pub(super) fn team_changes_read(&mut self, base: &str, files: BTreeMap<String, Vec<Hunk>>) {
        let changed = crate::team_changes::to_changed(base, &files);
        self.teams.my_hunks = files;
        // Nothing changed, and nothing said before, needs no saying.
        if self.teams.sent_changed.as_deref().unwrap_or_default() != changed.as_slice() {
            self.team_act(Action::Changed(changed.clone()));
        }
        self.teams.sent_changed = Some(changed);
        self.teams.dirty = true;
    }

    /// Reads my changed lines now, without waiting for the background (for the tests and the demo).
    pub(super) fn team_read_changes_now(&mut self) {
        let Some(root) = self.teams.repo.clone() else { return };
        if let Ok((base, files)) = crate::team_changes::read(&root) {
            self.team_changes_read(&base, files);
        }
    }

    /// A file in the shared memory's folder, saved in the editor: the index follows, and the others are sent it.
    fn team_memory_saved_in_editor(&mut self, root: &Path, path: &Path) {
        let folder = crate::team_memory::folder(root);
        let Some(file) = path.strip_prefix(&folder).ok().and_then(|p| p.to_str()).map(str::to_string) else { return };
        if !crate::team_memory::is_fact_file(&file) {
            return;
        }
        let _ = crate::team_memory::update_index(root);
        if let Ok(text) = std::fs::read_to_string(path) {
            self.team_act(Action::Memory { file, text });
        }
        self.teams.memory.stale = true;
    }

    /// The notice on editing a file someone else flagged: once a file a session.
    fn team_flag_notice(&mut self) {
        if self.no_file() || !self.docs[self.active].is_modified() {
            return;
        }
        let Some(relative) = self.team_front_relative() else { return };
        if self.teams.noticed_flags.contains(&relative) {
            return;
        }
        let Some(view) = team_view::current() else { return };
        let now = SystemTime::now();
        let flags = view.live_flags_on(&relative, now);
        let Some(flag) = flags.iter().find(|f| !f.automatic) else { return };
        self.teams.flag_notice = Some(FlagNotice { path: relative.clone(), by: flag.by.clone(), words: team_view::flag_words(&view, flag, now) });
        self.teams.noticed_flags.insert(relative);
    }

    // ---------- Bars over the text ----------

    /// The bars about the team over the file in front: a flag on it, someone's changes overlapping mine, a patch
    /// to apply, and the offer to point the agents at the shared memory.
    pub(super) fn team_bars(&mut self, ui: &mut Ui) {
        if self.team.is_none() {
            return;
        }
        self.team_flag_bar(ui);
        self.team_overlap_bar(ui);
        self.team_patch_bar(ui);
        self.team_memory_offer_bar(ui);
    }

    fn bar_frame() -> egui::Frame {
        egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(8, 4))
    }

    fn team_flag_bar(&mut self, ui: &mut Ui) {
        let Some(notice) = self.teams.flag_notice.clone() else { return };
        if self.team_front_relative().as_deref() != Some(notice.path.as_str()) {
            return;
        }
        let name = self.team_member_name(&notice.by);
        let (mut message, mut ok) = (false, false);
        Panel::top("team-flag-notice").frame(Self::bar_frame()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&notice.words).strong()).on_hover_text(crate::i18n::tr("A flag is never a lock: it's there so you both know. Editing goes on as usual."));
                message = ui.button(crate::i18n::tf!("Message {name}")).clicked();
                ok = ui.button(crate::i18n::tr("OK")).clicked();
            });
        });
        if message {
            self.team_message_member(&notice.by, Some(notice.path.clone()));
        }
        if message || ok {
            self.teams.flag_notice = None;
        }
    }

    /// Opens the Team panel at the messages with a member, with a link to a file ready.
    pub(super) fn team_message_member(&mut self, member: &str, path: Option<String>) {
        self.panels.team = true;
        self.teams.panel.talking_to = Some(member.to_string());
        if let Some(path) = path
            && !self.teams.panel.links.iter().any(|l| l.path == path)
        {
            self.teams.panel.links.push(CodeLink { path, lines: None, commit: None });
        }
    }

    fn team_overlap_bar(&mut self, ui: &mut Ui) {
        let Some(relative) = self.team_front_relative() else { return };
        let Some(team) = &self.team else { return };
        let overlaps = team.state.overlaps(&relative);
        if overlaps.is_empty() {
            return;
        }
        let mut by_who: BTreeMap<String, Vec<((u32, u32), (u32, u32))>> = BTreeMap::new();
        for (who, theirs, mine) in overlaps {
            by_who.entry(who).or_default().push((theirs, mine));
        }
        let lines = |(a, b): (u32, u32)| if a == b { a.to_string() } else { format!("{a}\u{2013}{b}") };
        let mut shown = Vec::new();
        for (who, pairs) in by_who {
            let key = (relative.clone(), who.clone(), pairs.iter().map(|p| p.0).collect::<Vec<_>>());
            if self.teams.dismissed_overlaps.contains(&key) {
                continue;
            }
            let name = team.state.member(&who).map_or(who.clone(), |m| m.name.clone());
            let theirs: Vec<String> = pairs.iter().map(|p| lines(p.0)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            let mine: Vec<String> = pairs.iter().map(|p| lines(p.1)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            let words = crate::i18n::tf!("{name} has uncommitted changes to lines {} of this file, which overlap yours ({}). Talk before either of you pushes; their lines are marked in the margin in their colour.", theirs.join(", "), mine.join(", "));
            let colour = team_view::colour_of(team.state.member(&who));
            shown.push((key, who, name, words, colour));
        }
        let mut message = None;
        let mut dismiss = Vec::new();
        for (key, who, name, words, colour) in shown {
            Panel::top(("team-overlap", key.1.clone())).frame(Self::bar_frame()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("\u{25A0}").color(colour));
                    ui.label(RichText::new(words).strong());
                    if ui.button(crate::i18n::tf!("Message {name}")).clicked() {
                        message = Some(who.clone());
                    }
                    if ui.button(crate::i18n::tr("OK")).clicked() {
                        dismiss.push(key.clone());
                    }
                });
            });
        }
        self.teams.dismissed_overlaps.extend(dismiss);
        if let Some(who) = message {
            self.team_message_member(&who, Some(relative));
        }
    }

    // ---------- The status bar ----------

    /// The team's note in the status bar: what just arrived, or how much is unread. Clicking it opens the panel.
    pub(super) fn team_status(&self, ui: &mut Ui) {
        if self.team.is_none() {
            return;
        }
        let unread = self.team_unread_total();
        let words = match &self.teams.arrival {
            Some((words, at)) if at.elapsed() < ARRIVAL_SHOWN => words.clone(),
            _ if unread > 0 => crate::i18n::tf!("Team: {unread} new"),
            _ => return,
        };
        let label = ui.add(egui::Label::new(RichText::new(words).color(theme::accent())).sense(egui::Sense::click()));
        if label.on_hover_text(crate::i18n::tr("Click to open the Team panel")).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(STATUS_CLICKED), true));
        }
    }

    /// Parcels that have arrived and not been opened.
    pub(super) fn team_unopened(&self) -> Vec<&Parcel> {
        let Some(team) = &self.team else { return Vec::new() };
        let me = &team.state.me;
        team.state.parcels.iter().filter(|p| &p.from != me && (p.to.is_none() || p.to.as_ref() == Some(me)) && !self.teams.seen.opened.contains(&p.id)).collect()
    }

    /// Everything waiting for the person: unread messages, parcels not opened, tasks not looked at.
    pub(super) fn team_unread_total(&self) -> usize {
        let Some(team) = &self.team else { return 0 };
        let state = &team.state;
        let messages = state.messages.iter().filter(|m| m.from != state.me && visible_to_me(state, m) && !self.teams.seen.read.contains(&m.id)).count();
        messages + self.team_unopened().len() + self.team_waiting_tasks().len()
    }

    // ---------- Commands ----------

    pub(super) fn team_can(&self, act: TeamAct) -> bool {
        let in_team = self.team.is_some();
        let front_in_repo = self.team_front_relative().is_some();
        match act {
            TeamAct::New | TeamAct::Join => !in_team,
            TeamAct::Invite | TeamAct::Leave | TeamAct::SendChanges | TeamAct::NewMemory | TeamAct::ImportMemory | TeamAct::UseRelay => in_team,
            TeamAct::StopRelay => self.team.as_ref().is_some_and(|t| t.relay_in_use()),
            TeamAct::FlagThis | TeamAct::SendFile => in_team && front_in_repo,
            TeamAct::UnflagThis => {
                let Some(team) = &self.team else { return false };
                self.team_front_relative().is_some_and(|r| team.state.flags.iter().any(|f| f.path == r && f.by == team.state.me && !f.automatic))
            }
            TeamAct::SendSelection => in_team && front_in_repo && self.docs[self.active].text.has_selection(),
        }
    }

    pub(super) fn team_switch_on(&self, switch: TeamSwitch) -> bool {
        match switch {
            TeamSwitch::AutoFlags => self.teams.prefs.auto_flags,
            TeamSwitch::ShareFile => self.teams.prefs.share_file,
            TeamSwitch::AcceptAgentTasks => self.team.as_ref().is_some_and(|t| t.state.accept_agent_tasks),
        }
    }

    pub(super) fn team_toggle(&mut self, switch: TeamSwitch) {
        match switch {
            TeamSwitch::AutoFlags => self.teams.prefs.auto_flags = !self.teams.prefs.auto_flags,
            TeamSwitch::ShareFile => self.teams.prefs.share_file = !self.teams.prefs.share_file,
            TeamSwitch::AcceptAgentTasks => {
                let on = !self.team_switch_on(switch);
                self.team_act(Action::AcceptAgentTasks(on));
            }
        }
        self.teams.prefs.save();
    }

    /// My name, as Git knows it, or as the computer's account is called.
    fn team_default_name(&self) -> String {
        let repo = self.teams.repo.clone().or_else(|| self.git.repo.clone());
        crate::git::identity(repo.as_deref()).0.or_else(|| std::env::var("USERNAME").ok()).or_else(|| std::env::var("USER").ok()).unwrap_or_default()
    }

    pub(super) fn team_run(&mut self, act: TeamAct) {
        match act {
            TeamAct::New => {
                let folder = self.teams.repo.clone().or_else(|| self.team_repo_wanted()).and_then(|r| r.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
                self.teams.dialog = Some(TeamDialog::New { team_name: folder, my_name: self.team_default_name(), colour: rgb_of(COLOURS[0]), accept: true, problem: None });
            }
            TeamAct::Join => self.teams.dialog = Some(TeamDialog::Join { code: String::new(), my_name: self.team_default_name(), colour: rgb_of(COLOURS[1]), accept: true, pass: String::new(), problem: None }),
            TeamAct::Invite => self.teams.dialog = Some(TeamDialog::Invite { name: String::new(), code: None, problem: None }),
            TeamAct::Leave => self.teams.dialog = Some(TeamDialog::Leave),
            TeamAct::FlagThis => {
                if let Some(path) = self.team_front_relative() {
                    self.teams.dialog = Some(TeamDialog::Flag { path, note: String::new(), until: Until::Today });
                }
            }
            TeamAct::UnflagThis => {
                if let Some(path) = self.team_front_relative() {
                    self.team_act(Action::Unflag { path });
                }
            }
            TeamAct::SendFile => {
                if let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) {
                    self.team_send_file_ask(&path);
                }
            }
            TeamAct::SendSelection => self.team_send_selection_ask(),
            TeamAct::SendChanges => self.team_send_changes_ask(),
            TeamAct::NewMemory => {
                self.panels.memory = true;
                self.teams.memory.start_new();
            }
            TeamAct::ImportMemory => self.team_import_memory(),
            TeamAct::UseRelay => {
                self.teams.relay_test = None;
                self.teams.relay_tested = None;
                self.teams.dialog = Some(TeamDialog::Relay { pass: String::new() });
            }
            TeamAct::StopRelay => {
                if let Some(team) = &mut self.team {
                    let _ = team.use_relay(None);
                    self.teams.arrival = Some((crate::i18n::tr("No longer using the team's relay: Git carries the news").to_string(), Instant::now()));
                }
            }
        }
    }

    /// The largest file that can be sent now: more while the relay or a direct link is working.
    pub(super) fn team_most_sent(&self) -> usize {
        self.team.as_ref().map_or(crate::team_git::PARCEL_LIMIT, |t| crate::team_engine::most_sent(&t.state.links))
    }

    /// Why something of this size can't be sent now, in words, if it can't.
    fn team_too_big(&self, name: &str, size: usize) -> Option<String> {
        (size > self.team_most_sent()).then(|| crate::team_engine::parcel_refusal(name, size, self.team_most_sent() > crate::team_git::PARCEL_LIMIT)).flatten()
    }

    // ---------- Sending ----------

    /// What a file would be sent as, or why it can't be.
    fn team_file_parcel(&self, path: &Path) -> Result<Sending, String> {
        let relative = self.team_relative(path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // An open file goes as it is in its tab, unsaved edits and all, when it's text.
        let open = self.docs.iter().find(|d| d.path.as_deref() == Some(path) && !d.hex_mode && !d.text.is_disk_backed());
        let bytes = match open {
            Some(doc) if doc.is_modified() => doc.text.encode(&doc.text.format, Lossy::Refuse).map_err(|_| crate::i18n::tr("Save it first: some of its characters can't be written in its encoding.").to_string())?,
            _ => {
                let size = std::fs::metadata(path).map(|m| m.len()).map_err(|e| crate::i18n::tf!("Couldn't read {}: {e}", path.display()))?;
                if let Some(why) = self.team_too_big(&name, usize::try_from(size).unwrap_or(usize::MAX)) {
                    return Err(why);
                }
                std::fs::read(path).map_err(|e| crate::i18n::tf!("Couldn't read {}: {e}", path.display()))?
            }
        };
        if let Some(why) = self.team_too_big(&name, bytes.len()) {
            return Err(why);
        }
        let about = crate::i18n::tf!("{} ({} bytes)", relative.clone().unwrap_or_else(|| name.clone()), bytes.len());
        Ok(Sending { kind: ParcelKind::File, name, path: relative, bytes, about })
    }

    /// Sends a file straight away, to a member or (None) the whole team: from the Explorer's and tabs' menus.
    pub(super) fn team_send_file(&mut self, path: &Path, to: Option<String>) {
        match self.team_file_parcel(path) {
            Ok(sending) => self.team_send(sending, to),
            Err(problem) => self.message("Send", problem),
        }
    }

    fn team_send_file_ask(&mut self, path: &Path) {
        match self.team_file_parcel(path) {
            Ok(sending) => self.teams.dialog = Some(TeamDialog::Send { sending, to: None }),
            Err(problem) => self.message("Send", problem),
        }
    }

    fn team_send_selection_ask(&mut self) {
        if self.no_file() {
            return;
        }
        let doc = &self.docs[self.active];
        let text = doc.text.selection_text();
        if text.is_empty() {
            return self.message("Send the selection", crate::i18n::tr("Select what to send first.").to_string());
        }
        let ((first, _), (last, _)) = doc.text.selection_char_bounds();
        let relative = doc.path.as_deref().and_then(|p| self.team_relative(p));
        let file = doc.path.as_deref().and_then(Path::file_name).map_or_else(|| doc.name(), |n| n.to_string_lossy().into_owned());
        let name = if first == last { crate::i18n::tf!("{file}, line {}", first + 1) } else { crate::i18n::tf!("{file}, lines {}\u{2013}{}", first + 1, last + 1) };
        let bytes = text.into_bytes();
        if let Some(why) = self.team_too_big(&name, bytes.len()) {
            return self.message("Send the selection", why);
        }
        let about = crate::i18n::tf!("{name} ({} bytes)", bytes.len());
        self.teams.dialog = Some(TeamDialog::Send { sending: Sending { kind: ParcelKind::Selection, name, path: relative, bytes, about }, to: None });
    }

    /// My uncommitted changes, as a patch `git apply` takes.
    pub(super) fn team_changes_parcel(&self) -> Result<Sending, String> {
        let root = self.team_root().ok_or_else(|| crate::i18n::tr("This isn't in a team.").to_string())?;
        let patch = crate::git::run(&root, &["diff", "--binary", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "HEAD"]).map_err(|said| crate::i18n::tf!("Git couldn't make the patch: {said}"))?;
        if patch.trim().is_empty() {
            return Err(crate::i18n::tr("There are no uncommitted changes to send (new files are sent once Git knows them: put them in the next commit first).").to_string());
        }
        if let Some(why) = self.team_too_big(crate::i18n::tr("Your changes"), patch.len()) {
            return Err(why);
        }
        let files = crate::team_changes::parse_diff(&patch);
        let branch = self.git.status.as_ref().and_then(|s| s.branch.clone()).unwrap_or_else(|| "changes".to_string());
        let name = format!("{}.patch", crate::team_memory::slug(&format!("changes on {branch}")));
        let list: Vec<&str> = files.keys().map(String::as_str).take(8).collect();
        let more = if files.len() > 8 { crate::i18n::tf!(" and {} more", files.len() - 8) } else { String::new() };
        let about = crate::i18n::tf!("Uncommitted changes to {} file(s): {}{more}", files.len(), list.join(", "));
        Ok(Sending { kind: ParcelKind::Patch, name, path: None, bytes: patch.into_bytes(), about })
    }

    fn team_send_changes_ask(&mut self) {
        match self.team_changes_parcel() {
            Ok(sending) => self.teams.dialog = Some(TeamDialog::Send { sending, to: None }),
            Err(problem) => self.message("Send my uncommitted changes", problem),
        }
    }

    pub(super) fn team_send(&mut self, sending: Sending, to: Option<String>) {
        let Sending { kind, name, path, bytes, .. } = sending;
        self.team_act(Action::Send { to, kind, name, path, bytes });
    }

    // ---------- What arrives, opened ----------

    /// Opens something sent: a file as a compare with my copy (if I have one), a selection in a new tab, a patch to
    /// look at before applying it.
    pub(super) fn team_open_parcel(&mut self, id: &str) {
        let Some(parcel) = self.team.as_ref().and_then(|t| t.state.parcels.iter().find(|p| p.id == id).cloned()) else { return };
        let id = parcel.id.clone();
        self.team_seen(|seen| seen.opened.insert(id));
        let Some(saved) = parcel.saved.clone().filter(|s| s.exists()) else {
            return self.message("Team", crate::i18n::tf!("{} hasn't finished arriving yet.", parcel.name));
        };
        let who = self.team_member_name(&parcel.from);
        match parcel.kind {
            ParcelKind::File => {
                let mine = parcel.path.as_ref().zip(self.teams.repo.as_ref()).map(|(p, root)| root.join(p)).filter(|p| p.is_file());
                match (mine, std::fs::read(&saved)) {
                    (Some(mine), Ok(bytes)) => {
                        let name = crate::i18n::tf!("{who}'s {}", parcel.name);
                        self.open_file_compare_sides(super::compare_host::FileSide::Bytes { name, bytes }, super::compare_host::FileSide::Path(mine));
                    }
                    (None, Ok(_)) => {
                        self.open_path(&saved);
                    }
                    (_, Err(e)) => self.message("Team", crate::i18n::tf!("Couldn't read {}: {e}", saved.display())),
                }
            }
            ParcelKind::Selection => match std::fs::read(&saved) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    self.new_document();
                    let doc = self.doc();
                    doc.text.set_content(text.lines().map(str::to_string).collect());
                    doc.untitled = crate::i18n::tf!("From {who}: {}", parcel.name);
                }
                Err(e) => self.message("Team", crate::i18n::tf!("Couldn't read {}: {e}", saved.display())),
            },
            ParcelKind::Patch => {
                if self.open_path(&saved) {
                    self.doc().set_read_only(true);
                    self.teams.patches.retain(|(p, _)| *p != saved);
                    self.teams.patches.push((saved, parcel.id.clone()));
                }
            }
            ParcelKind::Bundle => {
                self.open_path(&saved);
            }
        }
    }

    /// Checks a patch against my copy (`git apply --check`) and, if it fits and `apply` is asked, applies it.
    pub(super) fn team_apply_patch(&mut self, patch: &Path, apply: bool) {
        let Some(root) = self.teams.repo.clone() else { return };
        let file = patch.display().to_string();
        let said = match crate::git::run(&root, &["apply", "--check", &file]) {
            Err(problem) => (crate::i18n::tf!("It doesn't apply cleanly to your copy: {}", problem.trim()), true),
            Ok(_) if !apply => (crate::i18n::tr("It applies cleanly to your copy.").to_string(), false),
            Ok(_) => match crate::git::run(&root, &["apply", &file]) {
                Ok(_) => {
                    self.after_restore();
                    self.git.refresh();
                    (crate::i18n::tr("Applied to your copy. The changes are uncommitted, for you to look over.").to_string(), false)
                }
                Err(problem) => (crate::i18n::tf!("Git couldn't apply it: {}", problem.trim()), true),
            },
        };
        self.teams.patch_said = Some((patch.to_path_buf(), said.0, said.1));
    }

    fn team_patch_bar(&mut self, ui: &mut Ui) {
        if self.no_file() {
            return;
        }
        let Some(path) = self.docs[self.active].path.clone() else { return };
        let Some((_, id)) = self.teams.patches.iter().find(|(p, _)| *p == path).cloned() else { return };
        let Some(parcel) = self.team.as_ref().and_then(|t| t.state.parcels.iter().find(|p| p.id == id).cloned()) else { return };
        let who = self.team_member_name(&parcel.from);
        let said = self.teams.patch_said.clone().filter(|(p, ..)| *p == path);
        let (mut check, mut apply) = (false, false);
        Panel::top("team-patch").frame(Self::bar_frame()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tf!("Uncommitted changes from {who}, as a patch. Look them over, then apply them to your copy.")).strong());
                check = ui.button(crate::i18n::tr("Check")).on_hover_text(crate::i18n::tr("git apply --check: whether it fits your copy, changing nothing")).clicked();
                apply = ui.button(crate::i18n::tr("Apply")).on_hover_text(crate::i18n::tr("Checks it first, then applies it with git apply. Nothing is committed")).clicked();
                if let Some((_, words, problem)) = &said {
                    ui.label(RichText::new(words).color(if *problem { theme::rainbow_mistake() } else { theme::text_dim() }));
                }
            });
        });
        if check || apply {
            self.team_apply_patch(&path, apply);
        }
    }

    /// Opens a link in a message: the file at its lines in my copy, or a compare if it was sent from a commit whose
    /// version of the file differs from mine.
    pub(super) fn team_open_link(&mut self, link: &CodeLink) {
        let Some(root) = self.teams.repo.clone() else { return };
        let path = root.join(&link.path);
        if let Some(commit) = link.commit.as_deref()
            && let Some(theirs) = crate::git::file_at(&root, commit, &link.path)
            && std::fs::read(&path).is_ok_and(|mine| mine != theirs)
        {
            let short: String = commit.chars().take(8).collect();
            let name = crate::i18n::tf!("{} at {short}", link.path);
            self.open_file_compare_sides(super::compare_host::FileSide::Bytes { name, bytes: theirs }, super::compare_host::FileSide::Path(path));
            return;
        }
        if !path.exists() {
            return self.message("Team", crate::i18n::tf!("{} isn't in your copy.", link.path));
        }
        match link.lines {
            Some((first, _)) => self.go_to_place(&path.display().to_string(), first as usize),
            None => {
                self.open_path(&path);
            }
        }
    }

    /// A link to the selection (or the line the cursor's on) in the file in front, for a message.
    pub(super) fn team_link_to_selection(&self) -> Option<CodeLink> {
        let path = self.team_front_relative()?;
        let text = &self.docs[self.active].text;
        let ((first, _), (last, _)) = text.selection_char_bounds();
        let (first, last) = if text.has_selection() { (first, last) } else { (text.caret_line, text.caret_line) };
        let commit = self.git.status.as_ref().filter(|_| self.git.repo == self.teams.repo).map(|s| s.head.clone()).filter(|h| !h.is_empty());
        Some(CodeLink { path, lines: Some((first as u32 + 1, last as u32 + 1)), commit })
    }

    // ---------- Shared memory ----------

    /// Points Claude Code and Codex at the shared memory, after saying what will change.
    fn team_import_memory(&mut self) {
        let Some(root) = self.team_root() else { return };
        match crate::team_memory::import(&root) {
            Ok(()) => self.message("Shared memory", crate::i18n::tr("Claude Code reads the shared memory through a line in CLAUDE.md, and Codex through a block in AGENTS.md that Limoniter keeps in step. Commit them with the rest when you're ready.").to_string()),
            Err(problem) => self.message("Shared memory", problem),
        }
        self.team_memory_offered(&root);
    }

    fn team_memory_offered(&mut self, root: &Path) {
        if !self.teams.prefs.memory_offered.iter().any(|p| p == root) {
            self.teams.prefs.memory_offered.push(root.to_path_buf());
            self.teams.prefs.save();
        }
    }

    /// The offer, once a repository, to point Claude Code and Codex at the shared memory.
    fn team_memory_offer_bar(&mut self, ui: &mut Ui) {
        let Some(root) = self.team_root() else { return };
        if self.teams.prefs.memory_offered.contains(&root) || crate::team_memory::imported(&root) == (true, true) {
            return;
        }
        let (mut yes, mut no) = (false, false);
        Panel::top("team-memory-offer").frame(Self::bar_frame()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Let Claude Code and Codex read the team's shared memory?")).strong()).on_hover_text(crate::i18n::tr("Adds a line to CLAUDE.md that imports .limoniter/memory/MEMORY.md, and a marked block in AGENTS.md listing the facts, which Limoniter keeps in step. Both are files in the repository, to commit like the rest."));
                yes = ui.button(crate::i18n::tr("Add them")).clicked();
                no = ui.button(crate::i18n::tr("Not now")).clicked();
            });
        });
        if yes {
            self.team_import_memory();
        } else if no {
            self.team_memory_offered(&root);
        }
    }

    // ---------- The boxes ----------

    /// The team's boxes, when one is open.
    pub(super) fn team_windows(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.teams.dialog.take() else { return };
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let keep = match &mut dialog {
            TeamDialog::New { .. } | TeamDialog::Join { .. } => self.team_new_or_join_box(ctx, &mut dialog),
            TeamDialog::Invite { name, code, problem } => self.team_invite_box(ctx, name, code, problem),
            TeamDialog::Leave => self.team_leave_box(ctx),
            TeamDialog::Flag { path, note, until } => self.team_flag_box(ctx, path, note, until),
            TeamDialog::Send { sending, to } => self.team_send_box(ctx, sending, to),
            TeamDialog::Relay { pass } => self.team_relay_box(ctx, pass),
            TeamDialog::Digest { lines } => self.team_digest_box(ctx, lines),
        };
        if keep && !escape && self.teams.dialog.is_none() {
            self.teams.dialog = Some(dialog);
        }
    }

    /// Who I am to the team: my name, and my colour from a row of them (or any, from the picker).
    fn team_me_rows(ui: &mut Ui, my_name: &mut String, colour: &mut [u8; 3]) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("My name:"));
            ui.add(egui::TextEdit::singleline(my_name).desired_width(200.0));
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("My colour:"));
            for choice in COLOURS {
                let rgb = rgb_of(choice);
                let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                ui.painter().rect_filled(rect.shrink(1.0), 3.0, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                if *colour == rgb {
                    ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(2.0, theme::text()), egui::StrokeKind::Inside);
                }
                if response.clicked() {
                    *colour = rgb;
                }
            }
            crate::colour_edit::colour_button_rgb(ui, colour).on_hover_text(crate::i18n::tr("Any colour"));
        });
    }

    fn team_new_or_join_box(&mut self, ctx: &Context, dialog: &mut TeamDialog) -> bool {
        let joining = matches!(dialog, TeamDialog::Join { .. });
        let (mut go, mut cancel) = (false, false);
        let title = if joining { crate::i18n::tr("Join a team") } else { crate::i18n::tr("New team") };
        let repo = self.teams.repo.clone().or_else(|| self.git.repo.clone());
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(460.0);
            let (my_name, colour, accept, problem) = match dialog {
                TeamDialog::New { team_name, my_name, colour, accept, problem } => {
                    ui.label(RichText::new(crate::i18n::tr("A team is for people working on this repository, each in their own copy: you'll see each other's flags, changes and messages, and can send files and give tasks.")).color(theme::text_dim()));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Team name:"));
                        ui.add(egui::TextEdit::singleline(team_name).desired_width(240.0));
                    });
                    (my_name, colour, accept, problem)
                }
                TeamDialog::Join { code, my_name, colour, accept, pass, problem } => {
                    ui.label(RichText::new(crate::i18n::tr("Paste the invite code you were sent. Join from your own copy of the same repository.")).color(theme::text_dim()));
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::multiline(code).hint_text(crate::i18n::tr("limoniter-team:\u{2026}")).desired_rows(3).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    // A team with a relay: my own pass for it, which the invite never carries.
                    if let Some(relay) = crate::team_invite::relay_of(code) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(crate::i18n::tf!("This team has a relay, at {relay}, for quicker news and bigger files. Paste your own pass for it (ask whoever runs the relay), or leave it empty: the team works through Git without it, and you can add it later in Tools, Team, Use a relay.")).color(theme::text_dim()));
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Relay pass:"));
                            ui.add(egui::TextEdit::singleline(pass).password(true).hint_text("limoniter-relay://\u{2026}").desired_width(300.0));
                        });
                    }
                    (my_name, colour, accept, problem)
                }
                _ => return,
            };
            Self::team_me_rows(ui, my_name, colour);
            ui.add_space(4.0);
            ui.checkbox(accept, crate::i18n::tr("May the others' agents give tasks to mine?")).on_hover_text(crate::i18n::tr("Tasks their Claude Code or Codex give go on your task board for your agents. Their messages are always only information; nothing runs because a message asked. You can change this in Tools, Team"));
            match &repo {
                Some(repo) => ui.label(RichText::new(crate::i18n::tf!("For the repository in {}", repo.display())).color(theme::text_faint()).size(12.0)),
                None => ui.label(RichText::new(crate::i18n::tr("Open a folder kept with Git first: a team belongs to a repository.")).color(theme::rainbow_mistake())),
            };
            if let Some(problem) = problem {
                ui.label(RichText::new(problem.as_str()).color(theme::rainbow_mistake()));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                go = ui.add_enabled(repo.is_some() && !my_name.trim().is_empty(), egui::Button::new(if joining { crate::i18n::tr("Join") } else { crate::i18n::tr("Make the team") })).clicked();
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if cancel {
            return false;
        }
        if !go {
            return true;
        }
        let Some(repo) = repo else { return true };
        let outcome = match dialog {
            TeamDialog::New { team_name, my_name, colour, accept, .. } => {
                let me = NewMember { name: my_name.trim().to_string(), colour: colour_from(*colour), utc_offset: my_utc_offset() };
                let name = if team_name.trim().is_empty() { my_name.trim().to_string() } else { team_name.trim().to_string() };
                Team::create(&repo, &name, me).map(|(team, code)| (team, Some(code), *accept))
            }
            TeamDialog::Join { code, my_name, colour, accept, pass, .. } => {
                let me = NewMember { name: my_name.trim().to_string(), colour: colour_from(*colour), utc_offset: my_utc_offset() };
                // A pass that doesn't read is said before anything is joined.
                let pass = if crate::team_invite::relay_of(code).is_some() { pass.trim().to_string() } else { String::new() };
                match (pass.is_empty(), crate::team_relay::RelayPass::parse(&pass)) {
                    (false, Err(why)) => Err(why),
                    _ => Team::join(&repo, code.trim(), me).and_then(|mut team| {
                        if !pass.is_empty() {
                            team.use_relay(Some(&pass))?;
                        }
                        Ok((team, None, *accept))
                    }),
                }
            }
            _ => return false,
        };
        match outcome {
            Ok((team, code, accept)) => {
                self.team_hold_found(&repo, team);
                self.team_act(Action::AcceptAgentTasks(accept));
                self.panels.team = true;
                // A new team's first invite, shown as any other.
                if let Some(code) = code {
                    self.teams.dialog = Some(TeamDialog::Invite { name: String::new(), code: Some(code), problem: None });
                }
                false
            }
            Err(problem) => {
                if let TeamDialog::New { problem: p, .. } | TeamDialog::Join { problem: p, .. } = dialog {
                    *p = Some(problem);
                }
                true
            }
        }
    }

    /// Tools › Team › Use a relay: my pass pasted, tested with the relay's hello, and then used.
    fn team_relay_box(&mut self, ctx: &Context, pass: &mut String) -> bool {
        if let Some((tested, job)) = &self.teams.relay_test
            && let Ok(result) = job.try_recv()
        {
            self.teams.relay_tested = Some((tested.clone(), result));
            self.teams.relay_test = None;
        }
        let typed = pass.trim().to_string();
        let address = self.team.as_ref().and_then(|t| t.relay_address());
        let in_use = self.team.as_ref().is_some_and(|t| t.relay_in_use());
        let testing = self.teams.relay_test.is_some();
        let answer = self.teams.relay_tested.as_ref().filter(|(text, _)| *text == typed).map(|(_, answer)| answer.clone());
        let passed = matches!(answer, Some(Ok(_)));
        let (mut test, mut use_it, mut cancel) = (false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Use a relay")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new(crate::i18n::tr("A relay passes the team's news on as soon as it's sent, keeps it for whoever is offline, and lets members connect to each other directly, for files up to 50 MB. It only ever sees sealed envelopes, which it can't open. Git carries on as well, whatever happens to the relay.")).color(theme::text_dim()));
            if let Some(address) = &address {
                ui.label(RichText::new(crate::i18n::tf!("The team's relay: {address}")).color(theme::text_faint()).size(12.0));
            }
            ui.add_space(4.0);
            ui.label(crate::i18n::tr("Your own pass for it, from whoever runs the relay:"));
            ui.add(egui::TextEdit::singleline(pass).password(true).hint_text("limoniter-relay://\u{2026}").desired_width(f32::INFINITY));
            if testing {
                ui.label(RichText::new(crate::i18n::tr("Asking the relay\u{2026}")).color(theme::text_dim()));
            } else if let Some(answer) = &answer {
                match answer {
                    Ok(words) => ui.label(RichText::new(words.as_str()).color(theme::accent())),
                    Err(why) => ui.add(egui::Label::new(RichText::new(why.as_str()).color(theme::rainbow_mistake())).wrap()),
                };
            }
            if in_use {
                ui.label(RichText::new(crate::i18n::tr("You're using a relay now: a new pass takes the old one's place.")).color(theme::text_faint()).size(12.0));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                test = ui.add_enabled(!testing && !typed.is_empty(), egui::Button::new(crate::i18n::tr("Test"))).on_hover_text(crate::i18n::tr("Asks the relay who it is, with your pass")).clicked();
                use_it = ui.add_enabled(passed, egui::Button::new(crate::i18n::tr("Use this relay"))).on_disabled_hover_text(crate::i18n::tr("Test the pass first")).clicked();
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if test {
            match crate::team_relay::RelayPass::parse(&typed) {
                Ok(parsed) => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::team_relay::hello(&parsed).map(|hello| hello.words()));
                    });
                    self.teams.relay_test = Some((typed.clone(), rx));
                    self.teams.relay_tested = None;
                }
                Err(why) => self.teams.relay_tested = Some((typed.clone(), Err(why))),
            }
        }
        if testing || test {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if use_it && let Some(team) = &mut self.team {
            match team.use_relay(Some(&typed)) {
                Ok(()) => {
                    self.teams.relay_tested = None;
                    self.panels.team = true;
                    return false;
                }
                Err(why) => self.teams.relay_tested = Some((typed, Err(why))),
            }
        }
        if cancel {
            self.teams.relay_test = None;
            self.teams.relay_tested = None;
            return false;
        }
        true
    }

    /// What arrived while the person was away, in a few lines.
    fn team_digest_box(&mut self, ctx: &Context, lines: &[String]) -> bool {
        let (mut close, mut open) = (false, false);
        crate::fit::Dialog::new(crate::i18n::tr("While you were away")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(460.0);
            for line in lines {
                ui.add(egui::Label::new(format!("\u{2022} {line}")).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                open = ui.button(crate::i18n::tr("Open the Team panel")).clicked();
                close = ui.button(crate::i18n::tr("Close")).clicked();
            });
        });
        if open {
            self.panels.team = true;
        }
        !(open || close)
    }

    /// A team just made or joined, for this repository (followed as usual from now on).
    fn team_hold_found(&mut self, repo: &Path, team: Team) {
        self.team_take(repo, team);
        self.teams.open_problem = None;
    }

    fn team_invite_box(&mut self, ctx: &Context, name: &mut String, code: &mut Option<String>, problem: &mut Option<String>) -> bool {
        let (mut make, mut close, mut copy) = (false, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Invite someone")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(480.0);
            match code {
                None => {
                    ui.label(RichText::new(crate::i18n::tr("An invite code lets one person join the team, from their own copy of this repository.")).color(theme::text_dim()));
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Their name:"));
                        ui.add(egui::TextEdit::singleline(name).desired_width(200.0));
                    });
                    if let Some(problem) = problem {
                        ui.label(RichText::new(problem.as_str()).color(theme::rainbow_mistake()));
                    }
                    ui.horizontal(|ui| {
                        make = ui.add_enabled(!name.trim().is_empty(), egui::Button::new(crate::i18n::tr("Make the code"))).clicked();
                        close = ui.button(crate::i18n::tr("Cancel")).clicked();
                    });
                }
                Some(code) => {
                    let whom = if name.trim().is_empty() { crate::i18n::tr("the person joining").to_string() } else { name.trim().to_string() };
                    ui.label(RichText::new(crate::i18n::tf!("This code is a secret. Whoever has it can join the team and read everything in it, so send it to {whom} privately (a direct message, not a shared channel, an email list or a commit), and only to them.")).strong().color(theme::rainbow_mistake()));
                    ui.add_space(4.0);
                    let mut shown = code.clone();
                    ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(3).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    ui.label(RichText::new(crate::i18n::tf!("{whom} pastes it in File, Open a link, Join a team with an invite. It works once.")).color(theme::text_dim()));
                    ui.horizontal(|ui| {
                        copy = ui.button(crate::i18n::tr("Copy")).clicked();
                        close = ui.button(crate::i18n::tr("Close")).clicked();
                    });
                }
            }
        });
        if copy && let Some(code) = code {
            ctx.copy_text(code.clone());
        }
        if make && let Some(team) = &mut self.team {
            match team.invite(name.trim()) {
                Ok(made) => *code = Some(made),
                Err(said) => *problem = Some(said),
            }
        }
        !close
    }

    fn team_leave_box(&mut self, ctx: &Context) -> bool {
        let name = self.team.as_ref().map(|t| t.state.name.clone()).unwrap_or_default();
        let (mut leave, mut cancel) = (false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Leave team")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(crate::i18n::tf!("Leave \u{201C}{name}\u{201D} on this computer? You'll stop seeing the others' flags and messages here. The repository and the shared memory in it stay as they are. To come back, someone sends you a new invite."));
            ui.horizontal(|ui| {
                leave = ui.button(crate::i18n::tr("Leave")).clicked();
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if leave {
            if let Some(team) = self.team.take()
                && let Err(why) = team.leave()
            {
                self.message("Leave team", crate::i18n::tf!("Limoniter couldn't forget everything about the team on this computer: {why}"));
            }
            if let Some(repo) = self.teams.repo.clone() {
                // What was seen of it goes too.
                if let Some(file) = Seen::file(&repo) {
                    let _ = std::fs::remove_file(file);
                }
            }
            self.teams.seen_changed = false;
            self.team_reset();
            self.teams.held = false;
            return false;
        }
        !cancel
    }

    fn team_flag_box(&mut self, ctx: &Context, path: &str, note: &mut String, until: &mut Until) -> bool {
        let (mut flag, mut cancel) = (false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Flag as working on")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(path).monospace());
            ui.label(RichText::new(crate::i18n::tr("The others see it beside the file's name, and a note if they edit it. It never stops anyone.")).color(theme::text_dim()));
            let field = ui.add(egui::TextEdit::singleline(note).hint_text(crate::i18n::tr("What you're doing: refactoring the parser")).desired_width(f32::INFINITY));
            if !field.has_focus() && note.is_empty() {
                field.request_focus();
            }
            ui.horizontal(|ui| {
                ui.radio_value(until, Until::Hour, crate::i18n::tr("For an hour"));
                ui.radio_value(until, Until::Today, crate::i18n::tr("Today"));
                ui.radio_value(until, Until::Unflagged, crate::i18n::tr("Until I unflag it"));
            });
            ui.horizontal(|ui| {
                flag = ui.button(crate::i18n::tr("Flag")).clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if flag {
            self.team_flag(path, note, *until);
            return false;
        }
        !cancel
    }

    /// Flags a file for the others to see.
    pub(super) fn team_flag(&mut self, path: &str, note: &str, until: Until) {
        let until = match until {
            Until::Hour => Some(SystemTime::now() + Duration::from_secs(3600)),
            Until::Today => Some(crate::team_tools::end_of_today()),
            Until::Unflagged => None,
        };
        self.team_act(Action::Flag { path: path.to_string(), note: note.trim().to_string(), until });
    }

    fn team_send_box(&mut self, ctx: &Context, sending: &Sending, to: &mut Option<String>) -> bool {
        let others = self.team_others();
        let (mut send, mut cancel) = (false, false);
        let title = match sending.kind {
            ParcelKind::Patch => crate::i18n::tr("Send my uncommitted changes"),
            ParcelKind::Selection => crate::i18n::tr("Send the selection"),
            _ => crate::i18n::tr("Send"),
        };
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(&sending.about).color(theme::text_dim()));
            ui.add_space(4.0);
            ui.label(crate::i18n::tr("To:"));
            ui.radio_value(to, None, crate::i18n::tr("The whole team"));
            for member in &others {
                ui.radio_value(to, Some(member.id.clone()), member.name.as_str());
            }
            if sending.kind == ParcelKind::Patch {
                ui.label(RichText::new(crate::i18n::tr("They see it before applying it to their copy; nothing of yours is committed or pushed.")).color(theme::text_faint()).size(12.0));
            }
            ui.horizontal(|ui| {
                send = ui.button(crate::i18n::tr("Send")).clicked();
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if send {
            self.team_send(sending.clone(), to.clone());
            return false;
        }
        !cancel
    }

    // ---------- The Explorer's and tabs' menus ----------

    /// Does what was chosen in a file's right-click menu (the Explorer's or a tab's; see `team_view::file_menu`).
    pub(super) fn team_file_act(&mut self, act: team_view::FileAct) {
        match act {
            team_view::FileAct::Flag(path) => {
                if let Some(path) = self.team_relative(&path) {
                    self.teams.dialog = Some(TeamDialog::Flag { path, note: String::new(), until: Until::Today });
                }
            }
            team_view::FileAct::Unflag(path) => {
                if let Some(path) = self.team_relative(&path) {
                    self.team_act(Action::Unflag { path });
                }
            }
            team_view::FileAct::Send(path, to) => self.team_send_file(&path, to),
        }
    }

    // ---------- The screenshot's demo ----------

    /// A step before a screenshot: a loopback team with Pavel and some made-up activity, in a small repository made
    /// for it. The value says what to show: "panel", "flagged", "overlap" or "memory".
    pub(super) fn team_demo_step(&mut self, value: &str) {
        let root = std::env::temp_dir().join(format!("limoniter-team-demo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(root.join("src"));
        let git = |args: &[&str]| {
            let _ = crate::git::run(&root, args);
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "jolyon@example.com"]);
        git(&["config", "user.name", "Jolyon"]);
        let parser: String = (1..=80).map(|n| if n % 10 == 1 { format!("// Part {} of the parser.\n", n / 10 + 1) } else { format!("fn step_{n}(input: &str) -> usize {{ input.len() + {n} }}\n") }).collect();
        let _ = std::fs::write(root.join("src/parser.rs"), &parser);
        let _ = std::fs::write(root.join("src/lexer.rs"), "pub fn tokens(text: &str) -> Vec<&str> {\n    text.split_whitespace().collect()\n}\n");
        let _ = std::fs::write(root.join("src/main.rs"), "mod lexer;\nmod parser;\n\nfn main() {\n    println!(\"Hello\");\n}\n");
        let _ = std::fs::write(root.join("README.md"), "# Demo\n\nA small project for the team demo.\n");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "Start"]);
        let me = Member { id: "jolyon".into(), name: "Jolyon".into(), colour: 0x3366CC, utc_offset: 0 };
        let pavel = Member { id: "pavel".into(), name: "Pavel".into(), colour: 0xCC3333, utc_offset: 120 };
        let maria = Member { id: "maria".into(), name: "Maria".into(), colour: 0x2E9E5B, utc_offset: 60 };
        self.team_hold(&root, Team::loopback("Limoniter", me, vec![pavel, maria]));
        self.teams.accepting.insert("pavel".into(), true);
        self.team_act(Action::AcceptAgentTasks(true));
        self.teams.prefs.memory_offered.push(root.clone());
        let ago = |minutes: u64| SystemTime::now() - Duration::from_secs(minutes * 60);
        self.team_pretend("pavel", Action::Presence(Presence { online: true, status: Status::Focused, branch: "parser-rewrite".into(), ahead: 3, behind: 1, file: Some("src/parser.rs".into()), last_seen: None, accepts_agent_tasks: true, direct: None }));
        self.team_pretend("maria", Action::Presence(Presence { online: false, status: Status::Away, branch: "main".into(), ..Presence::default() }));
        self.team_pretend("pavel", Action::Flag { path: "src/parser.rs".into(), note: "refactoring the parser".into(), until: None });
        self.team_pretend("maria", Action::Flag { path: "README.md".into(), note: "new install steps".into(), until: None });
        self.team_act(Action::Flag { path: "src/lexer.rs".into(), note: "Unicode words".into(), until: None });
        if let Some(team) = &mut self.team {
            for flag in &mut team.state.flags {
                flag.since = if flag.by == "pavel" { ago(20) } else { ago(45) };
            }
        }
        let link = CodeLink { path: "src/parser.rs".into(), lines: Some((12, 18)), commit: None };
        self.team_pretend("pavel", Action::Message { to: None, text: "Morning! I'm taking the parser apart today; shout if you need it.".into(), links: Vec::new(), agent: None });
        self.team_act(Action::Message { to: None, text: "Fine by me. I'm in the lexer.".into(), links: Vec::new(), agent: None });
        self.team_pretend("pavel", Action::Message { to: Some("jolyon".into()), text: "The tokens from lexer.rs come here; does this look right to you?".into(), links: vec![link], agent: None });
        self.team_pretend("pavel", Action::Message { to: None, text: "Tests pass on Windows after the parser change (cargo test, 1,204 passed).".into(), links: Vec::new(), agent: Some("Claude Code 1".into()) });
        if let Some(team) = &mut self.team {
            let count = team.state.messages.len() as u64;
            for (n, message) in team.state.messages.iter_mut().enumerate() {
                message.sent = ago((count - n as u64) * 7);
            }
        }
        let inbox = root.join(".git").join("limoniter-demo-inbox");
        let _ = std::fs::create_dir_all(&inbox);
        let theirs = inbox.join("lexer.rs");
        let _ = std::fs::write(&theirs, "pub fn tokens(text: &str) -> Vec<&str> {\n    text.split(char::is_whitespace).filter(|t| !t.is_empty()).collect()\n}\n");
        self.team_pretend("pavel", Action::Send { to: Some("jolyon".into()), kind: ParcelKind::File, name: "lexer.rs".into(), path: Some("src/lexer.rs".into()), bytes: Vec::new() });
        self.team_pretend("pavel", Action::Send { to: None, kind: ParcelKind::Patch, name: "changes-on-parser-rewrite.patch".into(), path: None, bytes: Vec::new() });
        if let Some(team) = &mut self.team {
            for parcel in &mut team.state.parcels {
                parcel.saved = Some(if parcel.kind == ParcelKind::File { theirs.clone() } else { inbox.join("changes.patch") });
            }
        }
        self.team_pretend("pavel", Action::Task { to: "jolyon".into(), title: "Check the lexer splits on every kind of space".into(), details: String::new(), by_agent: None });
        // Shared memory, with one of Pavel's facts arriving.
        let fact = |name: &str, description: &str, by: &str, text: &str| crate::team_memory::Entry { file: format!("{}.md", crate::team_memory::slug(name)), name: name.into(), description: description.into(), by: by.into(), date: "2026-12-09 10:15".into(), text: text.into() };
        let _ = crate::team_memory::save(&root, &fact("Build needs NASM 2.16", "Older NASM drops a section without a word", "Pavel (Claude Code 1)", "Use NASM 2.16 or later for the Amiga build: 2.15 drops the BSS section and the program crashes on start."));
        let _ = crate::team_memory::save(&root, &fact("Line endings", "LF everywhere, even on Windows", "Jolyon", "The repository keeps LF line endings; .gitattributes says so. Set core.autocrlf to false."));
        let release = crate::team_memory::render(&fact("Release on Fridays", "Tag releases on Fridays only", "Pavel", "Releases are tagged on Fridays, after the Windows tests pass on both machines."));
        self.team_pretend("pavel", Action::Memory { file: "release-on-fridays.md".into(), text: release });
        self.team_arrivals();
        let parser_path = root.join("src/parser.rs");
        match value {
            "flagged" | "overlap" => {
                self.open_path(&parser_path);
                // My edit in the parser, in lines Pavel is changing too.
                let mut lines: Vec<String> = parser.lines().map(str::to_string).collect();
                for line in lines.iter_mut().take(26).skip(21) {
                    *line = line.replace("input.len()", "input.chars().count()");
                }
                let _ = std::fs::write(&parser_path, lines.join("\n") + "\n");
                self.team_read_changes_now();
                self.team_pretend("pavel", Action::Changed(vec![Changed { path: "src/parser.rs".into(), by: String::new(), lines: vec![(18, 30), (60, 64)], base: String::new() }]));
                self.reload_front_from_disk();
                if value == "flagged" {
                    self.teams.dismissed_overlaps.insert(("src/parser.rs".into(), "pavel".into(), vec![(18, 30)]));
                    self.doc().text.go_to("24");
                    self.type_at_cursor(" ");
                } else {
                    self.doc().text.go_to("24");
                }
            }
            "memory" => {
                self.panels.memory = true;
                self.teams.memory.selected = Some("build-needs-nasm-2-16.md".into());
                self.open_path(&root.join("README.md"));
            }
            // Tools › Team › Use a relay, with a pass that has just answered its test.
            "relay" => {
                self.panels.team = true;
                self.open_path(&parser_path);
                let pass = "limoniter-relay://203.0.113.7:7457/?pass=k7Qx9fDemo&fp=4f1a00000000000000000000000000000000000000000000000000000000009c".to_string();
                let hello = crate::team_relay::Hello { version: "0.22.0".into(), iroh_relay: None, limits: crate::team_relay::Limits { envelope: Some(96 << 20), days: Some(14) } };
                self.teams.relay_tested = Some((pass.clone(), Ok(hello.words())));
                self.teams.dialog = Some(TeamDialog::Relay { pass });
            }
            // The relay in use: the panel's footer with each link working.
            "relay-on" => {
                self.panels.team = true;
                self.open_path(&parser_path);
                if let Some(team) = &mut self.team {
                    let _ = team.use_relay(Some("limoniter-relay://203.0.113.7:7457/?pass=k7Qx9fDemo"));
                    // A quiet morning, so the footer fits in the picture.
                    team.state.messages.clear();
                    team.state.parcels.clear();
                    team.state.tasks.clear();
                }
            }
            // Back after three hours: what arrived meanwhile.
            "digest" => {
                self.panels.team = true;
                self.open_path(&parser_path);
                self.team_came_back(ago(180), SystemTime::now());
            }
            _ => {
                self.panels.team = true;
                self.teams.panel.talking_to = None;
                self.open_path(&parser_path);
            }
        }
        self.teams.dirty = true;
    }

    /// The file in front read again from the disk, after the demo changed it.
    fn reload_front_from_disk(&mut self) {
        if let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) {
            let index = self.active;
            self.close_tab(index);
            self.open_path(&path);
        }
    }
}
