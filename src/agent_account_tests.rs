//! MCP servers, the account and signing in: what each tool says, turned into the session's words, checked against
//! recorded shapes and against the stand-ins for the tools (src/agent_testdata). Nothing here signs in or out of
//! anything real.

use super::*;
use crate::agent_session::{Command, Event, Session, Tool};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-account-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(servers: &[McpServer]) -> Vec<(&str, McpState)> {
    servers.iter().map(|s| (s.name.as_str(), s.state)).collect()
}

fn log_lines(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("log.txt")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

// ---------- What the tools say ----------

#[test]
fn claudes_servers_come_from_the_init_message_and_the_status_answer() {
    let init = json!([{"name": "limoniter", "status": "connected", "source": "dynamic"}, {"name": "github", "status": "connected", "source": "user"}, {"name": "docs", "status": "failed", "source": "project"}, {"name": "crm", "status": "needs-auth", "source": "local"}, {"name": "old", "status": "disabled"}, {"name": "slow", "status": "pending"}]);
    let servers = claude_servers(&json!({"mcp_servers": init}));
    assert_eq!(
        names(&servers),
        vec![("limoniter", McpState::Connected), ("github", McpState::Connected), ("docs", McpState::Failed), ("crm", McpState::NeedsSignIn), ("old", McpState::Off), ("slow", McpState::Starting)]
    );
    assert!(servers[0].is_own() && !servers[1].is_own(), "Limoniter's own server is told apart");
    assert_eq!(servers[2].where_text(), "the project's .mcp.json");
    assert_eq!(servers[1].where_text(), "user settings");
    assert_eq!(servers[0].where_text(), "Limoniter's own");
    // The status answer says `scope`, an error and its tools.
    let status = claude_servers(&json!({"mcpServers": [{"name": "docs", "status": "failed", "scope": "project", "error": "spawn ENOENT", "tools": [{"name": "a"}]}]}));
    assert_eq!((status[0].scope.as_str(), status[0].error.as_deref(), status[0].tools), ("project", Some("spawn ENOENT"), Some(1)));
    assert!(claude_servers(&json!({})).is_empty() && claude_servers(&json!({"mcpServers": "x"})).is_empty());
}

#[test]
fn codexs_servers_come_from_the_threads_runtime_status() {
    let result = json!({"data": [
        {"name": "limoniter", "authStatus": "bearerToken", "runtimeStatus": "connected", "tools": {"a": {}, "b": {}}},
        {"name": "notes", "authStatus": "unsupported", "runtimeStatus": "failed", "toolsError": "refused"},
        {"name": "crm", "authStatus": "notLoggedIn", "runtimeStatus": "authenticationRequired"},
        {"name": "off", "authStatus": "unknown", "runtimeStatus": "disabled"},
        {"name": "new", "authStatus": "notLoggedIn", "runtimeStatus": null},
        {"name": "later", "authStatus": "oAuth", "runtimeStatus": "starting", "pluginId": "p"}], "nextCursor": null});
    let servers = codex_servers(&result);
    assert_eq!(
        names(&servers),
        vec![("limoniter", McpState::Connected), ("notes", McpState::Failed), ("crm", McpState::NeedsSignIn), ("off", McpState::Off), ("new", McpState::NeedsSignIn), ("later", McpState::Starting)]
    );
    assert_eq!((servers[0].tools, servers[1].error.as_deref()), (Some(2), Some("refused")));
    assert_eq!((servers[0].where_text().as_str(), servers[5].where_text().as_str()), ("Limoniter's own", "a plugin"));
    assert!(!Tool::Codex.can_switch_mcp() && Tool::Claude.can_switch_mcp());
}

#[test]
fn the_account_is_shown_as_each_tool_reports_it() {
    let claude = claude_account(&json!({"email": "ann@example.com", "subscriptionType": "max", "tokenSource": "claude.ai"})).unwrap();
    assert_eq!(claude.text(), "Signed in as ann@example.com (Max)");
    assert!(claude_account(&json!({})).is_none(), "an empty account says nothing");
    assert_eq!(claude_account(&json!({"apiKeySource": "ANTHROPIC_API_KEY"})).unwrap().text(), "Signed in with an API key");
    assert_eq!(claude_account(&json!({"apiKeySource": "none"})), None);
    let codex = codex_account(&json!({"account": {"type": "chatgpt", "email": "ann@example.com", "planType": "pro"}, "requiresOpenaiAuth": true})).unwrap();
    assert_eq!(codex.text(), "Signed in as ann@example.com (Pro)");
    assert_eq!(codex_account(&json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true})).unwrap().text(), "Signed in with an API key");
    let out = codex_account(&json!({"account": null, "requiresOpenaiAuth": true})).unwrap();
    assert!(!out.signed_in && out.text() == "Not signed in");
    assert_eq!(codex_account(&json!({"account": null, "requiresOpenaiAuth": false})), None, "a provider that needs no sign-in isn't signed out");
}

#[test]
fn not_signed_in_is_known_from_what_each_tool_says() {
    // Claude Code 2.1.336's own words, and the ones it uses for a key or token that has gone bad.
    for said in ["Not logged in \u{b7} Please run /login", "Invalid API key \u{b7} Fix external API key", "OAuth token has expired. Please run /login", "Failed to authenticate. API Error: 401", "Not logged in \u{b7} Run /status for details"] {
        assert!(signed_out(Tool::Claude, said), "{said}");
    }
    // Codex 0.172.0's.
    for said in [
        "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header",
        "Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.",
        "no Codex credentials were found. Run codex login or provide an API key",
        "Not logged in",
    ] {
        assert!(signed_out(Tool::Codex, said), "{said}");
    }
    // An ordinary failure is not a sign-in problem, and neither tool's words count for the other.
    for said in ["Too many turns", "The turn failed.", "Claude Code stopped (exit status: 1). something went badly wrong", "rate limit reached, try again at 5pm"] {
        assert!(!signed_out(Tool::Claude, said) && !signed_out(Tool::Codex, said), "{said}");
    }
    assert!(!signed_out(Tool::Claude, "unexpected status 401 Unauthorized"));
}

#[test]
fn the_device_code_is_read_from_what_codex_prints_colour_codes_and_all() {
    let printed = "\u{1b}[90mWelcome to Codex [v0.172.0]\u{1b}[0m\nOpenAI's command-line coding agent\n\nFollow these steps to sign in with ChatGPT using device code authorization:\n\n1. Open this link in your browser and sign in to your account\n   \u{1b}[94mhttps://auth.openai.com/codex/device\u{1b}[0m\n\n2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)\u{1b}[0m\n   \u{1b}[94mABCD-12345\u{1b}[0m\n\nDevice codes are a common phishing target. Never share this code.\n";
    assert_eq!(parse_device_code(printed), Some(DeviceCode { url: "https://auth.openai.com/codex/device".into(), code: "ABCD-12345".into() }));
    // Only half of it so far: nothing yet, so the window doesn't show a link with no code.
    let half = printed.split("2. Enter").next().unwrap();
    assert_eq!(parse_device_code(half), None);
    assert_eq!(parse_device_code("Welcome to Codex\n"), None);
    // The code a line later than the words, or the words changed: a code-looking word with a dash is still found.
    assert_eq!(parse_device_code("Visit https://auth.openai.com/codex/device.\nYour code: WXYZ-98765\n").unwrap().code, "WXYZ-98765");
    // A sentence isn't taken for a code.
    assert_eq!(parse_device_code("Open https://example.com/x\nEnter this one-time code (expires soon)\nNever share this code\n"), None);
    assert_eq!(strip_ansi("\u{1b}[1;31mred\u{1b}[0m plain"), "red plain");
}

// ---------- The lines to Claude Code ----------

fn claude_state() -> crate::agent_claude::State {
    crate::agent_claude::State::new(Path::new("/p"))
}

fn id_of(line: &str) -> String {
    serde_json::from_str::<Value>(line).unwrap()["request_id"].as_str().unwrap().to_string()
}

#[test]
fn claude_is_asked_for_its_servers_and_told_to_switch_or_reconnect_one() {
    let mut s = claude_state();
    let line = s.command(Command::McpList).remove(0);
    let sent: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(sent["request"]["subtype"], "mcp_status");
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id_of(&line), "response": {"mcpServers": [{"name": "docs", "status": "failed", "scope": "project"}]}}});
    assert_eq!(s.line(&answer.to_string()).0, vec![Event::McpServers(vec![McpServer { name: "docs".into(), state: McpState::Failed, scope: "project".into(), error: None, tools: None }])]);
    let off: Value = serde_json::from_str(&s.command(Command::McpToggle { name: "github".into(), enabled: false }).remove(0)).unwrap();
    assert_eq!((off["request"]["subtype"].as_str(), off["request"]["serverName"].as_str(), off["request"]["enabled"].as_bool()), (Some("mcp_toggle"), Some("github"), Some(false)));
    let again: Value = serde_json::from_str(&s.command(Command::McpReconnect("docs".into())).remove(0)).unwrap();
    assert_eq!((again["request"]["subtype"].as_str(), again["request"]["serverName"].as_str()), (Some("mcp_reconnect"), Some("docs")));
    // A refusal is said, not lost.
    let line = s.command(Command::McpToggle { name: "ghost".into(), enabled: true }).remove(0);
    let refused = json!({"type": "control_response", "response": {"subtype": "error", "request_id": id_of(&line), "error": "No MCP server found with name: ghost"}});
    let events = s.line(&refused.to_string()).0;
    assert!(matches!(&events[..], [Event::Notice(text)] if text.contains("ghost") && text.contains("No MCP server found")), "{events:?}");
}

#[test]
fn starting_claude_gives_the_account_and_asks_for_the_servers() {
    let mut s = claude_state();
    let line = s.initialize();
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id_of(&line), "response": {"models": [], "current_permission_mode": "default", "account": {"email": "ann@example.com", "subscriptionType": "pro"}}}});
    let (events, lines) = s.line(&answer.to_string());
    assert!(events.iter().any(|e| matches!(e, Event::Ready { .. })));
    assert!(events.iter().any(|e| matches!(e, Event::Account(a) if a.who.as_deref() == Some("ann@example.com") && a.plan.as_deref() == Some("Pro"))));
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("mcp_status"));
    // The init message that begins a turn lists the servers too.
    let init = json!({"type": "system", "subtype": "init", "session_id": "s", "model": "m", "permissionMode": "default", "mcp_servers": [{"name": "github", "status": "connected", "source": "user"}]});
    let events = s.line(&init.to_string()).0;
    assert!(matches!(&events[1], Event::McpServers(list) if list.len() == 1 && list[0].scope == "user"), "{events:?}");
    let bare = json!({"type": "system", "subtype": "init", "session_id": "s", "model": "m", "permissionMode": "default", "mcp_servers": []});
    assert_eq!(s.line(&bare.to_string()).0.len(), 1, "an empty list doesn't wipe the one asked for");
}

// ---------- A whole session against the stand-ins ----------

fn wait_for(session: &mut Session, what: &str, done: impl Fn(&Session) -> bool) {
    crate::agent_claude::agent_claude_tests::wait_for(session, what, done);
}

fn claude_session(dir: &Path, extra: &[&str]) -> Option<Session> {
    let options = crate::agent_claude::agent_claude_tests::fake_options(dir, extra)?;
    Some(Session::new(Tool::Claude, dir, crate::agent_claude::start(options).unwrap()))
}

#[test]
fn a_claude_session_lists_its_servers_switches_one_and_reconnects_another() {
    let dir = folder("claude-mcp");
    let Some(mut s) = claude_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3 && s.account.is_some());
    assert_eq!(names(&s.mcp), vec![("github", McpState::Connected), ("docs", McpState::Failed), ("crm", McpState::NeedsSignIn)]);
    assert_eq!(s.mcp[1].error.as_deref(), Some("spawn docs-server ENOENT"));
    assert_eq!(s.account.as_ref().unwrap().text(), "Signed in as ann@example.com (Max)");
    assert!(!s.sign_in_needed);
    // Off for this session, and the list asked for again shows it.
    s.mcp_switch("github", false);
    assert_eq!(s.mcp[0].state, McpState::Off, "shown at once");
    wait_for(&mut s, "the switch", |s| s.mcp[0].state == McpState::Off && s.mcp[1].state == McpState::Failed);
    s.mcp_switch("github", true);
    wait_for(&mut s, "switching back on", |s| s.mcp[0].state == McpState::Connected);
    s.mcp_reconnect("docs");
    wait_for(&mut s, "the reconnect", |s| s.mcp[1].state == McpState::Connected && s.mcp[1].error.is_none());
    let sent: Vec<String> = log_lines(&dir).iter().filter_map(|l| l["request"]["subtype"].as_str().map(str::to_string)).collect();
    assert!(sent.iter().filter(|s| *s == "mcp_toggle").count() == 2 && sent.contains(&"mcp_reconnect".to_string()), "{sent:?}");
}

#[test]
fn limoniters_own_server_is_shown_as_its_own_and_is_not_switched() {
    let dir = folder("claude-own");
    let Some(mut options) = crate::agent_claude::agent_claude_tests::fake_options(&dir, &[]) else { return };
    // The stand-in lists Limoniter's server when it's given a settings file for one.
    options.prefix.extend(["--mcp-config".to_string(), dir.join("none.json").display().to_string()]);
    let mut s = Session::new(Tool::Claude, &dir, crate::agent_claude::start(options).unwrap());
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 4);
    assert!(s.mcp[0].is_own() && s.mcp[0].state == McpState::Connected);
    s.mcp_switch("limoniter", false);
    assert_eq!(s.mcp[0].state, McpState::Connected, "it isn't shown as off");
    assert!(s.mcp.iter().filter(|m| !m.is_own()).count() == 3);
}

#[test]
fn a_claude_that_isnt_signed_in_makes_the_panel_offer_to_sign_in() {
    let dir = folder("claude-out");
    let Some(mut s) = claude_session(&dir, &["--signed-out"]) else { return };
    wait_for(&mut s, "the start", |s| !s.models.is_empty());
    assert!(!s.sign_in_needed, "nothing wrong until something fails");
    s.say("hello");
    wait_for(&mut s, "the failure", |s| s.sign_in_needed && !s.busy);
    assert!(s.items.iter().any(|i| matches!(i, crate::agent_session::Item::Error(text) if text.contains("Not logged in"))));
}

#[test]
fn an_ordinary_error_is_not_taken_for_a_missing_sign_in() {
    let (tx, rx) = std::sync::mpsc::channel();
    let (_, events) = std::sync::mpsc::channel();
    let mut s = Session::new(Tool::Claude, Path::new("/p"), crate::agent_session::Handle { commands: tx, events });
    s.apply(&Event::Error("Too many turns".into()));
    assert!(!s.sign_in_needed);
    s.apply(&Event::Finished("Claude Code stopped (exit status: 1). Not logged in \u{b7} Please run /login".into()));
    assert!(s.sign_in_needed, "a program that can't start for want of a login");
    s.apply(&Event::Account(Account { signed_in: true, who: Some("a@b".into()), plan: None, method: None }));
    assert!(!s.sign_in_needed, "signed in again");
    drop(rx);
}

// ---------- Codex ----------

fn codex_session(dir: &Path, extra: &[&str]) -> Option<Session> {
    let options = crate::agent_codex::agent_codex_tests::fake_options(dir, extra)?;
    Some(Session::new(Tool::Codex, dir, crate::agent_codex::start(options).unwrap()))
}

#[test]
fn a_codex_session_lists_its_servers_and_account_and_says_it_cannot_switch_one() {
    let dir = folder("codex-mcp");
    let Some(mut s) = codex_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3 && s.account.is_some());
    assert_eq!(names(&s.mcp), vec![("limoniter", McpState::Connected), ("notes", McpState::Failed), ("crm", McpState::NeedsSignIn)]);
    assert_eq!(s.account.as_ref().unwrap().text(), "Signed in as ann@example.com (Pro)");
    // Reconnecting reloads them from the settings, and asking again shows the result.
    s.mcp_reconnect("notes");
    wait_for(&mut s, "the reload", |s| s.mcp.iter().any(|m| m.name == "notes" && m.state == McpState::Connected));
    // A switch is told as impossible, in words, and nothing is written to Codex's settings.
    s.send_command(Command::McpToggle { name: "crm".into(), enabled: false });
    wait_for(&mut s, "the notice", |s| s.items.iter().any(|i| matches!(i, crate::agent_session::Item::Notice(t) if t.contains("config.toml"))));
    let sent: Vec<String> = log_lines(&dir).iter().filter_map(|l| l["method"].as_str().map(str::to_string)).collect();
    assert!(sent.contains(&"config/mcpServer/reload".to_string()) && !sent.iter().any(|m| m.starts_with("config/value") || m.starts_with("config/batch")), "{sent:?}");
}

#[test]
fn a_codex_that_isnt_signed_in_says_so_at_the_start_and_when_a_turn_is_refused() {
    let dir = folder("codex-out");
    let Some(mut s) = codex_session(&dir, &["--signed-out"]) else { return };
    wait_for(&mut s, "the account", |s| s.account.is_some());
    assert!(s.sign_in_needed && !s.account.as_ref().unwrap().signed_in);
    // Told it's signed in again (after the sign-in), then a refused turn brings the offer back.
    s.apply(&Event::Account(Account { signed_in: true, who: None, plan: None, method: None }));
    assert!(!s.sign_in_needed);
    wait_for(&mut s, "the thread", |s| s.session_id.is_some());
    s.say("say hello");
    wait_for(&mut s, "the refusal", |s| s.sign_in_needed && !s.busy);
}

// ---------- Signing in and out, against the stand-ins ----------

fn wait_login(login: &DeviceLogin) -> Vec<LoginEvent> {
    let mut got = Vec::new();
    while let Ok(event) = login.events.recv_timeout(Duration::from_secs(20)) {
        let done = matches!(event, LoginEvent::Done(_));
        got.push(event);
        if done {
            break;
        }
    }
    got
}

#[test]
fn the_codex_device_sign_in_gives_the_code_then_its_end() {
    let dir = folder("device");
    let Some(options) = crate::agent_codex::agent_codex_tests::fake_options(&dir, &[]) else { return };
    let login = start_device_login(&options.program, &options.prefix, &["login", "--device-auth"], std::sync::Arc::new(|| {})).unwrap();
    let got = wait_login(&login);
    assert_eq!(got, vec![LoginEvent::Code(DeviceCode { url: "https://auth.openai.com/codex/device".into(), code: "ABCD-12345".into() }), LoginEvent::Done(Ok(()))]);
    assert_eq!(log_lines(&dir).iter().filter_map(|l| l["login"].as_array()).next().unwrap(), &vec![json!("login"), json!("--device-auth")]);
}

#[test]
fn a_device_sign_in_that_fails_says_why_and_one_that_is_dropped_is_stopped() {
    let dir = folder("device-fail");
    let Some(options) = crate::agent_codex::agent_codex_tests::fake_options(&dir, &["--fail"]) else { return };
    let login = start_device_login(&options.program, &options.prefix, &["login", "--device-auth"], std::sync::Arc::new(|| {})).unwrap();
    let got = wait_login(&login);
    assert!(matches!(&got[0], LoginEvent::Code(_)));
    assert!(matches!(&got[1], LoginEvent::Done(Err(why)) if why.contains("timed out")), "{got:?}");
    // Dropping one that is waiting ends the program.
    let slow = crate::agent_codex::agent_codex_tests::fake_options(&dir, &[]).unwrap();
    let login = start_device_login(&slow.program, &slow.prefix, &["login", "--device-auth"], std::sync::Arc::new(|| {})).unwrap();
    drop(login);
    assert!(start_device_login("limoniter-no-such-program", &[], &[], std::sync::Arc::new(|| {})).is_err());
}

#[test]
fn signing_out_runs_the_tools_own_command() {
    let dir = folder("logout");
    let Some(options) = crate::agent_claude::agent_claude_tests::fake_options(&dir, &[]) else { return };
    assert!(run_short(&options.program, &options.prefix, &["auth", "logout"]).unwrap().contains("logged out"));
    let Some(options) = crate::agent_codex::agent_codex_tests::fake_options(&dir, &[]) else { return };
    assert_eq!(run_short(&options.program, &options.prefix, &["logout"]).unwrap(), "Successfully logged out");
    assert!(run_short("limoniter-no-such-program", &[], &[]).is_err());
    let calls: Vec<Value> = log_lines(&dir);
    assert!(calls.iter().any(|l| l["auth"] == json!(["auth", "logout"])) && calls.iter().any(|l| l["login"] == json!(["logout"])), "{calls:?}");
}
