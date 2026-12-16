//! Adding and removing an MCP server through each program's own command (`claude mcp add`, `codex mcp add`), and the
//! box's form that says what to add. Limoniter never writes the programs' files itself: this only makes the
//! arguments, which the window runs and then asks the sessions for their list again.

use crate::agent_session::Tool;

/// What kind of server it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A program the tool starts, with arguments and environment.
    #[default]
    Command,
    /// An address (streamable HTTP).
    Http,
    /// An address (server-sent events, the older way). Claude Code only.
    Sse,
}

/// Where Claude Code keeps the server. Codex has one place, its config.toml.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every project of the person's.
    User,
    /// The project's `.mcp.json`, which its team shares.
    Project,
    /// This project, for the person only.
    #[default]
    Local,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Local, Scope::Project, Scope::User];

    /// The word Claude Code's `--scope` takes.
    pub fn word(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Project => "project",
            Scope::Local => "local",
        }
    }

    pub fn from_word(word: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|s| s.word() == word)
    }

    pub fn label(self) -> &'static str {
        match self {
            Scope::User => "All my projects (user settings)",
            Scope::Project => "This project, shared (.mcp.json)",
            Scope::Local => "This project, only me (local settings)",
        }
    }
}

/// What the box holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub name: String,
    pub kind: Kind,
    pub scope: Scope,
    /// For a command: the program and its arguments, as typed on one line.
    pub command: String,
    /// For a command: one `NAME=value` a line.
    pub env: String,
    /// For an address.
    pub address: String,
    /// For an address, Claude Code: one `Name: value` a line.
    pub headers: String,
    /// For an address, Codex: the environment variable the bearer token is read from.
    pub bearer_env: String,
}

/// Craft Anything's own server, offered for processors Limoniter doesn't take apart (x86, ARM, the web). Nothing is
/// installed or downloaded by Limoniter: this is only the entry the person may add once they have installed it.
pub const CRAFT_ANYTHING_LINK: &str = "https://github.com/storytold/craft-anything";

/// The form that adds it: the program their README says serves the tools (`craft-anything-cli mcp`).
pub fn craft_anything_form() -> Form {
    Form { name: "craft-anything".into(), kind: Kind::Command, command: "craft-anything-cli mcp".into(), ..Form::default() }
}

/// A line-by-line list with the empty lines left out.
fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// Words as typed on one line: spaces part them, and a pair of `"` or `'` holds spaces in one. There are no
/// escapes, so a Windows path's backslashes are left as they are.
pub fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(current);
    }
    words
}

/// Whether a name is one both programs take.
pub fn good_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

impl Form {
    /// What is wrong with the form for this tool, in words, or None if it can be added.
    pub fn problem(&self, tool: Tool) -> Option<String> {
        if !good_name(self.name.trim()) {
            return Some(crate::i18n::tr("The name needs letters, digits, - or _ only.").to_string());
        }
        match self.kind {
            Kind::Command => {
                if split_words(&self.command).is_empty() {
                    return Some(crate::i18n::tr("Say which program to start.").to_string());
                }
                if let Some(bad) = lines(&self.env).iter().find(|l| l.split_once('=').is_none_or(|(k, _)| k.trim().is_empty())) {
                    return Some(crate::i18n::tf!("\"{}\" isn't NAME=value.", bad));
                }
            }
            Kind::Http | Kind::Sse => {
                let address = self.address.trim();
                if !(address.starts_with("http://") || address.starts_with("https://")) || address.contains(char::is_whitespace) {
                    return Some(crate::i18n::tr("The address should start with http:// or https://.").to_string());
                }
                if self.kind == Kind::Sse && tool == Tool::Codex {
                    return Some(crate::i18n::tr("Codex takes HTTP addresses, not SSE ones.").to_string());
                }
                if tool == Tool::Claude
                    && let Some(bad) = lines(&self.headers).iter().find(|l| l.split_once(':').is_none_or(|(k, _)| k.trim().is_empty()))
                {
                    return Some(crate::i18n::tf!("\"{}\" isn't Name: value.", bad));
                }
                if tool == Tool::Codex && !self.bearer_env.trim().is_empty() && !good_name(self.bearer_env.trim()) {
                    return Some(crate::i18n::tr("The variable's name needs letters, digits or _ only.").to_string());
                }
            }
        }
        None
    }
}

/// The arguments (after the program's own) that add the server, or what's wrong with the form.
pub fn add_arguments(tool: Tool, form: &Form) -> Result<Vec<String>, String> {
    if let Some(problem) = form.problem(tool) {
        return Err(problem);
    }
    let name = form.name.trim().to_string();
    let mut args: Vec<String> = ["mcp", "add"].map(String::from).to_vec();
    match tool {
        Tool::Claude => {
            args.extend(["--scope".to_string(), form.scope.word().to_string()]);
            match form.kind {
                Kind::Command => {
                    // The name comes before `-e`, which takes every word after it up to the next option.
                    args.push(name);
                    for line in lines(&form.env) {
                        args.extend(["-e".to_string(), line]);
                    }
                    args.push("--".to_string());
                    args.extend(split_words(&form.command));
                }
                Kind::Http | Kind::Sse => {
                    args.extend(["--transport".to_string(), if form.kind == Kind::Http { "http" } else { "sse" }.to_string(), name, form.address.trim().to_string()]);
                    for line in lines(&form.headers) {
                        args.extend(["--header".to_string(), line]);
                    }
                }
            }
        }
        Tool::Codex => match form.kind {
            Kind::Command => {
                args.push(name);
                for line in lines(&form.env) {
                    args.extend(["--env".to_string(), line]);
                }
                args.push("--".to_string());
                args.extend(split_words(&form.command));
            }
            Kind::Http | Kind::Sse => {
                args.extend([name, "--url".to_string(), form.address.trim().to_string()]);
                if !form.bearer_env.trim().is_empty() {
                    args.extend(["--bearer-token-env-var".to_string(), form.bearer_env.trim().to_string()]);
                }
            }
        },
    }
    Ok(args)
}

/// The arguments that remove a server. Claude Code is told where it is when that's known; Codex has one place.
pub fn remove_arguments(tool: Tool, name: &str, scope: Option<Scope>) -> Vec<String> {
    let mut args: Vec<String> = ["mcp", "remove"].map(String::from).to_vec();
    if tool == Tool::Claude
        && let Some(scope) = scope
    {
        args.extend(["--scope".to_string(), scope.word().to_string()]);
    }
    args.push(name.to_string());
    args
}

/// Whether the program can remove a server that's set up in this place (`user`, `project`, `local` for Claude Code,
/// `config` for Codex). The others (your Claude account, an organisation's, a plugin's) are managed elsewhere.
pub fn removable(tool: Tool, scope: &str) -> bool {
    match tool {
        Tool::Claude => Scope::from_word(scope).is_some(),
        Tool::Codex => scope == "config",
    }
}

/// What the panel's MCP menu asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open the box for adding a server.
    Add,
    /// Remove this server, after asking. `scope` is where the tool says it is set.
    Remove { name: String, scope: String },
    /// Codex: switch a server off or on for this session, by starting Codex again.
    Switch { name: String, enabled: bool },
    /// Codex: turn a server off in the person's own config.toml, for everything, after asking.
    OffEverywhere(String),
}

// ---------- Signing in to a server ----------

/// How a sign-in to an MCP server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInStep {
    /// Waiting for the program to give the address.
    Asking,
    /// The address is there; waiting for the person to sign in on that page, and for the program to say so.
    Waiting,
    Done,
    Failed(String),
}

/// What the tool said about a sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthEvent {
    /// The page to sign in on. `callback` is whether the program waits to be told where the browser ended up
    /// (Claude Code does when the browser can't reach it; pasting that address in finishes it).
    Address { name: String, url: String, callback: bool },
    /// It ended: signed in, or why not.
    Done { name: String, result: Result<(), String> },
}

/// A sign-in to a server that a session is waiting on.
#[derive(Clone, Debug, PartialEq)]
pub struct SignIn {
    pub name: String,
    pub step: SignInStep,
    pub url: Option<String>,
    pub callback: bool,
    /// What's typed in the box for the address the browser ended on.
    pub pasted: String,
    /// When the address came (seconds, as egui's clock has them), and when the server list was last asked for.
    pub since: Option<f64>,
    pub polled: f64,
    /// The page has been opened in the browser.
    pub opened: bool,
}

/// How long to wait for the person to sign in on the page before giving up.
pub const SIGN_IN_WAIT: f64 = 600.0;
/// How often to look again at the server list while waiting, for a program that doesn't say when it's done.
pub const POLL_EVERY: f64 = 2.0;

impl SignIn {
    pub fn new(name: &str) -> SignIn {
        SignIn { name: name.to_string(), step: SignInStep::Asking, url: None, callback: false, pasted: String::new(), since: None, polled: 0.0, opened: false }
    }

    pub fn running(&self) -> bool {
        matches!(self.step, SignInStep::Asking | SignInStep::Waiting)
    }
}

#[cfg(test)]
#[path = "agent_mcp_tests.rs"]
mod tests;
