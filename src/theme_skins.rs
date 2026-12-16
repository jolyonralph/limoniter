//! Which LimAmp skin a theme brings: a window theme can name one, and a document theme can too, which wins while a
//! document with that theme is in front. They're kept by theme name in a file of their own beside the Audioscapes
//! (themes that come with Limoniter can have one too, and a Limoniter from before this leaves the file alone).

use std::collections::BTreeMap;
use std::path::PathBuf;

/// What a theme says about the skin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// LimAmp's own skin, drawn in code.
    Own,
    /// A classic `.wsz` skin, by its path.
    File(String),
    /// One of LimAmp's own skins held fixed (`limamp:light`, `limamp:dark`, `limamp:grey` or `limamp:matched`).
    Fixed(String),
}

impl Choice {
    /// The skin as LimAmp's settings name it: none is its own.
    pub fn path(&self) -> Option<String> {
        match self {
            Choice::Own => None,
            Choice::File(p) | Choice::Fixed(p) => Some(p.clone()),
        }
    }

    fn to_value(&self) -> String {
        match self {
            Choice::Own => "own".into(),
            Choice::Fixed(p) => p.clone(),
            Choice::File(p) => format!("file:{}", p.replace(['\n', '\r', '\u{1}'], " ")),
        }
    }

    fn from_value(v: &str) -> Option<Choice> {
        match v {
            "own" => Some(Choice::Own),
            "limamp:light" | "limamp:dark" | "limamp:grey" | "limamp:matched" => Some(Choice::Fixed(v.to_string())),
            _ => v.strip_prefix("file:").filter(|p| !p.is_empty()).map(|p| Choice::File(p.to_string())),
        }
    }
}

/// Which list of themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Window,
    Document,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeSkins {
    window: BTreeMap<String, Choice>,
    document: BTreeMap<String, Choice>,
}

impl ThemeSkins {
    fn map(&self, kind: Kind) -> &BTreeMap<String, Choice> {
        match kind {
            Kind::Window => &self.window,
            Kind::Document => &self.document,
        }
    }

    fn map_mut(&mut self, kind: Kind) -> &mut BTreeMap<String, Choice> {
        match kind {
            Kind::Window => &mut self.window,
            Kind::Document => &mut self.document,
        }
    }

    pub fn get(&self, kind: Kind, theme: &str) -> Option<&Choice> {
        self.map(kind).get(theme)
    }

    /// Names a skin for a theme, or (with none) takes it away.
    pub fn set(&mut self, kind: Kind, theme: &str, choice: Option<Choice>) {
        match choice {
            Some(c) => {
                self.map_mut(kind).insert(theme.to_string(), c);
            }
            None => {
                self.map_mut(kind).remove(theme);
            }
        }
    }

    /// The skin to show: the document theme in front's, else the window theme's, else (none) LimAmp's own choice.
    pub fn pick(&self, document_theme: Option<&str>, window_theme: Option<&str>) -> Option<Choice> {
        document_theme.and_then(|d| self.document.get(d)).or_else(|| window_theme.and_then(|w| self.window.get(w))).cloned()
    }

    /// A theme has a new name and keeps its skin.
    pub fn rename(&mut self, kind: Kind, old: &str, new: &str) {
        if let Some(c) = self.map_mut(kind).remove(old) {
            self.map_mut(kind).insert(new.to_string(), c);
        }
    }

    pub fn copy(&mut self, kind: Kind, from: &str, to: &str) {
        if let Some(c) = self.map(kind).get(from).cloned() {
            self.map_mut(kind).insert(to.to_string(), c);
        }
    }

    pub fn remove(&mut self, kind: Kind, theme: &str) {
        self.map_mut(kind).remove(theme);
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (key, map) in [("window", &self.window), ("document", &self.document)] {
            for (theme, choice) in map {
                out += &format!("{key}\u{1}{}\u{1}{}\n", theme.replace(['\n', '\r', '\u{1}'], " "), choice.to_value());
            }
        }
        out
    }

    pub fn from_text(text: &str) -> ThemeSkins {
        let mut skins = ThemeSkins::default();
        for line in text.lines() {
            let mut parts = line.split('\u{1}');
            let (Some(key), Some(theme), Some(value)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let kind = match key {
                "window" => Kind::Window,
                "document" => Kind::Document,
                _ => continue,
            };
            if let Some(choice) = Choice::from_value(value) {
                skins.map_mut(kind).insert(theme.to_string(), choice);
            }
        }
        skins
    }
}

pub fn skins_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|dir| dir.join("theme-skins.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_theme_wins_then_the_window_theme_then_nothing() {
        let mut s = ThemeSkins::default();
        assert_eq!(s.pick(Some("Doc"), Some("Win")), None);
        s.set(Kind::Window, "Win", Some(Choice::File("/skins/w.wsz".into())));
        assert_eq!(s.pick(Some("Doc"), Some("Win")), Some(Choice::File("/skins/w.wsz".into())));
        s.set(Kind::Document, "Doc", Some(Choice::File("/skins/d.wsz".into())));
        assert_eq!(s.pick(Some("Doc"), Some("Win")), Some(Choice::File("/skins/d.wsz".into())));
        // Another document theme in front falls back to the window theme's.
        assert_eq!(s.pick(Some("Other"), Some("Win")), Some(Choice::File("/skins/w.wsz".into())));
        // A document theme can say "LimAmp's own" over a window theme's skin.
        s.set(Kind::Document, "Doc", Some(Choice::Own));
        assert_eq!(s.pick(Some("Doc"), Some("Win")).map(|c| c.path()), Some(None));
        s.set(Kind::Document, "Doc", None);
        assert_eq!(s.pick(Some("Doc"), None), None);
    }

    #[test]
    fn skins_are_kept_with_the_themes_and_follow_their_names() {
        let mut s = ThemeSkins::default();
        s.set(Kind::Window, "Calm", Some(Choice::File("/s/a b.wsz".into())));
        s.set(Kind::Document, "Night", Some(Choice::Own));
        assert_eq!(ThemeSkins::from_text(&s.to_text()), s);
        s.rename(Kind::Document, "Night", "Dusk");
        s.copy(Kind::Window, "Calm", "Calm (copy)");
        assert_eq!(s.get(Kind::Document, "Dusk"), Some(&Choice::Own));
        assert_eq!(s.get(Kind::Document, "Night"), None);
        assert_eq!(s.get(Kind::Window, "Calm (copy)"), s.get(Kind::Window, "Calm"));
        s.remove(Kind::Window, "Calm");
        assert_eq!(s.get(Kind::Window, "Calm"), None);
        assert_eq!(ThemeSkins::from_text("junk\nwindow\u{1}x\u{1}file:\nbad\u{1}x\u{1}own\n"), ThemeSkins::default());
    }
}
