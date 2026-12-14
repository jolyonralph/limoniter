//! Checkpoints in a shadow repository: made, rewound (changed, created and deleted files), skipped when the
//! project is too big, and the project's own Git left alone.

use super::*;

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-checkpoint-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A project with a few files, and a checkpoint repository beside it. None where there's no Git.
fn project(tag: &str) -> Option<(PathBuf, Checkpoints)> {
    crate::git::program()?;
    let dir = folder(tag);
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    std::fs::write(project.join("src/b.txt"), "bee\n").unwrap();
    std::fs::write(project.join("keep.log"), "ignored\n").unwrap();
    std::fs::write(project.join(".gitignore"), "*.log\n").unwrap();
    let checkpoints = Checkpoints::in_folder(&dir.join("shadow"), &project);
    Some((project, checkpoints))
}

#[test]
fn files_changed_created_and_deleted_since_a_checkpoint_are_put_back() {
    let Some((project, cp)) = project("rewind") else { return };
    let before = cp.snapshot("first").unwrap();
    std::fs::write(project.join("a.txt"), "changed\n").unwrap();
    std::fs::remove_file(project.join("src/b.txt")).unwrap();
    std::fs::remove_dir(project.join("src")).unwrap();
    std::fs::write(project.join("new.txt"), "made by a command\n").unwrap();
    std::fs::create_dir_all(project.join("deep/er")).unwrap();
    std::fs::write(project.join("deep/er/c.txt"), "c\n").unwrap();
    let plan = cp.plan(&before).unwrap();
    assert_eq!(plan, Plan { change: vec!["a.txt".into()], create: vec!["src/b.txt".into()], delete: vec!["deep/er/c.txt".into(), "new.txt".into()] });
    // Asking changes nothing.
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "changed\n");
    let done = cp.restore(&before).unwrap();
    assert_eq!(done, plan);
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "one\n");
    assert_eq!(std::fs::read_to_string(project.join("src/b.txt")).unwrap(), "bee\n");
    assert!(!project.join("new.txt").exists());
    assert!(!project.join("deep").exists(), "the folders it emptied went too");
    assert_eq!(std::fs::read_to_string(project.join("keep.log")).unwrap(), "ignored\n", "what .gitignore leaves out is left alone");
    assert!(cp.plan(&before).unwrap().is_empty());
}

#[test]
fn each_turn_has_its_own_checkpoint_and_an_earlier_one_can_be_gone_back_to() {
    let Some((project, cp)) = project("turns") else { return };
    let first = cp.snapshot("one").unwrap();
    std::fs::write(project.join("a.txt"), "two\n").unwrap();
    let second = cp.snapshot("two").unwrap();
    std::fs::write(project.join("a.txt"), "three\n").unwrap();
    assert_ne!(first, second);
    cp.restore(&second).unwrap();
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "two\n");
    cp.restore(&first).unwrap();
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "one\n");
}

#[test]
fn the_projects_own_git_is_never_touched() {
    let Some((project, cp)) = project("own-git") else { return };
    let run = |args: &[&str]| crate::platform::command(crate::git::program().unwrap()).args(args).current_dir(&project).output().unwrap();
    assert!(run(&["init", "-q"]).status.success());
    run(&["add", "-A"]);
    // Git's own background upkeep after a commit (newer Gits, on macOS especially) would come and go in .git while the
    // test looks, so it's off here, and Git's lock files aren't compared.
    run(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "maintenance.auto=false", "-c", "gc.auto=0", "commit", "-qm", "mine"]);
    let list = |dir: &Path| {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p)
                } else if p.extension().is_none_or(|x| x != "lock") {
                    all.push((p.clone(), std::fs::read(&p).unwrap(), std::fs::metadata(&p).unwrap().modified().unwrap()))
                }
            }
        }
        all.sort();
        all
    };
    let own = project.join(".git");
    let before = list(&own);
    let first = cp.snapshot("a").unwrap();
    std::fs::write(project.join("a.txt"), "x\n").unwrap();
    std::fs::write(project.join("n.txt"), "n\n").unwrap();
    cp.snapshot("b").unwrap();
    cp.restore(&first).unwrap();
    assert_eq!(list(&own), before, "nothing in the project's .git changed");
    // Its history and its index are as they were, and the checkpoint repository is kept out of the project.
    assert!(String::from_utf8_lossy(&run(&["log", "--oneline"]).stdout).contains("mine"));
    assert!(!project.join(".git").join("shadow").exists());
}

#[test]
fn a_project_too_big_to_snapshot_quickly_is_skipped_with_a_note() {
    let Some((project, cp)) = project("big") else { return };
    let cp = cp.with_limit(Limit { files: 2, bytes: u64::MAX, looking: Duration::from_secs(30) });
    let Err(Skip::TooBig(why)) = cp.snapshot("x") else { panic!("should be too big") };
    assert!(why.contains("too big"), "{why}");
    // Not looked at again: even with room it stays skipped this session.
    std::fs::remove_file(project.join("a.txt")).unwrap();
    assert!(matches!(cp.snapshot("y"), Err(Skip::TooBig(_))));
    let by_size = Checkpoints::in_folder(&project.parent().unwrap().join("shadow2"), &project).with_limit(Limit { files: 1000, bytes: 3, looking: Duration::from_secs(30) });
    assert!(matches!(by_size.snapshot("z"), Err(Skip::TooBig(_))));
}

#[test]
fn old_checkpoints_are_cleaned_up_and_recent_ones_kept() {
    let Some((_, cp)) = project("clean") else { return };
    cp.snapshot("x").unwrap();
    let root = cp.git_dir.parent().unwrap().to_path_buf();
    assert_eq!(clean_up(&root, Duration::from_secs(3600)), 0, "just used");
    assert!(cp.git_dir.join("HEAD").exists());
    assert_eq!(clean_up(&root, Duration::from_secs(0)), 1, "nothing was used for no time at all");
    assert!(!cp.git_dir.exists());
}

#[test]
fn projects_with_the_same_name_in_different_places_have_their_own_checkpoints() {
    let a = key_of(Path::new("/one/app"));
    let b = key_of(Path::new("/two/app"));
    assert_ne!(a, b);
    assert!(a.starts_with("app-"));
}

/// A project folder holding a repository of its own (as H:\Limoniter holds app\): its files are kept and put back
/// too, its own `.gitignore` counts, and its own Git is left alone. Git alone would keep `app/` as one entry and
/// never look inside it.
#[test]
fn a_repository_inside_the_project_is_kept_file_by_file() {
    let Some((project, cp)) = project("nested") else { return };
    let app = project.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let git = |args: &[&str]| {
        let out = crate::platform::command(crate::git::program().unwrap()).current_dir(&app).args(["-c", "user.name=T", "-c", "user.email=t@example.com"]).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "--quiet"]);
    std::fs::write(app.join("main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(app.join("lib.rs"), "// lib\n").unwrap();
    std::fs::write(app.join(".gitignore"), "target/\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "--quiet", "-m", "first"]);
    let head = std::fs::read(app.join(".git/HEAD")).unwrap();
    let before = cp.snapshot("first").unwrap();
    std::fs::write(app.join("main.rs"), "fn main() { changed(); }\n").unwrap();
    std::fs::remove_file(app.join("lib.rs")).unwrap();
    std::fs::write(app.join("new.rs"), "// new\n").unwrap();
    std::fs::create_dir_all(app.join("target")).unwrap();
    std::fs::write(app.join("target/build.o"), "ignored by app's own .gitignore").unwrap();
    // The next turn's snapshot keeps up with the files inside it.
    let after = cp.snapshot("second").unwrap();
    assert_ne!(before, after);
    let plan = cp.plan(&before).unwrap();
    assert_eq!(plan, Plan { change: vec!["app/main.rs".into()], create: vec!["app/lib.rs".into()], delete: vec!["app/new.rs".into()] });
    cp.restore(&before).unwrap();
    assert_eq!(std::fs::read_to_string(app.join("main.rs")).unwrap(), "fn main() {}\n");
    assert_eq!(std::fs::read_to_string(app.join("lib.rs")).unwrap(), "// lib\n");
    assert!(!app.join("new.rs").exists());
    assert!(app.join("target/build.o").exists(), "what app's .gitignore leaves out is left alone");
    assert_eq!(std::fs::read(app.join(".git/HEAD")).unwrap(), head, "app's own Git is untouched");
}

/// What Windows Git says when a project on a WSL share has a Linux link it can't open (as the mindat project's
/// pdfview was): the file is named, so the checkpoint is kept without it rather than not at all.
#[test]
fn a_file_git_cant_read_is_left_out_of_the_checkpoint_not_the_whole_turn() {
    let said = "error: open(\"pdfview\"): No such file or directory\nerror: unable to index file 'pdfview'\nfatal: adding files failed";
    assert_eq!(crate::agent_checkpoint::unreadable_for_tests(said), ["pdfview"]);
    assert!(crate::agent_checkpoint::unreadable_for_tests("fatal: not a git repository").is_empty(), "any other failure is still one");
}
