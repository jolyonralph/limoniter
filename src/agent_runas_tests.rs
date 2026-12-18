//! Running the AI agents as another user: the commands, the checks before a session starts, the password's way to
//! sudo and only to sudo, and the setting kept with the accounts.

use super::*;
use crate::agent_profile::Profiles;
use crate::agent_session::Tool;
use std::path::PathBuf;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_users_name_is_one_a_command_can_take() {
    for good in ["agent", "claude-bot", "a_b", "x.y", "Agent2"] {
        assert!(good_user(good), "{good}");
    }
    for bad in ["", "-rf", ".hidden", "a b", "a;b", "a/b", "$(x)", &"x".repeat(33)] {
        assert!(!good_user(bad), "{bad}");
    }
}

#[test]
fn sudo_is_given_the_names_of_variables_and_never_a_value() {
    let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/home/agent/.x".to_string()), ("GITHUB_TOKEN".to_string(), "ghp_secret-value".to_string()), ("GITHUB_TOKEN".to_string(), "again".to_string()), ("bad name".to_string(), "v".to_string())];
    let list = names_of(&env);
    assert_eq!(list, ["CLAUDE_CONFIG_DIR", "GITHUB_TOKEN"]);
    let (program, args) = sudo_wrap("sudo", "agent", &list, false, "/usr/bin/claude", &names(&["--flag"]));
    assert_eq!(program, "sudo");
    assert_eq!(args, ["-u", "agent", "-H", "-n", "--preserve-env=CLAUDE_CONFIG_DIR,GITHUB_TOKEN", "--", "/usr/bin/claude", "--flag"]);
    let all = args.join(" ");
    assert!(!all.contains("ghp_secret-value") && !all.contains("/home/agent"), "{all}");
    // With nothing to keep, no list is given.
    let (_, plain) = sudo_wrap("sudo", "agent", &[], false, "/usr/bin/codex", &[]);
    assert_eq!(plain, ["-u", "agent", "-H", "-n", "--", "/usr/bin/codex"]);
}

#[test]
fn a_password_makes_sudo_read_it_from_its_input_with_no_prompt() {
    let (_, args) = sudo_wrap("sudo", "agent", &[], true, "/usr/bin/claude", &[]);
    assert_eq!(args, ["-u", "agent", "-H", "-S", "-p", "", "--", "/usr/bin/claude"]);
    assert!(!args.contains(&"-n".to_string()), "-n would stop it asking");
}

#[test]
fn in_wsl_the_user_is_given_to_wsl_exe_and_needs_no_password() {
    let wsl = ("wsl.exe".to_string(), Vec::new());
    let (program, args) = crate::agent_wsl::runner_as(&wsl, "Ubuntu", Some("agent"), "/mnt/c/proj", "/usr/bin/claude", &[]);
    assert_eq!(program, "wsl.exe");
    assert_eq!(&args[..7], ["-d", "Ubuntu", "-u", "agent", "--cd", "/mnt/c/proj", "--exec"]);
    assert!(!args.iter().any(|a| a == "sudo" || a == "-S"));
    // Without a user it is what it always was.
    let (_, before) = crate::agent_wsl::runner_as(&wsl, "Ubuntu", None, "/mnt/c/proj", "/usr/bin/claude", &[]);
    assert_eq!(before, crate::agent_wsl::runner_with_env(&wsl, "Ubuntu", "/mnt/c/proj", "/usr/bin/claude", &[]).1);
    assert_eq!(&before[..4], ["-d", "Ubuntu", "--cd", "/mnt/c/proj"]);
}

#[test]
fn the_account_folder_is_in_the_users_home() {
    let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "~/.limoniter-accounts/claude/work".to_string()), ("X".to_string(), "/plain".to_string())];
    let there = in_home(&env, "/home/agent/");
    assert_eq!(there[0].1, "/home/agent/.limoniter-accounts/claude/work");
    assert_eq!(there[1].1, "/plain");
    let passwd = "root:x:0:0:root:/root:/bin/bash\n# a comment\nagent:x:1001:1001::/srv/agent:/bin/sh\nbare:x:1002:1002:::/bin/sh\n";
    assert_eq!(home_in(passwd, "agent").as_deref(), Some("/srv/agent"));
    assert_eq!(home_in(passwd, "bare"), None);
    assert_eq!(home_in(passwd, "nobody"), None);
    // The profile's folder is written `~/...` when the sessions run as a user, and is the person's data folder otherwise.
    assert_eq!(crate::agent_profile::folder_of(Tool::Claude, "work", true, None).as_deref(), Some("~/.limoniter-accounts/claude/work"));
}

#[test]
fn the_sudoers_line_and_the_terminals_sign_in_are_made_for_the_user() {
    let line = sudoers_line("ann", "agent", &names(&["/usr/bin/claude", "/usr/bin/test"]));
    assert_eq!(line, "ann ALL=(agent) NOPASSWD:SETENV: /usr/bin/claude, /usr/bin/test");
    assert!(how_to_add().contains("sudo visudo -f /etc/sudoers.d/limoniter-agents"));
    let typed = typed_as("agent", &[("CLAUDE_CONFIG_DIR".to_string(), "~/.limoniter-accounts/claude/work".to_string())], "/usr/bin/claude", "auth login");
    assert!(typed.starts_with("sudo -u agent -H sh -c '"), "{typed}");
    assert!(typed.contains("$HOME/.limoniter-accounts/claude/work") && typed.ends_with("sh '/usr/bin/claude' auth login"), "{typed}");
}

#[test]
fn a_password_cannot_be_printed() {
    let secret = Secret::new("hunter2-xyz");
    let launch = Launch { user: "agent".into(), password: Some(secret.clone()) };
    assert!(!format!("{secret:?} {launch:?}").contains("hunter2"));
    assert_eq!(launch.first_input().as_deref(), Some("hunter2-xyz\n"));
    assert_eq!(Launch { user: "a".into(), password: None }.first_input(), None);
}

// ---------- The setting, kept with the accounts ----------

#[test]
fn the_user_of_an_account_is_kept_and_read_back_with_the_profiles() {
    let mut profiles = Profiles::default();
    profiles.add(Tool::Claude, "Work").unwrap();
    profiles.add(Tool::Codex, "team").unwrap();
    profiles.set_user(Tool::Claude, "", "agent").unwrap();
    profiles.set_user(Tool::Claude, "Work", "bot-2").unwrap();
    profiles.set_user(Tool::Codex, "team", " helper ").unwrap();
    assert_eq!(profiles.user_of(Tool::Codex, "team"), Some("helper"));
    let text = profiles.to_text();
    assert!(text.contains("runas-claude=:agent\n") && text.contains("runas-claude=Work:bot-2\n") && text.contains("runas-codex=team:helper\n"), "{text}");
    let back = Profiles::from_text(&text);
    assert_eq!(back, profiles);
    assert_eq!(back.user_of(Tool::Claude, ""), Some("agent"));
    assert_eq!(back.user_of(Tool::Claude, "Work"), Some("bot-2"));
    assert_eq!(back.user_of(Tool::Codex, ""), None);
    let dir = scratch("profiles");
    let file = dir.join("agent-profiles.txt");
    profiles.save_to(&file).unwrap();
    assert_eq!(Profiles::load_from(&file), profiles);
    // Empty puts an account back to the person; a bad name is refused and changes nothing.
    let mut changed = back.clone();
    assert!(changed.set_user(Tool::Claude, "", "no good").is_err());
    assert_eq!(changed.user_of(Tool::Claude, ""), Some("agent"));
    changed.set_user(Tool::Claude, "", "").unwrap();
    assert_eq!(changed.user_of(Tool::Claude, ""), None);
    // Forgetting an account forgets its user.
    changed.remove(Tool::Claude, "Work");
    assert_eq!(changed.user_of(Tool::Claude, "Work"), None);
}

#[test]
fn a_profiles_file_from_before_has_no_users_and_a_damaged_line_is_skipped() {
    let old = Profiles::from_text("claude=Work\nuse-claude=Work\ncodex=team\nuse-codex=\n");
    assert!(old.users.is_empty());
    assert_eq!(old.chosen(Tool::Claude), "Work");
    let damaged = Profiles::from_text("claude=Work\nrunas-claude=Work\nrunas-claude=Work:bad name\nrunas-claude=../x:agent\nrunas-claude=Work:ok\n");
    assert_eq!(damaged.users, [(Tool::Claude, "Work".to_string(), "ok".to_string())]);
    // A file with no users is written as it was.
    assert_eq!(old.to_text(), "claude=Work\nuse-claude=Work\ncodex=team\nuse-codex=\n");
}

// ---------- Against a stand-in for sudo ----------

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-runas-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(unix)]
pub(crate) mod with_sudo {
    use super::*;
    use crate::agent_claude::Options;
    use crate::agent_claude::agent_claude_tests::{fake_options, wait_for};
    use crate::agent_session::Session;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    pub(crate) const PASSWORD: &str = "correct-horse-9";

    fn sha1_of(text: &str) -> String {
        use sha1::{Digest, Sha1};
        Sha1::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn script(path: &Path, body: &str) {
        // Written by another program: a file this one had open for writing could still be held by another test's
        // fork, and running it would fail as "text file busy".
        use std::io::Write;
        let mut writer = crate::platform::command("sh").args(["-c", "cat > \"$0\""]).arg(path).stdin(std::process::Stdio::piped()).spawn().unwrap();
        writer.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The stand-in for sudo, as a program that sets what it needs to know (the hash of the password, whether a rule is
    /// there) and runs the Python script. The wrapper holds the hash only.
    pub(crate) fn fake_sudo(dir: &Path, python: &str, rule: bool) -> Programs {
        let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_testdata/fake_sudo.py");
        let wrapper = dir.join("sudo");
        let rule = if rule { "export FAKE_SUDO_RULE=1\n" } else { "" };
        script(&wrapper, &format!("#!/bin/sh\nexport FAKE_SUDO_PASSWORD_SHA1={}\nexport FAKE_SUDO_LOG='{}'\nexport FAKE_SUDO_ENV_LOG='{}'\n{rule}exec '{python}' '{}' \"$@\"\n", sha1_of(PASSWORD), dir.join("sudo.log").display(), dir.join("sudo-env.log").display(), py.display()));
        let test = dir.join("test-ok");
        script(&test, "#!/bin/sh\nexit 0\n");
        Programs { sudo: wrapper.display().to_string(), test: test.display().to_string() }
    }

    /// Every file under a folder, as text.
    fn everything(dir: &Path) -> String {
        let mut all = String::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else {
                    all.push_str(&String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()));
                }
            }
        }
        all
    }

    #[test]
    fn a_rule_means_nothing_is_asked_and_without_one_the_password_is() {
        let dir = scratch("rule");
        let Some(o) = fake_options(&dir, &[]) else { return };
        let with_rule = fake_sudo(&dir, &o.program, true);
        // The program checked is the test's own script: macOS has no /bin/true.
        let program = with_rule.test.clone();
        assert!(!needs_password(&with_rule, "agent", &program));
        assert_eq!(check(&with_rule, "agent", &program, &dir, None), Ok(()));
        let without = fake_sudo(&scratch("norule"), &o.program, false);
        assert!(needs_password(&without, "agent", &program));
        assert_eq!(check(&without, "agent", &program, &dir, None), Err(Problem::NeedsPassword));
        assert_eq!(check(&without, "agent", &program, &dir, Some(&Secret::new("wrong"))), Err(Problem::WrongPassword));
        assert_eq!(check(&without, "agent", &program, &dir, Some(&Secret::new(PASSWORD))), Ok(()));
        // With a rule the password is never read, so what follows is left for the program.
        let asked = std::fs::read_to_string(dir.join("sudo.log")).unwrap();
        assert!(asked.contains("\"-n\"") && !asked.contains(PASSWORD), "{asked}");
    }

    #[test]
    fn a_folder_the_user_cannot_write_stops_the_start_and_says_how_to_mend_it() {
        let dir = scratch("folder");
        let Some(o) = fake_options(&dir, &[]) else { return };
        let mut programs = fake_sudo(&dir, &o.program, true);
        let program = programs.test.clone();
        let refuses = dir.join("test-refuses");
        script(&refuses, "#!/bin/sh\nexit 1\n");
        programs.test = refuses.display().to_string();
        let problem = check(&programs, "agent", &program, &dir, None).unwrap_err();
        assert_eq!(problem, Problem::FolderNotWritable(dir.display().to_string()));
        let said = problem.say("agent");
        assert!(said.contains("agent") && said.contains(&dir.display().to_string()) && said.contains("wsl.conf") && said.contains("group"), "{said}");
        // sudo saying something else is passed on, not taken for the folder.
        let odd = dir.join("test-odd");
        script(&odd, "#!/bin/sh\nexit 1\n");
        let mut other = fake_sudo(&dir, &o.program, true);
        other.test = "/no/such/test-program".into();
        assert!(matches!(check(&other, "agent", &program, &dir, None), Err(Problem::Cannot(_))));
    }

    #[test]
    fn a_whole_session_runs_through_sudo_with_the_password_only_on_its_input() {
        let dir = scratch("session");
        let Some(base) = fake_options(&dir, &[]) else { return };
        let programs = fake_sudo(&dir, &base.program, false);
        let password = Secret::new(PASSWORD);
        let env = vec![("GITHUB_TOKEN".to_string(), "ghp_not-on-a-command-line".to_string())];
        let list = names_of(&env);
        let (program, prefix) = sudo_wrap(&programs.sudo, "agent", &list, true, &base.program, &base.prefix);
        let options = Options { program, prefix, env, runas: Some(Launch { user: "agent".into(), password: Some(password) }), wake: Arc::new(|| {}), ..base };
        let folder = options.folder.clone();
        let mut s = Session::new(Tool::Claude, &folder, crate::agent_claude::start(options).unwrap());
        // The stand-in for Claude Code gets its own first line, not the password: the session works.
        wait_for(&mut s, "the models", |s| !s.models.is_empty());
        s.say("hello");
        wait_for(&mut s, "the end of the turn", |s| !s.busy && s.context.is_some());
        assert!(s.items.iter().any(|i| matches!(i, crate::agent_session::Item::Text { text, .. } if text == "Hello there")));
        // The command line named the variable, never its value, and never the password.
        let line = std::fs::read_to_string(dir.join("sudo.log")).unwrap();
        assert!(line.contains("--preserve-env=GITHUB_TOKEN") && !line.contains("ghp_not-on-a-command-line") && !line.contains(PASSWORD), "{line}");
        // The program was given the variable (named to sudo), and nothing else of the person's environment.
        let given = std::fs::read_to_string(dir.join("sudo-env.log")).unwrap();
        assert!(given.contains("GITHUB_TOKEN") && given.contains("HOME"), "{given}");
        // Nothing the test wrote, the transcript included, has the password in it.
        assert!(!everything(&dir).contains(PASSWORD));
        assert!(!format!("{:?}", s.items).contains(PASSWORD));
    }

    #[test]
    fn a_wrong_password_ends_the_session_with_sudos_words_and_never_reaches_the_program() {
        let dir = scratch("wrong");
        let Some(base) = fake_options(&dir, &[]) else { return };
        let programs = fake_sudo(&dir, &base.program, false);
        let (program, prefix) = sudo_wrap(&programs.sudo, "agent", &[], true, &base.program, &base.prefix);
        let options = Options { program, prefix, runas: Some(Launch { user: "agent".into(), password: Some(Secret::new("not it")) }), ..base };
        let folder = options.folder.clone();
        let mut s = Session::new(Tool::Claude, &folder, crate::agent_claude::start(options).unwrap());
        wait_for(&mut s, "the end", |s| s.finished.is_some());
        let why = s.finished.clone().unwrap();
        assert!(why.contains("incorrect password") && !why.contains("not it"), "{why}");
        // The program never ran: it would have logged what it was sent.
        assert!(!dir.join("log.txt").exists() || std::fs::read_to_string(dir.join("log.txt")).unwrap().is_empty());
    }

    #[test]
    fn the_mcp_settings_given_inline_name_the_key_and_do_not_hold_it() {
        let mcp = crate::agent_codex::Mcp { url: "http://127.0.0.1:5000/mcp".into(), token: "tok-very-secret".into(), who: "Claude 1".into() };
        let inline = crate::agent_claude::inline_mcp_config(&mcp);
        assert!(!inline.contains("tok-very-secret"));
        assert!(inline.contains("${LIMONITER_MCP_TOKEN}") && inline.contains("http://127.0.0.1:5000/mcp"), "{inline}");
        assert!(serde_json::from_str::<serde_json::Value>(&inline).is_ok());
    }
}

// ---------- In WSL, against its stand-in ----------

#[test]
fn in_wsl_the_check_asks_the_distribution_as_the_user() {
    let dir = scratch("wsl");
    let Some(mut wsl) = crate::agent_wsl::agent_wsl_tests::fake_wsl(&dir, &[]) else { return };
    // The stand-in's own configuration: a second one, with the folders a user can't write.
    let config = serde_json::json!({"distributions": ["Ubuntu"], "users": ["agent", "locked"], "unwritable": {"locked": ["/mnt/c/proj"]}, "log": dir.join("wsl2.log").display().to_string()});
    let file = dir.join("wsl2.json");
    std::fs::write(&file, config.to_string()).unwrap();
    wsl.1.pop();
    wsl.1.push(file.display().to_string());
    assert_eq!(check_wsl(&wsl, "Ubuntu", "agent", "/mnt/c/proj"), Ok(()));
    assert_eq!(check_wsl(&wsl, "Ubuntu", "locked", "/mnt/c/proj"), Err(Problem::FolderNotWritable("/mnt/c/proj".into())));
    assert!(matches!(check_wsl(&wsl, "Ubuntu", "nobody-here", "/mnt/c/proj"), Err(Problem::Cannot(said)) if said.contains("no user")));
    let asked = std::fs::read_to_string(dir.join("wsl2.log")).unwrap();
    assert!(asked.contains("\"-u\", \"agent\"") && asked.contains("\"test\", \"-w\", \"/mnt/c/proj\""), "{asked}");
}
