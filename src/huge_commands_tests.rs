//! The commands that used to refuse a file kept on disk, now working on it: through the whole file in the
//! background, or on the lines selected. A small file is made to stay on disk the same way, so each can be checked
//! quickly; the stretches and the sort's runs are made small in tests, so they are joined up too.

use super::large_file_tests::{open_on_disk, settle};
use super::tests::app_with;
use super::*;

fn lines(app: &Limoniter) -> Vec<String> {
    let text = &app.docs[app.active].text;
    (0..text.line_count()).map(|i| text.line(i).to_string()).collect()
}

fn command_now(app: &mut Limoniter, ctx: &Context, command: Command) {
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.run(command, ui));
    output.textures_delta.clear();
}

/// Runs a command on the file in front, waits for any background work, and says what's left, one line each.
fn run(app: &mut Limoniter, ctx: &Context, command: Command) -> Vec<String> {
    command_now(app, ctx, command);
    settle(app, ctx);
    lines(app)
}

fn strings(text: &[&str]) -> Vec<String> {
    text.iter().map(|s| s.to_string()).collect()
}

fn clean(path: &Path) {
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn whole_line_commands_go_through_a_large_file_in_the_background() {
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-spaces.txt", b"  one  \n\ttwo\t\nthree \t\n");
    command_now(&mut app, &ctx, Command::TrimTrailing);
    assert!(app.docs[app.active].rewriting && app.big_job.is_some(), "it's worked through in the background");
    settle(&mut app, &ctx);
    assert_eq!(lines(&app), strings(&["  one", "\ttwo", "three", ""]));
    assert!(app.docs[app.active].text.is_disk_backed());
    assert_eq!(run(&mut app, &ctx, Command::TrimLeading), strings(&["one", "two", "three", ""]));
    // One Undo takes back each.
    app.doc().text.undo();
    assert_eq!(lines(&app)[0], "  one");
    app.doc().text.undo();
    assert_eq!(lines(&app)[0], "  one  ");
    // Saved, the file is as changed.
    assert!(!run(&mut app, &ctx, Command::TabsToSpaces)[1].contains('\t'));
    assert!(app.save(app.active));
    settle(&mut app, &ctx);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains('\t') && saved.starts_with("  one  \n"), "{saved:?}");
    clean(&path);
}

#[test]
fn a_small_selection_in_a_large_file_is_changed_in_the_editor_not_the_background() {
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-case.txt", b"one two. three\nfour\nfive\n");
    // A selection small enough to hold is changed here, as for any file.
    app.doc().text.select_chars((0, 0), (0, 3));
    command_now(&mut app, &ctx, Command::Upper);
    assert!(app.big_job.is_none());
    assert_eq!(lines(&app)[0], "ONE two. three");
    // Everything selected counts when it's more than the limit: the limit is shrunk by working on the bounds directly.
    let text = &app.docs[app.active].text;
    assert!(text.rows_for_background(false).is_none() && text.rows_for_background(true).is_none());
    app.doc().text.select_all();
    assert!(app.docs[app.active].text.rows_for_background(false).is_none(), "three lines are far fewer than the limit");
    clean(&path);
}

#[test]
fn the_case_changer_carries_sentences_over_from_one_line_to_the_next() {
    let mut change = TextBuffer::case_changer(CaseChange::Sentence);
    assert_eq!(change("hello there. how are"), "Hello there. How are");
    assert_eq!(change("you? fine"), "you? Fine");
    let mut shout = TextBuffer::case_changer(CaseChange::Upper);
    assert_eq!(shout("caf\u{e9}"), "CAF\u{c9}");
}

#[test]
fn a_large_file_is_sorted_through_runs_and_undone() {
    let (mut app, ctx) = app_with("");
    let words: Vec<String> = (0..400).map(|i| format!("w{:03}", (i * 37) % 211)).collect();
    let text = format!("{}\n", words.join("\n"));
    let path = open_on_disk(&mut app, &ctx, "huge-words.txt", text.as_bytes());
    let mut expected = words.clone();
    expected.sort();
    expected.push(String::new());
    assert_eq!(run(&mut app, &ctx, Command::SortAscending), expected);
    assert!(app.docs[app.active].text.is_disk_backed());
    let mut backwards = expected[..400].to_vec();
    backwards.reverse();
    backwards.push(String::new());
    assert_eq!(run(&mut app, &ctx, Command::SortDescending), backwards);
    app.doc().text.undo();
    assert_eq!(lines(&app), expected);
    app.doc().text.undo();
    assert_eq!(lines(&app)[..400], words[..]);
    clean(&path);
}

#[test]
fn a_large_file_is_sorted_by_a_spec_keeping_ties_in_order_and_the_first_of_repeats() {
    use crate::line_tools::{Compare, Part, SortSpec};
    let (mut app, ctx) = app_with("");
    let rows: Vec<String> = (0..300).map(|i| format!("{} row{i}", (i * 7) % 10)).collect();
    let path = open_on_disk(&mut app, &ctx, "huge-rows.txt", rows.join("\n").as_bytes());
    let spec = SortSpec { keys: vec![Part::Field { delimiter: crate::line_tools::Delimiter::Space, number: 1 }], compare: Compare::Number, reversed: true, keep_first: true };
    let by_hand = crate::line_tools::sort(rows.clone(), &spec);
    assert_eq!(by_hand.len(), 10);
    assert!(app.large_rework(true, "Sort lines", || Some(crate::big_jobs::Rework::Sort(spec.clone()))));
    settle(&mut app, &ctx);
    assert_eq!(lines(&app), by_hand, "as sorting in memory does, with the file's last line having no ending");
    clean(&path);
}

#[test]
fn a_large_files_lines_are_tidied() {
    use crate::line_tools::Tidy;
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-tidy.txt", b"b\n\na\nb\nb\n  \na\n");
    assert_eq!(run(&mut app, &ctx, Command::TidyLines(Tidy::NextToEachOther)), strings(&["b", "", "a", "b", "  ", "a", ""]));
    assert_eq!(run(&mut app, &ctx, Command::TidyLines(Tidy::BlankLines)), strings(&["b", "a", "b", "a", ""]));
    assert_eq!(run(&mut app, &ctx, Command::TidyLines(Tidy::Duplicates)), strings(&["b", "a", ""]));
    assert_eq!(run(&mut app, &ctx, Command::TidyLines(Tidy::Reverse)), strings(&["a", "b", ""]));
    // A shuffle needs every line at once, so it says so and changes nothing.
    command_now(&mut app, &ctx, Command::TidyLines(Tidy::Shuffle));
    assert!(app.big_job.is_none() && matches!(&app.dialog, Dialog::Message { body, .. } if body.contains("Shuffling")));
    assert_eq!(lines(&app), strings(&["a", "b", ""]));
    clean(&path);
}

#[test]
fn a_selected_part_of_a_large_file_is_all_that_is_sorted() {
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-part.txt", b"z\nd\nc\nb\na\ny\n");
    app.doc().text.select_chars((1, 0), (5, 0));
    // Small enough to hold, so it's done in the editor, as before.
    command_now(&mut app, &ctx, Command::SortAscending);
    assert!(app.big_job.is_none());
    assert_eq!(lines(&app), strings(&["z", "a", "b", "c", "d", "y", ""]));
    // Larger than the limit, the same lines go through the background job.
    let (top, bottom) = (1, 4);
    let job = crate::big_jobs::rework_lines("Sort lines", app.docs[app.active].text.store().clone(), app.docs[app.active].text.format.clone(), crate::big_jobs::Rework::Reverse, top, bottom, path.with_extension("out"), 1);
    let outcome = loop {
        if let Some(outcome) = job.take() {
            break outcome;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let crate::big_jobs::Outcome::Rewritten { path: written, .. } = outcome else { panic!("it was written") };
    assert_eq!(std::fs::read_to_string(&written).unwrap(), "z\nd\nc\nb\na\ny\n");
    clean(&path);
}

#[test]
fn a_large_file_is_fingerprinted_as_its_text_is_in_memory() {
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-hash.txt", "caf\u{e9}\none\r\ntwo\n".as_bytes());
    let expected = tools::sha256_text(&lines(&app).join("\r\n"));
    command_now(&mut app, &ctx, Command::ComputeHash);
    assert!(app.big_job.is_some());
    settle(&mut app, &ctx);
    assert!(matches!(&app.dialog, Dialog::Message { body, .. } if body.contains(&expected)), "{:?}", matches!(app.dialog, Dialog::None));
    app.dialog = Dialog::None;
    clean(&path);
}

#[test]
fn the_words_of_a_selection_too_long_to_copy_are_counted_in_the_background() {
    let (mut app, ctx) = app_with("");
    let path = open_on_disk(&mut app, &ctx, "huge-count.txt", b"one two\nthree\nfour five six\nseven\n");
    let store = app.docs[app.active].text.store().clone();
    let job = crate::big_jobs::count_range(store, 1, 3, 1, 1);
    let outcome = loop {
        if let Some(outcome) = job.take() {
            break outcome;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let crate::big_jobs::Outcome::Done(said) = outcome else { panic!("it counted") };
    assert!(said.starts_with("Number of Words: 4\nNumber of Unwrapped Lines: 2\n"), "{said}");
    clean(&path);
}

#[test]
fn a_big_job_can_be_stopped_and_shows_its_progress() {
    let (mut app, ctx) = app_with("");
    let text = "x\n".repeat(1_500_000);
    let path = open_on_disk(&mut app, &ctx, "huge-stoppable.txt", text.as_bytes());
    command_now(&mut app, &ctx, Command::TidyLines(crate::line_tools::Tidy::Reverse));
    let job = app.big_job.as_ref().expect("it's running");
    assert!((0.0..=1.0).contains(&job.share()));
    job.cancel();
    settle(&mut app, &ctx);
    // Stopped, the file is as it was and nothing is left half done.
    assert_eq!(app.docs[app.active].text.line_count(), 1_500_001);
    assert!(!app.docs[app.active].is_modified() && !app.docs[app.active].rewriting);
    clean(&path);
}
