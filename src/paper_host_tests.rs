//! The window's side of the Paper tab: a PDF opening in it, the program made from it opening as a listing that F9
//! runs, a fetched tape opening, and the way back to the PDF's own bytes.

use super::super::tests::{app_with, draw};
use super::*;
use crate::paper_prescan::tests::{blank, draw_text, program_rows};
use crate::paper_tab::tests::pdf_of;

fn magazine(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("paper-host").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut page = blank(1000, 1400);
    draw_text(&mut page, &crate::paper_read::Font::spectrum(), 60, 100, &program_rows(20, 32, 2), 2, &|_, _| 8);
    let path = dir.join("Test Magazine 1.pdf");
    std::fs::write(&path, pdf_of(&[page, blank(1000, 1400)])).unwrap();
    path
}

fn frames(app: &mut Limoniter, ctx: &Context, until: impl Fn(&Limoniter) -> bool) {
    for _ in 0..600 {
        draw(app, ctx, Vec::new());
        if until(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

fn tab(app: &mut Limoniter) -> &mut PaperTab {
    app.docs[app.active].paper.as_mut().expect("the Paper tab is in front")
}

#[test]
fn a_pdf_opens_in_the_paper_tab_and_its_pages_are_drawn_without_stopping_the_window() {
    let (mut app, ctx) = app_with("");
    let path = magazine("opens");
    assert!(app.open_path(&path));
    assert!(app.docs[app.active].paper.is_some(), "the tab, not hex");
    assert_eq!(tab(&mut app).pages, 2);
    // Every frame returns at once; the page arrives when it's drawn.
    frames(&mut app, &ctx, |app| app.docs[app.active].paper.as_ref().is_some_and(|t| t.raster(0).is_some() && t.thumbs.len() == 2));
    // Opened again, it's the same tab, brought to a page.
    assert!(app.open_paper_at(&path, 1));
    assert_eq!(app.docs.iter().filter(|d| d.paper.is_some()).count(), 1);
    assert_eq!(tab(&mut app).page, 1);
}

#[test]
fn show_as_hex_leaves_the_tab_for_the_bytes_and_opening_again_brings_it_back() {
    let (mut app, ctx) = app_with("");
    let path = magazine("hex");
    assert!(app.open_path(&path));
    super::super::tests::command(&mut app, &ctx, Command::ToggleHex);
    assert!(app.docs[app.active].paper.is_none());
    assert!(app.docs[app.active].hex_mode, "the PDF's own bytes");
    draw(&mut app, &ctx, Vec::new());
    assert!(app.open_paper_at(&path, 0));
    assert!(app.docs[app.active].paper.is_some());
    assert_eq!(app.docs.len(), 1, "the same tab");
}

#[test]
fn the_program_made_from_paper_opens_as_a_spectrum_listing_that_runs() {
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("run_on=spectrum48\u{1}Built-in Spectrum\n");
    app.paper_make_program("  10 LET a=1\n  20 PRINT a\n  30 GO TO 20", PaperMachine::Spectrum, "Test Magazine 1.pdf", 0);
    assert_eq!(app.docs[app.active].listing_of.as_ref().map(|l| (l.0, l.1.as_str())), Some((basic::Machine::Spectrum, "Test Magazine 1")));
    assert_eq!(app.docs[app.active].text.line_count(), 3);
    assert!(app.print_status.contains("F9"));
    app.doc().update_syntax();
    app.assembly_tick();
    app.run_on_target(run_host::Target::BuiltIn);
    assert_eq!(app.running.sessions.len(), 1, "F9 runs it in the built-in Spectrum: {:?}", app.script_output);
    draw(&mut app, &ctx, Vec::new());
    app.stop_all_sessions();
    // With doubts left it says so; with nothing read it says there's nothing to make.
    app.paper_make_program("  10 CLS", PaperMachine::Spectrum, "x.pdf", 3);
    assert!(app.print_status.contains("3 doubt"), "{}", app.print_status);
    app.paper_make_program("  \n", PaperMachine::Spectrum, "x.pdf", 0);
    assert!(matches!(app.dialog, Dialog::Message { .. }));
}

#[test]
fn a_commodore_listing_is_made_for_the_c64() {
    crate::highlight::load_now();
    let (mut app, _ctx) = app_with("");
    app.paper_make_program("10 PRINT \"HI\"\n20 GOTO 10", PaperMachine::C64, "Compute.pdf", 0);
    assert_eq!(app.docs[app.active].listing_of.as_ref().map(|l| l.0), Some(basic::Machine::Commodore(basic::CbmMachine::C64)));
}

#[test]
fn a_fetched_tape_is_opened_in_a_tab() {
    let (mut app, ctx) = app_with("");
    let path = magazine("tape");
    assert!(app.open_path(&path));
    let before = app.docs.len();
    let tape = path.with_file_name("typed.tap");
    std::fs::write(&tape, crate::basic::spectrum_tape(&basic::tokenise_spectrum(&["10 PRINT 1"], basic::ZxDialect::Spectrum).unwrap(), "typed", None)).unwrap();
    tab(&mut app).pending_open = Some(tape.clone());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.docs.len(), before + 1, "the tape opens beside the page");
    assert!(app.docs[app.active].path.as_deref() == Some(tape.as_path()));
}

#[test]
fn the_tab_is_given_the_assistant_the_person_chose() {
    let (mut app, ctx) = app_with("assistant_tool=codex\n");
    let path = magazine("assistant");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, Vec::new());
    let ai = tab(&mut app).ai.clone();
    assert_eq!(ai.tool, Some(paper_ai::Tool::Codex));
    assert!(ai.line.starts_with("codex exec"));
}

#[test]
fn a_pdf_that_cant_be_opened_is_said_so_and_nothing_opens() {
    let (mut app, _ctx) = app_with("");
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("paper-host").join("bad");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("broken.pdf");
    std::fs::write(&path, b"%PDF-1.4\nnothing in here\n").unwrap();
    assert!(app.open_path(&path), "it opens as the file it is");
    assert!(app.docs.iter().all(|d| d.paper.is_none()));
    assert_eq!(app.docs.len(), 1, "once, not twice");
}

#[test]
fn pictures_chosen_together_open_as_one_set_of_pages_and_a_lone_pdf_opens_as_it_is() {
    let (mut app, ctx) = app_with("");
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("paper-host").join("pictures");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let make = |name: &str| {
        let path = dir.join(name);
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 40, 40);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&[200u8; 40 * 40]).unwrap();
        }
        std::fs::write(&path, out).unwrap();
        path
    };
    // Chosen in any order, they're the pages in the order their names sort.
    let (b, a) = (make("page-2.png"), make("page-1.png"));
    app.load_paper_files(vec![b, a]);
    assert_eq!(tab(&mut app).pages, 2);
    assert!(app.docs[app.active].name().contains("page-1 (2 pictures)"), "{}", app.docs[app.active].name());
    draw(&mut app, &ctx, Vec::new());
    // A PDF chosen alone is opened as it is.
    let pdf = magazine("alone");
    app.load_paper_files(vec![pdf.clone()]);
    assert_eq!(app.docs[app.active].path.as_deref(), Some(pdf.as_path()));
    // Nothing that is a picture, and nothing happens but a word.
    let before = app.docs.len();
    app.load_paper_files(vec![dir.join("notes.txt"), dir.join("more.txt")]);
    assert_eq!(app.docs.len(), before);
    assert!(matches!(app.dialog, Dialog::Message { .. }));
}

/// Where a piece of text was last drawn in a frame, given events for that frame.
fn frame_finding(app: &mut Limoniter, ctx: &Context, wanted: &str, events: Vec<egui::Event>) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, wanted: &str, out: &mut Option<egui::Pos2>) {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == wanted => *out = Some(t.pos + t.galley.rect.center().to_vec2()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, wanted, out)),
            _ => {}
        }
    }
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let mut out = None;
    output.shapes.iter().for_each(|c| walk(&c.shape, wanted, &mut out));
    out
}

#[test]
fn a_box_is_taken_away_by_its_cross_in_the_list_and_by_delete_when_selected() {
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&magazine("delete")));
    for n in 0..3 {
        tab(&mut app).add_box(0, [0.1, 0.1 + n as f32 * 0.2, 0.5, 0.25 + n as f32 * 0.2]);
    }
    // The last box's ×: 0.23's first preview drew the list's rows as drag sources over their buttons, which took the click.
    let cross = frame_finding(&mut app, &ctx, "\u{2715}", Vec::new()).expect("each box has its ×");
    let press = |pressed| egui::Event::PointerButton { pos: cross, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    frame_finding(&mut app, &ctx, "", vec![egui::Event::PointerMoved(cross), press(true)]);
    frame_finding(&mut app, &ctx, "", vec![press(false)]);
    frame_finding(&mut app, &ctx, "", Vec::new());
    assert_eq!(tab(&mut app).saved.boxes.len(), 2, "the × took one away");
    // Selected, Delete takes it away; and nothing else is taken with it.
    tab(&mut app).selected = Some(1);
    let key = egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    frame_finding(&mut app, &ctx, "", vec![key]);
    assert_eq!(tab(&mut app).saved.boxes.len(), 1, "Delete took the selected one away");
    assert!(app.docs[app.active].paper.is_some(), "the tab stays");
}
