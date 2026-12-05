//! Git in the window, with real repositories.

use super::*;
use crate::app::tests::app_with;
use crate::git;

fn repository(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-githost-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git::init(&dir).unwrap();
    // Bytes as written, whatever the computer's own Git does (Git for Windows converts line endings by default).
    for (key, value) in [("user.name", "Test Person"), ("user.email", "test@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git::run(&dir, &["config", key, value]).unwrap();
    }
    dir
}

fn committed(dir: &Path, name: &str, text: &str) -> PathBuf {
    std::fs::write(dir.join(name), text).unwrap();
    git::stage(dir, &[name.to_string()]).unwrap();
    git::commit(dir, &format!("Add {name}"), false).unwrap();
    dir.join(name)
}

/// Runs the window's Git upkeep until git has finished whatever it was doing and the status is read.
fn settle(app: &mut Limoniter, ctx: &Context) {
    let began = std::time::Instant::now();
    app.git.refresh();
    loop {
        let busy = app.git_tick(ctx);
        if !busy && app.git.status.is_some() && app.git.job.is_none() {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "git never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_open_file_shows_its_changes_and_is_committed_from_the_panel() {
    let dir = repository("commit");
    let file = committed(&dir, "notes.txt", "one\ntwo\nthree\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    assert!(app.git.repo.is_some());
    assert!(app.git.status.as_ref().is_some_and(|s| s.entries.is_empty()));
    // An edit is marked in the margin at once, saved or not.
    app.doc().text.move_caret(1, 0, false);
    app.doc().text.type_text("2 ");
    app.git_tick(&ctx);
    let marks = app.docs[app.active].text.git_marks.clone().unwrap();
    assert_eq!(marks.as_slice(), [None, Some(git::Mark::Changed), None, None]);
    assert!(app.save(app.active));
    settle(&mut app, &ctx);
    assert_eq!(app.git.status.as_ref().unwrap().unstaged().count(), 1);
    // Commit all changes, with nothing staged first.
    app.git.message = "Number two".into();
    app.git_commit(&dir);
    settle(&mut app, &ctx);
    assert!(app.git.status.as_ref().unwrap().entries.is_empty(), "{:?}", app.git.said);
    assert_eq!(git::log(&dir, None, 5).unwrap()[0].subject, "Number two");
    // Once committed, the line isn't marked any more.
    app.git_tick(&ctx);
    assert!(app.docs[app.active].text.git_marks.as_ref().unwrap().iter().all(Option::is_none));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_change_is_staged_and_another_undone_at_the_cursor() {
    let dir = repository("hunks");
    let file = committed(&dir, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    // The file's lines end with a plain new line, as set_content writes them with the usual ending.
    app.doc().text.format.preset_eol = crate::codec::Eol::Lf;
    app.doc().text.set_content(["ONE", "2", "3", "4", "5", "6", "7", "EIGHT"].map(String::from).to_vec());
    assert!(app.save(app.active));
    // The cursor in the last change: just that goes in the next commit.
    app.doc().text.move_caret(7, 0, false);
    app.stage_change_at_cursor();
    assert_eq!(git::file_at(&dir, "", "a.txt").as_deref(), Some(b"1\n2\n3\n4\n5\n6\n7\nEIGHT\n".as_slice()));
    // And the first change is undone, as an edit.
    app.doc().text.move_caret(0, 0, false);
    app.undo_change_at_cursor();
    assert_eq!(app.docs[app.active].text.line(0).as_ref(), "1");
    assert_eq!(app.docs[app.active].text.line(7).as_ref(), "EIGHT");
    assert!(app.docs[app.active].is_modified());
    // Compared with the last commit, in a compare tab: the commit on the left, read-only, the file on the right.
    let file_tab = app.docs[app.active].id;
    app.compare_with_commit("HEAD");
    let Some(compare_host::CompareTab::Files(files)) = app.docs[app.active].compare.as_deref() else {
        panic!("a comparison opens");
    };
    assert_eq!(files.diff.difference_count(), 1, "the first line, put back as it was in the commit");
    assert!(matches!(files.sources[1], compare_host::Source2::Open(id) if id == file_tab));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A change in the middle of a file that ends with a new line is staged without a blank line added at the end (0.19
/// added one: the file's empty last line and the new line were both put in).
#[test]
fn a_change_in_the_middle_is_staged_without_a_blank_line_at_the_end() {
    let dir = repository("middle");
    let file = committed(&dir, "m.txt", "a\nb\nc\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    assert_eq!(app.docs[app.active].text.line_count(), 4, "a new line at the end reads as an empty last line");
    // The file's lines end with a plain new line, as set_content writes them with the usual ending.
    app.doc().text.format.preset_eol = crate::codec::Eol::Lf;
    app.doc().text.set_content(["a", "B", "c", ""].map(String::from).to_vec());
    assert!(app.save(app.active));
    app.doc().text.move_caret(1, 0, false);
    app.stage_change_at_cursor();
    assert_eq!(git::file_at(&dir, "", "m.txt").as_deref(), Some(b"a\nB\nc\n".as_slice()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Staging the selected lines: only their changes go in, line by line, and the file's other changes stay out.
#[test]
fn the_selected_lines_are_staged_and_nothing_else() {
    let dir = repository("ranges");
    let file = committed(&dir, "b.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    // One stretch changing lines 2 to 4, a line added after 6, and 8 taken out.
    // As a file read in has it, the new line at the end is an empty last line.
    // The file's lines end with a plain new line, as set_content writes them with the usual ending.
    app.doc().text.format.preset_eol = crate::codec::Eol::Lf;
    app.doc().text.set_content(["1", "TWO", "THREE", "FOUR", "5", "6", "six and a half", "7", ""].map(String::from).to_vec());
    assert!(app.save(app.active));
    let saved = std::fs::read(&file).unwrap();
    // Lines 3 and 4 selected (to the start of line 5, which is left out): only THREE and FOUR go in.
    app.doc().text.move_caret(2, 1, false);
    app.doc().text.move_caret(4, 0, true);
    app.stage_selected_lines();
    assert_eq!(git::file_at(&dir, "", "b.txt").as_deref(), Some(b"1\n2\nTHREE\nFOUR\n5\n6\n7\n8\n".as_slice()), "{}", match &app.dialog { Dialog::Message { body, .. } => body.as_str(), _ => "" });
    // The added line and the taken-out one, selected together at the end.
    app.doc().text.move_caret(6, 0, false);
    app.doc().text.move_caret(7, 1, true);
    app.stage_selected_lines();
    assert_eq!(git::file_at(&dir, "", "b.txt").as_deref(), Some(b"1\n2\nTHREE\nFOUR\n5\n6\nsix and a half\n7\n".as_slice()));
    // Selected lines with nothing left to stage say so, and stage nothing.
    app.doc().text.move_caret(2, 0, false);
    app.doc().text.move_caret(3, 2, true);
    app.stage_selected_lines();
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("None of the selected lines")));
    // The working file is untouched throughout.
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Undoing the selected lines' changes: only theirs go back to the last commit, as one edit that Undo takes back.
#[test]
fn the_selected_lines_changes_are_undone_and_nothing_else() {
    let dir = repository("undoranges");
    let file = committed(&dir, "c.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    let edited = ["1", "TWO", "THREE", "FOUR", "5", "6", "six and a half", "7", ""];
    // The file's lines end with a plain new line, as set_content writes them with the usual ending.
    app.doc().text.format.preset_eol = crate::codec::Eol::Lf;
    app.doc().text.set_content(edited.map(String::from).to_vec());
    // Lines 3 and 4 selected: they go back to 3 and 4; TWO, the added line and 8's removal stay.
    app.doc().text.move_caret(2, 1, false);
    app.doc().text.move_caret(4, 0, true);
    app.undo_selected_lines();
    let lines = |app: &Limoniter| app.docs[app.active].text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>();
    assert_eq!(lines(&app), ["1", "TWO", "3", "4", "5", "6", "six and a half", "7", ""]);
    // The added line and the removal, selected together: both put back.
    app.doc().text.move_caret(6, 0, false);
    app.doc().text.move_caret(7, 1, true);
    app.undo_selected_lines();
    assert_eq!(lines(&app), ["1", "TWO", "3", "4", "5", "6", "7", "8", ""]);
    // Nothing left to undo on those lines says so.
    app.doc().text.move_caret(2, 0, false);
    app.doc().text.move_caret(3, 1, true);
    app.undo_selected_lines();
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("None of the selected lines")));
    // Each was one edit: Undo brings the changes back, a step at a time.
    app.doc().text.undo();
    assert_eq!(lines(&app), ["1", "TWO", "3", "4", "5", "6", "six and a half", "7", ""]);
    app.doc().text.undo();
    assert_eq!(lines(&app), edited);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_wizard_starts_a_folders_history_with_a_first_commit() {
    let dir = std::env::temp_dir().join(format!("limoniter-gitwizard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("story.txt"), "Once upon a time\n").unwrap();
    std::fs::write(dir.join("story.txt.bak"), "Once\n").unwrap();
    // A name and email for this repository only, as the wizard's own step would set them for every one.
    let ignore = git::suggested_ignore(&dir);
    git::init(&dir).unwrap();
    // Bytes as written, whatever the computer's own Git does (Git for Windows converts line endings by default).
    for (key, value) in [("user.name", "Test Person"), ("user.email", "test@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git::run(&dir, &["config", key, value]).unwrap();
    }
    super::git_wizard::start_repository(&dir, &ignore).unwrap();
    let status = git::status(&dir).unwrap();
    assert!(status.born && status.entries.is_empty(), "everything is committed: {status:?}");
    let files = git::run(&dir, &["ls-files"]).unwrap();
    assert!(files.contains("story.txt") && files.contains(".gitignore") && !files.contains(".bak"), "{files}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn git_is_offered_for_a_project_folder_unless_asked_never_to() {
    let dir = std::env::temp_dir().join(format!("limoniter-gitoffer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.join(name), "x\n").unwrap();
    }
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&dir.join("a.txt")));
    app.git_tick(&ctx);
    assert_eq!(app.git.offer.as_deref().map(|p| std::fs::canonicalize(p).unwrap()), Some(std::fs::canonicalize(&dir).unwrap()));
    // Never for this folder, and it's remembered.
    let (mut app, ctx) = app_with(&format!("git_never={}\n", dir.display()));
    assert!(app.open_path(&dir.join("b.txt")));
    app.git_tick(&ctx);
    assert!(app.git.offer.is_none());
    assert!(app.git.to_settings().contains("git_never="));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_git_says_comes_with_what_to_do() {
    assert!(git_host::explain("! [rejected] main -> main (fetch first)").contains("Pull first"));
    assert!(git_host::explain("Author identity unknown\n*** Please tell me who you are.").contains("wizard"));
}

/// A stand-in for Claude Code or Codex: it prints a reply kept in a file, and nothing goes anywhere.
fn stand_in(dir: &Path, reply: &str) -> String {
    let file = dir.join("reply.txt");
    std::fs::write(&file, reply).unwrap();
    format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, file.display())
}

fn wait_for_assistant(app: &mut Limoniter) {
    let began = std::time::Instant::now();
    while app.check_assistant() {
        assert!(began.elapsed() < Duration::from_secs(20), "no answer");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_assistant_writes_a_commit_message_from_what_is_staged() {
    let dir = repository("message");
    committed(&dir, "robot.txt", "stands\n");
    std::fs::write(dir.join("robot.txt"), "walks\n").unwrap();
    git::stage(&dir, &["robot.txt".into()]).unwrap();
    let helper = dir.with_extension("helper");
    std::fs::create_dir_all(&helper).unwrap();
    let (mut app, _ctx) = app_with("");
    app.assistant.claude = stand_in(&helper, "Make the robot walk\n\nIt stood still before.\n");
    app.assist_commit_message(&dir).unwrap();
    wait_for_assistant(&mut app);
    assert_eq!(app.git.message, "Make the robot walk\n\nIt stood still before.");
    let entry = app.assist_log.entries.last().unwrap();
    assert_eq!((entry.task, entry.state), (super::assistant::Task::CommitMessage, super::assistant_log::State::Answered));
    assert!(entry.place().starts_with("the changes in"));
    for folder in [&dir, &helper] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn the_assistant_suggests_how_to_settle_a_conflict_and_it_goes_in_when_accepted() {
    let helper = std::env::temp_dir().join(format!("limoniter-conflict-helper-{}", std::process::id()));
    std::fs::create_dir_all(&helper).unwrap();
    let (mut app, _ctx) = app_with("");
    app.new_document();
    // The file's lines end with a plain new line, as set_content writes them with the usual ending.
    app.doc().text.format.preset_eol = crate::codec::Eol::Lf;
    app.doc().text.set_content(["top", "<<<<<<< HEAD", "speed = 2", "=======", "speed = 1  # slower", ">>>>>>> other", "bottom"].map(String::from).to_vec());
    app.assistant.claude = stand_in(&helper, "```python\nspeed = 2  # faster\n```\n");
    app.assist_conflict(1..6).unwrap();
    wait_for_assistant(&mut app);
    let Dialog::AssistReview(review) = std::mem::replace(&mut app.dialog, Dialog::None) else {
        panic!("it's shown first");
    };
    assert_eq!(review.range, 1..6, "the whole conflict, markers and all");
    app.accept_review(&review).unwrap();
    let lines: Vec<String> = (0..app.docs[app.active].text.line_count()).map(|i| app.docs[app.active].text.line(i).to_string()).collect();
    assert_eq!(lines, ["top", "speed = 2  # faster", "bottom"]);
    assert_eq!(app.assist_log.entries.last().map(|e| e.task), Some(super::assistant::Task::Conflict));
    let _ = std::fs::remove_dir_all(&helper);
}

/// A file of mixed CRLF and LF lines: staging some lines, and undoing some, leave every other line's ending as it was.
#[test]
fn staging_and_undoing_selected_lines_keep_each_lines_ending() {
    let dir = repository("endings");
    let original = b"1\r\n2\n3\r\n4\n5\r\n6\n";
    std::fs::write(dir.join("m.txt"), original).unwrap();
    git::stage(&dir, &["m.txt".to_string()]).unwrap();
    git::commit(&dir, "Mixed", false).unwrap();
    let file = dir.join("m.txt");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    settle(&mut app, &ctx);
    app.doc().text.move_caret(1, 0, false);
    app.doc().text.type_text("X");
    app.doc().text.move_caret(4, 0, false);
    app.doc().text.type_text("Y");
    assert!(app.save(app.active));
    assert_eq!(std::fs::read(&file).unwrap(), b"1\r\nX2\n3\r\n4\nY5\r\n6\n");
    // Only line 2 is chosen: only that change is staged, and every line has the ending it had.
    app.doc().text.move_caret(1, 0, false);
    app.doc().text.move_caret(1, 2, true);
    app.stage_selected_lines();
    assert_eq!(git::file_at(&dir, "", "m.txt").as_deref(), Some(b"1\r\nX2\n3\r\n4\n5\r\n6\n".as_slice()));
    // Undoing line 2's change puts back its ending and leaves line 5's change, with its ending, alone.
    app.doc().text.move_caret(1, 0, false);
    app.doc().text.move_caret(1, 2, true);
    app.undo_selected_lines();
    assert!(app.save(app.active));
    assert_eq!(std::fs::read(&file).unwrap(), b"1\r\n2\n3\r\n4\nY5\r\n6\n");
    // Undoing the change at the cursor, too.
    app.doc().text.move_caret(4, 0, false);
    app.undo_change_at_cursor();
    assert!(app.save(app.active));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    let _ = std::fs::remove_dir_all(&dir);
}
