//! When Source control looks at a repository again: how far apart status reads are spaced (a big repository
//! takes minutes to read, and must not be read again straight away), and when to fetch in the background. These
//! are plain sums on durations, so they can be tested without a repository.

use std::time::Duration;

/// How soon the status is read again at the quickest, and how seldom it ever is.
const LEAST: Duration = Duration::from_secs(3);
const MOST: Duration = Duration::from_secs(600);
/// A read gets this many times as long as the last one took before the next may start, so that git is working
/// for a tenth of the time at most.
const TIMES_AS_LONG: u32 = 10;
/// When the panel or a folder's file list isn't showing, nobody is watching the list, so it's read less often.
const UNSEEN: Duration = Duration::from_secs(15);

/// How long to leave it after a status read that took `took`, before reading again by itself. A read asked for
/// by something that has happened (saving a file, coming back to the window, a Git command) ignores this.
pub fn read_spacing(took: Duration, showing: bool) -> Duration {
    let floor = if showing { LEAST } else { UNSEEN };
    (took * TIMES_AS_LONG).clamp(floor, MOST.max(floor))
}

/// How long a read can take before a repository counts as big, so that untracked folders are listed as one entry
/// each: with very many files not tracked, naming every one of them is most of the time spent.
pub const BIG_READ: Duration = Duration::from_secs(5);

/// Whether the untracked files are named one by one. Once a repository has been slow it stays quick for the
/// session: going back and forth would change what the list shows each time.
pub fn name_every_untracked_file(slowest_read: Duration) -> bool {
    slowest_read < BIG_READ
}

/// What's kept in the settings about Git, in a group of its own so that an older Limoniter, which rewrites what it
/// knows, loses nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitPrefs {
    /// Minutes between fetches in the background, or 0 for never.
    pub fetch_minutes: u32,
}

/// The choices offered.
pub const FETCH_MINUTES: [u32; 6] = [0, 2, 5, 10, 30, 60];

impl Default for GitPrefs {
    fn default() -> Self {
        GitPrefs { fetch_minutes: 5 }
    }
}

impl GitPrefs {
    pub fn to_settings(self) -> String {
        format!("git_fetch_minutes={}\n", self.fetch_minutes)
    }

    /// Takes one line of the settings file if it's this group's.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        if name == "git_fetch_minutes" {
            if let Some(minutes) = value.parse().ok().filter(|m| FETCH_MINUTES.contains(m)) {
                self.fetch_minutes = minutes;
            }
            return true;
        }
        false
    }

    pub fn label(minutes: u32) -> String {
        match minutes {
            0 => crate::i18n::tr("Never").to_string(),
            1 => crate::i18n::tr("1 minute").to_string(),
            60 => crate::i18n::tr("1 hour").to_string(),
            _ => crate::i18n::tf!("{minutes} minutes"),
        }
    }
}

/// Whether a background fetch is due: it's switched on, enough time has passed since the last, and nothing else
/// git is doing is under way (a fetch or a command of the person's, or a status read still going).
pub fn fetch_due(minutes: u32, since_last: Option<Duration>, anything_running: bool) -> bool {
    minutes > 0 && !anything_running && since_last.is_none_or(|since| since >= Duration::from_secs(u64::from(minutes) * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_read_is_repeated_every_three_seconds_and_a_slow_one_rarely() {
        assert_eq!(read_spacing(Duration::from_millis(40), true), Duration::from_secs(3), "never under 3 seconds");
        assert_eq!(read_spacing(Duration::from_millis(250), true), Duration::from_millis(3000));
        assert_eq!(read_spacing(Duration::from_secs(1), true), Duration::from_secs(10), "ten times as long as it took");
        assert_eq!(read_spacing(Duration::from_secs(40), true), Duration::from_secs(400));
        assert_eq!(read_spacing(Duration::from_secs(300), true), Duration::from_secs(600), "a big repository is read rarely, but not never");
    }

    #[test]
    fn nothing_showing_is_read_less_often() {
        assert_eq!(read_spacing(Duration::from_millis(40), false), Duration::from_secs(15));
        assert_eq!(read_spacing(Duration::from_secs(5), false), Duration::from_secs(50));
        assert!(read_spacing(Duration::from_secs(2), false) >= read_spacing(Duration::from_secs(2), true));
    }

    #[test]
    fn untracked_folders_are_one_entry_only_in_a_slow_repository() {
        assert!(name_every_untracked_file(Duration::from_millis(800)));
        assert!(name_every_untracked_file(Duration::from_millis(4900)));
        assert!(!name_every_untracked_file(Duration::from_secs(5)));
        assert!(!name_every_untracked_file(Duration::from_secs(90)));
    }

    #[test]
    fn a_fetch_is_due_when_on_and_enough_time_has_passed_and_nothing_else_runs() {
        let minutes = |m: u64| Some(Duration::from_secs(m * 60));
        assert!(fetch_due(5, None, false), "the first one is at once");
        assert!(!fetch_due(5, minutes(4), false));
        assert!(fetch_due(5, minutes(5), false));
        assert!(!fetch_due(5, minutes(60), true), "never while another git command runs");
        assert!(!fetch_due(0, None, false), "off is off");
    }

    #[test]
    fn the_fetch_interval_is_kept_in_the_settings() {
        let mut prefs = GitPrefs::default();
        assert_eq!(prefs.fetch_minutes, 5);
        for line in (GitPrefs { fetch_minutes: 30 }).to_settings().lines() {
            let (name, value) = line.split_once('=').unwrap();
            assert!(prefs.read(name, value));
        }
        assert_eq!(prefs.fetch_minutes, 30);
        assert!(prefs.read("git_fetch_minutes", "7"), "a value that isn't offered is left alone");
        assert_eq!(prefs.fetch_minutes, 30);
        assert!(!prefs.read("hex_row", "16"));
    }
}
