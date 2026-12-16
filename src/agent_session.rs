//! An AI agent's session as the window sees it, whichever tool is behind it: the transcript, what the agent is
//! doing, what it has used, and what it's waiting to be allowed. Nothing here knows Claude Code's messages or
//! draws anything.
//!
//! A tool is plugged in by a *driver*: code that starts the tool, turns what it says into [`Event`]s, and does
//! what a [`Command`] asks. A driver gives a [`Handle`], the two ends of a pair of channels, and the session does
//! the rest. Claude Code's is in `agent_claude.rs`; Codex's will be another.

use crate::agent_flow::{Ask, AskState, Reply, Snap, TurnMark};
use std::collections::HashMap;
pub use crate::agent_prompt::SlashCommand;
use crate::agent_prompt::{EditorContext, Image, LeftOut, Prompt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Which tool a session runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
        }
    }

    /// The modes in the order the tool's own settings list them.
    pub fn modes(self) -> &'static [Mode] {
        match self {
            Tool::Claude => &Mode::ALL,
            // Codex has no auto mode.
            Tool::Codex => &[Mode::Plan, Mode::Ask, Mode::AcceptEdits, Mode::Bypass],
        }
    }
}

/// How much the agent may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Asks before each edit and each command.
    #[default]
    Ask,
    /// Edits files without asking; still asks before commands.
    AcceptEdits,
    /// Only looks and plans; changes nothing.
    Plan,
    /// Claude Code's auto mode: it decides what's safe to do without asking, and asks about the rest.
    Auto,
    /// Asks nothing at all.
    Bypass,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Ask, Mode::AcceptEdits, Mode::Plan, Mode::Auto, Mode::Bypass];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Ask => "Ask before edits",
            Mode::AcceptEdits => "Accept edits",
            Mode::Plan => "Plan only",
            Mode::Auto => "Auto",
            Mode::Bypass => "Bypass permissions",
        }
    }

    /// What the tool itself calls the mode. Codex has three levels of its own (read only, workspace, full access)
    /// and a way of asking, which these four are made from.
    pub fn label_for(self, tool: Tool) -> &'static str {
        match (tool, self) {
            (Tool::Codex, Mode::Plan) => "Read only",
            (Tool::Codex, Mode::Ask) => "Ask before changes (untrusted)",
            (Tool::Codex, Mode::AcceptEdits) => "Workspace write",
            (Tool::Codex, Mode::Bypass) => "Full access",
            _ => self.label(),
        }
    }

    pub fn explain_for(self, tool: Tool) -> &'static str {
        match (tool, self) {
            (Tool::Codex, Mode::Plan) => "Codex can read files and run safe commands, and can't change anything in this folder.",
            (Tool::Codex, Mode::Ask) => "Codex works inside this folder, and asks before each edit and each command it can't be sure is harmless.",
            (Tool::Codex, Mode::AcceptEdits) => "Codex edits files in this folder without asking, and asks before a command that needs more than that.",
            (Tool::Codex, Mode::Bypass) => "Warning: Codex may change or delete any file and run any command, without asking you. Only use this in a folder you could lose.",
            _ => self.explain(),
        }
    }

    /// A line that says what the mode means, for under the choice.
    pub fn explain(self) -> &'static str {
        match self {
            Mode::Ask => "Each edit is shown to you first, and each command asked about.",
            Mode::AcceptEdits => "Edits to files go ahead without asking. Commands are still asked about.",
            Mode::Plan => "The agent reads and makes a plan, and changes nothing until you agree to the plan.",
            Mode::Auto => "Claude Code decides what it can safely do without asking, and asks you about the rest. It's the mode for long work you leave running.",
            Mode::Bypass => "Warning: the agent may change or delete any file and run any command, without asking you. Only use this in a folder you could lose.",
        }
    }
}

/// A model the tool offers, and the efforts it can be asked to put in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    /// What's passed to the tool to choose it.
    pub value: String,
    pub name: String,
    pub efforts: Vec<String>,
}

/// The efforts a tool takes when it doesn't say which a model does.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// What the person tells the session to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Something for the agent to do. The driver is only sent one while it's idle.
    Prompt(crate::agent_prompt::Prompt),
    /// Stops what it's doing now.
    Interrupt,
    /// A model by its `value`, or None for the tool's own choice.
    SetModel(Option<String>),
    SetEffort(String),
    SetMode(Mode),
    Answer { id: String, answer: Answer },
    // flow20: questions with choices, an edited plan, and taking a turn back.
    /// The person's replies to a form of questions (None: they closed it without answering).
    AnswerAsk { id: String, ask: Ask, replies: Option<Vec<Reply>> },
    /// Start on the plan, as the person edited it.
    StartPlan { id: String, plan: String },
    /// Takes the tool's own conversation back to before this turn (by the name the tool gave it in `TurnMark`).
    Rewind { prompt: String },
    /// Stops a subagent or task.
    StopTask(String),
    /// Asks how full the context is.
    AskContext,
    /// Asks what's left of the plan's limits.
    AskUsage,
    // account20: MCP servers and the account.
    /// Asks for the MCP servers and how each is.
    McpList,
    /// Turns an MCP server on or off for this session.
    McpToggle { name: String, enabled: bool },
    /// Connects a server again.
    McpReconnect(String),
    /// Asks which account the tool is signed in with.
    AskAccount,
    // agent22: signing in to an MCP server.
    /// Starts the tool's own sign-in to the MCP server of this name.
    McpSignIn(String),
    /// Turns an MCP server off or on in the person's own Codex config.toml, for every session (Codex's app server
    /// has no other way). Only sent after asking.
    McpWriteConfig { name: String, enabled: bool },
    /// Gives Claude Code the address the browser ended on, to finish a sign-in it couldn't be told of itself.
    McpCallback { name: String, url: String },
    /// Ends the session.
    Close,
}

/// The person's answer to a request for permission.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Allowed. `text` is the whole of the file as it was reviewed, when it differs from what was proposed;
    /// `for_session` also allows the same again for the rest of the session.
    Allow { text: Option<String>, for_session: bool },
    Refuse(String),
}

/// What an agent asks to do.
#[derive(Clone, Debug, PartialEq)]
pub enum PermissionKind {
    /// Change a file: the whole of it as it would be afterwards. It's shown for review.
    Edit { path: PathBuf, proposed: String },
    Command(String),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Permission {
    pub id: String,
    /// The tool's own name for what it wants to use.
    pub tool: String,
    /// One line: "Edit src/main.rs", "Run cargo test".
    pub title: String,
    /// More: the command in full, or the plan.
    pub detail: String,
    pub kind: PermissionKind,
    /// Whether "Allow for this session" means anything for this one.
    pub can_remember: bool,
}

/// What a tool use did to the world, for the transcript's one line and for Files changing.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolKind {
    Command(String),
    FileChange(PathBuf),
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskState {
    #[default]
    Running,
    Done,
    Failed,
    Stopped,
}

/// A subagent or background task.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub description: String,
    /// What kind of helper: "general-purpose", or "command".
    pub kind: String,
    /// What it's doing now: the last tool it used.
    pub last_tool: Option<String>,
    pub tokens: u64,
    pub tool_uses: u32,
    pub state: TaskState,
}

/// One of the plan's limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// How much is used, 0 to 100.
    pub percent: f32,
    /// When it resets, as seconds since 1970.
    pub resets: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub five_hour: Option<Limit>,
    pub week: Option<Limit>,
}

impl Limits {
    pub fn any(&self) -> bool {
        self.five_hour.is_some() || self.week.is_some()
    }

    /// Takes in what's newer, keeping what it doesn't mention.
    pub fn merge(&mut self, newer: Limits) {
        if newer.five_hour.is_some() {
            self.five_hour = newer.five_hour;
        }
        if newer.week.is_some() {
            self.week = newer.week;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    /// Of the input, how much was read back from a cache.
    pub cached: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub used: u64,
    pub max: u64,
}

impl Context {
    pub fn percent(&self) -> f32 {
        if self.max == 0 { 0.0 } else { (self.used as f32 / self.max as f32 * 100.0).clamp(0.0, 100.0) }
    }
}

/// What a driver tells the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The tool is up: the models it offers, and the mode it's in.
    Ready { models: Vec<ModelChoice>, mode: Mode },
    // ---- prompt20: what `/` offers ----
    /// The slash commands and skills the tool offers, with what it says of each. A newer list replaces the older.
    Commands(Vec<SlashCommand>),
    /// The names the tool says it takes in this kind of session. Only these are offered, whichever of the commands it
    /// has described.
    CommandNames(Vec<String>),
    /// A conversation has begun (or been taken up again) under this name, with this model.
    Started { session_id: String, model: String, mode: Mode },
    /// All the text of one message from the agent so far. The same `id` again replaces it.
    Text { id: String, text: String, done: bool },
    /// More text of the message with this `id`.
    TextDelta { id: String, text: String },
    Thinking { id: String, text: String },
    /// The agent began something: a tool, a command, a change to a file. `parent` is the subagent's tool use it
    /// is in, if any.
    ToolUse { id: String, name: String, summary: String, kind: ToolKind, parent: Option<String> },
    ToolResult { id: String, text: String, is_error: bool },
    Permission(Permission),
    /// A request is no longer waiting (the tool took it back).
    PermissionGone { id: String },
    /// The tool condensed the conversation to make room.
    Condensed,
    // flow20
    /// The agent asks the person questions with choices.
    Ask(Ask),
    /// A form is no longer waiting.
    AskGone { id: String },
    /// The tool's name for the turn the person's last message began, and where its conversation stood before.
    TurnMark { prompt: String, kept: Option<String> },
    Task(Task),
    /// What's been used in the whole session so far, and what it cost if the tool says.
    Usage { tokens: Tokens, cost: Option<f64> },
    // account20
    /// The session's MCP servers as they are now (all of them: it replaces the list).
    McpServers(Vec<crate::agent_account::McpServer>),
    /// agent22: how a sign-in to one of them goes.
    McpAuth(crate::agent_mcp::AuthEvent),
    /// The account the tool is signed in with, or that it isn't.
    Account(crate::agent_account::Account),
    Context(Context),
    Limits(Limits),
    ModeChanged(Mode),
    ModelChanged(String),
    EffortChanged(String),
    Title(String),
    /// Something to tell the person, that isn't an error.
    Notice(String),
    Error(String),
    /// The agent has finished what it was asked (or was stopped).
    TurnFinished,
    /// The tool has gone, and with it the session.
    Finished(String),
}

/// The ends of the channels between a session and its driver.
pub struct Handle {
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
}

/// How the person's command went in the transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decided {
    Waiting,
    Allowed { for_session: bool },
    Refused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    pub text: String,
    pub is_error: bool,
}

/// A line of the transcript.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    You(String),
    /// What went with the message above: the editor's context and pictures, in words.
    Sent(String),
    Text { id: String, text: String, done: bool },
    Thinking { id: String, text: String },
    Tool { id: String, name: String, summary: String, kind: ToolKind, parent: Option<String>, result: Option<ToolResult> },
    Permission { permission: Permission, decided: Decided },
    // flow20
    Ask { ask: Ask, state: AskState },
    Notice(String),
    Error(String),
}

pub struct Session {
    pub tool: Tool,
    pub folder: PathBuf,
    /// What the tab says: the tool's own title for it, or the start of the first message.
    pub title: String,
    pub items: Vec<Item>,
    /// The conversation's name for the tool, which brings it back (`--resume`).
    pub session_id: Option<String>,
    pub model: Option<String>,
    /// The model as it was asked for (`opus`, `haiku`), which `model` names in full once it's running.
    pub chosen_model: Option<String>,
    pub effort: Option<String>,
    pub mode: Mode,
    pub models: Vec<ModelChoice>,
    pub tasks: Vec<Task>,
    pub tokens: Tokens,
    pub cost: Option<f64>,
    pub context: Option<Context>,
    pub limits: Limits,
    /// The MCP servers it has, and the account it's using (account20).
    pub mcp: Vec<crate::agent_account::McpServer>,
    pub account: Option<crate::agent_account::Account>,
    /// What the tool said means it isn't signed in: the panel offers to sign in.
    pub sign_in_needed: bool,
    /// Which WSL distribution it runs in, if one (so signing in or out is done there too).
    pub place: Option<String>,
    /// agent22: the account it runs on, by its name in the list of accounts; empty for the person's usual one.
    pub profile: String,
    /// The user it runs as, when it isn't the person.
    pub runas: Option<String>,
    /// MCP servers it was started with switched off (Codex: switching one restarts it).
    pub mcp_off: Vec<String>,
    /// A sign-in to one of its MCP servers that is under way, or has just ended.
    pub mcp_auth: Option<crate::agent_mcp::SignIn>,
    /// At work on something now.
    pub busy: bool,
    /// What was typed while it worked, to be sent as it's free.
    pub queue: Vec<Prompt>,
    /// The tool has gone; why.
    pub finished: Option<String>,
    /// The text box's content.
    pub draft: String,
    // ---- prompt20 ----
    /// Pictures waiting to go with the next prompt.
    pub pictures: Vec<Image>,
    /// What the editor shows now, which the window keeps up to date.
    pub editor: Option<EditorContext>,
    /// The parts of it the person has left out of the next prompt.
    pub left_out: LeftOut,
    /// What's selected and the problems go with the next message only, asked for from the row above the box (the
    /// setting off; the file's name goes anyway).
    pub send_once: bool,
    /// Whether what the editor shows goes with prompts unless left out (the setting).
    pub send_context: bool,
    /// What the conversation has already been told of the editor, so the same selection and problems aren't sent
    /// again with every message while they stay as they are. Forgotten when the conversation is condensed.
    pub told: Option<EditorContext>,
    /// What the tool offers when `/` is typed, and the names it says it takes here.
    pub slash_commands: Vec<SlashCommand>,
    pub command_names: Option<Vec<String>>,
    /// Which of the offered commands is chosen in the list.
    pub command_pick: usize,
    commands: Sender<Command>,
    events: Receiver<Event>,
    /// Whether the title is the tool's, which the first message mustn't replace.
    titled: bool,
    /// The name the team of sessions knows it by ("Codex 1"), or empty for a session that isn't one of the team
    /// (a past one, or a test's).
    pub key: String,
    /// It has been let run a build or test, and hasn't yet seen it finish.
    building: bool,
    /// Answers kept back until the build before them has finished.
    held: Vec<Held>,
    /// What the files claimed by others looked like when a command began, by the command's tool use.
    prints: HashMap<String, (Vec<PathBuf>, crate::agent_team::Prints)>,
    // flow20: where each of the person's messages began, for rewinding.
    pub marks: Vec<TurnMark>,
    /// Checkpoints of the project's files, made at the start of each turn; none until the window gives the session some.
    pub checkpoints: Option<std::sync::Arc<crate::agent_checkpoint::Checkpoints>>,
    snapshots: (Sender<(usize, Result<String, crate::agent_checkpoint::Skip>)>, Receiver<(usize, Result<String, crate::agent_checkpoint::Skip>)>),
    /// What may go through without asking (Approve by rule), and what this session may use (its limits).
    pub rules: crate::agent_rules::Rules,
    pub budget: crate::agent_limits::Budget,
    /// What this run of the tool has used, and what the same conversation used in the runs before it.
    run: crate::agent_limits::Used,
    carried: crate::agent_limits::Used,
    /// Milliseconds at work in this run, which `run.seconds` is made from.
    work_ms: u64,
    last_tick: Option<std::time::Instant>,
    last_kept: Option<std::time::Instant>,
    /// A limit reached that the session is to be stopped for after the step it's on, and one it has stopped for.
    stop_pending: Option<crate::agent_limits::Which>,
    pub limit_hit: Option<crate::agent_limits::Which>,
    /// The limits are put aside until the session next stops (the person pressed Continue once).
    pub continued: bool,
    /// The file what's used is kept in, by the conversation's name.
    pub ledger_file: Option<PathBuf>,
    /// Questions an agent put through the MCP tool `ask_the_person`, by the form's id, with where the answer goes.
    tool_asks: HashMap<String, std::sync::mpsc::Sender<Vec<String>>>,
}

/// An answer to a build or test, waiting its turn.
struct Held {
    id: String,
    answer: Answer,
    entry: u64,
}

/// The most of a first message that makes a title.
const TITLE_LENGTH: usize = 40;

/// A short title from the first words of a message.
pub fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let mut title: String = line.chars().take(TITLE_LENGTH).collect();
    if line.chars().count() > TITLE_LENGTH {
        title.push('\u{2026}');
    }
    title
}

impl Session {
    pub fn new(tool: Tool, folder: &Path, handle: Handle) -> Self {
        Session {
            tool,
            folder: folder.to_path_buf(),
            title: crate::i18n::tr("New session").to_string(),
            items: Vec::new(),
            session_id: None,
            model: None,
            chosen_model: None,
            effort: None,
            mode: Mode::Ask,
            models: Vec::new(),
            tasks: Vec::new(),
            tokens: Tokens::default(),
            cost: None,
            context: None,
            limits: Limits::default(),
            mcp: Vec::new(),
            account: None,
            sign_in_needed: false,
            place: None,
            profile: String::new(),
            runas: None,
            mcp_off: Vec::new(),
            mcp_auth: None,
            busy: false,
            queue: Vec::new(),
            finished: None,
            draft: String::new(),
            pictures: Vec::new(),
            editor: None,
            left_out: LeftOut::default(),
            send_once: false,
            send_context: true,
            told: None,
            slash_commands: Vec::new(),
            command_names: None,
            command_pick: 0,
            commands: handle.commands,
            events: handle.events,
            titled: false,
            key: String::new(),
            building: false,
            held: Vec::new(),
            prints: HashMap::new(),
            marks: Vec::new(),
            checkpoints: None,
            snapshots: channel(),
            rules: Default::default(),
            budget: Default::default(),
            run: Default::default(),
            carried: Default::default(),
            work_ms: 0,
            last_tick: None,
            last_kept: None,
            stop_pending: None,
            limit_hit: None,
            continued: false,
            ledger_file: crate::agent_limits::file(),
            tool_asks: HashMap::new(),
        }
    }

    /// A session a driver isn't behind, which does nothing but show what it was given: a past one.
    pub fn without_driver(tool: Tool, folder: &Path) -> Self {
        let (commands, _) = channel();
        let (_, events) = channel();
        let mut session = Session::new(tool, folder, Handle { commands, events });
        session.finished = Some(String::new());
        session
    }

    pub fn send_command(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// What the person typed: sent now if the agent is free, otherwise kept to send as it is.
    pub fn say(&mut self, text: &str) {
        self.say_prompt(Prompt::text(text.trim()));
    }

    /// A prompt with more than words: pictures, and the editor's context.
    pub fn say_prompt(&mut self, mut prompt: Prompt) {
        prompt.text = prompt.text.trim().to_string();
        if prompt.is_empty() || self.finished.is_some() {
            return;
        }
        // Past a limit nothing new is begun; what was typed stays in the box.
        if !self.busy
            && let Some(which) = self.over()
        {
            self.items.push(Item::Notice(crate::agent_limits::reached_text(which, &self.budget, &self.used())));
            if self.draft.is_empty() && self.pictures.is_empty() {
                self.draft = prompt.text;
                self.pictures = prompt.images;
            }
            return;
        }
        if self.busy {
            self.queue.push(prompt);
        } else {
            self.prompt(prompt);
        }
    }

    /// What's typed and attached in the box, as a prompt: the pictures, and the editor's context unless it's turned
    /// off or left out. The box is emptied of all of it, and what was left out is back in for the next one.
    pub fn take_prompt(&mut self) -> Prompt {
        let context = self.context_to_send();
        if let Some(now) = self.context_shown() {
            self.told = Some(now);
        }
        self.left_out = LeftOut::default();
        self.send_once = false;
        Prompt { text: std::mem::take(&mut self.draft), images: std::mem::take(&mut self.pictures), context }
    }

    /// What the editor shows that may go with the next prompt: the file's name always, unless left out; what's
    /// selected in it and its problems only when asked for.
    fn context_shown(&self) -> Option<EditorContext> {
        let left_out = if self.send_context || self.send_once { self.left_out } else { LeftOut { selection: true, problems: true, ..self.left_out } };
        self.editor.as_ref().and_then(|editor| editor.without(left_out))
    }

    /// What of [`Self::context_shown`] goes with the next prompt: only what the conversation hasn't been told already.
    /// The same file, selection and problems as last time add nothing, so a long selection isn't paid for again with
    /// every message; a new selection, or problems that changed, go with the file's name.
    pub fn context_to_send(&self) -> Option<EditorContext> {
        let now = self.context_shown()?;
        let Some(told) = self.told.as_ref().filter(|told| told.file == now.file) else { return Some(now) };
        let selection = now.selection.filter(|selected| told.selection.as_ref() != Some(selected));
        let problems = if told.problems == now.problems { Vec::new() } else { now.problems };
        (selection.is_some() || !problems.is_empty()).then_some(EditorContext { file: now.file, selection, problems })
    }

    /// A prompt of the words, pictures and context given, with the person's own choices about the context (the
    /// setting, and what's left out) applied as they are to what's typed in the box.
    #[cfg(test)]
    pub fn take_prompt_with(&mut self, text: &str, pictures: Vec<Image>, editor: Option<EditorContext>) -> Prompt {
        self.draft = text.to_string();
        self.pictures = pictures;
        self.editor = editor;
        self.take_prompt()
    }

    fn prompt(&mut self, prompt: Prompt) {
        if !self.titled && !self.items.iter().any(|item| matches!(item, Item::You(_))) {
            self.title = title_from(if prompt.text.is_empty() { crate::i18n::tr("Picture") } else { &prompt.text });
        }
        self.items.push(Item::You(prompt.text.clone()));
        // The turn's mark is the message's place in the transcript.
        let item = self.items.len() - 1;
        let sent = prompt.sent_with(&self.folder);
        if !sent.is_empty() {
            self.items.push(Item::Sent(sent));
        }
        self.busy = true;
        match self.checkpoints.clone() {
            // The files are kept as they are before the agent is told anything, on a thread so that a big project
            // doesn't hold the window up.
            Some(checkpoints) => {
                self.marks.push(TurnMark::new(item, Snap::Pending));
                let (commands, done) = (self.commands.clone(), self.snapshots.0.clone());
                let label = title_from(if prompt.text.is_empty() { crate::i18n::tr("Picture") } else { &prompt.text });
                let prompt = Command::Prompt(prompt);
                std::thread::spawn(move || {
                    let _ = done.send((item, checkpoints.snapshot(&label)));
                    let _ = commands.send(prompt);
                });
            }
            None => {
                self.marks.push(TurnMark::new(item, Snap::Skipped(String::new())));
                self.send_command(Command::Prompt(prompt));
            }
        }
    }

    /// The commands to offer for what's typed after a `/` at the start of the box: what the tool takes here.
    pub fn offered_commands(&self) -> Vec<&SlashCommand> {
        self.slash_commands.iter().filter(|c| self.command_names.as_ref().is_none_or(|names| names.iter().any(|n| n == &c.name || c.aliases.contains(n)))).collect()
    }

    /// A message waiting to be sent goes now: what the agent is doing is stopped, and this one goes first when it has
    /// (the others still wait their turn after it).
    pub fn send_now(&mut self, place: usize) {
        if place >= self.queue.len() {
            return;
        }
        let prompt = self.queue.remove(place);
        if self.busy {
            self.queue.insert(0, prompt);
            self.stop();
        } else {
            self.prompt(prompt);
        }
    }

    /// Stops the agent's work. What was queued still goes when it has stopped.
    pub fn stop(&mut self) {
        // Builds that were waiting their turn aren't going to run now.
        for held in std::mem::take(&mut self.held) {
            crate::agent_team::team().cancel_waiting(&self.key);
            self.send_command(Command::Answer { id: held.id, answer: Answer::Refuse("The person stopped the session before this could run.".into()) });
        }
        if self.busy {
            self.send_command(Command::Interrupt);
        }
    }

    pub fn answer(&mut self, id: &str, answer: Answer) {
        // A build or test that's allowed goes through the queue, so two sessions don't run one at once.
        let mut command = None;
        for item in &mut self.items {
            if let Item::Permission { permission, decided } = item
                && permission.id == id
                && *decided == Decided::Waiting
            {
                if let (PermissionKind::Command(text), Answer::Allow { .. }) = (&permission.kind, &answer) {
                    command = Some(text.clone());
                }
                *decided = match &answer {
                    Answer::Allow { for_session, .. } => Decided::Allowed { for_session: *for_session },
                    Answer::Refuse(_) => Decided::Refused,
                };
            }
        }
        if let Some(command) = command.filter(|_| !self.key.is_empty()) {
            let mut team = crate::agent_team::team();
            if team.build_part(&command).is_some() {
                match team.build_request(&self.key, &command) {
                    crate::agent_team::Turn::Wait(entry) => {
                        drop(team);
                        self.held.push(Held { id: id.to_string(), answer, entry });
                        return;
                    }
                    crate::agent_team::Turn::Go => self.building = true,
                }
            }
        }
        self.send_command(Command::Answer { id: id.to_string(), answer });
    }

    // flow20

    /// The person's replies to a form (or closing it: `None`).
    pub fn answer_ask(&mut self, id: &str, replies: Option<Vec<Reply>>) {
        let mut found = None;
        for item in &mut self.items {
            if let Item::Ask { ask, state } = item
                && ask.id == id
                && *state == AskState::Waiting
            {
                *state = match &replies {
                    Some(replies) => AskState::Answered(crate::agent_flow::summary(ask, replies)),
                    None => AskState::Cancelled,
                };
                found = Some(ask.clone());
            }
        }
        if let Some(ask) = found {
            // A question the agent put through the tool goes back to the tool's own answer, not to the driver.
            if let Some(reply) = self.tool_asks.remove(id) {
                let _ = reply.send(vec![replies.as_deref().map_or_else(crate::agent_ask_tool::cancelled_text, |replies| crate::agent_ask_tool::answer_text(&ask, replies))]);
                return;
            }
            self.send_command(Command::AnswerAsk { id: id.to_string(), ask, replies });
        }
    }

    /// Starts on a plan the person changed.
    pub fn start_plan(&mut self, id: &str, plan: &str) {
        for item in &mut self.items {
            if let Item::Permission { permission, decided } = item
                && permission.id == id
                && *decided == Decided::Waiting
            {
                *decided = Decided::Allowed { for_session: false };
            }
        }
        self.send_command(Command::StartPlan { id: id.to_string(), plan: plan.to_string() });
    }

    /// Takes in what the checkpoint threads have made.
    fn take_snapshots(&mut self) {
        while let Ok((item, result)) = self.snapshots.1.try_recv() {
            if let Some(mark) = self.marks.iter_mut().find(|m| m.item == item) {
                mark.files = match result {
                    Ok(commit) => Snap::Made(commit),
                    Err(skip) => Snap::Skipped(skip.words().to_string()),
                };
            }
        }
    }

    /// The mark of the person's message at this place in the transcript.
    pub fn mark_at(&self, item: usize) -> Option<&TurnMark> {
        self.marks.iter().find(|m| m.item == item)
    }

    /// Takes the transcript back to before the person's message at `item`, and says what they had written. The
    /// tool's own conversation is a matter for the window (Claude Code is started again from earlier) or, for
    /// Codex, a `Rewind` command.
    pub fn forget_from(&mut self, item: usize) -> Option<String> {
        let Some(Item::You(text)) = self.items.get(item).cloned() else { return None };
        self.items.truncate(item);
        self.marks.retain(|m| m.item < item);
        self.queue.clear();
        self.busy = false;
        Some(text)
    }

    /// The requests waiting for the person.
    pub fn waiting(&self) -> Vec<&Permission> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Permission { permission, decided: Decided::Waiting } => Some(permission),
                _ => None,
            })
            .collect()
    }

    pub fn set_model(&mut self, value: Option<&str>) {
        self.chosen_model = value.map(str::to_string);
        self.send_command(Command::SetModel(value.map(str::to_string)));
    }

    pub fn set_effort(&mut self, effort: &str) {
        self.send_command(Command::SetEffort(effort.to_string()));
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.send_command(Command::SetMode(mode));
    }

    /// Turns an MCP server on or off for the session. The list is shown as it will be at once, and asked for again.
    pub fn mcp_switch(&mut self, name: &str, enabled: bool) {
        if let Some(server) = self.mcp.iter_mut().find(|s| s.name == name && !s.is_own()) {
            server.state = if enabled { crate::agent_account::McpState::Starting } else { crate::agent_account::McpState::Off };
        }
        self.send_command(Command::McpToggle { name: name.to_string(), enabled });
        self.send_command(Command::McpList);
    }

    /// Starts the tool's sign-in to a server that wants one.
    pub fn mcp_sign_in(&mut self, name: &str) {
        self.mcp_auth = Some(crate::agent_mcp::SignIn::new(name));
        self.send_command(Command::McpSignIn(name.to_string()));
    }

    /// Gives up waiting for a sign-in (the person's browser page is left as it is).
    pub fn mcp_sign_in_cancel(&mut self) {
        self.mcp_auth = None;
    }

    /// Hands Claude Code the address the browser ended up at.
    pub fn mcp_callback(&mut self, url: &str) {
        if let Some(auth) = &self.mcp_auth {
            let name = auth.name.clone();
            self.send_command(Command::McpCallback { name, url: url.trim().to_string() });
        }
    }

    fn mcp_auth_event(&mut self, event: &crate::agent_mcp::AuthEvent) {
        use crate::agent_mcp::{AuthEvent, SignIn, SignInStep};
        // What a late word about a sign-in that was cancelled, or about another server, is: ignored.
        let wanted = |name: &String, auth: &Option<SignIn>| auth.as_ref().is_some_and(|a| &a.name == name);
        match event {
            AuthEvent::Address { name, url, callback } if wanted(name, &self.mcp_auth) => {
                if let Some(auth) = self.mcp_auth.as_mut() {
                    auth.url = Some(url.clone());
                    auth.callback = *callback;
                    auth.step = SignInStep::Waiting;
                }
            }
            AuthEvent::Done { name, result } if wanted(name, &self.mcp_auth) => {
                let ok = result.is_ok();
                if let Some(auth) = self.mcp_auth.as_mut() {
                    auth.step = match result {
                        Ok(()) => SignInStep::Done,
                        Err(why) => SignInStep::Failed(why.clone()),
                    };
                }
                if ok {
                    // The program connects the server itself; Codex is also told to read its settings again.
                    if self.tool == Tool::Codex {
                        self.send_command(Command::McpReconnect(name.clone()));
                    }
                    self.send_command(Command::McpList);
                }
            }
            _ => {}
        }
    }

    /// Connects a server again, and asks how it went.
    pub fn mcp_reconnect(&mut self, name: &str) {
        if let Some(server) = self.mcp.iter_mut().find(|s| s.name == name) {
            server.state = crate::agent_account::McpState::Starting;
            server.error = None;
        }
        self.send_command(Command::McpReconnect(name.to_string()));
        self.send_command(Command::McpList);
    }

    pub fn stop_task(&mut self, id: &str) {
        self.send_command(Command::StopTask(id.to_string()));
    }

    /// The efforts the chosen model takes.
    pub fn efforts(&self) -> Vec<String> {
        let wanted = self.chosen_model.as_deref().or(self.model.as_deref());
        let found = self.models.iter().find(|m| Some(m.value.as_str()) == wanted || (wanted.is_none() && m.value == "default"));
        match found {
            Some(model) if !model.efforts.is_empty() => model.efforts.clone(),
            _ => EFFORTS.iter().map(|e| e.to_string()).collect(),
        }
    }

    /// Takes what the driver has said and acts on it. Returns the events, for the window to do what only it can
    /// (open a review, label a file as the agent's).
    pub fn pump(&mut self) -> Vec<Event> {
        let mut seen = Vec::new();
        self.take_snapshots();
        while let Ok(event) = self.events.try_recv() {
            self.apply(&event);
            if !(self.referee(&event) || self.by_rule(&event)) {
                seen.push(event);
            }
        }
        self.tick(std::time::Instant::now());
        self.questions_from_tools();
        self.team_work();
        seen
    }

    /// What the team's rules do about an event. Returns true for one it has dealt with itself, which the window
    /// then isn't told of.
    fn referee(&mut self, event: &Event) -> bool {
        if self.key.is_empty() {
            return false;
        }
        match event {
            // A change to a file another has claimed is refused, with a message saying who has it.
            Event::Permission(permission) => {
                let PermissionKind::Edit { path, .. } = &permission.kind else { return false };
                let refusal = {
                    let team = crate::agent_team::team();
                    team.holder_other_than(&self.key, path).map(|holder| (team.refusal(&holder, path), team.label(&holder), team.shown(&crate::agent_team::normal(path))))
                };
                let Some((message, holder, shown)) = refusal else { return false };
                self.answer(&permission.id, Answer::Refuse(message));
                self.items.push(Item::Notice(crate::i18n::tf!("Refused: {shown} is claimed by {holder}.", shown = shown, holder = holder)));
                true
            }
            Event::ToolUse { id, kind: ToolKind::Command(_), .. } => {
                let others: Vec<PathBuf> = crate::agent_team::team().others_claims(&self.key).into_iter().map(|c| c.path).collect();
                if !others.is_empty() {
                    let before = crate::agent_team::fingerprint(&others);
                    self.prints.insert(id.clone(), (others, before));
                }
                false
            }
            Event::ToolResult { id, is_error, .. } => {
                let kind = self.items.iter().rev().find_map(|item| match item {
                    Item::Tool { id: i, kind, .. } if i == id => Some(kind.clone()),
                    _ => None,
                });
                let mut changed = Vec::new();
                match kind {
                    Some(ToolKind::Command(_)) => {
                        self.build_finished();
                        if let Some((paths, before)) = self.prints.remove(id) {
                            changed = crate::agent_team::changed_between(&before, &crate::agent_team::fingerprint(&paths));
                        }
                    }
                    // Done in a mode that doesn't ask, so it couldn't be refused: it's said what it touched.
                    Some(ToolKind::FileChange(path)) if !is_error => changed.push(path),
                    _ => {}
                }
                if !changed.is_empty() {
                    let lines = crate::agent_team::team().report_changes(&self.key, &changed);
                    self.items.extend(lines.into_iter().map(Item::Notice));
                }
                false
            }
            Event::TurnFinished => {
                self.build_finished();
                false
            }
            Event::Finished(_) => {
                self.build_finished();
                self.held.clear();
                crate::agent_team::team().remove_member(&self.key);
                false
            }
            _ => false,
        }
    }

    fn build_finished(&mut self) {
        if self.building {
            self.building = false;
            crate::agent_team::team().build_done(&self.key);
        }
    }

    /// Each time round: what the team has to say to this session, and the builds whose turn has come.
    fn team_work(&mut self) {
        if self.key.is_empty() {
            return;
        }
        let (notices, ready): (Vec<String>, Vec<usize>) = {
            let mut team = crate::agent_team::team();
            (team.take_notices(&self.key), self.held.iter().enumerate().filter(|(_, h)| team.is_its_turn(h.entry)).map(|(n, _)| n).collect())
        };
        self.items.extend(notices.into_iter().map(Item::Notice));
        for n in ready.into_iter().rev() {
            let held = self.held.remove(n);
            self.building = true;
            self.send_command(Command::Answer { id: held.id, answer: held.answer });
        }
    }

    // ---------- Approve by rule ----------

    /// A request the person's rules let through is answered at once and said in the transcript; any other is
    /// left for the person. Returns true for one that was let through.
    fn by_rule(&mut self, event: &Event) -> bool {
        let Event::Permission(permission) = event else { return false };
        let Some(said) = crate::agent_rules::decide(&self.rules, &self.folder, permission) else { return false };
        self.answer(&permission.id, Answer::Allow { text: None, for_session: false });
        self.items.push(Item::Notice(said));
        true
    }

    // ---------- Limits ----------

    /// What the session has used, in all the runs of its conversation.
    pub fn used(&self) -> crate::agent_limits::Used {
        crate::agent_limits::Used { seconds: self.work_ms / 1000, ..self.run }.plus(self.carried)
    }

    /// Takes up what the same conversation used before this run of the tool (from the file, by its name).
    pub fn carry(&mut self, before: crate::agent_limits::Used) {
        self.carried = before;
    }

    /// The limit that is reached now, unless the person has let it go on once.
    pub fn over(&self) -> Option<crate::agent_limits::Which> {
        if self.continued { None } else { self.budget.reached(&self.used()) }
    }

    /// Time at work is counted from how long the session is busy between one look and the next.
    pub fn tick(&mut self, now: std::time::Instant) {
        if let Some(before) = self.last_tick.filter(|_| self.busy) {
            self.work_ms += u64::try_from(now.saturating_duration_since(before).as_millis()).unwrap_or(0);
            if self.over().is_some() && self.stop_pending.is_none() && self.limit_hit.is_none() {
                self.stop_pending = self.over();
            }
            // Kept now and then while it works, so a session that is closed in the middle isn't forgotten.
            if self.last_kept.is_none_or(|kept| now.saturating_duration_since(kept) > std::time::Duration::from_secs(20)) {
                self.last_kept = Some(now);
                self.keep_used();
            }
        }
        self.last_tick = Some(now);
    }

    fn keep_used(&self) {
        if let Some(name) = &self.session_id {
            crate::agent_limits::keep(self.ledger_file.as_deref(), name, self.used());
        }
    }

    /// A round is a step the agent takes: a tool it uses, or a reply it gives.
    fn count(&mut self, event: &Event) {
        match event {
            Event::ToolUse { parent: None, .. } | Event::TurnFinished => self.run.rounds += 1,
            Event::Usage { cost: Some(cost), .. } => self.run.spend = *cost,
            _ => {}
        }
    }

    /// After an event: if a limit has been reached the session is stopped, after the step it is on (the next
    /// result of a tool, or the end of the turn), and the transcript says which limit and how to go on.
    fn limits_after(&mut self, event: &Event) {
        if matches!(event, Event::Started { .. } | Event::TurnFinished | Event::Finished(_)) {
            self.keep_used();
        }
        let Some(which) = self.over() else {
            self.stop_pending = None;
            self.limit_hit = None;
            return;
        };
        if self.limit_hit.is_some() {
            return;
        }
        self.stop_pending.get_or_insert(which);
        let at_step_end = matches!(event, Event::ToolResult { .. } | Event::TurnFinished);
        if !at_step_end || self.finished.is_some() {
            return;
        }
        let which = self.stop_pending.take().unwrap_or(which);
        self.limit_hit = Some(which);
        if self.busy {
            self.send_command(Command::Interrupt);
        }
        self.items.push(Item::Notice(crate::agent_limits::reached_text(which, &self.budget, &self.used())));
        self.keep_used();
    }

    /// Lets the session go on once, without its limits, until it next stops; if it's idle it's told to carry on.
    pub fn continue_once(&mut self) {
        if self.finished.is_some() {
            return;
        }
        self.continued = true;
        self.limit_hit = None;
        self.stop_pending = None;
        if !self.busy {
            let next = if self.queue.is_empty() { Prompt::text(crate::i18n::tr("Carry on where you stopped.")) } else { self.queue.remove(0) };
            self.prompt(next);
        }
    }

    // ---------- Questions the agent put through a tool ----------

    /// The questions agents have put through `ask_the_person` for this session become forms in the transcript.
    fn questions_from_tools(&mut self) {
        if self.key.is_empty() {
            return;
        }
        for request in crate::agent_ask_tool::take_for(&self.key) {
            self.tool_asks.insert(request.ask.id.clone(), request.reply);
            self.apply(&Event::Ask(request.ask));
        }
    }

    /// Does what one event says to the session's state, and sees whether it brought the session to a limit.
    pub fn apply(&mut self, event: &Event) {
        self.count(event);
        self.apply_event(event);
        self.limits_after(event);
    }

    fn apply_event(&mut self, event: &Event) {
        // The agent can carry on by itself after a turn has ended, when something it left running in the background
        // finishes: that's a turn too, so the panel shows it working and can stop it.
        if !self.busy
            && self.finished.is_none()
            && matches!(event, Event::Text { .. } | Event::TextDelta { .. } | Event::Thinking { .. } | Event::ToolUse { .. })
        {
            self.busy = true;
        }
        match event {
            Event::Ready { models, mode } => {
                self.models.clone_from(models);
                self.mode = *mode;
            }
            Event::Started { session_id, model, mode } => {
                self.session_id = Some(session_id.clone());
                self.model = Some(model.clone());
                self.mode = *mode;
                // Up: how its MCP servers are, and (Codex says it only when asked) who it's signed in as.
                if self.finished.is_none() {
                    self.send_command(Command::McpList);
                    if self.tool == Tool::Codex {
                        self.send_command(Command::AskAccount);
                    }
                }
            }
            Event::Text { id, text, done } => {
                if let Some(Item::Text { text: old, done: was, .. }) = self.items.iter_mut().rev().find(|item| matches!(item, Item::Text { id: i, .. } if i == id)) {
                    old.clone_from(text);
                    *was = *done;
                } else {
                    self.items.push(Item::Text { id: id.clone(), text: text.clone(), done: *done });
                }
            }
            Event::TextDelta { id, text } => {
                if let Some(Item::Text { text: old, .. }) = self.items.iter_mut().rev().find(|item| matches!(item, Item::Text { id: i, .. } if i == id)) {
                    old.push_str(text);
                } else {
                    self.items.push(Item::Text { id: id.clone(), text: text.clone(), done: false });
                }
            }
            Event::Thinking { id, text } => {
                if let Some(Item::Thinking { text: old, .. }) = self.items.iter_mut().rev().find(|item| matches!(item, Item::Thinking { id: i, .. } if i == id)) {
                    old.clone_from(text);
                } else {
                    self.items.push(Item::Thinking { id: id.clone(), text: text.clone() });
                }
            }
            Event::ToolUse { id, name, summary, kind, parent } => {
                if !self.items.iter().any(|item| matches!(item, Item::Tool { id: i, .. } if i == id)) {
                    self.items.push(Item::Tool { id: id.clone(), name: name.clone(), summary: summary.clone(), kind: kind.clone(), parent: parent.clone(), result: None });
                }
            }
            Event::ToolResult { id, text, is_error } => {
                if let Some(Item::Tool { result, .. }) = self.items.iter_mut().rev().find(|item| matches!(item, Item::Tool { id: i, .. } if i == id)) {
                    *result = Some(ToolResult { text: text.clone(), is_error: *is_error });
                }
            }
            Event::Permission(permission) => {
                if !self.items.iter().any(|item| matches!(item, Item::Permission { permission: p, .. } if p.id == permission.id)) {
                    self.items.push(Item::Permission { permission: permission.clone(), decided: Decided::Waiting });
                }
            }
            Event::PermissionGone { id } => {
                for item in &mut self.items {
                    if let Item::Permission { permission, decided } = item
                        && permission.id == *id
                        && *decided == Decided::Waiting
                    {
                        *decided = Decided::Refused;
                    }
                }
            }
            Event::Ask(ask) => {
                if !self.items.iter().any(|item| matches!(item, Item::Ask { ask: a, .. } if a.id == ask.id)) {
                    self.items.push(Item::Ask { ask: ask.clone(), state: AskState::Waiting });
                }
            }
            Event::AskGone { id } => {
                for item in &mut self.items {
                    if let Item::Ask { ask, state } = item
                        && ask.id == *id
                        && *state == AskState::Waiting
                    {
                        *state = AskState::Cancelled;
                    }
                }
            }
            Event::TurnMark { prompt, kept } => {
                if let Some(mark) = self.marks.iter_mut().rev().find(|m| m.prompt.is_none()) {
                    mark.prompt = Some(prompt.clone());
                    mark.kept.clone_from(kept);
                }
            }
            Event::Task(task) => match self.tasks.iter_mut().find(|t| t.id == task.id) {
                // An update may say only what changed: what it leaves empty is kept, and the counts only grow.
                Some(old) => {
                    if !task.description.is_empty() {
                        old.description.clone_from(&task.description);
                    }
                    if !task.kind.is_empty() {
                        old.kind.clone_from(&task.kind);
                    }
                    if task.last_tool.is_some() {
                        old.last_tool.clone_from(&task.last_tool);
                    }
                    old.tokens = old.tokens.max(task.tokens);
                    old.tool_uses = old.tool_uses.max(task.tool_uses);
                    old.state = task.state;
                }
                None => self.tasks.push(task.clone()),
            },
            Event::Usage { tokens, cost } => {
                self.tokens = *tokens;
                if cost.is_some() {
                    self.cost = *cost;
                }
            }
            Event::McpServers(servers) => {
                self.mcp.clone_from(servers);
                // Claude Code doesn't say when a sign-in is done: the server is connected, when it is.
                if let Some(auth) = self.mcp_auth.as_mut()
                    && auth.running()
                    && auth.step == crate::agent_mcp::SignInStep::Waiting
                    && servers.iter().any(|s| s.name == auth.name && s.state == crate::agent_account::McpState::Connected)
                {
                    auth.step = crate::agent_mcp::SignInStep::Done;
                }
            }
            Event::McpAuth(event) => self.mcp_auth_event(event),
            Event::Account(account) => {
                self.account = Some(account.clone());
                self.sign_in_needed = !account.signed_in;
            }
            Event::Context(context) => self.context = Some(*context),
            Event::Commands(commands) => self.slash_commands.clone_from(commands),
            Event::CommandNames(names) => {
                // A command that was only named still gets a place in the list.
                for name in names {
                    if !self.slash_commands.iter().any(|c| &c.name == name || c.aliases.contains(name)) {
                        self.slash_commands.push(SlashCommand { name: name.clone(), ..SlashCommand::default() });
                    }
                }
                self.command_names = Some(names.clone());
            }
            Event::Limits(limits) => self.limits.merge(*limits),
            Event::ModeChanged(mode) => self.mode = *mode,
            Event::ModelChanged(model) => self.model = Some(model.clone()),
            Event::EffortChanged(effort) => self.effort = Some(effort.clone()),
            Event::Title(title) => {
                if !title.trim().is_empty() {
                    self.title.clone_from(title);
                    self.titled = true;
                }
            }
            Event::Notice(text) => self.items.push(Item::Notice(text.clone())),
            Event::Condensed => {
                // The summary may have lost what the editor showed, so it goes again with the next message.
                self.told = None;
                self.items.push(Item::Notice(crate::i18n::tr("The conversation was condensed to make room.").to_string()));
            }
            Event::Error(text) => {
                if crate::agent_account::signed_out(self.tool, text) {
                    self.sign_in_needed = true;
                }
                self.items.push(Item::Error(text.clone()));
            }
            Event::TurnFinished => {
                self.busy = false;
                // Past a limit, what was queued waits for the person to raise it or press Continue once.
                let held_back = self.over().is_some();
                self.continued = false;
                if self.queue.is_empty() || held_back {
                    self.ask_after_turn();
                } else {
                    let next = self.queue.remove(0);
                    self.ask_after_turn();
                    self.prompt(next);
                }
            }
            Event::Finished(why) => {
                if crate::agent_account::signed_out(self.tool, why) {
                    self.sign_in_needed = true;
                }
                self.busy = false;
                self.finished = Some(why.clone());
                for item in &mut self.items {
                    if let Item::Permission { decided, .. } = item
                        && *decided == Decided::Waiting
                    {
                        *decided = Decided::Refused;
                    }
                    if let Item::Ask { state, .. } = item
                        && *state == AskState::Waiting
                    {
                        *state = AskState::Cancelled;
                    }
                }
                for (_, reply) in self.tool_asks.drain() {
                    let _ = reply.send(vec![crate::agent_ask_tool::cancelled_text()]);
                }
            }
        }
    }

    /// After each turn: how full the context is, and what's left of the plan.
    fn ask_after_turn(&mut self) {
        self.send_command(Command::AskContext);
        self.send_command(Command::AskUsage);
    }

    /// The tasks still running.
    pub fn running_tasks(&self) -> Vec<&Task> {
        self.tasks.iter().filter(|task| task.state == TaskState::Running).collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.key.is_empty() {
            crate::agent_team::team().remove_member(&self.key);
        }
        let _ = self.commands.send(Command::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> (Session, Sender<Event>, Receiver<Command>) {
        let (commands, command_rx) = channel();
        let (event_tx, events) = channel();
        (Session::new(Tool::Claude, Path::new("/p"), Handle { commands, events }), event_tx, command_rx)
    }

    fn commands(rx: &Receiver<Command>) -> Vec<Command> {
        rx.try_iter().collect()
    }

    #[test]
    fn send_now_stops_the_turn_and_sends_that_message_first() {
        let (mut s, events, rx) = session();
        s.say("first");
        s.say("second");
        s.say("third");
        assert_eq!(s.queue, vec!["second".to_string(), "third".to_string()]);
        s.send_now(1);
        assert_eq!(s.queue, vec!["third".to_string(), "second".to_string()], "the one chosen goes first, the rest after");
        assert!(commands(&rx).contains(&Command::Interrupt), "what the agent was doing is stopped");
        events.send(Event::TurnFinished).unwrap();
        s.pump();
        assert!(s.busy && s.queue == vec!["second".to_string()], "it went as soon as the turn stopped: {:?}", s.queue);
        assert!(commands(&rx).contains(&Command::Prompt("third".into())));
    }

    #[test]
    fn a_message_while_busy_is_queued_and_sent_when_the_turn_ends() {
        let (mut s, events, rx) = session();
        s.say("first");
        s.say("second");
        assert_eq!(s.queue, vec!["second".to_string()]);
        assert_eq!(commands(&rx), vec![Command::Prompt("first".into())]);
        events.send(Event::TurnFinished).unwrap();
        s.pump();
        assert!(s.queue.is_empty());
        assert!(s.busy, "the queued one is now being worked on");
        assert_eq!(commands(&rx), vec![Command::AskContext, Command::AskUsage, Command::Prompt("second".into())]);
        assert_eq!(s.items, vec![Item::You("first".into()), Item::You("second".into())]);
    }

    #[test]
    fn the_first_message_makes_the_title_unless_the_tool_gave_one() {
        let (mut s, events, _rx) = session();
        s.say("Fix the bug in the parser, which loses the last line of every file it reads");
        assert_eq!(s.title, "Fix the bug in the parser, which loses t\u{2026}");
        events.send(Event::Title("Parser bug".into())).unwrap();
        s.pump();
        assert_eq!(s.title, "Parser bug");
        let (mut t, events, _rx) = session();
        events.send(Event::Title("Named first".into())).unwrap();
        t.pump();
        t.say("something else");
        assert_eq!(t.title, "Named first");
    }

    #[test]
    fn streamed_text_grows_and_the_whole_message_replaces_it() {
        let (mut s, _e, _rx) = session();
        s.apply(&Event::TextDelta { id: "m1".into(), text: "Hel".into() });
        s.apply(&Event::TextDelta { id: "m1".into(), text: "lo".into() });
        assert_eq!(s.items, vec![Item::Text { id: "m1".into(), text: "Hello".into(), done: false }]);
        s.apply(&Event::Text { id: "m1".into(), text: "Hello there".into(), done: true });
        assert_eq!(s.items, vec![Item::Text { id: "m1".into(), text: "Hello there".into(), done: true }]);
    }

    /// After a turn has ended the agent can start another by itself (Claude Code does when a command it left running
    /// in the background finishes): the session shows it working until that turn ends too.
    #[test]
    fn a_turn_the_agent_starts_by_itself_shows_it_working() {
        let (mut s, _e, _rx) = session();
        assert!(!s.busy);
        s.apply(&Event::Text { id: "m9".into(), text: "FINISHED".into(), done: true });
        assert!(s.busy, "working again");
        s.apply(&Event::TurnFinished);
        assert!(!s.busy);
        s.apply(&Event::Finished("ended".into()));
        s.apply(&Event::Text { id: "m10".into(), text: "late".into(), done: true });
        assert!(!s.busy, "not once the session has ended");
    }

    #[test]
    fn a_tool_use_gets_its_result_once() {
        let (mut s, _e, _rx) = session();
        let use_ = Event::ToolUse { id: "t".into(), name: "Read".into(), summary: "Read a.rs".into(), kind: ToolKind::Other, parent: None };
        s.apply(&use_);
        s.apply(&use_);
        s.apply(&Event::ToolResult { id: "t".into(), text: "ok".into(), is_error: false });
        assert_eq!(s.items.len(), 1);
        assert!(matches!(&s.items[0], Item::Tool { result: Some(ToolResult { text, .. }), .. } if text == "ok"));
    }

    #[test]
    fn answering_marks_the_request_and_tells_the_driver() {
        let (mut s, _e, rx) = session();
        let permission = Permission { id: "p1".into(), tool: "Bash".into(), title: "Run ls".into(), detail: String::new(), kind: PermissionKind::Command("ls".into()), can_remember: true };
        s.apply(&Event::Permission(permission));
        assert_eq!(s.waiting().len(), 1);
        s.answer("p1", Answer::Allow { text: None, for_session: true });
        assert!(s.waiting().is_empty());
        assert!(matches!(&s.items[0], Item::Permission { decided: Decided::Allowed { for_session: true }, .. }));
        assert_eq!(commands(&rx), vec![Command::Answer { id: "p1".into(), answer: Answer::Allow { text: None, for_session: true } }]);
    }

    #[test]
    fn tasks_update_in_place_and_the_running_ones_are_counted() {
        let (mut s, _e, _rx) = session();
        s.apply(&Event::Task(Task { id: "a".into(), description: "Look".into(), ..Task::default() }));
        s.apply(&Event::Task(Task { id: "a".into(), description: "Look".into(), tool_uses: 3, tokens: 900, last_tool: Some("Read".into()), ..Task::default() }));
        assert_eq!(s.tasks.len(), 1);
        assert_eq!(s.running_tasks()[0].tool_uses, 3);
        s.apply(&Event::Task(Task { id: "a".into(), state: TaskState::Done, ..Task::default() }));
        assert!(s.running_tasks().is_empty());
    }

    #[test]
    fn limits_merge_and_keep_what_the_newer_leaves_out() {
        let mut limits = Limits { five_hour: Some(Limit { percent: 40.0, resets: Some(1) }), week: None };
        limits.merge(Limits { five_hour: None, week: Some(Limit { percent: 10.0, resets: None }) });
        assert_eq!(limits.five_hour.unwrap().percent, 40.0);
        assert_eq!(limits.week.unwrap().percent, 10.0);
    }

    #[test]
    fn the_tool_going_refuses_what_was_waiting_and_stops_further_messages() {
        let (mut s, _e, rx) = session();
        let permission = Permission { id: "p1".into(), tool: "Bash".into(), title: "x".into(), detail: String::new(), kind: PermissionKind::Other, can_remember: false };
        s.apply(&Event::Permission(permission));
        s.apply(&Event::Finished("exited".into()));
        assert!(s.waiting().is_empty());
        s.say("hello");
        assert!(commands(&rx).is_empty());
        assert!(s.items.iter().all(|item| !matches!(item, Item::You(_))));
    }

    #[test]
    fn efforts_follow_the_chosen_model() {
        let (mut s, _e, _rx) = session();
        s.models = vec![
            ModelChoice { value: "default".into(), name: "Default".into(), efforts: vec!["low".into(), "high".into()] },
            ModelChoice { value: "old".into(), name: "Old".into(), efforts: vec![] },
        ];
        assert_eq!(s.efforts(), vec!["low", "high"], "the default model's");
        s.chosen_model = Some("old".into());
        assert_eq!(s.efforts().len(), 5, "a model that doesn't say takes the usual");
    }

    #[test]
    fn context_percentages_are_kept_in_range() {
        assert_eq!(Context { used: 250, max: 1000 }.percent(), 25.0);
        assert_eq!(Context { used: 5, max: 0 }.percent(), 0.0);
        assert_eq!(Context { used: 2000, max: 1000 }.percent(), 100.0);
    }

    #[test]
    fn a_selection_goes_once_and_again_only_when_it_changes_or_the_conversation_is_condensed() {
        use crate::agent_prompt::{Problem, Selected, Severity};
        let (mut s, events, _rx) = session();
        let selected = |text: &str| Some(Selected { first: 3, last: 9, text: text.into() });
        let problem = |message: &str| Problem { line: 4, severity: Severity::Warning, message: message.into() };
        let editor = EditorContext { file: Some("/p/a.rs".into()), selection: selected(&"long text ".repeat(500)), problems: vec![problem("unused")] };
        s.editor = Some(editor.clone());
        s.draft = "first".into();
        assert_eq!(s.take_prompt().context.as_ref(), Some(&editor), "all of it, the first time");
        s.draft = "second".into();
        assert_eq!(s.context_to_send(), None);
        assert_eq!(s.take_prompt().context, None, "the same selection and problems aren't paid for again");
        // Only what changed goes, with the file's name: a new selection, then problems that changed.
        s.editor = Some(EditorContext { selection: selected("other"), ..editor.clone() });
        s.draft = "third".into();
        assert_eq!(s.take_prompt().context, Some(EditorContext { file: editor.file.clone(), selection: selected("other"), problems: Vec::new() }));
        s.editor = Some(EditorContext { selection: selected("other"), problems: vec![problem("unused"), problem("dead code")], ..editor.clone() });
        s.draft = "fourth".into();
        assert_eq!(s.take_prompt().context, Some(EditorContext { file: editor.file.clone(), selection: None, problems: vec![problem("unused"), problem("dead code")] }));
        // Another file is news.
        s.editor = Some(EditorContext { file: Some("/p/b.rs".into()), selection: None, problems: Vec::new() });
        s.draft = "fifth".into();
        assert_eq!(s.take_prompt().context.and_then(|c| c.file), Some("/p/b.rs".into()));
        // Condensed, the conversation may have lost it, so it goes again.
        events.send(Event::Condensed).unwrap();
        s.pump();
        assert!(s.told.is_none());
        assert!(matches!(s.items.last(), Some(Item::Notice(text)) if text.contains("condensed")));
        s.draft = "sixth".into();
        assert_eq!(s.take_prompt().context.and_then(|c| c.file), Some("/p/b.rs".into()));
    }

    #[test]
    fn the_prompt_taken_from_the_box_has_what_isnt_left_out() {
        use crate::agent_prompt::{Problem, Selected, Severity};
        let (mut s, _e, rx) = session();
        let editor = EditorContext { file: Some("/p/a.rs".into()), selection: Some(Selected { first: 1, last: 2, text: "x".into() }), problems: vec![Problem { line: 1, severity: Severity::Error, message: "m".into() }] };
        let image = Image { mime: "image/png", data: vec![9], name: "a.png".into() };
        s.draft = "do it".into();
        s.pictures = vec![image.clone()];
        s.editor = Some(editor.clone());
        s.left_out = LeftOut { selection: true, ..LeftOut::default() };
        let prompt = s.take_prompt();
        assert_eq!(prompt, Prompt { text: "do it".into(), images: vec![image], context: Some(EditorContext { selection: None, ..editor.clone() }) });
        assert!(s.draft.is_empty() && s.pictures.is_empty(), "the box is emptied");
        assert_eq!(s.left_out, LeftOut::default(), "what was left out is back for the next one");
        // The setting turns it all off.
        // With the setting off, only the file's name goes (0.22.1: the agent reads the file itself if it needs to).
        s.send_context = false;
        s.draft = "again".into();
        assert_eq!(s.take_prompt().context, None, "the file's name went with the message before");
        s.told = None;
        s.draft = "again, in a new conversation".into();
        assert_eq!(s.take_prompt().context, Some(EditorContext { file: editor.file.clone(), ..EditorContext::default() }));
        // Asked for from the row above the box, the selection and problems go with that one message only.
        s.send_once = true;
        s.draft = "this one".into();
        assert_eq!(s.take_prompt().context.as_ref(), Some(&editor));
        assert!(!s.send_once);
        s.draft = "and on".into();
        assert_eq!(s.take_prompt().context, None, "the agent has the file's name already");
        // Left out with its ×, not even the name goes.
        s.left_out = LeftOut { file: true, ..LeftOut::default() };
        s.draft = "nothing".into();
        assert_eq!(s.take_prompt().context, None);
        // A picture alone is a prompt; and nothing at all isn't.
        s.say_prompt(Prompt { images: vec![Image { mime: "image/png", data: vec![9], name: "a.png".into() }], ..Prompt::default() });
        assert!(matches!(commands(&rx)[..], [Command::Prompt(ref p)] if p.images.len() == 1));
        assert_eq!(s.title, "Picture");
        s.busy = false;
        s.say_prompt(Prompt::default());
        assert!(commands(&rx).is_empty());
    }

    #[test]
    fn commands_are_offered_as_named_and_replaced_by_a_newer_list() {
        let (mut s, events, _rx) = session();
        let one = |name: &str| SlashCommand { name: name.into(), description: "d".into(), ..SlashCommand::default() };
        events.send(Event::Commands(vec![one("a"), one("b"), one("c")])).unwrap();
        s.pump();
        assert_eq!(s.offered_commands().len(), 3, "all until it says which it takes");
        events.send(Event::CommandNames(vec!["a".into(), "c".into(), "d".into()])).unwrap();
        s.pump();
        assert_eq!(s.offered_commands().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["a", "c", "d"], "d was only named, and is still offered");
        events.send(Event::Commands(vec![one("a"), one("b")])).unwrap();
        s.pump();
        assert_eq!(s.offered_commands().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["a"]);
    }
}
