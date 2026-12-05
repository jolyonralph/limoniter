//! Comparisons to stage from, and the quick view of a change, on real repositories.

use super::*;
use crate::app::tests::app_with;

fn repository(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-gitdiff-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git::init(&dir).unwrap();
    for (key, value) in [("user.name", "Test Person"), ("user.email", "test@example.com"), ("commit.gpgsign", "false")] {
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

const EIGHT: &str = "1\n2\n3\n4\n5\n6\n7\n8\n";

/// A repository with a file whose first and last lines are changed, saved, and the file open.
fn two_changes(tag: &str) -> (Limoniter, Context, PathBuf) {
    let dir = repository(tag);
    let file = committed(&dir, "a.txt", EIGHT);
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&file));
    app.doc().text.set_content(["ONE", "2", "3", "4", "5", "6", "7", "EIGHT", ""].map(String::from).to_vec());
    assert!(app.save(app.active));
    (app, ctx, dir)
}

fn tab(app: &mut Limoniter) -> &mut FileCompare {
    match app.docs[app.active].compare.as_deref_mut() {
        Some(CompareTab::Files(files)) => files,
        _ => panic!("no file comparison is in front"),
    }
}

/// A side's lines (without the empty last line of a file ending in a new line), after working the differences out.
fn side(app: &mut Limoniter, n: usize) -> Vec<String> {
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    let mut lines: Vec<String> = pair[n].text.all_lines().iter().map(|line| line.to_string()).collect();
    files.diff.refresh([&*pair[0], &*pair[1]]);
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    app.docs[index].compare = Some(tab);
    lines
}

fn differences(app: &mut Limoniter) -> usize {
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    files.diff.refresh([&*pair[0], &*pair[1]]);
    let count = files.diff.difference_count();
    app.docs[index].compare = Some(tab);
    count
}

fn act(app: &mut Limoniter, what: Do, from: usize, to: usize) {
    let id = app.docs[app.active].id;
    app.git_diff_act(id, what.with_lines(from, to));
}

fn index_of(dir: &Path) -> String {
    String::from_utf8(git::file_at(dir, "", "a.txt").unwrap()).unwrap().replace("\r\n", "\n")
}

#[test]
fn a_changed_file_opens_as_the_next_commit_against_the_file_and_stages_the_chosen_lines() {
    let (mut app, _ctx, dir) = two_changes("stage");
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    assert_eq!(tab(&mut app).git.as_ref().map(|g| g.kind), Some(GitDiffKind::Changes));
    assert_eq!(side(&mut app, 0), ["1", "2", "3", "4", "5", "6", "7", "8"], "the next commit's version, on the left");
    assert_eq!(side(&mut app, 1)[0], "ONE", "the file itself, on the right");
    assert_eq!(differences(&mut app), 2);
    // The last line, chosen by the selection on the right: only it goes in.
    {
        let files = tab(&mut app);
        files.diff.active = 1;
    }
    act(&mut app, Do::Stage, 7, 7);
    assert_eq!(index_of(&dir), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n");
    // The comparison shows it at once: the left side has it, so one difference is left.
    assert_eq!(side(&mut app, 0)[7], "EIGHT");
    assert_eq!(differences(&mut app), 1);
    // The other change is undone, in the file, as an edit.
    act(&mut app, Do::Undo, 0, 0);
    assert_eq!(side(&mut app, 1)[0], "1");
    assert_eq!(differences(&mut app), 0);
    // The file on disk isn't touched until it's saved.
    assert!(std::fs::read_to_string(dir.join("a.txt")).unwrap().starts_with("ONE"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_staged_file_opens_as_the_last_commit_against_the_next_and_unstages_the_chosen_lines() {
    let (mut app, _ctx, dir) = two_changes("unstage");
    git::stage(&dir, &["a.txt".to_string()]).unwrap();
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Staged);
    assert_eq!(side(&mut app, 0), ["1", "2", "3", "4", "5", "6", "7", "8"], "the last commit, on the left");
    assert_eq!(side(&mut app, 1)[7], "EIGHT", "the next commit's version, on the right");
    assert_eq!(differences(&mut app), 2);
    // The first line is taken out of the next commit; the file isn't touched.
    act(&mut app, Do::Unstage, 0, 0);
    assert_eq!(index_of(&dir), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n");
    assert!(std::fs::read_to_string(dir.join("a.txt")).unwrap().starts_with("ONE"));
    assert_eq!(side(&mut app, 1)[0], "1");
    assert_eq!(differences(&mut app), 1);
    // Taking the other out leaves the next commit as the last.
    act(&mut app, Do::Unstage, 7, 7);
    assert_eq!(index_of(&dir), EIGHT);
    assert_eq!(differences(&mut app), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_selection_or_the_change_at_the_cursor_is_what_the_buttons_act_on() {
    let (mut app, _ctx, dir) = two_changes("target");
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    files.diff.refresh([&*pair[0], &*pair[1]]);
    // Cursor in the last change, on the right.
    files.diff.active = 1;
    files.diff.current = None;
    pair[1].text.move_caret(7, 0, false);
    assert_eq!(target_lines(&files.diff, [&*pair[0], &*pair[1]]), Some((7, 7)));
    // A selection of the first lines, on the right.
    pair[1].text.move_caret(0, 0, false);
    pair[1].text.move_caret(2, 0, true);
    assert_eq!(target_lines(&files.diff, [&*pair[0], &*pair[1]]), Some((0, 1)));
    // A selection on the left is taken as the changes it touches.
    files.diff.active = 0;
    pair[0].text.move_caret(7, 0, false);
    pair[0].text.move_caret(7, 1, true);
    assert_eq!(target_lines(&files.diff, [&*pair[0], &*pair[1]]), Some((7, 7)));
    app.docs[index].compare = Some(tab);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_staged_file_with_more_changes_is_in_both_lists_each_opening_its_own_comparison() {
    let (mut app, ctx, dir) = two_changes("both");
    let file = app.docs[app.active].id;
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    act(&mut app, Do::Stage, 7, 7);
    // Back to the file's tab, to read the status.
    let at = app.docs.iter().position(|doc| doc.id == file).unwrap();
    app.active = at;
    let began = std::time::Instant::now();
    app.git.refresh();
    while app.git.status.as_ref().is_none_or(|s| s.entries.is_empty()) {
        app.git_tick(&ctx);
        assert!(began.elapsed() < Duration::from_secs(20), "git never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.staged().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    assert_eq!(status.unstaged().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Staged);
    assert_eq!(differences(&mut app), 1, "the last line, as the next commit has it");
    assert_eq!(side(&mut app, 1)[7], "EIGHT");
    let staged_tab = app.active;
    app.active = at;
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    assert_ne!(app.active, staged_tab, "its own tab");
    assert_eq!(differences(&mut app), 1, "the first line, which stays behind");
    // Opening one again brings forward the tab it has.
    let changes_tab = app.active;
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Staged);
    assert_eq!(app.active, staged_tab);
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    assert_eq!(app.active, changes_tab);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn staging_from_elsewhere_shows_in_the_open_comparison() {
    let (mut app, ctx, dir) = two_changes("follow");
    app.open_git_diff(&dir, "a.txt", GitDiffKind::Changes);
    assert_eq!(differences(&mut app), 2);
    // Staged the whole file, as the panel's + does.
    std::thread::sleep(Duration::from_millis(20));
    git::stage(&dir, &["a.txt".to_string()]).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    app.follow_git_index(files, &ctx);
    app.docs[index].compare = Some(tab);
    assert_eq!(side(&mut app, 0)[0], "ONE");
    assert_eq!(differences(&mut app), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_change_has_the_arrows_that_fit_its_comparison() {
    assert_eq!(arrows(GitDiffKind::Changes, can_change(GitDiffKind::Changes, false)), [(Do::Stage, Arrow::Left), (Do::Undo, Arrow::Right)]);
    assert_eq!(arrows(GitDiffKind::Changes, can_change(GitDiffKind::Changes, true)), []);
    assert_eq!(arrows(GitDiffKind::Staged, can_change(GitDiffKind::Staged, true)), [(Do::Unstage, Arrow::Left)]);
    assert_eq!(change_lines(&(3..5)), (3, 4));
    assert_eq!(change_lines(&(4..4)), (3, 3), "lines taken out count on the line above");
}

#[test]
fn a_change_clicked_in_the_margin_opens_a_quick_view_that_stages_and_undoes_it() {
    let (mut app, ctx, dir) = two_changes("quick");
    app.git_tick(&ctx);
    // The mark on the last line was clicked.
    app.doc().text_state.git_click = Some(7);
    app.git_tick(&ctx);
    let Dialog::QuickDiff(view) = &app.dialog else { panic!("the quick view opens") };
    assert_eq!(view.hunks.len(), 2);
    assert_eq!(view.hunks[view.at].new_lines, ["EIGHT"]);
    assert_eq!(view.hunks[view.at].old_lines, ["8"]);
    // Stage: only that change goes into the next commit, and the other is still there to see.
    assert!(!app.quick_diff_act(true, false, 0));
    assert_eq!(index_of(&dir), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n");
    // Previous (wrapping round) goes to the other change, with the cursor.
    app.quick_diff_act(false, false, -1);
    let Dialog::QuickDiff(view) = &app.dialog else { panic!() };
    assert_eq!(view.hunks[view.at].new_start, 0);
    assert_eq!(app.docs[app.active].text.caret_line, 0);
    // Undo puts the first line back, as an edit; with the other change still there it isn't the last.
    app.quick_diff_act(false, true, 0);
    assert_eq!(app.docs[app.active].text.line(0).as_ref(), "1");
    assert!(app.docs[app.active].is_modified());
    let _ = std::fs::remove_dir_all(&dir);
}
