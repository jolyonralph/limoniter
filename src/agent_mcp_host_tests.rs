//! The window's side of MCP servers and accounts, against the stand-in programs: adding and removing through the
//! program's own command, Codex started again with a server off, and the account's folder on a started process.

use super::super::tests::app_with;
use super::*;
use crate::agent_account_ui::Ask as AccountAsk;
use crate::agent_codex::agent_codex_tests::fake_options as codex_options;
use crate::agent_claude::agent_claude_tests::fake_options as claude_options;
use crate::agent_account::McpState;
use super::super::agent_host::Choice;
use crate::agent_session::{Item, Session};
use serde_json::Value;
use std::time::Duration;

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-mcp-host-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn lines_of(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn until(app: &mut Limoniter, ctx: &Context, what: &str, done: impl Fn(&Limoniter) -> bool) {
    let began = std::time::Instant::now();
    while !done(app) {
        app.agents_tick(ctx);
        assert!(began.elapsed() < Duration::from_secs(20), "waited for {what}; the transcript is {:?}", app.agents.tabs.last().map(|t| &t.session.items));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn state_of(session: &Session, name: &str) -> Option<McpState> {
    session.mcp.iter().find(|m| m.name == name).map(|m| m.state)
}

fn notices(session: &Session) -> Vec<String> {
    session.items.iter().filter_map(|i| if let Item::Notice(t) = i { Some(t.clone()) } else { None }).collect()
}

fn claude_app(dir: &Path, extra: &[&str]) -> Option<(Limoniter, Context)> {
    let options = claude_options(dir, extra)?;
    let (mut app, ctx) = app_with("");
    app.agents.program = (options.program, options.prefix);
    app.agents.profile_root = Some(dir.join("data"));
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    app.agent_start(&ctx, dir, &Choice::default(), None).unwrap();
    Some((app, ctx))
}

fn codex_app(dir: &Path, extra: &[&str]) -> Option<(Limoniter, Context)> {
    let options = codex_options(dir, extra)?;
    let (mut app, ctx) = app_with("");
    app.agents.codex_program = (options.program, options.prefix);
    app.agents.profile_root = Some(dir.join("data"));
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    app.agent_start(&ctx, dir, &Choice { tool: Tool::Codex, ..Choice::default() }, None).unwrap();
    Some((app, ctx))
}

#[test]
fn adding_a_server_runs_the_programs_command_and_the_list_is_read_again() {
    let dir = folder("add");
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    until(&mut app, &ctx, "the servers", |app| app.agents.tabs[0].session.mcp.len() == 3);
    let number = app.agents.tabs[0].number;
    let form = Form { name: "files".into(), scope: Scope::Local, command: "npx server".into(), ..Form::default() };
    let args = agent_mcp::add_arguments(Tool::Claude, &form).unwrap();
    let job = app.mcp_run(&ctx, number, args).unwrap();
    app.agents.mcp.add = Some(AddBox { tab: number, tool: Tool::Claude, form, problem: None, job: Some(job) });
    until(&mut app, &ctx, "the server in the list", |app| state_of(&app.agents.tabs[0].session, "files").is_some());
    assert!(app.agents.mcp.add.is_none(), "the box closes when it worked");
    assert!(notices(&app.agents.tabs[0].session).iter().any(|n| n.contains("Added the MCP server files")));
    let calls: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("mcp").is_some()).collect();
    assert_eq!(calls[0]["mcp"], serde_json::json!(["add", "--scope", "local", "files", "--", "npx", "server"]));
    // Removing asks first (the box is shown), then runs the program's command and reads the list again.
    app.mcp_ask(&ctx, Ask::Remove { name: "files".into(), scope: "local".into() });
    assert!(app.agents.mcp.remove.is_some());
    let job = app.mcp_run(&ctx, number, agent_mcp::remove_arguments(Tool::Claude, "files", Some(Scope::Local))).unwrap();
    app.agents.mcp.remove.as_mut().unwrap().job = Some(job);
    until(&mut app, &ctx, "the list without it", |app| app.agents.mcp.remove.is_none() && state_of(&app.agents.tabs[0].session, "files").is_none());
    let calls: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("mcp").is_some()).collect();
    assert_eq!(calls[1]["mcp"], serde_json::json!(["remove", "--scope", "local", "files"]));
}

#[test]
fn a_refused_add_keeps_the_box_open_with_what_the_program_said() {
    let dir = folder("refuse");
    let Some((mut app, ctx)) = claude_app(&dir, &["--refuse"]) else { return };
    let number = app.agents.tabs[0].number;
    let form = Form { name: "files".into(), command: "x".into(), ..Form::default() };
    let job = app.mcp_run(&ctx, number, agent_mcp::add_arguments(Tool::Claude, &form).unwrap()).unwrap();
    app.agents.mcp.add = Some(AddBox { tab: number, tool: Tool::Claude, form, problem: None, job: Some(job) });
    until(&mut app, &ctx, "the refusal", |app| app.agents.mcp.add.as_ref().is_some_and(|a| a.problem.is_some()));
    let add = app.agents.mcp.add.as_ref().unwrap();
    assert!(add.job.is_none() && add.problem.as_deref().unwrap().contains("already exists"));
}

#[test]
fn switching_a_codex_server_starts_codex_again_with_it_off_and_the_thread_resumed() {
    let dir = folder("switch");
    let Some((mut app, ctx)) = codex_app(&dir, &[]) else { return };
    until(&mut app, &ctx, "the thread and servers", |app| app.agents.tabs[0].session.session_id.is_some() && app.agents.tabs[0].session.mcp.len() == 3);
    app.agents.tabs[0].session.say("say hello");
    until(&mut app, &ctx, "the turn", |app| !app.agents.tabs[0].session.busy && app.agents.tabs[0].session.items.len() >= 2);
    let before = app.agents.tabs[0].session.items.len();
    // The config.toml of the person is nowhere near this: the switch is the command line.
    app.mcp_ask(&ctx, Ask::Switch { name: "crm".into(), enabled: false });
    assert_eq!(app.agents.tabs.len(), 1, "the old one is closed");
    until(&mut app, &ctx, "the servers of the new one", |app| app.agents.tabs[0].session.mcp.len() == 3);
    let session = &app.agents.tabs[0].session;
    assert_eq!(session.mcp_off, ["crm"]);
    assert_eq!(state_of(session, "crm"), Some(McpState::Off));
    assert_eq!(state_of(session, "notes"), Some(McpState::Failed));
    assert!(session.items.len() > before, "the conversation is carried over, with a note");
    assert!(notices(session).iter().any(|n| n.contains("started again with crm off")));
    let log = std::fs::read_to_string(dir.join("log.txt")).unwrap();
    assert!(log.contains("thread/resume") && log.contains("thread-fake-1"), "{log}");
    assert!(!log.contains("config/value/write"));
    let argv = lines_of(&dir.join("log.txt.argv"));
    assert_eq!(argv.len(), 2);
    assert!(argv[1]["argv"].as_array().unwrap().iter().any(|a| a == "mcp_servers.crm.enabled=false"));
    assert!(!argv[0]["argv"].as_array().unwrap().iter().any(|a| a.as_str().is_some_and(|a| a.starts_with("mcp_servers"))));
    // Switching it back on starts it again without the setting.
    app.mcp_ask(&ctx, Ask::Switch { name: "crm".into(), enabled: true });
    until(&mut app, &ctx, "the servers again", |app| app.agents.tabs.len() == 1 && app.agents.tabs[0].session.mcp.len() == 3);
    assert!(app.agents.tabs[0].session.mcp_off.is_empty());
    assert_eq!(state_of(&app.agents.tabs[0].session, "crm"), Some(McpState::NeedsSignIn));
    assert_eq!(app.agents.last.mcp_off, Vec::<String>::new(), "what the next new session starts with isn't touched");
}

#[test]
fn a_codex_that_is_at_work_or_has_no_thread_is_not_started_again() {
    let dir = folder("switch-busy");
    let Some((mut app, ctx)) = codex_app(&dir, &[]) else { return };
    // No thread yet may be so, or not: forced, so that it is the case.
    app.agents.tabs[0].session.session_id = None;
    app.mcp_ask(&ctx, Ask::Switch { name: "crm".into(), enabled: false });
    assert_eq!(app.agents.tabs.len(), 1);
    assert!(notices(&app.agents.tabs[0].session).iter().any(|n| n.contains("no thread yet")));
    app.agents.tabs[0].session.session_id = Some("t".into());
    app.agents.tabs[0].session.busy = true;
    app.mcp_ask(&ctx, Ask::Switch { name: "crm".into(), enabled: false });
    assert_eq!(app.agents.tabs.len(), 1);
    assert!(app.agents.tabs[0].session.mcp_off.is_empty());
    assert!(notices(&app.agents.tabs[0].session).iter().any(|n| n.contains("Wait until Codex")));
}

#[test]
fn a_session_on_an_account_is_started_with_its_folder() {
    let dir = folder("account");
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    // One after the other, each waited for until its start is written down: two stand-ins writing to the log at the same
    // moment can lose a line on Windows (GitHub's slow machine did once).
    let starts = |file: &str, n: usize| { let log = dir.join(file); move |_: &Limoniter| lines_of(&log).iter().filter(|l| l.get("argv").is_some()).count() >= n };
    until(&mut app, &ctx, "the first up", |app| !app.agents.tabs[0].session.models.is_empty());
    until(&mut app, &ctx, "the first written down", starts("log.txt", 1));
    app.agents.profiles.add(Tool::Claude, "Work").unwrap();
    app.agent_start(&ctx, &dir, &Choice { profile: "Work".into(), ..Choice::default() }, None).unwrap();
    assert_eq!(app.agents.tabs[0].session.profile, "");
    assert_eq!(app.agents.tabs[1].session.profile, "Work");
    until(&mut app, &ctx, "both up", |app| app.agents.tabs.iter().all(|t| !t.session.models.is_empty()));
    until(&mut app, &ctx, "the second written down", starts("log.txt", 2));
    let started: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("argv").is_some()).collect();
    assert_eq!(started.len(), 2);
    let account = dir.join("data").join("agent-accounts").join("claude").join("Work");
    assert!(started.iter().any(|l| l["config_dir"] == Value::Null), "the usual account is the program's own, nothing is set");
    assert!(started.iter().any(|l| l["config_dir"] == account.display().to_string()));
    assert!(account.is_dir(), "an empty folder is made for it");
    assert_eq!(std::fs::read_dir(&account).unwrap().count(), 0);
    // The same for Codex, and a command of the session (an add) is run on its account too.
    let Some((mut app, ctx)) = codex_app(&dir, &[]) else { return };
    until(&mut app, &ctx, "the first Codex up", |app| !app.agents.tabs[0].session.models.is_empty());
    until(&mut app, &ctx, "the first Codex written down", starts("log.txt.argv", 1));
    app.agent_start(&ctx, &dir, &Choice { tool: Tool::Codex, profile: "Team".into(), ..Choice::default() }, None).unwrap();
    until(&mut app, &ctx, "both up", |app| app.agents.tabs.iter().all(|t| !t.session.models.is_empty()));
    until(&mut app, &ctx, "the second Codex written down", starts("log.txt.argv", 2));
    let started = lines_of(&dir.join("log.txt.argv"));
    let team_home = dir.join("data").join("agent-accounts").join("codex").join("Team").display().to_string();
    assert!(started.iter().any(|l| l["codex_home"] == team_home.as_str()), "{started:?}");
    let number = app.agents.tabs[1].number;
    let form = Form { name: "files".into(), command: "x".into(), ..Form::default() };
    let job = app.mcp_run(&ctx, number, agent_mcp::add_arguments(Tool::Codex, &form).unwrap()).unwrap();
    job.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
    let calls = lines_of(&dir.join("log.txt.mcp"));
    assert_eq!(calls[0]["codex_home"], dir.join("data").join("agent-accounts").join("codex").join("Team").display().to_string());
}

#[test]
fn signing_in_to_a_new_codex_account_runs_the_device_sign_in_on_its_folder() {
    let dir = folder("account-signin");
    let Some((mut app, ctx)) = codex_app(&dir, &[]) else { return };
    app.account_ask(&ctx, AccountAsk::AddAccount(Tool::Codex));
    assert!(app.agents.account.adding.is_some());
    app.agents.profiles.add(Tool::Codex, "Team").unwrap();
    app.account_sign_in(&ctx, Tool::Codex, "Team");
    assert!(app.agents.account.login.is_some());
    until(&mut app, &ctx, "the code", |app| app.agents.account.code.is_some());
    until(&mut app, &ctx, "the end", |app| app.agents.account.login.is_none());
    // The stand-in may finish a moment before its line is in the log (GitHub's Windows machine was once behind).
    let log = dir.join("log.txt");
    let logged = |n: usize| { let log = log.clone(); move |_: &Limoniter| lines_of(&log).iter().filter(|l| l.get("login").is_some()).count() >= n };
    until(&mut app, &ctx, "the sign-in written down", logged(1));
    let logins: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("login").is_some()).collect();
    assert_eq!(logins[0]["login"], serde_json::json!(["login", "--device-auth"]));
    assert_eq!(logins[0]["codex_home"], dir.join("data").join("agent-accounts").join("codex").join("Team").display().to_string());
    // And the person's own is left to the program when no account is meant.
    app.account_sign_in(&ctx, Tool::Codex, "");
    until(&mut app, &ctx, "the end", |app| app.agents.account.login.is_none() && app.agents.account.login_said.is_some());
    until(&mut app, &ctx, "the second sign-in written down", logged(2));
    let logins: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("login").is_some()).collect();
    assert_eq!(logins[1]["codex_home"], Value::Null);
}

#[test]
fn the_accounts_are_chosen_forgotten_and_a_session_opened_on_one() {
    let (mut app, ctx) = app_with("");
    app.agents.profiles.add(Tool::Claude, "Work").unwrap();
    app.account_ask(&ctx, AccountAsk::UseForNew(Tool::Claude, "Work".into()));
    assert_eq!(app.agents.profiles.chosen(Tool::Claude), "Work");
    app.agent_new_session_box();
    assert_eq!(app.agents.dialog.as_ref().unwrap().profile, "Work", "new sessions use the chosen account");
    app.account_ask(&ctx, AccountAsk::StartWith(Tool::Claude, String::new()));
    assert_eq!(app.agents.dialog.as_ref().unwrap().profile, "", "or the one a menu row says");
    app.account_ask(&ctx, AccountAsk::Forget(Tool::Claude, "Work".into()));
    assert_eq!(app.agents.account.forget, Some((Tool::Claude, "Work".to_string())), "forgetting asks first");
    assert_eq!(app.agents.profiles.list(Tool::Claude), ["Work"]);
}

// ---------- Pictures the agent makes ----------

fn write_png(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 8, 8);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[200u8; 8 * 8 * 4]).unwrap();
}

fn said_and_done(app: &mut Limoniter, ctx: &Context, words: &str) {
    app.agents.tabs[0].session.say(words);
    until(app, ctx, "the answer", |app| !app.agents.tabs[0].session.busy && app.agents.tabs[0].session.items.iter().any(|i| matches!(i, Item::Text { text, .. } if text.contains("You said"))));
}

#[test]
fn a_picture_named_in_a_message_is_a_link_with_a_thumbnail_that_opens_a_tab() {
    let dir = folder("pictures");
    let shot = dir.join("shot.png");
    write_png(&shot);
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    said_and_done(&mut app, &ctx, &format!("I took {} and also {}", shot.display(), dir.join("missing.png").display()));
    app.panels.agents = true;
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    let shots: Vec<&crate::agent_panel::Shot> = app.agents.tabs[0].shots.values().flat_map(|(_, v)| v.iter()).collect();
    assert_eq!(shots.len(), 1, "the missing one is ignored");
    assert_eq!(shots[0].path, shot);
    assert!(shots[0].thumb.is_some(), "a thumbnail of it");
    // With the setting off nothing is opened by itself.
    let before = app.docs.len();
    app.agents_tick(&ctx);
    assert_eq!(app.docs.len(), before);
    // A click gives the act that opens it, and opening makes a tab.
    assert!(app.open_path(&shot));
    assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(shot.as_path())));
}

#[test]
fn the_setting_opens_a_picture_once_behind_the_tab_in_front() {
    let dir = folder("pictures-setting");
    let shot = dir.join("shot.png");
    write_png(&shot);
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    let other = dir.join("notes.txt");
    std::fs::write(&other, "words").unwrap();
    assert!(app.open_path(&other));
    app.prefs.agent_prompt.open_pictures = true;
    let in_front = app.active;
    let opened = |app: &Limoniter| app.docs.iter().filter(|d| d.path.as_deref() == Some(shot.as_path())).count();
    said_and_done(&mut app, &ctx, &format!("see {} and nothing.png", shot.display()));
    until(&mut app, &ctx, "the tab", |app| opened(app) == 1);
    assert_eq!(app.active, in_front, "the tab in front stays in front");
    assert_eq!(app.docs[app.active].path.as_deref(), Some(other.as_path()));
    // Naming it again doesn't open it again.
    said_and_done(&mut app, &ctx, &format!("again {}", shot.display()));
    for _ in 0..20 {
        app.agents_tick(&ctx);
    }
    assert_eq!(opened(&app), 1);
}

#[test]
fn the_variables_set_for_an_account_and_a_project_reach_the_started_program() {
    let dir = folder("vars");
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    app.new_project(dir.join("p.limproj"));
    let key = app.agent_env_key().unwrap();
    app.agents.profiles.add(Tool::Claude, "Work").unwrap();
    app.agents.env.set_account(Tool::Claude, "Work", &[crate::agent_env::Var::new("LIM_TEST_TOKEN", "from-account")]);
    app.agent_start(&ctx, &dir, &Choice { profile: "Work".into(), ..Choice::default() }, None).unwrap();
    app.agents.env.set_project(&key, &[crate::agent_env::Var::new("LIM_TEST_TOKEN", "from-project")]);
    app.agent_start(&ctx, &dir, &Choice { profile: "Work".into(), ..Choice::default() }, None).unwrap();
    app.agent_start(&ctx, &dir, &Choice::default(), None).unwrap();
    until(&mut app, &ctx, "all up", |app| app.agents.tabs.iter().all(|t| !t.session.models.is_empty()));
    // Each program writes down how it was started as it starts, which a slow machine can be a moment behind.
    let logged = |dir: &Path| lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("argv").is_some()).count();
    until(&mut app, &ctx, "every session's start written down", |app| logged(&dir) >= app.agents.tabs.len());
    let started: Vec<Value> = lines_of(&dir.join("log.txt")).into_iter().filter(|l| l.get("argv").is_some()).collect();
    let mine: Vec<Value> = started.iter().map(|l| l["mine"].clone()).collect();
    assert_eq!(mine.iter().filter(|v| **v == Value::Null).count(), 1, "the first session began before any was set: {mine:?}");
    assert!(mine.iter().any(|v| v == "from-account"), "{mine:?}");
    assert_eq!(mine.iter().filter(|v| *v == "from-project").count(), 2, "the project's is given to every account's session: {mine:?}");
    // Codex gets them the same way.
    let Some((mut app, ctx)) = codex_app(&dir, &[]) else { return };
    app.agents.env.set_account(Tool::Codex, "", &[crate::agent_env::Var::new("LIM_TEST_TOKEN", "for-codex")]);
    app.agent_start(&ctx, &dir, &Choice { tool: Tool::Codex, ..Choice::default() }, None).unwrap();
    until(&mut app, &ctx, "both up", |app| app.agents.tabs.iter().all(|t| !t.session.models.is_empty()));
    // The program writes down how it was started as it starts, which a slow machine can be a moment behind.
    until(&mut app, &ctx, "the session's start written down", |_| lines_of(&dir.join("log.txt.argv")).iter().any(|l| l["mine"] == "for-codex"));
    let started = lines_of(&dir.join("log.txt.argv"));
    assert!(started.iter().any(|l| l["mine"] == "for-codex"), "{started:?}");
    // Nothing of it is in what the person sees, or the project's file.
    for tab in &app.agents.tabs {
        assert!(!format!("{:?}", tab.session.items).contains("for-codex"));
    }
    let project_file = std::fs::read_to_string(dir.join("p.limproj")).unwrap_or_default();
    assert!(!project_file.contains("from-project"));
}

#[test]
fn the_account_box_keeps_its_variables_in_the_store() {
    let dir = folder("vars-box");
    let Some((mut app, ctx)) = claude_app(&dir, &[]) else { return };
    app.account_ask(&ctx, AccountAsk::Environment(Tool::Claude, String::new()));
    let (tool, name, vars) = app.agents.account.env_edit.clone().unwrap();
    assert_eq!((tool, name.as_str(), vars.len()), (Tool::Claude, "", 0));
    app.agents.account.env_edit = Some((tool, name, vec![crate::agent_env::Var::new("X_TOKEN", "v")]));
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    assert!(app.agents.account.env_edit.is_some(), "the box stays open until OK");
    app.agents.env.set_account(Tool::Claude, "", &[crate::agent_env::Var::new("X_TOKEN", "v")]);
    assert!(app.agents.env.account(Tool::Claude, "")[0].secret);
}
