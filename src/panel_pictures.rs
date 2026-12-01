//! The pictures a project keeps behind its Project and Functions panels. The picture is processed and drawn by
//! `crate::backdrop`, as the editor's backdrop is; this is only what the project keeps (which picture, how strongly)
//! and how that becomes a backdrop that keeps the panel's text readable.

use crate::backdrop::{Backdrop, Fit};
use serde_json::{Value, json};

/// A picture behind a panel and how much of it shows, 0 to 100.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// A file name in Limoniter's folder for themes' pictures, as a theme's backdrop has.
    pub file: String,
    pub strength: i32,
}

impl Picture {
    pub fn new(file: &str) -> Self {
        Picture { file: file.to_string(), strength: 40 }
    }

    /// The picture as a backdrop: covering the panel, cropped, still while the panel scrolls, and held back until
    /// the panel's text can be read on every part of it.
    pub fn backdrop(&self) -> Backdrop {
        let mut b = Backdrop::new(&self.file);
        b.strength = self.strength.clamp(0, 100);
        b.fit = Fit::Fill;
        b.stays_put = true;
        b.follows_file = false;
        b.keep_readable = true;
        b
    }

    fn to_json(&self) -> Value {
        json!({ "file": self.file, "strength": self.strength })
    }

    fn from_json(value: Option<&Value>) -> Option<Picture> {
        let value = value?;
        let file = value.get("file").and_then(Value::as_str).filter(|f| !f.is_empty())?;
        let strength = value.get("strength").and_then(Value::as_i64).map_or(40, |s| s.clamp(0, 100) as i32);
        Some(Picture { file: file.to_string(), strength })
    }
}

/// What a project keeps behind its panels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelPictures {
    pub project: Option<Picture>,
    pub functions: Option<Picture>,
    /// When the two panels are stacked: one picture over both, in place of the two.
    pub one_over_both: bool,
    pub both: Option<Picture>,
}

impl PanelPictures {
    pub fn is_empty(&self) -> bool {
        *self == PanelPictures::default()
    }

    /// Whether there's any picture to draw for the panels as they're shown now.
    pub fn any_shown(&self, stacked: bool) -> bool {
        if stacked && self.one_over_both { self.both.is_some() } else { self.project.is_some() || self.functions.is_some() }
    }

    pub fn to_json(&self) -> Value {
        let mut value = json!({});
        for (name, picture) in [("project", &self.project), ("functions", &self.functions), ("both", &self.both)] {
            if let Some(picture) = picture {
                value[name] = picture.to_json();
            }
        }
        if self.one_over_both {
            value["one_over_both"] = json!(true);
        }
        value
    }

    pub fn from_json(value: Option<&Value>) -> Self {
        let Some(value) = value else { return Self::default() };
        PanelPictures {
            project: Picture::from_json(value.get("project")),
            functions: Picture::from_json(value.get("functions")),
            both: Picture::from_json(value.get("both")),
            one_over_both: value.get("one_over_both").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_round_trip_and_empty_is_not_written() {
        assert!(PanelPictures::default().is_empty());
        let pictures = PanelPictures { project: Some(Picture { file: "a.png".into(), strength: 25 }), functions: None, one_over_both: true, both: Some(Picture::new("b.png")) };
        let back = PanelPictures::from_json(Some(&pictures.to_json()));
        assert_eq!(back, pictures);
        assert!(back.any_shown(true) && back.any_shown(false));
        assert!(!PanelPictures { one_over_both: true, both: None, ..pictures.clone() }.any_shown(true));
        assert_eq!(PanelPictures::from_json(Some(&json!({ "project": { "file": "" } }))), PanelPictures::default());
    }

    #[test]
    fn the_backdrop_covers_and_keeps_text_readable() {
        let b = Picture { file: "a.png".into(), strength: 500 }.backdrop();
        assert!(b.keep_readable && b.stays_put && b.fit == Fit::Fill);
        assert_eq!(b.strength, 100);
    }
}
