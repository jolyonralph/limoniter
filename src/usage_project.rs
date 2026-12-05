//! A project's own status line. Claude Code takes the status line from the project's `.claude/settings.local.json`,
//! then its `.claude/settings.json`, before the person's own settings, so a project that sets one hides the one
//! Limoniter wraps there (see `usage_status.rs`) and nothing is recorded for a session in that project. This finds
//! such a line and wraps it too, the same way: it is run as before, and switching off puts the file back as it was.
//! What was there is kept in Claude's settings folder, not in the project, so nothing is added to the project.

use crate::usage_status::{self, Target};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The settings files of a project that can hold a status line, the one that wins first.
fn files(project: &Path) -> [PathBuf; 2] {
    [project.join(".claude").join("settings.local.json"), project.join(".claude").join("settings.json")]
}

/// A status line a project sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub file: PathBuf,
    pub command: String,
    /// Limoniter's command is already in it.
    pub wrapped: bool,
}

/// The status line the project sets, if any: the one in the file that wins.
pub fn find(project: &Path) -> Option<Found> {
    files(project).into_iter().find_map(|file| {
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).ok()?;
        let line = settings.get("statusLine")?;
        Some(Found { wrapped: usage_status::is_ours(line), command: line.get("command").and_then(Value::as_str).unwrap_or_default().to_string(), file })
    })
}

/// Where the original of a project's file is kept, in Claude's settings folder.
fn backup_path(config: &Path, file: &Path) -> PathBuf {
    // A name from the file's whole path, so two projects' files never share one.
    let hash = file.display().to_string().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    config.join("limoniter-statusline-projects").join(format!("{hash:016x}-{}", file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
}

/// Wraps the project's status line, so that what Claude passes is kept as for any other session. The project's own
/// line is still the one that shows.
pub fn wrap(project: &Path, target: &Target) -> Result<(), String> {
    let Some(found) = find(project) else { return Err(crate::i18n::tr("This project sets no status line.").to_string()) };
    let backup = backup_path(&target.config, &found.file);
    usage_status::install_file(&found.file, &backup, &target.command_for_project(&backup))?;
    // Which file it was, so that switching the whole thing off can put every project's back.
    std::fs::write(backup.with_extension("path"), found.file.display().to_string()).map_err(|e| e.to_string())
}

/// Puts one project's settings back as they were. Nothing to undo is not a failure.
#[cfg(test)]
pub fn unwrap(project: &Path, config: &Path) -> Result<(), String> {
    for file in files(project) {
        let backup = backup_path(config, &file);
        usage_status::remove_file(&file, &backup)?;
        let _ = std::fs::remove_file(backup.with_extension("path"));
    }
    Ok(())
}

/// Puts back every project's settings that were wrapped, as switching the limits off does. What went wrong, if
/// anything, is returned; the rest are still put back.
pub fn unwrap_all(config: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for entry in std::fs::read_dir(config.join("limoniter-statusline-projects")).into_iter().flatten().flatten() {
        let note = entry.path();
        if note.extension().is_none_or(|x| x != "path") {
            continue;
        }
        let Ok(file) = std::fs::read_to_string(&note) else { continue };
        match usage_status::remove_file(Path::new(file.trim()), &note.with_extension("json")) {
            Ok(()) => {
                let _ = std::fs::remove_file(&note);
            }
            Err(why) => problems.push(why),
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage_status::FLAG;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-usage-project-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn target(config: &Path) -> Target {
        Target { config: config.to_path_buf(), exe: "/opt/limoniter".into(), config_arg: config.display().to_string(), posix: true }
    }

    fn project_with(name: &str, file: &str, text: &str) -> (PathBuf, PathBuf) {
        let root = folder(name);
        let (project, config) = (root.join("app"), root.join("claude"));
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(project.join(".claude").join(file), text).unwrap();
        (project, config)
    }

    #[test]
    fn a_project_status_line_is_found_and_the_local_file_wins() {
        let (project, _) = project_with("find", "settings.json", "{\"statusLine\":{\"type\":\"command\",\"command\":\"echo shared\"}}");
        let found = find(&project).unwrap();
        assert_eq!((found.command.as_str(), found.wrapped), ("echo shared", false));
        std::fs::write(project.join(".claude/settings.local.json"), "{\"statusLine\":{\"type\":\"command\",\"command\":\"echo mine\"}}").unwrap();
        assert_eq!(find(&project).unwrap().command, "echo mine");
        // No status line, no file, a file that isn't settings: none.
        let (quiet, _) = project_with("quiet", "settings.json", "{\"model\":\"opus\"}");
        assert_eq!(find(&quiet), None);
        let (broken, _) = project_with("broken", "settings.json", "{ nope");
        assert_eq!(find(&broken), None);
        assert_eq!(find(&folder("empty")), None);
    }

    #[test]
    fn wrapping_and_unwrapping_leave_the_project_byte_for_byte() {
        // Odd spacing and no final newline, as a file someone wrote by hand.
        let original = "{\n    \"statusLine\": {\"type\": \"command\", \"command\": \"echo project\", \"padding\": 1},\n  \"model\":\"opus\"\n}";
        let (project, config) = project_with("wrap", "settings.json", original);
        let file = project.join(".claude/settings.json");
        wrap(&project, &target(&config)).unwrap();
        let wrapped = std::fs::read_to_string(&file).unwrap();
        assert!(wrapped.contains(FLAG) && wrapped.contains("--backup") && wrapped.contains("\"model\"") && wrapped.contains("\"padding\": 1"), "{wrapped}");
        assert!(find(&project).unwrap().wrapped);
        // Wrapping again (as each start would) keeps the first original.
        wrap(&project, &target(&config)).unwrap();
        // Nothing is added to the project: its .claude folder holds the settings file alone.
        assert_eq!(std::fs::read_dir(project.join(".claude")).unwrap().count(), 1);
        unwrap(&project, &config).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        assert!(!find(&project).unwrap().wrapped);
        // Undoing again is not an error.
        unwrap(&project, &config).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn the_wrapped_line_still_runs_the_projects_own_and_keeps_what_claude_passed() {
        let (project, config) = project_with("runs", "settings.local.json", "{\"statusLine\":{\"type\":\"command\",\"command\":\"echo projectline\"}}\n");
        wrap(&project, &target(&config)).unwrap();
        let command = find(&project).unwrap().command;
        // The command is `'exe' --claude-status-line --config 'folder' --backup 'file'`: its quoted words, in order.
        let quoted: Vec<&str> = command.split('\'').collect();
        assert!(quoted[2].contains(FLAG), "{command}");
        let (records, backup) = (PathBuf::from(quoted[3]), PathBuf::from(quoted[5]));
        assert_eq!(records, config);
        let passed = r#"{"session_id":"s-1","rate_limits":{"five_hour":{"used_percentage":10,"resets_at":1800000000}}}"#;
        assert_eq!(usage_status::respond_with(&config, Some(&backup), passed, 1_700_000_000), "projectline\n");
        assert_eq!(usage_status::read_records(&config).len(), 1, "what was passed is kept in Claude's folder");
        unwrap(&project, &config).unwrap();
        assert_eq!(std::fs::read_to_string(project.join(".claude/settings.local.json")).unwrap(), "{\"statusLine\":{\"type\":\"command\",\"command\":\"echo projectline\"}}\n");
    }

    #[test]
    fn switching_off_puts_every_wrapped_project_back() {
        let (one, config) = project_with("all-one", "settings.json", "{\"statusLine\":{\"command\":\"echo one\"}}\n");
        let (two, _) = project_with("all-two", "settings.local.json", "{ \"statusLine\" : {\"command\":\"echo two\"} }");
        wrap(&one, &target(&config)).unwrap();
        wrap(&two, &target(&config)).unwrap();
        assert!(find(&one).unwrap().wrapped && find(&two).unwrap().wrapped);
        assert!(unwrap_all(&config).is_empty());
        assert_eq!(std::fs::read_to_string(one.join(".claude/settings.json")).unwrap(), "{\"statusLine\":{\"command\":\"echo one\"}}\n");
        assert_eq!(std::fs::read_to_string(two.join(".claude/settings.local.json")).unwrap(), "{ \"statusLine\" : {\"command\":\"echo two\"} }");
        assert_eq!(std::fs::read_dir(config.join("limoniter-statusline-projects")).unwrap().count(), 0, "nothing is left behind");
    }

    #[test]
    fn a_project_with_no_status_line_cannot_be_wrapped() {
        let (project, config) = project_with("none", "settings.json", "{}");
        assert!(wrap(&project, &target(&config)).is_err());
        assert_eq!(std::fs::read_to_string(project.join(".claude/settings.json")).unwrap(), "{}");
    }
}
