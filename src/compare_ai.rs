//! What the AI agents changed in a folder comparison since its last copy. The comparison keeps its own record of
//! the changes its live watching sees (who made each, and when), so that "Choose what the AI changed" can pick
//! those files for the next copy, and the rows an agent changed can be marked.

use crate::diff_engine::{Row, Status};
use crate::files_changing::{Change, Who, merge};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Which way the last copy went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    ToRight,
    ToLeft,
    /// A sync that went both ways.
    Both,
}

impl Way {
    pub fn id(self) -> &'static str {
        match self {
            Way::ToRight => "right",
            Way::ToLeft => "left",
            Way::Both => "both",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "right" => Way::ToRight,
            "left" => Way::ToLeft,
            "both" => Way::Both,
            _ => return None,
        })
    }
}

/// Which changes to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Every file any agent changed.
    AnyAgent,
    /// The files one agent (or session) changed.
    Agent(String),
    /// Every change, whoever made it.
    Everything,
}

/// What a comparison knows of changes since its last copy.
pub struct AiState {
    /// Changes seen, by path from the comparison's top (forward slashes), newest first.
    log: Vec<Change>,
    /// When the comparison was opened: where "since" starts before the first copy.
    opened: SystemTime,
    /// The last copy or sync: when, and which way.
    pub last_copy: Option<(SystemTime, Way)>,
    /// Add each file an agent changes to the chosen rows as it comes in.
    pub choose_as_they_come: bool,
    /// Files an agent has just changed that the next live update should choose.
    to_choose: HashSet<String>,
}

impl Default for AiState {
    fn default() -> Self {
        Self { log: Vec::new(), opened: SystemTime::now(), last_copy: None, choose_as_they_come: false, to_choose: HashSet::new() }
    }
}

/// A time as the saved comparison keeps it: seconds since 1970.
pub fn to_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn from_secs(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

impl AiState {
    /// Where "since the last copy" starts.
    pub fn since(&self) -> SystemTime {
        self.last_copy.map_or(self.opened, |(time, _)| time)
    }

    /// Takes in a change the live watching saw, at `path` from the comparison's top.
    pub fn note(&mut self, path: &str, what: crate::files_changing::What, when: SystemTime, who: Who) {
        if matches!(who, Who::Agent(_)) && self.choose_as_they_come {
            self.to_choose.insert(path.to_string());
        }
        merge(&mut self.log, Change { path: PathBuf::from(path), what, when, who });
    }

    /// A copy or sync is starting: the record moves on, so the next choice starts empty.
    pub fn copied(&mut self, way: Way) {
        self.last_copy = Some((SystemTime::now(), way));
        self.to_choose.clear();
    }

    /// The changes since the last copy, by path. Empty (and cheap) when nothing has changed.
    fn recent(&self) -> HashMap<&str, &Change> {
        let since = self.since();
        self.log.iter().filter(|c| c.when > since).filter_map(|c| Some((c.path.to_str()?, c))).collect()
    }

    /// The agent who changed each file since the last copy, by path, for the marks beside rows.
    pub fn marks(&self) -> HashMap<&str, &str> {
        self.recent()
            .into_iter()
            .filter_map(|(path, change)| match &change.who {
                Who::Agent(name) => Some((path, name.as_str())),
                _ => None,
            })
            .collect()
    }

    /// Whether a row can be chosen for a copy: a file that still differs and isn't ignored as old.
    fn choosable(row: &Row) -> bool {
        !row.is_dir() && !row.ignored && row.status != Status::Same
    }

    /// The paths of the rows to choose for `pick`.
    pub fn matching(&self, rows: &[Row], pick: &Pick) -> Vec<String> {
        let recent = self.recent();
        if recent.is_empty() {
            return Vec::new();
        }
        rows.iter()
            .filter(|row| Self::choosable(row))
            .filter(|row| {
                recent.get(row.path.as_str()).is_some_and(|change| match (pick, &change.who) {
                    (Pick::Everything, _) => true,
                    (Pick::AnyAgent, Who::Agent(_)) => true,
                    (Pick::Agent(name), Who::Agent(who)) => name == who,
                    _ => false,
                })
            })
            .map(|row| row.path.clone())
            .collect()
    }

    /// How many files each agent changed, for the sub-choices, busiest first; then how many files any agent
    /// changed, and how many anyone did.
    pub fn counts(&self, rows: &[Row]) -> (Vec<(String, usize)>, usize, usize) {
        let recent = self.recent();
        let mut by_agent: Vec<(String, usize)> = Vec::new();
        let (mut any_agent, mut everything) = (0, 0);
        if !recent.is_empty() {
            for row in rows.iter().filter(|row| Self::choosable(row)) {
                let Some(change) = recent.get(row.path.as_str()) else { continue };
                everything += 1;
                if let Who::Agent(name) = &change.who {
                    any_agent += 1;
                    match by_agent.iter_mut().find(|(n, _)| n == name) {
                        Some(entry) => entry.1 += 1,
                        None => by_agent.push((name.clone(), 1)),
                    }
                }
            }
        }
        by_agent.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        (by_agent, any_agent, everything)
    }

    /// The files agents changed since the live update before this one, which are to be chosen now they're in the rows.
    pub fn take_to_choose(&mut self, rows: &[Row]) -> Vec<String> {
        let wanted = std::mem::take(&mut self.to_choose);
        rows.iter().filter(|row| Self::choosable(row) && wanted.contains(&row.path)).map(|row| row.path.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files_changing::What;

    fn row(path: &str, status: Status) -> Row {
        Row { path: path.into(), name: path.into(), depth: 0, left: None, right: None, status, problem: None, ignored: false, parent: None, end: 0 }
    }

    fn agent(name: &str) -> Who {
        Who::Agent(name.into())
    }

    fn at(secs: u64) -> SystemTime {
        from_secs(secs)
    }

    fn state() -> AiState {
        AiState { opened: at(1000), ..AiState::default() }
    }

    #[test]
    fn only_the_agents_changes_after_the_last_copy_are_chosen() {
        let mut ai = state();
        ai.note("old.txt", What::Changed, at(900), agent("Claude Code"));
        ai.note("a.txt", What::Changed, at(1100), agent("Claude Code"));
        ai.note("mine.txt", What::Changed, at(1100), Who::You);
        ai.note("other.txt", What::Changed, at(1100), Who::Elsewhere);
        let rows = [row("old.txt", Status::Different), row("a.txt", Status::Different), row("mine.txt", Status::Different), row("other.txt", Status::Different), row("untouched.txt", Status::Different)];
        assert_eq!(ai.matching(&rows, &Pick::AnyAgent), vec!["a.txt"]);
        assert_eq!(ai.matching(&rows, &Pick::Everything), vec!["a.txt", "mine.txt", "other.txt"]);
    }

    #[test]
    fn each_session_can_be_chosen_alone() {
        let mut ai = state();
        for (path, who) in [("a", "Claude Code"), ("b", "Claude Code"), ("c", "Codex")] {
            ai.note(path, What::Changed, at(1100), agent(who));
        }
        let rows = [row("a", Status::NewerLeft), row("b", Status::Different), row("c", Status::NewerRight)];
        assert_eq!(ai.matching(&rows, &Pick::Agent("Codex".into())), vec!["c"]);
        let (by_agent, any, all) = ai.counts(&rows);
        assert_eq!((by_agent, any, all), (vec![("Claude Code".to_string(), 2), ("Codex".to_string(), 1)], 3, 3));
    }

    #[test]
    fn created_and_deleted_files_count_but_rows_that_are_the_same_again_do_not() {
        let mut ai = state();
        ai.note("new.txt", What::New, at(1100), agent("Codex"));
        ai.note("gone.txt", What::Deleted, at(1100), agent("Codex"));
        ai.note("back.txt", What::Changed, at(1100), agent("Codex"));
        ai.note("old.txt", What::Changed, at(1100), agent("Codex"));
        ai.note("dir", What::Changed, at(1100), agent("Codex"));
        let mut ignored = row("old.txt", Status::Different);
        ignored.ignored = true;
        let mut folder = row("dir", Status::Different);
        folder.left = Some(crate::diff_engine::Meta { is_dir: true, size: 0, modified: None });
        let rows = [row("new.txt", Status::LeftOnly), row("gone.txt", Status::RightOnly), row("back.txt", Status::Same), ignored, folder];
        assert_eq!(ai.matching(&rows, &Pick::AnyAgent), vec!["new.txt", "gone.txt"], "a file made, a file deleted; not a same or old row");
    }

    #[test]
    fn after_a_copy_the_next_choice_starts_empty() {
        let mut ai = state();
        ai.note("a.txt", What::Changed, SystemTime::now() - Duration::from_secs(5), agent("Codex"));
        let rows = [row("a.txt", Status::Different), row("b.txt", Status::Different)];
        assert_eq!(ai.matching(&rows, &Pick::AnyAgent).len(), 1);
        ai.copied(Way::ToRight);
        assert!(ai.matching(&rows, &Pick::AnyAgent).is_empty());
        ai.note("b.txt", What::Changed, SystemTime::now() + Duration::from_secs(1), agent("Codex"));
        assert_eq!(ai.matching(&rows, &Pick::AnyAgent), vec!["b.txt"]);
        assert_eq!(ai.marks().get("b.txt"), Some(&"Codex"));
        assert_eq!(ai.marks().get("a.txt"), None);
    }

    #[test]
    fn choosing_as_they_come_remembers_only_agent_changes_when_it_is_on() {
        let mut ai = state();
        ai.note("a.txt", What::Changed, at(1100), agent("Codex"));
        assert!(ai.take_to_choose(&[row("a.txt", Status::Different)]).is_empty(), "off by default");
        ai.choose_as_they_come = true;
        ai.note("a.txt", What::Changed, at(1200), agent("Codex"));
        ai.note("me.txt", What::Changed, at(1200), Who::You);
        let rows = [row("a.txt", Status::Different), row("me.txt", Status::Different)];
        assert_eq!(ai.take_to_choose(&rows), vec!["a.txt"]);
        assert!(ai.take_to_choose(&rows).is_empty(), "taken once");
    }

    #[test]
    fn the_last_copy_is_kept_as_seconds_and_a_way() {
        assert_eq!(to_secs(from_secs(1_700_000_000)), 1_700_000_000);
        for way in [Way::ToRight, Way::ToLeft, Way::Both] {
            assert_eq!(Way::from_id(way.id()), Some(way));
        }
        assert_eq!(Way::from_id("up"), None);
    }
}
