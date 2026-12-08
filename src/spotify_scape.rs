//! What Limoniter keeps about Spotify beside its settings (so that an older Limoniter, which would drop settings it
//! doesn't know, leaves it alone), and the Audioscape that is a Spotify playlist: a small rule for when to start the
//! playlist, when to pause it for a sound of Limoniter's own, and when to carry on.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Where the panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Dock {
    Left,
    #[default]
    Right,
    Bottom,
    Floating,
}

/// A Spotify playlist, by its address and name.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Playlist {
    pub uri: String,
    pub name: String,
}

/// What is kept. The Client ID isn't a secret (the refresh token is, and lives in the system's secret store).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub client_id: String,
    pub open: bool,
    pub dock: Dock,
    /// The Audioscapes that are Spotify playlists, by the Audioscape's name.
    pub scapes: BTreeMap<String, Playlist>,
}

impl Saved {
    pub fn from_text(text: &str) -> Saved {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// The Audioscape names that aren't there any more are forgotten. True if any were.
    pub fn prune(&mut self, names: &[String]) -> bool {
        let before = self.scapes.len();
        self.scapes.retain(|name, _| names.contains(name));
        self.scapes.len() != before
    }

    /// An Audioscape renamed keeps its playlist.
    pub fn renamed(&mut self, old: &str, new: &str) {
        if let Some(playlist) = self.scapes.remove(old) {
            self.scapes.insert(new.to_string(), playlist);
        }
    }
}

pub fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("spotify.json"))
}

/// What the Audioscape rule asks of Spotify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Start this playlist, shuffled.
    Start(String),
    Pause,
    Resume,
}

/// The rule, remembering what it has started.
#[derive(Debug, Default)]
pub struct Scape {
    current: Option<String>,
    /// Paused here for a sound of Limoniter's own.
    held: bool,
}

impl Scape {
    /// Whether a playlist is the Audioscape now (and so Spotify is left to this rule, not to the one-sound courtesy).
    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    /// `wanted` is the playlist the front theme's Audioscape is, when Audioscapes are on and not paused and Spotify is
    /// signed in; `sounding` is whether Limoniter is making a sound of its own.
    pub fn tick(&mut self, wanted: Option<&str>, sounding: bool) -> Option<Do> {
        match (wanted, self.current.as_deref()) {
            (Some(want), Some(have)) if want == have => {
                if sounding && !self.held {
                    self.held = true;
                    Some(Do::Pause)
                } else if !sounding && self.held {
                    self.held = false;
                    Some(Do::Resume)
                } else {
                    None
                }
            }
            // A different playlist, or the first: not started over a sound, but once it's quiet.
            (Some(want), _) => {
                if sounding {
                    return None;
                }
                self.current = Some(want.to_string());
                self.held = false;
                Some(Do::Start(want.to_string()))
            }
            (None, Some(_)) => {
                self.current = None;
                // Already paused for a sound: nothing more to pause.
                let held = std::mem::take(&mut self.held);
                (!held).then_some(Do::Pause)
            }
            (None, None) => None,
        }
    }
}
