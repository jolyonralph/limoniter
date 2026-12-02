//! Folders for themes. One set of folders is shared by the document themes and the window themes, so making,
//! renaming or deleting a folder in one list does the same in the other, and an empty folder shows in both.
//! Folders go one level deep. Limoniter's own themes (and those from VS Code extensions) always sit in a folder
//! called Default that can't be changed; the person's own themes sit in their folders or at the root.

use std::collections::{BTreeMap, BTreeSet};

/// The folder for the themes that come with Limoniter.
pub const DEFAULT: &str = "Default";

/// Which list a theme is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Window,
}

/// The folders, which of the person's themes are in which, and which folders are open in the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    names: Vec<String>,
    documents: BTreeMap<String, String>,
    windows: BTreeMap<String, String>,
    open: BTreeSet<String>,
}

impl Default for Folders {
    fn default() -> Self {
        // The Default folder is open the first time, so the themes are in sight.
        Folders { names: Vec::new(), documents: BTreeMap::new(), windows: BTreeMap::new(), open: BTreeSet::from([DEFAULT.to_string()]) }
    }
}

/// Themes grouped for a list or menu: the Default folder first, then the person's folders by name (empty ones too),
/// then the themes at the root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Groups {
    pub folders: Vec<(String, Vec<String>)>,
    pub root: Vec<String>,
}

fn by_name(a: &String, b: &String) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

impl Folders {
    fn map(&self, kind: Kind) -> &BTreeMap<String, String> {
        match kind {
            Kind::Document => &self.documents,
            Kind::Window => &self.windows,
        }
    }

    fn map_mut(&mut self, kind: Kind) -> &mut BTreeMap<String, String> {
        match kind {
            Kind::Document => &mut self.documents,
            Kind::Window => &mut self.windows,
        }
    }

    /// The person's folders, by name.
    pub fn names(&self) -> Vec<String> {
        let mut names = self.names.clone();
        names.sort_by(by_name);
        names
    }

    pub fn exists(&self, folder: &str) -> bool {
        self.names.iter().any(|n| n == folder)
    }

    /// The folder a theme of the person's is in, if it's in one.
    pub fn folder_of(&self, kind: Kind, theme: &str) -> Option<&str> {
        self.map(kind).get(theme).map(String::as_str).filter(|f| self.exists(f))
    }

    /// What's wrong with a name for a folder, if anything. `except` is the folder being renamed.
    fn check(&self, name: &str, except: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(crate::i18n::tr("A folder needs a name.").to_string());
        }
        if name.contains(['\u{1}', '\n', '\r', '/', '\\']) {
            return Err(crate::i18n::tr("A folder's name can't have a slash or a line break in it.").to_string());
        }
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        if same(DEFAULT) || self.names.iter().any(|n| same(n) && Some(n.as_str()) != except) {
            return Err(crate::i18n::tf!("There's already a folder called {name}."));
        }
        Ok(name.to_string())
    }

    /// Makes a folder, open. Gives back its name as kept.
    pub fn add(&mut self, name: &str) -> Result<String, String> {
        let name = self.check(name, None)?;
        self.names.push(name.clone());
        self.open.insert(name.clone());
        Ok(name)
    }

    /// Renames a folder; its themes go with it, in both lists.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<String, String> {
        if !self.exists(old) {
            return Err(crate::i18n::tr("The folder called Default can't be renamed.").to_string());
        }
        let new = self.check(new, Some(old))?;
        for n in &mut self.names {
            if n == old {
                n.clone_from(&new);
            }
        }
        for map in [&mut self.documents, &mut self.windows] {
            for folder in map.values_mut() {
                if folder == old {
                    folder.clone_from(&new);
                }
            }
        }
        if self.open.remove(old) {
            self.open.insert(new.clone());
        }
        Ok(new)
    }

    /// Takes a folder away. Its themes go to the root; none is deleted.
    pub fn delete(&mut self, folder: &str) {
        self.names.retain(|n| n != folder);
        self.documents.retain(|_, f| f != folder);
        self.windows.retain(|_, f| f != folder);
        self.open.remove(folder);
    }

    /// Puts a theme of the person's in a folder, or at the root with `None`. A folder that isn't there is ignored.
    pub fn assign(&mut self, kind: Kind, theme: &str, folder: Option<&str>) {
        match folder {
            Some(f) if self.exists(f) => {
                self.map_mut(kind).insert(theme.to_string(), f.to_string());
            }
            _ => {
                self.map_mut(kind).remove(theme);
            }
        }
    }

    /// A theme has gone: it needs no place.
    pub fn forget(&mut self, kind: Kind, theme: &str) {
        self.map_mut(kind).remove(theme);
    }

    /// A theme has a new name and keeps its folder.
    pub fn rename_theme(&mut self, kind: Kind, old: &str, new: &str) {
        if let Some(folder) = self.map_mut(kind).remove(old) {
            self.map_mut(kind).insert(new.to_string(), folder);
        }
    }

    /// Whether a folder shows its themes in the lists.
    pub fn is_open(&self, folder: &str) -> bool {
        self.open.contains(folder)
    }

    pub fn set_open(&mut self, folder: &str, open: bool) {
        if open {
            self.open.insert(folder.to_string());
        } else {
            self.open.remove(folder);
        }
    }

    /// Themes by folder. `themes` are the names and whether each is one of Limoniter's own.
    pub fn groups(&self, kind: Kind, themes: &[(String, bool)]) -> Groups {
        let mut default: Vec<String> = themes.iter().filter(|(_, own)| *own).map(|(n, _)| n.clone()).collect();
        default.sort_by(by_name);
        let mut folders = vec![(DEFAULT.to_string(), default)];
        folders.extend(self.names().into_iter().map(|f| (f, Vec::new())));
        let mut root = Vec::new();
        for (name, built_in) in themes {
            if *built_in {
                continue;
            }
            match self.folder_of(kind, name).and_then(|f| folders.iter_mut().find(|(n, _)| n == f)) {
                Some((_, list)) => list.push(name.clone()),
                None => root.push(name.clone()),
            }
        }
        for (_, list) in folders.iter_mut().skip(1) {
            list.sort_by(by_name);
        }
        root.sort_by(by_name);
        Groups { folders, root }
    }

    /// Forgets the places of themes that aren't there, so the file doesn't fill with them.
    pub fn keep_only(&mut self, documents: impl Fn(&str) -> bool, windows: impl Fn(&str) -> bool) {
        self.documents.retain(|n, _| documents(n));
        self.windows.retain(|n, _| windows(n));
    }

    /// The lines kept in the settings, and again in a file of their own that an older Limoniter leaves alone.
    pub fn to_text(&self) -> String {
        let mut out = String::from("theme_folders_set=yes\n");
        for name in self.names() {
            out += &format!("theme_folder={name}\n");
        }
        for (key, map) in [("d", &self.documents), ("w", &self.windows)] {
            for (theme, folder) in map.iter().filter(|(_, f)| self.exists(f)) {
                out += &format!("theme_in={key}\u{1}{}\u{1}{folder}\n", theme.replace(['\n', '\u{1}'], " "));
            }
        }
        for name in &self.open {
            out += &format!("theme_folder_open={name}\n");
        }
        out
    }

    /// Whether the text says anything about folders, even that there are none.
    pub fn is_written_in(text: &str) -> bool {
        text.lines().any(|l| l.starts_with("theme_folders_set="))
    }

    /// Reads what `to_text` wrote. Text without any folders gives none, so all themes are at the root.
    pub fn from_text(text: &str) -> Self {
        let mut folders = Folders::default();
        if !Self::is_written_in(text) {
            return folders;
        }
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if key == "theme_folder" {
                let _ = folders.add(value);
            }
        }
        // `add` opens each folder; only those written as open stay so.
        folders.open = text.lines().filter_map(|l| l.strip_prefix("theme_folder_open=")).map(str::to_string).collect();
        for line in text.lines() {
            let Some(("theme_in", value)) = line.split_once('=') else { continue };
            let mut parts = value.split('\u{1}');
            let (Some(kind), Some(theme), Some(folder)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let kind = if kind == "w" { Kind::Window } else { Kind::Document };
            folders.assign(kind, theme, Some(folder));
        }
        folders
    }
}

/// The file beside the backdrops where the folders are written a second time: a Limoniter from before folders
/// rewrites the settings without them, and this file is how they come back.
pub fn side_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::backdrop::folder().map(|dir| dir.join("theme-folders.txt"))
}

/// The menu form of themes in folders: a submenu for each folder (Default first, then the person's, by name), then
/// the themes at the root. `item` draws one theme and says whether it was picked.
pub fn grouped_menu(ui: &mut eframe::egui::Ui, groups: &Groups, mut item: impl FnMut(&mut eframe::egui::Ui, &str)) {
    for (folder, list) in &groups.folders {
        if list.is_empty() {
            continue;
        }
        let title = if folder == DEFAULT { crate::i18n::tr(DEFAULT).to_string() } else { folder.clone() };
        crate::fit::menu_button(ui, title, |ui| {
            for name in list {
                item(ui, name);
            }
        });
    }
    for name in &groups.root {
        item(ui, name);
    }
}

/// The same grouping in a drop-down list, where a submenu isn't safe: each folder's name as a heading, with its
/// themes under it, then the themes at the root.
pub fn grouped_list(ui: &mut eframe::egui::Ui, groups: &Groups, mut item: impl FnMut(&mut eframe::egui::Ui, &str)) {
    for (folder, list) in &groups.folders {
        if list.is_empty() {
            continue;
        }
        let title = if folder == DEFAULT { crate::i18n::tr(DEFAULT).to_string() } else { folder.clone() };
        ui.label(eframe::egui::RichText::new(title).small().color(crate::theme::text_faint()));
        for name in list {
            item(ui, name);
        }
    }
    if !groups.root.is_empty() && groups.folders.iter().any(|(_, l)| !l.is_empty()) {
        ui.separator();
    }
    for name in &groups.root {
        item(ui, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themes(own: &[&str], custom: &[&str]) -> Vec<(String, bool)> {
        own.iter().map(|n| (n.to_string(), true)).chain(custom.iter().map(|n| (n.to_string(), false))).collect()
    }

    #[test]
    fn built_ins_are_in_default_and_cannot_be_put_elsewhere() {
        let mut f = Folders::default();
        f.add("Mine").unwrap();
        f.assign(Kind::Document, "Nord", Some("Mine"));
        let groups = f.groups(Kind::Document, &themes(&["Nord", "Dracula"], &["Home"]));
        assert_eq!(groups.folders[0], (DEFAULT.to_string(), vec!["Dracula".to_string(), "Nord".to_string()]), "own themes stay in Default, by name");
        assert_eq!(groups.folders[1], ("Mine".to_string(), vec![]));
        assert_eq!(groups.root, vec!["Home".to_string()]);
        assert!(f.add("default").is_err() && f.rename("Default", "X").is_err(), "Default is fixed");
    }

    #[test]
    fn folders_are_made_renamed_and_deleted_with_their_themes() {
        let mut f = Folders::default();
        assert!(f.add("  ").is_err() && f.add("a/b").is_err());
        f.add("Dark").unwrap();
        assert!(f.add("dark").is_err(), "no two alike");
        f.assign(Kind::Document, "Mine", Some("Dark"));
        f.assign(Kind::Window, "Mine", Some("Dark"));
        assert_eq!(f.rename("Dark", "Night").unwrap(), "Night");
        assert_eq!(f.folder_of(Kind::Document, "Mine"), Some("Night"));
        assert_eq!(f.folder_of(Kind::Window, "Mine"), Some("Night"), "one set of folders for both lists");
        f.delete("Night");
        assert_eq!(f.folder_of(Kind::Document, "Mine"), None);
        let groups = f.groups(Kind::Window, &themes(&[], &["Mine"]));
        assert_eq!(groups.root, vec!["Mine".to_string()], "the theme is at the root, not gone");
    }

    #[test]
    fn folders_and_places_round_trip_with_empty_folders_and_open_state() {
        let mut f = Folders::default();
        f.add("Empty").unwrap();
        f.add("Full").unwrap();
        f.set_open("Full", false);
        f.set_open(DEFAULT, false);
        f.assign(Kind::Document, "A", Some("Full"));
        f.assign(Kind::Window, "B", Some("Full"));
        let back = Folders::from_text(&f.to_text());
        assert_eq!(back, f);
        assert!(back.exists("Empty") && !back.is_open("Full") && !back.is_open(DEFAULT) && back.is_open("Empty"));
    }

    #[test]
    fn settings_without_folders_put_everything_at_the_root() {
        let f = Folders::from_text("window_theme=Nord\ncustom_theme=x\n");
        assert!(f.names().is_empty() && !Folders::is_written_in("window_theme=Nord\n"));
        assert!(f.is_open(DEFAULT));
        assert_eq!(f.groups(Kind::Document, &themes(&[], &["A"])).root, vec!["A".to_string()]);
    }
}
