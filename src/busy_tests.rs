//! The "Please wait…" box and the opening work moved off the window's thread: the box waits a frame before the work
//! starts, shows what's happening, and goes when it's done; and opening a folder still restores what it did.
//! `opening_timings` (ignored) measures how long the slow opens take, to write in the notes.

use super::*;
use std::collections::HashMap;
use std::time::Instant;

fn sized() -> egui::RawInput {
    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() }
}

fn frame(app: &mut Limoniter, ctx: &Context) -> Duration {
    let started = Instant::now();
    ctx.run_ui(sized(), |ui| app.draw_frame(ui)).textures_delta.clear();
    started.elapsed()
}

fn drawn(app: &mut Limoniter, ctx: &Context) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut output = ctx.run_ui(sized(), |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let mut out = Vec::new();
    output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut out));
    out
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-busy-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A text file of about so many megabytes, of numbered lines.
fn text_file(path: &Path, megabytes: usize) {
    let line = "Some words to fill a line of a large file, to see how long it takes to open.\n";
    std::fs::write(path, line.repeat(megabytes * 1024 * 1024 / line.len())).unwrap();
}

#[test]
fn the_box_is_drawn_a_frame_before_the_work_and_goes_when_it_is_done() {
    let (mut app, ctx) = (Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png"))), Context::default());
    app.new_document();
    drawn(&mut app, &ctx);
    let done = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = done.clone();
    app.busy(crate::i18n::tr("Opening the picture\u{2026}"), Duration::from_secs(1), move |_| counted.set(counted.get() + 1));
    assert_eq!(done.get(), 0, "nothing's done before the box is shown");
    let first = drawn(&mut app, &ctx);
    assert!(first.iter().any(|t| t == "Opening the picture\u{2026}"), "the box says what's happening: {first:?}");
    assert_eq!(done.get(), 0, "nor in the frame that draws it");
    let second = drawn(&mut app, &ctx);
    assert_eq!(done.get(), 1, "it's done the frame after");
    assert!(!second.iter().any(|t| t.contains("Opening the picture")), "and the box has gone");
    // Work that's expected to be quick is done at once, with no box.
    app.busy(crate::i18n::tr("Opening the file\u{2026}"), Duration::from_millis(5), {
        let counted = done.clone();
        move |_| counted.set(counted.get() + 1)
    });
    assert_eq!(done.get(), 2);
    assert!(!drawn(&mut app, &ctx).iter().any(|t| t.contains("Opening the file")));
}

#[test]
fn a_large_file_opens_behind_the_box_and_a_small_one_at_once() {
    let dir = folder("file");
    let (big, small) = (dir.join("big.txt"), dir.join("small.txt"));
    text_file(&big, 40);
    std::fs::write(&small, "a few words\n").unwrap();
    let (mut app, ctx) = (Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png"))), Context::default());
    app.new_document();
    app.open_path_busy(&small);
    assert_eq!(app.docs[app.active].path.as_deref(), Some(small.as_path()), "a small file opens straight away");
    app.open_path_busy(&big);
    assert_ne!(app.docs[app.active].path.as_deref(), Some(big.as_path()), "a large one waits for the box");
    assert!(drawn(&mut app, &ctx).iter().any(|t| t == "Opening the file\u{2026}"));
    drawn(&mut app, &ctx);
    assert_eq!(app.docs[app.active].path.as_deref(), Some(big.as_path()), "and is opened once the box is on the screen");
    assert_eq!(&*app.docs[app.active].text.line(0), "Some words to fill a line of a large file, to see how long it takes to open.");
    // Already open, it's only brought to the front, at once.
    app.open_path_busy(&small);
    app.open_path_busy(&big);
    assert_eq!(app.docs[app.active].path.as_deref(), Some(big.as_path()));
    assert_eq!(app.docs.iter().filter(|d| d.path.is_some()).count(), 2);
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder's project with files open, closed keeping its tabs and opened again: the tabs come back where they
/// were, with the same one in front; large files one at a time behind the box with a bar.
fn reopened_tabs(tag: &str, megabytes: usize) -> (Vec<(PathBuf, usize)>, Option<PathBuf>, Vec<Vec<String>>) {
    let root = folder(tag);
    let names = ["one.txt", "two.txt", "three.txt"];
    for name in names {
        text_file(&root.join(name), megabytes);
    }
    std::fs::write(root.join("notes.txt"), "a\nb\nc\nd\n").unwrap();
    let (mut app, ctx) = (Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png"))), Context::default());
    app.new_document();
    app.open_folder(&root);
    for (n, name) in names.iter().chain(["notes.txt"].iter()).enumerate() {
        assert!(app.open_path(&root.join(name)));
        app.doc().text.move_caret_to_char(n + 1, 0);
    }
    let two = app.docs.iter().position(|d| d.path.as_deref() == Some(root.join("two.txt").as_path())).unwrap();
    app.active = two;
    drawn(&mut app, &ctx);
    app.close_project_keeping(true);
    while app.docs.len() > 1 {
        app.close_tab(0);
    }
    app.close_tab(0);
    drawn(&mut app, &ctx);
    app.open_folder(&root);
    let mut boxes = Vec::new();
    for _ in 0..20 {
        let texts = drawn(&mut app, &ctx);
        let counted = |t: &str| t.split_once(" of ").is_some_and(|(n, total)| n.parse::<usize>().is_ok() && total.parse::<usize>().is_ok());
        let shown: Vec<String> = texts.into_iter().filter(|t| t.starts_with("Opening the project") || counted(t)).collect();
        if !shown.is_empty() {
            boxes.push(shown);
        }
    }
    let tabs = app.docs.iter().filter_map(|d| Some((d.path.clone()?, d.text.caret_line))).collect();
    let front = app.docs[app.active].path.clone();
    drop(app);
    let _ = std::fs::remove_dir_all(&root);
    (tabs, front, boxes)
}

#[test]
fn a_project_brings_its_files_back_as_they_were_left_large_ones_behind_the_box() {
    let (small, small_front, small_boxes) = reopened_tabs("small-tabs", 1);
    let (large, large_front, large_boxes) = reopened_tabs("large-tabs", 12);
    assert!(small_boxes.is_empty(), "small files come back at once, with no box: {small_boxes:?}");
    assert_eq!(small.iter().map(|(p, line)| (p.file_name().unwrap().to_owned(), *line)).collect::<Vec<_>>(), large.iter().map(|(p, line)| (p.file_name().unwrap().to_owned(), *line)).collect::<Vec<_>>(), "the same tabs, in the same order, at the same lines");
    assert_eq!(small.len(), 4);
    assert_eq!(small.iter().map(|(_, line)| *line).collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(small_front.unwrap().file_name(), large_front.unwrap().file_name());
    // One box a step, each with its bar.
    assert_eq!(large_boxes.len(), 4, "{large_boxes:?}");
    for (n, shown) in large_boxes.iter().enumerate() {
        assert!(shown.contains(&"Opening the project's files\u{2026}".to_string()), "{shown:?}");
        assert!(shown.contains(&format!("{} of 4", n + 1)), "{shown:?}");
    }
}

/// The Explorer reads a folder in the background, and what it lists is what it always did.
#[test]
fn the_explorer_fills_in_a_folder_read_in_the_background() {
    let root = folder("explorer");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(root.join("b.txt"), "b").unwrap();
    std::fs::write(root.join("a.log"), "a").unwrap();
    std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
    let mut waited = crate::explorer::Explorer::default();
    let at_once = waited.names_for_test(&root);
    let mut later = crate::explorer::Explorer::default();
    later.wait_for_listings(Duration::ZERO);
    let mut names = later.names_for_test(&root);
    for _ in 0..500 {
        if !names.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        names = later.names_for_test(&root);
    }
    assert_eq!(names, at_once);
    assert_eq!(names, ["src", ".gitignore", "a.log", "b.txt"]);
    let _ = std::fs::remove_dir_all(&root);
}

fn ms(d: Duration) -> String {
    format!("{:.0} ms", d.as_secs_f64() * 1000.0)
}

fn time<T>(label: &str, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = work();
    eprintln!("{label:<48} {}", ms(started.elapsed()));
    out
}

/// Frames drawn until the folder's index and everything after it has come in: the longest one, and how long it took.
fn frames_until_settled(app: &mut Limoniter, ctx: &Context, label: &str) {
    let started = Instant::now();
    let first = frame(app, ctx);
    let (mut longest, mut frames) = (first, 1);
    while started.elapsed() < Duration::from_secs(60) {
        let settled = app.indexing.job.is_none() && !app.docs.iter().any(Document::is_busy);
        if settled && frames > 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        let took = frame(app, ctx);
        if took > Duration::from_millis(50) {
            eprintln!("    frame {frames}, {} in: {}", ms(started.elapsed()), ms(took));
        }
        longest = longest.max(took);
        frames += 1;
    }
    eprintln!("{label:<48} first frame {}, longest {}, settled after {} ({frames} frames)", ms(first), ms(longest), ms(started.elapsed()));
}

/// How long the slow opens take, on a big folder named by LIMONITER_BUSY_FOLDER (run with LIMONITER_SETTINGS set to
/// a file in a folder of its own, so the folder's project is kept there).
#[test]
#[ignore]
fn opening_timings() {
    let Some(root) = std::env::var_os("LIMONITER_BUSY_FOLDER").map(PathBuf::from) else { return };
    let scratch = std::env::temp_dir().join(format!("limoniter-busy-timings-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    eprintln!("--- the pieces of opening {}", root.display());
    let options = crate::workspace::Options::default();
    let (files, _) = time("workspace::index_with (background)", || crate::workspace::index_with(&root, &[], &options));
    eprintln!("    {} files", files.len());
    time("project::files_in_folder", || crate::project::files_in_folder(&root));
    let _ = time("git::status (background)", || crate::git::status(&root).map(|s| s.entries.len()));
    time("explorer_kept::outside_times (background)", || crate::explorer_kept::outside_times(&root, &files, 7));
    time("explorer_kept::build_folders", || crate::explorer_kept::build_folders(&root, &[]));
    time("workspace::Ignores::new", || crate::workspace::Ignores::new(&root));
    time("vscode_project::read", || crate::vscode_project::read(&root, None, true));
    time("git::program", crate::git::program);
    // The Explorer reads a folder's listing as the folder is opened in it: the fullest folder there is.
    let mut counts: HashMap<&Path, usize> = HashMap::new();
    for file in &files {
        *counts.entry(file.parent().unwrap_or(&root)).or_default() += 1;
    }
    if let Some((fullest, n)) = counts.into_iter().max_by_key(|(_, n)| *n) {
        let mut explorer = crate::explorer::Explorer::default();
        time(&format!("explorer listing of a folder of {n} files"), || explorer.names_for_test(fullest));
        // What the window's thread spends on it, now that it's read in the background.
        let mut explorer = crate::explorer::Explorer::default();
        explorer.wait_for_listings(Duration::ZERO);
        time("  of which the window waits", || explorer.names_for_test(fullest));
    }
    if std::env::var_os("LIMONITER_BUSY_PIECES_ONLY").is_some() {
        return;
    }

    eprintln!("--- the whole app");
    let ctx = Context::default();
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    // The Explorer waits for what it reads in the background as long as the window does, not as long as tests do.
    app.panels.project_panel.explorer.wait_for_listings(Duration::from_millis(15));
    app.new_document();
    frame(&mut app, &ctx);
    time("open_folder (first time)", || app.open_folder(&root));
    frames_until_settled(&mut app, &ctx, "  then");
    // Every file's date, as if all of them had been edited lately (a folder just cloned), taken in by the Explorer.
    let every: HashMap<PathBuf, std::time::SystemTime> = files.iter().map(|f| (f.clone(), std::time::SystemTime::now())).collect();
    app.panels.project_panel.explorer.set_outside_times(&root, every);
    eprintln!("{:<48} {}", format!("a frame taking in {} files edited lately", files.len()), ms(frame(&mut app, &ctx)));
    // Some files left open, as a project is usually closed.
    let some: Vec<PathBuf> = files.iter().filter(|p| p.extension().is_some_and(|e| e == "rs")).take(12).cloned().collect();
    for path in &some {
        app.open_path(path);
    }
    let big_source = root.join("src/app.rs");
    if big_source.is_file() {
        app.open_path(&big_source);
    }
    frames_until_settled(&mut app, &ctx, "  with files open");
    time("close_project", || app.close_project());
    app.docs.clear();
    app.new_document();
    frame(&mut app, &ctx);
    time("open_folder (again, tabs restored)", || app.open_folder(&root));
    eprintln!("    {} tabs", app.docs.len());
    frames_until_settled(&mut app, &ctx, "  then");
    app.close_project_keeping(false);

    eprintln!("--- big files");
    let text = scratch.join("big.txt");
    let line = "The quick brown fox jumps over the lazy dog, and then it does it all again for good measure.\n";
    std::fs::write(&text, line.repeat(50 * 1024 * 1024 / line.len())).unwrap();
    time("open_path 50 MB text", || app.open_path(&text));
    frames_until_settled(&mut app, &ctx, "  then");
    let huge = scratch.join("huge.txt");
    std::fs::write(&huge, line.repeat(200 * 1024 * 1024 / line.len())).unwrap();
    time("open_path 200 MB text", || app.open_path(&huge));
    frames_until_settled(&mut app, &ctx, "  then");
    let picture = scratch.join("big.png");
    {
        let (w, h) = (6000u32, 4000u32);
        let mut pixels = Vec::with_capacity((w * h * 3) as usize);
        let mut seed = 12345u32;
        for y in 0..h {
            for x in 0..w {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                pixels.extend([(x / 24) as u8, (y / 16) as u8, ((seed >> 16) & 0x1f) as u8 + ((x + y) / 40) as u8]);
            }
        }
        let file = std::fs::File::create(&picture).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    }
    time("open_path 6000x4000 PNG (preview)", || app.open_path(&picture));
    frames_until_settled(&mut app, &ctx, "  then");
    time("open_paint_file 6000x4000 PNG", || app.open_paint_file(&picture));
    frames_until_settled(&mut app, &ctx, "  then");
    let map = scratch.join("big.ltm");
    let project = crate::tile_map::Project::blank(crate::tile_map::Mode::C64Multicolour, (4, 4), (250, 250));
    std::fs::write(&map, project.to_text()).unwrap();
    time("open_path 250x250 tile map of 4x4 tiles", || app.open_path(&map));
    frames_until_settled(&mut app, &ctx, "  then");
    let _ = std::fs::remove_dir_all(&scratch);
}
