//! Changelists, as JetBrains' editors have them: uncommitted work sorted into named lists, so that a small fix found
//! halfway through another job can be committed on its own, out of files that also hold unfinished work.
//!
//! The lists are Limoniter's own and are kept beside the project, inside Git's own folder (so Git never lists
//! them), not in Git. Each holds *changes*: a whole file, or a stretch of lines in one. A stretch is kept by its
//! lines' text and its place, and found again whenever the file is read (by its text first, so lines added above
//! it don't lose it), as the margin's marks follow a file as it's edited. Nothing in here draws anything; the
//! window's part is `changelists_host.rs`.
//!
//! Committing a list stages exactly its changes (with the part-staging `git.rs` has, every line keeping its own
//! ending) and commits them with the list's message, then puts back what had been staged before. Putting a list
//! aside takes its changes out of the files, keeping them as a patch beside the project to bring back later.

use crate::git::{self, Hunk};
use crate::git_lines::{Lines, Pick};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the list every change starts in is called.
pub const DEFAULT_NAME: &str = "Changes";

/// A stretch of lines in a file: what the last commit had there, what's there now, and where (the first line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub old: Vec<String>,
    pub new: Vec<String>,
    pub at: usize,
}

impl Stretch {
    fn of(hunk: &Hunk) -> Stretch {
        Stretch { old: hunk.old_lines.clone(), new: hunk.new_lines.clone(), at: hunk.new_start }
    }

    fn overlaps(&self, hunk: &Hunk) -> bool {
        let (a, b) = (self.at..self.at + self.new.len().max(1), hunk.new_start..hunk.new_start + hunk.new_lines.len().max(1));
        a.start < b.end && b.start < a.end
    }
}

/// A file, or a stretch of lines in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub stretch: Option<Stretch>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub name: String,
    /// The message for its next commit, kept as a draft.
    pub message: String,
    pub changes: Vec<Change>,
    /// Put aside: the folder (inside the project's own one) holding its patch.
    pub aside: Option<String>,
}

impl List {
    fn new(name: &str) -> List {
        List { name: name.to_string(), message: String::new(), changes: Vec::new(), aside: None }
    }
}

/// All the project's lists, and which one takes new edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLists {
    pub lists: Vec<List>,
    pub active: usize,
}

impl Default for ChangeLists {
    fn default() -> Self {
        ChangeLists { lists: vec![List::new(DEFAULT_NAME)], active: 0 }
    }
}

impl ChangeLists {
    // ---------- Keeping them ----------

    fn file(root: &Path) -> Option<PathBuf> {
        git::own_folder(root).map(|folder| folder.join("changelists.json"))
    }

    /// The lists kept for this repository; the one list "Changes" when there are none yet or they can't be read.
    pub fn load(root: &Path) -> ChangeLists {
        Self::file(root).and_then(|file| std::fs::read_to_string(file).ok()).and_then(|text| Self::from_json(&text)).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let file = Self::file(root).ok_or_else(|| crate::i18n::tr("Git's folder couldn't be found.").to_string())?;
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(file, self.to_json()).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        let lists: Vec<Value> = self
            .lists
            .iter()
            .map(|list| {
                let changes: Vec<Value> = list
                    .changes
                    .iter()
                    .map(|c| match &c.stretch {
                        None => json!({"path": c.path}),
                        Some(s) => json!({"path": c.path, "old": s.old, "new": s.new, "at": s.at}),
                    })
                    .collect();
                json!({"name": list.name, "message": list.message, "aside": list.aside, "changes": changes})
            })
            .collect();
        serde_json::to_string_pretty(&json!({"active": self.active, "lists": lists})).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Option<ChangeLists> {
        let value: Value = serde_json::from_str(text).ok()?;
        let strings = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default() };
        let mut lists = Vec::new();
        for item in value.get("lists")?.as_array()? {
            let mut list = List::new(item.get("name")?.as_str()?);
            list.message = item.get("message").and_then(Value::as_str).unwrap_or_default().to_string();
            list.aside = item.get("aside").and_then(Value::as_str).map(str::to_string);
            for c in item.get("changes").and_then(Value::as_array).into_iter().flatten() {
                let path = c.get("path")?.as_str()?.to_string();
                let stretch = c.get("new").map(|new| Stretch { old: strings(c.get("old").unwrap_or(&Value::Null)), new: strings(new), at: c.get("at").and_then(Value::as_u64).unwrap_or(0) as usize });
                list.changes.push(Change { path, stretch });
            }
            lists.push(list);
        }
        if lists.is_empty() {
            return None;
        }
        let active = value.get("active").and_then(Value::as_u64).unwrap_or(0) as usize;
        Some(ChangeLists { active: if active < lists.len() && lists[active].aside.is_none() { active } else { 0 }, lists })
    }

    // ---------- The lists themselves ----------

    pub fn position(&self, name: &str) -> Option<usize> {
        self.lists.iter().position(|l| l.name == name)
    }

    /// A new list, active or not; its name has to be new. Returns its place.
    pub fn add(&mut self, name: &str) -> Result<usize, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(crate::i18n::tr("A list needs a name.").to_string());
        }
        if self.position(name).is_some() {
            return Err(crate::i18n::tf!("There's a list called {name} already."));
        }
        self.lists.push(List::new(name));
        Ok(self.lists.len() - 1)
    }

    pub fn rename(&mut self, index: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(crate::i18n::tr("A list needs a name.").to_string());
        }
        if self.position(name).is_some_and(|other| other != index) {
            return Err(crate::i18n::tf!("There's a list called {name} already."));
        }
        if let Some(list) = self.lists.get_mut(index) {
            list.name = name.to_string();
        }
        Ok(())
    }

    /// Deletes a list: its changes go to the first (the default) list. The default list can't be deleted, nor a list
    /// that's put aside (bring it back or throw it away first).
    pub fn delete(&mut self, index: usize) -> Result<(), String> {
        if index == 0 {
            return Err(crate::i18n::tr("The first list is where changes go when a list is deleted, so it stays.").to_string());
        }
        let Some(list) = self.lists.get(index) else { return Ok(()) };
        if list.aside.is_some() {
            return Err(crate::i18n::tr("This list is put aside: bring it back, or throw it away, first.").to_string());
        }
        let gone = self.lists.remove(index);
        self.lists[0].changes.extend(gone.changes);
        self.active = match self.active.cmp(&index) {
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => self.active - 1,
            std::cmp::Ordering::Less => self.active,
        };
        self.tidy();
        Ok(())
    }

    /// Lists that take part: not those put aside.
    fn live(&self) -> impl Iterator<Item = (usize, &List)> {
        self.lists.iter().enumerate().filter(|(_, l)| l.aside.is_none())
    }

    /// Removes what's said twice: a file held by two lists (the first keeps it), and a stretch in the list that holds
    /// the whole file anyway.
    pub fn tidy(&mut self) {
        let mut seen: Vec<String> = Vec::new();
        for list in self.lists.iter_mut().filter(|l| l.aside.is_none()) {
            list.changes.retain(|c| c.stretch.is_some() || {
                let new = !seen.contains(&c.path);
                if new {
                    seen.push(c.path.clone());
                }
                new
            });
        }
        for i in 0..self.lists.len() {
            if self.lists[i].aside.is_some() {
                continue;
            }
            let held: Vec<String> = self.lists[i].changes.iter().filter(|c| c.stretch.is_none()).map(|c| c.path.clone()).collect();
            self.lists[i].changes.retain(|c| c.stretch.is_none() || !held.contains(&c.path));
        }
    }

    // ---------- Where each change is ----------

    /// The list that holds a whole file (its changes outside any stretch kept apart in another list).
    pub fn file_owner(&self, path: &str) -> Option<usize> {
        self.live().find(|(_, l)| l.changes.iter().any(|c| c.path == path && c.stretch.is_none())).map(|(i, _)| i)
    }

    pub fn has_stretches(&self, path: &str) -> bool {
        self.live().any(|(_, l)| l.changes.iter().any(|c| c.path == path && c.stretch.is_some()))
    }

    /// Which list each of a file's changed stretches is in, given the stretches as the file has them now; the ones
    /// kept are followed to where they are (by text first, then by place), and the ones that are no longer there
    /// (committed, undone) are let go. A stretch nobody has is in the list that holds the file, or the active one.
    pub fn owners(&mut self, path: &str, hunks: &[Hunk]) -> Vec<usize> {
        let candidates: Vec<(usize, usize)> = self.live().flat_map(|(l, list)| list.changes.iter().enumerate().filter(|(_, c)| c.path == path && c.stretch.is_some()).map(move |(c, _)| (l, c))).collect();
        let mut used = vec![false; candidates.len()];
        let mut found: Vec<Option<usize>> = vec![None; hunks.len()];
        for pass in 0..4 {
            for (n, hunk) in hunks.iter().enumerate() {
                if found[n].is_some() {
                    continue;
                }
                let best = candidates
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !used[*k])
                    .filter(|(_, (l, c))| {
                        let Some(s) = &self.lists[*l].changes[*c].stretch else { return false };
                        match pass {
                            0 => s.old == hunk.old_lines && s.new == hunk.new_lines,
                            1 => s.new == hunk.new_lines && !hunk.new_lines.is_empty(),
                            2 => s.old == hunk.old_lines && !hunk.old_lines.is_empty(),
                            _ => s.overlaps(hunk),
                        }
                    })
                    .min_by_key(|(_, (l, c))| self.lists[*l].changes[*c].stretch.as_ref().map_or(0, |s| s.at.abs_diff(hunk.new_start)))
                    .map(|(k, _)| k);
                if let Some(k) = best {
                    used[k] = true;
                    let (l, c) = candidates[k];
                    self.lists[l].changes[c].stretch = Some(Stretch::of(hunk));
                    found[n] = Some(l);
                }
            }
        }
        let mut gone: Vec<(usize, usize)> = candidates.iter().zip(&used).filter(|(_, u)| !**u).map(|(k, _)| *k).collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for (l, c) in gone {
            self.lists[l].changes.remove(c);
        }
        let rest = self.file_owner(path).unwrap_or(self.active);
        found.into_iter().map(|f| f.unwrap_or(rest)).collect()
    }

    /// Makes the lists agree with the files that are changed now (their paths in the repository): changes in files
    /// that aren't any more (committed, thrown away) are let go, and a changed file in no list is put in the one
    /// `claimed` names for it (an agent's own list), or the active one.
    pub fn settle(&mut self, changed: &[String], claimed: &dyn Fn(&str) -> Option<String>) {
        for list in self.lists.iter_mut().filter(|l| l.aside.is_none()) {
            list.changes.retain(|c| changed.contains(&c.path));
        }
        for path in changed {
            if self.file_owner(path).is_some() {
                continue;
            }
            let to = match claimed(path) {
                Some(name) => self.position(&name).filter(|i| self.lists[*i].aside.is_none()).or_else(|| self.add(&name).ok()),
                None => None,
            };
            let to = to.unwrap_or(self.active);
            self.lists[to].changes.push(Change { path: path.clone(), stretch: None });
        }
    }

    /// A whole file moved to a list: all its changes go there, stretches kept apart or not.
    pub fn move_file(&mut self, path: &str, to: usize) {
        for list in self.lists.iter_mut().filter(|l| l.aside.is_none()) {
            list.changes.retain(|c| c.path != path);
        }
        if let Some(list) = self.lists.get_mut(to) {
            list.changes.push(Change { path: path.to_string(), stretch: None });
        }
    }

    /// One stretch of a file moved to a list, the file's other changes staying where they were.
    pub fn move_stretch(&mut self, path: &str, hunk: &Hunk, to: usize) {
        if self.file_owner(path).is_none() {
            let active = self.active;
            self.lists[active].changes.push(Change { path: path.to_string(), stretch: None });
        }
        // Whatever held this stretch lets it go: the exact one, or failing that the one it overlaps.
        let mut at: Option<(usize, usize)> = None;
        for exact in [true, false] {
            at = self
                .live()
                .flat_map(|(l, list)| list.changes.iter().enumerate().filter(|(_, c)| c.path == path).filter_map(move |(i, c)| c.stretch.as_ref().map(|s| (l, i, s))))
                .filter(|(_, _, s)| if exact { s.old == hunk.old_lines && s.new == hunk.new_lines } else { s.overlaps(hunk) })
                .min_by_key(|(_, _, s)| s.at.abs_diff(hunk.new_start))
                .map(|(l, i, _)| (l, i));
            if at.is_some() {
                break;
            }
        }
        if let Some((l, i)) = at {
            self.lists[l].changes.remove(i);
        }
        if self.file_owner(path) != Some(to) {
            self.lists[to].changes.push(Change { path: path.to_string(), stretch: Some(Stretch::of(hunk)) });
        }
    }
}

// ---------- Who is changing what ----------

/// Agents' claims on files and folders, for the sessions given a list of their own: (what, whose list, when).
static CLAIMS: Mutex<Vec<(PathBuf, String, Instant)>> = Mutex::new(Vec::new());
const CLAIM_LIFE: Duration = Duration::from_secs(180);

/// An agent session with a list of its own is about to change this file, or the files in this folder.
pub fn note_claim(path: &Path, list: &str) {
    if let Ok(mut claims) = CLAIMS.lock() {
        claims.retain(|c| c.2.elapsed() < CLAIM_LIFE && !(c.0 == path));
        claims.push((path.to_path_buf(), list.to_string(), Instant::now()));
    }
}

/// The list an agent has a claim for on a file (the nearest claim, its own or its folder's).
pub fn claimed_list(root: &Path, relative: &str) -> Option<String> {
    let full = root.join(relative);
    let claims = CLAIMS.lock().ok()?;
    claims.iter().filter(|c| c.2.elapsed() < CLAIM_LIFE && full.starts_with(&c.0)).max_by_key(|c| c.0.components().count()).map(|c| c.1.clone())
}

// ---------- Files as they are ----------

/// One changed file as it is: the last commit's bytes and the working file's (None where it isn't there).
pub struct FileState {
    pub path: String,
    pub base: Option<Vec<u8>>,
    pub work: Option<Vec<u8>>,
}

impl FileState {
    pub fn read(root: &Path, path: &str) -> FileState {
        FileState { path: path.to_string(), base: git::file_at(root, "HEAD", path), work: std::fs::read(root.join(path)).ok() }
    }

    /// For a file that can be handled a stretch at a time (text in both versions): the lines of each and the stretches.
    pub fn parts(&self) -> Option<(Lines, Lines, Vec<Hunk>)> {
        let (base, work) = (self.base.as_ref()?, self.work.as_ref()?);
        let text = |b: &[u8]| std::str::from_utf8(b).is_ok() && !b.contains(&0);
        if !text(base) || !text(work) {
            return None;
        }
        let (old, new) = (Lines::from_bytes(base), Lines::from_bytes(work));
        let hunks = git::hunks(&old.text, &new.text);
        Some((old, new, hunks))
    }
}

/// The file with some of its changed stretches taken (`take[n]` for the nth), the others left as the last commit had
/// them; every line keeps the ending it has where it comes from.
pub fn mixed(old: &Lines, new: &Lines, hunks: &[Hunk], take: &[bool]) -> Lines {
    let mut picks: Vec<Pick> = Vec::new();
    let mut at = 0;
    for (hunk, take) in hunks.iter().zip(take) {
        picks.extend((at..hunk.old_start).map(Pick::Old));
        if *take {
            picks.extend((hunk.new_start..hunk.new_start + hunk.new_lines.len()).map(Pick::New));
        } else {
            picks.extend((hunk.old_start..hunk.old_start + hunk.old_lines.len()).map(Pick::Old));
        }
        at = hunk.old_start + hunk.old_lines.len();
    }
    picks.extend((at..old.text.len()).map(Pick::Old));
    Lines::picked(&picks, old, new).ending_like(old)
}

// ---------- Committing a list ----------

/// What to put in the next commit for a file.
#[derive(Clone, Debug)]
pub enum Staging {
    /// All of it, as it is (a new file, a deletion, a file all in the list).
    Whole(String),
    /// Some of it: the file as the commit should have it.
    Part(String, Lines),
}

impl Staging {
    pub fn path(&self) -> &str {
        match self {
            Staging::Whole(p) | Staging::Part(p, _) => p,
        }
    }
}

/// What staging a list's changes means, file by file.
pub fn staging_for(lists: &mut ChangeLists, list: usize, files: &[FileState]) -> Vec<Staging> {
    let mut out = Vec::new();
    for file in files {
        if lists.has_stretches(&file.path)
            && let Some((old, new, hunks)) = file.parts()
        {
            let take: Vec<bool> = lists.owners(&file.path, &hunks).into_iter().map(|o| o == list).collect();
            if take.iter().all(|t| *t) {
                out.push(Staging::Whole(file.path.clone()));
            } else if take.iter().any(|t| *t) {
                out.push(Staging::Part(file.path.clone(), mixed(&old, &new, &hunks, &take)));
            }
        } else if lists.file_owner(&file.path) == Some(list) {
            out.push(Staging::Whole(file.path.clone()));
        }
    }
    out
}

/// Commits exactly these changes, and leaves everything else as it was: what was staged before is staged again
/// after (a file that was both staged before and is in the commit keeps only what the commit left of it), and the
/// files themselves are never touched. If the commit doesn't happen, the index is put back whole.
pub fn commit_staging(root: &Path, born: bool, staging: &[Staging], message: &str) -> Result<String, String> {
    // The index as it is, to put back.
    let before_paths: Vec<String> = if born { git::run(root, &["diff-index", "--cached", "--name-only", "-z", "--no-renames", "HEAD"])? } else { git::run(root, &["ls-files", "-z"])? }.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect();
    let tree = git::run(root, &["write-tree"])?.trim().to_string();
    let head_before = if born { git::run(root, &["rev-parse", "HEAD"]).ok().map(|h| h.trim().to_string()) } else { None };
    let result = (|| {
        git::run(root, if born { &["reset", "-q"] } else { &["read-tree", "--empty"] })?;
        for each in staging {
            match each {
                Staging::Whole(path) => git::stage(root, std::slice::from_ref(path))?,
                Staging::Part(path, lines) => git::stage_lines(root, path, lines)?,
            }
        }
        git::commit(root, message, false)
    })();
    match result {
        Err(problem) => {
            let _ = git::run(root, &["read-tree", &tree]);
            Err(problem)
        }
        Ok(said) => {
            let committed: Vec<&str> = staging.iter().map(Staging::path).collect();
            let again: Vec<String> = before_paths.into_iter().filter(|p| !committed.contains(&p.as_str())).collect();
            restore_index_entries(root, &tree, &again)?;
            let partly: Vec<&str> = staging.iter().filter_map(|s| if let Staging::Part(path, _) = s { Some(path.as_str()) } else { None }).collect();
            restore_beyond_list(root, &tree, head_before.as_deref(), &partly)?;
            Ok(said.lines().next().unwrap_or_default().to_string())
        }
    }
}

/// For files committed in part: the index gets what was staged of them before, with the list's own lines (now in
/// the commit) merged in, so that what's staged afterwards is only what was staged beyond the list.
fn restore_beyond_list(root: &Path, tree: &str, before: Option<&str>, paths: &[&str]) -> Result<(), String> {
    let Some(before) = before else { return Ok(()) };
    let Some(folder) = git::own_folder(root).map(|f| f.join("merging-index")) else { return Ok(()) };
    let mut input: Vec<u8> = Vec::new();
    for path in paths {
        let Some(staged) = git::file_at(root, tree, path) else { continue };
        let Some(base) = git::file_at(root, before, path) else { continue };
        let Some(committed) = git::file_at(root, "HEAD", path) else { continue };
        if staged == base || staged == committed {
            continue;
        }
        let listing = git::run(root, &["ls-tree", "-z", tree, "--", path])?;
        let Some(mode) = listing.split(' ').next().filter(|m| !m.is_empty()) else { continue };
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for (name, bytes) in [("current", &staged), ("base", &base), ("with", &committed)] {
            std::fs::write(folder.join(name), bytes).map_err(|e| e.to_string())?;
        }
        let merged = git::merge_files(root, &folder.join("current"), &folder.join("base"), &folder.join("with"));
        let _ = std::fs::remove_dir_all(&folder);
        // Where the two clash, what was staged stays as it was.
        let bytes = match merged {
            Ok((bytes, false)) => bytes,
            _ => staged,
        };
        let sha = git::run_with_input(root, &["hash-object", "-w", "--stdin"], &bytes)?.trim().to_string();
        input.extend_from_slice(format!("{mode} {sha}\t{path}\0").as_bytes());
    }
    if input.is_empty() {
        return Ok(());
    }
    git::run_with_input(root, &["update-index", "-z", "--index-info"], &input).map(|_| ())
}

/// Sets these paths in the index as a tree had them (and out of it where the tree hadn't them).
fn restore_index_entries(root: &Path, tree: &str, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut args = vec!["ls-tree", "-r", "-z", tree, "--"];
    args.extend(paths.iter().map(String::as_str));
    let listing = git::run(root, &args)?;
    let zeros = "0".repeat(tree.len());
    let mut input: Vec<u8> = Vec::new();
    for path in paths {
        let entry = listing.split('\0').find_map(|line| {
            let (meta, name) = line.split_once('\t')?;
            let mut parts = meta.split(' ');
            let (mode, _kind, sha) = (parts.next()?, parts.next()?, parts.next()?);
            (name == path).then(|| format!("{mode} {sha}"))
        });
        input.extend_from_slice(format!("{}\t{path}\0", entry.unwrap_or_else(|| format!("0 {zeros}"))).as_bytes());
    }
    git::run_with_input(root, &["update-index", "-z", "--index-info"], &input).map(|_| ())
}

// ---------- Putting a list aside ----------

/// One file's part in a list put aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Changed,
    Added,
    Deleted,
}

pub struct AsideFile {
    pub path: String,
    pub kind: Kind,
    /// The last commit's bytes (empty for an added file), and the same with the list's changes made.
    pub base: Vec<u8>,
    pub with: Vec<u8>,
    /// What the working file becomes: None for a file that goes.
    pub remaining: Option<Vec<u8>>,
}

/// The files a list holds, ready to be put aside. Stretches of a changed file in the list become stretches in its
/// entries (so they're found again, whatever else has been changed in the file, once they're back).
pub fn aside_for(lists: &mut ChangeLists, list: usize, files: &[FileState]) -> Vec<AsideFile> {
    let mut out = Vec::new();
    let mut kept: Vec<Change> = Vec::new();
    for file in files {
        let hunks = if lists.has_stretches(&file.path) { file.parts() } else { None };
        if let Some((old, new, hunks)) = hunks {
            let owners = lists.owners(&file.path, &hunks);
            let mine: Vec<bool> = owners.iter().map(|o| *o == list).collect();
            if mine.iter().any(|t| *t) {
                let theirs: Vec<bool> = mine.iter().map(|t| !t).collect();
                for (hunk, _) in hunks.iter().zip(&mine).filter(|(_, m)| **m) {
                    kept.push(Change { path: file.path.clone(), stretch: Some(Stretch::of(hunk)) });
                }
                out.push(AsideFile { path: file.path.clone(), kind: Kind::Changed, base: file.base.clone().unwrap_or_default(), with: mixed(&old, &new, &hunks, &mine).to_bytes(), remaining: Some(mixed(&old, &new, &hunks, &theirs).to_bytes()) });
            }
            continue;
        }
        if lists.file_owner(&file.path) != Some(list) {
            continue;
        }
        // A whole file; as stretches too, when it's text, so it's found again among the file's other changes.
        let entry = match (&file.base, &file.work) {
            (None, Some(work)) => AsideFile { path: file.path.clone(), kind: Kind::Added, base: Vec::new(), with: work.clone(), remaining: None },
            (Some(base), None) => AsideFile { path: file.path.clone(), kind: Kind::Deleted, base: base.clone(), with: Vec::new(), remaining: Some(base.clone()) },
            (Some(base), Some(work)) => AsideFile { path: file.path.clone(), kind: Kind::Changed, base: base.clone(), with: work.clone(), remaining: Some(base.clone()) },
            (None, None) => continue,
        };
        if entry.kind == Kind::Changed
            && let Some((_, _, hunks)) = file.parts()
        {
            kept.extend(hunks.iter().map(|h| Change { path: file.path.clone(), stretch: Some(Stretch::of(h)) }));
        } else {
            kept.push(Change { path: file.path.clone(), stretch: None });
        }
        out.push(entry);
    }
    lists.lists[list].changes = kept;
    out
}

fn manifest_line(n: usize, file: &AsideFile) -> String {
    let kind = match file.kind {
        Kind::Changed => 'M',
        Kind::Added => 'A',
        Kind::Deleted => 'D',
    };
    format!("{n}\t{kind}\t{}\n", file.path)
}

/// Writes the patch for these files into `folder` (made if need be), then takes their changes out of the working
/// files and out of the index, so the files are as the last commit has them, apart from what's in other lists.
pub fn put_aside(root: &Path, folder: &Path, files: &[AsideFile], born: bool) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    for (n, file) in files.iter().enumerate() {
        manifest.push_str(&manifest_line(n, file));
        std::fs::write(folder.join(format!("{n}.base")), &file.base).map_err(|e| e.to_string())?;
        std::fs::write(folder.join(format!("{n}.with")), &file.with).map_err(|e| e.to_string())?;
    }
    std::fs::write(folder.join("manifest.txt"), manifest).map_err(|e| e.to_string())?;
    // Out of the index too, a file at a time: a new file that was never in it is no matter.
    for file in files {
        let _ = git::unstage(root, std::slice::from_ref(&file.path), born);
    }
    for file in files {
        let target = root.join(&file.path);
        match &file.remaining {
            Some(bytes) => {
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
            }
            None => {
                let _ = std::fs::remove_file(&target);
            }
        }
    }
    Ok(())
}

/// Puts a list's changes back into the working files from the patch in `folder`, changing nothing at all (and saying
/// which files clash) if any change can't be made where the file is now. Returns the files written.
pub fn bring_back(root: &Path, folder: &Path) -> Result<Vec<String>, String> {
    let manifest = std::fs::read_to_string(folder.join("manifest.txt")).map_err(|e| e.to_string())?;
    let mut writes: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let mut clashes: Vec<String> = Vec::new();
    let mut names = Vec::new();
    for line in manifest.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(n), Some(kind), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let base = std::fs::read(folder.join(format!("{n}.base"))).map_err(|e| e.to_string())?;
        let with = std::fs::read(folder.join(format!("{n}.with"))).map_err(|e| e.to_string())?;
        let target = root.join(path);
        let current = std::fs::read(&target).ok();
        names.push(path.to_string());
        match (kind, current) {
            ("A", None) => writes.push((target, Some(with))),
            ("A", Some(now)) if now == with => {}
            ("D", None) => {}
            ("D", Some(now)) if now == base => writes.push((target, None)),
            ("M", Some(now)) => {
                if now == base {
                    writes.push((target, Some(with)));
                } else if now != with {
                    let (merged, clashed) = merge_bytes(root, folder, &now, &base, &with)?;
                    if clashed {
                        clashes.push(path.to_string());
                    } else {
                        writes.push((target, Some(merged)));
                    }
                }
            }
            _ => clashes.push(path.to_string()),
        }
    }
    if !clashes.is_empty() {
        return Err(crate::i18n::tf!("These files have changed where the list's changes were, so nothing was brought back: {}", clashes.join(", ")));
    }
    for (target, bytes) in writes {
        match bytes {
            Some(bytes) => {
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
            }
            None => {
                let _ = std::fs::remove_file(&target);
            }
        }
    }
    Ok(names)
}

/// Three-way merge of bytes, through Git's own merge (files in the patch's folder hold the three versions).
fn merge_bytes(root: &Path, folder: &Path, current: &[u8], base: &[u8], with: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let work = folder.join("merging");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let files = [("current", current), ("base", base), ("with", with)];
    for (name, bytes) in files {
        std::fs::write(work.join(name), bytes).map_err(|e| e.to_string())?;
    }
    let result = git::merge_files(root, &work.join("current"), &work.join("base"), &work.join("with"));
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The folder a list's patch is kept in.
pub fn aside_folder(root: &Path, id: &str) -> Option<PathBuf> {
    git::own_folder(root).map(|f| f.join("aside").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old_start: usize, old: &[&str], new_start: usize, new: &[&str]) -> Hunk {
        Hunk { old_start, old_lines: old.iter().map(|s| s.to_string()).collect(), new_start, new_lines: new.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn lists_survive_being_saved_and_read() {
        let mut lists = ChangeLists::default();
        let fix = lists.add("Fix").unwrap();
        lists.lists[fix].message = "A \"quoted\"\nmessage".into();
        lists.move_stretch("a.php", &hunk(1, &["x"], 1, &["y"]), fix);
        lists.active = fix;
        let again = ChangeLists::from_json(&lists.to_json()).unwrap();
        assert_eq!(again, lists);
        assert!(lists.add("Fix").is_err() && lists.add("  ").is_err());
    }

    #[test]
    fn a_stretch_is_followed_by_its_text_when_lines_are_added_above() {
        let mut lists = ChangeLists::default();
        let fix = lists.add("Fix").unwrap();
        lists.move_stretch("a.php", &hunk(10, &["old"], 10, &["new"]), fix);
        // The file is edited above: the same change is now at line 14, and a new one is above it.
        let found = lists.owners("a.php", &[hunk(2, &[], 2, &["added"]), hunk(10, &["old"], 14, &["new"])]);
        assert_eq!(found, [0, fix]);
        assert_eq!(lists.lists[fix].changes.iter().find_map(|c| c.stretch.as_ref()).unwrap().at, 14);
        // Edited inside, it's still the same stretch (by place); committed or undone, it's let go.
        assert_eq!(lists.owners("a.php", &[hunk(10, &["old"], 14, &["newer"])]), [fix]);
        assert_eq!(lists.owners("a.php", &[]), Vec::<usize>::new());
        assert!(!lists.has_stretches("a.php"));
    }

    #[test]
    fn deleting_a_list_gives_its_changes_to_the_default_and_the_default_stays() {
        let mut lists = ChangeLists::default();
        let fix = lists.add("Fix").unwrap();
        lists.active = fix;
        lists.settle(&["a.txt".into(), "b.txt".into()], &|_| None);
        assert_eq!(lists.file_owner("a.txt"), Some(fix));
        lists.delete(fix).unwrap();
        assert_eq!((lists.active, lists.file_owner("a.txt"), lists.file_owner("b.txt")), (0, Some(0), Some(0)));
        assert!(lists.delete(0).is_err());
    }

    #[test]
    fn a_file_in_no_list_goes_to_the_active_one_or_the_agents() {
        let mut lists = ChangeLists::default();
        lists.settle(&["a".into(), "b".into()], &|p| (p == "b").then(|| "Claude".to_string()));
        assert_eq!((lists.file_owner("a"), lists.file_owner("b")), (Some(0), Some(1)));
        assert_eq!(lists.lists[1].name, "Claude");
        // A file that's no longer changed leaves its list.
        lists.settle(&["a".into()], &|_| None);
        assert_eq!(lists.file_owner("b"), None);
    }

    #[test]
    fn mixed_takes_only_the_chosen_stretches_and_keeps_endings() {
        let old = Lines::from_bytes(b"1\r\n2\n3\r\n4\n5\r\n");
        let new = Lines::from_bytes(b"1\r\nX2\n3\r\n4\nY5\r\n");
        let hunks = git::hunks(&old.text, &new.text);
        assert_eq!(hunks.len(), 2);
        assert_eq!(mixed(&old, &new, &hunks, &[true, false]).to_bytes(), b"1\r\nX2\n3\r\n4\n5\r\n");
        assert_eq!(mixed(&old, &new, &hunks, &[false, true]).to_bytes(), b"1\r\n2\n3\r\n4\nY5\r\n");
    }
}
