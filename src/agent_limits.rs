//! Limits for an agent session: how many rounds, how many minutes and how much money it may use.
//!
//! A round is one step the agent takes: a tool it uses, or a reply it gives. Minutes are the time it spends at
//! work (waiting for the person doesn't count). Spending is the cost the tool reports, which Codex doesn't, so
//! a session of Codex is held to the other two.
//!
//! What a session has used is kept in a small file beside the settings, by the conversation's name, so that the
//! same conversation taken up again after Limoniter or the tool has been closed carries on from what it had
//! used, and a limit can't be got round by restarting. A limit is only looked at between the agent's steps: when
//! it's reached the session is stopped after the step it's in, never in the middle of one.

use std::path::{Path, PathBuf};

/// What a session may use. Nothing set means no limit on that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Budget {
    pub rounds: Option<u32>,
    pub minutes: Option<u32>,
    /// In US dollars, as the tool says its cost.
    pub spend: Option<f64>,
}

/// What a session has used so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    pub rounds: u32,
    pub seconds: u64,
    pub spend: f64,
}

impl Used {
    /// This and what came before it (a run before a restart).
    pub fn plus(self, before: Used) -> Used {
        Used { rounds: self.rounds + before.rounds, seconds: self.seconds + before.seconds, spend: self.spend + before.spend }
    }
}

/// Which limit was reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Rounds,
    Minutes,
    Spend,
}

impl Budget {
    /// The first limit reached by what's been used, if one is.
    pub fn reached(&self, used: &Used) -> Option<Which> {
        if self.rounds.is_some_and(|max| used.rounds >= max) {
            return Some(Which::Rounds);
        }
        if self.minutes.is_some_and(|max| used.seconds >= u64::from(max) * 60) {
            return Some(Which::Minutes);
        }
        if self.spend.is_some_and(|max| used.spend + 1e-9 >= max) {
            return Some(Which::Spend);
        }
        None
    }

    /// Lines for the file the account's choices are kept in.
    pub fn to_text(self) -> String {
        let mut text = String::new();
        if let Some(rounds) = self.rounds {
            text.push_str(&format!("rounds={rounds}\n"));
        }
        if let Some(minutes) = self.minutes {
            text.push_str(&format!("minutes={minutes}\n"));
        }
        if let Some(spend) = self.spend {
            text.push_str(&format!("spend={spend}\n"));
        }
        text
    }

    /// One line of that file, if it is one of these.
    pub fn read(&mut self, key: &str, value: &str) {
        let value = value.trim();
        match key {
            "rounds" => self.rounds = value.parse().ok().filter(|n| *n > 0),
            "minutes" => self.minutes = value.parse().ok().filter(|n| *n > 0),
            "spend" => self.spend = value.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0),
            _ => {}
        }
    }
}

/// The words for a limit that was reached, for the transcript.
pub fn reached_text(which: Which, budget: &Budget, used: &Used) -> String {
    let said = match which {
        Which::Rounds => crate::i18n::tf!("the limit of {} rounds ({} used)", budget.rounds.unwrap_or(0), used.rounds),
        Which::Minutes => crate::i18n::tf!("the limit of {} minutes ({} used)", budget.minutes.unwrap_or(0), used.seconds / 60),
        Which::Spend => crate::i18n::tf!("the limit of ${:.2} ({:.2} spent)", budget.spend.unwrap_or(0.0), used.spend),
    };
    crate::i18n::tf!("Stopped after the step it was on: it reached {}. To go on, raise the limit under Rules and limits, or press Continue once to let it work on without limits until it next stops.", said)
}

/// What has been used by each conversation: a line each, `name TAB rounds TAB seconds TAB spend`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledger {
    rows: Vec<(String, Used)>,
}

/// The most conversations kept; the oldest go first.
const MOST_KEPT: usize = 300;

impl Ledger {
    pub fn get(&self, name: &str) -> Used {
        self.rows.iter().find(|(n, _)| n == name).map(|(_, used)| *used).unwrap_or_default()
    }

    pub fn set(&mut self, name: &str, used: Used) {
        self.rows.retain(|(n, _)| n != name);
        self.rows.push((name.to_string(), used));
        if self.rows.len() > MOST_KEPT {
            self.rows.remove(0);
        }
    }

    pub fn to_text(&self) -> String {
        self.rows.iter().map(|(name, u)| format!("{name}\t{}\t{}\t{}\n", u.rounds, u.seconds, u.spend)).collect()
    }

    pub fn from_text(text: &str) -> Self {
        let mut ledger = Ledger::default();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(name), Some(rounds), Some(seconds), Some(spend)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
            if let (Ok(rounds), Ok(seconds), Ok(spend)) = (rounds.parse(), seconds.parse(), spend.parse()) {
                ledger.rows.push((name.to_string(), Used { rounds, seconds, spend }));
            }
        }
        ledger
    }

    pub fn load_from(file: &Path) -> Self {
        std::fs::read_to_string(file).map(|text| Self::from_text(&text)).unwrap_or_default()
    }

    pub fn save_to(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, self.to_text())
    }
}

/// Where what's used is kept: beside the settings. Tests give a session a file of its own instead, and by default
/// have none, so they never write among the person's settings.
pub fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::settings::data_folder().map(|dir| dir.join("agent-used.txt"))
}

/// What a conversation has used, from the file.
pub fn used_by(file: Option<&Path>, name: &str) -> Used {
    file.map(|file| Ledger::load_from(file).get(name)).unwrap_or_default()
}

/// Keeps what a conversation has used in the file.
pub fn keep(file: Option<&Path>, name: &str, used: Used) {
    if name.is_empty() {
        return;
    }
    if let Some(file) = file {
        let mut ledger = Ledger::load_from(file);
        ledger.set(name, used);
        let _ = ledger.save_to(file);
    }
}

#[cfg(test)]
#[path = "agent_limits_tests.rs"]
mod tests;
