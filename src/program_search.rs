//! Finding a program's whole path: on the PATH Limoniter was started with, and where the PATH has since been
//! changed to (on Windows, the registry's copy of it), and in the usual places npm, pip and cargo put programs.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What a program's file may end in, in the order tried.
fn endings() -> &'static [&'static str] {
    if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] }
}

/// The whole path of a program: the name itself if that's a file, else the first folder of the PATH, then of the
/// registry's PATH (Windows), then of the usual places, that holds it.
pub fn find(program: &str) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    if Path::new(program).is_file() {
        return Some(PathBuf::from(program));
    }
    find_in(program, &searched())
}

/// The folders a program is looked for in, in order.
pub fn searched() -> Vec<PathBuf> {
    folders(std::env::var_os("PATH").as_deref(), later_folders())
}

/// The first of these folders that holds the program, with its path.
pub fn find_in(program: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    folders.iter().find_map(|dir| endings().iter().map(|e| dir.join(format!("{program}{e}"))).find(|p| p.is_file()))
}

/// The folders of a PATH followed by the extra ones, each once and none empty, in that order.
pub fn folders(path: Option<&OsStr>, extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    for dir in path.map(|p| std::env::split_paths(p).collect::<Vec<_>>()).unwrap_or_default().into_iter().chain(extra.iter().cloned()) {
        if !dir.as_os_str().is_empty() && !all.contains(&dir) {
            all.push(dir);
        }
    }
    all
}

/// The folders looked in after the PATH, found once: the registry's PATH on Windows, and where npm, pip and cargo
/// put programs.
fn later_folders() -> &'static [PathBuf] {
    static FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let mut all = Vec::new();
        #[cfg(windows)]
        all.extend(registry_path());
        all.extend(usual_folders());
        all
    })
}

/// Where npm, pip and cargo put the programs they install.
fn usual_folders() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut all = Vec::new();
    if cfg!(windows) {
        if let Some(appdata) = var("APPDATA") {
            all.push(appdata.join("npm"));
            all.extend(python_scripts(&appdata.join("Python")));
        }
        if let Some(local) = var("LOCALAPPDATA") {
            all.extend(python_scripts(&local.join("Programs").join("Python")));
        }
        if let Some(home) = var("USERPROFILE") {
            all.push(home.join(".cargo").join("bin"));
        }
    } else if let Some(home) = var("HOME") {
        all.push(home.join(".local").join("bin"));
        all.push(home.join(".cargo").join("bin"));
        all.push(home.join(".npm-global").join("bin"));
        // npm's own prefix, when it's been set in the environment or in ~/.npmrc.
        let prefix = var("NPM_CONFIG_PREFIX").or_else(|| std::fs::read_to_string(home.join(".npmrc")).ok().and_then(|t| npmrc_prefix(&t, &home)));
        all.extend(prefix.map(|p| p.join("bin")));
    }
    all
}

/// The prefix a `.npmrc` sets, with a leading `~` meaning the home folder.
pub fn npmrc_prefix(text: &str, home: &Path) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        let value = value.trim().trim_matches('"');
        if key.trim() != "prefix" || value.is_empty() {
            return None;
        }
        Some(match value.strip_prefix('~') {
            Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(value),
        })
    })
}

/// The `Scripts` folders of the Pythons in a folder (`Python312` and so on), as pip's user installs make them.
fn python_scripts(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path().join("Scripts")).filter(|p| p.is_dir()).collect();
    found.sort();
    found
}

/// The PATH as the registry has it now, the person's own and then the system's: Limoniter's own copy can be older
/// than a program's installing.
#[cfg(windows)]
fn registry_path() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for key in [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"] {
        let Ok(out) = crate::platform::command("reg").args(["query", key, "/v", "Path"]).stdin(std::process::Stdio::null()).output() else { continue };
        if let Some(value) = reg_query_value(&String::from_utf8_lossy(&out.stdout)) {
            let expanded = expand_variables(&value, |name| std::env::var(name).ok());
            all.extend(std::env::split_paths(&std::ffi::OsString::from(expanded)));
        }
    }
    all
}

/// The value `reg query KEY /v Path` printed, whatever its kind.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn reg_query_value(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let line = line.trim();
        let (name, rest) = line.split_once(char::is_whitespace)?;
        if !name.eq_ignore_ascii_case("path") {
            return None;
        }
        let rest = rest.trim_start();
        let (kind, value) = rest.split_once(char::is_whitespace)?;
        kind.starts_with("REG_").then(|| value.trim().to_string())
    })
}

/// Text with each `%NAME%` replaced by what the lookup gives; a name it doesn't know is left as it was.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn expand_variables(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let known = after.find('%').filter(|end| *end > 0).and_then(|end| lookup(&after[..end]).map(|value| (end, value)));
        match known {
            Some((end, value)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("limoniter-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_program_is_found_in_an_extra_folder_and_no_folder_is_twice() {
        let (on_path, extra) = (folder("path"), folder("extra"));
        let name = if cfg!(windows) { "oddtool.cmd" } else { "oddtool" };
        std::fs::write(extra.join(name), "x").unwrap();
        let path = std::env::join_paths([on_path.clone(), on_path.clone()]).unwrap();
        let all = folders(Some(&path), &[on_path.clone(), extra.clone(), PathBuf::new()]);
        assert_eq!(all, vec![on_path.clone(), extra.clone()]);
        assert_eq!(find_in("oddtool", &all), Some(extra.join(name)));
        assert_eq!(find_in("oddtool", &all[..1]), None);
        let _ = std::fs::remove_dir_all(on_path);
        let _ = std::fs::remove_dir_all(extra);
    }

    #[test]
    fn the_registry_and_npm_settings_are_read() {
        let out = "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    %USERPROFILE%\\bin;C:\\Program Files\\nodejs\\\r\n\r\n";
        let value = reg_query_value(out).unwrap();
        assert_eq!(value, "%USERPROFILE%\\bin;C:\\Program Files\\nodejs\\");
        let expanded = expand_variables(&value, |n| (n == "USERPROFILE").then(|| "C:\\Users\\me".to_string()));
        assert_eq!(expanded, "C:\\Users\\me\\bin;C:\\Program Files\\nodejs\\");
        assert_eq!(expand_variables("100%;%NOPE%", |_| None), "100%;%NOPE%");
        assert_eq!(reg_query_value("ERROR: The system was unable to find the specified registry key or value."), None);
        assert_eq!(npmrc_prefix("registry=x\nprefix = ~/.npm-g\n", Path::new("/home/me")), Some(PathBuf::from("/home/me/.npm-g")));
    }
}
