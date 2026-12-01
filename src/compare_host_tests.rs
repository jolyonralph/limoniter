//! The compare tabs, as the window uses them: opening each kind, editing and saving both sides, copying a change
//! across, comparing folders and copying between them, and saving patches and reports.

use super::super::tests::{app_with, draw};
use super::*;

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-compare-tab-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

fn file_tab(app: &mut Limoniter) -> &mut FileCompare {
    match app.docs[app.active].compare.as_deref_mut() {
        Some(CompareTab::Files(files)) => files,
        _ => panic!("no file comparison is in front"),
    }
}

fn folder_tab(app: &mut Limoniter) -> &mut FolderCompare {
    match app.docs[app.active].compare.as_deref_mut() {
        Some(CompareTab::Folders(folders)) => folders,
        _ => panic!("no folder comparison is in front"),
    }
}

/// The lines of one side of the file comparison in front.
fn side_lines(app: &mut Limoniter, side: usize) -> Vec<String> {
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    let lines = pair[side].text.all_lines().iter().map(|line| line.to_string()).collect();
    app.docs[index].compare = Some(tab);
    lines
}

fn wait_for_folders(app: &mut Limoniter, ctx: &Context) {
    let began = std::time::Instant::now();
    loop {
        draw(app, ctx, Vec::new());
        let folders = folder_tab(app);
        if !folders.busy() && !folders.snapshot_wanted {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "the comparison never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn two_files_open_side_by_side_at_their_first_difference() {
    let dir = folder("pair");
    let (left, right) = (dir.join("left.txt"), dir.join("right.txt"));
    write(&left, "one\ntwo\nthree\nfour\n");
    write(&right, "one\nTWO\nthree\nfour\nfive\n");
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&left, &right);
    assert_eq!(app.docs.len(), 1, "the blank tab gives way to it");
    assert_eq!(app.docs[app.active].name(), "left.txt \u{2194} right.txt");
    let files = file_tab(&mut app);
    assert_eq!(files.diff.summary(), "2 differences");
    assert_eq!(files.diff.current, Some(1), "it starts at the first difference");
    assert!(matches!(files.sources[0], Source2::Own(_)) && matches!(files.sources[1], Source2::Own(_)));
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    // Next goes on to the extra line, and wraps round.
    app.run_now(&ctx, Command::NextChange);
    assert_eq!(file_tab(&mut app).diff.current, Some(3));
    app.run_now(&ctx, Command::NextChange);
    assert_eq!(file_tab(&mut app).diff.current, Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_sides_edit_undo_and_save_and_a_change_copies_across() {
    let dir = folder("edit");
    let (left, right) = (dir.join("a.txt"), dir.join("b.txt"));
    write(&left, "same\nours\nend\n");
    write(&right, "same\ntheirs\nend\n");
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&left, &right);
    // Copying the difference to the right, then undoing it there.
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    files.diff.copy_change(pair, 1, Direction::LeftToRight).unwrap();
    app.docs[index].compare = Some(tab);
    assert_eq!(side_lines(&mut app, 1)[1], "ours");
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(file_tab(&mut app).diff.summary(), "No differences", "worked out again after the edit");
    assert!(app.docs[app.active].is_modified(), "the tab knows a side has unsaved changes");
    file_tab(&mut app).diff.active = 1;
    app.run_now(&ctx, Command::Undo);
    assert_eq!(side_lines(&mut app, 1)[1], "theirs", "Undo goes to the side in use");
    app.run_now(&ctx, Command::Redo);
    // Saving writes the changed side to its file.
    app.run_now(&ctx, Command::Save);
    assert_eq!(std::fs::read_to_string(&right).unwrap(), "same\nours\nend\n");
    assert_eq!(std::fs::read_to_string(&left).unwrap(), "same\nours\nend\n", "the other side was never changed");
    assert!(!app.docs[app.active].is_modified());
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_open_file_is_compared_with_its_unsaved_edits_and_edited_in_its_tab() {
    let dir = folder("open");
    let (left, right) = (dir.join("a.txt"), dir.join("b.txt"));
    write(&left, "x\ny\n");
    write(&right, "x\ny\n");
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&left));
    app.doc().text.set_content(vec!["x".into(), "changed".into(), String::new()]);
    let open = app.docs[app.active].id;
    app.open_file_compare(&left, &right);
    let files = file_tab(&mut app);
    assert!(matches!(files.sources[0], Source2::Open(id) if id == open), "the tab's own text is used");
    assert_eq!(files.diff.difference_count(), 1);
    draw(&mut app, &ctx, Vec::new());
    // Its tab closes; the comparison carries on with the file as it is on disk.
    let at = app.docs.iter().position(|doc| doc.id == open).unwrap();
    app.docs[at].text.mark_saved();
    app.close_tab(at);
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(file_tab(&mut app).sources[0], Source2::Own(_)));
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(file_tab(&mut app).diff.difference_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ignoring_spaces_case_and_line_endings_changes_what_differs() {
    let dir = folder("ignore");
    let (left, right) = (dir.join("a.txt"), dir.join("b.txt"));
    write(&left, "Hello  World\r\nend\r\n");
    write(&right, "hello world\nend\n");
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&left, &right);
    assert_eq!(file_tab(&mut app).diff.difference_count(), 1);
    file_tab(&mut app).diff.options = TextOptions { ignore_whitespace: true, ignore_case: true, ignore_line_endings: true };
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(file_tab(&mut app).diff.difference_count(), 0);
    file_tab(&mut app).diff.options.ignore_line_endings = false;
    draw(&mut app, &ctx, Vec::new());
    assert!(file_tab(&mut app).diff.difference_count() > 0, "CR LF against LF");
    assert!(file_tab(&mut app).diff.note.contains("Line endings differ"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_patch_of_two_files_is_a_unified_diff() {
    let dir = folder("patch");
    let (left, right) = (dir.join("a.txt"), dir.join("b.txt"));
    write(&left, "1\n2\n3\n");
    write(&right, "1\nTWO\n3\n");
    let (mut app, _ctx) = app_with("");
    app.open_file_compare(&left, &right);
    let index = app.active;
    let mut tab = app.docs[index].compare.take().unwrap();
    let CompareTab::Files(files) = &mut *tab else { panic!() };
    let names = files.names.clone();
    let pair = two_docs(&mut app.docs, &mut files.sources).unwrap();
    let patch = file_patch(&names, [&*pair[0], &*pair[1]], &TextOptions::default());
    assert!(patch.ends_with("@@ -1,3 +1,3 @@\n 1\n-2\n+TWO\n 3\n"), "{patch}");
    assert!(patch.starts_with("--- "));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_that_arent_text_are_compared_byte_by_byte() {
    let dir = folder("bytes");
    let (left, right) = (dir.join("a.bin"), dir.join("b.bin"));
    std::fs::write(&left, [0u8, 1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    std::fs::write(&right, [0u8, 1, 9, 3, 4, 5, 6, 7, 8, 10]).unwrap();
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&left, &right);
    let Some(CompareTab::Bytes(bytes)) = app.docs[app.active].compare.as_deref_mut() else {
        panic!("a byte comparison opens");
    };
    assert_eq!(bytes.differences, [2..3, 9..10]);
    assert!(bytes.summary().contains("2 bytes differ, in 2 places"), "{}", bytes.summary());
    bytes.step(true);
    assert_eq!(bytes.current, Some(0));
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pictures_are_compared_as_pictures() {
    let dir = folder("pictures");
    let (left, right) = (dir.join("a.scr"), dir.join("b.scr"));
    let mut screen = vec![0u8; 6912];
    screen[6144..].fill(0x38);
    std::fs::write(&left, &screen).unwrap();
    screen[0] = 0xFF;
    std::fs::write(&right, &screen).unwrap();
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&left, &right);
    let Some(CompareTab::Pictures(pictures)) = app.docs[app.active].compare.as_deref() else {
        panic!("a picture comparison opens");
    };
    assert_eq!(pictures.difference.3, 8, "eight pixels across the first byte");
    assert!(pictures.summary().contains("8 pixels differ"));
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_file_twice_is_refused() {
    let dir = folder("same");
    let path = dir.join("a.txt");
    write(&path, "x");
    let (mut app, _ctx) = app_with("");
    app.open_file_compare(&path, &path);
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("same file")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folders_are_compared_in_the_background_and_copied_between_with_a_preview_first() {
    let dir = folder("folders");
    let (left, right) = (dir.join("left"), dir.join("right"));
    write(&left.join("same.txt"), "same");
    write(&right.join("same.txt"), "same");
    write(&left.join("changed.txt"), "new version");
    write(&right.join("changed.txt"), "old");
    write(&left.join("sub/only-left.txt"), "mine");
    write(&right.join("only-right.txt"), "theirs");
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(&left, &right);
    assert_eq!(app.docs[app.active].name(), "left \u{2194} right");
    folder_tab(&mut app).mode = Mode::Thorough;
    let known = app.known_hosts.clone();
    folder_tab(&mut app).start(known, None);
    wait_for_folders(&mut app, &ctx);
    let found = folder_tab(&mut app);
    let result = found.result.as_ref().expect("it finished");
    assert_eq!(result.counts(), engine::Counts { same: 1, different: 1, left_only: 1, right_only: 1, ..Default::default() });
    assert!(found.expanded.contains("sub"), "folders that differ start opened out");
    // Choosing everything and copying it to the right: a preview first, and only what differs.
    found.selected = result.rows.iter().filter(|row| row.parent.is_none()).map(|row| row.path.clone()).collect();
    let root = compare_backups_root();
    found.plan_copy(Direction::LeftToRight, &root).unwrap();
    let plan = &found.copy.as_ref().unwrap().plan;
    let names: Vec<(&str, bool)> = plan.files.iter().map(|item| (item.path.as_str(), item.replaces)).collect();
    assert_eq!(names, [("sub/only-left.txt", false), ("changed.txt", true)]);
    assert_eq!(std::fs::read_to_string(right.join("changed.txt")).unwrap(), "old", "nothing happens until it's confirmed");
    draw(&mut app, &ctx, Vec::new());
    folder_tab(&mut app).confirm_copy(None);
    wait_for_folders(&mut app, &ctx);
    assert_eq!(std::fs::read_to_string(right.join("changed.txt")).unwrap(), "new version");
    assert_eq!(std::fs::read_to_string(right.join("sub/only-left.txt")).unwrap(), "mine");
    assert!(right.join("only-right.txt").exists(), "nothing is deleted");
    let notice = folder_tab(&mut app).notice.clone().unwrap();
    assert!(notice.contains("Copied 2 files") && notice.contains("kept in"), "{notice}");
    // It compares again by itself afterwards.
    let counts = folder_tab(&mut app).result.as_ref().unwrap().counts();
    assert_eq!((counts.same, counts.different, counts.left_only, counts.right_only), (3, 0, 0, 1));
    // A report and a patch.
    let id = app.docs[app.active].id;
    let report = dir.join("report.html");
    app.save_folder_report(id, &report).unwrap().unwrap();
    assert!(std::fs::read_to_string(&report).unwrap().contains("Only on the right"));
    let text = dir.join("report.txt");
    app.save_folder_report(id, &text).unwrap().unwrap();
    assert!(std::fs::read_to_string(&text).unwrap().starts_with("Folder comparison\n"));
    let patch = dir.join("all.patch");
    app.start_folder_patch(id, patch.clone());
    wait_for_folders(&mut app, &ctx);
    assert!(std::fs::read_to_string(&patch).unwrap().contains("+++ b/only-right.txt"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_pair_in_a_folder_comparison_opens_as_a_file_comparison() {
    let dir = folder("pair-from-folders");
    write(&dir.join("l/a.txt"), "1\n2\n");
    write(&dir.join("r/a.txt"), "1\n3\n");
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(dir.join("l"), dir.join("r"));
    wait_for_folders(&mut app, &ctx);
    let id = app.docs[app.active].id;
    app.folder_compare_act(id, FolderAct::OpenPair(0));
    assert_eq!(file_tab(&mut app).diff.difference_count(), 1);
    assert_eq!(app.docs.len(), 2, "in a tab of its own");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_side_that_cant_be_read_says_why() {
    let (mut app, ctx) = app_with("");
    app.open_folder_compare("/no/such/left", "/no/such/right");
    wait_for_folders(&mut app, &ctx);
    assert!(folder_tab(&mut app).problem.as_deref().is_some_and(|p| p.contains("isn't a folder") || p.contains("couldn't be read")));
    // A folder comparison with nothing chosen yet just waits.
    app.open_folder_compare_sides(None, None);
    assert!(folder_tab(&mut app).job.is_none());
    let known = app.known_hosts.clone();
    folder_tab(&mut app).start(known, None);
    assert!(folder_tab(&mut app).problem.as_deref().is_some_and(|p| p.contains("Choose")));
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn every_way_in_opens_the_compare_tab() {
    let (mut app, ctx) = app_with("");
    // The commands are in the menus and the command box, and need no file open.
    for command in [Command::CompareFiles, Command::CompareFolders] {
        assert!(command.works_without_file());
        assert!(crate::app::script_host::SCRIPT_COMMANDS.iter().any(|(_, known)| *known == command));
    }
    app.run_now(&ctx, Command::CompareFolders);
    assert!(matches!(app.docs[app.active].compare.as_deref(), Some(CompareTab::Folders(_))));
    // Compare with... still asks which, from the file in front.
    app.new_document();
    app.doc().text.set_content(vec!["a".into()]);
    app.new_document();
    app.doc().text.set_content(vec!["b".into()]);
    app.run_now(&ctx, Command::Compare);
    let Dialog::ComparePick(others) = &app.dialog else { panic!("it asks which") };
    assert_eq!(others.len(), 1, "the other file, not this one or the compare tab");
    app.dialog = Dialog::None;
    // A pair of sides as a picker shows them, and back.
    let side = Side::Git { repo: PathBuf::from("/repo"), revision: "main".into(), folder: "src".into() };
    let picker = SidePicker::of(&side);
    assert_eq!(picker.kind, SideKind::Git);
    assert_eq!(picker.revision, "main");
    let server = SidePicker { kind: SideKind::Server, path: "sftp://me@example.com/srv".into(), ..SidePicker::default() };
    assert!(matches!(server.side(), Ok(Side::Sftp { folder, .. }) if folder == "/srv"));
    assert!(SidePicker { kind: SideKind::Folder, path: " ".into(), ..SidePicker::default() }.side().is_err());
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn every_copy_to_the_left_or_right_has_an_arrow_pointing_the_way() {
    let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*Copy (?:this difference )?to the (right|left)(?:[^"\\]|\\.)*)""#).unwrap();
    let mut seen = 0;
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(entry.path()).unwrap();
        for found in literal.captures_iter(&source) {
            let arrow = if &found[2] == "right" { "\\u{2192}" } else { "\\u{2190}" };
            assert!(found[1].contains(arrow), "{name}: \"{}\" needs {arrow}", &found[1]);
            seen += 1;
        }
    }
    assert!(seen >= 8, "found only {seen} labels");
}

#[test]
fn the_small_copy_buttons_sit_beside_the_side_they_copy_to() {
    let strip = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(144.0, 400.0));
    let (to_left, to_right) = copy_button_places(strip, 50.0, 90.0);
    assert!(to_left.x < to_right.x, "the left-pointing button lies left of the right-pointing one");
    assert!(to_left.x < strip.center().x && to_right.x > strip.center().x);
    assert_eq!((to_left.y, to_right.y), (50.0, 90.0), "each is level with its own side's part of the difference");
}

#[test]
fn a_folder_comparison_ignores_old_changes_and_keeps_that_with_its_session() {
    let dir = folder("ignore-old");
    let (left, right) = (dir.join("left"), dir.join("right"));
    write(&left.join("old.txt"), "a");
    write(&right.join("old.txt"), "bb");
    write(&left.join("new.txt"), "a");
    write(&right.join("new.txt"), "bb");
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(100 * 24 * 60 * 60);
    for file in [left.join("old.txt"), right.join("old.txt")] {
        std::fs::OpenOptions::new().write(true).open(file).unwrap().set_modified(long_ago).unwrap();
    }
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(&left, &right);
    let known = app.known_hosts.clone();
    folder_tab(&mut app).ignore_older = IgnoreOlder::Weeks8;
    folder_tab(&mut app).start(known, None);
    wait_for_folders(&mut app, &ctx);
    let found = folder_tab(&mut app);
    let counts = found.result.as_ref().unwrap().counts();
    assert_eq!((counts.different, counts.ignored), (1, 1));
    found.ignore_older = IgnoreOlder::Never;
    found.reapply_ignore();
    assert_eq!(found.result.as_ref().unwrap().counts().different, 2, "the period can be taken away without comparing again");
    found.ignore_older = IgnoreOlder::Days7;
    let session = found.to_session("old").unwrap();
    assert_eq!(session.ignore_older, IgnoreOlder::Days7);
    let back = FolderCompare::from_session(&session, false);
    assert_eq!((back.ignore_older, back.update_live), (IgnoreOlder::Days7, true));
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_comparison_follows_files_as_they_change() {
    let dir = folder("live");
    let (left, right) = (dir.join("left"), dir.join("right"));
    for side in [&left, &right] {
        for n in 0..60 {
            write(&side.join(format!("file{n:02}.txt")), "same");
        }
        write(&side.join("sub/inner.txt"), "same");
    }
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(&left, &right);
    let known = app.known_hosts.clone();
    folder_tab(&mut app).start(known, None);
    wait_for_folders(&mut app, &ctx);
    {
        let found = folder_tab(&mut app);
        assert!(found.update_live, "on by default");
        found.expanded.insert("sub".into());
        found.selected.insert("file05.txt".into());
    }
    let status = |app: &mut Limoniter, path: &str| folder_tab(app).result.as_ref().unwrap().rows.iter().find(|row| row.path == path).map(|row| row.status);
    let wait_until = |app: &mut Limoniter, what: &str, done: &dyn Fn(&mut Limoniter) -> bool| {
        let began = std::time::Instant::now();
        while !done(app) {
            draw(app, &ctx, Vec::new());
            assert!(began.elapsed() < Duration::from_secs(30), "never updated: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // Let the watching start before anything changes.
    draw(&mut app, &ctx, Vec::new());
    std::thread::sleep(Duration::from_millis(600));
    draw(&mut app, &ctx, Vec::new());
    write(&left.join("file10.txt"), "a changed file");
    wait_until(&mut app, "a changed file", &|app| status(app, "file10.txt").is_some_and(|status| status != Status::Same));
    write(&right.join("sub/added.txt"), "new");
    wait_until(&mut app, "an added file", &|app| status(app, "sub/added.txt") == Some(Status::RightOnly));
    assert_eq!(status(&mut app, "sub"), Some(Status::Different), "its folder rolls up");
    std::fs::remove_file(left.join("file10.txt")).unwrap();
    wait_until(&mut app, "a deleted file", &|app| status(app, "file10.txt") == Some(Status::RightOnly));
    std::fs::remove_file(right.join("sub/added.txt")).unwrap();
    wait_until(&mut app, "a deleted file", &|app| status(app, "sub/added.txt").is_none());
    let found = folder_tab(&mut app);
    assert!(found.expanded.contains("sub") && found.selected.contains("file05.txt"), "what's open and chosen is kept");
    assert!(found.live_note().is_some(), "the bar has its note");
    // Switched off, nothing is watched.
    found.update_live = false;
    draw(&mut app, &ctx, Vec::new());
    assert!(folder_tab(&mut app).live_note().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_comparison_reads_a_file_again_when_it_changes_on_disk() {
    let dir = folder("live-files");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    write(&a, "one\ntwo\n");
    write(&b, "one\ntwo\n");
    let (mut app, ctx) = app_with("");
    app.open_file_compare(&a, &b);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(file_tab(&mut app).diff.difference_count(), 0);
    std::thread::sleep(Duration::from_millis(600));
    draw(&mut app, &ctx, Vec::new());
    write(&b, "one\nthree\nfour\n");
    let began = std::time::Instant::now();
    while file_tab(&mut app).diff.difference_count() == 0 {
        draw(&mut app, &ctx, Vec::new());
        assert!(began.elapsed() < Duration::from_secs(20), "never compared again");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(side_lines(&mut app, 1)[1], "three");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_comparison_given_a_theme_keeps_it_with_its_saved_comparison() {
    let dir = folder("theme");
    let (left, right) = (dir.join("left"), dir.join("right"));
    write(&left.join("a.txt"), "1");
    write(&right.join("a.txt"), "2");
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(&left, &right);
    let index = app.active;
    let name = app.themes.documents.iter().map(|theme| theme.name.clone()).find(|name| Some(name.as_str()) != app.themes.document_for(&app.docs[index]).name.as_str().into()).unwrap();
    app.tab_pick(index, file_colours_host::TabPick::Theme(Some(name.clone())));
    assert_eq!(app.docs[index].theme_override.as_deref(), Some(name.as_str()));
    assert_eq!(app.document_theme_of(index).name, name, "drawn in it at once");
    assert_eq!(folder_tab(&mut app).theme.as_deref(), Some(name.as_str()));
    let id = app.docs[index].id;
    app.save_compare_session_as(id, "themed", false).unwrap();
    assert_eq!(app.compare_sessions[0].theme.as_deref(), Some(name.as_str()), "kept with the session");
    app.open_compare_session("themed", false);
    assert_eq!(app.docs[app.active].theme_override.as_deref(), Some(name.as_str()), "and back when it's opened");
    // Back to the usual theme.
    let index = app.active;
    app.tab_pick(index, file_colours_host::TabPick::Theme(None));
    assert!(app.docs[index].theme_override.is_none() && folder_tab(&mut app).theme.is_none());
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

impl Limoniter {
    /// Gives a command as the menus would, for a test.
    fn run_now(&mut self, ctx: &Context, command: Command) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| self.run(command, ui));
        output.textures_delta.clear();
    }
}

/// A folder comparison of two folders each holding the same ten files, compared and watched.
fn watched_pair(tag: &str) -> (Limoniter, Context, PathBuf, PathBuf, PathBuf) {
    let dir = folder(tag);
    let (left, right) = (dir.join("left"), dir.join("right"));
    for side in [&left, &right] {
        for n in 0..10 {
            write(&side.join(format!("file{n}.txt")), "same");
        }
    }
    let (mut app, ctx) = app_with("");
    app.open_folder_compare(&left, &right);
    let known = app.known_hosts.clone();
    folder_tab(&mut app).start(known, None);
    wait_for_folders(&mut app, &ctx);
    draw(&mut app, &ctx, Vec::new());
    std::thread::sleep(Duration::from_millis(600));
    draw(&mut app, &ctx, Vec::new());
    (app, ctx, dir, left, right)
}

fn draw_until_seen(app: &mut Limoniter, ctx: &Context, what: &str, done: impl Fn(&mut FolderCompare) -> bool) {
    let began = std::time::Instant::now();
    loop {
        draw(app, ctx, Vec::new());
        if done(folder_tab(app)) {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "never seen: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_ai_changes_on_both_sides_are_chosen_and_the_copy_moves_the_record_on() {
    use crate::compare_ai::Pick;
    let (mut app, ctx, dir, left, right) = watched_pair("ai-choose");
    // One agent works in the left folder, another (say, in its own worktree) in the right; I save one file myself.
    crate::files_changing::claim(&left, "Claude Code");
    crate::files_changing::claim(&right, "Codex");
    write(&left.join("file1.txt"), "claude was here");
    write(&right.join("file2.txt"), "codex was here");
    write(&right.join("brand-new.txt"), "made by codex");
    std::fs::remove_file(left.join("file3.txt")).unwrap();
    draw_until_seen(&mut app, &ctx, "the agents' changes", |f| f.result.as_ref().is_some_and(|r| r.rows.iter().any(|row| row.path == "brand-new.txt") && f.ai.counts(&r.rows).2 >= 4));
    let found = folder_tab(&mut app);
    let rows = &found.result.as_ref().unwrap().rows;
    let mut all = found.ai.matching(rows, &Pick::AnyAgent);
    all.sort();
    assert_eq!(all, vec!["brand-new.txt", "file1.txt", "file2.txt", "file3.txt"], "changed, created and deleted files, from both sides");
    assert_eq!(found.ai.matching(rows, &Pick::Agent("Codex".into())).len(), 2);
    let (by_agent, any, _) = found.ai.counts(rows);
    assert_eq!((by_agent, any), (vec![("Claude Code".to_string(), 2), ("Codex".to_string(), 2)], 4));
    // The menu's drawing doesn't fall over, and the rows carry their marks.
    draw(&mut app, &ctx, Vec::new());
    let found = folder_tab(&mut app);
    assert_eq!(found.ai.marks().get("file2.txt"), Some(&"Codex"));
    // A copy moves the record on: nothing is left to choose until an agent changes something else.
    found.selected = all.into_iter().collect();
    found.plan_copy(Direction::LeftToRight, &dir.join("backups")).unwrap();
    found.confirm_copy(None);
    assert!(found.ai.last_copy.is_some_and(|(_, way)| way == crate::compare_ai::Way::ToRight));
    let rows = found.result.as_ref().unwrap().rows.clone();
    assert!(found.ai.matching(&rows, &Pick::AnyAgent).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_an_agent_changes_are_chosen_as_they_come_when_that_is_on() {
    let (mut app, ctx, dir, left, _right) = watched_pair("ai-live");
    crate::files_changing::claim(&left, "Claude Code");
    // Off: a change is seen but not chosen.
    write(&left.join("file0.txt"), "one");
    draw_until_seen(&mut app, &ctx, "the first change", |f| f.result.as_ref().is_some_and(|r| r.rows.iter().any(|row| row.path == "file0.txt" && row.status != Status::Same)));
    assert!(folder_tab(&mut app).selected.is_empty(), "off by default");
    folder_tab(&mut app).ai.choose_as_they_come = true;
    write(&left.join("file4.txt"), "two");
    draw_until_seen(&mut app, &ctx, "the second change", |f| f.selected.contains("file4.txt"));
    assert!(!folder_tab(&mut app).selected.contains("file0.txt"), "only what comes in after it's on");
    // My own save isn't an agent's.
    let mine = left.join("file6.txt");
    write(&mine, "mine");
    crate::files_changing::note_own_write(&mine);
    std::thread::sleep(Duration::from_millis(1500));
    draw(&mut app, &ctx, Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_copy_and_choosing_as_they_come_are_kept_with_the_comparison() {
    let (mut app, _ctx, dir, _left, _right) = watched_pair("ai-session");
    let found = folder_tab(&mut app);
    found.ai.choose_as_they_come = true;
    found.ai.copied(crate::compare_ai::Way::ToLeft);
    let when = found.ai.last_copy.unwrap().0;
    let session = found.to_session("ai").unwrap();
    assert_eq!(session.last_copy, Some((crate::compare_ai::to_secs(when), crate::compare_ai::Way::ToLeft)));
    let kept = session.to_json(None);
    let back = FolderCompare::from_session(&crate::compare_session::Session::from_json(&kept, None).unwrap(), false);
    assert_eq!(back.ai.last_copy.map(|(at, way)| (crate::compare_ai::to_secs(at), way)), session.last_copy);
    assert!(back.ai.choose_as_they_come);
    // A comparison saved before this existed opens with nothing remembered.
    let mut old = kept.clone();
    old.as_object_mut().unwrap().remove("last_copy");
    old.as_object_mut().unwrap().remove("choose_ai");
    let older = FolderCompare::from_session(&crate::compare_session::Session::from_json(&old, None).unwrap(), false);
    assert!(older.ai.last_copy.is_none() && !older.ai.choose_as_they_come);
    let _ = std::fs::remove_dir_all(&dir);
}
