use super::*;

#[test]
fn the_rows_of_a_reply_are_the_fenced_block_with_its_spaces() {
    let reply = "Here you go:\n```\n  10 PRINT \"HI\"\n  20 GO TO 10   \n\n```\nThat's all.";
    assert_eq!(rows_from_reply(reply), ["  10 PRINT \"HI\"", "  20 GO TO 10"]);
    // No fence: the whole reply, without blank lines at either end.
    assert_eq!(rows_from_reply("\n 10 CLS\n 20 STOP\n\n"), [" 10 CLS", " 20 STOP"]);
    // Only the first block is taken.
    assert_eq!(rows_from_reply("```text\nA\n```\n```text\nB\n```"), ["A"]);
    assert!(rows_from_reply("").is_empty());
}

#[test]
fn what_the_assistant_couldnt_read_is_a_doubt() {
    let rows = vec!["  10 PRINT \u{236F}A".to_string(), "  20 STOP".to_string()];
    let doubts = unreadable_doubts(&rows, 3);
    assert_eq!(doubts.len(), 1);
    assert_eq!((doubts[0].part, doubts[0].row, doubts[0].column), (3, 0, 11));
}

#[test]
fn two_readings_are_compared_and_the_unreadable_added() {
    let ours = vec!["  10 PRINT a".to_string(), "  20 LET b=1".to_string()];
    let theirs = vec!["  10 PRINT o".to_string(), "  20 LET b=\u{236F}".to_string()];
    let doubts = doubts_between(&ours, &theirs, 0);
    let at: Vec<(usize, usize)> = doubts.iter().map(|d| (d.row, d.column)).collect();
    assert!(at.contains(&(0, 11)), "the differing character: {at:?}");
    assert!(at.iter().any(|(r, _)| *r == 1), "the unreadable one: {at:?}");
    assert!(doubts_between(&ours, &ours, 0).is_empty());
}

#[test]
fn the_prompt_names_the_machine_the_keywords_and_the_rules() {
    let prompt = listing_prompt(Machine::Spectrum, Path::new("/tmp/box.png"), 32);
    for needle in ["ZX Spectrum", "/tmp/box.png", "32 characters", "PRINT", "GO TO", "never what you think", "\u{236F}", "fenced code block"] {
        assert!(prompt.contains(needle), "missing {needle:?} in {prompt}");
    }
    let c64 = listing_prompt(Machine::C64, Path::new("box.png"), 40);
    assert!(c64.contains("Commodore 64") && c64.contains("40 characters") && c64.contains("GOSUB"));
}

#[test]
fn a_picture_goes_to_codex_by_its_option_and_to_claude_by_its_name_in_the_prompt() {
    let line = "codex exec --sandbox read-only --skip-git-repo-check -";
    let with = command_with_picture(Tool::Codex, line, Path::new("/t/box.png"));
    assert_eq!(with, "codex exec -i \"/t/box.png\" --sandbox read-only --skip-git-repo-check -");
    assert_eq!(command_with_picture(Tool::Claude, "claude -p", Path::new("/t/box.png")), "claude -p");
    // A command with no `exec` in it is left as it is.
    assert_eq!(command_with_picture(Tool::Codex, "mycodex -", Path::new("x.png")), "mycodex -");
}

#[test]
fn an_index_reply_is_read_in_its_forms() {
    let reply = "```json\n[{\"page\": 57, \"block\": 1, \"title\": \"Arena of Vulcan\", \"machine\": \"ZX Spectrum\", \"continues\": {\"page\": 56, \"block\": 3}},\n{\"page\": \"58\", \"block\": \"2\", \"title\": \"Maze\", \"machine\": \"ZX Spectrum\", \"continues\": null}]\n```";
    let found = index_from_reply(reply);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], IndexEntry { page: 57, block: 1, title: "Arena of Vulcan".into(), machine: "ZX Spectrum".into(), continues: Some((56, 3)) });
    assert_eq!((found[1].page, found[1].block, found[1].continues), (58, 2, None));
    assert!(index_from_reply("no listings here").is_empty());
    assert!(index_from_reply("[not json]").is_empty());
}

#[test]
fn the_index_prompt_names_each_page_and_its_blocks() {
    let prompt = index_prompt(&[(57, PathBuf::from("/t/page-57.png"), 2), (58, PathBuf::from("/t/page-58.png"), 1)]);
    assert!(prompt.contains("page 57: /t/page-57.png, with 2 block(s)") && prompt.contains("page 58: /t/page-58.png, with 1 block(s)"));
    assert!(prompt.contains("JSON array"));
}

#[test]
fn a_cover_is_read_from_its_reply() {
    let cover = cover_from_reply("```json\n{\"magazine\": \"Sinclair Programs\", \"number\": 17, \"year\": 1984, \"month\": 3}\n```").unwrap();
    assert_eq!(cover, CoverReading { magazine: "Sinclair Programs".into(), number: Some(17), year: Some(1984), month: Some(3) });
    let odd = cover_from_reply("{\"magazine\": \"Crash\", \"number\": \"12\", \"year\": null, \"month\": 14}").unwrap();
    assert_eq!((odd.number, odd.year, odd.month), (Some(12), None, None));
    assert!(cover_from_reply("{\"magazine\": \"\"}").is_none());
    assert!(cover_from_reply("nothing").is_none());
}

#[test]
fn a_boxs_picture_is_scaled_up_and_is_a_png() {
    let mut crop = Grey { width: 120, height: 60, pixels: vec![230; 120 * 60] };
    for x in 20..60 {
        crop.pixels[30 * 120 + x] = 40;
    }
    let png = box_picture(&crop).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(&png));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!((info.width, info.height), (360, 180), "three times as big");
    assert!(buffer.iter().any(|&p| p < 100) && buffer.iter().filter(|&&p| p > 240).count() > buffer.len() / 2, "ink on white");
    assert!(box_picture(&Grey { width: 0, height: 0, pixels: Vec::new() }).is_err());
}

#[test]
fn a_page_is_scaled_down_for_the_index() {
    let page = Grey { width: 970, height: 1372, pixels: vec![200; 970 * 1372] };
    let png = page_picture(&page).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&png)).read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(info.height, 1000);
    assert!(info.width > 700 && info.width < 720);
}

#[test]
fn scaling_keeps_the_average() {
    let image = Grey { width: 8, height: 8, pixels: (0..64).map(|i| if (i % 8 + i / 8) % 2 == 0 { 0 } else { 200 }).collect() };
    let half = scale(&image, 0.5);
    assert_eq!((half.width, half.height), (4, 4));
    assert!(half.pixels.iter().all(|&p| (95..=105).contains(&p)), "{:?}", half.pixels);
}

#[test]
fn the_cost_and_the_subscription_are_said_before_the_first_run() {
    assert!(estimate(3, 40).contains("3 picture(s)"));
    let note = subscription_note(Tool::Claude);
    assert!(note.contains("your own subscription") && note.contains("Anthropic"));
    assert!(subscription_note(Tool::Codex).contains("OpenAI"));
}

/// A stand-in for the tool (the shell's own `cat`, which hands back the prompt): the run reads its input, gives
/// the reply, and a tool that fails says what it said. The assistant itself is never run by tests.
#[cfg(unix)]
#[test]
fn a_run_hands_the_prompt_to_the_tool_and_brings_back_its_reply() {
    let folder = work_folder().unwrap();
    let progress = crate::catalogue::Progress::default();
    let reply = run_blocking(Tool::Claude, "cat", &folder, None, "```\n 10 CLS\n```".to_string(), &progress).unwrap();
    assert_eq!(rows_from_reply(&reply), [" 10 CLS"]);
    let failure = run_blocking(Tool::Claude, "echo 'not signed in' >&2; exit 3", &folder, None, String::new(), &progress).unwrap_err();
    assert!(failure.contains("exit code 3") && failure.contains("not signed in"), "{failure}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn a_run_can_be_stopped() {
    let folder = work_folder().unwrap();
    let progress = crate::catalogue::Progress::default();
    progress.stop();
    let answer = run_blocking(Tool::Claude, "sleep 30", &folder, None, String::new(), &progress);
    assert_eq!(answer.unwrap_err(), "Stopped.");
    let _ = std::fs::remove_dir_all(&folder);
}
