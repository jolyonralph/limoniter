use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-notes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn notes_are_kept_beside_any_file_and_empty_ones_take_the_file_away() {
    let dir = temp("write");
    let image = dir.join("Game.adf");
    std::fs::write(&image, b"x").unwrap();
    assert_eq!(side_file(&image), dir.join("Game.adf.notes"));
    assert_eq!(read(&image), None);
    write(&image, "Bought at a fair.\nSleeve missing.  ").unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("Game.adf.notes")).unwrap(), "Bought at a fair.\nSleeve missing.\n");
    assert_eq!(read(&image).unwrap(), "Bought at a fair.\nSleeve missing.");
    write(&image, "  \n").unwrap();
    assert!(!side_file(&image).exists());
    // Nothing to take away is no trouble.
    write(&image, "").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_serial_number_is_the_first_line() {
    assert_eq!(join("AB-12", "Dusty."), "Serial: AB-12\nDusty.");
    assert_eq!(join(" AB-12 ", ""), "Serial: AB-12");
    assert_eq!(join("", "Dusty."), "Dusty.");
    assert_eq!(split("Serial: AB-12\nDusty.\nMore."), ("AB-12".to_string(), "Dusty.\nMore.".to_string()));
    assert_eq!(split("Serial: AB-12"), ("AB-12".to_string(), String::new()));
    assert_eq!(split("Dusty."), (String::new(), "Dusty.".to_string()));
}

#[test]
fn notes_and_the_missing_list_follow_a_renamed_file_but_never_write_over_one() {
    let dir = temp("follow");
    let (from, to) = (dir.join("a.adf"), dir.join("b.adf"));
    std::fs::write(&from, b"x").unwrap();
    write(&from, "Serial: 1").unwrap();
    std::fs::write(crate::media::damage::side_file(&from), b"list").unwrap();
    std::fs::rename(&from, &to).unwrap();
    follow(&from, &to);
    assert_eq!(read(&to).unwrap(), "Serial: 1");
    assert!(crate::media::damage::side_file(&to).is_file() && !side_file(&from).exists() && !crate::media::damage::side_file(&from).exists());
    // A copy takes them too, unless it has notes of its own.
    let copy = dir.join("c.adf");
    std::fs::copy(&to, &copy).unwrap();
    write(&copy, "Mine").unwrap();
    copied(&to, &copy);
    assert_eq!(read(&copy).unwrap(), "Mine");
    assert!(crate::media::damage::side_file(&copy).is_file());
    assert_eq!(companions(&to).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_recycle_bin_question_names_what_goes_with_the_file() {
    let dir = temp("bin");
    let image = dir.join("a.adf");
    std::fs::write(&image, b"x").unwrap();
    assert_eq!(bin_question(&image), "");
    write(&image, "Hi").unwrap();
    assert!(bin_question(&image).contains("a.adf.notes"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_search_finds_files_by_their_notes_after_those_found_by_name() {
    let dir = temp("find");
    let (a, b, c) = (dir.join("one.adf"), dir.join("two.adf"), dir.join("three.adf"));
    for f in [&a, &b, &c] {
        std::fs::write(f, b"x").unwrap();
    }
    write(&a, "Serial: ZX-99\nAttic").unwrap();
    write(&b, "Cellar").unwrap();
    // The list of every file in a project has the notes files in it too.
    let (na, nb) = (side_file(&a), side_file(&b));
    let files: Vec<(&Path, String)> = [&a, &b, &c, &na, &nb].into_iter().map(|p| (p.as_path(), p.file_name().unwrap().to_string_lossy().into_owned())).collect();
    let found = found_in_notes("zx-99", &files, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, a.as_path());
    assert!(found_in_notes("zx-99", &files, &[a.as_path()]).is_empty(), "not twice");
    assert!(found_in_notes("zx", &files, &[]).is_empty(), "short searches don't read the notes");
    assert!(found_in_notes("cellar", &files, &[]).iter().all(|f| f.0 == b.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_saves_what_is_typed_and_empty_deletes() {
    let dir = temp("editor");
    let image = dir.join("a.adf");
    std::fs::write(&image, b"x").unwrap();
    let mut editor = Editor::default();
    editor.show(&image);
    assert!(editor.text.is_empty());
    editor.text = "Serial: 7\nWorks.".into();
    editor.save().unwrap();
    assert_eq!(read(&image).unwrap(), "Serial: 7\nWorks.");
    // Another file is read afresh, and coming back shows what was kept.
    let other = dir.join("b.adf");
    std::fs::write(&other, b"x").unwrap();
    editor.show(&other);
    assert!(editor.text.is_empty());
    editor.show(&image);
    assert_eq!(editor.text, "Serial: 7\nWorks.");
    editor.text.clear();
    editor.save().unwrap();
    assert!(!side_file(&image).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_section_draws_with_its_box_and_save_button() {
    let ctx = egui::Context::default();
    let dir = temp("draw");
    let image = dir.join("a.adf");
    std::fs::write(&image, b"x").unwrap();
    write(&image, "Kept").unwrap();
    let mut editor = Editor::default();
    let mut out = ctx.run_ui(Default::default(), |ui| draw(ui, &mut editor, &image));
    out.textures_delta.clear();
    assert_eq!(editor.text, "Kept");
    let _ = std::fs::remove_dir_all(&dir);
}
