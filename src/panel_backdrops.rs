//! What a theme keeps behind the side panels, and which backdrop each panel gets. A theme can give the Project,
//! Functions and AI agents panels a picture or a gradient each, and one more for every other side panel that has a
//! frame of the usual kind. A project's own pictures (`panel_pictures`) win over the theme's, panel by panel. Either
//! may be a gradient (`backdrop_gradient`); the picture or gradient is worked on and drawn by `backdrop`.
//!
//! In a theme file each is two lines (`panel_backdrop_project = file`, `panel_backdrop_project_strength = 40`). They
//! are lines an older Limoniter doesn't know: it keeps them in the theme and writes them back as they were.

use crate::backdrop::{Backdrop, Fit};
use crate::panel_pictures::{PanelPictures, Picture};
use crate::theme::DocumentTheme;
use std::collections::HashMap;

/// The name that stands for the editor's own backdrop in place of a picture file.
pub const SAME_AS_EDITOR: &str = "editor";

/// The panels a theme can give a backdrop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Project,
    Functions,
    Agents,
    /// Every other side panel (Explorer, Bookmarks, Search, and so on).
    Others,
}

impl Which {
    pub const ALL: [Which; 4] = [Which::Project, Which::Functions, Which::Agents, Which::Others];

    pub fn key(self) -> &'static str {
        match self {
            Which::Project => "project",
            Which::Functions => "functions",
            Which::Agents => "agents",
            Which::Others => "others",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Which::Project => "Project panel",
            Which::Functions => "Functions panel",
            Which::Agents => "AI agents panel",
            Which::Others => "Other side panels",
        }
    }

    /// The panel a dock's id is for.
    pub fn of_dock(id: &str) -> Which {
        match id {
            "project-panel" => Which::Project,
            "functions-panel" => Which::Functions,
            "agents-panel" => Which::Agents,
            _ => Which::Others,
        }
    }
}

/// A theme's backdrops for its panels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelBackdrops {
    pub project: Option<Picture>,
    pub functions: Option<Picture>,
    pub agents: Option<Picture>,
    pub others: Option<Picture>,
}

impl PanelBackdrops {
    pub fn is_empty(&self) -> bool {
        *self == PanelBackdrops::default()
    }

    pub fn get(&self, which: Which) -> &Option<Picture> {
        match which {
            Which::Project => &self.project,
            Which::Functions => &self.functions,
            Which::Agents => &self.agents,
            Which::Others => &self.others,
        }
    }

    pub fn get_mut(&mut self, which: Which) -> &mut Option<Picture> {
        match which {
            Which::Project => &mut self.project,
            Which::Functions => &mut self.functions,
            Which::Agents => &mut self.agents,
            Which::Others => &mut self.others,
        }
    }

    /// Whether a theme file's key is one of those this reads, so that a key from a newer Limoniter isn't taken for one.
    pub fn knows(key: &str) -> bool {
        Which::ALL.iter().any(|w| key == format!("panel_backdrop_{}", w.key()) || key == format!("panel_backdrop_{}_strength", w.key()))
    }

    /// The lines a theme file holds: nothing for a panel with no backdrop.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for which in Which::ALL {
            if let Some(p) = self.get(which) {
                out += &format!("panel_backdrop_{} = {}\npanel_backdrop_{}_strength = {}\n", which.key(), p.file, which.key(), p.strength.clamp(0, 100));
            }
        }
        out
    }

    pub fn from_values(values: &HashMap<String, String>) -> PanelBackdrops {
        let mut out = PanelBackdrops::default();
        for which in Which::ALL {
            let Some(file) = values.get(&format!("panel_backdrop_{}", which.key())).filter(|f| !f.is_empty()) else { continue };
            let mut picture = Picture::new(file);
            if let Some(strength) = values.get(&format!("panel_backdrop_{}_strength", which.key())).and_then(|v| v.parse::<i32>().ok()) {
                picture.strength = strength.clamp(0, 100);
            }
            *out.get_mut(which) = Some(picture);
        }
        out
    }
}

/// The backdrop for a picture of a panel: the editor's own backdrop (at this strength) when the picture says "same as
/// the editor's", else the picture or gradient itself. None when it refers to an editor with no backdrop.
pub fn backdrop_of(picture: &Picture, editor: Option<&Backdrop>) -> Option<Backdrop> {
    if picture.file != SAME_AS_EDITOR {
        return Some(picture.backdrop());
    }
    let editor = editor?;
    Some(Backdrop { strength: picture.strength.clamp(0, 100), fit: Fit::Fill, stays_put: true, follows_file: false, behind_panels: false, keep_readable: true, ..editor.showing(&editor.file) })
}

/// The backdrop each panel is drawn with now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub project: Option<Backdrop>,
    pub functions: Option<Backdrop>,
    pub agents: Option<Backdrop>,
    pub others: Option<Backdrop>,
    /// One over both the Project and Functions panels when they're stacked and the project asks for that.
    pub both: Option<Backdrop>,
}

impl Resolved {
    pub fn is_empty(&self) -> bool {
        *self == Resolved::default()
    }

    pub fn for_panel(&self, which: Which) -> Option<&Backdrop> {
        match which {
            Which::Project => self.project.as_ref(),
            Which::Functions => self.functions.as_ref(),
            Which::Agents => self.agents.as_ref(),
            Which::Others => self.others.as_ref(),
        }
    }
}

/// Chooses each panel's backdrop: the project's own picture for that panel, else the theme's.
pub fn resolve(project: Option<&PanelPictures>, stacked: bool, theme: &DocumentTheme) -> Resolved {
    let editor = theme.backdrop.as_ref();
    let theme_one = |which: Which| theme.panels.get(which).as_ref().and_then(|p| backdrop_of(p, editor));
    let own = |pick: fn(&PanelPictures) -> &Option<Picture>| project.and_then(|p| pick(p).as_ref()).map(Picture::backdrop);
    if let Some(both) = project.filter(|p| stacked && p.one_over_both).and_then(|p| p.both.as_ref()) {
        return Resolved { both: Some(both.backdrop()), agents: own(|p| &p.agents).or_else(|| theme_one(Which::Agents)), others: theme_one(Which::Others), ..Resolved::default() };
    }
    Resolved {
        project: own(|p| &p.project).or_else(|| theme_one(Which::Project)),
        functions: own(|p| &p.functions).or_else(|| theme_one(Which::Functions)),
        agents: own(|p| &p.agents).or_else(|| theme_one(Which::Agents)),
        others: theme_one(Which::Others),
        both: None,
    }
}

#[cfg(test)]
#[path = "panel_backdrops_tests.rs"]
mod tests;
