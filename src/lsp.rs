//! Talking to language servers: the Language Server Protocol, JSON-RPC messages with a Content-Length header,
//! over a server's standard input and output. A server is started for a language and a project folder, told about
//! the files open in it and their changes, and asked for completion, hover, definitions, uses and renames; what it
//! says about problems comes as it likes.
//!
//! Positions are lines and UTF-16 code units, as the protocol has them by default; the editor works in characters,
//! so they're turned one into the other on the way.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// A language and the command that starts its server, as Settings has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSetting {
    pub language: String,
    pub command: String,
}

/// The servers Limoniter knows to look for: the language as the highlighter names it, and the command.
pub fn usual_servers() -> Vec<ServerSetting> {
    [
        ("Rust", "rust-analyzer"),
        ("C", "clangd"),
        ("C++", "clangd"),
        ("Python", "pylsp"),
        ("JavaScript", "typescript-language-server --stdio"),
        ("TypeScript", "typescript-language-server --stdio"),
        // JSX and TSX have grammars of their own; the same server looks after them.
        ("JavaScript (Babel)", "typescript-language-server --stdio"),
        ("TypeScriptReact", "typescript-language-server --stdio"),
        ("Go", "gopls"),
        ("Java", "jdtls"),
        ("Lua", "lua-language-server"),
        ("Bourne Again Shell (bash)", "bash-language-server start"),
        // R's languageserver package, run by R itself.
        ("R", "R --slave -e languageserver::run()"),
        ("PHP", "intelephense --stdio"),
    ]
    .iter()
    .map(|(language, command)| ServerSetting { language: language.to_string(), command: command.to_string() })
    .collect()
}

/// A second server for the same language, tried when the usual one isn't installed but this one is: Phpactor, for
/// PHP, which is installed with Composer rather than npm. The command is given back whole.
pub fn alternative(command: &str) -> Option<&'static str> {
    match command.split_whitespace().next()? {
        "intelephense" => Some("phpactor language-server"),
        _ => None,
    }
}

/// The command that starts ESLint's language server, which runs beside a language's usual server.
pub const ESLINT_COMMAND: &str = "vscode-eslint-language-server --stdio";

/// Whether a language is one ESLint looks after: JavaScript and TypeScript, with their JSX forms.
pub fn eslint_language(language: &str) -> bool {
    matches!(language, "JavaScript" | "TypeScript" | "JavaScript (Babel)" | "TypeScriptReact")
}

/// Whether ESLint has been set up for a file: an ESLint configuration in its folder or any above it, as far up
/// as the project goes (`package.json` counts when it has an "eslintConfig" in it).
pub fn eslint_configured(path: &Path) -> bool {
    let top = root_for(path);
    let names = [
        ".eslintrc", ".eslintrc.js", ".eslintrc.cjs", ".eslintrc.mjs", ".eslintrc.json", ".eslintrc.yaml", ".eslintrc.yml", "eslint.config.js", "eslint.config.mjs",
        "eslint.config.cjs", "eslint.config.ts", "eslint.config.mts", "eslint.config.cts",
    ];
    let mut folder = path.parent();
    while let Some(here) = folder {
        if names.iter().any(|n| here.join(n).is_file()) || std::fs::read_to_string(here.join("package.json")).is_ok_and(|t| t.contains("\"eslintConfig\"")) {
            return true;
        }
        if here == top {
            break;
        }
        folder = here.parent();
    }
    false
}

/// The line of what a program said on its way out that says why it stopped. A Node.js program that crashes ends
/// with the error's own line ("TypeError: …"), the stack under it ("    at …") and then only "Node.js v19.8.1":
/// the error line is the one wanted, not the last.
pub fn why_from(lines: &[String]) -> String {
    let said: Vec<&str> = lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let noise = |l: &str| l.starts_with("at ") || l.starts_with("Node.js v") || l == "^" || l.chars().all(|c| c == '^' || c == ' ');
    let error = |l: &str| {
        let head = l.split(':').next().unwrap_or("");
        l.starts_with("FATAL ERROR") || l.starts_with("Uncaught ") || (!head.contains(' ') && (head.ends_with("Error") || head.ends_with("Exception")))
    };
    if let Some(line) = said.iter().rev().find(|l| error(l)) {
        return (*line).to_string();
    }
    said.iter().rev().find(|l| !noise(l)).or(said.last()).map(|l| (*l).to_string()).unwrap_or_default()
}

/// The settings ESLint's server asks for (`workspace/configuration`), as VS Code's ESLint extension would give them.
pub fn eslint_settings(root: &Path) -> Value {
    let name = root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    json!({ "eslint": {
        "validate": "on",
        "run": "onType",
        "workingDirectory": { "mode": "location" },
        "format": false,
        "quiet": false,
        "onIgnoredFiles": "off",
        "options": {},
        "rulesCustomizations": [],
        "packageManager": "npm",
        "nodePath": null,
        "useESLintClass": false,
        "experimental": {},
        "problems": { "shortenToSingleLine": false },
        "codeAction": { "disableRuleComment": { "enable": true, "location": "separateLine" }, "showDocumentation": { "enable": true } },
        "codeActionOnSave": { "mode": "all" },
        "workspaceFolder": { "uri": uri(root), "name": name },
    } })
}

/// How a server's program is installed, by its name: the command, run in a terminal, and the program it needs
/// (rustup, npm and the like). None where there's no one way.
pub fn install_command(program: &str) -> Option<(String, &'static str)> {
    let python = if cfg!(windows) { "py" } else { "python3" };
    let (command, needs): (String, &'static str) = match program {
        "rust-analyzer" => ("rustup component add rust-analyzer".into(), "rustup"),
        "pylsp" if on_path("pipx") => ("pipx install \"python-lsp-server[all]\"".into(), "pipx"),
        "pylsp" => (format!("{python} -m pip install --user \"python-lsp-server[all]\""), if cfg!(windows) { "py" } else { "python3" }),
        "typescript-language-server" => ("npm install -g typescript-language-server typescript".into(), "npm"),
        // ESLint's server comes in the package of VS Code's language servers; it's chosen for a language in Settings.
        "vscode-eslint-language-server" => ("npm install -g vscode-langservers-extracted".into(), "npm"),
        "bash-language-server" => ("npm install -g bash-language-server".into(), "npm"),
        "intelephense" => ("npm install -g intelephense".into(), "npm"),
        "phpactor" => ("composer global require phpactor/phpactor".into(), "composer"),
        "gopls" => ("go install golang.org/x/tools/gopls@latest".into(), "go"),
        "clangd" if cfg!(windows) => ("winget install LLVM.LLVM".into(), "winget"),
        "clangd" if cfg!(target_os = "macos") => ("xcode-select --install".into(), "xcode-select"),
        "clangd" => ("sudo apt install clangd".into(), "apt"),
        // CRAN is named, since R run this way can't ask which mirror to use.
        "R" => ("R -e \"install.packages('languageserver', repos = 'https://cloud.r-project.org')\"".into(), "R"),
        "lua-language-server" if cfg!(windows) => ("winget install LuaLS.lua-language-server".into(), "winget"),
        "lua-language-server" | "jdtls" if cfg!(target_os = "macos") => (format!("brew install {program}"), "brew"),
        _ => return None,
    };
    on_path(needs).then_some((command, needs))
}

/// Whether a server's command can be run: its program is on the PATH, and for R's languageserver, R has the
/// package (which R is asked, so this takes a moment).
pub fn server_installed(command: &str) -> bool {
    let words = crate::emulators::split_options(command);
    let program = words.first().map_or("", String::as_str);
    if !on_path(program) {
        return false;
    }
    if program == "R" && command.contains("languageserver::") {
        return crate::platform::command(if cfg!(windows) { "Rscript.exe" } else { "Rscript" })
            .args(["-e", "quit(status = if (requireNamespace('languageserver', quietly = TRUE)) 0 else 1)"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
    }
    true
}

/// Whether a program can be found, as a server's command would be: on the PATH, or where the PATH has since been
/// changed to, or in the usual places programs are installed to.
pub fn on_path(program: &str) -> bool {
    crate::program_search::find(program).is_some()
}

/// A file's address as the protocol names it.
pub fn uri(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = full.to_string_lossy().replace('\\', "/");
    // Windows' long forms, as canonicalize gives them: \\?\C:\x is C:\x, and \\?\UNC\server\share is \\server\share.
    // Left in, `file:////?/C:/x` is an address no server can read (Intelephense fails to start on it).
    let text = if let Some(rest) = text.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = text.strip_prefix("//?/") {
        rest.to_string()
    } else {
        text
    };
    let encoded: String = text.chars().map(|c| match c {
        ' ' => "%20".to_string(),
        '#' => "%23".to_string(),
        '%' => "%25".to_string(),
        c => c.to_string(),
    }).collect();
    // A share on another machine names it as the address's host: file://server/share.
    if encoded.starts_with("//") {
        format!("file:{encoded}")
    } else if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// A file's path from its address.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut decoded = String::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 1 && let Ok(b) = u8::from_str_radix(std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?, 16) {
            decoded.push(char::from(b));
            i += 3;
        } else {
            decoded.push(char::from(bytes[i]));
            i += 1;
        }
    }
    // file://server/share is the share \\server\share.
    if !decoded.is_empty() && !decoded.starts_with('/') && !decoded.as_bytes().get(1).is_some_and(|b| *b == b':') {
        decoded.insert_str(0, "//");
    }
    // file:///C:/x is C:\x on Windows.
    if decoded.len() > 3 && decoded.as_bytes()[0] == b'/' && decoded.as_bytes()[2] == b':' {
        decoded.remove(0);
    }
    if cfg!(windows) {
        decoded = decoded.replace('/', "\\");
    }
    Some(PathBuf::from(decoded))
}

/// A column in characters as UTF-16 code units, on a line.
pub fn to_utf16(line: &str, col: usize) -> usize {
    line.chars().take(col).map(char::len_utf16).sum()
}

/// A column in UTF-16 code units as characters.
pub fn from_utf16(line: &str, units: usize) -> usize {
    let mut count = 0;
    for (i, c) in line.chars().enumerate() {
        if count >= units {
            return i;
        }
        count += c.len_utf16();
    }
    line.chars().count()
}

/// A language server running.
pub struct Server {
    pub name: String,
    pub root: PathBuf,
    writer: Box<dyn Write + Send>,
    incoming: Receiver<Value>,
    next_id: i64,
    /// What the server said it can do, once it's said.
    pub capabilities: Option<Value>,
    initialize_id: i64,
    child: Option<std::process::Child>,
    /// Messages that came while waiting for a particular answer, to be dealt with after.
    pub waiting: Vec<Value>,
    /// The last lines the server wrote of its troubles, to say why if it ends.
    complaints: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    /// Set when its program has ended: it's not talked to again.
    pub dead: bool,
    /// Its settings, as VS Code's settings.json would give them ({"python": {"pythonPath": …}}): sent once it's
    /// said hello, and given back section by section when it asks (`workspace/configuration`).
    settings: Value,
}

impl Server {
    /// Starts a server's program in a folder, and says hello.
    pub fn start(command: &str, root: &Path) -> Result<Server, String> {
        let parts = crate::emulators::split_options(command);
        let (program, args) = parts.split_first().ok_or(crate::i18n::tr("No command for the language server."))?;
        // Started by its whole path when it's found outside the PATH Limoniter has.
        let whole = crate::program_search::find(program).map_or_else(|| program.clone(), |p| p.to_string_lossy().into_owned());
        let mut child = crate::platform::command(whole)
            .args(args)
            .current_dir(root)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| crate::i18n::tf!("The language server {program} couldn't be started: {e}"))?;
        let stdin = child.stdin.take().ok_or(crate::i18n::tr("No way to talk to the language server."))?;
        let stdout = child.stdout.take().ok_or(crate::i18n::tr("No way to hear the language server."))?;
        let mut server = Server::over(program.clone(), root.to_path_buf(), Box::new(stdin), stdout);
        if let Some(stderr) = child.stderr.take() {
            let kept = server.complaints.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Ok(mut kept) = kept.lock() {
                        kept.push(line);
                        let extra = kept.len().saturating_sub(20);
                        kept.drain(..extra);
                    }
                }
            });
        }
        server.child = Some(child);
        Ok(server)
    }

    /// Talks to a server over any two streams: its input and its output.
    pub fn over(name: String, root: PathBuf, writer: Box<dyn Write + Send>, reader: impl Read + Send + 'static) -> Server {
        let (send, incoming) = channel();
        std::thread::spawn(move || read_messages(reader, &send));
        let mut server = Server { name, root, writer, incoming, next_id: 1, capabilities: None, initialize_id: 0, child: None, waiting: Vec::new(), complaints: Default::default(), dead: false, settings: Value::Null };
        let root_uri = uri(&server.root);
        let capabilities = json!({
            "textDocument": {
                "synchronization": { "didSave": false },
                "completion": { "completionItem": { "snippetSupport": false } },
                "hover": { "contentFormat": ["plaintext", "markdown"] },
                "definition": {},
                "references": {},
                "rename": {},
                "publishDiagnostics": {},
                "formatting": {},
                "codeAction": {
                    "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["", "quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"] } },
                    "resolveSupport": { "properties": ["edit"] }
                },
                "signatureHelp": { "signatureInformation": { "parameterInformation": { "labelOffsetSupport": true } } },
                "inlayHint": { "resolveSupport": { "properties": ["tooltip", "location"] } },
                "semanticTokens": {
                    "requests": { "range": true, "full": { "delta": true } },
                    "tokenTypes": ["namespace", "type", "class", "enum", "interface", "struct", "typeParameter", "parameter", "variable", "property", "enumMember", "event", "function", "method", "macro", "keyword", "modifier", "comment", "string", "number", "regexp", "operator", "decorator"],
                    "tokenModifiers": ["declaration", "definition", "readonly", "static", "deprecated", "abstract", "async", "modification", "documentation", "defaultLibrary"],
                    "formats": ["relative"]
                },
                "documentSymbol": { "hierarchicalDocumentSymbolSupport": true }
            },
            "workspace": { "applyEdit": true, "workspaceEdit": { "documentChanges": true }, "configuration": true, "didChangeConfiguration": {}, "inlayHint": { "refreshSupport": true }, "semanticTokens": { "refreshSupport": true } },
            "general": { "positionEncodings": ["utf-16"] }
        });
        server.initialize_id = server.request("initialize", json!({ "processId": std::process::id(), "rootUri": root_uri, "capabilities": capabilities, "clientInfo": { "name": "Limoniter" } }));
        server
    }

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        let _ = self.writer.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        let _ = self.writer.flush();
    }

    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// What's come in since last time, initialising on the way when the server answers hello.
    pub fn poll(&mut self) -> Vec<Value> {
        let mut out = std::mem::take(&mut self.waiting);
        while let Ok(message) = self.incoming.try_recv() {
            out.push(message);
        }
        out.retain(|message| self.handle_own(message));
        out
    }

    /// Deals with what's the client's own business: the answer to initialize, and requests from the server, which
    /// are answered with nothing. False if it's dealt with.
    fn handle_own(&mut self, message: &Value) -> bool {
        if message.get("id").and_then(Value::as_i64) == Some(self.initialize_id) && message.get("method").is_none() {
            // It couldn't start: saying `initialized` to it now would only make it crash. What it said is why.
            if let Some(error) = message.get("error") {
                let why = error.get("message").and_then(Value::as_str).unwrap_or("it refused to start").to_string();
                if let Ok(mut kept) = self.complaints.lock() {
                    kept.push(why);
                }
                if let Some(child) = self.child.as_mut() {
                    let _ = child.kill();
                }
                return false;
            }
            self.capabilities = Some(message.pointer("/result/capabilities").cloned().unwrap_or(Value::Null));
            self.notify("initialized", json!({}));
            if !self.settings.is_null() {
                let settings = self.settings.clone();
                self.notify("workspace/didChangeConfiguration", json!({ "settings": settings }));
            }
            return false;
        }
        // Its settings, a section at a time ("python", "python.analysis"), from those it's been given.
        if message.get("method").and_then(Value::as_str) == Some("workspace/configuration")
            && let Some(id) = message.get("id").cloned()
        {
            let items = message.pointer("/params/items").and_then(Value::as_array).cloned().unwrap_or_default();
            let answers: Vec<Value> = items.iter().map(|item| {
                let section = item.get("section").and_then(Value::as_str).unwrap_or("");
                let pointer = if section.is_empty() { String::new() } else { format!("/{}", section.replace('.', "/")) };
                self.settings.pointer(&pointer).cloned().unwrap_or(Value::Null)
            }).collect();
            self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": answers }));
            return false;
        }
        // So is an edit the server asks to have made, and its asking for the hints again.
        if matches!(message.get("method").and_then(Value::as_str), Some("workspace/applyEdit" | "workspace/inlayHint/refresh" | "workspace/semanticTokens/refresh")) {
            return true;
        }
        if let (Some(id), Some(_)) = (message.get("id"), message.get("method")) {
            let id = id.clone();
            self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": Value::Null }));
            return false;
        }
        true
    }

    /// Gives the server its settings: now, if it's ready for them, or once it's said hello.
    pub fn set_settings(&mut self, settings: Value) {
        self.settings = settings;
        if self.ready() {
            let settings = self.settings.clone();
            self.notify("workspace/didChangeConfiguration", json!({ "settings": settings }));
        }
    }

    /// Whether its program has ended, and if so, the last thing it said of why.
    pub fn ended(&mut self) -> Option<String> {
        let child = self.child.as_mut()?;
        child.try_wait().ok().flatten()?;
        // A moment for what it last said to be read.
        std::thread::sleep(Duration::from_millis(50));
        Some(self.complaints.lock().map(|k| why_from(&k)).unwrap_or_default())
    }

    /// The last things the program said on its error output (up to 20 lines), for the Output panel.
    pub fn last_words(&self) -> Vec<String> {
        self.complaints.lock().map(|k| k.clone()).unwrap_or_default()
    }

    /// Answers a request the server made.
    pub fn respond(&mut self, id: Value, result: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    /// Whether the server said it can do something, by its capability's name (formattingProvider and the rest).
    pub fn can(&self, capability: &str) -> bool {
        self.capabilities.as_ref().and_then(|c| c.get(capability)).is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
    }

    /// What a server said about one capability (a place in its answer to initialize, as a JSON pointer).
    pub fn capability(&self, pointer: &str) -> Option<&Value> {
        self.capabilities.as_ref()?.pointer(pointer).filter(|v| !v.is_null() && **v != Value::Bool(false))
    }

    pub fn ready(&self) -> bool {
        self.capabilities.is_some()
    }

    /// Waits for the answer to a request, up to `wait`, keeping everything else that comes for later.
    pub fn wait_for(&mut self, id: i64, wait: Duration) -> Option<Value> {
        let began = Instant::now();
        loop {
            for message in self.poll() {
                if message.get("id").and_then(Value::as_i64) == Some(id) && message.get("method").is_none() {
                    // Whatever else came stays for the next poll.
                    return Some(message.get("result").cloned().unwrap_or(Value::Null));
                }
                self.waiting.push(message);
            }
            if began.elapsed() > wait {
                return None;
            }
            match self.incoming.recv_timeout(Duration::from_millis(20)) {
                Ok(message) => self.waiting.push(message),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// Waits until the server has said hello back.
    #[cfg(test)]
    pub fn wait_ready(&mut self, wait: Duration) -> bool {
        let began = Instant::now();
        while !self.ready() && began.elapsed() < wait {
            let came = self.poll();
            self.waiting.extend(came);
            if !self.ready() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        self.ready()
    }

    pub fn did_open(&mut self, path: &Path, language: &str, version: u64, text: &str) {
        self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri(path), "languageId": language_id(language), "version": version, "text": text } }));
    }

    pub fn did_change(&mut self, path: &Path, version: u64, text: &str) {
        self.notify("textDocument/didChange", json!({ "textDocument": { "uri": uri(path), "version": version }, "contentChanges": [{ "text": text }] }));
    }

    pub fn did_close(&mut self, path: &Path) {
        self.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri(path) } }));
    }

    /// Asks about a place in a file: completion, hover, definition or references.
    pub fn at(&mut self, method: &str, path: &Path, line: usize, units: usize) -> i64 {
        let mut params = json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": units } });
        if method == "textDocument/references" {
            params["context"] = json!({ "includeDeclaration": true });
        }
        self.request(method, params)
    }

    pub fn rename(&mut self, path: &Path, line: usize, units: usize, new_name: &str) -> i64 {
        self.request("textDocument/rename", json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": units }, "newName": new_name }))
    }

    /// Says goodbye and stops it.
    pub fn stop(&mut self) {
        let id = self.request("shutdown", Value::Null);
        let _ = self.wait_for(id, Duration::from_millis(500));
        self.notify("exit", Value::Null);
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The protocol's name for a language.
pub fn language_id(language: &str) -> String {
    if let Some(id) = crate::vsix::language_id(language) {
        return id;
    }
    match language {
        "C++" => "cpp".into(),
        "C#" => "csharp".into(),
        "Bourne Again Shell (bash)" => "shellscript".into(),
        // JSX has a grammar of its own here, and an id of its own for servers.
        "JavaScript (Babel)" => "javascriptreact".into(),
        other => other.to_ascii_lowercase(),
    }
}

/// Reads messages until the stream ends: headers, a blank line, and Content-Length bytes of JSON.
pub(crate) fn read_messages(reader: impl Read, send: &Sender<Value>) {
    let mut reader = BufReader::new(reader);
    loop {
        let mut length = None;
        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let header = header.trim();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("Content-Length:") {
                length = value.trim().parse::<usize>().ok();
            }
        }
        let Some(length) = length else {
            continue;
        };
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        if let Ok(message) = serde_json::from_slice::<Value>(&body)
            && send.send(message).is_err()
        {
            return;
        }
    }
}

/// A place a server named: a file, and a line and character column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    /// In UTF-16 units, to be turned into characters against the line.
    pub units: usize,
}

/// The places in a definition or references answer: a Location, a list of them, or LocationLinks.
pub fn locations(result: &Value) -> Vec<Location> {
    let one = |v: &Value| -> Option<Location> {
        let uri = v.get("uri").or_else(|| v.get("targetUri"))?.as_str()?;
        let range = v.get("range").or_else(|| v.get("targetSelectionRange"))?;
        Some(Location { path: path_of(uri)?, line: range.pointer("/start/line")?.as_u64()? as usize, units: range.pointer("/start/character")?.as_u64()? as usize })
    };
    match result {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        Value::Object(_) => one(result).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The words a completion answer offers: each item's text to put in, best first as the server sorted them.
pub fn completion_words(result: &Value) -> Vec<String> {
    let items = result.get("items").unwrap_or(result).as_array().cloned().unwrap_or_default();
    let mut sorted: Vec<(String, String)> = items
        .iter()
        .filter_map(|item| {
            let text = item.pointer("/textEdit/newText").or_else(|| item.get("insertText")).or_else(|| item.get("label"))?.as_str()?.to_string();
            let sort = item.get("sortText").and_then(Value::as_str).unwrap_or(&text).to_string();
            Some((sort, text))
        })
        .collect();
    sorted.sort();
    let mut words: Vec<String> = sorted.into_iter().map(|(_, text)| text).collect();
    words.dedup();
    words.truncate(60);
    words
}

/// A hover answer as plain text.
pub fn hover_text(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    let text = match contents {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p.as_str().map(str::to_string).or_else(|| p.get("value").and_then(Value::as_str).map(str::to_string))).collect::<Vec<_>>().join("\n"),
        Value::Object(_) => contents.get("value")?.as_str()?.to_string(),
        _ => return None,
    };
    // Markdown's code fences go; the rest reads well enough as it is.
    let text: String = text.lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n");
    let text = text.trim().to_string();
    (!text.is_empty()).then(|| text.chars().take(1500).collect())
}

/// The problems in a publishDiagnostics notification: the file, and each problem's line and words.
pub fn diagnostics(message: &Value) -> Option<(PathBuf, Vec<(usize, String)>)> {
    let params = message.get("params")?;
    let path = path_of(params.get("uri")?.as_str()?)?;
    let list = params.get("diagnostics")?.as_array()?;
    let problems = list
        .iter()
        .filter(|d| d.get("severity").and_then(Value::as_u64).is_none_or(|s| s <= 2))
        .filter_map(|d| {
            let line = d.pointer("/range/start/line")?.as_u64()? as usize;
            let words = d.get("message")?.as_str()?.lines().next().unwrap_or("").to_string();
            let source = d.get("source").and_then(Value::as_str).map(|s| format!(" ({s})")).unwrap_or_default();
            Some((line, format!("{words}{source}")))
        })
        .collect();
    Some((path, problems))
}

/// Text edits, as formatting answers: (line, from, to, text) with the columns in UTF-16.
pub fn text_edits(result: &Value) -> Vec<(usize, usize, usize, usize, String)> {
    result
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    Some((
                        e.pointer("/range/start/line")?.as_u64()? as usize,
                        e.pointer("/range/start/character")?.as_u64()? as usize,
                        e.pointer("/range/end/line")?.as_u64()? as usize,
                        e.pointer("/range/end/character")?.as_u64()? as usize,
                        e.get("newText")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The fixes and refactorings a server offers: each one's title, and the action (or bare command) itself.
pub fn code_actions(result: &Value) -> Vec<(String, Value)> {
    result.as_array().map(|list| list.iter().filter_map(|a| Some((a.get("title")?.as_str()?.to_string(), a.clone()))).collect()).unwrap_or_default()
}

/// The signature being typed: its words, and where in them (by character) the parameter being typed is.
pub fn signature(result: &Value) -> Option<(String, Option<(usize, usize)>)> {
    let signatures = result.get("signatures")?.as_array()?;
    let which = result.get("activeSignature").and_then(Value::as_u64).unwrap_or(0) as usize;
    let chosen = signatures.get(which).or_else(|| signatures.first())?;
    let label = chosen.get("label")?.as_str()?.to_string();
    let active = chosen.get("activeParameter").or_else(|| result.get("activeParameter")).and_then(Value::as_u64).unwrap_or(0) as usize;
    let range = chosen.get("parameters").and_then(Value::as_array).and_then(|p| p.get(active)).and_then(|p| match p.get("label") {
        Some(Value::String(text)) => label.find(text.as_str()).map(|at| (label[..at].chars().count(), label[..at].chars().count() + text.chars().count())),
        // [start, end] in UTF-16 units of the label.
        Some(Value::Array(pair)) => {
            let (a, b) = (pair.first()?.as_u64()? as usize, pair.get(1)?.as_u64()? as usize);
            Some((from_utf16(&label, a), from_utf16(&label, b)))
        }
        _ => None,
    });
    Some((label, range))
}

/// The edits in a rename's answer: for each file, its changes as (line, from, to, text), the columns in UTF-16.
pub fn workspace_edits(result: &Value) -> Vec<(PathBuf, Vec<(usize, usize, usize, usize, String)>)> {
    let mut out: Vec<(PathBuf, Vec<(usize, usize, usize, usize, String)>)> = Vec::new();
    let edit_of = |e: &Value| -> Option<(usize, usize, usize, usize, String)> {
        Some((
            e.pointer("/range/start/line")?.as_u64()? as usize,
            e.pointer("/range/start/character")?.as_u64()? as usize,
            e.pointer("/range/end/line")?.as_u64()? as usize,
            e.pointer("/range/end/character")?.as_u64()? as usize,
            e.get("newText")?.as_str()?.to_string(),
        ))
    };
    if let Some(changes) = result.get("changes").and_then(Value::as_object) {
        for (uri, edits) in changes {
            if let Some(path) = path_of(uri) {
                out.push((path, edits.as_array().map(|list| list.iter().filter_map(edit_of).collect()).unwrap_or_default()));
            }
        }
    }
    if let Some(documents) = result.get("documentChanges").and_then(Value::as_array) {
        for document in documents {
            if let (Some(uri), Some(edits)) = (document.pointer("/textDocument/uri").and_then(Value::as_str), document.get("edits").and_then(Value::as_array))
                && let Some(path) = path_of(uri)
            {
                out.push((path, edits.iter().filter_map(edit_of).collect()));
            }
        }
    }
    out
}

/// The folder a server starts in: the nearest above the file with a project's own file (Cargo.toml, .git and
/// the like), or the file's own.
pub fn root_for(path: &Path) -> PathBuf {
    let start = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let marks = ["Cargo.toml", ".git", "package.json", "go.mod", "pyproject.toml", "setup.py", "compile_commands.json", "CMakeLists.txt", "Makefile", "composer.json", "DESCRIPTION"];
    let mut folder = Some(start.as_path());
    while let Some(here) = folder {
        if marks.iter().any(|m| here.join(m).exists()) {
            return here.to_path_buf();
        }
        folder = here.parent();
    }
    start
}

#[cfg(test)]
pub mod tests {
    #[test]
    fn php_has_two_servers_and_each_has_an_install_command() {
        assert!(usual_servers().iter().any(|s| s.language == "PHP" && s.command == "intelephense --stdio"));
        // A Node.js crash is told by its error line, not the version line Node ends with.
        let crash: Vec<String> = ["C:\\npm\\intelephense\\lib\\intelephense.js:2", "x=1", "  ^", "", "TypeError: Cannot read properties of undefined (reading 'uri')", "    at Object.go (intelephense.js:2:100)", "    at process.tick (node:internal:1:1)", "", "Node.js v19.8.1"].iter().map(|s| s.to_string()).collect();
        assert_eq!(why_from(&crash), "TypeError: Cannot read properties of undefined (reading 'uri')");
        assert_eq!(why_from(&["not installed for this toolchain".to_string()]), "not installed for this toolchain");
        assert_eq!(why_from(&["something went wrong".to_string(), "    at x".to_string(), "Node.js v20.1.0".to_string()]), "something went wrong");
        assert_eq!(why_from(&[]), "");
        assert_eq!(alternative("intelephense --stdio"), Some("phpactor language-server"));
        assert_eq!(alternative("pylsp"), None);
        // The commands are given only where what installs them is there; npm and composer may not be.
        for (program, command) in [("intelephense", "npm install -g intelephense"), ("phpactor", "composer global require phpactor/phpactor")] {
            if let Some((found, _)) = install_command(program) {
                assert_eq!(found, command);
            }
        }
    }

    use super::*;

    /// A stand-in language server in a thread: it answers initialize, sends a problem when a file is opened,
    /// and answers completion, hover, definition, references and rename with fixed answers.
    pub fn fake_server(root: &Path) -> Server {
        let (to_server_read, to_server_write) = std::io::pipe().unwrap();
        let (from_server_read, from_server_write) = std::io::pipe().unwrap();
        std::thread::spawn(move || {
            let (send, incoming) = channel();
            std::thread::spawn(move || read_messages(to_server_read, &send));
            let mut out = from_server_write;
            let mut say = |message: Value| {
                let body = message.to_string();
                let _ = out.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
                let _ = out.flush();
            };
            let mut last_text = String::new();
            let mut tokens_len = 0usize;
            while let Ok(message) = incoming.recv() {
                let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
                let id = message.get("id").cloned();
                let uri = message.pointer("/params/textDocument/uri").and_then(Value::as_str).unwrap_or("").to_string();
                let answer = match method.as_str() {
                    "initialize" => json!({ "capabilities": { "completionProvider": {}, "hoverProvider": true, "documentFormattingProvider": true, "codeActionProvider": true, "signatureHelpProvider": { "triggerCharacters": ["(", ","] }, "inlayHintProvider": true, "documentSymbolProvider": true, "semanticTokensProvider": { "legend": { "tokenTypes": ["type", "function"], "tokenModifiers": ["deprecated"] }, "full": { "delta": true }, "range": true } } }),
                    // Formatting: "let  " with two spaces becomes one, on each line.
                    "textDocument/formatting" => json!([{ "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 5 } }, "newText": "let " }]),
                    "textDocument/codeAction" => json!([
                        { "title": "Change oops to 0", "kind": "quickfix", "edit": { "changes": { uri.clone(): [{ "range": { "start": { "line": message.pointer("/params/range/start/line").cloned().unwrap_or(Value::Null), "character": 8 }, "end": { "line": message.pointer("/params/range/start/line").cloned().unwrap_or(Value::Null), "character": 12 } }, "newText": "0" }] } } },
                        { "title": "Add a comment", "kind": "refactor", "command": { "title": "Add a comment", "command": "fake.comment", "arguments": [uri.clone()] } }
                    ]),
                    "workspace/executeCommand" => {
                        // The command's change comes as an edit asked of the editor, before the answer.
                        let file = message.pointer("/params/arguments/0").cloned().unwrap_or(Value::Null);
                        let file = file.as_str().unwrap_or("").to_string();
                        say(json!({ "jsonrpc": "2.0", "id": 900, "method": "workspace/applyEdit", "params": { "edit": { "changes": { file: [{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }, "newText": "// counts\n" }] } } } }));
                        Value::Null
                    }
                    "textDocument/signatureHelp" => json!({ "signatures": [{ "label": "fn count_up(n: u32) -> u32", "parameters": [{ "label": "n: u32" }] }], "activeSignature": 0, "activeParameter": 0 }),
                    "textDocument/inlayHint" => json!([{ "position": { "line": 2, "character": 5 }, "label": [{ "value": ": " }, { "value": "u32" }], "kind": 1, "tooltip": "an unsigned number" }]),
                    // Every `count_up` or `count_more` is a function, every `u32` a type (one marked deprecated).
                    "textDocument/semanticTokens/full" | "textDocument/semanticTokens/range" | "textDocument/semanticTokens/full/delta" => {
                        let (first, last) = (message.pointer("/params/range/start/line").and_then(Value::as_u64).unwrap_or(0) as usize, message.pointer("/params/range/end/line").and_then(Value::as_u64).map_or(usize::MAX, |n| n as usize));
                        let mut data: Vec<u64> = Vec::new();
                        let (mut before_line, mut before_col) = (0usize, 0usize);
                        for (n, text) in last_text.lines().enumerate().filter(|(n, _)| *n >= first && *n <= last) {
                            let mut found: Vec<(usize, usize, u64, u64)> = Vec::new();
                            for (word, kind, mods) in [("count_up", 1, 0), ("count_more", 1, 0), ("u32", 0, 1)] {
                                found.extend(text.match_indices(word).map(|(at, w)| (at, w.len(), kind, mods)));
                            }
                            found.sort();
                            for (at, len, kind, mods) in found {
                                let (dl, dc) = if n == before_line { (0, at - before_col) } else { (n - before_line, at) };
                                data.extend([dl as u64, dc as u64, len as u64, kind, mods]);
                                (before_line, before_col) = (n, at);
                            }
                        }
                        let kept = std::mem::replace(&mut tokens_len, data.len());
                        if method == "textDocument/semanticTokens/full/delta" {
                            // What changed, as a server says it: all of the old numbers replaced by the new.
                            json!({ "resultId": "2", "edits": [{ "start": 0, "deleteCount": kept, "data": data }] })
                        } else {
                            json!({ "resultId": "1", "data": data })
                        }
                    }
                    "textDocument/documentSymbol" => {
                        let symbols: Vec<Value> = last_text.lines().enumerate().filter(|(_, l)| l.starts_with("fn ")).map(|(n, l)| json!({ "name": l, "kind": 12, "range": { "start": { "line": n, "character": 0 }, "end": { "line": n + 1, "character": 0 } }, "selectionRange": { "start": { "line": n, "character": 3 }, "end": { "line": n, "character": 8 } } })).collect();
                        json!(symbols)
                    }
                    "textDocument/didOpen" | "textDocument/didChange" => {
                        let text = message.pointer("/params/textDocument/text").or_else(|| message.pointer("/params/contentChanges/0/text")).and_then(Value::as_str).unwrap_or("");
                        last_text = text.to_string();
                        let bad: Vec<Value> = text.lines().enumerate().filter(|(_, l)| l.contains("oops")).map(|(n, _)| json!({ "range": { "start": { "line": n, "character": 0 }, "end": { "line": n, "character": 4 } }, "severity": 1, "message": "oops isn't allowed", "source": "fake" })).collect();
                        say(json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": bad } }));
                        continue;
                    }
                    "textDocument/completion" => json!({ "isIncomplete": false, "items": [{ "label": "counter", "sortText": "1" }, { "label": "count_up", "sortText": "2" }] }),
                    "textDocument/hover" => json!({ "contents": { "kind": "markdown", "value": "```rust\nfn count_up(n: u32) -> u32\n```" } }),
                    "textDocument/definition" => json!([{ "uri": uri, "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 11 } } }]),
                    "textDocument/references" => json!([{ "uri": uri, "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 11 } } }, { "uri": uri, "range": { "start": { "line": 2, "character": 8 }, "end": { "line": 2, "character": 16 } } }]),
                    "textDocument/rename" => json!({ "changes": { uri.clone(): [
                        { "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 11 } }, "newText": message.pointer("/params/newName").cloned().unwrap_or(Value::Null) },
                        { "range": { "start": { "line": 2, "character": 8 }, "end": { "line": 2, "character": 16 } }, "newText": message.pointer("/params/newName").cloned().unwrap_or(Value::Null) }
                    ] } }),
                    "shutdown" => Value::Null,
                    _ => continue,
                };
                if let Some(id) = id {
                    say(json!({ "jsonrpc": "2.0", "id": id, "result": answer }));
                }
            }
        });
        Server::over("fake".into(), root.to_path_buf(), Box::new(to_server_write), from_server_read)
    }

    #[test]
    fn a_server_is_given_its_settings_and_asked_for_them() {
        let (to_server_read, to_server_write) = std::io::pipe().unwrap();
        let (from_server_read, mut from_server_write) = std::io::pipe().unwrap();
        let (send, heard) = channel();
        std::thread::spawn(move || read_messages(to_server_read, &send));
        let mut server = Server::over("fake".into(), std::env::temp_dir(), Box::new(to_server_write), from_server_read);
        server.set_settings(json!({ "python": { "pythonPath": "/w/.venv/bin/python", "analysis": { "typeCheckingMode": "basic" } } }));
        let mut say = |message: Value| {
            let body = message.to_string();
            from_server_write.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        };
        let initialize = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(initialize.pointer("/params/capabilities/workspace/configuration"), Some(&json!(true)));
        say(json!({ "jsonrpc": "2.0", "id": initialize["id"], "result": { "capabilities": {} } }));
        say(json!({ "jsonrpc": "2.0", "id": 77, "method": "workspace/configuration", "params": { "items": [{ "section": "python" }, { "section": "python.analysis" }, { "section": "pylsp" }] } }));
        let began = Instant::now();
        let mut messages = Vec::new();
        while messages.len() < 3 && began.elapsed() < Duration::from_secs(5) {
            server.poll();
            while let Ok(message) = heard.try_recv() {
                messages.push(message);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(messages.iter().any(|m| m["method"] == "workspace/didChangeConfiguration" && m.pointer("/params/settings/python/pythonPath") == Some(&json!("/w/.venv/bin/python"))), "sent once it's ready: {messages:?}");
        let answer = messages.iter().find(|m| m["id"] == 77).expect("the question answered");
        assert_eq!(answer["result"][0]["pythonPath"], "/w/.venv/bin/python");
        assert_eq!(answer["result"][1]["typeCheckingMode"], "basic");
        assert_eq!(answer["result"][2], Value::Null, "a section it hasn't been given");
    }

    /// A server that answers hello with an error isn't told `initialized` (which made Intelephense crash), and
    /// what it said is kept as why.
    #[test]
    fn a_server_that_refuses_to_start_is_not_told_it_has() {
        let (to_server_read, to_server_write) = std::io::pipe().unwrap();
        let (from_server_read, mut from_server_write) = std::io::pipe().unwrap();
        let (send, heard) = channel();
        std::thread::spawn(move || read_messages(to_server_read, &send));
        let mut server = Server::over("fake".into(), std::env::temp_dir(), Box::new(to_server_write), from_server_read);
        let initialize = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        let body = json!({ "jsonrpc": "2.0", "id": initialize["id"], "error": { "code": -32603, "message": "Request initialize failed: bad root" } }).to_string();
        from_server_write.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(500) {
            server.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!server.ready());
        let said: Vec<Value> = heard.try_iter().collect();
        assert!(!said.iter().any(|m| m["method"] == "initialized"), "{said:?}");
        assert_eq!(why_from(&server.last_words()), "Request initialize failed: bad root");
    }

    /// Windows' long path forms make addresses a server can read: `\\?\C:\x` is `file:///C:/x`.
    #[cfg(windows)]
    #[test]
    fn windows_long_paths_make_plain_addresses() {
        assert_eq!(uri(Path::new(r"\\?\C:\Users\me\site")), "file:///C:/Users/me/site");
        assert_eq!(uri(Path::new(r"\\?\UNC\server\share\site")), "file://server/share/site");
        assert_eq!(uri(Path::new(r"\\server\share\site")), "file://server/share/site");
        assert_eq!(path_of("file://server/share/site"), Some(PathBuf::from(r"\\server\share\site")));
    }

    #[test]
    fn a_share_s_address_names_its_machine() {
        assert_eq!(path_of("file://server/share/x.php"), Some(PathBuf::from(if cfg!(windows) { r"\\server\share\x.php" } else { "//server/share/x.php" })));
        assert_eq!(path_of("file:///home/me/x.php"), Some(PathBuf::from(if cfg!(windows) { r"\home\me\x.php" } else { "/home/me/x.php" })));
    }

    #[test]
    fn r_has_a_language_server_to_install() {
        assert!(usual_servers().iter().any(|s| s.language == "R" && s.command.contains("languageserver::run()")));
        if on_path("R") {
            let (command, needs) = install_command("R").unwrap();
            assert!(command.contains("install.packages('languageserver'") && needs == "R");
        }
        assert!(!server_installed("no-such-program-anywhere --stdio"));
    }

    #[test]
    fn a_server_is_talked_to() {
        let root = std::env::temp_dir();
        let mut server = fake_server(&root);
        assert!(server.wait_ready(Duration::from_secs(5)), "it says hello");
        let file = root.join("lib.rs");
        server.did_open(&file, "Rust", 1, "fn count_up(n: u32) -> u32 { n }\nlet x = oops;\nlet y = count_up(1);\n");
        let began = Instant::now();
        let mut problems = None;
        while problems.is_none() && began.elapsed() < Duration::from_secs(5) {
            problems = server.poll().iter().find_map(diagnostics);
            std::thread::sleep(Duration::from_millis(10));
        }
        let (path, problems) = problems.expect("problems come");
        assert_eq!(path, std::path::absolute(&file).unwrap());
        assert_eq!(problems, [(1, "oops isn't allowed (fake)".to_string())]);
        let id = server.at("textDocument/completion", &file, 2, 10);
        assert_eq!(server.wait_for(id, Duration::from_secs(5)).map(|r| completion_words(&r)), Some(vec!["counter".to_string(), "count_up".into()]));
        let id = server.at("textDocument/hover", &file, 2, 10);
        assert_eq!(server.wait_for(id, Duration::from_secs(5)).and_then(|r| hover_text(&r)).as_deref(), Some("fn count_up(n: u32) -> u32"));
        let id = server.at("textDocument/references", &file, 2, 10);
        let places = locations(&server.wait_for(id, Duration::from_secs(5)).unwrap());
        assert_eq!(places.iter().map(|p| (p.line, p.units)).collect::<Vec<_>>(), [(0, 3), (2, 8)]);
        let id = server.rename(&file, 2, 10, "count_more");
        let edits = workspace_edits(&server.wait_for(id, Duration::from_secs(5)).unwrap());
        assert_eq!(edits[0].1.len(), 2);
        server.stop();
    }

    #[test]
    fn places_and_columns_are_turned_both_ways() {
        let file = if cfg!(windows) { PathBuf::from("C:\\work\\my file.rs") } else { PathBuf::from("/work/my file.rs") };
        let address = uri(&file);
        assert!(address.starts_with("file:///") && address.ends_with("my%20file.rs"), "{address}");
        assert_eq!(path_of(&address).map(|p| p.display().to_string()), Some(file.display().to_string()), "with the system's own separators");
        // An emoji is two UTF-16 units and one character.
        assert_eq!(to_utf16("a\u{1F600}b", 2), 3);
        assert_eq!(from_utf16("a\u{1F600}b", 3), 2);
        assert_eq!(language_id("C++"), "cpp");
    }
}
