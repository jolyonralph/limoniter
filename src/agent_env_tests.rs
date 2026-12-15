use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-agent-env-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn awkward() -> Store {
    let mut store = Store::default();
    store.set_account(Tool::Claude, "", &[Var::new("API_KEY", "a=b c"), Var::new("MODE", "plain")]);
    store.set_account(Tool::Claude, "Work", &[Var::new("TOKEN", "line1\nline2\r\n\ttab \\ back"), Var::new("WORD", "h\u{e9}llo \u{2603} \u{1f600}")]);
    store.set_account(Tool::Codex, "Work", &[Var { name: "OPEN".into(), value: String::new(), secret: true, touched: true }]);
    store.set_project("/home/a b/proj\tx", &[Var::new("DB_PASSWORD", "p\u{e4}ss=word ")]);
    store
}

#[test]
fn the_file_is_written_and_read_back_whatever_the_values_hold() {
    let store = awkward();
    let text = store.to_text();
    assert_eq!(text.lines().count(), 6, "one line to a variable, however many lines its value has: {text:?}");
    assert_eq!(Store::from_text(&text), store);
    let dir = scratch("roundtrip");
    let file = dir.join("deeper").join("agent-env.txt");
    store.save_to(&file).unwrap();
    let back = Store::load_from(&file);
    assert_eq!(back, store);
    assert_eq!(back.account(Tool::Claude, "Work")[0].value, "line1\nline2\r\n\ttab \\ back");
    assert_eq!(back.account(Tool::Claude, "")[0].value, "a=b c");
    assert_eq!(back.account(Tool::Codex, "Work")[0].value, "");
    assert!(back.account(Tool::Codex, "Work")[0].secret);
    assert!(!back.account(Tool::Claude, "")[1].secret);
    assert_eq!(back.project("/home/a b/proj\tx")[0].value, "p\u{e4}ss=word ");
    assert!(back.account(Tool::Codex, "").is_empty(), "the lists are told apart by tool and account");
    // No file is nothing set.
    assert_eq!(Store::load_from(&dir.join("none.txt")), Store::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_file_is_read_as_far_as_it_goes() {
    let text = "nonsense\naccount\tclaude\t\tGOOD\tplain\t1\naccount\tother\t\tX\tplain\t1\naccount\tclaude\t\t1BAD\tplain\t1\naccount\tclaude\t\tshort\nproject\t/p\tN\tsecret\tv\n";
    let store = Store::from_text(text);
    assert_eq!(store.account(Tool::Claude, "").len(), 1);
    assert_eq!(store.account(Tool::Claude, "")[0].name, "GOOD");
    assert_eq!(store.project("/p")[0].value, "v");
}

#[test]
fn the_projects_variable_beats_the_accounts_of_the_same_name() {
    let mut store = Store::default();
    store.set_account(Tool::Claude, "Work", &[Var::new("A", "account"), Var::new("B", "account")]);
    store.set_project("/p", &[Var::new("B", "project"), Var::new("C", "project")]);
    let merged = store.merged(Tool::Claude, "Work", Some("/p"));
    assert_eq!(merged, [("A".to_string(), "account".to_string()), ("B".to_string(), "project".to_string()), ("C".to_string(), "project".to_string())]);
    // Another account, another tool and another project get only what is theirs.
    assert_eq!(store.merged(Tool::Claude, "Home", Some("/p")), [("B".to_string(), "project".to_string()), ("C".to_string(), "project".to_string())]);
    assert_eq!(store.merged(Tool::Codex, "Work", None), []);
    assert_eq!(store.merged(Tool::Claude, "Work", Some("/other")).len(), 2);
}

#[test]
fn rows_with_no_good_name_are_dropped_and_a_repeated_name_keeps_the_last() {
    let mut store = Store::default();
    store.set_account(Tool::Claude, "", &[Var::new("", "x"), Var::new("has space", "x"), Var::new(" A ", "1"), Var::new("A", "2")]);
    assert_eq!(store.account(Tool::Claude, ""), [Var { name: "A".into(), value: "2".into(), secret: false, touched: true }]);
    store.set_account(Tool::Claude, "", &[]);
    assert_eq!(store, Store::default(), "an emptied list leaves nothing in the file");
}

#[test]
fn names_with_token_key_secret_or_password_are_secret_to_begin_with() {
    for name in ["GITHUB_TOKEN", "api_key", "MY_SECRET", "DB_Password", "KEYBOARD"] {
        assert!(default_secret(name), "{name}");
    }
    for name in ["HOME", "MODE", "HTTPS_PROXY"] {
        assert!(!default_secret(name), "{name}");
    }
    assert!(good_name("A_1") && !good_name("1A") && !good_name("") && !good_name("a-b") && !good_name("a b"));
}

#[test]
fn debug_output_never_has_a_value() {
    let store = awkward();
    let shown = format!("{store:?} {:?} {:?}", store.account(Tool::Claude, ""), store.project("/home/a b/proj\tx"));
    for secret in ["a=b c", "line1", "p\u{e4}ss", "plain"] {
        assert!(!shown.contains(secret), "{shown}");
    }
    assert!(shown.contains("API_KEY"));
}

#[cfg(unix)]
#[test]
fn the_file_is_for_the_person_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("mode");
    let file = dir.join("agent-env.txt");
    // An older, looser file is tightened too.
    std::fs::write(&file, "old").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    awkward().save_to(&file).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let fresh = dir.join("fresh.txt");
    awkward().save_to(&fresh).unwrap();
    assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_read_or_written_in_tests() {
    assert!(Store::file().is_none());
    awkward().save();
    assert_eq!(Store::load(), Store::default());
}

#[test]
fn names_go_to_wsl_in_wslenv_and_values_in_the_process_alone() {
    let vars = vec![("API_KEY".to_string(), "sh h=1:2 $x".to_string()), ("MODE".to_string(), "value-two".to_string())];
    let env = crate::agent_wsl::through_wslenv(&vars, None);
    assert_eq!(env, [vars[0].clone(), vars[1].clone(), ("WSLENV".to_string(), "API_KEY:MODE".to_string())]);
    let env = crate::agent_wsl::through_wslenv(&vars, Some("PATH/l:HOME"));
    assert_eq!(env.last().unwrap(), &("WSLENV".to_string(), "PATH/l:HOME:API_KEY:MODE".to_string()));
    assert!(crate::agent_wsl::through_wslenv(&[], Some("A")).is_empty(), "nothing set, nothing changed");
    assert!(crate::agent_wsl::through_wslenv(&[("wslenv".to_string(), "x".to_string())], None).is_empty());
    // What wsl.exe is given on its command line has no value: only the account's folder, which isn't a secret.
    let wsl = ("wsl.exe".to_string(), Vec::new());
    let (_, args) = crate::agent_wsl::runner_with_env(&wsl, "Ubuntu", "/mnt/c/p", "/usr/bin/claude", &[("CLAUDE_CONFIG_DIR".into(), "~/.limoniter-accounts/claude/W".into())]);
    for var in &vars {
        assert!(!args.iter().any(|a| a.contains(&var.1) || a.contains(&var.0)), "{args:?}");
    }
}
