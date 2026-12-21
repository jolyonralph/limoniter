//! The archive bar in the window.

use super::*;
use crate::app::tests::app_with;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-archivebar-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wait_for_look(app: &mut Limoniter) {
    for _ in 0..200 {
        app.archive_tick();
        if !app.archive_waiting() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the look never finished");
}

#[test]
fn the_bar_shows_for_an_image_in_a_temp_folder_only_with_an_archive_set() {
    let dir = temp("show");
    let image = dir.join("Game.adf");
    std::fs::write(&image, vec![0u8; 901120]).unwrap();
    // No archive folder: no offer.
    let (mut app, _ctx) = app_with("");
    assert!(app.open_path(&image));
    wait_for_look(&mut app);
    assert!(app.archive.offer.is_none());
    // With one: offered, and says where it would go.
    let archive = dir.join("archive");
    let (mut app, _ctx) = app_with(&format!("archive_folder={}\n", archive.display()));
    assert!(app.open_path(&image));
    wait_for_look(&mut app);
    let (_, offer) = app.archive.offer.clone().expect("an image in the temp folder is offered");
    assert!(offer.can_move);
    assert_eq!((offer.machine.as_str(), offer.kind.as_str()), ("amiga", "adf"));
    // A text file in the same place isn't.
    let text = dir.join("notes.txt");
    std::fs::write(&text, "hello\n").unwrap();
    assert!(app.open_path(&text));
    wait_for_look(&mut app);
    assert!(app.archive.offer.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn moving_points_the_tab_at_the_archive_and_copying_leaves_it() {
    let dir = temp("move");
    let archive = dir.join("archive");
    let image = dir.join("Game.adf");
    std::fs::write(&image, vec![0u8; 901120]).unwrap();
    let (mut app, ctx) = app_with(&format!("archive_folder={}\n", archive.display()));
    assert!(app.open_path(&image));
    wait_for_look(&mut app);
    // Copy: the tab stays where it was.
    app.archive_carry_out(false);
    let copy = archive.join("amiga/adf/Game.adf");
    assert!(image.is_file() && copy.is_file());
    assert_eq!(app.docs[app.active].path.as_deref(), Some(image.as_path()));
    // Move: the tab follows, to a numbered name as the first is taken.
    app.archive.seen = None;
    app.archive_tick();
    wait_for_look(&mut app);
    assert!(app.archive.offer.is_some());
    app.archive_carry_out(true);
    let moved = archive.join("amiga/adf/Game (2).adf");
    assert!(!image.exists() && moved.is_file());
    assert_eq!(app.docs[app.active].path.as_deref(), Some(moved.as_path()));
    let _ = ctx;
    let _ = std::fs::remove_dir_all(&dir);
}
