use super::*;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn command_form() -> Form {
    Form { name: "files".into(), command: "npx -y @scope/server \"/my folder\"".into(), env: "API_KEY=abc\n\n TOKEN=x=y ".into(), ..Form::default() }
}

#[test]
fn words_are_split_with_quotes() {
    assert_eq!(split_words("npx -y  'a b' \"c d\" e\\f"), args(&["npx", "-y", "a b", "c d", "e\\f"]));
    assert_eq!(split_words("  "), Vec::<String>::new());
    assert_eq!(split_words("x \"\" y"), args(&["x", "", "y"]));
}

#[test]
fn claude_command_server_in_each_scope() {
    for scope in Scope::ALL {
        let form = Form { scope, ..command_form() };
        assert_eq!(add_arguments(Tool::Claude, &form).unwrap(), args(&["mcp", "add", "--scope", scope.word(), "files", "-e", "API_KEY=abc", "-e", "TOKEN=x=y", "--", "npx", "-y", "@scope/server", "/my folder"]));
    }
}

#[test]
fn claude_address_servers() {
    let form = Form { name: "docs".into(), kind: Kind::Http, scope: Scope::Project, address: " https://x.example/mcp ".into(), headers: "Authorization: Bearer abc\nX-Key: 1".into(), ..Form::default() };
    assert_eq!(add_arguments(Tool::Claude, &form).unwrap(), args(&["mcp", "add", "--scope", "project", "--transport", "http", "docs", "https://x.example/mcp", "--header", "Authorization: Bearer abc", "--header", "X-Key: 1"]));
    let sse = Form { kind: Kind::Sse, scope: Scope::User, headers: String::new(), ..form };
    assert_eq!(add_arguments(Tool::Claude, &sse).unwrap(), args(&["mcp", "add", "--scope", "user", "--transport", "sse", "docs", "https://x.example/mcp"]));
}

#[test]
fn codex_servers() {
    assert_eq!(add_arguments(Tool::Codex, &command_form()).unwrap(), args(&["mcp", "add", "files", "--env", "API_KEY=abc", "--env", "TOKEN=x=y", "--", "npx", "-y", "@scope/server", "/my folder"]));
    let http = Form { name: "docs".into(), kind: Kind::Http, address: "https://x.example/mcp".into(), bearer_env: "DOCS_TOKEN".into(), ..Form::default() };
    assert_eq!(add_arguments(Tool::Codex, &http).unwrap(), args(&["mcp", "add", "docs", "--url", "https://x.example/mcp", "--bearer-token-env-var", "DOCS_TOKEN"]));
    let plain = Form { bearer_env: String::new(), ..http };
    assert_eq!(add_arguments(Tool::Codex, &plain).unwrap(), args(&["mcp", "add", "docs", "--url", "https://x.example/mcp"]));
    // Codex has no scope: the form's is not passed.
    let scoped = Form { scope: Scope::User, ..command_form() };
    assert!(!add_arguments(Tool::Codex, &scoped).unwrap().contains(&"--scope".to_string()));
}

#[test]
fn a_form_with_a_problem_is_refused() {
    let bad_name = Form { name: "my server".into(), ..command_form() };
    assert!(add_arguments(Tool::Claude, &bad_name).is_err());
    assert!(add_arguments(Tool::Claude, &Form { name: String::new(), ..command_form() }).is_err());
    assert!(add_arguments(Tool::Claude, &Form { command: "  ".into(), ..command_form() }).is_err());
    assert!(add_arguments(Tool::Claude, &Form { env: "NOEQUALS".into(), ..command_form() }).is_err());
    let http = Form { name: "d".into(), kind: Kind::Http, address: "ftp://x".into(), ..Form::default() };
    assert!(add_arguments(Tool::Claude, &http).is_err());
    let badheader = Form { address: "https://x".into(), headers: "no colon".into(), ..http.clone() };
    assert!(add_arguments(Tool::Claude, &badheader).is_err());
    // The same headers are not looked at for Codex, which has none.
    assert!(add_arguments(Tool::Codex, &badheader).is_ok());
    let sse = Form { kind: Kind::Sse, address: "https://x".into(), ..http };
    assert!(add_arguments(Tool::Claude, &sse).is_ok());
    assert!(add_arguments(Tool::Codex, &sse).is_err());
}

#[test]
fn removing() {
    assert_eq!(remove_arguments(Tool::Claude, "files", Some(Scope::Project)), args(&["mcp", "remove", "--scope", "project", "files"]));
    assert_eq!(remove_arguments(Tool::Claude, "files", None), args(&["mcp", "remove", "files"]));
    assert_eq!(remove_arguments(Tool::Codex, "files", Some(Scope::User)), args(&["mcp", "remove", "files"]));
    assert!(removable(Tool::Claude, "user") && removable(Tool::Claude, "local") && removable(Tool::Claude, "project"));
    assert!(!removable(Tool::Claude, "claudeai") && !removable(Tool::Claude, "plugin") && !removable(Tool::Claude, "managed"));
    assert!(removable(Tool::Codex, "config") && !removable(Tool::Codex, "plugin"));
}

// ---------- Against the stand-ins for the programs ----------

use crate::agent_account::{McpState, run_short_in};
use crate::agent_claude::agent_claude_tests::{fake_options as claude_options, wait_for};
use crate::agent_codex::agent_codex_tests::fake_options as codex_options;
use crate::agent_session::{Command, Session};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-mcp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn lines_of(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn claude_session(dir: &Path, extra: &[&str]) -> Option<Session> {
    let options = claude_options(dir, extra)?;
    Some(Session::new(Tool::Claude, dir, crate::agent_claude::start(options).unwrap()))
}

fn codex_session(dir: &Path, extra: &[&str]) -> Option<Session> {
    let options = codex_options(dir, extra)?;
    Some(Session::new(Tool::Codex, dir, crate::agent_codex::start(options).unwrap()))
}

fn state_of(session: &Session, name: &str) -> Option<McpState> {
    session.mcp.iter().find(|m| m.name == name).map(|m| m.state)
}

#[test]
fn claude_adds_and_removes_servers_by_its_own_command_in_the_folder_and_on_the_account() {
    let dir = folder("claude-add");
    let Some(options) = claude_options(&dir, &[]) else { return };
    let account = vec![("CLAUDE_CONFIG_DIR".to_string(), dir.join("acct").display().to_string())];
    let Some(mut s) = claude_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3);
    let form = Form { name: "files".into(), scope: Scope::Project, command: "npx -y server".into(), env: "K=v".into(), ..Form::default() };
    let args = add_arguments(Tool::Claude, &form).unwrap();
    run_short_in(&options.program, &options.prefix, &args, Some(&dir), &account).unwrap();
    let http = Form { name: "docs2".into(), kind: Kind::Http, scope: Scope::User, address: "https://x.example/mcp".into(), headers: "A: b".into(), ..Form::default() };
    run_short_in(&options.program, &options.prefix, &add_arguments(Tool::Claude, &http).unwrap(), Some(&dir), &account).unwrap();
    // The list read again has them, from where the program keeps them.
    s.send_command(Command::McpList);
    wait_for(&mut s, "the new servers", |s| state_of(s, "files") == Some(McpState::Connected) && state_of(s, "docs2").is_some());
    let calls: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("mcp").is_some()).collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["mcp"], serde_json::json!(["add", "--scope", "project", "files", "-e", "K=v", "--", "npx", "-y", "server"]));
    assert_eq!(calls[1]["mcp"].as_array().unwrap()[..4], [serde_json::json!("add"), "--scope".into(), "user".into(), "--transport".into()]);
    // The program ran in the session's folder, with the account's folder set and nothing else of the account touched.
    assert_eq!(calls[0]["config_dir"], dir.join("acct").display().to_string());
    assert_eq!(std::fs::canonicalize(calls[0]["cwd"].as_str().unwrap()).unwrap(), std::fs::canonicalize(&dir).unwrap());
    // Removing is the program's command too, and the list read again no longer has it.
    run_short_in(&options.program, &options.prefix, &remove_arguments(Tool::Claude, "files", Some(Scope::Project)), Some(&dir), &[]).unwrap();
    s.send_command(Command::McpList);
    wait_for(&mut s, "the removal", |s| state_of(s, "files").is_none() && state_of(s, "docs2").is_some());
    let calls: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("mcp").is_some()).collect();
    assert_eq!(calls[2]["mcp"], serde_json::json!(["remove", "--scope", "project", "files"]));
    assert_eq!(calls[2]["config_dir"], Value::Null);
}

#[test]
fn a_refused_add_gives_back_what_the_program_said() {
    let dir = folder("claude-refuse");
    let Some(options) = claude_options(&dir, &["--refuse"]) else { return };
    let form = Form { name: "files".into(), command: "x".into(), ..Form::default() };
    let why = run_short_in(&options.program, &options.prefix, &add_arguments(Tool::Claude, &form).unwrap(), Some(&dir), &[]).unwrap_err();
    assert!(why.contains("already exists"), "{why}");
    let Some(options) = codex_options(&dir, &["--refuse"]) else { return };
    let why = run_short_in(&options.program, &options.prefix, &add_arguments(Tool::Codex, &form).unwrap(), Some(&dir), &[]).unwrap_err();
    assert!(why.contains("duplicate"), "{why}");
}

#[test]
fn codex_adds_and_removes_servers_by_its_own_command_on_the_account() {
    let dir = folder("codex-add");
    let Some(options) = codex_options(&dir, &[]) else { return };
    let account = vec![("CODEX_HOME".to_string(), dir.join("acct").display().to_string())];
    let command = Form { name: "files".into(), command: "npx server".into(), env: "A=1".into(), ..Form::default() };
    run_short_in(&options.program, &options.prefix, &add_arguments(Tool::Codex, &command).unwrap(), Some(&dir), &account).unwrap();
    let http = Form { name: "web".into(), kind: Kind::Http, address: "https://x.example/mcp".into(), bearer_env: "WEB_TOKEN".into(), ..Form::default() };
    run_short_in(&options.program, &options.prefix, &add_arguments(Tool::Codex, &http).unwrap(), Some(&dir), &account).unwrap();
    run_short_in(&options.program, &options.prefix, &remove_arguments(Tool::Codex, "files", None), Some(&dir), &account).unwrap();
    let calls = lines_of(&dir.join("log.txt.mcp"));
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0]["mcp"], serde_json::json!(["add", "files", "--env", "A=1", "--", "npx", "server"]));
    assert_eq!(calls[1]["mcp"], serde_json::json!(["add", "web", "--url", "https://x.example/mcp", "--bearer-token-env-var", "WEB_TOKEN"]));
    assert_eq!(calls[2]["mcp"], serde_json::json!(["remove", "files"]));
    assert!(calls.iter().all(|c| c["codex_home"] == dir.join("acct").display().to_string()));
}

// ---------- Signing in to a server ----------

#[test]
fn claude_signs_in_to_a_server_by_the_address_it_gives_and_the_pasted_redirect() {
    let dir = folder("claude-auth");
    let Some(mut s) = claude_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| state_of(s, "crm") == Some(McpState::NeedsSignIn));
    s.mcp_sign_in("crm");
    assert_eq!(s.mcp_auth.as_ref().unwrap().step, SignInStep::Asking);
    wait_for(&mut s, "the address", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Waiting));
    let auth = s.mcp_auth.as_ref().unwrap();
    assert_eq!(auth.url.as_deref(), Some("https://auth.example/authorize?server=crm&state=abc"));
    assert!(auth.callback, "Claude Code waits to be told where the browser ended up");
    // A pasted address that has no code is refused in words, and the sign-in carries on waiting.
    s.mcp_callback("http://localhost:5555/callback?error=denied");
    wait_for(&mut s, "the refusal", |s| s.items.iter().any(|i| matches!(i, crate::agent_session::Item::Notice(t) if t.contains("didn't take that address"))));
    assert_eq!(s.mcp_auth.as_ref().unwrap().step, SignInStep::Waiting);
    // The right one finishes it: the server list, asked again, has it connected, which is how it's known to be done.
    s.mcp_callback("http://localhost:5555/callback?code=xyz&state=abc");
    s.send_command(Command::McpList);
    wait_for(&mut s, "the sign-in", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Done));
    assert_eq!(state_of(&s, "crm"), Some(McpState::Connected));
    let sent: Vec<String> = lines_of(&dir.join("log.txt")).iter().filter_map(|l| l["request"]["subtype"].as_str().map(str::to_string)).collect();
    assert!(sent.contains(&"mcp_authenticate".to_string()) && sent.contains(&"mcp_oauth_callback_url".to_string()), "{sent:?}");
}

#[test]
fn claude_finishing_by_itself_is_seen_by_asking_again() {
    let dir = folder("claude-auth-auto");
    let Some(mut s) = claude_session(&dir, &["--auth-auto"]) else { return };
    wait_for(&mut s, "the servers", |s| state_of(s, "crm") == Some(McpState::NeedsSignIn));
    s.mcp_sign_in("crm");
    wait_for(&mut s, "the address", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Waiting));
    // The window asks again every couple of seconds while it waits.
    s.send_command(Command::McpList);
    wait_for(&mut s, "the end", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Done));
    assert_eq!(state_of(&s, "crm"), Some(McpState::Connected));
}

#[test]
fn a_server_already_signed_in_to_needs_no_page_and_a_missing_one_fails() {
    let dir = folder("claude-auth-already");
    let Some(mut s) = claude_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3);
    s.mcp_sign_in("github");
    wait_for(&mut s, "the answer", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Done));
    s.mcp_sign_in("ghost");
    wait_for(&mut s, "the failure", |s| matches!(&s.mcp_auth.as_ref().unwrap().step, SignInStep::Failed(why) if why.contains("ghost")));
    // Cancelling forgets it, and a late word about it is ignored.
    s.mcp_sign_in_cancel();
    s.apply(&crate::agent_session::Event::McpAuth(AuthEvent::Done { name: "ghost".into(), result: Ok(()) }));
    assert!(s.mcp_auth.is_none());
}

#[test]
fn codex_signs_in_to_a_server_and_reconnects() {
    let dir = folder("codex-auth");
    let Some(mut s) = codex_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| state_of(s, "crm") == Some(McpState::NeedsSignIn));
    s.mcp_sign_in("crm");
    // The address and the end both come at once from the stand-in, so the end is what is seen.
    wait_for(&mut s, "the end", |s| s.mcp_auth.as_ref().is_some_and(|a| a.step == SignInStep::Done));
    assert_eq!(s.mcp_auth.as_ref().unwrap().url.as_deref(), Some("https://auth.example/codex?server=crm"));
    assert!(!s.mcp_auth.as_ref().unwrap().callback, "Codex finishes by its own redirect");
    // Then the settings were read again and the list asked for: crm shows connected.
    wait_for(&mut s, "the connection", |s| state_of(s, "crm") == Some(McpState::Connected));
    let sent: Vec<String> = lines_of(&dir.join("log.txt")).iter().filter_map(|l| l["method"].as_str().map(str::to_string)).collect();
    let login = sent.iter().position(|m| m == "mcpServer/oauth/login").unwrap();
    assert!(sent[login..].contains(&"config/mcpServer/reload".to_string()), "{sent:?}");
}

#[test]
fn a_codex_sign_in_that_is_refused_says_why() {
    let dir = folder("codex-auth-fail");
    let Some(mut s) = codex_session(&dir, &["--oauth-fail"]) else { return };
    wait_for(&mut s, "the servers", |s| state_of(s, "crm") == Some(McpState::NeedsSignIn));
    s.mcp_sign_in("crm");
    wait_for(&mut s, "the failure", |s| matches!(&s.mcp_auth.as_ref().unwrap().step, SignInStep::Failed(why) if why == "denied"));
    assert_eq!(state_of(&s, "crm"), Some(McpState::NeedsSignIn));
}

// ---------- An account, and Codex with a server off ----------

#[test]
fn the_account_folder_is_in_the_started_programs_environment() {
    let dir = folder("env");
    let Some(mut options) = claude_options(&dir, &[]) else { return };
    options.env = vec![("CLAUDE_CONFIG_DIR".to_string(), dir.join("work").display().to_string())];
    let mut s = Session::new(Tool::Claude, &dir, crate::agent_claude::start(options).unwrap());
    wait_for(&mut s, "the start", |s| !s.models.is_empty());
    let started = lines_of(&dir.join("log.txt")).into_iter().find(|l| l.get("argv").is_some()).unwrap();
    assert_eq!(started["config_dir"], dir.join("work").display().to_string());
    let Some(mut options) = codex_options(&dir, &[]) else { return };
    options.env = vec![("CODEX_HOME".to_string(), dir.join("team").display().to_string())];
    let mut s = Session::new(Tool::Codex, &dir, crate::agent_codex::start(options).unwrap());
    wait_for(&mut s, "the start", |s| !s.models.is_empty());
    let started = lines_of(&dir.join("log.txt.argv"));
    assert_eq!(started.last().unwrap()["codex_home"], dir.join("team").display().to_string());
}

#[test]
fn codex_is_started_with_a_server_off_and_the_thread_picked_up() {
    let dir = folder("codex-off");
    let Some(mut options) = codex_options(&dir, &[]) else { return };
    options.mcp_off = vec!["crm".to_string(), "bad name".to_string()];
    options.resume = Some("old-thread".to_string());
    let mut s = Session::new(Tool::Codex, &dir, crate::agent_codex::start(options).unwrap());
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3 && s.session_id.is_some());
    assert_eq!(state_of(&s, "crm"), Some(McpState::Off), "the program was told to start with it off");
    assert_eq!(state_of(&s, "notes"), Some(McpState::Failed), "the others are as they were");
    assert_eq!(s.session_id.as_deref(), Some("old-thread"));
    let argv = lines_of(&dir.join("log.txt.argv"));
    let args: Vec<String> = argv.last().unwrap()["argv"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
    assert!(args.windows(2).any(|w| w == ["-c", "mcp_servers.crm.enabled=false"]), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("bad name")), "a name Codex can't take as a key is left out: {args:?}");
    let sent = std::fs::read_to_string(dir.join("log.txt")).unwrap();
    assert!(sent.contains("thread/resume") && sent.contains("old-thread"));
    // Nothing was written to anyone's config.toml.
    assert!(!sent.contains("config/value/write"));
}

#[test]
fn turning_a_codex_server_off_everywhere_writes_the_setting_only_when_asked_to() {
    let dir = folder("codex-write");
    let Some(mut s) = codex_session(&dir, &[]) else { return };
    wait_for(&mut s, "the servers", |s| s.mcp.len() == 3);
    s.send_command(Command::McpWriteConfig { name: "crm".into(), enabled: false });
    wait_for(&mut s, "the write", |_| std::fs::read_to_string(dir.join("log.txt")).unwrap_or_default().contains("config/value/write"));
    let write = lines_of(&dir.join("log.txt")).into_iter().find(|l| l["method"] == "config/value/write").unwrap();
    assert_eq!(write["params"], serde_json::json!({"keyPath": "mcp_servers.crm.enabled", "value": false, "mergeStrategy": "upsert"}));
}

#[test]
fn craft_anythings_server_is_offered_as_a_plain_command() {
    let form = craft_anything_form();
    for tool in [Tool::Claude, Tool::Codex] {
        assert_eq!(form.problem(tool), None, "{tool:?}");
        let args = add_arguments(tool, &form).unwrap();
        assert!(args.iter().any(|a| a == "craft-anything-cli") && args.last().map(String::as_str) == Some("mcp"), "{args:?}");
    }
    assert!(CRAFT_ANYTHING_LINK.starts_with("https://github.com/"));
}
