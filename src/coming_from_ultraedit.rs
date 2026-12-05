//! Coming from UltraEdit (and UEStudio): its `.ini` settings, themes, wordfiles turned into sublime-syntax grammars,
//! templates, favourite files and folders, FTP/SFTP accounts **without their passwords**, and its keys (as the
//! UltraEdit preset). Nothing is written. A key in an .ini that looks like a password, token or key is dropped as
//! the file is read, so it's never held anywhere.

use crate::coming_from::{Change, Editor, Group, Item, Roots, Source};
use crate::i18n::{tf, tr};
use crate::user_keys::Preset;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The folders (beside the others' settings) UltraEdit and UEStudio keep theirs in.
const FOLDERS: [(&str, &str); 2] = [("IDMComp/UltraEdit", "UltraEdit"), ("IDMComp/UEStudio", "UEStudio")];

pub fn find(roots: &Roots) -> Vec<Source> {
    let mut out = Vec::new();
    let mut places: Vec<(PathBuf, &str)> = Vec::new();
    for base in roots.app_dirs() {
        for (folder, label) in FOLDERS {
            places.push((base.join(folder), label));
        }
    }
    places.push((roots.home.join(".idm").join("uex"), "UltraEdit"));
    for (folder, label) in places {
        if !folder.is_dir() {
            continue;
        }
        let Some(ini) = newest_ini(&folder) else { continue };
        let text = std::fs::read(&ini).map(|b| crate::coming_from::decode(&b)).unwrap_or_default();
        let mut source = Source { editor: Editor::UltraEdit, label: label.into(), folder: folder.clone(), items: Vec::new() };
        let ini = Ini::parse(&text);
        source.items.extend(setting_items(&ini));
        source.items.push(keys_item(&folder));
        source.items.extend(theme_items(&folder));
        source.items.extend(wordfile_items(&folder));
        source.items.extend(snippet_items(&ini));
        source.items.extend(place_items(&ini));
        source.items.extend(server_items(&ini));
        if folder.join("taglist.txt").is_file() {
            source.items.push(Item::left(Group::TagLists, "taglist.txt", tr("UltraEdit's tag lists aren't read yet: make a list in Limoniter's tag list panel.")));
        }
        out.push(source);
    }
    out
}

/// An .ini that was exported from UltraEdit.
pub fn read_ini_file(path: &Path, text: &str) -> Source {
    let ini = Ini::parse(text);
    let mut source = Source { editor: Editor::UltraEdit, label: tr("UltraEdit settings file").into(), folder: path.to_path_buf(), items: Vec::new() };
    source.items.extend(setting_items(&ini));
    source.items.push(keys_item(path.parent().unwrap_or(Path::new("."))));
    source.items.extend(snippet_items(&ini));
    source.items.extend(place_items(&ini));
    source.items.extend(server_items(&ini));
    source
}

fn newest_ini(folder: &Path) -> Option<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.ends_with(".ini") && (name.starts_with("uedit") || name.starts_with("uestudio"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    found.pop().map(|(_, p)| p)
}

// ---------- The .ini ----------

/// An .ini file: its sections (lower-cased) and their keys and values in order. Keys that could hold a secret are
/// left out as it's read.
#[derive(Default, Debug)]
pub struct Ini {
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

fn secret(key: &str) -> bool {
    let k = key.to_lowercase();
    ["pass", "pwd", "secret", "token", "credential", "private", "cert", "auth", "key"].iter().any(|w| k.contains(w))
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut ini = Ini::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                ini.sections.push((name.trim().to_lowercase(), Vec::new()));
            } else if let Some((key, value)) = line.split_once('=')
                && let Some(section) = ini.sections.last_mut()
                && !secret(key)
            {
                section.1.push((key.trim().to_string(), value.trim().to_string()));
            }
        }
        ini
    }

    /// The first value for any of these keys (in any section), whatever the case.
    pub fn get(&self, keys: &[&str]) -> Option<&str> {
        for key in keys {
            for (_, entries) in &self.sections {
                if let Some((_, v)) = entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
                    return Some(v.as_str());
                }
            }
        }
        None
    }

    fn sections_like<'a>(&'a self, word: &'a str) -> impl Iterator<Item = &'a (String, Vec<(String, String)>)> + 'a {
        self.sections.iter().filter(move |(name, _)| name.contains(word))
    }
}

fn yes(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn on_off(on: bool) -> String {
    (if on { tr("on") } else { tr("off") }).to_string()
}

fn setting_items(ini: &Ini) -> Vec<Item> {
    let mut items = Vec::new();
    let mut flag = |names: &[&str], title: &str, key: &str, invert: bool| {
        if let Some(on) = ini.get(names).and_then(yes) {
            let on = on != invert;
            items.push(Item::new(Group::Settings, tr(title), Change::Setting { key: key.into(), value: on.to_string() }).becomes(String::new(), on_off(on)));
        }
    };
    flag(&["Word Wrap", "WordWrap", "Wordwrap"], "Word wrap", "word_wrap", false);
    flag(&["Line Numbers", "Show Line Numbers", "LineNumbers"], "Line numbers", "line_numbers", false);
    flag(&["Show Spaces/Tabs", "Show Spaces", "Show Spaces Tabs"], "Show spaces and tabs", "whitespace", false);
    flag(&["Auto Indent", "AutoIndent"], "Keep the indent on a new line", "auto_indent", false);
    flag(&["Convert Tabs To Spaces", "Tabs To Spaces", "Spaces For Tabs", "Insert Spaces For Tabs"], "Tab key types spaces", "spaces_for_tab", false);
    flag(&["Trim Trailing Spaces", "Trim Trailing Space", "Trim Trailing Whitespace"], "Trim trailing spaces on save", "trim_on_save", false);
    flag(&["Backup On Save", "Create Backup"], "Keep a backup when saving", "backup_on_save", false);
    flag(&["Auto Save", "Autosave"], "Autosave", "autosave", false);
    if let Some(size) = ini.get(&["Tab Stop", "Tab Stops", "TabStop", "Tab Size", "Tab Width"]).and_then(|v| v.parse::<usize>().ok()).filter(|s| (crate::text_buffer::MIN_TAB_SIZE..=crate::text_buffer::MAX_TAB_SIZE).contains(s)) {
        items.push(Item::new(Group::Settings, tr("Tab size"), Change::Setting { key: "tab_size".into(), value: size.to_string() }).becomes(String::new(), size.to_string()));
    }
    if let Some(size) = ini.get(&["Font Size", "FontSize"]).and_then(|v| v.parse::<f32>().ok()).filter(|s| (8.0..=40.0).contains(s)) {
        items.push(Item::new(Group::Settings, tr("Font size"), Change::Setting { key: "font_size".into(), value: format!("{size}") }).becomes(String::new(), format!("{size}")));
    }
    if let Some(font) = ini.get(&["Font Name", "FontName", "Font Face", "Font"]) {
        items.push(Item::left(Group::Settings, tf!("Font: {font}"), tr("Limoniter takes a font from a file: choose it in View, Font.")));
    }
    items
}

// ---------- Keys ----------

fn keys_item(folder: &Path) -> Item {
    let mut has_map = false;
    if let Ok(entries) = std::fs::read_dir(folder) {
        has_map = entries.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(".uekm"));
    }
    let item = Item::new(Group::Keys, tr("UltraEdit's keys"), Change::Preset(Preset::UltraEdit)).becomes(String::new(), tr("Limoniter's UltraEdit key set"));
    if has_map { item.note(tr("Your own changes in a .uekm key mapping file aren't read: this is UltraEdit's usual set.")) } else { item }
}

// ---------- Themes ----------

fn theme_items(folder: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    for sub in ["", "themes", "Themes"] {
        let dir = folder.join(sub);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ue-theme") || e.eq_ignore_ascii_case("uetheme"))).collect();
        files.sort();
        for path in files {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let text = std::fs::read(&path).map(|b| crate::coming_from::decode(&b)).unwrap_or_default();
            match theme_from_json(&text, &stem) {
                Some(spec) => items.push(Item::new(Group::Themes, tf!("Theme {}", spec.name), Change::Theme(spec.clone())).becomes(String::new(), tf!("{} in Themes", spec.name))),
                None => items.push(Item::left(Group::Themes, tf!("Theme {stem}"), tr("Its colours couldn't be found in the file."))),
            }
        }
    }
    items
}

/// Finds a theme's colours in JSON whose layout isn't written down: every colour is taken by the words in the name
/// of the key it's under.
pub fn theme_from_json(text: &str, fallback_name: &str) -> Option<crate::coming_from::ThemeSpec> {
    let json: Value = crate::vsix_grammar::parse_jsonc(text).ok()?;
    let mut colours: Vec<(String, [u8; 3])> = Vec::new();
    fn walk(path: &str, value: &Value, out: &mut Vec<(String, [u8; 3])>) {
        match value {
            Value::Object(map) => map.iter().for_each(|(k, v)| walk(&format!("{path}/{}", k.to_lowercase()), v, out)),
            Value::Array(list) => list.iter().enumerate().for_each(|(i, v)| walk(&format!("{path}/{i}"), v, out)),
            Value::String(s) if s.trim_start().starts_with('#') => {
                if let Some(rgb) = crate::coming_from::hex_rgb(s) {
                    out.push((path.to_string(), rgb));
                }
            }
            _ => {}
        }
    }
    walk("", &json, &mut colours);
    let find = |words: &[&str], also: &[&str]| colours.iter().find(|(p, _)| words.iter().all(|w| p.contains(w)) && (also.is_empty() || also.iter().any(|a| p.contains(a)))).map(|(_, c)| *c);
    let back = find(&["background"], &["editor", "text", "document"]).or_else(|| find(&["background"], &[]))?;
    let text_colour = find(&["foreground"], &["editor", "text", "document"]).or_else(|| find(&["text"], &[])).or_else(|| find(&["foreground"], &[]))?;
    let words = [find(&["comment"], &[]), find(&["string"], &[]), find(&["keyword"], &[]).or_else(|| find(&["reserved"], &[])), find(&["number"], &[]), find(&["function"], &[]), find(&["class"], &[]).or_else(|| find(&["type"], &[])), find(&["constant"], &[])];
    let name = json.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or(fallback_name).to_string();
    Some(crate::coming_from::ThemeSpec { name, light: crate::coming_from::is_light(back), back, text: text_colour, accent: find(&["cursor"], &[]).or_else(|| find(&["caret"], &[])).or(words[2]).unwrap_or(text_colour), selection: find(&["selection"], &["background", "back"]), line: find(&["line"], &["highlight", "current"]), caret: find(&["caret"], &[]).or_else(|| find(&["cursor"], &[])), gutter_back: find(&["gutter"], &["background", "back"]), gutter_text: find(&["line", "number"], &[]), words })
}

// ---------- Wordfiles ----------

fn wordfile_items(folder: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    for sub in ["", "wordfiles", "Wordfiles"] {
        let Ok(entries) = std::fs::read_dir(folder.join(sub)) else { continue };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("uew"))).collect();
        files.sort();
        for path in files {
            let text = std::fs::read(&path).map(|b| crate::coming_from::decode(&b)).unwrap_or_default();
            for language in parse_wordfile(&text) {
                let grammar = grammar_for(&language);
                let file = format!("{}.sublime-syntax", language.name);
                items.push(Item::new(Group::Grammars, tf!("Wordfile language {}", language.name), Change::Grammar { file, text: grammar }).becomes(String::new(), tf!("a grammar for {}", language.extensions.join(", "))));
            }
        }
    }
    items
}

/// One language in a wordfile.
#[derive(Debug, Default, PartialEq)]
pub struct Language {
    pub name: String,
    pub extensions: Vec<String>,
    pub line_comments: Vec<String>,
    pub blocks: Vec<(String, String)>,
    pub strings: Vec<char>,
    pub escape: Option<char>,
    pub nocase: bool,
    /// The word lists, /C1 first.
    pub words: Vec<(String, Vec<String>)>,
}

/// The options of a language's /L line that take a value ("Key = value"). Real wordfiles also have "Line Comment
/// Preceding Chars", "Line Comment Valid Columns" and "File Names"; they are listed so they end the value before.
const OPTION_KEYS: [&str; 21] = ["Line Comment Num", "Line Comment Alt", "Line Comment Preceding Chars", "Line Comment Valid Columns", "Line Comment", "Block Comment On Alt", "Block Comment Off Alt", "Block Comment On", "Block Comment Off", "Escape Char", "String Chars", "File Extensions", "File Names", "Marker Characters", "Open Fold Strings", "Close Fold Strings", "Indent Strings", "Unindent Strings", "Open Brace Strings", "Close Brace Strings", "Function String"];

/// Options with no value, that only end the one before: "DisableMLS", "EnableMLS", "FORTRAN_LANG", "Nocase".
const BARE_KEYS: [&str; 5] = ["Nocase", "Noquote", "DisableMLS", "EnableMLS", "FORTRAN_LANG"];

pub fn parse_wordfile(text: &str) -> Vec<Language> {
    let mut languages: Vec<Language> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("/L")
            && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            && let Some(open) = rest.find('"')
            && let Some(close) = rest[open + 1..].find('"')
        {
            let name = rest[open + 1..open + 1 + close].to_string();
            let options = &rest[open + 2 + close..];
            let mut language = Language { name, ..Language::default() };
            read_options(options, &mut language);
            languages.push(language);
            continue;
        }
        let Some(language) = languages.last_mut() else { continue };
        if let Some(rest) = line.strip_prefix("/C")
            && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            let name = rest.split('"').nth(1).unwrap_or("").to_string();
            language.words.push((name, Vec::new()));
            continue;
        }
        if line.starts_with('/') {
            continue;
        }
        if let Some((_, list)) = language.words.last_mut() {
            list.extend(line.split_whitespace().filter(|w| !w.starts_with("**")).map(str::to_string));
        }
    }
    languages
}

fn read_options(options: &str, language: &mut Language) {
    let mut hits: Vec<(usize, &str)> = Vec::new();
    // The names are matched whatever their case ("NoCASE" is in a real wordfile), and may follow a "/" (some
    // wordfiles write "/Line Comment = //" on the one line).
    let lower = options.to_ascii_lowercase();
    for key in OPTION_KEYS.iter().chain(BARE_KEYS.iter()) {
        let needle = key.to_ascii_lowercase();
        let mut from = 0;
        while let Some(at) = lower[from..].find(&needle) {
            let start = from + at;
            let end = start + key.len();
            let boundary_before = start == 0 || options[..start].ends_with([' ', '/', '\t']);
            let after = options[end..].trim_start();
            let bare = BARE_KEYS.contains(key);
            // "Line Comment" is a prefix of "Line Comment Alt": the longer was listed first and took the place.
            if boundary_before && !hits.iter().any(|(s, _)| *s == start) && (after.starts_with('=') || (bare && !options[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))) {
                hits.push((start, key));
            }
            from = end;
        }
    }
    hits.sort();
    let mut pending_on: Option<String> = None;
    let mut pending_alt: Option<String> = None;
    for (n, (start, key)) in hits.iter().enumerate() {
        let end = hits.get(n + 1).map_or(options.len(), |(s, _)| *s);
        let mut value = options[start + key.len()..end].trim().trim_start_matches('=').trim().to_string();
        // The "/" that begins the next option, when each is written with one.
        if end < options.len() && options[..end].ends_with(" /") {
            value.pop();
            value = value.trim_end().to_string();
        }
        match *key {
            "Line Comment" | "Line Comment Alt" if !value.is_empty() => language.line_comments.push(value),
            "Block Comment On" if !value.is_empty() => pending_on = Some(value),
            "Block Comment Off" => {
                if let Some(on) = pending_on.take() {
                    language.blocks.push((on, value));
                }
            }
            "Block Comment On Alt" if !value.is_empty() => pending_alt = Some(value),
            "Block Comment Off Alt" => {
                if let Some(on) = pending_alt.take() {
                    language.blocks.push((on, value));
                }
            }
            "Escape Char" => language.escape = value.chars().next(),
            "String Chars" => language.strings = value.chars().filter(|c| !c.is_whitespace()).collect(),
            "File Extensions" => language.extensions = value.split_whitespace().map(|e| e.trim_start_matches('.').to_lowercase()).collect(),
            "Nocase" => language.nocase = true,
            _ => {}
        }
    }
}

fn yaml(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn is_word(w: &str) -> bool {
    !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A sublime-syntax grammar for a wordfile's language.
pub fn grammar_for(language: &Language) -> String {
    let scopes = ["keyword.control", "storage.type", "support.function", "constant.language", "variable.language", "entity.name.tag", "entity.other.attribute-name", "support.type"];
    let mut out = String::from("%YAML 1.2\n---\n");
    out += &format!("name: {}\n", yaml(&language.name));
    if !language.extensions.is_empty() {
        out += &format!("file_extensions: [{}]\n", language.extensions.iter().map(|e| yaml(e)).collect::<Vec<_>>().join(", "));
    }
    let id: String = language.name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    out += &format!("scope: source.{}\ncontexts:\n  main:\n", if id.is_empty() { "wordfile".into() } else { id });
    for (n, (on, _)) in language.blocks.iter().enumerate() {
        out += &format!("    - match: {}\n      scope: punctuation.definition.comment\n      push: block{n}\n", yaml(&regex_syntax::escape(on)));
    }
    for mark in &language.line_comments {
        out += &format!("    - match: {}\n      scope: comment.line\n", yaml(&format!("{}.*$", regex_syntax::escape(mark))));
    }
    for (n, quote) in language.strings.iter().enumerate() {
        out += &format!("    - match: {}\n      scope: punctuation.definition.string.begin\n      push: string{n}\n", yaml(&regex_syntax::escape(&quote.to_string())));
    }
    let case = if language.nocase { "(?i)" } else { "" };
    for (n, (_, words)) in language.words.iter().enumerate() {
        let list: Vec<String> = words.iter().filter(|w| is_word(w)).map(|w| regex_syntax::escape(w)).collect();
        if list.is_empty() {
            continue;
        }
        // The longest first, so a word isn't cut short by one that begins it.
        let mut list = list;
        list.sort_by_key(|w| std::cmp::Reverse(w.len()));
        out += &format!("    - match: {}\n      scope: {}\n", yaml(&format!("{case}\\b(?:{})\\b", list.join("|"))), scopes[n.min(scopes.len() - 1)]);
    }
    out += "    - match: '\\b[0-9]+(?:\\.[0-9]+)?\\b'\n      scope: constant.numeric\n";
    for (n, (_, off)) in language.blocks.iter().enumerate() {
        out += &format!("  block{n}:\n    - meta_scope: comment.block\n    - match: {}\n      scope: punctuation.definition.comment\n      pop: true\n", yaml(&regex_syntax::escape(off)));
    }
    for (n, quote) in language.strings.iter().enumerate() {
        out += &format!("  string{n}:\n    - meta_scope: string.quoted\n");
        if let Some(escape) = language.escape {
            out += &format!("    - match: {}\n      scope: constant.character.escape\n", yaml(&format!("{}.", regex_syntax::escape(&escape.to_string()))));
        }
        out += &format!("    - match: {}\n      scope: punctuation.definition.string.end\n      pop: true\n    - match: '$'\n      pop: true\n", yaml(&regex_syntax::escape(&quote.to_string())));
    }
    out
}

// ---------- Templates, favourites, servers ----------

fn snippet_items(ini: &Ini) -> Vec<Item> {
    let mut items = Vec::new();
    for (_, entries) in ini.sections_like("template") {
        for (name, body) in entries {
            if name.eq_ignore_ascii_case("count") || body.is_empty() || name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let text = body.replace("^n", "\n").replace("\\n", "\n").replace("^p", "$CURSOR");
            items.push(Item::new(Group::Snippets, tf!("Template {name}"), Change::Snippet { name: name.clone(), body: text.clone() }).becomes(String::new(), text.lines().next().unwrap_or("").to_string()));
        }
    }
    items
}

fn looks_like_path(value: &str) -> bool {
    value.contains(['\\', '/']) || value.get(1..2) == Some(":")
}

fn place_items(ini: &Ini) -> Vec<Item> {
    let mut items = Vec::new();
    for (_, entries) in ini.sections.iter().filter(|(n, _)| n.contains("favorite") || n.contains("favourite")) {
        for (_, value) in entries {
            if !looks_like_path(value) {
                continue;
            }
            let has_ending = Path::new(&value.replace('\\', "/")).extension().is_some();
            if has_ending {
                items.push(Item::new(Group::Favourites, tf!("Favourite file {value}"), Change::Add { key: "favorite_file".into(), value: value.clone() }));
            } else {
                items.push(Item::new(Group::Folders, tf!("Favourite folder {value}"), Change::Add { key: "recent_project".into(), value: value.clone() }));
            }
        }
    }
    items
}

fn server_items(ini: &Ini) -> Vec<Item> {
    use crate::remote::Scheme;
    let mut items = Vec::new();
    for (section, entries) in ini.sections_like("ftp") {
        let get = |names: &[&str]| names.iter().find_map(|n| entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_str())).filter(|v| !v.is_empty());
        let (Some(host), Some(user)) = (get(&["Server", "Host", "Address", "Host Name", "Hostname", "Server Address"]), get(&["User", "User Name", "Username", "Login"])) else { continue };
        let name = get(&["Name", "Account Name", "Account", "Description"]).unwrap_or(host);
        let kind = get(&["Protocol", "Type", "Server Type", "Connection Type"]).unwrap_or("").to_lowercase();
        let scheme = if kind.contains("sftp") || kind.contains("ssh") { Scheme::Sftp } else if kind.contains("ftps") && !kind.contains("ftpes") { Scheme::Ftps } else if kind.contains("ftpes") || kind.contains("explicit") || kind.contains("tls") || kind.contains("ssl") { Scheme::Ftpes } else { Scheme::Ftp };
        let port = get(&["Port"]).and_then(|p| p.parse::<u16>().ok()).unwrap_or_else(|| scheme.default_port());
        let value = format!("{name}\u{1}{host}\u{1}{port}\u{1}{user}\u{1}\u{1}{}", scheme.prefix());
        let shown = format!("{}://{user}@{host}:{port}", scheme.prefix());
        let _ = section;
        items.push(Item::new(Group::Servers, tf!("Server {name}"), Change::Add { key: "sftp_site".into(), value }).becomes(String::new(), shown).note(tr("The password isn't brought across: Limoniter asks for it the first time and keeps it in the system's keychain.")));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDFILE: &str = "/L1\"Demo\" Nocase Line Comment = // Block Comment On = /* Block Comment Off = */ Escape Char = \\ String Chars = \"' File Extensions = dem demo\n/Delimiters = ~!@%^&*()-+=|\\/{}[]:;\"'<> ,\t.?\n/C1\"Keywords\"\nif else while\nreturn\n/C2\"Types\"\nint string\n/L2\"Other\" Line Comment = #\n/C1\"K\"\nbegin end\n";

    /// Wordfiles from IDM's public repository (MIT; see data/testmedia/ultraedit-wordfiles/LICENSE-MIT-IDM).
    fn real(name: &str) -> Vec<Language> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/testmedia/ultraedit-wordfiles").join(name);
        parse_wordfile(&crate::coming_from::decode(&std::fs::read(path).unwrap()))
    }

    #[test]
    fn wordfiles_from_idms_repository_are_read() {
        let ahk = &real("ahk.uew")[0];
        assert_eq!(ahk.name, "AutoHotkey");
        assert_eq!(ahk.line_comments, [";"]);
        assert_eq!(ahk.blocks, [("/*".to_string(), "*/".to_string())]);
        assert_eq!(ahk.escape, Some('`'));
        assert_eq!(ahk.strings, ['"']);
        assert_eq!(ahk.extensions, ["ahk"]);
        assert!(ahk.words[0].1.iter().any(|w| w == "ClipWait"));
        let ada = &real("ada.uew")[0];
        assert_eq!((ada.name.as_str(), ada.nocase, ada.line_comments.as_slice()), ("Ada95", true, ["--".to_string()].as_slice()));
        assert_eq!(ada.extensions, ["ada", "ads", "adb"]);
        let batch = &real("UEBatchCmd.uew")[0];
        assert_eq!(batch.line_comments, ["REM", "::"]);
        assert_eq!(batch.extensions, ["bat", "cmd"]);
        let abap = &real("abap.uew")[0];
        assert_eq!(abap.line_comments, ["\""]);
        assert_eq!(abap.escape, Some('@'));
        // Every option written with a "/" in front.
        let script = &real("actionscript.uew")[0];
        assert_eq!(script.line_comments, ["//"]);
        assert_eq!(script.blocks, [("/*".to_string(), "*/".to_string())]);
        assert_eq!(script.escape, Some('\\'));
        assert_eq!(script.extensions, ["as"]);
        assert_eq!(real("Logstash.uew")[0].extensions, ["ls", "logstash"]);
        for name in ["ahk", "ada", "abap", "actionscript", "UEBatchCmd", "Logstash", "Purebasic"] {
            for language in real(&format!("{name}.uew")) {
                assert!(grammar_for(&language).contains("contexts:"), "{name}");
            }
        }
    }

    #[test]
    fn a_wordfile_is_read_language_by_language() {
        let languages = parse_wordfile(WORDFILE);
        assert_eq!(languages.len(), 2);
        let demo = &languages[0];
        assert_eq!(demo.name, "Demo");
        assert_eq!(demo.extensions, ["dem", "demo"]);
        assert_eq!(demo.line_comments, ["//"]);
        assert_eq!(demo.blocks, [("/*".to_string(), "*/".to_string())]);
        assert_eq!(demo.strings, ['"', '\'']);
        assert_eq!(demo.escape, Some('\\'));
        assert!(demo.nocase);
        assert_eq!(demo.words[0], ("Keywords".to_string(), vec!["if".into(), "else".into(), "while".into(), "return".into()]));
        assert_eq!(languages[1].line_comments, ["#"]);
        assert_eq!(languages[1].words[0].1, ["begin", "end"]);
    }

    #[test]
    fn the_grammar_made_from_a_wordfile_colours_text() {
        use syntect::parsing::{ParseState, ScopeStackOp, SyntaxDefinition, SyntaxSetBuilder};
        let languages = parse_wordfile(WORDFILE);
        let text = grammar_for(&languages[0]);
        let definition = SyntaxDefinition::load_from_str(&text, true, None).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let mut builder = SyntaxSetBuilder::new();
        builder.add(definition);
        let set = builder.build();
        let syntax = set.find_syntax_by_name("Demo").unwrap();
        let mut state = ParseState::new(syntax);
        let scopes_in = |state: &mut ParseState, line: &str| -> Vec<String> {
            state.parse_line(line, &set).unwrap().into_iter().filter_map(|(_, op)| if let ScopeStackOp::Push(s) = op { Some(s.build_string()) } else { None }).collect()
        };
        let line = scopes_in(&mut state, "IF x // note\n");
        assert!(line.iter().any(|s| s.starts_with("keyword")), "{line:?}");
        assert!(line.iter().any(|s| s.starts_with("comment")), "{line:?}");
        let string = scopes_in(&mut state, "s = \"a\\\"b\" 12\n");
        assert!(string.iter().any(|s| s.starts_with("string")) && string.iter().any(|s| s.starts_with("constant.numeric")), "{string:?}");
        let block = scopes_in(&mut state, "/* if\n");
        assert!(block.iter().any(|s| s.starts_with("comment.block")), "{block:?}");
    }

    #[test]
    fn passwords_are_never_held() {
        let ini = Ini::parse("[FTP Account 1]\nName=Site\nServer=ftp.example.org\nUser=me\nPassword=hunter2\nEncrypted Password=abcdef\nPrivate Key File=/home/me/.ssh/id\n");
        assert!(format!("{ini:?}").contains("ftp.example.org"));
        assert!(!format!("{ini:?}").contains("hunter2"));
        assert!(!format!("{ini:?}").contains("abcdef"));
        assert!(!format!("{ini:?}").contains(".ssh"));
    }

    #[test]
    fn a_theme_is_found_by_the_words_in_its_keys() {
        let json = r##"{"name": "Retro", "editor": {"background": "#001122", "foreground": "#ddeeff", "selection": {"background": "#223344"}}, "syntax": {"comment": "#668899", "keyword": "#ff8800", "string": "#88cc44"}}"##;
        let spec = theme_from_json(json, "x").unwrap();
        assert_eq!(spec.name, "Retro");
        assert_eq!(spec.back, [0, 17, 34]);
        assert_eq!(spec.text, [221, 238, 255]);
        assert_eq!(spec.words[0], Some([0x66, 0x88, 0x99]));
        assert_eq!(spec.words[2], Some([255, 136, 0]));
        assert!(!spec.light);
        assert!(theme_from_json("{\"a\": 1}", "x").is_none());
    }

    #[test]
    fn the_whole_folder_is_read() {
        let home = crate::coming_from::test_support::temp("ue");
        let dir = home.join("AppData/IDMComp/UltraEdit");
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(dir.join("uedit64.ini"), "[Settings]\nWord Wrap=1\nTab Stop=3\nFont Name=Courier New\nFont Size=11\n[Favorites]\nFile1=C:\\work\\todo.txt\nDir1=C:\\work\\\n[FTP Accounts]\nName=Web\nServer=example.org\nUser=me\nPort=22\nProtocol=SFTP\nPassword=hunter2\n[Templates]\nsig=Best wishes^nMe\n").unwrap();
        std::fs::write(dir.join("wordfile.uew"), WORDFILE).unwrap();
        std::fs::write(dir.join("themes/retro.ue-theme"), "{\"editor\":{\"background\":\"#000000\",\"foreground\":\"#ffffff\"}}").unwrap();
        let before = crate::coming_from::test_support::tree_listing(&home);
        let roots = Roots { home: home.clone(), appdata: Some(home.join("AppData")), config: None, support: None };
        let found = crate::coming_from::find(&roots);
        assert_eq!(crate::coming_from::test_support::tree_listing(&home), before);
        assert_eq!(found.len(), 1);
        let items = &found[0].items;
        let has = |f: &dyn Fn(&Change) -> bool| items.iter().any(|i| i.change.as_ref().is_some_and(f));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "tab_size" && value == "3")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "word_wrap" && value == "true")));
        assert!(has(&|c| matches!(c, Change::Preset(Preset::UltraEdit))));
        assert!(has(&|c| matches!(c, Change::Add { key, value } if key == "favorite_file" && value == "C:\\work\\todo.txt")));
        assert!(has(&|c| matches!(c, Change::Add { key, value } if key == "recent_project" && value == "C:\\work\\")));
        assert!(has(&|c| matches!(c, Change::Add { key, value } if key == "sftp_site" && value == "Web\u{1}example.org\u{1}22\u{1}me\u{1}\u{1}sftp")));
        assert!(has(&|c| matches!(c, Change::Snippet { name, body } if name == "sig" && body == "Best wishes\nMe")));
        assert_eq!(items.iter().filter(|i| matches!(i.change, Some(Change::Grammar { .. }))).count(), 2);
        assert!(has(&|c| matches!(c, Change::Theme(t) if t.name == "retro")));
        assert!(items.iter().any(|i| i.change.is_none() && i.title.contains("Courier New")));
        assert!(!format!("{items:?}").contains("hunter2"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
