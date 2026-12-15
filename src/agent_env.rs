//! Environment variables for the AI agents: names and values (a token, a password) given to Claude Code or Codex
//! when a session starts. There is a list for each account of each tool (the usual account too) and one for each
//! project; the project's wins for a name both have.
//!
//! They are kept in a file of their own beside the settings (`agent-env.txt`), so an older Limoniter that rewrites
//! the settings leaves it be. Only the person can read it where the system lets a file be so (mode 0600 on Unix; on
//! Windows the settings folder is theirs already). A project's list is keyed there by the project's folder and is
//! never written into the project's own files, which go into Git. Nothing here prints a value: `Debug` hides them.

use crate::agent_session::Tool;
use eframe::egui::{self, RichText, Ui};
use std::path::{Path, PathBuf};

/// One variable. A secret one is drawn as dots until its eye is pressed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Var {
    pub name: String,
    pub value: String,
    pub secret: bool,
    /// Whether the person has ticked or unticked Secret themselves, which stops the name changing it.
    pub touched: bool,
}

// A value is never to reach a log or a message by way of `{:?}`.
impl std::fmt::Debug for Var {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Var({}, hidden)", self.name)
    }
}

impl Var {
    pub fn new(name: &str, value: &str) -> Self {
        Var { name: name.to_string(), value: value.to_string(), secret: default_secret(name), touched: false }
    }
}

/// Whether a name holds something that should be hidden unless said otherwise.
pub fn default_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["TOKEN", "KEY", "SECRET", "PASSWORD"].iter().any(|word| name.contains(word))
}

/// Whether a name can be an environment variable's: letters, digits and `_`, not starting with a digit.
pub fn good_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The whole of what is kept: each account's list and each project's.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Store {
    /// The tool, the account (empty for the usual one) and the variables.
    accounts: Vec<(Tool, String, Vec<Var>)>,
    /// The project's folder and the variables.
    projects: Vec<(String, Vec<Var>)>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Store({} accounts, {} projects, values hidden)", self.accounts.len(), self.projects.len())
    }
}

fn kind(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "claude",
        Tool::Codex => "codex",
    }
}

/// A field with what would break the line format written out: `\` `\t` newline and carriage return.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Variables without a name are what a half-made row leaves behind; a name used twice keeps its last value.
fn tidy(vars: &[Var]) -> Vec<Var> {
    let mut out: Vec<Var> = Vec::new();
    for var in vars {
        let name = var.name.trim();
        if !good_name(name) {
            continue;
        }
        let var = Var { name: name.to_string(), touched: true, ..var.clone() };
        match out.iter_mut().find(|v| v.name == name) {
            Some(old) => *old = var,
            None => out.push(var),
        }
    }
    out
}

impl Store {
    pub fn account(&self, tool: Tool, profile: &str) -> &[Var] {
        self.accounts.iter().find(|(t, p, _)| *t == tool && p == profile).map_or(&[], |(_, _, vars)| vars)
    }

    pub fn project(&self, folder: &str) -> &[Var] {
        self.projects.iter().find(|(f, _)| f == folder).map_or(&[], |(_, vars)| vars)
    }

    pub fn set_account(&mut self, tool: Tool, profile: &str, vars: &[Var]) {
        self.accounts.retain(|(t, p, _)| !(*t == tool && p == profile));
        let vars = tidy(vars);
        if !vars.is_empty() {
            self.accounts.push((tool, profile.to_string(), vars));
        }
    }

    pub fn set_project(&mut self, folder: &str, vars: &[Var]) {
        self.projects.retain(|(f, _)| f != folder);
        let vars = tidy(vars);
        if !vars.is_empty() {
            self.projects.push((folder.to_string(), vars));
        }
    }

    /// What a session is started with: the account's variables, with the project's over them for a name both have.
    pub fn merged(&self, tool: Tool, profile: &str, folder: Option<&str>) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self.account(tool, profile).iter().map(|v| (v.name.clone(), v.value.clone())).collect();
        for var in folder.map(|f| self.project(f)).unwrap_or_default() {
            match out.iter_mut().find(|(name, _)| *name == var.name) {
                Some(old) => old.1 = var.value.clone(),
                None => out.push((var.name.clone(), var.value.clone())),
            }
        }
        out
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        let row = |text: &mut String, scope: String, var: &Var| {
            text.push_str(&format!("{scope}\t{}\t{}\t{}\n", escape(&var.name), if var.secret { "secret" } else { "plain" }, escape(&var.value)));
        };
        for (tool, profile, vars) in &self.accounts {
            for var in vars {
                row(&mut text, format!("account\t{}\t{}", kind(*tool), escape(profile)), var);
            }
        }
        for (folder, vars) in &self.projects {
            for var in vars {
                row(&mut text, format!("project\t{}", escape(folder)), var);
            }
        }
        text
    }

    pub fn from_text(text: &str) -> Self {
        let mut store = Store::default();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let (scope, rest): (Option<(Option<Tool>, String)>, &[&str]) = match fields.as_slice() {
                ["account", tool, profile, rest @ ..] => match *tool {
                    "claude" => (Some((Some(Tool::Claude), unescape(profile))), rest),
                    "codex" => (Some((Some(Tool::Codex), unescape(profile))), rest),
                    _ => (None, &[]),
                },
                ["project", folder, rest @ ..] => (Some((None, unescape(folder))), rest),
                _ => (None, &[]),
            };
            let (Some((tool, key)), [name, how, value]) = (scope, rest) else { continue };
            let name = unescape(name);
            if !good_name(&name) {
                continue;
            }
            let var = Var { name, value: unescape(value), secret: *how == "secret", touched: true };
            let list = match tool {
                Some(tool) => match store.accounts.iter().position(|(t, p, _)| *t == tool && *p == key) {
                    Some(at) => &mut store.accounts[at].2,
                    None => {
                        store.accounts.push((tool, key, Vec::new()));
                        &mut store.accounts.last_mut().expect("just pushed").2
                    }
                },
                None => match store.projects.iter().position(|(f, _)| *f == key) {
                    Some(at) => &mut store.projects[at].1,
                    None => {
                        store.projects.push((key, Vec::new()));
                        &mut store.projects.last_mut().expect("just pushed").1
                    }
                },
            };
            match list.iter_mut().find(|v| v.name == var.name) {
                Some(old) => *old = var,
                None => list.push(var),
            }
        }
        store
    }

    /// Where it is kept: beside the settings. Never in tests, which mustn't see (or leave) the person's own.
    pub fn file() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        crate::settings::data_folder().map(|dir| dir.join("agent-env.txt"))
    }

    pub fn load() -> Self {
        Self::file().map(|file| Self::load_from(&file)).unwrap_or_default()
    }

    pub fn load_from(file: &Path) -> Self {
        std::fs::read_to_string(file).map(|text| Self::from_text(&text)).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(file) = Self::file() {
            let _ = self.save_to(&file);
        }
    }

    /// Writes the file so only the person can read it. The mode is set as the file is made, so no other user can
    /// open it in between; an older file keeps whatever it had, so it is set again after.
    pub fn save_to(&self, file: &Path) -> std::io::Result<()> {
        use std::io::Write;
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let mut out = open.open(file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
        }
        out.write_all(self.to_text().as_bytes())
    }
}

// ---------- The editor ----------

/// What the box says under the list: the agent can read these, so it is told names, never values.
pub fn warning() -> &'static str {
    crate::i18n::tr("These are given to the program when a session starts. The agent can read them (it can run env, for one), so when you want it to use one, tell it the name, not the value. They are kept in a file only you can read, never in a project's files.")
}

/// The rows of one list: name, value, a Secret tick and an eye for a secret one, and a button to take the row away.
/// `id` tells the eyes of this list from another's.
pub fn editor(ui: &mut Ui, id: &str, vars: &mut Vec<Var>) {
    let mut remove = None;
    let base = ui.scope_id();
    for (at, var) in vars.iter_mut().enumerate() {
        let eye_id = base.with(("agent-env-eye", id, at));
        let mut shown = ui.data(|d| d.get_temp::<bool>(eye_id)).unwrap_or(false);
        ui.horizontal(|ui| {
            let was = var.name.clone();
            let bad = !var.name.trim().is_empty() && !good_name(var.name.trim());
            let name = ui.add(egui::TextEdit::singleline(&mut var.name).desired_width(150.0).hint_text(crate::i18n::tr("NAME")).text_color_opt(bad.then(crate::theme::rainbow_mistake)));
            if bad {
                name.on_hover_text(crate::i18n::tr("A name has letters, digits and _ only, and doesn't start with a digit."));
            }
            if var.name != was && !var.touched {
                var.secret = default_secret(&var.name);
            }
            ui.add(egui::TextEdit::singleline(&mut var.value).password(var.secret && !shown).desired_width(200.0).hint_text(crate::i18n::tr("value")));
            if ui.checkbox(&mut var.secret, crate::i18n::tr("Secret")).changed() {
                var.touched = true;
            }
            if var.secret && ui.small_button(if shown { "\u{25CC}" } else { "\u{25C9}" }).on_hover_text(crate::i18n::tr(if shown { "Hide the value" } else { "Show the value" })).clicked() {
                shown = !shown;
            }
            if ui.small_button("\u{d7}").on_hover_text(crate::i18n::tr("Remove this variable")).clicked() {
                remove = Some(at);
            }
        });
        ui.data_mut(|d| d.insert_temp(eye_id, shown));
    }
    if let Some(at) = remove {
        vars.remove(at);
        // The eyes are by row, so after a removal they are all closed again rather than moved to the wrong row.
        for at in 0..=vars.len() {
            ui.data_mut(|d| d.insert_temp(base.with(("agent-env-eye", id, at)), false));
        }
    }
    if ui.button(crate::i18n::tr("Add a variable")).clicked() {
        vars.push(Var::default());
    }
    ui.label(RichText::new(warning()).color(crate::theme::text_faint()).size(11.0));
}

#[cfg(test)]
#[path = "agent_env_tests.rs"]
mod tests;
