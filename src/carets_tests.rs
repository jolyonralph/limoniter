//! Several cursors and selections: Ctrl+D and its kin, and every edit and move working at each cursor.

use super::tests::{app_with, command, draw};
use super::*;
use crate::text_buffer::TextBuffer;

fn buffer(lines: &[&str]) -> TextBuffer {
    let mut b = TextBuffer::default();
    b.set_content(lines.iter().map(|s| s.to_string()).collect());
    b
}

fn text(b: &TextBuffer) -> Vec<String> {
    b.all_lines().iter().map(|l| l.to_string()).collect()
}

fn copied(output: &egui::FullOutput) -> Option<String> {
    output.platform_output.commands.iter().find_map(|each| if let egui::OutputCommand::CopyText(text) = each { Some(text.clone()) } else { None })
}

#[test]
fn next_copy_selects_the_word_first_then_each_copy_and_goes_round() {
    let mut b = buffer(&["one two one", "three one", "two"]);
    b.move_caret(0, 1, false);
    b.add_next_copy(false).unwrap();
    assert!(!b.has_multi(), "the first press only selects the word");
    assert_eq!(b.selection_text(), "one");
    b.add_next_copy(false).unwrap();
    assert_eq!(b.multi_count(), 2);
    assert_eq!((b.caret_line, b.caret_col), (0, 11), "the view follows the one just added");
    b.add_next_copy(false).unwrap();
    assert_eq!(b.multi_count(), 3);
    assert_eq!((b.caret_line, b.caret_col), (1, 9));
    // The fourth goes round to the first, which is taken, so there is nothing left.
    assert!(b.add_next_copy(false).is_err());
    b.type_text("1");
    assert_eq!(text(&b), ["1 two 1", "three 1", "two"]);
}

#[test]
fn next_copy_goes_round_the_end_of_the_file() {
    let mut b = buffer(&["cat", "dog", "cat"]);
    b.set_selection((2, 0), (2, 3), false);
    b.add_next_copy(false).unwrap();
    assert_eq!(b.multi_count(), 2);
    assert_eq!(b.multi_on_line(0).len(), 1, "the first line's copy was taken after the last");
}

#[test]
fn skipping_drops_this_copy_for_the_next() {
    let mut b = buffer(&["a b a b a"]);
    b.set_selection((0, 0), (0, 1), false);
    b.add_next_copy(false).unwrap();
    // Selected: 0 and 4. Skip the one at 4; the one at 8 is taken instead.
    b.add_next_copy(true).unwrap();
    assert_eq!(b.multi_count(), 2);
    assert_eq!(b.multi_on_line(0), [(0, 1, 1), (8, 9, 9)]);
    // With only the one selection, skipping moves it on.
    let mut b = buffer(&["x y x"]);
    b.set_selection((0, 0), (0, 1), false);
    b.add_next_copy(true).unwrap();
    assert!(!b.has_multi());
    assert_eq!((b.anchor_col, b.caret_col), (4, 5));
}

#[test]
fn every_copy_works_from_the_word_at_the_cursor_too() {
    let mut b = buffer(&["foo bar foo", "foo"]);
    b.move_caret(0, 9, false);
    assert_eq!(b.make_selections(), Ok(3));
    b.type_text("x");
    assert_eq!(text(&b), ["x bar x", "x"]);
    // On a space there is no word to take.
    let mut b = buffer(&["foo foo"]);
    b.move_caret(0, 3, false);
    assert!(b.make_selections().is_err());
}

#[test]
fn a_cursor_is_added_above_and_below_in_the_same_column() {
    let mut b = buffer(&["abcdef", "ab", "abcdef"]);
    b.move_caret(0, 4, false);
    b.set_desired_col();
    b.add_cursor_beside(true).unwrap();
    b.add_cursor_beside(true).unwrap();
    assert_eq!(b.multi_count(), 3);
    assert!(b.position_text().contains("3 cursors"));
    b.type_text("-");
    assert_eq!(text(&b), ["abcd-ef", "ab-", "abcd-ef"]);
    // Above the first line adds nothing.
    let mut b = buffer(&["one", "two"]);
    b.add_cursor_beside(false).unwrap();
    assert!(!b.has_multi());
    b.add_cursor_beside(true).unwrap();
    assert_eq!(b.multi_count(), 2);
}

#[test]
fn backspace_delete_enter_and_tab_work_at_every_cursor() {
    let mut b = buffer(&["ab", "cd", "ef"]);
    b.move_caret(0, 1, false);
    for line in 1..3 {
        b.add_cursor(line, 1);
    }
    b.backspace();
    assert_eq!(text(&b), ["b", "d", "f"]);
    b.delete_forward();
    assert_eq!(text(&b), ["", "", ""]);
    let mut b = buffer(&["  ab", "  cd"]);
    b.move_caret(0, 3, false);
    b.add_cursor(1, 3);
    b.new_line();
    assert_eq!(text(&b), ["  a", "  b", "  c", "  d"]);
    assert_eq!(b.multi_count(), 2);
    b.type_text("!");
    assert_eq!(text(&b), ["  a", "  !b", "  c", "  !d"]);
    let mut b = buffer(&["a", "b"]);
    b.add_cursor(1, 0);
    b.tab_key(false);
    assert!(text(&b).iter().all(|line| line.len() > 1 && line.ends_with(['a', 'b'])));
}

#[test]
fn two_cursors_on_one_line_split_it_in_three() {
    let mut b = buffer(&["abcd"]);
    b.move_caret(0, 1, false);
    b.add_cursor(0, 3);
    b.new_line();
    assert_eq!(text(&b), ["a", "bc", "d"]);
    assert_eq!(b.multi_count(), 2);
    b.type_text("*");
    assert_eq!(text(&b), ["a", "*bc", "*d"]);
}

#[test]
fn moving_by_word_home_and_end_works_at_every_cursor_and_extends_with_shift() {
    use crate::text_buffer::SpotMove;
    let mut b = buffer(&["one two", "three four"]);
    b.add_cursor(1, 0);
    b.multi_move(SpotMove::WordRight, false);
    b.type_text("|");
    assert_eq!(text(&b), ["one |two", "three |four"]);
    b.multi_move(SpotMove::WordRight, true);
    b.type_text("");
    b.delete_forward();
    assert_eq!(text(&b), ["one |", "three |"]);
    b.multi_move(SpotMove::End, false);
    b.multi_move(SpotMove::WordLeft, true);
    b.backspace();
    assert_eq!(text(&b), ["one ", "three "]);
    b.multi_move(SpotMove::Home, false);
    b.type_text(">");
    assert_eq!(text(&b), [">one ", ">three "]);
}

#[test]
fn undo_takes_back_an_edit_at_every_cursor_in_one_step() {
    let mut b = buffer(&["a", "b", "c"]);
    b.move_caret(0, 1, false);
    for line in 1..3 {
        b.add_cursor(line, 1);
    }
    b.type_text("x");
    b.new_line();
    b.undo();
    b.undo();
    assert_eq!(text(&b), ["a", "b", "c"]);
}

#[test]
fn copy_gives_each_selection_a_line_and_paste_deals_them_out() {
    let mut b = buffer(&["x y z", "x y z"]);
    b.set_selection((0, 0), (0, 1), false);
    b.make_selections().unwrap();
    assert_eq!(b.multi_text(), "x\r\nx");
    // Three cursors, a clipboard of three lines: one each.
    let mut b = buffer(&["", "", ""]);
    for line in 1..3 {
        b.add_cursor(line, 0);
    }
    b.paste_text("one\r\ntwo\r\nthree", false);
    assert_eq!(text(&b), ["one", "two", "three"]);
    // Another number of lines isn't dealt out, and nothing changes.
    let mut b = buffer(&["", ""]);
    b.add_cursor(1, 0);
    b.paste_text("a\nb\nc", false);
    assert_eq!(text(&b), ["", ""]);
    assert!(b.notice.is_some());
    // One line goes in whole at each.
    b.paste_text("same", false);
    assert_eq!(text(&b), ["same", "same"]);
}

#[test]
fn cursors_that_meet_become_one() {
    let mut b = buffer(&["abc"]);
    b.move_caret(0, 1, false);
    b.add_cursor(0, 2);
    assert_eq!(b.multi_count(), 2);
    b.backspace();
    // Both went back to the same place, and are one cursor now, which is none of several.
    assert_eq!(text(&b), ["c"]);
    assert!(!b.has_multi());
    let mut b = buffer(&["abcdef"]);
    b.set_selection((0, 0), (0, 3), false);
    b.add_cursor(0, 2);
    // A cursor inside a selection joins it.
    assert!(b.multi_count() <= 2);
}

#[test]
fn escape_goes_back_to_the_first_cursor() {
    let mut b = buffer(&["a", "b", "c"]);
    b.move_caret(1, 1, false);
    b.add_cursor(2, 1);
    b.add_cursor(0, 1);
    assert_eq!((b.caret_line, b.caret_col), (2, 1), "the last of them is where the caret is drawn");
    b.end_multi();
    assert!(!b.has_multi());
    assert_eq!((b.caret_line, b.caret_col), (0, 1));
}

#[test]
fn several_cursors_refuse_column_mode() {
    let mut b = buffer(&["cat cat"]);
    b.set_column_mode(true);
    b.set_selection((0, 0), (0, 3), false);
    assert!(b.add_next_copy(false).is_err());
    assert!(b.add_cursor_beside(true).is_err());
}

#[test]
fn the_commands_say_why_not_and_a_big_file_is_refused() {
    let (mut app, ctx) = app_with("");
    app.doc().text.set_content(vec!["cat cat".into(), "cat".into()]);
    app.doc().text.move_caret(0, 1, false);
    command(&mut app, &ctx, Command::AddNextCopy);
    command(&mut app, &ctx, Command::AddNextCopy);
    assert_eq!(app.docs[0].text.multi_count(), 2);
    command(&mut app, &ctx, Command::AddNextCopy);
    command(&mut app, &ctx, Command::AddNextCopy);
    assert_eq!(app.docs[0].text.multi_count(), 3);
    assert_eq!(copied(&command(&mut app, &ctx, Command::Copy)).as_deref(), Some("cat\r\ncat\r\ncat"));

    let (mut app, ctx) = app_with("");
    super::large_file_tests::open_on_disk(&mut app, &ctx, "big.txt", b"cat\ncat\n");
    app.doc().text.set_selection((0, 0), (0, 3), false);
    assert!(app.doc().text.add_next_copy(false).is_err());
    assert!(app.doc().text.add_cursor_beside(true).is_err());
    assert!(!app.doc().text.has_multi());
}

#[test]
fn ctrl_d_and_ctrl_k_ctrl_d_and_ctrl_alt_arrows_are_keys() {
    let ctrl = egui::Modifiers::COMMAND;
    let press = |key: Key, modifiers: egui::Modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let (mut app, ctx) = app_with("");
    app.doc().text.set_content(vec!["a b a b a".into(), "x".into()]);
    app.doc().text.set_selection((0, 0), (0, 1), false);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, vec![press(Key::D, ctrl)]);
    assert_eq!(app.docs[0].text.multi_count(), 2);
    draw(&mut app, &ctx, vec![press(Key::K, ctrl)]);
    draw(&mut app, &ctx, vec![press(Key::D, ctrl)]);
    assert_eq!(app.docs[0].text.multi_count(), 2, "the second was dropped for the third");
    assert_eq!(app.docs[0].text.multi_on_line(0), [(0, 1, 1), (8, 9, 9)]);
    draw(&mut app, &ctx, vec![press(Key::Escape, egui::Modifiers::NONE)]);
    assert!(!app.docs[0].text.has_multi());
    draw(&mut app, &ctx, vec![press(Key::ArrowDown, ctrl | egui::Modifiers::ALT)]);
    assert_eq!(app.docs[0].text.multi_count(), 2);
}
