//! Folder comparisons that ask Git first. When a side is a Git working folder, Git already knows which files
//! changed, so only those (what `git status` lists, and what differs from the branch's upstream) are looked at on
//! both sides, instead of listing and reading tens of thousands of files, which over SFTP takes minutes. The
//! person can still ask for a full comparison, which also finds files changed on the other side behind Git's back.

use eframe::egui;
use crate::diff_engine::{self as engine, Filters, FolderResult, Item, Mode, Progress, Side, Tree};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// What a comparison looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every file on both sides.
    #[default]
    Full,
    /// Only the files Git named: how many, how many others weren't looked at, and the upstream it was set against.
    Git { changed: usize, other: usize, upstream: Option<String> },
    /// Git was to be asked and couldn't say, so every file was compared; why.
    GitFailed(String),
}

impl Scope {
    /// What the tab says about which kind of comparison it is.
    pub fn words(&self) -> String {
        match self {
            Scope::Full => crate::i18n::tr("Compared: every file").to_string(),
            Scope::Git { changed, other, upstream } => {
                let others = *other;
                let mut said = if *changed == 1 { crate::i18n::tr("Compared: the one file Git says has changed").to_string() } else { crate::i18n::tf!("Compared: the {changed} files Git says have changed") };
                if let Some(upstream) = upstream {
                    said.push_str(&crate::i18n::tf!(" or differ from {upstream}"));
                }
                if others > 0 {
                    said.push_str(&crate::i18n::tf!(". {others} other files were not compared"));
                }
                said
            }
            Scope::GitFailed(why) => crate::i18n::tf!("Compared: every file, because Git couldn't be asked ({why})"),
        }
    }
}

/// The files Git names, as paths from the top of each side (the same on both).
#[derive(Debug, Default)]
pub struct Found {
    pub paths: BTreeSet<String>,
    /// How many files Git tracks, to say how many were left out.
    pub tracked: usize,
    pub upstream: Option<String>,
}

/// The repository a folder side is in, and the folder's place in it ("" for the top).
fn working_folder(side: &Side) -> Option<(PathBuf, String)> {
    let Side::Folder(path) = side else { return None };
    let repo = crate::git::repository_of(path)?;
    let place = crate::git::relative(&repo, path).unwrap_or_default();
    Some((repo, place))
}

/// Git's paths (from the top of the repository) as paths from the top of the side, if they're inside it.
fn inside(place: &str, path: &str) -> Option<String> {
    let rest = if place.is_empty() { path } else { path.strip_prefix(place)?.strip_prefix('/')? };
    (!rest.is_empty() && engine::safe_path(rest).is_ok()).then(|| rest.to_string())
}

/// What Git says about one working folder.
fn ask(repo: &std::path::Path, place: &str, found: &mut Found) -> Result<(), String> {
    let status = crate::git::status(repo)?;
    let mut named: Vec<String> = Vec::new();
    for entry in &status.entries {
        named.push(entry.path.clone());
        named.extend(entry.from.clone());
    }
    if let Some(upstream) = &status.upstream {
        // The commits made here and not yet sent. The remote needn't be called origin: the branch knows its own.
        if let Ok(said) = crate::git::run(repo, &["diff", "--name-only", "-z", "--no-renames", &format!("{upstream}...HEAD")]) {
            named.extend(said.split('\0').filter(|name| !name.is_empty()).map(str::to_string));
            found.upstream = Some(upstream.clone());
        }
    }
    found.paths.extend(named.iter().filter_map(|path| inside(place, path)));
    found.tracked += crate::git::tracked(repo).map_or(0, |files| files.len());
    Ok(())
}

/// The files to compare, if a side is a Git working folder: None when neither is, and the problem if Git can't
/// say, in which case everything is compared.
pub fn candidates(left: &Side, right: &Side, progress: &Progress) -> Option<Result<Found, String>> {
    let folders: Vec<(PathBuf, String)> = [left, right].into_iter().filter_map(working_folder).collect();
    if folders.is_empty() {
        return None;
    }
    progress.set_phase("Asking Git which files have changed");
    let mut found = Found::default();
    for (repo, place) in &folders {
        if let Err(problem) = ask(repo, place, &mut found) {
            return Some(Err(problem));
        }
    }
    Some(Ok(found))
}

/// Compares just the files Git named, in the usual way, and nothing else on either side is listed or read except
/// the folders those files are in.
#[allow(clippy::too_many_arguments)]
pub fn compare_candidates(left: Side, right: Side, left_tree: Arc<dyn Tree>, right_tree: Arc<dyn Tree>, mode: Mode, filters: &Filters, found: Found, progress: &Progress, cancel: &AtomicBool) -> Result<FolderResult, String> {
    progress.set_phase("Looking at the files Git named");
    let mut maps: Vec<BTreeMap<String, Item>> = Vec::new();
    for tree in [&left_tree, &right_tree] {
        let mut lists = HashMap::new();
        let mut map = BTreeMap::new();
        for path in &found.paths {
            map.extend(engine::fresh_items(&**tree, filters, path, &mut lists, progress, cancel)?);
        }
        if !engine::patterns(&filters.include).is_empty() {
            engine::drop_empty_folders(&mut map);
        }
        maps.push(map);
    }
    let mut rows = engine::build_rows(&maps[0], &maps[1]);
    progress.set_phase(if mode == Mode::Thorough { "Comparing contents" } else { "Comparing" });
    let pairs: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].is_file_pair()).collect();
    engine::compare_pairs(&mut rows, pairs, &*left_tree, &*right_tree, mode, &filters.effective_rules(), progress, cancel)?;
    engine::settle_folders(&mut rows);
    let scope = Scope::Git { changed: found.paths.len(), other: found.tracked.saturating_sub(found.paths.len()), upstream: found.upstream };
    Ok(FolderResult { left, right, mode, filters: filters.clone(), rows, left_tree, right_tree, scope })
}

/// What the person did in the row about which files are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowActs {
    /// A switch was changed, so the saved comparison is out of date.
    pub changed: bool,
    /// Compare everything this once.
    pub full: bool,
}

/// The row of the folder comparison about which files are compared: the two switches, and what the last
/// comparison looked at, with the button for a full one.
pub fn scope_row(ui: &mut egui::Ui, filters: &mut Filters, scope: Option<&Scope>, busy: bool) -> RowActs {
    let mut acts = RowActs::default();
    ui.horizontal_wrapped(|ui| {
        acts.changed |= ui.checkbox(&mut filters.git_first, crate::i18n::tr("Ask Git first")).on_hover_text(crate::i18n::tr("When a side is a Git working folder, compare only the files Git says have changed, or differ from the branch's upstream. Much quicker for a big project")).changed();
        acts.changed |= ui.checkbox(&mut filters.ignore_endings, crate::i18n::tr("Ignore line-ending differences")).on_hover_text(crate::i18n::tr("Text files that differ only in CRLF or LF line endings count as the same")).changed();
        if let Some(scope) = scope {
            ui.label(egui::RichText::new(scope.words()).color(crate::theme::text_dim()).size(12.0));
            if !matches!(scope, Scope::Full) && ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Full comparison"))).on_hover_text(crate::i18n::tr("Compare every file on both sides, which also finds files changed on the other side that Git here can't know about")).clicked() {
                acts.full = true;
            }
        }
    });
    acts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_engine::{Status, compare_trees, open_tree};
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-gitcompare-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git(root: &Path, args: &[&str]) {
        let mut all = vec!["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"];
        all.extend_from_slice(args);
        crate::git::run(root, &all).unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    }

    /// Changed: different, or newer on one side where the clock tells them apart (Windows' finer file times do).
    fn changed(status: Status) -> bool {
        matches!(status, Status::Different | Status::NewerLeft | Status::NewerRight)
    }

    fn put(root: &Path, path: &str, text: &str) {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn no() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// A repository with a few committed files, and a folder standing in for the server with the same files.
    fn project(tag: &str, count: usize) -> (PathBuf, PathBuf) {
        let base = scratch(tag);
        let (repo, server) = (base.join("dev"), base.join("staging"));
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        for n in 0..count {
            let (path, text) = (format!("src/d{}/f{n}.php", n % 10), format!("<?php // {n}\n"));
            put(&repo, &path, &text);
            put(&server, &path, &text);
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        (repo, server)
    }

    fn compare(repo: &Path, server: &Path, filters: &Filters) -> FolderResult {
        let (left, right) = (Side::Folder(repo.to_path_buf()), Side::Folder(server.to_path_buf()));
        let trees = (open_tree(&left, &Default::default()).unwrap(), open_tree(&right, &Default::default()).unwrap());
        compare_trees(left, right, trees.0, trees.1, Mode::Thorough, filters, &Progress::default(), &no()).unwrap()
    }

    fn first() -> Filters {
        Filters { git_first: true, ..Filters::default() }
    }

    fn files(result: &FolderResult) -> Vec<(String, Status)> {
        result.rows.iter().filter(|row| !row.is_dir()).map(|row| (row.path.clone(), row.status)).collect()
    }

    #[test]
    fn only_what_git_names_is_compared() {
        let (repo, server) = project("changed", 30);
        put(&repo, "src/d1/f1.php", "<?php // changed\n");
        put(&repo, "src/new.php", "untracked\n");
        git(&repo, &["mv", "src/d2/f2.php", "src/d2/renamed.php"]);
        std::fs::remove_file(repo.join("src/d3/f3.php")).unwrap();
        // The server has changed a file Git here can't know about.
        put(&server, "src/d4/f4.php", "<?php // edited on the server\n");
        let result = compare(&repo, &server, &first());
        let list = files(&result);
        let status = |path: &str| list.iter().find(|(p, _)| p == path).map(|(_, s)| *s);
        // Changed: different, or newer here where the clock tells them apart (Windows' finer file times do).
        assert!(matches!(status("src/d1/f1.php"), Some(Status::Different | Status::NewerLeft)), "{list:?}");
        assert_eq!(status("src/new.php"), Some(Status::LeftOnly));
        assert_eq!(status("src/d2/renamed.php"), Some(Status::LeftOnly));
        assert_eq!(status("src/d2/f2.php"), Some(Status::RightOnly), "the old name of a rename is looked at too");
        assert_eq!(status("src/d3/f3.php"), Some(Status::RightOnly), "a deleted file is still on the server");
        assert_eq!(status("src/d4/f4.php"), None, "what Git doesn't mention isn't looked at");
        assert_eq!(list.len(), 5);
        assert!(matches!(result.scope, Scope::Git { changed: 5, other: 25, upstream: None }), "{:?}", result.scope);
        assert!(result.scope.words().contains("5 files Git says have changed"));
        // The full comparison is still there and finds the server's own change.
        let full = compare(&repo, &server, &Filters::default());
        assert_eq!(full.scope, Scope::Full);
        // Different, or newer on the server where the clock tells them apart (Windows' finer file times do).
        let server_change = full.rows.iter().find(|row| row.path == "src/d4/f4.php").map(|row| row.status);
        assert!(matches!(server_change, Some(Status::Different | Status::NewerRight)), "{server_change:?}");
    }

    #[test]
    fn a_folder_inside_the_repository_is_compared_in_its_own_terms() {
        let (repo, server) = project("inside", 20);
        put(&repo, "src/d1/f1.php", "<?php // changed\n");
        put(&repo, "elsewhere.php", "not in the folder\n");
        let result = compare(&repo.join("src"), &server.join("src"), &first());
        assert!(matches!(&files(&result)[..], [(name, s)] if name == "d1/f1.php" && changed(*s)), "{:?}", files(&result));
    }

    #[cfg(unix)]
    #[test]
    fn a_mode_change_with_filemode_off_and_an_excluded_file_are_not_named() {
        use std::os::unix::fs::PermissionsExt;
        let (repo, server) = project("modes", 12);
        git(&repo, &["config", "core.fileMode", "false"]);
        std::fs::set_permissions(repo.join("src/d1/f1.php"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(repo.join(".git/info/exclude"), "secret.php\n").unwrap();
        put(&repo, "secret.php", "left out by .git/info/exclude\n");
        put(&repo, "src/real.php", "untracked\n");
        let result = compare(&repo, &server, &first());
        assert_eq!(files(&result), [("src/real.php".to_string(), Status::LeftOnly)]);
    }

    #[test]
    fn commits_ahead_of_an_upstream_with_any_remote_name_are_named() {
        let (repo, server) = project("ahead", 12);
        let bare = repo.parent().unwrap().join("remote.git");
        git(&repo, &["init", "-q", "--bare", bare.to_str().unwrap()]);
        git(&repo, &["remote", "add", "staging-remote", bare.to_str().unwrap()]);
        git(&repo, &["push", "-q", "-u", "staging-remote", "main"]);
        put(&repo, "src/d5/f5.php", "<?php // committed, not pushed\n");
        git(&repo, &["commit", "-q", "-am", "ahead"]);
        let result = compare(&repo, &server, &first());
        // Changed: different, or newer here where the clock tells them apart (Windows' finer file times do).
        let found = files(&result);
        assert!(matches!(&found[..], [(name, Status::Different | Status::NewerLeft)] if name == "src/d5/f5.php"), "{found:?}");
        assert!(matches!(&result.scope, Scope::Git { upstream: Some(up), .. } if up == "staging-remote/main"), "{:?}", result.scope);
        assert!(result.scope.words().contains("staging-remote/main"));
    }

    #[test]
    fn a_folder_that_is_not_in_a_repository_is_compared_in_full() {
        let base = scratch("plain");
        put(&base.join("a"), "x.txt", "1");
        put(&base.join("b"), "x.txt", "2");
        let result = compare(&base.join("a"), &base.join("b"), &first());
        assert_eq!(result.scope, Scope::Full);
        assert!(matches!(&files(&result)[..], [(name, s)] if name == "x.txt" && changed(*s)), "{:?}", files(&result));
    }

    /// A tree that counts what's read.
    struct Counting {
        inner: Arc<dyn Tree>,
        reads: AtomicUsize,
        lists: AtomicUsize,
    }

    impl Tree for Counting {
        fn list(&self, folder: &str) -> Result<Vec<Item>, String> {
            self.lists.fetch_add(1, Ordering::Relaxed);
            self.inner.list(folder)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, String> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.inner.read(path)
        }
        fn hash(&self, path: &str, cancel: &AtomicBool) -> Result<[u8; 32], String> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.inner.hash(path, cancel)
        }
    }

    #[test]
    fn unchanged_files_are_not_read_when_git_says_nothing_changed() {
        let (repo, server) = project("quiet", 3000);
        let (left, right) = (Side::Folder(repo.clone()), Side::Folder(server.clone()));
        let counting = |side: &Side| Arc::new(Counting { inner: open_tree(side, &Default::default()).unwrap(), reads: AtomicUsize::new(0), lists: AtomicUsize::new(0) });
        let (lt, rt) = (counting(&left), counting(&right));
        let result = compare_trees(left.clone(), right.clone(), lt.clone(), rt.clone(), Mode::Thorough, &first(), &Progress::default(), &no()).unwrap();
        assert!(result.rows.is_empty(), "nothing changed, so nothing is listed");
        for tree in [&lt, &rt] {
            assert_eq!(tree.reads.load(Ordering::Relaxed), 0, "no file was read");
            assert_eq!(tree.lists.load(Ordering::Relaxed), 0, "no folder was listed");
        }
        // The full comparison, by contents, does read them all.
        let (lt, rt) = (counting(&left), counting(&right));
        let full = compare_trees(left, right, lt.clone(), rt.clone(), Mode::Thorough, &Filters::default(), &Progress::default(), &no()).unwrap();
        let (read, listed) = (lt.reads.load(Ordering::Relaxed), full.rows.iter().filter(|row| !row.is_dir()).count());
        // What's measured is the reading saved, not the time: on a few thousand small local files starting Git can
        // take longer than reading them (on Windows it does); it's 64,000 files on a server where it counts.
        assert!(read >= 3000 && listed >= 3000, "read {read}, listed {listed}");
    }

    #[test]
    fn files_that_differ_only_in_line_endings_can_count_as_the_same() {
        let (repo, server) = project("endings", 5);
        put(&repo, "src/d1/f1.php", "<?php // 1\n");
        put(&server, "src/d1/f1.php", "<?php // 1\r\n");
        put(&repo, "src/d2/f2.php", "a\nb\n");
        put(&server, "src/d2/f2.php", "a\r\nb\nc\r\n");
        let plain = compare(&repo, &server, &Filters::default());
        assert!(plain.rows.iter().find(|r| r.path == "src/d1/f1.php").is_some_and(|r| changed(r.status)));
        let ignoring = compare(&repo, &server, &Filters { ignore_endings: true, ..Filters::default() });
        assert_eq!(ignoring.rows.iter().find(|r| r.path == "src/d1/f1.php").map(|r| r.status), Some(Status::Same));
        assert!(ignoring.rows.iter().find(|r| r.path == "src/d2/f2.php").is_some_and(|r| changed(r.status)), "a real difference still shows");
        // The setting is the same as the rule's own, and the rules themselves are left as they were.
        let filters = Filters { ignore_endings: true, ..Filters::default() };
        assert!(filters.effective_rules().list.iter().all(|rule| rule.kind != crate::compare_rules::RuleKind::Text || rule.text.ignore_line_endings));
        assert!(filters.rules.list.iter().all(|rule| !rule.text.ignore_line_endings));
        // With Git asked first as well.
        let both = compare(&repo, &server, &Filters { git_first: true, ignore_endings: true, ..Filters::default() });
        assert!(matches!(&files(&both)[..], [(name, s)] if name == "src/d2/f2.php" && changed(*s)), "{:?}", files(&both));
    }
}
