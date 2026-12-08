//! The Tag lists panel: lists of things to put in with a double-click, such as HTML tags and entities, special
//! characters, Markdown marks and the keywords a file uses. Each list is a plain text file you can add to, kept in
//! the settings folder (`tag-lists/NAME.txt`) or in a project (`.limoniter/tag-lists/NAME.txt`).
//!
//! The file format is one item to a line. A line is either what to put in, or a label, a tab and then what to put
//! in. A line starting with `#` is a note. In what's put in, `|` marks where the selection (or the cursor) goes, so
//! `<b>|</b>` wraps it, and `\|`, `\n`, `\t` and `\\` write a real bar, a new line, a tab and a backslash.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, Ui};

use crate::panels::{Action, DocView};
use crate::theme;

/// One thing to put in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What the panel shows.
    pub label: String,
    /// What's put in, as the file writes it (with `|` and the `\` escapes).
    pub raw: String,
}

/// Where a list came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    BuiltIn,
    /// A file in the settings folder.
    Yours(PathBuf),
    /// A file in the open project.
    Project(PathBuf),
}

#[derive(Clone, Debug)]
pub struct List {
    pub name: String,
    pub origin: Origin,
    pub items: Vec<Item>,
}

/// What putting an item in does to the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Insertion {
    /// Replaces the selection, or goes in at the cursor.
    Text(String),
    /// Goes either side of the selection; with none selected the cursor lands between.
    Wrap(String, String),
}

/// Reads a list's file.
pub fn parse(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let item = match line.split_once('\t') {
            Some((label, raw)) if !raw.is_empty() => {
                let label = label.trim().strip_prefix('\\').filter(|rest| rest.starts_with('#')).unwrap_or(label.trim());
                Item { label: if label.is_empty() { raw.to_string() } else { label.to_string() }, raw: raw.to_string() }
            }
            _ => Item { label: line.trim_end().to_string(), raw: line.trim_end().to_string() },
        };
        items.push(item);
    }
    items
}

/// What an item puts in: its escapes undone, and split where its first bar is.
pub fn insertion(raw: &str) -> Insertion {
    let mut text = String::new();
    let mut bar = None;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some(other) => text.push(other),
                None => text.push('\\'),
            },
            '|' if bar.is_none() => bar = Some(text.len()),
            other => text.push(other),
        }
    }
    match bar {
        Some(at) => Insertion::Wrap(text[..at].to_string(), text[at..].to_string()),
        None => Insertion::Text(text),
    }
}

/// A list as its file writes it. A label that starts with `#` gets a backslash first, so that it isn't taken for a note.
fn file_text(items: &[Item]) -> String {
    items
        .iter()
        .map(|item| {
            let hashed = item.label.starts_with('#');
            let label = if hashed { format!("\\{}", item.label) } else { item.label.clone() };
            if item.label == item.raw && !hashed { format!("{}\n", item.raw) } else { format!("{label}\t{}\n", item.raw) }
        })
        .collect()
}

// ---------- The lists that come with Limoniter ----------

pub const HTML_TAGS: &str = "HTML tags";
pub const HTML_ENTITIES: &str = "HTML entities";
pub const SPECIAL_CHARACTERS: &str = "Special characters";
pub const MARKDOWN: &str = "Markdown marks";
pub const KEYWORDS: &str = "Keywords in this file";

fn item(label: &str, raw: &str) -> Item {
    Item { label: label.to_string(), raw: raw.to_string() }
}

fn html_tags() -> Vec<Item> {
    let mut items = vec![item("<!DOCTYPE html>", "<!DOCTYPE html>\\n"), item("<!-- comment -->", "<!-- | -->")];
    for name in [
        "a", "abbr", "article", "aside", "b", "blockquote", "body", "button", "caption", "code", "details", "div", "em", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "html", "i", "label", "li", "main", "nav", "ol", "option", "p", "pre", "script", "section", "select", "small", "span", "strong", "style", "summary", "table", "tbody", "td", "textarea", "th", "thead", "title", "tr", "u", "ul",
    ] {
        items.push(Item { label: format!("<{name}>\u{2026}</{name}>"), raw: format!("<{name}>|</{name}>") });
    }
    for (label, raw) in [
        ("<a href=\"\">\u{2026}</a>", "<a href=\"|\"></a>"),
        ("<img src=\"\" alt=\"\">", "<img src=\"|\" alt=\"\">"),
        ("<input type=\"text\">", "<input type=\"text\" name=\"|\">"),
        ("<link rel=\"stylesheet\">", "<link rel=\"stylesheet\" href=\"|\">"),
        ("<script src=\"\"></script>", "<script src=\"|\"></script>"),
        ("<meta charset=\"utf-8\">", "<meta charset=\"utf-8\">"),
        ("<br>", "<br>"),
        ("<hr>", "<hr>"),
    ] {
        items.push(item(label, raw));
    }
    items
}

fn html_entities() -> Vec<Item> {
    [
        ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{A0}"), ("copy", "\u{A9}"), ("reg", "\u{AE}"), ("trade", "\u{2122}"), ("hellip", "\u{2026}"), ("mdash", "\u{2014}"), ("ndash", "\u{2013}"),
        ("lsquo", "\u{2018}"), ("rsquo", "\u{2019}"), ("ldquo", "\u{201C}"), ("rdquo", "\u{201D}"), ("laquo", "\u{AB}"), ("raquo", "\u{BB}"), ("bull", "\u{2022}"), ("middot", "\u{B7}"), ("euro", "\u{20AC}"), ("pound", "\u{A3}"),
        ("yen", "\u{A5}"), ("cent", "\u{A2}"), ("sect", "\u{A7}"), ("para", "\u{B6}"), ("deg", "\u{B0}"), ("plusmn", "\u{B1}"), ("times", "\u{D7}"), ("divide", "\u{F7}"), ("frac12", "\u{BD}"), ("frac14", "\u{BC}"),
        ("frac34", "\u{BE}"), ("larr", "\u{2190}"), ("rarr", "\u{2192}"), ("uarr", "\u{2191}"), ("darr", "\u{2193}"), ("harr", "\u{2194}"), ("hearts", "\u{2665}"), ("check", "\u{2713}"), ("ne", "\u{2260}"), ("le", "\u{2264}"),
        ("ge", "\u{2265}"), ("infin", "\u{221E}"), ("alpha", "\u{3B1}"), ("beta", "\u{3B2}"), ("pi", "\u{3C0}"), ("micro", "\u{B5}"), ("eacute", "\u{E9}"), ("ouml", "\u{F6}"), ("uuml", "\u{FC}"), ("szlig", "\u{DF}"),
    ]
    .into_iter()
    .map(|(name, shown)| Item { label: format!("&{name};  {}", if shown == "\u{A0}" { "(no-break space)" } else { shown }), raw: format!("&{name};") })
    .collect()
}

fn special_characters() -> Vec<Item> {
    let groups: [(&str, &str); 4] = [
        ("Arrow", "\u{2190} left|\u{2192} right|\u{2191} up|\u{2193} down|\u{2194} left and right|\u{21D0} double left|\u{21D2} double right|\u{21D4} double both ways"),
        ("Maths", "\u{B1} plus or minus|\u{D7} times|\u{F7} divide|\u{2260} not equal|\u{2264} less or equal|\u{2265} more or equal|\u{2248} almost equal|\u{221E} infinity|\u{221A} square root|\u{2211} sum|\u{3C0} pi|\u{B0} degrees|\u{B2} squared|\u{B3} cubed|\u{BD} one half|\u{BC} one quarter|\u{BE} three quarters"),
        ("Typographic", "\u{2018} single quote open|\u{2019} single quote close|\u{201C} double quote open|\u{201D} double quote close|\u{AB} guillemet open|\u{BB} guillemet close|\u{2013} en dash|\u{2014} em dash|\u{2026} ellipsis|\u{2022} bullet|\u{B7} middle dot|\u{A7} section|\u{B6} paragraph|\u{A9} copyright|\u{AE} registered|\u{2122} trade mark"),
        ("Currency", "\u{A3} pound|\u{20AC} euro|\u{A5} yen|\u{A2} cent|$ dollar|\u{20B9} rupee|\u{20A9} won|\u{20BD} rouble|\u{20BF} bitcoin"),
    ];
    let mut items = Vec::new();
    for (group, line) in groups {
        for entry in line.split('|') {
            let (character, name) = entry.split_once(' ').unwrap_or((entry, ""));
            items.push(Item { label: format!("{character}  {} {name}", group.to_lowercase()), raw: character.to_string() });
        }
    }
    items
}

fn markdown_marks() -> Vec<Item> {
    [
        ("**bold**", "**|**"),
        ("*italic*", "*|*"),
        ("~~strikethrough~~", "~~|~~"),
        ("`code`", "`|`"),
        ("code block", "```\\n|\\n```"),
        ("[link](url)", "[|](url)"),
        ("![image](url)", "![|](url)"),
        ("# heading 1", "# |"),
        ("## heading 2", "## |"),
        ("### heading 3", "### |"),
        ("> quote", "> |"),
        ("- bullet", "- |"),
        ("1. numbered", "1. |"),
        ("- [ ] task", "- [ ] |"),
        ("--- rule", "\\n---\\n"),
        ("table", "\\| Heading \\| Heading \\|\\n\\| --- \\| --- \\|\\n\\| Cell \\| Cell \\|\\n"),
    ]
    .into_iter()
    .map(|(label, raw)| item(label, raw))
    .collect()
}

/// The lists that come with Limoniter. `keywords` are the words the highlighter found in the open file, if any.
pub fn built_in(keywords: &[String]) -> Vec<List> {
    let mut lists = vec![
        List { name: HTML_TAGS.into(), origin: Origin::BuiltIn, items: html_tags() },
        List { name: HTML_ENTITIES.into(), origin: Origin::BuiltIn, items: html_entities() },
        List { name: SPECIAL_CHARACTERS.into(), origin: Origin::BuiltIn, items: special_characters() },
        List { name: MARKDOWN.into(), origin: Origin::BuiltIn, items: markdown_marks() },
    ];
    if !keywords.is_empty() {
        lists.push(List { name: KEYWORDS.into(), origin: Origin::BuiltIn, items: keywords.iter().map(|word| item(word, word)).collect() });
    }
    lists
}

// ---------- Lists of your own ----------

/// Where your own lists are kept, in the settings folder.
pub fn user_folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("LIMONITER_TAG_LISTS") {
        return Some(folder.into());
    }
    // Tests never pick up lists someone has put on the machine running them.
    if cfg!(test) {
        return None;
    }
    crate::settings::data_folder().map(|dir| dir.join("tag-lists"))
}

/// Where a project's own lists are kept.
pub fn project_folder(root: &Path) -> PathBuf {
    root.join(".limoniter").join("tag-lists")
}

fn read_folder(folder: &Path, origin: impl Fn(PathBuf) -> Origin) -> Vec<List> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))).collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).ok()?;
            Some(List { name, origin: origin(path), items: parse(&text) })
        })
        .collect()
}

/// Every list there is: those that come with Limoniter, then yours, then the project's. A list of yours with the
/// name of one that came with Limoniter (or a project's with the name of either) takes its place.
pub fn all_lists(user: Option<&Path>, project: Option<&Path>, keywords: &[String]) -> Vec<List> {
    let mut lists = built_in(keywords);
    let mut found = Vec::new();
    if let Some(folder) = user {
        found.extend(read_folder(folder, Origin::Yours));
    }
    if let Some(folder) = project {
        found.extend(read_folder(folder, Origin::Project));
    }
    for list in found {
        match lists.iter().position(|have| have.name.eq_ignore_ascii_case(&list.name)) {
            Some(place) => lists[place] = list,
            None => lists.push(list),
        }
    }
    lists
}

/// A name that's safe as a file name.
fn clean_name(name: &str) -> String {
    name.trim().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect::<String>().trim().to_string()
}

fn how_to_write() -> String {
    [
        crate::i18n::tr("# One item to a line: what to put in, or a label, a tab and then what to put in."),
        crate::i18n::tr("# Put a | where the selected text (or the cursor) should go, as in <b>|</b>."),
        crate::i18n::tr("# Write \\n for a new line, \\t for a tab, \\| for a real bar and \\\\ for a backslash."),
        crate::i18n::tr("# Lines that start with # are notes, and are not shown."),
    ]
    .iter()
    .map(|line| format!("{line}\n"))
    .collect()
}

/// Makes a list's file in `folder` and says where it is. A list of that name that's already there is left alone.
pub fn make_list(folder: &Path, name: &str, items: &[Item]) -> Result<PathBuf, String> {
    let name = clean_name(name);
    if name.is_empty() {
        return Err(crate::i18n::tr("Give the list a name.").to_string());
    }
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("Couldn't make the folder for lists: {e}"))?;
    let path = folder.join(format!("{name}.txt"));
    if !path.exists() {
        let text = format!("{}{}", how_to_write(), file_text(items));
        std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("Couldn't write the list: {e}"))?;
    }
    Ok(path)
}

// ---------- The panel ----------

/// What the panel remembers.
#[derive(Default)]
pub struct PanelState {
    chosen: String,
    filter: String,
    selected: usize,
    lists: Vec<List>,
    /// What the lists were read for: the open project's folder, and the document and language the keywords are from.
    loaded_for: Option<(Option<PathBuf>, u64, Option<usize>)>,
    loaded_at: f64,
    keywords: Vec<String>,
    /// The name being typed for a new list, while one is being made.
    naming: Option<String>,
    in_project: bool,
    note: String,
}

impl PanelState {
    fn reload(&mut self, doc: &DocView<'_>, root: Option<&Path>, now: f64) {
        let key = (root.map(Path::to_path_buf), doc.id, doc.syntax);
        if self.loaded_for.as_ref() != Some(&key) {
            self.keywords = match (doc.syntax, crate::highlight::engine()) {
                (Some(syntax), Some(engine)) if !doc.hex_mode && !doc.no_file && !doc.text.is_disk_backed() => engine.keywords_used(syntax, &doc.text.all_lines()),
                _ => Vec::new(),
            };
        }
        // The files are looked at again every few seconds, so a list saved in a tab turns up without a restart.
        if self.loaded_for.as_ref() != Some(&key) || now - self.loaded_at > 3.0 {
            self.lists = all_lists(user_folder().as_deref(), root.map(project_folder).as_deref(), &self.keywords);
            self.loaded_for = Some(key);
            self.loaded_at = now;
        }
        if !self.lists.iter().any(|list| list.name == self.chosen) {
            self.chosen = self.lists.first().map(|list| list.name.clone()).unwrap_or_default();
        }
    }

    fn shown_name(list: &List) -> String {
        if list.origin == Origin::BuiltIn { crate::i18n::tr(&list.name).to_string() } else { list.name.clone() }
    }
}

/// What a double-click on an item asks the editor to do.
fn action_for(raw: &str) -> Action {
    match insertion(raw) {
        Insertion::Text(text) => Action::Paste(text),
        Insertion::Wrap(before, after) => Action::WrapTag(before, after),
    }
}

pub fn panel(ui: &mut Ui, state: &mut PanelState, doc: &DocView<'_>, project_root: Option<&Path>, actions: &mut Vec<Action>) {
    let now = ui.input(|i| i.time);
    state.reload(doc, project_root, now);
    ui.add_space(2.0);
    let current = state.lists.iter().find(|list| list.name == state.chosen).cloned();
    let shown = current.as_ref().map(PanelState::shown_name).unwrap_or_default();
    egui::ComboBox::from_id_salt("tag-list-choice").selected_text(shown).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
        for list in &state.lists {
            if ui.selectable_label(list.name == state.chosen, PanelState::shown_name(list)).clicked() {
                state.chosen = list.name.clone();
                state.selected = 0;
            }
        }
    });
    let filter = ui.add(egui::TextEdit::singleline(&mut state.filter).hint_text(crate::i18n::tr("Filter")).desired_width(f32::INFINITY));
    ui.add_space(2.0);
    if doc.hex_mode || doc.no_file {
        ui.label(RichText::new(crate::i18n::tr("Switch to text mode to put these in.")).size(12.0).color(theme::text_faint()));
    }
    let wanted = state.filter.to_lowercase();
    let rows: Vec<&Item> = current.as_ref().map(|list| list.items.iter().filter(|i| wanted.is_empty() || i.label.to_lowercase().contains(&wanted) || i.raw.to_lowercase().contains(&wanted)).collect()).unwrap_or_default();
    state.selected = state.selected.min(rows.len().saturating_sub(1));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut insert = None;
    if filter.has_focus() {
        let (down, up) = ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp)));
        if down {
            state.selected = (state.selected + 1).min(rows.len().saturating_sub(1));
        }
        if up {
            state.selected = state.selected.saturating_sub(1);
        }
        if enter {
            insert = rows.get(state.selected).map(|item| item.raw.clone());
        }
    }
    let room = (ui.available_height() - 70.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("tag-lists-scroll").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
        if rows.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Nothing in this list matches.")).size(12.5).color(theme::text_faint()));
        }
        for (place, item) in rows.iter().enumerate() {
            let response = ui.selectable_label(place == state.selected, RichText::new(item.label.as_str()).size(12.5)).on_hover_text(item.raw.as_str());
            if response.clicked() {
                state.selected = place;
            }
            if response.double_clicked() || (response.has_focus() && enter) {
                insert = Some(item.raw.clone());
            }
        }
    });
    if let Some(raw) = insert.filter(|_| !doc.hex_mode && !doc.no_file) {
        actions.push(action_for(&raw));
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if let Some(list) = &current
            && ui.button(crate::i18n::tr("Edit this list")).on_hover_text(crate::i18n::tr("Open the list's file in a tab, to add to it")).clicked()
        {
            state.note.clear();
            match &list.origin {
                Origin::Yours(path) | Origin::Project(path) => actions.push(Action::OpenPath(path.clone())),
                Origin::BuiltIn => match user_folder() {
                    Some(folder) => match make_list(&folder, &list.name, &list.items) {
                        Ok(path) => {
                            state.loaded_for = None;
                            actions.push(Action::OpenPath(path));
                        }
                        Err(error) => state.note = error,
                    },
                    None => state.note = crate::i18n::tr("There's nowhere to keep lists of your own.").to_string(),
                },
            }
        }
        if state.naming.is_none() && ui.button(crate::i18n::tr("New list\u{2026}")).clicked() {
            state.naming = Some(String::new());
        }
    });
    if let Some(name) = &mut state.naming {
        ui.add(egui::TextEdit::singleline(name).hint_text(crate::i18n::tr("Name of the list")).desired_width(f32::INFINITY));
        if project_root.is_some() {
            ui.checkbox(&mut state.in_project, crate::i18n::tr("Keep it with this project"));
        }
        let (mut create, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            create = ui.button(crate::i18n::tr("Make the list")).clicked();
            cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
        });
        if create {
            let folder = match project_root {
                Some(root) if state.in_project => Some(project_folder(root)),
                _ => user_folder(),
            };
            match folder {
                Some(folder) => match make_list(&folder, name, &[]) {
                    Ok(path) => {
                        state.loaded_for = None;
                        state.note.clear();
                        state.naming = None;
                        actions.push(Action::OpenPath(path));
                    }
                    Err(error) => state.note = error,
                },
                None => state.note = crate::i18n::tr("There's nowhere to keep lists of your own.").to_string(),
            }
        } else if cancel {
            state.naming = None;
        }
    }
    if !state.note.is_empty() {
        ui.label(RichText::new(state.note.as_str()).size(12.0).color(theme::rainbow_mistake()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-taglists-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_list_file_has_items_labels_and_notes() {
        let items = parse("# a note\n<b>|</b>\n\nCopyright\t\u{A9}\n  \nName\t\r\nfirst\\nsecond\n");
        assert_eq!(items.len(), 4, "{items:?}");
        assert_eq!(items[0], item("<b>|</b>", "<b>|</b>"));
        assert_eq!(items[1], item("Copyright", "\u{A9}"));
        assert_eq!(items[2].raw, "Name", "a label with nothing after the tab is just an item");
        assert_eq!(items[3].raw, "first\\nsecond");
    }

    #[test]
    fn a_bar_marks_where_the_selection_goes() {
        assert_eq!(insertion("<b>|</b>"), Insertion::Wrap("<b>".into(), "</b>".into()));
        assert_eq!(insertion("&amp;"), Insertion::Text("&amp;".into()));
        assert_eq!(insertion("a \\| b"), Insertion::Text("a | b".into()), "an escaped bar is a bar");
        assert_eq!(insertion("```\\n|\\n```"), Insertion::Wrap("```\n".into(), "\n```".into()));
        assert_eq!(insertion("x\\\\y\\tz"), Insertion::Text("x\\y\tz".into()));
        assert_eq!(insertion("|after"), Insertion::Wrap(String::new(), "after".into()));
    }

    #[test]
    fn putting_an_item_in_wraps_the_selection_or_lands_between() {
        let mut text = crate::text_buffer::TextBuffer::default();
        text.set_content(vec!["hello world".to_string()]);
        text.set_selection((0, 6), (0, 11), false);
        let Insertion::Wrap(before, after) = insertion("<b>|</b>") else { panic!("a wrap") };
        text.wrap_selection(&before, &after);
        assert_eq!(&*text.line(0), "hello <b>world</b>");
        // With nothing selected the cursor is left between the tags.
        let mut empty = crate::text_buffer::TextBuffer::default();
        empty.set_content(vec![String::new()]);
        empty.wrap_selection(&before, &after);
        assert_eq!(&*empty.line(0), "<b></b>");
        assert_eq!(empty.caret_char_position(), (0, 3));
        assert!(matches!(action_for("<i>|</i>"), Action::WrapTag(..)));
        assert!(matches!(action_for("&copy;"), Action::Paste(_)));
    }

    #[test]
    fn the_lists_that_come_with_it_are_not_empty() {
        let lists = built_in(&[]);
        for name in [HTML_TAGS, HTML_ENTITIES, SPECIAL_CHARACTERS, MARKDOWN] {
            let list = lists.iter().find(|l| l.name == name).unwrap_or_else(|| panic!("{name} is missing"));
            assert!(list.items.len() >= 8, "{name} has only {}", list.items.len());
            assert!(list.items.iter().all(|i| !i.raw.is_empty() && !i.label.is_empty()), "{name} has an empty item");
        }
        assert!(!lists.iter().any(|l| l.name == KEYWORDS), "no keywords, no list");
        assert!(built_in(&["let".to_string()]).iter().any(|l| l.name == KEYWORDS));
        let entities = &lists.iter().find(|l| l.name == HTML_ENTITIES).unwrap().items;
        assert!(entities.iter().any(|i| i.raw == "&amp;" && i.label.contains('&')), "an entity is shown with its character");
        let tags = &lists.iter().find(|l| l.name == HTML_TAGS).unwrap().items;
        assert!(tags.iter().any(|i| i.raw == "<b>|</b>"), "a tag comes with its closing tag");
    }

    #[test]
    fn the_keywords_a_file_uses_are_listed_by_the_highlighter() {
        let engine = crate::highlight::load_now();
        let syntax = crate::highlight::syntax_named("Rust").expect("Rust is bundled");
        let lines: Vec<std::sync::Arc<str>> = ["let x = 1;", "struct Point;", "pub fn f() -> bool { true }"].iter().map(|l| std::sync::Arc::from(*l)).collect();
        let words = engine.keywords_used(syntax, &lines);
        for word in ["let", "struct", "fn"] {
            assert!(words.iter().any(|w| w == word), "{word} in {words:?}");
        }
        assert!(!words.iter().any(|w| w == "Point" || w == "x"), "names aren't keywords: {words:?}");
    }

    #[test]
    fn your_list_takes_the_place_of_one_that_came_with_it_and_a_project_list_of_yours() {
        let user = scratch("user");
        let project = scratch("project");
        std::fs::write(user.join("html tags.txt"), "<mine>|</mine>\n").unwrap();
        std::fs::write(user.join("Snippets.txt"), "one\ntwo\n").unwrap();
        std::fs::write(user.join("notes.md"), "not a list\n").unwrap();
        std::fs::write(project.join("Snippets.txt"), "three\n").unwrap();
        let lists = all_lists(Some(&user), Some(&project), &[]);
        let tags = lists.iter().find(|l| l.name.eq_ignore_ascii_case(HTML_TAGS)).unwrap();
        assert_eq!(tags.items.len(), 1);
        assert!(matches!(tags.origin, Origin::Yours(_)));
        assert_eq!(lists.iter().filter(|l| l.name.eq_ignore_ascii_case(HTML_TAGS)).count(), 1, "replaced, not added");
        let snippets: Vec<&List> = lists.iter().filter(|l| l.name == "Snippets").collect();
        assert_eq!(snippets.len(), 1);
        assert_eq!(snippets[0].items[0].raw, "three", "the project's wins");
        assert!(matches!(snippets[0].origin, Origin::Project(_)));
        assert!(!lists.iter().any(|l| l.name == "notes"), "only .txt files");
        assert!(lists.iter().any(|l| l.name == MARKDOWN), "the rest stay");
        let _ = std::fs::remove_dir_all(&user);
        let _ = std::fs::remove_dir_all(&project);
    }

    #[test]
    fn editing_a_built_in_list_copies_it_into_the_folder_to_be_read_back_the_same() {
        let dir = scratch("copy");
        let original = built_in(&[]);
        for list in &original {
            let path = make_list(&dir.join("tag-lists"), &list.name, &list.items).unwrap();
            let again = parse(&std::fs::read_to_string(&path).unwrap());
            assert_eq!(again, list.items, "{} survives being written and read", list.name);
        }
        // A list already there isn't written over, and an empty name is refused.
        let path = dir.join("tag-lists").join("HTML tags.txt");
        std::fs::write(&path, "mine\n").unwrap();
        make_list(&dir.join("tag-lists"), "HTML tags", &original[0].items).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine\n");
        assert!(make_list(&dir, "  /\\ ", &[]).is_err());
        assert_eq!(make_list(&dir, "a/b:c", &[]).unwrap().file_name().unwrap(), "abc.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_panel_draws() {
        let ctx = egui::Context::default();
        let text = crate::text_buffer::TextBuffer::default();
        let hex = crate::hex_buffer::HexBuffer::default();
        let format = crate::codec::TextFormat::default();
        let view = DocView { id: 1, text: &text, hex: &hex, format: &format, path: None, hex_mode: false, name: "a.txt".into(), language: "Plain Text".into(), no_file: false, syntax: None, image: None };
        let mut state = PanelState::default();
        let mut actions = Vec::new();
        for _ in 0..3 {
            ctx.run_ui(egui::RawInput::default(), |ui| panel(ui, &mut state, &view, None, &mut actions)).textures_delta.clear();
        }
        assert_eq!(state.chosen, HTML_TAGS, "the first list is chosen");
        assert!(state.lists.len() >= 4);
        assert!(actions.is_empty(), "nothing is put in until something is clicked");
    }
}
