use super::*;

fn lines(text: &str) -> Vec<String> {
    split_lines(text).0
}

const BOOK: &str = "# The Gate\n<!-- synopsis: Ann arrives -->\n<!-- status: first draft -->\n\nAnn walked to the *gate* and [knocked](http://example.com/x).\n\n* * *\n<!-- synopsis: Night falls -->\n<!-- label: blue -->\n\nIt was dark. Very dark.\n\n## The Cellar\n\nDown below, three words.\n";

#[test]
fn a_chapter_has_a_title_and_scenes_split_at_breaks_and_headings() {
    let c = parse_chapter(BOOK);
    assert_eq!(c.title, "The Gate");
    assert_eq!(c.scenes.len(), 3);
    assert_eq!(c.scenes[0].header, Header::None);
    assert_eq!(c.scenes[0].synopsis, "Ann arrives");
    assert_eq!(c.scenes[0].status, Status::FirstDraft);
    assert_eq!(c.scenes[1].header, Header::Break);
    assert_eq!(c.scenes[1].synopsis, "Night falls");
    assert_eq!(c.scenes[1].label, "blue");
    assert_eq!(c.scenes[1].status, Status::ToDo);
    assert_eq!(c.scenes[2].header, Header::Heading);
    assert_eq!(c.scenes[2].title, "The Cellar");
    // Ranges meet.
    assert_eq!(c.scenes[0].end, c.scenes[1].start);
    assert_eq!(c.scenes[1].end, c.scenes[2].start);
}

#[test]
fn words_skip_headings_comments_front_matter_links_and_code() {
    let text = "---\ntitle: x y z\n---\n# Heading words here\n<!-- note: many many words -->\nOne two **three** [four five](http://a.b/c d) ![alt text](pic.png)\n\n```\ncode code code\n```\n> five-six 1,240 <br>\n";
    let c = parse_chapter(text);
    // One two three four five, then "five-six" and "1,240".
    assert_eq!(c.words, 7);
    assert_eq!(markdown_words("* * *\n---\n## Scene\n"), 0);
}

#[test]
fn a_heading_right_after_a_break_names_that_scene() {
    let c = parse_chapter("# T\n\ntext one\n\n***\n## Named\n\ntext two\n");
    assert_eq!(c.scenes.len(), 2);
    assert_eq!(c.scenes[1].header, Header::Break);
    assert_eq!(c.scenes[1].title, "Named");
}

#[test]
fn a_scene_without_a_heading_is_named_by_its_first_words() {
    let c = parse_chapter("# T\n\nThe rain came down all night long, and more.\n");
    assert_eq!(c.scenes[0].title, "The rain came down all night\u{2026}");
}

#[test]
fn a_lone_hash_is_a_break_and_a_chapter_with_none_is_one_scene() {
    assert_eq!(parse_chapter("# T\n\na\n\n#\n\nb\n").scenes.len(), 2);
    assert_eq!(parse_chapter("just text\nmore\n").scenes.len(), 1);
    assert_eq!(parse_chapter("").scenes.len(), 1);
}

#[test]
fn breaks_in_code_fences_and_doubled_breaks_make_no_scenes() {
    assert_eq!(parse_chapter("# T\n\n```\n***\n```\n").scenes.len(), 1);
    assert_eq!(parse_chapter("# T\n\na\n\n***\n***\n\nb\n").scenes.len(), 2);
}

#[test]
fn a_synopsis_is_set_replaced_and_taken_out() {
    let mut l = lines(BOOK);
    assert!(set_field(&mut l, 1, "synopsis", "Dusk,\nthen dark"));
    let c = parse_lines(&l);
    assert_eq!(c.scenes[1].synopsis, "Dusk, then dark");
    assert_eq!(c.scenes[1].label, "blue");
    assert_eq!(l.iter().filter(|x| x.contains("synopsis")).count(), 2);
    assert!(set_field(&mut l, 1, "synopsis", ""));
    assert_eq!(parse_lines(&l).scenes[1].synopsis, "");
    // A new one goes right after the break, after the notes that are there.
    assert!(set_field(&mut l, 2, "synopsis", "Below"));
    assert_eq!(parse_lines(&l).scenes[2].synopsis, "Below");
    let at = l.iter().position(|x| x.contains("Below")).unwrap();
    assert_eq!(l[at - 1], "## The Cellar");
    assert!(!set_field(&mut l, 9, "synopsis", "x"));
}

#[test]
fn a_first_scene_gets_its_notes_after_the_title() {
    let mut l = lines("# T\n\ntext\n");
    set_field(&mut l, 0, "status", "revised");
    assert_eq!(l[1], "<!-- status: revised -->");
    assert_eq!(parse_lines(&l).scenes[0].status, Status::Revised);
    assert_eq!(parse_lines(&l).words, 1);
}

#[test]
fn a_note_can_run_over_lines_and_never_closes_the_comment_early() {
    let mut l = lines("# T\n\ntext\n");
    set_field(&mut l, 0, "note", "first\nsecond --> third");
    let c = parse_lines(&l);
    assert!(c.scenes[0].note.starts_with("first\nsecond ->"));
    assert_eq!(c.words, 1);
}

#[test]
fn the_title_is_changed_or_made() {
    let mut l = lines("# Old\n\ntext\n");
    set_title(&mut l, "New");
    assert_eq!(parse_lines(&l).title, "New");
    let mut l = lines("text only\n");
    set_title(&mut l, "Made");
    assert_eq!(parse_lines(&l).title, "Made");
    assert_eq!(parse_lines(&l).words, 2);
}

#[test]
fn a_scene_moves_to_another_chapter_with_its_notes_and_words_are_kept() {
    let a = lines(BOOK);
    let b = lines("# Two\n\nSecond chapter text.\n\n* * *\n\nMore here.\n");
    let total = parse_lines(&a).words + parse_lines(&b).words;
    let changed = move_scene(&[a.clone(), b.clone()], (0, 1), (1, 1)).unwrap();
    assert_eq!(changed.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 1]);
    let (na, nb) = (&changed[0].1, &changed[1].1);
    let (ca, cb) = (parse_lines(na), parse_lines(nb));
    assert_eq!(ca.words + cb.words, total);
    assert_eq!(ca.scenes.len(), 2);
    assert_eq!(cb.scenes.len(), 3);
    assert_eq!(cb.scenes[1].synopsis, "Night falls");
    assert_eq!(cb.scenes[1].label, "blue");
    assert_eq!(cb.scenes[2].title, "More here.");
}

#[test]
fn the_first_scene_moves_and_the_next_becomes_the_first_with_no_break() {
    let a = lines(BOOK);
    let changed = move_scene(std::slice::from_ref(&a), (0, 0), (0, 2)).unwrap();
    let c = parse_lines(&changed[0].1);
    assert_eq!(c.scenes.len(), 3);
    assert_eq!(c.scenes[0].synopsis, "Night falls");
    assert_eq!(c.scenes[0].header, Header::None);
    assert_eq!(c.scenes[1].synopsis, "Ann arrives");
    assert_eq!(c.words, parse_lines(&a).words);
}

#[test]
fn a_scene_moves_to_the_front_of_a_chapter_and_to_its_end() {
    let a = lines(BOOK);
    let front = move_scene(std::slice::from_ref(&a), (0, 2), (0, 0)).unwrap();
    let c = parse_lines(&front[0].1);
    assert_eq!(c.scenes[0].title, "The Cellar");
    assert_eq!(c.scenes[1].synopsis, "Ann arrives");
    assert_eq!(c.scenes[1].header, Header::Break);
    assert_eq!(c.words, parse_lines(&a).words);
    let end = move_scene(std::slice::from_ref(&a), (0, 0), (0, 3)).unwrap();
    let c = parse_lines(&end[0].1);
    assert_eq!(c.scenes.last().unwrap().synopsis, "Ann arrives");
    assert_eq!(c.scenes.len(), 3);
    assert_eq!(c.title, "The Gate");
}

#[test]
fn a_scene_dropped_where_it_is_stays() {
    let a = lines(BOOK);
    assert!(move_scene(std::slice::from_ref(&a), (0, 1), (0, 1)).is_none());
    assert!(move_scene(std::slice::from_ref(&a), (0, 1), (0, 2)).is_none());
    assert!(move_scene(&[a], (0, 1), (0, 9)).is_none());
}

#[test]
fn a_renamed_chapter_keeps_its_number_and_folder() {
    assert_eq!(renamed_rel("Chapters/02-the-gate.md", "The Cellar!"), "Chapters/02-the-cellar.md");
    assert_eq!(renamed_rel("one.md", "Two Three"), "two-three.md");
    assert_eq!(renamed_rel("12 old.markdown", "New"), "12 new.markdown");
    assert_eq!(renamed_rel("Chapters/a.md", "???"), "Chapters/chapter.md");
}

#[test]
fn line_endings_are_kept_when_text_is_joined_again() {
    let (l, eol) = split_lines("a\r\nb\r\n");
    assert_eq!(eol, "\r\n");
    assert_eq!(join_lines(&l, eol), "a\r\nb\r\n");
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-manuscript-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_manuscript_is_made_saved_and_read_back() {
    let dir = scratch("made");
    let mut m = Manuscript::create(&dir, "My Novel").unwrap();
    assert!(Manuscript::is_manuscript(&dir));
    assert_eq!(m.chapters.len(), 1);
    assert!(dir.join("Characters").is_dir() && dir.join("Places").is_dir());
    assert!(std::fs::read_to_string(m.chapter_path(&m.chapters[0])).unwrap().starts_with("# Chapter one"));
    m.goals = Goals { draft: Some(90_000), deadline: Some("2027-03-01".into()), daily: Some(2000) };
    m.count_day(500, "2026-12-04");
    m.save().unwrap();
    let back = Manuscript::load(&dir).unwrap();
    assert_eq!(back.title, "My Novel");
    assert_eq!(back.chapters, m.chapters);
    assert_eq!(back.goals, m.goals);
    assert_eq!(back.days, m.days);
    assert!(Manuscript::create(&dir, "Again").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_things_in_the_order_file_survive_a_save() {
    let dir = scratch("rest");
    std::fs::write(dir.join(ORDER_FILE), "{\"title\":\"T\",\"chapters\":[\"a.md\"],\"author\":\"Me\"}").unwrap();
    let m = Manuscript::load(&dir).unwrap();
    m.save().unwrap();
    let text = std::fs::read_to_string(dir.join(ORDER_FILE)).unwrap();
    assert!(text.contains("\"author\": \"Me\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chapters_in_the_folder_but_not_in_the_order_are_offered() {
    let dir = scratch("unlisted");
    let mut m = Manuscript::create(&dir, "N").unwrap();
    std::fs::write(dir.join("Chapters").join("extra.md"), "# Extra\n").unwrap();
    std::fs::write(dir.join("loose.markdown"), "text").unwrap();
    std::fs::write(dir.join("README.md"), "x").unwrap();
    std::fs::write(dir.join("Characters").join("Ann.md"), "# Ann\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    assert_eq!(m.unlisted(), vec!["Chapters/extra.md".to_string(), "loose.markdown".to_string()]);
    m.adopt("Chapters/extra.md");
    assert_eq!(m.unlisted(), vec!["loose.markdown".to_string()]);
    assert_eq!(m.chapters.last().unwrap(), "Chapters/extra.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chapters_are_reordered_by_slot() {
    let mut m = Manuscript::new(Path::new("/x"), "T");
    m.chapters = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
    assert!(m.move_chapter(0, 3));
    assert_eq!(m.chapters, ["b", "c", "a", "d"]);
    assert!(m.move_chapter(3, 0));
    assert_eq!(m.chapters, ["d", "b", "c", "a"]);
    assert!(m.move_chapter(1, 4));
    assert_eq!(m.chapters, ["d", "c", "a", "b"]);
    assert!(!m.move_chapter(1, 1));
    assert!(!m.move_chapter(1, 2));
    assert!(!m.move_chapter(1, 9));
}

#[test]
fn notes_are_made_from_a_template_and_listed() {
    let dir = scratch("notes");
    let m = Manuscript::create(&dir, "N").unwrap();
    let path = m.new_note(NoteKind::Character, "Ada: the Captain").unwrap();
    assert!(path.ends_with("Characters/Ada the Captain.md"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Ada: the Captain") && text.contains("**Role:**") && text.contains("**First appearance:**"));
    assert!(m.new_note(NoteKind::Character, "Ada: the Captain").is_err());
    assert!(m.new_note(NoteKind::Place, "  ").is_err());
    m.new_note(NoteKind::Place, "Harbour").unwrap();
    assert_eq!(m.notes(NoteKind::Character).len(), 1);
    assert_eq!(m.notes(NoteKind::Place)[0].name, "Harbour");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_day_starts_where_the_words_were_and_survives_the_next_day() {
    let mut m = Manuscript::new(Path::new("/x"), "T");
    assert_eq!(m.count_day(48_300, "2026-12-04"), (0, true));
    assert_eq!(m.count_day(49_540, "2026-12-04"), (1240, true));
    assert_eq!(m.count_day(49_540, "2026-12-04"), (1240, false));
    // Cutting more than was written doesn't show a negative.
    assert_eq!(m.count_day(48_000, "2026-12-04").0, 0);
    assert_eq!(m.count_day(48_000, "2026-12-05"), (0, true));
    assert_eq!(m.days.len(), 2);
    assert_eq!(m.days[1].start, 48_000);
    for d in 6..=29 {
        m.count_day(48_000 + d, &format!("2027-01-{d:02}"));
    }
    for d in 1..=10 {
        m.count_day(60_000, &format!("2027-02-{d:02}"));
    }
    assert_eq!(m.days.len(), MOST_DAYS);
}

#[test]
fn the_words_a_day_the_deadline_needs() {
    let mut m = Manuscript::new(Path::new("/x"), "T");
    assert_eq!(m.needed_per_day(0, "2026-12-04"), None);
    m.goals = Goals { draft: Some(90_000), deadline: Some("2026-12-13".into()), daily: None };
    // Ten days with today, 41,700 to go.
    assert_eq!(m.needed_per_day(48_300, "2026-12-04"), Some(4170));
    assert_eq!(m.needed_per_day(90_000, "2026-12-04"), None);
    assert_eq!(m.needed_per_day(1, "2026-12-14"), None);
    assert_eq!(m.needed_per_day(0, "2026-12-13"), Some(90_000));
}

#[test]
fn the_status_line_reads_as_the_brief_says() {
    let mut m = Manuscript::new(Path::new("/x"), "T");
    m.goals = Goals { draft: Some(90_000), deadline: None, daily: Some(2000) };
    assert_eq!(m.status_text(48_300, 1240), "1,240 of 2,000 today, 48,300 of 90,000");
    m.goals = Goals::default();
    assert_eq!(m.status_text(48_300, 0), "0 today, 48,300 words");
    assert_eq!(thousands(-1234567), "-1,234,567");
    assert_eq!(thousands(12), "12");
}

#[test]
fn a_scene_put_before_a_first_scene_leaves_its_notes_against_its_new_break() {
    let a = lines("# T\n<!-- synopsis: old -->\n\nold text\n\n***\n<!-- synopsis: new -->\n\nnew text\n");
    let changed = move_scene(&[a], (0, 1), (0, 0)).unwrap();
    let l = &changed[0].1;
    let at = l.iter().position(|x| x == "* * *").unwrap();
    assert_eq!(l[at + 1], "<!-- synopsis: old -->");
    let c = parse_lines(l);
    assert_eq!((c.scenes[0].synopsis.as_str(), c.scenes[1].synopsis.as_str()), ("new", "old"));
    assert_eq!(c.scenes[0].header, Header::None);
    assert_eq!(c.words, 4);
}
