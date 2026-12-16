//! Accounts as named profiles. Claude Code keeps everything of an account (its sign-in, settings and conversations)
//! in the folder `CLAUDE_CONFIG_DIR` names, and Codex in `CODEX_HOME`, so a profile is one more folder of that
//! kind, and a session on it is started with the variable set. The person's usual account is no profile at all:
//! the programs' own `~/.claude` and `~/.codex`, which nothing here sets or reads. Limoniter never reads a
//! credential: only the programs do, in their folders.
//!
//! The list of profiles and which one new sessions use are kept in a file of their own beside the settings
//! (`agent-profiles.txt`), so an older Limoniter, which rewrites the settings file, leaves them be.

use crate::agent_session::Tool;
use std::path::{Path, PathBuf};

/// The profiles of each tool, and the one new sessions use (empty for the usual account).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profiles {
    pub claude: Vec<String>,
    pub codex: Vec<String>,
    pub use_claude: String,
    pub use_codex: String,
    /// The user an account's sessions run as: the tool, the account (empty for the usual one) and the user.
    /// An account with none runs as the person.
    pub users: Vec<(Tool, String, String)>,
}

/// The variable a tool is told its folder by.
pub fn variable(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "CLAUDE_CONFIG_DIR",
        Tool::Codex => "CODEX_HOME",
    }
}

fn kind(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "claude",
        Tool::Codex => "codex",
    }
}

/// Whether a profile's name can be a folder's name and be typed in a command: letters, digits, `-` and `_`.
pub fn good_name(name: &str) -> bool {
    crate::agent_mcp::good_name(name) && name.len() <= 32
}

impl Profiles {
    pub fn list(&self, tool: Tool) -> &[String] {
        match tool {
            Tool::Claude => &self.claude,
            Tool::Codex => &self.codex,
        }
    }

    fn list_mut(&mut self, tool: Tool) -> &mut Vec<String> {
        match tool {
            Tool::Claude => &mut self.claude,
            Tool::Codex => &mut self.codex,
        }
    }

    /// The profile new sessions use: its name, or empty for the usual account. One that was removed isn't.
    pub fn chosen(&self, tool: Tool) -> &str {
        let name = match tool {
            Tool::Claude => &self.use_claude,
            Tool::Codex => &self.use_codex,
        };
        if self.list(tool).contains(name) { name } else { "" }
    }

    pub fn choose(&mut self, tool: Tool, name: &str) {
        match tool {
            Tool::Claude => self.use_claude = name.to_string(),
            Tool::Codex => self.use_codex = name.to_string(),
        }
    }

    /// The user an account's sessions run as, if one is named.
    pub fn user_of(&self, tool: Tool, profile: &str) -> Option<&str> {
        self.users.iter().find(|(t, p, _)| *t == tool && p == profile).map(|(_, _, user)| user.as_str())
    }

    /// Names the user an account runs as; empty puts it back to the person's own. Says why not if the name can't be a
    /// user's.
    pub fn set_user(&mut self, tool: Tool, profile: &str, user: &str) -> Result<(), String> {
        let user = user.trim();
        if !user.is_empty() && !crate::agent_runas::good_user(user) {
            return Err(crate::i18n::tr("A user's name needs letters, digits, - _ or . only, and at most 32 of them.").to_string());
        }
        self.users.retain(|(t, p, _)| !(*t == tool && p == profile));
        if !user.is_empty() {
            self.users.push((tool, profile.to_string(), user.to_string()));
        }
        Ok(())
    }

    /// Adds a profile; says why not if the name can't be one.
    pub fn add(&mut self, tool: Tool, name: &str) -> Result<(), String> {
        let name = name.trim();
        if !good_name(name) {
            return Err(crate::i18n::tr("An account's name needs letters, digits, - or _ only, and at most 32 of them.").to_string());
        }
        if self.list(tool).iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(crate::i18n::tf!("There is an account called {} already.", name));
        }
        self.list_mut(tool).push(name.to_string());
        Ok(())
    }

    /// Takes a profile off the list. Its folder is left where it is: it holds the account's sign-in and
    /// conversations, which are the person's to delete.
    pub fn remove(&mut self, tool: Tool, name: &str) {
        self.list_mut(tool).retain(|n| n != name);
        self.users.retain(|(t, p, _)| !(*t == tool && p == name));
        if self.chosen(tool) != self.use_of(tool) {
            self.choose(tool, "");
        }
    }

    fn use_of(&self, tool: Tool) -> &str {
        match tool {
            Tool::Claude => &self.use_claude,
            Tool::Codex => &self.use_codex,
        }
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for tool in [Tool::Claude, Tool::Codex] {
            for name in self.list(tool) {
                text.push_str(&format!("{}={name}\n", kind(tool)));
            }
            text.push_str(&format!("use-{}={}\n", kind(tool), self.use_of(tool)));
        }
        // The user an account runs as, written `runas-TOOL=ACCOUNT:USER` (the usual account's name is empty). An
        // older Limoniter skips these lines, and this one reads a file without them.
        for (tool, profile, user) in &self.users {
            text.push_str(&format!("runas-{}={profile}:{user}\n", kind(*tool)));
        }
        text
    }

    pub fn from_text(text: &str) -> Self {
        let mut profiles = Profiles::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "claude" if good_name(value) && !profiles.claude.iter().any(|n| n == value) => profiles.claude.push(value.to_string()),
                "codex" if good_name(value) && !profiles.codex.iter().any(|n| n == value) => profiles.codex.push(value.to_string()),
                "use-claude" => profiles.use_claude = value.to_string(),
                "use-codex" => profiles.use_codex = value.to_string(),
                key @ ("runas-claude" | "runas-codex") => {
                    let tool = if key == "runas-claude" { Tool::Claude } else { Tool::Codex };
                    if let Some((profile, user)) = value.split_once(':')
                        && (profile.is_empty() || good_name(profile))
                        && crate::agent_runas::good_user(user)
                    {
                        let _ = profiles.set_user(tool, profile, user);
                    }
                }
                _ => {}
            }
        }
        profiles
    }

    fn file() -> Option<PathBuf> {
        crate::settings::data_folder().map(|dir| dir.join("agent-profiles.txt"))
    }

    /// Read from the file (never in tests, which mustn't see the person's own).
    pub fn load() -> Self {
        if cfg!(test) {
            return Profiles::default();
        }
        Self::file().map(|file| Self::load_from(&file)).unwrap_or_default()
    }

    pub fn load_from(file: &Path) -> Self {
        std::fs::read_to_string(file).map(|text| Self::from_text(&text)).unwrap_or_default()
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

/// Where a profile's folder is. On this computer it is in Limoniter's own data folder; in WSL, or when the sessions run
/// as another user (`in_wsl` says either), it is in that home, written `~/...` for the shell there to expand.
pub fn folder_of(tool: Tool, name: &str, in_wsl: bool, data: Option<&Path>) -> Option<String> {
    if in_wsl {
        return Some(format!("~/.limoniter-accounts/{}/{name}", kind(tool)));
    }
    Some(data?.join("agent-accounts").join(kind(tool)).join(name).to_string_lossy().into_owned())
}

/// The environment that starts the tool on the profile; none for the usual account.
pub fn environment(tool: Tool, name: &str, in_wsl: bool, data: Option<&Path>) -> Vec<(String, String)> {
    if name.is_empty() {
        return Vec::new();
    }
    folder_of(tool, name, in_wsl, data).map(|folder| vec![(variable(tool).to_string(), folder)]).unwrap_or_default()
}

/// Makes the profile's folder on this computer, which Codex wants to be there already (Claude Code makes its own).
/// An empty folder: nothing of the account is written.
pub fn prepare(env: &[(String, String)]) {
    for (_, folder) in env {
        let _ = std::fs::create_dir_all(folder);
    }
}

/// What a terminal is to be told to set the variable for one command, in the shell's way.
pub fn typed_prefix(shell: &crate::terminal::Shell, env: &[(String, String)]) -> String {
    use crate::terminal::Shell;
    let mut text = String::new();
    for (name, value) in env {
        match shell {
            Shell::Wsl(_) => match value.strip_prefix("~/") {
                Some(rest) => text.push_str(&format!("mkdir -p \"$HOME/{rest}\" && {name}=\"$HOME/{rest}\" ")),
                None => text.push_str(&format!("{name}={} ", crate::terminal::shell_quote(value))),
            },
            Shell::Cmd => text.push_str(&format!("set \"{name}={value}\" && ")),
            Shell::GitBash(_) => text.push_str(&format!("{name}={} ", crate::terminal::shell_quote(value))),
            Shell::Usual if cfg!(windows) => text.push_str(&format!("$env:{name}='{}'; ", value.replace('\'', "''"))),
            Shell::Usual => text.push_str(&format!("{name}={} ", crate::terminal::shell_quote(value))),
        }
    }
    text
}

#[cfg(test)]
#[path = "agent_profile_tests.rs"]
mod tests;
