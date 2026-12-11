//! Coming from a JetBrains IDE (IntelliJ IDEA, PyCharm, PhpStorm, WebStorm, Rider and the rest): from the newest
//! config folder of each product, or from an exported settings ZIP. The editor options, the keymap (or the one
//! it's based on, as a preset), `.icls` colour schemes as themes, code style indents, live templates as snippets,
//! and recent projects. Nothing is written.

use crate::coming_from::{Change, Disk, Editor, Group, Item, Roots, Source, ThemeSpec, Tree, hex_rgb, is_light};
use crate::i18n::{tf, tr};
use crate::user_keys::{Binding, Preset};
use roxmltree::{Document, Node};
use std::path::{Path, PathBuf};

pub fn find(roots: &Roots) -> Vec<Source> {
    let mut found: Vec<(String, Vec<u32>, PathBuf)> = Vec::new();
    for base in roots.app_dirs() {
        for vendor in ["JetBrains", "Google"] {
            let Ok(entries) = std::fs::read_dir(base.join(vendor)) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if !path.is_dir() || !["options", "keymaps", "colors", "codestyles", "templates"].iter().any(|d| path.join(d).is_dir()) {
                    continue;
                }
                let (product, version) = split_name(&name);
                if vendor == "Google" && !product.starts_with("AndroidStudio") {
                    continue;
                }
                found.push((product, version, path));
            }
        }
    }
    // The newest of each product.
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut newest: Vec<(String, Vec<u32>, PathBuf)> = Vec::new();
    for entry in found {
        if let Some(last) = newest.last_mut()
            && last.0 == entry.0
        {
            *last = entry;
        } else {
            newest.push(entry);
        }
    }
    newest
        .into_iter()
        .filter_map(|(product, version, path)| {
            let label = format!("{} {}", shown_product(&product), version.iter().map(u32::to_string).collect::<Vec<_>>().join("."));
            read_with_home(&Disk(path.clone()), &path, label.trim(), Some(&roots.home)).ok()
        })
        .collect()
}

/// "PyCharm2024.1" as "PyCharm" and its version.
fn split_name(name: &str) -> (String, Vec<u32>) {
    let at = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
    let version = name[at..].split('.').filter_map(|p| p.parse().ok()).collect();
    (name[..at].to_string(), version)
}

fn shown_product(product: &str) -> String {
    match product {
        "IntelliJIdea" | "IdeaIC" => "IntelliJ IDEA".into(),
        "PyCharmCE" => "PyCharm Community".into(),
        "AndroidStudio" => "Android Studio".into(),
        "RubyMine" => "RubyMine".into(),
        other => other.to_string(),
    }
}

/// An exported settings ZIP (or any tree laid out as a config folder).
pub fn read(tree: &dyn Tree, path: &Path, label: &str) -> Result<Source, String> {
    read_with_home(tree, path, label, None)
}

fn read_with_home(tree: &dyn Tree, path: &Path, label: &str, home: Option<&Path>) -> Result<Source, String> {
    let mut source = Source { editor: Editor::JetBrains, label: label.to_string(), folder: path.to_path_buf(), items: Vec::new() };
    source.items.extend(editor_items(tree));
    source.items.extend(code_style_items(tree));
    source.items.extend(keymap_items(tree));
    source.items.extend(scheme_items(tree));
    source.items.extend(template_items(tree));
    source.items.extend(recent_items(tree, home));
    if source.items.is_empty() {
        return Err(tf!("{} holds nothing Limoniter can take from a JetBrains IDE.", path.display()));
    }
    Ok(source)
}

fn xml(tree: &dyn Tree, rel: &str) -> Option<String> {
    tree.read(rel)
}

/// Every `<option name= value=>` under a component by that name, as (name, value).
fn options(doc: &Document, component: &str) -> Vec<(String, String)> {
    doc.descendants().filter(|n| n.has_tag_name("component") && n.attribute("name") == Some(component)).flat_map(|c| c.children().filter(|n| n.has_tag_name("option"))).filter_map(|o| Some((o.attribute("name")?.to_string(), o.attribute("value")?.to_string()))).collect()
}

fn on_off(on: bool) -> String {
    (if on { tr("on") } else { tr("off") }).to_string()
}

fn set(title: &str, key: &str, value: impl Into<String>, shown: impl Into<String>) -> Item {
    Item::new(Group::Settings, title, Change::Setting { key: key.into(), value: value.into() }).becomes(String::new(), shown.into())
}

fn editor_items(tree: &dyn Tree) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(text) = xml(tree, "options/editor.xml")
        && let Ok(doc) = Document::parse(&text)
    {
        for (name, value) in options(&doc, "EditorSettings") {
            let on = value == "true";
            let flag = |title: &str, key: &str| set(tr(title), key, on.to_string(), on_off(on));
            match name.as_str() {
                "ARE_LINE_NUMBERS_SHOWN" | "SHOW_LINE_NUMBERS" => items.push(flag("Line numbers", "line_numbers")),
                "IS_WHITESPACES_SHOWN" => items.push(flag("Show spaces and tabs", "whitespace")),
                "IS_INDENT_GUIDES_SHOWN" => items.push(flag("Indentation guides", "indent_guides")),
                "IS_RIGHT_MARGIN_SHOWN" => items.push(flag("Column markers", "column_markers")),
                "IS_CARET_ROW_SHOWN" => items.push(flag("Highlight the cursor's line", "active_line")),
                "IS_FOLDING_OUTLINE_SHOWN" => items.push(flag("Fold markers", "fold_lines")),
                "SHOW_BREADCRUMBS" | "BREADCRUMBS_ABOVE" => {}
                "SOFT_WRAP_FILE_MASKS" if value.trim().trim_end_matches(';') == "*" => items.push(set(tr("Word wrap"), "word_wrap", "true", on_off(true))),
                "STRIP_TRAILING_SPACES" => {
                    let strip = value != "None";
                    items.push(set(tr("Trim trailing spaces on save"), "trim_on_save", strip.to_string(), on_off(strip)));
                    if strip {
                        items.push(set(tr("Only on lines changed"), "trim_only_changed", (value == "Changed").to_string(), on_off(value == "Changed")));
                    }
                }
                _ => {}
            }
        }
        if let Some(breadcrumbs) = doc.descendants().find(|n| n.has_tag_name("option") && n.attribute("name") == Some("SHOW_BREADCRUMBS")).and_then(|n| n.attribute("value")) {
            items.push(set(tr("Breadcrumbs"), "breadcrumbs", breadcrumbs, on_off(breadcrumbs == "true")));
        }
    }
    if let Some(text) = xml(tree, "options/editor-font.xml")
        && let Ok(doc) = Document::parse(&text)
    {
        for (name, value) in options(&doc, "DefaultFont") {
            match name.as_str() {
                "FONT_SIZE" => {
                    if let Ok(size) = value.parse::<f32>().map(f32::round).and_then(|s| if (8.0..=40.0).contains(&s) { Ok(s) } else { Err(()) }.map_err(|()| "".parse::<f32>().unwrap_err())) {
                        items.push(set(tr("Font size"), "font_size", format!("{size}"), format!("{size}")));
                    }
                }
                "LINE_SPACING" => {
                    if let Ok(spacing) = value.parse::<f32>()
                        && crate::views::LINE_SPACINGS.contains(&spacing)
                    {
                        items.push(set(tr("Line spacing"), "line_spacing", format!("{spacing}"), format!("{spacing}")));
                    }
                }
                "FONT_FAMILY" => items.push(Item::left(Group::Settings, tf!("Font: {value}"), tr("Limoniter takes a font from a file: choose it in View, Font."))),
                _ => {}
            }
        }
    }
    if let Some(text) = xml(tree, "options/ide.general.xml")
        && let Ok(doc) = Document::parse(&text)
    {
        let all: Vec<(String, String)> = options(&doc, "GeneralSettings");
        let get = |name: &str| all.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
        if get("autoSaveIfInactive") == Some("true") {
            let seconds = get("inactiveTimeout").and_then(|v| v.parse::<f64>().ok()).unwrap_or(15.0);
            let nearest = crate::settings::AUTOSAVE_TIMES.iter().copied().min_by(|a, b| (f64::from(*a) - seconds).abs().total_cmp(&(f64::from(*b) - seconds).abs())).unwrap_or(15);
            items.push(set(tr("Autosave"), "autosave", "true", tf!("after {nearest} s")));
            items.push(set(tr("Autosave starts"), "autosave_when", "delay", "delay"));
            items.push(set(tr("Autosave delay"), "autosave_seconds", nearest.to_string(), format!("{nearest} s")));
        } else if get("saveOnFrameDeactivation") == Some("true") {
            items.push(set(tr("Autosave"), "autosave", "true", tr("when the window loses the focus")));
            items.push(set(tr("Autosave starts"), "autosave_when", "window", "window"));
        }
    }
    items
}

// ---------- Code style ----------

fn code_style_items(tree: &dyn Tree) -> Vec<Item> {
    let mut sizes: Vec<(String, usize, bool)> = Vec::new();
    let mut files: Vec<String> = tree.files("codestyles").into_iter().map(|f| format!("codestyles/{f}")).collect();
    files.push("options/code.style.schemes.xml".into());
    for rel in files {
        let Some(text) = xml(tree, &rel) else { continue };
        let Ok(doc) = Document::parse(&text) else { continue };
        for node in doc.descendants().filter(|n| n.has_tag_name("indentOptions") || (n.has_tag_name("value") && n.parent().is_some_and(|p| p.attribute("name") == Some("OTHER_INDENT_OPTIONS")))) {
            let get = |name: &str| node.children().find(|c| c.has_tag_name("option") && c.attribute("name") == Some(name)).and_then(|c| c.attribute("value"));
            let language = if node.has_tag_name("value") { tr("everything else").to_string() } else { node.parent().and_then(|p| p.attribute("language")).unwrap_or("?").to_string() };
            let tabs = get("USE_TAB_CHARACTER") == Some("true");
            if let Some(size) = get("INDENT_SIZE").or_else(|| get("TAB_SIZE")).and_then(|v| v.parse::<usize>().ok()).filter(|s| (crate::text_buffer::MIN_TAB_SIZE..=crate::text_buffer::MAX_TAB_SIZE).contains(s)) {
                sizes.push((language, size, tabs));
            }
        }
    }
    let mut items = Vec::new();
    let Some((_, size, tabs)) = sizes.iter().find(|(l, _, _)| *l == tr("everything else")).or(sizes.first()).cloned() else { return items };
    items.push(set(tr("Tab size"), "tab_size", size.to_string(), size.to_string()));
    items.push(set(tr("Tab key types spaces"), "spaces_for_tab", (!tabs).to_string(), on_off(!tabs)));
    for (language, other, other_tabs) in &sizes {
        if *other != size || *other_tabs != tabs {
            let what = if *other_tabs { tr("tabs").to_string() } else { tf!("{other} spaces") };
            items.push(Item::left(Group::Settings, tf!("Indent for {language}: {what}"), tr("Limoniter has one tab size: indents for a language are kept in a .editorconfig file, which it reads.")));
        }
    }
    items
}

// ---------- Keymaps ----------

fn preset_for(name: &str) -> Preset {
    let lower = name.to_lowercase();
    if lower.contains("vscode") || lower.contains("visual studio code") {
        Preset::Limoniter
    } else if lower.contains("sublime") {
        Preset::SublimeText
    } else if lower.contains("notepad") {
        Preset::NotepadPlusPlus
    } else {
        Preset::JetBrains
    }
}

fn preset_name(preset: Preset) -> String {
    match preset {
        Preset::Limoniter => tr("Limoniter's own"),
        Preset::UltraEdit => tr("UltraEdit"),
        Preset::NotepadPlusPlus => tr("Notepad++"),
        Preset::SublimeText => tr("Sublime Text"),
        Preset::JetBrains => tr("JetBrains"),
        Preset::Vim => tr("Vim"),
    }
    .to_string()
}

fn keymap_items(tree: &dyn Tree) -> Vec<Item> {
    let mut items = Vec::new();
    let active = xml(tree, "options/keymap.xml").and_then(|t| {
        let doc = Document::parse(&t).ok()?;
        let name = doc.descendants().find(|n| n.has_tag_name("active_keymap"))?.attribute("name")?.to_string();
        Some(name)
    });
    let mut base: Option<String> = active.clone();
    let mut without: Vec<String> = Vec::new();
    for file in tree.files("keymaps").into_iter().filter(|f| f.to_lowercase().ends_with(".xml")) {
        let Some(text) = xml(tree, &format!("keymaps/{file}")) else { continue };
        let Ok(doc) = Document::parse(&text) else { continue };
        let Some(keymap) = doc.descendants().find(|n| n.has_tag_name("keymap")) else { continue };
        let name = keymap.attribute("name").unwrap_or("").to_string();
        let parent = keymap.attribute("parent").unwrap_or("").to_string();
        // The one in use is the active one; a keymap that isn't active is left alone.
        if active.as_ref().is_some_and(|a| *a != name) {
            continue;
        }
        if !parent.is_empty() {
            base = Some(parent);
        }
        for action in keymap.children().filter(|n| n.has_tag_name("action")) {
            let id = action.attribute("id").unwrap_or("");
            for shortcut in action.children().filter(|n| n.has_tag_name("keyboard-shortcut")) {
                let first = shortcut.attribute("first-keystroke").unwrap_or("");
                let strokes: Vec<String> = [Some(first), shortcut.attribute("second-keystroke")].into_iter().flatten().filter_map(crate::coming_from_keys::jetbrains_chord).collect();
                let wanted = if shortcut.attribute("second-keystroke").is_some() { 2 } else { 1 };
                match (crate::coming_from_keys::jetbrains_command(id), strokes.len() == wanted) {
                    (Some(command), true) => {
                        let chord = strokes.join(" ");
                        items.push(Item::new(Group::Keys, format!("{id}: {first}"), Change::Key(Binding { command: command.into(), chord: chord.clone() })).becomes(String::new(), format!("{command}: {chord}")));
                    }
                    _ => without.push(format!("{id}: {first}")),
                }
            }
        }
    }
    let preset = base.as_deref().map_or(Preset::JetBrains, preset_for);
    let name = base.unwrap_or_else(|| "Default".into());
    let shown = preset_name(preset);
    items.insert(0, Item::new(Group::Keys, tf!("Keymap {name}"), Change::Preset(preset)).becomes(String::new(), tf!("Limoniter's {shown} key set")));
    if !without.is_empty() {
        let n = without.len();
        items.push(Item::left(Group::Keys, tf!("{n} keys for actions Limoniter doesn't have"), without.join("; ")));
    }
    items
}

// ---------- Colour schemes ----------

fn scheme_items(tree: &dyn Tree) -> Vec<Item> {
    let mut items = Vec::new();
    for file in tree.files("colors").into_iter().filter(|f| f.to_lowercase().ends_with(".icls") || f.to_lowercase().ends_with(".xml")) {
        let Some(text) = xml(tree, &format!("colors/{file}")) else { continue };
        match scheme_from_icls(&text) {
            Some(spec) => items.push(Item::new(Group::Themes, tf!("Colour scheme {}", spec.name), Change::Theme(spec.clone())).becomes(String::new(), tf!("{} in Themes", spec.name))),
            None => items.push(Item::left(Group::Themes, tf!("Colour scheme {file}"), tr("It couldn't be read."))),
        }
    }
    items
}

/// A scheme's colours. What it leaves out is what the scheme it's based on has: Darcula's or the light default's.
pub fn scheme_from_icls(text: &str) -> Option<ThemeSpec> {
    let doc = Document::parse(text).ok()?;
    let scheme = doc.descendants().find(|n| n.has_tag_name("scheme"))?;
    let name = scheme.attribute("name")?.trim_start_matches("_@user_").to_string();
    let dark_parent = scheme.attribute("parent_scheme").is_some_and(|p| p.to_lowercase().contains("darcula") || p.to_lowercase().contains("dark"));
    let colour = |name: &str| -> Option<[u8; 3]> { scheme.descendants().find(|n| n.has_tag_name("option") && n.attribute("name") == Some(name) && n.parent().is_some_and(|p| p.has_tag_name("colors"))).and_then(|n| n.attribute("value")).and_then(hex_rgb) };
    let attribute = |name: &str, part: &str| -> Option<[u8; 3]> {
        let option = scheme.descendants().find(|n| n.has_tag_name("option") && n.attribute("name") == Some(name) && n.children().any(|c| c.has_tag_name("value")))?;
        let value = option.children().find(|c| c.has_tag_name("value"))?;
        value.children().find(|c| c.has_tag_name("option") && c.attribute("name") == Some(part))?.attribute("value").and_then(hex_rgb)
    };
    let (default_back, default_text) = if dark_parent { ([43, 43, 43], [169, 183, 198]) } else { ([255, 255, 255], [0, 0, 0]) };
    let back = attribute("TEXT", "BACKGROUND").unwrap_or(default_back);
    let text_colour = attribute("TEXT", "FOREGROUND").unwrap_or(default_text);
    let word = |names: &[&str]| names.iter().find_map(|n| attribute(n, "FOREGROUND"));
    let words = [word(&["DEFAULT_LINE_COMMENT", "DEFAULT_BLOCK_COMMENT"]), word(&["DEFAULT_STRING"]), word(&["DEFAULT_KEYWORD"]), word(&["DEFAULT_NUMBER"]), word(&["DEFAULT_FUNCTION_DECLARATION", "DEFAULT_INSTANCE_METHOD"]), word(&["DEFAULT_CLASS_NAME"]), word(&["DEFAULT_CONSTANT"])];
    Some(ThemeSpec {
        name,
        light: is_light(back),
        back,
        text: text_colour,
        accent: colour("CARET_COLOR").or(words[2]).unwrap_or(text_colour),
        selection: colour("SELECTION_BACKGROUND"),
        line: colour("CARET_ROW_COLOR"),
        caret: colour("CARET_COLOR"),
        gutter_back: colour("GUTTER_BACKGROUND"),
        gutter_text: colour("LINE_NUMBERS_COLOR"),
        words,
    })
}

// ---------- Live templates ----------

fn template_items(tree: &dyn Tree) -> Vec<Item> {
    let mut items = Vec::new();
    for file in tree.files("templates").into_iter().filter(|f| f.to_lowercase().ends_with(".xml")) {
        let Some(text) = xml(tree, &format!("templates/{file}")) else { continue };
        let Ok(doc) = Document::parse(&text) else { continue };
        for set in doc.descendants().filter(|n| n.has_tag_name("templateSet")) {
            let group = set.attribute("group").unwrap_or("").to_string();
            for template in set.children().filter(|n| n.has_tag_name("template")) {
                let (Some(name), Some(value)) = (template.attribute("name"), template.attribute("value")) else { continue };
                let defaults: Vec<(String, String)> = template.children().filter(|n| n.has_tag_name("variable")).filter_map(|v| Some((v.attribute("name")?.to_string(), v.attribute("defaultValue").unwrap_or("").trim().trim_matches('"').to_string()))).collect();
                let body = template_body(value, &defaults);
                let shown = if group.is_empty() { name.to_string() } else { format!("{name} ({group})") };
                items.push(Item::new(Group::Snippets, tf!("Live template {shown}"), Change::Snippet { name: shown, body: body.clone() }).becomes(String::new(), body.lines().next().unwrap_or("").to_string()).note(template_note(&template)));
            }
        }
    }
    items
}

fn template_note(template: &Node) -> String {
    let abbreviation = template.attribute("name").unwrap_or("");
    tf!("In the IDE it's typed as {abbreviation}; in Limoniter it's chosen by name (Edit, Insert, A snippet).")
}

/// A live template's text as a Limoniter snippet: `$END$` is the cursor, `$SELECTION$` the selection, and any other
/// `$VARIABLE$` its default.
pub fn template_body(value: &str, defaults: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find('$') {
        out += &rest[..at];
        let after = &rest[at + 1..];
        let Some(end) = after.find('$') else {
            out.push('$');
            rest = after;
            continue;
        };
        let name = &after[..end];
        if name.is_empty() {
            out.push('$');
        } else if name == "END" {
            out += "$CURSOR";
        } else if name == "SELECTION" {
            out += "$SELECTION";
        } else if name == "DATE" {
            out += "$DATE";
        } else if name == "TIME" {
            out += "$TIME";
        } else if let Some((_, default)) = defaults.iter().find(|(n, _)| n == name) {
            out += default;
        } else if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            // Not a variable at all: dollar signs in the text.
            out.push('$');
            out += name;
            out.push('$');
        }
        rest = &after[end + 1..];
    }
    out += rest;
    out
}

// ---------- Recent projects ----------

fn recent_items(tree: &dyn Tree, home: Option<&Path>) -> Vec<Item> {
    let Some(text) = xml(tree, "options/recentProjects.xml") else { return Vec::new() };
    let Ok(doc) = Document::parse(&text) else { return Vec::new() };
    let keys: Vec<String> = doc.descendants().filter(|n| n.has_tag_name("entry")).filter_map(|n| n.attribute("key")).map(str::to_string).collect();
    let mut items = Vec::new();
    let mut missing = 0;
    let Some(home) = home else {
        if !keys.is_empty() {
            items.push(Item::left(Group::Folders, tf!("{} recent projects", keys.len()), tr("They're on the computer the settings came from, so they're left out.")));
        }
        return items;
    };
    for key in keys {
        // JetBrains writes forward slashes on every system ("$USER_HOME$/work/app", "C:/work/app"); Windows' own
        // separators make the path as Limoniter shows the rest.
        let path = key.replace("$USER_HOME$", &home.display().to_string());
        let path = if cfg!(windows) { path.replace('/', "\\") } else { path };
        if Path::new(&path).exists() {
            items.push(Item::new(Group::Folders, tf!("Project {path}"), Change::Add { key: "recent_project".into(), value: path }));
        } else {
            missing += 1;
        }
    }
    if missing > 0 {
        items.push(Item::left(Group::Folders, tf!("{missing} recent projects that aren't on this computer"), tr("They're left out: a folder Limoniter can't find isn't any use in its list.")));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coming_from::test_support::{temp, tree_listing};

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const ICLS: &str = r#"<scheme name="_@user_Night" version="142" parent_scheme="Darcula">
  <colors><option name="CARET_COLOR" value="ffcc00"/><option name="SELECTION_BACKGROUND" value="214283"/><option name="GUTTER_BACKGROUND" value="313335"/></colors>
  <attributes>
    <option name="TEXT"><value><option name="FOREGROUND" value="a9b7c6"/><option name="BACKGROUND" value="1e1f22"/></value></option>
    <option name="DEFAULT_KEYWORD"><value><option name="FOREGROUND" value="cc7832"/></value></option>
    <option name="DEFAULT_LINE_COMMENT"><value><option name="FOREGROUND" value="808080"/></value></option>
    <option name="DEFAULT_STRING"><value><option name="FOREGROUND" value="6a8759"/></value></option>
  </attributes>
</scheme>"#;

    #[test]
    fn a_colour_scheme_becomes_a_theme() {
        let spec = scheme_from_icls(ICLS).unwrap();
        assert_eq!(spec.name, "Night");
        assert_eq!(spec.back, [0x1e, 0x1f, 0x22]);
        assert!(!spec.light);
        assert_eq!(spec.accent, [0xff, 0xcc, 0x00]);
        assert_eq!(spec.words[2], Some([0xcc, 0x78, 0x32]));
        assert_eq!(spec.words[0], Some([0x80, 0x80, 0x80]));
        assert_eq!(spec.selection, Some([0x21, 0x42, 0x83]));
        let light = scheme_from_icls("<scheme name=\"Plain\" version=\"1\" parent_scheme=\"Default\"><attributes/></scheme>").unwrap();
        assert!(light.light);
        assert_eq!(light.back, [255, 255, 255]);
    }

    #[test]
    fn live_templates_become_snippets() {
        let defaults = vec![("NAME".to_string(), "world".to_string())];
        assert_eq!(template_body("print(\"hello $NAME$\")$END$", &defaults), "print(\"hello world\")$CURSOR");
        assert_eq!(template_body("$SELECTION$ costs $$5 $OTHER$.", &[]), "$SELECTION costs $5 .");
        assert_eq!(template_body("a $ b", &[]), "a $ b");
    }

    fn config_folder(home: &Path, name: &str) -> PathBuf {
        let dir = home.join(".config/JetBrains").join(name);
        put(&dir.join("options/editor.xml"), r#"<application><component name="EditorSettings"><option name="ARE_LINE_NUMBERS_SHOWN" value="false"/><option name="IS_WHITESPACES_SHOWN" value="true"/><option name="STRIP_TRAILING_SPACES" value="Changed"/><option name="SOFT_WRAP_FILE_MASKS" value="*"/></component></application>"#);
        put(&dir.join("options/editor-font.xml"), r#"<application><component name="DefaultFont"><option name="FONT_SIZE" value="15"/><option name="FONT_FAMILY" value="JetBrains Mono"/></component></application>"#);
        put(&dir.join("options/ide.general.xml"), r#"<application><component name="GeneralSettings"><option name="autoSaveIfInactive" value="true"/><option name="inactiveTimeout" value="30"/></component></application>"#);
        put(&dir.join("codestyles/Default.xml"), r#"<code_scheme name="Default"><codeStyleSettings language="Python"><indentOptions><option name="INDENT_SIZE" value="2"/></indentOptions></codeStyleSettings><option name="OTHER_INDENT_OPTIONS"><value><option name="INDENT_SIZE" value="4"/></value></option></code_scheme>"#);
        put(&dir.join("options/keymap.xml"), r#"<application><component name="KeymapManager"><active_keymap name="Mine"/></component></application>"#);
        put(&dir.join("keymaps/Mine.xml"), r#"<keymap version="1" name="Mine" parent="VSCode"><action id="EditorDuplicate"><keyboard-shortcut first-keystroke="ctrl shift D"/></action><action id="ReformatCode"><keyboard-shortcut first-keystroke="ctrl K" second-keystroke="ctrl F"/></action><action id="MyPluginAction"><keyboard-shortcut first-keystroke="alt X"/></action></keymap>"#);
        put(&dir.join("colors/Night.icls"), ICLS);
        put(&dir.join("templates/Python.xml"), r#"<templateSet group="Python"><template name="main" value="if __name__ == &quot;__main__&quot;:&#10;    $END$" description="main" toReformat="false"><context/></template></templateSet>"#);
        dir
    }

    #[test]
    fn the_newest_config_folder_of_a_product_is_read_and_nothing_is_written() {
        let home = temp("jb");
        config_folder(&home, "PyCharm2023.3");
        let newest = config_folder(&home, "PyCharm2024.1");
        let project = home.join("work").join("app");
        std::fs::create_dir_all(&project).unwrap();
        put(&newest.join("options/recentProjects.xml"), r#"<application><component name="RecentProjectsManager"><option name="additionalInfo"><map><entry key="$USER_HOME$/work/app"><value/></entry><entry key="$USER_HOME$/gone"><value/></entry></map></option></component></application>"#);
        let before = tree_listing(&home);
        let roots = Roots { home: home.clone(), appdata: None, config: Some(home.join(".config")), support: None };
        let found = crate::coming_from::find(&roots);
        assert_eq!(tree_listing(&home), before);
        assert_eq!(found.len(), 1, "one of each product");
        let source = &found[0];
        assert_eq!(source.label, "PyCharm 2024.1");
        let items = &source.items;
        let has = |f: &dyn Fn(&Change) -> bool| items.iter().any(|i| i.change.as_ref().is_some_and(f));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "line_numbers" && value == "false")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "whitespace" && value == "true")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "word_wrap" && value == "true")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "trim_only_changed" && value == "true")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "font_size" && value == "15")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "autosave_seconds" && value == "30")));
        assert!(has(&|c| matches!(c, Change::Setting { key, value } if key == "tab_size" && value == "4")));
        assert!(items.iter().any(|i| i.change.is_none() && i.title.contains("Python: 2 spaces")));
        assert!(items.iter().any(|i| i.change.is_none() && i.title.contains("JetBrains Mono")));
        assert!(has(&|c| matches!(c, Change::Preset(Preset::Limoniter))), "a keymap based on VS Code's");
        assert!(has(&|c| matches!(c, Change::Key(b) if b.command == "Edit › Lines › Duplicate" && b.chord == "Ctrl+Shift+D")));
        assert!(has(&|c| matches!(c, Change::Key(b) if b.command == "Format › Format document" && b.chord == "Ctrl+K Ctrl+F")));
        assert!(items.iter().any(|i| i.change.is_none() && i.note.contains("MyPluginAction")));
        assert!(has(&|c| matches!(c, Change::Theme(t) if t.name == "Night")));
        assert!(has(&|c| matches!(c, Change::Snippet { name, body } if name == "main (Python)" && body == "if __name__ == \"__main__\":\n    $CURSOR")));
        assert!(has(&|c| matches!(c, Change::Add { key, value } if key == "recent_project" && *value == project.display().to_string())));
        assert!(items.iter().any(|i| i.change.is_none() && i.title.contains("1 recent projects")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_exported_settings_zip_is_read() {
        let stored = crate::coming_from::test_support::stored_zip(&[("options/editor.xml", br#"<application><component name="EditorSettings"><option name="IS_WHITESPACES_SHOWN" value="true"/></component></application>"#.to_vec()), ("colors/Night.icls", ICLS.as_bytes().to_vec()), ("installed.txt", b"x".to_vec())]);
        let dir = temp("jbzip");
        let path = dir.join("settings.zip");
        std::fs::write(&path, stored).unwrap();
        let source = crate::coming_from::find_in_file(&path).unwrap();
        assert_eq!(source.editor, Editor::JetBrains);
        assert!(source.items.iter().any(|i| matches!(&i.change, Some(Change::Setting { key, .. }) if key == "whitespace")));
        assert!(source.items.iter().any(|i| matches!(&i.change, Some(Change::Theme(t)) if t.name == "Night")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
