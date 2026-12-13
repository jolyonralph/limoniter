//! The panel, an entry's tab and the quiet help elsewhere, in the window, against a made-up catalogue: nothing here
//! reaches the web or the person's own data folder.

use super::super::tests::{app_with, command, draw};
use super::*;
use crate::catalogue_entry::tests::{entry, program};
use crate::catalogue_panel::tests::{Fake, dir, hit, screen};
use crate::catalogue::{Label, Status};
use std::time::Duration;

fn app(tag: &str) -> (Limoniter, Context, Arc<Fake>) {
    let (mut app, ctx) = app_with("");
    let mut fake = Fake::new("zxdb", tag, vec![hit("zxdb", 3012, "Manic Miner", 1983, true), hit("zxdb", 2590, "Jet Set Willy", 1984, true)]);
    fake.entries = vec![entry("zxdb", 3012, "Manic Miner", Status::Denied, vec![program(1, "ManicMiner.tap.zip", false), screen(2)]), entry("zxdb", 2590, "Jet Set Willy", Status::Available, vec![program(3, "JSW.tap", true)])];
    fake.labels = vec![Label { source: "zxdb", id: 7, name: "Matthew Smith".into(), kind: None, country: None, wikipedia: None, site: None, works: Vec::new() }];
    let fake = Arc::new(fake);
    app.catalogue.sources = Some(vec![fake.clone()]);
    (app, ctx, fake)
}

fn painted(ctx: &Context, app: &mut Limoniter) -> String {
    fn walk(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                out.push_str(text.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    let full = draw(app, ctx, Vec::new());
    full.shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

fn settle(app: &mut Limoniter, ctx: &Context) -> String {
    let mut text = String::new();
    for _ in 0..200 {
        text = painted(ctx, app);
        std::thread::sleep(Duration::from_millis(10));
    }
    text
}

#[test]
fn the_menu_opens_the_panel_ready_to_search_and_zxdb_alone_when_asked() {
    let (mut app, ctx, _) = app("menu");
    assert!(!app.panels.catalogue);
    command(&mut app, &ctx, Command::CatalogueSearch);
    assert!(app.panels.catalogue);
    let state = app.catalogue.panel.as_ref().unwrap();
    assert!(state.focus_search && state.filters.source.is_none());
    command(&mut app, &ctx, Command::CatalogueSearchZxdb);
    assert_eq!(app.catalogue.panel.as_ref().unwrap().filters.source, Some("zxdb"));
    // It's among the panels, saved with the layout, and in the command box by its words.
    assert!(app.panels.open_ones().contains("catalogue_panel=true"));
    let mut panels = crate::panels::Panels::default();
    panels.read_settings("catalogue_panel=true\n");
    assert!(panels.catalogue);
    let found: Vec<String> = menus::every_command().into_iter().filter(|f| matches!(f.command, Command::CatalogueSearch | Command::CatalogueSearchZxdb)).map(|f| f.path.to_string()).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|p| p.contains("Software catalogue") && p.contains("ZXDB")));
}

#[test]
fn the_panel_searches_as_you_type_and_shows_what_it_found_with_its_credit() {
    let (mut app, ctx, _) = app("panel");
    app.panels.catalogue = true;
    command(&mut app, &ctx, Command::CatalogueSearch);
    assert!(settle(&mut app, &ctx).contains("Type a title"), "asks for words first");
    app.catalogue.panel.as_mut().unwrap().query = "manic".into();
    let text = settle(&mut app, &ctx);
    assert!(text.contains("Manic Miner") && !text.contains("Jet Set Willy"), "{text}");
    assert!(text.contains("1983 \u{B7} Bug-Byte \u{B7} ZX-Spectrum 48K \u{B7} Fakedb"), "{text}");
    assert!(text.contains("From Fakedb, made up"), "the credit at the foot");
    assert!(text.contains("not to be given away") || text.contains("1 found"), "{text}");
}

#[test]
fn with_nothing_fetched_the_panel_offers_each_source_with_its_size() {
    let (mut app, ctx, fake) = app("offer");
    fake.here.store(false, std::sync::atomic::Ordering::SeqCst);
    command(&mut app, &ctx, Command::CatalogueSearch);
    let text = painted(&ctx, &mut app);
    assert!(text.contains("Get Fakedb, 27 MB"), "{text}");
    assert!(text.contains("From Fakedb, made up") || text.contains("Fakedb"), "{text}");
}

#[test]
fn an_entry_opens_in_a_tab_once_and_shows_its_page_with_nothing_to_fetch_for_a_denied_program() {
    let (mut app, ctx, _) = app("tab");
    app.open_catalogue_entry("zxdb", 3012, "Manic Miner");
    let first = app.active;
    assert!(app.docs[first].catalogue.is_some());
    assert_eq!(app.docs[first].name(), "Manic Miner");
    app.open_catalogue_entry("zxdb", 2590, "Jet Set Willy");
    assert_eq!(app.docs.iter().filter(|d| d.catalogue.is_some()).count(), 2);
    app.open_catalogue_entry("zxdb", 3012, "Manic Miner");
    assert_eq!(app.active, first, "the tab already open comes to the front");
    assert_eq!(app.docs.iter().filter(|d| d.catalogue.is_some()).count(), 2);
    let text = settle(&mut app, &ctx);
    assert!(text.contains("Manic Miner") && text.contains("Matthew Smith") && text.contains("Bug-Byte"), "{text}");
    assert!(text.contains("Distribution denied - still for sale"), "{text}");
    assert!(text.contains("Its owner doesn't allow it to be given away."), "why, in place of buttons: {text}");
    assert!(text.contains("From Fakedb, made up"), "the credit on the entry page too");
    assert!(!text.lines().any(|l| l == "Run"), "no Run for a program that mayn't be fetched: {text}");
    assert!(!app.docs[first].is_modified() && !app.docs[first].is_blank());
}

#[test]
fn a_free_programs_page_offers_open_and_run_and_opening_a_tape_opens_a_tab() {
    let (mut app, ctx, fake) = app("free");
    app.open_catalogue_entry("zxdb", 2590, "Jet Set Willy");
    let text = settle(&mut app, &ctx);
    assert!(text.lines().any(|l| l == "Open") && text.lines().any(|l| l == "Run"), "{text}");
    // The fetch is what the page does for Open; a tape it fetched opens like any file.
    let index = app.active;
    let tab = app.docs[index].catalogue.as_mut().unwrap();
    let tape = program(3, "JSW.tap", true);
    tab.page.fetch(tape, Then::Open);
    for _ in 0..300 {
        draw(&mut app, &ctx, Vec::new());
        if app.docs.iter().any(|d| d.path.as_deref().is_some_and(|p| p.ends_with("JSW.tap"))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.docs.iter().any(|d| d.path.as_deref().is_some_and(|p| p.ends_with("JSW.tap"))), "opened in a tab");
    assert_eq!(*fake.fetched.lock().unwrap(), [3]);
}

#[test]
fn programs_run_where_their_machine_runs_inside_limoniter() {
    use crate::running::{Format, Machine, Runnable};
    let (app, _, _) = app("target");
    let run = |machine, format, name: &str, bytes: Vec<u8>| Runnable { machine, format, name: name.into(), bytes: Arc::new(bytes) };
    let tape = crate::zxdb::tests::tape_with(&["JSW"]);
    assert_eq!(app.catalogue_target(&run(Machine::Spectrum48, Format::Tap, "a.tap", tape.clone())), Some(run_host::Target::BuiltIn));
    assert_eq!(app.catalogue_target(&run(Machine::C64, Format::Prg, "a.prg", vec![1, 8, 0, 0])), None, "other machines ask where");
}

#[test]
fn an_issues_pdf_opens_through_the_one_function_the_paper_tab_will_change() {
    let (mut app, _, _) = app("pdf");
    let folder = dir("pdf-open");
    let pdf = folder.join("Sinclair User 7.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n%%EOF\n").unwrap();
    app.open_issue_pdf(&pdf, Some(12));
    assert!(app.docs.iter().any(|d| d.path.as_deref().is_some_and(|p| p.ends_with("Sinclair User 7.pdf"))));
}

#[test]
fn an_open_tape_a_catalogue_knows_says_so_above_it_without_slowing_the_open() {
    let (mut app, ctx, _) = app("note");
    let folder = dir("note");
    let tape = folder.join("mm.tap");
    std::fs::write(&tape, crate::zxdb::tests::tape_with(&["MANIC"])).unwrap();
    // The fake knows only files that start KNOWN: this one's a real tape, which it doesn't know.
    app.open_path(&tape);
    let text = settle(&mut app, &ctx);
    assert!(!text.contains("in Fakedb"), "{text}");
    let id = app.docs[app.active].id;
    assert!(matches!(app.catalogue.recognised.get(&id), Some(Recognising::Done(None))));
    // A file the catalogue knows.
    let known = folder.join("known.tap");
    let mut bytes = b"KNOWN".to_vec();
    bytes.extend(crate::zxdb::tests::tape_with(&["MANIC"]));
    std::fs::write(&known, bytes).unwrap();
    app.open_path(&known);
    let text = settle(&mut app, &ctx);
    assert!(text.contains("Manic Miner (1983), in Fakedb"), "{text}");
    // And it's a link to the entry's page.
    app.open_catalogue_entry("zxdb", 3012, "Manic Miner");
    assert!(app.docs[app.active].catalogue.is_some());
}

#[test]
fn nothing_is_looked_up_when_no_catalogue_is_fetched() {
    let (mut app, ctx, fake) = app("none");
    fake.here.store(false, std::sync::atomic::Ordering::SeqCst);
    let folder = dir("none");
    let known = folder.join("known.tap");
    let mut bytes = b"KNOWN".to_vec();
    bytes.extend(crate::zxdb::tests::tape_with(&["MANIC"]));
    std::fs::write(&known, bytes).unwrap();
    app.open_path(&known);
    settle(&mut app, &ctx);
    assert!(app.catalogue.recognised.is_empty());
}

#[test]
fn a_tape_read_from_a_recording_is_named_after_its_entry() {
    let (app, _, _) = app("tapename");
    assert_eq!(app.catalogue_tape_name(b"KNOWN image", "read.tap").as_deref(), Some("Manic Miner (1983)"));
    assert_eq!(app.catalogue_tape_name(b"other", "read.tap"), None);
}

#[test]
fn a_games_name_gets_a_quiet_note_when_the_catalogue_has_the_title() {
    let (mut app, ctx, _) = app("gamenote");
    let ui_ctx = ctx.clone();
    assert_eq!(app.catalogue_title_note(&ui_ctx, "Zzz Quest"), None);
    let mut note = None;
    for _ in 0..300 {
        note = app.catalogue_title_note(&ui_ctx, "Manic Miner");
        if note.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(note.as_deref(), Some("Fakedb has a title called Manic Miner"));
    // Typing something else asks again, and the old note goes.
    assert_eq!(app.catalogue_title_note(&ui_ctx, "Manic"), None);
}
