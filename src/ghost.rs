//! AI completion, the part that has no window: where the text goes, what is asked, how the answer is read.
//!
//! Three places can finish the code being typed, and the person picks one: a model running on their own computer
//! (Ollama, LM Studio or llama.cpp's server), their own Anthropic API key (Claude Haiku), or any server that speaks
//! the OpenAI way (Codestral, Groq, a company's proxy). Every request is one HTTP call made on a thread of its own.
//! Nothing here is on until the person switches it on, and nothing is bundled or downloaded by Limoniter.
//!
//! `ghost_view` draws the answer as grey text and takes the keys; `ghost_host` decides, for each file, whether
//! this is allowed at all. Keys for the paid sources are kept in the system's secret store, never in a file.

use crate::team_keys::SecretStore;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Duration;

/// Where the answers come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Local,
    Anthropic,
    OpenAi,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Local, Source::Anthropic, Source::OpenAi];

    pub fn label(self) -> &'static str {
        match self {
            Source::Local => "A model on this computer",
            Source::Anthropic => "My Anthropic API key (Claude Haiku)",
            Source::OpenAi => "An OpenAI-compatible server",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Source::Local => "local",
            Source::Anthropic => "anthropic",
            Source::OpenAi => "openai",
        }
    }

    fn from_word(word: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.word() == word)
    }
}

/// Which program serves a local model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Ollama,
    LmStudio,
    LlamaCpp,
}

impl LocalKind {
    pub const ALL: [LocalKind; 3] = [LocalKind::Ollama, LocalKind::LmStudio, LocalKind::LlamaCpp];

    pub fn label(self) -> &'static str {
        match self {
            LocalKind::Ollama => "Ollama",
            LocalKind::LmStudio => "LM Studio",
            LocalKind::LlamaCpp => "llama.cpp's server",
        }
    }

    fn word(self) -> &'static str {
        match self {
            LocalKind::Ollama => "ollama",
            LocalKind::LmStudio => "lmstudio",
            LocalKind::LlamaCpp => "llamacpp",
        }
    }

    pub fn default_url(self) -> &'static str {
        match self {
            LocalKind::Ollama => "http://127.0.0.1:11434",
            LocalKind::LmStudio => "http://127.0.0.1:1234",
            LocalKind::LlamaCpp => "http://127.0.0.1:8080",
        }
    }
}

/// The small code model suggested to try first, and the command that fetches it. Limoniter shows the command to
/// copy and never runs it.
pub const SUGGESTED_MODEL: &str = "qwen2.5-coder:1.5b";
pub const PULL_COMMAND: &str = "ollama pull qwen2.5-coder:1.5b";
/// The model Anthropic's source asks.
pub const ANTHROPIC_MODEL: &str = "claude-haiku-5-5";
const ANTHROPIC_URL: &str = "https://api.anthropic.com";
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// What the person has chosen. Kept in `ai-completion.txt` beside the settings (never a key).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub source: Source,
    /// How long typing must stop before a request is made, in milliseconds.
    pub delay_ms: u64,
    pub local_kind: LocalKind,
    pub local_url: String,
    pub local_model: String,
    pub anthropic_url: String,
    pub anthropic_model: String,
    pub openai_url: String,
    pub openai_model: String,
    /// Languages (by the name the highlighter gives them) and project folders it is off for.
    pub off_languages: Vec<String>,
    pub off_projects: Vec<String>,
    /// Whether the likely next edit is looked for after an edit.
    pub next_edit: bool,
    /// Whether text is offered with the cursor in the middle of a line whatever follows it. Off, as in VS Code, it
    /// is offered there only when what follows is closing brackets and quotes.
    pub mid_line_always: bool,
}

pub const DEFAULT_DELAY_MS: u64 = 250;

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: false,
            source: Source::Local,
            delay_ms: DEFAULT_DELAY_MS,
            local_kind: LocalKind::Ollama,
            local_url: LocalKind::Ollama.default_url().to_string(),
            local_model: SUGGESTED_MODEL.to_string(),
            anthropic_url: ANTHROPIC_URL.to_string(),
            anthropic_model: ANTHROPIC_MODEL.to_string(),
            openai_url: String::new(),
            openai_model: String::new(),
            off_languages: Vec::new(),
            off_projects: Vec::new(),
            next_edit: true,
            mid_line_always: false,
        }
    }
}

impl Config {
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "enabled={}\nsource={}\ndelay_ms={}\nlocal_kind={}\nlocal_url={}\nlocal_model={}\nanthropic_url={}\nanthropic_model={}\nopenai_url={}\nopenai_model={}\nnext_edit={}\nmid_line_always={}\n",
            self.enabled,
            self.source.word(),
            self.delay_ms,
            self.local_kind.word(),
            self.local_url,
            self.local_model,
            self.anthropic_url,
            self.anthropic_model,
            self.openai_url,
            self.openai_model,
            self.next_edit,
            self.mid_line_always
        );
        for language in &self.off_languages {
            out.push_str(&format!("off_language={language}\n"));
        }
        for project in &self.off_projects {
            out.push_str(&format!("off_project={project}\n"));
        }
        out
    }

    pub fn from_text(text: &str) -> Config {
        let mut config = Config::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim_end_matches('\r');
            match key {
                "enabled" => config.enabled = value == "true",
                "source" => config.source = Source::from_word(value).unwrap_or(config.source),
                "delay_ms" => config.delay_ms = value.parse().map_or(config.delay_ms, |ms: u64| ms.clamp(50, 5000)),
                "local_kind" => config.local_kind = LocalKind::ALL.into_iter().find(|k| k.word() == value).unwrap_or(config.local_kind),
                "local_url" => config.local_url = value.to_string(),
                "local_model" => config.local_model = value.to_string(),
                "anthropic_url" if !value.is_empty() => config.anthropic_url = value.to_string(),
                "anthropic_model" if !value.is_empty() => config.anthropic_model = value.to_string(),
                "openai_url" => config.openai_url = value.to_string(),
                "openai_model" => config.openai_model = value.to_string(),
                "next_edit" => config.next_edit = value != "false",
                "mid_line_always" => config.mid_line_always = value == "true",
                "off_language" if !value.is_empty() => config.off_languages.push(value.to_string()),
                "off_project" if !value.is_empty() => config.off_projects.push(value.to_string()),
                _ => {}
            }
        }
        config
    }

    /// Where the code goes, in words, for the place it is switched on.
    pub fn destination(&self) -> String {
        match self.source {
            Source::Local => crate::i18n::tf!("The text around your cursor is sent to {} on this computer ({}), and goes no further.", self.local_kind.label(), host_of(&self.local_url)),
            Source::Anthropic => crate::i18n::tf!("The text around your cursor is sent over the internet to Anthropic ({}), who run Claude Haiku. It is billed to your API key.", host_of(&self.anthropic_url)),
            Source::OpenAi if self.openai_url.trim().is_empty() => crate::i18n::tr("Choose the server's address first: the text around your cursor would be sent there.").to_string(),
            Source::OpenAi => crate::i18n::tf!("The text around your cursor is sent over the network to {}. Its owner decides what happens to it.", host_of(&self.openai_url)),
        }
    }

    /// Whether the chosen source has what it needs to be asked.
    pub fn ready(&self) -> Result<(), String> {
        match self.source {
            Source::Local if self.local_url.trim().is_empty() => Err(crate::i18n::tr("No server address is set.").to_string()),
            Source::Local if self.local_kind != LocalKind::LlamaCpp && self.local_model.trim().is_empty() => Err(crate::i18n::tr("No model is chosen.").to_string()),
            Source::Anthropic if key_for(Source::Anthropic).is_none() => Err(crate::i18n::tr("There is no API key yet.").to_string()),
            Source::OpenAi if self.openai_url.trim().is_empty() => Err(crate::i18n::tr("No server address is set.").to_string()),
            Source::OpenAi if self.openai_model.trim().is_empty() => Err(crate::i18n::tr("No model is chosen.").to_string()),
            _ => Ok(()),
        }
    }

    /// The model asked, for the cost table and the cache.
    pub fn model(&self) -> &str {
        match self.source {
            Source::Local => &self.local_model,
            Source::Anthropic => &self.anthropic_model,
            Source::OpenAi => &self.openai_model,
        }
    }
}

/// The host and port of an address, for saying where things go.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).to_string()
}

// ---------- The choices, kept ----------

fn config_cell() -> &'static RwLock<Config> {
    static CELL: OnceLock<RwLock<Config>> = OnceLock::new();
    CELL.get_or_init(|| RwLock::new(config_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Config::from_text(&t)).unwrap_or_default()))
}

fn config_path() -> Option<std::path::PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("ai-completion.txt"))
}

pub fn config() -> Config {
    config_cell().read().map(|c| c.clone()).unwrap_or_default()
}

/// Changes the choices and keeps them.
pub fn update(change: impl FnOnce(&mut Config)) {
    let text = {
        let Ok(mut config) = config_cell().write() else { return };
        change(&mut config);
        config.to_text()
    };
    if let Some(path) = config_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

// ---------- Keys ----------

const SERVICE: &str = "Limoniter AI completion";

fn account(source: Source) -> &'static str {
    match source {
        Source::Anthropic => "anthropic",
        _ => "openai",
    }
}

#[cfg(not(test))]
fn secrets() -> &'static dyn SecretStore {
    struct Own;
    impl SecretStore for Own {
        fn get(&self, account: &str) -> Option<String> {
            keyring::Entry::new(SERVICE, account).ok()?.get_password().ok().filter(|k| !k.trim().is_empty())
        }
        fn set(&self, account: &str, value: &str) -> Result<(), String> {
            keyring::Entry::new(SERVICE, account).and_then(|entry| entry.set_password(value)).map_err(|e| e.to_string())
        }
        fn remove(&self, account: &str) {
            if let Ok(entry) = keyring::Entry::new(SERVICE, account) {
                let _ = entry.delete_credential();
            }
        }
    }
    &Own
}

/// Tests keep keys in memory: they must never touch the person's own secret store.
#[cfg(test)]
fn secrets() -> &'static dyn SecretStore {
    struct Memory(Mutex<HashMap<String, String>>);
    impl SecretStore for Memory {
        fn get(&self, account: &str) -> Option<String> {
            self.0.lock().unwrap().get(&format!("{SERVICE}/{account}")).cloned()
        }
        fn set(&self, account: &str, value: &str) -> Result<(), String> {
            self.0.lock().unwrap().insert(format!("{SERVICE}/{account}"), value.to_string());
            Ok(())
        }
        fn remove(&self, account: &str) {
            self.0.lock().unwrap().remove(&format!("{SERVICE}/{account}"));
        }
    }
    static MEMORY: OnceLock<Memory> = OnceLock::new();
    MEMORY.get_or_init(|| Memory(Mutex::new(HashMap::new())))
}

/// The key kept for a source, if there is one. The local source has none.
pub fn key_for(source: Source) -> Option<String> {
    (source != Source::Local).then(|| secrets().get(account(source))).flatten()
}

pub fn set_key(source: Source, key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        secrets().remove(account(source));
        return Ok(());
    }
    secrets().set(account(source), key.trim())
}

// ---------- What is asked ----------

/// What the model is shown of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// The file's name and language, for the model's benefit.
    pub name: String,
    pub language: String,
    /// The text before and after the cursor, already cut to the sizes below.
    pub before: String,
    pub after: String,
    /// The names of the other open tabs.
    pub tabs: Vec<String>,
}

/// The most text sent either side of the cursor, in bytes (a few thousand lines' worth in short-lined code).
pub const MOST_BEFORE: usize = 24_000;
pub const MOST_AFTER: usize = 8_000;
/// The most that is asked to be written.
const MOST_TOKENS: u32 = 160;

/// Cuts text to at most `limit` bytes, from the front (keeping the end) or from the back, at a line break where
/// there is one.
pub fn cut_before(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    match text[start..].find('\n') {
        Some(at) if start + at + 1 < text.len() => &text[start + at + 1..],
        _ => &text[start..],
    }
}

pub fn cut_after(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    match text[..end].rfind('\n') {
        Some(at) => &text[..at + 1],
        None => &text[..end],
    }
}

const SYSTEM: &str = "You finish code in a text editor. The user's message holds a file with the marker <CURSOR> where the person is typing. Reply with only the text to insert at the marker: no explanation, no code fences, and nothing repeated from before or after the marker. Match the file's style and indentation. Keep it short: usually the rest of the line or a few lines. If nothing sensible belongs there, reply with nothing at all.";

fn user_message(ctx: &Context) -> String {
    let mut out = format!("File: {}", ctx.name);
    if !ctx.language.is_empty() {
        out.push_str(&format!(" ({})", ctx.language));
    }
    if !ctx.tabs.is_empty() {
        out.push_str(&format!("\nOther open files: {}", ctx.tabs.join(", ")));
    }
    out.push_str(&format!("\n\n{}<CURSOR>{}", ctx.before, ctx.after));
    out
}

/// One HTTP request, ready to send.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub reply: Reply,
}

/// Where in the answer the text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Ollama: `response`.
    Ollama,
    /// llama.cpp's /infill: `content`.
    Infill,
    /// OpenAI's /completions: `choices[0].text`.
    Completions,
    /// OpenAI's /chat/completions: `choices[0].message.content`.
    Chat,
    /// Anthropic's /v1/messages: `content[0].text`.
    Messages,
    /// Ollama's /api/chat: `message.content`.
    OllamaChat,
}

fn join(base: &str, path: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    // A base that already ends in /v1 isn't given a second one.
    match path.strip_prefix("/v1").filter(|_| base.ends_with("/v1")) {
        Some(rest) => format!("{base}{rest}"),
        None => format!("{base}{path}"),
    }
}

fn json_headers(key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string()), ("User-Agent".to_string(), "Limoniter".to_string())];
    if let Some(key) = key {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    headers
}

/// The requests for the chosen source, in the order they are tried (the second is for a server with no
/// fill-in-the-middle of its own).
pub fn plans(config: &Config, ctx: &Context, key: Option<&str>) -> Vec<Plan> {
    match config.source {
        Source::Local => {
            let base = config.local_url.as_str();
            match config.local_kind {
                LocalKind::Ollama => vec![Plan {
                    url: join(base, "/api/generate"),
                    headers: json_headers(None),
                    body: json!({"model": config.local_model, "prompt": ctx.before, "suffix": ctx.after, "stream": false, "options": {"num_predict": MOST_TOKENS, "temperature": 0.1}}).to_string(),
                    reply: Reply::Ollama,
                }],
                LocalKind::LlamaCpp => vec![Plan {
                    url: join(base, "/infill"),
                    headers: json_headers(None),
                    body: json!({"input_prefix": ctx.before, "input_suffix": ctx.after, "n_predict": MOST_TOKENS, "temperature": 0.1, "stream": false, "cache_prompt": true}).to_string(),
                    reply: Reply::Infill,
                }],
                LocalKind::LmStudio => vec![completions_plan(base, &config.local_model, ctx, None)],
            }
        }
        Source::OpenAi => vec![completions_plan(&config.openai_url, &config.openai_model, ctx, key), chat_plan(&config.openai_url, &config.openai_model, ctx, key)],
        Source::Anthropic => {
            let mut headers = json_headers(None);
            headers.push(("x-api-key".to_string(), key.unwrap_or("").to_string()));
            headers.push(("anthropic-version".to_string(), ANTHROPIC_VERSION.to_string()));
            // Thinking off and the lowest effort: an answer wanted in about a second. Haiku 5.5 takes no
            // temperature, and no prefilled reply, so the instructions are in the system prompt.
            let body = json!({
                "model": config.anthropic_model,
                "max_tokens": MOST_TOKENS,
                "system": SYSTEM,
                "thinking": {"type": "disabled"},
                "output_config": {"effort": "low"},
                "messages": [{"role": "user", "content": user_message(ctx)}],
            });
            vec![Plan { url: join(&config.anthropic_url, "/v1/messages"), headers, body: body.to_string(), reply: Reply::Messages }]
        }
    }
}

fn completions_plan(base: &str, model: &str, ctx: &Context, key: Option<&str>) -> Plan {
    Plan {
        url: join(base, "/v1/completions"),
        headers: json_headers(key),
        body: json!({"model": model, "prompt": ctx.before, "suffix": ctx.after, "max_tokens": MOST_TOKENS, "temperature": 0.1, "stream": false}).to_string(),
        reply: Reply::Completions,
    }
}

fn chat_plan(base: &str, model: &str, ctx: &Context, key: Option<&str>) -> Plan {
    Plan {
        url: join(base, "/v1/chat/completions"),
        headers: json_headers(key),
        body: json!({"model": model, "max_tokens": MOST_TOKENS, "temperature": 0.1, "stream": false, "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user_message(ctx)}]}).to_string(),
        reply: Reply::Chat,
    }
}

// ---------- What comes back ----------

/// A finished answer, and what it cost in tokens where the server says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nothing answered at that address.
    NoServer,
    BadKey,
    RateLimit,
    /// The server said no, in words.
    Refused,
    /// The text can't be sent for this file.
    NotAllowed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub why: Why,
    pub detail: String,
}

impl Failure {
    fn new(why: Why, detail: impl Into<String>) -> Failure {
        Failure { why, detail: detail.into() }
    }

    /// What to tell the person, for the status bar's hover.
    pub fn explain(&self) -> String {
        match self.why {
            Why::NoServer => crate::i18n::tf!("No server is answering: {}", self.detail),
            Why::BadKey => crate::i18n::tf!("The key was refused. Check it in Settings, AI completion. {}", self.detail),
            Why::RateLimit => crate::i18n::tf!("The server says too many requests were made. Completion will try again as you type. {}", self.detail),
            Why::Refused => crate::i18n::tf!("The server couldn't complete it: {}", self.detail),
            Why::NotAllowed => self.detail.clone(),
        }
    }
}

/// The text and the tokens in an answer's body.
pub fn read_reply(kind: Reply, body: &str) -> Result<Answer, String> {
    let value: Value = serde_json::from_str(body).map_err(|_| crate::i18n::tr("The answer wasn't in the form expected.").to_string())?;
    let text = match kind {
        Reply::Ollama => value["response"].as_str(),
        Reply::Infill => value["content"].as_str(),
        Reply::Completions => value["choices"][0]["text"].as_str(),
        Reply::Chat => value["choices"][0]["message"]["content"].as_str(),
        // A reply with no text block at all means nothing was worth saying.
        Reply::OllamaChat => value["message"]["content"].as_str(),
        Reply::Messages => value["content"].as_array().and_then(|blocks| blocks.iter().find(|b| b["type"] == "text")).and_then(|b| b["text"].as_str()).or(Some("")),
    };
    let Some(text) = text else {
        return Err(crate::i18n::tr("The answer had no text in it.").to_string());
    };
    let (input, output) = match kind {
        Reply::Messages => (value["usage"]["input_tokens"].as_u64(), value["usage"]["output_tokens"].as_u64()),
        Reply::Ollama | Reply::OllamaChat => (value["prompt_eval_count"].as_u64(), value["eval_count"].as_u64()),
        Reply::Infill => (value["tokens_evaluated"].as_u64(), value["tokens_predicted"].as_u64()),
        Reply::Completions | Reply::Chat => (value["usage"]["prompt_tokens"].as_u64(), value["usage"]["completion_tokens"].as_u64()),
    };
    Ok(Answer { text: text.to_string(), input_tokens: input.unwrap_or(0), output_tokens: output.unwrap_or(0) })
}

/// The server's own words for what went wrong, if it gave any.
fn error_words(body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let found = value["error"]["message"].as_str().or_else(|| value["error"].as_str()).or_else(|| value["message"].as_str());
    found.map(str::to_string).unwrap_or_else(|| body.chars().take(160).collect())
}

/// Tidies what a model wrote so it can be put in the file at the cursor: no code fence around it, no copy of what
/// follows the cursor, no stray blank ends. None if nothing is left.
pub fn clean(raw: &str, ctx: &Context) -> Option<String> {
    let mut text = raw.replace("\r\n", "\n");
    // A fenced block, which models add whatever they're told.
    let trimmed = text.trim_start_matches('\n');
    if let Some(rest) = trimmed.strip_prefix("```") {
        let body = rest.split_once('\n').map_or("", |(_, body)| body);
        text = body.split("\n```").next().unwrap_or(body).to_string();
    }
    // Text up to the cursor's line that the model repeated.
    let line_start = ctx.before.rfind('\n').map_or(0, |i| i + 1);
    let typed = ctx.before[line_start..].trim_start();
    if !typed.trim().is_empty()
        && let Some(rest) = text.strip_prefix(typed)
    {
        text = rest.to_string();
    }
    // The end of the answer that is the start of what follows.
    let after = ctx.after.trim_start_matches([' ', '\t']);
    let after_line: &str = after.split('\n').next().unwrap_or("");
    if !after_line.trim().is_empty() {
        let probe = after_line.trim_end();
        let probe: String = probe.chars().take(120).collect();
        let boundaries: Vec<usize> = probe.char_indices().map(|(i, _)| i).chain(std::iter::once(probe.len())).collect();
        for &n in boundaries.iter().rev() {
            if n == 0 {
                break;
            }
            let head = &probe[..n];
            if !head.trim().is_empty() && text.trim_end().ends_with(head) {
                let keep = text.trim_end().len() - head.len();
                text.truncate(keep);
                break;
            }
        }
    }
    // Nothing left of the cursor's line to follow: a last line of the answer that is the next line already there
    // (a closing bracket, usually) is the same line twice.
    if after_line.trim().is_empty()
        && let Some(next) = ctx.after.lines().map(str::trim).find(|l| !l.is_empty())
        && let Some((head, last)) = text.trim_end().rsplit_once('\n')
        && last.trim() == next
    {
        text = head.to_string();
    }
    let text = text.trim_end().to_string();
    (!text.trim().is_empty()).then_some(text)
}

/// How much of the answer the first press of Ctrl+Right takes, in bytes: a word with the space before it.
pub fn next_word(text: &str) -> usize {
    let mut chars = text.char_indices().peekable();
    while let Some(&(_, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else {
            break;
        }
    }
    let Some(&(_, first)) = chars.peek() else { return text.len() };
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let in_word = word(first);
    while let Some(&(_, c)) = chars.peek() {
        if word(c) == in_word && !c.is_whitespace() {
            chars.next();
            if !in_word {
                break;
            }
        } else {
            break;
        }
    }
    chars.peek().map_or(text.len(), |&(i, _)| i)
}

// ---------- Asking ----------

const TIMEOUT: Duration = Duration::from_secs(20);

/// One call. Err is a failure to reach the server; Ok has the status and the body whatever it was.
fn post(plan: &Plan, timeout: Duration) -> Result<(u16, String), String> {
    let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(timeout)).max_redirects(0).build();
    let agent = ureq::Agent::new_with_config(config);
    let mut request = agent.post(&plan.url);
    for (name, value) in &plan.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let mut response = request.send(plan.body.as_bytes()).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    Ok((status, body))
}

fn chat_only() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Asks the chosen source to finish the text at the cursor. Blocks, so it's for a thread of its own.
pub fn complete(config: &Config, ctx: &Context, key: Option<&str>) -> Result<Answer, Failure> {
    complete_within(config, ctx, key, TIMEOUT)
}

pub fn complete_within(config: &Config, ctx: &Context, key: Option<&str>, timeout: Duration) -> Result<Answer, Failure> {
    run(config, plans(config, ctx, key), timeout)
}

/// A question put to the chosen source as a chat, for the next edit: `system` says what to do, `user` is the case.
pub fn chat(config: &Config, system: &str, user: &str, key: Option<&str>) -> Result<Answer, Failure> {
    let messages = json!([{"role": "system", "content": system}, {"role": "user", "content": user}]);
    let plans = match config.source {
        Source::Anthropic => {
            let mut headers = json_headers(None);
            headers.push(("x-api-key".to_string(), key.unwrap_or("").to_string()));
            headers.push(("anthropic-version".to_string(), ANTHROPIC_VERSION.to_string()));
            let body = json!({"model": config.anthropic_model, "max_tokens": 400, "system": system, "thinking": {"type": "disabled"}, "output_config": {"effort": "low"}, "messages": [{"role": "user", "content": user}]});
            vec![Plan { url: join(&config.anthropic_url, "/v1/messages"), headers, body: body.to_string(), reply: Reply::Messages }]
        }
        Source::Local if config.local_kind == LocalKind::Ollama => {
            let body = json!({"model": config.local_model, "messages": messages, "stream": false, "options": {"num_predict": 400, "temperature": 0.1}});
            vec![Plan { url: join(&config.local_url, "/api/chat"), headers: json_headers(None), body: body.to_string(), reply: Reply::OllamaChat }]
        }
        Source::Local | Source::OpenAi => {
            let (base, model, key) = if config.source == Source::Local { (&config.local_url, &config.local_model, None) } else { (&config.openai_url, &config.openai_model, key) };
            let body = json!({"model": model, "messages": messages, "max_tokens": 400, "temperature": 0.1, "stream": false});
            vec![Plan { url: join(base, "/v1/chat/completions"), headers: json_headers(key), body: body.to_string(), reply: Reply::Chat }]
        }
    };
    run(config, plans, TIMEOUT)
}

fn run(config: &Config, mut plans: Vec<Plan>, timeout: Duration) -> Result<Answer, Failure> {
    // A server that has no suffix on /completions was found once; it goes straight to chat from then on.
    if plans.len() > 1 && chat_only().lock().is_ok_and(|set| set.contains(&config.openai_url)) {
        plans.remove(0);
    }
    let last = plans.len() - 1;
    for (index, plan) in plans.iter().enumerate() {
        let (status, body) = post(plan, timeout).map_err(|e| Failure::new(Why::NoServer, format!("{} ({e})", host_of(&plan.url))))?;
        match status {
            200..=299 => {
                let answer = read_reply(plan.reply, &body).map_err(|e| Failure::new(Why::Refused, e))?;
                return Ok(answer);
            }
            401 | 403 => return Err(Failure::new(Why::BadKey, error_words(&body))),
            429 => return Err(Failure::new(Why::RateLimit, error_words(&body))),
            // The server doesn't know fill-in-the-middle on /completions: chat with the marker instead.
            400 | 404 | 405 | 422 | 501 if index < last => {
                if let Ok(mut set) = chat_only().lock() {
                    set.insert(config.openai_url.clone());
                }
            }
            _ => return Err(Failure::new(Why::Refused, format!("{status}: {}", error_words(&body)))),
        }
    }
    Err(Failure::new(Why::Refused, ""))
}

// ---------- Files it must not be used on ----------

/// Whether a file's name says it holds secrets: environment files, keys, certificates, password stores.
pub fn looks_secret(name: &str) -> bool {
    let lower = name.to_lowercase();
    let stem_is = |words: &[&str]| words.iter().any(|w| lower == *w || lower.starts_with(&format!("{w}.")));
    lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".env")
        || [".pem", ".key", ".pfx", ".p12", ".jks", ".keystore", ".kdbx", ".gpg", ".asc", ".ppk", ".crt", ".cer"].iter().any(|e| lower.ends_with(e))
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || lower.starts_with("id_ecdsa")
        || lower.starts_with("id_dsa")
        || stem_is(&["credentials", "secrets", "secret", ".npmrc", ".netrc", ".pypirc", ".htpasswd"])
}

/// The folder a file's project is rooted in: the nearest one up from it that holds `.git`, or else its own folder.
pub fn project_of(file: &std::path::Path) -> Option<std::path::PathBuf> {
    let start = file.parent()?;
    start.ancestors().find(|dir| dir.join(".git").exists()).or(Some(start)).map(|d| d.to_path_buf())
}

/// Whether Git ignores the file, found once and remembered.
pub fn git_ignores(file: &std::path::Path) -> bool {
    static KNOWN: OnceLock<Mutex<HashMap<std::path::PathBuf, bool>>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&found) = known.lock().ok().and_then(|k| k.get(file).copied()).as_ref() {
        return found;
    }
    let found = crate::env_file::ignored_by_git(file).unwrap_or(false);
    if let Ok(mut known) = known.lock() {
        known.insert(file.to_path_buf(), found);
    }
    found
}

// ---------- Tokens used today ----------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub day: String,
    pub input: u64,
    pub output: u64,
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn usage_cell() -> &'static Mutex<Usage> {
    static CELL: OnceLock<Mutex<Usage>> = OnceLock::new();
    CELL.get_or_init(|| {
        let loaded = crate::settings::data_folder().and_then(|d| std::fs::read_to_string(d.join("ai-completion-usage.txt")).ok()).and_then(|t| {
            let mut parts = t.split_whitespace();
            Some(Usage { day: parts.next()?.to_string(), input: parts.next()?.parse().ok()?, output: parts.next()?.parse().ok()? })
        });
        Mutex::new(loaded.unwrap_or_default())
    })
}

/// Counts tokens for the paid sources (the local one costs nothing to count).
pub fn add_usage(input: u64, output: u64) {
    let Ok(mut usage) = usage_cell().lock() else { return };
    if usage.day != today() {
        *usage = Usage { day: today(), input: 0, output: 0 };
    }
    usage.input += input;
    usage.output += output;
    if let Some(dir) = crate::settings::data_folder() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("ai-completion-usage.txt"), format!("{} {} {}\n", usage.day, usage.input, usage.output));
    }
}

pub fn usage_today() -> Usage {
    let usage = usage_cell().lock().map(|u| u.clone()).unwrap_or_default();
    if usage.day == today() { usage } else { Usage { day: today(), input: 0, output: 0 } }
}

/// "12,345 tokens in, 678 out today, about $0.01", for the settings and the status bar.
pub fn usage_words(config: &Config) -> String {
    let usage = usage_today();
    let counts = crate::usage_logs::Counts { input: usage.input, output: usage.output, ..Default::default() };
    let cost = (config.source == Source::Anthropic).then(|| crate::usage_prices::table().cost(&config.anthropic_model, counts)).flatten();
    match cost {
        Some(cost) => crate::i18n::tf!("Today: {} tokens in, {} out, about {}", usage.input, usage.output, crate::usage_prices::dollars(cost)),
        None => crate::i18n::tf!("Today: {} tokens in, {} out", usage.input, usage.output),
    }
}

// ---------- Finding a local server ----------

/// A running local server and the models it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: LocalKind,
    pub url: String,
    pub models: Vec<String>,
}

fn get(url: &str, timeout: Duration) -> Option<String> {
    let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(timeout)).max_redirects(0).build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent.get(url).header("User-Agent", "Limoniter").call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.body_mut().read_to_string().ok()
}

/// The models a server of this kind lists, or None if nothing of that kind answers there.
pub fn models_at(kind: LocalKind, base: &str, timeout: Duration) -> Option<Vec<String>> {
    let path = if kind == LocalKind::Ollama { "/api/tags" } else { "/v1/models" };
    let body = get(&join(base, path), timeout)?;
    let value: Value = serde_json::from_str(&body).ok()?;
    let list = if kind == LocalKind::Ollama { value["models"].as_array()? } else { value["data"].as_array()? };
    Some(list.iter().filter_map(|m| m[if kind == LocalKind::Ollama { "name" } else { "id" }].as_str().map(str::to_string)).collect())
}

/// Looks for each kind of local server at its usual address.
pub fn find_local(timeout: Duration) -> Vec<Found> {
    LocalKind::ALL.into_iter().filter_map(|kind| models_at(kind, kind.default_url(), timeout).map(|models| Found { kind, url: kind.default_url().to_string(), models })).collect()
}

/// The model to pick from a list: one made for code, if any.
pub fn best_model(models: &[String]) -> Option<String> {
    let codey = |m: &&String| {
        let lower = m.to_lowercase();
        ["coder", "code", "starcoder", "codestral", "deepseek", "granite-code"].iter().any(|w| lower.contains(w)) && !lower.contains("embed")
    };
    models.iter().find(codey).or_else(|| models.first()).cloned()
}

// ---------- Remembering answers ----------

/// Answers kept for the same spot, so going back over text asks nothing.
#[derive(Default)]
pub struct Cache {
    items: HashMap<u64, Option<String>>,
    order: Vec<u64>,
}

const CACHE_SIZE: usize = 64;

pub fn cache_key(config: &Config, ctx: &Context) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (config.source as u8).hash(&mut hasher);
    config.model().hash(&mut hasher);
    ctx.name.hash(&mut hasher);
    cut_before(&ctx.before, 4_000).hash(&mut hasher);
    cut_after(&ctx.after, 1_000).hash(&mut hasher);
    hasher.finish()
}

impl Cache {
    pub fn get(&self, key: u64) -> Option<Option<String>> {
        self.items.get(&key).cloned()
    }

    pub fn put(&mut self, key: u64, text: Option<String>) {
        if self.items.insert(key, text).is_none() {
            self.order.push(key);
            if self.order.len() > CACHE_SIZE {
                let old = self.order.remove(0);
                self.items.remove(&old);
            }
        }
    }
}

#[cfg(test)]
#[path = "ghost_tests.rs"]
mod tests;

/// The fake server the other modules' tests use too.
#[cfg(test)]
pub mod tests_support {
    pub use super::tests::{serve, serve_with};
}
