//! Several projects open in one window (projectbar22): opening a second keeps the first, the bar, switching that
//! hides and shows tabs without closing them, All with its stripes, whose a new or outside tab is, what follows the
//! project in front, terminals and agents' sessions kept running behind, closing, quitting and starting again.

use super::tests::{app_with, command, draw};
use super::*;
use crate::project_bar::{BarShown, Kept, Owner};

/// A folder project with its own project file at its top (so nothing is written beside the settings), and files.
fn project(tag: &str, files: &[&str]) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("limoniter-bar-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for file in files {
        std::fs::write(root.join(file), format!("{file}\n")).unwrap();
    }
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    let own = root.join(format!("{name}.{}", project::EXTENSION));
    Project::of_folder(&own, &root).save().unwrap();
    (root, own)
}

/// The files of the tabs showing, by name ("" for a tab with no file).
fn showing(app: &Limoniter) -> Vec<String> {
    app.docs.iter().filter(|doc| !doc.placeholder).map(|doc| doc.path.as_deref().and_then(Path::file_name).map_or_else(String::new, |n| n.to_string_lossy().into_owned())).collect()
}

/// The files hidden with the project behind whose file is `project`.
fn hidden(app: &Limoniter, project: &Path) -> Vec<String> {
    let behind = app.project_bar.behind.iter().find(|b| b.project.path == project).expect("it's behind");
    behind.docs.iter().map(|(_, doc)| doc.path.as_deref().and_then(Path::file_name).map_or_else(String::new, |n| n.to_string_lossy().into_owned())).collect()
}

fn front_name(app: &Limoniter) -> String {
    app.docs[app.active].path.as_deref().and_then(Path::file_name).map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn clean(dirs: &[&Path]) {
    for dir in dirs {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn opening_a_second_project_keeps_the_first_and_the_bar_appears() {
    let (a, a_file) = project("keep-a", &["one.txt"]);
    let (b, b_file) = project("keep-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    assert!(!app.project_bar_showing(), "with one project open there's no bar");
    app.open_folder(&b);
    assert!(matches!(app.dialog, Dialog::None), "nothing is asked");
    assert_eq!(app.front_project(), Some(b_file.clone()), "the new one is in front");
    assert_eq!(app.open_project_count(), 2);
    assert_eq!(app.project_bar.order, [a_file.clone(), b_file.clone()]);
    assert!(app.project_bar_showing());
    assert_ne!(app.project_colour(&a_file), app.project_colour(&b_file), "each has a colour of its own");
    draw(&mut app, &ctx, Vec::new());
    // Opening the first again only brings it to the front.
    app.open_folder(&a);
    assert_eq!((app.front_project(), app.open_project_count()), (Some(a_file.clone()), 2));
    assert_eq!(showing(&app), ["one.txt"]);
    // The setting: never, or always (with one open, too).
    let (mut never, _) = app_with("project_bar=never\n");
    never.open_folder(&a);
    never.open_folder(&b);
    assert!(!never.project_bar_showing());
    let (mut always, _) = app_with("project_bar=always\n");
    always.open_folder(&a);
    assert!(always.project_bar_showing());
    assert_eq!(always.prefs.bar.shown, BarShown::Always);
    clean(&[&a, &b]);
}

#[test]
fn switching_hides_the_other_projects_tabs_keeping_their_unsaved_edits_and_undo() {
    let (a, a_file) = project("switch-a", &["one.txt", "uno.txt"]);
    let (b, b_file) = project("switch-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.doc().text.type_text("typed ");
    assert!(app.docs[app.active].is_modified());
    assert!(app.open_path(&a.join("uno.txt")));
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(showing(&app), ["two.txt"], "only the front project's tabs show");
    assert_eq!(hidden(&app, &a_file), ["one.txt", "uno.txt"], "the others' are hidden, not closed");
    assert!(matches!(app.dialog, Dialog::None), "and nothing asked to save");
    // Back to the first: its tabs as they were, the one in front in front again.
    app.switch_project(&a_file, true, false);
    assert_eq!(showing(&app), ["one.txt", "uno.txt"]);
    assert_eq!(front_name(&app), "uno.txt", "the tab that was in front for it");
    assert_eq!(hidden(&app, &b_file), ["two.txt"]);
    let one = app.docs.iter().position(|d| d.path.as_deref() == Some(a.join("one.txt").as_path())).unwrap();
    assert!(app.docs[one].is_modified() && app.docs[one].text.line(0).starts_with("typed "), "the unsaved edit is there");
    app.docs[one].text.undo();
    assert_eq!(&*app.docs[one].text.line(0), "one.txt", "and so is its undo");
    // Ctrl+Alt+O goes along the bar.
    command(&mut app, &ctx, Command::ProjectNext);
    assert_eq!(app.front_project(), Some(b_file.clone()));
    command(&mut app, &ctx, Command::ProjectNext);
    assert_eq!(app.front_project(), Some(a_file.clone()));
    // The command box's Switch to project…
    command(&mut app, &ctx, Command::ProjectSwitch);
    assert!(matches!(app.dialog, Dialog::ProjectBar(_)));
    draw(&mut app, &ctx, Vec::new());
    clean(&[&a, &b]);
}

#[test]
fn all_shows_every_projects_tabs_with_a_stripe_of_its_colour() {
    let outside = std::env::temp_dir().join(format!("limoniter-bar-{}-loose.txt", std::process::id()));
    std::fs::write(&outside, "loose\n").unwrap();
    let (a, a_file) = project("all-a", &["one.txt"]);
    let (b, b_file) = project("all-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&outside), "opened with no project: loose");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(showing(&app), [outside.file_name().unwrap().to_string_lossy().into_owned(), "two.txt".to_string()], "the loose file shows with any project");
    command(&mut app, &ctx, Command::ProjectAll);
    assert!(app.project_bar.all);
    let mut names = showing(&app);
    names.sort();
    assert_eq!(names.len(), 3, "every tab shows: {names:?}");
    let place = |app: &Limoniter, name: &str| app.docs.iter().position(|d| d.path.as_deref().and_then(Path::file_name).is_some_and(|n| n == name)).unwrap();
    assert_eq!(app.tab_project_stripe(place(&app, "one.txt")), Some(app.project_colour(&a_file)));
    assert_eq!(app.tab_project_stripe(place(&app, "two.txt")), Some(app.project_colour(&b_file)));
    assert_eq!(app.tab_project_stripe(place(&app, &outside.file_name().unwrap().to_string_lossy())), None, "a loose tab has none");
    draw(&mut app, &ctx, Vec::new());
    // In All, the project of the tab in front is the one in front.
    app.active = place(&app, "one.txt");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.front_project(), Some(a_file.clone()));
    assert!(app.project_bar.all && showing(&app).len() == 3, "and nothing hides");
    // A click on a project's button shows its tabs alone again.
    app.switch_project(&b_file, true, false);
    assert!(!app.project_bar.all);
    assert_eq!(showing(&app).len(), 2);
    assert_eq!(app.tab_project_stripe(app.active), None, "no stripes outside All");
    let _ = std::fs::remove_file(&outside);
    clean(&[&a, &b]);
}

#[test]
fn a_file_outside_every_project_and_a_new_tab_belong_to_the_project_in_front_when_made() {
    let outside = std::env::temp_dir().join(format!("limoniter-bar-{}-outside.txt", std::process::id()));
    std::fs::write(&outside, "outside\n").unwrap();
    let (a, a_file) = project("whose-a", &["one.txt"]);
    let (b, b_file) = project("whose-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.open_folder(&b);
    assert!(app.open_path(&outside));
    command(&mut app, &ctx, Command::New);
    draw(&mut app, &ctx, Vec::new());
    let new_tab = app.docs[app.active].id;
    assert_eq!(app.docs[app.active].owner, Owner::Project(b_file.clone()), "a new tab is the front project's");
    let outside_doc = app.docs.iter().find(|d| d.path.as_deref() == Some(outside.as_path())).unwrap();
    assert_eq!(outside_doc.owner, Owner::Project(b_file.clone()), "so is a file in neither");
    // A file in the other project's folder is that one's, whichever is in front: opening it brings it forward.
    assert!(app.open_path(&a.join("one.txt")));
    assert_eq!(app.front_project(), Some(a_file.clone()));
    assert_eq!(showing(&app), ["one.txt"]);
    assert!(hidden(&app, &b_file).contains(&outside.file_name().unwrap().to_string_lossy().into_owned()), "the outside file went with the other project");
    app.switch_project(&b_file, true, false);
    assert!(app.docs.iter().any(|d| d.id == new_tab), "the new tab came back with its project");
    assert_eq!(app.docs[app.active].id, new_tab, "in front, as it was");
    // A file made in another project's folder by Save As moves to it.
    let saved = a.join("saved.txt");
    app.docs[app.active].path = Some(saved.clone());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.front_project(), Some(a_file.clone()), "its project came forward with it");
    assert_eq!(app.docs[app.active].owner, Owner::Project(a_file.clone()));
    let _ = std::fs::remove_file(&outside);
    clean(&[&a, &b]);
}

#[test]
fn the_explorer_git_tasks_and_go_to_file_follow_the_project_in_front() {
    let (a, a_file) = project("follow-a", &["one.txt"]);
    let (b, _) = project("follow-b", &["two.txt"]);
    let git = crate::git::program().is_some() && crate::platform::command("git").arg("init").arg("-q").arg(&b).status().is_ok_and(|s| s.success());
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.panels.project_panel.filter = "only in a".into();
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    assert_eq!(app.panels.project_panel.filter, "", "the second's Explorer is its own");
    assert_eq!(app.task_folder().as_deref(), Some(b.as_path()), "tasks run in the front project's folder");
    // Each index has its own project's files, for Go to file.
    let began = std::time::Instant::now();
    while !app.project.as_ref().unwrap().files.iter().any(|f| f.ends_with("two.txt")) {
        draw(&mut app, &ctx, Vec::new());
        assert!(began.elapsed() < Duration::from_secs(20), "the index");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.project.as_ref().unwrap().files.iter().any(|f| f.ends_with("one.txt")));
    if git {
        draw(&mut app, &ctx, Vec::new());
        assert_eq!(app.git.repo.as_deref().map(|r| std::fs::canonicalize(r).unwrap()), Some(std::fs::canonicalize(&b).unwrap()), "Git follows");
    }
    app.switch_project(&a_file, true, false);
    assert_eq!(app.panels.project_panel.filter, "only in a", "the first's Explorer is as it was left");
    assert_eq!(app.task_folder().as_deref(), Some(a.as_path()));
    let began = std::time::Instant::now();
    while !app.project.as_ref().unwrap().files.iter().any(|f| f.ends_with("one.txt")) {
        draw(&mut app, &ctx, Vec::new());
        assert!(began.elapsed() < Duration::from_secs(20), "the first's index");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.project.as_ref().unwrap().files.iter().any(|f| f.ends_with("two.txt")));
    if git && crate::git::repository_of(&a).is_none() {
        draw(&mut app, &ctx, Vec::new());
        assert_eq!(app.git.repo, None, "the first isn't in a repository");
    }
    clean(&[&a, &b]);
}

#[test]
fn closing_a_project_closes_only_the_one_in_front_and_the_other_comes_forward() {
    let (a, a_file) = project("close-a", &["one.txt"]);
    let (b, b_file) = project("close-b", &["two.txt"]);
    let (mut app, ctx) = app_with("close_project_ask=false\n");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    command(&mut app, &ctx, Command::ProjectClose);
    assert_eq!(app.open_project_count(), 1);
    assert_eq!(app.front_project(), Some(a_file.clone()), "the other came forward");
    assert_eq!(showing(&app), ["one.txt"], "with its tab; the closed one's tab went with it");
    assert_eq!(app.project_bar.order, std::slice::from_ref(&a_file));
    assert!(!app.project_bar_showing());
    // Its tabs were noted in its own file, for the next time it opens.
    let kept = Project::load(&b_file).unwrap();
    assert_eq!(kept.open_files, [b.join("two.txt")]);
    clean(&[&a, &b]);
}

#[test]
fn close_others_and_close_all_act_on_the_tabs_showing() {
    let outside = std::env::temp_dir().join(format!("limoniter-bar-{}-other.txt", std::process::id()));
    std::fs::write(&outside, "other\n").unwrap();
    let (a, a_file) = project("others-a", &["one.txt", "uno.txt"]);
    let (b, b_file) = project("others-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&outside));
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    assert!(app.open_path(&a.join("uno.txt")));
    app.active = app.docs.iter().position(|d| d.path.as_deref() == Some(a.join("one.txt").as_path())).unwrap();
    command(&mut app, &ctx, Command::CloseOthers);
    assert_eq!(showing(&app), ["one.txt"], "the loose file and the other tab of this project went");
    assert_eq!(hidden(&app, &b_file), ["two.txt"], "the hidden project's tab is untouched");
    command(&mut app, &ctx, Command::CloseAll);
    assert!(app.no_file());
    assert_eq!(hidden(&app, &b_file), ["two.txt"]);
    // Reopen closed tab brings back what this project closed.
    command(&mut app, &ctx, Command::ReopenClosed);
    assert_eq!(showing(&app), ["one.txt"]);
    app.switch_project(&b_file, true, false);
    assert_eq!(showing(&app), ["two.txt"]);
    assert!(app.closed_tabs.is_empty(), "the other project has closed nothing");
    let _ = a_file;
    let _ = std::fs::remove_file(&outside);
    clean(&[&a, &b]);
}

#[test]
fn quitting_asks_about_every_projects_tabs_and_a_cancel_puts_them_back() {
    let (a, a_file) = project("quit-a", &["one.txt"]);
    let (b, _) = project("quit-b", &["two.txt"]);
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    app.doc().text.type_text("unsaved ");
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    draw(&mut app, &ctx, Vec::new());
    app.bring_every_tab_back();
    assert!(app.docs.iter().any(|d| d.is_modified() && d.path.as_deref() == Some(a.join("one.txt").as_path())), "the hidden unsaved tab is among those asked about");
    // Cancelled at the question about it: its project is in front, showing it.
    app.active = app.docs.iter().position(|d| d.is_modified()).unwrap();
    app.quit_cancelled();
    assert_eq!(app.front_project(), Some(a_file.clone()));
    assert_eq!(showing(&app), ["one.txt"]);
    clean(&[&a, &b]);
}

#[test]
fn two_projects_come_back_after_a_restart_with_their_tabs_and_the_same_one_in_front() {
    let (a, a_file) = project("restart-a", &["one.txt", "uno.txt"]);
    let (b, b_file) = project("restart-b", &["two.txt"]);
    let (mut app, _ctx) = app_with("reopen_project=true\n");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    assert!(app.open_path(&a.join("uno.txt")));
    app.active = app.docs.iter().position(|d| d.path.as_deref() == Some(a.join("one.txt").as_path())).unwrap();
    app.open_folder(&b);
    assert!(app.open_path(&b.join("two.txt")));
    let side = app.open_projects_text();
    let settings = app.current_settings();
    assert!(settings.contains(&format!("last_project={}\n", b_file.display())), "the settings name the one in front, as before");
    assert!(!settings.lines().any(|line| line.starts_with("last_project=") && line.contains(&a_file.display().to_string())), "the list of open projects is in the side file, not the settings");
    assert!(side.contains(&format!("project={}\n", a_file.display())) && side.contains(&format!("front={}\n", b_file.display())));
    // Quitting.
    app.close_projects_behind(true);
    app.close_project();
    drop(app);
    // Starting again.
    let (mut again, ctx) = app_with(&settings);
    again.project_bar.kept = Kept::from_text(&side);
    again.reopen_last_project();
    draw(&mut again, &ctx, Vec::new());
    assert_eq!(again.open_project_count(), 2);
    assert_eq!(again.front_project(), Some(b_file.clone()));
    assert_eq!(again.project_bar.order, [a_file.clone(), b_file.clone()], "in the bar's order");
    assert_eq!(showing(&again), ["two.txt"]);
    assert_eq!(hidden(&again, &a_file), ["one.txt", "uno.txt"]);
    assert_eq!(again.project_colour(&a_file), Kept::from_text(&side).colour_of(&a_file).map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).unwrap(), "with its colour");
    again.switch_project(&a_file, true, false);
    assert_eq!(showing(&again), ["one.txt", "uno.txt"]);
    assert_eq!(front_name(&again), "one.txt", "the one that was in front");
    clean(&[&a, &b]);
}

#[test]
fn settings_and_a_last_project_from_before_the_bar_open_as_they_did() {
    let old = "close_project_ask=false\nreopen_project=true\ngit_fetch_minutes=30\n";
    let prefs = Prefs::from_settings(old);
    assert_eq!(prefs.bar.shown, BarShown::WhenTwo);
    assert!(!prefs.close_project_ask && prefs.reopen_project && prefs.git.fetch_minutes == 30);
    // What's written now is what 0.21 wrote and one line more, which an older Limoniter passes over.
    let written = prefs.to_settings();
    assert!(written.contains("project_bar=two\n"));
    assert_eq!(Prefs::from_settings(&written.replace("project_bar=two\n", "")), prefs);
    // With no side file (0.21 wrote none), or one an older Limoniter left behind, the last project opens alone.
    let (a, a_file) = project("old-a", &["one.txt"]);
    let (c, c_file) = project("old-c", &["three.txt"]);
    let settings = format!("reopen_project=true\nlast_project={}\n", a_file.display());
    let (mut app, _) = app_with(&settings);
    app.reopen_last_project();
    assert_eq!((app.front_project(), app.open_project_count()), (Some(a_file.clone()), 1));
    let (mut stale, _) = app_with(&settings);
    stale.project_bar.kept = Kept { open: vec![a_file.clone(), c_file.clone()], front: Some(c_file.clone()), all: false, colours: Vec::new() };
    stale.reopen_last_project();
    assert_eq!((stale.front_project(), stale.open_project_count()), (Some(a_file.clone()), 1));
    clean(&[&a, &c]);
}

#[cfg(unix)]
#[test]
fn a_terminal_of_a_project_behind_keeps_running_out_of_sight() {
    let (a, a_file) = project("term-a", &["one.txt"]);
    let (b, b_file) = project("term-b", &["two.txt"]);
    let (mut app, _ctx) = app_with("");
    app.open_folder(&a);
    app.new_terminal(None);
    let first = app.terminal_number;
    assert_eq!(app.terminal.as_ref().unwrap().folder, a, "opened in the front project's folder");
    app.open_folder(&b);
    assert!(app.terminal.is_none() && app.terminals_behind.is_empty(), "the first project's terminal went out of sight with it");
    let behind = app.project_bar.behind.iter_mut().find(|behind| behind.project.path == a_file).unwrap();
    assert_eq!(behind.terminals.len(), 1);
    // Still running: it answers what's typed in it.
    behind.terminals[0].1.send(b"echo behind-$((20+1))\r");
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let answered = |app: &Limoniter| app.project_bar.behind.iter().flat_map(|b| b.terminals.iter()).any(|(_, t)| t.text().lines().any(|l| l.trim() == "behind-21"));
    while !answered(&app) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(answered(&app));
    app.new_terminal(None);
    assert_eq!(app.terminal.as_ref().unwrap().folder, b);
    app.switch_project(&a_file, true, false);
    assert_eq!(app.terminal_number, first, "its own terminal is back in front");
    assert!(app.terminals_behind.is_empty(), "the other project's is with it");
    app.switch_project(&b_file, true, false);
    app.terminal = None;
    app.project_bar.behind.clear();
    clean(&[&a, &b]);
}

#[test]
fn an_agents_session_of_a_project_behind_keeps_working_and_the_bar_says_when_it_needs_you() {
    let (a, a_file) = project("agent-a", &["one.txt"]);
    let (b, _) = project("agent-b", &["two.txt"]);
    let Some(options) = crate::agent_claude::agent_claude_tests::fake_options(&a, &[]) else { return clean(&[&a, &b]) };
    let (mut app, ctx) = app_with("");
    app.agents.program = (options.program, options.prefix);
    app.open_folder(&a);
    app.agent_start(&ctx, &a, &agent_host::Choice::default(), None).unwrap();
    let number = app.agents.tabs[0].number;
    app.open_folder(&b);
    assert!(!app.agent_shown(number), "listed with its own project");
    assert!(!app.agent_front_shown(), "the second project has none of its own");
    app.panels.agents = true;
    draw(&mut app, &ctx, Vec::new());
    let run = |app: &mut Limoniter, what: &str, done: &dyn Fn(&Limoniter) -> bool| {
        let began = std::time::Instant::now();
        while !done(app) {
            app.agents_tick(&ctx);
            app.project_bar_tick();
            assert!(began.elapsed() < Duration::from_secs(20), "waited for {what}: {:?}", app.agents.tabs[0].session.items);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // It's asked something out of sight, and finishes: the bar marks its project.
    app.agents.tabs[0].session.say("hello");
    app.project_bar_tick();
    run(&mut app, "the answer", &|app| !app.agents.tabs[0].session.busy && !app.agents.tabs[0].session.items.is_empty());
    app.project_bar_tick();
    assert!(app.project_bar.unseen.contains(&number) && app.project_needs_you(&a_file), "finished out of sight");
    // A change it asks to make waits, unreviewed, until its project is in front.
    let file = a.join("one.txt");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    app.agents.tabs[0].session.say(&format!("edit {}", file.display()));
    run(&mut app, "the request", &|app| !app.agents.tabs[0].session.waiting().is_empty());
    assert!(app.review_tabs().is_empty(), "no review while its project is behind");
    assert!(app.project_needs_you(&a_file));
    app.switch_project(&a_file, true, false);
    assert!(app.agent_shown(number) && !app.project_bar.unseen.contains(&number), "seen now");
    let deferred = app.project_bar.deferred.len();
    app.agents_tick(&ctx);
    let reviews = app.review_tabs();
    assert_eq!(reviews.len(), 1, "the review opens now (kept {deferred}, waiting {:?}, last {:?})", app.agents.tabs[0].session.waiting().iter().map(|w| (&w.id, &w.title)).collect::<Vec<_>>(), app.agents.tabs[0].session.items.last());
    let review = app.docs.iter().find(|d| d.id == reviews[0]).unwrap();
    assert_eq!(review.owner, Owner::Project(a_file.clone()), "the review is the session's project's");
    app.agent_close(0);
    clean(&[&a, &b]);
}

/// With a project open, Switch to no project puts it behind (still open, its tabs kept), and a file made then
/// belongs to no project; the bar shows No project and the project, and the project comes back from it.
#[test]
fn switch_to_no_project_puts_the_project_behind_and_new_files_belong_to_none() {
    let (a, a_file) = project("none-a", &["one.txt"]);
    let (mut app, ctx) = app_with("");
    app.open_folder(&a);
    assert!(app.open_path(&a.join("one.txt")));
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.project_bar_showing(), "one project: no bar");
    command(&mut app, &ctx, Command::ProjectNone);
    assert_eq!(app.front_project(), None, "no project in front");
    assert_eq!(app.open_project_count(), 1, "the project is still open");
    assert_eq!(hidden(&app, &a_file), ["one.txt"], "its tab is kept behind");
    assert!(app.project_bar_showing(), "the bar shows No project and the project");
    // A new file now belongs to no project.
    app.new_document();
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.docs[app.active].owner, crate::project_bar::Owner::Loose);
    // The project comes back, its tab with it; the bar stays, as there's a file of no project open.
    app.switch_project(&a_file, true, false);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.front_project(), Some(a_file.clone()));
    assert!(showing(&app).contains(&"one.txt".to_string()));
    assert!(app.project_bar_showing());
    // And back to no project.
    command(&mut app, &ctx, Command::ProjectNone);
    assert_eq!(app.front_project(), None);
    clean(&[&a]);
}
