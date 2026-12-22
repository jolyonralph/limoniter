//! The text-block logic on made-up "demo" data: scroll texts with their own end markers, font orders and rules.

use super::*;

fn latin() -> Coding {
    Coding::of_file(charset::known("iso-8859-1"), 0)
}

/// A made-up demo: some code bytes, a scroll text, then more code.
fn demo(text: &[u8], end: &[u8]) -> (Vec<u8>, Found) {
    let mut file = vec![0x4E, 0x75, 0x00, 0x01, 0xFF, 0x80, 0x00, 0x00];
    let start = file.len();
    file.extend_from_slice(text);
    file.extend_from_slice(end);
    file.extend_from_slice(&[0x00, 0xFF, 0x13, 0x00, 0x07]);
    (file, Found { start, len: text.len(), end: End::None })
}

#[test]
fn a_zero_terminated_scroll_text_is_found_from_a_byte_inside_it() {
    let (file, expected) = demo(b"HELLO AMIGA WORLD", &[0]);
    let found = find_block(&file, expected.start + 5, &latin()).expect("found");
    assert_eq!(found, Found { end: End::Byte(0), ..expected });
    assert!(found.end.describe().contains("zero"));
}

#[test]
fn an_ff_end_and_a_high_bit_end_are_found_too() {
    let (file, expected) = demo(b"SCROLL TEXT HERE", &[0xFF]);
    assert_eq!(find_block(&file, expected.start + 2, &latin()).unwrap().end, End::Byte(0xFF));
    let mut text = b"LAST CHAR MARKED".to_vec();
    *text.last_mut().unwrap() |= 0x80;
    let (file, expected) = demo(&text, &[0x01]);
    let found = find_block(&file, expected.start + 3, &latin()).unwrap();
    assert_eq!((found.start, found.len, found.end), (expected.start, text.len(), End::HighBit));
}

#[test]
fn the_end_is_found_from_what_is_selected_too() {
    let (file, found) = demo(b"HELLO THERE", &[0]);
    // A selection with the zero inside it, and one without.
    assert_eq!(shape(&file, found.start, found.len + 1, &latin()), Some(Found { len: found.len, end: End::Byte(0), ..found }));
    assert_eq!(shape(&file, found.start, found.len, &latin()), Some(Found { end: End::Byte(0), ..found }));
}

#[test]
fn text_opens_and_goes_back_the_same_with_padding_kept() {
    let (file, found) = demo(b"HELLO       ", &[0]);
    let found = Found { end: End::Byte(0), ..found };
    let (block, text) = Block::open(&file, found, latin()).unwrap();
    assert_eq!(text, "HELLO");
    assert_eq!(block.pad, Pad::Spaces);
    assert_eq!(block.room(&text), 7);
    assert_eq!(block.to_bytes(&text).unwrap(), b"HELLO       ");
    let (file, found) = demo(b"HELLO\0\0\0\0\0\0\0", &[0]);
    let (block, text) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert_eq!((block.pad, text.as_str()), (Pad::Zeros, "HELLO"));
    assert_eq!(block.to_bytes("HI").unwrap(), b"HI\0\0\0\0\0\0\0\0\0\0");
}

#[test]
fn the_length_never_changes_and_too_long_is_refused() {
    let (file, found) = demo(b"ABCDEF", &[0]);
    let (block, _) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert_eq!(block.to_bytes("ABCDEFG"), Err(Refusal::TooLong(1)));
    assert_eq!(block.to_bytes("ABC").unwrap().len(), 6);
    assert_eq!(block.room("ABC"), 3);
}

#[test]
fn upper_case_only_blocks_make_lower_case_upper_and_refuse_what_cannot_be_written() {
    let (file, found) = demo(b"HELLO WORLD 1992", &[0]);
    let (block, _) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert_eq!(block.rules.case, Case::Upper);
    let (tidy, _, refused) = block.rules.tidy("hello \u{263A} w", 0);
    assert_eq!(tidy, "HELLO  W");
    assert_eq!(refused, vec!['\u{263A}']);
}

#[test]
fn a_block_without_line_breaks_ignores_them_and_does_not_count_them() {
    let (file, found) = demo(b"NO BREAKS HERE", &[0]);
    let (block, text) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert!(block.rules.wraps());
    assert!(!text.contains('\n'));
    assert_eq!(block.rules.used("NO BREAKS\n HERE"), 14, "the break takes no room");
    assert_eq!(block.to_bytes("NO\nBREAKS\n HERE").unwrap(), b"NOBREAKS HERE ".to_vec());
}

#[test]
fn a_block_with_line_breaks_counts_and_writes_them_in_its_own_kind() {
    let (file, found) = demo(b"ONE\r\nTWO\r\nTHREE", &[0]);
    let (block, text) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert_eq!(text, "ONE\nTWO\nTHREE");
    assert!(!block.rules.wraps());
    assert_eq!(block.rules.used(&text), found.len);
    assert_eq!(block.to_bytes(&text).unwrap(), b"ONE\r\nTWO\r\nTHREE");
    let (file, found) = demo(b"ONE\nTWO\nTHREE", &[0]);
    let (block, text) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert_eq!(block.to_bytes(&text).unwrap(), b"ONE\nTWO\nTHREE");
}

#[test]
fn control_bytes_show_as_tokens_and_are_written_back_as_their_bytes() {
    let (file, found) = demo(b"SPEED \x1F UP {$ TEXT\x02", &[0]);
    let (block, text) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert!(text.contains("{$1F}") && text.ends_with("{$02}"), "{text}");
    assert!(text.contains("{$7B}$"), "a real brace and dollar can't be mistaken for a token");
    assert_eq!(block.to_bytes(&text).unwrap(), file[found.start..found.start + found.len].to_vec());
    assert_eq!(block.rules.used("A{$1F}B"), 3, "a token is one byte");
}

#[test]
fn an_own_font_order_is_guessed_and_offered_first() {
    // A = 0: the letters, then the space as byte 26 (which would read as a bracket in ASCII).
    let text = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG AND THEN WRITES A LONG SCROLL TEXT FOR YOU ALL";
    let bytes: Vec<u8> = text.bytes().map(|b| if b == b' ' { 26 } else { b - b'A' }).collect();
    // The font has the space after Z; ASCII's A = 65 would read the space as '['.
    let shapes = suggestions(&bytes, latin());
    assert!(matches!(shapes[0], Coding::Offset(65, _)), "{:?}", shapes);
    assert!(shapes.contains(&latin()));
    // Space = 0, ASCII minus 32, is plain ASCII shifted.
    let bytes: Vec<u8> = "HELLO THERE AND WELCOME TO THIS SCROLLER WITH ITS OWN FONT ORDER".bytes().map(|b| b - 32).collect();
    assert!(matches!(suggestions(&bytes, latin())[0], Coding::Offset(32, None)));
    // Ordinary text isn't second-guessed.
    assert_eq!(suggestions(b"JUST ORDINARY TEXT IN LATIN ONE, WITH NOTHING ODD", latin())[0], latin());
}

#[test]
fn an_own_font_only_writes_the_glyphs_it_has() {
    let bytes: Vec<u8> = "HELLO WORLD".bytes().map(|b| if b == b' ' { 26 } else { b - b'A' }).collect();
    let rules = Rules::learn(Coding::Offset(65, Some(26)), &bytes);
    // Only the span of bytes the block uses can be written: nothing past what the font evidently has.
    assert_eq!(rules.writable('H'), Some('H'));
    assert_eq!(rules.writable('a'), Some('A'), "its letters are all capitals");
    assert_eq!(rules.writable('1'), None);
    assert_eq!(rules.decode(&bytes), "HELLO WORLD");
    assert_eq!(rules.encode("HELLO WORLD").0, bytes);
    assert_eq!(rules.writable('Z'), Some('Z'), "the letters up to Z are all there");
}

#[test]
fn changing_the_encoding_reads_the_same_bytes_another_way() {
    let bytes: Vec<u8> = "HELLO THERE FRIENDS".bytes().map(|b| b - 32).collect();
    let mut file = vec![1, 2, 3];
    file.extend_from_slice(&bytes);
    file.push(0);
    let found = Found { start: 3, len: bytes.len(), end: End::Byte(0) };
    let (mut block, text) = Block::open(&file, found, Coding::Offset(32, None)).unwrap();
    assert_eq!(text, "HELLO THERE FRIENDS");
    let shown = block.recode(&text, latin()).unwrap();
    assert!(shown.contains("{$"), "bytes under 32 are tokens in ASCII: {shown}");
    let back = block.recode(&shown, Coding::Offset(32, None)).unwrap();
    assert_eq!(back, text);
    assert!(block.unchanged_in(&file), "reading it another way changes nothing in the file");
}

#[test]
fn a_changed_file_is_noticed() {
    let (mut file, found) = demo(b"SOME TEXT HERE", &[0]);
    let (block, _) = Block::open(&file, Found { end: End::Byte(0), ..found }, latin()).unwrap();
    assert!(block.unchanged_in(&file));
    file[found.start + 2] = b'X';
    assert!(!block.unchanged_in(&file));
    assert!(!block.unchanged_in(&file[..found.start + 3]), "or cut short");
}

#[test]
fn petscii_and_atascii_read_through_their_own_tables() {
    let petscii = Coding::of_file(charset::known("petscii-c64"), 0);
    let found = Found { start: 0, len: 5, end: End::None };
    let (block, text) = Block::open(&[0x48, 0x45, 0x4C, 0x4C, 0x4F], found, petscii).unwrap();
    assert_eq!(text, "HELLO");
    assert_eq!(block.to_bytes("HELLO").unwrap(), [0x48, 0x45, 0x4C, 0x4C, 0x4F]);
    // ATASCII ends its lines with $9B.
    let atascii = Coding::of_file(charset::known("atascii"), 0);
    let found = Found { start: 0, len: 7, end: End::None };
    let (block, text) = Block::open(&[b'A', b'B', 0x9B, b'C', b'D', 0x9B, b'E'], found, atascii).unwrap();
    assert_eq!(text, "AB\nCD\nE");
    assert_eq!(block.to_bytes(&text).unwrap(), [b'A', b'B', 0x9B, b'C', b'D', 0x9B, b'E']);
}

#[test]
fn a_high_bit_end_is_kept_on_writing() {
    let mut text = b"LAST ONE MARKED   ".to_vec();
    *text.last_mut().unwrap() |= 0x80;
    let (file, found) = demo(&text, &[]);
    let (block, shown) = Block::open(&file, Found { end: End::HighBit, ..found }, latin()).unwrap();
    assert_eq!(shown, "LAST ONE MARKED");
    let written = block.to_bytes(&shown).unwrap();
    assert_eq!(written.len(), text.len());
    assert_eq!(written, text.iter().map(|b| if *b == 0xA0 { 0xA0 } else { *b }).collect::<Vec<u8>>());
}
