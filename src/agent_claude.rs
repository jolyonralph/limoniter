//! Claude Code as an agent session's driver. It runs the `claude` program as Claude Code's own VS Code extension
//! does: `claude -p` with JSON lines in both directions (`--input-format stream-json --output-format stream-json`)
//! and every tool use put to Limoniter first (`--permission-prompt-tool stdio`). Here the lines are turned into
//! [`Event`]s and the session's [`Command`]s into lines; the process and its threads are at the end.
//!
//! What's known of the lines comes from Claude Code 2.1.332's own schemas and from running it; where that differs
//! from what the research notes guessed, it's said in the comments.

use crate::agent_session::{Answer, Command, Context, Event, Handle, Limit, Limits, Mode, ModelChoice, Permission, PermissionKind, SlashCommand, Task, TaskState, Tokens, ToolKind};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ---------- Naming things as Claude Code does ----------

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Ask => "default",
        Mode::AcceptEdits => "acceptEdits",
        Mode::Plan => "plan",
        Mode::Auto => "auto",
        Mode::Bypass => "bypassPermissions",
    }
}

/// A mode as Claude Code names it. One that Limoniter has no word for (`dontAsk`) is taken as asking.
pub fn mode_from(name: &str) -> Mode {
    match name {
        "acceptEdits" => Mode::AcceptEdits,
        "plan" => Mode::Plan,
        "auto" => Mode::Auto,
        "bypassPermissions" => Mode::Bypass,
        _ => Mode::Ask,
    }
}

/// What a new session is started with.
pub struct Options {
    /// The program to run, `claude`; and anything that goes before its own arguments (what a test's stand-in
    /// is run by, or `claude` itself when something else runs it, as `wsl.exe` would).
    pub program: String,
    pub prefix: Vec<String>,
    pub folder: PathBuf,
    pub mode: Mode,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// A conversation to take up again.
    pub resume: Option<String>,
    /// The port of Limoniter's IDE server, if the session may use it.
    pub ide_port: Option<u16>,
    /// Limoniter's task board and claims for the session, offered as an MCP server in a file made for it.
    pub mcp: Option<crate::agent_codex::Mcp>,
    /// Set when the program runs in WSL: how the paths in what's said each way are translated.
    pub wsl: Option<crate::agent_wsl::Paths>,
    /// Environment for the program on this computer (an account's folder). In WSL it goes in what runs the program.
    pub env: Vec<(String, String)>,
    /// Set when the program runs as another user: sudo's password goes to its input first, and the MCP settings are
    /// given inline (a file of the person's own isn't the user's to read).
    pub runas: Option<crate::agent_runas::Launch>,
    /// Called when there's something new for the window to look at.
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

/// The MCP settings for one session, in a file the program is told of with `--mcp-config`. The file is the
/// person's only and holds the key to Limoniter's server, so it's made readable by them alone where that's a thing.
pub fn mcp_config(mcp: &crate::agent_codex::Mcp) -> Value {
    json!({"mcpServers": {"limoniter": {"type": "http", "url": mcp.url, "headers": {"Authorization": format!("Bearer {}", mcp.token), crate::claude_ide::SESSION_HEADER: mcp.who}}}})
}

/// The variable that carries the key to Limoniter's server for a session run as another user, so that the key is
/// never on a command line: the settings name it as `${LIMONITER_MCP_TOKEN}` and the program fills it in.
pub const MCP_TOKEN_VAR: &str = "LIMONITER_MCP_TOKEN";

/// The MCP settings as text for `--mcp-config` itself, for a session run as another user: a file made by the person
/// (mode 0600) can't be read by that user, and a file they could read could be read by anyone. The key is in the
/// environment ([`MCP_TOKEN_VAR`]), not in the text.
pub fn inline_mcp_config(mcp: &crate::agent_codex::Mcp) -> String {
    let named = crate::agent_codex::Mcp { token: format!("${{{MCP_TOKEN_VAR}}}"), ..mcp.clone() };
    mcp_config(&named).to_string()
}

fn write_mcp_config(mcp: &crate::agent_codex::Mcp) -> Option<PathBuf> {
    let name: String = mcp.who.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let file = std::env::temp_dir().join(format!("limoniter-mcp-{}-{name}.json", std::process::id()));
    std::fs::write(&file, mcp_config(mcp).to_string()).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    Some(file)
}

/// The arguments the program is run with. Research said `--permission-prompt-tool stdio` and the two formats were
/// all it needed; the CLI also needs `-p`, since a stream of JSON in is only taken in print mode.
pub fn arguments(options: &Options) -> Vec<String> {
    let mut args: Vec<String> = options.prefix.clone();
    for part in ["-p", "--output-format", "stream-json", "--input-format", "stream-json", "--verbose", "--include-partial-messages", "--permission-prompt-tool", "stdio", "--permission-mode", mode_name(options.mode)] {
        args.push(part.to_string());
    }
    // The CLI only lets the mode be changed to Bypass later if it was started with this, and it refuses it
    // altogether as root, so it's given only to a session that starts in Bypass.
    if options.mode == Mode::Bypass {
        args.push("--allow-dangerously-skip-permissions".to_string());
    }
    if let Some(model) = options.model.as_deref().filter(|m| !m.is_empty() && *m != "default") {
        args.extend(["--model".to_string(), model.to_string()]);
    }
    if let Some(effort) = options.effort.as_deref().filter(|e| !e.is_empty()) {
        args.extend(["--effort".to_string(), effort.to_string()]);
    }
    if let Some(id) = options.resume.as_deref() {
        args.extend(["--resume".to_string(), id.to_string()]);
    }
    if options.ide_port.is_some() {
        args.push("--ide".to_string());
    }
    args
}

// ---------- What a tool use looks like in the transcript ----------

/// A path as the person knows it: relative to the project's folder when it's inside.
pub fn short_path(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder).map(|p| p.display().to_string()).ok().filter(|p| !p.is_empty()).unwrap_or_else(|| path.display().to_string())
}

fn first_line(text: &str, most: usize) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    if line.chars().count() > most { format!("{}\u{2026}", line.chars().take(most).collect::<String>()) } else { line.to_string() }
}

fn text_of<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The path a file tool works on.
fn file_of(input: &Value) -> Option<PathBuf> {
    ["file_path", "notebook_path", "path"].iter().find_map(|key| input.get(key).and_then(Value::as_str)).map(PathBuf::from)
}

/// One line for a tool use, and what kind of thing it is.
pub fn describe(name: &str, input: &Value, folder: &Path) -> (String, ToolKind) {
    let file = file_of(input);
    let shown = file.as_deref().map(|p| short_path(p, folder)).unwrap_or_default();
    match name {
        "Read" => (crate::i18n::tf!("Read {}", shown), ToolKind::Other),
        "Edit" | "MultiEdit" | "NotebookEdit" => (crate::i18n::tf!("Edit {}", shown), file.map_or(ToolKind::Other, ToolKind::FileChange)),
        "Write" => (crate::i18n::tf!("Write {}", shown), file.map_or(ToolKind::Other, ToolKind::FileChange)),
        "Bash" => {
            let command = text_of(input, "command");
            (crate::i18n::tf!("Ran {}", first_line(command, 80)), ToolKind::Command(command.to_string()))
        }
        "Grep" => ({ let shown = text_of(input, "pattern"); crate::i18n::tf!("Searched for {}", shown) }, ToolKind::Other),
        "Glob" => ({ let shown = text_of(input, "pattern"); crate::i18n::tf!("Listed files matching {}", shown) }, ToolKind::Other),
        "WebFetch" => ({ let shown = text_of(input, "url"); crate::i18n::tf!("Fetched {}", shown) }, ToolKind::Other),
        "WebSearch" => ({ let shown = text_of(input, "query"); crate::i18n::tf!("Searched the web for {}", shown) }, ToolKind::Other),
        "TodoWrite" => (crate::i18n::tr("Updated the to-do list").to_string(), ToolKind::Other),
        // Claude Code 2.1.332 calls the subagent tool "Agent"; it was "Task" before.
        "Agent" | "Task" => ({ let shown = text_of(input, "description"); crate::i18n::tf!("Subagent: {}", shown) }, ToolKind::Other),
        _ => {
            let first = input.as_object().and_then(|o| o.values().find_map(Value::as_str)).map(|s| first_line(s, 60)).unwrap_or_default();
            (if first.is_empty() { name.to_string() } else { format!("{name} {first}") }, ToolKind::Other)
        }
    }
}

// ---------- The file an edit would leave ----------

fn replace_in(text: &str, old: &str, new: &str, all: bool) -> Option<String> {
    if old.is_empty() {
        return text.is_empty().then(|| new.to_string());
    }
    let count = text.matches(old).count();
    if count == 0 || (count > 1 && !all) {
        return None;
    }
    Some(if all { text.replace(old, new) } else { text.replacen(old, new, 1) })
}

/// The same, trying the file's own line ends if it uses CRLF and the tool wrote LF.
fn replace_like_the_tool(text: &str, old: &str, new: &str, all: bool) -> Option<String> {
    replace_in(text, old, new, all).or_else(|| {
        if text.contains("\r\n") && !old.contains('\r') {
            let crlf = |s: &str| s.replace("\r\n", "\n").replace('\n', "\r\n");
            replace_in(text, &crlf(old), &crlf(new), all)
        } else {
            None
        }
    })
}

/// What a file would be after an edit tool's change, with the path. `current` is the file now (None if there's
/// none yet). None for a tool this doesn't know, or an edit that doesn't fit the file.
pub fn proposed_text(tool: &str, input: &Value, current: Option<&str>) -> Option<(PathBuf, String)> {
    let path = file_of(input)?;
    let now = current.unwrap_or("");
    match tool {
        "Write" => Some((path, text_of(input, "content").to_string())),
        "Edit" => {
            let all = input.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
            let text = replace_like_the_tool(now, text_of(input, "old_string"), text_of(input, "new_string"), all)?;
            Some((path, text))
        }
        "MultiEdit" => {
            let mut text = now.to_string();
            for edit in input.get("edits")?.as_array()? {
                let all = edit.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
                text = replace_like_the_tool(&text, text_of(edit, "old_string"), text_of(edit, "new_string"), all)?;
            }
            Some((path, text))
        }
        _ => None,
    }
}

/// The tool's input after the person has changed the proposed file in the review: the same tool, made to leave
/// the file as reviewed. `current` is the file as it is now.
pub fn reviewed_input(tool: &str, input: &Value, current: Option<&str>, reviewed: &str) -> Value {
    let mut updated = input.clone();
    let Some(object) = updated.as_object_mut() else { return updated };
    match tool {
        "Write" => {
            object.insert("content".into(), json!(reviewed));
        }
        "Edit" => {
            object.insert("old_string".into(), json!(current.unwrap_or("")));
            object.insert("new_string".into(), json!(reviewed));
            object.insert("replace_all".into(), json!(false));
        }
        "MultiEdit" => {
            object.insert("edits".into(), json!([{"old_string": current.unwrap_or(""), "new_string": reviewed}]));
        }
        _ => {}
    }
    updated
}

// ---------- The lines ----------

/// What `mcp_authenticate` answers: the address to sign in on (and whether the program waits to be told where the
/// browser ended up), or that nothing is needed (`requiresUserAction` false: it was signed in already).
fn auth_from(name: String, body: &Value) -> crate::agent_mcp::AuthEvent {
    use crate::agent_mcp::AuthEvent;
    match body.get("authUrl").and_then(Value::as_str).filter(|u| !u.is_empty()) {
        Some(url) if body.get("requiresUserAction").and_then(Value::as_bool).unwrap_or(true) => AuthEvent::Address { name, url: url.to_string(), callback: body.get("callbackExpected").and_then(Value::as_bool).unwrap_or(false) },
        _ => AuthEvent::Done { name, result: Ok(()) },
    }
}

/// What was asked by a control request of ours, to know what its answer is.
enum Asked {
    Initialize,
    Context,
    Usage,
    Model(Option<String>),
    Effort(String),
    Mode(Mode),
    /// The list of MCP servers.
    Mcp,
    /// Switching or reconnecting the MCP server of this name.
    McpAction(String),
    /// agent22: the sign-in to this server, and handing it the address the browser ended on.
    McpAuth(String),
    McpCallback(String),
    Other,
}

/// A permission request, kept until it's answered.
struct Pending {
    tool: String,
    input: Value,
    suggestions: Vec<Value>,
    /// The file as it was when the edit was proposed.
    current: Option<String>,
    proposed: Option<String>,
}

#[derive(Default)]
pub struct State {
    folder: PathBuf,
    asked: HashMap<String, Asked>,
    pending: HashMap<String, Pending>,
    next: u64,
    /// The message being streamed, and for each of its blocks (by index) the id it has in the transcript.
    message: String,
    blocks: HashMap<u64, String>,
    thinking: HashMap<String, String>,
    /// How many text and thinking blocks of each message have been seen streaming, and in the finished messages,
    /// to give the same block the same id both ways.
    streamed: HashMap<String, (u32, u32)>,
    finished: HashMap<String, (u32, u32)>,
    /// The turn is being stopped, so its ending is told so.
    interrupting: bool,
    /// Tokens added up from each turn's own count, for when the CLI doesn't give its running total.
    tokens: Tokens,
    // flow20: where the conversation stands, for rewinding it to before a turn.
    /// The last entry of the conversation (by Claude Code's id for it).
    last_entry: Option<String>,
    prompts: u64,
    /// Events that come from what the person asked, to be sent on with the lines.
    outbox: Vec<Event>,
}

fn text_content(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// The models in an `initialize` or `list_models` answer.
pub fn models_from(response: &Value) -> Vec<ModelChoice> {
    let Some(models) = response.get("models").and_then(Value::as_array) else { return Vec::new() };
    models
        .iter()
        .filter_map(|m| {
            let value = m.get("value")?.as_str()?.to_string();
            let name = m.get("displayName").and_then(Value::as_str).unwrap_or(&value).to_string();
            let efforts = m.get("supportedEffortLevels").and_then(Value::as_array).map(|levels| levels.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default();
            Some(ModelChoice { value, name, efforts })
        })
        .collect()
}

/// Commands the terminal's own screens run (pickers and dialogs), which have nothing to show in a session like this
/// one. The program's `init` message names the ones it takes and narrows the list further.
const TERMINAL_ONLY: [&str; 14] = ["agents", "color", "config", "doctor", "focus", "heapdump", "mcp", "output-style", "import", "rename", "insights", "auto-mode-setup", "list-agents", "team-onboarding"];

/// The slash commands and skills in an `initialize` answer, with their descriptions.
pub fn commands_from(response: &Value) -> Vec<SlashCommand> {
    let Some(commands) = response.get("commands").and_then(Value::as_array) else { return Vec::new() };
    commands
        .iter()
        .filter_map(|c| {
            let name = c.get("name")?.as_str()?.to_string();
            if name.starts_with("__") || TERMINAL_ONLY.contains(&name.as_str()) {
                return None;
            }
            let text = |key: &str| c.get(key).and_then(Value::as_str).unwrap_or("").to_string();
            let aliases = c.get("aliases").and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_string)).collect()).unwrap_or_default();
            Some(SlashCommand { name, description: text("description"), hint: text("argumentHint"), aliases })
        })
        .collect()
}

/// A time as seconds since 1970, from the ISO 8601 `get_usage` gives.
fn epoch_of(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp())
}

fn limits_from_usage(response: &Value) -> Limits {
    let one = |key: &str| {
        let window = response.get("rate_limits")?.get(key)?;
        let percent = window.get("utilization")?.as_f64()? as f32;
        Some(Limit { percent, resets: window.get("resets_at").and_then(Value::as_str).and_then(epoch_of) })
    };
    Limits { five_hour: one("five_hour"), week: one("seven_day") }
}

/// A `rate_limit_event`'s windows. They say use as a fraction (0.42 is 42%), where `get_usage` says it in percent.
fn limits_from_event(event: &Value) -> Limits {
    let Some(windows) = event.get("rate_limit_info").and_then(|i| i.get("unifiedWindows")) else { return Limits::default() };
    let one = |key: &str| {
        let window = windows.get(key)?;
        let fraction = window.get("utilization")?.as_f64()? as f32;
        Some(Limit { percent: fraction * 100.0, resets: window.get("resetsAt").and_then(Value::as_i64) })
    };
    Limits { five_hour: one("five_hour"), week: one("seven_day") }
}

impl State {
    pub fn new(folder: &Path) -> Self {
        State { folder: folder.to_path_buf(), ..State::default() }
    }

    fn request(&mut self, asked: Asked, body: Value) -> String {
        self.next += 1;
        let id = format!("lim-{}", self.next);
        self.asked.insert(id.clone(), asked);
        json!({"type": "control_request", "request_id": id, "request": body}).to_string()
    }

    /// The line that begins the conversation with the program.
    pub fn initialize(&mut self) -> String {
        self.request(Asked::Initialize, json!({"subtype": "initialize"}))
    }

    /// What the person asked, as lines to send.
    pub fn command(&mut self, command: Command) -> Vec<String> {
        match command {
            Command::Prompt(prompt) => {
                self.interrupting = false;
                // The message is given an id of Limoniter's, so that the conversation can be taken back to before it.
                self.prompts += 1;
                let uuid = new_uuid(self.prompts);
                self.outbox.push(Event::TurnMark { prompt: uuid.clone(), kept: self.last_entry.replace(uuid.clone()) });
                vec![json!({"type": "user", "uuid": uuid, "message": {"role": "user", "content": prompt.claude_content(&self.folder)}}).to_string()]
            }
            Command::Interrupt => {
                self.interrupting = true;
                vec![self.request(Asked::Other, json!({"subtype": "interrupt"}))]
            }
            Command::SetModel(model) => vec![self.request(Asked::Model(model.clone()), json!({"subtype": "set_model", "model": model}))],
            // Claude Code has no request for effort of its own; it's a setting, as `/effort` changes it.
            Command::SetEffort(effort) => vec![self.request(Asked::Effort(effort.clone()), json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": effort}}))],
            Command::SetMode(mode) => vec![self.request(Asked::Mode(mode), json!({"subtype": "set_permission_mode", "mode": mode_name(mode)}))],
            Command::StopTask(id) => vec![self.request(Asked::Other, json!({"subtype": "stop_task", "task_id": id}))],
            Command::AskContext => vec![self.request(Asked::Context, json!({"subtype": "get_context_usage"}))],
            Command::AskUsage => vec![self.request(Asked::Usage, json!({"subtype": "get_usage"}))],
            // account20: `mcp_status`, `mcp_toggle` and `mcp_reconnect` are the control requests Claude Code's own SDK
            // sends for these (found in the 2.1.336 program). The account comes with `initialize`, so it isn't asked for.
            Command::McpList => vec![self.request(Asked::Mcp, json!({"subtype": "mcp_status"}))],
            Command::McpToggle { name, enabled } => vec![self.request(Asked::McpAction(name.clone()), json!({"subtype": "mcp_toggle", "serverName": name, "enabled": enabled}))],
            Command::McpReconnect(name) => vec![self.request(Asked::McpAction(name.clone()), json!({"subtype": "mcp_reconnect", "serverName": name}))],
            Command::AskAccount => Vec::new(),
            // Claude Code's own settings are switched with its own commands, not written from here.
            Command::McpWriteConfig { .. } => Vec::new(),
            Command::McpSignIn(name) => vec![self.request(Asked::McpAuth(name.clone()), json!({"subtype": "mcp_authenticate", "serverName": name}))],
            Command::McpCallback { name, url } => vec![self.request(Asked::McpCallback(name.clone()), json!({"subtype": "mcp_oauth_callback_url", "serverName": name, "callbackUrl": url}))],
            Command::Answer { id, answer } => self.answer(&id, answer),
            Command::AnswerAsk { id, ask, replies } => self.answer_ask(&id, &ask, replies.as_deref()),
            Command::StartPlan { id, plan } => self.start_plan(&id, &plan),
            // The conversation is taken back by starting Claude Code again from an earlier entry (the window does).
            Command::Rewind { .. } => Vec::new(),
            Command::Close => Vec::new(),
        }
    }

    fn answer(&mut self, id: &str, answer: Answer) -> Vec<String> {
        let Some(pending) = self.pending.remove(id) else { return Vec::new() };
        let response = match answer {
            Answer::Allow { text, for_session } => {
                let input = match (&text, &pending.proposed) {
                    (Some(reviewed), Some(proposed)) if reviewed != proposed => reviewed_input(&pending.tool, &pending.input, pending.current.as_deref(), reviewed),
                    _ => pending.input.clone(),
                };
                let mut allow = json!({"behavior": "allow", "updatedInput": input});
                if for_session {
                    allow["updatedPermissions"] = Value::Array(session_permissions(&pending));
                }
                allow
            }
            Answer::Refuse(message) => json!({"behavior": "deny", "message": message}),
        };
        vec![json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}).to_string()]
    }

    // flow20

    /// The events waiting to be sent on, which came from what the person asked.
    pub fn take_outbox(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.outbox)
    }

    fn reply(id: &str, response: Value) -> Vec<String> {
        vec![json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}).to_string()]
    }

    /// The form's answers go back as `answers` in the tool's own input, which is how Claude Code's own screen
    /// gives them to the tool.
    fn answer_ask(&mut self, id: &str, ask: &crate::agent_flow::Ask, replies: Option<&[crate::agent_flow::Reply]>) -> Vec<String> {
        let Some(pending) = self.pending.remove(id) else { return Vec::new() };
        let response = match replies {
            Some(replies) => json!({"behavior": "allow", "updatedInput": crate::agent_flow::claude_input(&pending.input, ask, replies)}),
            None => json!({"behavior": "deny", "message": "The person closed the questions without answering. Carry on as best you can, or ask in plain words if you must know."}),
        };
        Self::reply(id, response)
    }

    fn start_plan(&mut self, id: &str, plan: &str) -> Vec<String> {
        let Some(pending) = self.pending.remove(id) else { return Vec::new() };
        Self::reply(id, json!({"behavior": "allow", "updatedInput": crate::agent_flow::claude_plan_input(&pending.input, plan)}))
    }

    /// What one line from the program means: the events, and any lines that must be sent back at once.
    pub fn line(&mut self, line: &str) -> (Vec<Event>, Vec<String>) {
        let line = line.trim();
        if line.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            // Something that isn't a message: a warning the program printed, or a line cut short. Said, not dropped.
            return (vec![Event::Notice(crate::i18n::tf!("Claude Code said: {}", first_line(line, 200)))], Vec::new());
        };
        let kind = message.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "system" => (self.system(&message), Vec::new()),
            "stream_event" => (self.stream(&message), Vec::new()),
            "assistant" | "user" => {
                // Each entry of the main conversation (not a subagent's) is where it could be taken back to.
                if message.get("parent_tool_use_id").and_then(Value::as_str).is_none()
                    && let Some(uuid) = message.get("uuid").and_then(Value::as_str)
                {
                    self.last_entry = Some(uuid.to_string());
                }
                (if kind == "assistant" { self.assistant(&message) } else { self.user(&message) }, Vec::new())
            }
            "result" => (self.result(&message), Vec::new()),
            "rate_limit_event" => {
                let limits = limits_from_event(&message);
                (if limits.any() { vec![Event::Limits(limits)] } else { Vec::new() }, Vec::new())
            }
            "control_request" => self.control_request(&message),
            "control_response" => self.control_response(&message),
            "control_cancel_request" => {
                let id = message.get("request_id").and_then(Value::as_str).unwrap_or("").to_string();
                let was_a_form = self.pending.remove(&id).is_some_and(|p| p.tool == "AskUserQuestion");
                (vec![if was_a_form { Event::AskGone { id } } else { Event::PermissionGone { id } }], Vec::new())
            }
            _ => (Vec::new(), Vec::new()),
        }
    }

    fn system(&mut self, message: &Value) -> Vec<Event> {
        let subtype = message.get("subtype").and_then(Value::as_str).unwrap_or("");
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        match subtype {
            "init" => {
                let mut events = vec![Event::Started { session_id: text("session_id"), model: text("model"), mode: mode_from(&text("permissionMode")) }];
                // The servers it has, with how each began; nothing if the message doesn't list them.
                if message.get("mcp_servers").is_some_and(|s| s.as_array().is_some_and(|a| !a.is_empty())) {
                    events.push(Event::McpServers(crate::agent_account::claude_servers(message)));
                }
                // What `-p` takes: its own list of commands, less the ones it says belong to the terminal, and its skills.
                let names = |key: &str| -> Vec<String> { message.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_string)).collect()).unwrap_or_default() };
                let (terminal, skills) = (names("terminal_slash_commands"), names("skills"));
                let mut offered: Vec<String> = names("slash_commands").into_iter().filter(|n| !terminal.contains(n)).collect();
                if message.get("slash_commands").is_some() {
                    for skill in skills {
                        if !offered.contains(&skill) {
                            offered.push(skill);
                        }
                    }
                    events.push(Event::CommandNames(offered));
                }
                events
            }
            "status" => match message.get("permissionMode").and_then(Value::as_str) {
                Some(mode) => vec![Event::ModeChanged(mode_from(mode))],
                None => Vec::new(),
            },
            "session_title_changed" => vec![Event::Title(text("title"))],
            "api_retry" => vec![Event::Notice({ let (attempt, most) = (message.get("attempt").and_then(Value::as_i64).unwrap_or(0), message.get("max_retries").and_then(Value::as_i64).unwrap_or(0)); crate::i18n::tf!("Claude Code is trying again after a problem ({} of {}).", attempt, most) })],
            "compact_boundary" => vec![Event::Condensed],
            "task_started" | "task_progress" => {
                let usage = message.get("usage");
                let number = |key: &str| usage.and_then(|u| u.get(key)).and_then(Value::as_u64).unwrap_or(0);
                vec![Event::Task(Task {
                    id: text("task_id"),
                    description: text("description"),
                    kind: message.get("subagent_type").and_then(Value::as_str).unwrap_or(message.get("task_type").and_then(Value::as_str).unwrap_or("")).to_string(),
                    last_tool: message.get("last_tool_name").and_then(Value::as_str).map(str::to_string),
                    tokens: number("total_tokens"),
                    tool_uses: number("tool_uses") as u32,
                    state: TaskState::Running,
                })]
            }
            "task_updated" => {
                let state = match message.get("patch").and_then(|p| p.get("status")).and_then(Value::as_str) {
                    Some("completed") => TaskState::Done,
                    Some("failed") => TaskState::Failed,
                    Some("killed") => TaskState::Stopped,
                    _ => return Vec::new(),
                };
                vec![Event::Task(Task { id: text("task_id"), state, ..Task::default() })]
            }
            "task_notification" => {
                let state = match message.get("status").and_then(Value::as_str) {
                    Some("completed") => TaskState::Done,
                    Some("failed") => TaskState::Failed,
                    _ => TaskState::Stopped,
                };
                vec![Event::Task(Task { id: text("task_id"), description: text("summary"), state, ..Task::default() })]
            }
            _ => Vec::new(),
        }
    }

    /// The id of a block of a message, counting text and thinking separately.
    fn block_id(counts: &mut HashMap<String, (u32, u32)>, message: &str, thinking: bool) -> String {
        let entry = counts.entry(message.to_string()).or_default();
        if thinking {
            entry.1 += 1;
            format!("{message}:k{}", entry.1)
        } else {
            entry.0 += 1;
            format!("{message}:t{}", entry.0)
        }
    }

    fn stream(&mut self, message: &Value) -> Vec<Event> {
        // What a subagent says isn't streamed into the transcript.
        if message.get("parent_tool_use_id").is_some_and(|p| !p.is_null()) {
            return Vec::new();
        }
        let Some(event) = message.get("event") else { return Vec::new() };
        match event.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => {
                self.message = event.get("message").and_then(|m| m.get("id")).and_then(Value::as_str).unwrap_or("").to_string();
                self.blocks.clear();
                Vec::new()
            }
            "content_block_start" => {
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                match event.get("content_block").and_then(|b| b.get("type")).and_then(Value::as_str) {
                    Some("text") => {
                        let id = Self::block_id(&mut self.streamed, &self.message, false);
                        self.blocks.insert(index, id);
                        Vec::new()
                    }
                    Some("thinking") => {
                        let id = Self::block_id(&mut self.streamed, &self.message, true);
                        self.blocks.insert(index, id);
                        Vec::new()
                    }
                    _ => Vec::new(),
                }
            }
            "content_block_delta" => {
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                let Some(id) = self.blocks.get(&index).cloned() else { return Vec::new() };
                let delta = event.get("delta");
                match delta.and_then(|d| d.get("type")).and_then(Value::as_str) {
                    Some("text_delta") => vec![Event::TextDelta { id, text: delta.and_then(|d| d.get("text")).and_then(Value::as_str).unwrap_or("").to_string() }],
                    Some("thinking_delta") => {
                        let more = delta.and_then(|d| d.get("thinking")).and_then(Value::as_str).unwrap_or("");
                        let whole = self.thinking.entry(id.clone()).or_default();
                        whole.push_str(more);
                        vec![Event::Thinking { id, text: whole.clone() }]
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn assistant(&mut self, message: &Value) -> Vec<Event> {
        let parent = message.get("parent_tool_use_id").and_then(Value::as_str).map(str::to_string);
        let body = message.get("message");
        let id = body.and_then(|m| m.get("id")).and_then(Value::as_str).unwrap_or("").to_string();
        let mut events = Vec::new();
        let Some(blocks) = body.and_then(|m| m.get("content")).and_then(Value::as_array) else { return events };
        for block in blocks {
            match block.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" if parent.is_none() => {
                    let block_id = Self::block_id(&mut self.finished, &id, false);
                    events.push(Event::Text { id: block_id, text: text_of(block, "text").to_string(), done: true });
                }
                "thinking" if parent.is_none() => {
                    let block_id = Self::block_id(&mut self.finished, &id, true);
                    // The finished message can come with the thinking left out; what streamed stays.
                    let text = text_of(block, "thinking");
                    if !text.is_empty() {
                        events.push(Event::Thinking { id: block_id, text: text.to_string() });
                    }
                }
                "tool_use" => {
                    let tool_id = text_of(block, "id").to_string();
                    let name = text_of(block, "name");
                    let input = block.get("input").cloned().unwrap_or(Value::Null);
                    let (summary, kind) = describe(name, &input, &self.folder);
                    events.push(Event::ToolUse { id: tool_id, name: name.to_string(), summary, kind, parent: parent.clone() });
                }
                _ => {}
            }
        }
        events
    }

    fn user(&mut self, message: &Value) -> Vec<Event> {
        let Some(blocks) = message.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) else { return Vec::new() };
        blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
            .map(|b| Event::ToolResult { id: text_of(b, "tool_use_id").to_string(), text: text_content(b.get("content").unwrap_or(&Value::Null)), is_error: b.get("is_error").and_then(Value::as_bool).unwrap_or(false) })
            .collect()
    }

    fn result(&mut self, message: &Value) -> Vec<Event> {
        let mut events = Vec::new();
        // `modelUsage` is the whole session so far; `usage` is this turn's only.
        let total = message.get("modelUsage").and_then(Value::as_object).filter(|models| !models.is_empty()).map(|models| {
            let mut tokens = Tokens::default();
            for usage in models.values() {
                let number = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
                tokens.input += number("inputTokens") + number("cacheReadInputTokens") + number("cacheCreationInputTokens");
                tokens.cached += number("cacheReadInputTokens");
                tokens.output += number("outputTokens");
            }
            tokens
        });
        let tokens = total.unwrap_or_else(|| {
            let usage = message.get("usage");
            let number = |key: &str| usage.and_then(|u| u.get(key)).and_then(Value::as_u64).unwrap_or(0);
            self.tokens.input += number("input_tokens") + number("cache_read_input_tokens") + number("cache_creation_input_tokens");
            self.tokens.cached += number("cache_read_input_tokens");
            self.tokens.output += number("output_tokens");
            self.tokens
        });
        events.push(Event::Usage { tokens, cost: message.get("total_cost_usd").and_then(Value::as_f64) });
        let subtype = message.get("subtype").and_then(Value::as_str).unwrap_or("");
        let failed = message.get("is_error").and_then(Value::as_bool).unwrap_or(false) || subtype.starts_with("error");
        if self.interrupting && failed {
            events.push(Event::Notice(crate::i18n::tr("Stopped.").to_string()));
        } else if failed {
            let why = message.get("result").and_then(Value::as_str).filter(|r| !r.is_empty()).map(str::to_string).or_else(|| message.get("errors").and_then(Value::as_array).map(|e| e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"))).filter(|r| !r.is_empty()).unwrap_or_else(|| subtype.replace('_', " "));
            events.push(Event::Error(why));
        }
        self.interrupting = false;
        events.push(Event::TurnFinished);
        events
    }

    fn control_request(&mut self, message: &Value) -> (Vec<Event>, Vec<String>) {
        let id = text_of(message, "request_id").to_string();
        let request = message.get("request").cloned().unwrap_or(Value::Null);
        match text_of(&request, "subtype") {
            "can_use_tool" => self.permission(id, &request),
            // Anything else the program asks of its host (hooks, MCP calls): this host does none of it.
            other => {
                let error = format!("Limoniter doesn't handle {other}");
                (Vec::new(), vec![json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": error}}).to_string()])
            }
        }
    }

    fn permission(&mut self, id: String, request: &Value) -> (Vec<Event>, Vec<String>) {
        let tool = text_of(request, "tool_name").to_string();
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        let suggestions = request.get("permission_suggestions").and_then(Value::as_array).cloned().unwrap_or_default();
        // Questions with choices are a form in the transcript. If they can't be read, the agent is told to ask in words.
        if tool == "AskUserQuestion" {
            if let Some(ask) = crate::agent_flow::from_claude(&id, &input) {
                self.pending.insert(id, Pending { tool, input, suggestions: Vec::new(), current: None, proposed: None });
                return (vec![Event::Ask(ask)], Vec::new());
            }
            let reply = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": {"behavior": "deny", "message": "This editor can't show multiple-choice questions. Ask the question in plain text instead and wait for the answer."}}}).to_string();
            return (vec![Event::Notice(crate::i18n::tr("Claude Code tried to ask a question with choices, which this panel can't show yet. It was told to ask in plain words.").to_string())], vec![reply]);
        }
        let (title, kind) = describe(&tool, &input, &self.folder);
        let title = match tool.as_str() {
            "Bash" => { let shown = first_line(text_of(&input, "command"), 80); crate::i18n::tf!("Run {}", shown) },
            "Read" => crate::i18n::tf!("Read {}", file_of(&input).map(|p| short_path(&p, &self.folder)).unwrap_or_default()),
            "ExitPlanMode" => crate::i18n::tr("Start on this plan").to_string(),
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => title,
            _ => { let shown = request.get("display_name").and_then(Value::as_str).unwrap_or(&tool); crate::i18n::tf!("Use {}", shown) },
        };
        let detail = match tool.as_str() {
            "Bash" => text_of(&input, "command").to_string(),
            "ExitPlanMode" => text_of(&input, "plan").to_string(),
            _ => request.get("description").and_then(Value::as_str).filter(|d| !d.is_empty() && !title.contains(d)).map(str::to_string).unwrap_or_default(),
        };
        let mut current = None;
        let mut proposed = None;
        let mut permission_kind = match &kind {
            ToolKind::Command(command) => PermissionKind::Command(command.clone()),
            _ => PermissionKind::Other,
        };
        if matches!(tool.as_str(), "Edit" | "MultiEdit" | "Write")
            && let Some(path) = file_of(&input)
        {
            // A file that isn't text can't be shown as a change; the person is asked in words instead.
            let on_disk = match std::fs::read(&path) {
                Ok(bytes) => String::from_utf8(bytes).ok().map(Some),
                Err(_) => Some(None),
            };
            if let Some(now) = on_disk
                && let Some((path, text)) = proposed_text(&tool, &input, now.as_deref())
            {
                current = now;
                proposed = Some(text.clone());
                permission_kind = PermissionKind::Edit { path, proposed: text };
            }
        }
        let can_remember = !suggestions.is_empty() || !matches!(tool.as_str(), "ExitPlanMode");
        self.pending.insert(id.clone(), Pending { tool: tool.clone(), input, suggestions, current, proposed });
        (vec![Event::Permission(Permission { id, tool, title, detail, kind: permission_kind, can_remember })], Vec::new())
    }

    fn control_response(&mut self, message: &Value) -> (Vec<Event>, Vec<String>) {
        let response = message.get("response").cloned().unwrap_or(Value::Null);
        let id = text_of(&response, "request_id");
        let Some(asked) = self.asked.remove(id) else { return (Vec::new(), Vec::new()) };
        if text_of(&response, "subtype") == "error" {
            let why = text_of(&response, "error");
            return (
                match asked {
                    Asked::Other | Asked::Mcp => Vec::new(),
                    Asked::McpAction(name) => vec![Event::Notice(crate::i18n::tf!("Claude Code couldn't change the MCP server {}: {}", name, why))],
                    Asked::McpAuth(name) => vec![Event::McpAuth(crate::agent_mcp::AuthEvent::Done { name, result: Err(why.to_string()) })],
                    Asked::McpCallback(name) => vec![Event::Notice(crate::i18n::tf!("Claude Code didn't take that address for {}: {}", name, why))],
                    _ => vec![Event::Error(why.to_string())],
                },
                Vec::new(),
            );
        }
        let body = response.get("response").cloned().unwrap_or(Value::Null);
        if matches!(asked, Asked::Initialize) {
            // Once it's up: who it's signed in as, and its MCP servers.
            let mut events = vec![Event::Ready { models: models_from(&body), mode: mode_from(text_of(&body, "current_permission_mode")) }];
            // The commands it takes, for what `/` offers.
            let commands = commands_from(&body);
            if !commands.is_empty() {
                events.push(Event::Commands(commands));
            }
            events.extend(body.get("account").and_then(crate::agent_account::claude_account).map(Event::Account));
            return (events, vec![self.request(Asked::Mcp, json!({"subtype": "mcp_status"}))]);
        }
        (self.answered(asked, &body), Vec::new())
    }

    fn answered(&mut self, asked: Asked, body: &Value) -> Vec<Event> {
        match asked {
            Asked::Initialize => Vec::new(),
            Asked::Mcp => vec![Event::McpServers(crate::agent_account::claude_servers(body))],
            Asked::McpAction(_) | Asked::McpCallback(_) => Vec::new(),
            Asked::McpAuth(name) => vec![Event::McpAuth(auth_from(name, body))],
            Asked::Context => {
                let max = body.get("maxTokens").and_then(Value::as_u64).unwrap_or(0);
                match body.get("totalTokens").and_then(Value::as_u64) {
                    Some(used) if max > 0 => vec![Event::Context(Context { used, max })],
                    _ => Vec::new(),
                }
            }
            Asked::Usage => {
                // Only said when the CLI has them: a plan with limits, and a first answer from the service.
                let limits = limits_from_usage(body);
                if limits.any() { vec![Event::Limits(limits)] } else { Vec::new() }
            }
            Asked::Model(model) => vec![Event::ModelChanged(body.get("model").and_then(Value::as_str).map(str::to_string).or(model).unwrap_or_else(|| "default".into()))],
            Asked::Effort(effort) => vec![Event::EffortChanged(effort)],
            Asked::Mode(mode) => vec![Event::ModeChanged(mode)],
            Asked::Other => Vec::new(),
        }
    }
}

/// What "Allow for this session" sends: the rules the program suggested, made to last only as long as the session
/// (its suggestions say `localSettings`, which would be kept in a file), or the whole tool allowed if it suggested none.
fn session_permissions(pending: &Pending) -> Vec<Value> {
    if pending.suggestions.is_empty() {
        return vec![json!({"type": "addRules", "rules": [{"toolName": pending.tool}], "behavior": "allow", "destination": "session"})];
    }
    pending
        .suggestions
        .iter()
        .map(|suggestion| {
            let mut suggestion = suggestion.clone();
            if let Some(object) = suggestion.as_object_mut() {
                object.insert("destination".into(), json!("session"));
            }
            suggestion
        })
        .collect()
}

// ---------- The process ----------

/// The process, and what to say about how it ended.
struct Running {
    child: Mutex<Child>,
    stderr: Arc<Mutex<String>>,
    /// The session's MCP settings file, taken away when the session is.
    mcp_file: Option<PathBuf>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(file) = &self.mcp_file {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// An id in the form Claude Code uses for its entries (a version 4 UUID), made from the time and a count. It only
/// has to be one nothing else has.
fn new_uuid(count: u64) -> String {
    use sha1::{Digest, Sha1};
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let hash = Sha1::digest(format!("{nanos}-{count}-{}", std::process::id()).as_bytes());
    let h: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-4{}-a{}-{}", &h[0..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
}

/// Starts `claude` and gives the session its two channels.
#[cfg_attr(not(test), allow(dead_code))] // The window starts it with more arguments; tests start it plain.
pub fn start(options: Options) -> Result<Handle, String> {
    start_with(options, &[])
}

/// The arguments that start Claude Code from an earlier point of a conversation: resumed up to the entry `kept`
/// (the conversation's last before the turn), and told which turn is dropped. It's a copy of the conversation
/// (`--fork-session`), so the one it came from is left as it was.
pub fn rewind_arguments(kept: &str, dropped: &str) -> Vec<String> {
    ["--resume-session-at", kept, "--resume-drops-turn", dropped, "--fork-session"].iter().map(|s| s.to_string()).collect()
}

/// [`start`], with more arguments for the program.
pub fn start_with(options: Options, more: &[String]) -> Result<Handle, String> {
    let mut command = crate::platform::command(&options.program);
    let as_user = options.runas.is_some();
    let mcp_file = options.mcp.as_ref().filter(|_| !as_user).and_then(write_mcp_config);
    command.args(arguments(&options)).args(more);
    if let (true, Some(mcp)) = (as_user, &options.mcp) {
        command.arg("--mcp-config").arg(inline_mcp_config(mcp)).args(["--allowedTools", "mcp__limoniter"]);
    } else if let Some(file) = &mcp_file {
        // Its own tools are allowed without asking each time: they only touch the board, which the person sees.
        command.arg("--mcp-config").arg(file).args(["--allowedTools", "mcp__limoniter"]);
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // `wsl.exe` is given the folder to work in (in WSL's form), and a folder only WSL can reach can't be its own.
    if options.wsl.is_none() {
        command.current_dir(&options.folder);
    }
    for (name, value) in &options.env {
        command.env(name, value);
    }
    if let Some(port) = options.ide_port {
        command.env("CLAUDE_CODE_SSE_PORT", port.to_string()).env("CLAUDE_CODE_AUTO_CONNECT_IDE", "true");
    }
    let mut child = command.spawn().map_err(|e| crate::i18n::tf!("Couldn't start {}: {}", options.program, e))?;
    let stdin = child.stdin.take().ok_or("no input")?;
    let stdout = child.stdout.take().ok_or("no output")?;
    let stderr_pipe = child.stderr.take().ok_or("no error output")?;
    let stderr = Arc::new(Mutex::new(String::new()));
    let kept = stderr.clone();
    // Set once the error output has been read to its end, so what the program said before it died is all there
    // before the session says why it ended.
    let stderr_read = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let read_to_end = stderr_read.clone();
    std::thread::spawn(move || {
        let _done = SetOnDrop(read_to_end);
        for line in BufReader::new(stderr_pipe).lines().map_while(Result::ok) {
            if let Ok(mut text) = kept.lock() {
                text.push_str(&line);
                text.push('\n');
                let excess = text.len().saturating_sub(2000);
                if excess > 0 {
                    let cut = (excess..=text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(text.len());
                    text.drain(..cut);
                }
            }
        }
    });
    let running = Arc::new(Running { child: Mutex::new(child), stderr, mcp_file });
    let state = Arc::new(Mutex::new(State::new(&options.folder)));
    let stdin = Arc::new(Mutex::new(Some(stdin)));
    let (event_tx, events) = channel::<Event>();
    let (commands, command_rx) = channel::<Command>();

    let wake = options.wake.clone();
    let paths = options.wsl.clone();
    let send_lines = {
        let (stdin, paths) = (stdin.clone(), paths.clone());
        move |lines: Vec<String>| -> bool {
            let Ok(mut stdin) = stdin.lock() else { return false };
            let Some(stdin) = stdin.as_mut() else { return false };
            lines.iter().all(|line| {
                let line = paths.as_ref().map_or_else(|| line.clone(), |paths| paths.outgoing(line));
                writeln!(stdin, "{line}").and_then(|()| stdin.flush()).is_ok()
            })
        }
    };
    // sudo reads its password from the first line of the input; it leaves the rest for the program.
    if let Some(first) = options.runas.as_ref().and_then(|r| r.first_input()) {
        let _ = stdin.lock().map(|mut s| s.as_mut().map(|s| s.write_all(first.as_bytes()).and_then(|()| s.flush())));
    }
    let first = state.lock().map(|mut s| s.initialize()).unwrap_or_default();
    send_lines(vec![first]);

    // Reading: what the program says.
    {
        let (state, tx, running, wake, send_lines, paths, stderr_read) = (state.clone(), event_tx.clone(), running.clone(), wake.clone(), send_lines.clone(), paths.clone(), stderr_read.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let line = paths.as_ref().map_or(line.clone(), |paths| paths.incoming(&line));
                let (events, replies) = state.lock().map(|mut s| s.line(&line)).unwrap_or_default();
                if !replies.is_empty() {
                    send_lines(replies);
                }
                if !events.is_empty() {
                    for event in events {
                        let _ = tx.send(event);
                    }
                    wake();
                }
            }
            // The output has ended: the program is going, or has gone.
            let status = loop {
                match running.child.lock().map(|mut c| c.try_wait()) {
                    Ok(Ok(Some(status))) => break Some(status),
                    Ok(Ok(None)) => std::thread::sleep(Duration::from_millis(50)),
                    _ => break None,
                }
            };
            // The error output can still be on its way when the program has gone (on a busy machine, it was): wait
            // for it a little, but not for ever, as a program it started may hold the pipe open.
            let until = std::time::Instant::now() + Duration::from_secs(2);
            while !stderr_read.load(std::sync::atomic::Ordering::Acquire) && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            let said = running.stderr.lock().map(|s| s.trim().to_string()).unwrap_or_default();
            let why = match status {
                Some(status) if status.success() && said.is_empty() => crate::i18n::tr("Claude Code has finished.").to_string(),
                Some(status) => crate::i18n::tf!("Claude Code stopped ({}). {}", status, said),
                None => crate::i18n::tr("Claude Code has gone.").to_string(),
            };
            let _ = tx.send(Event::Finished(why.trim().to_string()));
            wake();
        });
    }

    // Writing: what the person tells it.
    {
        let (state, running, stdin, event_tx, wake) = (state.clone(), running.clone(), stdin.clone(), event_tx.clone(), wake.clone());
        std::thread::spawn(move || {
            while let Ok(command) = command_rx.recv() {
                if command == Command::Close {
                    break;
                }
                let (lines, said) = state.lock().map(|mut s| (s.command(command), s.take_outbox())).unwrap_or_default();
                if !said.is_empty() {
                    for event in said {
                        let _ = event_tx.send(event);
                    }
                    wake();
                }
                if !lines.is_empty() && !send_lines(lines) {
                    break;
                }
            }
            // Closing its input ends it, after it has finished what it's doing; it isn't waited for long.
            if let Ok(mut stdin) = stdin.lock() {
                stdin.take();
            }
            std::thread::sleep(Duration::from_millis(1500));
            if let Ok(mut child) = running.child.lock() {
                let _ = child.kill();
            }
        });
    }
    Ok(Handle { commands, events })
}

/// Asks a `claude` which models it has, without starting a conversation (nothing is sent to the service).
pub fn probe_models(program: &str, prefix: &[String], folder: &Path) -> Result<Vec<ModelChoice>, String> {
    let mut command = crate::platform::command(program);
    command.args(prefix).args(["-p", "--output-format", "stream-json", "--input-format", "stream-json", "--verbose"]).current_dir(folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no input")?;
    let stdout = child.stdout.take().ok_or("no output")?;
    let mut state = State::new(folder);
    let first = state.initialize();
    writeln!(stdin, "{first}").map_err(|e| e.to_string())?;
    let (tx, rx): (Sender<Vec<ModelChoice>>, _) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let (events, _) = state.line(&line);
            for event in events {
                if let Event::Ready { models, .. } = event {
                    let _ = tx.send(models);
                    return;
                }
            }
        }
    });
    let models = rx.recv_timeout(Duration::from_secs(20)).map_err(|_| crate::i18n::tr("Claude Code didn't answer.").to_string());
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    models
}


/// Sets its flag when it goes, however the thread holding it ends.
struct SetOnDrop(Arc<std::sync::atomic::AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
#[path = "agent_claude_tests.rs"]
pub(crate) mod agent_claude_tests;
