//! Checkpoints of a project's files, so that an agent's turn can be taken back.
//!
//! Each project gets a **shadow Git repository** in Limoniter's data folder: its own git directory, with the
//! project as its work tree. At the start of every turn the whole work tree is committed there (honouring the
//! project's `.gitignore`), so changes made by shell commands, by Codex and by the person in between are all kept,
//! not just the edits a tool announces. The project's own `.git` is never touched: Git skips a work tree's `.git`,
//! and nothing here runs a command inside it.
//!
//! A project too big to snapshot quickly is skipped with a plain note, and checkpoints of projects not used for a
//! while are cleaned up.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How big a project may be before it isn't snapshotted: each turn would wait too long.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    pub files: usize,
    pub bytes: u64,
    /// The most time looking at the size may take.
    pub looking: Duration,
}

impl Default for Limit {
    fn default() -> Self {
        Limit { files: 20_000, bytes: 500 * 1024 * 1024, looking: Duration::from_secs(4) }
    }
}

/// What turning back to a checkpoint would do to the files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Files that are there now and were different then: put back as they were.
    pub change: Vec<String>,
    /// Files that were there then and have gone: made again.
    pub create: Vec<String>,
    /// Files made since: taken away.
    pub delete: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.change.is_empty() && self.create.is_empty() && self.delete.is_empty()
    }
}

/// Why no checkpoint was made.
#[derive(Clone, Debug, PartialEq)]
pub enum Skip {
    /// Too big to do quickly; the words say so.
    TooBig(String),
    Failed(String),
}

impl Skip {
    pub fn words(&self) -> &str {
        match self {
            Skip::TooBig(s) | Skip::Failed(s) => s,
        }
    }
}

/// The files Git said it couldn't read, from what `git add --ignore-errors` wrote: "error: unable to index file
/// 'pdfview'" for each.
fn unreadable(said: &str) -> Vec<String> {
    said.lines().filter_map(|line| line.trim().strip_prefix("error: unable to index file '").and_then(|rest| rest.strip_suffix('\''))).map(str::to_string).collect()
}

#[cfg(test)]
pub(crate) fn unreadable_for_tests(said: &str) -> Vec<String> {
    unreadable(said)
}

pub struct Checkpoints {
    git_dir: PathBuf,
    project: PathBuf,
    limit: Limit,
    /// The project was found too big, and isn't looked at again this session.
    too_big: AtomicBool,
}

/// The folder all projects' checkpoints are kept in.
pub fn root() -> Option<PathBuf> {
    crate::settings::data_folder().map(|d| d.join("checkpoints"))
}

/// A folder name for a project: its own name, and a hash of where it is, so two with the same name are apart.
fn key_of(project: &Path) -> String {
    use sha1::{Digest, Sha1};
    let whole = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    let hash = Sha1::digest(whole.to_string_lossy().as_bytes());
    let name: String = whole.file_name().map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect()).unwrap_or_default();
    format!("{name}-{}", hash.iter().take(6).map(|b| format!("{b:02x}")).collect::<String>())
}

impl Checkpoints {
    /// The checkpoints of a project, in Limoniter's data folder; none if there's no Git program to make them with.
    pub fn for_project(project: &Path) -> Option<Self> {
        crate::git::program()?;
        Some(Self::in_folder(&root()?.join(key_of(project)), project))
    }

    pub fn in_folder(git_dir: &Path, project: &Path) -> Self {
        Checkpoints { git_dir: git_dir.to_path_buf(), project: project.to_path_buf(), limit: Limit::default(), too_big: AtomicBool::new(false) }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_limit(mut self, limit: Limit) -> Self {
        self.limit = limit;
        self
    }

    fn git(&self) -> std::process::Command {
        let mut command = crate::platform::command(crate::git::program().unwrap_or_else(|| PathBuf::from("git")));
        command.arg("--git-dir").arg(&self.git_dir).arg("--work-tree").arg(&self.project).current_dir(&self.project);
        // Files are kept exactly as they are: no line-ending changes, no names in quotes, no maintenance running on
        // its own behind the person's back.
        command.args(["-c", "core.quotepath=off", "-c", "core.autocrlf=false", "-c", "core.safecrlf=false", "-c", "gc.autoDetach=false", "-c", "user.name=Limoniter", "-c", "user.email=limoniter@localhost", "-c", "core.fsmonitor=false"]);
        command.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
        // Git's own words in English, so the files it couldn't read can be picked out of them.
        command.env("LANGUAGE", "C").env("LC_MESSAGES", "C");
        command.stdin(Stdio::null());
        command
    }

    /// Adds the whole work tree to the checkpoint's index, leaving out any file Git can't read rather than keeping
    /// nothing: on Windows, a Linux link in a project on a WSL share (\\wsl.localhost\…) is listed but can't be
    /// opened. Those it left out are named.
    fn add_all(&self) -> Result<Vec<String>, String> {
        let output = self.git().args(["add", "-A", "--ignore-errors"]).output().map_err(|e| crate::i18n::tf!("Git couldn't be started: {e}"))?;
        if output.status.success() {
            return Ok(Vec::new());
        }
        let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let left_out = unreadable(&said);
        if left_out.is_empty() { Err(if said.is_empty() { "git add failed.".to_string() } else { said }) } else { Ok(left_out) }
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let output = self.git().args(args).output().map_err(|e| crate::i18n::tf!("Git couldn't be started: {e}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if said.is_empty() { format!("git {} failed.", args.first().unwrap_or(&"")) } else { said })
        }
    }

    fn ensure(&self) -> Result<(), String> {
        if self.git_dir.join("HEAD").is_file() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.git_dir).map_err(|e| e.to_string())?;
        // An empty template: no sample hooks, nothing from the person's own Git setup is run.
        self.run(&["init", "--quiet", "--template="]).map(|_| ())
    }

    /// The files of a Git repository inside the project, listed by that repository itself (so its own `.gitignore`
    /// counts), as paths from the project; and those of any repository inside that one, and so on.
    fn nested_files(&self, folder: &str, out: &mut Vec<String>, depth: usize) {
        let mut command = crate::platform::command(crate::git::program().unwrap_or_else(|| PathBuf::from("git")));
        command.current_dir(self.project.join(folder)).args(["-c", "core.quotepath=off", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]);
        command.env("GIT_OPTIONAL_LOCKS", "0").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE").stdin(Stdio::null());
        let Ok(listing) = command.output() else { return };
        for name in listing.stdout.split(|&b| b == 0).filter(|n| !n.is_empty()) {
            let path = format!("{folder}{}", String::from_utf8_lossy(name));
            match path.strip_suffix('/') {
                Some(inner) if depth < 4 => self.nested_files(&format!("{inner}/"), out, depth + 1),
                Some(_) => {}
                None => out.push(path),
            }
        }
    }

    /// Whether the project is small enough, looking at it for no longer than the limit allows. Says the files of the
    /// repositories inside it that the checkpoint doesn't hold yet.
    fn small_enough(&self) -> Result<Vec<String>, Skip> {
        let words = |limit: &Limit| crate::i18n::tf!("This project is too big to keep checkpoints of (more than {} files or {} MB), so this turn can't be rewound.", limit.files, limit.bytes / (1024 * 1024));
        if self.too_big.load(Ordering::Relaxed) {
            return Err(Skip::TooBig(words(&self.limit)));
        }
        let began = Instant::now();
        let listing = self.git().args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().map_err(|e| Skip::Failed(e.to_string()))?;
        if !listing.status.success() {
            return Err(Skip::Failed(String::from_utf8_lossy(&listing.stderr).trim().to_string()));
        }
        // A repository inside the project (a folder project holding `app/`, a repository of its own) is listed as its
        // folder alone, which Git would keep as one entry and never look into: its files are listed by it instead.
        let mut names: Vec<String> = Vec::new();
        let mut nested: Vec<String> = Vec::new();
        for name in listing.stdout.split(|&b| b == 0).filter(|n| !n.is_empty()) {
            let name = String::from_utf8_lossy(name).into_owned();
            if name.ends_with('/') {
                self.nested_files(&name, &mut nested, 0);
            } else {
                names.push(name);
            }
        }
        let mut bytes = 0u64;
        let mut count = 0usize;
        for name in names.iter().chain(&nested) {
            count += 1;
            let path = self.project.join(name);
            bytes += std::fs::symlink_metadata(&path).map(|m| m.len()).unwrap_or(0);
            if count > self.limit.files || bytes > self.limit.bytes || began.elapsed() > self.limit.looking {
                self.too_big.store(true, Ordering::Relaxed);
                return Err(Skip::TooBig(words(&self.limit)));
            }
        }
        Ok(nested)
    }

    /// Commits the whole of the project as it is now (but any file Git can't read), and says the commit. When it
    /// can't, says why in words for the person: the message goes to the agent all the same.
    pub fn snapshot(&self, label: &str) -> Result<String, Skip> {
        self.snapshot_inner(label).map_err(|skip| match skip {
            Skip::Failed(said) => Skip::Failed(crate::i18n::tf!("No checkpoint of the files was kept for this turn, so it can't be rewound; the message went as usual. Git said: {said}")),
            too_big => too_big,
        })
    }

    fn snapshot_inner(&self, label: &str) -> Result<String, Skip> {
        self.ensure().map_err(Skip::Failed)?;
        let nested = self.small_enough()?;
        let _ = std::fs::write(self.git_dir.join("used"), b"");
        // Once a nested repository's files are in the checkpoint's index, `add -A` keeps them up to date as it does
        // the rest (changed, new and removed files alike).
        if !nested.is_empty() {
            let mut names = Vec::new();
            for name in &nested {
                names.extend_from_slice(name.as_bytes());
                names.push(0);
            }
            self.with_input(&["update-index", "--add", "-z", "--stdin"], &names).map_err(Skip::Failed)?;
        }
        self.add_all().map_err(Skip::Failed)?;
        let tree = self.run(&["write-tree"]).map_err(Skip::Failed)?.trim().to_string();
        let parent = self.run(&["rev-parse", "-q", "--verify", "HEAD"]).ok().map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        let mut args = vec!["commit-tree", tree.as_str()];
        if let Some(parent) = &parent {
            args.extend(["-p", parent]);
        }
        args.extend(["-m", label]);
        let commit = self.run(&args).map_err(Skip::Failed)?.trim().to_string();
        self.run(&["update-ref", "HEAD", &commit]).map_err(Skip::Failed)?;
        Ok(commit)
    }

    /// What going back to `commit` would do to the project's files right now.
    pub fn plan(&self, commit: &str) -> Result<Plan, String> {
        self.ensure()?;
        self.add_all()?;
        let now = self.run(&["write-tree"])?.trim().to_string();
        let listing = self.run(&["diff-tree", "-r", "-z", "--name-status", "--no-renames", &now, commit])?;
        let mut plan = Plan::default();
        let mut parts = listing.split('\0').filter(|p| !p.is_empty());
        while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
            // The change is from now to then: a file only "then" has is one to make again.
            match status.chars().next() {
                Some('A') => plan.create.push(path.to_string()),
                Some('D') => plan.delete.push(path.to_string()),
                _ => plan.change.push(path.to_string()),
            }
        }
        Ok(plan)
    }

    /// Puts the project's files back as they were at `commit`, and says what was done. Files the checkpoint
    /// doesn't know (those a `.gitignore` leaves out) are left alone.
    pub fn restore(&self, commit: &str) -> Result<Plan, String> {
        let plan = self.plan(commit)?;
        let safe = |path: &str| !path.is_empty() && Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        for path in plan.delete.iter().filter(|p| safe(p)) {
            let full = self.project.join(path);
            std::fs::remove_file(&full).map_err(|e| crate::i18n::tf!("{} couldn't be removed: {}", path, e))?;
            // A folder the removal left empty goes too, up to the project's own.
            let mut at = full.parent().map(Path::to_path_buf);
            while let Some(dir) = at.filter(|d| d != &self.project && d.starts_with(&self.project)) {
                if std::fs::remove_dir(&dir).is_err() {
                    break;
                }
                at = dir.parent().map(Path::to_path_buf);
            }
        }
        let back: Vec<&String> = plan.change.iter().chain(&plan.create).filter(|p| safe(p)).collect();
        if !back.is_empty() {
            let mut names = String::new();
            for path in back {
                names.push_str(":(literal)");
                names.push_str(path);
                names.push('\0');
            }
            self.with_input(&["checkout", commit, "--pathspec-from-file=-", "--pathspec-file-nul", "--quiet"], names.as_bytes())?;
        }
        Ok(plan)
    }

    fn with_input(&self, args: &[&str], input: &[u8]) -> Result<(), String> {
        use std::io::Write;
        let mut child = self.git().args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).map_err(|e| e.to_string())?;
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_string()) }
    }
}

/// Takes away the checkpoints of projects not used for `older_than`. Returns how many were removed.
pub fn clean_up(root: &Path, older_than: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let last = std::fs::metadata(path.join("used")).or_else(|_| std::fs::metadata(&path)).and_then(|m| m.modified()).unwrap_or(SystemTime::now());
        if path.join("HEAD").is_file() && SystemTime::now().duration_since(last).is_ok_and(|age| age > older_than) && std::fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// How long checkpoints are kept after the project was last worked on with an agent.
pub const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);

#[cfg(test)]
#[path = "agent_checkpoint_tests.rs"]
mod tests;
