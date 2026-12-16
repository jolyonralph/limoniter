use super::*;
use crate::assemblers::Cpu;

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-notes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn note(id: u32, kind: Kind, from: Option<u64>, text: &str) -> Note {
    Note { id, kind, from, to: None, line: None, settled: None, text: text.into(), by: "Claude Code 1".into(), date: "2026-12-16 10:00".into() }
}

#[test]
fn addresses_are_read_as_people_write_them() {
    assert_eq!(parse_number("$C000"), Some(0xC000));
    assert_eq!(parse_number("0xc000"), Some(0xC000));
    assert_eq!(parse_number("C000h"), Some(0xC000));
    assert_eq!(parse_number("49152"), Some(49152));
    assert_eq!(parse_number("zz"), None);
    assert_eq!(parse_range("$C000-$C0FF"), Some((0xC000, Some(0xC0FF))));
    assert_eq!(parse_range("$C0FF..$C000"), Some((0xC000, Some(0xC0FF))), "the wrong way round is put right");
    assert_eq!(parse_range("$1234"), Some((0x1234, None)));
    assert_eq!(parse_range("-5"), None);
}

#[test]
fn the_notes_file_reads_back_what_was_written() {
    let file = NoteFile {
        program: "games/elite.prg".into(),
        notes: vec![
            note(1, Kind::Finding, Some(0xC000), "The loop at $C000 copies the sprite data.\nIt runs once a frame."),
            Note { to: Some(0xC0FF), ..note(2, Kind::Guess, Some(0xC010), "Probably the music player.") },
            Note { settled: Some("confirmed: it is the music player".into()), ..note(3, Kind::Unknown, None, "What does the table at the end hold?") },
            Note { line: Some(12), ..note(4, Kind::Unknown, None, "Why this delay?") },
        ],
    };
    let text = render(&file);
    assert!(text.contains("## 1. finding at $C000") && text.contains("## 2. guess at $C010-$C0FF") && text.contains("Status: settled: confirmed"), "{text}");
    assert!(text.contains("## 4. unknown at line 12"));
    assert_eq!(parse(&text), file);
    // A file edited by hand with a stray paragraph before the first note and an unreadable heading still gives the rest.
    let rough = format!("Some intro the person wrote.\n\n## 9. nonsense\n\n{}", text.split_once("## 1.").map(|(_, rest)| format!("## 1.{rest}")).unwrap());
    assert_eq!(parse(&rough).notes.len(), 4);
}

#[test]
fn a_program_has_one_file_named_from_its_path() {
    assert_eq!(file_name("games/elite.prg"), "games--elite.prg.md");
    assert_eq!(file_name("..\\x y.bin"), "x_y.bin.md", "leading dots and dashes are dropped");
    assert_ne!(file_name("a/b.prg"), file_name("a-b.prg"));
    assert_eq!(program_key(Path::new("/proj"), "/proj/games/elite.prg"), "games/elite.prg");
    assert_eq!(program_key(Path::new("/proj"), "./games\\elite.prg"), "games/elite.prg");
}

#[test]
fn an_agent_records_lists_changes_and_settles_notes_in_the_project() {
    let dir = root("tools");
    let call = |tool: &str, args: Value| call_in(&dir, "Claude Code 1", tool, &args);
    let said = call("record_note", json!({"file": "games/elite.prg", "kind": "finding", "address": "$C000", "text": "Copies sprites."})).unwrap();
    assert!(said.contains("finding 1") && said.contains("$C000") && said.contains(".limoniter/notes/games--elite.prg.md"), "{said}");
    call("record_note", json!({"file": "games/elite.prg", "kind": "guess", "address": "$D010-$D020", "text": "Music?"})).unwrap();
    call("record_note", json!({"file": "games/elite.prg", "kind": "unknown", "line": 7, "text": "Why?"})).unwrap();
    call("record_note", json!({"file": "other.bin", "kind": "finding", "address": 4096, "text": "Header."})).unwrap();
    assert!(dir.join(".limoniter/notes/games--elite.prg.md").is_file() && dir.join(".limoniter/notes/other.bin.md").is_file(), "one readable file for each program");
    let list = |args: Value| -> Vec<Value> { serde_json::from_str::<Value>(&call("list_notes", args).unwrap()).unwrap()["notes"].as_array().unwrap().clone() };
    assert_eq!(list(json!({})).len(), 4);
    assert_eq!(list(json!({"file": "games/elite.prg"})).len(), 3);
    assert_eq!(list(json!({"kind": "guess"})).len(), 1);
    let ranged = list(json!({"from": "$C000", "to": "$C0FF"}));
    assert_eq!(ranged.len(), 1);
    assert_eq!(ranged[0]["place"], "$C000");
    assert_eq!(list(json!({"from": "$D000", "to": "$D015"})).len(), 1, "a range overlapping a note's range");
    assert_eq!(list(json!({"from": "$E000"})).len(), 0);
    // Changing a guess that was found true.
    call("change_note", json!({"file": "games/elite.prg", "id": 2, "kind": "finding", "text": "It is the music player."})).unwrap();
    assert_eq!(list(json!({"kind": "finding", "file": "games/elite.prg"})).len(), 2);
    call("settle_note", json!({"file": "games/elite.prg", "id": 3, "outcome": "Just padding."})).unwrap();
    assert_eq!(list(json!({"status": "settled"})).len(), 1);
    assert_eq!(list(json!({"status": "open"})).len(), 3);
    // What went wrong is said.
    assert!(call("record_note", json!({"file": "x", "kind": "hunch", "text": "t"})).is_err());
    assert!(call("record_note", json!({"file": "x", "kind": "guess", "address": "nowhere", "text": "t"})).unwrap_err().contains("isn't an address"));
    assert!(call("settle_note", json!({"file": "games/elite.prg", "id": 99, "outcome": "x"})).unwrap_err().contains("no note 99"));
    assert!(call("settle_note", json!({"file": "games/elite.prg", "id": 1})).is_err());
    // Another session reading the file itself finds the same notes.
    let back = load(&dir, "games/elite.prg");
    assert_eq!(back.notes.len(), 3);
    assert_eq!(back.notes[2].line, Some(7));
    assert_eq!(back.notes[0].by, "Claude Code 1");
    assert_eq!(all(&dir).iter().map(|f| f.program.as_str()).collect::<Vec<_>>(), ["games/elite.prg", "other.bin"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_tools_are_offered_and_found() {
    let names: Vec<String> = tools().as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["record_note", "list_notes", "change_note", "settle_note"]);
    assert!(names.iter().all(|n| is_tool(n)) && !is_tool("remember"));
    assert!(crate::agent_team::is_team_tool("record_note"));
    set_session_folder("Notes Test 1", &root("session"));
    let (said, failed) = call(Some("Notes Test 1"), "record_note", &json!({"file": "p.bin", "kind": "unknown", "text": "What is this?"}));
    assert!(!failed, "{said}");
    let (_, failed) = crate::agent_team::call(Some("Notes Test 1"), "list_notes", &json!({}));
    assert!(!failed, "reached through the server's usual way");
}

const LISTING: &str = "        org $C000\nStart:  ld a,0\n        ld b,5\nLoop:   djnz Loop\n        ret\n";

#[test]
fn a_listing_is_assembled_again_to_find_the_address_of_each_line() {
    let at = listing_addresses(Cpu::Z80, LISTING);
    assert_eq!(at.len(), 5);
    assert_eq!(at[0], None, "ORG places nothing");
    assert_eq!(at[1], Some(0xC000));
    assert_eq!(at[2], Some(0xC002));
    assert!(at[3] > at[2] && at[4] > at[3]);
    // A note on an address in the middle of an instruction goes on the instruction.
    assert_eq!(line_for(&note(1, Kind::Finding, Some(0xC003), "x"), &at), Some(2));
    assert_eq!(line_for(&note(1, Kind::Finding, Some(0xC000), "x"), &at), Some(1));
    assert_eq!(line_for(&note(1, Kind::Finding, Some(0xB000), "x"), &at), None, "before the listing starts");
    assert_eq!(line_for(&Note { line: Some(4), ..note(1, Kind::Guess, None, "x") }, &at), Some(3));
    assert_eq!(line_for(&note(1, Kind::Guess, None, "whole program"), &at), None);
}

#[test]
fn notes_become_marks_on_lines_with_the_words_for_hover() {
    let at = listing_addresses(Cpu::Z80, LISTING);
    let file = NoteFile { program: "p".into(), notes: vec![note(1, Kind::Finding, Some(0xC000), "Starts here."), Note { settled: Some("wrong".into()), ..note(2, Kind::Guess, Some(0xC000), "A guess.") }, note(3, Kind::Unknown, Some(0xC002), "Why five?")] };
    let marks = marks(&file, &at);
    assert_eq!(marks.keys().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(marks[&1].len(), 2, "two notes on one line");
    assert!(marks[&1][0].words.contains("Starts here.") && marks[&1][0].words.contains("$C000"));
    assert!(marks[&1][1].settled && marks[&1][1].words.contains("settled: wrong"));
}

#[test]
fn a_6502_listing_gets_its_addresses_too() {
    let at = listing_addresses(Cpu::M6502, "        * = $0801\nstart:  lda #$00\n        sta $d020\n        rts\n");
    assert_eq!((at[1], at[2], at[3]), (Some(0x0801), Some(0x0803), Some(0x0806)));
}
