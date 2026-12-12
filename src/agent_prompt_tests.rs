use super::*;
use serde_json::json;

fn png_of(width: usize, height: usize, mut pixel: impl FnMut(usize, usize) -> [u8; 4]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            rgba.extend(pixel(x, y));
        }
    }
    encode_png(width, height, &rgba).unwrap()
}

/// A bottom-up 24-bit BMP, a picture of a kind Limoniter reads and the tools don't take.
fn bmp_of(width: usize, height: usize) -> Vec<u8> {
    let row = (width * 3).div_ceil(4) * 4;
    let mut out = b"BM".to_vec();
    out.extend(((54 + row * height) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((width as u32).to_le_bytes());
    out.extend((height as u32).to_le_bytes());
    out.extend([1, 0, 24, 0]);
    out.extend([0; 24]);
    for y in 0..height {
        for x in 0..width {
            out.extend([(x * 5) as u8, (y * 5) as u8, 128]);
        }
        out.resize(54 + row * (y + 1), 0);
    }
    out
}

fn size_of_png(data: &[u8]) -> (usize, usize) {
    let (w, h, _) = crate::zx_screen::read_png(data).unwrap();
    (w, h)
}

#[test]
fn a_picture_the_tools_take_goes_as_it_is() {
    let png = png_of(40, 30, |x, y| [x as u8, y as u8, 0, 255]);
    let image = prepare("/pics/a.png", &png).unwrap();
    assert_eq!((image.mime, image.data.as_slice(), image.name.as_str()), ("image/png", png.as_slice(), "a.png"));
    let mut gif = b"GIF89a".to_vec();
    gif.extend([20, 0, 10, 0, 0, 0, 0]);
    assert_eq!(prepare("b.gif", &gif).unwrap().mime, "image/gif");
    // A JPEG's size is found from its header, and it too is sent unchanged.
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 80).encode(&vec![90; 64 * 48 * 3], 64, 48, jpeg_encoder::ColorType::Rgb).unwrap();
    assert_eq!(jpeg_size(&jpeg), Some((64, 48)));
    assert_eq!(prepare("c.jpg", &jpeg).unwrap().data, jpeg);
}

#[test]
fn another_kind_of_picture_is_made_into_a_png() {
    let image = prepare("d.bmp", &bmp_of(30, 20)).unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!(size_of_png(&image.data), (30, 20));
    assert!(prepare("e.bin", b"not a picture at all").is_err());
}

#[test]
fn a_big_picture_is_scaled_down_to_the_limit_keeping_its_shape() {
    let png = png_of(3000, 1500, |x, _| [(x / 12) as u8, 40, 200, 255]);
    let image = prepare("wide.png", &png).unwrap();
    assert_eq!(image.mime, "image/png");
    assert_eq!(size_of_png(&image.data), (2000, 1000));
    // And one too big in bytes, as a photograph's noise is, becomes a JPEG small enough, never over the limit.
    let mut seed = 12345u32;
    let noise = png_of(1900, 1900, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        [(seed >> 8) as u8, (seed >> 16) as u8, (seed >> 24) as u8, 255]
    });
    assert!(noise.len() > MOST_BYTES, "the test's picture has to be too big: {}", noise.len());
    let image = prepare("noise.png", &noise).unwrap();
    assert!(image.data.len() <= MOST_BYTES && size_of_png_or_jpeg(&image) .0 <= MOST_SIDE, "{} bytes", image.data.len());
    assert_eq!(image.mime, "image/jpeg");
    // A GIF too big can't be changed here, and says so.
    let mut gif = b"GIF89a".to_vec();
    gif.extend([0xD0, 0x07, 0xD1, 0x07, 0, 0, 0]);
    assert!(prepare("big.gif", &gif).unwrap_err().contains("big.gif"));
}

fn size_of_png_or_jpeg(image: &Image) -> (usize, usize) {
    if image.mime == "image/png" { size_of_png(&image.data) } else { jpeg_size(&image.data).unwrap() }
}

#[test]
fn pixels_from_the_clipboard_become_a_png() {
    let rgba: Vec<u8> = (0..4 * 3 * 4).map(|n| n as u8).collect();
    let image = from_pixels("Pasted picture", 4, 3, &rgba).unwrap();
    assert_eq!((image.mime, size_of_png(&image.data)), ("image/png", (4, 3)));
    assert!(from_pixels("x", 4, 3, &rgba[..10]).is_err(), "too few pixels");
    assert!(from_pixels("x", 0, 0, &[]).is_err());
}

fn context() -> EditorContext {
    EditorContext {
        file: Some(PathBuf::from("/p/src/main.rs")),
        selection: Some(Selected { first: 3, last: 9, text: "let a = 1;\nlet b = 2;".into() }),
        problems: vec![Problem { line: 4, severity: Severity::Error, message: "mismatched types\nexpected u8".into() }, Problem { line: 8, severity: Severity::Warning, message: "unused".into() }],
    }
}

#[test]
fn the_row_says_what_goes_and_parts_can_be_left_out() {
    let folder = Path::new("/p");
    assert_eq!(context().summary(folder), "main.rs \u{B7} lines 3\u{2013}9 \u{B7} 2 problems");
    let no_selection = context().without(LeftOut { selection: true, ..LeftOut::default() }).unwrap();
    assert_eq!(no_selection.summary(folder), "main.rs \u{B7} 2 problems");
    let no_problems = context().without(LeftOut { problems: true, ..LeftOut::default() }).unwrap();
    assert_eq!(no_problems.summary(folder), "main.rs \u{B7} lines 3\u{2013}9");
    // The selection and problems are the file's, so they go with it.
    assert_eq!(context().without(LeftOut { file: true, ..LeftOut::default() }), None);
    assert_eq!(context().without(LeftOut::default()), Some(context()));
    let one = EditorContext { file: Some("/p/a.rs".into()), selection: Some(Selected { first: 5, last: 5, text: "x".into() }), problems: vec![context().problems[0].clone()] };
    assert_eq!(one.summary(folder), "a.rs \u{B7} line 5 \u{B7} 1 problem");
}

#[test]
fn claude_is_told_in_the_words_its_own_editor_integrations_use() {
    let blocks = context().claude_blocks(Path::new("/p"));
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0], "<ide_selection>The user selected the lines 3 to 9 from src/main.rs:\nlet a = 1;\nlet b = 2;\n\nThis may or may not be related to the current task.</ide_selection>");
    assert_eq!(blocks[1], "The editor shows these problems in src/main.rs:\nline 4: error: mismatched types\nline 8: warning: unused");
    let only_file = EditorContext { file: Some("/p/src/main.rs".into()), ..EditorContext::default() };
    assert_eq!(only_file.claude_blocks(Path::new("/p")), vec!["<ide_opened_file>The user opened the file src/main.rs in the IDE. This may or may not be related to the current task.</ide_opened_file>"]);
    let one_line = EditorContext { selection: Some(Selected { first: 2, last: 2, text: "x".into() }), ..only_file.clone() };
    assert!(one_line.claude_blocks(Path::new("/p"))[0].starts_with("<ide_selection>The user selected the line 2 from src/main.rs:"));
    assert!(EditorContext::default().claude_blocks(Path::new("/p")).is_empty());
}

#[test]
fn a_long_selection_and_many_problems_are_cut() {
    let long = EditorContext { file: Some("/p/a".into()), selection: Some(Selected { first: 1, last: 99, text: "x".repeat(MOST_SELECTED + 500) }), problems: (0..40).map(|n| Problem { line: n + 1, severity: Severity::Hint, message: "m".into() }).collect() };
    assert!(long.claude_blocks(Path::new("/p"))[0].len() < MOST_SELECTED + 300);
    assert_eq!(long.problem_lines().len(), MOST_PROBLEMS);
}

#[test]
fn codex_gets_the_same_as_plain_text() {
    let text = context().plain_text(Path::new("/p"));
    assert!(text.starts_with("# Context from my IDE setup:\n\n## Active file: src/main.rs\n"), "{text}");
    assert!(text.contains("## Active selection of the file (lines 3 to 9):\nlet a = 1;"), "{text}");
    assert!(text.contains("## Problems the editor shows in the file:\nline 4: error: mismatched types\nline 8: warning: unused"), "{text}");
    assert_eq!(EditorContext::default().plain_text(Path::new("/p")), "");
}

#[test]
fn a_prompt_is_the_bare_text_or_blocks_in_the_order_context_pictures_words() {
    let folder = Path::new("/p");
    assert_eq!(Prompt::text("hi").claude_content(folder), json!("hi"));
    let image = Image { mime: "image/png", data: vec![1, 2, 3], name: "a.png".into() };
    let prompt = Prompt { text: "look".into(), images: vec![image.clone()], context: context().without(LeftOut { problems: true, ..LeftOut::default() }) };
    let content = prompt.claude_content(folder);
    let blocks = content.as_array().unwrap();
    assert_eq!(blocks.len(), 3);
    assert!(blocks[0]["text"].as_str().unwrap().starts_with("<ide_selection>"));
    assert_eq!(blocks[1], json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AQID"}}));
    assert_eq!(blocks[2], json!({"type": "text", "text": "look"}));
    // A picture alone still has words, so the tool takes it as a message.
    let alone = Prompt { images: vec![image.clone()], ..Prompt::default() }.claude_content(folder);
    assert_eq!(alone.as_array().unwrap().last().unwrap()["type"], "text");
    // Codex takes a picture as a data address.
    let input = prompt.codex_input(Some("# Context\n"));
    assert_eq!(input, vec![json!({"type": "text", "text": "# Context\n"}), json!({"type": "image", "url": "data:image/png;base64,AQID"}), json!({"type": "text", "text": "look"})]);
    assert_eq!(prompt.sent_with(folder), "src/main.rs".rsplit('/').next().map(|f| format!("{f} \u{B7} lines 3\u{2013}9 \u{B7} 1 picture")).unwrap());
    assert!(Prompt::text("  ").is_empty() && !Prompt { images: vec![image], ..Prompt::default() }.is_empty());
}

fn commands() -> Vec<SlashCommand> {
    let one = |name: &str, description: &str| SlashCommand { name: name.into(), description: description.into(), ..SlashCommand::default() };
    vec![one("review", "Review a pull request"), one("compact", "Clear history but keep a summary"), one("context", "Show what fills the context"), one("security-review", "Check the changes"), SlashCommand { aliases: vec!["pr".into()], ..one("pull", "Fetch") }]
}

#[test]
fn the_list_opens_only_for_a_slash_at_the_start() {
    assert_eq!(slash_at_start("/co"), Some("co"));
    assert_eq!(slash_at_start("/"), Some(""));
    assert_eq!(slash_at_start("/compact now"), None, "the arguments have begun");
    assert_eq!(slash_at_start("look at /co"), None);
    assert_eq!(slash_at_start(""), None);
}

#[test]
fn the_list_is_filtered_best_match_first() {
    let all = commands();
    let names = |typed: &str| filter_commands(&all, typed, 8).iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names("").len(), 5, "everything for a bare slash");
    assert_eq!(names("co"), vec!["compact", "context"], "names that start with it");
    assert_eq!(names("review"), vec!["review", "security-review"], "the exact name first, then a part of a name");
    assert_eq!(names("pr"), vec!["pull"], "an alias counts");
    assert_eq!(names("pull"), vec!["pull", "review"], "the name first, then what has it in its description");
    assert_eq!(names("COMPACT"), vec!["compact"], "case doesn't matter");
    assert!(names("zzz").is_empty());
    assert_eq!(filter_commands(&all, "", 2).len(), 2, "at most as many as asked");
}

#[test]
fn choosing_puts_the_name_in_the_box_ready_for_its_arguments() {
    let mut draft = "/co".to_string();
    complete_command(&mut draft, &commands()[1]);
    assert_eq!(draft, "/compact ");
    assert_eq!(slash_at_start(&draft), None, "so the list closes");
}

#[test]
fn the_setting_is_written_and_read_back() {
    let mut prefs = PromptPrefs::default();
    assert!(!prefs.send_context, "off unless asked for (0.22.1)");
    prefs.send_context = true;
    let text = prefs.to_settings();
    let mut read = PromptPrefs::default();
    for line in text.lines() {
        let (name, value) = line.split_once('=').unwrap();
        assert!(read.read(name, value));
    }
    assert_eq!(read, prefs);
    assert!(!read.read("something_else", "true"));
    // 0.22.0's line, written as on for everyone, is taken and left behind.
    let mut old = PromptPrefs::default();
    assert!(old.read("agent_send_context", "true"));
    assert!(!old.send_context);
}

#[test]
fn a_problem_is_read_from_the_language_servers_form() {
    let problem = Problem::from_json(&json!({"severity": 2, "message": "hmm", "range": {"start": {"line": 6, "character": 1}, "end": {"line": 6, "character": 4}}}));
    assert_eq!(problem, Problem { line: 7, severity: Severity::Warning, message: "hmm".into() });
    assert_eq!(Problem::from_json(&json!({"message": "m"})).severity, Severity::Error);
}
