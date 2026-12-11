//! Coming from VS Code (and VS Code Insiders, VSCodium): `settings.json`, `keybindings.json`, snippets, installed
//! extensions' themes, grammars and snippets (from the extensions folder already on disk), and recent folders and
//! workspaces. Nothing is fetched and nothing is written.

use crate::coming_from::{Change, Editor, Group, Item, Roots, Source};
use crate::i18n::{tf, tr};
use crate::user_keys::Binding;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The editors this reads: the name of its folder beside the others' settings, how it's called, and the folder in the
/// home folder that holds its extensions.
const EDITORS: [(&str, &str, &str); 4] = [("Code", "VS Code", ".vscode"), ("Code - Insiders", "VS Code Insiders", ".vscode-insiders"), ("VSCodium", "VSCodium", ".vscode-oss"), ("Code - OSS", "Code - OSS", ".vscode-oss")];

pub fn find(roots: &Roots) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    for (folder, label, extensions) in EDITORS {
        for base in roots.app_dirs() {
            let user = base.join(folder).join("User");
            if !user.is_dir() {
                continue;
            }
            if out.iter().any(|s| s.folder == user) {
                continue;
            }
            let mut source = Source { editor: Editor::VsCode, label: label.into(), folder: user.clone(), items: Vec::new() };
            read_user_folder(&mut source, &user, &roots.home.join(extensions).join("extensions"));
            out.push(source);
        }
    }
    out
}

/// A settings.json on its own (an exported one).
pub fn read_settings_file(path: &Path, text: &str) -> Result<Source, String> {
    let json = crate::vsix_grammar::parse_jsonc(text).map_err(|e| tf!("{} can't be read: {e}", path.display()))?;
    let mut source = Source { editor: Editor::VsCode, label: tr("VS Code settings file").into(), folder: path.to_path_buf(), items: Vec::new() };
    source.items.extend(settings_items(&json));
    Ok(source)
}

fn read_user_folder(source: &mut Source, user: &Path, extensions: &Path) {
    if let Some(json) = read_json(&user.join("settings.json")) {
        source.items.extend(settings_items(&json));
    }
    if let Some(Value::Array(list)) = read_json(&user.join("keybindings.json")) {
        source.items.extend(key_items(&list));
    }
    source.items.extend(snippet_items(&user.join("snippets")));
    source.items.extend(extension_items(extensions));
    source.items.extend(folder_items(user));
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    crate::vsix_grammar::parse_jsonc(&crate::coming_from::decode(&bytes)).ok()
}

// ---------- settings.json ----------

fn setting(title: &str, key: &str, value: impl Into<String>, shown: impl Into<String>) -> Item {
    let value = value.into();
    Item::new(Group::Settings, title, Change::Setting { key: key.into(), value: value.clone() }).becomes(String::new(), shown.into())
}

fn on_off(on: bool) -> String {
    (if on { tr("on") } else { tr("off") }).to_string()
}

fn flag(json: &Value, name: &str) -> Option<bool> {
    json.get(name).and_then(Value::as_bool)
}

pub fn settings_items(json: &Value) -> Vec<Item> {
    let mut items = Vec::new();
    let text = |name: &str| json.get(name).and_then(Value::as_str);
    let number = |name: &str| json.get(name).and_then(Value::as_f64);
    if let Some(size) = number("editor.tabSize")
        && (crate::text_buffer::MIN_TAB_SIZE as f64..=crate::text_buffer::MAX_TAB_SIZE as f64).contains(&size)
    {
        items.push(setting(tr("Tab size"), "tab_size", format!("{}", size as usize), format!("{}", size as usize)));
    }
    if let Some(spaces) = flag(json, "editor.insertSpaces") {
        items.push(setting(tr("Tab key types spaces"), "spaces_for_tab", spaces.to_string(), on_off(spaces)));
    }
    if let Some(size) = number("editor.fontSize")
        && (8.0..=40.0).contains(&size)
    {
        items.push(setting(tr("Font size"), "font_size", format!("{size}"), format!("{size}")));
    }
    if let Some(family) = text("editor.fontFamily") {
        let first = family.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"']).to_string();
        items.push(Item::left(Group::Settings, tf!("Font: {first}"), tr("Limoniter takes a font from a file: choose it in View, Font.")));
    }
    if let Some(mode) = text("editor.wordWrap") {
        let wrap = mode != "off";
        items.push(setting(tr("Word wrap"), "word_wrap", wrap.to_string(), on_off(wrap)));
    }
    if let Some(rulers) = json.get("editor.rulers").and_then(Value::as_array) {
        let columns: Vec<String> = rulers.iter().filter_map(|r| r.as_u64().or_else(|| r.get("column").and_then(Value::as_u64))).filter(|c| (1..=9999).contains(c)).map(|c| c.to_string()).collect();
        if columns.is_empty() {
            items.push(setting(tr("Rulers"), "column_markers", "false", on_off(false)));
        } else {
            let shown = columns.join(", ");
            items.push(Item::new(Group::Settings, tr("Rulers"), Change::Setting { key: "column_markers".into(), value: "true".into() }).becomes(String::new(), tf!("column markers at {shown}")));
            items.push(setting(tr("Ruler columns"), "marker_columns", shown.clone(), shown));
        }
    }
    if let Some(mode) = text("editor.lineNumbers") {
        let on = mode != "off";
        let mut item = setting(tr("Line numbers"), "line_numbers", on.to_string(), on_off(on));
        if mode == "relative" {
            item = item.note(tr("Limoniter counts lines from one: relative numbers aren't there."));
        }
        items.push(item);
    }
    if let Some(mode) = text("editor.renderWhitespace") {
        let on = mode != "none";
        items.push(setting(tr("Show spaces and tabs"), "whitespace", on.to_string(), on_off(on)));
    }
    for (name, key, title) in [
        ("editor.minimap.enabled", "document_map", "Document map"),
        ("breadcrumbs.enabled", "breadcrumbs", "Breadcrumbs"),
        ("editor.stickyScroll.enabled", "sticky_scroll", "Sticky scroll"),
        ("editor.guides.indentation", "indent_guides", "Indentation guides"),
        ("editor.renderIndentGuides", "indent_guides", "Indentation guides"),
        ("editor.bracketPairColorization.enabled", "rainbow_parentheses", "Rainbow brackets"),
        ("editor.selectionHighlight", "highlight_selected", "Highlight copies of the selection"),
        ("files.trimTrailingWhitespace", "trim_on_save", "Trim trailing spaces on save"),
    ] {
        if let Some(on) = flag(json, name) {
            // Two names for the same thing: the first found wins.
            if !items.iter().any(|i| matches!(&i.change, Some(Change::Setting { key: k, .. }) if k == key)) {
                items.push(setting(tr(title), key, on.to_string(), on_off(on)));
            }
        }
    }
    if let Some(mode) = text("editor.renderLineHighlight") {
        let on = mode != "none" && mode != "gutter";
        items.push(setting(tr("Highlight the cursor's line"), "active_line", on.to_string(), on_off(on)));
    }
    if let Some(on) = json.get("editor.occurrencesHighlight").and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s != "off"))) {
        items.push(setting(tr("Highlight copies of the word at the cursor"), "highlight_word", on.to_string(), on_off(on)));
    }
    if let Some(on) = json.get("editor.wordBasedSuggestions").and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s != "off"))) {
        items.push(setting(tr("Complete words from the file"), "complete_words", on.to_string(), on_off(on)));
    }
    if text("editor.autoIndent") == Some("none") {
        items.push(setting(tr("Keep the indent on a new line"), "auto_indent", "false", on_off(false)));
    }
    if flag(json, "editor.formatOnSave") == Some(true) {
        items.push(setting(tr("Format on save"), "lsp_format_on_save", "true", on_off(true)));
    }
    if let Some(mode) = text("files.autoSave") {
        let delay_ms = number("files.autoSaveDelay").unwrap_or(1000.0);
        match mode {
            "off" => items.push(setting(tr("Autosave"), "autosave", "false", on_off(false))),
            "afterDelay" | "onFocusChange" | "onWindowChange" => {
                let seconds = nearest_second(delay_ms / 1000.0);
                let (when, shown) = match mode {
                    "afterDelay" => ("delay", tf!("after {seconds} s")),
                    "onFocusChange" => ("focus", tr("when another tab is chosen").to_string()),
                    _ => ("window", tr("when the window loses the focus").to_string()),
                };
                items.push(setting(tr("Autosave"), "autosave", "true", shown));
                items.push(setting(tr("Autosave starts"), "autosave_when", when, when));
                if mode == "afterDelay" {
                    items.push(setting(tr("Autosave delay"), "autosave_seconds", seconds.to_string(), format!("{seconds} s")));
                }
            }
            _ => {}
        }
    }
    if let Some(name) = text("workbench.colorTheme") {
        items.push(theme_item(name));
    }
    items
}

/// The nearest delay Limoniter's autosave has.
fn nearest_second(seconds: f64) -> u32 {
    crate::settings::AUTOSAVE_TIMES.iter().copied().min_by(|a, b| (f64::from(*a) - seconds).abs().total_cmp(&(f64::from(*b) - seconds).abs())).unwrap_or(1)
}

/// The theme VS Code uses, as the nearest one of Limoniter's own: its name if it has one, else light or dark.
fn theme_item(name: &str) -> Item {
    let lower = name.to_lowercase();
    let documents = crate::theme::built_in_documents();
    let pick = documents.iter().find(|t| lower.contains(&t.name.to_lowercase())).map(|t| t.name.clone());
    let light = lower.contains("light") || lower.contains("quiet") || lower.contains("white");
    let chosen = pick.unwrap_or_else(|| if light { "Limoniter Light" } else { "Limoniter Dark" }.to_string());
    Item::new(Group::Themes, tf!("Colour theme {name}"), Change::Setting { key: "document_theme".into(), value: chosen.clone() })
        .becomes(String::new(), chosen)
        .note(tr("The nearest of Limoniter's own. A theme from an extension comes with the extension, below: choose it in Themes."))
}

// ---------- keybindings.json ----------

fn key_items(list: &[Value]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut without: Vec<String> = Vec::new();
    let mut removed = 0;
    for entry in list {
        let (Some(key), Some(command)) = (entry.get("key").and_then(Value::as_str), entry.get("command").and_then(Value::as_str)) else { continue };
        if command.starts_with('-') {
            removed += 1;
            continue;
        }
        let shown = format!("{key}: {command}");
        let (Some(name), Some(chord)) = (crate::coming_from_keys::vscode_command(command).filter(|_| entry.get("args").is_none()), crate::coming_from_keys::vscode_chord(key)) else {
            if !without.contains(&shown) {
                without.push(shown);
            }
            continue;
        };
        items.push(Item::new(Group::Keys, shown, Change::Key(Binding { command: name.to_string(), chord: chord.clone() })).becomes(String::new(), format!("{name}: {chord}")));
    }
    if !without.is_empty() {
        let n = without.len();
        items.push(Item::left(Group::Keys, tf!("{n} keys for commands Limoniter doesn't have"), without.join("; ")));
    }
    if removed > 0 {
        items.push(Item::left(Group::Keys, tf!("{removed} keys VS Code had turned off"), tr("Taking a key away isn't carried across: Limoniter's own keys for those are as they were.")));
    }
    items
}

// ---------- snippets ----------

/// A VS Code snippet's body as Limoniter writes one: the first tab stop is where the cursor goes, the rest are
/// their default text, and the few variables Limoniter has are its own.
pub fn snippet_body(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let lowest = lowest_stop(&chars);
    let mut out = String::new();
    let mut placed = false;
    let mut i = 0;
    parse_snippet(&chars, &mut i, lowest, &mut placed, &mut out, false);
    if !placed {
        out.push_str("$CURSOR");
        // A snippet with no stops ends with the cursor after it, as Limoniter's do without the word.
        out.truncate(out.len() - "$CURSOR".len());
    }
    out
}

fn lowest_stop(chars: &[char]) -> u32 {
    let mut best: Option<u32> = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '$' {
            let mut j = i + 1;
            if chars.get(j) == Some(&'{') {
                j += 1;
            }
            let start = j;
            while chars.get(j).is_some_and(char::is_ascii_digit) {
                j += 1;
            }
            if j > start {
                let n: u32 = chars[start..j].iter().collect::<String>().parse().unwrap_or(0);
                if n > 0 {
                    best = Some(best.map_or(n, |b| b.min(n)));
                }
            }
        }
        i += 1;
    }
    best.unwrap_or(0)
}

/// Reads snippet text from `*i` to the end, or to a `}` that closes a placeholder when `inner`.
fn parse_snippet(chars: &[char], i: &mut usize, lowest: u32, placed: &mut bool, out: &mut String, inner: bool) {
    while *i < chars.len() {
        let c = chars[*i];
        if c == '}' && inner {
            return;
        }
        if c == '\\' && matches!(chars.get(*i + 1), Some('$' | '}' | '\\')) {
            out.push(chars[*i + 1]);
            *i += 2;
            continue;
        }
        if c != '$' {
            out.push(c);
            *i += 1;
            continue;
        }
        *i += 1;
        let braced = chars.get(*i) == Some(&'{');
        if braced {
            *i += 1;
        }
        let start = *i;
        let digits = chars[start..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            *i += digits;
            let n: u32 = chars[start..*i].iter().collect::<String>().parse().unwrap_or(0);
            let mut default = String::new();
            if braced {
                match chars.get(*i) {
                    Some(':') => {
                        *i += 1;
                        parse_snippet(chars, i, lowest, placed, &mut default, true);
                    }
                    Some('|') => {
                        *i += 1;
                        let mut choices = String::new();
                        while *i < chars.len() && chars[*i] != '|' {
                            choices.push(chars[*i]);
                            *i += 1;
                        }
                        *i += 1;
                        default = choices.split(',').next().unwrap_or("").to_string();
                    }
                    _ => {}
                }
                if chars.get(*i) == Some(&'}') {
                    *i += 1;
                }
            }
            out.push_str(&default);
            if n == lowest && !*placed {
                out.push_str("$CURSOR");
                *placed = true;
            }
            continue;
        }
        let name_len = chars[start..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '_').count();
        if name_len == 0 {
            out.push('$');
            if braced {
                out.push('{');
            }
            continue;
        }
        let name: String = chars[start..start + name_len].iter().collect();
        *i += name_len;
        let mut default = String::new();
        if braced {
            if chars.get(*i) == Some(&':') {
                *i += 1;
                parse_snippet(chars, i, lowest, placed, &mut default, true);
            }
            while *i < chars.len() && chars[*i] != '}' {
                *i += 1;
            }
            *i += 1;
        }
        out.push_str(match name.as_str() {
            "TM_SELECTED_TEXT" => "$SELECTION",
            "TM_FILENAME" | "TM_FILENAME_BASE" | "RELATIVE_FILEPATH" | "TM_FILEPATH" => "$FILE",
            "CURRENT_DATE" | "CURRENT_YEAR" | "CURRENT_MONTH" | "CURRENT_DAY_NAME" => "$DATE",
            "CURRENT_HOUR" | "CURRENT_MINUTE" | "CURRENT_SECOND" => "$TIME",
            _ => default.as_str(),
        });
    }
}

fn snippet_items(folder: &Path) -> Vec<Item> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json" || e == "code-snippets")).collect();
    files.sort();
    let mut items = Vec::new();
    for path in files {
        let Some(Value::Object(map)) = read_json(&path) else { continue };
        let language = path.extension().is_some_and(|e| e == "json").then(|| path.file_stem().map(|s| s.to_string_lossy().into_owned())).flatten();
        for (name, snippet) in map {
            let body = match snippet.get("body") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
                _ => continue,
            };
            let prefix = match snippet.get("prefix") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(p)) => p.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                _ => String::new(),
            };
            let shown = language.as_ref().map_or_else(|| name.clone(), |l| format!("{name} ({l})"));
            let becomes = snippet_body(&body);
            let mut item = Item::new(Group::Snippets, shown.clone(), Change::Snippet { name: shown, body: becomes.clone() }).becomes(String::new(), becomes.lines().next().unwrap_or("").to_string());
            if !prefix.is_empty() {
                item = item.note(tf!("In VS Code it's typed as {prefix}; in Limoniter it's chosen by name (Edit, Insert, A snippet)."));
            }
            items.push(item);
        }
    }
    items
}

// ---------- extensions ----------

fn version_key(name: &str) -> Vec<u32> {
    let version = name.rsplit_once('-').map_or(name, |(_, v)| v);
    version.split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

fn extension_items(folder: &Path) -> Vec<Item> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.join("package.json").is_file()).collect();
    // Only the newest of each, as VS Code leaves old versions beside the new.
    dirs.sort_by_key(|p| version_key(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let mut chosen: Vec<(String, Item)> = Vec::new();
    for dir in dirs {
        let Ok(manifest) = crate::vsix::read_manifest(&dir) else { continue };
        if manifest.id.is_empty() || manifest.id.starts_with('.') {
            continue;
        }
        let mut gives = Vec::new();
        for (n, what) in [(manifest.themes.len(), "themes"), (manifest.grammars.len(), "grammars"), (manifest.snippets.len(), "snippets"), (manifest.icon_themes.len(), "file icon sets")] {
            if n > 0 {
                gives.push(format!("{n} {}", tr(what)));
            }
        }
        let name = if manifest.name.is_empty() { manifest.id.clone() } else { manifest.name.clone() };
        let item = if gives.is_empty() {
            Item::left(Group::Extensions, name, tr("It gives no themes, grammars or snippets, which is all Limoniter takes from an extension."))
        } else {
            let mut item = Item::new(Group::Extensions, name, Change::Extension { folder: dir.clone(), id: manifest.id.clone() }).becomes(String::new(), tf!("installed, giving {}", gives.join(", ")));
            if manifest.has_program {
                item = item.note(tr("Its own program (JavaScript) isn't run here; only what it gives is used."));
            }
            item
        };
        chosen.retain(|(id, _)| *id != manifest.id);
        chosen.push((manifest.id, item));
    }
    chosen.into_iter().map(|(_, i)| i).collect()
}

// ---------- recent folders ----------

fn folder_items(user: &Path) -> Vec<Item> {
    let mut found: Vec<String> = Vec::new();
    let global = user.join("globalStorage");
    if let Some(json) = read_json(&global.join("storage.json")) {
        collect_storage(&json, &mut found);
    }
    found.extend(recent_from_state(&global.join("state.vscdb")));
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    let mut missing = 0;
    for path in found {
        if !seen.insert(path.clone()) {
            continue;
        }
        if !Path::new(&path).exists() {
            missing += 1;
            continue;
        }
        let workspace = path.ends_with(".code-workspace");
        let title = if workspace { tf!("Workspace {path}") } else { tf!("Folder {path}") };
        items.push(Item::new(Group::Folders, title, Change::Add { key: "recent_project".into(), value: path }));
    }
    if missing > 0 {
        items.push(Item::left(Group::Folders, tf!("{missing} recent folders that aren't on this computer"), tr("They're left out: a folder Limoniter can't find isn't any use in its list.")));
    }
    items
}

fn collect_storage(json: &Value, found: &mut Vec<String>) {
    let uri = |v: &Value| v.as_str().and_then(crate::coming_from::path_from_uri);
    if let Some(folders) = json.pointer("/backupWorkspaces/folders").and_then(Value::as_array) {
        found.extend(folders.iter().filter_map(|f| f.get("folderUri").and_then(uri)));
    }
    if let Some(spaces) = json.pointer("/backupWorkspaces/workspaces").and_then(Value::as_array) {
        found.extend(spaces.iter().filter_map(|w| w.get("configURIPath").and_then(uri)));
    }
    if let Some(map) = json.pointer("/profileAssociations/workspaces").and_then(Value::as_object) {
        found.extend(map.keys().filter_map(|k| crate::coming_from::path_from_uri(k)));
    }
}

/// The recent list in VS Code's own database, opened read-only.
fn recent_from_state(path: &Path) -> Vec<String> {
    if !path.is_file() {
        return Vec::new();
    }
    let Ok(db) = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    let value: Result<String, _> = db.query_row("SELECT value FROM ItemTable WHERE key = 'history.recentlyOpenedPathsList'", [], |row| row.get(0));
    let Some(json) = value.ok().and_then(|v| serde_json::from_str::<Value>(&v).ok()) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in json.get("entries").and_then(Value::as_array).into_iter().flatten() {
        if let Some(p) = entry.get("folderUri").and_then(Value::as_str).and_then(crate::coming_from::path_from_uri) {
            out.push(p);
        } else if let Some(p) = entry.pointer("/workspace/configPath").and_then(Value::as_str).and_then(crate::coming_from::path_from_uri) {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coming_from::test_support::{temp, tree_listing};

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn change<'a>(items: &'a [Item], key: &str) -> Option<&'a str> {
        items.iter().find_map(|i| match &i.change {
            Some(Change::Setting { key: k, value }) if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    #[test]
    fn settings_json_with_comments_gives_the_settings_limoniter_has() {
        let json = crate::vsix_grammar::parse_jsonc(
            r#"{
            // my settings
            "editor.tabSize": 2,
            "editor.insertSpaces": true,
            "editor.fontSize": 15,
            "editor.fontFamily": "'Fira Code', monospace",
            "editor.wordWrap": "on",
            "editor.rulers": [80, 120],
            "editor.lineNumbers": "relative",
            "editor.minimap.enabled": false,
            "editor.formatOnSave": true,
            "files.autoSave": "afterDelay",
            "files.autoSaveDelay": 4000,
            "files.trimTrailingWhitespace": true,
            "workbench.colorTheme": "Solarized Light",
            "editor.somethingElse": 1,
        }"#,
        )
        .unwrap();
        let items = settings_items(&json);
        assert_eq!(change(&items, "tab_size"), Some("2"));
        assert_eq!(change(&items, "spaces_for_tab"), Some("true"));
        assert_eq!(change(&items, "font_size"), Some("15"));
        assert_eq!(change(&items, "word_wrap"), Some("true"));
        assert_eq!(change(&items, "column_markers"), Some("true"));
        assert_eq!(change(&items, "marker_columns"), Some("80, 120"));
        assert_eq!(change(&items, "line_numbers"), Some("true"));
        assert_eq!(change(&items, "document_map"), Some("false"));
        assert_eq!(change(&items, "lsp_format_on_save"), Some("true"));
        assert_eq!(change(&items, "autosave"), Some("true"));
        assert_eq!(change(&items, "autosave_when"), Some("delay"));
        assert_eq!(change(&items, "autosave_seconds"), Some("5"));
        assert_eq!(change(&items, "trim_on_save"), Some("true"));
        assert_eq!(change(&items, "document_theme"), Some("Solarized Light"));
        assert!(items.iter().any(|i| i.change.is_none() && i.title.contains("Fira Code")), "the font is listed as left");
        assert!(items.iter().all(|i| i.title != "editor.somethingElse"));
    }

    #[test]
    fn a_marker_columns_value_is_one_limoniter_reads() {
        assert!(crate::views::MarkerColumns::parse("80, 120").is_some());
    }

    #[test]
    fn keys_are_mapped_and_what_has_no_counterpart_is_said() {
        let list = crate::vsix_grammar::parse_jsonc(
            r#"[
            {"key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction", "when": "editorTextFocus"},
            {"key": "ctrl+k ctrl+c", "command": "editor.action.commentLine"},
            {"key": "ctrl+alt+x", "command": "some.extension.command"},
            {"key": "ctrl+d", "command": "-editor.action.addSelectionToNextFindMatch"},
            {"key": "ctrl+e", "command": "editor.action.formatDocument", "args": {"a": 1}}
        ]"#,
        )
        .unwrap();
        let items = key_items(list.as_array().unwrap());
        let keys: Vec<&Binding> = items.iter().filter_map(|i| if let Some(Change::Key(b)) = &i.change { Some(b) } else { None }).collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], &Binding { command: "Edit › Lines › Duplicate".into(), chord: "Ctrl+Shift+D".into() });
        assert_eq!(keys[1].chord, "Ctrl+K Ctrl+C");
        let left: Vec<&Item> = items.iter().filter(|i| i.change.is_none()).collect();
        assert_eq!(left.len(), 2);
        assert!(left[0].note.contains("some.extension.command"));
    }

    #[test]
    fn snippet_bodies_become_limoniters() {
        assert_eq!(snippet_body("for (const ${1:item} of ${2:items}) {\n\t$0\n}"), "for (const item$CURSOR of items) {\n\t\n}");
        assert_eq!(snippet_body("console.log($1);$0"), "console.log($CURSOR);");
        assert_eq!(snippet_body("<${1|div,span|}>$TM_SELECTED_TEXT</div>$0"), "<div$CURSOR>$SELECTION</div>");
        assert_eq!(snippet_body("// $CURRENT_YEAR \\$5 $UNKNOWN end$0"), "// $DATE $5  end$CURSOR");
        assert_eq!(snippet_body("no stops"), "no stops");
        assert_eq!(snippet_body("${TM_FILENAME_BASE}"), "$FILE");
    }

    #[test]
    fn the_whole_user_folder_is_read_and_nothing_is_written() {
        let home = temp("vscode");
        let user = home.join(".config/Code/User");
        put(&user.join("settings.json"), "{\"editor.tabSize\": 8}");
        put(&user.join("keybindings.json"), "[{\"key\":\"ctrl+s\",\"command\":\"workbench.action.files.save\"}]");
        put(&user.join("snippets/rust.json"), "{\"Print\": {\"prefix\": \"pl\", \"body\": [\"println!(\\\"{}\\\", $1);\", \"$0\"]}}");
        let ext = home.join(".vscode/extensions");
        put(&ext.join("acme.night-1.0.0/package.json"), r##"{"name":"night","publisher":"acme","version":"1.0.0","contributes":{"themes":[{"label":"Night","uiTheme":"vs-dark","path":"./t.json"}]}}"##);
        put(&ext.join("acme.night-1.0.0/t.json"), r##"{"colors":{"editor.background":"#112233"},"tokenColors":[]}"##);
        put(&ext.join("acme.night-1.2.0/package.json"), r##"{"name":"night","publisher":"acme","version":"1.2.0","contributes":{"themes":[{"label":"Night","uiTheme":"vs-dark","path":"./t.json"}]}}"##);
        put(&ext.join("acme.night-1.2.0/t.json"), r##"{"colors":{"editor.background":"#112233"},"tokenColors":[]}"##);
        put(&ext.join("acme.plain-1.0.0/package.json"), r##"{"name":"plain","publisher":"acme","version":"1.0.0"}"##);
        let project = home.join("code").join("proj");
        std::fs::create_dir_all(&project).unwrap();
        put(&user.join("globalStorage/storage.json"), &format!("{{\"backupWorkspaces\":{{\"folders\":[{{\"folderUri\":\"{}\"}},{{\"folderUri\":\"file:///nowhere/at/all\"}}]}}}}", uri_of(&project)));
        let before = tree_listing(&home);
        let roots = Roots { home: home.clone(), appdata: None, config: Some(home.join(".config")), support: None };
        let found = crate::coming_from::find(&roots);
        assert_eq!(tree_listing(&home), before, "finding changes nothing");
        assert_eq!(found.len(), 1);
        let source = &found[0];
        assert_eq!(source.label, "VS Code");
        assert!(source.items.iter().any(|i| i.group == Group::Settings && i.title == "Tab size"));
        assert!(source.items.iter().any(|i| matches!(&i.change, Some(Change::Key(b)) if b.chord == "Ctrl+S")));
        let snippet = source.items.iter().find_map(|i| if let Some(Change::Snippet { name, body }) = &i.change { Some((name.clone(), body.clone())) } else { None }).unwrap();
        assert_eq!(snippet, ("Print (rust)".to_string(), "println!(\"{}\", $CURSOR);\n".to_string()));
        let extensions: Vec<&Item> = source.items.iter().filter(|i| i.group == Group::Extensions).collect();
        assert_eq!(extensions.len(), 2, "the newest of each, and one that gives nothing is listed as left");
        assert!(extensions.iter().any(|i| matches!(&i.change, Some(Change::Extension { folder, .. }) if folder.ends_with("acme.night-1.2.0"))));
        assert!(extensions.iter().any(|i| i.change.is_none()));
        let folders: Vec<&Item> = source.items.iter().filter(|i| i.group == Group::Folders).collect();
        assert!(folders.iter().any(|i| matches!(&i.change, Some(Change::Add { value, .. }) if *value == project.display().to_string())));
        assert!(folders.iter().any(|i| i.change.is_none() && i.title.contains('1')));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A folder as VS Code writes it: file:///home/me/x, or file:///C:/Users/me/x on Windows.
    fn uri_of(path: &std::path::Path) -> String {
        let text = path.display().to_string().replace('\\', "/").replace(' ', "%20");
        if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") }
    }

    #[test]
    fn recent_folders_come_from_vs_codes_own_database() {
        let home = temp("vscode-db");
        let user = home.join(".config/Code/User");
        let project = home.join("proj2");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(user.join("globalStorage")).unwrap();
        {
            let db = rusqlite::Connection::open(user.join("globalStorage/state.vscdb")).unwrap();
            db.execute("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)", []).unwrap();
            let list = format!("{{\"entries\":[{{\"folderUri\":\"{}\"}},{{\"fileUri\":\"file:///x/y.txt\"}}]}}", uri_of(&project));
            db.execute("INSERT INTO ItemTable VALUES ('history.recentlyOpenedPathsList', ?1)", [list]).unwrap();
        }
        let items = folder_items(&user);
        assert_eq!(items.len(), 1);
        assert!(matches!(&items[0].change, Some(Change::Add { value, .. }) if *value == project.display().to_string()));
        let _ = std::fs::remove_dir_all(&home);
    }
}
