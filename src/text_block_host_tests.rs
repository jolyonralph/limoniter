//! Edit as text in the whole window, on made-up "demo" binaries: opening a block as a tab, the rules it keeps to as
//! text is typed and pasted, writing back (only the block's bytes change, one Undo in the binary), and a binary that
//! changed meanwhile. No real demo or ROM is used.

use super::text_block_host::enforce;
use super::*;
use crate::text_block::{Coding, End, Found};
use egui::Pos2;

fn frame(app: &mut Limoniter, ctx: &Context) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1400.0, 800.0))), ..Default::default() };
    ctx.run_ui(input, |ui| app.draw_frame(ui)).textures_delta.clear();
}

/// Some code bytes, then the scroll text and what ends it, then more code.
fn demo(text: &[u8], end: &[u8]) -> (Vec<u8>, usize) {
    let mut file = vec![0x60, 0x00, 0x00, 0x1A, 0x4E, 0x75, 0xFF, 0x80, 0x01, 0x02];
    let start = file.len();
    file.extend_from_slice(text);
    file.extend_from_slice(end);
    file.extend_from_slice(&[0x4E, 0x71, 0x00, 0x00, 0xFF, 0x13, 0x37]);
    (file, start)
}

fn app_with(bytes: &[u8]) -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    app.new_document();
    let doc = app.doc();
    doc.untitled = "demo.bin".into();
    doc.hex.load(bytes.to_vec());
    doc.hex_mode = true;
    app
}

/// Opens the block with the file's own coding (Latin-1), the way the box would, and returns the binary's and the
/// block's tab numbers.
fn open_block(app: &mut Limoniter, start: usize, len: usize) -> (usize, usize) {
    let source = app.active;
    {
        let hex = &mut app.docs[source].hex;
        hex.anchor = start;
        hex.caret = start + len;
    }
    app.block_ask_open();
    let ask = app.block_ask.take().expect("the box opened");
    let found = ask.found.expect("a block was understood");
    app.block_open_tab(source, found, ask.coding);
    (source, app.active)
}

fn text(app: &Limoniter, index: usize) -> String {
    app.docs[index].text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")
}

fn type_in(app: &mut Limoniter, index: usize, typed: &str) {
    app.docs[index].text.type_text(typed);
    enforce(&mut app.docs[index]);
}

#[test]
fn a_zero_terminated_scroll_text_opens_as_a_text_tab_and_writes_back_exactly() {
    let (file, start) = demo(b"WELCOME TO OUR DEMO    ", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 23);
    assert!(app.docs[block].block.is_some() && !app.docs[block].hex_mode);
    assert_eq!(text(&app, block), "WELCOME TO OUR DEMO");
    assert!(app.docs[block].name().contains("demo.bin"));
    // Typing at the end, into the padding's room.
    app.docs[block].text.move_document_end(false);
    enforce(&mut app.docs[block]);
    type_in(&mut app, block, " 199");
    assert_eq!(text(&app, block), "WELCOME TO OUR DEMO 199");
    assert!(app.block_save(block));
    let hex = app.docs[source].hex.bytes();
    let mut want = file.clone();
    want[start..start + 23].copy_from_slice(b"WELCOME TO OUR DEMO 199");
    assert_eq!(hex, want, "only the block's bytes changed, and the end marker stayed");
    assert!(app.docs[source].is_modified(), "marked modified, not saved to disk");
    // One more character than there is room for: refused.
    type_in(&mut app, block, "2");
    assert_eq!(text(&app, block), "WELCOME TO OUR DEMO 199");
}

#[test]
fn typing_past_the_end_is_refused_and_the_counter_says_how_much_is_left() {
    let (file, start) = demo(b"ABCDEFGHIJ", &[0]);
    let mut app = app_with(&file);
    let (_, block) = open_block(&mut app, start, 10);
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 0);
    app.docs[block].text.move_document_end(false);
    enforce(&mut app.docs[block]);
    type_in(&mut app, block, "K");
    assert_eq!(text(&app, block), "ABCDEFGHIJ", "refused");
    assert!(app.docs[block].block.as_ref().unwrap().note().unwrap().contains("no room"));
    // Deleting makes room again.
    app.docs[block].text.backspace();
    enforce(&mut app.docs[block]);
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 1);
    type_in(&mut app, block, "Z");
    assert_eq!(text(&app, block), "ABCDEFGHIZ");
    // A paste too big is refused whole.
    app.docs[block].text.paste_text("ABCDEFGHIJKLMN", false);
    enforce(&mut app.docs[block]);
    assert_eq!(text(&app, block), "ABCDEFGHIZ");
}

#[test]
fn the_counter_wording_is_the_persons_own() {
    assert_eq!(super::text_block_host::counter_text(24), "(24 characters left)");
    assert_eq!(super::text_block_host::counter_text(1), "(1 character left)");
    assert_eq!(super::text_block_host::counter_text(0), "(No characters left)");
    // And the bar is drawn with it.
    let (file, start) = demo(b"A SCROLLER TEXT    ", &[0]);
    let mut app = app_with(&file);
    let (_, block) = open_block(&mut app, start, 19);
    frame(&mut app, &Context::default());
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 4);
}

#[test]
fn shorter_text_is_padded_with_what_the_block_was_padded_with() {
    let (file, start) = demo(b"HELLO THERE\0\0\0\0\0", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 16);
    assert_eq!(text(&app, block), "HELLO THERE");
    app.docs[block].text.select_all();
    type_in(&mut app, block, "HI");
    assert!(app.block_save(block));
    let hex = app.docs[source].hex.bytes();
    assert_eq!(&hex[start..start + 17], b"HI\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", "zeros, then the end marker, which stays");
    assert_eq!(&hex[start + 16..start + 17], &[0]);
    assert_eq!(&hex[start + 17..], &file[start + 17..]);
    // Spaces, when the block was padded with those and the choice is changed to zeros.
    let (file, start) = demo(b"HELLO THERE     ", &[0xFF]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 16);
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.end, End::Byte(0xFF));
    app.docs[block].text.select_all();
    type_in(&mut app, block, "HI");
    app.block_save(block);
    let mut want = b"HI".to_vec();
    want.resize(16, b' ');
    want.push(0xFF);
    assert_eq!(&app.docs[source].hex.bytes()[start..start + 17], &want[..]);
}

#[test]
fn lower_case_in_an_upper_case_block_becomes_upper_case_and_other_characters_are_refused() {
    let (file, start) = demo(b"HELLO WORLD 1992", &[0]);
    let mut app = app_with(&file);
    let (_, block) = open_block(&mut app, start, 16);
    app.docs[block].text.select_all();
    type_in(&mut app, block, "hello \u{263A}world");
    assert_eq!(text(&app, block), "HELLO WORLD");
    assert!(app.docs[block].block.as_ref().unwrap().note().unwrap().contains('\u{263A}'));
    // A paste follows the same rules.
    app.docs[block].text.select_all();
    app.docs[block].text.paste_text("ab \u{20AC}c", false);
    enforce(&mut app.docs[block]);
    assert_eq!(text(&app, block), "AB C");
}

#[test]
fn a_block_without_line_breaks_takes_enter_but_does_not_count_or_write_it() {
    let (file, start) = demo(b"ONE LONG LINE OF TEXT", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 21);
    assert!(!text(&app, block).contains('\n'), "opens as one line, no breaks invented");
    assert!(app.docs[block].block.as_ref().unwrap().wraps());
    app.docs[block].text.select_all();
    type_in(&mut app, block, "ONE LONG\nLINE OF TEXT");
    assert_eq!(text(&app, block), "ONE LONG\nLINE OF TEXT", "Enter laid it out in lines");
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 1, "the break takes no room");
    // The text of 20 characters is padded out to the 21 bytes, written as one run.
    assert!(app.block_save(block));
    assert_eq!(&app.docs[source].hex.bytes()[start..start + 21], b"ONE LONGLINE OF TEXT ");
}

#[test]
fn a_block_with_line_breaks_counts_them_and_writes_them_in_its_own_kind() {
    let (file, start) = demo(b"LINE ONE\r\nLINE TWO", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 18);
    assert_eq!(text(&app, block), "LINE ONE\nLINE TWO");
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 0, "the CR LF takes its two bytes");
    app.docs[block].text.move_document_end(false);
    enforce(&mut app.docs[block]);
    type_in(&mut app, block, "X");
    assert_eq!(text(&app, block), "LINE ONE\nLINE TWO", "refused: no room");
    assert!(app.block_save(block) || !app.docs[block].is_modified());
    assert_eq!(&app.docs[source].hex.bytes()[start..start + 18], b"LINE ONE\r\nLINE TWO");
}

#[test]
fn control_bytes_are_tokens_that_can_be_moved_and_are_written_back_as_their_bytes() {
    let (file, start) = demo(b"\x1FSPEED UP\x02 NOW", &[0xFF]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 14);
    assert_eq!(text(&app, block), "{$1F}SPEED UP{$02} NOW");
    assert_eq!(app.docs[block].block.as_ref().unwrap().block.room(&text(&app, block)), 0);
    // A token moved by cut and paste keeps its byte.
    app.docs[block].text.select_all();
    app.docs[block].text.paste_text("SPEED UP{$02} NOW{$1F}", false);
    enforce(&mut app.docs[block]);
    assert!(app.block_save(block));
    assert_eq!(&app.docs[source].hex.bytes()[start..start + 15], b"SPEED UP\x02 NOW\x1F\xFF");
}

#[test]
fn an_own_font_order_is_offered_first_and_what_the_font_lacks_is_refused() {
    let words = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG AND THEN SOME MORE WORDS FOR THE SCROLLER";
    let bytes: Vec<u8> = words.bytes().map(|b| if b == b' ' { 26 } else { b - b'A' }).collect();
    let (file, start) = demo(&bytes, &[0xFF]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, bytes.len());
    assert!(matches!(app.docs[block].block.as_ref().unwrap().block.rules.coding, Coding::Offset(65, _)));
    assert_eq!(text(&app, block), words);
    app.docs[block].text.select_all();
    type_in(&mut app, block, "THE END 1992");
    assert_eq!(text(&app, block), "THE END ", "digits aren't in this font, and are refused");
    assert!(app.block_save(block));
    let hex = app.docs[source].hex.bytes();
    assert_eq!(hex[start], b'T' - b'A');
    assert_eq!(&hex[start + bytes.len()..start + bytes.len() + 1], &[0xFF]);
}

#[test]
fn the_encoding_can_be_changed_and_the_text_is_read_again() {
    let bytes: Vec<u8> = "HELLO THERE FRIENDS OF THE SCROLLER AND ALL".bytes().map(|b| b - 32).collect();
    let (file, start) = demo(&bytes, &[0xFF]);
    let mut app = app_with(&file);
    let (_, block) = open_block(&mut app, start, bytes.len());
    assert!(text(&app, block).starts_with("HELLO"));
    super::text_block_host::block_recode(&mut app.docs[block], Coding::of_file(charset::known("iso-8859-1"), 0));
    assert!(text(&app, block).contains("{$"), "read as Latin-1 those bytes are controls");
    assert!(!app.docs[block].is_modified(), "only the reading changed, not the bytes");
    super::text_block_host::block_recode(&mut app.docs[block], Coding::Offset(32, None));
    assert!(text(&app, block).starts_with("HELLO THERE"));
}

#[test]
fn write_back_changes_only_the_block_and_is_one_undo_in_the_binary() {
    let (file, start) = demo(b"FIRST TEXT", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 10);
    app.docs[block].text.select_all();
    type_in(&mut app, block, "OTHER TEXT");
    assert!(app.docs[block].is_modified());
    assert!(app.block_save(block));
    assert!(!app.docs[block].is_modified(), "saved in its own tab");
    let hex = app.docs[source].hex.bytes();
    let mut want = file.clone();
    want[start..start + 10].copy_from_slice(b"OTHER TEXT");
    assert_eq!(hex, want);
    app.docs[source].hex.undo();
    assert_eq!(app.docs[source].hex.bytes(), file, "one Undo takes it all back");
    assert!(!app.docs[source].hex.is_modified());
}

#[test]
fn a_binary_that_changed_underneath_is_noticed_and_nothing_is_written() {
    let (file, start) = demo(b"SOME TEXT", &[0]);
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, start, 9);
    app.docs[source].hex.rewrite(&[(start + 2, 1, b"X")], false);
    app.docs[block].text.select_all();
    type_in(&mut app, block, "OTHER TEXT");
    let before = app.docs[source].hex.bytes();
    assert!(!app.block_save(block));
    assert!(matches!(app.dialog, Dialog::Message { .. }), "it says so");
    assert_eq!(app.docs[source].hex.bytes(), before);
    assert!(app.docs[block].is_modified(), "still unsaved");
}

#[test]
fn closing_a_block_tab_with_unsent_changes_counts_as_modified() {
    let (file, start) = demo(b"SOME TEXT", &[0]);
    let mut app = app_with(&file);
    let (_, block) = open_block(&mut app, start, 9);
    assert!(!app.docs[block].is_modified());
    app.docs[block].text.move_document_end(false);
    app.docs[block].text.backspace();
    assert!(app.docs[block].is_modified(), "closing would ask");
}

#[test]
fn select_text_block_finds_the_block_and_says_how_it_ends() {
    let (file, start) = demo(b"A SCROLL TEXT HERE", &[0]);
    let mut app = app_with(&file);
    app.docs[app.active].hex.caret = start + 6;
    app.docs[app.active].hex.anchor = start + 6;
    app.block_select();
    let hex = &app.docs[app.active].hex;
    assert_eq!((hex.anchor, hex.caret), (start, start + 18));
    assert!(app.print_status.contains("zero byte"), "{}", app.print_status);
    // With no selection, Edit as text finds it too.
    app.docs[app.active].hex.anchor = start + 6;
    app.docs[app.active].hex.caret = start + 6;
    app.block_ask_open();
    let found = app.block_ask.as_ref().unwrap().found.unwrap();
    assert_eq!(found, Found { start, len: 18, end: End::Byte(0) });
}

#[test]
fn a_boot_block_whose_checksum_the_write_broke_is_offered_its_fix() {
    // A made-up disk with a boot block holding a text, checksummed as Kickstart wants.
    let mut file = vec![0u8; 2048];
    file[..4].copy_from_slice(b"DOS\0");
    file[100..124].copy_from_slice(b"PLEASE INSERT A DISK    ");
    let sum = crate::amiga_bootdisk::checksum(&file);
    file[4..8].copy_from_slice(&sum.to_be_bytes());
    let mut app = app_with(&file);
    let (source, block) = open_block(&mut app, 100, 23);
    app.docs[block].text.select_all();
    type_in(&mut app, block, "PLEASE INSERT DISK TWO");
    assert!(app.block_save(block));
    let fix = app.docs[block].block.as_ref().unwrap().fix.clone();
    assert!(fix.is_some(), "the boot block's checksum no longer matches");
    app.block_fix_checksum(block);
    let bytes = app.docs[source].hex.bytes();
    assert_eq!(u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]), crate::amiga_bootdisk::checksum(&bytes));
}

#[test]
fn the_menus_offer_it_in_hex_view_only() {
    let (file, start) = demo(b"SOME TEXT", &[0]);
    let mut app = app_with(&file);
    assert!(app.can(Command::EditAsText) && app.can(Command::SelectTextBlock));
    let (_, block) = open_block(&mut app, start, 9);
    assert!(!app.can(Command::EditAsText), "not offered in the block's own tab");
    let _ = block;
}
