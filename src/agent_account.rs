//! What an agent session knows of the tool's MCP servers and of the account it's signed in with, and how to tell
//! that a tool isn't signed in from what it says. Nothing here draws or starts anything but the sign-in itself:
//! the drivers (`agent_claude.rs`, `agent_codex.rs`) turn what their tool says into these, and
//! `agent_account_ui.rs` and `agent_account_host.rs` show them.

use crate::agent_session::Tool;
use serde_json::Value;
use std::io::BufRead;
use std::process::Stdio;
use std::sync::mpsc::{Receiver, channel};

// ---------- MCP servers ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpState {
    Connected,
    Failed,
    /// It's there and wants the person to sign in to it.
    NeedsSignIn,
    /// Turned off.
    Off,
    /// Starting, or not yet heard from.
    Starting,
}

/// One MCP server of a session.
#[derive(Clone, Debug, PartialEq)]
pub struct McpServer {
    pub name: String,
    pub state: McpState,
    /// Where it's set up, as the tool names the place: `user`, `project`, `local`, `claudeai`…
    pub scope: String,
    pub error: Option<String>,
    /// How many tools it offers, when the tool says.
    pub tools: Option<usize>,
}

/// The name Limoniter's own server goes by in a session's MCP settings.
pub const OWN_SERVER: &str = "limoniter";

impl McpServer {
    /// Limoniter's own server, which the session needs for its task board: shown as such and never switched off.
    pub fn is_own(&self) -> bool {
        self.name == OWN_SERVER
    }

    pub fn state_text(&self) -> String {
        match self.state {
            McpState::Connected => crate::i18n::tr("connected"),
            McpState::Failed => crate::i18n::tr("failed"),
            McpState::NeedsSignIn => crate::i18n::tr("needs sign-in"),
            McpState::Off => crate::i18n::tr("off"),
            McpState::Starting => crate::i18n::tr("starting"),
        }
        .to_string()
    }

    /// Where it's set, in words.
    pub fn where_text(&self) -> String {
        if self.is_own() {
            return crate::i18n::tr("Limoniter's own").to_string();
        }
        match self.scope.as_str() {
            "user" => crate::i18n::tr("user settings"),
            "project" => crate::i18n::tr("the project's .mcp.json"),
            "local" => crate::i18n::tr("local settings"),
            "dynamic" => crate::i18n::tr("this session only"),
            "claudeai" => crate::i18n::tr("your Claude account"),
            "managed" | "enterprise" => crate::i18n::tr("your organisation's settings"),
            "plugin" => crate::i18n::tr("a plugin"),
            "config" => crate::i18n::tr("Codex's config.toml"),
            "" => crate::i18n::tr("unknown"),
            other => return other.to_string(),
        }
        .to_string()
    }
}

/// The servers in a Claude Code `system`/`init` message (`mcp_servers`) or an `mcp_status` answer (`mcpServers`):
/// a list of objects with a name and a status, and where the server is set up.
pub fn claude_servers(value: &Value) -> Vec<McpServer> {
    let list = value.get("mcpServers").or_else(|| value.get("mcp_servers")).unwrap_or(value);
    let Some(list) = list.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|server| {
            let name = server.get("name")?.as_str()?.to_string();
            let state = match server.get("status").and_then(Value::as_str).unwrap_or("") {
                "connected" => McpState::Connected,
                "failed" => McpState::Failed,
                "needs-auth" => McpState::NeedsSignIn,
                "disabled" => McpState::Off,
                _ => McpState::Starting,
            };
            let scope = server.get("scope").or_else(|| server.get("source")).and_then(Value::as_str).unwrap_or("").to_string();
            Some(McpServer { name, state, scope, error: server.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()).map(str::to_string), tools: server.get("tools").and_then(Value::as_array).map(Vec::len) })
        })
        .collect()
}

/// The servers in Codex's `mcpServerStatus/list` answer, as the thread sees them now.
pub fn codex_servers(result: &Value) -> Vec<McpServer> {
    let Some(list) = result.get("data").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|server| {
            let name = server.get("name")?.as_str()?.to_string();
            let state = match server.get("runtimeStatus").and_then(Value::as_str) {
                Some("connected") => McpState::Connected,
                Some("failed" | "cancelled") => McpState::Failed,
                Some("authenticationRequired") => McpState::NeedsSignIn,
                Some("disabled") => McpState::Off,
                Some(_) => McpState::Starting,
                None if server.get("authStatus").and_then(Value::as_str) == Some("notLoggedIn") => McpState::NeedsSignIn,
                None => McpState::Starting,
            };
            let scope = if server.get("pluginId").is_some_and(|p| !p.is_null()) { "plugin" } else { "config" };
            Some(McpServer { name, state, scope: scope.to_string(), error: server.get("toolsError").and_then(Value::as_str).filter(|e| !e.is_empty()).map(str::to_string), tools: server.get("tools").and_then(Value::as_object).map(|t| t.len()) })
        })
        .collect()
}

impl Tool {
    /// Whether the tool can turn one MCP server off for a session without changing the person's settings.
    /// Claude Code can (`mcp_toggle`); Codex's app server only does it by writing config.toml, which is the
    /// person's own file, so it isn't offered.
    pub fn can_switch_mcp(self) -> bool {
        matches!(self, Tool::Claude)
    }
}

// ---------- The account ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub signed_in: bool,
    /// The email address, where the tool says it.
    pub who: Option<String>,
    /// The plan: Max, Pro, Plus…
    pub plan: Option<String>,
    /// How it signs in, when it isn't an account: an API key.
    pub method: Option<String>,
}

impl Account {
    pub fn signed_out() -> Account {
        Account { signed_in: false, who: None, plan: None, method: None }
    }

    /// One line for the menu.
    pub fn text(&self) -> String {
        if !self.signed_in {
            return crate::i18n::tr("Not signed in").to_string();
        }
        match (&self.who, &self.plan, &self.method) {
            (Some(who), Some(plan), _) => crate::i18n::tf!("Signed in as {} ({})", who, plan),
            (Some(who), None, _) => crate::i18n::tf!("Signed in as {}", who),
            (None, Some(plan), _) => crate::i18n::tf!("Signed in ({})", plan),
            (None, None, Some(method)) => crate::i18n::tf!("Signed in with {}", method),
            _ => crate::i18n::tr("Signed in").to_string(),
        }
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// The `account` Claude Code's `initialize` answer holds: an object that has nothing in it when there's nothing
/// to say (so nothing is shown).
pub fn claude_account(account: &Value) -> Option<Account> {
    let text = |key: &str| account.get(key).and_then(Value::as_str).filter(|t| !t.is_empty() && *t != "none").map(str::to_string);
    let (who, plan) = (text("email"), text("subscriptionType").map(|p| capitalised(&p)));
    let method = text("apiKeySource").map(|_| crate::i18n::tr("an API key").to_string());
    (who.is_some() || plan.is_some() || method.is_some()).then_some(Account { signed_in: true, who, plan, method })
}

/// Codex's `account/read` answer.
pub fn codex_account(result: &Value) -> Option<Account> {
    match result.get("account").filter(|a| a.is_object()) {
        Some(account) => {
            let text = |key: &str| account.get(key).and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string);
            match account.get("type").and_then(Value::as_str) {
                Some("chatgpt") => Some(Account { signed_in: true, who: text("email"), plan: text("planType").map(|p| capitalised(&p)), method: None }),
                Some("apiKey") => Some(Account { signed_in: true, who: None, plan: None, method: Some(crate::i18n::tr("an API key").to_string()) }),
                _ => Some(Account { signed_in: true, who: None, plan: None, method: None }),
            }
        }
        None if result.get("requiresOpenaiAuth").and_then(Value::as_bool) == Some(true) => Some(Account::signed_out()),
        None => None,
    }
}

// ---------- Not signed in ----------

/// Whether what a tool said means it isn't signed in (or its sign-in has lapsed), so the panel can offer to sign in.
/// What each tool says was read from the tools themselves (Claude Code 2.1.336, Codex 0.172.0), which word
/// it a little differently depending on whether it's a login, a token or a key.
pub fn signed_out(tool: Tool, said: &str) -> bool {
    let said = said.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| said.contains(w));
    match tool {
        Tool::Claude => any(&["not logged in", "please run /login", "run /login", "invalid api key", "oauth token has expired", "failed to authenticate", "authentication_error", "authentication required", "claude auth login", "token has been revoked"]),
        Tool::Codex => any(&["not logged in", "run codex login", "codex login", "sign in again", "log out and sign in", "no codex credentials", "401 unauthorized", "token data is not available", "refresh token has expired", "refresh token was already used", "chatgpt account id not available"]),
    }
}

// ---------- Codex's device code ----------

/// What the person is to do to sign in to Codex on another device or in a browser of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceCode {
    pub url: String,
    pub code: String,
}

/// Text without the colour and cursor codes a terminal program puts in.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn looks_like_code(word: &str) -> bool {
    let word = word.trim();
    (4..=24).contains(&word.len()) && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && word.chars().any(|c| c.is_ascii_digit() || c == '-') && word.chars().all(|c| !c.is_ascii_lowercase())
}

/// The address and one-time code in what `codex login --device-auth` prints: the address on the line after "Open
/// this link", the code on the line after "one-time code". Only when both are there.
pub fn parse_device_code(output: &str) -> Option<DeviceCode> {
    let text = strip_ansi(output);
    let url = text.split_whitespace().find(|w| w.starts_with("https://")).map(|w| w.trim_end_matches(['.', ',', ')']).to_string())?;
    let mut lines = text.lines().map(str::trim);
    let mut code = None;
    while let Some(line) = lines.next() {
        if line.to_lowercase().contains("one-time code") {
            code = lines.by_ref().find(|l| !l.is_empty()).filter(|l| looks_like_code(l)).map(str::to_string);
            break;
        }
    }
    // Worded differently in another version: a word of capitals and digits with a dash in it.
    let code = code.or_else(|| text.split_whitespace().find(|w| w.contains('-') && looks_like_code(w) && !w.starts_with('-')).map(str::to_string))?;
    Some(DeviceCode { url, code })
}

/// What a sign-in that runs on its own (Codex's device code) tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum LoginEvent {
    Code(DeviceCode),
    /// It ended: Ok if signed in, otherwise what it said.
    Done(Result<(), String>),
}

/// A `codex login --device-auth` that's running. Dropped, it's stopped.
pub struct DeviceLogin {
    pub events: Receiver<LoginEvent>,
    child: std::sync::Arc<std::sync::Mutex<std::process::Child>>,
}

impl Drop for DeviceLogin {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Starts the program with the arguments (a tool's sign-in), reading what it prints for the device code and its end.
#[cfg_attr(not(test), allow(dead_code))] // The window passes an environment; tests start it plain.
pub fn start_device_login(program: &str, prefix: &[String], args: &[&str], wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Result<DeviceLogin, String> {
    start_device_login_with(program, prefix, args, &[], wake)
}

/// [`start_device_login`] with environment for the program (an account's folder).
pub fn start_device_login_with(program: &str, prefix: &[String], args: &[&str], env: &[(String, String)], wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Result<DeviceLogin, String> {
    start_device_login_as(program, prefix, args, env, None, wake)
}

/// [`start_device_login_with`] for a program run as another user through sudo, which is given its password (`input`)
/// on its input. Nothing else is written to it.
pub fn start_device_login_as(program: &str, prefix: &[String], args: &[&str], env: &[(String, String)], input: Option<&str>, wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Result<DeviceLogin, String> {
    let mut command = crate::platform::command(program);
    command.envs(env.iter().map(|(k, v)| (k, v)));
    command.args(prefix).args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| crate::i18n::tf!("Couldn't start {}: {}", program, e))?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        use std::io::Write;
        let _ = pipe.write_all(input.as_bytes());
    }
    let (tx, events) = channel::<LoginEvent>();
    let (line_tx, lines) = channel::<String>();
    for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let line_tx = line_tx.clone();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                let _ = line_tx.send(line);
            }
        });
    }
    drop(line_tx);
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));
    let watched = child.clone();
    std::thread::spawn(move || {
        let (mut all, mut sent) = (String::new(), false);
        // Both pipes close when the program ends.
        for line in lines {
            all.push_str(&line);
            all.push('\n');
            if !sent && let Some(code) = parse_device_code(&all) {
                sent = true;
                let _ = tx.send(LoginEvent::Code(code));
                wake();
            }
        }
        let status = loop {
            match watched.lock().map(|mut c| c.try_wait()) {
                Ok(Ok(Some(status))) => break Some(status),
                Ok(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(50)),
                _ => break None,
            }
        };
        let tail: String = strip_ansi(&all).lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("").to_string();
        let done = match status {
            Some(status) if status.success() => Ok(()),
            Some(status) => Err(crate::i18n::tf!("The sign-in stopped ({}). {}", status, tail)),
            None => Err(crate::i18n::tr("The sign-in has gone.").to_string()),
        };
        let _ = tx.send(LoginEvent::Done(done));
        wake();
    });
    Ok(DeviceLogin { events, child })
}

/// Runs a tool's sign-out, or anything else short, and gives what it printed.
#[cfg_attr(not(test), allow(dead_code))] // The window passes a folder and an environment; tests run it plain.
pub fn run_short(program: &str, prefix: &[String], args: &[&str]) -> Result<String, String> {
    run_short_in(program, prefix, args, None, &[])
}

/// [`run_short`] in a folder (for a program that works by the folder it's in, as `claude mcp add` does) and with
/// environment for it.
pub fn run_short_in<S: AsRef<std::ffi::OsStr>>(program: &str, prefix: &[String], args: &[S], folder: Option<&std::path::Path>, env: &[(String, String)]) -> Result<String, String> {
    run_short_as(program, prefix, args, folder, env, None)
}

/// [`run_short_in`] for a program run as another user through sudo, which is given its password (`input`) on its
/// input. Nothing else is written to it.
pub fn run_short_as<S: AsRef<std::ffi::OsStr>>(program: &str, prefix: &[String], args: &[S], folder: Option<&std::path::Path>, env: &[(String, String)], input: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    let mut command = crate::platform::command(program);
    command.args(prefix).args(args).envs(env.iter().map(|(k, v)| (k, v))).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        let _ = pipe.write_all(input.as_bytes());
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = strip_ansi(&String::from_utf8_lossy(&output.stdout)).trim().to_string();
    if output.status.success() { Ok(text) } else { Err(format!("{} {}", text, strip_ansi(&String::from_utf8_lossy(&output.stderr)).trim()).trim().to_string()) }
}

#[cfg(test)]
#[path = "agent_account_tests.rs"]
mod tests;
