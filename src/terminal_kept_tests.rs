//! Terminals a project keeps and opens again, and closing a project with its tabs.

use super::tests::{app_with, command, draw};
use super::*;
use crate::terminal_kept::Kept;

fn folder_project(app: &mut Limoniter, tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("limoniter-termproj-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("web")).unwrap();
    std::fs::create_dir_all(root.join("api")).unwrap();
    app.open_folder(&root);
    assert_eq!(app.project.as_ref().and_then(|p| p.root.clone()), Some(root.clone()));
    root
}

fn clean_up(app: &mut Limoniter, root: &Path) {
    let kept = app.project.as_ref().map(|p| p.path.clone());
    app.terminal = None;
    app.terminals_behind.clear();
    app.close_project();
    let _ = std::fs::remove_dir_all(root);
    if let Some(kept) = kept {
        let _ = std::fs::remove_file(kept);
    }
}

fn kept_in(folder: &str, name: &str) -> Kept {
    Kept { name: name.into(), folder: folder.into(), ..Kept::new() }
}

/// The screen of the terminal in front, once it shows `wanted` as a line of its own (or after a while).
#[cfg(unix)]
fn wait_for_line(app: &Limoniter, wanted: &str) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < until {
        if app.terminal.as_ref().is_some_and(|t| t.text().lines().any(|l| l.trim() == wanted)) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    false
}

#[test]
fn the_terminals_list_goes_into_the_folders_project_json_and_comes_back() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "json");
    let file = crate::project_prefs::file_in(&root);
    assert!(!file.exists(), "nothing kept, nothing written");
    app.new_terminal(Some(root.join("web")));
    let number = app.terminal_number;
    app.keep_terminal(number);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"terminals\"") && text.contains("\"folder\": \"web\""), "{text}");
    assert!(!text.contains(&root.display().to_string()), "folders inside the project are written relative: {text}");
    let loaded = Project::load(&app.project.as_ref().unwrap().path).unwrap();
    assert_eq!(loaded.terminals.len(), 1);
    assert_eq!(loaded.terminals[0].folder, "web");
    // Settings written beside it are still read, and the terminals don't disturb them.
    assert!(loaded.prefs.is_empty());
    // Stop keeping it and the file goes, as one with nothing in it does.
    app.stop_keeping_terminal(number);
    assert!(!file.exists());
    clean_up(&mut app, &root);
}

#[test]
fn a_project_with_two_kept_terminals_opens_both_in_their_folders_with_their_names() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "two");
    let project = app.project.as_mut().unwrap();
    project.terminals = vec![kept_in("web", "dev server"), kept_in("api", "")];
    app.save_project();
    app.close_project();
    assert!(app.project.is_none());
    app.open_folder(&root);
    assert!(app.terminal.is_some() && app.terminals_behind.len() == 1, "both opened");
    let mut found: Vec<(String, PathBuf, bool)> = app.terminal.iter().map(|t| &**t).chain(app.terminals_behind.iter().map(|(_, t)| &**t)).map(|t| (t.title(), t.folder.clone(), t.extras.kept.is_some())).collect();
    found.sort();
    assert_eq!(found, [("api".to_string(), root.join("api"), true), ("dev server".to_string(), root.join("web"), true)]);
    assert_eq!(app.terminal.as_ref().unwrap().folder, root.join("api"), "the last in the list is in front, in the order kept");
    // Opened a second time, they aren't opened twice.
    app.reopen_kept_terminals();
    assert_eq!(app.terminals_behind.len(), 1);
    clean_up(&mut app, &root);
}

#[cfg(unix)]
#[test]
fn a_start_command_is_run_or_only_typed_and_environment_reaches_it() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "start");
    let mut run = kept_in("web", "runs");
    run.start = "echo kept-ran-$((40+2))".into();
    run.run = true;
    run.env = vec![("KEPT_X".into(), "from-env".into())];
    let mut typed = kept_in("api", "typed");
    typed.start = "echo kept-typed-$((50+2))".into();
    typed.run = false;
    let mut env_only = kept_in("api", "env");
    env_only.start = "echo $KEPT_X-end".into();
    env_only.run = true;
    env_only.env = vec![("KEPT_X".into(), "from-env".into())];
    app.project.as_mut().unwrap().terminals = vec![run, typed, env_only];
    app.reopen_kept_terminals();
    // In front is the last: its environment variable is in the output of its own command.
    assert!(wait_for_line(&app, "from-env-end"), "{}", app.terminal.as_ref().unwrap().text());
    app.switch_terminal(2);
    assert!(app.terminal.as_ref().unwrap().extras.name.as_deref() == Some("typed"));
    // The typed one is waiting at the prompt: its command is there, and its answer isn't.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.terminal.as_ref().unwrap().text().contains("echo kept-typed-$((50+2))") && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    let screen = app.terminal.as_ref().unwrap().text();
    assert!(screen.contains("echo kept-typed-$((50+2))"), "{screen}");
    assert!(!screen.lines().any(|l| l.trim() == "kept-typed-52"), "not run: {screen}");
    // Enter runs it.
    app.terminal.as_mut().unwrap().send(b"\r");
    assert!(wait_for_line(&app, "kept-typed-52"));
    app.switch_terminal(1);
    assert!(wait_for_line(&app, "kept-ran-42"));
    clean_up(&mut app, &root);
}

#[test]
fn a_shell_this_computer_hasnt_opens_the_usual_one_and_says_so() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "wsl");
    let mut wsl = kept_in("web", "linux");
    wsl.shell = "wsl:No-Such-Distribution".into();
    app.project.as_mut().unwrap().terminals = vec![wsl];
    app.reopen_kept_terminals();
    let terminal = app.terminal.as_ref().expect("it still opened");
    assert_eq!(terminal.shell, crate::terminal::Shell::Usual);
    assert_eq!(terminal.folder, root.join("web"));
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("No-Such-Distribution") && body.contains("usual shell")), "it says so");
    // The entry itself is left as it was, for a computer that has it.
    assert_eq!(app.project.as_ref().unwrap().terminals[0].shell, "wsl:No-Such-Distribution");
    clean_up(&mut app, &root);
}

#[test]
fn a_folder_that_has_gone_opens_in_the_projects_folder() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "gone");
    app.project.as_mut().unwrap().terminals = vec![kept_in("removed", "x")];
    app.reopen_kept_terminals();
    assert_eq!(app.terminal.as_ref().unwrap().folder, root);
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("isn't there")));
    clean_up(&mut app, &root);
}

#[test]
fn new_terminals_are_kept_only_when_settings_say_so() {
    let (mut off, _ctx) = app_with("");
    let root = folder_project(&mut off, "off");
    off.new_terminal(None);
    assert!(off.project.as_ref().unwrap().terminals.is_empty());
    assert!(off.terminal.as_ref().unwrap().extras.kept.is_none());
    clean_up(&mut off, &root);
    let (mut on, _ctx) = app_with("keep_new_terminals=true\n");
    let root = folder_project(&mut on, "on");
    on.new_terminal(Some(root.join("api")));
    assert_eq!(on.project.as_ref().unwrap().terminals.len(), 1);
    assert_eq!(on.project.as_ref().unwrap().terminals[0].folder, "api");
    assert!(on.terminal.as_ref().unwrap().extras.kept.is_some());
    // A terminal restarted is still the same one, not a second.
    let _ = on.terminal_menu_info(on.terminal_number);
    clean_up(&mut on, &root);
    // With no project, nothing is kept, and the menu says why it can't be.
    let (mut none, _ctx) = app_with("keep_new_terminals=true\n");
    none.new_terminal(None);
    assert!(!none.terminal_menu_info(none.terminal_number).has_project);
}

#[test]
fn closing_a_kept_terminal_asks_whether_to_stop_keeping_it() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "stop");
    app.new_terminal(Some(root.join("web")));
    app.keep_terminal(app.terminal_number);
    app.new_terminal(Some(root.join("api")));
    app.keep_terminal(app.terminal_number);
    assert_eq!(app.project.as_ref().unwrap().terminals.len(), 2);
    // Close the one in front: asked. Keep it: it closes and stays in the project.
    app.request_close_terminal();
    assert!(matches!(app.dialog, Dialog::StopKeeping(_)));
    draw(&mut app, &ctx, Vec::new());
    let Dialog::StopKeeping(number) = app.dialog else { panic!("still asking") };
    app.dialog = Dialog::None;
    app.answered_closing_kept(number, false);
    assert_eq!(app.project.as_ref().unwrap().terminals.len(), 2);
    assert_eq!(app.terminals_behind.len(), 0);
    // The other: Stop keeping it.
    app.request_close_terminal();
    let Dialog::StopKeeping(number) = app.dialog else { panic!("asked again") };
    app.dialog = Dialog::None;
    app.answered_closing_kept(number, true);
    assert_eq!(app.project.as_ref().unwrap().terminals.len(), 1);
    assert_eq!(app.project.as_ref().unwrap().terminals[0].folder, "api");
    assert!(app.terminal.is_none());
    // One that isn't kept closes without a question.
    app.new_terminal(None);
    app.request_close_terminal();
    assert!(matches!(app.dialog, Dialog::None) && app.terminal.is_none());
    clean_up(&mut app, &root);
}

#[test]
fn the_terminal_settings_name_it_and_give_it_a_start_command_kept_with_the_project() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "settings");
    app.new_terminal(Some(root.join("web")));
    let number = app.terminal_number;
    app.keep_terminal(number);
    app.open_terminal_settings(number);
    draw(&mut app, &ctx, Vec::new());
    let Dialog::TerminalSettings(mut state) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("the box opened") };
    assert!(state.kept);
    state.name = "  watcher ".into();
    state.start = "cargo watch -x test".into();
    state.run = true;
    state.env = "RUST_LOG=debug\nnot an assignment\n".into();
    app.apply_terminal_settings(*state);
    assert_eq!(app.terminal.as_ref().unwrap().title(), "watcher");
    let entry = &app.project.as_ref().unwrap().terminals[0];
    assert_eq!((entry.name.as_str(), entry.start.as_str(), entry.run, entry.env.clone()), ("watcher", "cargo watch -x test", true, vec![("RUST_LOG".to_string(), "debug".to_string())]));
    let loaded = Project::load(&app.project.as_ref().unwrap().path).unwrap();
    assert_eq!(loaded.terminals[0].start, "cargo watch -x test");
    clean_up(&mut app, &root);
}

#[test]
fn project_settings_list_the_terminals_to_rename_reorder_and_remove() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "list");
    app.new_terminal(Some(root.join("web")));
    app.keep_terminal(app.terminal_number);
    app.new_terminal(Some(root.join("api")));
    app.keep_terminal(app.terminal_number);
    app.open_project_settings();
    let Dialog::ProjectSettings(draft) = &mut app.dialog else { panic!("open") };
    draft.tab = project_settings_host::TABS.len() - 1;
    draw(&mut app, &ctx, Vec::new());
    let Dialog::ProjectSettings(mut draft) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("open") };
    assert_eq!(draft.terminals.len(), 2);
    draft.terminals.swap(0, 1);
    draft.terminals[0].name = "backend".into();
    draft.terminals[0].start = "make run".into();
    let removed = draft.terminals.remove(1).uid;
    app.apply_project_settings(*draft);
    let list = &app.project.as_ref().unwrap().terminals;
    assert_eq!((list.len(), list[0].name.as_str(), list[0].folder.as_str()), (1, "backend", "api"));
    // The running terminals follow: the renamed one has its name, the removed one is no longer kept.
    let running: Vec<(String, bool)> = app.terminal.iter().map(|t| (t.title(), t.extras.kept.is_some())).chain(app.terminals_behind.iter().map(|(_, t)| (t.title(), t.extras.kept.is_some()))).collect();
    assert!(running.contains(&("backend".to_string(), true)), "{running:?}");
    assert!(running.contains(&("web".to_string(), false)), "{running:?} (removed {removed})");
    clean_up(&mut app, &root);
}

#[test]
fn the_settings_for_closing_projects_are_kept() {
    let (app, _ctx) = app_with("close_project_ask=false\nclose_project_tabs=false\nreopen_project_tabs=false\nkeep_new_terminals=true\n");
    assert!((app.prefs.close_project_ask, app.prefs.close_project_tabs, app.prefs.reopen_project_tabs, app.prefs.keep_new_terminals) == (false, false, false, true));
    let text = app.current_settings();
    assert!(text.contains("close_project_ask=false\n") && text.contains("keep_new_terminals=true\n"));
    let (default, _) = app_with("");
    assert!((default.prefs.close_project_ask, default.prefs.close_project_tabs, default.prefs.reopen_project_tabs, default.prefs.keep_new_terminals) == (true, true, true, false), "ask, close and reopen on; keeping new terminals off");
}

fn write(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
    path
}

#[test]
fn closing_a_project_asks_about_its_tabs_and_only_its_own_close() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "close");
    let outside = std::env::temp_dir().join(format!("limoniter-termproj-{}-outside.txt", std::process::id()));
    std::fs::write(&outside, "elsewhere\n").unwrap();
    let (a, b) = (write(&root, "a.txt"), write(&root, "b.txt"));
    for path in [&a, &b, &outside] {
        assert!(app.open_path(path));
    }
    app.new_terminal(Some(root.join("web")));
    // Two files in the project, and a terminal in it; the third file isn't the project's.
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(ask) = &app.dialog else { panic!("it asked") };
    assert_eq!((ask.count, ask.close_tabs, ask.reopen, ask.dont_ask), (3, true, true, false));
    draw(&mut app, &ctx, Vec::new());
    // Cancel: nothing changes.
    app.close_dialog();
    assert!(app.project.is_some() && app.terminal.is_some());
    assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(a.as_path())));
    // Close it with both ticks.
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(ask) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("it asked again") };
    app.answered_close_project(*ask);
    assert!(app.project.is_none());
    assert!(app.terminal.is_none(), "its terminal went");
    let open: Vec<Option<PathBuf>> = app.docs.iter().map(|d| d.path.clone()).collect();
    assert_eq!(open, [Some(outside.clone())], "only the project's own tabs closed");
    let _ = std::fs::remove_file(&outside);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_project_s_tabs_come_back_as_they_were_left_when_asked_to() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "reopen");
    let (a, b, c) = (write(&root, "a.txt"), write(&root, "b.txt"), write(&root, "c.txt"));
    for path in [&a, &b, &c] {
        assert!(app.open_path(path));
    }
    // b has the cursor on its third line, second character; a is in front.
    let at = app.docs.iter().position(|d| d.path.as_deref() == Some(b.as_path())).unwrap();
    app.docs[at].text.move_caret_to_char(2, 1);
    app.active = app.docs.iter().position(|d| d.path.as_deref() == Some(a.as_path())).unwrap();
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(ask) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("it asked") };
    app.answered_close_project(*ask);
    assert!(app.project.is_none() && app.docs.iter().all(|d| d.path.is_none()), "every tab went");
    let kept = app.recent_projects[0].clone();
    // It's in the person's own file, not the folder's (which goes into Git).
    let personal = std::fs::read_to_string(&kept).unwrap();
    assert!(personal.contains("open_tabs") && personal.contains("front_file"), "{personal}");
    assert!(!crate::project_prefs::file_in(&root).exists());
    app.open_folder(&root);
    let paths: Vec<Option<PathBuf>> = app.docs.iter().map(|d| d.path.clone()).collect();
    assert_eq!(paths, [Some(a.clone()), Some(b.clone()), Some(c.clone())].map(|p| p.map(|p| std::path::absolute(p).unwrap())), "in the order they were open");
    let doc = &app.docs[app.active];
    assert_eq!(doc.path.as_deref(), Some(a.as_path()), "the one in front is in front");
    let doc = app.docs.iter().find(|d| d.path.as_deref() == Some(b.as_path())).unwrap();
    assert_eq!(doc.text.caret_char_position(), (2, 1), "and the cursor is where it was");
    // Closed again with the Reopen tick off: nothing comes back.
    app.docs[0].text.move_caret_to_char(1, 1);
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(mut ask) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("it asked") };
    ask.reopen = false;
    ask.dont_ask = true;
    app.answered_close_project(*ask);
    assert!(!app.prefs.close_project_ask && !app.prefs.reopen_project_tabs && app.docs.iter().all(|d| d.path.is_none()));
    app.open_folder(&root);
    assert!(app.docs.iter().all(|d| d.path.is_none()), "nothing reopened");
    // And with asking off, closing does what was chosen last, with no question.
    assert!(app.open_path(&a));
    command(&mut app, &ctx, Command::ProjectClose);
    assert!(matches!(app.dialog, Dialog::None) && app.project.is_none());
    assert!(app.docs.iter().all(|d| d.path.is_none()), "its tab was closed as chosen");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn opening_another_project_keeps_the_first_open_behind_it_without_asking() {
    let (mut app, ctx) = app_with("");
    let first = folder_project(&mut app, "first");
    let a = write(&first, "a.txt");
    assert!(app.open_path(&a));
    let second = std::env::temp_dir().join(format!("limoniter-termproj-{}-second", std::process::id()));
    let _ = std::fs::remove_dir_all(&second);
    std::fs::create_dir_all(&second).unwrap();
    app.open_folder(&second);
    assert!(matches!(app.dialog, Dialog::None), "nothing is asked");
    assert_eq!(app.project.as_ref().unwrap().root.as_deref(), Some(second.as_path()), "the second is in front");
    assert_eq!(app.open_project_count(), 2, "and the first is still open");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.docs.iter().all(|d| d.path.is_none()), "the first one's tab is out of sight");
    // Closing the second brings the first back, with its tab.
    command(&mut app, &ctx, Command::ProjectClose);
    assert!(matches!(app.dialog, Dialog::None), "the second has no tabs to ask about");
    assert_eq!(app.project.as_ref().unwrap().root.as_deref(), Some(first.as_path()));
    assert_eq!(app.docs[app.active].path.as_deref(), Some(a.as_path()));
    let kept: Vec<PathBuf> = app.recent_projects.clone();
    app.close_project();
    for path in kept {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
}

#[test]
fn renaming_from_the_menu_keeps_the_terminal_with_the_project_and_it_opens_again_named() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "rename");
    app.new_terminal(Some(root.join("web")));
    let number = app.terminal_number;
    assert!(app.terminal_menu_info(number).has_project && !app.terminal_menu_info(number).kept);
    app.terminal_choice(terminal_kept_host::Choice::Rename(number));
    assert_eq!(app.terminal_renaming.as_ref().map(|r| r.text.as_str()), Some("web"), "the edit starts from the name shown");
    draw(&mut app, &ctx, Vec::new());
    app.terminal_renaming = None;
    app.rename_terminal(number, "  server ");
    assert_eq!(app.terminal.as_ref().unwrap().title(), "server");
    assert!(app.terminal_menu_info(number).kept, "renaming keeps it with the project");
    let loaded = Project::load(&app.project.as_ref().unwrap().path).unwrap();
    assert_eq!((loaded.terminals.len(), loaded.terminals[0].name.as_str(), loaded.terminals[0].folder.as_str()), (1, "server", "web"));
    // Renamed again, the same entry takes the name rather than a second being made.
    app.rename_terminal(number, "api server");
    let loaded = Project::load(&app.project.as_ref().unwrap().path).unwrap();
    assert_eq!((loaded.terminals.len(), loaded.terminals[0].name.as_str()), (1, "api server"));
    // Opened again with the project, it has its name.
    app.terminal = None;
    app.terminals_behind.clear();
    app.reopen_kept_terminals();
    assert_eq!(app.terminal.as_ref().unwrap().title(), "api server");
    // An empty name goes back to the folder's.
    let number = app.terminal_number;
    app.rename_terminal(number, "  ");
    assert_eq!(app.terminal.as_ref().unwrap().title(), "web");
    assert_eq!(Project::load(&app.project.as_ref().unwrap().path).unwrap().terminals[0].name, "");
    clean_up(&mut app, &root);
}

#[test]
fn renaming_on_the_tab_enter_keeps_escape_leaves_and_clicking_away_keeps() {
    let (mut app, ctx) = app_with("");
    app.new_terminal(Some(std::env::temp_dir()));
    let number = app.terminal_number;
    let before = app.terminal.as_ref().unwrap().title();
    app.start_renaming_terminal(number);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.terminal_renaming.as_ref().is_some_and(|r| !r.first), "the box was drawn and took the keyboard");
    // Escape leaves the name as it was, however much was typed.
    app.terminal_renaming.as_mut().unwrap().text = "typed".into();
    draw(&mut app, &ctx, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    assert!(app.terminal_renaming.is_none());
    assert_eq!(app.terminal.as_ref().unwrap().title(), before);
    // Enter keeps it; with no project the name lasts as long as the terminal.
    app.start_renaming_terminal(number);
    draw(&mut app, &ctx, Vec::new());
    app.terminal_renaming.as_mut().unwrap().text = "build".into();
    draw(&mut app, &ctx, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    assert!(app.terminal_renaming.is_none());
    assert_eq!(app.terminal.as_ref().unwrap().title(), "build");
    assert!(app.project.is_none() && !app.terminal_menu_info(number).kept);
    // Leaving the box (focus taken away) keeps what was typed.
    app.start_renaming_terminal(number);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    app.terminal_renaming.as_mut().unwrap().text = "tests".into();
    let focused = ctx.memory(|m| m.focused()).expect("the name box has the keyboard");
    ctx.memory_mut(|m| m.surrender_focus(focused));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.terminal.as_ref().unwrap().title(), "tests");
    // An empty name goes back to the usual one.
    app.rename_terminal(number, "");
    assert_eq!(app.terminal.as_ref().unwrap().title(), before);
    app.terminal = None;
}

#[test]
fn the_terminal_settings_warn_that_the_environment_goes_into_the_projects_file() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "envnote");
    app.new_terminal(Some(root.clone()));
    let number = app.terminal_number;
    app.open_terminal_settings(number);
    let Dialog::TerminalSettings(state) = &app.dialog else { panic!("the box opened") };
    assert!(!state.in_file, "not kept, so nothing is in the file");
    app.close_dialog();
    app.keep_terminal(number);
    app.open_terminal_settings(number);
    draw(&mut app, &ctx, Vec::new());
    let Dialog::TerminalSettings(state) = &app.dialog else { panic!("the box opened") };
    assert!(state.in_file);
    app.close_dialog();
    clean_up(&mut app, &root);
}

/// Every terminal running, as (its title, its folder, whether the project keeps it), sorted.
fn terminals_now(app: &Limoniter) -> Vec<(String, PathBuf, bool)> {
    let mut found: Vec<(String, PathBuf, bool)> = app.terminal.iter().map(|t| &**t).chain(app.terminals_behind.iter().map(|(_, t)| &**t)).map(|t| (t.title(), t.folder.clone(), t.extras.kept.is_some())).collect();
    found.sort();
    found
}

#[test]
fn terminals_left_open_in_a_project_come_back_with_it_without_running_anything() {
    let (mut app, ctx) = app_with("");
    let root = folder_project(&mut app, "left");
    // A kept terminal in web, a plain shell beside it, and two plain shells in the project's folder.
    let mut server = kept_in("web", "dev server");
    server.start = "echo started".into();
    server.run = true;
    app.project.as_mut().unwrap().terminals = vec![server];
    app.reopen_kept_terminals();
    // (Not renamed: in a project, renaming a terminal keeps it.)
    app.new_terminal(Some(root.join("web")));
    app.new_terminal(Some(root.clone()));
    app.new_terminal(Some(root.clone()));
    let before = terminals_now(&app);
    assert_eq!(before.len(), 4);
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(ask) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("it asked") };
    assert!(ask.close_tabs && ask.reopen);
    app.answered_close_project(*ask);
    assert!(app.project.is_none() && app.terminal.is_none() && app.terminals_behind.is_empty(), "its terminals closed with it");
    // The three it doesn't keep are noted in the person's own file, not the folder's, and with no start command.
    let personal = std::fs::read_to_string(&app.recent_projects[0]).unwrap();
    let value: serde_json::Value = serde_json::from_str(&personal).unwrap();
    let left = crate::terminal_kept::list_from_json(value.get("open_terminals"));
    assert_eq!(left.len(), 3, "{personal}");
    assert!(left.iter().all(|k| k.start.is_empty() && !k.run));
    let mut folders: Vec<&str> = left.iter().map(|k| k.folder.as_str()).collect();
    folders.sort_unstable();
    assert_eq!(folders, ["", "", "web"], "each in its folder, relative to the project's");
    let shared = std::fs::read_to_string(crate::project_prefs::file_in(&root)).unwrap();
    assert!(!shared.contains("open_terminals") && shared.contains("dev server"), "{shared}");
    // Opened again: all four come back as they were, the kept one still kept and the others not taken for it.
    app.open_folder(&root);
    assert_eq!(terminals_now(&app), before);
    // Opened a second time while they're running, none is opened twice.
    app.reopen_kept_terminals();
    assert_eq!(terminals_now(&app).len(), 4);
    // Closed with the Reopen tick off, only the kept one comes back.
    command(&mut app, &ctx, Command::ProjectClose);
    let Dialog::CloseProject(mut ask) = std::mem::replace(&mut app.dialog, Dialog::None) else { panic!("it asked") };
    ask.reopen = false;
    app.answered_close_project(*ask);
    app.open_folder(&root);
    assert_eq!(terminals_now(&app), [("dev server".to_string(), root.join("web"), true)]);
    clean_up(&mut app, &root);
}

#[test]
fn close_on_a_tab_s_menu_closes_that_terminal_and_asks_first_about_a_kept_one() {
    let (mut app, _ctx) = app_with("");
    let root = folder_project(&mut app, "closemenu");
    app.new_terminal(Some(root.join("web")));
    let web = app.terminal_number;
    app.keep_terminal(web);
    app.new_terminal(Some(root.join("api")));
    let api = app.terminal_number;
    app.new_terminal(Some(root.clone()));
    let front = app.terminal_number;
    let said = match &app.dialog {
        Dialog::Message { body, .. } => body.clone(),
        _ => String::new(),
    };
    assert!(web != api && api != front, "a terminal didn't start: {said}");
    // A plain one behind closes at once; the one in front stays in front.
    app.terminal_choice(crate::app::terminal_kept_host::Choice::Close(api));
    assert!(app.terminal_numbered(api).is_none() && app.terminal_number == front);
    // A kept one asks first, and closes once that's answered.
    app.terminal_choice(crate::app::terminal_kept_host::Choice::Close(web));
    assert!(matches!(app.dialog, Dialog::StopKeeping(n) if n == web));
    app.dialog = Dialog::None;
    app.answered_closing_kept(web, false);
    assert!(app.terminal_numbered(web).is_none());
    assert_eq!(app.project.as_ref().unwrap().terminals.len(), 1, "still kept: only closed");
    clean_up(&mut app, &root);
}
