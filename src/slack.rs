//! Sending to Slack: messages posted to the channels the person has added, through Slack's incoming webhooks. A webhook
//! is an address Slack makes for one channel; it can post there and do nothing else, so nothing is ever read from Slack.
//! Whoever has the address can post, so addresses are kept in the system's secret store, and never in the settings file
//! or in the words of an error. The box and the notices are in `slack_host`, the settings in `slack_settings`.

use crate::i18n::{tf, tr};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

/// Where webhooks are: Slack's own, and the one for the United States' government.
const HOSTS: [&str; 2] = ["https://hooks.slack.com/services/", "https://hooks.slack-gov.com/services/"];
/// The most characters sent. Slack cuts a message at 40,000, counting its marks.
pub const MOST: usize = 30_000;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The channels' names, as the person calls them. Their addresses are in the secret store.
    pub channels: Vec<String>,
    /// The one used last.
    pub last: String,
    /// Tell a channel when a command run from Limoniter finishes, and when an AI agent does.
    pub builds: bool,
    pub agents: bool,
    /// The channel told, and only for what took at least this many minutes.
    pub tell: String,
    pub minutes: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config { channels: Vec::new(), last: String::new(), builds: false, agents: false, tell: String::new(), minutes: 2 }
    }
}

impl Config {
    pub fn from_text(text: &str) -> Config {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let words = |key: &str| value[key].as_str().unwrap_or_default().to_string();
        let was = Config::default();
        Config {
            channels: value["channels"].as_array().map(|all| all.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            last: words("last"),
            builds: value["builds"].as_bool().unwrap_or(was.builds),
            agents: value["agents"].as_bool().unwrap_or(was.agents),
            tell: words("tell"),
            minutes: value["minutes"].as_u64().map_or(was.minutes, |m| m.min(600) as u32),
        }
    }

    pub fn to_text(&self) -> String {
        json!({"channels": self.channels, "last": self.last, "builds": self.builds, "agents": self.agents, "tell": self.tell, "minutes": self.minutes}).to_string()
    }

    /// The channel to start with in the box: the last used, or the first.
    pub fn first_choice(&self) -> Option<&String> {
        self.channels.iter().find(|c| **c == self.last).or(self.channels.first())
    }

    /// The channel told when something finishes: the one chosen, or the first.
    pub fn told(&self) -> Option<&String> {
        self.channels.iter().find(|c| **c == self.tell).or(self.channels.first())
    }
}

fn cell() -> &'static RwLock<Config> {
    static CELL: OnceLock<RwLock<Config>> = OnceLock::new();
    CELL.get_or_init(|| RwLock::new(path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Config::from_text(&t)).unwrap_or_default()))
}

/// Tests keep the choices in memory.
fn path() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|dir| dir.join("slack.json")) }
}

pub fn config() -> Config {
    cell().read().map(|c| c.clone()).unwrap_or_default()
}

/// Changes the choices and keeps them.
pub fn update(change: impl FnOnce(&mut Config)) {
    let text = {
        let Ok(mut config) = cell().write() else { return };
        change(&mut config);
        config.to_text()
    };
    if let Some(path) = path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

// ---------- The addresses ----------

#[cfg(not(test))]
mod store {
    const SERVICE: &str = "Limoniter Slack";

    pub fn get(name: &str) -> Option<String> {
        keyring::Entry::new(SERVICE, name).ok()?.get_password().ok()
    }
    pub fn set(name: &str, address: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE, name).and_then(|entry| entry.set_password(address)).map_err(|e| e.to_string())
    }
    pub fn remove(name: &str) {
        if let Ok(entry) = keyring::Entry::new(SERVICE, name) {
            let _ = entry.delete_credential();
        }
    }
}

/// Tests keep them in memory: they must never touch the person's own secret store.
#[cfg(test)]
mod store {
    use std::collections::HashMap;
    use std::sync::Mutex;

    static KEPT: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

    pub fn get(name: &str) -> Option<String> {
        KEPT.lock().unwrap().as_ref()?.get(name).cloned()
    }
    pub fn set(name: &str, address: &str) -> Result<(), String> {
        KEPT.lock().unwrap().get_or_insert_default().insert(name.into(), address.into());
        Ok(())
    }
    pub fn remove(name: &str) {
        KEPT.lock().unwrap().get_or_insert_default().remove(name);
    }
}

/// Whether this is the address of a webhook, or what's wrong with it.
pub fn check_address(address: &str) -> Result<(), String> {
    let rest = HOSTS.iter().find_map(|host| address.strip_prefix(host));
    let good = rest.is_some_and(|rest| {
        let parts: Vec<&str> = rest.split('/').collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
    });
    if good { Ok(()) } else { Err(tr("That isn't a Slack webhook's address: they start with https://hooks.slack.com/services/ and have three parts after it.").into()) }
}

/// Adds a channel, or gives one a new address.
pub fn add_channel(name: &str, address: &str) -> Result<(), String> {
    let (name, address) = (name.trim(), address.trim());
    if name.is_empty() {
        return Err(tr("Give the channel a name.").into());
    }
    check_address(address)?;
    store::set(name, address).map_err(|e| tf!("The address couldn't be saved: {e}"))?;
    update(|c| {
        if !c.channels.iter().any(|each| each == name) {
            c.channels.push(name.to_string());
        }
    });
    Ok(())
}

pub fn remove_channel(name: &str) {
    store::remove(name);
    update(|c| c.channels.retain(|each| each != name));
}

pub fn address_of(name: &str) -> Result<String, String> {
    store::get(name).ok_or_else(|| tf!("The address for {name} isn't in this computer's secret store. Add the channel again in Settings, Slack."))
}

// ---------- The words ----------

/// Text as Slack takes it: its three marks written so they're shown, which also means no one is called by an @ in it.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A message: the note, the file's name, and the text, as code or as it is.
pub fn compose(note: &str, file: Option<&str>, text: &str, code: bool) -> String {
    let mut parts = Vec::new();
    if !note.trim().is_empty() {
        parts.push(escape(note.trim()));
    }
    if let Some(file) = file {
        parts.push(format!("*{}*", escape(file)));
    }
    let text = text.trim_end();
    if !text.trim().is_empty() {
        // Three backquotes in the text would end the block, so an invisible space goes between them.
        parts.push(if code { format!("```\n{}\n```", escape(text).replace("```", "`\u{200B}`\u{200B}`")) } else { escape(text) });
    }
    parts.join("\n")
}

/// A command as a notice names it: the program and its first word, as the rest can hold passwords and people's folders.
pub fn short_command(line: &str) -> String {
    let mut words = line.split_whitespace();
    // An address, a setting or a quoted name in front isn't a program's name.
    let program = words.next().unwrap_or_default().trim_matches('"');
    let program = program.rsplit(['/', '\\']).next().unwrap_or_default();
    if program.is_empty() || program.contains('=') {
        return tr("A command").to_string();
    }
    let plain = |w: &&str| w.len() <= 24 && w.starts_with(|c: char| c.is_ascii_alphabetic()) && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':');
    match words.next().filter(plain) {
        Some(word) => format!("{program} {word}"),
        None => program.to_string(),
    }
}

/// A time in words short enough for a notice.
pub fn took(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    if minutes >= 60 { tf!("{} h {} min", minutes / 60, minutes % 60) } else { tf!("{} min {} s", minutes, time.as_secs() % 60) }
}

// ---------- Sending ----------

/// How a message is posted: the address and the body, giving the status and the answer.
pub type Post = fn(&str, &str) -> Result<(u16, String), String>;

pub fn post(address: &str, body: &str) -> Result<(u16, String), String> {
    let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(TIMEOUT)).max_redirects(0).build();
    let mut response = ureq::Agent::new_with_config(config).post(address).header("Content-Type", "application/json").send(body.as_bytes()).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    Ok((status, response.body_mut().read_to_string().unwrap_or_default()))
}

/// Posts a message. Blocks, so it's for a thread of its own.
pub fn send(address: &str, text: &str, post: Post) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(tr("There's nothing to send.").into());
    }
    let length = text.chars().count();
    if length > MOST {
        return Err(tf!("That's {length} characters, and Slack takes {MOST} at most. Select less of it."));
    }
    let body = json!({"text": text, "unfurl_links": false, "unfurl_media": false}).to_string();
    // The address is a secret, and some errors name it.
    let (status, answer) = post(address, &body).map_err(|e| tf!("Slack couldn't be reached: {}", e.replace(address, "\u{2026}")))?;
    match (status, answer.trim()) {
        (200, _) => Ok(()),
        (_, "channel_is_archived") => Err(tr("That channel is archived in Slack.").into()),
        (404 | 410, _) | (_, "no_service" | "no_active_hooks" | "invalid_token" | "channel_not_found") => Err(tr("Slack says that address no longer works. Make a new one in Slack and add the channel again.").into()),
        (_, "action_prohibited" | "posting_to_general_channel_denied" | "team_disabled") => Err(tr("Slack doesn't allow posting there: ask whoever runs the workspace.").into()),
        (429, _) => Err(tr("Slack says there have been too many messages. Try again in a minute.").into()),
        (status, answer) => Err(tf!("Slack didn't take it: {status} {}", answer.chars().take(100).collect::<String>())),
    }
}

#[cfg(test)]
#[path = "slack_tests.rs"]
mod tests;
