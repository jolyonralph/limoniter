//! Where AI completion may and may not be used, as the window decides it. These take the choices as an argument:
//! they never switch the real thing on, which would send a request to whatever answers on the person's computer.

use super::*;
use crate::ghost::Config;

fn app_with_file(name: &str) -> (Limoniter, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("ghost-host-{}-{}", std::process::id(), name.replace('.', "-")));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    app.docs[app.active].path = Some(dir.join(name));
    (app, dir)
}

#[test]
fn an_ordinary_file_is_allowed_and_the_model_is_told_its_name_and_the_other_tabs() {
    let (mut app, dir) = app_with_file("main.rs");
    let first = app.active;
    app.new_document();
    let scope = app.ghost_verdict(first, &Config::default()).unwrap();
    assert_eq!(scope.name, "main.rs");
    assert_eq!(scope.path, Some(dir.join("main.rs")));
    assert_eq!(scope.tabs.len(), app.docs.len() - 1, "the names of the other tabs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn files_that_hold_secrets_are_never_allowed_and_nor_are_read_only_ones() {
    for name in [".env", "server.pem", "id_rsa", "credentials.json"] {
        let (app, dir) = app_with_file(name);
        let why = app.ghost_verdict(app.active, &Config::default()).unwrap_err();
        assert!(why.contains("secrets"), "{name}: {why}");
        let _ = std::fs::remove_dir_all(dir);
    }
    let (mut app, dir) = app_with_file("notes.txt");
    app.docs[app.active].text.read_only = true;
    assert!(app.ghost_verdict(app.active, &Config::default()).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_language_or_a_project_can_be_left_out() {
    let (app, dir) = app_with_file("main.rs");
    let language = app.docs[app.active].language_name();
    let off_language = Config { off_languages: vec![language.clone()], ..Config::default() };
    assert!(app.ghost_verdict(app.active, &off_language).unwrap_err().contains(&language));
    let off_project = Config { off_projects: vec![dir.to_string_lossy().into_owned()], ..Config::default() };
    assert!(app.ghost_verdict(app.active, &off_project).unwrap_err().contains("project"));
    let elsewhere = Config { off_projects: vec!["/somewhere/else".into()], off_languages: vec!["Other".into()], ..Config::default() };
    assert!(app.ghost_verdict(app.active, &elsewhere).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn off_it_gives_no_view_a_scope_so_nothing_is_ever_asked() {
    let (mut app, dir) = app_with_file("main.rs");
    // Off is how it starts (the choices are read from a folder of their own in tests, where nothing was saved).
    assert!(!crate::ghost::config().enabled);
    app.ghost_prepare(app.active);
    assert!(app.docs[app.active].text_state.ghost.scope.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
