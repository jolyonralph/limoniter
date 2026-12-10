//! The mailbox: each team's envelopes, kept as plain files in `teams/<team>/` in the relay's folder, one file each.
//!
//! Three kinds are kept: what members post (kept for `days`, 14 by default), each member's latest presence (only
//! the latest), and each member's join (kept for as long as the team is: until nothing new has come for `team_days`).
//! Every envelope stored is given the next number in its team, its cursor, which is also the start of its file's
//! name; a member collects everything after the cursor they last had. The relay never looks inside an envelope.

use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// What a member sends: Limoniter's `Posted` (its own number for the envelope, when, and the sealed text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posted {
    pub seq: u64,
    pub time: u64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Post,
    Presence,
    Join,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Post => "post",
            Kind::Presence => "presence",
            Kind::Join => "join",
        }
    }

    fn from_word(word: &str) -> Option<Kind> {
        [Kind::Post, Kind::Presence, Kind::Join].into_iter().find(|k| k.word() == word)
    }
}

/// A team or member id as the relay accepts it: what Limoniter makes (16 hex digits), or anything as plain, so it
/// can name a file safely.
pub fn valid_id(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An envelope's file, as it's kept.
#[derive(Serialize, Deserialize)]
struct Stored {
    place: String,
    seq: u64,
    time: u64,
    text: String,
    /// The name of the pass that posted it (for its pass's share of the space).
    by: String,
    /// When the relay took it, in seconds since 1970.
    stored: u64,
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    place: String,
    by: String,
    size: u64,
    stored: u64,
}

#[derive(Default)]
struct Team {
    /// The cursor last given out.
    counter: u64,
    items: BTreeMap<u64, Item>,
    /// When anything last came, in seconds since 1970.
    last: u64,
}

/// How long things are kept, and how much each pass may have waiting.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub days: u64,
    pub team_days: u64,
    pub pass_limit: u64,
}

/// What `collect` gives: everything after a cursor, and the cursor to ask from next time.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Collected {
    pub cursor: u64,
    /// (member, text) of each envelope, oldest first.
    pub items: Vec<(String, String)>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub teams: usize,
    pub envelopes: usize,
    pub bytes: u64,
}

pub struct Store {
    dir: PathBuf,
    limits: Limits,
    teams: HashMap<String, Team>,
    /// Bytes of posts waiting, by the name of the pass that posted them.
    usage: HashMap<String, u64>,
}

pub const TEAMS_FOLDER: &str = "teams";

fn file_name(cursor: u64, kind: Kind, place: &str) -> String {
    format!("{cursor:020}-{}-{place}.json", kind.word())
}

fn parse_file_name(name: &str) -> Option<(u64, Kind, String)> {
    let stem = name.strip_suffix(".json")?;
    let (cursor, rest) = stem.split_once('-')?;
    let (kind, place) = rest.split_once('-')?;
    valid_id(place).then_some((cursor.parse().ok()?, Kind::from_word(kind)?, place.to_string()))
}

impl Store {
    /// Opens the mailbox in `data/teams`, reading what's there.
    pub fn open(data: &Path, limits: Limits) -> Result<Store, String> {
        let dir = data.join(TEAMS_FOLDER);
        util::make_folder(&dir, true).map_err(|e| format!("The mailbox folder {} couldn't be made: {e}", dir.display()))?;
        let mut store = Store { dir, limits, teams: HashMap::new(), usage: HashMap::new() };
        let entries = std::fs::read_dir(&store.dir).map_err(|e| format!("The mailbox in {} can't be read: {e}", store.dir.display()))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_id(&name) && entry.path().is_dir() {
                let team = store.read_team(&entry.path());
                store.teams.insert(name, team);
            }
        }
        Ok(store)
    }

    fn read_team(&mut self, dir: &Path) -> Team {
        let mut team = Team { counter: std::fs::read_to_string(dir.join("counter")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0), ..Team::default() };
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((cursor, kind, place)) = parse_file_name(&name) else { continue };
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let Ok(stored) = serde_json::from_str::<Stored>(&text) else { continue };
            if kind == Kind::Post {
                *self.usage.entry(stored.by.clone()).or_default() += text.len() as u64;
            }
            team.counter = team.counter.max(cursor);
            team.last = team.last.max(stored.stored);
            team.items.insert(cursor, Item { kind, place, by: stored.by, size: text.len() as u64, stored: stored.stored });
        }
        team
    }

    fn team_dir(&self, team: &str) -> PathBuf {
        self.dir.join(team)
    }

    /// Keeps an envelope, giving its cursor. A presence or join replaces the member's last one; a post that takes
    /// its pass over its share of the space makes room by dropping that pass's oldest posts.
    pub fn put(&mut self, team_id: &str, place: &str, by: &str, kind: Kind, posted: &Posted, now: u64) -> Result<u64, String> {
        let dir = self.team_dir(team_id);
        util::make_folder(&dir, true).map_err(|e| format!("The team's folder couldn't be made: {e}"))?;
        let team = self.teams.entry(team_id.to_string()).or_default();
        // Only the latest presence is kept, and one join for each member.
        if kind != Kind::Post {
            let old: Vec<u64> = team.items.iter().filter(|(_, i)| i.kind == kind && i.place == place).map(|(c, _)| *c).collect();
            for cursor in old {
                if let Some(item) = team.items.remove(&cursor) {
                    let _ = std::fs::remove_file(dir.join(file_name(cursor, kind, &item.place)));
                }
            }
        }
        let cursor = team.counter + 1;
        let stored = Stored { place: place.to_string(), seq: posted.seq, time: posted.time, text: posted.text.clone(), by: by.to_string(), stored: now };
        let text = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
        util::write_atomic(&dir.join(file_name(cursor, kind, place)), text.as_bytes(), true).map_err(|e| format!("The envelope couldn't be kept: {e}"))?;
        team.counter = cursor;
        team.last = now;
        let _ = util::write_atomic(&dir.join("counter"), cursor.to_string().as_bytes(), true);
        team.items.insert(cursor, Item { kind, place: place.to_string(), by: by.to_string(), size: text.len() as u64, stored: now });
        if kind == Kind::Post {
            *self.usage.entry(by.to_string()).or_default() += text.len() as u64;
            self.make_room(by);
        }
        Ok(cursor)
    }

    /// Drops a pass's oldest posts, in any team, until what it has waiting fits its share.
    fn make_room(&mut self, by: &str) {
        while self.usage.get(by).copied().unwrap_or(0) > self.limits.pass_limit {
            let oldest = self
                .teams
                .iter()
                .flat_map(|(id, team)| team.items.iter().filter(|(_, i)| i.kind == Kind::Post && i.by == by).map(move |(c, i)| (i.stored, *c, id.clone())))
                .min();
            let Some((_, cursor, team)) = oldest else { break };
            self.remove(&team, cursor);
        }
    }

    fn remove(&mut self, team_id: &str, cursor: u64) {
        let dir = self.team_dir(team_id);
        let Some(team) = self.teams.get_mut(team_id) else { return };
        let Some(item) = team.items.remove(&cursor) else { return };
        let _ = std::fs::remove_file(dir.join(file_name(cursor, item.kind, &item.place)));
        if item.kind == Kind::Post
            && let Some(used) = self.usage.get_mut(&item.by)
        {
            *used = used.saturating_sub(item.size);
        }
    }

    /// The team's latest cursor.
    pub fn latest(&self, team: &str) -> u64 {
        self.teams.get(team).map_or(0, |t| t.counter)
    }

    /// Everything in a team after `after`, oldest first, up to about `max_bytes` (always at least one envelope). A
    /// cursor from beyond the team's latest (a relay whose mailbox was lost, or another relay's cursor) starts from
    /// the beginning.
    pub fn collect(&self, team_id: &str, after: u64, max_bytes: u64) -> Collected {
        let Some(team) = self.teams.get(team_id) else { return Collected { cursor: 0, items: Vec::new() } };
        let after = if after > team.counter { 0 } else { after };
        let dir = self.team_dir(team_id);
        let mut collected = Collected { cursor: team.counter, items: Vec::new() };
        let mut bytes = 0;
        for (cursor, item) in team.items.range(after + 1..) {
            if !collected.items.is_empty() && bytes + item.size > max_bytes {
                collected.cursor = cursor - 1;
                break;
            }
            let Ok(text) = std::fs::read_to_string(dir.join(file_name(*cursor, item.kind, &item.place))) else { continue };
            let Ok(stored) = serde_json::from_str::<Stored>(&text) else { continue };
            bytes += item.size;
            collected.items.push((stored.place, stored.text));
        }
        collected
    }

    /// Drops posts and presences older than `days`, and teams with nothing new for `team_days`. Gives the teams
    /// that were dropped.
    pub fn expire(&mut self, now: u64) -> Vec<String> {
        let posts_before = now.saturating_sub(self.limits.days * 86_400);
        let teams_before = now.saturating_sub(self.limits.team_days * 86_400);
        let mut gone_teams = Vec::new();
        let mut gone = Vec::new();
        for (id, team) in &self.teams {
            if team.last < teams_before {
                gone_teams.push(id.clone());
            } else {
                gone.extend(team.items.iter().filter(|(_, i)| i.kind != Kind::Join && i.stored < posts_before).map(|(c, _)| (id.clone(), *c)));
            }
        }
        for (team, cursor) in gone {
            self.remove(&team, cursor);
        }
        for id in &gone_teams {
            let cursors: Vec<u64> = self.teams.get(id).map(|t| t.items.keys().copied().collect()).unwrap_or_default();
            for cursor in cursors {
                self.remove(id, cursor);
            }
            self.teams.remove(id);
            let _ = std::fs::remove_dir_all(self.team_dir(id));
        }
        gone_teams
    }

    pub fn stats(&self) -> Stats {
        Stats {
            teams: self.teams.len(),
            envelopes: self.teams.values().map(|t| t.items.len()).sum(),
            bytes: self.teams.values().flat_map(|t| t.items.values()).map(|i| i.size).sum(),
        }
    }

    /// How much a pass has waiting in posts, in bytes.
    pub fn usage_of(&self, name: &str) -> u64 {
        self.usage.get(name).copied().unwrap_or(0)
    }
}

/// The mailbox's size as it is on disk, without opening it (for `status`, which runs beside the server).
pub fn disk_stats(data: &Path) -> Stats {
    let mut stats = Stats::default();
    for team in std::fs::read_dir(data.join(TEAMS_FOLDER)).into_iter().flatten().flatten() {
        stats.teams += 1;
        for entry in std::fs::read_dir(team.path()).into_iter().flatten().flatten() {
            if parse_file_name(&entry.file_name().to_string_lossy()).is_some() {
                stats.envelopes += 1;
                stats.bytes += entry.metadata().map_or(0, |m| m.len());
            }
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn posted(seq: u64, text: &str) -> Posted {
        Posted { seq, time: seq * 1000, text: text.into() }
    }

    const LIMITS: Limits = Limits { days: 14, team_days: 60, pass_limit: 1 << 20 };

    #[test]
    fn envelopes_are_collected_after_a_cursor_and_kept_across_restarts() {
        let dir = temp("collect");
        let mut store = Store::open(&dir, LIMITS).unwrap();
        assert_eq!(store.collect("t1", 0, 1 << 20), Collected::default());
        assert_eq!(store.put("t1", "aaaa", "Jolyon", Kind::Join, &posted(1, "join-a"), 100).unwrap(), 1);
        assert_eq!(store.put("t1", "aaaa", "Jolyon", Kind::Post, &posted(2, "hello"), 101).unwrap(), 2);
        assert_eq!(store.put("t1", "bbbb", "Pavel", Kind::Presence, &posted(1, "here"), 102).unwrap(), 3);
        let all = store.collect("t1", 0, 1 << 20);
        assert_eq!(all.cursor, 3);
        assert_eq!(all.items, vec![("aaaa".into(), "join-a".into()), ("aaaa".into(), "hello".into()), ("bbbb".into(), "here".into())]);
        assert_eq!(store.collect("t1", 2, 1 << 20).items, vec![("bbbb".into(), "here".into())]);
        assert_eq!(store.collect("t1", 3, 1 << 20), Collected { cursor: 3, items: vec![] });
        // Only the latest presence is kept.
        store.put("t1", "bbbb", "Pavel", Kind::Presence, &posted(2, "away"), 103).unwrap();
        let all = store.collect("t1", 0, 1 << 20);
        assert_eq!((all.cursor, all.items.len(), all.items.last().unwrap().1.as_str()), (4, 3, "away"));
        // Opened again, it's all there, and the next cursor follows on.
        let mut store = Store::open(&dir, LIMITS).unwrap();
        assert_eq!(store.collect("t1", 0, 1 << 20), all);
        assert_eq!(store.put("t1", "aaaa", "Jolyon", Kind::Post, &posted(3, "again"), 104).unwrap(), 5);
        // A cursor from beyond the latest starts again from the beginning.
        assert_eq!(store.collect("t1", 99, 1 << 20).items.len(), 4);
        // A small limit gives one at a time, with the cursor to carry on from.
        let first = store.collect("t1", 0, 1);
        assert_eq!((first.cursor, first.items.len()), (1, 1));
        assert_eq!(store.stats(), Stats { teams: 1, envelopes: 4, bytes: disk_stats(&dir).bytes });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_envelopes_expire_but_joins_stay_with_the_team() {
        let dir = temp("expire");
        let day = 86_400;
        let mut store = Store::open(&dir, LIMITS).unwrap();
        store.put("t1", "aaaa", "Jolyon", Kind::Join, &posted(1, "join"), 0).unwrap();
        store.put("t1", "aaaa", "Jolyon", Kind::Post, &posted(2, "old"), day).unwrap();
        store.put("t1", "aaaa", "Jolyon", Kind::Presence, &posted(3, "old presence"), day).unwrap();
        store.put("t1", "aaaa", "Jolyon", Kind::Post, &posted(4, "new"), 10 * day).unwrap();
        store.put("t2", "cccc", "Pavel", Kind::Join, &posted(1, "join"), 0).unwrap();
        assert!(store.expire(16 * day).is_empty());
        let left: Vec<String> = store.collect("t1", 0, 1 << 20).items.into_iter().map(|(_, t)| t).collect();
        assert_eq!(left, ["join", "new"]);
        // A team with nothing new for 60 days goes, with its folder.
        assert_eq!(store.expire(61 * day), vec!["t2".to_string()]);
        assert!(!dir.join(TEAMS_FOLDER).join("t2").exists());
        assert_eq!(store.collect("t2", 0, 1 << 20), Collected::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pass_over_its_share_loses_its_oldest_posts() {
        let dir = temp("quota");
        let mut store = Store::open(&dir, Limits { pass_limit: 1000, ..LIMITS }).unwrap();
        let text = "x".repeat(300);
        for seq in 1..=5 {
            store.put("t1", "aaaa", "Jolyon", Kind::Post, &posted(seq, &text), seq).unwrap();
        }
        store.put("t1", "bbbb", "Pavel", Kind::Post, &posted(1, "mine"), 1).unwrap();
        assert!(store.usage_of("Jolyon") <= 1000);
        let items = store.collect("t1", 0, 1 << 20).items;
        assert_eq!(items.iter().filter(|(p, _)| p == "aaaa").count(), 2, "the newest two of Jolyon's fit");
        assert!(items.iter().any(|(p, _)| p == "bbbb"), "Pavel's is his own share");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ids_must_be_plain() {
        assert!(valid_id("0123456789abcdef") && valid_id("team_1-x"));
        assert!(!valid_id("") && !valid_id("../etc") && !valid_id("a/b") && !valid_id(&"a".repeat(65)));
    }
}
