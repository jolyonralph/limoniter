//! Encrypting a file in the window: saving, opening, and what is kept on the disk meanwhile.

use super::tests::{app_with, draw};
use super::*;

const SECRET: &str = "the lemon cake recipe";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-password-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every file under a folder that holds the secret in plain text.
fn leaks(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(leaks(&path));
        } else if std::fs::read(&path).is_ok_and(|bytes| bytes.windows(6).any(|w| w == b"lemon ")) {
            found.push(path);
        }
    }
    found
}

fn encrypted_tab(dir: &Path) -> (Limoniter, Context, PathBuf) {
    let path = dir.join("recipe.txt");
    std::fs::write(&path, SECRET).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.encrypt_active("hunter2 hunter2".into()));
    (app, ctx, path)
}

#[test]
fn encrypting_saves_the_file_encrypted_and_every_later_save_too() {
    let dir = folder("save");
    let (mut app, ctx, path) = encrypted_tab(&dir);
    let on_disk = std::fs::read(&path).unwrap();
    assert!(crate::file_password::is_encrypted(&on_disk));
    assert!(!String::from_utf8_lossy(&on_disk).contains("lemon"));
    assert!(app.docs[app.active].password.is_some());
    // Typing and saving again stays encrypted, and opens to the new text.
    app.doc().text.type_text("Note: ");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.save(app.active));
    let again = std::fs::read(&path).unwrap();
    assert!(crate::file_password::is_encrypted(&again) && again != on_disk);
    assert_eq!(crate::file_password::decrypt(&again, "hunter2 hunter2").unwrap(), format!("Note: {SECRET}").as_bytes());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_asks_for_the_password_and_a_wrong_one_is_refused_and_asks_again() {
    let dir = folder("open");
    let (app, _ctx, path) = encrypted_tab(&dir);
    drop(app);
    let (mut next, ctx) = app_with("");
    assert!(next.open_path(&path));
    assert!(matches!(&next.dialog, Dialog::Password(state) if matches!(state.mode, file_password_host::Mode::Open(_))));
    assert_eq!(next.docs.len(), 1, "nothing opened yet");
    assert!(next.docs[0].is_blank());
    let problem = next.open_encrypted(&path, "wrong").unwrap_err();
    assert!(problem.contains("right password"), "{problem}");
    assert!(next.docs[0].is_blank() && next.docs[0].path.is_none(), "still not open");
    assert!(next.open_encrypted(&path, "hunter2 hunter2").is_ok());
    draw(&mut next, &ctx, Vec::new());
    let doc = &next.docs[next.active];
    assert_eq!(doc.text.all_lines().iter().map(|l| l.to_string()).collect::<String>(), SECRET);
    assert_eq!(doc.password.as_deref(), Some("hunter2 hunter2"));
    assert!(!doc.is_modified());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dialog_opens_the_file_when_the_password_is_typed_into_it() {
    let dir = folder("dialog");
    let (app, _ctx, path) = encrypted_tab(&dir);
    drop(app);
    let (mut next, ctx) = app_with("");
    assert!(next.open_path(&path));
    if let Dialog::Password(state) = &mut next.dialog {
        state.password = "nope".into();
    }
    assert!(next.password_dialog_step(&ctx));
    let Dialog::Password(state) = &next.dialog else {
        panic!("the box stays for another try");
    };
    assert!(state.error.contains("right password") && state.password.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn removing_the_password_saves_plain_text_again() {
    let dir = folder("remove");
    let (mut app, _ctx, path) = encrypted_tab(&dir);
    assert!(app.remove_password_active());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), SECRET);
    assert!(app.docs[app.active].password.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_encrypted_leaves_plain_text_in_recovery_or_history() {
    let dir = folder("kept");
    let root = dir.join("recovery");
    let path = dir.join("recipe.txt");
    std::fs::write(&path, SECRET).unwrap();
    let (mut app, ctx) = app_with("hot_exit=true\nkeep_undo_history=true\n");
    app.start_recovery_in(root.clone());
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.encrypt_active("hunter2 hunter2".into()));
    app.doc().text.type_text("lemon scribble ");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.docs[app.active].is_modified());
    // The ticks that copy changes for recovery, and the copy made as the window closes.
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    app.emergency_save();
    assert!(!app.keep_for_next_start(app.active), "hot exit leaves an encrypted file to the usual question");
    // Saving keeps no undo history either.
    assert!(app.save(app.active));
    app.finish_history_job();
    app.finish_recovery();
    let found = leaks(&dir);
    assert_eq!(found, Vec::<PathBuf>::new(), "plain text found on disk");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn autosave_writes_an_encrypted_file_encrypted() {
    let dir = folder("autosave");
    let path = dir.join("recipe.txt");
    std::fs::write(&path, SECRET).unwrap();
    let (mut app, ctx) = app_with("autosave=true\nautosave_seconds=60\n");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    assert!(app.encrypt_active("pw pw pw".into()));
    app.doc().text.type_text("lemon ");
    draw(&mut app, &ctx, Vec::new());
    app.doc().unsaved_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(3600));
    draw(&mut app, &ctx, Vec::new());
    let on_disk = std::fs::read(&path).unwrap();
    assert!(crate::file_password::is_encrypted(&on_disk), "still encrypted after autosave");
    assert_eq!(crate::file_password::decrypt(&on_disk, "pw pw pw").unwrap(), format!("lemon {SECRET}").as_bytes());
    assert!(!app.docs[app.active].is_modified(), "autosave did save it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plain_file_is_not_taken_for_an_encrypted_one() {
    let dir = folder("plain");
    let path = dir.join("plain.txt");
    std::fs::write(&path, "LIMONITER-ENC1 is only the start of a sentence.").unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(app.dialog, Dialog::None));
    assert!(app.docs[app.active].password.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_menu_offers_remove_only_for_an_encrypted_file() {
    let dir = folder("menu");
    let (mut app, _ctx, _path) = encrypted_tab(&dir);
    assert!(app.can(Command::DecryptFile) && app.can(Command::EncryptFile));
    assert!(app.remove_password_active());
    assert!(!app.can(Command::DecryptFile));
    let _ = std::fs::remove_dir_all(&dir);
}
