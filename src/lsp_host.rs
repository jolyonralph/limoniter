//! The window's side of language servers. With them switched on (Settings, they start off), the file in front is
//! looked after by the server for its language, started in its project's folder: told of the file and its changes
//! a moment after typing stops, asked for words to finish one being typed and about what's under the pointer, and
//! asked by F12, Shift+F12 and Ctrl+F12 for definitions, uses and renames. Its problems are marked by their lines.

use super::*;
use crate::lsp::{self, Server, ServerSetting};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

/// What `failed` holds once ESLint's server has stopped or couldn't start, so it isn't tried again this session.
const ESLINT_FAILED: &str = "\u{1}ESLint";

/// What's been asked of a server and not yet answered.
enum Pending {
    /// Words for a place: the document, the line, and where the word starts.
    Completion(u64, usize, usize),
    /// About a place: the document, line and column.
    Hover(u64, usize, usize),
    /// The call being typed: the document and line.
    Signature(u64, usize),
    /// Inline hints for a document, at a version, for these lines.
    Hints(u64, u64, usize, usize),
    /// Semantic tokens for a document, at a version: all of them, what's changed since the last, or those of some lines.
    Tokens(u64, u64, TokenAsk),
    /// The scopes of a document's symbols, at a version.
    Symbols(u64, u64),
    /// A command run, whose answer doesn't matter (what it changes comes as edits asked for).
    Ignored,
}

/// Which semantic tokens were asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenAsk {
    Whole,
    Changes,
    Lines(usize, usize),
}

/// A document longer than this has only the tokens for what's on screen asked for, where the server can say them.
const WHOLE_TOKENS_UP_TO: usize = 3000;

/// One edit to a file: (line, from, to, text), with the columns in UTF-16 as servers count them.
type Edit = (usize, usize, usize, usize, String);

#[derive(Default)]
pub(super) struct LspState {
    /// Whether servers are used at all; off until switched on.
    pub on: bool,
    pub settings: Vec<ServerSetting>,
    /// Servers running, by command and folder.
    servers: Vec<(String, Server)>,
    /// Each document told to a server: which, and the version last sent, and when it was last changed.
    opened: HashMap<u64, (usize, u64, PathBuf)>,
    pending: Vec<(usize, i64, Pending)>,
    /// What the pointer was last asked about: the document, line and where its word starts.
    last_hover: Option<(u64, usize, usize)>,
    /// Languages whose server couldn't be started, not tried again this session.
    failed: BTreeSet<String>,
    /// Why each failed language's server failed, for the bar to say: whether it had started and then stopped, and what
    /// it or the start said.
    failed_why: HashMap<String, (bool, String)>,
    /// When each document last changed and to what version, to tell the server a moment after.
    changed: HashMap<u64, (u64, std::time::Instant)>,
    /// Files formatted by their server as they're saved.
    pub format_on_save: bool,
    /// The types and parameters' names a server can show at the ends of lines.
    pub hints: bool,
    /// The place signature help was last asked for: document, version, line and column.
    signature_asked: Option<(u64, u64, usize, usize)>,
    /// The fixes offered for the cursor's line: the server, each fix's title and itself, and the one chosen.
    /// Each fix comes with the server that offered it, as ESLint's server offers fixes beside the usual one's.
    pub fixes: Option<(Vec<(usize, String, Value)>, usize)>,
    /// The documents ESLint's server has been told of: which server, the version last sent, and the file. It runs beside
    /// the usual server for a language, so a document is in `opened` and here both.
    eslint_opened: HashMap<u64, (usize, u64, PathBuf)>,
    /// What each server last said was wrong with each document: the lines, and the problems themselves. The
    /// usual server and ESLint both speak of one file, and neither may wipe out what the other said.
    problem_parts: HashMap<(u64, usize), (Vec<(usize, String)>, Vec<Value>)>,
    /// A server offered for the file in front: its language, its program, and how to install it if it isn't.
    pub offer: Option<Offer>,
    /// The document last thought about offering one for; the languages offered this session; and those never to be.
    considered: Option<u64>,
    offered: BTreeSet<String>,
    pub never: BTreeSet<String>,
    /// A server being installed in a terminal: its language and program, whether the program was there before,
    /// and when it was last looked for.
    pub installing: Option<(String, String, bool, std::time::Instant)>,
}

/// A language server offered for a language.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Offer {
    pub language: String,
    pub program: String,
    /// The command that installs it, if it's missing (or didn't start); None if it's there to be used.
    pub install: Option<String>,
    /// When the program is there but its server failed: whether it stopped (rather than never starting), and why.
    pub trouble: Option<(bool, String)>,
}

impl LspState {
    pub fn from_settings(settings: &str) -> Self {
        let on = list_setting(settings, "lsp_on").first().is_some_and(|v| v == "true");
        let servers = if list_setting(settings, "lsp_servers").iter().any(|v| v == "changed") {
            list_setting(settings, "language_server").iter().filter_map(|v| v.split_once('\u{1}')).map(|(l, c)| ServerSetting { language: l.into(), command: c.into() }).collect()
        } else {
            lsp::usual_servers()
        };
        let format_on_save = list_setting(settings, "lsp_format_on_save").first().is_some_and(|v| v == "true");
        let hints = list_setting(settings, "lsp_hints").first().is_none_or(|v| v == "true");
        let never = list_setting(settings, "lsp_never").into_iter().collect();
        LspState { on, settings: servers, format_on_save, hints, never, ..Default::default() }
    }

    pub fn to_settings(&self) -> String {
        let mut text = format!("lsp_on={}\n", self.on);
        if self.format_on_save {
            text.push_str("lsp_format_on_save=true\n");
        }
        if !self.hints {
            text.push_str("lsp_hints=false\n");
        }
        for language in &self.never {
            text.push_str(&format!("lsp_never={language}\n"));
        }
        if self.settings != lsp::usual_servers() {
            text.push_str("lsp_servers=changed\n");
            for s in &self.settings {
                text.push_str(&format!("language_server={}\u{1}{}\n", s.language, s.command));
            }
        }
        text
    }

    /// Thinks again about offering a server for the file in front, as extensions have changed what there is.
    pub fn reconsider(&mut self) {
        self.considered = None;
    }

    /// The server for a language: as Settings has it, or else one a VS Code extension gives.
    pub fn server_for(&self, language: &str) -> Option<ServerSetting> {
        let usual = self.settings.iter().find(|s| s.language == language).cloned().map(|mut setting| {
            // The usual server isn't installed but its alternative is (Phpactor for PHP): that one's used.
            let program = crate::emulators::split_options(&setting.command).into_iter().next().unwrap_or_default();
            if !lsp::on_path(&program)
                && let Some(other) = lsp::alternative(&setting.command)
                && lsp::on_path(other.split_whitespace().next().unwrap_or(""))
            {
                setting.command = other.to_string();
            }
            setting
        });
        usual.or_else(|| crate::vsix::server_for(language).map(|command| ServerSetting { language: language.to_string(), command }))
    }

    /// Stops every server.
    pub fn stop_all(&mut self) {
        for (_, server) in &mut self.servers {
            server.stop();
        }
        self.servers.clear();
        self.opened.clear();
        self.eslint_opened.clear();
        self.problem_parts.clear();
        self.pending.clear();
    }

    /// Tells the Python servers working in or around a folder its new settings (another environment chosen).
    pub fn tell_python_servers(&mut self, folder: &Path, settings: &Value) {
        let Some(command) = self.server_for("Python").map(|s| s.command) else { return };
        let start = format!("{command}\u{1}");
        for (key, server) in &mut self.servers {
            if key.starts_with(&start) && (server.root.starts_with(folder) || folder.starts_with(&server.root)) {
                server.set_settings(settings.clone());
            }
        }
    }
}

/// The text of a document as one string, as a server is given it.
fn whole_text(doc: &Document) -> String {
    doc.text.all_lines().iter().map(|l| l.as_ref()).collect::<Vec<&str>>().join("\n")
}

impl Limoniter {
    /// The server looking after the document in front, if there is one and it's ready, with the file's path.
    pub(super) fn lsp_server_for(&self, index: usize) -> Option<(usize, PathBuf)> {
        let doc = self.docs.get(index)?;
        let (server, _, _) = self.lsp.opened.get(&doc.id)?;
        Some((*server, doc.path.clone()?))
    }

    /// Whether to offer a language server for the file in front: one that's installed, while they're off; or, to
    /// install, one that isn't there or didn't start. Once a session for each language, and never for those
    /// turned down for good.
    fn consider_offering_lsp(&mut self) {
        let Some(doc) = self.docs.get(self.active).filter(|d| d.path.is_some() && !d.hex_mode && d.browser.is_none()) else { return };
        if self.lsp.considered == Some(doc.id) || self.lsp.installing.is_some() {
            return;
        }
        self.lsp.considered = Some(doc.id);
        let language = doc.language_name();
        if self.lsp.offered.contains(&language) || self.lsp.never.contains(&language) {
            self.lsp.offer = None;
            return;
        }
        let Some(setting) = self.lsp.server_for(&language) else {
            self.lsp.offer = None;
            return;
        };
        let program = crate::emulators::split_options(&setting.command).into_iter().next().unwrap_or_default();
        let there = lsp::server_installed(&setting.command);
        let failed = self.lsp.failed.contains(&language);
        self.lsp.offer = if there && failed {
            let trouble = self.lsp.failed_why.get(&language).cloned().unwrap_or_default();
            Some(Offer { language, program, install: None, trouble: Some(trouble) })
        } else if there {
            // A server written in JavaScript is shown by its own name, not Node.js's.
            let words = crate::emulators::split_options(&setting.command);
            let program = match words.get(1).filter(|_| program == "node") {
                Some(script) => format!("{} (Node.js)", Path::new(script).file_name().map_or_else(|| script.clone(), |n| n.to_string_lossy().into_owned())),
                None => program,
            };
            (!self.lsp.on).then_some(Offer { language, program, install: None, trouble: None })
        } else {
            lsp::install_command(&program).map(|(command, _)| Offer { language, program, install: Some(command), trouble: None })
        };
    }

    /// The bar offering a language server for the file in front, or saying one is being installed.
    pub(super) fn lsp_offer_bar(&mut self, ui: &mut Ui) {
        self.consider_offering_lsp();
        // While one's installed, it's looked for now and then, and started once it's there.
        if let Some((language, program, was_there, when)) = self.lsp.installing.clone() {
            if when.elapsed() >= Duration::from_secs(2) {
                self.lsp.installing = Some((language.clone(), program.clone(), was_there, std::time::Instant::now()));
                if !was_there && lsp::on_path(&program) {
                    self.lsp_start_again(&language);
                    self.script_print(crate::i18n::tf!("{program} is installed, and looks after {language} files now."), true);
                    return;
                }
            }
            let (mut start, mut stop) = (false, false);
            Panel::top("lsp-installing").frame(egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::tf!("Installing {program} in the terminal. When it's finished:"));
                    start = ui.button(crate::i18n::tr("Start it")).clicked();
                    stop = ui.button(crate::i18n::tr("Never mind")).clicked();
                });
            });
            if start {
                self.lsp_start_again(&language);
            } else if stop {
                self.lsp.installing = None;
            }
            return;
        }
        let Some(offer) = self.lsp.offer.clone() else { return };
        let (mut yes, mut later, mut never, mut show) = (false, false, false, false);
        Panel::top("lsp-offer").frame(egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (language, program) = (&offer.language, &offer.program);
                let help = crate::i18n::tr("A language server knows the language: it marks mistakes as you type, finishes words, says what things are, goes to where they're defined, renames them everywhere, and lays out and fixes code.");
                match (&offer.install, &offer.trouble) {
                    (_, Some((stopped, why))) => {
                        let text = match (stopped, why.is_empty()) {
                            (false, false) => crate::i18n::tf!("{program} is installed but didn't start: {why}"),
                            (false, true) => crate::i18n::tf!("{program} is installed but didn't start."),
                            (true, false) => crate::i18n::tf!("{program} is installed but stopped: {why}"),
                            (true, true) => crate::i18n::tf!("{program} is installed but stopped."),
                        };
                        ui.label(RichText::new(text).strong()).on_hover_text(help);
                        yes = ui.button(crate::i18n::tr("Try again")).clicked();
                        show = ui.button(crate::i18n::tr("Show the output")).clicked();
                    }
                    (None, None) => {
                        ui.label(RichText::new(crate::i18n::tf!("{program}, a language server for {language}, is installed. Use it?")).strong()).on_hover_text(help);
                        yes = ui.button(crate::i18n::tr("Use it")).clicked();
                    }
                    (Some(command), None) => {
                        ui.label(RichText::new(crate::i18n::tf!("{language} files can have a language server, {program}, which isn't installed. Install it?")).strong()).on_hover_text(help);
                        yes = ui.button(crate::i18n::tr("Install it in a terminal")).on_hover_text(command.as_str()).clicked();
                    }
                }
                later = ui.button(crate::i18n::tr("Not now")).clicked();
                never = ui.button(crate::i18n::tf!("Never for {}", offer.language)).clicked();
            });
        });
        if show {
            self.show_results = true;
        }
        if yes && offer.trouble.is_some() {
            // Tried again from the start, and offered once more if it fails again.
            self.lsp.failed_why.remove(&offer.language);
            self.lsp.offered.remove(&offer.language);
            self.lsp.offer = None;
            self.lsp.considered = None;
            self.lsp_start_again(&offer.language);
            return;
        }
        if yes || later || never {
            self.lsp.offered.insert(offer.language.clone());
            self.lsp.offer = None;
        }
        if never {
            self.lsp.never.insert(offer.language.clone());
            self.save_settings_if_changed();
        }
        if yes {
            match offer.install {
                None => {
                    self.lsp.on = true;
                    self.lsp.failed.remove(&offer.language);
                    self.save_settings_if_changed();
                }
                Some(command) => {
                    let was_there = lsp::on_path(&offer.program);
                    self.new_terminal(None);
                    if let Some(terminal) = self.terminal.as_mut() {
                        terminal.send(format!("{command}\r").as_bytes());
                    }
                    self.lsp.installing = Some((offer.language, offer.program, was_there, std::time::Instant::now()));
                }
            }
        }
    }

    /// Starts the servers afresh, with language servers on, after one's been installed.
    fn lsp_start_again(&mut self, language: &str) {
        self.lsp.installing = None;
        self.lsp.stop_all();
        self.lsp.failed.remove(language);
        self.lsp.on = true;
        self.save_settings_if_changed();
    }

    /// Keeps the servers up to date with the file in front, and takes in what they say. True while waiting on one.
    pub(super) fn lsp_tick(&mut self) -> bool {
        if !self.lsp.on {
            if !self.lsp.servers.is_empty() {
                self.lsp.stop_all();
                for doc in &mut self.docs {
                    if let Some(intel) = doc.text.intel.as_mut() {
                        intel.lsp = false;
                        intel.diagnostics.clear();
                    }
                }
            }
            return false;
        }
        self.lsp_follow_hint_click();
        if !self.no_file() {
            self.lsp_follow(self.active);
            self.lsp_follow_eslint(self.active);
        }
        // A server that's ended is said so, with why, and not used again this session.
        let mut ended = Vec::new();
        for (index, (_, server)) in self.lsp.servers.iter_mut().enumerate() {
            if !server.dead
                && let Some(why) = server.ended()
            {
                server.dead = true;
                ended.push((index, server.name.clone(), why, server.last_words()));
            }
        }
        for (index, name, why, words) in ended {
            self.lsp.pending.retain(|(s, ..)| *s != index);
            if name == "vscode-eslint-language-server" {
                self.lsp.eslint_opened.retain(|_, (s, ..)| *s != index);
                self.lsp.failed.insert(ESLINT_FAILED.to_string());
                self.lsp.problem_parts.retain(|(_, s), _| *s != index);
                continue;
            }
            let languages: Vec<String> = self.lsp.opened.values().filter(|(s, ..)| *s == index).filter_map(|(_, _, p)| self.docs.iter().find(|d| d.path.as_deref() == Some(p.as_path())).map(|d| d.language_name())).collect();
            for language in &languages {
                self.lsp.failed_why.insert(language.clone(), (true, why.clone()));
            }
            self.lsp.failed.extend(languages);
            self.lsp.considered = None;
            self.script_print(if why.is_empty() { crate::i18n::tf!("The language server {name} has stopped.") } else { crate::i18n::tf!("The language server {name} has stopped: {why}") }, true);
            // All it said on its way out (a crash's stack), for Show the output.
            if words.iter().filter(|l| !l.trim().is_empty()).count() > 1 {
                for line in words {
                    self.script_print(format!("    {line}"), false);
                }
            }
        }
        // Files closed here are closed with their server.
        let gone: Vec<u64> = self.lsp.opened.keys().chain(self.lsp.eslint_opened.keys()).copied().filter(|id| !self.docs.iter().any(|d| d.id == *id)).collect();
        for id in gone {
            if let Some((server, _, path)) = self.lsp.opened.remove(&id)
                && let Some((_, server)) = self.lsp.servers.get_mut(server)
            {
                server.did_close(&path);
            }
            if let Some((server, _, path)) = self.lsp.eslint_opened.remove(&id)
                && let Some((_, server)) = self.lsp.servers.get_mut(server)
            {
                server.did_close(&path);
            }
            self.lsp.problem_parts.retain(|(d, _), _| *d != id);
        }
        self.lsp_take_in();
        !self.lsp.pending.is_empty() || self.lsp.servers.iter().any(|(_, s)| !s.ready() && !s.dead)
    }

    fn lsp_follow(&mut self, index: usize) {
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone().filter(|_| !doc.hex_mode && !doc.text.is_disk_backed() && doc.browser.is_none()) else {
            return;
        };
        let language = doc.language_name();
        // A project can leave a language's server off, whatever the setting says.
        if self.project.as_ref().is_some_and(|p| p.eff().server_off(&language)) {
            return;
        }
        let Some(setting) = self.lsp.server_for(&language) else {
            return;
        };
        if self.lsp.failed.contains(&language) {
            return;
        }
        let root = lsp::root_for(&path);
        let key = format!("{}\u{1}{}", setting.command, root.display());
        let server = match self.lsp.servers.iter().position(|(k, _)| *k == key) {
            Some(i) if self.lsp.servers[i].1.dead => {
                self.lsp.failed.insert(language);
                return;
            }
            Some(i) => i,
            None => match Server::start(&setting.command, &root) {
                Ok(mut server) => {
                    // A Python server is told which environment's Python the file is run with.
                    if language == "Python"
                        && let Some(env) = self.python_env_for(&path)
                    {
                        server.set_settings(crate::py_env::lsp_settings(&env));
                    }
                    self.script_print(crate::i18n::tf!("Started {} for {language}, in {}", setting.command, root.display()), false);
                    self.lsp.servers.push((key, server));
                    self.lsp.servers.len() - 1
                }
                Err(problem) => {
                    self.lsp.failed.insert(language.clone());
                    self.lsp.failed_why.insert(language.clone(), (false, problem.clone()));
                    self.script_print(crate::i18n::tf!("{problem}. It's in Settings, Editing, Language servers."), false);
                    return;
                }
            },
        };
        let doc_id = self.docs[index].id;
        let doc = &mut self.docs[index];
        let intel = doc.text.intel.get_or_insert_with(Box::default);
        intel.lsp = true;
        if !self.lsp.servers[server].1.ready() {
            return;
        }
        let version = doc.text.version();
        match self.lsp.opened.get(&doc_id).cloned() {
            None => {
                let text = whole_text(doc);
                self.lsp.servers[server].1.did_open(&path, &language, version, &text);
                self.lsp.opened.insert(doc_id, (server, version, path.clone()));
            }
            Some((_, sent, _)) if sent != version => {
                // A moment after the last change.
                let now = std::time::Instant::now();
                let since = match self.lsp.changed.get(&doc_id) {
                    Some((v, when)) if *v == version => *when,
                    _ => {
                        self.lsp.changed.insert(doc_id, (version, now));
                        now
                    }
                };
                if now.duration_since(since) >= Duration::from_millis(250) {
                    let text = whole_text(doc);
                    self.lsp.servers[server].1.did_change(&path, version, &text);
                    self.lsp.opened.insert(doc_id, (server, version, path.clone()));
                }
            }
            Some(_) => {}
        }
        // What the editor wants: words to finish one, and what's under the pointer.
        let doc = &mut self.docs[index];
        if let Some((line, col)) = doc.text_state.completion_wanted.take() {
            // The server needs the latest text to answer about it.
            if self.lsp.opened.get(&doc_id).is_some_and(|(_, v, _)| *v != version) {
                let text = whole_text(doc);
                self.lsp.servers[server].1.did_change(&path, version, &text);
                self.lsp.opened.insert(doc_id, (server, version, path.clone()));
            }
            let text = doc.text.line(line).to_string();
            let start = crate::code_intel::prefix_at(&text, col).map_or(col, |(s, _)| s);
            let id = self.lsp.servers[server].1.at("textDocument/completion", &path, line, lsp::to_utf16(&text, col));
            self.lsp.pending.push((server, id, Pending::Completion(doc_id, line, start)));
        }
        // Inside a call's brackets, what it takes, with the parameter being typed picked out.
        let doc = &mut self.docs[index];
        let (line, col) = (doc.text.caret_line, doc.text.caret_col);
        let before: String = doc.text.line(line).chars().take(col).collect();
        let depth = before.matches('(').count() as i64 - before.matches(')').count() as i64;
        let intel = doc.text.intel.get_or_insert_with(Box::default);
        if intel.lsp_signature.as_ref().is_some_and(|(l, ..)| *l != line) || depth <= 0 {
            intel.lsp_signature = None;
        }
        if depth > 0 && self.lsp.servers[server].1.can("signatureHelpProvider") && self.lsp.signature_asked != Some((doc_id, version, line, col)) && self.lsp.opened.get(&doc_id).is_some_and(|(_, v, _)| *v == version) {
            self.lsp.signature_asked = Some((doc_id, version, line, col));
            let id = self.lsp.servers[server].1.at("textDocument/signatureHelp", &path, line, lsp::to_utf16(&before, col));
            self.lsp.pending.push((server, id, Pending::Signature(doc_id, line)));
        }
        // The editor's own wants of the server, in a module of their own: hints, semantic tokens and symbols.
        self.lsp_ask_for_the_view(index, server, &path);
        let doc = &self.docs[index];
        if let Some((line, col)) = doc.text_state.hover_at {
            let text = doc.text.line(line).to_string();
            if let Some((start, _, _)) = crate::code_intel::word_at(&text, col)
                && self.lsp.last_hover != Some((doc_id, line, start))
            {
                self.lsp.last_hover = Some((doc_id, line, start));
                let id = self.lsp.servers[server].1.at("textDocument/hover", &path, line, lsp::to_utf16(&text, col));
                self.lsp.pending.push((server, id, Pending::Hover(doc_id, line, col)));
            }
        }
    }

    /// ESLint's server for the file in front, beside the usual one for its language: started when the project has an
    /// ESLint configuration and the server is installed, and told of the file and its changes. It has its own
    /// problems, which are added to the usual server's, and fixes, which are added to the usual server's.
    fn lsp_follow_eslint(&mut self, index: usize) {
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone().filter(|_| !doc.hex_mode && !doc.text.is_disk_backed() && doc.browser.is_none()) else {
            return;
        };
        let language = doc.language_name();
        if !lsp::eslint_language(&language) || self.lsp.failed.contains(ESLINT_FAILED) || !lsp::eslint_configured(&path) {
            return;
        }
        // A project (or its .vscode, `eslint.enable`) can turn ESLint off.
        if self.project.as_ref().is_some_and(|p| p.eff().eslint == Some(false)) {
            return;
        }
        let root = lsp::root_for(&path);
        let key = format!("{}\u{1}{}", lsp::ESLINT_COMMAND, root.display());
        let server = match self.lsp.servers.iter().position(|(k, _)| *k == key) {
            Some(i) if self.lsp.servers[i].1.dead => return,
            Some(i) => i,
            // Not installed: nothing is said, as the usual server for the language does its work without it.
            None if !lsp::on_path("vscode-eslint-language-server") => return,
            None => match Server::start(lsp::ESLINT_COMMAND, &root) {
                Ok(mut server) => {
                    server.set_settings(lsp::eslint_settings(&root));
                    self.script_print(crate::i18n::tf!("Started {} for {language}, in {}", lsp::ESLINT_COMMAND, root.display()), false);
                    self.lsp.servers.push((key, server));
                    self.lsp.servers.len() - 1
                }
                Err(problem) => {
                    self.lsp.failed.insert(ESLINT_FAILED.to_string());
                    self.script_print(crate::i18n::tf!("{problem}. It's in Settings, Editing, Language servers."), false);
                    return;
                }
            },
        };
        if !self.lsp.servers[server].1.ready() {
            return;
        }
        let doc = &self.docs[index];
        let (doc_id, version) = (doc.id, doc.text.version());
        match self.lsp.eslint_opened.get(&doc_id).cloned() {
            None => {
                let text = whole_text(doc);
                self.lsp.servers[server].1.did_open(&path, &language, version, &text);
                self.lsp.eslint_opened.insert(doc_id, (server, version, path));
            }
            // A moment after the last change, as for the usual server (which has noted when it changed).
            Some((_, sent, _)) if sent != version => {
                let settled = self.lsp.changed.get(&doc_id).is_some_and(|(v, when)| *v == version && when.elapsed() >= Duration::from_millis(250));
                if settled {
                    let text = whole_text(doc);
                    self.lsp.servers[server].1.did_change(&path, version, &text);
                    self.lsp.eslint_opened.insert(doc_id, (server, version, path));
                } else if !self.lsp.changed.get(&doc_id).is_some_and(|(v, _)| *v == version) {
                    self.lsp.changed.insert(doc_id, (version, std::time::Instant::now()));
                }
            }
            Some(_) => {}
        }
    }

    /// What the servers have said: problems for files, and answers to what was asked.
    fn lsp_take_in(&mut self) {
        let mut said: Vec<(usize, Value)> = Vec::new();
        for (index, (_, server)) in self.lsp.servers.iter_mut().enumerate() {
            said.extend(server.poll().into_iter().map(|m| (index, m)));
        }
        for (server, message) in said {
            if message.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics") {
                if let Some((path, problems)) = lsp::diagnostics(&message)
                    && let Some(doc) = self.docs.iter_mut().find(|d| d.path.as_deref().is_some_and(|p| same_path(p, &path)))
                {
                    let raw = message.pointer("/params/diagnostics").and_then(Value::as_array).cloned().unwrap_or_default();
                    let doc_id = doc.id;
                    self.lsp.problem_parts.insert((doc_id, server), (problems, raw));
                    // What every server has said of the file, together, the first server's problems first.
                    let mut parts: Vec<_> = self.lsp.problem_parts.iter().filter(|((d, _), _)| *d == doc_id).collect();
                    parts.sort_by_key(|((_, s), _)| *s);
                    let (lines, raw): (Vec<_>, Vec<_>) = parts.into_iter().map(|(_, (l, r))| (l.clone(), r.clone())).unzip();
                    let doc = self.docs.iter_mut().find(|d| d.id == doc_id).expect("the document was just found");
                    let intel = doc.text.intel.get_or_insert_with(Box::default);
                    intel.lsp = true;
                    intel.diagnostics = lines.concat();
                    intel.lsp_problems = raw.concat();
                }
                continue;
            }
            // The server's hints have changed (it's read the project, say): they're asked for again.
            if matches!(message.get("method").and_then(Value::as_str), Some("workspace/inlayHint/refresh" | "workspace/semanticTokens/refresh")) {
                let tokens = message.get("method").and_then(Value::as_str) == Some("workspace/semanticTokens/refresh");
                for (doc_id, (s, ..)) in &self.lsp.opened {
                    if *s == server
                        && let Some(intel) = self.docs.iter_mut().find(|d| d.id == *doc_id).and_then(|d| d.text.intel.as_mut())
                    {
                        if tokens {
                            // Asked for again in full: the server's idea of what each name is has changed.
                            intel.lsp_tokens = None;
                            intel.lsp_tokens_cover = None;
                        } else {
                            intel.lsp_hints_version = u64::MAX;
                        }
                    }
                }
                if let Some(id) = message.get("id").cloned() {
                    self.lsp.servers[server].1.respond(id, Value::Null);
                }
                continue;
            }
            // An edit the server wants made, as a fix's command asks for: made, and said so.
            if message.get("method").and_then(Value::as_str) == Some("workspace/applyEdit") {
                let changed = message.pointer("/params/edit").map_or(0, |edit| self.lsp_apply_workspace_edit(edit));
                if let Some(id) = message.get("id").cloned() {
                    self.lsp.servers[server].1.respond(id, json!({ "applied": changed > 0 }));
                }
                continue;
            }
            let Some(id) = message.get("id").and_then(Value::as_i64) else {
                continue;
            };
            let Some(at) = self.lsp.pending.iter().position(|(s, i, _)| *s == server && *i == id) else {
                continue;
            };
            let (_, _, pending) = self.lsp.pending.remove(at);
            let result = message.get("result").cloned().unwrap_or(Value::Null);
            match pending {
                Pending::Completion(doc_id, line, start) => {
                    let words = lsp::completion_words(&result);
                    if let Some(intel) = self.docs.iter_mut().find(|d| d.id == doc_id).and_then(|d| d.text.intel.as_mut())
                        && !words.is_empty()
                    {
                        intel.lsp_completion = Some((line, start, words));
                        intel.lsp_fresh = true;
                    }
                }
                Pending::Hover(doc_id, line, col) => {
                    if let Some(intel) = self.docs.iter_mut().find(|d| d.id == doc_id).and_then(|d| d.text.intel.as_mut()) {
                        intel.lsp_hover = lsp::hover_text(&result).map(|text| (line, col, text));
                    }
                }
                Pending::Signature(doc_id, line) => {
                    if let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id)
                        && doc.text.caret_line == line
                        && let Some(intel) = doc.text.intel.as_mut()
                    {
                        intel.lsp_signature = lsp::signature(&result).map(|(words, part)| (line, words, part));
                    }
                }
                Pending::Hints(doc_id, version, first, last) => self.lsp_took_hints(doc_id, version, (first, last), &result),
                Pending::Tokens(doc_id, version, ask) => self.lsp_took_tokens(doc_id, version, ask, server, &result),
                Pending::Symbols(doc_id, version) => {
                    if let Some(doc) = self.docs.iter_mut().find(|d| d.id == doc_id)
                        && doc.text.version() == version
                    {
                        doc.text.intel.get_or_insert_with(Box::default).lsp_scopes = Some((version, crate::sticky::parse_symbols(&result)));
                    }
                }
                Pending::Ignored => {}
            }
        }
    }

    /// Tells a document's server its latest text, if it hasn't been told; its server and path.
    fn lsp_sync(&mut self, index: usize) -> Option<(usize, PathBuf)> {
        let (server, path) = self.lsp_server_for(index)?;
        let doc = &self.docs[index];
        let version = doc.text.version();
        if self.lsp.opened.get(&doc.id).is_some_and(|(_, v, _)| *v != version) {
            let whole = whole_text(doc);
            self.lsp.servers[server].1.did_change(&path, version, &whole);
            self.lsp.opened.insert(doc.id, (server, version, path.clone()));
        }
        Some((server, path))
    }

    /// Makes edits to a document, from the last back so the places before stay where they are; how many were made.
    fn lsp_apply_edits(&mut self, index: usize, mut edits: Vec<Edit>) -> usize {
        edits.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
        let buffer = &mut self.docs[index].text;
        let last = buffer.line_count().saturating_sub(1);
        // A place past the end (as a whole-file edit ends) is the end.
        let place = |buffer: &crate::text_buffer::TextBuffer, line: usize, units: usize| if line > last { (last, buffer.line(last).chars().count()) } else { (line, lsp::from_utf16(&buffer.line(line), units)) };
        let mut changed = 0;
        buffer.begin_undo_group(false);
        for (l1, u1, l2, u2, new_text) in edits {
            let ((l1, c1), (l2, c2)) = (place(buffer, l1, u1), place(buffer, l2, u2));
            buffer.move_caret(l1, c1, false);
            buffer.move_caret(l2, c2, true);
            if buffer.selection_text() == new_text {
                continue;
            }
            buffer.type_text(&new_text);
            changed += 1;
        }
        buffer.end_undo_group();
        changed
    }

    /// Makes a server's edits to files, opening those that aren't; how many were made.
    fn lsp_apply_workspace_edit(&mut self, edit: &Value) -> usize {
        let start = self.active;
        let mut changed = 0;
        for (file, edits) in lsp::workspace_edits(edit) {
            let index = match self.docs.iter().position(|d| d.path.as_deref().is_some_and(|p| same_path(p, &file))) {
                Some(i) => i,
                None if self.open_path(&file) => self.active,
                None => continue,
            };
            changed += self.lsp_apply_edits(index, edits);
        }
        self.active = start.min(self.docs.len().saturating_sub(1));
        changed
    }

    /// Has the server format a document, as it's saved (quietly) or when asked.
    pub(super) fn lsp_format(&mut self, index: usize, quiet: bool) {
        let Some((server, path)) = self.lsp_sync(index) else {
            // No language server: a formatter installed for the language, if there is one.
            if self.external_format(index, quiet) {
                return;
            }
            if !quiet {
                self.message("Format document", crate::i18n::tr("Formatting is done by a language server for the file's language (Settings, Editing, Language servers), or by a formatter such as Prettier, Black or clang-format when one is installed (Format, Formatters).").into());
            }
            return;
        };
        if !self.lsp.servers[server].1.can("documentFormattingProvider") {
            if self.external_format(index, quiet) {
                return;
            }
            if !quiet {
                let name = self.lsp.servers[server].1.name.clone();
                self.message("Format document", crate::i18n::tf!("The language server ({name}) doesn't format files."));
            }
            return;
        }
        let spaces = self.spaces_for_tab_now();
        let options = json!({ "tabSize": crate::text_buffer::tab_size(), "insertSpaces": spaces, "trimTrailingWhitespace": true, "insertFinalNewline": true });
        let server_ref = &mut self.lsp.servers[server].1;
        let id = server_ref.request("textDocument/formatting", json!({ "textDocument": { "uri": lsp::uri(&path) }, "options": options }));
        match server_ref.wait_for(id, Duration::from_secs(if quiet { 2 } else { 5 })) {
            Some(result) => {
                let (line, col) = (self.docs[index].text.caret_line, self.docs[index].text.caret_col);
                self.lsp_apply_edits(index, lsp::text_edits(&result));
                let buffer = &mut self.docs[index].text;
                let line = line.min(buffer.line_count().saturating_sub(1));
                buffer.move_caret(line, col, false);
            }
            None if !quiet => self.message("Format document", crate::i18n::tr("The language server didn't answer in time.").into()),
            None => {}
        }
    }

    /// Asks the server what it can fix or change on the cursor's line, and offers it in a list (Ctrl+.).
    pub(super) fn lsp_quick_fix(&mut self) {
        // The usual server for the file, and ESLint's beside it where it's looking after the file too.
        let usual = self.lsp_sync(self.active);
        let doc_id = self.docs[self.active].id;
        let eslint = self.lsp.eslint_opened.get(&doc_id).cloned();
        if usual.is_none() && eslint.is_none() {
            return self.message("Quick fix", crate::i18n::tr("Fixes come from a language server for the file's language (Settings, Editing, Language servers).").into());
        }
        if let Some((server, version, _)) = &eslint {
            // ESLint is told the latest text before it's asked, as the usual server is.
            let doc = &self.docs[self.active];
            if *version != doc.text.version() {
                let (path, whole, now) = (eslint.as_ref().map(|e| e.2.clone()).unwrap_or_default(), whole_text(doc), doc.text.version());
                self.lsp.servers[*server].1.did_change(&path, now, &whole);
                self.lsp.eslint_opened.insert(doc_id, (*server, now, path));
            }
        }
        let doc = &self.docs[self.active];
        let line = doc.text.caret_line;
        let text = doc.text.line(line).to_string();
        let (from, to) = if doc.text.has_selection() {
            let ((l1, c1), (l2, c2)) = doc.text.selection_char_bounds();
            ((l1, lsp::to_utf16(&doc.text.line(l1), c1)), (l2, lsp::to_utf16(&doc.text.line(l2), c2)))
        } else {
            ((line, 0), (line, lsp::to_utf16(&text, text.chars().count())))
        };
        let mut asked: Vec<(usize, PathBuf, bool)> = Vec::new();
        asked.extend(usual.map(|(s, p)| (s, p, false)));
        asked.extend(eslint.map(|(s, _, p)| (s, p, true)));
        let mut fixes = Vec::new();
        let mut answered = false;
        for (server, path, is_eslint) in asked {
            // Only the problems this server found are given back to it, with the data it put in them.
            let problems: Vec<Value> = self.lsp.problem_parts.get(&(doc_id, server)).map(|(_, raw)| raw.iter().filter(|p| p.pointer("/range/start/line").and_then(Value::as_u64).is_some_and(|l| l as usize <= line) && p.pointer("/range/end/line").and_then(Value::as_u64).is_some_and(|l| l as usize >= line)).cloned().collect()).unwrap_or_default();
            let server_ref = &mut self.lsp.servers[server].1;
            let id = server_ref.request("textDocument/codeAction", json!({ "textDocument": { "uri": lsp::uri(&path) }, "range": { "start": { "line": from.0, "character": from.1 }, "end": { "line": to.0, "character": to.1 } }, "context": { "diagnostics": problems } }));
            let Some(result) = server_ref.wait_for(id, Duration::from_secs(4)) else { continue };
            answered = true;
            // ESLint's "show documentation" asks for a browser; only its fixes, which are edits, are listed.
            fixes.extend(lsp::code_actions(&result).into_iter().filter(|(_, fix)| !is_eslint || fix.get("edit").is_some() || fix.get("data").is_some()).map(|(title, fix)| (server, title, fix)));
        }
        if !answered {
            return self.message("Quick fix", crate::i18n::tr("The language server didn't answer in time.").into());
        }
        if fixes.is_empty() {
            return self.message("Quick fix", crate::i18n::tr("The language server has nothing to offer here.").into());
        }
        self.lsp.fixes = Some((fixes, 0));
    }

    /// Does a fix chosen from the list: its edit, or (asked for when it hasn't one yet) its command.
    fn lsp_do_fix(&mut self, server: usize, fix: Value) {
        let mut fix = fix;
        if fix.get("edit").is_none() && fix.get("command").is_none_or(|c| !c.is_string()) && fix.get("data").is_some() {
            let server_ref = &mut self.lsp.servers[server].1;
            let id = server_ref.request("codeAction/resolve", fix.clone());
            if let Some(resolved) = server_ref.wait_for(id, Duration::from_secs(4)) {
                fix = resolved;
            }
        }
        if let Some(edit) = fix.get("edit") {
            self.lsp_apply_workspace_edit(&edit.clone());
        }
        // A bare command, or a fix's own; what it changes comes back as edits the server asks for.
        let command = match fix.get("command") {
            Some(Value::String(name)) => Some(json!({ "command": name, "arguments": fix.get("arguments").cloned().unwrap_or(json!([])) })),
            Some(command @ Value::Object(_)) => Some(json!({ "command": command.get("command").cloned().unwrap_or(Value::Null), "arguments": command.get("arguments").cloned().unwrap_or(json!([])) })),
            _ => None,
        };
        if let Some(command) = command {
            let id = self.lsp.servers[server].1.request("workspace/executeCommand", command);
            self.lsp.pending.push((server, id, Pending::Ignored));
        }
    }

    /// The list of fixes offered: arrows choose, Enter or a click does one, Escape closes it.
    pub(super) fn quick_fix_window(&mut self, ctx: &Context) {
        let Some((fixes, mut chosen)) = self.lsp.fixes.take() else { return };
        let (mut close, mut take) = (false, None);
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                chosen = (chosen + 1).min(fixes.len() - 1);
            }
            if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                chosen = chosen.saturating_sub(1);
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                close = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                take = Some(chosen);
            }
        });
        crate::fit::Dialog::new(crate::i18n::tr("Quick fix")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]).show(ctx, |ui| {
            ui.set_min_width(360.0);
            for (n, (_, title, _)) in fixes.iter().enumerate() {
                if ui.selectable_label(n == chosen, title.as_str()).clicked() {
                    take = Some(n);
                }
            }
        });
        if let Some(n) = take {
            self.lsp_do_fix(fixes[n].0, fixes[n].2.clone());
            self.pending_focus = true;
        } else if close {
            self.pending_focus = true;
        } else {
            self.lsp.fixes = Some((fixes, chosen));
        }
    }

    /// Sends a request to a server and waits for its answer, up to a few seconds.
    pub(super) fn lsp_request_wait(&mut self, server: usize, method: &str, params: Value) -> Option<Value> {
        let server_ref = &mut self.lsp.servers.get_mut(server)?.1;
        let id = server_ref.request(method, params);
        server_ref.wait_for(id, Duration::from_secs(3))
    }

    /// Asks the server about the word at the cursor, waiting for its answer a few seconds.
    pub(super) fn lsp_ask_here(&mut self, method: &str, what: &str) -> Option<(Value, PathBuf)> {
        match self.lsp_try_here(method) {
            Ok(answer) => Some(answer),
            Err(why) => {
                self.message(what, why);
                None
            }
        }
    }

    /// The same, saying why there's no answer instead of showing it, for a caller that can try another way first.
    pub(super) fn lsp_try_here(&mut self, method: &str) -> Result<(Value, PathBuf), String> {
        let Some((server, path)) = self.lsp_sync(self.active) else {
            return Err(crate::i18n::tr("This works in assembler source, and with a language server for the file's language (Settings, Editing, Language servers).").into());
        };
        let doc = &self.docs[self.active];
        let (line, col) = (doc.text.caret_line, doc.text.caret_col);
        let text = doc.text.line(line).to_string();
        let server_ref = &mut self.lsp.servers[server].1;
        let id = server_ref.at(method, &path, line, lsp::to_utf16(&text, col));
        match server_ref.wait_for(id, Duration::from_secs(4)) {
            Some(result) => Ok((result, path)),
            None => {
                let name = self.lsp.servers[server].1.name.clone();
                Err(crate::i18n::tf!("The language server ({name}) didn't answer in time. It may still be reading the project; try again in a moment."))
            }
        }
    }

    /// The text of a line of a file, from its tab if it's open, else from the disk.
    fn line_of_path(&self, path: &Path, line: usize) -> String {
        if let Some(doc) = self.docs.iter().find(|d| d.path.as_deref().is_some_and(|p| same_path(p, path))) {
            return if line < doc.text.line_count() { doc.text.line(line).to_string() } else { String::new() };
        }
        std::fs::read_to_string(path).ok().and_then(|t| t.lines().nth(line).map(str::to_string)).unwrap_or_default()
    }

    pub(super) fn lsp_go_to_definition(&mut self) {
        // The server's answer first; when it has none (still reading a large project, or a method it can't place),
        // the functions and classes of that name in the file and the folder.
        let asked = self.lsp_try_here("textDocument/definition");
        let place = asked.as_ref().ok().and_then(|(result, _)| lsp::locations(result).into_iter().next());
        let Some(place) = place else {
            if let Some((name, file, line)) = self.definition_by_name() {
                return self.go_to_name(&name, &file, line);
            }
            let why = asked.err().unwrap_or_else(|| crate::i18n::tr("The language server doesn't know where that's defined.").into());
            return self.message("Go to definition", why);
        };
        let col = lsp::from_utf16(&self.line_of_path(&place.path, place.line), place.units);
        self.go_to_place(&place.path.display().to_string(), place.line + 1);
        let doc = &mut self.docs[self.active];
        if !doc.hex_mode {
            doc.text.move_caret(place.line, col, false);
            doc.text.reveal = true;
        }
    }

    pub(super) fn lsp_find_uses(&mut self) {
        let Some((result, _)) = self.lsp_ask_here("textDocument/references", "Find all uses") else {
            return;
        };
        let places = lsp::locations(&result);
        let doc = &self.docs[self.active];
        let word = crate::code_intel::word_at(&doc.text.line(doc.text.caret_line), doc.text.caret_col).map(|w| w.2).unwrap_or_default();
        self.script_print(if places.len() == 1 { crate::i18n::tf!("{word}: {} place", places.len()) } else { crate::i18n::tf!("{word}: {} places", places.len()) }, true);
        for place in places {
            let text = self.line_of_path(&place.path, place.line);
            self.script_print(crate::i18n::tf!("{}({}): {}", place.path.display(), place.line + 1, text.trim()), false);
        }
    }

    /// Renames what's at the cursor, as the server works out, in every file it names.
    pub(super) fn lsp_rename(&mut self, new_name: &str) {
        let Some((server, path)) = self.lsp_server_for(self.active) else {
            return;
        };
        let doc = &self.docs[self.active];
        let (line, col) = (doc.text.caret_line, doc.text.caret_col);
        let text = doc.text.line(line).to_string();
        let server_ref = &mut self.lsp.servers[server].1;
        let id = server_ref.rename(&path, line, lsp::to_utf16(&text, col), new_name);
        let Some(result) = server_ref.wait_for(id, Duration::from_secs(5)) else {
            return self.message("Rename", crate::i18n::tr("The language server didn't answer in time.").into());
        };
        let changed = self.lsp_apply_workspace_edit(&result);
        self.script_print(if changed == 1 { crate::i18n::tf!("Renamed to {new_name} in {changed} place.") } else { crate::i18n::tf!("Renamed to {new_name} in {changed} places.") }, true);
    }

    /// The box saying which command serves which language.
    pub(super) fn language_servers_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::LanguageServers(list) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut keep = false;
        crate::fit::Dialog::new(crate::i18n::tr("Language servers")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(crate::i18n::tr("Each language, as the highlighter names it (Format, Colour as), and the command that starts its server. A server is started for a file in that language, in its project's folder."));
            ui.add_space(6.0);
            let mut gone = None;
            egui::Grid::new("lsp-servers").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
                for (index, setting) in list.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut setting.language).desired_width(160.0));
                    ui.add(egui::TextEdit::singleline(&mut setting.command).desired_width(260.0));
                    let program = crate::emulators::split_options(&setting.command).into_iter().next().unwrap_or_default();
                    let found = lsp::on_path(&program);
                    ui.label(RichText::new(if found { crate::i18n::tr("installed") } else { crate::i18n::tr("not found") }).size(11.5).color(if found { theme::text_dim() } else { theme::text_faint() }));
                    if crate::access::called(ui.small_button(crate::i18n::tr("\u{D7}")), "Remove this language server").clicked() {
                        gone = Some(index);
                    }
                    ui.end_row();
                }
            });
            if let Some(index) = gone {
                list.remove(index);
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Add")).clicked() {
                    list.push(ServerSetting { language: String::new(), command: String::new() });
                }
                if ui.button(crate::i18n::tr("Put back the usual list")).clicked() {
                    *list = lsp::usual_servers();
                }
            });
            ui.add_space(4.0);
            ui.checkbox(&mut self.lsp.format_on_save, crate::i18n::tr("Format files as they're saved, where the server can"));
            ui.checkbox(&mut self.lsp.hints, crate::i18n::tr("Show the types and parameters' names a server gives, at the ends of lines"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                keep = ui.button(crate::i18n::tr("OK")).clicked();
                close |= ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if keep {
            if let Dialog::LanguageServers(list) = std::mem::replace(&mut self.dialog, Dialog::None) {
                self.lsp.settings = list.into_iter().filter(|s| !s.language.trim().is_empty() && !s.command.trim().is_empty()).collect();
                // Servers start again as they're now set up.
                self.lsp.stop_all();
                self.lsp.failed.clear();
            }
        } else if close {
            self.dialog = Dialog::None;
        }
        true
    }

    /// Whether the document in front is looked after by a language server.
    pub(super) fn has_lsp(&self) -> bool {
        !self.no_file() && self.lsp_server_for(self.active).is_some()
    }
}

// What the text view wants of a server: hints, semantic tokens and symbols for the lines on screen.
#[path = "lsp_view_host.rs"]
mod view_host;

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    /// A file looked after by a stand-in server: its problems are marked, words come to finish one being typed,
    /// hover says what's there, and F12, Shift+F12 and renaming go through the server.
    #[test]
    fn a_language_server_looks_after_a_file() {
        crate::highlight::load_now();
        let (mut app, _ctx) = app_with("");
        let folder = std::env::temp_dir().join(format!("limoniter-lsp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("lib.rs");
        std::fs::write(&file, "fn count_up(n: u32) -> u32 { n }\nlet x = oops;\nlet y = count_up(1);\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        assert_eq!(app.doc().language_name(), "Rust");
        // The stand-in, as the server for Rust in this folder.
        app.lsp.on = true;
        let key = format!("rust-analyzer\u{1}{}", lsp::root_for(&file).display());
        app.lsp.servers.push((key, crate::lsp::tests::fake_server(&folder)));
        let settle = |app: &mut Limoniter| {
            for _ in 0..60 {
                app.lsp_tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        settle(&mut app);
        assert_eq!(app.doc().text.intel.as_ref().map(|i| i.diagnostics.clone()), Some(vec![(1, "oops isn't allowed (fake)".to_string())]), "its problems are marked");
        // Typing a word asks for words to finish it.
        app.doc().text.move_caret(2, 0, false);
        app.doc().text_state.completion_wanted = Some((2, 10));
        settle(&mut app);
        let offered = app.doc().text.intel.as_ref().and_then(|i| i.lsp_completion.clone());
        assert_eq!(offered.map(|(l, start, words)| (l, start, words.len())), Some((2, 8, 2)), "words for the word starting at column 8");
        // Hover.
        app.doc().text_state.hover_at = Some((2, 10));
        app.lsp_tick();
        settle(&mut app);
        let intel = app.doc().text.intel.clone().unwrap();
        assert_eq!(intel.describe(2, "let y = count_up(1);", 10).as_deref(), Some("fn count_up(n: u32) -> u32"));
        // F12: the definition, as the stand-in says, on the first line.
        app.doc().text.move_caret(2, 10, false);
        app.go_to_definition();
        assert_eq!((app.doc().text.caret_line, app.doc().text.caret_col), (0, 3));
        app.doc().text.move_caret(2, 10, false);
        app.find_uses();
        assert!(app.script_output.iter().any(|l| l == "count_up: 2 places"), "{:?}", app.script_output);
        app.doc().text.move_caret(2, 10, false);
        app.lsp_rename("count_more");
        assert_eq!(&*app.doc().text.line(0), "fn count_more(n: u32) -> u32 { n }");
        assert_eq!(&*app.doc().text.line(2), "let y = count_more(1);");
        // Inline hints come for the file once the server has its text.
        settle(&mut app);
        let hints = app.doc().text.intel.as_ref().map(|i| i.lsp_hints.clone()).unwrap_or_default();
        assert_eq!(hints.iter().map(|h| (h.line, h.col, h.label.as_str(), h.tooltip.as_deref())).collect::<Vec<_>>(), [(2, 5, ": u32", Some("an unsigned number"))]);
        // Inside a call's brackets, its signature, with the parameter picked out.
        app.doc().text.move_caret(2, 19, false);
        settle(&mut app);
        let signature = app.doc().text.intel.as_ref().and_then(|i| i.lsp_signature.clone());
        assert_eq!(signature, Some((2, "fn count_up(n: u32) -> u32".to_string(), Some((12, 18)))));
        // Out of them, it goes.
        app.doc().text.move_caret(2, 21, false);
        settle(&mut app);
        assert!(app.doc().text.intel.as_ref().is_some_and(|i| i.lsp_signature.is_none()));
        // Format document.
        app.doc().text.move_caret(1, 0, false);
        app.doc().text.type_text("let  z = 1;\n");
        app.lsp_format(app.active, false);
        assert_eq!(&*app.doc().text.line(1), "let z = 1;");
        // Quick fixes: one an edit, made at once; one a command, whose edit the server asks for.
        app.doc().text.move_caret(2, 9, false);
        app.lsp_quick_fix();
        let titles: Vec<String> = app.lsp.fixes.as_ref().map(|(f, _)| f.iter().map(|(_, t, _)| t.clone()).collect()).unwrap_or_default();
        assert_eq!(titles, ["Change oops to 0", "Add a comment"]);
        let (fixes, _) = app.lsp.fixes.take().unwrap();
        let server = fixes[0].0;
        app.lsp_do_fix(server, fixes[0].2.clone());
        assert_eq!(&*app.doc().text.line(2), "let x = 0;");
        app.lsp_do_fix(server, fixes[1].2.clone());
        settle(&mut app);
        assert_eq!(&*app.doc().text.line(0), "// counts");
        app.lsp.stop_all();
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A server's names are coloured by their kinds, its symbols make the scopes pinned at the top, and after an edit
    /// the hints and colours are for the lines as they are now.
    #[test]
    fn a_server_colours_names_pins_scopes_and_keeps_up_with_edits() {
        crate::highlight::load_now();
        let (mut app, _ctx) = app_with("");
        let folder = std::env::temp_dir().join(format!("limoniter-lsp-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("lib.rs");
        std::fs::write(&file, "fn count_up(n: u32) -> u32 { n }\nlet x = 1;\nlet y = count_up(1);\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        app.lsp.on = true;
        let key = format!("rust-analyzer\u{1}{}", lsp::root_for(&file).display());
        app.lsp.servers.push((key, crate::lsp::tests::fake_server(&folder)));
        let settle = |app: &mut Limoniter| {
            for _ in 0..80 {
                app.lsp_tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        settle(&mut app);
        let tokens_on = |app: &mut Limoniter, line: usize| -> Vec<(usize, usize, u32, u32)> {
            let tokens = app.doc().text.intel.as_ref().and_then(|i| i.lsp_tokens.clone()).expect("tokens came");
            tokens.lines.iter().find(|l| l.line == line).map(|l| l.tokens.iter().map(|t| (t.start, t.len, t.kind, t.mods)).collect()).unwrap_or_default()
        };
        // The stand-in calls `count_up` a function (kind 1) and `u32` a deprecated type (kind 0, modifier 1).
        assert_eq!(tokens_on(&mut app, 0), [(3, 8, 1, 0), (15, 3, 0, 1), (23, 3, 0, 1)]);
        assert_eq!(tokens_on(&mut app, 2), [(8, 8, 1, 0)]);
        // A deprecated name is struck through, whatever colour the scheme has.
        let text = app.doc().text.line(0).to_string();
        let spans = crate::semantic::spans_on_line(app.doc().text.intel.as_ref().unwrap().lsp_tokens.as_ref().unwrap(), 0, &text);
        assert!(spans.iter().any(|s| s.strike && (s.from, s.to) == (15, 18)), "{spans:?}");
        // The symbols: the function on the first line is a scope.
        let scopes = app.doc().text.intel.as_ref().and_then(|i| i.lsp_scopes.clone());
        assert_eq!(scopes.map(|(_, s)| s), Some(vec![crate::sticky::Scope { header: 0, end: 1 }]));
        // Typing before the call: the line's old tokens go at once, and new ones come with the new places.
        app.doc().text.move_caret(2, 0, false);
        app.doc().text.type_text("ab");
        {
            let doc = app.doc();
            let tokens = doc.text.intel.as_ref().and_then(|i| i.lsp_tokens.as_ref()).unwrap();
            assert!(crate::semantic::spans_on_line(tokens, 2, &doc.text.line(2)).is_empty(), "the edited line isn't coloured by what it was");
        }
        settle(&mut app);
        assert_eq!(tokens_on(&mut app, 2), [(10, 8, 1, 0)]);
        let doc = app.doc();
        let hash = crate::inlay::line_hash(&doc.text.line(2));
        let hints = &doc.text.intel.as_ref().unwrap().lsp_hints;
        assert_eq!(hints.len(), 1);
        assert_eq!((hints[0].line, hints[0].hash), (2, hash), "the hint is placed against the line as it is");
        app.lsp.stop_all();
        let _ = std::fs::remove_dir_all(folder);
    }

    /// For pictures, `ide_demo` gives the file in front hints and colours, and they stay through the frames drawn.
    #[test]
    fn the_demo_hints_stay_while_frames_are_drawn() {
        crate::highlight::load_now();
        let (mut app, ctx) = app_with("");
        let file = std::env::temp_dir().join(format!("limoniter-ide-demo-{}.rs", std::process::id()));
        std::fs::write(&file, "fn main() {\n    let first = 1;\n    let list = make_list(3);\n}\n").unwrap();
        assert!(app.open_path(&file));
        app.ide_demo();
        for _ in 0..20 {
            super::super::tests::draw(&mut app, &ctx, Vec::new());
        }
        let intel = app.doc().text.intel.clone().expect("what's known about the code is kept");
        assert_eq!(intel.lsp_hints.len(), 3, "a type for each let and the parameter's name: {:?}", intel.lsp_hints);
        assert!(intel.lsp_tokens.is_some());
        let _ = std::fs::remove_file(file);
    }

    /// With LIMONITER_PYLSP naming a real Python language server: a Python file's mistake is marked, and F12 goes
    /// to a function's definition.
    #[test]
    #[ignore]
    fn a_real_python_server_looks_after_a_file() {
        let Ok(command) = std::env::var("LIMONITER_PYLSP") else {
            return;
        };
        crate::highlight::load_now();
        let (mut app, _ctx) = app_with("");
        let folder = std::env::temp_dir().join(format!("limoniter-pylsp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("tool.py");
        std::fs::write(&file, "def double(n):\n    return n * 2\n\nprint(double(4))\nprint(undefined_name)\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        app.lsp.on = true;
        app.lsp.settings = vec![ServerSetting { language: "Python".into(), command }];
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(30) && app.doc().text.intel.as_ref().is_none_or(|i| i.diagnostics.is_empty()) {
            app.lsp_tick();
            std::thread::sleep(Duration::from_millis(50));
        }
        let problems = app.doc().text.intel.as_ref().map(|i| i.diagnostics.clone()).unwrap_or_default();
        assert!(problems.iter().any(|(line, words)| *line == 4 && words.contains("undefined_name")), "{problems:?}");
        app.doc().text.move_caret(3, 8, false);
        app.go_to_definition();
        assert_eq!(app.doc().text.caret_line, 0, "to def double");
        // Inside double's brackets, its signature.
        app.doc().text.move_caret(3, 13, false);
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(20) && app.doc().text.intel.as_ref().is_none_or(|i| i.lsp_signature.is_none()) {
            app.lsp_tick();
            std::thread::sleep(Duration::from_millis(50));
        }
        let signature = app.doc().text.intel.as_ref().and_then(|i| i.lsp_signature.clone());
        assert!(signature.as_ref().is_some_and(|(line, words, part)| *line == 3 && words.contains("double(n)") && part.is_some()), "{signature:?}");
        app.lsp.stop_all();
        let _ = std::fs::remove_dir_all(folder);
    }

    /// ESLint's server runs beside the usual one for a JavaScript file in a project with an ESLint configuration:
    /// both servers' problems are marked together, and the quick fixes come from both.
    #[test]
    fn eslint_runs_beside_the_usual_server_and_both_are_heard() {
        crate::highlight::load_now();
        let (mut app, _ctx) = app_with("");
        let folder = std::env::temp_dir().join(format!("limoniter-lsp-eslint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("package.json"), "{}").unwrap();
        let file = folder.join("app.js");
        std::fs::write(&file, "let a = 1;\nlet x = oops;\nlet y = 2;\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        assert_eq!(app.doc().language_name(), "JavaScript");
        assert!(!lsp::eslint_configured(&file), "no ESLint configuration yet");
        std::fs::write(folder.join("eslint.config.js"), "export default [];\n").unwrap();
        assert!(lsp::eslint_configured(&file));
        app.lsp.on = true;
        let root = lsp::root_for(&file);
        let usual = app.lsp.server_for("JavaScript").unwrap().command;
        app.lsp.servers.push((format!("{usual}\u{1}{}", root.display()), crate::lsp::tests::fake_server(&folder)));
        let mut eslint = crate::lsp::tests::fake_server(&folder);
        eslint.name = "vscode-eslint-language-server".into();
        app.lsp.servers.push((format!("{}\u{1}{}", lsp::ESLINT_COMMAND, root.display()), eslint));
        let settle = |app: &mut Limoniter| {
            for _ in 0..60 {
                app.lsp_tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        settle(&mut app);
        // Each said the same line was wrong: both are kept, neither wiping out the other.
        let problems = app.doc().text.intel.as_ref().map(|i| i.diagnostics.clone()).unwrap_or_default();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().all(|(line, _)| *line == 1));
        assert_eq!(app.doc().text.intel.as_ref().map(|i| i.lsp_problems.len()), Some(2));
        // Fixing the line (typing over it) is heard from both again, still two.
        app.doc().text.move_caret(1, 0, false);
        app.doc().text.type_text("// ");
        settle(&mut app);
        assert_eq!(app.doc().text.intel.as_ref().map(|i| i.diagnostics.len()), Some(2), "told of the change, they say so again");
        // Quick fix: the usual server's two, and ESLint's that are edits (its command-only one is left out).
        app.doc().text.move_caret(1, 9, false);
        app.lsp_quick_fix();
        let titles: Vec<String> = app.lsp.fixes.as_ref().map(|(f, _)| f.iter().map(|(_, t, _)| t.clone()).collect()).unwrap_or_default();
        assert_eq!(titles, ["Change oops to 0", "Add a comment", "Change oops to 0"]);
        let servers: Vec<usize> = app.lsp.fixes.as_ref().map(|(f, _)| f.iter().map(|(s, ..)| *s).collect()).unwrap_or_default();
        assert_eq!(servers, [0, 0, 1], "each fix knows its server");
        // A TypeScript file is looked after too, and a Rust one isn't.
        assert!(lsp::eslint_language("TypeScriptReact") && lsp::eslint_language("JavaScript (Babel)") && !lsp::eslint_language("Rust"));
        // Closing the file closes it with both.
        app.lsp.stop_all();
        let _ = std::fs::remove_dir_all(folder);
    }

    /// What ESLint's server asks for is answered with the settings it expects.
    #[test]
    fn eslint_is_given_the_settings_it_asks_for() {
        let settings = lsp::eslint_settings(Path::new("/work/shop"));
        for (section, expected) in [("validate", json!("on")), ("run", json!("onType")), ("workingDirectory", json!({ "mode": "location" }))] {
            assert_eq!(settings["eslint"][section], expected, "{section}");
        }
        assert_eq!(settings["eslint"]["workspaceFolder"]["name"], "shop");
        assert_eq!(settings["eslint"]["codeActionOnSave"]["mode"], "all");
        assert_eq!(lsp::language_id("JavaScript (Babel)"), "javascriptreact");
    }

    /// A configuration is found in the file's folder or any above it within the project, or in package.json.
    #[test]
    fn an_eslint_configuration_is_found_above_the_file_within_the_project() {
        let folder = std::env::temp_dir().join(format!("limoniter-eslint-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("src/deep")).unwrap();
        std::fs::write(folder.join("package.json"), "{\"name\": \"x\"}").unwrap();
        let file = folder.join("src/deep/a.ts");
        assert!(!lsp::eslint_configured(&file));
        std::fs::write(folder.join(".eslintrc.json"), "{}").unwrap();
        assert!(lsp::eslint_configured(&file));
        std::fs::remove_file(folder.join(".eslintrc.json")).unwrap();
        std::fs::write(folder.join("package.json"), "{\"eslintConfig\": {}}").unwrap();
        assert!(lsp::eslint_configured(&file), "package.json's own");
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A server whose program ends at once is said to have stopped, with what it said, and isn't waited for.
    #[cfg(unix)]
    #[test]
    fn a_server_that_ends_says_why() {
        crate::highlight::load_now();
        let (mut app, _ctx) = app_with("");
        let folder = std::env::temp_dir().join(format!("limoniter-lsp-dies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("tool.py");
        std::fs::write(&file, "print(1)\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        app.lsp.on = true;
        app.lsp.settings = vec![ServerSetting { language: "Python".into(), command: "sh -c \"echo 'not installed for this toolchain' >&2; exit 1\"".into() }];
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(5) && !app.script_output.iter().any(|l| l.contains("has stopped")) {
            app.lsp_tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(app.script_output.iter().any(|l| l == "The language server sh has stopped: not installed for this toolchain"), "{:?}", app.script_output);
        assert!(!app.lsp_tick(), "nothing is waited for");
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A Python file, with pylsp installed and servers off, has it offered; Never for Python is kept. One that
    /// didn't start is offered to be installed.
    #[test]
    fn a_language_server_is_offered() {
        if !lsp::on_path("pylsp") {
            return;
        }
        crate::highlight::load_now();
        let (mut app, ctx) = app_with("");
        let file = std::env::temp_dir().join(format!("limoniter-offer-{}.py", std::process::id()));
        std::fs::write(&file, "print(1)\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        app.lsp.on = false;
        ctx.run_ui(Default::default(), |ui| app.lsp_offer_bar(ui)).textures_delta.clear();
        assert_eq!(app.lsp.offer, Some(Offer { language: "Python".into(), program: "pylsp".into(), install: None, trouble: None }));
        app.lsp.never.insert("Python".into());
        assert!(LspState::from_settings(&app.lsp.to_settings()).never.contains("Python"));
        // Once it's failed to start: offered to install, unless never.
        app.lsp.never.clear();
        app.lsp.failed.insert("Python".into());
        app.lsp.considered = None;
        ctx.run_ui(Default::default(), |ui| app.lsp_offer_bar(ui)).textures_delta.clear();
        assert!(app.lsp.offer.as_ref().is_some_and(|o| o.trouble.is_some()), "{:?}", app.lsp.offer);
        let _ = std::fs::remove_file(file);
    }

    /// The bar's three cases for a Python file: the server isn't installed, it's installed and servers are off, and
    /// it's installed but failed (with what it said). Each says its own thing, with its own buttons.
    #[test]
    fn the_offer_bar_says_what_happened() {
        crate::highlight::load_now();
        let (mut app, ctx) = app_with("");
        let file = std::env::temp_dir().join(format!("limoniter-offer-three-{}.py", std::process::id()));
        std::fs::write(&file, "print(1)\n").unwrap();
        assert!(app.open_path(&file));
        app.doc().update_syntax();
        app.lsp.on = false;
        let here = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        // Not installed (where pylsp really isn't, and there's a Python to install it with).
        if !lsp::on_path("pylsp") && lsp::install_command("pylsp").is_some() {
            app.lsp.settings = vec![ServerSetting { language: "Python".into(), command: "pylsp".into() }];
            app.lsp.considered = None;
            ctx.run_ui(Default::default(), |ui| app.lsp_offer_bar(ui)).textures_delta.clear();
            let offer = app.lsp.offer.clone().expect("offered to install");
            assert!(offer.install.is_some() && offer.trouble.is_none());
        }
        // Installed, and off.
        app.lsp.settings = vec![ServerSetting { language: "Python".into(), command: here.clone() }];
        app.lsp.considered = None;
        ctx.run_ui(Default::default(), |ui| app.lsp_offer_bar(ui)).textures_delta.clear();
        let offer = app.lsp.offer.clone().expect("offered to use");
        assert!(offer.install.is_none() && offer.trouble.is_none());
        // Installed, and failed: it says why, and Try again starts it afresh.
        app.lsp.failed.insert("Python".into());
        app.lsp.failed_why.insert("Python".into(), (false, "no module named pylsp".into()));
        app.lsp.considered = None;
        ctx.run_ui(Default::default(), |ui| app.lsp_offer_bar(ui)).textures_delta.clear();
        let offer = app.lsp.offer.clone().expect("offered to try again");
        assert_eq!(offer.trouble, Some((false, "no module named pylsp".to_string())));
        assert!(offer.install.is_none());
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn the_settings_are_kept() {
        let state = LspState::from_settings("lsp_on=true\n");
        assert!(state.on);
        assert_eq!(state.settings, lsp::usual_servers());
        assert_eq!(state.to_settings(), "lsp_on=true\n");
        assert!(state.hints && !state.format_on_save);
        let both = LspState::from_settings("lsp_on=true\nlsp_format_on_save=true\nlsp_hints=false\n");
        assert!(both.format_on_save && !both.hints);
        assert_eq!(LspState::from_settings(&both.to_settings()).to_settings(), both.to_settings());
        let mut changed = state;
        changed.settings.push(ServerSetting { language: "Zig".into(), command: "zls".into() });
        let back = LspState::from_settings(&changed.to_settings());
        assert_eq!(back.settings.last().map(|s| s.command.as_str()), Some("zls"));
        assert!(!LspState::from_settings("").on, "off to begin with");
    }
}
