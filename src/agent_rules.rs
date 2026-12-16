//! Approve by rule: what an agent session may do without asking, because the person has said so beforehand.
//!
//! Two kinds of thing go through. A change to a file (an edit, or a new file) goes through when the file is inside
//! the session's own folder: its copy when it works in one, otherwise the project. A shell command goes through
//! when it starts with one of the commands on the person's list (`cargo build`, `cargo test`, `make`), and has
//! nothing in it that could make it do anything more than that one command. Everything else is asked as always.
//!
//! The checks are made to fail towards asking: a command with any way of chaining, piping, redirecting or
//! substituting is asked about, and a path is judged by where it really leads (`..` taken out and symbolic links
//! followed, a piece at a time) so a link inside the folder that points outside it doesn't count as inside.
//!
//! The switch and the list are kept for each account (a profile), in a file beside the settings
//! (`agent-rules.txt`), together with that account's limits ([`crate::agent_limits`]) so a new session starts
//! with the choices the person made last. An older Limoniter that rewrites the settings leaves the file alone.

use crate::agent_limits::Budget;
use crate::agent_session::{Permission, PermissionKind, Tool};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The rules of one session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Approve by rule is on.
    pub on: bool,
    /// The commands let through, one to a line, as the person typed them.
    pub text: String,
}

impl Rules {
    /// The commands, each trimmed, without the empty lines.
    pub fn commands(&self) -> Vec<&str> {
        self.text.lines().map(str::trim).filter(|line| !line.is_empty()).collect()
    }
}

/// Where a path really leads, with `..` taken out and each piece that is a link followed, one at a time (so `..`
/// after a link goes up from where the link leads, not from where it stands). None when it can't be told: a link
/// that leads nowhere, which writing would make a file at the far end of.
pub fn resolve(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => out.push(part.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                out.push(name);
                match std::fs::canonicalize(&out) {
                    Ok(real) => out = real,
                    Err(_) => {
                        // Not there yet is fine (a new file); a link whose end isn't there is not.
                        if std::fs::symlink_metadata(&out).is_ok() {
                            return None;
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

/// Whether a path is inside a folder (or is it), judged by where both really lead. A relative path is taken from the
/// folder. Anything in a folder named `.git` or `.claude` or `.codex` is never counted: a change there can make the
/// tools or Git run something, which isn't what "edits in this folder" means.
pub fn inside(folder: &Path, path: &Path) -> bool {
    let Some(root) = resolve(folder) else { return false };
    let full = if path.is_absolute() { path.to_path_buf() } else { folder.join(path) };
    let Some(there) = resolve(&full) else { return false };
    let Ok(rest) = there.strip_prefix(&root) else { return false };
    !rest.components().any(|c| matches!(c, Component::Normal(name) if [".git", ".claude", ".codex"].iter().any(|bad| name.to_string_lossy().eq_ignore_ascii_case(bad))))
}

/// What in a command stops it being let through by rule: chaining (`&&`, `;`, `|`, `&`), substitution (a backtick,
/// `$(`, `${`), redirection (`>`, `<`), brackets (PowerShell, which Codex uses on Windows, runs what's in `( )` among
/// a command's arguments as a command of its own), and a line break. Quotes aren't understood, so `;` inside quotes
/// asks too.
pub fn is_plain_command(command: &str) -> bool {
    !command.chars().any(|c| matches!(c, ';' | '|' | '&' | '`' | '>' | '<' | '(' | ')' | '\n' | '\r' | '\0')) && !command.contains("$(") && !command.contains("${")
}

/// Whether a command is on the list: it starts with one of the entries, which end where a word does (`cargo test`
/// lets `cargo test --release` through, and `cargo testing` not), and it's a plain command.
pub fn command_listed(rules: &Rules, command: &str) -> bool {
    let command = command.trim();
    if command.is_empty() || !is_plain_command(command) {
        return false;
    }
    rules.commands().into_iter().any(|entry| {
        command == entry || command.strip_prefix(entry).is_some_and(|rest| rest.starts_with(char::is_whitespace))
    })
}

/// What the rules let through, in a few words for the transcript, or None when the person is to be asked.
pub fn decide(rules: &Rules, folder: &Path, permission: &Permission) -> Option<String> {
    if !rules.on {
        return None;
    }
    match &permission.kind {
        PermissionKind::Edit { path, .. } if inside(folder, path) => Some(crate::i18n::tf!("Let through by rule: {}", permission.title)),
        PermissionKind::Command(command) if command_listed(rules, command) => Some(crate::i18n::tf!("Let through by rule: {}", permission.title)),
        _ => None,
    }
}

// ---------- Kept for each account ----------

/// What is kept for one account of one tool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub rules: Rules,
    pub budget: Budget,
}

/// Everything kept: a section for each tool and account.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    entries: Vec<(Tool, String, Kept)>,
}

fn kind(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "claude",
        Tool::Codex => "codex",
    }
}

impl Store {
    pub fn get(&self, tool: Tool, profile: &str) -> Kept {
        self.entries.iter().find(|(t, p, _)| *t == tool && p == profile).map(|(_, _, kept)| kept.clone()).unwrap_or_default()
    }

    pub fn set(&mut self, tool: Tool, profile: &str, kept: Kept) {
        self.entries.retain(|(t, p, _)| !(*t == tool && p == profile));
        self.entries.push((tool, profile.to_string(), kept));
    }

    /// The file's text: `[claude:Work]` then `approve=1`, `command=…` lines, and the limits.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for (tool, profile, kept) in &self.entries {
            text.push_str(&if profile.is_empty() { format!("[{}]\n", kind(*tool)) } else { format!("[{}:{profile}]\n", kind(*tool)) });
            text.push_str(&format!("approve={}\n", u8::from(kept.rules.on)));
            for command in kept.rules.commands() {
                text.push_str(&format!("command={command}\n"));
            }
            text.push_str(&kept.budget.to_text());
        }
        text
    }

    pub fn from_text(text: &str) -> Self {
        let mut store = Store::default();
        let mut now: Option<(Tool, String, Kept)> = None;
        let finish = |now: &mut Option<(Tool, String, Kept)>, store: &mut Store| {
            if let Some((tool, profile, mut kept)) = now.take() {
                kept.rules.text = kept.rules.text.trim_end().to_string();
                store.entries.push((tool, profile, kept));
            }
        };
        for line in text.lines() {
            let line = line.trim();
            if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                finish(&mut now, &mut store);
                let (tool, profile) = head.split_once(':').unwrap_or((head, ""));
                now = match tool {
                    "claude" => Some((Tool::Claude, profile.to_string(), Kept::default())),
                    "codex" => Some((Tool::Codex, profile.to_string(), Kept::default())),
                    _ => None,
                };
                continue;
            }
            let (Some((_, _, kept)), Some((key, value))) = (now.as_mut(), line.split_once('=')) else { continue };
            match key {
                "approve" => kept.rules.on = value.trim() == "1",
                "command" => {
                    kept.rules.text.push_str(value.trim());
                    kept.rules.text.push('\n');
                }
                other => kept.budget.read(other, value),
            }
        }
        finish(&mut now, &mut store);
        store
    }

    fn file() -> Option<PathBuf> {
        crate::settings::data_folder().map(|dir| dir.join("agent-rules.txt"))
    }

    pub fn load() -> Self {
        if cfg!(test) {
            return Store::default();
        }
        Self::file().and_then(|file| std::fs::read_to_string(file).ok()).map(|text| Self::from_text(&text)).unwrap_or_default()
    }

    pub fn save(&self) {
        if cfg!(test) {
            return;
        }
        if let Some(file) = Self::file() {
            let _ = self.save_to(&file);
        }
    }

    pub fn save_to(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, self.to_text())
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

/// The kept rules and limits of every account, loaded the first time they're wanted. The panel and the box for a
/// new session both work on this one copy.
pub fn with_store<R>(use_it: impl FnOnce(&mut Store) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    use_it(guard.get_or_insert_with(Store::load))
}

#[cfg(test)]
#[path = "agent_rules_tests.rs"]
mod tests;
