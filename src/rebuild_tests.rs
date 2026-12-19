use super::*;
use serde_json::json;

fn root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-rebuild-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A small program that paints the pixels with a pattern, colours the border and waits.
fn program(pattern: &str) -> String {
    format!("        ORG 32768\nstart:  ld hl,$4000\n        ld de,$4001\n        ld bc,$17FF\n        ld (hl),{pattern}\n        ldir\n        ld a,2\n        out ($FE),a\nforever: jr forever\n        DB 1,2,3,4\n")
}

fn tape_of(text: &str) -> Vec<u8> {
    let assembly = assemble(Path::new("p.asm"), text);
    assert!(assembly.ok(), "{:?}", assembly.problems);
    crate::asm::output::spectrum_tape(&assembly, "paint").unwrap()
}

/// A project made from the tape of `program("$AA")`, in a folder of its own.
fn made(tag: &str) -> (PathBuf, PathBuf) {
    let dir = root(tag);
    let tap = dir.join("paint.tap");
    std::fs::write(&tap, tape_of(&program("$AA"))).unwrap();
    let project = dir.join("project");
    make(&project, &tap, Machine::Spectrum, "Claude Code").unwrap();
    (dir, project)
}

#[test]
fn a_made_project_has_the_original_the_disassembly_and_the_notes_on_rounds() {
    let (_dir, project) = made("files");
    let settings = Settings::read(&project).unwrap();
    assert_eq!((settings.program.as_str(), settings.machine, settings.agent.as_str()), ("paint.tap", Machine::Spectrum, "Claude Code"));
    let kept = std::fs::read(project.join("original/paint.tap")).unwrap();
    assert_eq!(settings.sha1, sha1_hex(&kept));
    assert_eq!(settings.sha1.len(), 40);
    let source = std::fs::read_to_string(project.join(SOURCE)).unwrap();
    assert!(source.contains("ORG $8000") || source.to_ascii_lowercase().contains("org"), "{source}");
    let md = std::fs::read_to_string(project.join(LOG_FILE)).unwrap();
    for word in ["Study", "Build", "Check", "check_rebuild", "compare_screens", "| Round |"] {
        assert!(md.contains(word), "{word}");
    }
    assert!(is_project(&project));
}

#[test]
fn the_disassembly_builds_the_same_program_and_f9_makes_a_tape_of_it() {
    let (_dir, project) = made("same");
    let original = Original::read("paint.tap", &std::fs::read(project.join("original/paint.tap")).unwrap()).unwrap();
    assert_eq!(original.segments.len(), 1);
    assert_eq!(original.segments[0].address, 0x8000);
    assert_eq!(original.starts, vec![0x8000]);
    // What F9 makes of the source has the original's code in its block of bytes.
    let source = std::fs::read_to_string(project.join(SOURCE)).unwrap();
    let assembly = assemble(&project.join(SOURCE), &source);
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let f9 = crate::asm::output::spectrum_tape(&assembly, "paint").unwrap();
    let again = Original::read("paint.tap", &f9).unwrap();
    assert_eq!(again.segments[0].bytes, original.segments[0].bytes);
    let report = check_bytes(&project, &project).unwrap();
    assert!(report.same(), "{}", report.text());
    assert!(report.text().starts_with("The same, every byte"));
}

#[test]
fn a_changed_byte_is_found_with_the_line_that_made_it() {
    let (_dir, project) = made("changed");
    let file = project.join(SOURCE);
    let source = std::fs::read_to_string(&file).unwrap();
    // The border colour 2 becomes 3: one byte of the original is different.
    let changed = source.replacen("ld a,$02", "ld a,$03", 1);
    assert_ne!(changed, source, "{source}");
    std::fs::write(&file, &changed).unwrap();
    let report = check_bytes(&project, &project).unwrap();
    assert!(!report.same());
    assert_eq!(report.total - report.matching, 1);
    let d = &report.first[0];
    assert_eq!((d.original, d.rebuilt), (2, Some(3)));
    assert!(d.line.contains("line") && d.line.to_ascii_lowercase().contains("ld a,$03"), "{}", d.line);
    let text = report.text();
    assert!(text.contains(&format!("${:04X}: original $02, rebuilt $03", d.address)), "{text}");
}

#[test]
fn source_that_doesnt_assemble_is_reported_with_its_problems() {
    let (_dir, project) = made("broken");
    std::fs::write(project.join(SOURCE), "        ORG 32768\n        ld a,\n").unwrap();
    let report = check_bytes(&project, &project).unwrap();
    assert!(!report.problems.is_empty());
    assert!(report.text().contains("line 2"), "{}", report.text());
}

#[test]
fn a_changed_original_is_refused_by_both_checks() {
    let (_dir, project) = made("refused");
    let mut bytes = std::fs::read(project.join("original/paint.tap")).unwrap();
    let last = bytes.len() - 3;
    bytes[last] ^= 0xFF;
    std::fs::write(project.join("original/paint.tap"), bytes).unwrap();
    let said = check_bytes(&project, &project).unwrap_err();
    assert!(said.contains("original has been changed"), "{said}");
    assert!(compare_screens(&project, &project, 10, &[], 1).unwrap_err().contains("original has been changed"));
    // Through the tool, and nothing is logged as a round.
    let tool = call_in(&project, &project, "check_rebuild", &json!({}));
    assert!(tool.unwrap_err().contains("original has been changed"));
    assert!(rounds(&project).is_empty());
}

#[test]
fn the_original_in_the_agents_copy_isnt_the_one_trusted() {
    // The project's own original is checked; a copy the agent works in may hold whatever it likes in original/.
    let (dir, project) = made("copy");
    let work = dir.join("copy");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::copy(project.join(SOURCE), work.join(SOURCE)).unwrap();
    let report = check_bytes(&project, &work).unwrap();
    assert!(report.same(), "{}", report.text());
}

#[test]
fn screens_of_the_same_program_match_and_those_of_different_ones_dont() {
    let (_dir, project) = made("screens");
    let same = compare_screens(&project, &project, 150, &[], 1).unwrap();
    assert_eq!((same.matching, same.total), (320 * 240, 320 * 240), "{}", same.text());
    assert!(same.text().starts_with("The same picture"));
    assert_eq!(same.pictures.len(), 3);
    for picture in &same.pictures {
        assert!(project.join(picture).is_file(), "{picture}");
    }
    // A different pattern in the source (and the checks see that too), run on the real machine.
    let file = project.join(SOURCE);
    let source = std::fs::read_to_string(&file).unwrap();
    let changed = source.replacen("$AA", "$55", 1);
    std::fs::write(&file, &changed).unwrap();
    assert_ne!(changed, source);
    let different = compare_screens(&project, &project, 150, &[], 2).unwrap();
    assert!(different.matching < different.total, "{}", different.text());
    assert!(different.percent() > 1.0 && different.percent() < 99.0, "{}", different.text());
    let picture = std::fs::read(project.join(&different.pictures[2])).unwrap();
    assert_eq!(&picture[1..4], b"PNG");
}

#[test]
fn keys_pressed_are_the_same_in_both_runs() {
    let keys = keys_from(&json!({"keys": [{"frame": 10, "key": "Enter"}, {"frame": 20, "key": "a", "frames": 3}]})).unwrap();
    assert_eq!(keys, vec![KeyPress { frame: 10, key: '\n', hold: 4 }, KeyPress { frame: 20, key: 'a', hold: 3 }]);
    assert!(keys_from(&json!({"keys": [{"frame": 1, "key": "banana"}]})).is_err());
    assert!(keys_from(&json!({"keys": 5})).is_err());
    let (_dir, project) = made("keys");
    let report = compare_screens(&project, &project, 60, &keys, 1).unwrap();
    assert_eq!(report.matching, report.total);
}

#[test]
fn every_call_is_a_round_in_the_log_and_in_rebuild_md() {
    let (_dir, project) = made("rounds");
    let first = call_in(&project, &project, "check_rebuild", &json!({})).unwrap();
    assert!(first.starts_with("Round 1. The same, every byte"), "{first}");
    let second = call_in(&project, &project, "compare_screens", &json!({"frames": 50})).unwrap();
    assert!(second.starts_with("Round 2. The same picture"), "{second}");
    let all = rounds(&project);
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].check.as_str(), all[0].bytes.map(|b| b.0 == b.1)), ("check_rebuild", Some(true)));
    assert_eq!((all[1].check.as_str(), all[1].screens.map(|s| s.0 == s.1), all[1].pictures.len()), ("compare_screens", Some(true), 3));
    let md = std::fs::read_to_string(project.join(LOG_FILE)).unwrap();
    let rows: Vec<&str> = md.lines().filter(|l| l.starts_with("| 1 |") || l.starts_with("| 2 |")).collect();
    assert_eq!(rows.len(), 2, "{md}");
    assert!(rows[0].contains("check_rebuild") && rows[1].contains("compare_screens"));
    assert!(call_in(&project, &project, "nope", &json!({})).is_err());
}

#[test]
fn the_tools_are_listed_and_named() {
    let listed = tools();
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["check_rebuild", "compare_screens"]);
    assert!(names.iter().all(|n| is_tool(n)));
    assert!(!is_tool("record_note"));
    // Through the server's entry, for a session whose folders are known.
    let (dir, project) = made("bound");
    let work = dir.join("agentcopy");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::copy(project.join(SOURCE), work.join(SOURCE)).unwrap();
    crate::agent_notes::set_session_folder("Rebuild Test 1", &work);
    bind("Rebuild Test 1", &project);
    let (text, failed) = call(Some("Rebuild Test 1"), "check_rebuild", &json!({}));
    assert!(!failed && text.contains("every byte"), "{text}");
    assert_eq!(rounds(&work).len(), 1, "the round is logged in the agent's own copy");
    assert!(rounds(&project).is_empty());
}

#[test]
fn a_snapshot_is_taken_apart_and_put_back() {
    let mut sna = vec![0u8; 27];
    let mut ram = vec![0u8; 49152];
    // The code at $8000, and the stack at $FF00 holding the address to carry on from.
    let code = [0x3E, 0x02, 0xD3, 0xFE, 0x18, 0xFE];
    ram[0x4000..0x4000 + code.len()].copy_from_slice(&code);
    ram[0xBF00..0xBF02].copy_from_slice(&0x8000u16.to_le_bytes());
    sna[23..25].copy_from_slice(&0xFF00u16.to_le_bytes());
    sna.extend(&ram);
    let original = Original::read("x.sna", &sna).unwrap();
    assert_eq!((original.kind, original.starts.clone()), (Kind::Sna, vec![0x8000]));
    assert!(Original::read("x.sna", &sna[..100]).is_err());
    assert!(Original::read("x.z80", &sna).unwrap_err().contains("neither"));
    let text = original.source("x").unwrap();
    assert!(gives_back(Machine::Spectrum, &original, &text).is_ok());
    let mut memory = vec![None; 0x10000];
    for (i, b) in ram.iter().enumerate() {
        memory[0x4000 + i] = Some(*b);
    }
    assert_eq!(original.with_code_of(&sna, &memory).unwrap(), sna);
}

#[test]
fn a_basic_loader_says_where_the_code_starts() {
    // 10 CLEAR VAL "32767": LOAD ""CODE : RANDOMIZE USR VAL "32768"
    let line = [&[0xFDu8, 0xB0, b'"'][..], b"32767\"", &[b':', 0xEF, b'"', b'"', 0xAF, b' ', b':', 0xF9, 0xC0, b' ', 0xB0, b'"'][..], b"32768\""].concat();
    assert_eq!(usr_targets(&line), vec![32768]);
    assert_eq!(usr_targets(&[0xF9, 0xC0, b'2', b'4', b'0', b'0', b'0', 0x0E]), vec![24000]);
    assert!(usr_targets(b"PRINT 1").is_empty());
    // The tape made by F9 has the loader and the code, so the project knows where the code starts from either.
    let original = Original::read("p.tap", &tape_of(&program("$AA"))).unwrap();
    assert_eq!(original.starts, vec![32768]);
}

#[test]
fn a_tape_with_no_code_or_something_else_is_refused_kindly() {
    assert!(Original::read("x.tap", &[]).is_err());
    assert!(Original::read("x.tap", &crate::basic::tap_block(0, &[0u8; 5])).unwrap_err().contains("no block of machine code"));
    let dir = root("refuse");
    std::fs::write(dir.join("x.bin"), [0u8; 4]).unwrap();
    assert!(make(&dir.join("p"), &dir.join("x.bin"), Machine::Spectrum, "Codex").is_err());
    // A folder with things in it isn't used.
    let (_d, project) = made("full");
    assert!(make(&project, &_d.join("paint.tap"), Machine::Spectrum, "Codex").unwrap_err().contains("already has files"));
}

#[test]
fn the_difference_picture_marks_each_pixel_that_differs() {
    let a = [10u8, 20, 30, 255, 1, 2, 3, 255];
    let b = [10u8, 20, 30, 255, 9, 9, 9, 255];
    let (picture, matching, total) = difference_picture(&a, &b);
    assert_eq!((matching, total), (1, 2));
    assert_eq!(&picture[4..8], &[255, 0, 0, 255]);
    assert_eq!(picture[3], 255);
}
