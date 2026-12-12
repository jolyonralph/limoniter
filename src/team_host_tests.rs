//! The window's side of teams, on a loopback team (`Team::loopback`) with Pavel played by `pretend`: the menus'
//! actions reaching what's sent, flags beside names, the notice on editing a flagged file, overlaps, parcels and
//! patches, tasks given, unread counts and the shared memory arriving.

use super::team_host::{FlagNotice, TeamAct, TeamDialog, TeamSwitch};
use super::tests::{app_with, command, draw};
use super::*;
use crate::access::tests::{find, listing, nodes};
use crate::team::{Action, Member, ParcelKind, Status, Team};
#[cfg(unix)]
use crate::team::Changed;
use eframe::egui::accesskit::Role;
use std::time::SystemTime;

const PAVEL: u32 = 0xCC3333;

fn member(id: &str, name: &str, colour: u32) -> Member {
    Member { id: id.into(), name: name.into(), colour, utc_offset: 120 }
}

/// A folder with a small project in it.
fn project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("limoniter-team-host-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    std::fs::write(root.join("src/parser.rs"), lines.join("\n") + "\n").unwrap();
    std::fs::write(root.join("src/lexer.rs"), "fn tokens() {}\n").unwrap();
    root
}

/// The same, as a Git repository with one commit.
#[cfg(unix)]
fn git_project(tag: &str) -> PathBuf {
    let root = project(tag);
    let git = |args: &[&str]| crate::git::run(&root, args).unwrap();
    git(&["init", "-q"]);
    git(&["config", "user.email", "j@example.com"]);
    git(&["config", "user.name", "Jolyon"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "start"]);
    root
}

/// A window in a loopback team with Pavel, with the parser open.
fn in_team(root: &Path) -> (Limoniter, Context) {
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    app.team_hold(root, Team::loopback("Limoniter", member("j", "Jolyon", 0x3366CC), vec![member("p", "Pavel", PAVEL)]));
    app.teams.prefs.memory_offered.push(root.to_path_buf());
    app.open_path(&root.join("src/parser.rs"));
    draw(&mut app, &ctx, Vec::new());
    (app, ctx)
}

fn sent(app: &Limoniter) -> Vec<Action> {
    app.team.as_ref().map(|t| t.sent().to_vec()).unwrap_or_default()
}

/// What was sent, other than where I am (which goes by itself now and then).
fn sent_not_presence(app: &Limoniter) -> Vec<Action> {
    sent(app).into_iter().filter(|a| !matches!(a, Action::Presence(_))).collect()
}

/// Clicks the control with this role and name, where it was last drawn, and draws the frames after.
fn click(app: &mut Limoniter, ctx: &Context, role: Role, name: &str) {
    draw(app, ctx, Vec::new());
    let output = draw(app, ctx, Vec::new());
    let found = nodes(&output);
    let node = find(&found, role, name).unwrap_or_else(|| panic!("no {role:?} {name:?} in:\n{}", listing(&found)));
    let b = node.bounds().expect("drawn somewhere");
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![press(true)]);
    draw(app, ctx, vec![press(false)]);
    draw(app, ctx, Vec::new());
}

/// Whether a control with this role and name is drawn.
fn shown(app: &mut Limoniter, ctx: &Context, role: Role, name: &str) -> bool {
    draw(app, ctx, Vec::new());
    let output = draw(app, ctx, Vec::new());
    find(&nodes(&output), role, name).is_some()
}

/// Whether any text drawn for a screen reader starts with these words (and has `also` in it).
fn says(app: &mut Limoniter, ctx: &Context, start: &str, also: &str) -> bool {
    draw(app, ctx, Vec::new());
    let output = draw(app, ctx, Vec::new());
    nodes(&output).iter().any(|(_, n)| n.label().or(n.value()).is_some_and(|l| l.starts_with(start) && l.contains(also)))
}

/// The circles drawn in a member's colour this frame: the flags' initials.
fn badges(output: &egui::FullOutput, colour: u32) -> usize {
    fn walk(shape: &egui::Shape, colour: egui::Color32, count: &mut usize) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, colour, count)),
            // A box fading in draws its colours faded, so they're compared unmultiplied, with a little room.
            egui::Shape::Circle(circle) if circle.radius > 5.0 && circle.radius < 8.0 && near(circle.fill, colour) => *count += 1,
            _ => {}
        }
    }
    fn near(a: egui::Color32, b: egui::Color32) -> bool {
        let (a, b) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
        a[3] > 0 && (0..3).all(|i| a[i].abs_diff(b[i]) <= 4)
    }
    let colour = egui::Color32::from_rgb((colour >> 16) as u8, (colour >> 8) as u8, colour as u8);
    let mut count = 0;
    for clipped in &output.shapes {
        walk(&clipped.shape, colour, &mut count);
    }
    count
}

#[test]
fn each_menu_s_action_reaches_the_team() {
    let root = project("menus");
    let (mut app, ctx) = in_team(&root);
    // Flag this file as working on…: a box for the note and how long, then Flag.
    command(&mut app, &ctx, Command::Team(TeamAct::FlagThis));
    let Some(TeamDialog::Flag { path, note, .. }) = &mut app.teams.dialog else { panic!("the flag box is open") };
    assert_eq!(path, "src/parser.rs");
    *note = "refactoring the parser".into();
    click(&mut app, &ctx, Role::RadioButton, "For an hour");
    click(&mut app, &ctx, Role::Button, "Flag");
    assert!(app.teams.dialog.is_none());
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Flag { path, note, until: Some(until) }) if path == "src/parser.rs" && note == "refactoring the parser" && *until > SystemTime::now() + Duration::from_secs(3500)), "{:?}", sent(&app));
    assert!(app.can(Command::Team(TeamAct::UnflagThis)));
    command(&mut app, &ctx, Command::Team(TeamAct::UnflagThis));
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Unflag { path }) if path == "src/parser.rs"));
    // Send this file to…: Pavel, chosen in the box.
    command(&mut app, &ctx, Command::Team(TeamAct::SendFile));
    click(&mut app, &ctx, Role::RadioButton, "Pavel");
    click(&mut app, &ctx, Role::Button, "Send");
    let bytes = std::fs::read(root.join("src/parser.rs")).unwrap();
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Send { to: Some(to), kind: ParcelKind::File, path: Some(path), bytes: b, .. }) if to == "p" && path == "src/parser.rs" && *b == bytes), "{:?}", sent_not_presence(&app).last());
    // Send the selection to…: the whole team.
    {
        let text = &mut app.docs[app.active].text;
        (text.anchor_line, text.anchor_col, text.caret_line, text.caret_col) = (1, 0, 1, 6);
    }
    command(&mut app, &ctx, Command::Team(TeamAct::SendSelection));
    click(&mut app, &ctx, Role::Button, "Send");
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Send { to: None, kind: ParcelKind::Selection, name, bytes, .. }) if name == "parser.rs, line 2" && String::from_utf8_lossy(bytes) == "line 2"), "{:?}", sent_not_presence(&app).last());
    // The switch for the others' agents' tasks.
    assert!(!app.flag_on(super::menus::Flag::Team(TeamSwitch::AcceptAgentTasks)));
    command(&mut app, &ctx, Command::Toggle(super::menus::Flag::Team(TeamSwitch::AcceptAgentTasks)));
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::AcceptAgentTasks(true))));
    assert!(app.team.as_ref().unwrap().state.accept_agent_tasks);
    // A message from the Team panel, with a link to the selection.
    app.panels.team = true;
    app.teams.panel.typed = "Look at this".into();
    click(&mut app, &ctx, Role::Button, "Link to the selection");
    click(&mut app, &ctx, Role::Button, "Send");
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Message { to: None, text, links, agent: None }) if text == "Look at this" && links[0].path == "src/parser.rs" && links[0].lines == Some((2, 2))), "{:?}", sent_not_presence(&app).last());
    // My status, from the panel, goes as where I am.
    app.team_panel_act(super::team_panel::PanelAct::Status(Status::Focused));
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(sent(&app).last(), Some(Action::Presence(p)) if p.status == Status::Focused));
    // A task given from the panel.
    app.teams.panel.giving = true;
    app.teams.panel.task_title = "Check the lexer".into();
    click(&mut app, &ctx, Role::Button, "Give");
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Task { to, title, by_agent: None, .. }) if to == "p" && title == "Check the lexer"), "{:?}", sent_not_presence(&app).last());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_invite_is_shown_as_a_secret_and_leaving_forgets_the_team() {
    let root = project("invite");
    let (mut app, ctx) = in_team(&root);
    command(&mut app, &ctx, Command::Team(TeamAct::Invite));
    if let Some(TeamDialog::Invite { name, .. }) = &mut app.teams.dialog {
        *name = "Maria".into();
    }
    click(&mut app, &ctx, Role::Button, "Make the code");
    let Some(TeamDialog::Invite { code: Some(code), .. }) = &app.teams.dialog else { panic!("a code is shown") };
    assert_eq!(code, "limoniter-team:loopback-Maria");
    assert!(says(&mut app, &ctx, "This code is a secret", "privately"));
    assert!(shown(&mut app, &ctx, Role::Button, "Copy"));
    click(&mut app, &ctx, Role::Button, "Close");
    // New team and Join aren't offered while in one; Leave asks first.
    assert!(!app.can(Command::Team(TeamAct::New)) && !app.can(Command::Team(TeamAct::Join)));
    command(&mut app, &ctx, Command::Team(TeamAct::Leave));
    click(&mut app, &ctx, Role::Button, "Leave");
    assert!(app.team.is_none());
    draw(&mut app, &ctx, Vec::new());
    assert!(crate::team_view::current().is_none(), "the Explorer and the agents are told");
    // The others' agents may give tasks unless the person says not.
    command(&mut app, &ctx, Command::Team(TeamAct::Join));
    assert!(matches!(&app.teams.dialog, Some(TeamDialog::Join { accept: true, .. })));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_explorer_and_tab_menus_flag_and_send_files() {
    let root = project("file-menus");
    let (mut app, _ctx) = in_team(&root);
    let lexer = root.join("src/lexer.rs");
    app.team_file_act(crate::team_view::FileAct::Send(lexer.clone(), None));
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Send { to: None, kind: ParcelKind::File, path: Some(p), name, .. }) if p == "src/lexer.rs" && name == "lexer.rs"));
    app.tab_pick(app.active, super::file_colours_host::TabPick::Team(crate::team_view::FileAct::Flag(root.join("src/parser.rs"))));
    assert!(matches!(&app.teams.dialog, Some(TeamDialog::Flag { path, .. }) if path == "src/parser.rs"));
    app.teams.dialog = None;
    app.team_flag("src/lexer.rs", "tidying", super::team_host::Until::Unflagged);
    app.tab_pick(app.active, super::file_colours_host::TabPick::Team(crate::team_view::FileAct::Unflag(lexer)));
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Unflag { path }) if path == "src/lexer.rs"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_others_flags_show_in_the_explorer_on_tabs_and_in_go_to_file() {
    let root = project("badges");
    let (mut app, ctx) = in_team(&root);
    app.open_folder(&root);
    app.panels.project = true;
    app.open_path(&root.join("src/parser.rs"));
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert_eq!(badges(&draw(&mut app, &ctx, Vec::new()), PAVEL), 0, "nothing flagged yet");
    app.team_pretend("p", Action::Flag { path: "src/parser.rs".into(), note: "refactoring the parser".into(), until: None });
    // The Explorer reads the folder on a thread of its own, which a busy machine can leave a few frames behind.
    let began = std::time::Instant::now();
    let mut seen = 0;
    while seen != 2 && began.elapsed() < Duration::from_secs(20) {
        seen = badges(&draw(&mut app, &ctx, Vec::new()), PAVEL);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(seen, 2, "one in the Explorer, one on the tab");
    app.panels.project = false;
    assert_eq!(badges(&draw(&mut app, &ctx, Vec::new()), PAVEL), 1, "the tab's");
    app.open_go_to_file();
    if let Some(state) = &mut app.go_to_file {
        state.query = "parser".into();
    }
    // A box sizes itself in its first frames before it's seen.
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    assert!(app.go_to_file.is_some(), "Go to file is open");
    assert_eq!(badges(&draw(&mut app, &ctx, Vec::new()), PAVEL), 2, "and one in Go to file: {:?}", app.go_to_file_candidates());
    // A flag Pavel takes back goes from them all.
    app.team_pretend("p", Action::Unflag { path: "src/parser.rs".into() });
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(badges(&draw(&mut app, &ctx, Vec::new()), PAVEL), 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn editing_a_flagged_file_shows_a_notice_once_and_never_blocks() {
    let root = project("notice");
    let (mut app, ctx) = in_team(&root);
    app.team_pretend("p", Action::Flag { path: "src/parser.rs".into(), note: "refactoring the parser".into(), until: None });
    if let Some(team) = &mut app.team {
        team.state.flags[0].since = SystemTime::now() - Duration::from_secs(20 * 60 + 5);
    }
    app.teams.dirty = true;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.flag_notice.is_none(), "only on editing it");
    app.docs[app.active].text.type_text("x");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.teams.flag_notice, Some(FlagNotice { path: "src/parser.rs".into(), by: "p".into(), words: "Pavel flagged this 20 min ago: refactoring the parser".into() }));
    assert!(shown(&mut app, &ctx, Role::Button, "Message Pavel"));
    click(&mut app, &ctx, Role::Button, "OK");
    assert!(app.teams.flag_notice.is_none());
    app.docs[app.active].text.type_text("y");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.flag_notice.is_none(), "once a session");
    assert!(app.docs[app.active].text.all_lines()[0].starts_with("xy"), "editing went on");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_notice_s_message_button_opens_the_conversation_with_a_link() {
    let root = project("notice-message");
    let (mut app, ctx) = in_team(&root);
    app.team_pretend("p", Action::Flag { path: "src/parser.rs".into(), note: "x".into(), until: None });
    draw(&mut app, &ctx, Vec::new());
    app.docs[app.active].text.type_text("x");
    click(&mut app, &ctx, Role::Button, "Message Pavel");
    assert!(app.panels.team);
    assert_eq!(app.teams.panel.talking_to.as_deref(), Some("p"));
    assert_eq!(app.teams.panel.links[0].path, "src/parser.rs");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn overlapping_changes_warn_and_mark_their_lines_in_my_margin() {
    let root = git_project("overlap");
    let (mut app, ctx) = in_team(&root);
    // I change lines 12 and 13.
    let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    lines[11] = "mine 12".into();
    lines[12] = "mine 13".into();
    std::fs::write(root.join("src/parser.rs"), lines.join("\n") + "\n").unwrap();
    app.team_read_changes_now();
    let Some(Action::Changed(changed)) = sent_not_presence(&app).into_iter().rfind(|a| matches!(a, Action::Changed(_))) else { panic!("my changes were sent") };
    assert_eq!(changed.len(), 1);
    assert_eq!((changed[0].path.as_str(), changed[0].lines.clone()), ("src/parser.rs", vec![(12, 13)]));
    // Read again with nothing new, nothing more is sent.
    let count = sent(&app).len();
    app.team_read_changes_now();
    assert_eq!(sent(&app).len(), count);
    // Pavel's changes overlap.
    app.team_pretend("p", Action::Changed(vec![Changed { path: "src/parser.rs".into(), by: String::new(), lines: vec![(13, 20)], base: String::new() }]));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.docs[app.active].text.team_marks, vec![(12, 19, PAVEL)], "their lines in my margin, in their colour");
    assert!(says(&mut app, &ctx, "Pavel has uncommitted changes to lines 13\u{2013}20", "(12\u{2013}13)"));
    // Put away, the bar goes; the marks stay.
    click(&mut app, &ctx, Role::Button, "OK");
    assert!(!shown(&mut app, &ctx, Role::Button, "Message Pavel"));
    assert!(!app.docs[app.active].text.team_marks.is_empty());
    // With the setting off, what was sent is taken back.
    command(&mut app, &ctx, Command::Toggle(super::menus::Flag::Team(TeamSwitch::AutoFlags)));
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(sent(&app).last(), Some(Action::Changed(c)) if c.is_empty()), "{:?}", sent(&app).last());
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_file_sent_opens_as_a_compare_and_a_patch_is_checked_then_applied() {
    let root = git_project("parcels");
    let (mut app, ctx) = in_team(&root);
    // Pavel's version of the parser.
    let inbox = root.join(".git").join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("parser.rs"), "line 1\nPavel's line 2\n").unwrap();
    app.team_pretend("p", Action::Send { to: Some("j".into()), kind: ParcelKind::File, name: "parser.rs".into(), path: Some("src/parser.rs".into()), bytes: Vec::new() });
    // A patch, made from a change and then the change taken back.
    std::fs::write(root.join("src/lexer.rs"), "fn tokens() { split() }\n").unwrap();
    let patch = crate::git::run(&root, &["diff", "HEAD"]).unwrap();
    crate::git::run(&root, &["checkout", "--", "src/lexer.rs"]).unwrap();
    std::fs::write(inbox.join("changes.patch"), &patch).unwrap();
    app.team_pretend("p", Action::Send { to: None, kind: ParcelKind::Patch, name: "changes.patch".into(), path: None, bytes: Vec::new() });
    let ids: Vec<String> = {
        let team = app.team.as_mut().unwrap();
        team.state.parcels[0].saved = Some(inbox.join("parser.rs"));
        team.state.parcels[1].saved = Some(inbox.join("changes.patch"));
        team.state.parcels.iter().map(|p| p.id.clone()).collect()
    };
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.as_ref().is_some_and(|(w, _)| w.starts_with("Pavel sent you changes.patch")), "the status bar says so: {:?}", app.teams.arrival);
    assert_eq!(app.team_unopened().len(), 2, "both in the inbox");
    // The file: a compare with my copy.
    app.team_open_parcel(&ids[0]);
    assert!(app.docs[app.active].compare.is_some(), "a compare tab");
    assert_eq!(app.team_unopened().len(), 1);
    // The patch: shown to look over, then checked and applied.
    app.team_open_parcel(&ids[1]);
    assert_eq!(app.docs[app.active].path.as_deref(), Some(inbox.join("changes.patch").as_path()));
    assert!(app.docs[app.active].text.read_only);
    assert!(shown(&mut app, &ctx, Role::Button, "Apply"));
    click(&mut app, &ctx, Role::Button, "Check");
    assert!(app.teams.patch_said.as_ref().is_some_and(|(_, w, problem)| !problem && w.contains("applies cleanly")), "{:?}", app.teams.patch_said);
    assert_eq!(std::fs::read_to_string(root.join("src/lexer.rs")).unwrap(), "fn tokens() {}\n", "checking changes nothing");
    click(&mut app, &ctx, Role::Button, "Apply");
    assert!(app.teams.patch_said.as_ref().is_some_and(|(_, w, problem)| !problem && w.starts_with("Applied")), "{:?}", app.teams.patch_said);
    assert_eq!(std::fs::read_to_string(root.join("src/lexer.rs")).unwrap(), "fn tokens() { split() }\n");
    // A second time it no longer fits, and says so.
    app.team_apply_patch(&inbox.join("changes.patch"), true);
    assert!(app.teams.patch_said.as_ref().is_some_and(|(_, w, problem)| *problem && w.starts_with("It doesn't apply cleanly")), "{:?}", app.teams.patch_said);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn my_uncommitted_changes_go_as_a_patch() {
    let root = git_project("send-changes");
    let (mut app, ctx) = in_team(&root);
    assert!(app.team_changes_parcel().is_err(), "nothing to send yet");
    std::fs::write(root.join("src/lexer.rs"), "fn tokens() { more() }\n").unwrap();
    command(&mut app, &ctx, Command::Team(TeamAct::SendChanges));
    let Some(TeamDialog::Send { sending, .. }) = &app.teams.dialog else { panic!("the send box") };
    assert!(sending.about.contains("src/lexer.rs"), "{}", sending.about);
    click(&mut app, &ctx, Role::Button, "Send");
    let Some(Action::Send { kind: ParcelKind::Patch, bytes, to: None, .. }) = sent_not_presence(&app).last().cloned() else { panic!("a patch was sent") };
    let patch = String::from_utf8(bytes).unwrap();
    assert!(patch.contains("diff --git a/src/lexer.rs b/src/lexer.rs") && patch.contains("+fn tokens() { more() }"), "{patch}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tasks_given_to_me_go_on_the_board_or_wait_for_me() {
    let root = project("tasks");
    let (mut app, ctx) = in_team(&root);
    let title = format!("Check the lexer {}", std::process::id());
    // Not accepting the others' agents' tasks: it waits in the panel.
    app.team_pretend("p", Action::Task { to: "j".into(), title: title.clone(), details: "Every kind of space".into(), by_agent: Some("Codex 2".into()) });
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.team_waiting_tasks().len(), 1);
    assert!(!crate::agent_team::team().tasks.iter().any(|t| t.title == title));
    assert_eq!(app.team_unread_total(), 1);
    app.panels.team = true;
    click(&mut app, &ctx, Role::Button, "Put on the task board");
    assert!(app.team_waiting_tasks().is_empty());
    assert!(crate::agent_team::team().tasks.iter().any(|t| t.title == title && t.by == "Pavel's agent (Codex 2)"));
    // Accepting them: straight onto the board for my agents.
    app.team_act(Action::AcceptAgentTasks(true));
    let second = format!("{title}, again");
    app.team_pretend("p", Action::Task { to: "j".into(), title: second.clone(), details: String::new(), by_agent: Some("Codex 2".into()) });
    draw(&mut app, &ctx, Vec::new());
    assert!(app.team_waiting_tasks().is_empty());
    assert!(crate::agent_team::team().tasks.iter().any(|t| t.title == second));
    // A task Pavel gave by hand still waits for me to look at.
    app.team_pretend("p", Action::Task { to: "j".into(), title: format!("{title} by hand"), details: String::new(), by_agent: None });
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.team_waiting_tasks().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn unread_messages_count_on_the_panel_and_in_the_status_bar_until_read() {
    let root = project("unread");
    let (mut app, ctx) = in_team(&root);
    app.team_pretend("p", Action::Message { to: None, text: "Morning".into(), links: Vec::new(), agent: None });
    app.team_pretend("p", Action::Message { to: Some("j".into()), text: "Tests pass".into(), links: Vec::new(), agent: Some("Claude Code 1".into()) });
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.team_unread_total(), 2);
    assert!(app.teams.arrival.as_ref().is_some_and(|(w, _)| w.starts_with("Pavel's agent: Tests pass")), "an agent's is said to be: {:?}", app.teams.arrival);
    app.teams.arrival = None;
    assert!(says(&mut app, &ctx, "Team: 2 new", ""), "in the status bar");
    // The panel's title has the count; the team's channel is read as it shows, Pavel's when it's chosen.
    app.panels.team = true;
    assert!(says(&mut app, &ctx, "Team (1)", ""), "the count on the panel");
    assert_eq!(app.team_unread_total(), 1);
    click(&mut app, &ctx, Role::Button, "Pavel (1)");
    assert_eq!(app.team_unread_total(), 0);
    assert!(says(&mut app, &ctx, "\u{2699} Claude Code 1, an agent", ""), "marked as an agent's");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn memory_written_here_is_sent_and_memory_arriving_is_written() {
    let root = project("memory");
    let (mut app, ctx) = in_team(&root);
    // Written in the Memory panel.
    command(&mut app, &ctx, Command::Team(TeamAct::NewMemory));
    assert!(app.panels.memory && app.teams.memory.editing.is_some());
    let editing = super::team_memory_panel::Editing { name: "Tabs".into(), description: "In assembler".into(), text: "Always tabs.".into(), ..Default::default() };
    app.memory_act(super::team_memory_panel::MemoryAct::Save(editing), Some(&root));
    let written = std::fs::read_to_string(root.join(".limoniter/memory/tabs.md")).unwrap();
    assert!(written.contains("by: Jolyon"), "{written}");
    assert!(matches!(sent_not_presence(&app).last(), Some(Action::Memory { file, text }) if file == "tabs.md" && *text == written));
    // Pavel's, arriving.
    let theirs = crate::team_memory::render(&crate::team_memory::Entry { file: "ports.md".into(), name: "Ports".into(), description: "Which".into(), by: "Pavel".into(), date: "2026-12-09 10:00".into(), text: "7457.".into() });
    app.team_pretend("p", Action::Memory { file: "ports.md".into(), text: theirs.clone() });
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(std::fs::read_to_string(root.join(".limoniter/memory/ports.md")).unwrap(), theirs);
    assert!(app.teams.arrival.as_ref().is_some_and(|(w, _)| w.contains("Pavel added to the shared memory: Ports")));
    let index = std::fs::read_to_string(root.join(".limoniter/memory/MEMORY.md")).unwrap();
    assert!(index.contains("[Ports](ports.md)") && index.contains("[Tabs](tabs.md)"), "{index}");
    // The panel lists both.
    assert!(says(&mut app, &ctx, "Ports", ""));
    // Removed here: gone from the folder and the index.
    app.memory_act(super::team_memory_panel::MemoryAct::Remove("tabs.md".into()), Some(&root));
    assert!(!root.join(".limoniter/memory/tabs.md").exists());
    assert!(!std::fs::read_to_string(root.join(".limoniter/memory/MEMORY.md")).unwrap().contains("Tabs"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_offer_to_point_the_agents_at_the_memory_is_made_once_and_asks_first() {
    let root = project("offer");
    let (mut app, ctx) = in_team(&root);
    app.teams.prefs.memory_offered.clear();
    assert!(shown(&mut app, &ctx, Role::Button, "Add them"));
    assert!(!root.join("CLAUDE.md").exists(), "nothing is changed before the person says");
    click(&mut app, &ctx, Role::Button, "Add them");
    assert_eq!(crate::team_memory::imported(&root), (true, true));
    app.close_dialog();
    assert!(!shown(&mut app, &ctx, Role::Button, "Add them"), "offered once");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_team_s_settings_are_kept_beside_the_settings() {
    let prefs = super::team_host::TeamPrefs { auto_flags: false, share_file: true, memory_offered: vec![PathBuf::from("/r")] };
    assert_eq!(super::team_host::TeamPrefs::from_text(&prefs.to_text()), prefs);
    // What was seen of a team, kept across runs.
    let mut seen = super::team_host::Seen::default();
    seen.read.insert("p-1".into());
    seen.handled.insert("p-2".into());
    seen.memory.insert("ports.md:00ff".into());
    assert_eq!(super::team_host::Seen::from_text(&seen.to_text()), seen);
    let fresh = super::team_host::TeamPrefs::from_text("");
    assert!(fresh.auto_flags && !fresh.share_file, "automatic flags on, sharing the file in front off, by default");
}

#[test]
fn the_file_in_front_is_shared_only_when_asked() {
    let root = project("share");
    let (mut app, ctx) = in_team(&root);
    let presence = |app: &Limoniter| sent(app).into_iter().rev().find_map(|a| if let Action::Presence(p) = a { Some(p) } else { None });
    assert!(presence(&app).is_some(), "where I am is said");
    assert_eq!(presence(&app).and_then(|p| p.file), None);
    command(&mut app, &ctx, Command::Toggle(super::menus::Flag::Team(TeamSwitch::ShareFile)));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(presence(&app).and_then(|p| p.file).as_deref(), Some("src/parser.rs"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn what_comes_back_before_catching_up_is_taken_in_quietly() {
    let root = project("caught-up");
    let (mut app, ctx) = in_team(&root);
    if let Some(team) = &mut app.team {
        team.state.caught_up = false;
    }
    app.team_pretend("p", Action::Message { to: None, text: "From yesterday".into(), links: Vec::new(), agent: None });
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.is_none(), "not announced");
    assert_eq!(app.team_unread_total(), 1, "but unread until it's read");
    if let Some(team) = &mut app.team {
        team.state.caught_up = true;
    }
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.is_none(), "nor announced later");
    app.team_pretend("p", Action::Message { to: None, text: "Now".into(), links: Vec::new(), agent: None });
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.as_ref().is_some_and(|(w, _)| w == "Pavel: Now"), "{:?}", app.teams.arrival);
    // Something the engine wants said is said once.
    if let Some(team) = &mut app.team {
        team.state.problem = Some("\u{201C}big.bin\u{201D} needs the team's relay".into());
    }
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.as_ref().is_some_and(|(w, _)| w.contains("needs the team's relay")));
    app.teams.arrival = None;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.teams.arrival.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_relay_pass_is_tested_then_used_and_the_footer_shows_each_link() {
    let root = project("relay");
    let (mut app, ctx) = in_team(&root);
    let relay = crate::team_relay::tests::FakeRelay::start(&["pass-j"]);
    app.panels.team = true;
    assert!(says(&mut app, &ctx, "Relay: Off", ""), "the footer says how each link is doing");
    assert!(shown(&mut app, &ctx, Role::Button, "Use a relay\u{2026}"));
    assert!(!app.can(Command::Team(TeamAct::StopRelay)), "no relay to stop");

    command(&mut app, &ctx, Command::Team(TeamAct::UseRelay));
    let test = |app: &mut Limoniter, pass: String| {
        if let Some(TeamDialog::Relay { pass: typed }) = &mut app.teams.dialog {
            *typed = pass;
        }
        click(app, &ctx, Role::Button, "Test");
        let start = std::time::Instant::now();
        while app.teams.relay_tested.is_none() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
            draw(app, &ctx, Vec::new());
        }
        app.teams.relay_tested.clone().map(|(_, answer)| answer).expect("an answer")
    };
    // A pass the relay doesn't know: said, and it can't be used.
    let answer = test(&mut app, relay.pass("not-known"));
    assert!(answer.unwrap_err().contains("isn't known"));
    click(&mut app, &ctx, Role::Button, "Use this relay");
    assert!(!app.team.as_ref().unwrap().relay_in_use(), "only a pass that answered is used");
    // The right one.
    let answer = test(&mut app, relay.pass("pass-j"));
    assert!(answer.unwrap().contains("The relay answered"));
    click(&mut app, &ctx, Role::Button, "Use this relay");
    assert!(app.teams.dialog.is_none());
    assert!(app.team.as_ref().unwrap().relay_in_use());
    assert!(says(&mut app, &ctx, "Relay: Working", ""));
    assert!(says(&mut app, &ctx, "Direct: Working", ""));
    assert!(shown(&mut app, &ctx, Role::Button, "Check now"));

    command(&mut app, &ctx, Command::Team(TeamAct::StopRelay));
    assert!(!app.team.as_ref().unwrap().relay_in_use());
    assert!(says(&mut app, &ctx, "Relay: Off", ""));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn joining_a_team_with_a_relay_asks_for_my_own_pass() {
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    command(&mut app, &ctx, Command::Team(TeamAct::Join));
    let team = "0123456789abcdef";
    let maker = crate::team_keys::Identity::generate().unwrap();
    let roster = crate::team_roster::Roster::founded(team, crate::team_roster::Entry::signed(team, &maker, &crate::team::NewMember { name: "Jolyon".into(), colour: 1, utc_offset: 0 }, None));
    let key = crate::team_keys::ContentKey::generate().unwrap();
    let code = crate::team_invite::make(team, "Limoniter", &key, &maker, &roster, "https://example.com/r.git", Some("limoniter-relay://203.0.113.7:7457/"), "Pavel").unwrap();
    assert!(!says(&mut app, &ctx, "This team has a relay", ""), "no relay, no question");
    if let Some(TeamDialog::Join { code: typed, .. }) = &mut app.teams.dialog {
        *typed = code;
    }
    assert!(says(&mut app, &ctx, "This team has a relay, at 203.0.113.7:7457", "your own pass"));
}

#[test]
fn coming_back_after_an_hour_shows_what_arrived_meanwhile() {
    let root = project("away");
    let (mut app, ctx) = in_team(&root);
    let was = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
    app.team_pretend("p", Action::Message { to: None, text: "The parser builds again".into(), links: Vec::new(), agent: None });
    app.team_came_back(SystemTime::now() - Duration::from_secs(10 * 60), SystemTime::now());
    assert!(app.teams.dialog.is_none(), "ten minutes away isn't away");
    app.team_came_back(was, SystemTime::now());
    let Some(TeamDialog::Digest { lines }) = &app.teams.dialog else { panic!("the summary is shown") };
    assert!(lines.iter().any(|l| l.contains("Pavel wrote to the team") && l.contains("The parser builds again")), "{lines:?}");
    assert!(says(&mut app, &ctx, "\u{2022} Pavel wrote to the team", ""));
    click(&mut app, &ctx, Role::Button, "Open the Team panel");
    assert!(app.teams.dialog.is_none() && app.panels.team);
    let _ = std::fs::remove_dir_all(&root);
}
