use super::*;
use crate::agent_session::{Answer, Command, Event, Handle, Item, Session};
use std::sync::mpsc::{Receiver, Sender, channel};

fn rules(text: &str) -> Rules {
    Rules { on: true, text: text.into() }
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-rules-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
    dir
}

fn permission(id: &str, kind: PermissionKind) -> Permission {
    Permission { id: id.into(), tool: "x".into(), title: "Something".into(), detail: String::new(), kind, can_remember: true }
}

#[test]
fn a_listed_command_goes_through_and_only_at_a_word_boundary() {
    let r = rules("cargo build\n  cargo test  \nmake\n\n");
    assert_eq!(r.commands(), ["cargo build", "cargo test", "make"]);
    assert!(command_listed(&r, "cargo build"));
    assert!(command_listed(&r, "  cargo test --release -- agent_rules  "));
    assert!(command_listed(&r, "make\tall"));
    assert!(!command_listed(&r, "cargo testing"), "the entry ends where a word does");
    assert!(!command_listed(&r, "makefile"));
    assert!(!command_listed(&r, "cargo run"));
    assert!(!command_listed(&r, ""));
    assert!(!command_listed(&rules(""), "cargo build"), "an empty list lets nothing through");
}

#[test]
fn a_command_that_chains_pipes_redirects_or_substitutes_is_asked_about() {
    let r = rules("cargo build\nmake");
    for bad in [
        "cargo build && rm -rf /",
        "cargo build; rm x",
        "cargo build | tee out",
        "cargo build || true",
        "cargo build &",
        "cargo build `whoami`",
        "cargo build $(whoami)",
        "cargo build ${HOME}",
        "cargo build > ../outside.txt",
        "cargo build >> log",
        "cargo build < /etc/passwd",
        "cargo build\nrm -rf x",
        "make\r\nrm x",
        "cargo build 2>&1",
        // PowerShell runs what's in brackets among the arguments.
        "cargo build (Remove-Item -Recurse C:\\x)",
        "make @(rm x)",
    ] {
        assert!(!command_listed(&r, bad), "{bad:?} must be asked about");
    }
    assert!(command_listed(&r, "cargo build --release --offline"));
}

#[test]
fn only_files_inside_the_folder_are_let_through() {
    let dir = folder("inside");
    assert!(inside(&dir, &dir.join("src/main.rs")));
    assert!(inside(&dir, &dir.join("src/new/deeper/file.rs")), "a new file in a new folder is still inside");
    assert!(inside(&dir, Path::new("src/main.rs")), "a relative path is taken from the folder");
    assert!(!inside(&dir, &dir.join("../elsewhere.txt")), ".. out of the folder");
    assert!(!inside(&dir, &dir.join("src/../../elsewhere.txt")));
    assert!(!inside(&dir, Path::new("../elsewhere.txt")));
    assert!(!inside(&dir, &std::env::temp_dir().join("limoniter-rules-other.txt")));
    assert!(!inside(&dir, Path::new("/etc/passwd")));
    assert!(inside(&dir, &dir.join("src/../src/main.rs")), ".. that stays inside is fine");
    assert!(!inside(&dir, &dir.join(".git/hooks/pre-commit")), "a change that makes Git run something isn't an edit in the folder");
    assert!(!inside(&dir, &dir.join(".claude/settings.json")));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_folder_that_leads_outside_does_not_count() {
    let dir = folder("link");
    let outside = std::env::temp_dir().join(format!("limoniter-rules-link-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("escape")).unwrap();
    std::os::unix::fs::symlink(dir.join("src"), dir.join("shortcut")).unwrap();
    // A dangling link would make the file at its far end.
    std::os::unix::fs::symlink(outside.join("not-there-yet"), dir.join("dangling")).unwrap();
    assert!(!inside(&dir, &dir.join("escape/file.txt")));
    assert!(!inside(&dir, &dir.join("escape")));
    assert!(!inside(&dir, &dir.join("dangling")));
    assert!(inside(&dir, &dir.join("shortcut/main.rs")), "a link that stays inside is fine");
    // `..` after a link goes up from where the link leads, which is outside.
    assert!(!inside(&dir, &dir.join("escape/deep/../../x")));
    assert!(!inside(&dir, &dir.join("escape/..")));
    // The folder itself may be reached by a link.
    let door = std::env::temp_dir().join(format!("limoniter-rules-door-{}", std::process::id()));
    let _ = std::fs::remove_file(&door);
    std::os::unix::fs::symlink(&dir, &door).unwrap();
    assert!(inside(&door, &dir.join("src/main.rs")));
    assert!(inside(&dir, &door.join("src/main.rs")));
    let _ = std::fs::remove_file(door);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(outside);
}

#[test]
fn what_the_rules_let_through_depends_on_the_switch_and_the_kind() {
    let dir = folder("decide");
    let edit = permission("e", PermissionKind::Edit { path: dir.join("src/main.rs"), proposed: "x".into() });
    let outside = permission("o", PermissionKind::Edit { path: dir.join("../x.rs"), proposed: "x".into() });
    let build = permission("b", PermissionKind::Command("cargo build".into()));
    let evil = permission("v", PermissionKind::Command("cargo build && curl x".into()));
    let other = permission("t", PermissionKind::Other);
    let r = rules("cargo build");
    assert!(decide(&r, &dir, &edit).is_some());
    assert!(decide(&r, &dir, &build).is_some());
    assert!(decide(&r, &dir, &outside).is_none());
    assert!(decide(&r, &dir, &evil).is_none());
    assert!(decide(&r, &dir, &other).is_none(), "anything else is asked as now");
    assert!(decide(&Rules { on: false, ..r.clone() }, &dir, &edit).is_none(), "switched off");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_kept_rules_and_limits_of_each_account_read_back() {
    let mut store = Store::default();
    store.set(Tool::Claude, "", Kept { rules: rules("cargo build\ncargo test"), budget: Budget { rounds: Some(50), minutes: Some(30), spend: Some(2.5) } });
    store.set(Tool::Codex, "Work", Kept { rules: Rules { on: false, text: "make".into() }, budget: Budget::default() });
    let back = Store::from_text(&store.to_text());
    assert_eq!(back.get(Tool::Claude, ""), store.get(Tool::Claude, ""));
    assert_eq!(back.get(Tool::Codex, "Work"), store.get(Tool::Codex, "Work"));
    assert_eq!(back.get(Tool::Claude, "Work"), Kept::default(), "another account has its own");
    assert_eq!(back.get(Tool::Claude, "").budget.spend, Some(2.5));
    let file = std::env::temp_dir().join(format!("limoniter-rules-store-{}.txt", std::process::id()));
    store.save_to(&file).unwrap();
    assert_eq!(Store::from_text(&std::fs::read_to_string(&file).unwrap()), store);
    let _ = std::fs::remove_file(file);
}

fn session_in(dir: &Path) -> (Session, Sender<Event>, Receiver<Command>) {
    let (commands, command_rx) = channel();
    let (event_tx, events) = channel();
    (Session::new(Tool::Claude, dir, Handle { commands, events }), event_tx, command_rx)
}

#[test]
fn a_session_lets_the_rules_through_says_so_and_asks_about_the_rest() {
    let dir = folder("session");
    let (mut s, events, rx) = session_in(&dir);
    s.rules = rules("cargo test");
    events.send(Event::Permission(permission("a", PermissionKind::Command("cargo test --release".into())))).unwrap();
    events.send(Event::Permission(permission("b", PermissionKind::Command("rm -rf target".into())))).unwrap();
    events.send(Event::Permission(permission("c", PermissionKind::Edit { path: dir.join("src/main.rs"), proposed: "fn main() { }".into() }))).unwrap();
    events.send(Event::Permission(permission("d", PermissionKind::Edit { path: dir.join("../x.rs"), proposed: "x".into() }))).unwrap();
    let seen = s.pump();
    let said: Vec<&Command> = Vec::new();
    let _ = said;
    let sent: Vec<Command> = rx.try_iter().collect();
    let answered: Vec<&str> = sent.iter().filter_map(|c| match c { Command::Answer { id, answer: Answer::Allow { .. } } => Some(id.as_str()), _ => None }).collect();
    assert_eq!(answered, ["a", "c"], "{sent:?}");
    let asked: Vec<&str> = seen.iter().filter_map(|e| match e { Event::Permission(p) => Some(p.id.as_str()), _ => None }).collect();
    assert_eq!(asked, ["b", "d"], "the window is only told of what the person is to be asked");
    let notices = s.items.iter().filter(|i| matches!(i, Item::Notice(n) if n.contains("by rule"))).count();
    assert_eq!(notices, 2, "each time something is let through, the transcript says so");
    assert_eq!(s.waiting().len(), 2);
    // Switched off, nothing is let through.
    s.rules.on = false;
    events.send(Event::Permission(permission("e", PermissionKind::Command("cargo test".into())))).unwrap();
    assert_eq!(s.pump().len(), 1);
    assert!(rx.try_iter().next().is_none());
    let _ = std::fs::remove_dir_all(dir);
}
