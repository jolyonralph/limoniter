use super::*;
use crate::paper_prescan::tests::{blank, draw_text, program_rows};
use crate::paper_read::Font;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("paper-tab").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A PDF of pages that are each one grey picture, scanned at 150 dpi, built by hand.
pub(crate) fn pdf_of(pages: &[Grey]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets: Vec<(usize, usize)> = Vec::new();
    let mut add = |out: &mut Vec<u8>, id: usize, body: &[u8]| {
        offsets.push((id, out.len()));
        out.extend(format!("{id} 0 obj\n").bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    };
    add(&mut out, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 3 * i)).collect();
    add(&mut out, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).as_bytes());
    for (i, page) in pages.iter().enumerate() {
        let (w, h) = (page.width as f32 * 72.0 / 150.0, page.height as f32 * 72.0 / 150.0);
        add(&mut out, 3 + 3 * i, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>", 5 + 3 * i, 4 + 3 * i).as_bytes());
        let content = format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q");
        add(&mut out, 4 + 3 * i, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes());
        let mut image = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n", page.width, page.height, page.pixels.len()).into_bytes();
        image.extend(&page.pixels);
        image.extend(b"\nendstream");
        add(&mut out, 5 + 3 * i, &image);
    }
    let start = out.len();
    let count = 3 + 3 * pages.len();
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    offsets.sort();
    for (_, at) in &offsets {
        out.extend(format!("{at:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").bytes());
    out
}

fn blanks(count: usize) -> Vec<Grey> {
    (0..count).map(|_| blank(300, 400)).collect()
}

fn write_pdf(name: &str, pages: &[Grey]) -> (PathBuf, PathBuf) {
    let dir = folder(name);
    let path = dir.join("magazine.pdf");
    std::fs::write(&path, pdf_of(pages)).unwrap();
    (dir.join("data"), path)
}

/// Waits (without the window) for something the tab does on its own threads.
fn until(tab: &mut PaperTab, what: &str, done: impl Fn(&PaperTab) -> bool) {
    let ctx = egui::Context::default();
    let started = std::time::Instant::now();
    while !done(tab) {
        tab.poll(&ctx);
        assert!(started.elapsed().as_secs() < 60, "gave up waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

impl Row {
    fn from_text(text: &str, rect: [f32; 4], sure: u8) -> Row {
        Row { cells: text.chars().map(|c| (c, sure, '\0', READ)).collect(), rect, choices: Vec::new() }
    }
}

/// How many characters of a box are the same as another's, row for row: for measuring a reading.
fn matching_characters(a: &[String], b: &[String]) -> (usize, usize) {
    let mut right = 0;
    let mut total = 0;
    for (x, y) in a.iter().zip(b) {
        let (x, y): (Vec<char>, Vec<char>) = (x.trim_end().chars().collect(), y.trim_end().chars().collect());
        total += x.len().max(y.len());
        right += x.iter().zip(&y).filter(|(p, q)| p == q).count();
    }
    (right, total)
}

fn truth_rows(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|r| r.text().trim_end().to_string()).collect()
}

fn listing_page(rows_a: &[String], rows_b: &[String], font: &Font, dot: usize) -> Grey {
    let mut page = blank(1200, 1400);
    draw_text(&mut page, font, 60, 100, rows_a, dot, &|_, _| 8);
    draw_text(&mut page, font, 640, 100, rows_b, dot, &|_, _| 8);
    page
}

const BOX_A: [f32; 4] = [0.04, 0.05, 0.50, 0.55];
const BOX_B: [f32; 4] = [0.52, 0.05, 0.98, 0.55];

#[test]
fn a_row_edited_keeps_what_was_settled_and_marks_what_was_typed() {
    let mut row = Row::from_text("  10 PRINT a", [0.0; 4], 40);
    row.cells[11].3 = ACCEPTED;
    row.edit("  10 PRINT o");
    assert_eq!(row.text(), "  10 PRINT o");
    assert_eq!((row.cells[11].1, row.cells[11].3), (100, FIXED), "typed over: sure and fixed");
    assert_eq!((row.cells[3].1, row.cells[3].3), (40, READ), "untouched characters stay as they were");
    // A letter put in the middle, and one taken out, leave the rest as it was.
    row.edit("  10 PRINT xo");
    assert_eq!(row.text(), "  10 PRINT xo");
    assert_eq!(row.cells[12].3, FIXED);
    assert_eq!(row.cells[0].1, 40);
    row.edit("  10 PRINT o");
    assert_eq!(row.text(), "  10 PRINT o");
    row.accept();
    assert!(row.cells.iter().all(|c| c.3 != READ));
}

#[test]
fn a_box_in_fractions_is_the_same_pixels_whatever_the_dpi() {
    assert_eq!(crop_of([0.1, 0.2, 0.5, 0.6], 1000, 2000), [100, 400, 500, 1200]);
    assert_eq!(crop_of([0.5, 0.6, 0.1, 0.2], 1000, 2000), [100, 400, 500, 1200], "dragged the other way");
    assert_eq!(crop_of([-0.1, 0.0, 1.5, 1.0], 100, 100), [0, 0, 100, 100]);
}

#[test]
fn state_is_kept_for_each_pdf_by_its_place_and_size_and_comes_back() {
    let font = Font::spectrum();
    let rows = program_rows(10, 32, 1);
    let (data, path) = write_pdf("keeps", &[listing_page(&rows, &rows, &font, 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    assert_eq!(tab.pages, 1);
    let a = tab.add_box(0, BOX_A);
    tab.saved.boxes[a].title = "Arena".into();
    tab.saved.set_machine(Machine::C64);
    tab.saved.folio = 2;
    tab.save();
    let again = PaperTab::open(&path, Some(&data)).unwrap();
    assert_eq!(again.saved.boxes.len(), 1);
    assert_eq!((again.saved.boxes[0].title.as_str(), again.saved.boxes[0].rect), ("Arena", BOX_A));
    assert_eq!((again.machine(), again.saved.folio), (Machine::C64, 2));
    // Another PDF, or the same name at another place or size, has a state of its own.
    assert_ne!(state_file(&data, &path, 100), state_file(&data, &path, 101));
    assert_ne!(state_file(&data, &path, 100), state_file(&data, &data.join("other.pdf"), 100));
    let (data2, other) = write_pdf("keeps-other", &[listing_page(&rows, &rows, &font, 2)]);
    assert!(PaperTab::open(&other, Some(&data2)).unwrap().saved.boxes.is_empty());
    // With no folder, nothing is kept and nothing fails.
    let mut none = PaperTab::open(&path, None).unwrap();
    none.add_box(0, BOX_A);
    none.save();
}

#[test]
fn a_page_is_drawn_on_a_worker_and_a_box_on_it_is_read() {
    let font = Font::spectrum();
    let rows = program_rows(24, 32, 2);
    let (data, path) = write_pdf("reads", &[listing_page(&rows, &program_rows(24, 32, 7), &font, 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    tab.want(0);
    until(&mut tab, "the page", |t| t.raster(0).is_some());
    let raster = tab.raster(0).unwrap();
    assert!((raster.width as i32 - 1200).abs() <= 1 && (raster.height as i32 - 1400).abs() <= 1, "{}x{}", raster.width, raster.height);
    let index = tab.add_box(0, BOX_A);
    let ctx = egui::Context::default();
    tab.read_boxes(&[index], &ctx);
    assert_eq!(tab.reading, [index], "being read");
    until(&mut tab, "the reading", |t| t.saved.boxes[0].is_read());
    let b = &tab.saved.boxes[0];
    // These made-up rows aren't BASIC a Spectrum would take, so the BASIC's check may change them: what the reader
    // read is under its changes.
    let as_read: Vec<String> = b.rows.iter().map(|r| r.cells.iter().map(|c| if c.3 == CORRECTED { c.2 } else { c.0 }).collect::<String>().trim_end().to_string()).collect();
    assert_eq!(as_read, rows.iter().map(|r| r.trim_end().to_string()).collect::<Vec<_>>());
    assert_eq!((b.columns, b.how.as_str()), (32, "ours"));
    assert!(b.grid.is_some() && b.crop.is_some());
    // Each row's place is kept as fractions of the page, inside the box.
    assert!(b.rows.iter().all(|r| r.rect[0] >= BOX_A[0] - 0.01 && r.rect[2] <= BOX_A[2] + 0.01 && r.rect[1] >= BOX_A[1] - 0.01 && r.rect[3] <= BOX_A[3] + 0.01), "{:?}", b.rows[0].rect);
    // It was kept.
    assert!(state_file(&data, &path, std::fs::metadata(&path).unwrap().len()).exists());
}

#[test]
fn the_overview_thumbnails_every_page_and_marks_listing_shaped_blocks() {
    let font = Font::spectrum();
    let mut text_page = blank(1200, 1400);
    let words: Vec<String> = (0..40).map(|n| format!("some ordinary words of a magazine article number {n} set in a proportional face")).collect();
    draw_text(&mut text_page, &font, 80, 100, &words, 1, &crate::paper_prescan::tests::proportional);
    let rows = program_rows(24, 32, 2);
    let (data, path) = write_pdf("overview", &[text_page, listing_page(&rows, &rows, &font, 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    until(&mut tab, "the thumbnails", |t| t.thumbs.len() == 2 && t.saved.prescan.iter().all(|p| p.is_some()));
    assert!(tab.saved.prescan[0].as_ref().unwrap().is_empty(), "no listing on the text page");
    assert!(!tab.saved.prescan[1].as_ref().unwrap().is_empty(), "listings on the other");
    // Kept, so the next time the pages aren't looked through again.
    tab.save();
    let again = PaperTab::open(&path, Some(&data)).unwrap();
    assert!(again.saved.prescan.iter().all(|p| p.is_some()));
}

/// A printer whose parentheses, semicolon and less-than sign aren't the ROM's: the real page 57's trouble in small.
fn printers_font() -> Font {
    let mut font = Font::spectrum();
    for glyph in &mut font.glyphs {
        glyph.bits = match glyph.ch {
            '(' => [0x00, 0x0C, 0x18, 0x30, 0x30, 0x18, 0x0C, 0x00],
            ')' => [0x00, 0x30, 0x18, 0x0C, 0x0C, 0x18, 0x30, 0x00],
            ';' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30],
            '<' => [0x00, 0x00, 0x1C, 0x38, 0x70, 0x38, 0x1C, 0x00],
            _ => glyph.bits,
        };
    }
    font
}

fn rows_with_signs(count: usize, seed: usize) -> Vec<String> {
    (0..count).map(|n| format!("{:>4} IF a<{} THEN b=(({}+{})*{});", 10 * (n + 1), (n + seed) % 9, (n * 3 + seed) % 9, (n + 2 * seed) % 7, n % 5)).collect()
}

fn right_characters(tab: &PaperTab, index: usize, truth: &[String]) -> (usize, usize) {
    matching_characters(&truth_rows(&tab.saved.boxes[index].rows), truth)
}

#[test]
fn the_reader_learns_the_printers_glyphs_from_what_the_person_settles() {
    let (a_rows, b_rows) = (rows_with_signs(22, 1), rows_with_signs(22, 4));
    let (data, path) = write_pdf("relearn", &[listing_page(&a_rows, &b_rows, &printers_font(), 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let ctx = egui::Context::default();
    tab.want(0);
    until(&mut tab, "the page", |t| t.raster(0).is_some());
    let (a, b) = (tab.add_box(0, BOX_A), tab.add_box(0, BOX_B));
    tab.read_boxes(&[a, b], &ctx);
    until(&mut tab, "both readings", |t| t.saved.boxes.iter().all(|b| b.is_read()));
    for r in 0..3 {
        eprintln!("read  {:?}\ntruth {:?}", tab.saved.boxes[b].rows[r].text(), b_rows[r]);
    }
    eprintln!("rows read {}, columns {}", tab.saved.boxes[b].rows.len(), tab.saved.boxes[b].columns);
    // The reader learns what it can of the print from the page itself; what the person settles teaches it more.
    let (right_before, _) = right_characters(&tab, b, &b_rows);
    // The person settles box A: every character confirmed or put right, as the print says.
    let first = right_characters(&tab, a, &a_rows);
    for (r, truth) in a_rows.iter().enumerate() {
        let row = &mut tab.saved.boxes[a].rows[r];
        row.edit(truth);
        row.accept();
    }
    assert!(tab.saved.boxes[a].reviewed());
    let said = tab.relearn(a, &ctx).expect("it learns");
    assert!(said.contains("characters"), "{said}");
    assert!(tab.saved.learnt.iter().any(|l| l.ch == '(' && l.count >= 2), "{:?}", tab.saved.learnt.iter().map(|l| (l.ch, l.count)).collect::<Vec<_>>());
    // Box B is read again with the learnt glyphs.
    assert!(tab.reading.contains(&b), "the unreviewed box is read again");
    until(&mut tab, "the second reading", |t| t.reading.is_empty());
    let (right_after, total) = right_characters(&tab, b, &b_rows);
    eprintln!("box A before settling {}/{}; box B: {right_before}/{total} before, {right_after}/{total} after", first.0, first.1);
    assert!(right_after >= right_before, "{right_before} -> {right_after} of {total}");
    assert!(right_after * 100 >= total * 98, "{right_after} of {total}");
    // What was learnt is kept with the PDF.
    tab.save();
    let again = PaperTab::open(&path, Some(&data)).unwrap();
    assert_eq!(again.saved.learnt.len(), tab.saved.learnt.len());
}

#[test]
fn cells_nobody_settled_are_never_learnt_from() {
    let rows = rows_with_signs(30, 2);
    let (data, path) = write_pdf("nolearn", &[listing_page(&rows, &rows, &printers_font(), 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let ctx = egui::Context::default();
    tab.want(0);
    until(&mut tab, "the page", |t| t.raster(0).is_some());
    let a = tab.add_box(0, BOX_A);
    tab.read_boxes(&[a], &ctx);
    until(&mut tab, "the reading", |t| t.saved.boxes[0].is_read());
    assert!(settled_cells(&tab.saved.boxes[a]).is_empty(), "nothing is settled by reading");
    assert!(tab.relearn(a, &ctx).is_none(), "nothing to learn from");
    // One row settled gives only that row's cells.
    tab.saved.boxes[a].rows[3].accept();
    let cells = settled_cells(&tab.saved.boxes[a]);
    assert!(!cells.is_empty() && cells.iter().all(|c| c.0 == 3));
    // A row with characters put in is too long for the grid and gives nothing.
    let long = format!("{}{}", rows[4], "XXXXXXXXXXXXXXXXXXXX");
    tab.saved.boxes[a].rows[4].edit(&long);
    tab.saved.boxes[a].rows[4].accept();
    assert!(settled_cells(&tab.saved.boxes[a]).iter().all(|c| c.0 != 4));
}

#[test]
fn the_boxes_are_joined_into_a_program_and_checked_with_what_the_person_settled() {
    let (data, path) = write_pdf("program", &[blank(500, 700)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    for rows in [vec!["  10 PRINT \"HELLO\"", "  20 LET a=1 : LET b"], vec!["=2", "  30 GO TO 10"]] {
        let i = tab.add_box(0, BOX_A);
        tab.saved.boxes[i].columns = 20;
        tab.saved.boxes[i].rows = rows.iter().map(|r| Row::from_text(r, [0.0; 4], 100)).collect();
    }
    let text = tab.program_text();
    assert_eq!(text.lines().collect::<Vec<_>>(), ["  10 PRINT \"HELLO\"", "  20 LET a=1 : LET b=2", "  30 GO TO 10"]);
    assert!(tab.doubts().is_empty(), "{:?}", tab.doubts());
    // A character the reader wasn't sure of is a doubt until the person settles it.
    tab.saved.boxes[0].rows[0].cells[5].1 = 10;
    tab.changed();
    let doubts = tab.doubts();
    assert_eq!(doubts.len(), 1);
    assert_eq!((doubts[0].0, doubts[0].1, doubts[0].2), (0, 0, 5));
    tab.saved.boxes[0].rows[0].edit("  10 PRINT \"HELLO\"");
    tab.saved.boxes[0].rows[0].cells[5].3 = ACCEPTED;
    tab.changed();
    assert!(tab.doubts().is_empty());
    // A line the BASIC can't tokenise is a doubt that no settling of its characters takes away.
    tab.saved.boxes[1].rows[1].edit("  30 PRINT {AT 99}");
    tab.changed();
    let doubts = tab.doubts();
    assert_eq!(doubts.len(), 1, "{doubts:?}");
    assert_eq!(doubts[0].1, 1);
}

#[test]
fn boxes_are_moved_split_and_taken_away() {
    let (data, path) = write_pdf("boxes", &[blank(500, 700), blank(500, 700)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let a = tab.add_box(0, [0.0, 0.0, 0.9, 0.5]);
    tab.add_box(1, [0.1, 0.1, 0.4, 0.4]);
    tab.saved.boxes[a].title = "One".into();
    tab.split_box(a, 3);
    assert_eq!(tab.saved.boxes.len(), 4);
    assert!(tab.saved.boxes[0].rect.iter().zip([0.0, 0.0, 0.3, 0.5]).all(|(a, b)| (a - b).abs() < 1e-5));
    assert!((tab.saved.boxes[2].rect[2] - 0.9).abs() < 1e-6);
    assert!(tab.saved.boxes[..3].iter().all(|b| b.page == 0 && b.title == "One"), "each keeps its page");
    assert_eq!(tab.saved.boxes[3].page, 1);
    tab.move_box(3, 0);
    assert_eq!(tab.saved.boxes[0].page, 1);
    assert_eq!(tab.selected, Some(0));
    tab.remove_box(0);
    assert_eq!(tab.saved.boxes.len(), 3);
    tab.split_box(0, 9);
    assert_eq!(tab.saved.boxes.len(), 3, "a split into nine does nothing");
}

#[test]
fn a_blocks_listing_is_drawn_with_its_continuations_in_order() {
    let (data, path) = write_pdf("chain", &[blank(500, 700), blank(500, 700)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    tab.saved.prescan = vec![Some(vec![Block { rect: [0.1, 0.1, 0.4, 0.9], strength: 1.0 }, Block { rect: [0.5, 0.1, 0.9, 0.9], strength: 1.0 }]), Some(vec![Block { rect: [0.1, 0.2, 0.4, 0.8], strength: 1.0 }])];
    tab.saved.index = vec![
        IndexEntry { page: 1, block: 2, title: "Maze".into(), machine: "ZX Spectrum".into(), continues: None },
        IndexEntry { page: 2, block: 1, title: "Maze".into(), machine: "ZX Spectrum".into(), continues: Some((1, 2)) },
        IndexEntry { page: 1, block: 1, title: "Other".into(), machine: "ZX Spectrum".into(), continues: None },
    ];
    let ctx = egui::Context::default();
    // Asked from the second part, it starts at the first and goes on.
    tab.load_listing(1, 0, &ctx);
    assert_eq!(tab.saved.boxes.len(), 2);
    assert_eq!((tab.saved.boxes[0].page, tab.saved.boxes[0].rect[0], tab.saved.boxes[0].title.as_str()), (0, 0.5, "Maze"));
    assert_eq!(tab.saved.boxes[1].page, 1);
    assert_eq!(tab.view, View::Review);
    assert_eq!(tab.selected, Some(0));
}

/// A stand-in for the assistant: a shell command that prints a fenced reply whatever it's asked.
#[cfg(unix)]
#[test]
fn the_assistants_reading_stands_alone_or_beside_ours_with_the_differences_doubted() {
    let font = Font::spectrum();
    let rows = program_rows(12, 32, 3);
    let (data, path) = write_pdf("assistant", &[listing_page(&rows, &rows, &font, 2)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let ctx = egui::Context::default();
    // The reply is ours with one letter changed and one marked unreadable.
    let mut reply = rows.clone();
    reply[2] = reply[2].replacen('3', "8", 1);
    reply[5].replace_range(6..7, "\u{236F}");
    let script = format!("printf '```\\n{}\\n```\\n'", reply.join("\\n").replace('\'', "'\\''"));
    tab.ai = AiSetup { tool: Some(Tool::Claude), line: script, installed: true };
    tab.want(0);
    until(&mut tab, "the page", |t| t.raster(0).is_some());
    let a = tab.add_box(0, BOX_A);
    tab.read_with_assistant(a, false, &ctx);
    assert_eq!(tab.ai_runs.len(), 1);
    until(&mut tab, "the assistant", |t| t.ai_runs.is_empty());
    assert_eq!(tab.saved.boxes[a].how, "ai");
    assert_eq!(tab.saved.boxes[a].rows.len(), 12);
    assert_eq!(tab.saved.boxes[a].rows[5].cells[6].0, '?', "an unreadable character is a ? to settle");
    assert!(tab.doubts().iter().any(|d| d.1 == 5 && d.2 == 6));
    // Both: ours is read too, and where they differ is doubted.
    let b = tab.add_box(0, BOX_B);
    tab.read_with_assistant(b, true, &ctx);
    until(&mut tab, "both", |t| t.ai_runs.is_empty() && t.reading.is_empty() && t.saved.boxes[1].how == "both");
    let notes = &tab.saved.boxes[b].notes;
    assert!(notes.iter().any(|n| n.0 == 2), "{notes:?}");
    assert!(notes.iter().any(|n| n.0 == 5), "{notes:?}");
    assert!(tab.saved.boxes[b].rows[2].cells.iter().any(|c| c.1 <= 25 && c.3 == READ));
    // Without a tool installed it says so and starts nothing.
    tab.ai.installed = false;
    tab.read_with_assistant(a, false, &ctx);
    assert!(tab.ai_runs.is_empty() && tab.notice.contains("isn't installed"), "{}", tab.notice);
}

#[test]
fn the_machine_is_guessed_from_the_magazines_name() {
    assert_eq!(guess_machine("Sinclair Programs 17.pdf"), Some(Machine::Spectrum));
    assert_eq!(guess_machine("Your Spectrum 05"), Some(Machine::Spectrum));
    assert_eq!(guess_machine("Crash Issue 12"), Some(Machine::Spectrum));
    assert_eq!(guess_machine("ZZAP 64 issue 3"), Some(Machine::C64));
    assert_eq!(guess_machine("Commodore User"), Some(Machine::C64));
    assert_eq!(guess_machine("sp17.pdf"), None);
    let (data, path) = write_pdf("guess", &[blank(300, 300)]);
    let renamed = path.with_file_name("Zzap issue 3.pdf");
    std::fs::rename(&path, &renamed).unwrap();
    assert_eq!(PaperTab::open(&renamed, Some(&data)).unwrap().machine(), Machine::C64);
}

// ---------- The issue's contents ----------

struct Fake {
    tape_file: PathBuf,
    remembered: std::sync::Mutex<Vec<i64>>,
}

fn download(id: i64, kind: catalogue::FileKind, text: &str, fetchable: bool) -> catalogue::Download {
    catalogue::Download { id, entry: 1, kind, kind_text: text.into(), machine: None, size: None, md5: None, link: String::new(), url: None, name: format!("{text}.tap"), fetchable, refused: (!fetchable).then(|| "its owner doesn't allow it".to_string()), release: 0, year: None, demo: false, border: None, comments: None }
}

fn entry(id: i64, title: &str, downloads: Vec<catalogue::Download>) -> catalogue::Entry {
    catalogue::Entry {
        source: "fake",
        id,
        title: title.into(),
        machine: Some("ZX Spectrum 48K".into()),
        machines: vec!["zx-spectrum"],
        year: Some(1984),
        genre: None,
        players: None,
        language: None,
        availability: catalogue::Availability { status: catalogue::Status::Available, text: String::new() },
        authors: Vec::new(),
        releases: Vec::new(),
        aliases: Vec::new(),
        downloads,
        references: Vec::new(),
        relations: Vec::new(),
        remakes: Vec::new(),
        notes: Vec::new(),
    }
}

fn issue(id: i64) -> Issue {
    Issue { source: "fake", id, magazine_id: 1, magazine: "Test Programs".into(), number: Some(17), volume: None, year: Some(1984), month: Some(3), day: None, special: None, supplement: None, cover_page: 1, pdf: None, translation: None, page_pattern: None, files: Vec::new() }
}

impl Source for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn name(&self) -> &'static str {
        "Fake"
    }
    fn credit(&self) -> String {
        String::new()
    }
    fn machines(&self) -> &'static [&'static str] {
        &["zx-spectrum"]
    }
    fn installed(&self) -> bool {
        true
    }
    fn fetch_or_update(&self, _: &catalogue::Progress) -> Result<(), String> {
        Ok(())
    }
    fn search(&self, _: &catalogue::Query) -> Result<Vec<catalogue::Hit>, String> {
        Ok(Vec::new())
    }
    fn entry(&self, _: i64) -> Result<Option<catalogue::Entry>, String> {
        Ok(None)
    }
    fn label(&self, _: i64) -> Result<Option<catalogue::Label>, String> {
        Ok(None)
    }
    fn recognise(&self, _: &[u8], _: &str) -> Result<Vec<catalogue::Hit>, String> {
        Ok(Vec::new())
    }
    fn fetch_file(&self, download: &catalogue::Download, _: &catalogue::Progress) -> Result<PathBuf, String> {
        assert!(download.fetchable);
        Ok(self.tape_file.clone())
    }
    fn issue(&self, id: i64) -> Result<Option<Issue>, String> {
        Ok(Some(issue(id)))
    }
    fn find_issue(&self, magazine: &str, number: Option<i32>, _: Option<i32>, _: Option<u32>) -> Result<Vec<Issue>, String> {
        Ok(if magazine.to_lowercase().contains("test") && number == Some(17) { vec![issue(77)] } else { Vec::new() })
    }
    fn type_ins(&self, issue: i64) -> Result<Vec<catalogue::TypeIn>, String> {
        assert_eq!(issue, 77);
        Ok(vec![
            catalogue::TypeIn { page: 56, kind: "Type-in".into(), entry: entry(1, "Arena Of Test", vec![download(1, catalogue::FileKind::Tape, "Tape image", true), download(2, catalogue::FileKind::Tape, "Typed-in tape image", true), download(3, catalogue::FileKind::LoadingScreen, "Loading screen", true)]) },
            catalogue::TypeIn { page: 60, kind: "Type-in".into(), entry: entry(2, "Not Typed In", vec![download(4, catalogue::FileKind::LoadingScreen, "Loading screen", true)]) },
            catalogue::TypeIn { page: 61, kind: "Type-in".into(), entry: entry(3, "Denied", vec![download(5, catalogue::FileKind::Tape, "Tape image", false)]) },
        ])
    }
    fn recognise_issue(&self, bytes: &[u8]) -> Result<Option<Issue>, String> {
        // It knows this PDF once it's been told.
        Ok(self.remembered.lock().unwrap().first().filter(|_| !bytes.is_empty()).map(|id| issue(*id)))
    }
    fn remember_issue(&self, _: &[u8], id: i64) -> Result<(), String> {
        self.remembered.lock().unwrap().push(id);
        Ok(())
    }
}

#[test]
fn the_issue_is_found_confirmed_remembered_and_its_type_ins_listed_with_load() {
    let (data, path) = write_pdf("issue", &blanks(3));
    let tape = data.join("typed.tap");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(&tape, b"tape").unwrap();
    let fake = Arc::new(Fake { tape_file: tape.clone(), remembered: std::sync::Mutex::new(Vec::new()) });
    let sources: Vec<Arc<dyn Source>> = vec![fake.clone()];
    let ctx = egui::Context::default();
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    tab.sources = Some(sources.clone());
    // Not known yet: the person says which issue.
    tab.start_issue(&ctx);
    until(&mut tab, "the lookup", |t| t.contents.recognise.is_none());
    assert!(tab.contents.message.contains("isn't a magazine Limoniter knows"), "{}", tab.contents.message);
    tab.contents.magazine = "test programs".into();
    tab.contents.number = "17".into();
    tab.search_issue(&ctx);
    until(&mut tab, "the search", |t| t.contents.find.is_none());
    assert_eq!(tab.contents.candidates.len(), 1);
    let found = tab.contents.candidates[0].clone();
    assert_eq!(issue_name(&found), "Test Programs 17, March 1984");
    tab.confirm_issue(found, &ctx);
    until(&mut tab, "the type-ins", |t| t.contents.type_ins_job.is_none() && !t.contents.type_ins.is_empty());
    assert_eq!(tab.contents.type_ins.len(), 3);
    assert_eq!(tab.saved.issue.as_ref().map(|i| i.id), Some(77));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(*fake.remembered.lock().unwrap(), [77], "the PDF is remembered as the issue");
    // LOAD fetches ZXDB's typed-in tape (never the other tape), by hand here, and hands it to the window.
    assert_eq!(best_tape(&tab.contents.type_ins[0].entry.downloads).map(|d| d.id), Some(2));
    tab.load_type_in(0);
    until(&mut tab, "the fetch", |t| t.pending_open.is_some());
    assert_eq!(tab.pending_open.take(), Some(tape));
    // One with no tape says why not, and fetches nothing.
    tab.load_type_in(1);
    assert!(tab.contents.fetch.is_none() && tab.contents.message.contains("no typed-in tape"), "{}", tab.contents.message);
    tab.load_type_in(2);
    assert!(tab.contents.fetch.is_none() && tab.contents.message.contains("can't be fetched"), "{}", tab.contents.message);
    // Reopened, the issue is remembered and its type-ins come back without asking again.
    tab.save();
    let mut again = PaperTab::open(&path, Some(&data)).unwrap();
    again.sources = Some(sources);
    again.start_issue(&ctx);
    until(&mut again, "the type-ins again", |t| !t.contents.type_ins.is_empty());
    assert_eq!(again.contents.issue.as_ref().map(|i| i.id), Some(77));
    assert!(again.contents.recognise.is_none());
}

#[test]
fn without_zxdb_the_contents_say_so() {
    let (data, path) = write_pdf("nozxdb", &[blank(300, 400)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    tab.sources = Some(Vec::new());
    tab.start_issue(&egui::Context::default());
    assert!(tab.contents.message.contains("ZXDB isn't on this computer"));
}

#[test]
fn the_pages_to_index_are_those_the_prescan_marked_and_the_cost_is_said() {
    let (data, path) = write_pdf("estimate", &blanks(9));
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let block = || Some(vec![Block { rect: [0.1, 0.1, 0.5, 0.5], strength: 1.0 }]);
    tab.saved.prescan = vec![None, block(), Some(Vec::new()), block(), block(), block(), block(), block(), None];
    assert_eq!(tab.pages_to_index(), [1, 3, 4, 5, 6, 7]);
    assert!(tab.index_estimate().contains("6 picture(s)") && tab.index_estimate().contains("2 run(s)"), "{}", tab.index_estimate());
    tab.saved.indexed = vec![1, 3];
    assert_eq!(tab.pages_to_index(), [4, 5, 6, 7]);
    assert_eq!(tab.listed_blocks().len(), 6);
}

/// Program lines (as `number text`) that match the tape's, spaces left out: how many, of how many.
fn lines_like_the_tape(program: &str, tape: &str) -> (usize, usize) {
    let key = |line: &str| -> Option<(u32, String)> {
        let number: String = line.trim_start().chars().take_while(char::is_ascii_digit).collect();
        Some((number.parse().ok()?, line.trim_start()[number.len()..].chars().filter(|c| !c.is_whitespace()).collect()))
    };
    let tape: Vec<(u32, String)> = tape.lines().filter_map(key).collect();
    let mut right = 0;
    let mut total = 0;
    for (number, text) in program.lines().filter_map(key) {
        total += 1;
        right += usize::from(tape.iter().any(|(n, t)| *n == number && *t == text));
    }
    (right, total)
}

/// The magazine scan (`LIMONITER_PAPER`), page 57: Arena of Vulcan read, settled and learnt from, as the person
/// would. With the scratch folder's transcriptions of boxes A and C (`LIMONITER_PAPER_TRUTH`: a folder holding
/// `truth-A.txt` and `truth-C.txt`, and `tap-listing.txt`, ZXDB's typed-in tape as a listing), it says how many
/// characters were right before and after the print was learnt, and how many program lines match the tape.
#[test]
#[ignore]
fn arena_of_vulcan_is_read_settled_and_learnt() {
    let (Ok(pdf), Ok(truth)) = (std::env::var("LIMONITER_PAPER"), std::env::var("LIMONITER_PAPER_TRUTH")) else { return };
    let read = |name: &str| -> Vec<String> { std::fs::read_to_string(format!("{truth}/truth-{name}.txt")).unwrap().lines().map(str::to_string).collect() };
    let (truth_a, truth_c) = (read("A"), read("C"));
    let tape = std::fs::read_to_string(format!("{truth}/tap-listing.txt")).unwrap_or_default();
    let data = folder("arena").join("data");
    let mut tab = PaperTab::open(Path::new(&pdf), Some(&data)).unwrap();
    let ctx = egui::Context::default();
    let page = 56;
    tab.want(page);
    until(&mut tab, "the page", |t| t.raster(page).is_some());
    let raster = tab.raster(page).unwrap();
    let (w, h) = (raster.width as f32, raster.height as f32);
    let frac = |r: [u32; 4]| [r[0] as f32 / w, r[1] as f32 / h, r[2] as f32 / w, r[3] as f32 / h];
    let boxes = [("A", [334, 132, 603, 712]), ("B", [603, 132, 875, 712]), ("C", [49, 1018, 320, 1313]), ("D", [320, 1018, 600, 1313]), ("E", [600, 1018, 875, 1313])];
    let at: Vec<usize> = boxes.iter().map(|(_, r)| tab.add_box(page, frac(*r))).collect();
    tab.read_boxes(&at, &ctx);
    until(&mut tab, "the readings", |t| t.saved.boxes.iter().all(|b| b.is_read()));
    let (a, c) = (at[0], at[2]);
    let (a0, a_total) = right_characters(&tab, a, &truth_a);
    let (c0, c_total) = right_characters(&tab, c, &truth_c);
    let before = tab.program_text();
    eprintln!("BEFORE: box A {a0}/{a_total} ({:.1}%), box C {c0}/{c_total} ({:.1}%); doubts {}", 100.0 * a0 as f64 / a_total as f64, 100.0 * c0 as f64 / c_total as f64, tab.doubts().len());
    eprintln!("BEFORE: program lines like the tape's {:?}", lines_like_the_tape(&before, &tape));
    // Box A reviewed: the person puts every wrong character right and accepts the rest.
    for (r, text) in truth_a.iter().enumerate() {
        if let Some(row) = tab.saved.boxes[a].rows.get_mut(r) {
            row.edit(text);
            row.accept();
        }
    }
    tab.changed();
    let said = tab.relearn(a, &ctx).expect("learns from A");
    eprintln!("{said}");
    until(&mut tab, "the readings again", |t| t.reading.is_empty());
    let (c1, _) = right_characters(&tab, c, &truth_c);
    eprintln!("AFTER learning from A: box C {c1}/{c_total} ({:.1}%)", 100.0 * c1 as f64 / c_total as f64);
    assert!(c1 > c0, "learning from A should help C");
    // Then C is reviewed too, and the others are read again with both.
    for (r, text) in truth_c.iter().enumerate() {
        if let Some(row) = tab.saved.boxes[c].rows.get_mut(r) {
            row.edit(text);
            row.accept();
        }
    }
    tab.changed();
    tab.relearn(c, &ctx).expect("learns from C");
    until(&mut tab, "the readings once more", |t| t.reading.is_empty());
    let after = tab.program_text();
    eprintln!("AFTER A and C settled: program lines like the tape's {:?}; {} doubts left", lines_like_the_tape(&after, &tape), tab.doubts().len());
    eprintln!("learnt {} characters from {} cells", tab.saved.learnt.len(), tab.saved.learnt.iter().map(|l| l.count).sum::<u32>());
}

/// Makes a data folder for looking at the Paper tab by hand (screenshots): ZXDB converted from its zip in
/// `LIMONITER_ZXDB_ZIP` into `<LIMONITER_PAPER_DATA>/limoniter/zxdb`, and the magazine PDF (`LIMONITER_PAPER`)
/// remembered as the issue ZXDB lists as Sinclair Programs 17. Never run with the person's own data folder.
#[test]
#[ignore]
fn make_a_zxdb_data_folder_with_the_magazine_remembered() {
    let (Ok(zip), Ok(out), Ok(pdf)) = (std::env::var("LIMONITER_ZXDB_ZIP"), std::env::var("LIMONITER_PAPER_DATA"), std::env::var("LIMONITER_PAPER")) else { return };
    let folder = Path::new(&out).join("limoniter").join("zxdb");
    std::fs::create_dir_all(&folder).unwrap();
    let progress = catalogue::Progress::default();
    let target = crate::zxdb::database_path(&folder);
    crate::zxdb_import::convert_zip(Path::new(&zip), &target, &crate::zxdb_import::Kept::default(), &progress).unwrap();
    let db = crate::zxdb::Db::open(&folder).unwrap();
    let issues = db.find_issue("Sinclair Programs", Some(17), Some(1984), Some(3)).unwrap();
    let issue = issues.first().expect("Sinclair Programs 17 is in ZXDB");
    eprintln!("found {} (id {}), pdf {:?}", issue_name(issue), issue.id, issue.pdf);
    db.remember_issue(&std::fs::read(pdf).unwrap(), issue.id).unwrap();
    let type_ins = db.type_ins(issue.id).unwrap();
    for t in &type_ins {
        eprintln!("page {}: {} ({} downloads)", t.page, t.entry.title, t.entry.downloads.len());
    }
}

/// A row as a worn print reads it: each character with its look-alikes as choices (as the reader keeps them).
fn row_with_choices(text: &str, alike: &[(char, char)]) -> Row {
    let mut row = Row::from_text(text, [0.0; 4], 40);
    row.choices = text.chars().map(|c| std::iter::once((c, 0)).chain(alike.iter().filter(|a| a.0 == c).map(|a| (a.1, 3))).collect()).collect();
    row
}

#[test]
fn the_basics_check_puts_right_what_it_must_and_the_person_still_has_the_last_word() {
    let (data, path) = write_pdf("fixes", &[blank(500, 700)]);
    let mut tab = PaperTab::open(&path, Some(&data)).unwrap();
    let alike = [('S', '5'), ('l', '1'), ('\'', ':'), ('W', 'O')];
    let i = tab.add_box(0, BOX_A);
    tab.saved.boxes[i].columns = 32;
    tab.saved.boxes[i].rows = vec![row_with_choices("   S BORDER 1' CLS", &alike), row_with_choices("  l0 GW TO 5", &alike)];
    tab.correct();
    let b = &tab.saved.boxes[i];
    assert_eq!(b.rows.iter().map(Row::text).collect::<Vec<_>>(), ["   5 BORDER 1: CLS", "  10 GO TO 5"]);
    // What was read is kept beside what it was made, with why, and it's not settled: nothing is learnt from it yet.
    assert_eq!(b.rows[0].cells[3], ('5', 40, 'S', CORRECTED));
    assert!(b.fixes.iter().any(|f| f.0 == 0 && f.1 == 3 && f.2.contains("line number")), "{:?}", b.fixes);
    assert!(!b.reviewed());
    let reading = b.reading();
    assert_eq!(reading.lines[0].chars[3].was, Some('S'));
    // The doubts say what was read (the reader wasn't sure of it).
    tab.changed();
    let doubts = tab.doubts();
    assert!(doubts.iter().any(|d| d.1 == 0 && d.2 == 3 && d.3.contains("'S'")), "{doubts:?}");
    // The person types over the line number: theirs stays, whatever the check says when it runs again.
    tab.saved.boxes[i].rows[0].edit("   7 BORDER 1: CLS");
    assert_eq!(tab.saved.boxes[i].rows[0].choices.len(), tab.saved.boxes[i].rows[0].cells.len(), "choices stay with their cells");
    tab.correct();
    assert_eq!(tab.saved.boxes[i].rows[0].text(), "   7 BORDER 1: CLS");
    assert_eq!(tab.saved.boxes[i].rows[0].cells[3].3, FIXED);
    // Accepting a row settles what the check made of it, which can then be learnt from.
    tab.saved.boxes[i].rows[1].accept();
    assert_eq!(tab.saved.boxes[i].rows[1].cells[2], ('1', 40, 'l', ACCEPTED));
    assert!(settled(tab.saved.boxes[i].rows[1].cells[2].3) && !settled(CORRECTED));
    // A row the check had changed, read again as it was, goes back to what was read where nothing needs changing.
    let mut row = row_with_choices("  20 PRINT a", &alike);
    row.cells[11] = ('b', 40, 'a', CORRECTED);
    row.take_fixes(&"  20 PRINT a".chars().collect::<Vec<_>>());
    assert_eq!(row.cells[11].0, 'a');
    assert_eq!(row.cells[11].3, READ);
    // Kept with the PDF, and coming back.
    tab.save();
    let again = PaperTab::open(&path, Some(&data)).unwrap();
    assert_eq!(again.saved.boxes[i].rows[1].choices, tab.saved.boxes[i].rows[1].choices);
    assert_eq!(again.saved.boxes[i].fixes, tab.saved.boxes[i].fixes);
}

/// Letters of a keyword read as they are, and the space LIST prints after one, are what the BASIC needs: they're no
/// doubt however unsure the reader was. A variable read unsurely still is; and what a check changes is no longer
/// confirmed.
#[test]
fn what_the_basic_needs_read_as_it_is_is_no_doubt() {
    let text = "  10 PRINT x";
    let row = |text: &str| Row { cells: text.chars().map(|c| (c, 30, '\0', READ)).collect(), rect: [0.0; 4], choices: text.chars().map(|c| vec![(c, 0)]).collect() };
    let mut boxes = vec![Box_ { rows: vec![row(text)], columns: 32, ..Box_::default() }];
    correct_boxes(&mut boxes, Machine::Spectrum);
    let cells = &boxes[0].rows[0].cells;
    let at = |k: usize| cells[k].3;
    assert!((5..10).all(|k| at(k) == CONFIRMED), "PRINT: {cells:?}");
    assert_eq!(at(10), CONFIRMED, "the space after PRINT");
    assert_eq!(at(11), READ, "the variable");
    let reading = boxes[0].reading();
    assert!(reading.lines[0].chars[6].sure >= 1.0 && reading.lines[0].chars[11].sure < crate::paper_read::DOUBT);
    let doubts = paper_check::check(&[reading], Machine::Spectrum).doubts;
    assert!(doubts.iter().all(|d| d.column == 11 || d.column < 5), "{doubts:?}");
    // Read otherwise, the BASIC puts it right instead: corrected, not confirmed.
    let mut boxes = vec![Box_ { rows: vec![row("  10 PR1NT x")], columns: 32, ..Box_::default() }];
    boxes[0].rows[0].choices[7] = vec![('1', 0), ('I', 1)];
    correct_boxes(&mut boxes, Machine::Spectrum);
    assert_eq!(boxes[0].rows[0].cells[7], ('I', 30, '1', CORRECTED));
}
