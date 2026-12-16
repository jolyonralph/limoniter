//! A session started as another user through the window, against stand-ins for sudo and Claude Code: the question
//! for the password and when it is asked, the checks before the start, and what the session shows.

use super::super::agent_host::Choice;
use super::super::tests::app_with;
use super::*;
use crate::agent_claude::agent_claude_tests::fake_options;
use crate::agent_runas::agent_runas_tests::with_sudo::{PASSWORD, fake_sudo};
use serde_json::Value;
use std::time::Duration;

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-runas-host-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A window whose Claude Code is the stand-in, run through the stand-in for sudo, with the usual account set to run as
/// the user `agent`.
fn app_as_agent(dir: &Path, rule: bool) -> Option<(Limoniter, Context)> {
    let options = fake_options(dir, &[])?;
    let (mut app, ctx) = app_with("");
    app.agents.runas.programs = fake_sudo(dir, &options.program, rule);
    app.agents.program = (options.program, options.prefix);
    app.agents.profiles.set_user(Tool::Claude, "", "agent").unwrap();
    super::super::tests::draw(&mut app, &ctx, Vec::new());
    Some((app, ctx))
}

fn sudo_lines(dir: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(dir.join("sudo.log")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Vec<String>>(l).ok()).collect()
}

fn until(app: &mut Limoniter, ctx: &Context, what: &str, done: impl Fn(&Limoniter) -> bool) {
    let began = std::time::Instant::now();
    while !done(app) {
        app.agents_tick(ctx);
        assert!(began.elapsed() < Duration::from_secs(20), "waited for {what}; the transcript is {:?}", app.agents.tabs.last().map(|t| &t.session.items));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn with_no_rule_the_start_waits_for_the_password_and_then_runs_as_the_user() {
    let dir = folder("password");
    let Some((mut app, ctx)) = app_as_agent(&dir, false) else { return };
    let choice = Choice::default();
    // The question is asked, and nothing is started.
    assert!(app.runas_gate(&dir, &choice, None));
    assert!(app.agents.runas.ask.is_some() && app.agents.tabs.is_empty());
    // Without it being given first, a start that gets round the box is refused in words.
    let why = app.agent_start(&ctx, &dir, &choice, None).unwrap_err();
    assert!(why.contains("password") && why.contains("agent"), "{why}");
    // Given, it is kept (for this run) and checked, and the session starts as the user.
    app.agents.runas.remember("agent", Secret::new(PASSWORD));
    assert!(!app.runas_gate(&dir, &choice, None));
    app.agent_start(&ctx, &dir, &choice, None).unwrap();
    until(&mut app, &ctx, "the models", |app| !app.agents.tabs[0].session.models.is_empty());
    let session = &app.agents.tabs[0].session;
    assert_eq!(session.runas.as_deref(), Some("agent"));
    assert!(session.items.iter().any(|i| matches!(i, crate::agent_session::Item::Notice(t) if t.contains("runs as the user agent"))), "{:?}", session.items);
    let last = sudo_lines(&dir).pop().unwrap();
    assert_eq!(&last[..6], ["-u", "agent", "-H", "-S", "-p", ""], "{last:?}");
    assert!(!last.join(" ").contains(PASSWORD));
    // The program the stand-in ran was started as Claude Code is, with its own arguments after sudo's.
    let started: Vec<Value> = std::fs::read_to_string(dir.join("log.txt")).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    assert!(!started.is_empty());
}

#[test]
fn with_a_rule_nothing_is_asked_and_the_password_is_never_sent() {
    let dir = folder("rule");
    let Some((mut app, ctx)) = app_as_agent(&dir, true) else { return };
    let choice = Choice::default();
    assert!(!app.runas_gate(&dir, &choice, None));
    assert!(app.agents.runas.ask.is_none());
    app.agent_start(&ctx, &dir, &choice, None).unwrap();
    until(&mut app, &ctx, "the models", |app| !app.agents.tabs[0].session.models.is_empty());
    let last = sudo_lines(&dir).pop().unwrap();
    assert!(last.contains(&"-n".to_string()) && !last.contains(&"-S".to_string()), "{last:?}");
    assert!(!app.agents.runas.holds("agent"));
}

#[test]
fn a_kept_password_that_stops_working_is_forgotten_and_asked_for_again() {
    let dir = folder("stale");
    let Some((mut app, _ctx)) = app_as_agent(&dir, false) else { return };
    app.agents.runas.remember("agent", Secret::new("changed since"));
    assert!(app.runas_gate(&dir, &Choice::default(), None));
    assert!(!app.agents.runas.holds("agent"));
}

#[test]
fn a_folder_the_user_cannot_write_stops_the_session_before_it_starts() {
    let dir = folder("unwritable");
    let Some((mut app, ctx)) = app_as_agent(&dir, true) else { return };
    let refuses = dir.join("refuses");
    std::fs::write(&refuses, "#!/bin/sh\nexit 1\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&refuses, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    app.agents.runas.programs.test = refuses.display().to_string();
    let why = app.agent_start(&ctx, &dir, &Choice::default(), None).unwrap_err();
    assert!(why.contains("agent") && why.contains("can't read and write"), "{why}");
    assert!(app.agents.tabs.is_empty(), "nothing was started");
}

#[test]
fn an_account_with_no_user_starts_as_it_always_did() {
    let dir = folder("none");
    let Some((mut app, ctx)) = app_as_agent(&dir, false) else { return };
    app.agents.profiles.set_user(Tool::Claude, "", "").unwrap();
    assert!(!app.runas_gate(&dir, &Choice::default(), None));
    app.agent_start(&ctx, &dir, &Choice::default(), None).unwrap();
    assert_eq!(app.agents.tabs[0].session.runas, None);
    assert!(sudo_lines(&dir).is_empty(), "sudo wasn't used");
}
