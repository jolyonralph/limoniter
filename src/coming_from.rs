//! Coming from…: the model, without any window. Another editor's settings found on this computer are read into
//! `Source`s, each a list of `Item`s grouped (Settings, Keys, Themes…) with a tick; `apply` brings across what's
//! ticked. Finding writes nothing; applying writes only into the folders it's given and gives back the new
//! settings text, so the host can back the old up first and put the new in use.
//!
//! One module for each editor reads its files: `coming_from_vscode`, `coming_from_ultraedit`, `coming_from_jetbrains`,
//! `coming_from_vim`.
//! Passwords, tokens and keys in another editor's files are never read.

use crate::i18n::{tf, tr};
use crate::user_keys::{Binding, Preset};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Which editor a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    VsCode,
    UltraEdit,
    JetBrains,
    Vim,
}

/// What a kind of thing found is called in the box, in the order they're listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Settings,
    Keys,
    Themes,
    Snippets,
    Grammars,
    TagLists,
    Extensions,
    Folders,
    Favourites,
    Servers,
}

impl Group {
    pub const ALL: [Self; 10] = [Self::Settings, Self::Keys, Self::Themes, Self::Snippets, Self::Grammars, Self::TagLists, Self::Extensions, Self::Folders, Self::Favourites, Self::Servers];

    pub fn title(self) -> String {
        (match self {
            Self::Settings => tr("Settings"),
            Self::Keys => tr("Keys"),
            Self::Themes => tr("Themes"),
            Self::Snippets => tr("Snippets"),
            Self::Grammars => tr("Grammars"),
            Self::TagLists => tr("Tag lists"),
            Self::Extensions => tr("Extensions"),
            Self::Folders => tr("Recent folders and projects"),
            Self::Favourites => tr("Favourite files"),
            Self::Servers => tr("Servers (without passwords)"),
        })
        .to_string()
    }
}

/// One colour theme read from another editor, as far as Limoniter's themes go.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSpec {
    pub name: String,
    pub light: bool,
    pub back: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
    pub selection: Option<[u8; 3]>,
    pub line: Option<[u8; 3]>,
    pub caret: Option<[u8; 3]>,
    pub gutter_back: Option<[u8; 3]>,
    pub gutter_text: Option<[u8; 3]>,
    /// Syntax colours: comment, string, keyword, number, function, type, constant.
    pub words: [Option<[u8; 3]>; 7],
}

/// What bringing one item across does.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A line of Limoniter's settings file, replacing any line with the same name; an empty value removes it.
    Setting { key: String, value: String },
    /// A line added to a list in the settings file (recent projects, favourite files, servers), if it isn't there.
    Add { key: String, value: String },
    /// Limoniter's snippets gain this one (the same name is left alone).
    Snippet { name: String, body: String },
    Key(Binding),
    Preset(Preset),
    Theme(ThemeSpec),
    /// A sublime-syntax grammar file for the grammars folder.
    Grammar { file: String, text: String },
    /// A list of tags for the tag lists folder: label and what's put in. (No reader makes one yet: UltraEdit's
    /// `taglist.txt` isn't read; the way in is tested.)
    #[allow(dead_code)]
    TagList { name: String, items: Vec<(String, String)> },
    /// A VS Code extension's folder, copied to Limoniter's extensions.
    Extension { folder: PathBuf, id: String },
}

/// One thing found, with a tick.
#[derive(Clone, Debug)]
pub struct Item {
    pub group: Group,
    /// What it is in the other editor.
    pub title: String,
    /// What it is in Limoniter now (empty if there's nothing to say).
    pub now: String,
    /// What it would become.
    pub becomes: String,
    /// Why it can't come across, or what's changed on the way.
    pub note: String,
    /// None for something that can't come across: it's listed with its note, and can't be ticked.
    pub change: Option<Change>,
    pub ticked: bool,
}

impl Item {
    pub fn new(group: Group, title: impl Into<String>, change: Change) -> Self {
        Self { group, title: title.into(), now: String::new(), becomes: String::new(), note: String::new(), change: Some(change), ticked: true }
    }

    /// Something found that can't come across.
    pub fn left(group: Group, title: impl Into<String>, note: impl Into<String>) -> Self {
        Self { group, title: title.into(), now: String::new(), becomes: String::new(), note: note.into(), change: None, ticked: false }
    }

    pub fn becomes(mut self, now: impl Into<String>, becomes: impl Into<String>) -> Self {
        self.now = now.into();
        self.becomes = becomes.into();
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}

/// An editor's settings found in one place.
#[derive(Clone, Debug)]
pub struct Source {
    #[allow(dead_code)] // Which editor it is: for the box to tell them apart when it needs to.
    pub editor: Editor,
    /// What the box calls it: "VS Code", "VS Code Insiders", "PyCharm 2024.1".
    pub label: String,
    pub folder: PathBuf,
    pub items: Vec<Item>,
}

impl Source {
    pub fn ticked(&self) -> usize {
        self.items.iter().filter(|i| i.ticked && i.change.is_some()).count()
    }

    pub fn set_all(&mut self, on: bool) {
        for item in self.items.iter_mut().filter(|i| i.change.is_some()) {
            item.ticked = on;
        }
    }
}

// ---------- Where to look ----------

/// The folders other editors keep their settings under. Tests give their own; nothing here reads the real ones
/// except `from_env`, which only the window calls.
#[derive(Clone, Debug, Default)]
pub struct Roots {
    pub home: PathBuf,
    /// %APPDATA% on Windows.
    pub appdata: Option<PathBuf>,
    /// ~/.config on Linux.
    pub config: Option<PathBuf>,
    /// ~/Library/Application Support on a Mac.
    pub support: Option<PathBuf>,
}

impl Roots {
    pub fn from_env() -> Self {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        let config = if cfg!(windows) { None } else { Some(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"))) };
        let support = cfg!(target_os = "macos").then(|| home.join("Library").join("Application Support"));
        Self { home, appdata, config, support }
    }

    /// The folders an editor's own folder may be in, whichever system this is.
    pub fn app_dirs(&self) -> Vec<PathBuf> {
        [self.appdata.clone(), self.config.clone(), self.support.clone()].into_iter().flatten().collect()
    }
}

/// Everything found on this computer, in the order VS Code, UltraEdit, JetBrains, Vim.
pub fn find(roots: &Roots) -> Vec<Source> {
    let mut all = crate::coming_from_vscode::find(roots);
    all.extend(crate::coming_from_ultraedit::find(roots));
    all.extend(crate::coming_from_jetbrains::find(roots));
    all.extend(crate::coming_from_vim::find(roots));
    all
}

/// An exported file: UltraEdit's settings (an .ini), a JetBrains settings ZIP, or a VS Code settings.json.
pub fn find_in_file(path: &Path) -> Result<Source, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
    if bytes.starts_with(b"PK") {
        let tree = Zip::from_bytes(bytes)?;
        return crate::coming_from_jetbrains::read(&tree, path, tr("JetBrains settings ZIP"));
    }
    let text = decode(&bytes);
    if crate::coming_from_vim::is_vimrc(&name) {
        return Ok(crate::coming_from_vim::read(path, "Vim", &text));
    }
    if name.ends_with(".ini") || name.ends_with(".uec") || text.trim_start().starts_with('[') {
        return Ok(crate::coming_from_ultraedit::read_ini_file(path, &text));
    }
    if name.ends_with(".json") || name.ends_with(".jsonc") {
        return crate::coming_from_vscode::read_settings_file(path, &text);
    }
    Err(tf!("{} isn't one Limoniter knows: an UltraEdit .ini, a JetBrains settings ZIP, a VS Code settings.json.", path.display()))
}

/// A file's text, whether it's UTF-8 or UTF-16 (UltraEdit's 64-bit .ini is).
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return String::from_utf16_lossy(&units);
    }
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{FEFF}').unwrap_or(&text).to_string()
}

// ---------- Folders, on disk or in a ZIP ----------

/// Files read by their place in a folder, so a readers works the same on a folder and on an exported ZIP.
pub trait Tree {
    fn read(&self, rel: &str) -> Option<String>;
    /// The names of the files directly in a folder.
    fn files(&self, rel: &str) -> Vec<String>;
}

pub struct Disk(pub PathBuf);

impl Tree for Disk {
    fn read(&self, rel: &str) -> Option<String> {
        let path = self.0.join(rel);
        // Nothing big is a settings file.
        if std::fs::metadata(&path).ok()?.len() > 16 * 1024 * 1024 {
            return None;
        }
        std::fs::read(path).ok().map(|b| decode(&b))
    }

    fn files(&self, rel: &str) -> Vec<String> {
        list_names(&self.0.join(rel))
    }
}

fn list_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries.flatten().filter(|e| !e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// The text files of a ZIP, by path.
pub struct Zip(BTreeMap<String, String>);

impl Zip {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let volume = crate::media::open(Arc::new(bytes), "settings.zip").map_err(|_| tr("That isn't a ZIP.").to_string())?;
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        fn walk(volume: &dyn crate::media::Volume, dir: Option<&crate::media::Entry>, prefix: &str, files: &mut BTreeMap<String, String>, total: &mut u64) -> Result<(), String> {
            for entry in volume.list(dir)? {
                let path = if prefix.is_empty() { entry.name.clone() } else { format!("{prefix}/{}", entry.name) };
                if entry.is_dir {
                    walk(volume, Some(&entry), &path, files, total)?;
                } else if entry.size <= 4 * 1024 * 1024 && path.chars().filter(|c| *c == '/').count() < 8 {
                    *total += entry.size;
                    if *total > 256 * 1024 * 1024 {
                        break;
                    }
                    let lower = path.to_lowercase();
                    if lower.ends_with(".xml") || lower.ends_with(".json") || lower.ends_with(".icls") || lower.ends_with(".ini") {
                        files.insert(path, decode(&volume.read(&entry)?));
                    }
                }
            }
            Ok(())
        }
        walk(&*volume, None, "", &mut files, &mut total)?;
        Ok(Self(files))
    }
}

impl Tree for Zip {
    fn read(&self, rel: &str) -> Option<String> {
        self.0.get(rel.trim_start_matches('/')).cloned()
    }

    fn files(&self, rel: &str) -> Vec<String> {
        let prefix = if rel.is_empty() { String::new() } else { format!("{}/", rel.trim_matches('/')) };
        self.0.keys().filter_map(|k| k.strip_prefix(&prefix)).filter(|rest| !rest.contains('/')).map(str::to_string).collect()
    }
}

// ---------- Small things the readers share ----------

/// "#rrggbb" or "rrggbb" (and "#rrggbbaa", whose see-through part is dropped).
pub fn hex_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8 && hex.len() != 3) {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    if hex.len() == 3 {
        let one = |i: usize| u8::from_str_radix(hex.get(i..=i)?, 16).ok().map(|v| v * 17);
        return Some([one(0)?, one(1)?, one(2)?]);
    }
    Some([part(0)?, part(2)?, part(4)?])
}

pub fn is_light(rgb: [u8; 3]) -> bool {
    f32::from(rgb[0]) * 0.299 + f32::from(rgb[1]) * 0.587 + f32::from(rgb[2]) * 0.114 > 140.0
}

/// Makes a path out of a file:// address, as VS Code writes folders.
pub fn path_from_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let mut bytes = Vec::new();
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && let Some(v) = rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            bytes.push(v);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let text = String::from_utf8(bytes).ok()?;
    // file:///c:/x is a Windows path.
    let b = text.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return Some(text[1..].replace('/', "\\"));
    }
    Some(text)
}

/// A snippet or setting name made safe to sit on one line of the settings file.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// Fills in what each setting is in Limoniter now, from its settings text, so the box can show it beside what it
/// would become.
pub fn fill_now(sources: &mut [Source], settings: &str) {
    for item in sources.iter_mut().flat_map(|s| s.items.iter_mut()) {
        let Some(Change::Setting { key, .. }) = &item.change else { continue };
        let prefix = format!("{key}=");
        let value = settings.lines().find_map(|l| l.strip_prefix(&prefix));
        item.now = match value {
            Some("true") => tr("on").to_string(),
            Some("false") => tr("off").to_string(),
            Some(v) => v.to_string(),
            None => tr("as it is to begin with").to_string(),
        };
    }
}

// ---------- Bringing across ----------

/// Where the things that aren't settings go. A None leaves those out and says so.
#[derive(Clone, Debug, Default)]
pub struct Targets {
    pub grammars: Option<PathBuf>,
    pub tag_lists: Option<PathBuf>,
    pub extensions: Option<PathBuf>,
}

/// What bringing across did.
#[derive(Debug, Default)]
pub struct Applied {
    /// Limoniter's settings with the changes in them.
    pub settings: String,
    pub preset: Option<Preset>,
    pub keys: Vec<Binding>,
    /// A line for each thing, saying what was done or why not.
    pub report: Vec<String>,
    pub done: usize,
    pub grammars_changed: bool,
    pub extensions_changed: bool,
}

fn unescape_snippet(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

fn escape_snippet(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn colour(rgb: [u8; 3]) -> eframe::egui::Color32 {
    eframe::egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn mixed(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let m = |i: usize| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t).round() as u8;
    [m(0), m(1), m(2)]
}

/// A theme as the two texts Limoniter keeps, the document's and the window's, with the syntax colours as a scheme
/// named by its colours.
pub fn theme_texts(spec: &ThemeSpec, name: &str) -> (String, String) {
    use crate::theme;
    let (back, text) = (spec.back, spec.text);
    let mut doc = theme::document_from(name, spec.light, colour(back), colour(text), colour(spec.accent), "None");
    if let Some(c) = spec.selection {
        doc.selection = colour(c);
    }
    if let Some(c) = spec.line {
        doc.active_line = colour(c);
    }
    if let Some(c) = spec.caret {
        doc.caret = colour(c);
    }
    if let Some(c) = spec.gutter_back {
        doc.gutter_back = colour(c);
    }
    if let Some(c) = spec.gutter_text {
        doc.gutter_text = colour(c);
    }
    let [comment, string, keyword, number, function, kind, constant] = spec.words;
    if spec.words.iter().any(Option::is_some) {
        let pick = |c: Option<[u8; 3]>, fallback: [u8; 3]| hex(c.unwrap_or(fallback))[1..].to_string();
        let accent = spec.accent;
        let list = [hex(back)[1..].to_string(), hex(text)[1..].to_string(), pick(comment, mixed(back, text, 0.5)), pick(string, accent), pick(keyword, accent), pick(number, text), pick(function, text), pick(kind, text), pick(constant, text)];
        doc.syntax = format!("{}{}", crate::picture_theme::SCHEME_PREFIX, list.join(","));
    } else {
        doc.syntax = if spec.light { "OneHalfLight" } else { "OneHalfDark" }.into();
    }
    doc.window_theme = Some(name.to_string());
    let window = theme::window_from(name, spec.light, colour(mixed(back, text, 0.04)), colour(text), colour(spec.accent));
    (doc.to_text(), window.to_text())
}

fn custom_theme_taken(settings: &str, name: &str) -> bool {
    settings.lines().any(|l| l.starts_with("custom_theme=") && l.contains(&format!("name = {name}\u{1}")))
}

fn theme_name_taken(settings: &str, name: &str) -> bool {
    crate::theme::built_in_documents().iter().any(|t| t.name == name) || custom_theme_taken(settings, name)
}

fn setting_lines(settings: &mut String, key: &str, value: &str) {
    let prefix = format!("{key}=");
    let mut kept: String = settings.lines().filter(|l| !l.starts_with(&prefix)).map(|l| format!("{l}\n")).collect();
    if !value.is_empty() {
        kept += &format!("{key}={}\n", one_line(value));
    }
    *settings = kept;
}

fn add_line(settings: &mut String, key: &str, value: &str) -> bool {
    let line = format!("{key}={}", one_line(value));
    if settings.lines().any(|l| l == line) {
        return false;
    }
    if !settings.is_empty() && !settings.ends_with('\n') {
        settings.push('\n');
    }
    *settings += &line;
    settings.push('\n');
    true
}

fn clean_file_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+') { c } else { '_' }).collect();
    cleaned.trim().trim_start_matches('.').to_string()
}

/// Copies a folder, never following a link out and never taking anything over a size.
fn copy_dir(from: &Path, to: &Path, total: &mut u64) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_dir(&entry.path(), &target, total)?;
        } else {
            *total += entry.metadata()?.len();
            if *total > 512 * 1024 * 1024 {
                return Err(std::io::Error::other("more than half a gigabyte"));
            }
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Brings across what's ticked in `sources`. `settings` is Limoniter's settings text as it is now.
pub fn apply(sources: &[Source], settings: &str, targets: &Targets) -> Applied {
    let mut out = Applied { settings: settings.to_string(), ..Applied::default() };
    for source in sources {
        for item in source.items.iter().filter(|i| i.ticked) {
            let Some(change) = &item.change else { continue };
            let said = match change {
                Change::Setting { key, value } => {
                    setting_lines(&mut out.settings, key, value);
                    Ok(tf!("{} is now {}.", item.title, if item.becomes.is_empty() { value.as_str() } else { item.becomes.as_str() }))
                }
                Change::Add { key, value } => {
                    if add_line(&mut out.settings, key, value) {
                        Ok(tf!("{} added.", item.title))
                    } else {
                        Err(tf!("{} was already there.", item.title))
                    }
                }
                Change::Snippet { name, body } => {
                    let have = out.settings.lines().any(|l| l.strip_prefix("snippet=").is_some_and(|rest| rest.split_once('\t').is_some_and(|(n, _)| unescape_snippet(n) == *name)));
                    if have {
                        Err(tf!("The snippet {name} was already there, so it's left as it is."))
                    } else {
                        if !out.settings.lines().any(|l| l.trim() == "snippets_set=true") {
                            setting_lines(&mut out.settings, "snippets_set", "true");
                        }
                        add_line(&mut out.settings, "snippet", &format!("{}\t{}", escape_snippet(&name.replace(['\t', '\n', '\r'], " ")), escape_snippet(body)));
                        Ok(tf!("The snippet {name} is added."))
                    }
                }
                Change::Key(binding) => {
                    out.keys.push(binding.clone());
                    Ok(tf!("{} is {}.", binding.command, binding.chord))
                }
                Change::Preset(preset) => {
                    out.preset = Some(*preset);
                    Ok(tf!("The keys start from the {} set.", item.becomes))
                }
                Change::Theme(spec) => {
                    let mut name = spec.name.clone();
                    // One of Limoniter's own with the name gets the editor's name added; one brought across before is left.
                    if !custom_theme_taken(&out.settings, &name) && theme_name_taken(&out.settings, &name) {
                        name = format!("{name} ({})", source.label);
                    }
                    if theme_name_taken(&out.settings, &name) {
                        Err(tf!("The theme {name} was already there."))
                    } else {
                        let (document, window) = theme_texts(spec, &name);
                        for text in [window, document] {
                            add_line(&mut out.settings, "custom_theme", &text.trim_end().replace('\n', "\u{1}"));
                        }
                        Ok(tf!("The theme {name} is added to Themes."))
                    }
                }
                Change::Grammar { file, text } => match &targets.grammars {
                    None => Err(tf!("{file}: there's nowhere to keep grammars here.")),
                    Some(folder) => {
                        let path = folder.join(clean_file_name(file));
                        if path.exists() {
                            Err(tf!("The grammar {file} was already there, so it's left as it is."))
                        } else {
                            match std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, text)) {
                                Ok(()) => {
                                    out.grammars_changed = true;
                                    Ok(tf!("The grammar {file} is in {}.", folder.display()))
                                }
                                Err(e) => Err(tf!("The grammar {file} couldn't be written: {e}")),
                            }
                        }
                    }
                },
                Change::TagList { name, items } => match &targets.tag_lists {
                    None => Err(tf!("{name}: there's nowhere to keep tag lists here.")),
                    Some(folder) => {
                        let list: Vec<crate::tag_lists::Item> = items.iter().map(|(label, raw)| crate::tag_lists::Item { label: label.clone(), raw: raw.clone() }).collect();
                        match crate::tag_lists::make_list(folder, name, &list) {
                            Ok(path) => Ok(tf!("The tag list {name} is in {}.", path.display())),
                            Err(e) => Err(e),
                        }
                    }
                },
                Change::Extension { folder, id } => match &targets.extensions {
                    None => Err(tf!("{id}: there's nowhere to keep extensions here.")),
                    Some(to) => {
                        let target = to.join(id);
                        if target.exists() {
                            Err(tf!("The extension {id} was already installed."))
                        } else {
                            let mut total = 0;
                            match copy_dir(folder, &target, &mut total) {
                                Ok(()) => {
                                    out.extensions_changed = true;
                                    Ok(tf!("The extension {id} is installed."))
                                }
                                Err(e) => {
                                    let _ = std::fs::remove_dir_all(&target);
                                    Err(tf!("The extension {id} couldn't be copied: {e}"))
                                }
                            }
                        }
                    }
                },
            };
            match said {
                Ok(line) => {
                    out.done += 1;
                    out.report.push(line);
                }
                Err(line) => out.report.push(line),
            }
        }
    }
    out
}

/// Hand-made folders and ZIPs for the tests of every reader.
#[cfg(test)]
pub mod test_support {
    use std::path::{Path, PathBuf};

    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-cf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Every file and folder under a folder, with sizes: to see that nothing changed.
    pub fn tree_listing(dir: &Path) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<(String, u64)>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let meta = entry.metadata().unwrap();
                out.push((entry.path().display().to_string(), meta.len()));
                if meta.is_dir() {
                    walk(&entry.path(), out);
                }
            }
        }
        walk(dir, &mut out);
        out.sort();
        out
    }

    /// A zip with nothing compressed.
    pub fn stored_zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let mut crc = !0u32;
            for &b in data.iter() {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            let crc = !crc;
            let header = |sig: &[u8], is_central: bool| {
                let mut h = sig.to_vec();
                if is_central {
                    h.extend(20u16.to_le_bytes());
                }
                h.extend(20u16.to_le_bytes());
                h.extend([0u8; 4]);
                h.extend([0u8; 4]);
                h.extend(crc.to_le_bytes());
                h.extend((data.len() as u32).to_le_bytes());
                h.extend((data.len() as u32).to_le_bytes());
                h.extend((name.len() as u16).to_le_bytes());
                h.extend(0u16.to_le_bytes());
                if is_central {
                    h.extend([0u8; 10]);
                    h.extend(offset.to_le_bytes());
                }
                h.extend(name.as_bytes());
                h
            };
            out.extend(header(b"PK\x03\x04", false));
            out.extend(data);
            central.extend(header(b"PK\x01\x02", true));
        }
        let start = out.len() as u32;
        out.extend(&central);
        out.extend(b"PK\x05\x06");
        out.extend([0u8; 4]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_replaces_the_line_and_an_empty_one_removes_it() {
        let mut text = "tab_size=4\nruler=true\n".to_string();
        setting_lines(&mut text, "tab_size", "2");
        assert_eq!(text, "ruler=true\ntab_size=2\n");
        setting_lines(&mut text, "ruler", "");
        assert_eq!(text, "tab_size=2\n");
    }

    #[test]
    fn lists_gain_a_line_once() {
        let mut text = "recent_project=/a\n".to_string();
        assert!(add_line(&mut text, "recent_project", "/b"));
        assert!(!add_line(&mut text, "recent_project", "/b"));
        assert_eq!(text, "recent_project=/a\nrecent_project=/b\n");
    }

    #[test]
    fn file_addresses_become_paths() {
        assert_eq!(path_from_uri("file:///home/me/my%20code").as_deref(), Some("/home/me/my code"));
        assert_eq!(path_from_uri("file:///c%3A/Users/me/x").as_deref(), Some("c:\\Users\\me\\x"));
        assert_eq!(path_from_uri("vscode-remote://x"), None);
    }

    #[test]
    fn colours_are_read() {
        assert_eq!(hex_rgb("#ff8000"), Some([255, 128, 0]));
        assert_eq!(hex_rgb("ff8000ff"), Some([255, 128, 0]));
        assert_eq!(hex_rgb("#f80"), Some([255, 136, 0]));
        assert_eq!(hex_rgb("nope"), None);
    }

    #[test]
    fn utf16_settings_are_read() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "[Settings]\r\n".encode_utf16() {
            bytes.extend(u.to_le_bytes());
        }
        assert_eq!(decode(&bytes), "[Settings]\r\n");
    }

    #[test]
    fn a_theme_is_added_once_and_reads_back() {
        let spec = ThemeSpec { name: "Night Owl".into(), light: false, back: [1, 22, 39], text: [214, 222, 235], accent: [127, 219, 202], selection: Some([29, 59, 83]), line: None, caret: None, gutter_back: None, gutter_text: None, words: [Some([99, 119, 119]), Some([236, 196, 141]), Some([199, 146, 234]), None, None, None, None] };
        let source = Source { editor: Editor::JetBrains, label: "PyCharm".into(), folder: PathBuf::new(), items: vec![Item::new(Group::Themes, "Night Owl", Change::Theme(spec))] };
        let done = apply(std::slice::from_ref(&source), "design=2\n", &Targets::default());
        assert_eq!(done.done, 1);
        let lines: Vec<&str> = done.settings.lines().filter(|l| l.starts_with("custom_theme=")).collect();
        assert_eq!(lines.len(), 2);
        let doc = lines.iter().find_map(|l| crate::theme::DocumentTheme::from_text(&l["custom_theme=".len()..].replace('\u{1}', "\n")).ok()).expect("a document theme");
        assert_eq!(doc.name, "Night Owl");
        assert!(doc.syntax.starts_with("picture:"));
        assert!(crate::picture_theme::scheme_from_name(&doc.syntax).is_some());
        let again = apply(&[source], &done.settings, &Targets::default());
        assert_eq!(again.done, 0, "the same theme twice");
    }

    #[test]
    fn snippets_keep_their_names_and_are_not_doubled() {
        let item = |n: &str, b: &str| Item::new(Group::Snippets, n, Change::Snippet { name: n.into(), body: b.into() });
        let source = Source { editor: Editor::VsCode, label: "VS Code".into(), folder: PathBuf::new(), items: vec![item("log", "console.log($CURSOR);\n"), item("log", "other")] };
        let done = apply(&[source], "snippets_set=true\n", &Targets::default());
        assert_eq!(done.done, 1);
        assert!(done.settings.contains("snippet=log\tconsole.log($CURSOR);\\n\n"));
    }

    #[test]
    fn grammars_tag_lists_and_extensions_go_where_they_are_sent() {
        let dir = std::env::temp_dir().join(format!("limoniter-cf-apply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ext = dir.join("from/acme.tools-1.0.0");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("package.json"), "{}").unwrap();
        let targets = Targets { grammars: Some(dir.join("g")), tag_lists: Some(dir.join("t")), extensions: Some(dir.join("e")) };
        let items = vec![
            Item::new(Group::Grammars, "x", Change::Grammar { file: "My Lang.sublime-syntax".into(), text: "name: My Lang\n".into() }),
            Item::new(Group::TagLists, "x", Change::TagList { name: "HTML".into(), items: vec![("b".into(), "<b>|</b>".into())] }),
            Item::new(Group::Extensions, "x", Change::Extension { folder: ext.clone(), id: "acme.tools".into() }),
            Item::left(Group::Keys, "no", "can't"),
        ];
        let source = Source { editor: Editor::VsCode, label: "VS Code".into(), folder: PathBuf::new(), items };
        let done = apply(&[source], "", &targets);
        assert_eq!(done.done, 3, "{:?}", done.report);
        assert!(dir.join("g/My Lang.sublime-syntax").is_file());
        assert!(dir.join("t/HTML.txt").is_file());
        assert!(dir.join("e/acme.tools/package.json").is_file());
        assert!(done.grammars_changed && done.extensions_changed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unticked_item_changes_nothing() {
        let mut item = Item::new(Group::Settings, "Tab size", Change::Setting { key: "tab_size".into(), value: "2".into() });
        item.ticked = false;
        let source = Source { editor: Editor::VsCode, label: String::new(), folder: PathBuf::new(), items: vec![item] };
        let done = apply(&[source], "tab_size=4\n", &Targets::default());
        assert_eq!(done.settings, "tab_size=4\n");
        assert_eq!(done.done, 0);
    }
}
