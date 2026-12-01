//! Terminals that belong to a project and open again with it. A project keeps, for each, what it takes to start the
//! same one: its name, its shell (and which WSL distribution), where it was working, any environment it was given,
//! and a command to start with. A folder project writes the list into `.limoniter/project.json`, so Git has it;
//! nothing here is specific to one computer except the kind of shell, and a shell that isn't on the computer
//! opening the project is swapped for the usual one, with a word to say so. The screen's text isn't kept.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// What a running terminal carries besides its shell: set from its Terminal settings, and used when it's kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// The name on its tab, when it's been given one.
    pub name: Option<String>,
    /// Environment added to the shell's own, in the order written.
    pub env: Vec<(String, String)>,
    /// A command for the shell to start with, and whether Enter is pressed for it.
    pub start: String,
    pub run: bool,
    /// The entry in the project's list that this terminal is kept as.
    pub kept: Option<u64>,
}

/// One terminal a project keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Only for this run, to tell which running terminal is which when the list is changed. Never written.
    pub uid: u64,
    pub name: String,
    /// The shell as `terminal::Shell::id` writes it: "" for the usual one, "cmd", "gitbash" or "wsl:NAME".
    pub shell: String,
    /// For a session on a server, the name the server was saved under (never a password).
    pub ssh: Option<String>,
    /// Where it works: relative to the project's folder where it's inside it ("" for the folder itself), else whole.
    /// On a server, a folder there.
    pub folder: String,
    pub env: Vec<(String, String)>,
    pub start: String,
    pub run: bool,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A number nothing else has had this run.
pub fn fresh_uid() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Kept {
    pub fn new() -> Self {
        Self { uid: fresh_uid(), ..Self::default() }
    }

    pub fn to_json(&self) -> Value {
        let mut value = Map::new();
        let mut put = |key: &str, what: Value| {
            value.insert(key.into(), what);
        };
        if !self.name.is_empty() {
            put("name", json!(self.name));
        }
        if !self.shell.is_empty() {
            put("shell", json!(self.shell));
        }
        if let Some(ssh) = &self.ssh {
            put("ssh", json!(ssh));
        }
        if !self.folder.is_empty() {
            put("folder", json!(self.folder));
        }
        if !self.env.is_empty() {
            put("env", Value::Object(self.env.iter().map(|(name, text)| (name.clone(), json!(text))).collect()));
        }
        if !self.start.is_empty() {
            put("start", json!(self.start));
            put("run", json!(self.run));
        }
        Value::Object(value)
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let text = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let env = object.get("env").and_then(Value::as_object).map_or_else(Vec::new, |map| map.iter().filter_map(|(name, text)| Some((name.clone(), text.as_str()?.to_string()))).filter(|(name, _)| valid_name(name)).collect());
        Some(Self {
            uid: fresh_uid(),
            name: text("name"),
            shell: text("shell"),
            ssh: object.get("ssh").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
            folder: text("folder"),
            env,
            start: text("start"),
            run: object.get("run").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// The name its tab shows, when it isn't the folder's.
    pub fn extras(&self) -> Extras {
        Extras { name: Some(self.name.clone()).filter(|n| !n.is_empty()), env: self.env.clone(), start: self.start.clone(), run: self.run, kept: Some(self.uid) }
    }
}

pub fn list_to_json(list: &[Kept]) -> Value {
    Value::Array(list.iter().map(Kept::to_json).collect())
}

pub fn list_from_json(value: Option<&Value>) -> Vec<Kept> {
    value.and_then(Value::as_array).map_or_else(Vec::new, |items| items.iter().filter_map(Kept::from_json).collect())
}

/// A folder as the project writes it: relative to the project's folder where it's inside it, with `/` between
/// parts ("" for the folder itself), and otherwise whole.
pub fn folder_written(root: &Path, folder: &Path) -> String {
    match folder.strip_prefix(root) {
        Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
        Err(_) => folder.to_string_lossy().into_owned(),
    }
}

/// The folder a written one means, for the project at `root`.
pub fn folder_read(root: &Path, written: &str) -> PathBuf {
    let path = Path::new(written);
    if written.is_empty() {
        root.to_path_buf()
    } else if path.is_absolute() || written.starts_with('/') {
        path.to_path_buf()
    } else {
        crate::project::resolved(root, written)
    }
}

/// Whether a word can be the name of an environment variable.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Environment as the box shows it, one `NAME=value` to a line.
pub fn env_text(env: &[(String, String)]) -> String {
    env.iter().map(|(name, value)| format!("{name}={value}\n")).collect()
}

/// Environment from lines of `NAME=value`; lines that aren't that are left out, and a name given twice keeps its
/// last value.
pub fn env_from_text(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let Some((name, value)) = line.split_once('=') else { continue };
        let name = name.trim();
        if !valid_name(name) {
            continue;
        }
        match out.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value.to_string(),
            None => out.push((name.to_string(), value.to_string())),
        }
    }
    out
}

/// What is typed to a shell for its start command: with Enter when it's to be run, and without it when it's only
/// to be waiting at the prompt.
pub fn start_bytes(start: &str, run: bool) -> Option<Vec<u8>> {
    let start = start.trim_end_matches(['\r', '\n']);
    if start.trim().is_empty() {
        return None;
    }
    let mut bytes = start.replace(['\r', '\n'], " ").into_bytes();
    if run {
        bytes.push(b'\r');
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Kept {
        Kept { uid: 0, name: "dev server".into(), shell: "wsl:Ubuntu".into(), ssh: None, folder: "web/app".into(), env: vec![("PORT".into(), "8080".into())], start: "npm run dev".into(), run: true }
    }

    #[test]
    fn a_kept_terminal_is_read_back_as_it_was_written() {
        let mut ssh = Kept { name: "build box".into(), ssh: Some("build".into()), folder: "/srv/app".into(), ..Kept::default() };
        let list = vec![sample(), ssh.clone()];
        let back = list_from_json(Some(&list_to_json(&list)));
        assert_eq!(back.len(), 2);
        for (a, b) in list.iter().zip(&back) {
            assert_eq!(Kept { uid: 0, ..b.clone() }, *a);
        }
        // Nothing but what was said is written.
        ssh = Kept::default();
        assert_eq!(ssh.to_json(), json!({}));
        assert_eq!(sample().to_json(), json!({ "name": "dev server", "shell": "wsl:Ubuntu", "folder": "web/app", "env": { "PORT": "8080" }, "start": "npm run dev", "run": true }));
        assert!(list_from_json(None).is_empty());
        assert!(list_from_json(Some(&json!("junk"))).is_empty());
    }

    #[test]
    fn each_one_has_a_number_of_its_own_that_is_never_written() {
        let again = list_from_json(Some(&list_to_json(&[sample(), sample()])));
        assert_ne!(again[0].uid, again[1].uid);
        assert!(!sample().to_json().to_string().contains("uid"));
    }

    #[test]
    fn folders_inside_the_project_are_written_relative_and_others_whole() {
        let root = Path::new("/work/limoniter");
        assert_eq!(folder_written(root, root), "");
        assert_eq!(folder_written(root, &root.join("src").join("asm")), "src/asm");
        assert_eq!(folder_written(root, Path::new("/tmp/elsewhere")), "/tmp/elsewhere");
        assert_eq!(folder_read(root, ""), root);
        assert_eq!(folder_read(root, "src/asm"), root.join("src").join("asm"));
        assert_eq!(folder_read(root, "/tmp/elsewhere"), Path::new("/tmp/elsewhere"));
        // Moved to another place, the same list means the folders there.
        assert_eq!(folder_read(Path::new("/other/place"), "src"), Path::new("/other/place/src"));
    }

    #[test]
    fn environment_is_typed_a_line_each_and_odd_lines_are_left_out() {
        let env = env_from_text("PORT=8080\n# no\nbad name=1\nPORT=9090\n  NAME = x y\nEMPTY=\n");
        assert_eq!(env, [("PORT".to_string(), "9090".to_string()), ("NAME".to_string(), " x y".to_string()), ("EMPTY".to_string(), String::new())]);
        assert_eq!(env_from_text(&env_text(&env)), env);
    }

    #[test]
    fn a_start_command_is_typed_with_enter_only_when_it_is_to_run() {
        assert_eq!(start_bytes("npm run dev", true), Some(b"npm run dev\r".to_vec()));
        assert_eq!(start_bytes("npm run dev", false), Some(b"npm run dev".to_vec()));
        assert_eq!(start_bytes("  \n", true), None);
        assert_eq!(start_bytes("a\nb", true), Some(b"a b\r".to_vec()));
    }
}
