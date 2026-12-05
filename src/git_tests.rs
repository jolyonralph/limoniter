//! Git itself, in repositories made for each test; a bare repository stands in for GitHub.

use super::*;

/// A new repository in a folder of its own, with a name and email to commit with.
fn repository(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-git-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    init(&dir).unwrap();
    run(&dir, &["config", "user.name", "Test Person"]).unwrap();
    run(&dir, &["config", "user.email", "test@example.com"]).unwrap();
    run(&dir, &["config", "commit.gpgsign", "false"]).unwrap();
    // Bytes as written, whatever the computer's own Git does (Git for Windows converts line endings by default).
    run(&dir, &["config", "core.autocrlf", "false"]).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) {
    if let Some(parent) = dir.join(name).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
fn a_file_is_found_in_its_repository() {
    let dir = repository("found");
    write(&dir, "src/deep/main.rs", "fn main() {}\n");
    let file = dir.join("src/deep/main.rs");
    assert_eq!(repository_of(&file).map(|p| std::fs::canonicalize(p).unwrap()), Some(std::fs::canonicalize(&dir).unwrap()));
    assert_eq!(relative(&dir, &file).as_deref(), Some("src/deep/main.rs"));
    assert!(version().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_status_says_what_has_changed_and_commits_take_what_is_staged() {
    let dir = repository("status");
    let fresh = status(&dir).unwrap();
    assert!(!fresh.born, "no commits yet");
    assert_eq!(fresh.branch.as_deref(), Some("main"));
    write(&dir, "a.txt", "one\n");
    write(&dir, "b file.txt", "two\n");
    let found = status(&dir).unwrap();
    assert_eq!(found.unstaged().map(|e| (e.path.as_str(), e.unstaged)).collect::<Vec<_>>(), [("a.txt", Some(Change::Untracked)), ("b file.txt", Some(Change::Untracked))]);
    stage(&dir, &["a.txt".into(), "b file.txt".into()]).unwrap();
    let staged = status(&dir).unwrap();
    assert_eq!(staged.staged().count(), 2);
    assert_eq!(staged.of("a.txt").and_then(|e| e.staged), Some(Change::Added));
    // Unstaged before there's a commit, it goes back to untracked.
    unstage(&dir, &["b file.txt".into()], staged.born).unwrap();
    assert_eq!(status(&dir).unwrap().of("b file.txt").and_then(|e| e.unstaged), Some(Change::Untracked));
    commit(&dir, "First snapshot\n\nWith a body.", false).unwrap();
    let after = status(&dir).unwrap();
    assert!(after.born);
    assert_eq!(after.entries.len(), 1, "only the untracked file is left");
    // A change, discarded, goes back to the commit's.
    write(&dir, "a.txt", "one, changed\n");
    assert_eq!(status(&dir).unwrap().of("a.txt").and_then(|e| e.unstaged), Some(Change::Modified));
    discard(&dir, &["a.txt".into()]).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap().replace("\r\n", "\n"), "one\n", "Git for Windows may check it out with CRLF");
    let history = log(&dir, Some("a.txt"), 10).unwrap();
    assert_eq!((history.len(), history[0].subject.as_str(), history[0].author.as_str()), (1, "First snapshot", "Test Person"));
    assert_eq!(file_at(&dir, "HEAD", "a.txt").as_deref(), Some(b"one\n".as_slice()));
    assert_eq!(file_at(&dir, "HEAD", "missing.txt"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rename_and_a_deletion_are_told_apart() {
    let dir = repository("rename");
    write(&dir, "old.txt", "the same text, long enough to be seen as a rename\n");
    write(&dir, "gone.txt", "x\n");
    stage(&dir, &["old.txt".into(), "gone.txt".into()]).unwrap();
    commit(&dir, "Two files", false).unwrap();
    run(&dir, &["mv", "old.txt", "new.txt"]).unwrap();
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    let found = status(&dir).unwrap();
    let renamed = found.of("new.txt").unwrap();
    assert_eq!((renamed.staged, renamed.from.as_deref()), (Some(Change::Renamed), Some("old.txt")));
    assert_eq!(found.of("gone.txt").and_then(|e| e.unstaged), Some(Change::Deleted));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn branches_are_made_switched_and_pushed_to_a_remote_and_pulled_back() {
    let dir = repository("branches");
    write(&dir, "a.txt", "one\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "One", false).unwrap();
    create_branch(&dir, "idea").unwrap();
    assert_eq!(status(&dir).unwrap().branch.as_deref(), Some("idea"));
    switch(&dir, "main").unwrap();
    let names: Vec<(String, bool)> = branches(&dir).unwrap().into_iter().map(|b| (b.name, b.current)).collect();
    assert_eq!(names, [("idea".to_string(), false), ("main".to_string(), true)]);
    // A bare repository stands in for GitHub.
    let remote = dir.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    std::fs::create_dir_all(&remote).unwrap();
    run(&remote, &["init", "--bare", "--quiet", "--initial-branch=main"]).unwrap();
    add_remote(&dir, "origin", &remote.display().to_string()).unwrap();
    assert_eq!(remotes(&dir).first().map(|(name, _)| name.as_str()), Some("origin"));
    let first = status(&dir).unwrap();
    assert!(first.upstream.is_none());
    push(&dir, &first).unwrap();
    let pushed = status(&dir).unwrap();
    assert_eq!((pushed.upstream.as_deref(), pushed.ahead, pushed.behind), (Some("origin/main"), 0, 0));
    // Someone else's clone pushes a change; it's fetched, seen as behind, and pulled.
    let other = dir.with_extension("other");
    let _ = std::fs::remove_dir_all(&other);
    clone(&remote.display().to_string(), &other).unwrap();
    run(&other, &["config", "user.name", "Someone Else"]).unwrap();
    run(&other, &["config", "user.email", "else@example.com"]).unwrap();
    write(&other, "a.txt", "one\ntwo\n");
    stage(&other, &["a.txt".into()]).unwrap();
    commit(&other, "Two", false).unwrap();
    push(&other, &status(&other).unwrap()).unwrap();
    fetch(&dir).unwrap();
    assert_eq!(status(&dir).unwrap().behind, 1);
    pull(&dir).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap().replace("\r\n", "\n"), "one\ntwo\n");
    for folder in [&dir, &remote, &other] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn lines_are_marked_against_the_last_commit() {
    let old = ["a", "b", "c", "d"];
    let new = ["a", "B", "c", "new", "d"];
    assert_eq!(marks(&old, &new), [None, Some(Mark::Changed), None, Some(Mark::Added), None]);
    assert_eq!(marks(&["a", "gone", "b"], &["a", "b"]), [None, Some(Mark::DeletedAbove)]);
    let found = hunks(&old, &new);
    assert_eq!(found.len(), 2);
    assert_eq!((found[0].old_start, found[0].old_lines.clone(), found[0].new_lines.clone()), (1, vec!["b".to_string()], vec!["B".to_string()]));
}

#[test]
fn one_stretch_of_changes_is_staged_on_its_own() {
    let dir = repository("hunk");
    write(&dir, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Numbers", false).unwrap();
    write(&dir, "a.txt", "ONE\n2\n3\n4\n5\n6\n7\nEIGHT\n");
    let staged: Vec<String> = String::from_utf8(file_at(&dir, "", "a.txt").unwrap()).unwrap().lines().map(str::to_string).collect();
    let now: Vec<String> = std::fs::read_to_string(dir.join("a.txt")).unwrap().lines().map(str::to_string).collect();
    let found = hunks(&staged, &now);
    assert_eq!(found.len(), 2);
    let staged_lines = Lines::from_bytes(&file_at(&dir, "", "a.txt").unwrap());
    let working_lines = Lines::from_bytes(&std::fs::read(dir.join("a.txt")).unwrap());
    stage_hunk(&dir, "a.txt", &staged_lines, &working_lines, &found[1]).unwrap();
    assert_eq!(file_at(&dir, "", "a.txt").as_deref(), Some(b"1\n2\n3\n4\n5\n6\n7\nEIGHT\n".as_slice()), "only the second change is staged");
    let both = status(&dir).unwrap();
    let entry = both.of("a.txt").unwrap();
    assert_eq!((entry.staged, entry.unstaged), (Some(Change::Modified), Some(Change::Modified)));
    let blamed = blame(&dir, "a.txt").unwrap();
    assert_eq!(blamed.len(), 8);
    assert_eq!(blamed[1].author, "Test Person");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_real_merge_conflict_is_found_and_settled() {
    let dir = repository("conflict");
    write(&dir, "a.txt", "top\nmiddle\nbottom\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Base", false).unwrap();
    create_branch(&dir, "other").unwrap();
    write(&dir, "a.txt", "top\ntheirs\nbottom\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Theirs", false).unwrap();
    switch(&dir, "main").unwrap();
    write(&dir, "a.txt", "top\nmine\nbottom\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Mine", false).unwrap();
    assert!(run(&dir, &["merge", "other"]).is_err(), "the merge stops");
    let stopped = status(&dir).unwrap();
    assert_eq!(stopped.conflicted().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    let lines: Vec<String> = std::fs::read_to_string(dir.join("a.txt")).unwrap().lines().map(str::to_string).collect();
    let found = conflicts(&lines);
    assert_eq!(found.len(), 1);
    assert_eq!(settle(&lines, &found[0], Keep::Mine), ["mine"]);
    assert_eq!(settle(&lines, &found[0], Keep::Theirs), ["theirs"]);
    assert_eq!(settle(&lines, &found[0], Keep::Both), ["mine", "theirs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_is_read_from_porcelain_version_two() {
    let said = b"# branch.oid abc\x00# branch.head main\x00# branch.upstream origin/main\x00# branch.ab +2 -1\x001 .M N... 100644 100644 100644 a a src/x.rs\x002 R. N... 100644 100644 100644 a a R100 new.rs\x00old.rs\x00u UU N... 1 2 3 4 h1 h2 h3 c.rs\x00? spaced name.txt\x00";
    let status = parse_status(said);
    assert_eq!((status.branch.as_deref(), status.upstream.as_deref(), status.ahead, status.behind), (Some("main"), Some("origin/main"), 2, 1));
    assert_eq!(status.entries.len(), 4);
    assert_eq!(status.entries[1].from.as_deref(), Some("old.rs"));
    assert_eq!(status.entries[2].unstaged, Some(Change::Conflicted));
    assert_eq!(status.entries[3].path, "spaced name.txt");
}

#[test]
fn a_starting_gitignore_suits_the_folder() {
    let dir = std::env::temp_dir().join(format!("limoniter-ignore-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "").unwrap();
    let ignore = suggested_ignore(&dir);
    assert!(ignore.contains("/target/") && ignore.contains("*.bak"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changes_are_put_aside_and_brought_back() {
    let dir = repository("stash");
    write(&dir, "a.txt", "one\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "One", false).unwrap();
    write(&dir, "a.txt", "one, changed\n");
    write(&dir, "new.txt", "new\n");
    stash(&dir, "half done").unwrap();
    assert!(status(&dir).unwrap().entries.is_empty(), "the files are as at the last commit");
    let put = stashes(&dir);
    assert_eq!(put.len(), 1);
    assert!(put[0].message.contains("half done"));
    unstash(&dir, &put[0].name, false).unwrap();
    assert!(stashes(&dir).is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("new.txt")).unwrap().replace("\r\n", "\n"), "new\n", "new files come back too");
    stash(&dir, "").unwrap();
    drop_stash(&dir, &stashes(&dir)[0].name).unwrap();
    assert!(stashes(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_release_is_tagged_and_the_tag_pushed() {
    let dir = repository("tags");
    write(&dir, "a.txt", "one\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "One", false).unwrap();
    let remote = dir.with_extension("tags.git");
    let _ = std::fs::remove_dir_all(&remote);
    std::fs::create_dir_all(&remote).unwrap();
    run(&remote, &["init", "--bare", "--quiet", "--initial-branch=main"]).unwrap();
    add_remote(&dir, "origin", &remote.display().to_string()).unwrap();
    create_tag(&dir, "v1.0.0", "The first release").unwrap();
    let found = tags(&dir);
    assert_eq!((found[0].name.as_str(), found[0].subject.as_str()), ("v1.0.0", "The first release"));
    push_tag(&dir, "v1.0.0").unwrap();
    assert!(run(&remote, &["tag"]).unwrap().contains("v1.0.0"), "the tag is online");
    for folder in [&dir, &remote] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn diverged_branches_are_rebased_and_a_conflict_partway_can_be_aborted_or_settled() {
    let dir = repository("rebase");
    write(&dir, "a.txt", "1\n2\n3\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Base", false).unwrap();
    let remote = dir.with_extension("rebase.git");
    let _ = std::fs::remove_dir_all(&remote);
    std::fs::create_dir_all(&remote).unwrap();
    run(&remote, &["init", "--bare", "--quiet", "--initial-branch=main"]).unwrap();
    add_remote(&dir, "origin", &remote.display().to_string()).unwrap();
    push(&dir, &status(&dir).unwrap()).unwrap();
    let other = dir.with_extension("rebase-other");
    let _ = std::fs::remove_dir_all(&other);
    clone(&remote.display().to_string(), &other).unwrap();
    for (key, value) in [("user.name", "Else"), ("user.email", "else@example.com"), ("commit.gpgsign", "false")] {
        run(&other, &["config", key, value]).unwrap();
    }
    // Both change the first line: online first.
    write(&other, "a.txt", "ONE\n2\n3\n");
    stage(&other, &["a.txt".into()]).unwrap();
    commit(&other, "Theirs", false).unwrap();
    push(&other, &status(&other).unwrap()).unwrap();
    write(&dir, "a.txt", "uno\n2\n3\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Mine", false).unwrap();
    fetch(&dir).unwrap();
    let both = status(&dir).unwrap();
    assert_eq!((both.ahead, both.behind), (1, 1), "both have moved on");
    assert!(pull(&dir).is_err(), "a plain pull won't merge by surprise");
    assert!(pull_rebase(&dir).is_err(), "the rebase stops at the conflict");
    assert_eq!(underway(&dir), Some(Underway::Rebase));
    abort(&dir, Underway::Rebase).unwrap();
    assert_eq!(underway(&dir), None);
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap().replace("\r\n", "\n"), "uno\n2\n3\n", "aborted, it's as it was");
    // Again, settled this time, and continued.
    assert!(pull_rebase(&dir).is_err());
    write(&dir, "a.txt", "ONE and uno\n2\n3\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    rebase_continue(&dir).unwrap();
    assert_eq!(underway(&dir), None);
    let after = status(&dir).unwrap();
    assert_eq!((after.ahead, after.behind), (1, 0), "mine now comes after theirs");
    let subjects: Vec<String> = log(&dir, None, 5).unwrap().into_iter().map(|c| c.subject).collect();
    assert_eq!(subjects, ["Mine", "Theirs", "Base"]);
    for folder in [&dir, &remote, &other] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn files_are_dated_by_their_last_change_in_git_not_by_the_clone() {
    let dir = repository("last-changes");
    write(&dir, "old.c", "old\n");
    write(&dir, "src/kept.c", "kept\n");
    stage(&dir, &["old.c".into(), "src/kept.c".into()]).unwrap();
    run(&dir, &["commit", "--quiet", "-m", "Long ago", "--date=2020-01-02T03:04:05Z"]).unwrap();
    write(&dir, "fresh.c", "fresh\n");
    stage(&dir, &["fresh.c".into()]).unwrap();
    commit(&dir, "Just now", false).unwrap();
    // The history, read once for the whole repository.
    let changes = last_changes(&dir, 7).unwrap();
    assert_eq!(changes.get("old.c"), Some(&1_577_934_245), "the author's date: {changes:?}");
    assert!(changes.get("fresh.c").is_some_and(|&t| t > 1_700_000_000));
    assert_eq!(tracked(&dir).unwrap(), ["old.c", "src/kept.c", "fresh.c"].map(String::from).into());
    let said = "\u{1}200\nb.c\n\n\u{1}300\na.c\nb.c\n\u{1}100\na.c\n";
    assert_eq!(parse_last_changes(said), [("a.c".to_string(), 300), ("b.c".to_string(), 300)].into(), "the latest change of each");
    // Every file's disk date is now, as after a clone; only those Git says changed lately, or that Git doesn't
    // keep or that have changed since, are recent.
    write(&dir, "src/kept.c", "edited\n");
    write(&dir, "new.c", "new\n");
    let files: Vec<PathBuf> = ["old.c", "src/kept.c", "fresh.c", "new.c"].iter().map(|f| dir.join(f)).collect();
    let recent = crate::explorer_kept::outside_times(&dir, &files, 7);
    let mut names: Vec<String> = recent.keys().map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
    names.sort();
    assert_eq!(names, ["fresh.c", "new.c", "src/kept.c"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Part of a file's changes staged: added lines, a changed stretch line by line, and deletions where they're marked;
/// None when the chosen lines hold no change.
#[test]
fn only_the_chosen_lines_changes_are_staged() {
    let old = ["a", "b", "c", "d", "e"];
    let new = ["a", "B", "C", "new", "d"];
    // b and c changed to B and C, "new" added, e taken out (marked on the last line, d).
    assert_eq!(with_lines_staged(&old, &new, 1, 1).unwrap(), ["a", "B", "c", "d", "e"]);
    assert_eq!(with_lines_staged(&old, &new, 2, 3).unwrap(), ["a", "b", "C", "new", "d", "e"]);
    assert_eq!(with_lines_staged(&old, &new, 4, 4).unwrap(), ["a", "b", "c", "d"]);
    assert_eq!(with_lines_staged(&old, &new, 0, 4).unwrap(), new);
    assert_eq!(with_lines_staged(&old, &new, 0, 0), None);
    // A stretch of three lines made one: the two left over go with its only line.
    assert_eq!(with_lines_staged(&["x", "p", "q", "r", "y"], &["x", "P", "y"], 1, 1).unwrap(), ["x", "P", "y"]);
    assert_eq!(with_lines_staged(&["x", "p", "q", "r", "y"], &["x", "P", "y"], 2, 2), None);
}

/// The same lines put back as the last commit had them instead, the other changes kept.
#[test]
fn only_the_chosen_lines_changes_are_undone() {
    let old = ["a", "b", "c", "d", "e"];
    let new = ["a", "B", "C", "new", "d"];
    assert_eq!(with_lines_reverted(&old, &new, 1, 1).unwrap(), ["a", "b", "C", "new", "d"]);
    assert_eq!(with_lines_reverted(&old, &new, 2, 3).unwrap(), ["a", "B", "c", "d"]);
    assert_eq!(with_lines_reverted(&old, &new, 4, 4).unwrap(), ["a", "B", "C", "new", "d", "e"]);
    assert_eq!(with_lines_reverted(&old, &new, 0, 4).unwrap(), old);
    assert_eq!(with_lines_reverted(&old, &new, 0, 0), None);
    assert_eq!(with_lines_reverted(&["x", "p", "q", "r", "y"], &["x", "P", "y"], 1, 1).unwrap(), ["x", "p", "q", "r", "y"]);
}

// ---------- Line endings kept exactly when part of a file is staged ----------

/// Stages the `n`th stretch of changes between what's staged and the file, as the window does, and returns what's
/// staged then.
fn staged_after_hunk(dir: &Path, name: &str, n: usize) -> Vec<u8> {
    let staged = Lines::from_bytes(&file_at(dir, "", name).unwrap());
    let working = Lines::from_bytes(&std::fs::read(dir.join(name)).unwrap());
    let found = hunks(&staged.text, &working.text);
    stage_hunk(dir, name, &staged, &working, &found[n]).unwrap();
    file_at(dir, "", name).unwrap()
}

fn committed_bytes(dir: &Path, name: &str, bytes: &[u8]) {
    std::fs::write(dir.join(name), bytes).unwrap();
    stage(dir, &[name.to_string()]).unwrap();
    commit(dir, "Base", false).unwrap();
}

#[test]
fn a_file_of_crlf_lines_stays_crlf_when_one_change_is_staged() {
    let dir = repository("crlf");
    committed_bytes(&dir, "a.txt", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n");
    std::fs::write(dir.join("a.txt"), b"ONE\r\n2\r\n3\r\n4\r\n5\r\nSIX\r\n").unwrap();
    assert_eq!(staged_after_hunk(&dir, "a.txt", 1), b"1\r\n2\r\n3\r\n4\r\n5\r\nSIX\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_of_mixed_endings_keeps_each_lines_own() {
    let dir = repository("mixed");
    committed_bytes(&dir, "a.txt", b"a\r\nb\nc\r\nd\ne\r\nf\n");
    // The first line changes (and stays CRLF), the last changes and its line is now CRLF.
    std::fs::write(dir.join("a.txt"), b"A\r\nb\nc\r\nd\ne\r\nF\r\n").unwrap();
    assert_eq!(staged_after_hunk(&dir, "a.txt", 1), b"a\r\nb\nc\r\nd\ne\r\nF\r\n", "the line from the file brings its own ending; the others keep theirs");
    assert_eq!(staged_after_hunk(&dir, "a.txt", 0), b"A\r\nb\nc\r\nd\ne\r\nF\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn staged_lines_keep_their_endings_in_a_mixed_file() {
    let dir = repository("mixed-lines");
    committed_bytes(&dir, "a.txt", b"a\r\nb\nc\r\nd\ne\n");
    std::fs::write(dir.join("a.txt"), b"a\r\nB\nC\r\nd\nE\n").unwrap();
    let staged = Lines::from_bytes(&file_at(&dir, "", "a.txt").unwrap());
    let working = Lines::from_bytes(&std::fs::read(dir.join("a.txt")).unwrap());
    // Only line 3 (C) is chosen.
    let picks = pick_lines(&staged.text, &working.text, 2, 2, true).unwrap();
    stage_lines(&dir, "a.txt", &Lines::picked(&picks, &staged, &working)).unwrap();
    assert_eq!(file_at(&dir, "", "a.txt").as_deref(), Some(b"a\r\nb\nC\r\nd\ne\n".as_slice()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_final_new_line_stays_missing() {
    let dir = repository("no-final");
    committed_bytes(&dir, "a.txt", b"a\nb\nc");
    std::fs::write(dir.join("a.txt"), b"A\nb\nC").unwrap();
    assert_eq!(staged_after_hunk(&dir, "a.txt", 0), b"A\nb\nc", "the last line is as it was: no new line after it");
    assert_eq!(staged_after_hunk(&dir, "a.txt", 0), b"A\nb\nC", "the other change is the only one left");
    // A line added after the last one, in a file that had no new line, brings its own and the old last line gets one.
    committed_bytes(&dir, "b.txt", b"x\r\ny");
    std::fs::write(dir.join("b.txt"), b"x\r\ny\r\nz\r\n").unwrap();
    assert_eq!(staged_after_hunk(&dir, "b.txt", 0), b"x\r\ny\r\nz\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_byte_order_mark_is_kept_when_part_of_a_file_is_staged() {
    let dir = repository("bom");
    committed_bytes(&dir, "a.txt", b"\xEF\xBB\xBFa\nb\n");
    std::fs::write(dir.join("a.txt"), b"\xEF\xBB\xBFA\nb\n").unwrap();
    assert_eq!(staged_after_hunk(&dir, "a.txt", 0), b"\xEF\xBB\xBFA\nb\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bytes_are_written_with_each_ending_and_lines_never_run_together() {
    let lines = Lines { text: vec!["a".into(), "b".into(), "c".into()], endings: vec![crate::codec::Eol::CrLf, crate::codec::Eol::None, crate::codec::Eol::None], bom: false };
    assert_eq!(lines.to_bytes(), b"a\r\nb\r\nc", "a middle line with no ending takes the one before it");
    assert_eq!(Lines::from_bytes(b"").to_bytes(), b"");
    assert_eq!(Lines::from_bytes(b"a\r\nb\nc\r\n").to_bytes(), b"a\r\nb\nc\r\n", "what's read is written back exactly");
}

// ---------- The mode ----------

/// A repository like the PHP site's: the index has 100755 for a file, the file on disk isn't executable, and
/// `core.fileMode` is false, so git ignores the difference.
#[test]
fn staging_part_of_a_file_keeps_its_index_mode_and_the_mode_is_not_a_change() {
    let dir = repository("mode");
    committed_bytes(&dir, "a.php", b"1\n2\n3\n4\n");
    write(&dir, "b.php", "untouched\n");
    stage(&dir, &["b.php".into()]).unwrap();
    commit(&dir, "Second", false).unwrap();
    run(&dir, &["config", "core.fileMode", "false"]).unwrap();
    run(&dir, &["update-index", "--chmod=+x", "a.php", "b.php"]).unwrap();
    commit(&dir, "Executable in the index", false).unwrap();
    assert!(run(&dir, &["ls-files", "--stage"]).unwrap().lines().all(|line| line.starts_with("100755")));
    // Not executable on disk, as on a Windows disk; with fileMode false that isn't a change.
    assert!(status(&dir).unwrap().entries.is_empty(), "{:?}", status(&dir).unwrap().entries);
    std::fs::write(dir.join("a.php"), b"ONE\n2\n3\nFOUR\n").unwrap();
    assert_eq!(staged_after_hunk(&dir, "a.php", 0), b"ONE\n2\n3\n4\n");
    assert!(run(&dir, &["ls-files", "--stage", "--", "a.php"]).unwrap().starts_with("100755"), "the mode stays as the index has it");
    let found = status(&dir).unwrap();
    assert_eq!(found.entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a.php"], "the other files aren't listed as changed");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Remotes, sync and fetching ----------

#[test]
fn the_remote_is_the_branchs_own_else_the_only_one_else_origin() {
    let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert_eq!(choose_remote(&names(&["mindat"]), None), Some("mindat"));
    assert_eq!(choose_remote(&names(&["mindat", "backup"]), Some("backup/master")), Some("backup"));
    assert_eq!(choose_remote(&names(&["origin", "mindat"]), None), Some("origin"));
    assert_eq!(choose_remote(&names(&["mindat", "backup"]), None), None, "no guessing between two");
    assert_eq!(choose_remote(&names(&["team", "team/fork"]), Some("team/fork/main")), Some("team/fork"), "the longest name that fits");
    assert_eq!(choose_remote(&[], None), None);
    assert_eq!(choose_remote(&names(&["mindat"]), Some("mindat2/main")), Some("mindat"));
}

#[test]
fn sync_pulls_then_pushes_and_a_quiet_fetch_finds_what_is_new_with_a_remote_not_called_origin() {
    let dir = repository("sync");
    write(&dir, "a.txt", "one\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "One", false).unwrap();
    let remote = dir.with_extension("remote.git");
    let _ = std::fs::remove_dir_all(&remote);
    std::fs::create_dir_all(&remote).unwrap();
    run(&remote, &["init", "--bare", "--quiet", "--initial-branch=main"]).unwrap();
    add_remote(&dir, "mindat", &remote.display().to_string()).unwrap();
    // The first push names the only remote there is.
    push(&dir, &status(&dir).unwrap()).unwrap();
    assert_eq!(status(&dir).unwrap().upstream.as_deref(), Some("mindat/main"));
    let other = dir.with_extension("other");
    let _ = std::fs::remove_dir_all(&other);
    clone(&remote.display().to_string(), &other).unwrap();
    run(&other, &["config", "user.name", "Someone Else"]).unwrap();
    run(&other, &["config", "user.email", "else@example.com"]).unwrap();
    write(&other, "b.txt", "from elsewhere\n");
    stage(&other, &["b.txt".into()]).unwrap();
    commit(&other, "Elsewhere", false).unwrap();
    push(&other, &status(&other).unwrap()).unwrap();
    // Nothing has been told to fetch, yet the quiet fetch knows which remote to look at.
    assert_eq!(status(&dir).unwrap().behind, 0);
    fetch_quietly(&dir, &status(&dir).unwrap()).unwrap();
    assert_eq!(status(&dir).unwrap().behind, 1);
    // One commit of ours, one of theirs: sync that simply follows on does the pull, then the push.
    write(&dir, "a.txt", "one\ntwo\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "Two", false).unwrap();
    assert!(sync(&dir, &status(&dir).unwrap()).is_err(), "both have moved on, so the pull stops and nothing is merged by surprise");
    run(&dir, &["reset", "--hard", "--quiet", "mindat/main"]).unwrap();
    write(&dir, "c.txt", "mine\n");
    stage(&dir, &["c.txt".into()]).unwrap();
    commit(&dir, "Mine", false).unwrap();
    let both = status(&dir).unwrap();
    assert_eq!((both.ahead, both.behind), (1, 0));
    sync(&dir, &both).unwrap();
    let after = status(&dir).unwrap();
    assert_eq!((after.ahead, after.behind), (0, 0), "pushed");
    // And when it is behind only, sync pulls.
    pull(&other).unwrap();
    write(&other, "d.txt", "more\n");
    stage(&other, &["d.txt".into()]).unwrap();
    commit(&other, "More", false).unwrap();
    push(&other, &status(&other).unwrap()).unwrap();
    fetch_quietly(&dir, &after).unwrap();
    let behind = status(&dir).unwrap();
    assert_eq!(behind.behind, 1);
    sync(&dir, &behind).unwrap();
    assert!(dir.join("d.txt").exists());
    for folder in [&dir, &remote, &other] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn untracked_folders_are_one_entry_when_not_named_one_by_one() {
    let dir = repository("untracked");
    write(&dir, "a.txt", "one\n");
    stage(&dir, &["a.txt".into()]).unwrap();
    commit(&dir, "One", false).unwrap();
    write(&dir, "new/deep/x.txt", "x\n");
    write(&dir, "new/deep/y.txt", "y\n");
    let every = status_with(&dir, true).unwrap();
    assert_eq!(every.entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["new/deep/x.txt", "new/deep/y.txt"]);
    let folders = status_with(&dir, false).unwrap();
    assert_eq!(folders.entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["new/"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where Git keeps a file with LF and the working file has CRLF (Git for Windows' usual `core.autocrlf=true`),
/// staging part of it is converted as `git add` would convert it: no CRLF gets into Git's copy.
#[test]
fn staging_part_of_a_file_follows_core_autocrlf() {
    let dir = repository("autocrlf");
    run(&dir, &["config", "core.autocrlf", "true"]).unwrap();
    std::fs::write(dir.join("w.txt"), "a\r\nb\r\n").unwrap();
    run(&dir, &["add", "w.txt"]).unwrap();
    run(&dir, &["commit", "-q", "-m", "first"]).unwrap();
    assert_eq!(file_at(&dir, "", "w.txt").as_deref(), Some(b"a\nb\n".as_slice()), "Git keeps it with LF");
    let lines = crate::git_lines::Lines::from_bytes(b"a\r\nB\r\n");
    stage_lines(&dir, "w.txt", &lines).unwrap();
    assert_eq!(file_at(&dir, "", "w.txt").as_deref(), Some(b"a\nB\n".as_slice()), "converted as git add would");
    let _ = std::fs::remove_dir_all(&dir);
}
