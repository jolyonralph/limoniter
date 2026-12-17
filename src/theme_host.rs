//! The window's side of themes: which window theme is used, which document theme each document gets (by rules
//! about its file ending, language, character set or view, or chosen for it alone), and the box where themes are
//! made, changed and given rules.

use super::*;
use crate::theme::{DocumentTheme, WindowTheme};
use eframe::egui::{Color32, Rect, Sense};
use std::rc::Rc;
use super::theme_folders_host::{folder_ask, folder_bar, theme_tree, FolderEdit, ListAsk};
use crate::theme_folders::{Folders, Kind};

/// What a rule looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum When {
    /// File endings, such as "seq, prg".
    Ending,
    /// A language, by the name it has under Format, Colour as.
    Language,
    /// Character sets, by the start of their names, such as "petscii, screen-c64".
    CharacterSet,
    Hex,
    Table,
}

impl When {
    pub const ALL: [When; 5] = [When::Ending, When::Language, When::CharacterSet, When::Hex, When::Table];

    pub fn label(self) -> &'static str {
        match self {
            When::Ending => "File ending is",
            When::Language => "Language is",
            When::CharacterSet => "Character set is",
            When::Hex => "Shown in hex",
            When::Table => "Shown as a table",
        }
    }

    fn key(self) -> &'static str {
        match self {
            When::Ending => "ending",
            When::Language => "language",
            When::CharacterSet => "charset",
            When::Hex => "hex",
            When::Table => "table",
        }
    }

    fn from_key(key: &str) -> Option<When> {
        When::ALL.into_iter().find(|w| w.key() == key)
    }

    /// Whether it needs something written after it.
    pub fn takes_value(self) -> bool {
        matches!(self, When::Ending | When::Language | When::CharacterSet)
    }
}

/// A rule: documents like this get this theme. The first rule that fits wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    pub when: When,
    pub value: String,
    pub theme: String,
}

impl Rule {
    fn new(when: When, value: &str, theme: &str) -> Self {
        Rule { when, value: value.into(), theme: theme.into() }
    }

    /// Whether a document fits the rule.
    pub fn fits(&self, doc: &Document) -> bool {
        let items = || self.value.split(',').map(|v| v.trim().trim_start_matches('.').to_lowercase()).filter(|v| !v.is_empty());
        match self.when {
            When::Ending => {
                let ending = doc.path.as_deref().or(Some(Path::new(&doc.untitled))).and_then(Path::extension).and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
                !ending.is_empty() && items().any(|v| v == ending)
            }
            When::Language => {
                let language = doc.language_name().to_lowercase();
                items().any(|v| v == language)
            }
            When::CharacterSet => {
                let id = doc.text.format.charset.id.to_lowercase();
                items().any(|v| id.starts_with(&v))
            }
            When::Hex => doc.hex_mode,
            When::Table => doc.table.is_some() && !doc.hex_mode,
        }
    }
}

/// The rules a first run starts with: each older machine's text in that machine's colours.
pub(super) fn suggested_rules() -> Vec<Rule> {
    vec![
        Rule::new(When::CharacterSet, "petscii, screen-c64, screen-vic20, screen-pet", "Commodore 64"),
        Rule::new(When::CharacterSet, "atascii", "Atari 8-bit"),
        Rule::new(When::CharacterSet, "zx", "ZX Spectrum"),
        Rule::new(When::CharacterSet, "teletext, bbc-mode7", "BBC Micro and teletext"),
        Rule::new(When::CharacterSet, "amiga-text", "Amiga Workbench"),
    ]
}

/// Every theme there is, which are in use, and the rules.
pub(super) struct Themes {
    pub windows: Vec<Rc<WindowTheme>>,
    pub documents: Vec<Rc<DocumentTheme>>,
    /// The window theme, and the document theme for documents no rule picks, by name.
    pub window: String,
    pub document: String,
    pub rules: Vec<Rule>,
    /// The names of the themes VS Code extensions give, which come and go with them and aren't saved.
    pub from_extensions: Vec<String>,
    /// The colours (and themes) of files outside any project, by their whole paths.
    pub loose: crate::file_colours::Colours,
    /// The Audioscapes, and which theme is linked to which. They have a file of their own.
    pub audioscapes: crate::theme_music::Audioscapes,
    audioscapes_saved: String,
    /// The LimAmp skins the themes bring, and the file they were last written as.
    pub skins: crate::theme_skins::ThemeSkins,
    skins_saved: String,
    /// The folders the themes are grouped in: one set for the document themes and the window themes.
    pub folders: Folders,
    folders_saved: String,
    /// The backdrops file as last read or written.
    backdrops_saved: String,
}

impl Themes {
    pub(super) fn from_settings(settings: &str, light: bool) -> Self {
        let mut windows: Vec<Rc<WindowTheme>> = theme::built_in_windows().into_iter().map(Rc::new).collect();
        let mut documents: Vec<Rc<DocumentTheme>> = theme::built_in_documents().into_iter().map(Rc::new).collect();
        for text in list_setting(settings, "custom_theme") {
            let text = text.replace('\u{1}', "\n");
            if let Ok(theme) = WindowTheme::from_text(&text) {
                if !windows.iter().any(|t| t.name == theme.name) {
                    windows.push(Rc::new(theme));
                }
            } else if let Ok(theme) = DocumentTheme::from_text(&text)
                && !documents.iter().any(|t| t.name == theme.name)
            {
                documents.push(Rc::new(theme));
            }
        }
        // Before there were themes there was light or dark, which carries over.
        let usual = if light { "Limoniter Light" } else { "Limoniter Dark" };
        let saved: Vec<Rule> = list_setting(settings, "theme_rule")
            .iter()
            .filter_map(|line| {
                let mut parts = line.split('\u{1}');
                Some(Rule { when: When::from_key(parts.next()?)?, value: parts.next()?.to_string(), theme: parts.next()?.to_string() })
            })
            .collect();
        // Rules that have been looked at are kept as they are, even none at all.
        let rules = if settings.lines().any(|l| l.starts_with("theme_rules_set=")) { saved } else { suggested_rules() };
        let mut themes = Themes { windows, documents, window: String::new(), document: String::new(), rules, from_extensions: Vec::new(), loose: crate::file_colours::Colours::from_settings(&list_setting(settings, "file_colour")), audioscapes: Default::default(), audioscapes_saved: String::new(), skins: Default::default(), skins_saved: String::new(), folders: Folders::default(), folders_saved: String::new(), backdrops_saved: String::new() };
        if let Some(text) = crate::theme_music::audioscapes_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            themes.audioscapes = crate::theme_music::Audioscapes::from_text(&text);
            themes.audioscapes_saved = text;
        }
        if let Some(text) = crate::theme_skins::skins_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            themes.skins = crate::theme_skins::ThemeSkins::from_text(&text);
            themes.skins_saved = text;
        }
        if let Some(text) = backdrops_file().and_then(|f| std::fs::read_to_string(f).ok()) {
            restore_backdrops(&mut themes.documents, &text);
            themes.backdrops_saved = text;
        }
        themes.migrate_music();
        // The folders are in the settings, and again in a file of their own for when an older Limoniter has rewritten
        // the settings without them.
        let kept = if Folders::is_written_in(settings) { settings.to_string() } else { crate::theme_folders::side_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default() };
        themes.folders = Folders::from_text(&kept);
        let (documents, windows) = (themes.documents.clone(), themes.windows.clone());
        themes.folders.keep_only(|n| documents.iter().any(|t| t.name == n), |n| windows.iter().any(|t| t.name == n));
        themes.folders_saved = themes.folders.to_text();
        themes.take_extensions();
        themes.window = list_setting(settings, "window_theme").into_iter().next().filter(|n| themes.windows.iter().any(|t| &t.name == n)).unwrap_or_else(|| usual.into());
        themes.document = list_setting(settings, "document_theme").into_iter().next().filter(|n| themes.documents.iter().any(|t| &t.name == n)).unwrap_or_else(|| usual.into());
        themes
    }

    /// Music that a theme carries in its own file (as themes did before Audioscapes were things of their own) is made
    /// an Audioscape linked to the theme.
    pub(super) fn migrate_music(&mut self) {
        for theme in &mut self.documents {
            if theme.music.is_some() {
                let name = theme.name.clone();
                if let Some(music) = Rc::make_mut(theme).music.take() {
                    self.audioscapes.migrate(&name, music);
                }
            }
        }
    }

    /// Writes the Audioscapes down if they've changed.
    pub(super) fn save_audioscapes(&mut self) {
        let Some(file) = crate::theme_music::audioscapes_file() else { return };
        let text = self.audioscapes.to_text();
        if text == self.audioscapes_saved {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Audioscapes that can't be kept are only lost when Limoniter closes; nothing else depends on them.
        let _ = std::fs::write(file, &text);
        self.audioscapes_saved = text;
    }

    /// Writes the skins the themes bring down if they've changed.
    pub(super) fn save_skins(&mut self) {
        let Some(file) = crate::theme_skins::skins_file() else { return };
        let text = self.skins.to_text();
        if text == self.skins_saved {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, &text);
        self.skins_saved = text;
    }

    /// Writes down which picture each theme has behind its text, if that's changed.
    pub(super) fn save_backdrops(&mut self) {
        let Some(file) = backdrops_file() else { return };
        let text = backdrops_text(self.documents.iter().filter(|t| !self.is_built_in_document(&t.name)).map(|t| &**t));
        if text == self.backdrops_saved {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(file, &text).is_ok() {
            self.backdrops_saved = text;
        }
    }

    /// Takes in the themes of the VS Code extensions that are on, in place of those taken in before. One whose name
    /// is already a theme's is called by its name with (VS Code) after it.
    pub(super) fn take_extensions(&mut self) {
        let old = std::mem::take(&mut self.from_extensions);
        self.windows.retain(|t| !old.contains(&t.name));
        self.documents.retain(|t| !old.contains(&t.name));
        for theme in &crate::vsix::current().themes {
            let mut document = theme.document.clone();
            let mut window = theme.window.clone();
            if self.documents.iter().any(|t| t.name == document.name) || self.windows.iter().any(|t| t.name == window.name) {
                document.name = format!("{} (VS Code)", document.name);
                window.name.clone_from(&document.name);
            }
            if self.documents.iter().any(|t| t.name == document.name) {
                continue;
            }
            self.from_extensions.push(document.name.clone());
            document.window_theme = Some(window.name.clone());
            self.documents.push(Rc::new(document));
            self.windows.push(Rc::new(window));
        }
    }

    pub(super) fn to_settings(&self) -> String {
        let mut out = format!("window_theme={}\ndocument_theme={}\ntheme_rules_set=yes\n", self.window, self.document);
        for rule in &self.rules {
            out += &format!("theme_rule={}\u{1}{}\u{1}{}\n", rule.when.key(), rule.value.replace(['\n', '\u{1}'], " "), rule.theme);
        }
        for theme in self.windows.iter().filter(|t| !self.is_built_in_window(&t.name)) {
            out += &format!("custom_theme={}\n", theme.to_text().trim_end().replace('\n', "\u{1}"));
        }
        for theme in self.documents.iter().filter(|t| !self.is_built_in_document(&t.name)) {
            out += &format!("custom_theme={}\n", theme.to_text().trim_end().replace('\n', "\u{1}"));
        }
        out += &self.folders.to_text();
        out += &self.loose.to_settings();
        out
    }

    /// Writes the folders down in their own file if they've changed.
    pub(super) fn save_folders(&mut self) {
        let Some(file) = crate::theme_folders::side_file() else { return };
        let text = self.folders.to_text();
        if text == self.folders_saved {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(file, &text).is_ok() {
            self.folders_saved = text;
        }
    }

    /// The themes of a list as the folders group them.
    pub(super) fn groups(&self, kind: Kind) -> crate::theme_folders::Groups {
        let names: Vec<(String, bool)> = match kind {
            Kind::Document => self.documents.iter().map(|t| (t.name.clone(), self.is_built_in_document(&t.name))).collect(),
            Kind::Window => self.windows.iter().map(|t| (t.name.clone(), self.is_built_in_window(&t.name))).collect(),
        };
        self.folders.groups(kind, &names)
    }

    fn is_built_in(&self, kind: Kind, name: &str) -> bool {
        match kind {
            Kind::Document => self.is_built_in_document(name),
            Kind::Window => self.is_built_in_window(name),
        }
    }

    /// Moves a theme of the person's to a folder, or to the root with `None`. Limoniter's own stay in Default. A
    /// theme and the theme of the same name in the other list (made together, as from a picture) go together.
    /// True if it moved.
    pub(super) fn move_theme(&mut self, kind: Kind, name: &str, folder: Option<&str>) -> bool {
        if self.is_built_in(kind, name) || folder.is_some_and(|f| !self.folders.exists(f)) {
            return false;
        }
        self.folders.assign(kind, name, folder);
        let other = if kind == Kind::Document { Kind::Window } else { Kind::Document };
        let exists = match other {
            Kind::Document => self.documents.iter().any(|t| t.name == name),
            Kind::Window => self.windows.iter().any(|t| t.name == name),
        };
        if exists && !self.is_built_in(other, name) {
            self.folders.assign(other, name, folder);
        }
        true
    }

    /// A theme just made goes where the person was looking: the folder chosen in the list, else the folder the theme
    /// chosen is in, else the root.
    pub(super) fn target_folder(&self, kind: Kind, selected: Option<&str>, chosen: &str) -> Option<String> {
        selected.filter(|f| self.folders.exists(f)).map(str::to_string).or_else(|| self.folders.folder_of(kind, chosen).map(str::to_string))
    }

    /// Built in, or from an extension: either way, not saved, and copied to be changed.
    pub(super) fn is_built_in_window(&self, name: &str) -> bool {
        theme::built_in_windows().iter().any(|t| t.name == name) || self.from_extensions.iter().any(|n| n == name)
    }

    pub(super) fn is_built_in_document(&self, name: &str) -> bool {
        theme::built_in_documents().iter().any(|t| t.name == name) || self.from_extensions.iter().any(|n| n == name)
    }

    pub(super) fn window_theme(&self) -> Rc<WindowTheme> {
        self.windows.iter().find(|t| t.name == self.window).cloned().unwrap_or_else(|| self.windows[0].clone())
    }

    pub(super) fn document_named(&self, name: &str) -> Option<Rc<DocumentTheme>> {
        self.documents.iter().find(|t| t.name == name).cloned()
    }

    /// The theme a document is drawn in: its own if it was given one, then the first rule that fits, then the usual.
    pub(super) fn document_for(&self, doc: &Document) -> Rc<DocumentTheme> {
        doc.theme_override
            .as_deref()
            .and_then(|name| self.document_named(name))
            .or_else(|| self.rules.iter().find(|rule| rule.fits(doc)).and_then(|rule| self.document_named(&rule.theme)))
            .or_else(|| self.document_named(&self.document))
            .unwrap_or_else(|| self.documents[0].clone())
    }

    /// A name for a copy that no other theme has.
    fn free_name(taken: impl Fn(&str) -> bool, base: &str) -> String {
        let base = base.trim_end_matches(" (copy)").trim();
        let mut name = format!("{base} (copy)");
        let mut n = 2;
        while taken(&name) {
            name = format!("{base} (copy {n})");
            n += 1;
        }
        name
    }
}

/// Which page of the themes box is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum ThemePage {
    #[default]
    Documents,
    Window,
    Rules,
    /// Every Audioscape: made, copied, named, deleted and given to themes.
    Audioscapes,
}

/// The themes box.
#[derive(Default)]
pub(super) struct ThemeBox {
    pub page: ThemePage,
    /// The theme being looked at on each page, by name.
    pub document: String,
    pub window: String,
    /// Three colours to make a theme from, and a problem to show.
    pub seeds: Option<(Color32, Color32, Color32)>,
    pub problem: String,
    /// What the backdrop section keeps while it's open.
    pub backdrop: super::picture_theme_host::BackdropEditor,
    pub backdrop_open: bool,
    /// What the Music section keeps, and the box for the ambient tracks when it's open.
    pub music: super::theme_music_host::MusicEditor,
    pub ambient: Option<super::ambient_host::AmbientBox>,
    /// The Audioscapes page, and the box for finding modules online when it's open.
    pub audioscape: super::audioscape_page_host::AudioscapePage,
    pub modules: Option<super::module_archive_host::ModuleBox>,
    /// A name being typed over a theme's: the theme's name when typing began, and the text so far. It's only made
    /// the theme's name when the box is left or Enter pressed, so each key doesn't rename the theme.
    pub naming: Option<(String, String)>,
    /// A theme waiting for Delete to be confirmed: whether it's a window theme, and its name.
    pub deleting: Option<(bool, String)>,
    /// The folder chosen in the lists, which a new theme goes into; a folder name being typed; a folder waiting for
    /// Delete to be confirmed.
    pub folder: Option<String>,
    pub folder_edit: Option<FolderEdit>,
    pub deleting_folder: Option<String>,
}

impl Limoniter {
    pub(super) fn open_theme_box(&mut self, page: ThemePage) {
        let document = self.document_theme_of(self.active).name.clone();
        self.dialog = Dialog::Themes(Box::new(ThemeBox { page, document, window: self.themes.window.clone(), ..ThemeBox::default() }));
    }

    /// Sets the window and document themes for this frame: the window's when it changes, and the document's for the
    /// document in front, in its own theme and with its file's tint if it has them.
    pub(super) fn apply_themes(&mut self, ctx: &Context) {
        let now = self.fade_clock.unwrap_or_else(|| ctx.input(|i| i.time));
        self.apply_themes_at(ctx, now);
    }

    /// The window theme to go with the document in front: its document theme's partner, if that's switched on and
    /// the partner exists; else the one chosen under View, Theme.
    pub(super) fn window_theme_wanted(&self) -> Rc<WindowTheme> {
        // A window theme being made from a picture is shown while its box is open.
        if let (Dialog::PictureTheme(_), Some(window)) = (&self.dialog, &self.window_preview) {
            return window.clone();
        }
        let chosen = self.themes.window_theme();
        if !self.prefs.window_follows_document || self.no_file() {
            return chosen;
        }
        let partner = self.document_theme_of(self.active).window_theme.clone();
        partner.and_then(|name| self.themes.windows.iter().find(|t| t.name == name).cloned()).unwrap_or(chosen)
    }

    /// `apply_themes` at a given time in seconds, which the tests set.
    pub(super) fn apply_themes_at(&mut self, ctx: &Context, now: f64) {
        crate::file_colours::set_theme_groups(self.themes.groups(Kind::Document));
        // The choice in the settings stays the person's: only what's shown follows the document.
        self.prefs.light = self.themes.window_theme().light;
        let wanted = self.window_theme_wanted();
        let window = self.window_fade.show(&wanted, now, self.prefs.fade_window_theme);
        if self.window_fade.running() {
            ctx.request_repaint();
        }
        if self.applied_window.as_ref() != Some(&window) {
            theme::set_window(window.clone());
            theme::apply(ctx);
            self.applied_window = Some(window);
        }
        // A theme being made or given a backdrop shows in the editor behind the box, before it's kept.
        let shown = match &self.dialog {
            Dialog::PictureTheme(_) => self.theme_preview.clone(),
            Dialog::Themes(state) if state.backdrop_open && state.page == ThemePage::Documents => self.themes.document_named(&state.document),
            _ => None,
        };
        theme::set_document(shown.unwrap_or_else(|| self.document_theme_of(self.active)));
        // The other open tabs' backdrop pictures are got ready before they're switched to.
        // Each tab takes its own turn at the pictures of its theme.
        let mut open: Vec<(u64, Rc<DocumentTheme>)> = Vec::new();
        for index in 0..self.docs.len() {
            let theme = self.document_theme_of(index);
            if theme.backdrop.is_some() {
                open.push((self.docs[index].tab_id, theme));
            }
        }
        if let Some(doc) = self.docs.get(self.active) {
            crate::backdrop_turns::set_front(doc.tab_id);
        }
        crate::backdrop::prepare(ctx, &open);
    }

    /// Pictures dropped on the Themes box while a theme has a backdrop are added to it. True if they were taken.
    pub(super) fn drop_on_backdrop(&mut self, paths: &[std::path::PathBuf]) -> bool {
        let Dialog::Themes(state) = &mut self.dialog else { return false };
        if !state.backdrop_open || state.page != ThemePage::Documents {
            return false;
        }
        let folder = crate::backdrop::folder();
        let Some(index) = self.themes.documents.iter().position(|t| t.name == state.document && !self.themes.is_built_in_document(&t.name)) else { return false };
        let theme = Rc::make_mut(&mut self.themes.documents[index]);
        let Some(b) = theme.backdrop.as_mut() else { return false };
        let added = super::picture_theme_host::add_backdrop_pictures(&mut state.backdrop, b, paths, folder.as_deref());
        if added > 0 {
            self.save_settings_if_changed();
        }
        true
    }

    /// The themes box: document themes, window themes, and the rules that choose a document's theme.
    pub(super) fn theme_dialog(&mut self, ctx: &Context) -> bool {
        if !matches!(self.dialog, Dialog::Themes(_)) {
            return false;
        }
        let in_front = self.document_theme_of(self.active).name.clone();
        let skipped = self.theme_music.skipped();
        let preview_now = self.theme_music.preview.as_ref().map(|p| (p.audioscape.clone(), p.track));
        // Files with a theme of their own, by their place in the project, and those outside any project, by their paths.
        let of_files = |colours: &crate::file_colours::Colours, in_project: bool| -> Vec<(bool, String, String)> { colours.files.iter().filter_map(|(key, look)| look.theme.clone().map(|t| (in_project, key.clone(), t))).collect() };
        let mut file_themes = self.project.as_ref().map(|p| of_files(&p.colours, true)).unwrap_or_default();
        file_themes.extend(of_files(&self.themes.loose, false));
        let mut unassign: Option<(bool, String)> = None;
        let Dialog::Themes(state) = &mut self.dialog else {
            return false;
        };
        // Esc in a colour box puts its colour back, and with the ambient tracks box open Escape closes that first:
        // neither closes this box as well.
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape)) && !crate::colour_edit::was_open(ctx) && state.ambient.is_none();
        let mut changed = false;
        let mut new_from_picture = false;
        state.music.skipped = skipped;
        state.music.previewing = preview_now;
        let themes = &mut self.themes;
        let most = (ctx.content_rect().height() - 80.0).max(300.0);
        crate::fit::Dialog::new(crate::i18n::tr("Themes")).collapsible(false).resizable(true).default_width(860.0).max_height(most).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.page, ThemePage::Documents, crate::i18n::tr("Document themes"));
                ui.selectable_value(&mut state.page, ThemePage::Audioscapes, crate::i18n::tr("Audioscapes"));
                ui.selectable_value(&mut state.page, ThemePage::Window, crate::i18n::tr("Window themes"));
                ui.selectable_value(&mut state.page, ThemePage::Rules, crate::i18n::tr("Which documents get which theme"));
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("theme-page").max_height(most - 140.0).auto_shrink([false, true]).show(ui, |ui| match state.page {
                ThemePage::Documents => changed |= document_page(ui, themes, state, &in_front),
                ThemePage::Window => changed |= window_page(ui, themes, state),
                ThemePage::Rules => changed |= rules_page(ui, themes, &file_themes, &mut unassign),
                ThemePage::Audioscapes => changed |= super::audioscape_page_host::audioscapes_page(ui, themes, state),
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Close")).clicked() {
                    close = true;
                }
                if ui.button(crate::i18n::tr("New from a picture\u{2026}")).on_hover_text(crate::i18n::tr("Makes a dark and a light theme from a picture's colours, and can put the picture behind the text")).clicked() {
                    new_from_picture = true;
                }
                if !state.problem.is_empty() {
                    ui.colored_label(theme::rainbow_mistake(), &state.problem);
                }
            });
        });
        // The Manage Audioscapes button of a theme's section opens the page at that Audioscape.
        if let Some(name) = state.music.manage.take() {
            state.audioscape.chosen = name;
            state.audioscape.shown = true;
            state.page = ThemePage::Audioscapes;
        }
        if state.page != ThemePage::Audioscapes {
            state.audioscape.shown = false;
        }
        // The ambient tracks box, over the Themes box.
        let mut open_tab = None;
        let mut from_modules = false;
        let mut stop_preview = false;
        let mut clear_module_previews = false;
        let target = state.music.target.clone();
        let has_target = themes.audioscapes.get(&target).is_some();
        if state.music.want_modules {
            state.music.want_modules = false;
            state.modules = Some(super::module_archive_host::ModuleBox::new(target.clone(), crate::module_archive::folder(), std::env::var("LIMONITER_MODULES_INDEX").ok()));
        }
        if let Some(modules) = state.modules.as_mut() {
            let outcome = super::module_archive_host::show(ctx, modules);
            if let Some(path) = modules.open.take() {
                open_tab = Some(path);
                from_modules = true;
            }
            if has_target && !outcome.add.is_empty() {
                changed |= themes.audioscapes.get_mut(&target).is_some_and(|m| m.add_all(&outcome.add) > 0);
            }
            if outcome.stop_preview {
                modules.playing = None;
                stop_preview = true;
            }
            if outcome.close && !modules.busy() {
                state.modules = None;
                stop_preview = true;
                clear_module_previews = true;
            } else if outcome.close {
                modules.stop();
            }
        }
        if state.music.want_ambient {
            state.music.want_ambient = false;
            let address = super::ambient_host::list_address_from(crate::ambient::LIST_URL, std::env::var("LIMONITER_SOUNDS_LIST").ok());
            state.ambient = Some(super::ambient_host::AmbientBox::new(address, crate::ambient::folder()));
        }
        if let Some(ambient) = state.ambient.as_mut() {
            let has_theme = has_target || themes.documents.iter().any(|t| t.name == state.document);
            let outcome = super::ambient_host::show(ctx, ambient, has_theme);
            if let Some(path) = ambient.open.take() {
                open_tab = Some(path);
            }
            if has_theme && !outcome.add.is_empty() {
                if has_target {
                    changed |= themes.audioscapes.get_mut(&target).is_some_and(|m| m.add_all(&outcome.add) > 0);
                } else {
                    themes.audioscapes.add_files_for(&state.document, &outcome.add);
                    changed = true;
                }
            }
            if !outcome.add_by_style.is_empty() {
                changed |= themes.audioscapes.add_by_style(&outcome.add_by_style) > 0;
            }
            if outcome.stop_preview {
                ambient.playing = None;
                stop_preview = true;
            }
            if outcome.close && !ambient.busy() {
                state.ambient = None;
                stop_preview = true;
            } else if outcome.close {
                ambient.stop();
            }
        }
        // A colour being dragged in its box shows at once but isn't written to the settings until the box closes.
        if (changed && !crate::colour_edit::adjusting(ctx)) || crate::colour_edit::just_closed(ctx) {
            self.save_settings_if_changed();
        }
        // What the Audioscape's list and the picture sections asked for: files opened in a tab, shown in the file
        // manager, and the Audioscape heard.
        let (mut open_files, mut show_file, mut hear, mut hush) = (Vec::new(), None, None, false);
        if let Dialog::Themes(state) = &mut self.dialog {
            open_files.extend(state.music.want_open.take());
            open_files.extend(state.backdrop.open.take());
            show_file = state.music.want_show.take();
            hush = std::mem::take(&mut state.music.want_stop_preview);
            hear = state.music.want_preview.take().map(|track| (state.music.current.clone(), track));
        }
        for path in open_files {
            self.open_kept_file(&path);
        }
        if let Some(path) = show_file
            && let Err(problem) = crate::platform::reveal(&path)
        {
            self.message(crate::platform::SHOW_IN_FILE_MANAGER, problem);
        }
        if hush {
            self.stop_audioscape_preview();
        }
        if let Some((name, track)) = hear {
            self.start_audioscape_preview(&name, track);
        }
        // A preview plays here, over the boxes, rather than in a tab behind them.
        if stop_preview {
            self.stop_preview();
        }
        // The modules box closed: its previews go, now that nothing is playing one.
        if clear_module_previews {
            super::module_archive_host::clear_previews();
        }
        if let Some(path) = open_tab {
            let played = self.preview_sound(&path);
            if let Dialog::Themes(state) = &mut self.dialog {
                let ok = played.is_ok();
                if let Err(why) = played {
                    state.problem = why;
                }
                let (here, other) = (ok.then(|| path.clone()), None::<std::path::PathBuf>);
                if let Some(ambient) = state.ambient.as_mut() {
                    ambient.playing = if from_modules { other.clone() } else { here.clone() };
                }
                if let Some(modules) = state.modules.as_mut() {
                    modules.playing = if from_modules { here } else { other };
                }
            }
        }
        // A preview that's come to its end lets its button say Preview again.
        let previewing = self.previewing();
        if let Dialog::Themes(state) = &mut self.dialog
            && !previewing
        {
            if let Some(ambient) = state.ambient.as_mut() {
                ambient.playing = None;
            }
            if let Some(modules) = state.modules.as_mut() {
                modules.playing = None;
            }
        }
        if let Some((in_project, key)) = unassign {
            if in_project {
                if let Some(project) = self.project.as_mut() {
                    project.colours.set_theme(&key, None);
                    self.save_project();
                }
            } else {
                self.themes.loose.set_theme(&key, None);
                changed = true;
            }
            for doc in &mut self.docs {
                doc.theme_override = None;
            }
        }
        // A colour being dragged in its box shows at once but isn't written to the settings until the box closes.
        if (changed && !crate::colour_edit::adjusting(ctx)) || crate::colour_edit::just_closed(ctx) {
            self.save_settings_if_changed();
        }
        if new_from_picture {
            self.open_picture_theme();
        } else if close {
            self.save_settings_if_changed();
            self.close_dialog();
        }
        true
    }
}

/// What a colour's box is told: a colour of text is shown against its theme's own background, for how readable it is.
fn text_options(key: &str, group: &str, get: &mut impl FnMut(&str) -> Color32) -> crate::colour_edit::Options {
    let options = crate::colour_edit::Options::new(crate::colour_edit::Alpha::OnlyBlend);
    if key.contains("text") { options.text_on(get(if group == "Words" { "window" } else { "editor_back" })) } else { options }
}

/// A colour button for each colour of a theme, in its groups. True if any changed.
fn colour_grid(ui: &mut Ui, colours: &[(&str, &str, &str)], mut get: impl FnMut(&str) -> Color32, mut set: impl FnMut(&str, Color32), editable: bool) -> bool {
    let mut changed = false;
    let mut groups: Vec<&str> = Vec::new();
    for (_, _, group) in colours {
        if !groups.contains(group) {
            groups.push(group);
        }
    }
    for group in groups {
        egui::CollapsingHeader::new(group).default_open(group == "Text" || group == "Window" || group == "Words").show(ui, |ui| {
            egui::Grid::new(("theme-colours", group)).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                for (key, label, g) in colours {
                    if *g != group {
                        continue;
                    }
                    let mut colour = get(key);
                    ui.add_enabled_ui(editable, |ui| {
                        if crate::colour_edit::colour_button_options(ui, &mut colour, &text_options(key, group, &mut get)).changed() {
                            set(key, colour);
                            changed = true;
                        }
                    });
                    ui.label(crate::i18n::tr(label));
                    ui.end_row();
                }
            });
        });
    }
    changed
}

/// A few lines drawn in a document theme, to see it without opening a file.
pub(super) fn document_sample(ui: &mut Ui, t: &DocumentTheme) {
    let font = egui::FontId::monospace(13.0);
    let row = 19.0;
    let lines: [(&str, &str); 6] = [("1", "10 REM A SAMPLE"), ("2", "20 PRINT \"HELLO\";"), ("3", "30 FOR I=1 TO 10"), ("4", "40 PRINT I*2"), ("5", "50 NEXT I"), ("6", "60 GOTO 20")];
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(420.0), row * lines.len() as f32 + 12.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, t.editor_back);
    let gutter = 34.0;
    for (i, (number, text)) in lines.iter().enumerate() {
        let y = rect.min.y + 6.0 + i as f32 * row;
        let line_rect = Rect::from_min_size(egui::pos2(rect.min.x + gutter, y), egui::vec2(rect.width() - gutter, row));
        if i == 2 {
            painter.rect_filled(line_rect, 0.0, t.active_line);
        }
        painter.text(egui::pos2(rect.min.x + gutter - 8.0, y + row / 2.0), egui::Align2::RIGHT_CENTER, number, font.clone(), if i == 2 { t.editor_text } else { t.gutter_text });
        let left = rect.min.x + gutter + 6.0;
        let char_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        if i == 1 {
            // "HELLO" selected.
            let start = left + 9.0 * char_width;
            painter.rect_filled(Rect::from_min_size(egui::pos2(start, y + 1.0), egui::vec2(7.0 * char_width, row - 2.0)), 2.0, t.selection);
        }
        painter.text(egui::pos2(left, y + row / 2.0), egui::Align2::LEFT_CENTER, *text, font.clone(), t.editor_text);
        if i == 2 {
            let x = left + 16.0 * char_width;
            painter.vline(x, (y + 2.0)..=(y + row - 2.0), egui::Stroke::new(2.0, t.caret));
        }
        if i == 4 {
            // A word marked as a mistake.
            let start = left + 3.0 * char_width;
            painter.hline(start..=(start + 4.0 * char_width), y + row - 3.0, egui::Stroke::new(1.0, t.mistake));
        }
    }
    painter.vline(rect.min.x + gutter, rect.y_range(), egui::Stroke::new(1.0, t.strong_line));
}

fn document_page(ui: &mut Ui, themes: &mut Themes, state: &mut ThemeBox, in_front: &str) -> bool {
    let mut changed = false;
    let names: Vec<(String, bool)> = themes.documents.iter().map(|t| (t.name.clone(), themes.is_built_in_document(&t.name))).collect();
    let window_groups = themes.groups(Kind::Window);
    if !names.iter().any(|(n, _)| *n == state.document) {
        state.document = themes.document.clone();
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(200.0);
            let usual = themes.document.clone();
            changed |= folder_bar(ui, themes, state);
            let groups = themes.groups(Kind::Document);
            match theme_tree(ui, &groups, &mut themes.folders, &mut state.document, &mut state.folder, &[usual.as_str(), in_front], "Use for documents") {
                Some(ListAsk::Use(name)) => {
                    themes.document = name;
                    changed = true;
                }
                Some(ListAsk::Copy(name)) => {
                    if let Some(original) = themes.documents.iter().find(|t| t.name == name).cloned() {
                        let mut copy = (*original).clone();
                        copy.name = Themes::free_name(|n| themes.documents.iter().any(|t| t.name == n), &name);
                        themes.audioscapes.copy_link(&name, &copy.name);
                        themes.skins.copy(crate::theme_skins::Kind::Document, &name, &copy.name);
                        let folder = themes.target_folder(Kind::Document, state.folder.as_deref(), &name);
                        themes.folders.assign(Kind::Document, &copy.name, folder.as_deref());
                        state.document.clone_from(&copy.name);
                        themes.documents.push(Rc::new(copy));
                        changed = true;
                    }
                }
                Some(ask) => changed |= folder_ask(themes, state, Kind::Document, ask),
                None => {}
            }
            ui.label(RichText::new(crate::i18n::tr("Bold: the usual theme, and the one the file in front is shown in.")).color(theme::text_faint()).small());
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(index) = themes.documents.iter().position(|t| t.name == state.document) else {
                return;
            };
            let built_in = themes.is_built_in_document(&state.document);
            let current = themes.documents[index].clone();
            ui.horizontal(|ui| {
                if ui.add_enabled(themes.document != current.name, egui::Button::new(crate::i18n::tr("Use for documents"))).on_hover_text(crate::i18n::tr("The theme for documents no rule picks another for")).clicked() {
                    themes.document.clone_from(&current.name);
                    changed = true;
                }
                if ui.button(crate::i18n::tr("Make a copy to change")).clicked() {
                    let mut copy = (*current).clone();
                    copy.name = Themes::free_name(|n| themes.documents.iter().any(|t| t.name == n), &current.name);
                    themes.audioscapes.copy_link(&current.name, &copy.name);
                    themes.skins.copy(crate::theme_skins::Kind::Document, &current.name, &copy.name);
                    let folder = themes.target_folder(Kind::Document, state.folder.as_deref(), &current.name);
                    themes.folders.assign(Kind::Document, &copy.name, folder.as_deref());
                    state.document.clone_from(&copy.name);
                    themes.documents.push(Rc::new(copy));
                    changed = true;
                }
                if !built_in && ui.button(crate::i18n::tr("Delete\u{2026}")).clicked() {
                    state.deleting = Some((false, current.name.clone()));
                }
                if state.deleting.as_ref().is_some_and(|(window, name)| !*window && *name == current.name) {
                    match confirm_delete(ui, &current.name) {
                        Some(true) => {
                            themes.documents.remove(index);
                            themes.folders.forget(Kind::Document, &current.name);
                            themes.audioscapes.remove_theme(&current.name);
                            themes.skins.remove(crate::theme_skins::Kind::Document, &current.name);
                            if themes.document == current.name {
                                themes.document = "Limoniter Dark".into();
                            }
                            state.deleting = None;
                            changed = true;
                        }
                        Some(false) => state.deleting = None,
                        None => {}
                    }
                }
                if ui.button(crate::i18n::tr("Save to a file\u{2026}")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the theme")).set_file_name(format!("{}.limoniter-theme", current.name)).save_file()
                    && let Err(e) = std::fs::write(&path, current.to_text())
                {
                    state.problem = crate::i18n::tf!("Couldn't save it: {e}");
                }
                if ui.button(crate::i18n::tr("Open a theme file\u{2026}")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open a theme")).add_filter(crate::i18n::tr("Limoniter theme"), &["limoniter-theme"]).pick_file()
                {
                    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| DocumentTheme::from_text(&text)) {
                        Ok(mut theme) => {
                            if themes.documents.iter().any(|t| t.name == theme.name) {
                                theme.name = Themes::free_name(|n| themes.documents.iter().any(|t| t.name == n), &theme.name);
                            }
                            let folder = themes.target_folder(Kind::Document, state.folder.as_deref(), &state.document);
                            themes.folders.assign(Kind::Document, &theme.name, folder.as_deref());
                            state.document.clone_from(&theme.name);
                            themes.documents.push(Rc::new(theme));
                            // A file saved by an older Limoniter may hold music, which becomes an Audioscape.
                            themes.migrate_music();
                            state.problem.clear();
                            changed = true;
                        }
                        Err(problem) => state.problem = problem,
                    }
                }
            });
            if built_in {
                ui.label(RichText::new(crate::i18n::tr("Themes that come with Limoniter can't be changed. Make a copy to change it.")).color(theme::text_faint()));
            }
            let Some(index) = themes.documents.iter().position(|t| t.name == state.document) else {
                return;
            };
            let theme = Rc::make_mut(&mut themes.documents[index]);
            let old_name = theme.name.clone();
            ui.add_enabled_ui(!built_in, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Name:"));
                    let mut name = match &state.naming {
                        Some((of, typed)) if *of == old_name => typed.clone(),
                        _ => old_name.clone(),
                    };
                    let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
                    if field.lost_focus() {
                        state.naming = None;
                        if !name.trim().is_empty() && name.trim() != old_name {
                            theme.name = name.trim().to_string();
                        }
                    } else if field.has_focus() || field.changed() {
                        state.naming = Some((old_name.clone(), name));
                    }
                    changed |= ui.checkbox(&mut theme.light, crate::i18n::tr("Light")).on_hover_text(crate::i18n::tr("Whether it's a light theme or a dark one")).changed();
                    ui.label(crate::i18n::tr("Syntax colours:"));
                    egui::ComboBox::from_id_salt("theme-syntax").selected_text(theme.syntax.as_str()).width(180.0).show_ui(ui, |ui| {
                        if ui.selectable_label(theme.syntax == crate::highlight::NO_SYNTAX_COLOURS, crate::i18n::tr("None: the text colour for everything")).clicked() {
                            theme.syntax = crate::highlight::NO_SYNTAX_COLOURS.to_string();
                            changed = true;
                        }
                        for scheme in crate::highlight::SCHEMES {
                            if ui.selectable_label(theme.syntax == scheme.as_name(), scheme.as_name()).clicked() {
                                theme.syntax = scheme.as_name().to_string();
                                changed = true;
                            }
                        }
                        // Those of VS Code extensions' themes.
                        for scheme in crate::vsix::scheme_names() {
                            if ui.selectable_label(theme.syntax == scheme, scheme.as_str()).clicked() {
                                theme.syntax = scheme;
                                changed = true;
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Window theme to go with it:"));
                    let shown = theme.window_theme.clone().unwrap_or_else(|| crate::i18n::tr("None").to_string());
                    egui::ComboBox::from_id_salt("theme-partner").selected_text(shown).width(180.0).show_ui(ui, |ui| {
                        if ui.selectable_label(theme.window_theme.is_none(), crate::i18n::tr("None")).clicked() {
                            theme.window_theme = None;
                            changed = true;
                        }
                        crate::theme_folders::grouped_list(ui, &window_groups, |ui, window| {
                            if ui.selectable_label(theme.window_theme.as_deref() == Some(window), window).clicked() {
                                theme.window_theme = Some(window.to_string());
                                changed = true;
                            }
                        });
                    }).response.on_hover_text(crate::i18n::tr("When this is the document theme in front, the window changes to this theme (if that's switched on under Settings, Appearance). None leaves the window theme as you chose it."));
                });
                ui.horizontal(|ui| {
                    let (mut back, mut text, mut accent) = state.seeds.unwrap_or((theme.editor_back, theme.editor_text, theme.caret));
                    ui.label(crate::i18n::tr("Start again from three colours:"));
                    crate::colour_edit::colour_button(ui, &mut back, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Background"));
                    crate::colour_edit::colour_button(ui, &mut text, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Text"));
                    crate::colour_edit::colour_button(ui, &mut accent, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Accent, for the cursor and selection"));
                    state.seeds = Some((back, text, accent));
                    if ui.button(crate::i18n::tr("Make the rest from these")).clicked() {
                        let mut made = theme::document_from(&theme.name, theme.light, back, text, accent, &theme.syntax);
                        made.window_theme.clone_from(&theme.window_theme);
                        *theme = made;
                        changed = true;
                    }
                });
            });
            // A renamed theme keeps its place as the usual one and in the rules.
            if theme.name != old_name {
                let new_name = theme.name.clone();
                if themes.documents.iter().filter(|t| t.name == new_name).count() > 1 {
                    Rc::make_mut(&mut themes.documents[index]).name.clone_from(&old_name);
                    state.problem = crate::i18n::tf!("There's already a theme called {new_name}.");
                } else {
                    if themes.document == old_name {
                        themes.document.clone_from(&new_name);
                    }
                    for rule in &mut themes.rules {
                        if rule.theme == old_name {
                            rule.theme.clone_from(&new_name);
                        }
                    }
                    themes.audioscapes.rename_theme(&old_name, &new_name);
                    themes.skins.rename(crate::theme_skins::Kind::Document, &old_name, &new_name);
                    themes.folders.rename_theme(Kind::Document, &old_name, &new_name);
                    state.document.clone_from(&new_name);
                    changed = true;
                }
            }
            let Some(index) = themes.documents.iter().position(|t| t.name == state.document) else {
                return;
            };
            ui.add_space(4.0);
            document_sample(ui, &themes.documents[index]);
            if let Some(example) = crate::picture_examples::example(&state.document) {
                ui.label(RichText::new(crate::i18n::tf!("Picture: {}", example.credit)).color(theme::text_faint()).small());
            }
            ui.add_space(4.0);
            // The picture behind the text. A theme that comes with Limoniter is copied first.
            state.backdrop_open = themes.documents[index].backdrop.is_some();
            let folder = crate::backdrop::folder();
            if built_in {
                if ui.button(crate::i18n::tr("Backdrop picture\u{2026} (in a copy)")).on_hover_text(crate::i18n::tr("Makes a copy of this theme with a picture quietly behind the text")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Choose a picture")).add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "gif", "bmp", "webp"]).pick_file()
                    && let Some(file) = super::picture_theme_host::keep_backdrop_picture(&mut state.backdrop, &path, folder.as_deref())
                {
                    let mut copy = (*themes.documents[index]).clone();
                    copy.name = Themes::free_name(|n| themes.documents.iter().any(|t| t.name == n), &copy.name);
                    copy.backdrop = Some(crate::backdrop::Backdrop::new(&file));
                    let place = themes.target_folder(Kind::Document, state.folder.as_deref(), &state.document);
                    themes.folders.assign(Kind::Document, &copy.name, place.as_deref());
                    state.document.clone_from(&copy.name);
                    themes.documents.push(Rc::new(copy));
                    changed = true;
                }
            } else {
                let tracks = themes.audioscapes.for_theme(&state.document).map(|(_, m)| m.files.clone()).unwrap_or_default();
                let theme = Rc::make_mut(&mut themes.documents[index]);
                changed |= super::picture_theme_host::backdrop_section(ui, theme, &mut state.backdrop, folder.as_deref(), &tracks);
                changed |= super::panel_backdrop_host::panels_section(ui, theme, &mut state.backdrop, folder.as_deref());
            }
            if !state.backdrop.problem.is_empty() {
                ui.colored_label(theme::rainbow_mistake(), &state.backdrop.problem);
            }
            ui.add_space(4.0);
            // The Audioscape linked to the theme, which any theme can have, one that comes with Limoniter too.
            changed |= super::theme_music_host::audioscape_section(ui, &mut themes.audioscapes, &state.document, &mut state.music);
            ui.add_space(4.0);
            changed |= super::limamp_museum_host::skin_section(ui, &mut themes.skins, crate::theme_skins::Kind::Document, &state.document);
            ui.add_space(4.0);
            let Some(index) = themes.documents.iter().position(|t| t.name == state.document) else {
                return;
            };
            {
                let theme = Rc::make_mut(&mut themes.documents[index]);
                let snapshot = theme.clone();
                changed |= colour_grid(
                    ui,
                    DocumentTheme::COLOURS,
                    |key| snapshot.colour(key).unwrap_or_default(),
                    |key, colour| {
                        if let Some(slot) = theme.colour_mut(key) {
                            *slot = colour;
                        }
                    },
                    !built_in,
                );
            }
        });
    });
    changed
}

fn window_page(ui: &mut Ui, themes: &mut Themes, state: &mut ThemeBox) -> bool {
    let mut changed = false;
    let names: Vec<(String, bool)> = themes.windows.iter().map(|t| (t.name.clone(), themes.is_built_in_window(&t.name))).collect();
    if !names.iter().any(|(n, _)| *n == state.window) {
        state.window = themes.window.clone();
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(200.0);
            let using = themes.window.clone();
            changed |= folder_bar(ui, themes, state);
            let groups = themes.groups(Kind::Window);
            match theme_tree(ui, &groups, &mut themes.folders, &mut state.window, &mut state.folder, &[using.as_str()], "Use for the window") {
                Some(ListAsk::Use(name)) => {
                    themes.window = name;
                    changed = true;
                }
                Some(ListAsk::Copy(name)) => {
                    if let Some(original) = themes.windows.iter().find(|t| t.name == name).cloned() {
                        let mut copy = (*original).clone();
                        copy.name = Themes::free_name(|n| themes.windows.iter().any(|t| t.name == n), &name);
                        themes.skins.copy(crate::theme_skins::Kind::Window, &name, &copy.name);
                        let folder = themes.target_folder(Kind::Window, state.folder.as_deref(), &name);
                        themes.folders.assign(Kind::Window, &copy.name, folder.as_deref());
                        state.window.clone_from(&copy.name);
                        themes.windows.push(Rc::new(copy));
                        changed = true;
                    }
                }
                Some(ask) => changed |= folder_ask(themes, state, Kind::Window, ask),
                None => {}
            }
            ui.label(RichText::new(crate::i18n::tr("Bold: the theme in use.")).color(theme::text_faint()).small());
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(index) = themes.windows.iter().position(|t| t.name == state.window) else {
                return;
            };
            let built_in = themes.is_built_in_window(&state.window);
            let current = themes.windows[index].clone();
            ui.horizontal(|ui| {
                if ui.add_enabled(themes.window != current.name, egui::Button::new(crate::i18n::tr("Use for the window"))).clicked() {
                    themes.window.clone_from(&current.name);
                    changed = true;
                }
                if ui.button(crate::i18n::tr("Make a copy to change")).clicked() {
                    let mut copy = (*current).clone();
                    copy.name = Themes::free_name(|n| themes.windows.iter().any(|t| t.name == n), &current.name);
                    themes.skins.copy(crate::theme_skins::Kind::Window, &current.name, &copy.name);
                    let folder = themes.target_folder(Kind::Window, state.folder.as_deref(), &current.name);
                    themes.folders.assign(Kind::Window, &copy.name, folder.as_deref());
                    state.window.clone_from(&copy.name);
                    themes.windows.push(Rc::new(copy));
                    changed = true;
                }
                if !built_in && ui.button(crate::i18n::tr("Delete\u{2026}")).clicked() {
                    state.deleting = Some((true, current.name.clone()));
                }
                if state.deleting.as_ref().is_some_and(|(window, name)| *window && *name == current.name) {
                    match confirm_delete(ui, &current.name) {
                        Some(true) => {
                            themes.windows.remove(index);
                            themes.folders.forget(Kind::Window, &current.name);
                            themes.skins.remove(crate::theme_skins::Kind::Window, &current.name);
                            if themes.window == current.name {
                                themes.window = "Limoniter Dark".into();
                            }
                            state.deleting = None;
                            changed = true;
                        }
                        Some(false) => state.deleting = None,
                        None => {}
                    }
                }
                if ui.button(crate::i18n::tr("Save to a file\u{2026}")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the theme")).set_file_name(format!("{}.limoniter-theme", current.name)).save_file()
                    && let Err(e) = std::fs::write(&path, current.to_text())
                {
                    state.problem = crate::i18n::tf!("Couldn't save it: {e}");
                }
                if ui.button(crate::i18n::tr("Open a theme file\u{2026}")).clicked()
                    && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open a theme")).add_filter(crate::i18n::tr("Limoniter theme"), &["limoniter-theme"]).pick_file()
                {
                    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| WindowTheme::from_text(&text)) {
                        Ok(mut theme) => {
                            if themes.windows.iter().any(|t| t.name == theme.name) {
                                theme.name = Themes::free_name(|n| themes.windows.iter().any(|t| t.name == n), &theme.name);
                            }
                            let folder = themes.target_folder(Kind::Window, state.folder.as_deref(), &state.window);
                            themes.folders.assign(Kind::Window, &theme.name, folder.as_deref());
                            state.window.clone_from(&theme.name);
                            themes.windows.push(Rc::new(theme));
                            state.problem.clear();
                            changed = true;
                        }
                        Err(problem) => state.problem = problem,
                    }
                }
            });
            if built_in {
                ui.label(RichText::new(crate::i18n::tr("Themes that come with Limoniter can't be changed. Make a copy to change it.")).color(theme::text_faint()));
            } else {
                ui.label(RichText::new(crate::i18n::tr("Changes to the theme in use show at once.")).color(theme::text_faint()));
            }
            let Some(index) = themes.windows.iter().position(|t| t.name == state.window) else {
                return;
            };
            let theme = Rc::make_mut(&mut themes.windows[index]);
            let old_name = theme.name.clone();
            ui.add_enabled_ui(!built_in, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Name:"));
                    let mut name = match &state.naming {
                        Some((of, typed)) if *of == old_name => typed.clone(),
                        _ => old_name.clone(),
                    };
                    let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
                    if field.lost_focus() {
                        state.naming = None;
                        if !name.trim().is_empty() && name.trim() != old_name {
                            theme.name = name.trim().to_string();
                        }
                    } else if field.has_focus() || field.changed() {
                        state.naming = Some((old_name.clone(), name));
                    }
                    changed |= ui.checkbox(&mut theme.light, crate::i18n::tr("Light")).changed();
                });
                ui.horizontal(|ui| {
                    let (mut back, mut text, mut accent) = state.seeds.unwrap_or((theme.window, theme.text, theme.accent));
                    ui.label(crate::i18n::tr("Start again from three colours:"));
                    crate::colour_edit::colour_button(ui, &mut back, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Window"));
                    crate::colour_edit::colour_button(ui, &mut text, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Text"));
                    crate::colour_edit::colour_button(ui, &mut accent, crate::colour_edit::Alpha::Opaque).on_hover_text(crate::i18n::tr("Accent"));
                    state.seeds = Some((back, text, accent));
                    if ui.button(crate::i18n::tr("Make the rest from these")).clicked() {
                        *theme = theme::window_from(&theme.name, theme.light, back, text, accent);
                        changed = true;
                    }
                });
            });
            if theme.name != old_name {
                let new_name = theme.name.clone();
                if themes.windows.iter().filter(|t| t.name == new_name).count() > 1 {
                    Rc::make_mut(&mut themes.windows[index]).name.clone_from(&old_name);
                    state.problem = crate::i18n::tf!("There's already a theme called {new_name}.");
                } else {
                    if themes.window == old_name {
                        themes.window.clone_from(&new_name);
                    }
                    // The document themes it went with still go with it under its new name.
                    for document in &mut themes.documents {
                        if document.window_theme.as_deref() == Some(old_name.as_str()) {
                            Rc::make_mut(document).window_theme = Some(new_name.clone());
                        }
                    }
                    themes.folders.rename_theme(Kind::Window, &old_name, &new_name);
                    themes.skins.rename(crate::theme_skins::Kind::Window, &old_name, &new_name);
                    state.window.clone_from(&new_name);
                    changed = true;
                }
            }
            let Some(index) = themes.windows.iter().position(|t| t.name == state.window) else {
                return;
            };
            ui.add_space(4.0);
            changed |= super::limamp_museum_host::skin_section(ui, &mut themes.skins, crate::theme_skins::Kind::Window, &state.window);
            ui.add_space(4.0);
            {
                let theme = Rc::make_mut(&mut themes.windows[index]);
                let snapshot = theme.clone();
                changed |= colour_grid(
                    ui,
                    WindowTheme::COLOURS,
                    |key| snapshot.colour(key).unwrap_or_default(),
                    |key, colour| {
                        if let Some(slot) = theme.colour_mut(key) {
                            *slot = colour;
                        }
                    },
                    !built_in,
                );
            }
        });
    });
    changed
}

fn rules_page(ui: &mut Ui, themes: &mut Themes, file_themes: &[(bool, String, String)], unassign: &mut Option<(bool, String)>) -> bool {
    let mut changed = false;
    let groups = themes.groups(Kind::Document);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Documents no rule fits use:"));
        let mut usual = themes.document.clone();
        egui::ComboBox::from_id_salt("usual-document-theme").selected_text(usual.as_str()).width(220.0).show_ui(ui, |ui| {
            crate::theme_folders::grouped_list(ui, &groups, |ui, name| {
                ui.selectable_value(&mut usual, name.to_string(), name);
            });
        });
        if usual != themes.document {
            themes.document = usual;
            changed = true;
        }
    });
    ui.label(RichText::new(crate::i18n::tr("The first rule that fits a document chooses its theme. Endings, languages and character sets can be listed with commas; a character set matches by the start of its name, so \u{201C}teletext\u{201D} matches every teletext set.")).color(theme::text_faint()));
    ui.add_space(4.0);
    let mut remove = None;
    let mut swap = None;
    let count = themes.rules.len();
    {
        egui::Grid::new("theme-rules-grid").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            for (n, rule) in themes.rules.iter_mut().enumerate() {
                egui::ComboBox::from_id_salt(("rule-when", n)).selected_text(crate::i18n::tr(rule.when.label())).width(150.0).show_ui(ui, |ui| {
                    for when in When::ALL {
                        if ui.selectable_label(rule.when == when, crate::i18n::tr(when.label())).clicked() {
                            rule.when = when;
                            changed = true;
                        }
                    }
                });
                if rule.when.takes_value() {
                    let hint = match rule.when {
                        When::Ending => "seq, prg",
                        When::Language => "COBOL",
                        _ => "petscii, atascii",
                    };
                    changed |= ui.add_sized([240.0, 22.0], egui::TextEdit::singleline(&mut rule.value).hint_text(hint)).changed();
                } else {
                    ui.label(crate::i18n::tr(""));
                }
                egui::ComboBox::from_id_salt(("rule-theme", n)).selected_text(rule.theme.as_str()).width(200.0).show_ui(ui, |ui| {
                    crate::theme_folders::grouped_list(ui, &groups, |ui, name| {
                        if ui.selectable_label(rule.theme == name, name).clicked() {
                            rule.theme = name.to_string();
                            changed = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(n > 0, egui::Button::new(crate::i18n::tr("\u{2191}")).small()).on_hover_text(crate::i18n::tr("Ask this rule first")).clicked() {
                        swap = Some(n - 1);
                    }
                    if ui.add_enabled(n + 1 < count, egui::Button::new(crate::i18n::tr("\u{2193}")).small()).on_hover_text(crate::i18n::tr("Ask this rule later")).clicked() {
                        swap = Some(n);
                    }
                    if ui.small_button(crate::i18n::tr("Remove")).clicked() {
                        remove = Some(n);
                    }
                });
                ui.end_row();
            }
        });
    }
    if let Some(n) = swap {
        themes.rules.swap(n, n + 1);
        changed = true;
    }
    if let Some(n) = remove {
        themes.rules.remove(n);
        changed = true;
    }
    // Files given a theme of their own (right-click a file, Assign theme for this file) come before every rule.
    if !file_themes.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("Files with a theme of their own, which come before every rule:")).strong());
        egui::Grid::new("theme-file-rules").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            for (in_project, key, theme_name) in file_themes {
                ui.label(crate::i18n::tr("This file is"));
                let name = key.rsplit(['/', '\\']).next().unwrap_or(key);
                ui.label(name).on_hover_text(key.as_str());
                ui.label(theme_name.as_str());
                if ui.small_button(crate::i18n::tr("Use the usual theme")).clicked() {
                    *unassign = Some((*in_project, key.clone()));
                }
                ui.end_row();
            }
        });
    }
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Add a rule")).clicked() {
            themes.rules.push(Rule::new(When::Ending, "", &themes.document.clone()));
            changed = true;
        }
        if ui.button(crate::i18n::tr("Put back the suggested rules")).on_hover_text(crate::i18n::tr("Commodore, Atari, Spectrum, BBC and Amiga text each in its machine's colours")).clicked() {
            for rule in suggested_rules() {
                if !themes.rules.contains(&rule) {
                    themes.rules.push(rule);
                }
            }
            changed = true;
        }
    });
    changed
}

#[cfg(test)]
#[path = "theme_host_tests.rs"]
mod tests;

/// Asks, beside the Delete button, whether to delete the theme: `Some(true)` to delete it, `Some(false)` to keep it,
/// `None` while it's still being asked.
fn confirm_delete(ui: &mut Ui, name: &str) -> Option<bool> {
    let mut answer = None;
    egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 2)).corner_radius(4.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tf!("Delete the theme {name}? It can't be undone."));
            if ui.button(crate::i18n::tr("Delete it")).clicked() {
                answer = Some(true);
            }
            if ui.button(crate::i18n::tr("Keep it")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Where the themes' backdrops are written down a second time, beside the pictures themselves: a Limoniter from before
/// backdrops (0.18 and earlier) rewrites the settings without them, and this file is how they come back.
fn backdrops_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::backdrop::folder().map(|dir| dir.join("backdrops.txt"))
}

/// Each theme with a backdrop: a `theme = ` line, then the backdrop's own lines.
pub(super) fn backdrops_text<'a>(themes: impl Iterator<Item = &'a DocumentTheme>) -> String {
    let mut out = String::new();
    for theme in themes {
        if let Some(backdrop) = &theme.backdrop {
            out += &format!("theme = {}\n{}\n", theme.name.replace('\n', " "), backdrop.to_text());
        }
        // A theme with backdrops for its panels but none behind the editor still has its own part, after a `theme` line.
        if theme.backdrop.is_none() && !theme.panels.is_empty() {
            out += &format!("theme = {}\n", theme.name.replace('\n', " "));
        }
        if !theme.panels.is_empty() {
            out += &format!("{}\n", theme.panels.to_text());
        }
    }
    out
}

/// Gives back their backdrops to the themes that have lost them.
pub(super) fn restore_backdrops(themes: &mut [Rc<DocumentTheme>], text: &str) {
    let mut kept: Vec<(String, std::collections::HashMap<String, String>)> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        if key == "theme" {
            kept.push((value.to_string(), std::collections::HashMap::new()));
        } else if let Some((_, values)) = kept.last_mut() {
            values.insert(key.to_string(), value.to_string());
        }
    }
    for (name, values) in kept {
        let Some(theme) = themes.iter_mut().find(|t| t.name == name) else { continue };
        let panels = crate::panel_backdrops::PanelBackdrops::from_values(&values);
        if theme.panels.is_empty() && !panels.is_empty() {
            Rc::make_mut(theme).panels = panels;
        }
        let Some(backdrop) = crate::backdrop::Backdrop::from_values(&values) else { continue };
        match &theme.backdrop {
            None => Rc::make_mut(theme).backdrop = Some(backdrop),
            // An older Limoniter keeps the first picture but not the others: they come back with their settings.
            Some(have) if have.file == backdrop.file && have.more.is_empty() && !backdrop.more.is_empty() => {
                let have = Rc::make_mut(theme).backdrop.as_mut().expect("it has one");
                (have.more, have.turn, have.shuffle, have.fade, have.tracks) = (backdrop.more, backdrop.turn, backdrop.shuffle, backdrop.fade, backdrop.tracks);
            }
            Some(_) => {}
        }
    }
}
