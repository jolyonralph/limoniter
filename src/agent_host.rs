//! The window's side of the AI agents panel (View, Panels, AI agents; Tools): the sessions as tabs in a side panel,
//! starting one (a box to choose how), taking a past one up again, and what only the window can do for a session:
//! show an edit it asks to make as a review to accept or reject, and mark the files it changes as its own.

use super::*;
use crate::agent_logs::{self, Past};
use crate::agent_panel::{self, Act, Tab};
use crate::agent_session::{Answer, Event, Mode, ModelChoice, PermissionKind, Session, Tool, ToolKind};
use crate::review::Decision;
use crate::agent_wsl::{self, Paths, Place, Remembered};
use std::sync::mpsc::Receiver;

/// How the person wants a new session.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    pub tool: Tool,
    pub mode: Mode,
    /// A model's `value`, "default" for the tool's own choice.
    pub model: String,
    /// An effort, or empty for the tool's own.
    pub effort: String,
    /// The WSL distribution to run the tool in, or None for this computer's own.
    pub place: Option<String>,
    /// The session works in a copy of its own (a Git worktree), and what to do with changes not yet committed.
    pub separate: bool,
    pub carry: crate::agent_worktree::Carry,
    /// What the copy's branch is named after.
    pub task: String,
    /// agent22: the account it runs on (a name from the list of accounts), empty for the person's usual one.
    pub profile: String,
    /// agent22: MCP servers started switched off (Codex, where that means starting it again).
    pub mcp_off: Vec<String>,
    /// Approve by rule and the limits, as they are set for the session, and the account they were last filled in from.
    pub rules: crate::agent_rules::Rules,
    pub budget: crate::agent_limits::Budget,
    pub kept_for: Option<(Tool, String)>,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { tool: Tool::Claude, mode: Mode::Ask, model: "default".into(), effort: String::new(), place: None, separate: false, carry: Default::default(), task: String::new(), profile: String::new(), mcp_off: Vec::new(), rules: Default::default(), budget: Default::default(), kept_for: None }
    }
}

/// A change a session asked to make, shown for review while it waits.
struct OpenReview {
    /// The session's tab number.
    session: u64,
    request: String,
    tab: u64,
    proposed: String,
    path: PathBuf,
    decisions: Receiver<Decision>,
}

/// The project's files, for `@` to name, found on a thread of their own.
type FileList = Arc<Mutex<Option<(PathBuf, Arc<Vec<String>>)>>>;

pub(super) struct State {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub(super) next_number: u64,
    /// The box for a new session is open, with these choices.
    pub dialog: Option<Choice>,
    /// What's been chosen before, offered again.
    pub(super) last: Choice,
    /// The models the tool has said it has, kept for the next box.
    models: Vec<ModelChoice>,
    probing: Option<Receiver<Result<Vec<ModelChoice>, String>>>,
    probed: bool,
    /// The same for Codex.
    codex_models: Vec<ModelChoice>,
    codex_probing: Option<Receiver<Result<Vec<ModelChoice>, String>>>,
    codex_probed: bool,
    /// What the editor shows, kept for the prompts (prompt20).
    pub(super) prompt: super::agent_prompt_host::Host,
    /// Codex's logs are followed for the project in this folder.
    codex_watching: Option<PathBuf>,
    reviews: Vec<OpenReview>,
    /// Past sessions of the project, listed when asked for.
    past: Option<(PathBuf, Vec<Past>)>,
    showing_past: bool,
    files: FileList,
    scanning: Option<PathBuf>,
    /// The program that is Claude Code, and what goes before its own arguments. Tests put a stand-in here.
    pub program: (String, Vec<String>),
    /// The same for Codex.
    pub codex_program: (String, Vec<String>),
    /// `wsl.exe`, and what goes before its own arguments (a test's stand-in).
    pub wsl_program: (String, Vec<String>),
    /// Where the tools are in WSL, found on a thread of their own.
    pub found: Option<Found>,
    locating: Option<Receiver<Found>>,
    /// Where each tool was last run from.
    remembered: Remembered,
    /// Sessions in copies of their own, and reviews by the other tool.
    pub(super) wt: agent_worktree_host::WtState,
    /// The team's views: the Tasks view, the claim row.
    pub team_ui: super::agent_team_host::TeamUi,
    /// Plans in tabs, and a rewind under way.
    pub(super) flow: super::agent_flow_host::FlowState,
    /// Signing in and out (account20).
    pub(super) account: super::agent_account_host::AccountState,
    /// Adding and removing MCP servers, and Codex's restarts (agent22).
    pub(super) mcp: super::agent_mcp_host::McpHostState,
    /// The accounts, as named profiles (agent22).
    pub profiles: crate::agent_profile::Profiles,
    /// The environment variables given to the sessions (tokens and passwords): never shown or logged.
    pub env: crate::agent_env::Store,
    /// Where the accounts' folders are made, in place of Limoniter's data folder (a test's own).
    pub profile_root: Option<PathBuf>,
    /// Running as another user: the passwords kept for this run, and the boxes (runas24).
    pub(super) runas: super::agent_runas_host::RunasState,
    /// The window of investigation notes, and where the next disassembly comes from.
    pub(super) notes: super::agent_notes_host::NotesUi,
    /// The Rebuild window (rebuild_host.rs).
    pub(super) rebuild: super::rebuild_host::RebuildUi,
}

/// What looking in the WSL distributions found.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Found {
    pub claude: Vec<Place>,
    pub codex: Vec<Place>,
    /// The address WSL reaches Windows by, if it has one of its own (not with mirrored networking).
    pub gateway: Option<std::net::IpAddr>,
}

impl Default for State {
    fn default() -> Self {
        State {
            tabs: Vec::new(),
            active: 0,
            next_number: 1,
            dialog: None,
            last: Choice::default(),
            models: Vec::new(),
            probing: None,
            probed: false,
            codex_models: Vec::new(),
            codex_probing: None,
            codex_probed: false,
            prompt: Default::default(),
            codex_watching: None,
            reviews: Vec::new(),
            past: None,
            showing_past: false,
            files: Arc::new(Mutex::new(None)),
            scanning: None,
            program: ("claude".to_string(), Vec::new()),
            codex_program: ("codex".to_string(), Vec::new()),
            wsl_program: ("wsl.exe".to_string(), Vec::new()),
            found: None,
            locating: None,
            remembered: Remembered::load(),
            wt: Default::default(),
            team_ui: Default::default(),
            flow: Default::default(),
            account: Default::default(),
            mcp: Default::default(),
            profiles: crate::agent_profile::Profiles::load(),
            env: crate::agent_env::Store::load(),
            profile_root: None,
            runas: Default::default(),
            notes: Default::default(),
            rebuild: Default::default(),
        }
    }
}

/// The folder a past session's log names, as the tool that kept it wrote it: WSL's form for one kept in WSL.
fn log_folder_of(past: &Past, folder: &Path) -> PathBuf {
    match &past.wsl {
        Some(distribution) => PathBuf::from(Paths::new(distribution, folder).linux_folder()),
        None => folder.to_path_buf(),
    }
}

/// The folders not looked into for `@` names.
const SKIPPED: [&str; 6] = [".git", "target", "node_modules", ".hg", ".svn", "__pycache__"];
const MOST_FILES: usize = 20_000;

/// The files under a folder as paths relative to it, for naming in a message.
pub(super) fn project_files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                    stack.push(entry.path());
                }
            } else if kind.is_file()
                && let Ok(relative) = entry.path().strip_prefix(root)
            {
                found.push(relative.display().to_string().replace('\\', "/"));
                if found.len() >= MOST_FILES {
                    return found;
                }
            }
        }
    }
    found
}

impl Limoniter {
    /// The folder a session works in: the project's, or the folder of the file in front.
    pub(super) fn agent_folder(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| p.folder()).or_else(|| self.docs.get(self.active).and_then(|d| d.path.as_deref()).and_then(Path::parent).map(Path::to_path_buf)).or_else(|| std::env::current_dir().ok())
    }

    /// Opens the box for a new session.
    pub(super) fn agent_new_session_box(&mut self) {
        self.panels.agents = true;
        let mut choice = self.agents.last.clone();
        choice.profile = self.agents.profiles.chosen(choice.tool).to_string();
        choice.kept_for = None;
        self.agents.dialog = Some(choice);
        self.worktree_forget_offer();
    }

    /// Starts a session on the program, in `folder`, and puts it in front.
    pub(super) fn agent_start(&mut self, ctx: &Context, folder: &Path, choice: &Choice, resume: Option<&Past>) -> Result<(), String> {
        let (folder_made, worktree) = self.worktree_for_start(folder, choice, resume.is_some())?;
        let folder = folder_made.as_path();
        let wake = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake.request_repaint());
        let model = Some(choice.model.clone()).filter(|m| m != "default");
        let effort = Some(choice.effort.clone()).filter(|e| !e.is_empty());
        // The person's own variables (tokens and so on). In WSL the account's folder is set by what runs the program,
        // but these go in `wsl.exe`'s own environment and are passed on by WSLENV, so no value is on a command line.
        let mut extra = self.agent_extra_env(choice.tool, &choice.profile);
        if let Some(token) = self.runas_mcp_token(choice) {
            extra.push((crate::agent_claude::MCP_TOKEN_VAR.to_string(), token));
        }
        let (program, prefix, wsl, env, runas) = match self.runas_launch(choice.tool, &choice.profile, choice.place.as_deref(), folder, &extra) {
            Some(ready) => {
                let ready = ready?;
                (ready.program, ready.prefix, ready.wsl, ready.env, Some(ready.launch))
            }
            None => {
                let env = self.profile_env(choice.tool, choice.place.as_deref(), &choice.profile);
                let (program, prefix, wsl) = self.agent_command_env(choice.tool, choice.place.as_deref(), folder, &env)?;
                let env = if wsl.is_some() { crate::agent_wsl::through_wslenv(&extra, std::env::var("WSLENV").ok().as_deref()) } else { env.into_iter().chain(extra).collect() };
                crate::agent_profile::prepare(&env);
                (program, prefix, wsl, env, None)
            }
        };
        let name = self.team_new_handle(choice.tool);
        let (handle, known) = match choice.tool {
            Tool::Claude => {
                // Tried with Claude Code 2.1.332 and Limoniter's own IDE server: a `claude -p` session didn't connect to it,
                // with `--ide`, the port in CLAUDE_CODE_SSE_PORT and a matching lock file, so no port is passed (see NOTES).
                let ide_port = None;
                let options = crate::agent_claude::Options { program, prefix, folder: folder.to_path_buf(), mode: choice.mode, model, effort, resume: resume.map(|p| p.id.clone()), ide_port, mcp: self.team_mcp("127.0.0.1", &name).filter(|_| wsl.is_none()), wsl, env, runas: runas.clone(), wake };
                (crate::agent_claude::start_with(options, &self.flow_more_arguments())?, self.agents.models.clone())
            }
            Tool::Codex => {
                // Limoniter's tools go to this one thread as its own settings: the person's config.toml isn't touched.
                // From WSL they are reached by the address WSL has for Windows, when it has one.
                let host = match (&wsl, self.agents.found.as_ref().and_then(|f| f.gateway)) {
                    (Some(_), Some(address)) => address.to_string(),
                    _ => "127.0.0.1".to_string(),
                };
                let mcp = self.team_mcp(&host, &name);
                let options = crate::agent_codex::Options { program, prefix, folder: folder.to_path_buf(), mode: choice.mode, model, effort, resume: resume.map(|p| p.id.clone()), mcp, wsl, env, mcp_off: choice.mcp_off.clone(), runas: runas.clone(), wake };
                (crate::agent_codex::start(options)?, self.agents.codex_models.clone())
            }
        };
        let mut session = Session::new(choice.tool, folder, handle);
        self.flow_attach(&mut session, folder);
        self.team_join(&mut session, &name);
        session.mode = choice.mode;
        session.chosen_model = Some(choice.model.clone());
        session.effort = Some(choice.effort.clone()).filter(|e| !e.is_empty());
        session.models = known;
        session.place = choice.place.clone();
        session.profile = choice.profile.clone();
        session.runas = runas.map(|r| r.user);
        session.mcp_off = choice.mcp_off.clone();
        session.rules = choice.rules.clone();
        session.budget = choice.budget;
        // What the choices were is what the account starts with next time.
        crate::agent_rules::with_store(|store| {
            store.set(choice.tool, &choice.profile, crate::agent_rules::Kept { rules: choice.rules.clone(), budget: choice.budget });
            store.save();
        });
        if let Some(past) = resume {
            // The same conversation taken up again has already used what it used before, so a limit isn't got round by restarting.
            session.carry(crate::agent_limits::used_by(session.ledger_file.as_deref(), &past.id));
            session.items = match past.tool {
                // A log from WSL names its files as WSL does, so they're shortened against the folder in that form.
                Tool::Claude => agent_logs::transcript(&past.path, &log_folder_of(past, folder)),
                Tool::Codex => crate::agent_codex_logs::transcript(&past.path, &log_folder_of(past, folder)),
            };
            session.title = past.title.clone();
            session.session_id = Some(past.id.clone());
        }
        self.flow_restarted(&mut session);
        if let Some(user) = &session.runas {
            let said = crate::i18n::tf!("This session runs as the user {}. It can only touch what that user can, and its sign-in and settings are theirs.", user);
            if !session.items.iter().any(|item| matches!(item, crate::agent_session::Item::Notice(text) if *text == said)) {
                session.items.insert(0, crate::agent_session::Item::Notice(said));
            }
        }
        let number = self.agents.next_number;
        self.agents.next_number += 1;
        let mut tab = Tab::new(session, number);
        tab.worktree = worktree;
        self.agents.tabs.push(tab);
        self.agents.active = self.agents.tabs.len() - 1;
        self.agents.last = choice.clone();
        self.agents.last.task.clear();
        self.agents.last.mcp_off.clear();
        self.agents.last.carry = Default::default();
        let place = Some(choice.place.clone().unwrap_or_default());
        match choice.tool {
            Tool::Claude => self.agents.remembered.claude = place,
            Tool::Codex => self.agents.remembered.codex = place,
        }
        self.agents.remembered.save();
        self.panels.agents = true;
        Ok(())
    }

    /// Where a tool can be run from: this computer's own if it's there, and each WSL distribution that has it.
    pub(super) fn agent_places(&self, tool: Tool) -> Vec<Place> {
        let (program, prefix) = match tool {
            Tool::Claude => &self.agents.program,
            Tool::Codex => &self.agents.codex_program,
        };
        let mut places = Vec::new();
        if !prefix.is_empty() || assistant::installed(program) {
            places.push(Place { distribution: None, program: program.clone() });
        }
        if let Some(found) = &self.agents.found {
            places.extend(match tool {
                Tool::Claude => found.claude.iter().cloned(),
                Tool::Codex => found.codex.iter().cloned(),
            });
        }
        places
    }

    /// What to run to start a tool in a place, in `folder`: the program, what goes before its arguments, and for
    /// WSL how paths are translated.
    pub(super) fn agent_command(&self, tool: Tool, distribution: Option<&str>, folder: &Path) -> Result<(String, Vec<String>, Option<Paths>), String> {
        self.agent_command_env(tool, distribution, folder, &[])
    }

    /// [`Self::agent_command`], with environment for the tool. In WSL it is made part of what runs the tool; on this
    /// computer the caller sets it on the process.
    pub(super) fn agent_command_env(&self, tool: Tool, distribution: Option<&str>, folder: &Path, env: &[(String, String)]) -> Result<(String, Vec<String>, Option<Paths>), String> {
        let (program, prefix) = match tool {
            Tool::Claude => self.agents.program.clone(),
            Tool::Codex => self.agents.codex_program.clone(),
        };
        let Some(distribution) = distribution else { return Ok((program, prefix, None)) };
        let place = self.agent_places(tool).into_iter().find(|p| p.distribution.as_deref() == Some(distribution)).ok_or_else(|| crate::i18n::tf!("{} wasn't found in WSL: {}", tool.name(), distribution))?;
        let paths = Paths::new(distribution, folder);
        let (program, prefix) = agent_wsl::runner_with_env(&self.agents.wsl_program, distribution, paths.linux_folder(), &place.program, env);
        Ok((program, prefix, Some(paths)))
    }

    /// The project's folder as the environment variables' file knows it.
    pub(super) fn agent_env_key(&self) -> Option<String> {
        self.project.as_ref().map(|p| p.folder().to_string_lossy().into_owned())
    }

    /// The variables the person set for a tool's account and the open project, the project's over the account's.
    pub(super) fn agent_extra_env(&self, tool: Tool, profile: &str) -> Vec<(String, String)> {
        self.agents.env.merged(tool, profile, self.agent_env_key().as_deref())
    }

    /// The environment that puts a tool on an account (a profile): none for the usual one.
    pub(super) fn profile_env(&self, tool: Tool, distribution: Option<&str>, profile: &str) -> Vec<(String, String)> {
        // An account that runs as another user keeps its folder in that user's home, as one in WSL does.
        let theirs = distribution.is_some() || self.agents.profiles.user_of(tool, profile).is_some();
        crate::agent_profile::environment(tool, profile, theirs, self.agents.profile_root.clone().or_else(crate::settings::data_folder).as_deref())
    }

    /// Looks for the tools in WSL, once, on a thread of their own (only on Windows, where WSL is).
    fn agent_locate(&mut self, ctx: &Context) {
        if !cfg!(windows) || self.agents.found.is_some() || self.agents.locating.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let wsl = self.agents.wsl_program.clone();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let distributions: Vec<String> = crate::terminal::shells().into_iter().filter_map(|shell| if let crate::terminal::Shell::Wsl(name) = shell { Some(name) } else { None }).collect();
            let claude = agent_wsl::find_places(&wsl, &distributions, "claude");
            let codex = agent_wsl::find_places(&wsl, &distributions, "codex");
            let gateway = if distributions.is_empty() { None } else { super::claude_ide_host::wsl_gateway().into_iter().next() };
            let _ = tx.send(Found { claude, codex, gateway });
            wake.request_repaint();
        });
        self.agents.locating = Some(rx);
    }

    /// Closes a session's tab: its reviews go, and the program with it.
    pub(super) fn agent_close(&mut self, index: usize) {
        if index >= self.agents.tabs.len() {
            return;
        }
        let tab = self.agents.tabs.remove(index);
        if let Some(copy) = &tab.worktree {
            self.worktree_left_behind(copy);
        }
        let reviews: Vec<u64> = self.agents.reviews.iter().filter(|r| r.session == tab.number).map(|r| r.tab).collect();
        self.agents.reviews.retain(|r| r.session != tab.number);
        for review in reviews {
            self.close_review(review);
        }
        if self.agents.active >= self.agents.tabs.len() {
            self.agents.active = self.agents.tabs.len().saturating_sub(1);
        }
    }

    /// The name Files changing gives a session's changes.
    fn agent_name(session: &Session) -> String {
        if session.title.is_empty() { session.tool.name().to_string() } else { format!("{}: {}", session.tool.name(), session.title) }
    }

    /// Everything the window does for the sessions, each time round.
    pub(super) fn agents_tick(&mut self, ctx: &Context) {
        self.team_tick();
        self.notes_tick();
        self.account_tick(ctx);
        self.mcp_tick(ctx);
        self.pictures_tick();
        if let Some(locating) = &self.agents.locating {
            match locating.try_recv() {
                Ok(found) => {
                    self.agents.locating = None;
                    self.agents.found = Some(found);
                    // Sessions in WSL can be listed now.
                    self.agents.past = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.agents.locating = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(probing) = &self.agents.probing {
            match probing.try_recv() {
                Ok(result) => {
                    self.agents.probing = None;
                    if let Ok(models) = result
                        && !models.is_empty()
                    {
                        self.agents.models = models;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.agents.probing = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(probing) = &self.agents.codex_probing {
            match probing.try_recv() {
                Ok(result) => {
                    self.agents.codex_probing = None;
                    if let Ok(models) = result
                        && !models.is_empty()
                    {
                        self.agents.codex_models = models;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.agents.codex_probing = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.codex_context_tick();
        let mut asked = Vec::new();
        let mut known = None;
        let mut known_codex = None;
        for tab in &mut self.agents.tabs {
            let name = Self::agent_name(&tab.session);
            let folder = tab.session.folder.clone();
            for event in tab.session.pump() {
                match event {
                    Event::Permission(permission) => {
                        match &permission.kind {
                            PermissionKind::Edit { path, .. } => claim(tab.own_list, path, &name),
                            PermissionKind::Command(_) => claim(tab.own_list, &folder, &name),
                            PermissionKind::Other => {}
                        }
                        asked.push((tab.number, permission));
                    }
                    // In the modes that don't ask, the first the window hears of a change is the tool using it.
                    Event::ToolUse { kind: ToolKind::FileChange(path), .. } => claim(tab.own_list, &path, &name),
                    Event::ToolUse { kind: ToolKind::Command(_), .. } => claim(tab.own_list, &folder, &name),
                    Event::Ready { models, .. } if !models.is_empty() => {
                        if tab.session.tool == Tool::Codex { known_codex = Some(models) } else { known = Some(models) }
                    }
                    _ => {}
                }
            }
        }
        if let Some(models) = known {
            self.agents.models = models;
        }
        if let Some(models) = known_codex {
            self.agents.codex_models = models;
        }
        // Changes asked for by a session of a project behind wait to be reviewed until it comes to the front.
        // Those kept from before only while they're still waiting (the tool may have taken one back).
        let mut deferred = std::mem::take(&mut self.project_bar.deferred);
        deferred.retain(|(session, permission)| self.agents.tabs.iter().any(|t| t.number == *session && t.session.waiting().iter().any(|w| w.id == permission.id)));
        let asked: Vec<(u64, crate::agent_session::Permission)> = deferred.into_iter().chain(asked).collect();
        for (session, permission) in asked {
            let PermissionKind::Edit { path, proposed } = &permission.kind else { continue };
            if self.agent_session_hidden(session) {
                self.project_bar.deferred.push((session, permission));
                continue;
            }
            match self.open_review(path, proposed, &permission.title) {
                Ok((tab, decisions)) => {
                    self.review_belongs_with(tab, session);
                    self.agents.reviews.push(OpenReview { session, request: permission.id.clone(), tab, proposed: proposed.clone(), path: path.clone(), decisions });
                }
                // It can't be shown as a change (too large, or not text): the person is asked in the panel instead.
                Err(why) => {
                    if let Some(tab) = self.agents.tabs.iter_mut().find(|t| t.number == session) {
                        tab.session.apply(&Event::Notice(why));
                    }
                }
            }
        }
        // The decisions made in the review tabs.
        let mut decided = Vec::new();
        self.agents.reviews.retain(|review| match review.decisions.try_recv() {
            Ok(decision) => {
                decided.push((review.session, review.request.clone(), review.path.clone(), review.proposed.clone(), decision));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        for (session, request, path, proposed, decision) in decided {
            let Some(tab) = self.agents.tabs.iter_mut().find(|t| t.number == session) else { continue };
            let answer = match decision {
                Decision::Accepted(text) => {
                    claim(tab.own_list, &path, &Self::agent_name(&tab.session));
                    Answer::Allow { text: (text != proposed).then_some(text), for_session: false }
                }
                Decision::Rejected => Answer::Refuse(crate::i18n::tr("The person rejected this change in the editor.").to_string()),
                Decision::Closed => Answer::Refuse(crate::i18n::tr("The person closed the review without accepting the change.").to_string()),
            };
            tab.session.answer(&request, answer);
        }
        // A refusal made in the panel closes the review it had open.
        let answered: Vec<(u64, String)> = self.agents.reviews.iter().filter(|r| self.agents.tabs.iter().find(|t| t.number == r.session).is_none_or(|t| !t.session.waiting().iter().any(|p| p.id == r.request))).map(|r| (r.tab, r.request.clone())).collect();
        for (tab, request) in answered {
            self.agents.reviews.retain(|r| r.request != request);
            self.close_review(tab);
        }
        self.flow_tick(ctx);
        if self.agents.tabs.iter().any(|t| t.session.busy) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Follows the logs of a Codex run elsewhere. (What the person has open goes with each prompt now, as part of the
    /// prompt itself: see `agent_prompt_host.rs`.)
    fn codex_context_tick(&mut self) {
        let folder = self.agent_folder();
        if self.agents.codex_watching != folder
            && let Some(folder) = &folder
            && crate::agent_codex_logs::codex_home().is_some_and(|home| home.join("sessions").is_dir())
        {
            crate::agent_codex_logs::watch(folder);
            self.agents.codex_watching = Some(folder.clone());
        }
    }

    /// The files `@` can name, started on a thread when the project is new to the panel.
    fn agent_files(&mut self, root: &Path, ctx: &Context) -> Arc<Vec<String>> {
        if self.agents.scanning.as_deref() != Some(root) {
            self.agents.scanning = Some(root.to_path_buf());
            let (root, list, ctx) = (root.to_path_buf(), self.agents.files.clone(), ctx.clone());
            std::thread::spawn(move || {
                let files = project_files(&root);
                if let Ok(mut list) = list.lock() {
                    *list = Some((root, Arc::new(files)));
                }
                ctx.request_repaint();
            });
        }
        self.agents.files.lock().ok().and_then(|list| list.as_ref().filter(|(r, _)| r == root).map(|(_, files)| files.clone())).unwrap_or_default()
    }

    /// The tabs of the sessions, and the one in front.
    fn agent_tab_row(&mut self, ui: &mut Ui) -> bool {
        let mut new = false;
        let mut closed = None;
        let mut usage = false;
        // Only the sessions of the project in front (and those of no project) are listed; the others go on working.
        let shown: Vec<bool> = self.agents.tabs.iter().map(|tab| self.agent_shown(tab.number)).collect();
        ui.horizontal_wrapped(|ui| {
            for (n, tab) in self.agents.tabs.iter().enumerate() {
                if !shown[n] {
                    continue;
                }
                let title = if tab.worktree.is_some() { crate::i18n::tf!("{} (copy)", tab.session.title) } else { tab.session.title.clone() };
                let title = match &tab.session.runas {
                    Some(user) => crate::i18n::tf!("{} (as {})", title, user),
                    None => title,
                };
                let label = egui::RichText::new(title).color(agent_panel::tab_colour(tab));
                let mut response = ui.selectable_label(n == self.agents.active, label);
                if let Some(copy) = &tab.worktree {
                    response = response.on_hover_text(crate::i18n::tf!("Working in a separate copy on the branch {}, at {}", copy.branch, copy.path.display()));
                }
                if response.clicked() {
                    self.agents.active = n;
                }
                if ui.small_button("\u{D7}").on_hover_text(crate::i18n::tr("Close this session")).clicked() {
                    closed = Some(n);
                }
            }
            if ui.button("+").on_hover_text(crate::i18n::tr("New session")).clicked() {
                new = true;
            }
            if ui.button(crate::i18n::tr("Usage")).on_hover_text(crate::i18n::tr("What Claude Code and Codex have used today, and what is left of the plan's limits")).clicked() {
                usage = true;
            }
            if ui.button(crate::i18n::tr("Past sessions")).clicked() {
                self.agents.showing_past = !self.agents.showing_past;
                self.agents.past = None;
            }
        });
        if let Some(n) = closed {
            self.agent_close(n);
        }
        if usage {
            let ctx = ui.ctx().clone();
            self.open_usage(&ctx);
        }
        new
    }

    /// The past sessions of the folder, as rows to take up.
    fn agent_past_list(&mut self, ui: &mut Ui, folder: &Path) -> Option<Past> {
        if self.agents.past.as_ref().is_none_or(|(f, _)| f != folder) {
            let mut listed = crate::claude_ide::config_dir().map(|config| agent_logs::list(&config, folder)).unwrap_or_default();
            listed.extend(crate::agent_codex_logs::codex_home().map(|home| crate::agent_codex_logs::list(&home, folder)).unwrap_or_default());
            // Those the tools in WSL kept, for the distributions the tools were found in.
            let distributions: std::collections::BTreeSet<String> = [Tool::Claude, Tool::Codex].into_iter().flat_map(|tool| self.agent_places(tool)).filter_map(|p| p.distribution).collect();
            for distribution in distributions {
                let root = PathBuf::from(format!("\\\\wsl.localhost\\{distribution}"));
                listed.extend(agent_wsl::past_in(&root, &distribution, &Paths::new(&distribution, folder)));
            }
            listed.sort_by_key(|past| std::cmp::Reverse(past.when));
            self.agents.past = Some((folder.to_path_buf(), listed));
        }
        let mut chosen = None;
        let Some((_, past)) = &self.agents.past else { return None };
        if past.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::tr("No earlier sessions in this folder.")).color(theme::text_faint()));
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for session in past {
                let when: chrono::DateTime<chrono::Local> = session.when.into();
                let response = ui.add(egui::Button::new(egui::RichText::new(&session.title).color(theme::text()).size(12.5)).frame(false));
                ui.label(egui::RichText::new(format!("{}  {}  {}", when.format("%d %b %H:%M"), session.tool.name(), crate::agent_session::title_from(&session.first_message))).color(theme::text_faint()).size(11.0));
                if response.on_hover_text(crate::i18n::tr("Carry on with this session")).clicked() {
                    chosen = Some(session.clone());
                }
                ui.add_space(2.0);
            }
        });
        chosen
    }

    /// The panel, docked on the right while it's open.
    pub(super) fn agents_panel(&mut self, ui: &mut Ui) {
        if !self.panels.agents {
            return;
        }
        let Some(folder) = self.agent_folder() else { return };
        let ctx = ui.ctx().clone();
        let files = self.agent_files(&folder, &ctx);
        let mut shown = true;
        let mut new = false;
        let mut resume = None;
        let mut acts = Vec::new();
        self.agent_prompt_context();
        let mut panel_rect = None;
        crate::panels::dock_right(ui, "agents-panel", "AI agents", 400.0, &mut shown, |outer| {
            // Drawn in a box as wide as the panel and no wider: a long line or a row of choices wider than the
            // panel would otherwise make the panel grow to fit it, again and again as the transcript streams in.
            let room = outer.available_rect_before_wrap();
            let mut inside = outer.new_child(egui::UiBuilder::new().max_rect(room));
            inside.set_clip_rect(room.intersect(outer.clip_rect()));
            inside.set_max_width(room.width());
            let ui = &mut inside;
            'draw: {
                new = self.agent_tab_row(ui);
                self.worktree_bar(ui);
                self.team_strip(ui);
                self.account_strip(ui);
                if self.agents.team_ui.show_tasks {
                    self.team_tasks_view(ui);
                    break 'draw;
                }
                if self.agents.showing_past {
                    resume = self.agent_past_list(ui, &folder);
                    ui.separator();
                }
                if !self.agent_front_shown() {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(crate::i18n::tr("An AI agent works on this project beside you: it reads and changes files, runs commands, and asks before it does.")).color(theme::text_dim()));
                    ui.add_space(6.0);
                    if ui.button(crate::i18n::tr("New session")).clicked() {
                        new = true;
                    }
                    break 'draw;
                }
                let active = self.agents.active.min(self.agents.tabs.len() - 1);
                let State { tabs, reviews, profiles, .. } = &mut self.agents;
                let reviewing = |id: &str| reviews.iter().any(|r| r.request == id);
                acts = agent_panel::draw(ui, &mut tabs[active], &files, &reviewing, profiles);
            }
            outer.allocate_rect(room, egui::Sense::hover());
            panel_rect = Some(room);
        });
        self.agents.prompt.panel = panel_rect;
        self.panels.agents = shown;
        if new {
            self.agent_new_session_box();
        }
        if let Some(past) = resume {
            self.agents.showing_past = false;
            let choice = self.agents.last.clone();
            let choice = Choice { tool: past.tool, place: past.wsl.clone(), model: if choice.tool == past.tool { choice.model.clone() } else { "default".into() }, effort: if choice.tool == past.tool { choice.effort.clone() } else { String::new() }, profile: String::new(), ..choice };
            if !self.runas_gate(&folder, &choice, Some(&past))
                && let Err(why) = self.agent_start(&ctx, &folder, &choice, Some(&past))
            {
                self.message("AI agents", why);
            }
        }
        for act in acts {
            match act {
                Act::OpenFile(path) => {
                    self.open_path(&path);
                }
                Act::PlanInTab(request, text) => self.flow_plan_in_tab(request, text),
                Act::Rewind { item, conversation } => self.flow_rewind_ask(item, conversation),
                Act::Account(ask) => self.account_ask(&ctx, ask),
                Act::Mcp(ask) => self.mcp_ask(&ctx, ask),
                Act::ShowReview(request) => {
                    let tab = self.agents.reviews.iter().find(|r| r.request == request).map(|r| r.tab);
                    if let Some(index) = tab.and_then(|tab| self.docs.iter().position(|d| d.id == tab)) {
                        self.active = index;
                        self.pending_focus = true;
                    }
                }
            }
        }
    }

    /// Whether a tool can be run: its own, the stand-in a test gave, or one found in WSL.
    pub(super) fn agent_installed(&self, tool: Tool) -> bool {
        !self.agent_places(tool).is_empty()
    }

    /// Asks the tool which models it has, once, on a thread; nothing is sent to the service.
    fn agent_probe(&mut self, ctx: &Context, tool: Tool, folder: &Path, place: Option<&str>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let Ok((program, prefix, wsl)) = self.agent_command(tool, place, folder) else { return };
        // A tool in WSL is given its folder by `wsl.exe`; the folder it is started in here only has to exist.
        let (folder, wake) = (if wsl.is_some() { std::env::temp_dir() } else { folder.to_path_buf() }, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(match tool {
                Tool::Claude => crate::agent_claude::probe_models(&program, &prefix, &folder),
                Tool::Codex => crate::agent_codex::probe_models(&program, &prefix, &folder),
            });
            wake.request_repaint();
        });
        match tool {
            Tool::Claude => {
                self.agents.probed = true;
                self.agents.probing = Some(rx);
            }
            Tool::Codex => {
                self.agents.codex_probed = true;
                self.agents.codex_probing = Some(rx);
            }
        }
    }

    /// The box for choosing how a new session goes.
    pub(super) fn agent_dialog(&mut self, ctx: &Context) {
        self.flow_dialog(ctx);
        let Some(mut choice) = self.agents.dialog.clone() else { return };
        let Some(folder) = self.agent_folder() else {
            self.agents.dialog = None;
            return;
        };
        self.agent_locate(ctx);
        let tool = choice.tool;
        // Where it will run: the choice if it's still there, otherwise what was used last, otherwise the first.
        let places = self.agent_places(tool);
        if !places.iter().any(|p| p.distribution == choice.place) {
            let remembered = match tool {
                Tool::Claude => self.agents.remembered.claude.clone(),
                Tool::Codex => self.agents.remembered.codex.clone(),
            };
            choice.place = agent_wsl::choose(&places, remembered.as_deref()).and_then(|p| p.distribution.clone());
        }
        let looking = self.agents.locating.is_some();
        let installed = !places.is_empty();
        let installed_both = [self.agent_installed(Tool::Claude), self.agent_installed(Tool::Codex)];
        let (known, asking, probed) = match tool {
            Tool::Claude => (&self.agents.models, self.agents.probing.is_some(), self.agents.probed),
            Tool::Codex => (&self.agents.codex_models, self.agents.codex_probing.is_some(), self.agents.codex_probed),
        };
        let probe_now = known.is_empty() && !asking && !probed && installed;
        let models = if known.is_empty() { vec![ModelChoice { value: "default".into(), name: crate::i18n::tr("Default").to_string(), efforts: Vec::new() }] } else { known.clone() };
        if probe_now {
            self.agent_probe(ctx, tool, &folder, choice.place.as_deref());
        }
        let efforts = models.iter().find(|m| m.value == choice.model).map(|m| m.efforts.clone()).filter(|e| !e.is_empty()).unwrap_or_else(|| crate::agent_session::EFFORTS.iter().map(|e| e.to_string()).collect());
        // The rules and limits the account was last given.
        if choice.kept_for.as_ref() != Some(&(choice.tool, choice.profile.clone())) {
            let kept = crate::agent_rules::with_store(|store| store.get(choice.tool, &choice.profile));
            choice.rules = kept.rules;
            choice.budget = kept.budget;
            choice.kept_for = Some((choice.tool, choice.profile.clone()));
        }
        let mut open = true;
        let mut start = false;
        let mut cancel = false;
        crate::fit::Dialog::new(crate::i18n::tr("New AI agent session")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(crate::i18n::tf!("It will work in {}.", folder.display()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Agent:"));
                for (n, candidate) in [Tool::Claude, Tool::Codex].into_iter().enumerate() {
                    let response = ui.add_enabled(installed_both[n], egui::RadioButton::new(choice.tool == candidate, candidate.name()));
                    let response = if installed_both[n] { response } else { response.on_disabled_hover_text(crate::i18n::tf!("{} isn't installed here, or isn't on the PATH.", candidate.name())) };
                    if response.clicked() && choice.tool != candidate {
                        // What was chosen for one tool means nothing to the other.
                        choice.tool = candidate;
                        choice.model = "default".into();
                        choice.effort = String::new();
                        choice.place = None;
                        choice.profile = self.agents.profiles.chosen(candidate).to_string();
                    }
                }
            });
            if places.len() > 1 {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Run it from:"));
                    egui::ComboBox::from_id_salt("agent-new-place").selected_text(places.iter().find(|p| p.distribution == choice.place).map_or(String::new(), |p| p.describe(tool.name()))).show_ui(ui, |ui| {
                        for place in &places {
                            ui.selectable_value(&mut choice.place, place.distribution.clone(), place.describe(tool.name()));
                        }
                    });
                });
            } else if let Some(place) = places.first().filter(|p| p.distribution.is_some()) {
                ui.label(egui::RichText::new(place.describe(tool.name())).color(theme::text_dim()).size(12.0));
            }
            let accounts = self.agents.profiles.list(tool).to_vec();
            if !accounts.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Account:"));
                    let shown = if choice.profile.is_empty() { crate::i18n::tr("Usual account").to_string() } else { choice.profile.clone() };
                    egui::ComboBox::from_id_salt("agent-new-account").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut choice.profile, String::new(), crate::i18n::tr("Usual account"));
                        for name in &accounts {
                            ui.selectable_value(&mut choice.profile, name.clone(), name);
                        }
                    });
                });
            }
            if looking {
                ui.label(egui::RichText::new(crate::i18n::tr("Looking for Claude Code and Codex in WSL...")).color(theme::text_faint()).size(12.0));
            }
            if !installed && !looking {
                let how = match tool {
                    Tool::Claude => crate::i18n::tr("Claude Code isn't installed here, or isn't on the PATH. Install it from claude.com/claude-code, then try again."),
                    Tool::Codex => crate::i18n::tr("Codex isn't installed here, or isn't on the PATH. Install it with npm i -g @openai/codex and sign in with codex, then try again."),
                };
                ui.label(egui::RichText::new(how).color(theme::rainbow_mistake()));
            }
            ui.add_space(6.0);
            egui::Grid::new("agent-new-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Model:"));
                egui::ComboBox::from_id_salt("agent-new-model").selected_text(models.iter().find(|m| m.value == choice.model).map_or(choice.model.clone(), |m| m.name.clone())).show_ui(ui, |ui| {
                    for model in &models {
                        ui.selectable_value(&mut choice.model, model.value.clone(), &model.name);
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Effort:"));
                egui::ComboBox::from_id_salt("agent-new-effort").selected_text(if choice.effort.is_empty() { crate::i18n::tr("Default").to_string() } else { choice.effort.clone() }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut choice.effort, String::new(), crate::i18n::tr("Default"));
                    for effort in &efforts {
                        ui.selectable_value(&mut choice.effort, effort.clone(), effort);
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.label(if choice.tool == Tool::Codex { crate::i18n::tr("What Codex may do without asking:") } else { crate::i18n::tr("What it may do without asking:") });
            for mode in choice.tool.modes().iter().copied() {
                ui.radio_value(&mut choice.mode, mode, crate::i18n::tr(mode.label_for(choice.tool)));
            }
            let warning = choice.mode == Mode::Bypass;
            let colour = if warning { theme::rainbow_mistake() } else { theme::text_dim() };
            ui.label(egui::RichText::new(crate::i18n::tr(choice.mode.explain_for(choice.tool))).color(colour).size(12.0));
            ui.add_space(6.0);
            crate::agent_rules_ui::rows(ui, choice.tool, &mut choice.rules, &mut choice.budget, None);
            ui.add_space(6.0);
            let waiting = self.worktree_choice(ui, &folder, &mut choice);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(installed_both[usize::from(choice.tool == Tool::Codex)] && !waiting, egui::Button::new(crate::i18n::tr("Start"))).clicked() {
                    start = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if start {
            self.agents.dialog = None;
            // An account that runs as another user may need sudo's password first, which is asked for in a box.
            if !self.runas_gate(&folder, &choice, None)
                && let Err(why) = self.agent_start(ctx, &folder, &choice, None)
            {
                self.message("AI agents", why);
            }
        } else if open && !cancel {
            self.agents.dialog = Some(choice);
        } else {
            self.agents.dialog = None;
        }
    }

    /// A step before a screenshot: the box for a new session, with a tool chosen ("codex") and the models its own
    /// program would have given (the program isn't started).
    pub(super) fn agents_dialog_screenshot_step(&mut self, value: &str) {
        self.agents.probed = true;
        self.agents.codex_probed = true;
        let efforts: Vec<String> = ["low", "medium", "high", "xhigh", "max", "ultra"].iter().map(|e| e.to_string()).collect();
        self.agents.codex_models = vec![
            ModelChoice { value: "default".into(), name: "Default (GPT-6.2-Sol)".into(), efforts: efforts.clone() },
            ModelChoice { value: "gpt-6.2-sol".into(), name: "GPT-6.2-Sol".into(), efforts },
            ModelChoice { value: "gpt-5.6-luna".into(), name: "GPT-5.6-Luna".into(), efforts: vec!["low".into(), "medium".into()] },
        ];
        self.agent_new_session_box();
        if let Some(choice) = self.agents.dialog.as_mut() {
            choice.tool = if value.contains("codex") { Tool::Codex } else { Tool::Claude };
            choice.mode = Mode::AcceptEdits;
            if value.contains("rules") {
                choice.kept_for = Some((choice.tool, choice.profile.clone()));
                choice.rules = crate::agent_rules::Rules { on: true, text: "cargo build\ncargo test\nmake".into() };
                choice.budget = crate::agent_limits::Budget { rounds: Some(60), minutes: Some(30), spend: Some(2.5) };
            }
        }
    }

    /// A step before a screenshot: a session with a conversation in it, as it would look part way through.
    /// "top" has no request waiting but the subagents and the bar of what's used in view; the default has a
    /// command waiting to be allowed.
    pub(super) fn agents_screenshot_step(&mut self, value: &str) {
        use crate::agent_session::{Context as Fill, Limit, Limits, Permission, Task, TaskState, Tokens};
        self.panels.agents = true;
        if value.contains("team") {
            return self.team_screenshot_step(value.contains("tasks"));
        }
        let folder = self.agent_folder().unwrap_or_else(|| PathBuf::from("."));
        // "codex" is the same conversation as Codex has it (its own mode names, models and efforts).
        let codex = value.contains("codex");
        let mut session = Session::without_driver(if codex { Tool::Codex } else { Tool::Claude }, &folder);
        session.finished = None;
        session.title = "Fix the parser's last line".into();
        let events = [
            Event::Ready { models: vec![ModelChoice { value: "default".into(), name: if codex { "Default (GPT-6.2-Sol)" } else { "Default (recommended)" }.into(), efforts: Vec::new() }], mode: if codex { Mode::AcceptEdits } else { Mode::Ask } },
            Event::Started { session_id: "s".into(), model: if codex { "gpt-6.2-sol" } else { "claude-opus-5-5" }.into(), mode: if codex { Mode::AcceptEdits } else { Mode::Ask } },
            Event::Text { id: "m1:t1".into(), text: "I'll look at **parser.rs** first, then the test that covers the last line.".into(), done: true },
            Event::ToolUse { id: "t1".into(), name: "Read".into(), summary: "Read src/parser.rs".into(), kind: ToolKind::Other, parent: None },
            Event::ToolResult { id: "t1".into(), text: "fn parse() {}".into(), is_error: false },
            Event::ToolUse { id: "t2".into(), name: "Bash".into(), summary: "Ran cargo test parser".into(), kind: ToolKind::Command("cargo test parser".into()), parent: None },
            Event::ToolResult { id: "t2".into(), text: "running 4 tests\ntest result: FAILED. 1 passed, 3 failed".into(), is_error: false },
            Event::Text { id: "m2:t1".into(), text: "Three tests fail because the **last line** is dropped when a file has no final newline:\n\n- `read_lines` stops one early\n- the tests expect it\n\nI'll fix that and run the tests again.".into(), done: true },
            Event::Task(Task { id: "a1".into(), description: "Find other callers of read_lines".into(), kind: "general-purpose".into(), last_tool: Some("Grep".into()), tokens: 18_400, tool_uses: 6, state: TaskState::Running }),
            Event::Task(Task { id: "a2".into(), description: "Read the parser's tests".into(), kind: "general-purpose".into(), last_tool: Some("Read".into()), tokens: 9_200, tool_uses: 3, state: TaskState::Done }),
            Event::Usage { tokens: Tokens { input: 124_000, output: 3_900, cached: 98_000 }, cost: Some(0.412) },
            Event::Context(Fill { used: 620_000, max: 1_000_000 }),
            Event::Limits(Limits { five_hour: Some(Limit { percent: 42.0, resets: Some(now_plus(3 * 3600)) }), week: Some(Limit { percent: 19.0, resets: Some(now_plus(4 * 86400)) }) }),
        ];
        for event in &events {
            session.apply(event);
        }
        session.busy = true;
        if value.contains("limit") {
            // A session stopped at its limit of rounds, with the rules switched on and a few of its steps let through.
            session.rules = crate::agent_rules::Rules { on: true, text: "cargo build\ncargo test".into() };
            session.budget = crate::agent_limits::Budget { rounds: Some(6), minutes: Some(45), spend: Some(2.0) };
            session.apply(&Event::Notice(crate::i18n::tr("Let through by rule: Run cargo test").to_string()));
            for n in 0..3 {
                session.apply(&Event::ToolUse { id: format!("l{n}"), name: "Read".into(), summary: "Read src/lib.rs".into(), kind: ToolKind::Other, parent: None });
                session.apply(&Event::ToolResult { id: format!("l{n}"), text: "ok".into(), is_error: false });
            }
            session.apply(&Event::TurnFinished);
            session.busy = false;
        } else if value.contains("question") {
            // The form for a question with choices, as Claude Code asks it.
            self.flow_screenshot_question(&mut session, value.contains("answered"));
        } else if !value.contains("top") {
            session.apply(&Event::Permission(Permission {
                id: "p1".into(),
                tool: "Bash".into(),
                title: "Run cargo test".into(),
                detail: "cargo test --release parser".into(),
                kind: PermissionKind::Command("cargo test --release parser".into()),
                can_remember: true,
            }));
        }
        let number = self.agents.next_number;
        self.agents.next_number += 1;
        let mut tab = Tab::new(session, number);
        if let Some((id, replies)) = self.agents.flow.screenshot_drafts.take() {
            tab.flow.asks.insert(id, replies);
        }
        self.agents.tabs = vec![tab];
        self.agents.active = 0;
        if value.contains("prompt") {
            self.prompt_screenshot_step();
        }
        if value.contains("mcp") || value.contains("accounts") {
            self.mcp_screenshot_step(value);
        }
    }
}

fn now_plus(seconds: i64) -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + seconds
}

#[cfg(test)]
#[path = "agent_host_tests.rs"]
mod agent_host_tests;

/// Files changing is told who is about to change a path; a session with a changelist of its own also has the path
/// claimed for that list, so what it changes goes there.
fn claim(own_list: bool, path: &std::path::Path, who: &str) {
    crate::files_changing::claim(path, who);
    if own_list {
        crate::changelists::note_claim(path, who);
    }
}
