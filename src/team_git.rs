//! The Git link: envelopes carried by the repository's own remote, so a team that shares one needs nothing else.
//!
//! Each member writes only their own hidden ref, `refs/limoniter/team/<team>/<member>`: a commit with no parent whose
//! tree holds their latest presence, how they joined, and their last seven days of envelopes (at most 500). It's built
//! with Git's plumbing (`hash-object`, `mktree`, `commit-tree`, `update-ref`) and pushed with `--force`, that ref
//! alone, so pushes never conflict. Everyone's are fetched into `refs/limoniter/remote-team/<team>/` and read with
//! `ls-tree` and `cat-file --batch`.
//!
//! None of this touches the person's working tree, index, branches, HEAD or any other ref, runs their hooks, or asks
//! for a password: Git runs with `GIT_TERMINAL_PROMPT=0` (see `git::command`) and signs in with their usual helper.
//! A host that refuses custom refs gets a branch instead, `limoniter-team/<team>/<member>`, and the link says so.

use crate::git;
use crate::team::LinkState;
use crate::team_envelope::GIT_MAX_LEN;
use crate::team_keys::is_id;
use crate::team_link::{Link, LinkKind, Outbox, Received, RECENT_MAX};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The largest parcel Git carries; bigger ones need the team's relay or a direct link.
pub const PARCEL_LIMIT: usize = 2 * 1024 * 1024;

pub struct GitLink {
    repo: PathBuf,
    remote: String,
    team: String,
    me: String,
    /// Through a branch, because the host refused the hidden ref.
    branch: bool,
    /// My envelopes already written into the object database, by sequence number.
    blobs: HashMap<u64, String>,
    /// The tree last pushed, so an unchanged one isn't pushed again.
    pushed_tree: Option<String>,
    /// Each ref's commit when last read, so unchanged refs aren't read again.
    read: HashMap<String, String>,
    /// Envelopes already given, by (place, blob), so each is given once per run.
    given: HashSet<(String, String)>,
    /// What went wrong the last time each way, and when it last all worked.
    push_error: Option<String>,
    fetch_error: Option<String>,
    last: Option<SystemTime>,
}

impl GitLink {
    pub fn new(repo: &Path, remote: &str, team: &str, me: &str, branch: bool) -> GitLink {
        GitLink {
            repo: repo.to_path_buf(),
            remote: remote.to_string(),
            team: team.to_string(),
            me: me.to_string(),
            branch,
            blobs: HashMap::new(),
            pushed_tree: None,
            read: HashMap::new(),
            given: HashSet::new(),
            push_error: None,
            fetch_error: None,
            last: None,
        }
    }

    /// My own ref in this copy: the last tree I built, kept between runs.
    pub fn my_ref(team: &str, me: &str) -> String {
        format!("refs/limoniter/team/{team}/{me}")
    }

    /// Where my ref goes on the remote: the hidden ref, or the branch for hosts that refuse it.
    fn remote_ref(&self, branch: bool) -> String {
        if branch { format!("refs/heads/limoniter-team/{}/{}", self.team, self.me) } else { Self::my_ref(&self.team, &self.me) }
    }

    /// Where the others' refs are fetched to in this copy: the hidden refs and the branches, kept apart.
    fn fetched_prefixes(&self) -> [String; 2] {
        [format!("refs/limoniter/remote-team/{}/", self.team), format!("refs/limoniter/remote-branch/{}/", self.team)]
    }

    pub fn through_branch(&self) -> bool {
        self.branch
    }

    fn hash(&self, text: &str) -> Result<String, String> {
        Ok(git::run_with_input(&self.repo, &["hash-object", "-w", "--stdin"], text.as_bytes())?.trim().to_string())
    }

    /// Builds my tree and commit, and moves my own ref to it. Gives the commit, or None if nothing changed.
    fn build(&mut self, outbox: &Outbox<'_>) -> Result<Option<String>, String> {
        let mut lines = String::new();
        let mut add = |name: String, sha: &str| lines.push_str(&format!("100644 blob {sha}\t{name}\n"));
        if let Some(presence) = outbox.presence {
            add("presence.json".into(), &self.hash(&presence.text)?);
        }
        if let Some(join) = outbox.join {
            add("join.json".into(), &self.hash(&join.text)?);
        }
        // Envelopes too big for Git (large parcels) go only by the relay or directly.
        let fits: Vec<&crate::team_link::Posted> = outbox.recent.iter().filter(|p| p.text.len() <= GIT_MAX_LEN).collect();
        let start = fits.len().saturating_sub(RECENT_MAX);
        for posted in &fits[start..] {
            let sha = match self.blobs.get(&posted.seq) {
                Some(sha) => sha.clone(),
                None => {
                    let sha = self.hash(&posted.text)?;
                    self.blobs.insert(posted.seq, sha.clone());
                    sha
                }
            };
            add(format!("e-{:013}-{}.json", posted.time, posted.seq), &sha);
        }
        let kept: HashSet<u64> = fits[start..].iter().map(|p| p.seq).collect();
        self.blobs.retain(|seq, _| kept.contains(seq));
        let tree = git::run_with_input(&self.repo, &["mktree"], lines.as_bytes())?.trim().to_string();
        if self.pushed_tree.as_deref() == Some(tree.as_str()) {
            return Ok(None);
        }
        let message = format!("Limoniter team {}", self.team);
        // A fixed author, so the person's own name and address don't travel, and never signed: there's nobody to ask.
        let commit = git::run(&self.repo, &["-c", "user.name=Limoniter", "-c", "user.email=team@limoniter.invalid", "commit-tree", "--no-gpg-sign", &tree, "-m", &message])?.trim().to_string();
        git::run(&self.repo, &["update-ref", &Self::my_ref(&self.team, &self.me), &commit])?;
        Ok(Some(format!("{tree} {commit}")))
    }

    fn push(&self, commit: &str, branch: bool) -> Result<(), String> {
        let refspec = format!("{commit}:{}", self.remote_ref(branch));
        // Only this ref, never tags or submodules, and without the person's pre-push hooks (which may run tests).
        git::run(&self.repo, &["push", "--force", "--no-verify", "--no-follow-tags", "--no-signed", "--recurse-submodules=no", "--quiet", &self.remote, &refspec]).map(|_| ())
    }

    fn fetch(&self) -> Result<(), String> {
        let [hidden, branches] = self.fetched_prefixes();
        let hidden = format!("+refs/limoniter/team/{}/*:{hidden}*", self.team);
        let branches = format!("+refs/heads/limoniter-team/{}/*:{branches}*", self.team);
        // `--refmap=` keeps git from also moving the person's remote-tracking branches; no FETCH_HEAD, no tags, no
        // submodules, and no tidying of the repository in the background.
        let mut args = vec!["-c", "gc.auto=0", "-c", "maintenance.auto=false", "fetch", "--no-tags", "--refmap=", "--no-recurse-submodules", "--quiet", "--no-write-fetch-head"];
        args.extend([self.remote.as_str(), &hidden, &branches]);
        match git::run(&self.repo, &args) {
            Err(said) if said.contains("no-write-fetch-head") => {
                // Git before 2.29 doesn't know it; FETCH_HEAD is then written, which is harmless.
                args.retain(|a| *a != "--no-write-fetch-head");
                git::run(&self.repo, &args).map(|_| ())
            }
            other => other.map(|_| ()),
        }
    }

    /// The envelopes in the refs under these names (and my own ref) that haven't been given yet.
    fn read_refs(&mut self) -> Vec<Received> {
        let [hidden, branches] = self.fetched_prefixes();
        let mine = Self::my_ref(&self.team, &self.me);
        let Ok(listed) = git::run(&self.repo, &["for-each-ref", "--format=%(objectname) %(refname)", &hidden, &branches, &mine]) else { return Vec::new() };
        let mut wanted: Vec<(String, String)> = Vec::new();
        for line in listed.lines() {
            let Some((commit, name)) = line.split_once(' ') else { continue };
            let place = name.rsplit('/').next().unwrap_or("");
            if !is_id(place) || self.read.get(name).map(String::as_str) == Some(commit) {
                continue;
            }
            let Ok(tree) = git::run(&self.repo, &["ls-tree", commit]) else { continue };
            // Never more than a full tree's worth from one ref, whatever someone has put there.
            for entry in tree.lines().take(RECENT_MAX + 50) {
                let Some((info, _name)) = entry.split_once('\t') else { continue };
                let mut parts = info.split(' ');
                let (Some(_mode), Some("blob"), Some(sha)) = (parts.next(), parts.next(), parts.next()) else { continue };
                if self.given.insert((place.to_string(), sha.to_string())) {
                    wanted.push((place.to_string(), sha.to_string()));
                }
            }
            self.read.insert(name.to_string(), commit.to_string());
        }
        self.blobs_of(wanted)
    }

    /// The blobs' bytes, leaving out any too big to be an envelope.
    fn blobs_of(&self, wanted: Vec<(String, String)>) -> Vec<Received> {
        if wanted.is_empty() {
            return Vec::new();
        }
        let question: Vec<u8> = wanted.iter().flat_map(|(_, sha)| format!("{sha}\n").into_bytes()).collect();
        let Ok(sizes) = git::run_bytes_with_input(&self.repo, &["cat-file", "--batch-check"], question) else { return Vec::new() };
        let small: HashSet<&str> = std::str::from_utf8(&sizes)
            .unwrap_or("")
            .lines()
            .filter_map(|line| {
                let mut parts = line.split(' ');
                let (sha, kind, size) = (parts.next()?, parts.next()?, parts.next()?.parse::<usize>().ok()?);
                (kind == "blob" && size <= GIT_MAX_LEN).then_some(sha)
            })
            .collect();
        let wanted: Vec<&(String, String)> = wanted.iter().filter(|(_, sha)| small.contains(sha.as_str())).collect();
        let question: Vec<u8> = wanted.iter().flat_map(|(_, sha)| format!("{sha}\n").into_bytes()).collect();
        let Ok(answer) = git::run_bytes_with_input(&self.repo, &["cat-file", "--batch"], question) else { return Vec::new() };
        let mut texts = parse_batch(&answer).into_iter();
        wanted.into_iter().filter_map(|(place, _)| texts.next().map(|text| Received { place: place.clone(), text })).collect()
    }
}

/// `cat-file --batch` output: for each object, `<sha> <type> <size>`, a line end, the bytes, and a line end.
fn parse_batch(mut answer: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(end) = answer.iter().position(|&b| b == b'\n') {
        let header = String::from_utf8_lossy(&answer[..end]).into_owned();
        answer = &answer[end + 1..];
        let size = header.rsplit(' ').next().and_then(|s| s.parse::<usize>().ok());
        let Some(size) = size.filter(|_| header.split(' ').count() == 3) else {
            // "<sha> missing": nothing follows it.
            out.push(Vec::new());
            continue;
        };
        if answer.len() < size {
            break;
        }
        out.push(answer[..size].to_vec());
        answer = answer.get(size + 1..).unwrap_or(&[]);
    }
    out
}

/// Whether git's complaint means the host won't take refs outside branches and tags.
fn refuses_hidden_refs(said: &str) -> bool {
    ["[remote rejected]", "funny refname", "hook declined", "not allowed", "refusing to"].iter().any(|s| said.contains(s))
}

impl Link for GitLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Git
    }

    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String> {
        let built = match self.build(outbox) {
            Ok(Some(built)) => built,
            Ok(None) => return Ok(()),
            Err(said) => {
                self.push_error = Some(said.clone());
                return Err(said);
            }
        };
        let (tree, commit) = built.split_once(' ').unwrap_or_default();
        let mut result = self.push(commit, self.branch);
        if let Err(said) = &result
            && !self.branch
            && refuses_hidden_refs(said)
            && self.push(commit, true).is_ok()
        {
            self.branch = true;
            result = Ok(());
        }
        match result {
            Ok(()) => {
                self.pushed_tree = Some(tree.to_string());
                self.push_error = None;
                self.last = Some(SystemTime::now());
                Ok(())
            }
            Err(said) => {
                self.push_error = Some(said.clone());
                Err(said)
            }
        }
    }

    fn collect(&mut self) -> Result<Vec<Received>, String> {
        if let Err(said) = self.fetch() {
            self.fetch_error = Some(said.clone());
            return Err(said);
        }
        self.fetch_error = None;
        self.last = Some(SystemTime::now());
        Ok(self.read_refs())
    }

    fn local(&mut self) -> Vec<Received> {
        self.read_refs()
    }

    fn state(&self) -> LinkState {
        match (&self.push_error, &self.fetch_error, self.last) {
            (Some(said), _, _) | (None, Some(said), _) => LinkState::Failing(said.clone()),
            (None, None, None) => LinkState::Connecting,
            (None, None, last) if self.branch => LinkState::Branch { last },
            (None, None, last) => LinkState::Up { last },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_answers_are_split_by_their_sizes() {
        let answer = b"aaa blob 5\nhello\nbbb missing\nccc blob 3\na\nb\n";
        assert_eq!(parse_batch(answer), vec![b"hello".to_vec(), Vec::new(), b"a\nb".to_vec()]);
        assert!(refuses_hidden_refs(" ! [remote rejected] refs/limoniter/x -> refs/limoniter/x (pre-receive hook declined)"));
        assert!(!refuses_hidden_refs("fatal: Could not read from remote repository."));
    }
}
