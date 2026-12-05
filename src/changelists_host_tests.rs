//! Changelists, with real repositories: committing one list leaves the other's lines alone, a stretch moves, a list
//! is put aside and brought back, and a list's stretch is followed as the file is edited above it.

use super::*;
use crate::app::tests::app_with;
use crate::changelists::ChangeLists;
use crate::git;
use crate::git_lines::Lines;
use super::changelists_host::ListAct;

fn repository(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-lists-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git::init(&dir).unwrap();
    for (key, value) in [("user.name", "Test Person"), ("user.email", "test@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git::run(&dir, &["config", key, value]).unwrap();
    }
    dir
}

fn commit_file(dir: &Path, name: &str, bytes: &[u8]) {
    std::fs::write(dir.join(name), bytes).unwrap();
    git::stage(dir, &[name.to_string()]).unwrap();
    git::commit(dir, &format!("Add {name}"), false).unwrap();
}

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

const ORIGINAL: &[u8] = b"<?php\r\none\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nten\r\n";
const EDITED: &[u8] = b"<?php\r\none\r\nTWO\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nTEN\r\n";

/// A repository with `site.php` committed, then edited in two places (lines 3 and 11), opened in a window; the
/// edit at line 11 is moved to a new list "Fix".
fn two_lists(name: &str) -> (PathBuf, Limoniter, Context, usize) {
    let dir = repository(name);
    commit_file(&dir, "site.php", ORIGINAL);
    commit_file(&dir, "other.txt", b"x\ny\n");
    std::fs::write(dir.join("site.php"), EDITED).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&dir.join("site.php")));
    settle(&mut app, &ctx);
    app.git.lists.lists.add("Fix").unwrap();
    let fix = app.git.lists.lists.position("Fix").unwrap();
    // Both changes start in the default list; the one at line 11 moves.
    let hunks = git::hunks(&Lines::from_bytes(ORIGINAL).text, &Lines::from_bytes(EDITED).text);
    assert_eq!(hunks.len(), 2);
    app.list_act(ListAct::MoveStretch("site.php".into(), hunks[1].clone(), fix));
    (dir, app, ctx, fix)
}

#[test]
fn committing_one_list_leaves_the_others_lines_unstaged_and_unchanged_with_crlf_kept() {
    let (dir, mut app, ctx, fix) = two_lists("commit");
    // Something staged before, in another file, and the list's file shown in both lists.
    std::fs::write(dir.join("other.txt"), b"x\nY\n").unwrap();
    git::stage(&dir, &["other.txt".to_string()]).unwrap();
    settle(&mut app, &ctx);
    assert_eq!(app.git.lists.view[0].iter().filter(|f| f.path == "site.php").count(), 1);
    assert_eq!(app.git.lists.view[fix].iter().map(|f| (f.path.as_str(), f.stretches.len())).collect::<Vec<_>>(), [("site.php", 1)]);
    app.git.lists.lists.lists[fix].message = "Ten in capitals".into();
    app.list_act(ListAct::Commit(fix));
    settle(&mut app, &ctx);
    assert!(app.git.said.as_ref().is_some_and(|s| !s.1), "{:?}", app.git.said);
    // The commit has only the line-11 change, every line with its own ending.
    let expected: &[u8] = b"<?php\r\none\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nTEN\r\n";
    assert_eq!(git::file_at(&dir, "HEAD", "site.php").as_deref(), Some(expected));
    assert_eq!(git::log(&dir, None, 1).unwrap()[0].subject, "Ten in capitals");
    // The file is as it was, the other change still unstaged, and what was staged before is staged again.
    assert_eq!(std::fs::read(dir.join("site.php")).unwrap(), EDITED);
    let status = app.git.status.clone().unwrap();
    assert_eq!(status.of("site.php").map(|e| (e.staged, e.unstaged)), Some((None, Some(git::Change::Modified))));
    assert_eq!(status.of("other.txt").map(|e| (e.staged, e.unstaged)), Some((Some(git::Change::Modified), None)));
    assert_eq!(git::file_at(&dir, "", "other.txt").as_deref(), Some(b"x\nY\n".as_slice()));
    // What's left is the default list's.
    assert_eq!(app.git.lists.lists.file_owner("site.php"), Some(0));
    assert!(app.git.lists.lists.lists[fix].message.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_whole_file_moves_between_lists_and_a_list_without_a_message_is_not_committed() {
    let (dir, mut app, ctx, fix) = two_lists("move");
    app.list_act(ListAct::MoveFile("site.php".into(), fix));
    settle(&mut app, &ctx);
    assert_eq!(app.git.lists.lists.file_owner("site.php"), Some(fix));
    assert!(!app.git.lists.lists.has_stretches("site.php"));
    app.list_act(ListAct::Commit(fix));
    assert!(app.git.said.as_ref().is_some_and(|s| s.1));
    app.git.lists.lists.lists[fix].message = "Both".into();
    app.list_act(ListAct::Commit(fix));
    settle(&mut app, &ctx);
    assert_eq!(git::file_at(&dir, "HEAD", "site.php").as_deref(), Some(EDITED));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_list_is_put_aside_and_brought_back_with_the_other_lists_changes_untouched() {
    let (dir, mut app, ctx, fix) = two_lists("aside");
    std::fs::write(dir.join("new.txt"), b"brand new\r\n").unwrap();
    settle(&mut app, &ctx);
    app.list_act(ListAct::MoveFile("new.txt".into(), fix));
    app.list_act(ListAct::Aside(fix));
    settle(&mut app, &ctx);
    // Only the default list's change (line 3) is left in the file; the new file is gone.
    let without: &[u8] = b"<?php\r\none\r\nTWO\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nten\r\n";
    assert_eq!(std::fs::read(dir.join("site.php")).unwrap(), without);
    assert!(!dir.join("new.txt").exists());
    assert!(app.git.lists.lists.lists[fix].aside.is_some());
    assert_eq!(app.git.lists.view[fix].len(), 0);
    // The person goes on editing the same file meanwhile: the bring-back is merged in.
    let mut moved = without.to_vec();
    moved.splice(0..7, b"<?php\r\nzero\r\n".iter().copied());
    std::fs::write(dir.join("site.php"), &moved).unwrap();
    app.list_act(ListAct::BringBack(fix));
    settle(&mut app, &ctx);
    assert!(app.git.lists.lists.lists[fix].aside.is_none(), "{:?}", app.git.said);
    assert_eq!(std::fs::read(dir.join("new.txt")).unwrap(), b"brand new\r\n");
    let mut wanted = EDITED.to_vec();
    wanted.splice(0..7, b"<?php\r\nzero\r\n".iter().copied());
    assert_eq!(std::fs::read(dir.join("site.php")).unwrap(), wanted);
    // And the list has its stretch and file again.
    assert!(app.git.lists.lists.file_owner("new.txt") == Some(fix));
    assert_eq!(app.git.lists.view[fix].iter().find(|f| f.path == "site.php").map(|f| f.stretches.len()), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_list_keeps_its_stretch_when_the_file_is_edited_above_it() {
    let (dir, mut app, ctx, fix) = two_lists("above");
    let mut edited = b"// a\r\n// b\r\n// c\r\n".to_vec();
    edited.extend_from_slice(EDITED);
    std::fs::write(dir.join("site.php"), &edited).unwrap();
    settle(&mut app, &ctx);
    let mine = &app.git.lists.view[fix];
    assert_eq!(mine.len(), 1);
    // The stretch is where it now is, three lines further down (line 14, as the first is 1).
    assert_eq!(mine[0].stretches[0].hunk.new_start, 13);
    // The comment lines above are in the default list, as the new edits go to the active one.
    assert!(app.git.lists.view[0].iter().any(|f| f.path == "site.php" && f.stretches.len() == 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_change_at_the_cursor_is_moved_from_the_editor() {
    let dir = repository("editor");
    commit_file(&dir, "a.txt", b"1\n2\n3\n4\n");
    std::fs::write(dir.join("a.txt"), b"1\nTWO\n3\n4\n").unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&dir.join("a.txt")));
    settle(&mut app, &ctx);
    // With one list there's nothing to move to.
    app.doc().text.move_caret(1, 0, false);
    app.move_to_list();
    assert!(matches!(app.dialog, Dialog::Message { .. }));
    app.git.lists.lists.add("Other").unwrap();
    app.dialog = Dialog::None;
    app.move_to_list();
    let Dialog::MoveToList(state) = &app.dialog else { panic!("the box opens") };
    assert_eq!((state.relative.as_str(), state.hunks.len()), ("a.txt", 1));
    // Nowhere near a change: nothing to move.
    app.dialog = Dialog::None;
    app.doc().text.move_caret(3, 0, false);
    app.move_to_list();
    assert!(matches!(app.dialog, Dialog::Message { .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lists_are_kept_beside_the_project_not_in_git() {
    let (dir, mut app, ctx, _fix) = two_lists("kept");
    app.list_act(ListAct::Save);
    settle(&mut app, &ctx);
    let own = git::own_folder(&dir).unwrap();
    assert!(own.join("changelists.json").is_file());
    assert!(app.git.status.as_ref().unwrap().entries.iter().all(|e| !e.path.contains("changelists")));
    assert_eq!(ChangeLists::load(&dir), app.git.lists.lists);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Commits the "Fix" list of `two_lists` with `staged` already in the index for site.php; returns what `git diff
/// --cached` shows afterwards.
fn commit_fix_with_staged(name: &str, staged: &[u8]) -> (String, Vec<u8>) {
    let (dir, mut app, ctx, fix) = two_lists(name);
    let working = std::fs::read(dir.join("site.php")).unwrap();
    std::fs::write(dir.join("site.php"), staged).unwrap();
    git::stage(&dir, &["site.php".to_string()]).unwrap();
    std::fs::write(dir.join("site.php"), &working).unwrap();
    settle(&mut app, &ctx);
    app.git.lists.lists.lists[fix].message = "Ten in capitals".into();
    app.list_act(ListAct::Commit(fix));
    settle(&mut app, &ctx);
    assert!(app.git.said.as_ref().is_some_and(|s| !s.1), "{:?}", app.git.said);
    let expected: &[u8] = b"<?php\r\none\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nTEN\r\n";
    assert_eq!(git::file_at(&dir, "HEAD", "site.php").as_deref(), Some(expected));
    assert_eq!(std::fs::read(dir.join("site.php")).unwrap(), working);
    let diff = git::run(&dir, &["diff", "--cached"]).unwrap();
    let index = git::file_at(&dir, "", "site.php").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (diff, index)
}

#[test]
fn committing_a_list_keeps_what_was_staged_beyond_it_in_the_same_file() {
    // Staged: the line-3 change only (not the list's).
    let staged: &[u8] = b"<?php\r\none\r\nTWO\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nten\r\n";
    let (diff, index) = commit_fix_with_staged("beyond", staged);
    assert_eq!(index, EDITED);
    assert!(diff.contains("-two") && diff.contains("+TWO") && !diff.contains("TEN") && !diff.contains("ten"), "{diff}");
}

#[test]
fn committing_a_list_whose_lines_were_also_staged_leaves_only_the_rest_staged() {
    // Staged: both changes.
    let (diff, index) = commit_fix_with_staged("both", EDITED);
    assert_eq!(index, EDITED);
    assert!(diff.contains("+TWO") && !diff.contains("TEN"), "{diff}");
}
