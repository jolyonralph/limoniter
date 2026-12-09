use super::*;
use crate::terminal::Shell;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-profile-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_side_file_round_trips() {
    let mut profiles = Profiles::default();
    profiles.add(Tool::Claude, "Work").unwrap();
    profiles.add(Tool::Claude, "home_2").unwrap();
    profiles.add(Tool::Codex, "team-b").unwrap();
    profiles.choose(Tool::Claude, "Work");
    assert_eq!(Profiles::from_text(&profiles.to_text()), profiles);
    let dir = scratch("roundtrip");
    let file = dir.join("sub").join("agent-profiles.txt");
    profiles.save_to(&file).unwrap();
    assert_eq!(Profiles::load_from(&file), profiles);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "claude=Work\nclaude=home_2\nuse-claude=Work\ncodex=team-b\nuse-codex=\n");
    // No file is no profiles.
    assert_eq!(Profiles::load_from(&dir.join("none.txt")), Profiles::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_file_is_read_as_far_as_it_goes() {
    let profiles = Profiles::from_text("junk\nclaude=ok\nclaude=bad name\nclaude=ok\ncodex=../x\nuse-claude=ok\nuse-codex=gone\n");
    assert_eq!(profiles.claude, ["ok"]);
    assert!(profiles.codex.is_empty());
    assert_eq!(profiles.chosen(Tool::Claude), "ok");
    // A choice of a profile that isn't there is the usual account.
    assert_eq!(profiles.chosen(Tool::Codex), "");
}

#[test]
fn adding_and_removing() {
    let mut profiles = Profiles::default();
    assert!(profiles.add(Tool::Claude, "a b").is_err());
    assert!(profiles.add(Tool::Claude, "").is_err());
    assert!(profiles.add(Tool::Claude, "x".repeat(33).as_str()).is_err());
    profiles.add(Tool::Claude, " Work ").unwrap();
    assert!(profiles.add(Tool::Claude, "work").is_err());
    // The same name for the other tool is another account.
    profiles.add(Tool::Codex, "Work").unwrap();
    profiles.choose(Tool::Claude, "Work");
    assert_eq!(profiles.chosen(Tool::Claude), "Work");
    profiles.remove(Tool::Claude, "Work");
    assert_eq!(profiles.chosen(Tool::Claude), "");
    assert_eq!(profiles.use_claude, "");
    assert_eq!(profiles.codex, ["Work"]);
}

#[test]
fn the_environment_is_the_tools_own_variable() {
    let data = Path::new("/data/Limoniter");
    assert!(environment(Tool::Claude, "", false, Some(data)).is_empty());
    let claude = environment(Tool::Claude, "Work", false, Some(data));
    assert_eq!(claude.len(), 1);
    assert_eq!(claude[0].0, "CLAUDE_CONFIG_DIR");
    assert!(claude[0].1.ends_with("Work") && claude[0].1.contains("claude"), "{claude:?}");
    let codex = environment(Tool::Codex, "Work", false, Some(data));
    assert_eq!(codex[0].0, "CODEX_HOME");
    assert_ne!(claude[0].1, codex[0].1);
    // In WSL it's in the distribution's home, which Windows doesn't know, so it's left for the shell to expand.
    assert_eq!(environment(Tool::Claude, "Work", true, None), [("CLAUDE_CONFIG_DIR".to_string(), "~/.limoniter-accounts/claude/Work".to_string())]);
    // Nowhere to keep one on this computer: none.
    assert!(environment(Tool::Claude, "Work", false, None).is_empty());
    // Never the person's own folders.
    assert!(!claude[0].1.ends_with(".claude") && !codex[0].1.ends_with(".codex"));
}

#[test]
fn the_folder_is_made_empty() {
    let dir = scratch("prepare");
    let folder = dir.join("a").join("b").to_string_lossy().into_owned();
    prepare(&[("CODEX_HOME".to_string(), folder.clone())]);
    assert!(Path::new(&folder).is_dir());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_a_terminal_is_typed() {
    let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/d/it's".to_string())];
    assert_eq!(typed_prefix(&Shell::Cmd, &env), "set \"CLAUDE_CONFIG_DIR=/d/it's\" && ");
    assert_eq!(typed_prefix(&Shell::GitBash("/g".into()), &env), "CLAUDE_CONFIG_DIR='/d/it'\\''s' ");
    let wsl = vec![("CLAUDE_CONFIG_DIR".to_string(), "~/.limoniter-accounts/claude/W".to_string())];
    assert_eq!(typed_prefix(&Shell::Wsl("U".into()), &wsl), "mkdir -p \"$HOME/.limoniter-accounts/claude/W\" && CLAUDE_CONFIG_DIR=\"$HOME/.limoniter-accounts/claude/W\" ");
    assert_eq!(typed_prefix(&Shell::Usual, &[]), "");
    #[cfg(not(windows))]
    assert_eq!(typed_prefix(&Shell::Usual, &env), "CLAUDE_CONFIG_DIR='/d/it'\\''s' ");
}

#[test]
fn the_wsl_runner_sets_the_variable_before_handing_over() {
    let wsl = ("wsl.exe".to_string(), Vec::new());
    let env = environment(Tool::Claude, "Work", true, None);
    let (program, prefix) = crate::agent_wsl::runner_with_env(&wsl, "Ubuntu", "/mnt/c/p", "/usr/bin/claude", &env);
    assert_eq!(program, "wsl.exe");
    let script = prefix.iter().find(|a| a.contains("export")).unwrap();
    assert_eq!(script, "export CLAUDE_CONFIG_DIR=\"$HOME/.limoniter-accounts/claude/Work\"; mkdir -p \"$CLAUDE_CONFIG_DIR\"; exec \"$@\"");
    assert_eq!(prefix.last().unwrap(), "/usr/bin/claude");
    // With no environment it's what it always was.
    let (_, plain) = crate::agent_wsl::runner(&wsl, "Ubuntu", "/mnt/c/p", "/usr/bin/claude");
    assert!(plain.contains(&"exec \"$@\"".to_string()));
}
